use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use flate2::{read::GzDecoder, write::GzDecoder as Decoding};
use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Cause, Clock, Desktop, Ending, Failure, Grant, Identity, Invocation, Limits, Origins, Plugin,
    Reception, Stopping, Streams, Terminal,
};

const PATIENCE: Duration = Duration::from_secs(60);
const SERVING: &str = r#"
let listener: any;
let log = (_: unknown): void => undefined;
const gates: Record<string, { promise: Promise<void>; open: () => void }> = {};
const gate = (name: string) => {
  let open = (): void => undefined;
  const promise = new Promise<void>((resolve) => { open = resolve; });
  return (gates[name] ??= { promise, open });
};
const all = async (body: AsyncIterable<FetchChunk>): Promise<string> => {
  let text = "";
  for await (const chunk of body) text += chunk.text;
  return text;
};
tx.command(async (invocation) => {
  log = (value) => invocation.out(JSON.stringify(value));
  listener = await tx.listen({
    address: invocation.args[0],
    answer: (request) => {
      if (request.url === "/close") {
        listener.close();
        return {};
      }
      if (request.url.startsWith("/open/")) {
        gate(request.url.substring(6)).open();
        return {};
      }
      return answer(request);
    },
  });
  log(listener.address);
  await listener.wait();
  return 0;
});
"#;

struct Told(mpsc::Sender<Value>);

impl Streams for Told {
    fn out(&mut self, text: &str) {
        let value = serde_json::from_str(text).unwrap_or_else(|_| Value::from(text));
        drop(self.0.send(value));
    }

    fn err(&mut self, _: &str) {}

