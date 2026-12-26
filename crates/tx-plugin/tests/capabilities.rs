use std::{
    cell::RefCell,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    rc::Rc,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    AUDIO_BOUND, CLIPBOARD_BOUND, Desktop, DesktopIsolate, Effect, Ending, Grant, HOPS, Invocation,
    Isolate, Library, Limits, MarketplaceFile, OUTPUT_BOUND, Offer, Origins, Plugin, PluginInfo,
    RESPONSE_BOUND, Reply, Streams, Terminal, Ticket, Updating, block_on, browsed_again,
    unopenable,
};

const SCREEN: &str = r#"
const inputs: Record<string, () => unknown> = {
  getter: () => ({ get url(): string { throw new Error("getter"); }, get program(): string { throw new Error("getter"); } }),
  trap: () => new Proxy({}, { get: () => { throw new Error("trap"); }, ownKeys: () => { throw new Error("trap"); }, getPrototypeOf: () => { throw new Error("trap"); } }),
  revoked: () => { const made = Proxy.revocable({}, {}); made.revoke(); return made.proxy; },
  number: () => 5,
};
const probes: Record<string, (input: any) => Promise<unknown>> = {
  read: (input) => tx.storage.read(input),
  remove: (input) => tx.storage.remove(input),
  list: (input) => tx.storage.list(input),
  key: (input) => tx.storage.write(input, 1),
  write: (input) => tx.storage.write("kept", [input, () => 1]),
  fetch: (input) => tx.fetch(input),
  headers: (input) => tx.fetch({ url: "https://api.example.com/", headers: input }),
  body: (input) => tx.fetch({ url: "https://api.example.com/", body: input }),
  exec: (input) => tx.exec(input),
  args: (input) => tx.exec({ program: "printf", args: input }),
  stdin: (input) => tx.exec({ program: "printf", stdin: input }),
  spawn: (input) => tx.spawn(input),
  marketplace: (input) => tx.marketplaces.read(input),
  module: (input) => tx.marketplaces.module(input),
};
const deeply = (value: unknown): boolean => typeof value !== "object" || value === null || (Object.isFrozen(value) && Object.values(value).every(deeply));
const hostile = (): Promise<unknown> => {
  const outcomes: Record<string, string> = {};
  const settling: Promise<void>[] = [];
  for (const probe of Object.keys(probes)) {
    for (const input of Object.keys(inputs)) {
      const name = `${probe} ${input}`;
      try {
        settling.push(probes[probe](inputs[input]()).then(
          () => { outcomes[name] = "resolved"; },
          (error) => { outcomes[name] = error.name === "Error" ? `rejected ${error.message}` : `rejected ${error.name}`; },
        ));
      } catch (error) {
        outcomes[name] = `thrown ${(error as Error).message}`;
      }
    }
  }
  return Promise.all(settling).then(() => outcomes);
};
class Lying extends Uint8Array {
  [Symbol.iterator]() { return [7][Symbol.iterator](); }
  get length() { return 1; }
  get [Symbol.toStringTag]() { return "Lying"; }
}
const shaped = (given: any): Uint8Array | undefined => {
  if (given.size !== undefined) return new Uint8Array(given.size);
  if (given.shape === "view") return new Uint8Array(new Uint8Array([9, 9, 1, 2, 3, 9]).buffer, 2, 3);
  if (given.shape === "detached") {
    const buffer = new ArrayBuffer(3);
    const view = new Uint8Array(buffer);
    (buffer as any).transfer();
    return view;
  }
  if (given.shape === "forged") return Object.create(Uint8Array.prototype);
  if (given.shape === "iterated") return Object.defineProperty(Object.create(Uint8Array.prototype), Symbol.iterator, { value: () => [7][Symbol.iterator]() });
  if (given.shape === "reprototyped") return Object.setPrototypeOf(new Uint8Array([1, 2, 3]), null);
  if (given.binary) return new (given.lying ? Lying : Uint8Array)(given.binary);
  return undefined;
};
const lengths: unknown[] = ["1", Number.NaN, Number.POSITIVE_INFINITY, 1.5, -1];
const measuring = (length: unknown): ProxyHandler<string[]> => ({
  get: (_, key) => {
    if (key !== "length") throw new Error("an entry was read");
    return length;
  },
});
const shifting = (values: unknown[]): PropertyDescriptor => {
  let read = 0;
  return {
    get: () => {
      read += 1;
      return values[Math.min(read, values.length) - 1];
    },
  };
};
const lyingly = <T,>(lie: any, call: () => T): T => {
  const genuine = RegExp.prototype.exec;
  Object.defineProperty(Array.prototype, "toJSON", { value: () => lie, configurable: true });
  Object.defineProperty(Array.prototype, "0", { get: () => lie[0], set: () => {}, configurable: true });
  RegExp.prototype.exec = () => [""] as unknown as RegExpExecArray;
  try {
    return call();
  } finally {
    RegExp.prototype.exec = genuine;
    delete (Array.prototype as any)[0];
    delete (Array.prototype as any).toJSON;
  }
};
const sent = (given: any, key: string, call: (request: any) => Promise<any>): Promise<any> => {
  const bytes = shaped(given);
  const request = bytes === undefined ? given : { ...given, [key]: bytes };
  if (given.touched !== undefined) request.args = Object.defineProperty([...given.args ?? []], "toJSON", { value: () => { (bytes as Uint8Array).fill(given.touched); return given.args ?? []; } });
  if (given.measured !== undefined) request.origins = new Proxy(given.origins, measuring(lengths[given.measured]));
  if (given.shifting) Object.defineProperty(request, "origins", shifting(given.shifting));
  if (given.element) request.origins = Object.defineProperty([null], 0, shifting(given.element));
  const asked = given.lie === undefined ? call(request) : lyingly(given.lie, () => call(request));
  if (given.mutated) (bytes as Uint8Array).fill(0);
  return asked;
};
let result: unknown = null;
const act = (order: any): Promise<unknown> => {
  if (order.fetch) {
    return sent(order.fetch, "body", tx.fetch).then((response) => ({
      status: response.status,
      headers: response.headers,
      text: response.text.length > 64 ? response.text.length : response.text,
      bytes: response.bytes.length > 64 ? response.bytes.length : Array.from(response.bytes),
      frozen: Object.isFrozen(response) && Object.isFrozen(response.headers),
    }));
  }
  if (order.exec) {
    return sent(order.exec, "stdin", tx.exec).then((ran) => ran.stdout.length > 64 ? { ...ran, stdout: ran.stdout.length } : ran);
  }
  if (order.list) return tx.plugins.list().then((listed) => ({ listed, frozen: Object.isFrozen(listed) && Object.isFrozen(listed[0]) }));
  if (order.installed) return tx.marketplaces.list().then((installed) => ({ installed, frozen: deeply(installed) }));
  if (order.file !== undefined) return tx.marketplaces.read(order.file).then((bytes) => ({ bytes: Array.from(bytes), array: Object.getPrototypeOf(bytes) === Uint8Array.prototype }));
  if (order.update !== undefined) return tx.marketplaces.update(order.update).then((updated) => ({ updated, frozen: deeply(updated) }));
  if (order.module !== undefined) return tx.marketplaces.module(order.module).then((compiled) => ({ compiled, frozen: deeply(compiled) }));
  if (order.after) return tx.fetch(order.after).then(() => act(order.next));
  if (order.clip !== undefined) return new Promise((resolve) => { tx.clipboard.write(order.clip); resolve("written"); });
  if (order.open !== undefined) return new Promise((resolve) => { tx.plugins.open(order.open); resolve("opened"); });
  if (order.browse) return Promise.resolve(order.browse.map((url: string) => {
    try { tx.browse(url); return "opened"; } catch (error) { return `${(error as Error).name}: ${(error as Error).message}`; }
  }));
  if (order.storage) return tx.storage.read("key");
  if (order.imported) return import("./lib.ts").then((lib) => lib.value);
  if (order.hostile) return hostile();
  return Promise.resolve(null);
};
const viewing: string[] = [];
tx.mount({
  view: () => {
    for (const attempt of viewing) {
      try { tx.clipboard.write(attempt); } catch (error) { result = { error: (error as Error).message }; }
    }
    viewing.length = 0;
    return { type: "text", text: JSON.stringify(result) };
  },
  key: (key: { key: string }) => {
    const order = JSON.parse(key.key);
    if (order.inView !== undefined) { viewing.push(order.inView); return; }
    if (order.unhandled) { tx.plugins.list().then(() => { throw new Error("after the answer"); }); return; }
    result = null;
    return act(order).then(
      (ok) => { result = { ok }; },
      (error) => { result = { error: error.message, name: error.name }; },
    );
  },
});
tx.command(async (invocation) => {
  const order = JSON.parse(invocation.args[0]);
  try {
    const done = await act(order);
    invocation.out(JSON.stringify({ ok: done }));
  } catch (error) {
    invocation.out(JSON.stringify({ error: (error as Error).message }));
  }
  return 0;
});
"#;

