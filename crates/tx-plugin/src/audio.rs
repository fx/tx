use std::{
    collections::{BTreeMap, VecDeque},
    io, mem,
    num::NonZero,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
    vec,
};

use rodio::{ChannelCount, CpalErrorKind, SampleRate, Source, mixer::Mixer, source::SeekError};
use serde_json::Value;

use crate::{
    capability::{Delivery, Outcome, UNKNOWN},
    flow::{Arrival, Flow},
    perform::Post,
    sound::{AUDIO_BOUND, AudioRequest, Decoded, Decoder, Layout},
    track::{CLOSED, ENDED, OVER, STOPPED, blended, finished, over_bound, stepped},
};

pub type Task = Box<dyn FnOnce() + Send>;

pub struct Closer(mpsc::Sender<()>);

impl Drop for Closer {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

pub trait Speaker: Send + Sync {
    fn open(&self, lost: Lost, closer: Closer) -> Result<Opened, String>;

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

struct Slot {
    device: Weak<Device>,
    closing: Option<mpsc::Receiver<()>>,
}

struct Outlet {
    speaker: Speakers,
    slot: Mutex<Slot>,
}

#[derive(Clone)]
pub(crate) struct Output(Arc<Outlet>);

impl Output {
    pub(crate) fn new(speaker: Speakers) -> Self {
        Self(Arc::new(Outlet {
            speaker,
            slot: Mutex::new(Slot {
                device: Weak::new(),
                closing: None,
            }),
        }))
    }

    fn run(&self, task: Task) -> io::Result<()> {
        self.0.speaker.run(task)
    }

    fn device(&self, halted: &dyn Fn() -> bool) -> Result<Option<Arc<Device>>, String> {
        if halted() {
            return Ok(None);
        }
        let mut slot = self.0.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if halted() {
            return Ok(None);
        }
        if let Some(device) = slot
            .device
            .upgrade()
            .filter(|device| !device.lost.is_lost())
        {
            return Ok(Some(device));
        }
        if let Some(closing) = slot.closing.take() {
            let _ = closing.recv();
            if halted() {
                return Ok(None);
            }
        }
        let (closer, closing) = mpsc::channel();
        let lost = Lost::new();
        let opened = self
            .0
            .speaker
            .open(lost.clone(), Closer(closer))
            .map_err(|reason| format!("tx.audio could not open an output device: {reason}"))?;
        let device = Arc::new(Device { opened, lost });
        *slot = Slot {
            device: Arc::downgrade(&device),
            closing: Some(closing),
        };
        Ok(Some(device))
    }
}

const PAD_DIVISOR: u32 = 5;
const GAP_DIVISOR: u32 = 100;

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
    rejected: AtomicBool,
    changed: Condvar,
    post: Post,
}

impl Shared {
    fn new(tally: Tally, input: Option<Input>, post: Post) -> Self {
        Self {
            input: Mutex::new(input),
            tally: Mutex::new(tally),
            stopped: AtomicBool::new(false),
            rejected: AtomicBool::new(false),
            changed: Condvar::new(),
            post,
        }
    }

