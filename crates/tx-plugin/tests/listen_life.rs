use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Clock, Desktop, Ending, Engine, Failure, Grant, Halted, Handle, Identity, Invocation, Isolate,
    Limits, Offer, Origins, Plugin, Reply, Routed, Signal, Stopping, Streams, block_on,
};

const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Still(AtomicU64);

impl Clock for Still {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

struct World {
    directory: TempDir,
    stopping: Arc<Stopping>,
    lines: Arc<Mutex<Vec<String>>>,
    routed: Routed<Desktop>,
    woken: mpsc::Receiver<()>,
}

fn world() -> World {
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = Arc::clone(&lines);
    let clock = Arc::new(Still::default());
    let stopping = Arc::new(Stopping::new(
        clock.clone(),
        Box::new(move |line| heard.lock().expect("the lines").push(line.to_owned())),
    ));
    let (wake, woken) = mpsc::channel();
    let signal = Arc::new(Signal::default());
    let raised = Arc::clone(&signal);
    let desktop = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                raised.raise();
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .timing(clock)
        .stopping(Arc::clone(&stopping));
    let routed = Routed::new(desktop)
        .halting(Arc::clone(&stopping))
        .notifying(Arc::new(|| ()), signal);
    World {
        directory: tempfile::tempdir().expect("a temporary directory"),
        stopping,
        lines,
        routed,
        woken,
    }
}

impl World {
    fn plugin(&self, name: &str, source: &str) -> Plugin {
        fs::write(self.directory.path().join(format!("{name}.ts")), source)
            .expect("the module is written");
        Plugin {
            identity: Identity {
                marketplace: String::from("tools"),
                plugin: name.to_owned(),
            },
            marketplace: self.directory.path().to_path_buf(),
            entry: Some(format!("{name}.ts")),
            grant: Grant {
                listen: Origins::Any,
                ..Grant::default()
            },
            ..Plugin::default()
        }
    }

    fn start(&self, plugin: &Plugin) -> Handle<Desktop> {
        block_on(self.routed.start(plugin)).expect("the plugin starts")
    }

    fn woken(&self) {
        self.woken
            .recv_timeout(PATIENCE)
            .expect("a delivery arrives");
    }

    fn until(&self, handle: &mut Handle<Desktop>, text: &str) {
        while shown(handle) != text {
            self.woken();
            block_on(handle.resume()).expect("the deliveries are taken");
        }
    }

    fn settle(&self) -> Halted {
        loop {
            match block_on(self.routed.halt(None)) {
                Halted::Waiting(_) => self.woken(),
                other => return other,
            }
        }
    }
}

fn press(handle: &mut Handle<Desktop>, key: &str) {
    block_on(handle.call(Offer::Screen, "key", &[json!({ "key": key })]))
        .expect("the key is taken");
}

fn shown(handle: &mut Handle<Desktop>) -> String {
    let size = json!({ "columns": 80, "rows": 24 });
    let Ok(Reply::Value(node)) = block_on(handle.call(Offer::Screen, "view", &[size])) else {
        panic!("the view answers");
    };
    node["text"].as_str().expect("a text node").to_owned()
}

fn sent(address: &str, path: &str) -> TcpStream {
    let mut stream = TcpStream::connect(address).expect("the listener accepts");
    stream
        .set_read_timeout(Some(PATIENCE))
        .expect("a read timeout");
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nhost: a\r\nconnection: close\r\n\r\n").as_bytes(),
        )
        .expect("the request is sent");
    stream
}

fn rest(mut stream: &TcpStream) -> String {
    let mut bytes = Vec::new();
    drop(stream.read_to_end(&mut bytes));
    let text = String::from_utf8(bytes).expect("text");
    text.split_once("\r\n\r\n")
        .map_or(String::new(), |(_, body)| body.to_owned())
}

const SCREEN: &str = r#"
let text = "";
let finish = (_: string): void => undefined;
const listener = await tx.listen({
  address: "ADDRESS",
  answer: (request) => {
    text = request.url;
    if (request.url === "/large") return { body: new Uint8Array(200000).fill(120) };
    if (request.url === "/slow") return new Promise((resolve) => { finish = (body) => resolve({ body }); });
    return { body: request.url };
  },
});
text = listener.address;
let opening = Promise.resolve<unknown>(undefined);
tx.mount({
  view: () => ({ type: "text", text }),
  key: () => { opening = tx.listen({ address: "127.0.0.1:0", answer: () => ({}) }); },
});
"#;

fn screen(address: &str, handler: &str) -> String {
    format!("{}{handler}", SCREEN.replace("ADDRESS", address))
}

#[test]
fn a_screen_is_asked_for_a_new_description_after_a_request_but_not_for_bytes_taken() {
    let world = world();
    let mut handle = world.start(&world.plugin("hooks", &screen("127.0.0.1:0", "")));
    let address = shown(&mut handle);
    let client = sent(&address, "/large");
    let reading = thread::spawn(move || rest(&client));
    let mut redrawn = 0;
    while redrawn < 2 {
        world.woken();
        if block_on(handle.resume()).expect("the deliveries are taken") {
            redrawn += 1;
        }
    }
    assert_eq!(shown(&mut handle), "/large");
    assert_eq!(
        reading.join().expect("the answer is read"),
        "x".repeat(200_000)
    );
}