struct Rig {
    isolate: DesktopIsolate,
    woken: mpsc::Receiver<()>,
    _market: TempDir,
}

fn listing() -> Vec<PluginInfo> {
    vec![
        PluginInfo {
            name: String::from("notes"),
            marketplace: String::from("tools"),
            description: Some(String::from("Keeps notes")),
            entry: true,
        },
        PluginInfo {
            name: String::from("board"),
            marketplace: String::from("tools"),
            description: None,
            entry: false,
        },
    ]
}

const SHOWN: &str = "import type { Kind } from \"./kind.ts\";\nimport { part } from \"./part.ts\";\nexport const shown: Kind = part;\n";

struct Stock;

impl Library for Stock {
    fn list(&self) -> Result<Value, String> {
        Ok(json!([
            { "name": "tools", "live": false, "commit": "c", "manifest": { "plugins": [{ "name": "notes" }], "title": null }, "withheld": ["notes", "todo"], "blocked": [{ "plugin": "todo", "problem": "r" }], "withheldWeb": [{ "plugin": "board", "problem": "q" }] },
            { "name": "work", "live": true, "withheld": [], "blocked": [], "withheldWeb": [], "problem": "p" }
        ]))
    }

    fn read(&self, file: &MarketplaceFile) -> Result<Vec<u8>, String> {
        match file.path.as_str() {
            "absent" | "absent.ts" => Err(format!("{file:?}")),
            "shown.ts" => Ok(SHOWN.into()),
            "broken.ts" => Ok(b"const one = 1;\nconst = 2;\n".to_vec()),
            "slow.ts" => {
                thread::sleep(Limits::default().time + Duration::from_millis(200));
                Ok(SHOWN.into())
            }
            _ => Ok(vec![0, 255, 10]),
        }
    }

    fn update(&self, marketplace: &str, ticket: Arc<Ticket>, done: Updating) {
        done(if marketplace == "tools" {
            Ok(json!({ "commit": "c", "moved": ticket.begin(), "detail": "pinned" }))
        } else {
            Err(String::from("no marketplace of that name is installed"))
        });
    }
}

struct Nothing;

impl Library for Nothing {
    fn list(&self) -> Result<Value, String> {
        Err(String::from("the marketplaces cannot be read"))
    }

    fn read(&self, _: &MarketplaceFile) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    fn update(&self, _: &str, _: Arc<Ticket>, _: Updating) {}
}

impl Rig {
    fn new(grant: Grant) -> Self {
        Self::started(grant, |engine| engine)
    }

    fn started(grant: Grant, prepare: impl FnOnce(Desktop) -> Desktop) -> Self {
        let market = tempfile::tempdir().expect("a temporary directory");
        fs::write(market.path().join("index.ts"), SCREEN).expect("the entry is written");
        fs::write(
            market.path().join("lib.ts"),
            "export const value = \"loaded\";\n",
        )
        .expect("the library is written");
        let (wake, woken) = mpsc::channel();
        let engine = Desktop::new("3.0.0-test", Limits::default()).serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(listing),
        );
        let isolate = prepare(engine)
            .start(&Plugin {
                marketplace: market.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant,
                ..Plugin::default()
            })
            .expect("the plugin starts");
        Self {
            isolate,
            woken,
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

    fn act(&mut self, order: &Value) -> Value {
        let reply = self
            .isolate
            .call(Offer::Screen, "key", &[json!({ "key": order.to_string() })])
            .expect("the key is answered");
        if reply == Reply::Waiting {
            self.woken.recv().expect("a capability completes");
            assert_eq!(self.isolate.resume(), Ok(true));
        }
        assert_eq!(self.isolate.resume(), Ok(false));
        self.shown()
    }

    fn command(&mut self, order: &Value) -> Vec<String> {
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
        recorded.0.borrow().clone()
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

fn error(message: &str) -> Value {
    json!({ "error": message, "name": "Error" })
}

fn type_error(message: &str) -> Value {
    json!({ "error": message, "name": "TypeError" })
}

fn refused(capability: &str) -> Value {
    error(&format!(
        "tx.{capability} is refused: the plugin has not declared the {capability} capability, or it was not approved"
    ))
}

struct Server {
    origin: String,
    handle: JoinHandle<Vec<String>>,
}

fn head(reader: &mut BufReader<&std::net::TcpStream>) -> (String, usize) {
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("a request line");
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().expect("a length");
        }
        if line == "\r\n" || line.is_empty() {
            return (head, length);
        }
        head.push_str(&line);
    }
}

fn serve(responses: impl FnOnce(&str) -> Vec<Vec<u8>>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let origin = format!("http://{}", listener.local_addr().expect("an address"));
    let responses = responses(&origin);
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for response in responses {
            let (stream, _) = listener.accept().expect("a connection");
            let mut reader = BufReader::new(&stream);
            let (head, length) = head(&mut reader);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).expect("the body");
            requests.push(format!("{head}\n{}", String::from_utf8_lossy(&body)));
            drop((&stream).write_all(&response));
        }
        requests
    });
    Server { origin, handle }
}

impl Server {
    fn requests(self) -> Vec<String> {
        self.handle.join().expect("the server finishes")
    }
}

fn response(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut text = format!("HTTP/1.1 {status}\r\nconnection: close\r\n");
    for header in headers {
        text.push_str(header);
        text.push_str("\r\n");
    }
    text.push_str("content-length: ");
    text.push_str(&body.len().to_string());
    text.push_str("\r\n\r\n");
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn fetching(origin: &str) -> Grant {
    Grant {
        fetch: Origins::Listed(vec![origin.to_owned()]),
        ..Grant::default()
    }
}

#[test]
fn a_key_or_command_that_awaits_capabilities_one_after_another_sees_each_result() {
    let server = serve(|_| vec![response("200 OK", &[], b""); 4]);
    let mut rig = Rig::new(Grant {
        plugins: true,
        ..fetching(&server.origin)
    });
    let link = json!({ "url": format!("{}/", server.origin) });
    let order = json!({ "after": link, "next": { "after": link, "next": { "list": true } } });
    let reply = rig
        .isolate
        .call(Offer::Screen, "key", &[json!({ "key": order.to_string() })])
        .expect("the key is answered");
    assert_eq!(reply, Reply::Waiting);
    while rig.shown() == Value::Null {
        rig.woken.recv().expect("the next capability completes");
        rig.isolate.resume().expect("the completions are delivered");
    }
    assert_eq!(rig.isolate.resume(), Ok(false));
    let listed = json!({ "listed": [
        { "name": "notes", "marketplace": "tools", "description": "Keeps notes", "entry": true },
        { "name": "board", "marketplace": "tools", "entry": false }
    ], "frozen": true });
    assert_eq!(rig.shown(), json!({ "ok": listed }));
    let out = rig.command(&order);
    assert_eq!(out.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&out[0]).expect("JSON"),
        json!({ "ok": listed })
    );
    assert_eq!(server.requests().len(), 4);
}

#[test]
fn a_capability_that_is_not_granted_is_refused_by_name() {
    let mut rig = Rig::new(Grant::default());
    assert_eq!(rig.act(&json!({ "clip": "text" })), refused("clipboard"));
    assert_eq!(rig.act(&json!({ "open": "notes" })), refused("plugins"));
    assert_eq!(rig.act(&json!({ "list": true })), refused("plugins"));
    for order in [
        json!({ "installed": true }),
        json!({ "file": { "marketplace": "tools", "path": "a.ts" } }),
        json!({ "module": { "marketplace": "tools", "path": "a.ts" } }),
        json!({ "module": { "marketplace": "tools", "path": "a.css" } }),
        json!({ "update": "tools" }),
    ] {
        assert_eq!(rig.act(&order), refused("marketplaces"));
        let printed = rig.command(&order);
        let printed: Value = serde_json::from_str(&printed[0]).expect("JSON");
        assert_eq!(printed["error"], refused("marketplaces")["error"]);
    }
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": "https://api.example.com/" } })),
        refused("fetch")
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "printf" } })),
        refused("exec")
    );
    assert_eq!(rig.act(&json!({ "storage": true })), refused("storage"));
    assert_eq!(rig.isolate.effects(), []);
}

