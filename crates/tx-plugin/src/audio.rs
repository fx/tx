use std::{
    collections::{BTreeMap, VecDeque},
    io, mem,
    num::NonZero,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
    vec,
};

use rodio::{ChannelCount, CpalErrorKind, SampleRate, Source, mixer::Mixer, source::SeekError};
use serde_json::Value;

use crate::{
    capability::{Delivery, UNKNOWN},
    flow::{Arrival, Flow},
    perform::Post,
    sound::{AUDIO_BOUND, AudioRequest, Decoded, Decoder, Format, Layout, narrowed},
};

pub type Task = Box<dyn FnOnce() + Send>;

pub trait Speaker: Send + Sync {
    fn open(&self, lost: Lost) -> Result<Opened, String>;

    fn run(&self, task: Task) -> io::Result<()> {
        thread::Builder::new().spawn(task).map(drop)
    }
}

pub type Speakers = Arc<dyn Speaker>;

pub struct Opened {
    pub mixer: Mixer,
    pub rate: SampleRate,
    pub held: Box<dyn Send + Sync>,
}

type Listed = Option<Vec<Weak<Shared>>>;

#[derive(Clone)]
pub struct Lost(Arc<Mutex<Listed>>);

impl Lost {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Some(Vec::new()))))
    }

    fn listed(&self) -> MutexGuard<'_, Listed> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn failed(&self, kind: CpalErrorKind) {
        if !matches!(
            kind,
            CpalErrorKind::Xrun | CpalErrorKind::RealtimeDenied | CpalErrorKind::DeviceChanged
        ) {
            self.lose();
        }
    }

    fn lose(&self) {
        let listed = self.listed().take();
        for shared in listed
            .into_iter()
            .flatten()
            .filter_map(|weak| weak.upgrade())
        {
            shared.halt();
        }
    }

    fn is_lost(&self) -> bool {
        self.listed().is_none()
    }

    fn enlist(&self, shared: &Arc<Shared>) {
        let mut listed = self.listed();
        if let Some(list) = listed.as_mut() {
            list.retain(|weak| weak.strong_count() > 0);
            list.push(Arc::downgrade(shared));
            return;
        }
        drop(listed);
        shared.halt();
    }
}

struct Device {
    opened: Opened,
    lost: Lost,
}

const ENDED: &str = "ended";
const STOPPED: &str = "stopped";
const OVER: &str = "tx.audio failed: the playback has ended";
const CLOSED: &str = "tx.audio failed: the input of the playback is closed";
const PAD_DIVISOR: u32 = 5;
const GAP_DIVISOR: u32 = 100;

fn over_bound() -> String {
    format!(
        "tx.audio failed: more than {AUDIO_BOUND} bytes written to the playback are waiting to be played"
    )
}

fn unstarted(error: &io::Error) -> String {
    format!("tx.audio could not start the playback: {error}")
}

enum Wait {
    Unasked,
    Awaited(u32),
    Answered,
}

struct Input {
    decoder: Decoder,
    pending: usize,
    start: Option<(Mixer, SampleRate)>,
}

struct Tally {
    chunks: VecDeque<(Vec<f32>, usize)>,
    queued: usize,
    open: bool,
    flowing: bool,
    over: Option<&'static str>,
    wait: Wait,
}

impl Tally {
    fn new(open: bool) -> Self {
        Self {
            chunks: VecDeque::new(),
            queued: 0,
            open,
            flowing: false,
            over: None,
            wait: Wait::Unasked,
        }
    }

    fn end(&mut self, over: &'static str) -> bool {
        if self.over.is_some() {
            return false;
        }
        self.over = Some(over);
        self.chunks = VecDeque::new();
        self.queued = 0;
        self.open = false;
        true
    }
}

struct Shared {
    input: Mutex<Option<Input>>,
    tally: Mutex<Tally>,
    stopped: AtomicBool,
    changed: Condvar,
    post: Post,
}

impl Shared {
    fn new(tally: Tally, input: Option<Input>, post: Post) -> Self {
        Self {
            input: Mutex::new(input),
            tally: Mutex::new(tally),
            stopped: AtomicBool::new(false),
            changed: Condvar::new(),
            post,
        }
    }