    fn print(&mut self, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

fn any() -> Grant {
    Grant {
        listen: Origins::Any,
        ..Grant::default()
    }
}

fn written(source: &str, grant: Grant) -> (TempDir, Plugin) {
    let market = tempfile::tempdir().expect("a temporary directory");
    fs::write(market.path().join("index.ts"), source).expect("the entry is written");
    let plugin = Plugin {
        identity: Identity {
            marketplace: String::from("tools"),
            plugin: String::from("hooks"),
        },
        marketplace: market.path().to_path_buf(),
        entry: Some(String::from("index.ts")),
        grant,
        ..Plugin::default()
    };
    (market, plugin)
}

struct Setting {
    reception: Reception,
    limits: Limits,
    grant: Grant,
    address: String,
}

impl Default for Setting {
    fn default() -> Self {
        Self {
            reception: Reception::default(),
            limits: Limits {
                time: PATIENCE,
                ..Limits::default()
            },
            grant: any(),
            address: String::from("127.0.0.1:0"),
        }
    }
}

struct Server {
    address: String,
    said: mpsc::Receiver<Value>,
    lines: mpsc::Receiver<String>,
    running: JoinHandle<Result<Ending, Failure>>,
}

fn started(source: &str, setting: Setting) -> Server {
    let engine = Desktop::new("3.0.0-test", setting.limits).receiving(setting.reception);
    run(engine, source, setting)
}

fn run(engine: Desktop, source: &str, setting: Setting) -> Server {
    let (market, plugin) = written(source, setting.grant);
    let (tell, said) = mpsc::channel();
    let (report, lines) = mpsc::channel();
    let engine = engine.reporting(Arc::new(move |line| drop(report.send(line.to_owned()))));
    let invocation = Invocation {
        args: vec![setting.address],
        cwd: String::from("/"),
        terminal: Terminal::default(),
    };
    let running = thread::spawn(move || {
        let _market = market;
        engine
            .start(&plugin)?
            .command(&invocation, Box::new(Told(tell)))
    });
    Server {
        address: String::new(),
        said,
        lines,
        running,
    }
}

fn serving_with(answer: &str, setting: Setting) -> Server {
    let mut server = started(&format!("{answer}{SERVING}"), setting);
    let said = server.said();
    said.as_str()
        .expect("an address")
        .clone_into(&mut server.address);
    server
}

fn serving(answer: &str) -> Server {
    serving_with(answer, Setting::default())
}

impl Server {
    fn said(&self) -> Value {
        self.said
            .recv_timeout(PATIENCE)
            .expect("the plugin says something")
    }

    fn line(&self) -> String {
        self.lines
            .recv_timeout(PATIENCE)
            .expect("a line is written")
    }

    fn connect(&self) -> Client {
        Client::to(&self.address)
    }

    fn get(&self, path: &str) -> Response {
        self.connect().get(path)
    }

    fn joined(self) -> (Result<Ending, Failure>, Vec<Value>, Vec<String>) {
        let ending = self.running.join().expect("the plugin's thread ends");
        (
            ending,
            self.said.iter().collect(),
            self.lines.iter().collect(),
        )
    }

    fn end(self) {
        assert_eq!(self.get("/close").status, 200);
        assert_eq!(self.joined(), (Ok(Ending::Status(0)), vec![], vec![]));
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Response {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Response {
    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).expect("the body is text")
    }

    fn header(&self, name: &str) -> Vec<&str> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .filter(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
            .collect()
    }
}

struct Client(BufReader<TcpStream>);

impl Client {
    fn to(address: &str) -> Self {
        let stream = TcpStream::connect(address).expect("the listener accepts");
        stream
            .set_read_timeout(Some(PATIENCE))
            .expect("a read timeout");
        Self(BufReader::new(stream))
    }

    fn send(&mut self, bytes: impl AsRef<[u8]>) {
        self.0
            .get_mut()
            .write_all(bytes.as_ref())
            .expect("the request is sent");
    }

    fn head(&mut self) -> Response {
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            let read = self.0.read_line(&mut head).expect("a line of the head");
            assert_ne!(read, 0, "the connection closed after {head:?}");
        }
        let status = head
            .get(9..12)
            .and_then(|status| status.parse().ok())
            .expect("a status");
        Response {
            status,
            head,
            body: Vec::new(),
        }
    }

    fn chunk(&mut self) -> Vec<u8> {
        let mut size = String::new();
        self.0.read_line(&mut size).expect("a chunk's size");
        let size = usize::from_str_radix(size.trim_end(), 16).expect("a size");
        let mut bytes = vec![0; size + 2];
        self.0.read_exact(&mut bytes).expect("a chunk");
        bytes.truncate(size);
        bytes
    }

    fn response(&mut self) -> Response {
        let mut response = self.head();
        if response.header("transfer-encoding") == ["chunked"] {
            loop {
                let chunk = self.chunk();
                if chunk.is_empty() {
                    return response;
                }
                response.body.extend(chunk);
            }
        }
        let length = response
            .header("content-length")
            .first()
            .map_or(0, |length| length.parse().expect("a length"));
        response.body = vec![0; length];
        self.0
            .read_exact(&mut response.body)
            .expect("the whole body");
        response
    }

    fn get(&mut self, path: &str) -> Response {
        self.send(format!("GET {path} HTTP/1.1\r\nhost: example.com\r\n\r\n"));
        self.response()
    }

    fn rest(&mut self) -> Vec<u8> {
        let mut rest = Vec::new();
        drop(self.0.read_to_end(&mut rest));
        rest
    }

    fn waits(&self, waits: bool) {
        self.0
            .get_ref()
            .set_nonblocking(!waits)
            .expect("the socket's mode is set");
    }

    fn done_sending(&self) {
        self.0
            .get_ref()
            .shutdown(Shutdown::Write)
            .expect("the sending side closes");
    }
}

#[test]
fn a_command_answers_requests_until_its_listener_closes() {
    let server = serving(
        r"const answer = (request: Incoming): Answer => ({ body: `${request.method} ${request.url}` });",
    );
    let mut client = server.connect();
    assert_eq!(client.get("/a?b=c%20d").text(), "GET /a?b=c%20d");
    assert_eq!(client.get("/").text(), "GET /");
    assert_eq!(server.get("//x/../y").text(), "GET //x/../y");
    server.end();
    assert_eq!(client.rest(), b"");
}

const ECHO: &str = r"
const answer = async (request: Incoming): Promise<Answer> => {
  const { method, url, headers } = request;
  return { body: JSON.stringify({ method, url, headers, body: await all(request.body) }) };
};
";

fn echoed(client: &mut Client, request: impl AsRef<[u8]>) -> Value {
    client.send(request);
    serde_json::from_str(client.response().text()).expect("the echo is JSON")
}

#[test]
fn a_request_reaches_the_plugin_as_it_was_sent() {
    let server = serving(ECHO);
    let mut client = server.connect();
    assert_eq!(
        echoed(
            &mut client,
            "PuRGe /p%20q/../r?a=1&a=2 HTTP/1.1\r\nHost: Example.com:81\r\nX-One: a\r\nCookie: b=1\r\nx-one:  c \r\ncookie: d=2\r\nx-empty:\r\n\r\n"
        ),
        json!({
            "method": "PuRGe",
            "url": "/p%20q/../r?a=1&a=2",
            "headers": { "host": "Example.com:81", "x-one": "a, c", "cookie": "b=1; d=2", "x-empty": "" },
            "body": "",
        })
    );
    let whole = echoed(
        &mut client,
        "GET http://example.org:8080/a?b HTTP/1.1\r\nhost: example.com\r\n\r\n",
    );
    assert_eq!(whole["url"], json!("/a?b"));
    assert_eq!(whole["headers"], json!({ "host": "example.org:8080" }));
    for (target, url) in [("", "/"), ("?q", "/?q"), ("?", "/?")] {
        let request =
            format!("GET http://example.org{target} HTTP/1.1\r\nhost: example.org\r\n\r\n");
        assert_eq!(echoed(&mut client, request)["url"], json!(url));
    }
    let star = echoed(
        &mut client,
        "OPTIONS * HTTP/1.1\r\nhost: example.com\r\n\r\n",
    );
    assert_eq!(star["url"], json!("*"));
    for host in [
        "[::1]",
        "[::ffff:1.2.3.4]:8080",
        "a:",
        "a:080",
        "1.2.3.4:65535",
        "",
    ] {
        let request = format!("GET / HTTP/1.1\r\nhost: {host}\r\n\r\n");
        assert_eq!(echoed(&mut client, request)["headers"]["host"], json!(host));
    }
    let old = echoed(&mut server.connect(), "\r\nGET /old HTTP/1.0\r\n\r\n");
    assert_eq!(old["headers"], json!({}));
    server.end();
}

#[test]
fn a_header_value_is_utf_8_text_and_what_is_not_becomes_a_replacement_character() {
    let server = serving(ECHO);
    let mut request =
        b"GET / HTTP/1.1\r\nhost: example.com\r\nx-text: gr\xc3\xbc\xc3\x9fe\r\nx-other: a"
            .to_vec();
    request.extend_from_slice(b"\xffb\r\n\r\n");
    let headers = &echoed(&mut server.connect(), request)["headers"];
    assert_eq!(headers["x-text"], json!("grüße"));
    assert_eq!(headers["x-other"], json!("a\u{fffd}b"));
    server.end();
}

#[test]
fn a_request_body_arrives_as_chunks_whichever_way_it_is_framed() {
    let server = serving(ECHO);
    let mut client = server.connect();
    client.send("POST / HTTP/1.1\r\nhost: example.com\r\ncontent-length: 8\r\n\r\nab\u{e9}");
    client.send("cdef");
    assert_eq!(
        serde_json::from_str::<Value>(client.response().text()).expect("JSON")["body"],
        json!("ab\u{e9}cdef")
    );
    client.send(
        "POST / HTTP/1.1\r\nhost: example.com\r\ntransfer-encoding: Chunked\r\n\r\n3;x=y\r\none\r\n",
    );
    client.send("4\r\n two\r\n4\r\n\r\n\r\n\r\n0\r\ntrailer: ignored\r\n\r\nGET /pipelined HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(
        serde_json::from_str::<Value>(client.response().text()).expect("JSON")["body"],
        json!("one two\r\n\r\n")
    );
    let pipelined: Value = serde_json::from_str(client.response().text()).expect("JSON");
    assert_eq!(pipelined["url"], json!("/pipelined"));
    client.send("POST / HTTP/1.1\nhost: example.com\ncontent-length: 2\n\n");
    client.send(b"a\xc3");
    assert_eq!(
        serde_json::from_str::<Value>(client.response().text()).expect("JSON")["body"],
        json!("a\u{fffd}")
    );
    client.send(
        "POST / HTTP/1.1\r\nhost: example.com\r\nexpect: 100-continue\r\ncontent-length: 2\r\n\r\n",
    );
    assert_eq!(client.head().status, 100);
    client.send("ok");
    let continued = client.response();
    assert_eq!(continued.status, 200);
    assert!(continued.text().contains("\"body\":\"ok\""));
    server.end();
}

#[test]
fn requests_on_one_connection_are_answered_in_order_and_several_connections_interleave() {
    let server = serving(
        r#"const answer = async (request: Incoming): Promise<Answer> => {
  log(`began ${request.url}`);
  if (request.url === "/slow") await gate("slow").promise;
  return { body: request.url };
};"#,
    );
    let mut slow = server.connect();
    slow.send("GET /slow HTTP/1.1\r\nhost: example.com\r\n\r\nGET /after HTTP/1.1\r\nhost: example.com\r\n\r\n");
    assert_eq!(server.said(), json!("began /slow"));
    let mut quick = server.connect();
    assert_eq!(quick.get("/quick").text(), "/quick");
    assert_eq!(server.said(), json!("began /quick"));
    assert_eq!(server.get("/open/slow").status, 200);
    assert_eq!(slow.response().text(), "/slow");
    assert_eq!(slow.response().text(), "/after");
    assert_eq!(server.said(), json!("began /after"));
    server.end();
}

#[test]
fn the_host_answers_a_head_it_cannot_accept_and_the_plugin_never_hears_of_it() {
    let server = serving_with(
        r"const answer = (request: Incoming): Answer => { log(request.url); return {}; };",
        impatient(|reception| reception.linger = PATIENCE),
    );
    let long = "x".repeat(64 * 1024);
    let many = "a: b\r\n".repeat(4096);
    let heads = [
        (400, "nonsense\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\n\r\n".to_owned()),
        (
            400,
            "GET / HTTP/1.1\r\nhost: a\r\nhost: a\r\n\r\n".to_owned(),
        ),
        (400, "GET / HTTP/1.1\r\nhost: a b\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: user@a\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: a:port\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: a:65536\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: a:+80\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: a:80:80\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: :80\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: ::1\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: [::1\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: [::1]80\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: [::1%1]\r\n\r\n".to_owned()),
        (400, "GET / HTTP/1.1\r\nhost: [1.2.3]\r\n\r\n".to_owned()),
        (
            400,
            "GET http://a:port/ HTTP/1.1\r\nhost: a\r\n\r\n".to_owned(),
        ),
        (
            400,
            "GET http://a:99999/ HTTP/1.1\r\nhost: a\r\n\r\n".to_owned(),
        ),
        (
            400,
            "GET http://[::g]/ HTTP/1.1\r\nhost: a\r\n\r\n".to_owned(),
        ),
        (
            400,
            "GET http://user@a/ HTTP/1.1\r\nhost: a\r\n\r\n".to_owned(),
        ),
        (400, "GET /a#b HTTP/1.1\r\nhost: a\r\n\r\n".to_owned()),
        (400, "GET * HTTP/1.1\r\nhost: a\r\n\r\n".to_owned()),
        (
            400,
            "CONNECT a:80 HTTP/1.1\r\nhost: a:80\r\n\r\n".to_owned(),
        ),
        (400, "GET / HTTP/2.0\r\nhost: a\r\n\r\n".to_owned()),
        (400, "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n".to_owned()),
        (
            400,
            "GET / HTTP/1.1\r\nhost: a\r\nbad name: b\r\n\r\n".to_owned(),
        ),
        (
            400,
            "POST / HTTP/1.1\r\nhost: a\r\ncontent-length: x\r\n\r\n".to_owned(),
        ),
        (
            400,
            "POST / HTTP/1.1\r\nhost: a\r\ncontent-length: 1\r\ncontent-length: 2\r\n\r\n"
                .to_owned(),
        ),
        (
            400,
            "POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: gzip\r\n\r\n".to_owned(),
        ),
        (
            400,
            "POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: gzip, chunked\r\n\r\n".to_owned(),
        ),
        (
            431,
            format!("GET / HTTP/1.1\r\nhost: a\r\nx: {long}\r\n\r\n"),
        ),
        (431, format!("GET / HTTP/1.1\r\nhost: a\r\n{many}\r\n")),
        (431, format!("GET /{long} HTTP/1.1\r\nhost: a\r\n\r\n")),
    ];
    for (status, head) in heads {
        let mut client = server.connect();
        client.send(&head);
        let shown = head.get(..60).unwrap_or(&head);
        let response = client.response();
        assert_eq!(response.status, status, "{shown:?}");
        assert_eq!(response.body, b"", "{shown:?}");
        assert_eq!(client.rest(), b"", "{shown:?}");
    }
    server.end();
}

#[test]
fn a_head_just_within_its_bound_is_accepted() {
    let server = serving(
        "const answer = (request: Incoming): Answer => ({ body: String(request.headers.x.length) });",
    );
    let start = "GET / HTTP/1.1\r\nhost: a\r\nx: ";
    let room = 64 * 1024 - start.len() - 4;
    let mut client = server.connect();
    client.send(format!("{start}{}\r\n\r\n", "x".repeat(room)));
    assert_eq!(client.response().text(), room.to_string());
    let many = "x: b\r\n".repeat(4095);
    client.send(format!("GET / HTTP/1.1\r\nhost: a\r\n{many}\r\n"));
    assert_eq!(client.response().text(), (4095 * 3 - 2).to_string());
    server.end();
}

fn impatient(change: impl FnOnce(&mut Reception)) -> Setting {
    let mut setting = Setting::default();
    change(&mut setting.reception);
    setting
}

#[test]
fn a_head_that_takes_too_long_is_answered_with_408_and_an_idle_connection_is_closed_silently() {
    let brief = Duration::from_millis(20);
    let server = serving_with(
        "const answer = (): Answer => ({});",
        impatient(|reception| reception.head = brief),
    );
    for begun in ["G", "\r\n", "GET / HTTP/1.1\r\nhost: a\r\n"] {
        let mut client = server.connect();
        client.send(begun);
        assert_eq!(client.response().status, 408);
        assert_eq!(client.rest(), b"");
    }
    drop(server);
    let server = serving_with(
        "const answer = (): Answer => ({});",
        impatient(|reception| reception.idle = brief),
    );
    assert_eq!(server.connect().rest(), b"");
    let answer = std::iter::from_fn(|| {
        let mut client = server.connect();
        let request = b"GET / HTTP/1.1\r\nhost: a\r\n\r\n";
        let _ = client.0.get_mut().write_all(request);
        Some(client.rest())
    })
    .find(|answer| !answer.is_empty())
    .expect("a connection that was not idle for too long");
    assert!(answer.starts_with(b"HTTP/1.1 200 OK\r\n"));
    assert!(answer.ends_with(b"\r\n\r\n"));
}

const UPLOAD: &str = r#"
const step = (s: IteratorResult<FetchChunk, unknown>) => s.done ? "done" : s.value.text;
const failure = (error: Error) => error.message;
const answer = async (request: Incoming): Promise<Answer> => {
  const { body, url } = request;
  if (url === "/cut") {
    const seen = [];
    log(await body.next().then(step, failure));
    for (let turn = 0; turn < 3; turn += 1) seen.push(await body.next().then(step, failure));
    log(seen);
  }
  if (url === "/break") for await (const _ of body) break;
  if (url === "/return") log(step(await body.return!()));
  if (url === "/pending") {
    const pending = body.next();
    log(step(await body.return!()));
    log(step(await pending));
  }
  if (url === "/unread") return { body: "unread" };
  if (url === "/after") {
    void request.wait().then(async (how) => {
      log([how, await body.next().then(step, failure), await body.next().then(step, failure)]);
    });
    return { body: "early" };
  }
  return { body: "answered" };
};
"#;
const CUT_SHORT: &str = "the request's body was cut short or is malformed";

#[test]
fn a_malformed_body_or_one_cut_short_fails_its_iteration_once() {
    let server = serving_with(UPLOAD, impatient(|reception| reception.linger = PATIENCE));
    let mut malformed = server.connect();
    malformed
        .send("POST /cut HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n2\r\nok\r\n");
    assert_eq!(server.said(), json!("ok"));
    malformed.send("nope\r\n");
    assert_eq!(server.said(), json!([CUT_SHORT, "done", "done"]));
    assert_eq!(malformed.response().text(), "answered");
    assert_eq!(malformed.rest(), b"");
    let mut short = server.connect();
    short.send("POST /cut HTTP/1.1\r\nhost: a\r\ncontent-length: 10\r\n\r\nok");
    assert_eq!(server.said(), json!("ok"));
    short.done_sending();
    let said = server.said();
    assert!(!said[0].is_null());
    assert_ne!(said[0], json!("done"));
    assert_eq!(said[1], json!("done"));
    server.end();
}

#[test]
fn a_client_that_reads_nothing_until_its_upload_is_done_is_not_stuck() {
    const SIZE: usize = 32 * 1024 * 1024;
    let server = serving_with(UPLOAD, impatient(|reception| reception.linger = PATIENCE));
    for path in ["/break", "/return", "/pending"] {
        let mut client = server.connect();
        client.send(format!(
            "POST {path} HTTP/1.1\r\nhost: a\r\ncontent-length: {SIZE}\r\n\r\n"
        ));
        client.send(vec![b'x'; SIZE]);
        assert_eq!(client.response().text(), "answered", "{path}");
    }
    assert_eq!(server.said(), json!("done"));
    assert_eq!(server.said(), json!("done"));
    assert_eq!(server.said(), json!("done"));
    server.end();
}

#[test]
fn a_connection_closes_after_an_answer_given_before_the_whole_body_arrived() {
    let server = serving_with(UPLOAD, impatient(|reception| reception.linger = PATIENCE));
    let mut client = server.connect();
    client.send("POST /unread HTTP/1.1\r\nhost: a\r\ncontent-length: 10\r\n\r\nhalf");
    assert_eq!(client.response().text(), "unread");
    assert_eq!(client.rest(), b"");
    let mut whole = server.connect();
    whole.send("POST /unread HTTP/1.1\r\nhost: a\r\ncontent-length: 4\r\n\r\nhalf");
    assert_eq!(whole.response().text(), "unread");
    assert_eq!(whole.get("/unread").text(), "unread");
    server.end();
}

#[test]
fn a_body_not_taken_when_the_answer_is_sent_fails_its_iteration_once() {
    let server = serving_with(UPLOAD, impatient(|reception| reception.linger = PATIENCE));
    let mut client = server.connect();
    client.send("POST /after HTTP/1.1\r\nhost: a\r\ncontent-length: 4\r\n\r\nhalf");
    assert_eq!(client.response().text(), "early");
    assert_eq!(
        server.said(),
        json!([
            "sent",
            "the request ended before the plugin had taken its whole body",
            "done"
        ])
    );
    assert_eq!(client.get("/after").text(), "early");
    assert_eq!(server.said(), json!(["sent", "done", "done"]));
    server.end();
}

#[test]
fn a_body_that_arrives_faster_than_the_plugin_reads_it_waits_with_the_sender() {
    const SIZE: usize = 128 * 1024 * 1024;
    let server = serving(
        r#"const answer = async (request: Incoming): Promise<Answer> => {
  log("holding");
  await gate("read").promise;
  let total = 0;
  for await (const chunk of request.body) total += chunk.bytes.length;
  return { body: String(total) };
};"#,
    );
    let mut client = server.connect();
    client.send(format!(
        "PUT / HTTP/1.1\r\nhost: a\r\ncontent-length: {SIZE}\r\n\r\n"
    ));
    assert_eq!(server.said(), json!("holding"));
    let block = vec![b'x'; 65536];
    let mut other = server.connect();
    let mut sent = 0;
    client.waits(false);
    loop {
        let before = sent;
        while let Ok(length) = client.0.get_mut().write(&block) {
            sent += length;
            assert!(sent < SIZE, "the sender never had to wait");
        }
        assert_eq!(other.get("/open/other").status, 200);
        if sent == before {
            break;
        }
    }
    client.waits(true);
    assert_eq!(server.get("/open/read").status, 200);
    client.send(vec![b'x'; SIZE - sent]);
    assert_eq!(client.response().text(), SIZE.to_string());
    server.end();
}

