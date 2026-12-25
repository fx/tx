use std::{
    cell::RefCell,
    fs,
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    iter,
    net::{TcpListener, TcpStream},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    CHUNK_BOUND, Clock, Desktop, DesktopIsolate, Ending, Engine, Grant, HELD_BOUND, HELD_CHUNKS,
    HOPS, Invocation, Isolate, Limits, Notify, Offer, Origins, Plugin, Reply, Routed, Streams,
    Terminal, block_on,
};

const SOURCE: &str = r#"
let current: any;
const results: Record<string, unknown> = {};
const step = (s: any): unknown => s.done ? { done: true } : { text: s.value.text, bytes: Array.from(s.value.bytes) };
const word = (index: number): number =>
  0x30303030 + (index & 63) + ((index & 4032) << 2) + ((index & 258048) << 4) + ((index & 16515072) << 6);
const placed = (at: number, bytes: Uint8Array): boolean => {
  const alone = (from: number, to: number): boolean => {
    for (let index = from; index < to; index += 1) {
      const place = at + index;
      if (bytes[index] !== ((word(place >>> 2) >>> ((place & 3) * 8)) & 255)) return false;
    }
    return true;
  };
  const lead = Math.min(bytes.length, -at & 3);
  const words = new Uint32Array(bytes.slice(lead, lead + ((bytes.length - lead) & ~3)).buffer);
  const first = (at + lead) >>> 2;
  for (let index = 0; index < words.length; index += 1) {
    if (words[index] !== word(first + index)) return false;
  }
  return alone(0, lead) && alone(lead + words.length * 4, bytes.length);
};
const orders: Record<string, (order: any) => unknown> = {
  open: (order) => tx.fetch({ url: order.open, method: order.method, headers: order.headers, body: order.body, origins: order.origins, stream: true }).then((s: any) => {
    current = s;
    return { status: s.status, headers: s.headers, frozen: Object.isFrozen(s) && Object.isFrozen(s.headers) && Object.isFrozen(s.body) };
  }),
  plain: (order) => tx.fetch({ url: order.plain, stream: false }).then((r: any) => r.text),
  odd: (order) => tx.fetch({ url: order.odd, stream: order.stream }),
  next: () => current.body.next().then(step),
  close: () => { current.close(); return "closed"; },
  return: () => current.body.return().then(step),
  same: () => current.body[Symbol.asyncIterator]() === current.body,
  loop: async (order) => {
    const texts: string[] = [];
    for await (const chunk of current.body) {
      texts.push(chunk.text);
      if (texts.length === order.loop) break;
    }
    return texts;
  },
  count: async () => {
    let total = 0;
    for await (const chunk of current.body) {
      total += chunk.bytes.length;
      results.counted = total;
    }
    return total;
  },
  check: async () => {
    results.checked = 0;
    let total = 0;
    for await (const chunk of current.body) {
      if (!placed(total, chunk.bytes)) throw new Error(`the body differs after ${total} bytes`);
      total += chunk.bytes.length;
      results.checked = total;
    }
    return total;
  },
  leave: async () => {
    for await (const _ of current.body) break;
    return "left";
  },
  park: async (order) => {
    current = await tx.fetch({ url: order.park, stream: true });
    const gate: any = await tx.fetch({ url: order.gate, stream: true });
    await gate.body.next();
    return "parked";
  },
  timed: async (order) => {
    const s: any = await tx.fetch({ url: order.timed, stream: true });
    current = s;
    tx.sleep(order.ms).then(() => s.close());
    const texts: string[] = [];
    for await (const chunk of s.body) texts.push(chunk.text);
    s.close();
    return texts;
  },
  busy: async () => {
    const texts: string[] = [];
    for await (const chunk of current.body) {
      texts.push(chunk.text);
      results.busy = { ok: [...texts] };
      if (texts.length === 1) void tx.sleep(1000);
    }
    return texts;
  },
  drain: async (order) => {
    const s: any = await tx.fetch({ url: order.drain, stream: true });
    let text = "";
    for await (const chunk of s.body) text += chunk.text;
    return text;
  },
};
const run = (order: any): Promise<unknown> => {
  const name = Object.keys(order).find((key) => key in orders) ?? "";
  delete results[name];
  return new Promise((resolve) => resolve(orders[name](order))).then(
    (ok) => { results[name] = { ok }; },
    (error) => { results[name] = { error: error.message, name: error.name }; },
  );
};
tx.mount({
  view: () => ({ type: "text", text: JSON.stringify(results) }),
  key: (key: { key: string }) => {
    const order = JSON.parse(key.key);
    if (order.fail) throw new Error("failed on purpose");
    return run(order);
  },
});
tx.command(async (invocation) => {
  const order = JSON.parse(invocation.args[0]);
  await run(order);
  invocation.out(JSON.stringify(results));
  return 0;
});
"#;

const BODY: usize = 64 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(60);
const PARAMETERS: [&str; 6] = ["body", "headers", "method", "ms", "origins", "stream"];

type Trip = Box<dyn FnOnce() + Send>;

#[derive(Clone, Default)]
struct Manual {
    millis: Arc<AtomicU64>,
    trip: Arc<Mutex<Option<Trip>>>,
}

