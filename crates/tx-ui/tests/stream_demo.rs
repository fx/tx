use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{Desktop, Grant, Limits, Origins, Plugin, block_on};
use tx_ui::{Launch, Modifiers, Press, Session, Size, Steady, press};

const SIZE: Size = Size {
    columns: 60,
    rows: 12,
};

const SOURCE: &str = "http://127.0.0.1:7357/";

fn demo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo")
}

fn copied(source: &str) -> TempDir {
    let market = tempfile::tempdir().expect("a temporary directory");
    for entry in fs::read_dir(demo()).expect("the demonstration marketplace") {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|extension| extension == "ts") {
            let text = fs::read_to_string(&path).expect("a module");
            let name = path.file_name().expect("a name");
            fs::write(market.path().join(name), text.replace(SOURCE, source))
                .expect("the module is copied");
        }
    }
    market
}

struct Rig {
    session: Session<Desktop>,
    woken: mpsc::Receiver<()>,
    _market: TempDir,
}

impl Rig {
    fn new(source: &str, grant: Grant) -> Self {
        Self::launched(source, grant, "index.ts", &["stream"])
    }

    fn launched(source: &str, grant: Grant, entry: &str, args: &[&str]) -> Self {
        let market = copied(source);
        let (wake, woken) = mpsc::channel();
        let engine = Desktop::new("3.0.0-test", Limits::default()).serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        );
        let session = block_on(Session::open(
            engine,
            Launch {
                plugin: Plugin {
                    marketplace: market.path().to_path_buf(),
                    entry: Some(entry.to_owned()),
                    grant,
                    ..Plugin::default()
                },
                name: String::from("demo"),
                args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            },
            Rc::new(Steady::started()),
            SIZE,
        ));
        Self {
            session,
            woken,
            _market: market,
        }
    }

    fn key(&mut self, name: &str) {
        let pressed = press(name, None, Modifiers::default()).expect("a key the table knows");
        block_on(self.session.press(&pressed));
    }

    fn text(&self) -> Vec<String> {
        self.session.frame().text()
    }

    fn until(&mut self, shown: &str) {
        while !self.text().iter().any(|line| line.contains(shown)) {
            if let Some(mark) = self.session.paced() {
                block_on(self.session.drawn(mark));
                block_on(self.session.describe());
                continue;
            }
            self.woken
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("{shown:?} is never shown: {:?}", self.text()));
            block_on(self.session.resume());
            block_on(self.session.describe());
        }
    }
}

fn closed(mut stream: &TcpStream) -> bool {
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => true,
        Ok(_) => false,
        Err(error) => !matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
    }
}

fn chunk(bytes: &[u8]) -> Vec<u8> {
    let mut framed = format!("{:x}\r\n", bytes.len()).into_bytes();
    framed.extend_from_slice(bytes);
    framed.extend_from_slice(b"\r\n");
    framed
}

fn source() -> (String, mpsc::Sender<Vec<u8>>, mpsc::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let origin = format!("http://{}", listener.local_addr().expect("an address"));
    let (say, said) = mpsc::channel::<Vec<u8>>();
    let (hear, heard) = mpsc::channel();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
            line.clear();
        }
        drop(stream.write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n"));
        stream
            .set_read_timeout(Some(Duration::from_millis(5)))
            .expect("a read timeout");
        loop {
            if let Ok(bytes) = said.try_recv() {
                drop(stream.write_all(&chunk(&bytes)));
            }
            if closed(&stream) {
                let _ = hear.send(());
                return;
            }
        }
    });
    (origin, say, heard)
}