#[test]
fn an_answer_carries_its_status_and_headers_as_given_and_the_host_frames_the_body() {
    let server = serving(
        r#"const answer = (): Answer => ({
  status: 299,
  headers: {
    "Set-Cookie": ["a=1", "b=2"], "x-text": "grüße", "x-none": [], "content-type": "text/plain",
    connection: "close", "content-length": "9999", "keep-alive": "timeout=1", te: "x", trailer: "x",
    "transfer-encoding": "gzip", upgrade: "websocket",
  },
  body: "ok",
});"#,
    );
    let mut client = server.connect();
    for _ in 0..2 {
        client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
        let response = client.response();
        assert_eq!(response.head.lines().next(), Some("HTTP/1.1 299 "));
        let mut names: Vec<_> = response
            .head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .map(|(name, _)| name)
            .collect();
        names.sort_unstable();
        names.retain(|name| *name != "date");
        assert_eq!(
            names,
            [
                "content-length",
                "content-type",
                "set-cookie",
                "set-cookie",
                "x-text"
            ]
        );
        assert_eq!(response.header("set-cookie"), ["a=1", "b=2"]);
        assert_eq!(response.header("x-text"), ["grüße"]);
        assert_eq!(response.text(), "ok");
    }
    server.end();
}

#[test]
fn an_answer_that_may_have_no_body_is_sent_without_one() {
    let server = serving(
        r#"
const streamed = (label: string) => ({
  [Symbol.asyncIterator]: () => ({
    next: async () => { log(`${label} asked`); return { done: true as const, value: undefined }; },
    return: async () => { log(`${label} returned`); return { done: true as const, value: undefined }; },
  }),
});
const bodies: Record<string, () => Answer["body"]> = {
  none: () => undefined, text: () => "héllo", bytes: () => new Uint8Array(70000), stream: () => streamed("stream"),
};
const answer = (request: Incoming): Answer => {
  const [, status, body] = request.url.split("/");
  return { status: Number(status), body: bodies[body]() };
};"#,
    );
    let mut client = server.connect();
    for (method, path, length) in [
        ("HEAD", "/200/none", Some("0")),
        ("HEAD", "/200/text", Some("6")),
        ("HEAD", "/200/bytes", Some("70000")),
        ("HEAD", "/200/stream", None),
        ("HEAD", "/204/text", None),
        ("HEAD", "/205/text", Some("0")),
        ("HEAD", "/304/text", None),
        ("GET", "/200/none", Some("0")),
        ("GET", "/204/text", None),
        ("GET", "/204/none", None),
        ("GET", "/205/text", Some("0")),
        ("GET", "/205/stream", Some("0")),
        ("GET", "/304/bytes", None),
        ("GET", "/304/stream", None),
    ] {
        client.send(format!("{method} {path} HTTP/1.1\r\nhost: a\r\n\r\n"));
        let response = client.head();
        assert_eq!(
            response.header("content-length").first().copied(),
            length,
            "{method} {path}"
        );
        assert_eq!(
            response.header("transfer-encoding"),
            Vec::<&str>::new(),
            "{method} {path}"
        );
    }
    assert_eq!(client.get("/200/text").text(), "héllo");
    for _ in 0..3 {
        assert_eq!(server.said(), json!("stream returned"));
    }
    server.end();
}

