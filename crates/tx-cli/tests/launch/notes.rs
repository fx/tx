use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpStream},
    path::Path,
    process,
    sync::atomic::{AtomicU16, Ordering},
};

use serde_json::{Value, json};

use crate::{
    support::{PATIENCE, Running, Sandbox, standard},
    web::{Reply, copied},
};

const DECLARED: &str = "127.0.0.1:7359";
const ANOTHER_LOOPBACK_NETWORK: u8 = 0x80;

static NEXT: AtomicU16 = AtomicU16::new(7359);

fn unshared() -> String {
    let [_, high, middle, low] = process::id().to_be_bytes();
    let port = NEXT.fetch_add(1, Ordering::Relaxed);
    let high = high | ANOTHER_LOOPBACK_NETWORK;
    format!("127.{high}.{middle}.{low}:{port}")
}

fn declared(address: &str) -> String {
    let manifest = fs::read_to_string(standard().join(".tx/config.json")).expect("the manifest");
    let manifest: Value = serde_json::from_str(&manifest).expect("JSON");
    let notes = manifest["plugins"]
        .as_array()
        .and_then(|plugins| plugins.iter().find(|plugin| plugin["name"] == "notes"))
        .expect("the repository offers notes");
    let notes = notes.to_string();
    assert_eq!(notes.matches(DECLARED).count(), 2, "{notes}");
    notes.replace(DECLARED, address)
}

fn moving(directory: &Path, address: &str) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).expect("the plugin's files") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            names.extend(moving(&path, address));
            continue;
        }
        let text = fs::read_to_string(&path).expect("a file of text");
        if text.contains(DECLARED) {
            fs::write(&path, text.replace(DECLARED, address)).expect("the file is written");
            let name = path.file_name().expect("a name").to_string_lossy();
            names.push(name.into_owned());
        }
    }
    names.sort();
    names
}

fn relocated(address: &str) -> Sandbox {
    let sandbox = Sandbox::new();
    let root = sandbox.marketplace("example", &declared(address), &[]);
    let own = root.join("plugins/notes");
    copied(&standard().join("plugins/notes"), &own);
    assert_eq!(moving(&own, address), ["face.tsx", "index.ts"]);
    sandbox.approved("example");
    sandbox
}

struct Notes {
    address: String,
    _child: Running,
    _sandbox: Sandbox,
}

impl Notes {
    fn serve() -> Self {
        let address = unshared();
        let sandbox = relocated(&address);
        let mut child = sandbox.spawn(&["notes", "serve"]);
        let mut printed = BufReader::new(child.stdout.take().expect("the output"));
        let child = Running(Some(child));
        let mut line = String::new();
        printed.read_line(&mut line).expect("a line");
        assert_eq!(
            line,
            format!("keeping notes on {address}; run tx web and open /notes; stop with Ctrl-C\n")
        );
        Self {
            address,
            _child: child,
            _sandbox: sandbox,
        }
    }

    fn sent(&self, head: &str, body: &[u8]) -> TcpStream {
        let mut stream = TcpStream::connect(&self.address).expect("the server accepts");
        stream.set_read_timeout(Some(PATIENCE)).expect("a bound");
        stream
            .write_all(format!("{head}\r\nConnection: close\r\n\r\n").as_bytes())
            .expect("the request is sent");
        stream.write_all(body).expect("the body is sent");
        stream
    }

    fn asked(&self, line: &str, headers: &str, body: &[u8]) -> Reply {
        let head = format!("{line} HTTP/1.1\r\nContent-Length: {}{headers}", body.len());
        Reply::read(&mut self.sent(&head, body))
    }

    fn own(&self, line: &str, body: &[u8]) -> Reply {
        self.asked(line, &format!("\r\nHost: {}", self.address), body)
    }

    fn adding(&self, header: &str) -> String {
        format!("POST /add HTTP/1.1\r\nHost: {}\r\n{header}", self.address)
    }

    fn add(&self, body: &[u8]) -> u16 {
        self.own("POST /add", body).status
    }

    fn list(&self) -> Value {
        let reply = self.own("GET /notes", b"");
        assert_eq!(reply.status, 200, "{reply:?}");
        assert_eq!(reply.header("content-type"), Some("application/json"));
        serde_json::from_str(&reply.text()).expect("JSON")
    }
}

fn answered(mut stream: TcpStream) -> String {
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("the answer");
    answer.lines().next().unwrap_or_default().to_owned()
}

struct Changes(BufReader<TcpStream>);

impl Changes {
    fn open(notes: &Notes) -> Self {
        let head = format!("GET /changes HTTP/1.1\r\nHost: {}", notes.address);
        let mut changes = Self(BufReader::new(notes.sent(&head, b"")));
        assert_eq!(changes.line(), "HTTP/1.1 200 OK\r\n");
        while changes.line() != "\r\n" {}
        changes
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        let read = self.0.read_line(&mut line).expect("a line in time");
        assert_ne!(read, 0, "the stream ended");
        line
    }