fn described(isolate: &mut impl Isolate) -> String {
    let size = json!({ "columns": 80, "rows": 24 });
    let Ok(Reply::Value(node)) = block_on(isolate.call(Offer::Screen, "view", &[size])) else {
        panic!("the view answers");
    };
    node["text"].as_str().expect("a text node").to_owned()
}

#[test]
fn a_body_taken_whole_finishes_when_the_answer_is_sent_while_the_screen_is_drawn() {
    let world = world();
    let plugin = world.plugin(
        "hooks",
        r#"
let text = "";
let finish = (): void => undefined;
const listener = await tx.listen({
  address: "127.0.0.1:0",
  answer: async ({ url, body, wait }) => {
    if (url === "/finish") { finish(); return {}; }
    const first = await body.next();
    void wait().then(() => body.next()).then(
      (step) => { text = `done: ${step.done}`; },
      (error) => { text = error.message; },
    );
    const finished = new Promise<void>((resolve) => { finish = resolve; });
    text = first.value?.text ?? "nothing";
    await finished;
    return {};
  },
});
text = listener.address;
tx.mount({ view: () => ({ type: "text", text }) });
"#,
    );
    let (wake, woken) = mpsc::channel();
    let mut isolate = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .start(&plugin)
        .expect("the plugin starts");
    let arrived = || woken.recv_timeout(PATIENCE).expect("a delivery arrives");
    arrived();
    let address = described(&mut isolate);
    let mut client = TcpStream::connect(&address).expect("the listener accepts");
    client
        .write_all(b"POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n2\r\nok\r\n")
        .expect("the body begins");
    for _ in 0..2 {
        arrived();
        isolate.resume().expect("the deliveries are taken");
    }
    assert_eq!(described(&mut isolate), "ok");
    isolate.hold(true);
    client.write_all(b"0\r\n\r\n").expect("the body ends");
    arrived();
    isolate.resume().expect("the deliveries are taken");
    let _finishing = sent(&address, "/finish");
    while described(&mut isolate) == "ok" {
        arrived();
        isolate.resume().expect("the deliveries are taken");
    }
    assert_eq!(described(&mut isolate), "done: true");
}

#[test]
fn a_plugin_being_stopped_accepts_nothing_more_and_finishes_what_is_in_progress() {
    let world = world();
    let source = screen(
        "127.0.0.2:0",
        r#"tx.stopping(async () => {
  const refused = await tx.listen({ address: "127.0.0.1:0", answer: () => ({}) }).catch((error) => error.message);
  finish(refused);
  await listener.wait();
});"#,
    );
    let mut handle = world.start(&world.plugin("hooks", &source));
    let address = shown(&mut handle);
    let slow = sent(&address, "/slow");
    world.until(&mut handle, "/slow");
    let unread = sent(&address, "/unread");
    world.woken();
    world.stopping.quit(None);
    assert_eq!(world.settle(), Halted::Quit);
    assert_eq!(
        rest(&slow),
        "tx.listen is refused: tx is stopping the plugin"
    );
    assert_eq!(rest(&unread), "");
    assert!(TcpStream::connect(&address).is_err());
    assert_eq!(
        *world.lines.lock().expect("the lines"),
        Vec::<String>::new()
    );
}

#[test]
fn a_listener_still_being_opened_when_the_stop_is_asked_for_is_refused() {
    let world = world();
    let source = screen(
        "127.0.0.1:0",
        r#"tx.stopping(async () => { await opening; throw new Error("opened"); });"#,
    );
    let mut handle = world.start(&world.plugin("hooks", &source));
    press(&mut handle, "a");
    world.stopping.quit(None);
    assert_eq!(world.settle(), Halted::Quit);
    let lines = world.lines.lock().expect("the lines").clone();
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].ends_with("Error: tx.listen is refused: tx is stopping the plugin"),
        "{lines:?}"
    );
}

#[test]
fn a_reload_frees_the_address_before_the_plugin_starts_afresh() {
    let world = world();
    let mut handle = world.start(&world.plugin("hooks", &screen("127.0.0.1:0", "")));
    let address = shown(&mut handle);
    for _ in 0..3 {
        let slow = sent(&address, "/slow");
        world.until(&mut handle, "/slow");
        let plugin = world.plugin("hooks", &screen(&address, ""));
        assert!(world.stopping.reload(&plugin));
        assert_eq!(world.settle(), Halted::Reload(plugin.identity.clone()));
        assert_eq!(rest(&slow), "");
        handle = block_on(world.routed.reload(&plugin)).expect("the address is free");
        assert_eq!(shown(&mut handle), address);
    }
    let client = sent(&address, "/again");
    let reading = thread::spawn(move || rest(&client));
    while !reading.is_finished() {
        block_on(handle.resume()).expect("the deliveries are taken");
        thread::yield_now();
    }
    assert_eq!(reading.join().expect("the answer is read"), "/again");
}