#[test]
fn text_is_sent_as_utf_8_whole_and_lone_surrogates_are_replaced() {
    let server = serving(
        r#"const answer = (request: Incoming): Answer => {
  const units = Number(request.url.slice(1));
  return { body: `${"x".repeat(units)}😀\ud83d€`.repeat(4) };
};"#,
    );
    let mut client = server.connect();
    for units in [0, 21_843, 21_844, 21_845, 100_000] {
        let expected = format!("{}😀\u{fffd}€", "x".repeat(units)).repeat(4);
        assert_eq!(client.get(&format!("/{units}")).text(), expected);
    }
    server.end();
}

#[test]
fn an_array_larger_than_half_the_plugin_s_memory_is_sent_from_where_it_is() {
    const SIZE: usize = 40 * 1024 * 1024;
    let server = serving(
        r"
const large = new Uint8Array(40 * 1024 * 1024 + 2);
for (let at = 0; at < large.length; at += 4093) large[at] = at & 255;
const view = large.subarray(1, large.length - 1);
const answer = (request: Incoming): Answer => {
  if (request.url === '/whole') return { body: view };
  return { body: (async function* () { yield view; yield view; })() };
};",
    );
    let mut whole = vec![0; SIZE + 2];
    for at in (0..whole.len()).step_by(4093) {
        whole[at] = u8::try_from(at & 255).expect("a byte");
    }
    let expected = &whole[1..=SIZE];
    let mut client = server.connect();
    let response = client.get("/whole");
    assert_eq!(response.header("content-length"), [SIZE.to_string()]);
    assert!(response.body == expected);
    let streamed = client.get("/streamed").body;
    assert!(streamed == [expected, expected].concat());
    server.end();
}

#[test]
fn a_streamed_body_sends_its_headers_first_and_then_each_chunk_as_it_is_given() {
    let server = serving(
        r#"
let asking = 0;
const answer = (): Answer => {
  const chunks = ["text", new Uint8Array(0), "", new Uint8Array([98, 105]), { bytes: new Uint8Array([33]), text: "?" }];
  return { status: 201, body: { [Symbol.asyncIterator]: () => ({
    next: async () => {
      asking += 1;
      if (asking > 1) log("two at once");
      await gate(`chunk${chunks.length}`).promise;
      asking -= 1;
      const value = chunks.shift();
      return value === undefined ? { done: true as const, value } : { done: false as const, value };
    },
  }) } };
};"#,
    );
    let mut client = server.connect();
    client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
    let head = client.head();
    assert_eq!(head.status, 201);
    assert_eq!(head.header("content-length"), Vec::<&str>::new());
    server.get("/open/chunk5");
    assert_eq!(client.chunk(), b"text");
    server.get("/open/chunk4");
    server.get("/open/chunk3");
    server.get("/open/chunk2");
    assert_eq!(client.chunk(), b"bi");
    server.get("/open/chunk1");
    assert_eq!(client.chunk(), b"!");
    server.get("/open/chunk0");
    assert_eq!(client.chunk(), b"");
    assert_eq!(client.get("/again").status, 201);
    server.end();
}

#[test]
fn a_client_that_reads_again_is_sent_more_and_one_that_leaves_ends_the_body() {
    let server = serving(
        r#"
let given = 0;
const block = new Uint8Array(65536);
const answer = (request: Incoming): Answer => {
  if (request.url === "/given") return { body: String(given) };
  return { body: (async function* () {
    try { for (; given < 1048576; given += 1) yield block; } finally { log(["ended", given < 1048576]); }
  })() };
};"#,
    );
    let mut client = server.connect();
    client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(client.head().status, 200);
    let given = || -> usize { server.get("/given").text().parse().expect("a count") };
    let before = given();
    for _ in 0..before + 256 {
        assert_eq!(client.chunk().len(), 65536);
    }
    assert!((before + 256..1_048_576).contains(&given()));
    drop(client);
    assert_eq!(server.said(), json!(["ended", true]));
    server.end();
}

const WRONG: &str = r#"
const wrong: Record<string, () => unknown> = {
  throws: () => { throw new Error("first\nsecond \u001b[31m"); },
  rejects: () => Promise.reject(new Error("rejected")),
  value: () => { throw 7; },
  nothing: () => undefined,
  text: () => "text",
  status: () => ({ status: 199 }),
  high: () => ({ status: 600 }),
  part: () => ({ status: 200.5 }),
  name: () => ({ headers: { "bad name": "x" } }),
  break: () => ({ headers: { x: "a\r\nb: c" } }),
  number: () => ({ headers: { x: 1 } }),
  list: () => ({ headers: { x: ["a", 1] } }),
  array: () => ({ headers: ["a"] }),
  scalar: () => ({ headers: "a" }),
  large: () => ({ headers: { x: "x".repeat(65536) } }),
  many: () => ({ headers: { x: Array(4097).fill("") } }),
  lone: () => ({ headers: { x: "\ud800" } }),
  body: () => ({ body: 1 }),
  plain: () => ({ body: {} }),
  iterator: () => ({ body: { [Symbol.asyncIterator]: () => 1 } }),
  next: () => ({ body: { [Symbol.asyncIterator]: () => ({ return: () => { log("returned"); return {}; } }) } }),
  getter: () => ({ body: { [Symbol.asyncIterator]: () => ({
    get next() { throw new Error("no next"); },
    return: () => { log("closed"); return {}; },
  }) } }),
  detached: () => { const bytes = new Uint8Array([1, 2]); bytes.buffer.transfer(); return { body: bytes }; },
  shrunk: () => {
    const buffer = new (ArrayBuffer as any)(4, { maxByteLength: 4 });
    const bytes = new Uint8Array(buffer, 2, 2);
    buffer.resize(1);
    return { body: bytes };
  },
  taking: () => ({ body: { [Symbol.asyncIterator]: () => { throw new Error("not taken"); } } }),
  gzip: () => ({ gzip: 1 }),
  streamed: () => ({ status: 1, body: (async function* () { yield "x"; })() }),
};
const answer = (request: Incoming): any => wrong[request.url.split("/")[1]]();
"#;

#[test]
fn an_answer_that_fails_is_one_failed_request_and_says_why_only_on_standard_error() {
    let server = serving(WRONG);
    let status = "the answer's status is not a whole number from 200 to 599";
    let headers = "the answer's headers are not an object of strings and arrays of strings";
    let body = "the answer's body is not a string, a Uint8Array or an async iterable";
    let detached = "Error: an array of the answer was detached before it was sent";
    let mut client = server.connect();
    for (path, method, expected) in [
        (
            "throws/secret?q",
            "GET",
            "Error: first\\nsecond \\u{1b}[31m",
        ),
        ("rejects", "POST", "Error: rejected"),
        ("value", "GET", "a thrown int"),
        ("nothing", "GET", "the listener's answer is not an object"),
        ("text", "GET", "the listener's answer is not an object"),
        ("status", "GET", status),
        ("high", "GET", status),
        ("part", "GET", status),
        (
            "name",
            "GET",
            "the answer's header \"bad name\" is not one HTTP allows",
        ),
        (
            "break",
            "GET",
            "the answer's header \"x\" is not one HTTP allows",
        ),
        ("number", "GET", headers),
        ("list", "GET", headers),
        ("array", "GET", headers),
        ("scalar", "GET", headers),
        (
            "large",
            "GET",
            "the answer's headers are larger than 65536 bytes",
        ),
        ("many", "GET", "the answer has more than 4096 headers"),
        ("lone", "GET", "the plugin's request is malformed"),
        ("body", "GET", body),
        ("plain", "GET", body),
        (
            "iterator",
            "GET",
            "the answer's body gave an iterator that is not an object",
        ),
        (
            "next",
            "GET",
            "the iterator of the answer's body has no next function",
        ),
        ("getter", "GET", "Error: no next"),
        ("detached", "GET", detached),
        ("shrunk", "GET", detached),
        ("taking", "GET", "Error: not taken"),
        ("gzip", "GET", "the answer's gzip is not a boolean"),
        ("streamed", "GET", status),
    ] {
        client.send(format!(
            "{method} /{path} HTTP/1.1\r\nhost: a\r\ncookie: hidden\r\n\r\n"
        ));
        let response = client.response();
        assert_eq!(response.status, 500, "{path}");
        assert_eq!(response.body, b"", "{path}");
        let line = server.line();
        assert!(
            line.starts_with(&format!("tx: hooks could not answer a {method} request: ")),
            "{line}"
        );
        assert!(line.ends_with(expected), "{path}: {line}");
        assert!(
            !line.contains("secret") && !line.contains("hidden"),
            "{line}"
        );
    }
    assert_eq!(server.said(), json!("returned"));
    assert_eq!(server.said(), json!("closed"));
    server.end();
}