    fn input(&self) -> MutexGuard<'_, Option<Input>> {
        self.input.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tally(&self) -> MutexGuard<'_, Tally> {
        self.tally.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn admitted(&self, charge: usize) -> Result<MutexGuard<'_, Tally>, String> {
        let tally = self.tally();
        match tally.over {
            Some(_) => Err(OVER.to_owned()),
            None if tally.queued.saturating_add(charge) > AUDIO_BOUND => Err(over_bound()),
            None => Ok(tally),
        }
    }

    fn answer(&self, id: u32, over: &str) {
        let outcome = Ok(Delivery::value(Value::from(over)));
        self.post.post(Arrival::new(id, Flow::Once, outcome));
    }

    fn settled(&self, mut tally: MutexGuard<'_, Tally>, over: &'static str) {
        if tally.end(over) && over == STOPPED {
            self.stopped.store(true, Ordering::SeqCst);
        }
        drop(tally);
        self.changed.notify_all();
    }

    fn halt(&self) {
        self.settled(self.tally(), STOPPED);
        if let Ok(mut input) = self.input.try_lock() {
            input.take();
        }
    }

    fn write(self: &Arc<Self>, bytes: &[u8]) -> Result<(), String> {
        let mut writer = self.input();
        drop(self.admitted(bytes.len().max(1))?);
        let input = writer.as_mut().ok_or(CLOSED.to_owned())?;
        let decoded = match input.decoder.push(bytes) {
            Ok(decoded) => decoded,
            Err(reason) => {
                writer.take();
                self.halt();
                return Err(reason);
            }
        };
        let held = input.decoder.held();
        let decoded = decoded.map(|Decoded { layout, samples }| {
            let charge = samples.len() * layout.sample.width();
            (layout, samples, charge)
        });
        let charged = held + decoded.as_ref().map_or(0, |(.., charge)| *charge);
        let pending = mem::replace(&mut input.pending, held);
        let mut tally = self.admitted(0)?;
        tally.queued = (tally.queued + charged).saturating_sub(pending);
        let Some((layout, samples, charge)) = decoded else {
            return Ok(());
        };
        tally.chunks.push_back((samples, charge));
        let start = input.start.take();
        tally.flowing |= start.is_some();
        drop(tally);
        drop(writer);
        if let Some((mixer, rate)) = start {
            mixer.add(Feed::new(Arc::clone(self), layout, rate));
        }
        Ok(())
    }

    fn close(&self) -> Result<(), String> {
        let Some(input) = self.input().take() else {
            return Ok(());
        };
        let finished = input.decoder.finish();
        let mut tally = self.tally();
        tally.open = false;
        if let Err(reason) = finished {
            self.settled(tally, STOPPED);
            return Err(reason);
        }
        if !tally.flowing {
            self.settled(tally, ENDED);
        }
        Ok(())
    }

    fn watch(&self, device: Arc<Device>) {
        let mut tally = self.tally();
        while tally.over.is_none() {
            tally = self
                .changed
                .wait(tally)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if let (Wait::Awaited(id), Some(over)) = (&tally.wait, tally.over) {
            let id = *id;
            tally.wait = Wait::Answered;
            self.answer(id, over);
        }
        drop(tally);
        drop(device);
    }
}

fn silence(layout: Layout, divisor: u32) -> Vec<f32> {
    let frames = usize::try_from(layout.rate / divisor).unwrap_or(usize::MAX);
    vec![0.0; frames.saturating_mul(usize::from(layout.channels))]
}

struct Queue {
    shared: Arc<Shared>,
    layout: Layout,
    playing: vec::IntoIter<f32>,
    charge: usize,
    padded: bool,
}

impl Queue {
    fn refill(&mut self) -> Option<f32> {
        let mut tally = self.shared.tally();
        tally.queued = tally.queued.saturating_sub(self.charge);
        self.charge = 0;
        let next = match tally.chunks.pop_front() {
            Some((samples, charge)) => {
                self.charge = charge;
                samples
            }
            None if tally.open => silence(self.layout, GAP_DIVISOR),
            None if !self.padded => {
                self.padded = true;
                silence(self.layout, PAD_DIVISOR)
            }
            None => {
                self.shared.settled(tally, ENDED);
                return None;
            }
        };
        drop(tally);
        self.playing = next.into_iter();
        self.playing.next()
    }

    fn fill(&mut self, frame: &mut Vec<f32>) {
        let channels = usize::from(self.layout.channels);
        frame.clear();
        frame.extend(self.by_ref().take(channels));
        if frame.len() < channels {
            frame.clear();
        }
    }
}

impl Iterator for Queue {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        self.playing.next().or_else(|| self.refill())
    }
}

struct Feed {
    queue: Queue,
    from: u32,
    to: SampleRate,
    phase: u32,
    current: Vec<f32>,
    ahead: Vec<f32>,
    out: Vec<f32>,
    emitted: usize,
    started: bool,
}

impl Feed {
    fn new(shared: Arc<Shared>, layout: Layout, to: SampleRate) -> Self {
        Self {
            queue: Queue {
                shared,
                layout,
                playing: Vec::new().into_iter(),
                charge: 0,
                padded: false,
            },
            from: layout.rate,
            to,
            phase: 0,
            current: Vec::new(),
            ahead: Vec::new(),
            out: Vec::new(),
            emitted: 0,
            started: false,
        }
    }

