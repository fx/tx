use std::{
    collections::{BTreeMap, VecDeque},
    num::NonZero,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
    vec,
};

use rodio::{ChannelCount, SampleRate, Source, mixer::Mixer, source::SeekError};
use serde_json::Value;

use crate::{
    capability::{Delivery, UNKNOWN},
    flow::{Arrival, Flow},
    perform::Post,
    sound::{AUDIO_BOUND, AudioRequest, Decoded, Decoder, Layout},
};

pub trait Speaker: Send + Sync {
    fn open(&self) -> Result<Opened, String>;
}

pub type Speakers = Arc<dyn Speaker>;

pub struct Opened {
    pub mixer: Mixer,
    pub held: Box<dyn Send + Sync>,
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

enum Wait {
    Unasked,
    Awaited(u32),
    Answered,
}

struct Tally {
    chunks: VecDeque<(Vec<f32>, usize)>,
    queued: usize,
    closed: bool,
    flowing: bool,
    over: Option<&'static str>,
    wait: Wait,
}

impl Tally {
    fn finished(&self) -> bool {
        self.over.is_some() || (self.closed && !self.flowing)
    }
}

struct Shared {
    tally: Mutex<Tally>,
    stopped: AtomicBool,
    changed: Condvar,
    post: Post,
}

impl Shared {
    fn tally(&self) -> MutexGuard<'_, Tally> {
        self.tally.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(&self, id: u32, over: &str) {
        let outcome = Ok(Delivery::value(Value::from(over)));
        self.post.post(Arrival::new(id, Flow::Once, outcome));
    }

    fn halt(&self) {
        let mut tally = self.tally();
        if tally.over.is_none() {
            tally.over = Some(STOPPED);
            tally.chunks.clear();
            tally.queued = 0;
            self.stopped.store(true, Ordering::SeqCst);
        }
        drop(tally);
        self.changed.notify_all();
    }