#[test]
fn a_failed_answer_s_line_names_where_the_plugin_failed() {
    let server = serving("const answer = (): Answer => {\n  throw new Error(\"here\");\n};");
    assert_eq!(server.get("/").status, 500);
    assert_eq!(
        server.line(),
        "tx: hooks could not answer a GET request: index.ts:2:13: Error: here"
    );
    server.end();
}

#[test]
fn a_streamed_body_that_fails_closes_its_connection_without_completing_the_body() {
    let server = serving(
        r#"
const wrong: Record<string, () => unknown> = {
  throws: () => { throw new Error("midway"); },
  value: () => ({ done: false, value: 7 }),
  chunk: () => ({ done: false, value: { bytes: "x", text: "x" } }),
  bare: () => ({ done: false, value: { bytes: new Uint8Array([120]) } }),
  detached: () => {
    const value = new Uint8Array([120]);
    value.buffer.transfer();
    return { done: false, value };
  },
  step: () => 7,
};
const answer = (request: Incoming): any => {
  let asked = 0;
  return { body: { [Symbol.asyncIterator]: () => ({
    next: async () => {
      asked += 1;
      if (asked === 1) return { done: false, value: "one" };
      await gate(request.url).promise;
      return wrong[request.url.slice(1)]();
    },
    get return() { log("returned"); throw new Error("ignored"); },
  }) } };
};"#,
    );
    let value = "the answer's body gave something that is not a string, a Uint8Array or a chunk of a stream";
    for (path, expected) in [
        ("/throws", "Error: midway"),
        ("/value", value),
        ("/chunk", value),
        ("/bare", value),
        (
            "/detached",
            "Error: an array of the answer was detached before it was sent",
        ),
        (
            "/step",
            "the iterator of the answer's body gave no result object",
        ),
    ] {
        let mut client = server.connect();
        client.send(format!("GET {path} HTTP/1.1\r\nhost: a\r\n\r\n"));
        assert_eq!(client.head().status, 200);
        assert_eq!(client.chunk(), b"one");
        assert_eq!(server.get(&format!("/open/{path}")).status, 200);
        assert_eq!(client.rest(), b"", "{path}");
        let line = server.line();
        assert!(line.ends_with(expected), "{line}");
        assert_eq!(server.said(), json!("returned"));
    }
    server.end();
}

#[test]
fn a_streamed_body_that_ends_early_is_no_whole_answer_to_an_http_1_0_client() {
    let server = serving(
        r#"
const answer = (request: Incoming): Answer => {
  if (request.url === "/stray") void Promise.reject(new Error("nobody waits"));
  return { body: (async function* () {
    yield "one";
    await gate(request.url).promise;
    if (request.url === "/fails") throw new Error("midway");
  })() };
};"#,
    );
    let ask = |path: &str| {
        let mut client = server.connect();
        client.send(format!("GET {path} HTTP/1.0\r\n\r\n"));
        let head = client.head();
        assert_eq!(head.header("transfer-encoding"), Vec::<&str>::new());
        assert_eq!(head.header("content-length"), Vec::<&str>::new());
        let mut one = [0; 3];
        client.0.read_exact(&mut one).expect("the first chunk");
        client
    };
    let (mut fails, mut finishes, mut stops) = (ask("/fails"), ask("/finishes"), ask("/stops"));
    assert_eq!(server.get("/open//fails").status, 200);
    let end = |client: &mut Client| client.0.read(&mut [0; 1]).map_err(|error| error.kind());
    assert_eq!(end(&mut fails), Err(ErrorKind::ConnectionReset));
    assert!(server.line().ends_with("Error: midway"));
    assert_eq!(server.get("/open//finishes").status, 200);
    assert_eq!(end(&mut finishes), Ok(0));
    let mut stray = server.connect();
    stray.send("GET /stray HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(end(&mut stops), Err(ErrorKind::ConnectionReset));
    let (ending, _, _) = server.joined();
    let failure = ending.expect_err("the plugin fails");
    assert_eq!(failure.message, "Error: nobody waits");
}

#[test]
fn an_array_detached_before_it_was_sent_fails_the_answer() {
    let server = serving(
        r#"
const array = new Uint8Array(64 * 1024 * 1024 / 2);
const answer = (request: Incoming): Answer => {
  if (request.url === "/detach") { array.buffer.transfer(); return {}; }
  return { body: array };
};"#,
    );
    let mut client = server.connect();
    client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(client.head().status, 200);
    assert_eq!(server.get("/detach").status, 200);
    assert!(client.rest().len() < 32 * 1024 * 1024);
    assert!(
        server
            .line()
            .ends_with("Error: an array of the answer was detached before it was sent")
    );
    server.end();
}

#[test]
fn a_client_that_leaves_ends_the_answer_and_what_it_was_made_of() {
    let server = serving(
        r#"
const answer = async (request: Incoming): Promise<Answer> => {
  const waited = request.wait();
  log(waited === request.wait());
  void waited.then((how) => log([request.url, how]));
  if (request.url === "/thinking") {
    await gate("thinking").promise;
    log("thought");
    return { body: { [Symbol.asyncIterator]: () => ({
      next: () => { throw new Error("never asked"); },
      return: () => { log("thinking returned"); return {} as any; },
    }) } };
  }
  if (request.url === "/failing") {
    await waited;
    log("failing");
    throw new Error("after the client left");
  }
  if (request.url === "/sent") return { body: "sent" };
  return { body: { [Symbol.asyncIterator]: () => ({
    next: () => new Promise<never>(() => undefined),
    return: () => { log("streaming returned"); return Promise.reject(new Error("ignored")); },
  }) } };
};"#,
    );
    let ask = |path: &str| {
        let mut client = server.connect();
        client.send(format!("GET {path} HTTP/1.1\r\nhost: a\r\n\r\n"));
        assert_eq!(server.said(), json!(true));
        client
    };
    let mut streaming = ask("/streaming");
    assert_eq!(streaming.head().status, 200);
    drop(streaming);
    assert_eq!(server.said(), json!("streaming returned"));
    assert_eq!(server.said(), json!(["/streaming", "left"]));
    let half = ask("/thinking");
    half.done_sending();
    assert_eq!(server.said(), json!(["/thinking", "left"]));
    assert_eq!(server.get("/open/thinking").status, 200);
    assert_eq!(server.said(), json!("thought"));
    assert_eq!(server.said(), json!("thinking returned"));
    drop(ask("/failing"));
    assert_eq!(server.said(), json!(["/failing", "left"]));
    assert_eq!(server.said(), json!("failing"));
    let mut sent = ask("/sent");
    assert_eq!(sent.response().text(), "sent");
    assert_eq!(server.said(), json!(["/sent", "sent"]));
    server.end();
}

#[test]
fn a_stream_of_fetch_given_as_a_body_is_passed_on_and_closed_when_the_client_leaves() {
    let upstream = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let origin = format!("http://{}", upstream.local_addr().expect("an address"));
    let grant = Grant {
        fetch: Origins::Listed(vec![origin.clone()]),
        ..any()
    };
    let server = serving_with(
        &format!(
            r#"const answer = async (request: Incoming): Promise<Answer> => {{
  void request.wait().then(log);
  const {{ status, headers, body }} = await tx.fetch({{ url: "{origin}", stream: true }});
  return {{ status, headers, body }};
}};"#
        ),
        Setting {
            grant,
            ..Setting::default()
        },
    );
    let mut client = server.connect();
    client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
    let (stream, _) = upstream.accept().expect("the plugin fetches");
    stream
        .set_read_timeout(Some(PATIENCE))
        .expect("a read timeout");
    let mut upstream = Client(BufReader::new(stream));
    let mut line = String::new();
    while line != "\r\n" {
        line.clear();
        upstream.0.read_line(&mut line).expect("the request's head");
    }
    upstream
        .send("HTTP/1.1 203 X\r\nx-from: above\r\ntransfer-encoding: chunked\r\n\r\n3\r\none\r\n");
    let head = client.head();
    assert_eq!(head.status, 203);
    assert_eq!(head.header("x-from"), ["above"]);
    assert_eq!(client.chunk(), b"one");
    drop(client);
    assert_eq!(server.said(), json!("left"));
    assert_eq!(upstream.rest(), b"");
    server.end();
}