    fn halted(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn posted(&self, id: u32, outcome: Outcome) {
        self.post.post(Arrival::new(id, Flow::Once, outcome));
    }

    fn opened(self: &Arc<Self>, id: u32, output: &Output, start: Option<Layout>) {
        let device = match output.device(&|| self.tally().over.is_some()) {
            Ok(Some(device)) => device,
            Ok(None) => return self.posted(id, Ok(Delivery::value(Value::Null))),
            Err(reason) => {
                self.rejected.store(true, Ordering::SeqCst);
                self.halt();
                return self.posted(id, Err(reason));
            }
        };
        let (mixer, rate) = (device.opened.mixer.clone(), device.opened.rate);
        if let Some(input) = self.input().as_mut() {
            input.start = Some((mixer.clone(), rate));
        }
        device.lost.enlist(self);
        if let Some(layout) = start.filter(|_| !self.halted()) {
            mixer.add(Feed::new(Arc::clone(self), layout, rate));
        }
        self.posted(id, Ok(Delivery::value(Value::Null)));
        self.watch(device);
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
        self.posted(id, Ok(Delivery::value(Value::from(over))));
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
        self.out.clear();
        blended(&self.current, &self.ahead, self.phase, to, &mut self.out);
        let (phase, steps) = stepped(self.phase, self.from, to);
        for _ in 0..steps {
            mem::swap(&mut self.current, &mut self.ahead);
            self.queue.fill(&mut self.ahead);
        }
        self.phase = phase;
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
    output: Output,
    playbacks: BTreeMap<u32, Arc<Shared>>,
}

impl Playing {
    pub(crate) fn new(output: Output) -> Self {
        Self {
            output,
            playbacks: BTreeMap::new(),
        }
    }

    fn prune(&mut self) {
        self.playbacks
            .retain(|_, playback| !playback.rejected.load(Ordering::SeqCst));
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
        self.prune();
        let mut tally = Tally::new(whole.is_none());
        let mut input = None;
        let mut start = None;
        match whole {
            None => {
                input = Some(Input {
                    decoder: Decoder::new(request.format),
                    pending: 0,
                    start: None,
                });
            }
            Some((Some(Decoded { layout, samples }), charge)) => {
                tally.chunks.push_back((samples, charge));
                tally.queued = charge;
                start = Some(layout);
            }
            Some((None, _)) => tally.over = Some(ENDED),
        }
        let shared = Arc::new(Shared::new(tally, input, post));
        let opening = Arc::clone(&shared);
        let output = self.output.clone();
        let task = Box::new(move || opening.opened(id, &output, start));
        self.output.run(task).map_err(|error| unstarted(&error))?;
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

    pub(crate) fn clear(&mut self) {
        self.prune();
        for playback in self.playbacks.values() {
            playback.halt();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        io, mem,
        num::NonZero,
        sync::{
            Arc, Mutex, MutexGuard, PoisonError,
            atomic::{AtomicBool, AtomicUsize, Ordering},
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

    use super::{Closer, Feed, Input, Lost, Opened, Output, Playing, Shared, Speaker, Tally, Task};
    use crate::{
        capability::{Completion, Delivery, UNKNOWN},
        flow::Arrival,
        perform::Post,
        sound::{AUDIO_BOUND, AudioRequest, Decoder, Format, Layout, Sample},
        track::{CLOSED, ENDED, OVER, STOPPED, over_bound},
    };

    struct Closing {
        closed: Arc<AtomicUsize>,
        _closer: Option<Closer>,
    }

    impl Drop for Closing {
        fn drop(&mut self) {
            self.closed.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Probe {
        rate: u32,
        asked: AtomicUsize,
        opened: AtomicUsize,
        closed: Arc<AtomicUsize>,
        source: Mutex<Option<MixerSource>>,
        lost: Mutex<Option<Lost>>,
        gate: Mutex<Option<mpsc::Receiver<()>>>,
        refusal: Mutex<Option<String>>,
        keeping: AtomicBool,
        kept: Mutex<Vec<Closer>>,
        unthreaded: AtomicBool,
    }

    fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    impl Speaker for Probe {
        fn open(&self, lost: Lost, closer: Closer) -> Result<Opened, String> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if let Some(gate) = locked(&self.gate).as_ref() {
                let _ = gate.recv();
            }
            if let Some(refusal) = locked(&self.refusal).clone() {
                return Err(refusal);
            }
            let rate = NonZero::new(self.rate).expect("a rate");
            let (mixer, source) = mixer(NonZero::<u16>::MIN, rate);
            *locked(&self.source) = Some(source);
            *locked(&self.lost) = Some(lost);
            let closer = if self.keeping.load(Ordering::SeqCst) {
                locked(&self.kept).push(closer);
                None
            } else {
                Some(closer)
            };
            self.opened.fetch_add(1, Ordering::SeqCst);
            Ok(Opened {
                mixer,
                rate,
                held: Box::new(Closing {
                    closed: Arc::clone(&self.closed),
                    _closer: closer,
                }),
            })
        }

        fn run(&self, task: Task) -> io::Result<()> {
            if self.unthreaded.load(Ordering::SeqCst) {
                return Err(io::Error::other("no more threads"));
            }
            thread::Builder::new().spawn(task).map(drop)
        }
    }

    fn until(reached: &dyn Fn() -> bool, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !reached() {
            assert!(Instant::now() < deadline, "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_wait_ends_once_its_condition_holds() {
        for before in [0_u8, 2] {
            let left = Cell::new(before);
            until(
                &|| left.replace(left.get().saturating_sub(1)) == 0,
                "it never holds",
            );
            assert_eq!(left.get(), 0);
        }
    }

    impl Probe {
        fn pull(&self, count: usize) -> Vec<f32> {
            let mut source = locked(&self.source);
            let source = source.as_mut().expect("a device is open");
            source.take(count).collect()
        }

        fn closes(&self, count: usize) {
            let closed = || self.closed.load(Ordering::SeqCst) >= count;
            until(&closed, "the device stays open");
        }

        fn asks(&self, count: usize) {
            let asked = || self.asked.load(Ordering::SeqCst) >= count;
            until(&asked, "no device is asked for");
        }

        fn fails(&self, kind: CpalErrorKind) {
            locked(&self.lost)
                .as_ref()
                .expect("a device is open")
                .failed(kind);
        }

        fn gated(&self) -> mpsc::Sender<()> {
            let (gate, gated) = mpsc::channel();
            *locked(&self.gate) = Some(gated);
            gate
        }

        fn refuses(&self, refusal: Option<&str>) {
            *locked(&self.refusal) = refusal.map(str::to_owned);
        }

        fn keeps(&self) {
            self.keeping.store(true, Ordering::SeqCst);
        }

        fn acknowledges(&self) {
            let kept = mem::take(&mut *locked(&self.kept));
            drop(kept);
        }

        fn opened(&self) -> usize {
            self.opened.load(Ordering::SeqCst)
        }
    }

    struct Rig {
        probe: Arc<Probe>,
        output: Output,
        playing: Playing,
        post: Post,
        arrivals: mpsc::Receiver<Option<Arrival>>,
    }

    fn rig_at(rate: u32) -> Rig {
        let probe = Arc::new(Probe {
            rate,
            asked: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
            closed: Arc::default(),
            source: Mutex::new(None),
            lost: Mutex::new(None),
            gate: Mutex::new(None),
            refusal: Mutex::new(None),
            keeping: AtomicBool::new(false),
            kept: Mutex::new(Vec::new()),
            unthreaded: AtomicBool::new(false),
        });
        let output = Output::new(Arc::clone(&probe) as Arc<dyn Speaker>);
        let (post, arrivals) = Post::detached();
        Rig {
            playing: Playing::new(output.clone()),
            output,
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
        fn beside(&self) -> Self {
            let (post, arrivals) = Post::detached();
            Self {
                probe: Arc::clone(&self.probe),
                output: self.output.clone(),
                playing: Playing::new(self.output.clone()),
                post,
                arrivals,
            }
        }

        fn started(&mut self, id: u32, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
            let request = AudioRequest::parse(json)?;
            self.playing.play(id, request, bytes, self.post.clone())
        }

        fn outcome(&self, id: u32) -> Result<(), String> {
            let arrival = self
                .arrivals
                .recv_timeout(Duration::from_secs(10))
                .expect("the play is answered")
                .expect("an arrival");
            assert_eq!(arrival.completion.id, id);
            arrival
                .completion
                .outcome
                .map(|delivery| assert_eq!(delivery.value, Value::Null))
        }

        fn unanswered(&self) {
            let answered = self.arrivals.recv_timeout(Duration::from_millis(50));
            assert!(answered.is_err(), "{answered:?}");
        }

        fn play(&mut self, id: u32, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
            self.started(id, json, bytes)?;
            self.outcome(id)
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
    fn empty_whole_data_ends_at_once_and_opens_no_device() {
        let mut rig = rig();
        assert_eq!(rig.play(1, WHOLE, Some(Vec::new())), Ok(()));
        assert_eq!(rig.waited(1, 2), json!("ended"));
        rig.released(1);
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 0);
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
        assert_eq!(rig.probe.opened(), 0);
        assert_eq!(rig.play(3, r#"{"format": "wav"}"#, None), Ok(()));
        assert_eq!(rig.write(3, b"RIFF"), Ok(()));
        assert_eq!(rig.write(3, b"\0\0\0\0AVI "), Err(refused.to_owned()));
        assert_eq!(rig.write(3, b"RIFF"), Err(OVER.to_owned()));
        assert_eq!(rig.waited(3, 4), json!("stopped"));
        assert_eq!(rig.probe.opened(), 1);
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
        assert_eq!(rig.probe.opened(), 1);
        assert_eq!(rig.playing.close("2"), Ok(()));
        rig.probe.pull(4 * PAD);
        assert_eq!(rig.waited(1, 3), json!("ended"));
        assert_eq!(rig.waited(2, 4), json!("ended"));
        rig.probe.closes(1);
        assert_eq!(rig.play(5, PCM, None), Ok(()));
        assert_eq!(rig.playing.close("5"), Ok(()));
        assert_eq!(rig.waited(5, 6), json!("ended"));
        rig.probe.closes(2);
        assert_eq!(rig.probe.opened(), 2);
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
        assert_eq!(rig.probe.opened(), 2);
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

    #[test]
    fn a_thread_the_system_refuses_rejects_the_playback_before_opening_a_device() {
        let mut rig = rig();
        rig.probe.unthreaded.store(true, Ordering::SeqCst);
        let unstarted = "tx.audio could not start the playback: no more threads";
        for (id, json, data) in [(1, WHOLE, Some(samples(&[16_384]))), (2, PCM, None)] {
            assert_eq!(rig.started(id, json, data), Err(unstarted.to_owned()));
            assert_eq!(
                rig.playing.wait(3, &id.to_string()),
                Err(UNKNOWN.to_owned())
            );
        }
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 0);
        rig.probe.unthreaded.store(false, Ordering::SeqCst);
        assert_eq!(rig.play(4, PCM, None), Ok(()));
        assert_eq!(rig.probe.opened(), 1);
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
        assert_eq!(rig.probe.opened(), 1);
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

    const BUSY: &str = "tx.audio could not open an output device: busy";

    #[test]
    fn plugins_playing_at_once_share_one_device_and_are_mixed() {
        let mut rig = rig();
        let mut beside = rig.beside();
        assert_eq!(rig.play(1, WHOLE, Some(samples(&[8192, 8192]))), Ok(()));
        assert_eq!(beside.play(1, PCM, None), Ok(()));
        assert_eq!(beside.write(1, &samples(&[8192, -8192])), Ok(()));
        assert_eq!(rig.probe.pull(2), [0.5, 0.0]);
        assert_eq!(rig.probe.opened(), 1);
        beside.playing.clear();
        assert_eq!(beside.waited(1, 2), json!("stopped"));
        rig.probe.pull(PAD + 1);
        assert_eq!(rig.waited(1, 2), json!("ended"));
        rig.probe.closes(1);
    }

    #[test]
    fn ending_one_plugin_stops_only_its_own_playbacks() {
        let mut rig = rig();
        let mut beside = rig.beside();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(beside.play(1, PCM, None), Ok(()));
        rig.playing.clear();
        assert_eq!(rig.waited(1, 2), json!("stopped"));
        assert_eq!(beside.write(1, &samples(&[16_384])), Ok(()));
        assert_eq!(rig.probe.pull(1), [0.5]);
        assert_eq!(rig.probe.closed.load(Ordering::SeqCst), 0);
        assert_eq!(beside.playing.release("1"), Ok(()));
        rig.probe.closes(1);
    }

    #[test]
    fn a_lost_device_stops_every_plugins_playbacks_and_any_plugin_reopens() {
        let mut rig = rig();
        let mut beside = rig.beside();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(beside.play(1, PCM, None), Ok(()));
        rig.probe.fails(CpalErrorKind::DeviceNotAvailable);
        assert_eq!(rig.waited(1, 2), json!("stopped"));
        assert_eq!(beside.waited(1, 2), json!("stopped"));
        rig.probe.closes(1);
        assert_eq!(beside.play(3, PCM, None), Ok(()));
        assert_eq!(rig.probe.opened(), 2);
        assert_eq!(beside.write(3, &samples(&[16_384])), Ok(()));
        assert_eq!(rig.probe.pull(1), [0.5]);
    }

    #[test]
    fn a_play_returns_before_its_device_opens() {
        let mut rig = rig();
        let gate = rig.probe.gated();
        assert_eq!(rig.started(1, WHOLE, Some(samples(&[16_384]))), Ok(()));
        rig.unanswered();
        assert_eq!(rig.probe.opened(), 0);
        gate.send(()).expect("the device is opening");
        assert_eq!(rig.outcome(1), Ok(()));
        assert_eq!(rig.probe.pull(1), [0.5]);
    }

    #[test]
    fn a_playback_stopped_while_its_device_opens_plays_nothing() {
        let mut rig = rig();
        let gate = rig.probe.gated();
        assert_eq!(rig.started(1, WHOLE, Some(samples(&[16_384]))), Ok(()));
        rig.probe.asks(1);
        rig.playing.clear();
        gate.send(()).expect("the device is opening");
        assert_eq!(rig.outcome(1), Ok(()));
        rig.probe.closes(1);
        assert_eq!(rig.probe.opened(), 1);
        assert_eq!(rig.waited(1, 2), json!("stopped"));
        assert!(!rig.probe.pull(100).contains(&0.5));
    }

    #[test]
    fn a_playback_stopped_before_its_turn_opens_nothing() {
        let mut rig = rig();
        let mut beside = rig.beside();
        let gate = rig.probe.gated();
        assert_eq!(rig.started(1, PCM, None), Ok(()));
        rig.probe.asks(1);
        assert_eq!(beside.started(1, WHOLE, Some(samples(&[16_384]))), Ok(()));
        beside.playing.clear();
        rig.probe.refuses(Some("busy"));
        gate.send(()).expect("the device is opening");
        assert_eq!(rig.outcome(1), Err(BUSY.to_owned()));
        assert_eq!(beside.outcome(1), Ok(()));
        assert_eq!(beside.waited(1, 2), json!("stopped"));
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn plugins_asking_while_the_device_opens_share_the_one_it_opens() {
        let mut rig = rig();
        let mut beside = rig.beside();
        let gate = rig.probe.gated();
        assert_eq!(rig.started(1, PCM, None), Ok(()));
        rig.probe.asks(1);
        assert_eq!(
            beside.started(1, WHOLE, Some(samples(&[8192, 8192]))),
            Ok(())
        );
        rig.unanswered();
        beside.unanswered();
        gate.send(()).expect("the device is opening");
        assert_eq!(rig.outcome(1), Ok(()));
        assert_eq!(beside.outcome(1), Ok(()));
        assert_eq!(rig.write(1, &samples(&[8192, -8192])), Ok(()));
        assert_eq!(rig.probe.pull(2), [0.5, 0.0]);
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 1);
        assert_eq!(rig.probe.opened(), 1);
    }

    #[test]
    fn a_playback_already_over_does_not_wait_behind_another_opener() {
        let mut rig = rig();
        let mut beside = rig.beside();
        let gate = rig.probe.gated();
        assert_eq!(rig.started(1, PCM, None), Ok(()));
        rig.probe.asks(1);
        assert_eq!(beside.play(1, WHOLE, Some(Vec::new())), Ok(()));
        assert_eq!(beside.waited(1, 2), json!("ended"));
        assert_eq!(rig.probe.opened(), 0);
        gate.send(()).expect("the device is opening");
        assert_eq!(rig.outcome(1), Ok(()));
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_device_that_cannot_open_rejects_the_play_and_its_record_is_dropped() {
        let mut rig = rig();
        rig.probe.refuses(Some("busy"));
        assert_eq!(rig.play(1, PCM, None), Err(BUSY.to_owned()));
        assert!(rig.playing.playbacks.contains_key(&1));
        rig.probe.refuses(None);
        assert_eq!(rig.play(2, PCM, None), Ok(()));
        assert!(!rig.playing.playbacks.contains_key(&1));
        rig.playing.clear();
        rig.probe.closes(1);
        rig.probe.refuses(Some("busy"));
        assert_eq!(rig.play(3, PCM, None), Err(BUSY.to_owned()));
        rig.playing.clear();
        assert!(!rig.playing.playbacks.contains_key(&3));
        assert!(rig.playing.playbacks.contains_key(&2));
        assert_eq!(rig.playing.wait(4, "3"), Err(UNKNOWN.to_owned()));
    }

    #[test]
    fn a_device_is_not_reopened_until_the_last_one_has_closed() {
        let mut rig = rig();
        rig.probe.keeps();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.playing.close("1"), Ok(()));
        rig.probe.closes(1);
        assert_eq!(rig.started(2, PCM, None), Ok(()));
        rig.unanswered();
        assert_eq!(rig.probe.opened(), 1);
        rig.probe.acknowledges();
        assert_eq!(rig.outcome(2), Ok(()));
        assert_eq!(rig.probe.opened(), 2);
        rig.probe.fails(CpalErrorKind::DeviceNotAvailable);
        assert_eq!(rig.waited(2, 3), json!("stopped"));
        rig.probe.closes(2);
        assert_eq!(rig.started(4, PCM, None), Ok(()));
        rig.unanswered();
        assert_eq!(rig.probe.opened(), 2);
        rig.probe.acknowledges();
        assert_eq!(rig.outcome(4), Ok(()));
        assert_eq!(rig.probe.opened(), 3);
    }

    #[test]
    fn an_opener_halted_while_the_last_device_is_released_opens_nothing() {
        let rig = rig();
        rig.probe.keeps();
        assert_eq!(
            rig.output.device(&|| false).map(|device| device.is_some()),
            Ok(true)
        );
        rig.probe.closes(1);
        let (checked, checks) = mpsc::channel();
        let output = rig.output.clone();
        let opener = thread::spawn(move || {
            let calls = AtomicUsize::new(0);
            let halted = || {
                let _ = checked.send(());
                calls.fetch_add(1, Ordering::SeqCst) > 1
            };
            output.device(&halted).map(|device| device.is_none())
        });
        checks
            .recv_timeout(Duration::from_secs(10))
            .expect("the opener checks before waiting");
        rig.probe.acknowledges();
        assert_eq!(opener.join().expect("the opener ends"), Ok(true));
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 1);
        assert_eq!(
            rig.output.device(&|| false).map(|device| device.is_some()),
            Ok(true)
        );
        assert_eq!(rig.probe.opened(), 2);
    }

    #[test]
    fn an_opener_halted_while_it_waits_for_the_slot_opens_nothing() {
        let rig = rig();
        let slot = locked(&rig.output.0.slot);
        let (checked, checks) = mpsc::channel();
        let output = rig.output.clone();
        let opener = thread::spawn(move || {
            let calls = AtomicUsize::new(0);
            let halted = || {
                let _ = checked.send(());
                calls.fetch_add(1, Ordering::SeqCst) > 0
            };
            output.device(&halted).map(|device| device.is_none())
        });
        checks
            .recv_timeout(Duration::from_secs(10))
            .expect("the opener checks before taking the slot");
        drop(slot);
        assert_eq!(opener.join().expect("the opener ends"), Ok(true));
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_playback_stopped_while_the_last_device_is_released_opens_nothing() {
        let mut rig = rig();
        rig.probe.keeps();
        assert_eq!(rig.play(1, PCM, None), Ok(()));
        assert_eq!(rig.playing.close("1"), Ok(()));
        rig.probe.closes(1);
        assert_eq!(rig.started(2, PCM, None), Ok(()));
        let opening = || rig.output.0.slot.try_lock().is_err();
        until(&opening, "the playback never opens");
        rig.playing.clear();
        rig.probe.acknowledges();
        assert_eq!(rig.outcome(2), Ok(()));
        assert_eq!(rig.waited(2, 3), json!("stopped"));
        assert_eq!(rig.probe.asked.load(Ordering::SeqCst), 1);
    }
}