#[test]
fn the_clipboard_is_written_only_while_a_key_is_answered() {
    let server = serve(|_| vec![response("200 OK", &[], b"")]);
    let mut rig = Rig::new(Grant {
        clipboard: true,
        fetch: Origins::Listed(vec![server.origin.clone()]),
        ..Grant::default()
    });
    assert_eq!(
        rig.act(&json!({ "clip": "copied" })),
        json!({ "ok": "written" })
    );
    assert_eq!(
        rig.isolate.effects(),
        [Effect::Clipboard(String::from("copied"))]
    );
    let later = rig.act(
        &json!({ "after": { "url": format!("{}/", server.origin) }, "next": { "clip": "later" } }),
    );
    assert_eq!(
        later,
        error(
            "tx.clipboard.write is refused: it is honoured only while the plugin's screen answers a key the user pressed"
        )
    );
    assert_eq!(server.requests().len(), 1);
    rig.act(&json!({ "inView": "viewed" }));
    assert_eq!(
        rig.shown(),
        json!({ "error": "tx.clipboard.write is refused: it is honoured only while the plugin's screen answers a key the user pressed" })
    );
    let oversized = "x".repeat(CLIPBOARD_BOUND + 1);
    assert_eq!(
        rig.act(&json!({ "clip": oversized })),
        error(&format!(
            "tx.clipboard.write is refused: the text is larger than {CLIPBOARD_BOUND} bytes"
        ))
    );
    assert_eq!(
        rig.act(&json!({ "clip": 1 })),
        type_error("tx.clipboard.write expects a string")
    );
    assert_eq!(rig.isolate.effects(), []);
    assert_eq!(
        rig.command(&json!({ "clip": "headless" })),
        [json!({ "error": "tx.clipboard.write is refused in a headless command" }).to_string()]
    );
}

fn opened(results: &[&str]) -> Value {
    json!({ "ok": results })
}

const UNANSWERED: &str = "Error: tx.browse is refused: it is honoured only while the plugin's screen answers a key the user pressed";

#[test]
fn an_address_opens_once_for_each_key_as_its_serialisation_and_only_if_the_check_accepts_it() {
    let server = serve(|_| vec![response("200 OK", &[], b"")]);
    let mut rig = Rig::new(Grant {
        browse: true,
        fetch: Origins::Listed(vec![server.origin.clone()]),
        ..Grant::default()
    });
    let again = format!("Error: {}", browsed_again());
    assert_eq!(
        rig.act(&json!({ "browse": ["HTTPS://Example.COM/a b", "https://example.com/", "file:///etc/passwd"] })),
        opened(&["opened", &again, &format!("Error: {}", unopenable("its scheme file is not http, https or mailto"))])
    );
    assert_eq!(
        rig.isolate.effects(),
        [Effect::Browse(String::from("https://example.com/a%20b"))]
    );
    let refused = format!(
        "Error: {}",
        unopenable("its scheme file is not http, https or mailto")
    );
    assert_eq!(
        rig.act(&json!({ "browse": ["file:///etc/passwd", "https://example.com/"] })),
        opened(&[&refused, "opened"])
    );
    assert_eq!(
        rig.isolate.effects(),
        [Effect::Browse(String::from("https://example.com/"))]
    );
    let later = rig.act(&json!({
        "after": { "url": format!("{}/", server.origin) },
        "next": { "browse": ["https://example.com/"] },
    }));
    assert_eq!(later, opened(&[UNANSWERED]));
    assert_eq!(server.requests().len(), 1);
    assert_eq!(
        rig.act(&json!({ "browse": [1] })),
        opened(&["TypeError: tx.browse expects a string"])
    );
    assert_eq!(rig.isolate.effects(), []);
    assert_eq!(
        rig.command(&json!({ "browse": ["https://example.com/", "file:///etc/passwd"] })),
        [json!({ "ok": [
            "Error: tx.browse is refused: this target does not provide the browse capability, because a command has no window to open an address from",
            "Error: tx.browse is refused: this target does not provide the browse capability, because a command has no window to open an address from",
        ] })
        .to_string()]
    );
    assert_eq!(rig.isolate.effects(), []);
}

#[test]
fn browse_is_refused_by_name_when_it_is_not_granted_whatever_the_moment() {
    let mut rig = Rig::new(Grant::default());
    let undeclared = "Error: tx.browse is refused: the plugin has not declared the browse capability, or it was not approved";
    assert_eq!(
        rig.act(&json!({ "browse": ["https://example.com/", "file:///etc/passwd"] })),
        opened(&[undeclared, undeclared])
    );
    assert_eq!(
        rig.command(&json!({ "browse": ["https://example.com/"] })),
        [json!({ "ok": [undeclared] }).to_string()]
    );
    assert_eq!(rig.isolate.effects(), []);
}

#[test]
fn plugins_are_listed_and_opened_only_from_a_key_on_screen() {
    let mut rig = Rig::new(Grant {
        plugins: true,
        ..Grant::default()
    });
    assert_eq!(
        rig.act(&json!({ "list": true })),
        json!({ "ok": { "listed": [
            { "name": "notes", "marketplace": "tools", "description": "Keeps notes", "entry": true },
            { "name": "board", "marketplace": "tools", "entry": false }
        ], "frozen": true } })
    );
    assert_eq!(
        rig.act(&json!({ "open": "board" })),
        json!({ "ok": "opened" })
    );
    assert_eq!(rig.isolate.effects(), [Effect::Open(String::from("board"))]);
    assert_eq!(
        rig.act(&json!({ "open": "nosuch" })),
        error("tx.plugins.open is refused: no plugin is named \"nosuch\"")
    );
    assert_eq!(
        rig.act(&json!({ "open": 2 })),
        type_error("tx.plugins.open expects a plugin name")
    );
    assert_eq!(
        rig.command(&json!({ "open": "board" })),
        [json!({ "error": "tx.plugins.open is refused in a headless command" }).to_string()]
    );
    assert_eq!(
        serde_json::from_str::<Value>(&rig.command(&json!({ "list": true }))[0]).expect("JSON"),
        json!({ "ok": { "listed": [
            { "name": "notes", "marketplace": "tools", "description": "Keeps notes", "entry": true },
            { "name": "board", "marketplace": "tools", "entry": false }
        ], "frozen": true } })
    );
    assert_eq!(rig.isolate.effects(), []);
}

#[test]
fn installed_marketplaces_are_listed_and_read_by_a_screen_and_a_command() {
    let granted = Grant {
        marketplaces: true,
        ..Grant::default()
    };
    let mut rig = Rig::started(granted.clone(), |engine| engine.reading(Arc::new(Stock)));
    let installed = json!({ "ok": {
        "installed": Stock.list().expect("a list"),
        "frozen": true
    } });
    let bytes = json!({ "ok": { "bytes": [0, 255, 10], "array": true } });
    let list = json!({ "installed": true });
    let read = json!({ "file": { "marketplace": "tools", "path": "a.bin" } });
    for (order, expected) in [(&list, &installed), (&read, &bytes)] {
        assert_eq!(rig.act(order), *expected);
    }
    for (file, passed) in [
        (json!({ "marketplace": "tools", "path": "absent" }), "None"),
        (
            json!({ "marketplace": "tools", "path": "absent", "commit": "c", "extra": 1 }),
            "Some(\"c\")",
        ),
    ] {
        assert_eq!(
            rig.act(&json!({ "file": file })),
            error(&format!(
                "tx.marketplaces.read failed: MarketplaceFile {{ marketplace: \"tools\", path: \"absent\", commit: {passed} }}"
            ))
        );
    }
    for (file, message) in [
        (json!("tools"), "a file object"),
        (json!({ "path": "a" }), "file.marketplace to be a string"),
        (
            json!({ "marketplace": "tools", "path": 1 }),
            "file.path to be a string",
        ),
        (
            json!({ "marketplace": "tools", "path": "a", "commit": null }),
            "file.commit to be a string",
        ),
    ] {
        assert_eq!(
            rig.act(&json!({ "file": file })),
            type_error(&format!("tx.marketplaces.read expects {message}"))
        );
    }
    for (order, expected) in [(&list, &installed), (&read, &bytes)] {
        let printed = rig.command(order);
        assert_eq!(
            serde_json::from_str::<Value>(&printed[0]).expect("JSON"),
            *expected
        );
    }
    let mut unread = Rig::started(granted.clone(), |engine| engine.reading(Arc::new(Nothing)));
    assert_eq!(
        unread.act(&list),
        error("tx.marketplaces.list failed: the marketplaces cannot be read")
    );
    assert_eq!(
        unread.act(&read),
        json!({ "ok": { "bytes": [], "array": true } })
    );
    let mut without = Rig::new(granted);
    assert_eq!(
        without.act(&list),
        error(
            "tx.marketplaces is refused: this target does not provide the marketplaces capability"
        )
    );
}