#[test]
fn closing_ends_idle_connections_and_lets_requests_in_progress_finish() {
    let server = serving_with(
        r#"
const answer = async (request: Incoming): Promise<Answer> => {
  log("began");
  await gate("finish").promise;
  const waited = listener.wait();
  log(waited === listener.wait());
  void waited.then(() => log("over"));
  void request.wait().then(() => log("sent"));
  listener.close();
  listener.close();
  return { body: "finished" };
};"#,
        Setting {
            address: String::from("127.0.0.2:0"),
            ..Setting::default()
        },
    );
    let mut idle = server.connect();
    assert_eq!(idle.get("/open/other").status, 200);
    let mut partial = server.connect();
    partial.send("GET /partial HTTP/1.1\r\n");
    let mut busy = server.connect();
    busy.send("GET / HTTP/1.1\r\nhost: a\r\n\r\nGET /late HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(server.said(), json!("began"));
    assert_eq!(server.get("/open/finish").status, 200);
    assert_eq!(server.said(), json!(true));
    assert_eq!(idle.rest(), b"");
    assert_eq!(partial.rest(), b"");
    assert_eq!(busy.response().text(), "finished");
    assert_eq!(busy.rest(), b"");
    assert!(TcpStream::connect(&server.address).is_err());
    let (ending, said, lines) = server.joined();
    assert_eq!(ending, Ok(Ending::Status(0)));
    assert_eq!(said, [json!("sent"), json!("over")]);
    assert_eq!(lines, Vec::<String>::new());
}

const TRYING: &str = r#"
tx.command(async (invocation) => {
  const answer = (): Answer => ({});
  const tries: any[] = JSON.parse(invocation.args[0]);
  for (const request of tries) {
    if (request && request.answer) request.answer = answer;
    await tx.listen(request).then(
      (listener) => invocation.out(JSON.stringify(["open", listener.address])),
      (error) => invocation.out(JSON.stringify([error.name, error.message])),
    );
  }
  return 0;
});"#;

fn tried(setting: Setting, tries: &Value) -> Vec<Value> {
    let address = tries.to_string();
    let server = started(TRYING, Setting { address, ..setting });
    let (ending, said, _) = server.joined();
    assert_eq!(ending, Ok(Ending::Status(0)));
    said
}

fn asking(address: &str) -> Value {
    json!({ "address": address, "answer": true })
}

const PRESSED: &str = r#"
const text = "héllo, wörld 😀\n".repeat(20000);
const bodies: Record<string, () => Answer["body"]> = {
  none: () => undefined, text: () => text, bytes: () => new Uint8Array(200000).fill(120),
  stream: () => (async function* () { yield "one"; yield ""; yield new Uint8Array([33]); })(),
  silent: () => (async function* () {})(),
};
const extra: Record<string, Answer> = {
  asked: { gzip: true }, unasked: {}, refused: { gzip: false },
  named: { gzip: true, headers: { "Content-Encoding": "br" } },
  varied: { gzip: true, headers: { vary: ["Origin", "x-one"] } },
  covered: { gzip: true, headers: { vary: "Accept-Encoding, Origin" } },
};
const answer = (request: Incoming): Answer => {
  const [, status, body, kind] = request.url.split("/");
  const { headers, ...rest } = extra[kind];
  const kept = {
    "content-type": "text/plain", etag: '"1"', digest: "sha-256=x", "accept-ranges": "bytes",
    "content-length": "7",
  };
  return { status: Number(status), body: bodies[body](), headers: { ...kept, ...headers }, ...rest };
};
"#;

fn unpacked(bytes: &[u8]) -> Vec<u8> {
    let mut plain = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut plain)
        .expect("the body decodes to its end");
    plain
}

fn offering(client: &mut Client, method: &str, path: &str, accept: Option<&str>) -> Response {
    let accept = accept.map_or(String::new(), |accept| {
        format!("accept-encoding: {accept}\r\n")
    });
    client.send(format!(
        "{method} {path} HTTP/1.1\r\nhost: a\r\n{accept}\r\n"
    ));
    if method == "HEAD" {
        client.head()
    } else {
        client.response()
    }
}

fn described(response: &Response) -> Vec<String> {
    let mut lines: Vec<String> = response
        .head
        .lines()
        .filter(|line| !line.starts_with("date: ") && !line.is_empty())
        .map(str::to_owned)
        .collect();
    lines.sort_unstable();
    lines
}

#[test]
fn an_answer_is_compressed_when_it_asks_for_it_and_the_client_accepts_it() {
    let server = serving(PRESSED);
    let mut client = server.connect();
    let text = "héllo, wörld 😀\n".repeat(20000).into_bytes();
    for (body, plain) in [
        ("text", text),
        ("bytes", vec![b'x'; 200_000]),
        ("stream", b"one!".to_vec()),
        ("silent", Vec::new()),
    ] {
        for accept in ["gzip", "br, *;q=0.1"] {
            let path = format!("/200/{body}/asked");
            let response = offering(&mut client, "GET", &path, Some(accept));
            assert_eq!(response.header("content-encoding"), ["gzip"], "{body}");
            assert_eq!(response.header("transfer-encoding"), ["chunked"], "{body}");
            assert!(unpacked(&response.body) == plain, "{body}");
            assert!(response.body.len() < plain.len().max(64), "{body}");
        }
        for (kind, accept, vary) in [
            ("asked", None, vec!["accept-encoding"]),
            ("asked", Some("br, gzip;q=0"), vec!["accept-encoding"]),
            ("unasked", Some("gzip"), vec![]),
            ("refused", Some("gzip"), vec![]),
            ("named", Some("gzip"), vec![]),
        ] {
            let path = format!("/200/{body}/{kind}");
            let response = offering(&mut client, "GET", &path, accept);
            let coded = if kind == "named" { vec!["br"] } else { vec![] };
            assert_eq!(response.header("content-encoding"), coded, "{path}");
            assert_eq!(response.header("vary"), vary, "{path}");
            assert!(response.body == plain, "{path}");
        }
    }
    let empty = offering(&mut client, "GET", "/200/none/asked", Some("gzip"));
    assert_eq!(empty.header("content-length"), ["0"]);
    assert_eq!(empty.header("content-encoding"), Vec::<&str>::new());
    assert_eq!(empty.header("vary"), ["accept-encoding"]);
    server.end();
}

#[test]
fn compressing_changes_only_the_headers_that_tell_of_it() {
    let server = serving(PRESSED);
    let mut client = server.connect();
    for (kind, vary) in [
        ("asked", vec!["vary: accept-encoding"]),
        (
            "varied",
            vec!["vary: Origin", "vary: accept-encoding", "vary: x-one"],
        ),
        ("covered", vec!["vary: Accept-Encoding, Origin"]),
    ] {
        let path = format!("/200/text/{kind}");
        let response = offering(&mut client, "GET", &path, Some("gzip"));
        let mut expected = vec![
            "HTTP/1.1 200 OK",
            "accept-ranges: bytes",
            "content-encoding: gzip",
            "content-type: text/plain",
            "digest: sha-256=x",
            "etag: \"1\"",
            "transfer-encoding: chunked",
        ];
        expected.extend(vary);
        assert_eq!(described(&response), expected);
    }
    server.end();
}

#[test]
fn an_answer_to_head_has_the_headers_of_the_compressed_one_and_some_are_never_compressed() {
    let server = serving(PRESSED);
    let mut client = server.connect();
    for status in [200, 404] {
        for body in ["none", "text", "bytes", "stream", "silent"] {
            for accept in [None, Some("gzip")] {
                let path = format!("/{status}/{body}/asked");
                let get = offering(&mut client, "GET", &path, accept);
                let head = offering(&mut client, "HEAD", &path, accept);
                let mut expected = described(&get);
                expected.retain(|line| line != "transfer-encoding: chunked");
                assert_eq!(described(&head), expected, "{path} {accept:?}");
                let coded = accept.is_some() && body != "none";
                assert_eq!(head.header("content-encoding").len(), usize::from(coded));
            }
        }
    }
    for status in [204, 205, 304] {
        for body in ["none", "text", "stream"] {
            for method in ["GET", "HEAD"] {
                let path = format!("/{status}/{body}/asked");
                let response = offering(&mut client, method, &path, Some("gzip"));
                assert_eq!(response.status, status);
                assert_eq!(response.header("content-encoding"), Vec::<&str>::new());
                assert_eq!(response.header("vary"), ["accept-encoding"]);
                assert_eq!(response.body, b"");
            }
        }
    }
    server.end();
}