#[test]
fn the_demonstration_streams_its_source_and_closes_it_while_it_waits() {
    let (origin, say, heard) = source();
    let mut rig = Rig::new(
        &format!("{origin}/"),
        Grant {
            fetch: Origins::Listed(vec![origin.clone()]),
            ..Grant::default()
        },
    );
    assert!(rig.text()[0].starts_with(&format!("┌─stream from {origin}/")));
    rig.key("s");
    rig.until("streaming: HTTP 200");
    say.send(b"caf\xc3".to_vec()).expect("the source listens");
    rig.until("caf");
    say.send(b"\xa9 au lait\nsecond".to_vec())
        .expect("the source listens");
    rig.until("second");
    let text = rig.text();
    assert!(text[1].starts_with("│café au lait"), "{text:?}");
    assert!(text[2].starts_with("│second"), "{text:?}");
    rig.key("c");
    rig.until("closed: close() dropped the connection");
    heard
        .recv_timeout(Duration::from_secs(10))
        .expect("the source sees its connection closed");
}

#[test]
fn the_demonstration_shows_a_stream_it_may_not_open_failing() {
    let mut rig = Rig::new(SOURCE, Grant::default());
    rig.key("c");
    rig.key("s");
    rig.until("failed: tx.fetch is refused");
}

fn answering() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let origin = format!("http://{}", listener.local_addr().expect("an address"));
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
            line.clear();
        }
        drop(stream.write_all(
            b"HTTP/1.1 418 I'm a teapot\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        ));
    });
    origin
}

impl Rig {
    fn requests(&mut self, url: &str) {
        block_on(self.session.press(&Press::Paste(url.to_owned())));
        self.key("enter");
    }
}

#[test]
fn the_demonstration_requests_any_address_typed_and_shows_a_refusal() {
    let origin = answering();
    let mut rig = Rig::launched(
        SOURCE,
        Grant {
            fetch: Origins::Any,
            ..Grant::default()
        },
        "request.ts",
        &[],
    );
    rig.until("type or paste an address and press Enter to request it");
    let url = format!("{origin}/anything");
    rig.requests(&url);
    rig.until(&format!("HTTP 418 from {url}"));
    rig.requests("ftp://example.com/");
    rig.until("tx.fetch is refused: \"ftp://example.com/\" is not an absolute");
    rig.until("http or https URL without credentials");
    let mut refused = Rig::launched(SOURCE, Grant::default(), "request.ts", &[]);
    refused.requests("http://127.0.0.1:9/");
    refused.until("tx.fetch is refused: the plugin has not declared the fetch");
}

fn head(stream: &TcpStream) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
        line.clear();
    }
}

fn racing(late: &'static [u8]) -> (String, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let origin = format!("http://{}", listener.local_addr().expect("an address"));
    let (heard, hearing) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    thread::spawn(move || {
        let Ok((mut first, _)) = listener.accept() else {
            return;
        };
        head(&first);
        let _ = heard.send(());
        let Ok((mut second, _)) = listener.accept() else {
            return;
        };
        head(&second);
        drop(second.write_all(
            b"HTTP/1.1 418 I'm a teapot\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        ));
        drop(second);
        if released.recv().is_ok() {
            drop(first.write_all(late));
        }
    });
    (origin, hearing, release)
}

impl Rig {
    fn settled(&mut self) {
        while self.woken.try_recv().is_ok() {}
    }

    fn resumed(&mut self) {
        self.woken
            .recv_timeout(Duration::from_secs(10))
            .expect("the older request completes");
        block_on(self.session.resume());
        block_on(self.session.describe());
    }
}

#[test]
fn the_demonstration_ignores_an_answer_older_than_the_last_request() {
    for late in [
        &b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"[..],
        &b""[..],
    ] {
        let (origin, hearing, release) = racing(late);
        let mut rig = Rig::launched(
            SOURCE,
            Grant {
                fetch: Origins::Any,
                ..Grant::default()
            },
            "request.ts",
            &[],
        );
        let url = format!("{origin}/same");
        rig.requests(&url);
        hearing
            .recv_timeout(Duration::from_secs(10))
            .expect("the first request arrives");
        rig.requests(&url);
        rig.until(&format!("HTTP 418 from {url}"));
        rig.settled();
        release.send(()).expect("the server waits to answer late");
        rig.resumed();
        let text = rig.text().join("\n");
        assert!(text.contains(&format!("HTTP 418 from {url}")), "{text}");
        assert!(!text.contains("500") && !text.contains("failed"), "{text}");
    }
}