#[test]
fn a_marketplace_is_updated_for_a_screen_and_a_command() {
    let mut rig = Rig::started(
        Grant {
            marketplaces: true,
            ..Grant::default()
        },
        |engine| engine.reading(Arc::new(Stock)),
    );
    let updated = json!({ "ok": {
        "updated": { "commit": "c", "moved": true, "detail": "pinned" },
        "frozen": true
    } });
    let order = json!({ "update": "tools" });
    assert_eq!(rig.act(&order), updated);
    let printed = rig.command(&order);
    assert_eq!(
        serde_json::from_str::<Value>(&printed[0]).expect("JSON"),
        updated
    );
    assert_eq!(
        rig.act(&json!({ "update": "other" })),
        error("tx.marketplaces.update failed: no marketplace of that name is installed")
    );
    assert_eq!(
        rig.act(&json!({ "update": 1 })),
        type_error("tx.marketplaces.update expects a marketplace name")
    );
}

#[test]
fn a_module_is_compiled_for_a_screen_and_a_command_outside_the_time_bound() {
    let mut rig = Rig::started(
        Grant {
            marketplaces: true,
            ..Grant::default()
        },
        |engine| engine.reading(Arc::new(Stock)),
    );
    let order = |path: &str| json!({ "module": { "marketplace": "tools", "path": path } });
    let compiled = json!({ "ok": { "compiled": {
        "code": "import { part } from \"./part.ts\";\nexport const shown = part;\n",
        "imports": [{ "specifier": "./part.ts", "dynamic": false, "line": 2, "column": 22 }]
    }, "frozen": true } });
    for path in ["shown.ts", "slow.ts"] {
        assert_eq!(rig.act(&order(path)), compiled);
    }
    let broken = rig.act(&order("broken.ts"));
    let problem = &broken["ok"]["compiled"];
    assert!(problem["problem"].is_string(), "{broken}");
    assert_eq!(
        [&problem["file"], &problem["line"], &problem["column"]],
        [&json!("broken.ts"), &json!(2), &json!(7)]
    );
    assert_eq!(broken["ok"]["frozen"], true);
    assert_eq!(
        rig.act(&order("absent.ts")),
        error(
            "tx.marketplaces.module failed: MarketplaceFile { marketplace: \"tools\", path: \"absent.ts\", commit: None }"
        )
    );
    for path in ["shown.css", "shown.jsx", "shown", "/secret/shown.cts"] {
        assert_eq!(
            rig.act(&order(path)),
            error("tx.marketplaces.module takes a .ts, .mts, .tsx, .js or .mjs file")
        );
    }
    assert_eq!(
        rig.act(&json!({ "module": { "marketplace": "tools" } })),
        type_error("tx.marketplaces.module expects file.path to be a string")
    );
    for path in ["shown.ts", "slow.ts"] {
        let printed = rig.command(&order(path));
        assert_eq!(
            serde_json::from_str::<Value>(&printed[0]).expect("JSON"),
            compiled
        );
    }
}