impl Manual {
    fn trip(&self, trip: impl FnOnce() + Send + 'static) {
        *self.trip.lock().expect("the trip") = Some(Box::new(trip));
    }

    fn tripped(&self) -> bool {
        self.trip.lock().expect("the trip").is_none()
    }
}

impl Clock for Manual {
    fn now(&self) -> Duration {
        let trip = self.trip.lock().expect("the trip").take();
        if let Some(trip) = trip {
            trip();
        }
        Duration::from_millis(self.millis.load(Ordering::SeqCst))
    }
}

struct Posts {
    count: Arc<AtomicU64>,
    woken: Mutex<mpsc::Receiver<()>>,
}

impl Posts {
    fn woken(&self) {
        self.woken
            .lock()
            .expect("the wakes")
            .recv_timeout(PATIENCE)
            .expect("a delivery arrives");
    }

    fn reach(&self, count: u64) {
        while self.count.load(Ordering::SeqCst) < count {
            self.woken();
        }
    }

    fn rest_at(&self, count: u64) {
        self.reach(count);
        thread::sleep(Duration::from_millis(200));
        assert_eq!(self.count.load(Ordering::SeqCst), count);
    }
}

struct Rig {
    isolate: DesktopIsolate,
    posts: Arc<Posts>,
    clock: Manual,
    notify: Notify,
    idle: usize,
    _market: TempDir,
}

impl Rig {
    fn new(grant: Grant) -> Self {
        let market = tempfile::tempdir().expect("a temporary directory");
        fs::write(market.path().join("index.ts"), SOURCE).expect("the entry is written");
        let (wake, woken) = mpsc::channel();
        let count = Arc::new(AtomicU64::new(0));
        let posted = Arc::clone(&count);
        let clock = Manual::default();
        let notify: Notify = Arc::new(move || {
            posted.fetch_add(1, Ordering::SeqCst);
            let _ = wake.send(());
        });
        let limits = Limits {
            time: PATIENCE,
            ..Limits::default()
        };
        let engine = Desktop::new("3.0.0-test", limits)
            .timing(Arc::new(clock.clone()))
            .serving(Some(Arc::clone(&notify)), Arc::new(Vec::new));
        let isolate = engine
            .start(&Plugin {
                marketplace: market.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant,
                ..Plugin::default()
            })
            .expect("the plugin starts");
        drop(engine);
        Self {
            isolate,
            posts: Arc::new(Posts {
                count,
                woken: Mutex::new(woken),
            }),
            clock,
            idle: Arc::strong_count(&notify),
            notify,
            _market: market,
        }
    }

    fn shown(&mut self) -> Value {
        let Ok(Reply::Value(described)) =
            self.isolate
                .call(Offer::Screen, "view", &[json!({"columns": 80, "rows": 24})])
        else {
            panic!("the view answers");
        };
        let text = described["text"].as_str().expect("a text node").to_owned();
        serde_json::from_str(&text).expect("JSON")
    }

    fn press(&mut self, order: &Value) {
        self.isolate
            .call(Offer::Screen, "key", &[json!({ "key": order.to_string() })])
            .expect("the key is answered");
    }

    fn result(&mut self, name: &str) -> Value {
        self.shown()[name].clone()
    }

    fn awaited(&mut self, name: &str) -> Value {
        loop {
            self.isolate.resume().expect("the deliveries are taken");
            let result = self.result(name);
            if result != Value::Null {
                return result;
            }
            self.posts.woken();
        }
    }

    fn act(&mut self, order: &Value) -> Value {
        let name = order
            .as_object()
            .and_then(|order| order.keys().find(|key| !PARAMETERS.contains(&key.as_str())))
            .expect("an order")
            .clone();
        self.press(order);
        self.awaited(&name)
    }

    fn delivered(&mut self) {
        self.posts.woken();
        self.isolate.resume().expect("the delivery is taken");
    }

    fn quiet(&self) {
        let started = Instant::now();
        let holders = iter::repeat_with(|| {
            thread::yield_now();
            Arc::strong_count(&self.notify)
        })
        .find(|holders| *holders == self.idle || started.elapsed() > PATIENCE);
        assert_eq!(holders, Some(self.idle), "a request is still under way");
    }

    fn arrived(&mut self, posts: u64) {
        self.posts.reach(posts);
        assert_eq!(self.isolate.resume(), Ok(true));
    }

    fn grown(&mut self, name: &str, past: u64) -> u64 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.delivered();
            let now = self.result(name).as_u64().expect("a count");
            if now > past {
                return now;
            }
            assert!(Instant::now() < deadline, "{name} stayed at {past}");
        }
    }

    fn command(&mut self, order: &Value) -> Value {
        let recorded = Recorded::default();
        let ending = self
            .isolate
            .command(
                &Invocation {
                    args: vec![order.to_string()],
                    cwd: String::from("/"),
                    terminal: Terminal::default(),
                },
                Box::new(recorded.clone()),
            )
            .expect("the command runs");
        assert_eq!(ending, Ending::Status(0));
        let out = recorded.0.borrow();
        serde_json::from_str(&out[0]).expect("JSON")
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

    fn print(&mut self, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

enum Say {
    Write(Vec<u8>),
    Raw(Vec<u8>),
    End,
    Hang,
    Pour,
    Steady,
}

#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Request(String),
    Stalled(usize),
    Poured,
    Closed,
}

struct Source {
    origin: String,
    say: mpsc::Sender<Say>,
    heard: mpsc::Receiver<Heard>,
}

const STREAMED: &str = "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\nx-kind: stream\r\n\r\n";

fn request(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            return head;
        }
        head.push_str(&line);
    }
}