#[test]
fn a_client_without_chunks_gets_a_compressed_body_that_ends_with_its_connection() {
    let server = serving(PRESSED);
    let mut client = server.connect();
    client.send("GET /200/bytes/asked HTTP/1.0\r\naccept-encoding: gzip\r\n\r\n");
    let head = client.head();
    assert_eq!(head.header("transfer-encoding"), Vec::<&str>::new());
    assert_eq!(head.header("content-encoding"), ["gzip"]);
    assert_eq!(unpacked(&client.rest()), vec![b'x'; 200_000]);
    server.end();
}

fn decoded(decoder: &mut Decoding<Vec<u8>>, chunk: &[u8]) -> Vec<u8> {
    decoder.write_all(chunk).expect("the chunk decodes");
    decoder.flush().expect("all of it is given");
    std::mem::take(decoder.get_mut())
}

#[test]
fn a_streamed_chunk_can_be_decoded_before_the_next_is_made() {
    let server = serving(
        r#"
const answer = (request: Incoming): Answer => ({ gzip: true, body: (async function* () {
  yield "one";
  await gate("two").promise;
  yield "";
  yield new Uint8Array(100).fill(50);
  await gate("three").promise;
  if (request.url === "/failing") throw new Error("midway");
  yield { bytes: new Uint8Array([51]), text: "?" };
})() });"#,
    );
    let mut clients = ["/", "/failing"].map(|path| {
        let mut client = server.connect();
        client.send(format!(
            "GET {path} HTTP/1.1\r\nhost: a\r\naccept-encoding: gzip\r\n\r\n"
        ));
        assert_eq!(client.head().header("content-encoding"), ["gzip"]);
        let mut decoder = Decoding::new(Vec::new());
        assert_eq!(decoded(&mut decoder, &client.chunk()), b"one");
        (client, decoder)
    });
    assert_eq!(server.get("/open/two").status, 200);
    for (client, decoder) in &mut clients {
        assert_eq!(decoded(decoder, &client.chunk()), [50; 100]);
    }
    assert_eq!(server.get("/open/three").status, 200);
    let [(mut whole, mut decoder), (mut failing, _)] = clients;
    assert_eq!(decoded(&mut decoder, &whole.chunk()), b"3");
    assert_eq!(decoded(&mut decoder, &whole.chunk()), b"");
    decoder.try_finish().expect("the stream is complete");
    assert_eq!(whole.chunk(), b"");
    assert_eq!(whole.get("/open/two").status, 200);
    assert_eq!(failing.rest(), b"");
    assert!(server.line().ends_with("Error: midway"));
    server.end();
}

#[test]
fn a_large_chunk_is_compressed_only_as_far_as_the_client_reads() {
    const SIZE: usize = 33 * 1024 * 1024;
    const TAIL: usize = 1024 * 1024;
    let server = serving(
        r#"
const block = new Uint8Array(65536);
let state = 1;
for (let at = 0; at < block.length; at += 1) {
  state ^= state << 13;
  state ^= state >>> 17;
  state ^= state << 5;
  block[at] = state >>> 8;
}
const large = new Uint8Array(33 * 1024 * 1024);
for (let at = 0; at < large.length; at += block.length) large.set(block, at);
const answer = (request: Incoming): Answer => {
  if (request.url === "/block") return { body: block };
  if (request.url === "/change") { large.fill(7, large.length - 1048576); return {}; }
  void request.wait().then(log);
  let given = false;
  return { gzip: true, body: { [Symbol.asyncIterator]: () => ({
    next: async () => {
      if (given) return { done: true as const, value: undefined };
      given = true;
      return { done: false as const, value: large };
    },
    return: async () => { log("returned"); return { done: true as const, value: undefined }; },
  }) } };
};"#,
    );
    let block = server.get("/block").body;
    let ask = || {
        let mut client = server.connect();
        client.send("GET / HTTP/1.1\r\nhost: a\r\naccept-encoding: gzip\r\n\r\n");
        assert_eq!(client.head().header("content-encoding"), ["gzip"]);
        client
    };
    let mut reading = ask();
    let mut leaving = ask();
    let first = leaving.chunk();
    assert_eq!(
        decoded(&mut Decoding::new(Vec::new()), &first),
        block,
        "the first piece"
    );
    drop(leaving);
    assert_eq!(server.said(), json!("returned"));
    assert_eq!(server.said(), json!("left"));
    assert_eq!(server.get("/change").status, 200);
    let mut body = Vec::new();
    loop {
        let chunk = reading.chunk();
        if chunk.is_empty() {
            break;
        }
        body.extend(chunk);
    }
    assert!(body.len() > SIZE - TAIL);
    let mut expected = block.repeat(SIZE / block.len());
    expected[SIZE - TAIL..].fill(7);
    assert!(unpacked(&body) == expected);
    assert_eq!(server.said(), json!("sent"));
    server.end();
}

#[test]
fn a_malformed_request_to_listen_is_a_type_error() {
    let address = "tx.listen expects request.address to be an IP address and a port, such as \"127.0.0.1:8080\"";
    let tries = json!([
        null,
        "127.0.0.1:0",
        {},
        { "address": "127.0.0.1:0" },
        asking("localhost:8080"),
        asking("127.0.0.1"),
        asking("[::1%1]:0"),
    ]);
    let messages = [
        "tx.listen expects a request object",
        "tx.listen expects a request object",
        "tx.listen expects request.address to be a string",
        "tx.listen expects request.answer to be a function",
        address,
        address,
        address,
    ];
    let expected = messages.map(|message| json!(["TypeError", message]));
    assert_eq!(tried(Setting::default(), &tries), expected);
}

#[test]
fn listening_is_refused_when_undeclared_or_outside_what_was_declared() {
    let bare = Setting {
        grant: Grant::default(),
        ..Setting::default()
    };
    assert_eq!(
        tried(bare, &json!([asking("127.0.0.1:0")])),
        [json!([
            "Error",
            "tx.listen is refused: the plugin has not declared the listen capability, or it was not approved"
        ])]
    );
    let taken = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let address = taken.local_addr().expect("an address");
    let port = address.port();
    let listed = Setting {
        grant: Grant {
            listen: Origins::Listed(vec![address.to_string()]),
            ..Grant::default()
        },
        ..Setting::default()
    };
    let everywhere = format!("0.0.0.0:{port}");
    let tries = json!([
        asking(&everywhere),
        asking("127.0.0.1:0"),
        asking(&address.to_string())
    ]);
    let said = tried(listed, &tries);
    let refusal = |address: &str| {
        json!([
            "Error",
            format!("tx.listen is refused: {address} is not an address the plugin declared")
        ])
    };
    assert_eq!(said[0], refusal(&everywhere));
    assert_eq!(said[1], refusal("127.0.0.1:0"));
    let message = said[2][1].as_str().expect("a message");
    assert!(
        message.starts_with(&format!("tx.listen failed: {address} cannot be used: ")),
        "{message}"
    );
}

#[test]
fn a_plugin_has_only_so_many_listeners_open_at_a_time() {
    let tries = json!([
        asking("127.0.0.1:0"),
        asking("127.0.0.1:0"),
        asking("127.0.0.1:0")
    ]);
    let said = tried(impatient(|reception| reception.listeners = 2), &tries);
    assert_eq!(said[0][0], json!("open"));
    assert_eq!(said[1][0], json!("open"));
    assert_eq!(
        said[2],
        json!([
            "Error",
            "tx.listen failed: a plugin has at most 2 listeners at a time"
        ])
    );
    assert_eq!(Reception::default().listeners, 16);
    let server = started(
        r#"tx.command(async (invocation) => {
  for (let turn = 0; turn < 4; turn += 1) {
    const listener = await tx.listen({ address: "127.0.0.1:0", answer: () => ({}) });
    listener.close();
    await listener.wait();
  }
  return 0;
});"#,
        impatient(|reception| reception.listeners = 1),
    );
    assert_eq!(server.joined(), (Ok(Ending::Status(0)), vec![], vec![]));
}

#[test]
fn a_listener_on_an_ipv6_address_accepts_ipv6_only() {
    let server = serving_with(
        "const answer = (request: Incoming): Answer => ({ body: request.headers.host });",
        Setting {
            address: String::from("[::]:0"),
            ..Setting::default()
        },
    );
    let port = server
        .address
        .strip_prefix("[::]:")
        .expect("an address")
        .to_owned();
    assert_eq!(
        Client::to(&format!("[::1]:{port}")).get("/").text(),
        "example.com"
    );
    assert!(TcpStream::connect(format!("127.0.0.9:{port}")).is_err());
    let mut last = Client::to(&format!("[::1]:{port}"));
    assert_eq!(last.get("/close").status, 200);
    assert_eq!(server.joined(), (Ok(Ending::Status(0)), vec![], vec![]));
}