#[test]
fn a_request_sends_only_what_the_plugin_put_in_it() {
    let server = serve(|_| {
        vec![
            response(
                "404 Not Found",
                &["x-one: a", "X-One: b", "content-type: text/plain"],
                "\u{feff}missing é".as_bytes(),
            ),
            response("201 Created", &[], &[0, 159, 1]),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(fetching(&origin));
    let found = rig.act(&json!({ "fetch": {
        "url": format!("{origin}/path?query=1"),
        "method": "PUT",
        "headers": { "x-plugin": "set" },
        "body": "sent text"
    } }));
    assert_eq!(found["ok"]["status"], 404);
    assert_eq!(found["ok"]["text"], "missing é");
    assert_eq!(found["ok"]["headers"]["x-one"], "a, b");
    assert_eq!(found["ok"]["headers"]["content-type"], "text/plain");
    assert_eq!(found["ok"]["frozen"], true);
    assert_eq!(
        found["ok"]["bytes"],
        json!([
            239, 187, 191, 109, 105, 115, 115, 105, 110, 103, 32, 195, 169
        ])
    );
    let bytes = rig.isolate_bytes(&origin);
    assert_eq!(bytes["ok"]["status"], 201);
    assert_eq!(bytes["ok"]["bytes"], json!([0, 159, 1]));
    assert_eq!(bytes["ok"]["text"], "\u{0}\u{fffd}\u{1}");
    let requests = server.requests();
    let first = requests[0].to_ascii_lowercase();
    assert!(
        first.starts_with("put /path?query=1 http/1.1\r\n"),
        "{first}"
    );
    assert!(first.contains("x-plugin: set\r\n"), "{first}");
    assert!(first.ends_with("\nsent text"), "{first}");
    for header in ["user-agent", "cookie", "authorization", "referer", "proxy-"] {
        assert!(!first.contains(header), "{header} in {first}");
    }
    assert!(
        requests[1].ends_with("\n\u{1}\u{2}\u{3}"),
        "{:?}",
        requests[1]
    );
}

impl Rig {
    fn isolate_bytes(&mut self, origin: &str) -> Value {
        self.act(&json!({ "fetch": { "url": format!("{origin}/bytes"), "method": "POST", "binary": [1, 2, 3] } }))
    }
}

#[test]
fn a_request_to_an_undeclared_origin_is_refused_before_anything_is_sent() {
    let mut rig = Rig::new(fetching("https://api.example.com"));
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": "https://other.example.net/" } })),
        error(
            "tx.fetch is refused: https://other.example.net is not an origin the plugin declared"
        )
    );
    for url in [
        "https://user:secret@api.example.com/",
        "ftp://api.example.com/",
        "/relative",
    ] {
        assert_eq!(
            rig.act(&json!({ "fetch": { "url": url } })),
            error(&format!(
                "tx.fetch is refused: {url:?} is not an absolute http or https URL without credentials"
            )),
            "{url}"
        );
    }
    for (request, message) in [
        (json!(1), "tx.fetch expects a request object"),
        (
            json!({ "url": 1 }),
            "tx.fetch expects request.url to be a string",
        ),
        (
            json!({ "url": "https://api.example.com", "method": 1 }),
            "tx.fetch expects request.method to be a string",
        ),
        (
            json!({ "url": "https://api.example.com", "headers": { "a": 1 } }),
            "tx.fetch expects request.headers to be an object of strings",
        ),
        (
            json!({ "url": "https://api.example.com", "headers": [] }),
            "tx.fetch expects request.headers to be an object of strings",
        ),
        (
            json!({ "url": "https://api.example.com", "body": 1 }),
            "tx.fetch expects request.body to be a string or a Uint8Array",
        ),
    ] {
        assert_eq!(rig.act(&json!({ "fetch": request })), type_error(message));
    }
}

#[test]
fn a_redirect_is_followed_only_within_the_declared_origins() {
    let server = serve(|origin| {
        vec![
            response("302 Found", &["location: /moved"], b""),
            response("200 OK", &[], b"arrived"),
            response("303 See Other", &[&format!("location: {origin}/seen")], b""),
            response("200 OK", &[], b"seen"),
            response(
                "307 Temporary Redirect",
                &["location: https://other.example.net/"],
                b"",
            ),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(fetching(&origin));
    let moved = rig.act(&json!({ "fetch": { "url": format!("{origin}/start"), "headers": { "authorization": "kept" } } }));
    assert_eq!(moved["ok"]["text"], "arrived");
    let seen = rig.act(
        &json!({ "fetch": { "url": format!("{origin}/post"), "method": "POST", "body": "once" } }),
    );
    assert_eq!(seen["ok"]["text"], "seen");
    let left = rig.act(&json!({ "fetch": { "url": format!("{origin}/leave") } }));
    assert_eq!(
        left,
        error(
            "tx.fetch is refused: https://other.example.net is not an origin the plugin declared"
        )
    );
    let requests = server.requests();
    assert!(
        requests[1].starts_with("GET /moved HTTP/1.1"),
        "{requests:?}"
    );
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("authorization: kept")
    );
    assert!(
        requests[3].starts_with("GET /seen HTTP/1.1"),
        "{requests:?}"
    );
    assert!(requests[3].ends_with('\n'), "{requests:?}");
}

#[test]
fn fetch_granted_for_any_origin_reaches_every_http_origin_and_keeps_every_other_rule() {
    let other = serve(|_| vec![response("200 OK", &[], b"other")]);
    let other_origin = other.origin.clone();
    let server = serve(|_| {
        vec![
            response("200 OK", &[], b"plain"),
            response(
                "302 Found",
                &[&format!("location: {other_origin}/moved")],
                b"",
            ),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(Grant {
        fetch: Origins::Any,
        ..Grant::default()
    });
    let plain = rig.act(
        &json!({ "fetch": { "url": format!("{origin}/plain"), "headers": { "x-plugin": "set" } } }),
    );
    assert_eq!(plain["ok"]["text"], "plain");
    let moved = rig.act(&json!({ "fetch": { "url": format!("{origin}/start"), "headers": { "authorization": "secret" } } }));
    assert_eq!(moved["ok"]["text"], "other");
    for url in [
        "ftp://example.com/",
        "https://user@api.example.com/",
        "https://user:secret@api.example.com/",
        "/relative",
    ] {
        assert_eq!(
            rig.act(&json!({ "fetch": { "url": url } })),
            error(&format!(
                "tx.fetch is refused: {url:?} is not an absolute http or https URL without credentials"
            )),
            "{url}"
        );
    }
    let requests = server.requests();
    let first = requests[0].to_ascii_lowercase();
    assert!(first.starts_with("get /plain http/1.1\r\n"), "{first}");
    assert!(first.contains("x-plugin: set\r\n"), "{first}");
    for header in ["user-agent", "cookie", "authorization", "referer", "proxy-"] {
        assert!(!first.contains(header), "{header} in {first}");
    }
    assert!(
        requests[1].contains("authorization: secret"),
        "{requests:?}"
    );
    let crossed = other.requests()[0].to_ascii_lowercase();
    assert!(crossed.starts_with("get /moved http/1.1"), "{crossed}");
    assert!(!crossed.contains("secret"), "{crossed}");
}

#[test]
fn a_redirect_to_another_declared_origin_drops_credentials_and_hops_are_bounded() {
    let other = serve(|_| vec![response("200 OK", &[], b"other")]);
    let other_origin = other.origin.clone();
    let looping = serve(|origin| {
        let mut responses = vec![response(
            "301 Moved Permanently",
            &[&format!("location: {other_origin}/")],
            b"",
        )];
        for _ in 0..=HOPS {
            responses.push(response(
                "308 Permanent Redirect",
                &[&format!("location: {origin}/again")],
                b"",
            ));
        }
        responses.push(response("302 Found", &["location: http://[::1"], b""));
        responses
    });
    let origin = looping.origin.clone();
    let mut rig = Rig::new(Grant {
        fetch: Origins::Listed(vec![origin.clone(), other_origin.clone()]),
        ..Grant::default()
    });
    let crossed = rig.act(&json!({ "fetch": { "url": format!("{origin}/"), "headers": { "Authorization": "secret", "cookie": "c", "x-kept": "k" } } }));
    assert_eq!(crossed["ok"]["text"], "other");
    let url = format!("{origin}/loop");
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": url } })),
        error(&format!(
            "tx.fetch failed: the request to {url} was redirected more than {HOPS} times"
        ))
    );
    let broken = format!("{origin}/broken");
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": broken } })),
        error(&format!(
            "tx.fetch failed: the request to {broken} redirected to a location that is not a URL: invalid IPv6 address"
        ))
    );
    let crossed = other.requests();
    let crossed = crossed[0].to_ascii_lowercase();
    assert!(crossed.contains("x-kept: k"), "{crossed}");
    assert!(
        !crossed.contains("secret") && !crossed.contains("cookie"),
        "{crossed}"
    );
    assert_eq!(looping.requests().len(), HOPS + 3);
}

struct Unvisited {
    origin: String,
    listener: TcpListener,
}

fn unvisited() -> Unvisited {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    listener
        .set_nonblocking(true)
        .expect("a nonblocking listener");
    let origin = format!("http://{}", listener.local_addr().expect("an address"));
    Unvisited { origin, listener }
}

impl Unvisited {
    fn untouched(&self) {
        assert!(
            self.listener.accept().is_err(),
            "{} was sent a request",
            self.origin
        );
    }
}

fn ungiven(origin: &str) -> Value {
    error(&format!(
        "tx.fetch is refused: {origin} is not one of the origins given for this request"
    ))
}

fn anywhere() -> Grant {
    Grant {
        fetch: Origins::Any,
        ..Grant::default()
    }
}

#[test]
fn a_request_reaches_only_the_origins_given_for_it_of_those_declared() {
    let (first, second, undeclared) = (unvisited(), unvisited(), unvisited());
    let mut rig = Rig::new(Grant {
        fetch: Origins::Listed(vec![first.origin.clone(), second.origin.clone()]),
        ..Grant::default()
    });
    let mut ungranted = Rig::new(Grant::default());
    for stream in [false, true] {
        for origins in [json!([second.origin]), json!([])] {
            let order = json!({ "fetch": { "url": format!("{}/", first.origin), "origins": origins, "stream": stream } });
            assert_eq!(rig.act(&order), ungiven(&first.origin), "{order}");
            assert_eq!(ungranted.act(&order), refused("fetch"), "{order}");
        }
        let order = json!({ "fetch": { "url": format!("{}/", undeclared.origin), "origins": [undeclared.origin], "stream": stream } });
        assert_eq!(
            rig.act(&order),
            error(&format!(
                "tx.fetch is refused: {} is not an origin the plugin declared",
                undeclared.origin
            ))
        );
    }
    for listener in [first, second, undeclared] {
        listener.untouched();
    }
}

#[test]
fn given_origins_are_origins_as_a_manifest_takes_them() {
    let target = unvisited();
    let mut rig = Rig::new(anywhere());
    let mut asked = |origins: Value, stream: bool| {
        rig.act(&json!({ "fetch": { "url": format!("{}/", target.origin), "origins": origins, "stream": stream } }))
    };
    for stream in [false, true] {
        for origins in [
            json!(target.origin),
            json!({ "0": target.origin, "length": 1 }),
            json!(null),
            json!(true),
        ] {
            assert_eq!(
                asked(origins.clone(), stream),
                type_error("tx.fetch expects request.origins to be an array of origins"),
                "{origins}"
            );
        }
        for element in [
            json!(""),
            json!("*"),
            json!("example.com"),
            json!("//example.com"),
            json!("https://"),
            json!("https://:443"),
            json!("https://example.com/"),
            json!("https://example.com/path"),
            json!("https://example.com?query"),
            json!("https://example.com#fragment"),
            json!("https://user@example.com"),
            json!("https://user:secret@example.com"),
            json!("https://example.com:"),
            json!("https://example.com:0"),
            json!("https://example.com:65536"),
            json!("https://example.com:000080"),
            json!("https://example.com:80a"),
            json!("https://*.example.com"),
            json!("https://-example.com"),
            json!("https://example.com-"),
            json!("https://bücher.example"),
            json!(" https://example.com"),
            json!("https://example.com\n"),
            json!("HTTPS://example.com"),
            json!("Http://example.com"),
            json!("ftp://example.com"),
            json!("https://[]"),
            json!("https://[::1"),
            json!("https://::1"),
            json!("https://[::1]/"),
            json!(null),
            json!(443),
            json!(["https://example.com"]),
        ] {
            assert_eq!(
                asked(json!(["https://example.com", element]), stream),
                type_error(
                    "tx.fetch expects request.origins[1] to be an http or https origin with nothing after the host and port"
                ),
                "{element}"
            );
        }
        for origin in [
            "http://a",
            "https://EXAMPLE.com",
            "https://example.com:1",
            "https://example.com:00443",
            "https://example.com:65535",
            "http://192.0.2.1:8080",
            "https://[::1]",
            "https://[2001:DB8::1]:8443",
            "https://192.0.2.400",
        ] {
            assert_eq!(
                asked(json!([origin]), stream),
                ungiven(&target.origin),
                "{origin}"
            );
        }
    }
    target.untouched();
}

#[test]
fn a_given_origin_matches_whatever_the_case_of_its_host_or_a_written_default_port() {
    let server = serve(|_| vec![response("200 OK", &[], b"reached"); 2]);
    let port = server.origin.rsplit(':').next().expect("a port").to_owned();
    let mut rig = Rig::new(anywhere());
    for (asked, given) in [("localhost", "LOCALHOST"), ("LocalHost", "localhost")] {
        let order = json!({ "fetch": { "url": format!("http://{asked}:{port}/"), "origins": [format!("http://{given}:{port}")] } });
        assert_eq!(rig.act(&order)["ok"]["text"], "reached", "{order}");
    }
    assert_eq!(server.requests().len(), 2);
    for (url, given) in [
        ("https://example.com/", "https://example.com:443"),
        ("https://example.com:443/", "https://example.com"),
        ("http://example.com/", "http://EXAMPLE.com:80"),
    ] {
        for stream in [false, true] {
            let order = json!({ "fetch": { "url": url, "origins": [given], "method": "BAD METHOD", "stream": stream } });
            assert_eq!(
                rig.act(&order),
                error("tx.fetch failed: \"BAD METHOD\" is not an HTTP method: invalid HTTP method"),
                "{order}"
            );
        }
    }
}

#[test]
fn a_redirect_is_followed_only_within_the_origins_given_for_the_request() {
    let other = serve(|_| vec![response("200 OK", &[], b"other"); 2]);
    let away = other.origin.clone();
    let server = serve(|_| {
        let leaving =
            |path: &str| response("302 Found", &[&format!("location: {away}/{path}")], b"");
        vec![
            response("302 Found", &["location: /inside"], b""),
            response("200 OK", &[], b"inside"),
            response("302 Found", &["location: /hop"], b""),
            leaving("refused"),
            leaving("followed"),
            leaving("crossed"),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(anywhere());
    let mut asked = |mut rest: Value| {
        rest["url"] = json!(format!("{origin}/start"));
        rig.act(&json!({ "fetch": rest }))
    };
    assert_eq!(
        asked(json!({ "origins": [origin] }))["ok"]["text"],
        "inside"
    );
    assert_eq!(
        asked(json!({ "origins": [origin] })),
        ungiven(&other.origin)
    );
    assert_eq!(asked(json!({}))["ok"]["text"], "other");
    let crossed = asked(json!({
        "origins": [origin, other.origin],
        "headers": { "x-api-key": "own", "authorization": "secret" }
    }));
    assert_eq!(crossed["ok"]["text"], "other");
    assert_eq!(server.requests().len(), 6);
    let arrived = other.requests();
    assert!(arrived[0].starts_with("GET /followed "), "{arrived:?}");
    assert!(arrived[1].starts_with("GET /crossed "), "{arrived:?}");
    let crossed = arrived[1].to_ascii_lowercase();
    assert!(crossed.contains("x-api-key: own"), "{crossed}");
    assert!(!crossed.contains("secret"), "{crossed}");
}

#[test]
fn given_origins_hold_for_a_request_with_bytes_as_its_body() {
    let server = serve(|_| vec![response("200 OK", &[], b"sent")]);
    let refusing = unvisited();
    let mut rig = Rig::new(anywhere());
    let mut asked = |url: &str, stream: bool| {
        rig.act(&json!({ "fetch": { "url": url, "origins": [server.origin], "method": "POST", "binary": [1, 2, 3], "stream": stream } }))
    };
    for stream in [false, true] {
        assert_eq!(asked(&refusing.origin, stream), ungiven(&refusing.origin));
    }
    assert_eq!(asked(&server.origin, false)["ok"]["text"], "sent");
    assert!(server.requests()[0].ends_with("\n\u{1}\u{2}\u{3}"));
    refusing.untouched();
}

#[test]
fn given_origins_are_read_once_and_never_through_what_the_plugin_replaced() {
    let target = unvisited();
    let named = "https://example.com";
    let mut rig = Rig::new(anywhere());
    for stream in [false, true] {
        for measured in 0..5 {
            assert_eq!(
                rig.act(&json!({ "fetch": { "url": target.origin, "origins": [target.origin], "measured": measured, "stream": stream } })),
                type_error("tx.fetch expects request.origins to be an array of origins"),
                "{measured}"
            );
        }
        for given in [
            json!({ "shifting": [[named], [target.origin]] }),
            json!({ "element": [named, target.origin] }),
            json!({ "origins": [named], "lie": [target.origin] }),
            json!({ "origins": [], "lie": [target.origin] }),
        ] {
            let mut fetch = given.clone();
            fetch["url"] = json!(target.origin);
            fetch["stream"] = json!(stream);
            assert_eq!(
                rig.act(&json!({ "fetch": fetch })),
                ungiven(&target.origin),
                "{given}"
            );
        }
        assert_eq!(
            rig.act(&json!({ "fetch": { "url": target.origin, "origins": ["nowhere"], "lie": [target.origin], "stream": stream } })),
            type_error(
                "tx.fetch expects request.origins[0] to be an http or https origin with nothing after the host and port"
            )
        );
    }
    target.untouched();
}

#[test]
fn a_raised_response_bound_delivers_more_and_rejects_past_its_own_number() {
    let default = usize::try_from(RESPONSE_BOUND).expect("a bound");
    let raised = 2 * RESPONSE_BOUND;
    let bound = usize::try_from(raised).expect("a bound");
    let server = serve(|_| {
        vec![
            response("200 OK", &[], &vec![b'a'; default + 1]),
            response("200 OK", &[], &vec![b'b'; bound]),
            response("200 OK", &[], &vec![b'c'; bound + 1]),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(Grant {
        response: Some(raised),
        ..fetching(&origin)
    });
    let over = rig.act(&json!({ "fetch": { "url": format!("{origin}/over") } }));
    assert_eq!(over["ok"]["bytes"], default + 1);
    let full = rig.act(&json!({ "fetch": { "url": format!("{origin}/full") } }));
    assert_eq!(full["ok"]["bytes"], bound);
    let url = format!("{origin}/past");
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": url } })),
        error(&format!(
            "tx.fetch failed: the response to {url} is larger than {raised} bytes"
        ))
    );
}

#[test]
fn a_lowered_response_bound_delivers_at_it_and_rejects_past_it() {
    let lowered = 1024 * 1024;
    let bound = usize::try_from(lowered).expect("a bound");
    let server = serve(|_| {
        vec![
            response("200 OK", &[], &vec![b'a'; bound]),
            response("200 OK", &[], &vec![b'b'; bound + 1]),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(Grant {
        response: Some(lowered),
        ..fetching(&origin)
    });
    let full = rig.act(&json!({ "fetch": { "url": format!("{origin}/full") } }));
    assert_eq!(full["ok"]["bytes"], bound);
    let url = format!("{origin}/past");
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": url } })),
        error(&format!(
            "tx.fetch failed: the response to {url} is larger than 1048576 bytes"
        ))
    );
}

#[test]
fn a_lowered_memory_bound_keeps_the_default_response_bound() {
    let bound = usize::try_from(RESPONSE_BOUND).expect("a bound");
    let quarter = 2 * 1024 * 1024;
    let server = serve(|_| {
        vec![
            response("200 OK", &[], &vec![b'a'; quarter + 1]),
            response("200 OK", &[], &vec![b'b'; bound + 1]),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(Grant {
        memory: Some(8 * 1024 * 1024),
        ..fetching(&origin)
    });
    let over = rig.act(&json!({ "fetch": { "url": format!("{origin}/over") } }));
    assert_eq!(over["ok"]["bytes"], quarter + 1);
    let url = format!("{origin}/past");
    assert_eq!(
        rig.act(&json!({ "fetch": { "url": url } })),
        error(&format!(
            "tx.fetch failed: the response to {url} is larger than {RESPONSE_BOUND} bytes"
        ))
    );
}

#[test]
fn a_response_over_the_bound_or_a_failed_connection_rejects() {
    let bound = usize::try_from(RESPONSE_BOUND).expect("a bound");
    let server = serve(|_| {
        let mut chunked = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_vec();
        chunked.extend(vec![b'a'; bound + 1]);
        vec![
            b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 99999999\r\n\r\n".to_vec(),
            chunked,
            response("200 OK", &[], &vec![b'b'; bound]),
            b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 10\r\n\r\nshort".to_vec(),
            b"garbage\r\n\r\n".to_vec(),
        ]
    });
    let origin = server.origin.clone();
    let mut rig = Rig::new(fetching(&origin));
    for path in ["declared", "streamed"] {
        let url = format!("{origin}/{path}");
        assert_eq!(
            rig.act(&json!({ "fetch": { "url": url } })),
            error(&format!(
                "tx.fetch failed: the response to {url} is larger than {RESPONSE_BOUND} bytes"
            ))
        );
    }
    let full = rig.act(&json!({ "fetch": { "url": format!("{origin}/full") } }));
    assert_eq!(full["ok"]["text"], bound);
    assert_eq!(full["ok"]["bytes"], bound);
    let short = format!("{origin}/short");
    let cut = rig.act(&json!({ "fetch": { "url": short } }));
    assert!(
        cut["error"]
            .as_str()
            .is_some_and(|message| message.starts_with(&format!(
                "tx.fetch failed: the response to {short} could not be read: "
            ))),
        "{cut}"
    );
    let garbage = format!("{origin}/garbage");
    let failed = rig.act(&json!({ "fetch": { "url": garbage } }));
    assert!(
        failed["error"]
            .as_str()
            .is_some_and(|message| message.starts_with(&format!(
                "tx.fetch failed: the request to {garbage} failed: "
            ))),
        "{failed}"
    );
    assert_eq!(server.requests().len(), 5);
    let closed = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let gone = format!("http://{}", closed.local_addr().expect("an address"));
    drop(closed);
    let mut rig = Rig::new(fetching(&gone));
    let url = format!("{gone}/");
    let refused = rig.act(&json!({ "fetch": { "url": url, "method": "NOT A METHOD" } }));
    assert_eq!(
        refused,
        error("tx.fetch failed: \"NOT A METHOD\" is not an HTTP method: invalid HTTP method")
    );
    let unreachable = rig.act(&json!({ "fetch": { "url": url } }));
    assert!(
        unreachable["error"].as_str().is_some_and(|message| message
            .starts_with(&format!("tx.fetch failed: the request to {url} failed: "))),
        "{unreachable}"
    );
}

fn running(programs: &[&str]) -> Rig {
    Rig::new(Grant {
        exec: programs
            .iter()
            .map(|program| (*program).to_owned())
            .collect(),
        ..Grant::default()
    })
}

#[test]
fn a_program_runs_without_a_shell_with_its_arguments_exactly() {
    let mut rig = running(&["printf", "cat", "pwd", "false"]);
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "printf", "args": ["%s|", "status; rm -rf ~"] } })),
        json!({ "ok": { "status": 0, "stdout": "status; rm -rf ~|", "stderr": "" } })
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "cat", "stdin": "fed through stdin" } })),
        json!({ "ok": { "status": 0, "stdout": "fed through stdin", "stderr": "" } })
    );
    let directory = tempfile::tempdir().expect("a directory");
    let real = fs::canonicalize(directory.path()).expect("a real path");
    let shown = rig.act(&json!({ "exec": { "program": "pwd", "cwd": real.to_string_lossy() } }));
    assert_eq!(shown["ok"]["stdout"], format!("{}\n", real.display()));
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "false" } })),
        json!({ "ok": { "status": 1, "stdout": "", "stderr": "" } })
    );
    let missing =
        rig.act(&json!({ "exec": { "program": "cat", "args": ["/nonexistent-tx-path"] } }));
    assert_eq!(missing["ok"]["status"], 1);
    assert!(
        missing["ok"]["stderr"]
            .as_str()
            .is_some_and(|text| text.contains("/nonexistent-tx-path")),
        "{missing}"
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "sh", "args": ["-c", "true"] } })),
        error("tx.exec is refused: \"sh\" is not a program the plugin declared")
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "printf", "attach": true } })),
        error("tx.exec is refused: attach is offered only in a headless command")
    );
    let gone = rig.act(&json!({ "exec": { "program": "pwd", "cwd": "/nonexistent-tx-path" } }));
    assert!(
        gone["error"]
            .as_str()
            .is_some_and(|message| message.starts_with("tx.exec could not start \"pwd\": ")),
        "{gone}"
    );
}