fn chunk(bytes: &[u8]) -> Vec<u8> {
    let mut framed = format!("{:x}\r\n", bytes.len()).into_bytes();
    framed.extend_from_slice(bytes);
    framed.extend_from_slice(b"\r\n");
    framed
}

fn placed(index: usize) -> Vec<u8> {
    let first = index * CHUNK_BOUND / 4;
    (first..first + CHUNK_BOUND / 4)
        .flat_map(|word| {
            [0, 6, 12, 18].map(|shift| b'0' + u8::try_from(word >> shift & 63).expect("six bits"))
        })
        .collect()
}

fn tiny(count: usize) -> (Say, Vec<String>) {
    let mut body = placed(0);
    body.truncate(count);
    let texts = body
        .iter()
        .map(|byte| char::from(*byte).to_string())
        .collect();
    (Say::Raw(body.chunks(1).flat_map(chunk).collect()), texts)
}

fn carried(sent: usize) -> usize {
    let empty = chunk(&[]).len() + 4;
    let framed = CHUNK_BOUND + empty;
    sent / framed * CHUNK_BOUND + (sent % framed).saturating_sub(empty - 2).min(CHUNK_BOUND)
}

fn waiting(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

fn pour(mut stream: &TcpStream, hear: &mpsc::Sender<Heard>) -> bool {
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .expect("a write timeout");
    let frames = (0..BODY / CHUNK_BOUND)
        .map(|index| chunk(&placed(index)))
        .chain([b"0\r\n\r\n".to_vec()]);
    let mut sent = 0;
    for frame in frames {
        let mut rest = frame.as_slice();
        while !rest.is_empty() {
            match stream.write(rest) {
                Ok(written) => {
                    sent += written;
                    rest = &rest[written..];
                }
                Err(error) if waiting(&error) => {
                    drop(hear.send(Heard::Stalled(carried(sent))));
                }
                Err(_) => return false,
            }
        }
    }
    drop(hear.send(Heard::Poured));
    true
}

fn closed(mut stream: &TcpStream) -> bool {
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => true,
        Ok(_) => false,
        Err(error) => !waiting(&error),
    }
}

fn speak(stream: &TcpStream, said: &mpsc::Receiver<Say>, hear: &mpsc::Sender<Heard>) {
    let mut writer = stream;
    stream
        .set_read_timeout(Some(Duration::from_millis(5)))
        .expect("a read timeout");
    loop {
        let written = match said.try_recv() {
            Ok(Say::Write(bytes)) => writer.write_all(&chunk(&bytes)),
            Ok(Say::Raw(bytes)) => writer.write_all(&bytes),
            Ok(Say::End) => writer.write_all(b"0\r\n\r\n"),
            Ok(Say::Hang) | Err(mpsc::TryRecvError::Disconnected) => return,
            Ok(Say::Steady) => {
                while writer.write_all(&chunk(b"tick ")).is_ok() {
                    thread::sleep(Duration::from_millis(1));
                }
                drop(hear.send(Heard::Closed));
                return;
            }
            Ok(Say::Pour) => {
                if !pour(stream, hear) {
                    while !closed(stream) {}
                    drop(hear.send(Heard::Closed));
                    return;
                }
                Ok(())
            }
            Err(mpsc::TryRecvError::Empty) => Ok(()),
        };
        if written.is_err() || closed(stream) {
            drop(hear.send(Heard::Closed));
            return;
        }
    }
}

fn serve(heads: impl FnOnce(&str) -> Vec<String>) -> Source {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let origin = format!("http://{}", listener.local_addr().expect("an address"));
    let heads = heads(&origin);
    let (say, said) = mpsc::channel();
    let (hear, heard) = mpsc::channel();
    thread::spawn(move || {
        let last = heads.len() - 1;
        for (index, head) in heads.into_iter().enumerate() {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            drop(hear.send(Heard::Request(request(&stream))));
            drop(stream.write_all(head.as_bytes()));
            if index == last {
                speak(&stream, &said, &hear);
            }
        }
    });
    Source { origin, say, heard }
}

fn streaming() -> Source {
    serve(|_| vec![STREAMED.to_owned()])
}

impl Source {
    fn url(&self) -> String {
        format!("{}/stream", self.origin)
    }

    fn say(&self, say: Say) {
        self.say.send(say).expect("the source listens");
    }

    fn write(&self, bytes: &[u8]) {
        self.say(Say::Write(bytes.to_vec()));
    }

    fn heard(&self) -> Heard {
        self.heard
            .recv_timeout(PATIENCE)
            .expect("the source hears something")
    }

    fn requested(&self) -> String {
        let Heard::Request(head) = self.heard() else {
            panic!("a request first");
        };
        head
    }

    fn held_back(&self) -> usize {
        let mut last = 0;
        loop {
            let Heard::Stalled(written) = self.heard() else {
                panic!("the server is held back");
            };
            if written == last && written > 0 {
                return written;
            }
            last = written;
        }
    }