    fn next(&mut self) -> String {
        let size = self.line();
        let size = usize::from_str_radix(size.trim_end(), 16).expect("a size");
        let mut chunk = vec![0; size + 2];
        self.0.read_exact(&mut chunk).expect("a chunk");
        chunk.truncate(size);
        String::from_utf8(chunk).expect("a chunk of text")
    }
}

#[test]
fn a_note_is_added_by_a_post_and_listed() {
    let notes = Notes::serve();
    assert_eq!(notes.list(), json!([]));
    assert_eq!(notes.add(b" buy bread\n"), 200);
    assert_eq!(notes.add("caf\u{e9} <b>".as_bytes()), 200);
    assert_eq!(
        notes.list(),
        json!([{ "id": 1, "text": "buy bread" }, { "id": 2, "text": "caf\u{e9} <b>" }])
    );
}

#[test]
fn a_get_to_every_address_adds_nothing() {
    let notes = Notes::serve();
    let refused = notes.own("GET /add", b"a note");
    assert_eq!(refused.status, 405, "{refused:?}");
    assert_eq!(refused.header("allow"), Some("POST"));
    for target in ["/", "/add?text=note", "/add/note", "/note"] {
        assert_eq!(notes.own(&format!("GET {target}"), b"a note").status, 404);
    }
    drop(Changes::open(&notes));
    for target in ["/notes", "/changes"] {
        let refused = notes.own(&format!("POST {target}"), b"a note");
        assert_eq!(refused.status, 405, "{refused:?}");
        assert_eq!(refused.header("allow"), Some("GET"));
    }
    assert_eq!(notes.list(), json!([]));
}

#[test]
fn a_request_with_another_host_or_an_origin_is_refused() {
    let notes = Notes::serve();
    let own = notes.address.clone();
    let (ip, port) = own.split_once(':').expect("an address with a port");
    let others = [
        format!("localhost:{port}"),
        format!("notes.example.com:{port}"),
        format!("{ip}.example.com:{port}"),
        format!("{ip}:80"),
        ip.to_owned(),
        port.to_owned(),
    ];
    for line in ["GET /notes", "POST /add", "GET /changes", "GET /nothing"] {
        for host in &others {
            let refused = notes.asked(line, &format!("\r\nHost: {host}"), b"a note");
            assert_eq!(refused.status, 421, "{line} {host}: {refused:?}");
        }
        for origin in ["null", "https://example.com", &format!("http://{own}")] {
            let headers = format!("\r\nHost: {own}\r\nOrigin: {origin}");
            let refused = notes.asked(line, &headers, b"a note");
            assert_eq!(refused.status, 403, "{line} {origin}: {refused:?}");
        }
    }
    assert_eq!(notes.list(), json!([]));
}

#[test]
fn a_note_that_is_empty_or_too_long_is_refused() {
    const LONGEST: usize = 4096;
    let notes = Notes::serve();
    assert_eq!(notes.add(b""), 400);
    assert_eq!(notes.add(b" \r\n\t "), 400);
    assert_eq!(notes.add(&[b'a'; LONGEST + 1]), 413);
    let malformed = notes.sent(
        &notes.adding("Transfer-Encoding: chunked"),
        b"3\r\ncut\r\nno size\r\n",
    );
    assert_eq!(answered(malformed), "HTTP/1.1 400 Bad Request");
    let cut = notes.sent(&notes.adding("Content-Length: 10"), b"cut");
    cut.shutdown(Shutdown::Write)
        .expect("the body is cut short");
    assert_eq!(answered(cut), "");
    assert_eq!(notes.list(), json!([]));
    let longest = "a".repeat(LONGEST);
    assert_eq!(notes.add(longest.as_bytes()), 200);
    assert_eq!(notes.list(), json!([{ "id": 1, "text": longest }]));
}

#[test]
fn the_stream_tells_of_each_change_and_of_one_made_before_it_is_read() {
    let notes = Notes::serve();
    let mut changes = Changes::open(&notes);
    let mut other = Changes::open(&notes);
    for note in ["first", "second", "third"] {
        assert_eq!(notes.add(note.as_bytes()), 200);
        assert_eq!(changes.next(), "changed\n");
    }
    assert_eq!(other.next(), "changed\n");
    drop(other);
    assert_eq!(notes.add(b"fourth"), 200);
    assert_eq!(changes.next(), "changed\n");
}

#[test]
fn the_command_takes_serve_alone() {
    let sandbox = relocated(&unshared());
    for args in [
        &["notes"][..],
        &["notes", "list"],
        &["notes", "Serve"],
        &["notes", "serve", "7359"],
        &["notes", "serve", "serve"],
    ] {
        let ran = sandbox.run(args);
        assert_eq!(
            (ran.code, ran.out.as_str(), ran.err.as_str()),
            (Some(2), "", "usage: tx notes serve\n"),
            "{args:?}"
        );
    }
}