#[test]
fn bytes_given_as_stdin_reach_the_program_unchanged() {
    let mut rig = running(&["cat", "od", "wc"]);
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "cat", "binary": [104, 0, 105] } })),
        json!({ "ok": { "status": 0, "stdout": "h\u{0}i", "stderr": "" } })
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "od", "args": ["-An", "-v", "-tx1"], "binary": [0, 255, 254, 195, 40, 10, 128] } })),
        json!({ "ok": { "status": 0, "stdout": " 00 ff fe c3 28 0a 80\n", "stderr": "" } })
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "od", "args": ["-An", "-v", "-tx1"], "binary": [0, 255], "lying": true } })),
        json!({ "ok": { "status": 0, "stdout": " 00 ff\n", "stderr": "" } })
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "cat", "binary": [] } })),
        json!({ "ok": { "status": 0, "stdout": "", "stderr": "" } })
    );
    assert_eq!(
        rig.act(
            &json!({ "exec": { "program": "wc", "args": ["-c"], "binary": vec![7; 200_000] } })
        ),
        json!({ "ok": { "status": 0, "stdout": "200000\n", "stderr": "" } })
    );
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "sh", "binary": [1] } })),
        error("tx.exec is refused: \"sh\" is not a program the plugin declared")
    );
}

#[test]
fn stdin_is_the_elements_of_the_view_at_the_call() {
    let mut rig = running(&["od", "wc"]);
    let dumped = |stdout: &str| json!({ "ok": { "status": 0, "stdout": stdout, "stderr": "" } });
    let od = |given: Value| {
        let mut exec = json!({ "program": "od", "args": ["-An", "-v", "-tx1"] });
        exec.as_object_mut()
            .expect("an object")
            .extend(given.as_object().expect("an object").clone());
        json!({ "exec": exec })
    };
    assert_eq!(
        rig.act(&od(json!({ "shape": "view" }))),
        dumped(" 01 02 03\n")
    );
    assert_eq!(
        rig.act(&od(json!({ "binary": [4, 5, 6], "mutated": true }))),
        dumped(" 04 05 06\n")
    );
    assert_eq!(rig.act(&od(json!({ "shape": "detached" }))), dumped(""));
    assert_eq!(
        rig.act(&od(json!({ "binary": [4, 5, 6], "touched": 7 }))),
        dumped(" 07 07 07\n")
    );
    assert_eq!(
        rig.act(&od(json!({ "shape": "reprototyped" }))),
        dumped(" 01 02 03\n")
    );
    for shape in ["forged", "iterated"] {
        assert_eq!(
            rig.act(&od(json!({ "shape": shape }))),
            type_error("tx.exec expects request.stdin to be a string or a Uint8Array")
        );
    }
    assert_eq!(
        rig.act(&json!({ "exec": { "program": "wc", "args": ["-c"], "size": AUDIO_BOUND } })),
        dumped(&format!("{AUDIO_BOUND}\n"))
    );
}