    fn settled(&self) -> Heard {
        iter::repeat_with(|| self.heard())
            .find(|heard| !matches!(heard, Heard::Stalled(_)))
            .expect("the source hears without end")
    }

    fn closed(&self) {
        assert_eq!(self.settled(), Heard::Closed);
    }
}

fn fetching(origin: &str) -> Grant {
    Grant {
        fetch: Origins::Listed(vec![origin.to_owned()]),
        ..Grant::default()
    }
}

fn piece(text: &str) -> Value {
    json!({ "ok": { "text": text, "bytes": text.as_bytes() } })
}

fn finished() -> Value {
    json!({ "ok": { "done": true } })
}

fn opened(rig: &mut Rig, source: &Source) {
    let opened = rig.act(&json!({ "open": source.url() }));
    assert_eq!(
        opened,
        json!({ "ok": {
            "status": 200,
            "headers": { "transfer-encoding": "chunked", "x-kind": "stream" },
            "frozen": true,
        } })
    );
    assert!(source.requested().starts_with("GET /stream HTTP/1.1"));
}

#[test]
fn a_streamed_request_carries_its_method_headers_and_body() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    let order = json!({
        "open": source.url(),
        "method": "POST",
        "headers": { "x-probe": "yes" },
        "body": "hello",
    });
    assert_eq!(rig.act(&order)["ok"]["status"], json!(200));
    let head = source.requested();
    assert!(head.starts_with("POST /stream HTTP/1.1"));
    assert!(head.contains("x-probe: yes\r\n"));
    assert!(head.contains("content-length: 5\r\n"));
    source.say(Say::End);
    assert_eq!(rig.act(&json!({ "next": true })), finished());
}

#[test]
fn a_stream_resolves_at_its_headers_and_yields_each_piece_as_it_arrives() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    assert_eq!(rig.act(&json!({ "same": true })), json!({ "ok": true }));
    rig.press(&json!({ "next": true }));
    assert_eq!(rig.result("next"), Value::Null);
    source.write(b"caf\xc3");
    assert_eq!(rig.awaited("next"), piece("caf"));
    rig.press(&json!({ "next": true }));
    source.write(b"\xa9 au lait");
    assert_eq!(rig.awaited("next"), piece("é au lait"));
    source.write(b"\xf0\x9f");
    source.write(b"\x98");
    source.write(b"\x80!");
    assert_eq!(rig.act(&json!({ "next": true })), piece("\u{1f600}!"));
    source.write(b"a\xc3");
    source.say(Say::End);
    assert_eq!(rig.act(&json!({ "next": true })), piece("a"));
    assert_eq!(
        rig.act(&json!({ "next": true })),
        json!({ "ok": { "text": "\u{fffd}", "bytes": [0xc3] } })
    );
    assert_eq!(rig.act(&json!({ "next": true })), finished());
    assert_eq!(rig.act(&json!({ "next": true })), finished());
    assert_eq!(
        rig.act(&json!({ "close": true })),
        json!({ "ok": "closed" })
    );
    assert_eq!(rig.act(&json!({ "next": true })), finished());
}

#[test]
fn closing_while_a_step_waits_on_a_silent_server_drops_the_connection_at_once() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "next": true }));
    assert_eq!(rig.result("next"), Value::Null);
    assert_eq!(
        rig.act(&json!({ "close": true })),
        json!({ "ok": "closed" })
    );
    assert_eq!(rig.result("next"), finished());
    source.closed();
    assert_eq!(rig.act(&json!({ "next": true })), finished());
    assert_eq!(
        rig.act(&json!({ "close": true })),
        json!({ "ok": "closed" })
    );
    assert_eq!(rig.isolate.resume(), Ok(false));
}

#[test]
fn leaving_the_loop_or_returning_closes_the_connection() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "loop": 2 }));
    source.write(b"one");
    rig.delivered();
    source.write(b"two");
    assert_eq!(rig.awaited("loop"), json!({ "ok": ["one", "two"] }));
    source.closed();
    assert_eq!(rig.act(&json!({ "next": true })), finished());

    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    assert_eq!(rig.act(&json!({ "return": true })), finished());
    source.closed();
    assert_eq!(rig.act(&json!({ "next": true })), finished());
}

#[test]
fn closing_after_the_server_ended_discards_the_chunks_still_held() {
    for leaving in [json!({ "close": true }), json!({ "loop": 1 })] {
        let source = streaming();
        let mut rig = Rig::new(fetching(&source.origin));
        opened(&mut rig, &source);
        for (posts, piece) in [(2, "first"), (3, "second"), (4, "third")] {
            source.write(piece.as_bytes());
            rig.posts.reach(posts);
        }
        source.say(Say::End);
        rig.arrived(5);
        let left = rig.act(&leaving);
        assert_ne!(left, Value::Null);
        assert_eq!(rig.act(&json!({ "next": true })), finished());
        assert_eq!(
            rig.act(&json!({ "close": true })),
            json!({ "ok": "closed" })
        );
        assert_eq!(rig.act(&json!({ "next": true })), finished());
    }
}