    fn produce(&mut self) -> Option<f32> {
        if !self.started {
            self.started = true;
            self.queue.fill(&mut self.current);
            self.queue.fill(&mut self.ahead);
        }
        if self.current.is_empty() {
            return None;
        }
        let to = self.to.get();
        let weight = f64::from(self.phase) / f64::from(to);
        let ahead = if self.ahead.is_empty() {
            &self.current
        } else {
            &self.ahead
        };
        self.out.clear();
        self.out
            .extend(self.current.iter().zip(ahead).map(|(now, next)| {
                narrowed(f64::from(*now) + (f64::from(*next) - f64::from(*now)) * weight)
            }));
        let mut phase = u64::from(self.phase) + u64::from(self.from);
        while phase >= u64::from(to) {
            phase -= u64::from(to);
            mem::swap(&mut self.current, &mut self.ahead);
            self.queue.fill(&mut self.ahead);
        }
        self.phase = u32::try_from(phase).unwrap_or_default();
        self.emitted = 1;
        self.out.first().copied()
    }
}

impl Iterator for Feed {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.queue.shared.stopped.load(Ordering::SeqCst) {
            return None;
        }
        let Some(sample) = self.out.get(self.emitted) else {
            return self.produce();
        };
        self.emitted += 1;
        Some(*sample)
    }
}

impl Source for Feed {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(self.queue.layout.channels).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        self.to
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported {
            underlying_source: "tx.audio",
        })
    }
}

fn finished(format: Format, bytes: &[u8]) -> Result<(Option<Decoded>, usize), String> {
    let charge = bytes.len().max(1);
    if charge > AUDIO_BOUND {
        return Err(over_bound());
    }
    let mut decoder = Decoder::new(format);
    let samples = decoder.push(bytes)?;
    decoder.finish()?;
    Ok((samples, charge))
}

fn identified(json: &str) -> Result<u32, String> {
    serde_json::from_str::<u32>(json)
        .ok()
        .ok_or(UNKNOWN.to_owned())
}

fn input(json: &str) -> Option<u32> {
    let value: Value = serde_json::from_str(json).ok()?;
    u32::try_from(value.get("playback")?.as_u64()?).ok()
}

pub(crate) struct Playing {
    speaker: Speakers,
    device: Weak<Device>,
    playbacks: BTreeMap<u32, Arc<Shared>>,
}

impl Playing {
    pub(crate) fn new(speaker: Speakers) -> Self {
        Self {
            speaker,
            device: Weak::new(),
            playbacks: BTreeMap::new(),
        }
    }

    fn device(&mut self) -> Result<Arc<Device>, String> {
        if let Some(device) = self
            .device
            .upgrade()
            .filter(|device| !device.lost.is_lost())
        {
            return Ok(device);
        }
        let lost = Lost::new();
        let opened = self
            .speaker
            .open(lost.clone())
            .map_err(|reason| format!("tx.audio could not open an output device: {reason}"))?;
        let device = Arc::new(Device { opened, lost });
        self.device = Arc::downgrade(&device);
        Ok(device)
    }

    pub(crate) fn play(
        &mut self,
        id: u32,
        request: AudioRequest,
        bytes: Option<Vec<u8>>,
        post: Post,
    ) -> Result<(), String> {
        let whole = request
            .whole
            .then(|| finished(request.format, &bytes.unwrap_or_default()))
            .transpose()?;
        let device = self.device()?;
        let started = (device.opened.mixer.clone(), device.opened.rate);
        let mut tally = Tally::new(whole.is_none());
        let mut input = None;
        let mut start = None;
        match whole {
            None => {
                input = Some(Input {
                    decoder: Decoder::new(request.format),
                    pending: 0,
                    start: Some(started),
                });
            }
            Some((Some(Decoded { layout, samples }), charge)) => {
                tally.chunks.push_back((samples, charge));
                tally.queued = charge;
                start = Some((started, layout));
            }
            Some((None, _)) => tally.over = Some(ENDED),
        }
        let shared = Arc::new(Shared::new(tally, input, post));
        device.lost.enlist(&shared);
        let watched = Arc::clone(&shared);
        if let Err(error) = self.speaker.run(Box::new(move || watched.watch(device))) {
            shared.halt();
            return Err(unstarted(&error));
        }
        if let Some(((mixer, rate), layout)) = start {
            mixer.add(Feed::new(Arc::clone(&shared), layout, rate));
        }
        self.playbacks.insert(id, shared);
        Ok(())
    }

    pub(crate) fn write(&mut self, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        let (id, bytes) = input(json).zip(bytes).ok_or(UNKNOWN.to_owned())?;
        let playback = self.playbacks.get(&id).ok_or(UNKNOWN.to_owned())?;
        playback.write(&bytes)
    }

    pub(crate) fn close(&self, json: &str) -> Result<(), String> {
        if let Some(playback) = self.playbacks.get(&identified(json)?) {
            drop(playback.close());
        }
        Ok(())
    }

    pub(crate) fn stop(&self, json: &str) -> Result<(), String> {
        if let Some(playback) = self.playbacks.get(&identified(json)?) {
            playback.halt();
        }
        Ok(())
    }