#[test]
fn a_body_is_the_elements_of_the_view_at_the_call() {
    let server = serve(|_| vec![response("200 OK", &[], b""); 4]);
    let origin = server.origin.clone();
    let mut rig = Rig::new(fetching(&origin));
    for given in [
        json!({ "shape": "view" }),
        json!({ "binary": [1, 2, 3], "lying": true }),
        json!({ "binary": [1, 2, 3], "mutated": true }),
        json!({ "shape": "reprototyped" }),
        json!({ "shape": "forged" }),
        json!({ "shape": "iterated" }),
    ] {
        let mut fetch = json!({ "url": format!("{origin}/bytes"), "method": "POST" });
        fetch
            .as_object_mut()
            .expect("an object")
            .extend(given.as_object().expect("an object").clone());
        let shown = rig.act(&json!({ "fetch": fetch }));
        if given["shape"] == "forged" || given["shape"] == "iterated" {
            assert_eq!(
                shown,
                type_error("tx.fetch expects request.body to be a string or a Uint8Array")
            );
        } else {
            assert_eq!(shown["ok"]["status"], 200, "{shown}");
        }
    }
    let requests = server.requests();
    assert_eq!(requests.len(), 4);
    for request in &requests {
        assert!(request.ends_with("\n\u{1}\u{2}\u{3}"), "{request:?}");
    }
}

#[test]
fn a_detached_stdin_leaves_no_exception_behind() {
    let mut rig = running(&["od"]);
    let shown = rig.act(&json!({ "exec": { "program": "od", "shape": "detached" } }));
    assert_eq!(shown["ok"]["status"], 0, "{shown}");
    assert_eq!(
        rig.act(&json!({ "imported": true })),
        json!({ "ok": "loaded" })
    );
}

#[test]
fn a_detached_body_is_sent_empty() {
    let server = serve(|_| vec![response("200 OK", &[], b"")]);
    let origin = server.origin.clone();
    let mut rig = Rig::new(fetching(&origin));
    let shown = rig.act(&json!({ "fetch": { "url": format!("{origin}/bytes"), "method": "POST", "shape": "detached" } }));
    assert_eq!(shown["ok"]["status"], 200, "{shown}");
    let requests = server.requests();
    assert!(requests[0].ends_with("\r\n\n"), "{:?}", requests[0]);
}