    fn watch(&self, device: Arc<Opened>) {
        let mut tally = self.tally();
        while !tally.finished() {
            tally = self
                .changed
                .wait(tally)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let over = *tally.over.get_or_insert(ENDED);
        if let Wait::Awaited(id) = tally.wait {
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

struct Feed {
    shared: Arc<Shared>,
    layout: Layout,
    playing: vec::IntoIter<f32>,
    charge: usize,
    padded: bool,
}

impl Feed {
    fn refill(&mut self) -> Option<f32> {
        let mut tally = self.shared.tally();
        tally.queued = tally.queued.saturating_sub(self.charge);
        self.charge = 0;
        let next = match tally.chunks.pop_front() {
            Some((samples, charge)) => {
                self.charge = charge;
                samples
            }
            None if !tally.closed => silence(self.layout, GAP_DIVISOR),
            None if !self.padded => {
                self.padded = true;
                silence(self.layout, PAD_DIVISOR)
            }
            None => {
                tally.flowing = false;
                self.shared.changed.notify_all();
                return None;
            }
        };
        drop(tally);
        self.playing = next.into_iter();
        self.playing.next()
    }
}

impl Iterator for Feed {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.shared.stopped.load(Ordering::SeqCst) {
            return None;
        }
        self.playing.next().or_else(|| self.refill())
    }
}

impl Source for Feed {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(self.layout.channels).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(self.layout.rate).unwrap_or(NonZero::<u32>::MIN)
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

struct Playback {
    shared: Arc<Shared>,
    mixer: Mixer,
    decoder: Decoder,
    started: bool,
}

impl Playback {
    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut tally = self.shared.tally();
        if tally.over.is_some() {
            return Err(OVER.to_owned());
        }
        if tally.closed {
            return Err(CLOSED.to_owned());
        }
        let charge = bytes.len().max(1);
        if tally.queued.saturating_add(charge) > AUDIO_BOUND {
            return Err(over_bound());
        }
        let decoded = match self.decoder.push(bytes) {
            Ok(decoded) => decoded,
            Err(reason) => {
                drop(tally);
                self.shared.halt();
                return Err(reason);
            }
        };
        if let Some(Decoded { layout, samples }) = decoded {
            tally.chunks.push_back((samples, charge));
            tally.queued += charge;
            if !self.started {
                self.started = true;
                tally.flowing = true;
                self.mixer.add(Feed {
                    shared: Arc::clone(&self.shared),
                    layout,
                    playing: Vec::new().into_iter(),
                    charge: 0,
                    padded: false,
                });
            }
        }
        Ok(())
    }

    fn close(&self) {
        self.shared.tally().closed = true;
        self.shared.changed.notify_all();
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
    speaker: Speakers,
    device: Weak<Opened>,
    playbacks: BTreeMap<u32, Playback>,
}

impl Playing {
    pub(crate) fn new(speaker: Speakers) -> Self {
        Self {
            speaker,
            device: Weak::new(),
            playbacks: BTreeMap::new(),
        }
    }

    fn device(&mut self) -> Result<Arc<Opened>, String> {
        if let Some(device) = self.device.upgrade() {
            return Ok(device);
        }
        let opened = self
            .speaker
            .open()
            .map_err(|reason| format!("tx.audio could not open an output device: {reason}"))?;
        let device = Arc::new(opened);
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
        let device = self.device()?;
        let shared = Arc::new(Shared {
            tally: Mutex::new(Tally {
                chunks: VecDeque::new(),
                queued: 0,
                closed: false,
                flowing: false,
                over: None,
                wait: Wait::Unasked,
            }),
            stopped: AtomicBool::new(false),
            changed: Condvar::new(),
            post,
        });
        let mut playback = Playback {
            shared: Arc::clone(&shared),
            mixer: device.mixer.clone(),
            decoder: Decoder::new(request.format),
            started: false,
        };
        thread::spawn(move || shared.watch(device));
        if request.whole {
            playback
                .write(&bytes.unwrap_or_default())
                .inspect_err(|_| playback.shared.halt())?;
            playback.close();
        }
        self.playbacks.insert(id, playback);
        Ok(())
    }

    pub(crate) fn write(&mut self, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        let (id, bytes) = input(json).zip(bytes).ok_or(UNKNOWN.to_owned())?;
        let playback = self.playbacks.get_mut(&id).ok_or(UNKNOWN.to_owned())?;
        playback.write(&bytes)
    }

    pub(crate) fn close(&self, json: &str) -> Result<(), String> {
        if let Some(playback) = self.playbacks.get(&identified(json)?) {
            playback.close();
        }
        Ok(())
    }

    pub(crate) fn stop(&self, json: &str) -> Result<(), String> {
        if let Some(playback) = self.playbacks.get(&identified(json)?) {
            playback.shared.halt();
        }
        Ok(())
    }

    pub(crate) fn wait(&self, id: u32, json: &str) -> Result<(), String> {
        let playback = self
            .playbacks
            .get(&identified(json)?)
            .ok_or(UNKNOWN.to_owned())?;
        let mut tally = playback.shared.tally();
        match (&tally.wait, tally.over) {
            (Wait::Unasked, Some(over)) => {
                tally.wait = Wait::Answered;
                playback.shared.answer(id, over);
            }
            (Wait::Unasked, None) => tally.wait = Wait::Awaited(id),
            _ => return Err(UNKNOWN.to_owned()),
        }
        Ok(())
    }

    pub(crate) fn release(&mut self, json: &str) -> Result<(), String> {
        if let Some(playback) = self.playbacks.remove(&identified(json)?) {
            playback.shared.halt();
        }
        Ok(())
    }

    pub(crate) fn clear(&self) {
        for playback in self.playbacks.values() {
            playback.shared.halt();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        num::NonZero,
        sync::{
            Arc, Mutex, PoisonError,
            atomic::{AtomicBool, AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::{Duration, Instant},
    };

    use rodio::mixer::{MixerSource, mixer};
    use serde_json::{Value, json};

    use rodio::Source;

    use super::{
        CLOSED, Condvar, Feed, OVER, Opened, Playing, Shared, Speaker, Tally, VecDeque, Wait,
        over_bound,
    };
    use crate::{
        capability::{Completion, Delivery, UNKNOWN},
        flow::Arrival,
        perform::Post,
        sound::{AUDIO_BOUND, AudioRequest, Layout, Sample},
    };

    struct Closing(Arc<AtomicUsize>);

    impl Drop for Closing {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Default)]
    struct Probe {
        opened: AtomicUsize,
        closed: Arc<AtomicUsize>,
        source: Mutex<Option<MixerSource>>,
    }

    impl Speaker for Probe {
        fn open(&self) -> Result<Opened, String> {
            let (mixer, source) = mixer(NonZero::<u16>::MIN, NonZero::new(8000).expect("a rate"));
            *self.source.lock().unwrap_or_else(PoisonError::into_inner) = Some(source);
            self.opened.fetch_add(1, Ordering::SeqCst);
            Ok(Opened {
                mixer,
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
    }

    struct Rig {
        probe: Arc<Probe>,
        playing: Playing,
        post: Post,
        arrivals: mpsc::Receiver<Option<Arrival>>,
    }

    fn rig() -> Rig {
        let probe = Arc::new(Probe::default());
        let (post, arrivals) = Post::detached();
        Rig {
            playing: Playing::new(Arc::clone(&probe) as Arc<dyn Speaker>),
            probe,
            post,
            arrivals,
        }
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
        assert_eq!(rig.write(1, &[0, 0]), Err(OVER.to_owned()));
        assert_eq!(rig.playing.wait(3, "1"), Err(UNKNOWN.to_owned()));
        assert_eq!(rig.playing.release("1"), Ok(()));
        assert_eq!(rig.write(1, &[0, 0]), Err(UNKNOWN.to_owned()));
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
        let tail = rig.probe.pull(PAD + 2);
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
        assert_eq!(rig.write(1, &[0, 0]), Err(OVER.to_owned()));
        assert_eq!(rig.playing.close("1"), Ok(()));
        assert!(!rig.probe.pull(100).contains(&0.5));
    }

    #[test]
    fn a_playback_cannot_be_sought() {
        let (post, _arrivals) = Post::detached();
        let mut feed = Feed {
            shared: Arc::new(Shared {
                tally: Mutex::new(Tally {
                    chunks: VecDeque::new(),
                    queued: 0,
                    closed: false,
                    flowing: false,
                    over: None,
                    wait: Wait::Unasked,
                }),
                stopped: AtomicBool::new(false),
                changed: Condvar::new(),
                post,
            }),
            layout: Layout {
                sample: Sample::Signed16,
                rate: 8000,
                channels: 1,
            },
            playing: Vec::new().into_iter(),
            charge: 0,
            padded: false,
        };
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
        rig.probe.closes(1);
        assert_eq!(rig.play(3, r#"{"format": "wav"}"#, None), Ok(()));
        assert_eq!(rig.write(3, b"RIFF"), Ok(()));
        assert_eq!(rig.write(3, b"\0\0\0\0AVI "), Err(refused.to_owned()));
        assert_eq!(rig.write(3, b"RIFF"), Err(OVER.to_owned()));
        assert_eq!(rig.waited(3, 4), json!("stopped"));
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 2);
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
        assert_eq!(rig.play(5, r#"{"format": "wav"}"#, None), Ok(()));
        assert_eq!(rig.playing.close("5"), Ok(()));
        assert_eq!(rig.waited(5, 6), json!("ended"));
        rig.probe.closes(2);
        assert_eq!(rig.probe.opened.load(Ordering::SeqCst), 2);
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
