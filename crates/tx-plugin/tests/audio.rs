use std::{
    cell::RefCell,
    fs,
    num::NonZero,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use rodio::mixer::mixer;
use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    AUDIO_BOUND, Desktop, DesktopIsolate, Ending, Grant, Invocation, Limits, Lost, Offer, Opened,
    Plugin, Reply, Speaker, Speakers, Streams, Terminal,
};

const PRELUDE: &str = r#"
const settled = (promise: Promise<unknown>): Promise<unknown> =>
  promise.then((value) => value === undefined ? "resolved" : value, (error) => `${error.name}: ${error.message}`);
const pcm = (values: number[]): Uint8Array => new Uint8Array(new Int16Array(values).buffer);
const header = (): Uint8Array => {
  const bytes = new Uint8Array(44);
  const view = new DataView(bytes.buffer);
  const text = (at: number, value: string) => { for (let index = 0; index < 4; index += 1) view.setUint8(at + index, value.charCodeAt(index)); };
  text(0, "RIFF"); text(8, "WAVE"); text(12, "fmt "); text(36, "data");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, 8000, true); view.setUint32(28, 16000, true); view.setUint16(32, 2, true);
  view.setUint16(34, 16, true); view.setUint32(40, 0xffffffff, true);
  return bytes;
};
const stream = { format: "pcm", encoding: "s16le", rate: 8000, channels: 1 } as const;
"#;

struct Closing {
    closed: Arc<AtomicUsize>,
    done: Arc<AtomicBool>,
}

impl Drop for Closing {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        self.closed.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Probe {
    refusal: Option<String>,
    opened: AtomicUsize,
    closed: Arc<AtomicUsize>,
    heard: Arc<Mutex<Vec<f32>>>,
}

impl Speaker for Probe {
    fn open(&self, _: Lost) -> Result<Opened, String> {
        if let Some(refusal) = &self.refusal {
            return Err(refusal.clone());
        }
        let rate = NonZero::new(8000).expect("a rate");
        let (mixer, mut source) = mixer(NonZero::<u16>::MIN, rate);
        let done = Arc::new(AtomicBool::new(false));
        let pulling = Arc::clone(&done);
        let heard = Arc::clone(&self.heard);
        thread::spawn(move || {
            while !pulling.load(Ordering::SeqCst) {
                let block: Vec<f32> = (&mut source).take(256).collect();
                heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(block.into_iter().filter(|sample| *sample != 0.0));
                thread::sleep(Duration::from_millis(1));
            }
        });
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Opened {
            mixer,
            rate,
            held: Box::new(Closing {
                closed: Arc::clone(&self.closed),
                done,
            }),
        })
    }
}

impl Probe {
    fn heard(&self) -> Vec<f32> {
        self.heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn closes(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.closed.load(Ordering::SeqCst) < count {
            assert!(Instant::now() < deadline, "the device stays open");
            thread::sleep(Duration::from_millis(1));
        }
    }
}

#[derive(Clone, Default)]
struct Recorded(Rc<RefCell<Vec<String>>>);

impl Streams for Recorded {
    fn out(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }

    fn err(&mut self, text: &str) {
        self.0.borrow_mut().push(format!("err: {text}"));
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        self.0.borrow_mut().push(format!("print: {request}"));
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

struct Rig {
    isolate: DesktopIsolate,
    woken: mpsc::Receiver<()>,
    probe: Arc<Probe>,
    _market: TempDir,
}

fn allowed() -> Grant {
    Grant {
        audio: true,
        ..Grant::default()
    }
}

fn rigged(grant: Grant, probe: Probe, source: &str) -> Rig {
    let market = tempfile::tempdir().expect("a temporary directory");
    fs::write(market.path().join("index.ts"), format!("{PRELUDE}{source}"))
        .expect("the entry is written");
    let (wake, woken) = mpsc::channel();
    let probe = Arc::new(probe);
    let isolate = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .sounding(Arc::clone(&probe) as Speakers)
        .start(&Plugin {
            marketplace: market.path().to_path_buf(),
            entry: String::from("index.ts"),
            grant,
            ..Plugin::default()
        })
        .expect("the plugin starts");
    Rig {
        isolate,
        woken,
        probe,
        _market: market,
    }
}

fn invocation() -> Invocation {
    Invocation {
        args: Vec::new(),
        cwd: String::from("/"),
        terminal: Terminal::default(),
    }
}

impl Rig {
    fn command(&mut self) -> Value {
        let recorded = Recorded::default();
        let ending = self
            .isolate
            .command(&invocation(), Box::new(recorded.clone()))
            .expect("the command runs");
        assert_eq!(ending, Ending::Status(0));
        let lines = recorded.0.borrow().clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        serde_json::from_str(&lines[0]).expect("JSON")
    }

    fn key(&mut self, key: &str) -> Result<Reply, tx_plugin::Failure> {
        let reply = self
            .isolate
            .call(Offer::Screen, "key", &[json!({ "key": key })])?;
        if reply == Reply::Waiting {
            self.woken.recv().expect("a capability completes");
            assert_eq!(self.isolate.resume(), Ok(true));
        }
        Ok(reply)
    }
}

fn body(source: &str) -> String {
    format!(
        "tx.command(async (invocation) => {{\n  const outcome = await (async () => {{\n{source}\n  }})().then((ok) => ({{ ok }}), (error) => ({{ error: `${{error.name}}: ${{error.message}}` }}));\n  invocation.out(JSON.stringify(outcome));\n  return 0;\n}});\n"
    )
}

fn ran_with(grant: Grant, probe: Probe, source: &str) -> (Value, Arc<Probe>) {
    let mut rig = rigged(grant, probe, &body(source));
    (rig.command(), Arc::clone(&rig.probe))
}

fn ran(source: &str) -> (Value, Arc<Probe>) {
    ran_with(allowed(), Probe::default(), source)
}

#[test]
fn whole_data_plays_and_ends() {
    let (outcome, probe) = ran(r"
    const played = await tx.audio.play({ ...stream, data: pcm([16384, -16384, 8192]) });
    const waited = played.wait();
    return { ended: await waited, same: played.wait() === waited, frozen: Object.isFrozen(played), late: await settled(played.write(pcm([1]))) };
");
    assert_eq!(
        outcome,
        json!({ "ok": {
            "ended": "ended",
            "same": true,
            "frozen": true,
            "late": "Error: tx.audio failed: the playback has ended",
        } })
    );
    assert_eq!(probe.heard(), [0.5, -0.5, 0.25]);
    probe.closes(1);
}

#[test]
fn a_wav_written_in_pieces_plays_samples_split_between_writes() {
    let (outcome, probe) = ran(r#"
    const played = await tx.audio.play({ format: "wav" });
    const file = new Uint8Array([...header(), ...pcm([16384, -8192, 4096])]);
    const written = [];
    for (const [start, end] of [[0, 3], [3, 44], [44, 47], [47, 47], [47, 50]]) {
      written.push(await settled(played.write(file.slice(start, end))));
    }
    played.close();
    played.close();
    const closed = await settled(played.write(pcm([1])));
    return { written, closed, ended: await played.wait() };
"#);
    assert_eq!(
        outcome,
        json!({ "ok": {
            "written": ["resolved", "resolved", "resolved", "resolved", "resolved"],
            "closed": "Error: tx.audio failed: the input of the playback is closed",
            "ended": "ended",
        } })
    );
    assert_eq!(probe.heard(), [0.5, -0.25, 0.125]);
}

#[test]
fn a_stop_ends_the_playback_at_once() {
    let (outcome, probe) = ran(r"
    const played = await tx.audio.play(stream);
    await played.write(pcm(new Array(80000).fill(16384)));
    played.stop();
    played.stop();
    const stopped = await played.wait();
    played.close();
    return { stopped, after: await settled(played.write(pcm([1]))) };
");
    assert_eq!(
        outcome,
        json!({ "ok": {
            "stopped": "stopped",
            "after": "Error: tx.audio failed: the playback has ended",
        } })
    );
    probe.closes(1);
    assert!(probe.heard().len() < 80_000);
}

#[test]
fn data_tx_cannot_decode_rejects() {
    let (outcome, _) = ran(r#"
    const whole = await settled(tx.audio.play({ format: "wav", data: new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]) }));
    const short = await settled(tx.audio.play({ format: "wav", data: new Uint8Array([1, 2, 3]) }));
    const truncated = await settled(tx.audio.play({ format: "wav", data: header().slice(0, 40) }));
    const partial = await settled(tx.audio.play({ ...stream, data: new Uint8Array([1, 2, 3]) }));
    const played = await tx.audio.play({ format: "wav" });
    const foreign = await settled(played.write(new Uint8Array([82, 73, 70, 88, 0, 0, 0, 0, 87, 65, 86, 69])));
    const streamed = await tx.audio.play(stream);
    await streamed.write(new Uint8Array([1, 2, 3]));
    streamed.close();
    return { whole, short, truncated, partial, header: foreign, after: await settled(played.write(pcm([1]))), waited: await played.wait(), ending: await streamed.wait() };
"#);
    let refused = "Error: tx.audio failed: the data does not begin as a RIFF WAVE file";
    assert_eq!(
        outcome,
        json!({ "ok": {
            "whole": refused,
            "short": "Error: tx.audio failed: the WAV data ends before its samples begin",
            "truncated": "Error: tx.audio failed: the WAV data ends before its samples begin",
            "partial": "Error: tx.audio failed: the data ends part-way through a frame",
            "header": refused,
            "after": "Error: tx.audio failed: the playback has ended",
            "waited": "stopped",
            "ending": "stopped",
        } })
    );
}

#[test]
fn a_malformed_request_or_write_rejects_with_a_type_error() {
    let (outcome, _) = ran(r#"
    const play = tx.audio.play as (request: unknown) => Promise<Playback>;
    const requests = [
      5,
      null,
      {},
      { format: "mp3" },
      { format: "wav", rate: 8000 },
      { format: "wav", [Symbol("tag")]: 1 },
      { format: "wav", data: [1, 2] },
      { ...stream, encoding: "u8" },
      { ...stream, rate: 999 },
      { ...stream, rate: 384001 },
      { ...stream, rate: 8000.5 },
      { ...stream, rate: "8000" },
      { ...stream, channels: 0 },
      { ...stream, channels: 9 },
      { ...stream, volume: 1 },
      { get format(): string { throw new Error("getter"); } },
    ];
    const refused = await Promise.all(requests.map((request) => settled(play(request))));
    const played = await tx.audio.play(stream);
    const write = played.write as (data: unknown) => Promise<void>;
    const writes = await Promise.all([5, "text", [1], undefined].map((data) => settled(write(data))));
    played.stop();
    const late = await settled(write("text"));
    await played.wait();
    return { refused, writes, late, lateTyped: await settled(write("text")) };
"#);
    let rate = "TypeError: tx.audio.play expects request.rate to be a whole number of samples a second from 1000 to 384000";
    let channels =
        "TypeError: tx.audio.play expects request.channels to be a whole number from 1 to 8";
    let write = "TypeError: tx.audio expects write to be given a Uint8Array";
    assert_eq!(
        outcome,
        json!({ "ok": {
            "refused": [
                "TypeError: tx.audio.play expects a request object",
                "TypeError: tx.audio.play expects a request object",
                "TypeError: tx.audio.play expects request.format to be \"wav\" or \"pcm\"",
                "TypeError: tx.audio.play expects request.format to be \"wav\" or \"pcm\"",
                "TypeError: tx.audio.play takes no request.rate for the wav format",
                "TypeError: tx.audio.play takes no request.Symbol(tag) for the wav format",
                "TypeError: tx.audio.play expects request.data to be a Uint8Array",
                "TypeError: tx.audio.play expects request.encoding to be \"s16le\" or \"f32le\"",
                rate,
                rate,
                rate,
                rate,
                channels,
                channels,
                "TypeError: tx.audio.play takes no request.volume for the pcm format",
                "Error: getter",
            ],
            "writes": [write, write, write, write],
            "late": write,
            "lateTyped": write,
        } })
    );
}

#[test]
fn audio_is_refused_unless_declared_and_approved() {
    let source = r"
    return await settled(tx.audio.play({ format: 'wav' }));
";
    let (outcome, probe) = ran_with(Grant::default(), Probe::default(), source);
    assert_eq!(
        outcome,
        json!({ "ok": "Error: tx.audio is refused: the plugin has not declared the audio capability, or it was not approved" })
    );
    assert_eq!(probe.opened.load(Ordering::SeqCst), 0);
}

#[test]
fn play_rejects_when_no_output_device_can_be_opened() {
    let probe = Probe {
        refusal: Some(String::from("no default output device")),
        ..Probe::default()
    };
    let (outcome, _) = ran_with(
        allowed(),
        probe,
        "    return await settled(tx.audio.play({ format: 'wav' }));",
    );
    assert_eq!(
        outcome,
        json!({ "ok": "Error: tx.audio could not open an output device: no default output device" })
    );
}

#[test]
fn a_playback_ends_with_the_command_that_started_it() {
    let mut rig = rigged(
        allowed(),
        Probe::default(),
        r#"
tx.command(async (invocation) => {
  const played = await tx.audio.play(stream);
  await played.write(pcm([16384]));
  invocation.out(JSON.stringify("started"));
  return 0;
});
"#,
    );
    assert_eq!(rig.command(), json!("started"));
    rig.probe.closes(1);
}

const SCREEN: &str = r#"
let held: Playback | undefined;
let seen = "";
tx.mount({
  view: () => ({ type: "text", text: seen }),
  key: async (key: { key: string }) => {
    if (key.key === "fail") throw new Error("failed on purpose");
    if (key.key === "check" && held !== undefined) {
      const written = await settled(held.write(pcm([1])));
      seen = JSON.stringify({ written, waited: await held.wait() });
      return;
    }
    held = await tx.audio.play(stream);
    await held.write(pcm([16384]));
  },
});
tx.command(async (invocation) => {
  held = await tx.audio.play(stream);
  invocation.open();
  return 0;
});
"#;

#[test]
fn a_playback_ends_when_its_plugin_is_unloaded() {
    let mut rig = rigged(allowed(), Probe::default(), SCREEN);
    assert_eq!(rig.key("play"), Ok(Reply::Waiting));
    assert_eq!(rig.probe.closed.load(Ordering::SeqCst), 0);
    let Rig { isolate, probe, .. } = rig;
    drop(isolate);
    probe.closes(1);
}

#[test]
fn a_playback_ends_when_its_plugin_fails() {
    let mut rig = rigged(allowed(), Probe::default(), SCREEN);
    assert_eq!(rig.key("play"), Ok(Reply::Waiting));
    assert_eq!(rig.probe.closed.load(Ordering::SeqCst), 0);
    assert!(rig.key("fail").is_err());
    rig.probe.closes(1);
}

#[test]
fn a_playback_a_command_hands_to_its_screen_is_stopped_and_still_answers() {
    let mut rig = rigged(allowed(), Probe::default(), SCREEN);
    let ending = rig
        .isolate
        .command(&invocation(), Box::new(Recorded::default()));
    assert_eq!(ending, Ok(Ending::Open(Vec::new())));
    rig.probe.closes(1);
    assert_eq!(
        rig.isolate
            .call(Offer::Screen, "key", &[json!({ "key": "check" })]),
        Ok(Reply::Waiting)
    );
    let viewed = (0..100).find_map(|_| {
        rig.woken
            .recv_timeout(Duration::from_secs(10))
            .expect("a capability completes");
        assert!(rig.isolate.resume().is_ok());
        let view = rig.isolate.call(Offer::Screen, "view", &[]);
        let Ok(Reply::Value(view)) = view else {
            panic!("the screen is viewed: {view:?}");
        };
        let text = view["text"].as_str().unwrap_or_default().to_owned();
        (!text.is_empty()).then(|| serde_json::from_str::<Value>(&text).expect("JSON"))
    });
    assert_eq!(
        viewed,
        Some(json!({
            "written": "Error: tx.audio failed: the playback has ended",
            "waited": "stopped",
        }))
    );
}

#[test]
fn data_is_taken_from_a_uint8array_by_what_it_is_not_by_its_prototype() {
    let (outcome, probe) = ran(r"
    const play = tx.audio.play as (request: unknown) => Promise<Playback>;
    const iterated = (): unknown => Object.defineProperty(Object.create(Uint8Array.prototype), Symbol.iterator, { value: () => [7][Symbol.iterator]() });
    const reprototyped = (values: number[]): Uint8Array => Object.setPrototypeOf(pcm(values), null);
    const forged = await settled(play({ ...stream, data: iterated() }));
    const whole = await play({ ...stream, data: reprototyped([16384]) });
    await whole.wait();
    const played = await tx.audio.play(stream);
    const write = played.write as (data: unknown) => Promise<void>;
    const written = [await settled(write(iterated())), await settled(write(reprototyped([-16384])))];
    played.close();
    return { forged, written, ended: await played.wait() };
");
    assert_eq!(
        outcome,
        json!({ "ok": {
            "forged": "TypeError: tx.audio.play expects request.data to be a Uint8Array",
            "written": ["TypeError: tx.audio expects write to be given a Uint8Array", "resolved"],
            "ended": "ended",
        } })
    );
    assert_eq!(probe.heard(), [0.5, -0.5]);
}

#[test]
fn whole_data_as_large_as_the_audio_bound_reaches_the_host() {
    let (outcome, probe) = ran(&format!(
        r#"
    const data = new Uint8Array({AUDIO_BOUND});
    data.set(header());
    new DataView(data.buffer).setUint32(40, {AUDIO_BOUND} - 44, true);
    const played = await tx.audio.play({{ format: "wav", data }});
    played.stop();
    return await played.wait();
"#
    ));
    assert_eq!(outcome, json!({ "ok": "stopped" }));
    probe.closes(1);
}

#[test]
fn a_write_as_large_as_the_audio_bound_reaches_the_host() {
    let (outcome, probe) = ran(&format!(
        r#"
    const data = new Uint8Array({AUDIO_BOUND});
    data.set(header());
    const played = await tx.audio.play({{ format: "wav" }});
    const written = await settled(played.write(data));
    const rest = await settled(played.write(new Uint8Array(44)));
    const over = await settled(played.write(new Uint8Array(0)));
    played.stop();
    return {{ written, rest, over, waited: await played.wait() }};
"#
    ));
    assert_eq!(
        outcome,
        json!({ "ok": {
            "written": "resolved",
            "rest": "resolved",
            "over": format!("Error: tx.audio failed: more than {AUDIO_BOUND} bytes written to the playback are waiting to be played"),
            "waited": "stopped",
        } })
    );
    probe.closes(1);
}

#[test]
fn data_changed_while_the_request_is_checked_reaches_the_host_changed() {
    let (outcome, probe) = ran(r#"
    const data = pcm([16384, 16384]);
    const played = await tx.audio.play({ format: "pcm", encoding: "s16le", get rate() { data.set(pcm([-16384, 8192])); return 8000; }, channels: 1, data });
    return await played.wait();
"#);
    assert_eq!(outcome, json!({ "ok": "ended" }));
    assert_eq!(probe.heard(), [-0.5, 0.25]);
}