    pub(crate) fn wait(&self, id: u32, json: &str) -> Result<(), String> {
        let playback = self
            .playbacks
            .get(&identified(json)?)
            .ok_or(UNKNOWN.to_owned())?;
        let mut tally = playback.tally();
        match (&tally.wait, tally.over) {
            (Wait::Unasked, Some(over)) => {
                tally.wait = Wait::Answered;
                playback.answer(id, over);
            }
            (Wait::Unasked, None) => tally.wait = Wait::Awaited(id),
            _ => return Err(UNKNOWN.to_owned()),
        }
        Ok(())
    }

    pub(crate) fn release(&mut self, json: &str) -> Result<(), String> {
        if let Some(playback) = self.playbacks.remove(&identified(json)?) {
            playback.halt();
        }
        Ok(())
    }

    pub(crate) fn clear(&self) {
        for playback in self.playbacks.values() {
            playback.halt();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io,
        num::NonZero,
        sync::{
            Arc, Mutex, PoisonError,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::{Duration, Instant},
    };

    use rodio::{
        CpalErrorKind, Source,
        mixer::{MixerSource, mixer},
    };
    use serde_json::{Value, json};

    use super::{
        CLOSED, ENDED, Feed, Input, Lost, OVER, Opened, Playing, STOPPED, Shared, Speaker, Tally,
        Task, over_bound,
    };
    use crate::{
        capability::{Completion, Delivery, UNKNOWN},
        flow::Arrival,
        perform::Post,
        sound::{AUDIO_BOUND, AudioRequest, Decoder, Format, Layout, Sample},
    };

    struct Closing(Arc<AtomicUsize>);

    impl Drop for Closing {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Probe {
        rate: u32,
        opened: AtomicUsize,
        closed: Arc<AtomicUsize>,
        source: Mutex<Option<MixerSource>>,
        lost: Mutex<Option<Lost>>,
    }

    impl Speaker for Probe {
        fn open(&self, lost: Lost) -> Result<Opened, String> {
            let rate = NonZero::new(self.rate).expect("a rate");
            let (mixer, source) = mixer(NonZero::<u16>::MIN, rate);
            *self.source.lock().unwrap_or_else(PoisonError::into_inner) = Some(source);
            *self.lost.lock().unwrap_or_else(PoisonError::into_inner) = Some(lost);
            self.opened.fetch_add(1, Ordering::SeqCst);
            Ok(Opened {
                mixer,
                rate,
                held: Box::new(Closing(Arc::clone(&self.closed))),
            })
        }
    }

    impl Probe {
        fn pull(&self, count: usize) -> Vec<f32> {
            let mut source = self.source.lock().unwrap_or_else(PoisonError::into_inner);
            let source = source.as_mut().expect("a device is open");
            source.take(count).collect()
        }

        fn closes(&self, count: usize) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while self.closed.load(Ordering::SeqCst) < count {
                assert!(Instant::now() < deadline, "the device stays open");
                thread::sleep(Duration::from_millis(1));
            }
        }

        fn fails(&self, kind: CpalErrorKind) {
            let lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
            lost.as_ref().expect("a device is open").failed(kind);
        }
    }

    struct Rig {
        probe: Arc<Probe>,
        playing: Playing,
        post: Post,
        arrivals: mpsc::Receiver<Option<Arrival>>,
    }

    fn rig_at(rate: u32) -> Rig {
        let probe = Arc::new(Probe {
            rate,
            opened: AtomicUsize::new(0),
            closed: Arc::default(),
            source: Mutex::new(None),
            lost: Mutex::new(None),
        });
        let (post, arrivals) = Post::detached();
        Rig {
            playing: Playing::new(Arc::clone(&probe) as Arc<dyn Speaker>),
            probe,
            post,
            arrivals,
        }
    }

    fn rig() -> Rig {
        rig_at(8000)
    }

    const PCM: &str = r#"{"format": "pcm", "encoding": "s16le", "rate": 8000, "channels": 1}"#;
    const WHOLE: &str =
        r#"{"format": "pcm", "encoding": "s16le", "rate": 8000, "channels": 1, "whole": true}"#;
    const PAD: usize = 1600;

    fn samples(values: &[i16]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    fn wav(data: &[u8]) -> Vec<u8> {
        let mut file =
            b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data"
                .to_vec();
        file.extend_from_slice(&u32::MAX.to_le_bytes());
        file.extend_from_slice(data);
        file
    }

    fn pcm_at(rate: u32) -> String {
        json!({ "format": "pcm", "encoding": "s16le", "rate": rate, "channels": 1 }).to_string()
    }

    impl Rig {
        fn play(&mut self, id: u32, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
            let request = AudioRequest::parse(json)?;
            self.playing.play(id, request, bytes, self.post.clone())
        }

        fn write(&mut self, id: u32, bytes: &[u8]) -> Result<(), String> {
            let json = json!({ "playback": id }).to_string();
            self.playing.write(&json, Some(bytes.to_vec()))
        }

        fn waited(&self, id: u32, asked: u32) -> Value {
            assert_eq!(self.playing.wait(asked, &id.to_string()), Ok(()));
            let arrival = self
                .arrivals
                .recv_timeout(Duration::from_secs(10))
                .expect("the wait is answered")
                .expect("an arrival");
            assert_eq!(arrival.completion.id, asked);
            arrival.completion.outcome.expect("the wait resolves").value
        }

        fn released(&self, id: u32) {
            assert!(self.playing.playbacks[&id].input().is_none());
            let tally = self.playing.playbacks[&id].tally();
            assert!(tally.over.is_some());
            assert!(!tally.open);
            assert_eq!(tally.chunks.capacity(), 0);
            assert_eq!(tally.queued, 0);
        }
    }

    #[test]
    fn whole_data_plays_its_samples_then_ends_and_closes_the_device() {
        let mut rig = rig();
        let data = samples(&[16_384, -16_384, 8192]);
        assert_eq!(rig.play(1, WHOLE, Some(data)), Ok(()));
        assert_eq!(rig.probe.pull(3), [0.5, -0.5, 0.25]);
        assert_eq!(rig.probe.pull(PAD + 1), vec![0.0; PAD]);
        assert_eq!(rig.waited(1, 2), json!("ended"));
        rig.probe.closes(1);
        rig.released(1);
        assert_eq!(rig.write(1, &[0, 0]), Err(OVER.to_owned()));
        assert_eq!(rig.playing.wait(3, "1"), Err(UNKNOWN.to_owned()));
        assert_eq!(rig.playing.release("1"), Ok(()));
        assert_eq!(rig.write(1, &[0, 0]), Err(UNKNOWN.to_owned()));
    }

    #[test]
    fn empty_whole_data_ends_at_once_and_closes_the_device() {
        let mut rig = rig();
        assert_eq!(rig.play(1, WHOLE, Some(Vec::new())), Ok(()));
        assert_eq!(rig.waited(1, 2), json!("ended"));
        rig.probe.closes(1);
        rig.released(1);
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_stop_after_the_playback_ended_leaves_it_ended() {
        let mut rig = rig();
        assert_eq!(rig.play(1, WHOLE, Some(samples(&[16_384]))), Ok(()));
        assert_eq!(rig.probe.pull(PAD + 2), [&[0.5][..], &[0.0; PAD]].concat());
        assert_eq!(rig.playing.stop("1"), Ok(()));
        rig.playing.clear();
        assert_eq!(rig.waited(1, 2), json!("ended"));
    }

    #[test]
    fn a_wav_streamed_in_pieces_plays_samples_split_between_writes() {
        let mut rig = rig();
        assert_eq!(rig.play(1, r#"{"format": "wav"}"#, None), Ok(()));
        let file = wav(&samples(&[16_384, -8192]));
        assert_eq!(rig.write(1, &file[..10]), Ok(()));
        assert_eq!(rig.write(1, &file[10..45]), Ok(()));
        assert_eq!(rig.write(1, &[]), Ok(()));
        assert_eq!(rig.write(1, &file[45..]), Ok(()));
        let pulled = rig.probe.pull(2);
        assert_eq!(pulled, [0.5, -0.25]);
        assert_eq!(rig.write(1, &samples(&[4096])), Ok(()));
        assert_eq!(rig.playing.close("1"), Ok(()));
        assert_eq!(rig.playing.close("1"), Ok(()));
        assert_eq!(rig.write(1, &[0, 0]), Err(CLOSED.to_owned()));
        let tail = rig.probe.pull(PAD + 100);
        assert!(tail.contains(&0.125), "{tail:?}");
        assert_eq!(rig.waited(1, 2), json!("ended"));
    }

    #[test]
    fn a_stop_silences_what_is_queued_and_ends_the_playback() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.write(1, &samples(&[16_384; 100])), Ok(()));
        assert_eq!(rig.playing.wait(2, "1"), Ok(()));
        assert_eq!(rig.playing.stop("1"), Ok(()));
        assert_eq!(rig.playing.stop("1"), Ok(()));
        let answered = rig.arrivals.recv_timeout(Duration::from_secs(10));
        assert_eq!(
            answered.ok().flatten().map(|arrival| arrival.completion),
            Some(Completion {
                id: 2,
                outcome: Ok(Delivery::value(json!("stopped"))),
            })
        );
        rig.probe.closes(1);
        rig.released(1);
        assert_eq!(rig.write(1, &[0, 0]), Err(OVER.to_owned()));
        assert_eq!(rig.playing.close("1"), Ok(()));
        assert!(!rig.probe.pull(100).contains(&0.5));
    }

    #[test]
    fn a_playback_cannot_be_sought() {
        let (post, _arrivals) = Post::detached();
        let layout = Layout {
            sample: Sample::Signed16,
            rate: 8000,
            channels: 1,
        };
        let input = Input {
            decoder: Decoder::new(Format::Pcm(layout)),
            pending: 0,
            start: None,
        };
        let shared = Arc::new(Shared::new(Tally::new(true), Some(input), post));
        let mut feed = Feed::new(shared, layout, NonZero::new(8000).expect("a rate"));
        assert!(feed.try_seek(Duration::ZERO).is_err());
        assert_eq!(feed.total_duration(), None);
        assert_eq!(feed.current_span_len(), None);
    }

    #[test]
    fn input_not_yet_played_is_bounded_and_the_playback_keeps_playing() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.write(1, &samples(&[16_384])), Ok(()));
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND - 2]), Ok(()));
        assert_eq!(rig.write(1, &[]), Err(over_bound()));
        assert_eq!(rig.probe.pull(2), [0.5, 0.0]);
        assert_eq!(rig.write(1, &samples(&[8192])), Ok(()));
        assert_eq!(
            rig.play(2, WHOLE, Some(vec![0; AUDIO_BOUND + 1])),
            Err(over_bound())
        );
        assert_eq!(rig.write(1, &[0]), Err(over_bound()));
        assert_eq!(rig.playing.release("1"), Ok(()));
        rig.probe.closes(1);
    }

    #[test]
    fn a_sample_split_between_writes_is_charged_for_both() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.write(1, &[0]), Ok(()));
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND]), Err(over_bound()));
        assert_eq!(rig.write(1, &[64]), Ok(()));
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND - 2]), Ok(()));
        assert_eq!(rig.write(1, &[]), Err(over_bound()));
        assert_eq!(rig.probe.pull(1), [0.5]);
        assert_eq!(rig.write(1, &[0, 0]), Ok(()));
        assert_eq!(rig.write(1, &[]), Err(over_bound()));
        assert_eq!(rig.playing.release("1"), Ok(()));
    }

    #[test]
    fn data_tx_cannot_decode_rejects_and_stops_the_playback() {
        let mut rig = rig();
        let refused = "tx.audio failed: the data does not begin as a RIFF WAVE file";
        assert_eq!(
            rig.play(
                1,
                r#"{"format": "wav", "whole": true}"#,
                Some(b"not a wav file".to_vec())
            ),
            Err(refused.to_owned())
        );
        assert_eq!(rig.playing.wait(2, "1"), Err(UNKNOWN.to_owned()));
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 0);
        assert_eq!(rig.play(3, r#"{"format": "wav"}"#, None), Ok(()));
        assert_eq!(rig.write(3, b"RIFF"), Ok(()));
        assert_eq!(rig.write(3, b"\0\0\0\0AVI "), Err(refused.to_owned()));
        assert_eq!(rig.write(3, b"RIFF"), Err(OVER.to_owned()));
        assert_eq!(rig.waited(3, 4), json!("stopped"));
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn input_that_ends_early_rejects_whole_and_stops_when_streamed() {
        let mut rig = rig();
        let unbegun = "tx.audio failed: the WAV data ends before its samples begin";
        let partial = "tx.audio failed: the data ends part-way through a frame";
        assert_eq!(
            rig.play(
                1,
                r#"{"format": "wav", "whole": true}"#,
                Some(vec![1, 2, 3])
            ),
            Err(unbegun.to_owned())
        );
        assert_eq!(
            rig.play(2, WHOLE, Some(samples(&[16_384, 0])[..3].to_vec())),
            Err(partial.to_owned())
        );
        assert_eq!(rig.play(3, PCM, None), Ok(()));
        assert_eq!(rig.write(3, &samples(&[16_384, 0])[..3]), Ok(()));
        assert_eq!(rig.playing.close("3"), Ok(()));
        assert_eq!(rig.waited(3, 4), json!("stopped"));
        rig.released(3);
        assert_eq!(rig.play(5, r#"{"format": "wav"}"#, None), Ok(()));
        assert_eq!(rig.playing.close("5"), Ok(()));
        assert_eq!(rig.waited(5, 6), json!("stopped"));
        assert_eq!(rig.play(7, PCM, None), Ok(()));
        assert_eq!(rig.playing.close("7"), Ok(()));
        assert_eq!(rig.waited(7, 8), json!("ended"));
        rig.released(7);
    }

    #[test]
    fn playbacks_at_once_are_mixed_on_one_device() {
        let mut rig = rig();
        assert_eq!(rig.play(1, WHOLE, Some(samples(&[8192, 8192]))), Ok(()));
        assert_eq!(rig.play(2, PCM, None), Ok(()));
        assert_eq!(rig.write(2, &samples(&[8192, -8192])), Ok(()));
        assert_eq!(rig.probe.pull(2), [0.5, 0.0]);
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 1);
        assert_eq!(rig.playing.close("2"), Ok(()));
        rig.probe.pull(4 * PAD);
        assert_eq!(rig.waited(1, 3), json!("ended"));
        assert_eq!(rig.waited(2, 4), json!("ended"));
        rig.probe.closes(1);
        assert_eq!(rig.play(5, PCM, None), Ok(()));
        assert_eq!(rig.playing.close("5"), Ok(()));
        assert_eq!(rig.waited(5, 6), json!("ended"));
        rig.probe.closes(2);
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_rate_other_than_the_devices_is_converted() {
        let mut doubled = rig_at(16_000);
        assert_eq!(doubled.play(1, PCM, None), Ok(()));
        assert_eq!(doubled.write(1, &samples(&[0, 16_384, 0])), Ok(()));
        assert_eq!(doubled.probe.pull(5), [0.0, 0.25, 0.5, 0.25, 0.0]);
        let mut stereo = rig_at(16_000);
        let json = r#"{"format": "pcm", "encoding": "s16le", "rate": 8000, "channels": 2}"#;
        assert_eq!(stereo.play(1, json, None), Ok(()));
        let written = samples(&[0, 8192, 16_384, -8192, 0, 0]);
        assert_eq!(stereo.write(1, &written), Ok(()));
        assert_eq!(stereo.probe.pull(4), [0.0, 0.25, 0.5, 0.25]);
        let mut rig = rig();
        assert_eq!(rig.play(1, &pcm_at(48_000), None), Ok(()));
        assert_eq!(rig.write(1, &samples(&vec![16_384; 48_000])), Ok(()));
        assert_eq!(rig.probe.pull(4000), vec![0.5; 4000]);
        assert_eq!(rig.playing.close("1"), Ok(()));
        rig.probe.pull(8000);
        assert_eq!(rig.waited(1, 2), json!("ended"));
    }

    #[test]
    fn the_highest_rate_plays_for_seconds_into_common_device_rates() {
        let seconds = 4;
        for device in [44_100_usize, 48_000] {
            let mut rig = rig_at(u32::try_from(device).expect("a rate"));
            assert_eq!(rig.play(1, &pcm_at(384_000), None), Ok(()));
            for _ in 0..seconds {
                assert_eq!(rig.write(1, &samples(&vec![16_384; 384_000])), Ok(()));
            }
            let count = seconds * device - device / 10;
            assert_eq!(rig.probe.pull(count), vec![0.5; count], "{device}");
            assert_eq!(rig.playing.stop("1"), Ok(()));
        }
    }

    #[test]
    fn a_lost_device_stops_its_playbacks_and_the_next_play_opens_another() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.play(2, PCM, None), Ok(()));
        assert_eq!(rig.playing.wait(3, "1"), Ok(()));
        for kind in [
            CpalErrorKind::Xrun,
            CpalErrorKind::RealtimeDenied,
            CpalErrorKind::DeviceChanged,
        ] {
            rig.probe.fails(kind);
        }
        assert_eq!(rig.write(1, &samples(&[16_384])), Ok(()));
        rig.probe.fails(CpalErrorKind::DeviceNotAvailable);
        let answered = rig.arrivals.recv_timeout(Duration::from_secs(10));
        assert_eq!(
            answered.ok().flatten().map(|arrival| arrival.completion),
            Some(Completion {
                id: 3,
                outcome: Ok(Delivery::value(json!("stopped"))),
            })
        );
        assert_eq!(rig.waited(2, 4), json!("stopped"));
        assert_eq!(rig.write(1, &[0, 0]), Err(OVER.to_owned()));
        rig.probe.closes(1);
        rig.released(1);
        rig.probe.fails(CpalErrorKind::DeviceNotAvailable);
        assert_eq!(rig.play(5, PCM, None), Ok(()));
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 2);
        assert_eq!(rig.write(5, &samples(&[16_384])), Ok(()));
        assert_eq!(rig.probe.pull(1), [0.5]);
    }

    #[test]
    fn a_playback_enlisted_on_a_lost_device_is_stopped_at_once() {
        let (post, _arrivals) = Post::detached();
        let lost = Lost::new();
        lost.failed(CpalErrorKind::Other);
        assert!(lost.is_lost());
        let input = Input {
            decoder: Decoder::new(Format::Wav),
            pending: 0,
            start: None,
        };
        let shared = Arc::new(Shared::new(Tally::new(true), Some(input), post));
        lost.enlist(&shared);
        assert_eq!(shared.tally().over, Some(STOPPED));
        assert_ne!(STOPPED, ENDED);
    }

    struct Refusing(Arc<Probe>);

    impl Speaker for Refusing {
        fn open(&self, lost: Lost) -> Result<Opened, String> {
            self.0.open(lost)
        }

        fn run(&self, _: Task) -> io::Result<()> {
            Err(io::Error::other("no more threads"))
        }
    }

    #[test]
    fn a_thread_the_system_refuses_rejects_the_playback_and_releases_the_device() {
        let rig = rig();
        let mut refusing = Playing::new(Arc::new(Refusing(Arc::clone(&rig.probe))));
        let unstarted = "tx.audio could not start the playback: no more threads";
        for (id, json, data) in [(1, WHOLE, Some(samples(&[16_384]))), (2, PCM, None)] {
            let request = AudioRequest::parse(json).expect("a request");
            assert_eq!(
                refusing.play(id, request, data, rig.post.clone()),
                Err(unstarted.to_owned())
            );
            rig.probe.closes(usize::try_from(id).expect("a count"));
            assert_eq!(refusing.wait(3, &id.to_string()), Err(UNKNOWN.to_owned()));
            assert!(!rig.probe.pull(100).contains(&0.5));
        }
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn whole_data_that_ends_part_way_through_a_frame_plays_nothing() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        let partial = "tx.audio failed: the data ends part-way through a frame";
        let data = samples(&[16_384, 16_384, 16_384]);
        assert_eq!(
            rig.play(2, WHOLE, Some(data[..5].to_vec())),
            Err(partial.to_owned())
        );
        let mut overrun = wav(&data);
        overrun[4..8].copy_from_slice(&50_u32.to_le_bytes());
        let size = u32::try_from(data.len()).expect("a size");
        overrun[40..44].copy_from_slice(&size.to_le_bytes());
        overrun.extend_from_slice(b"LIST\x10\0\0\0");
        assert_eq!(
            rig.play(3, r#"{"format": "wav", "whole": true}"#, Some(overrun)),
            Err(String::from(
                "tx.audio failed: a chunk of the WAV data runs past the end of its RIFF file"
            ))
        );
        assert!(!rig.probe.pull(1000).contains(&0.5));
        assert_eq!(rig.playing.wait(4, "2"), Err(UNKNOWN.to_owned()));
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_played_write_stays_charged_only_for_its_unfinished_frame() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.write(1, &samples(&[16_384, 0])[..3]), Ok(()));
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND - 2]), Err(over_bound()));
        assert_eq!(rig.probe.pull(2), [0.5, 0.0]);
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND - 1]), Ok(()));
        assert_eq!(rig.write(1, &[]), Err(over_bound()));
        assert_eq!(rig.playing.release("1"), Ok(()));
    }

    #[test]
    fn a_write_at_the_bound_ending_part_way_through_a_frame_recovers_once_played() {
        let mut rig = rig();
        let json = json!({ "format": "pcm", "encoding": "s16le", "rate": 384_000, "channels": 3 });
        assert_eq!(rig.play(1, &json.to_string(), None), Ok(()));
        assert_ne!(AUDIO_BOUND % 6, 0);
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND]), Ok(()));
        assert_eq!(rig.write(1, &[0; 4]), Err(over_bound()));
        rig.probe.pull(120_000);
        assert_eq!(rig.write(1, &[0; 4]), Ok(()));
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND - 6]), Ok(()));
        assert_eq!(rig.write(1, &[]), Err(over_bound()));
        assert_eq!(rig.playing.release("1"), Ok(()));
    }

    #[test]
    fn wav_chunks_skipped_before_the_samples_are_not_charged() {
        let mut rig = rig();
        assert_eq!(rig.play(1, r#"{"format": "wav"}"#, None), Ok(()));
        let file = wav(&samples(&[16_384]));
        let skipped = u32::try_from(AUDIO_BOUND).expect("a size");
        assert_eq!(rig.write(1, &file[..36]), Ok(()));
        let list = [&b"LIST"[..], &skipped.to_le_bytes()].concat();
        assert_eq!(rig.write(1, &list), Ok(()));
        assert_eq!(rig.write(1, &vec![0; AUDIO_BOUND]), Ok(()));
        assert_eq!(rig.write(1, &file[36..]), Ok(()));
        assert_eq!(rig.probe.pull(1), [0.5]);
        assert_eq!(rig.playing.release("1"), Ok(()));
    }

    #[test]
    fn a_stop_silences_a_resampled_playback_part_way_through_a_sample() {
        let mut rig = rig_at(48_000);
        assert_eq!(rig.play(1, &pcm_at(1000), None), Ok(()));
        assert_eq!(rig.write(1, &samples(&[16_384; 10])), Ok(()));
        assert_eq!(rig.probe.pull(1), [0.5]);
        assert_eq!(rig.playing.stop("1"), Ok(()));
        assert!(!rig.probe.pull(100).contains(&0.5));
        assert_eq!(rig.waited(1, 2), json!("stopped"));
    }

    #[test]
    fn clearing_stops_every_playback_and_keeps_its_record() {
        let mut rig = rig();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.play(2, PCM, None), Ok(()));
        rig.playing.clear();
        assert_eq!(rig.waited(1, 3), json!("stopped"));
        assert_eq!(rig.waited(2, 4), json!("stopped"));
        rig.probe.closes(1);
        assert_eq!(rig.write(2, &[0, 0]), Err(OVER.to_owned()));
    }
}