#[test]
fn a_sleep_that_times_a_silent_stream_out_ends_its_loop_without_an_error() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    rig.press(&json!({ "timed": source.url(), "ms": 1000 }));
    source.requested();
    while rig.isolate.until().is_none() {
        rig.delivered();
    }
    source.write(b"early");
    rig.arrived(2);
    assert_eq!(rig.result("timed"), Value::Null);
    rig.clock.millis.store(1000, Ordering::SeqCst);
    assert_eq!(rig.isolate.resume(), Ok(true));
    assert_eq!(rig.result("timed"), json!({ "ok": ["early"] }));
    source.closed();
}

#[test]
fn a_failure_after_the_headers_rejects_the_next_step_naming_the_request() {
    let source = serve(|_| {
        vec![String::from(
            "HTTP/1.1 200 OK\r\ncontent-length: 10\r\nconnection: close\r\n\r\n",
        )]
    });
    let mut rig = Rig::new(fetching(&source.origin));
    rig.act(&json!({ "open": source.url() }));
    source.requested();
    rig.press(&json!({ "count": true }));
    source.say(Say::Raw(b"abc".to_vec()));
    while rig.result("counted") != json!(3) {
        rig.delivered();
    }
    source.say(Say::Hang);
    let failed = rig.awaited("count");
    let message = failed["error"].as_str().expect("a message");
    assert!(
        message.starts_with(&format!(
            "tx.fetch failed: the response to {} could not be read",
            source.origin.clone() + "/stream"
        )),
        "{message}"
    );
    assert_eq!(rig.act(&json!({ "next": true })), finished());
    assert_eq!(
        rig.act(&json!({ "close": true })),
        json!({ "ok": "closed" })
    );
}

#[test]
fn a_server_faster_than_the_plugin_is_held_back_and_its_whole_body_is_read() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    source.say(Say::Pour);
    assert!(source.held_back() < BODY);
    assert_eq!(rig.isolate.resume(), Ok(true));
    let most = HELD_BOUND + u64::try_from(CHUNK_BOUND).expect("a size");
    rig.press(&json!({ "check": true }));
    let mut checked = 0;
    loop {
        let now = rig.result("checked").as_u64().expect("a count");
        let held = now - checked;
        assert!(held < most, "{held} bytes were held at once");
        checked = now;
        if rig.result("check") != Value::Null {
            break;
        }
        rig.delivered();
    }
    assert_eq!(rig.result("check"), json!({ "ok": BODY }));
    assert_eq!(source.settled(), Heard::Poured);
}

#[test]
fn a_server_sending_tiny_chunks_is_read_only_while_few_enough_wait_for_the_plugin() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    let (body, texts) = tiny(4 * HELD_CHUNKS);
    source.say(body);
    source.say(Say::End);
    let full = 1 + u64::try_from(HELD_CHUNKS).expect("a count");
    rig.posts.rest_at(full);
    for (text, posts) in texts.iter().zip(full + 1..).take(3) {
        assert_eq!(rig.act(&json!({ "next": true })), piece(text));
        rig.posts.rest_at(posts);
    }
    assert_eq!(rig.act(&json!({ "loop": 0 })), json!({ "ok": texts[3..] }));
    assert_eq!(rig.act(&json!({ "next": true })), finished());
}

fn parked() -> (Source, Rig) {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    source.say(Say::Pour);
    source.held_back();
    rig.isolate.resume().expect("the deliveries are taken");
    (source, rig)
}

#[test]
fn closing_or_leaving_a_stream_whose_reading_is_paused_drops_the_connection() {
    for (leaving, left) in [
        (json!({ "close": true }), json!({ "ok": "closed" })),
        (json!({ "return": true }), finished()),
        (json!({ "leave": true }), json!({ "ok": "left" })),
    ] {
        let (source, mut rig) = parked();
        assert_eq!(rig.act(&leaving), left);
        source.closed();
        assert_eq!(rig.act(&json!({ "next": true })), finished());
    }
}

#[test]
fn a_plugin_that_fails_or_is_dropped_while_reading_is_paused_drops_the_connection() {
    let (source, mut rig) = parked();
    assert!(
        rig.isolate
            .call(
                Offer::Screen,
                "key",
                &[json!({ "key": "{\"fail\": true}" })]
            )
            .is_err()
    );
    source.closed();

    let (source, rig) = parked();
    drop(rig);
    source.closed();
}

#[test]
fn a_command_that_ends_while_reading_is_paused_drops_the_connection() {
    let source = streaming();
    let gate = streaming();
    let mut rig = Rig::new(Grant {
        fetch: Origins::Listed(vec![source.origin.clone(), gate.origin.clone()]),
        ..Grant::default()
    });
    let order = json!({ "park": source.url(), "gate": gate.url() });
    let watching = thread::spawn(move || {
        source.say(Say::Pour);
        source.requested();
        source.held_back();
        gate.say(Say::End);
        source
    });
    assert_eq!(rig.command(&order), json!({ "park": { "ok": "parked" } }));
    let source = watching.join().expect("the server is held back");
    source.closed();
}