#[test]
fn connections_past_the_bound_wait_for_a_place_whichever_plugin_they_are_for() {
    let engine = Desktop::new("3.0.0-test", Limits::default()).receiving(Reception {
        connections: 1,
        ..Reception::default()
    });
    let source = format!(
        "const answer = (request: Incoming): Answer => {{ log(request.url); return {{}}; }};{SERVING}"
    );
    let on = |engine: &Desktop| {
        let mut server = run(engine.clone(), &source, Setting::default());
        let said = server.said();
        said.as_str()
            .expect("an address")
            .clone_into(&mut server.address);
        server
    };
    let (one, other) = (on(&engine), on(&engine));
    let mut first = one.connect();
    assert_eq!(first.get("/first").status, 200);
    let mut waiting = other.connect();
    waiting.send("GET /waiting HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(first.get("/second").status, 200);
    assert_eq!(one.said(), json!("/first"));
    assert_eq!(one.said(), json!("/second"));
    assert_eq!(
        other.said.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "the second connection waits"
    );
    drop(first);
    assert_eq!(waiting.response().status, 200);
    assert_eq!(other.said(), json!("/waiting"));
    drop(waiting);
    one.end();
    other.end();
    assert_eq!(Reception::default().connections, 256);
}

fn failed(answer: &str, limits: Limits, path: &str) -> Failure {
    let server = serving_with(
        answer,
        Setting {
            limits,
            address: String::from("127.0.0.3:0"),
            ..Setting::default()
        },
    );
    let mut waiting = server.connect();
    waiting.send("GET /waiting HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(server.said(), json!("/waiting"));
    let mut client = server.connect();
    client.send(format!("GET {path} HTTP/1.1\r\nhost: a\r\n\r\n"));
    assert_eq!(client.rest(), b"");
    assert_eq!(waiting.rest(), b"");
    let address = server.address.clone();
    let (ending, _, lines) = server.joined();
    assert!(TcpStream::connect(address).is_err());
    assert_eq!(lines, Vec::<String>::new());
    ending.expect_err("the plugin fails")
}

#[test]
fn what_is_not_the_answer_s_own_failure_fails_the_plugin_and_ends_its_listeners() {
    let source = r#"
const kept: unknown[] = [];
const answer = (request: Incoming): any => {
  log(request.url);
  if (request.url === "/loop") for (;;);
  if (request.url === "/memory") for (;;) kept.push(new Uint8Array(1048576));
  if (request.url === "/spent") {
    const held = [];
    for (;;) held.push(new Uint8Array(1048576));
  }
  if (request.url === "/async") return (async () => { for (;;) kept.push(new Uint8Array(1048576)); })();
  if (request.url === "/stray") void Promise.reject(new Error("nobody waits"));
  if (request.url === "/late") return { body: { [Symbol.asyncIterator]: () => ({ next: () => { for (;;); } }) } };
  return new Promise(() => undefined);
};"#;
    let brief = Limits {
        time: Duration::from_millis(500),
        ..Limits::default()
    };
    let patient = Setting::default().limits;
    assert_eq!(failed(source, brief, "/loop").cause, Cause::Time);
    assert_eq!(failed(source, patient, "/memory").cause, Cause::Memory);
    assert_eq!(failed(source, patient, "/spent").cause, Cause::Memory);
    assert_eq!(failed(source, patient, "/async").cause, Cause::Memory);
    let stray = failed(source, patient, "/stray");
    assert_eq!(stray.message, "Error: nobody waits");
}

#[test]
fn a_run_over_the_bound_while_giving_a_chunk_fails_the_plugin_too() {
    let server = serving_with(
        "const answer = (): any => ({ body: { [Symbol.asyncIterator]: () => ({ next: () => { for (;;); } }) } });",
        Setting {
            limits: Limits {
                time: Duration::from_millis(500),
                ..Limits::default()
            },
            ..Setting::default()
        },
    );
    let mut client = server.connect();
    client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(client.head().status, 200);
    assert_eq!(client.rest(), b"");
    let (ending, _, lines) = server.joined();
    assert_eq!(ending.expect_err("the plugin fails").cause, Cause::Time);
    assert_eq!(lines, Vec::<String>::new());
}

#[test]
fn a_listener_does_not_keep_its_command_running_and_ends_with_it() {
    let server = started(
        r#"tx.command(async (invocation) => {
  const ended = new Promise<number>((resolve) => {
    void tx.listen({
      address: "127.0.0.4:0",
      answer: () => { resolve(3); return new Promise(() => undefined); },
    }).then((listener) => invocation.out(JSON.stringify(listener.address)));
  });
  return ended;
});"#,
        Setting::default(),
    );
    let address = server.said().as_str().expect("an address").to_owned();
    let mut client = Client::to(&address);
    client.send("GET / HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(client.rest(), b"");
    assert_eq!(server.joined(), (Ok(Ending::Status(3)), vec![], vec![]));
    assert!(TcpStream::connect(&address).is_err());
}

#[test]
fn a_plugin_that_changes_the_language_s_own_objects_is_still_answered_for() {
    let server = serving_with(
        r#"
const broken = () => { throw new Error("replaced"); };
Reflect.apply = Reflect.get = JSON.parse = Object.keys = Object.freeze = broken as any;
String.prototype.slice = String.prototype.toWellFormed = broken as any;
Object.defineProperty(Object.getPrototypeOf(Uint8Array.prototype), "length", { get: broken });
for (const prototype of [Object.prototype, Array.prototype]) {
  Object.defineProperty(prototype, "toJSON", { value: () => [0, 200, [], "streamed", null] });
}
const answer = async (request: Incoming): Promise<Answer> => {
  if (request.url === "/bytes") return { body: new Uint8Array([111, 107]) };
  if (request.url === "/upload") {
    let last = "";
    for await (const chunk of request.body) last = chunk.text;
    return { body: last };
  }
  if (request.url === "/fetched") return { body: "x".repeat(6291456) + request.headers["x-probe"] };
  if (request.url === "/fetch") {
    const url = `http://${request.headers.host}/fetched`;
    return { body: (await tx.fetch({ url, headers: { "x-probe": "yes" }, stream: true })).body };
  }
  return { headers: { x: ["a", "b"] }, body: "ok" };
};"#,
        Setting {
            grant: Grant {
                fetch: Origins::Any,
                ..any()
            },
            ..Setting::default()
        },
    );
    let mut client = server.connect();
    assert_eq!(client.get("/").text(), "ok");
    assert_eq!(client.get("/bytes").text(), "ok");
    let size = 1024 * 1024 + 1;
    client.send(format!(
        "POST /upload HTTP/1.1\r\nhost: a\r\ncontent-length: {size}\r\n\r\n"
    ));
    client.send(vec![b'x'; size - 1]);
    client.send("y");
    assert!(client.response().text().ends_with('y'));
    client.send(format!(
        "GET /fetch HTTP/1.1\r\nhost: {}\r\n\r\n",
        server.address
    ));
    let fetched = client.response();
    assert_eq!(fetched.body.len(), 6 * 1024 * 1024 + 3);
    assert!(fetched.text().ends_with("xyes"));
    server.end();
}

struct Hasty(Instant);

impl Clock for Hasty {
    fn now(&self) -> Duration {
        self.0.elapsed() * 1000
    }
}

#[test]
fn the_demonstration_serves_a_page_and_a_streamed_answer_until_it_is_stopped() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo/serve.ts");
    let source = fs::read_to_string(demo).expect("the demonstration plugin");
    let stopping = Arc::new(Stopping::new(
        Arc::new(Hasty(Instant::now())),
        Box::new(|_| ()),
    ));
    let setting = Setting::default();
    let engine = Desktop::new("3.0.0-test", setting.limits)
        .timing(Arc::new(Hasty(Instant::now())))
        .stopping(Arc::clone(&stopping));
    let server = run(engine, &source, setting);
    let said = server.said();
    let address = said
        .as_str()
        .and_then(|said| said.strip_prefix("open http://"))
        .and_then(|said| said.strip_suffix("/ in a browser; stop with Ctrl-C\n"))
        .expect("the address")
        .to_owned();
    let mut client = Client::to(&address);
    let page = client.get("/");
    assert_eq!(page.header("content-type"), ["text/html"]);
    assert!(page.text().contains("Served by a plugin"));
    let ticks = client.get("/ticks");
    assert_eq!(ticks.header("transfer-encoding"), ["chunked"]);
    let expected: Vec<String> = (1..=10).map(|tick| format!("tick {tick} of 10")).collect();
    assert_eq!(ticks.text().lines().collect::<Vec<_>>(), expected);
    assert_eq!(client.get("/other").status, 404);
    let mut leaving = Client::to(&address);
    leaving.send("GET /ticks HTTP/1.1\r\nhost: a\r\n\r\n");
    assert_eq!(leaving.head().status, 200);
    drop(leaving);
    assert_eq!(client.get("/").status, 200);
    stopping.quit(None);
    assert_eq!(server.joined(), (Ok(Ending::Interrupted), vec![], vec![]));
}