struct Told(mpsc::Sender<String>);

impl Streams for Told {
    fn out(&mut self, text: &str) {
        drop(self.0.send(text.to_owned()));
    }

    fn err(&mut self, _: &str) {}

    fn print(&mut self, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

#[test]
fn a_provider_listens_beside_a_command_and_starts_again_after_it_failed() {
    let (tell, told) = mpsc::channel();
    let running = thread::spawn(move || -> Result<Ending, Failure> {
        let world = world();
        let hooks = Plugin {
            provides: true,
            ..world.plugin(
                "hooks",
                r#"
let count = 0;
tx.provide({ open: async () => {
  const listener = await tx.listen({ address: "127.0.0.1:0", answer: (request) => {
    if (request.url === "/stray") void Promise.reject(new Error("nobody waits"));
    count += 1;
    return { body: String(count) };
  } });
  return listener.address;
} });"#,
            )
        };
        let mut server = world.plugin(
            "server",
            r#"
const hooks = tx.use<{ open: () => Promise<string> }>("hooks");
tx.command(async (invocation) => {
  const listener = await tx.listen({ address: "127.0.0.1:0", answer: async (request) => {
    if (request.url === "/close") listener.close();
    return { body: request.url === "/open" ? await hooks.open() : "" };
  } });
  invocation.out(listener.address);
  await listener.wait();
});"#,
        );
        server.grant.uses = vec![String::from("hooks")];
        server.uses.insert(String::from("hooks"), Arc::new(hooks));
        world
            .start(&server)
            .command(&Invocation::default(), Box::new(Told(tell)))
    });
    let own = told.recv_timeout(PATIENCE).expect("an address");
    let first = rest(&sent(&own, "/open"));
    assert_eq!(rest(&sent(&first, "/")), "1");
    assert_eq!(rest(&sent(&first, "/")), "2");
    assert_eq!(rest(&sent(&first, "/stray")), "");
    let second = rest(&sent(&own, "/open"));
    assert_eq!(rest(&sent(&second, "/")), "1");
    assert_eq!(rest(&sent(&own, "/close")), "");
    assert_eq!(
        running.join().expect("the command's thread ends"),
        Ok(Ending::Status(0))
    );
}

#[test]
fn a_command_that_opens_its_screen_ends_its_listeners_and_every_wait_settles() {
    let market = tempfile::tempdir().expect("a temporary directory");
    fs::write(
        market.path().join("index.ts"),
        r#"
const seen: string[] = [];
tx.mount({ view: () => ({ type: "text", text: JSON.stringify(seen) }) });
tx.command(async (invocation) => {
  let late: Promise<unknown> | undefined;
  const listener = await tx.listen({ address: "127.0.0.1:0", answer: (request) => {
    if (request.url === "/fails") throw new Error("on standard error");
    void request.wait().then((how) => { seen.push(how); });
    late = tx.listen({ address: "127.0.0.1:0", answer: () => ({}) }).catch((error) => { seen.push(error.message); });
    invocation.open([]);
    return new Promise(() => undefined);
  } });
  void listener.wait().then(() => { seen.push("closed"); });
  invocation.out(listener.address);
  await new Promise(() => undefined);
});"#,
    )
    .expect("the entry is written");
    let (wake, woken) = mpsc::channel();
    let mut isolate = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .start(&Plugin {
            marketplace: market.path().to_path_buf(),
            entry: Some(String::from("index.ts")),
            grant: Grant {
                listen: Origins::Any,
                ..Grant::default()
            },
            ..Plugin::default()
        })
        .expect("the plugin starts");
    let (tell, told) = mpsc::channel::<String>();
    let client = thread::spawn(move || {
        let address = told.recv_timeout(PATIENCE).expect("an address");
        [rest(&sent(&address, "/fails")), rest(&sent(&address, "/"))]
    });
    let ending = isolate.command(&Invocation::default(), Box::new(Told(tell)));
    assert_eq!(ending, Ok(Ending::Open(Vec::new())));
    assert_eq!(client.join().expect("the client ends"), ["", ""]);
    let size = json!({ "columns": 80, "rows": 24 });
    let mut seen = Vec::<String>::new();
    while seen.len() < 3 {
        isolate.resume().expect("the deliveries are taken");
        let Ok(Reply::Value(node)) =
            isolate.call(Offer::Screen, "view", std::slice::from_ref(&size))
        else {
            panic!("the view answers");
        };
        let text = node["text"].as_str().expect("a text node");
        seen = serde_json::from_str(text).expect("JSON");
        if seen.len() < 3 {
            woken.recv_timeout(PATIENCE).expect("a delivery arrives");
        }
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "closed",
            "left",
            "tx.listen failed: what opened the listener has ended"
        ]
    );
}