#[test]
fn a_reload_while_reading_is_paused_drops_the_connection() {
    let source = streaming();
    let market = tempfile::tempdir().expect("a temporary directory");
    fs::write(market.path().join("index.ts"), SOURCE).expect("the entry is written");
    let plugin = Plugin {
        marketplace: market.path().to_path_buf(),
        entry: Some(String::from("index.ts")),
        grant: fetching(&source.origin),
        ..Plugin::default()
    };
    let routed = Routed::new(Desktop::new("3.0.0-test", Limits::default()));
    let mut before = block_on(routed.start(&plugin)).expect("the plugin starts");
    let order = json!({ "key": json!({ "open": source.url() }).to_string() });
    block_on(before.call(Offer::Screen, "key", &[order])).expect("the key is answered");
    source.requested();
    source.say(Say::Pour);
    source.held_back();
    let mut after = block_on(routed.reload(&plugin)).expect("the plugin is reloaded");
    source.closed();
    let size = json!({"columns": 80, "rows": 24});
    assert_eq!(
        block_on(after.call(Offer::Screen, "view", &[size])),
        Ok(Reply::Value(json!({ "type": "text", "text": "{}" })))
    );
    drop(before);
}

fn unread(source: &Source, failed: &Value) {
    let message = failed["error"].as_str().expect("a message");
    assert!(
        message.starts_with(&format!(
            "tx.fetch failed: the response to {} could not be read",
            source.url()
        )),
        "{message}"
    );
}

#[test]
fn a_failure_found_behind_a_chunk_not_yet_delivered_rejects_the_pending_step() {
    for held in [false, true] {
        let source = streaming();
        let mut rig = Rig::new(fetching(&source.origin));
        opened(&mut rig, &source);
        rig.press(&json!({ "next": true }));
        rig.isolate.hold(held);
        source.write(b"late");
        rig.posts.reach(2);
        source.say(Say::Hang);
        rig.posts.reach(3);
        assert_eq!(rig.isolate.resume(), Ok(!held));
        rig.isolate.hold(false);
        assert_eq!(rig.isolate.resume(), Ok(held));
        unread(&source, &rig.result("next"));
        assert_eq!(rig.act(&json!({ "next": true })), finished());
    }
}

#[test]
fn a_connection_dropped_while_reading_is_paused_discards_what_is_held_once_it_is_found() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    let (body, texts) = tiny(HELD_CHUNKS);
    source.say(body);
    let full = 1 + u64::try_from(HELD_CHUNKS).expect("a count");
    rig.arrived(full);
    source.say(Say::Hang);
    assert_eq!(
        source.heard.recv_timeout(PATIENCE),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(rig.act(&json!({ "next": true })), piece(&texts[0]));
    rig.posts.reach(full + 1);
    rig.quiet();
    rig.isolate.resume().expect("the failure is taken");
    let failed = rig.act(&json!({ "next": true }));
    unread(&source, &failed);
    assert_eq!(rig.act(&json!({ "next": true })), finished());
}

#[test]
fn a_plugin_that_reads_its_stream_takes_more_than_the_held_bound() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "count": true }));
    let block = vec![b'y'; CHUNK_BOUND];
    let blocks = usize::try_from(HELD_BOUND).expect("a size") / CHUNK_BOUND / 4;
    let mut total = 0;
    for _ in 0..6 {
        for _ in 0..blocks {
            source.write(&block);
        }
        total += blocks * CHUNK_BOUND;
        while rig.result("counted") != json!(total) {
            rig.delivered();
        }
    }
    source.say(Say::End);
    assert_eq!(rig.awaited("count"), json!({ "ok": total }));
}

#[test]
fn a_stream_is_closed_when_its_plugin_fails_is_dropped_or_its_command_ends() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "next": true }));
    assert!(
        rig.isolate
            .call(
                Offer::Screen,
                "key",
                &[json!({ "key": "{\"fail\": true}" })]
            )
            .is_err()
    );
    source.closed();

    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "next": true }));
    drop(rig);
    source.closed();

    let silent = serve(|_| vec![String::new()]);
    let mut rig = Rig::new(fetching(&silent.origin));
    rig.press(&json!({ "open": silent.url() }));
    silent.requested();
    drop(rig);
    silent.closed();

    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    let out = rig.command(&json!({ "open": source.url() }));
    assert_eq!(out["open"]["ok"]["status"], json!(200));
    source.requested();
    source.closed();
}

#[test]
fn a_command_drains_a_stream_while_it_waits() {
    let source = streaming();
    source.write(b"one ");
    source.write(b"two");
    source.say(Say::End);
    let mut rig = Rig::new(fetching(&source.origin));
    let out = rig.command(&json!({ "drain": source.url() }));
    assert_eq!(out, json!({ "drain": { "ok": "one two" } }));
}

#[test]
fn held_chunks_wait_for_the_screen_to_be_drawn() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    assert!(!rig.isolate.chunked());
    rig.press(&json!({ "next": true }));
    rig.isolate.hold(true);
    source.write(b"held");
    rig.posts.reach(2);
    assert_eq!(rig.isolate.resume(), Ok(false));
    assert_eq!(rig.result("next"), Value::Null);
    assert!(!rig.isolate.chunked());
    rig.isolate.hold(false);
    assert_eq!(block_on(Isolate::resume(&mut rig.isolate)), Ok(true));
    assert_eq!(rig.result("next"), piece("held"));
    assert!(rig.isolate.chunked());
    assert!(!rig.isolate.chunked());
}