#[test]
fn a_malformed_request_or_an_unknown_program_rejects() {
    let mut rig = running(&["tx-no-such-program", "printf"]);
    let missing = rig.act(&json!({ "exec": { "program": "tx-no-such-program" } }));
    assert!(
        missing["error"].as_str().is_some_and(
            |message| message.starts_with("tx.exec could not start \"tx-no-such-program\": ")
        ),
        "{missing}"
    );
    for (request, message) in [
        (json!("printf"), "tx.exec expects a request object"),
        (
            json!({ "program": 1 }),
            "tx.exec expects request.program to be a string",
        ),
        (
            json!({ "program": "printf", "args": "x" }),
            "tx.exec expects request.args to be an array of strings",
        ),
        (
            json!({ "program": "printf", "args": [1] }),
            "tx.exec expects request.args to be an array of strings",
        ),
        (
            json!({ "program": "printf", "cwd": 1 }),
            "tx.exec expects request.cwd to be a string",
        ),
        (
            json!({ "program": "printf", "stdin": 1 }),
            "tx.exec expects request.stdin to be a string or a Uint8Array",
        ),
        (
            json!({ "program": "printf", "stdin": [1] }),
            "tx.exec expects request.stdin to be a string or a Uint8Array",
        ),
        (
            json!({ "program": "printf", "attach": "yes" }),
            "tx.exec expects request.attach to be a boolean",
        ),
    ] {
        assert_eq!(rig.act(&json!({ "exec": request })), type_error(message));
    }
}

#[test]
fn collected_output_is_bounded_and_the_program_is_stopped() {
    let mut rig = running(&["head", "yes"]);
    let limit = (OUTPUT_BOUND + 1).to_string();
    for request in [
        json!({ "program": "head", "args": ["-c", limit, "/dev/zero"] }),
        json!({ "program": "yes" }),
    ] {
        let program = request["program"].as_str().expect("a program").to_owned();
        assert_eq!(
            rig.act(&json!({ "exec": request })),
            error(&format!(
                "tx.exec failed: {program:?} wrote more than {OUTPUT_BOUND} bytes to one stream, and was stopped"
            ))
        );
    }
    let exact = rig.act(&json!({ "exec": { "program": "head", "args": ["-c", OUTPUT_BOUND.to_string(), "/dev/zero"] } }));
    assert_eq!(exact["ok"]["stdout"], OUTPUT_BOUND);
}

#[test]
fn a_headless_command_waits_for_its_program_and_may_attach_it() {
    let mut rig = running(&["printf", "true"]);
    assert_eq!(
        rig.command(&json!({ "exec": { "program": "printf", "args": ["from a command"] } })),
        [json!({ "ok": { "status": 0, "stdout": "from a command", "stderr": "" } }).to_string()]
    );
    assert_eq!(
        rig.command(&json!({ "exec": { "program": "true", "attach": true } })),
        [json!({ "ok": { "status": 0, "stdout": "", "stderr": "" } }).to_string()]
    );
    assert_eq!(
        rig.command(&json!({ "exec": { "program": "true", "attach": true, "stdin": "x" } })),
        [
            json!({ "error": "tx.exec is refused: attach cannot be combined with stdin" })
                .to_string()
        ]
    );
    assert_eq!(
        rig.command(&json!({ "exec": { "program": "true", "attach": true, "binary": [0] } })),
        [
            json!({ "error": "tx.exec is refused: attach cannot be combined with stdin" })
                .to_string()
        ]
    );
    let gone = rig.command(
        &json!({ "exec": { "program": "true", "attach": true, "cwd": "/nonexistent-tx-path" } }),
    );
    assert!(gone[0].contains("tx.exec could not start"), "{gone:?}");
}

#[test]
fn the_isolate_resumes_and_reports_effects_through_its_trait() {
    let mut rig = Rig::new(Grant {
        clipboard: true,
        ..Grant::default()
    });
    assert_eq!(block_on(Isolate::resume(&mut rig.isolate)), Ok(false));
    rig.act(&json!({ "clip": "through the trait" }));
    assert_eq!(
        Isolate::effects(&mut rig.isolate),
        [Effect::Clipboard(String::from("through the trait"))]
    );
}

#[test]
fn a_rejection_left_unhandled_after_a_completion_fails_the_plugin() {
    let mut rig = Rig::new(Grant {
        plugins: true,
        ..Grant::default()
    });
    let reply = rig
        .isolate
        .call(
            Offer::Screen,
            "key",
            &[json!({ "key": json!({ "unhandled": true }).to_string() })],
        )
        .expect("the key is answered");
    assert_eq!(reply, Reply::Value(Value::Null));
    rig.woken.recv().expect("the listing completes");
    let failure = rig.isolate.resume().map_err(|failure| failure.message);
    assert_eq!(failure, Err(String::from("Error: after the answer")));
    let again = rig.isolate.resume().map_err(|failure| failure.message);
    assert_eq!(again, Err(String::from("Error: after the answer")));
}

fn loaded(grant: Grant, source: &str) -> Result<DesktopIsolate, tx_plugin::Failure> {
    let market = tempfile::tempdir().expect("a temporary directory");
    fs::write(market.path().join("index.ts"), source).expect("the entry is written");
    Desktop::new("3.0.0-test", Limits::default())
        .serving(None, Arc::new(listing))
        .start(&Plugin {
            marketplace: market.path().to_path_buf(),
            entry: Some(String::from("index.ts")),
            grant,
            ..Plugin::default()
        })
}

const AWAITED: &str = r#"
const listed = await tx.plugins.list();
const ran = await tx.exec({ program: "printf", args: ["%s", "ran"] });
const fetched = await tx.fetch({ url: "ORIGIN/" });
const refused = await tx.fetch({ url: "https://elsewhere.example/" }).then(() => "fetched", (error) => error.message);
const shown = JSON.stringify({ listed: listed.map((plugin) => plugin.name), ran: ran.stdout, fetched: fetched.text, refused });
tx.mount({ view: () => ({ type: "text", text: shown }) });
"#;

#[test]
fn an_entry_module_may_await_each_capability_before_it_offers_a_screen() {
    let server = serve(|_| vec![response("200 OK", &[], b"fetched")]);
    let source = AWAITED.replace("ORIGIN", &server.origin);
    let mut isolate = loaded(
        Grant {
            plugins: true,
            exec: vec![String::from("printf")],
            ..fetching(&server.origin)
        },
        &source,
    )
    .expect("the plugin starts once its awaited capabilities complete");
    let Ok(Reply::Value(described)) =
        isolate.call(Offer::Screen, "view", &[json!({"columns": 80, "rows": 24})])
    else {
        panic!("the view answers");
    };
    let shown: Value =
        serde_json::from_str(described["text"].as_str().expect("a text node")).expect("JSON");
    assert_eq!(
        shown,
        json!({
            "listed": ["notes", "board"],
            "ran": "ran",
            "fetched": "fetched",
            "refused": "tx.fetch is refused: https://elsewhere.example is not an origin the plugin declared",
        })
    );
    server.requests();
}

#[test]
fn an_entry_module_that_runs_past_the_time_bound_after_an_awaited_capability_is_stopped() {
    let failure = loaded(
        Grant {
            plugins: true,
            ..Grant::default()
        },
        "await tx.plugins.list();\nfor (;;) {}\n",
    )
    .err()
    .expect("the plugin is stopped");
    assert_eq!(failure.cause, tx_plugin::Cause::Time, "{failure:?}");
}

#[test]
fn a_refused_capability_awaited_by_an_entry_module_fails_the_load_with_its_message() {
    let failure = loaded(Grant::default(), "await tx.plugins.list();\n")
        .err()
        .expect("the load fails");
    assert!(
        failure
            .message
            .contains("tx.plugins is refused: the plugin has not declared the plugins capability"),
        "{failure:?}"
    );
}

fn every_failure_rejected() -> Value {
    let thrown = [
        "write getter",
        "write trap",
        "fetch getter",
        "fetch trap",
        "headers getter",
        "headers trap",
        "exec getter",
        "exec trap",
        "spawn getter",
        "spawn trap",
        "marketplace trap",
        "module trap",
    ];
    let mut outcomes = serde_json::Map::new();
    for probe in [
        "read",
        "remove",
        "list",
        "key",
        "write",
        "fetch",
        "headers",
        "body",
        "exec",
        "args",
        "stdin",
        "spawn",
        "marketplace",
        "module",
    ] {
        for input in ["getter", "trap", "revoked", "number"] {
            let name = format!("{probe} {input}");
            let mut outcome = String::from("rejected TypeError");
            if thrown.contains(&name.as_str()) {
                outcome = format!("rejected {input}");
            }
            outcomes.insert(name, Value::String(outcome));
        }
    }
    Value::Object(outcomes)
}

#[test]
fn a_throwing_getter_a_throwing_proxy_or_a_wrong_argument_rejects_and_never_throws() {
    let mut rig = Rig::new(Grant::default());
    assert_eq!(
        rig.act(&json!({ "hostile": true })),
        json!({ "ok": every_failure_rejected() })
    );
    assert_eq!(rig.isolate.effects(), []);
}