#[test]
fn a_stream_is_held_to_the_declared_origins_and_their_redirects() {
    let undeclared = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    undeclared
        .set_nonblocking(true)
        .expect("a nonblocking listener");
    let elsewhere = format!("http://{}/", undeclared.local_addr().expect("an address"));
    let redirecting = serve(|_| {
        vec![format!(
            "HTTP/1.1 302 Found\r\nlocation: {elsewhere}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        )]
    });
    let mut rig = Rig::new(fetching(&redirecting.origin));
    let outside = json!({
        "error": format!(
            "tx.fetch is refused: {} is not an origin the plugin declared",
            elsewhere.trim_end_matches('/')
        ),
        "name": "Error",
    });
    assert_eq!(rig.act(&json!({ "open": redirecting.url() })), outside);
    assert_eq!(rig.act(&json!({ "open": elsewhere })), outside);
    redirecting.requested();
    assert!(undeclared.accept().is_err());

    let looping = serve(|origin| {
        vec![
            format!(
                "HTTP/1.1 307 Temporary Redirect\r\nlocation: {origin}/again\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
            HOPS + 1
        ]
    });
    let mut rig = Rig::new(fetching(&looping.origin));
    assert_eq!(
        rig.act(&json!({ "open": looping.url() })),
        json!({
            "error": format!(
                "tx.fetch failed: the request to {} was redirected more than {HOPS} times",
                looping.url()
            ),
            "name": "Error",
        })
    );

    let mut rig = Rig::new(Grant::default());
    assert_eq!(
        rig.act(&json!({ "open": "http://127.0.0.1:9/" })),
        json!({
            "error": "tx.fetch is refused: the plugin has not declared the fetch capability, or it was not approved",
            "name": "Error",
        })
    );
}

#[test]
fn a_stream_granted_any_origin_reaches_an_origin_no_list_names_and_follows_its_redirect() {
    let source = streaming();
    let target = source.url();
    let redirecting = serve(|_| {
        vec![format!(
            "HTTP/1.1 302 Found\r\nlocation: {target}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        )]
    });
    let mut rig = Rig::new(Grant {
        fetch: Origins::Any,
        ..Grant::default()
    });
    let order = json!({ "open": redirecting.url(), "headers": { "authorization": "secret" } });
    assert_eq!(rig.act(&order)["ok"]["status"], json!(200));
    assert!(redirecting.requested().starts_with("GET /stream HTTP/1.1"));
    let head = source.requested().to_ascii_lowercase();
    assert!(head.starts_with("get /stream http/1.1"), "{head}");
    for header in ["cookie", "authorization", "referer", "user-agent"] {
        assert!(!head.contains(header), "{header} in {head}");
    }
    source.say(Say::End);
    assert_eq!(rig.act(&json!({ "next": true })), finished());
    for url in ["ftp://example.com/", "https://user@api.example.com/"] {
        assert_eq!(
            rig.act(&json!({ "open": url })),
            json!({
                "error": format!(
                    "tx.fetch is refused: {url:?} is not an absolute http or https URL without credentials"
                ),
                "name": "Error",
            })
        );
    }
}

#[test]
fn a_stream_is_held_to_the_origins_given_for_it_and_so_are_its_redirects() {
    let moved = |location: &str| {
        format!(
            "HTTP/1.1 302 Found\r\nlocation: {location}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        )
    };
    let other = serve(|_| {
        let whole =
            "HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nother".to_owned();
        vec![whole.clone(), whole]
    });
    let away = other.origin.clone();
    let source = serve(|_| {
        vec![
            moved("/hop"),
            moved(&format!("{away}/refused")),
            moved(&format!("{away}/followed")),
            moved(&format!("{away}/crossed")),
            moved("/inside"),
            STREAMED.to_owned(),
        ]
    });
    let mut rig = Rig::new(Grant {
        fetch: Origins::Any,
        ..Grant::default()
    });
    let ungiven = |origin: &str| {
        json!({
            "error": format!("tx.fetch is refused: {origin} is not one of the origins given for this request"),
            "name": "Error",
        })
    };
    for origins in [json!([other.origin]), json!([])] {
        assert_eq!(
            rig.act(&json!({ "open": source.url(), "origins": origins })),
            ungiven(&source.origin)
        );
    }
    assert_eq!(
        rig.act(&json!({ "open": source.url(), "origins": [source.origin] })),
        ungiven(&other.origin)
    );
    assert_eq!(
        rig.act(&json!({ "open": source.url() }))["ok"]["status"],
        json!(200)
    );
    let crossing = rig.act(&json!({
        "open": source.url(),
        "origins": [source.origin, other.origin],
        "headers": { "x-api-key": "own", "authorization": "secret" },
    }));
    assert_eq!(crossing["ok"]["status"], json!(200));
    assert!(other.requested().starts_with("GET /followed "));
    let crossed = other.requested().to_ascii_lowercase();
    assert!(crossed.starts_with("get /crossed "), "{crossed}");
    assert!(crossed.contains("x-api-key: own"), "{crossed}");
    assert!(!crossed.contains("secret"), "{crossed}");
    let named = source.origin.replace("127.0.0.1", "LOCALHOST");
    let inside = rig.act(&json!({
        "open": source.url().replace("127.0.0.1", "localhost"),
        "origins": [named],
    }));
    assert_eq!(inside["ok"]["status"], json!(200));
    for path in ["stream", "hop", "stream", "stream", "stream", "inside"] {
        let arrived = source.requested();
        assert!(arrived.starts_with(&format!("GET /{path} ")), "{arrived}");
    }
    source.write(b"piece");
    assert_eq!(rig.act(&json!({ "next": true })), piece("piece"));
    source.say(Say::End);
    assert_eq!(rig.act(&json!({ "next": true })), finished());
}

#[test]
fn a_stream_request_tx_cannot_send_rejects() {
    let source = streaming();
    let mut rig = Rig::new(Grant {
        fetch: Origins::Listed(vec![
            source.origin.clone(),
            String::from("http://127.0.0.1:1"),
        ]),
        ..Grant::default()
    });
    assert_eq!(
        rig.act(&json!({ "odd": source.url(), "stream": "yes" })),
        json!({ "error": "tx.fetch expects request.stream to be a boolean", "name": "TypeError" })
    );
    assert_eq!(
        rig.act(&json!({ "open": source.url(), "method": "BAD METHOD" })),
        json!({ "error": "tx.fetch failed: \"BAD METHOD\" is not an HTTP method: invalid HTTP method", "name": "Error" })
    );
    let unreached = rig.act(&json!({ "open": "http://127.0.0.1:1/" }));
    assert!(
        unreached["error"].as_str().is_some_and(|message| message
            .starts_with("tx.fetch failed: the request to http://127.0.0.1:1/ failed")),
        "{unreached}"
    );
}

#[test]
fn a_request_whose_stream_is_false_resolves_with_the_whole_response() {
    let source = serve(|_| {
        vec![String::from(
            "HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nwhole",
        )]
    });
    let mut rig = Rig::new(fetching(&source.origin));
    assert_eq!(
        rig.act(&json!({ "plain": source.url() })),
        json!({ "ok": "whole" })
    );
}

#[test]
fn an_entry_module_reads_its_stream_to_the_end_before_it_finishes_loading() {
    let source = streaming();
    source.write(b"held ");
    source.write(b"then ");
    source.write(b"ended");
    source.say(Say::End);
    let market = tempfile::tempdir().expect("a temporary directory");
    let entry = format!(
        "const opened = await tx.fetch({{ url: {:?}, stream: true }});\nlet text = \"\";\nfor await (const chunk of opened.body) text += chunk.text;\ntx.mount({{ view: () => ({{ type: \"text\", text: JSON.stringify({{ text }}) }}) }});\n",
        source.url()
    );
    fs::write(market.path().join("index.ts"), entry).expect("the entry is written");
    let mut isolate = Desktop::new("3.0.0-test", Limits::default())
        .start(&Plugin {
            marketplace: market.path().to_path_buf(),
            entry: Some(String::from("index.ts")),
            grant: fetching(&source.origin),
            ..Plugin::default()
        })
        .expect("the plugin loads");
    let Ok(Reply::Value(described)) =
        isolate.call(Offer::Screen, "view", &[json!({"columns": 80, "rows": 24})])
    else {
        panic!("the view answers");
    };
    assert_eq!(described["text"], json!(r#"{"text":"held then ended"}"#));
}

#[test]
fn every_chunk_ready_at_a_resume_reaches_the_plugin_in_that_one_resume() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "loop": 3 }));
    rig.isolate.hold(true);
    for (posts, piece) in [(2, b"one"), (3, b"two"), (4, b"six")] {
        source.write(piece);
        rig.posts.reach(posts);
    }
    assert_eq!(rig.isolate.resume(), Ok(false));
    rig.isolate.hold(false);
    assert_eq!(rig.isolate.resume(), Ok(true));
    assert_eq!(rig.result("loop"), json!({ "ok": ["one", "two", "six"] }));
    assert_eq!(rig.isolate.resume(), Ok(false));
}

#[test]
fn a_resume_delivers_only_what_had_arrived_when_it_began() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    rig.press(&json!({ "busy": true }));
    source.write(b"first");
    rig.posts.reach(2);
    let later = source.say.clone();
    let posts = Arc::clone(&rig.posts);
    rig.clock.trip(move || {
        later
            .send(Say::Write(b"second".to_vec()))
            .expect("the source listens");
        posts.reach(3);
    });
    assert_eq!(rig.isolate.resume(), Ok(true));
    assert!(rig.clock.tripped());
    assert_eq!(rig.result("busy"), json!({ "ok": ["first"] }));
    assert_eq!(rig.isolate.resume(), Ok(true));
    assert_eq!(rig.result("busy"), json!({ "ok": ["first", "second"] }));
}

#[test]
fn keys_are_answered_and_views_drawn_between_resumes_while_a_server_writes_without_pause() {
    let source = streaming();
    let mut rig = Rig::new(fetching(&source.origin));
    opened(&mut rig, &source);
    source.say(Say::Steady);
    rig.press(&json!({ "count": true }));
    let mut counted = 0;
    for _ in 0..5 {
        assert_eq!(rig.act(&json!({ "same": true })), json!({ "ok": true }));
        counted = rig.grown("counted", counted);
    }
    assert_eq!(
        rig.act(&json!({ "close": true })),
        json!({ "ok": "closed" })
    );
    source.closed();
}
