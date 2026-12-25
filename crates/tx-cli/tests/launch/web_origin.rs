use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::fd::OwnedFd,
    sync::{Arc, Mutex},
    thread,
};

use rustix::net::{AddressFamily, SocketType, bind, getsockname, socket};
use serde_json::Value;

use crate::{
    support::PATIENCE,
    web::{Reply, Web},
};

#[derive(Debug)]
pub struct Asked {
    pub line: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Asked {
    fn read(stream: &TcpStream) -> Self {
        let mut reader = BufReader::new(stream);
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).expect("a line of the head");
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            lines.push(line.to_owned());
        }
        let headers: Vec<_> = lines
            .iter()
            .skip(1)
            .map(|line| line.split_once(": ").unwrap_or((line, "")))
            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
            .collect();
        let mut asked = Self {
            line: lines.first().cloned().unwrap_or_default(),
            headers,
            body: Vec::new(),
        };
        let length = asked
            .header("content-length")
            .first()
            .map_or(0, |length| length.parse().expect("the length of the body"));
        asked.body.resize(length, 0);
        reader.read_exact(&mut asked.body).expect("a whole body");
        asked
    }

    pub fn header(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(found, _)| found == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

pub struct Origin {
    pub port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Origin {
    pub fn at(ip: &str, answer: impl Fn(&str, TcpStream) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind((ip, 0)).expect("a port");
        let port = listener.local_addr().expect("its address").port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        let answer = Arc::new(answer);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let stream = stream.expect("a connection");
                let (kept, answer) = (Arc::clone(&kept), Arc::clone(&answer));
                thread::spawn(move || {
                    let one = Asked::read(&stream);
                    let target = one.line.split(' ').nth(1).unwrap_or_default().to_owned();
                    kept.lock().expect("the requests").push(one);
                    answer(&target, stream);
                });
            }
        });
        Self { port, asked }
    }

    pub fn new(answer: impl Fn(&str, TcpStream) + Send + Sync + 'static) -> Self {
        Self::at("127.0.0.1", answer)
    }

    pub fn plain() -> Self {
        Self::new(|target, stream| replied(stream, "200 OK", "", target))
    }

    pub fn moving(to: &str) -> Self {
        let to = to.to_owned();
        Self::new(move |_, stream| {
            replied(stream, "307 Moved", &format!("location: {to}\r\n"), "");
        })
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn taken(&self) -> Vec<Asked> {
        self.asked.lock().expect("the requests").drain(..).collect()
    }

    pub fn one(&self) -> Asked {
        let mut taken = self.taken();
        assert_eq!(taken.len(), 1, "{taken:?}");
        taken.remove(0)
    }
}

pub struct Deaf {
    pub origin: String,
    _held: OwnedFd,
}

impl Deaf {
    pub fn new() -> Self {
        let held = socket(AddressFamily::INET, SocketType::STREAM, None).expect("a socket");
        bind(&held, &SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).expect("a port");
        let address = getsockname(&held).expect("its address");
        let address = SocketAddr::try_from(address).expect("an address with a port");
        Self {
            origin: format!("http://{address}"),
            _held: held,
        }
    }
}

pub fn replied(mut stream: TcpStream, status: &str, headers: &str, body: &str) {
    stream.set_write_timeout(Some(PATIENCE)).expect("a bound");
    let length = body.len();
    let whole = format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {length}\r\nconnection: close\r\n\r\n{body}"
    );
    drop(stream.write_all(whole.as_bytes()));
}

#[derive(Debug, PartialEq)]
pub struct Relayed {
    pub status: u64,
    pub headers: Value,
    pub body: String,
}

fn unchunked(mut rest: &[u8]) -> Vec<u8> {
    let mut whole = Vec::new();
    loop {
        let end = rest
            .windows(2)
            .position(|pair| pair == b"\r\n")
            .expect("the size of a chunk");
        let size = str::from_utf8(&rest[..end]).expect("a size of text");
        let size = usize::from_str_radix(size, 16).expect("a size in hexadecimal");
        if size == 0 {
            return whole;
        }
        whole.extend_from_slice(&rest[end + 2..end + 2 + size]);
        rest = &rest[end + 2 + size + 2..];
    }
}

impl Web {
    fn posting(&self, plugin: &str, request: &str, length: usize) -> String {
        format!(
            "POST /-/fetch/{plugin} HTTP/1.1\r\nHost: {}\r\ntx-request: {request}\r\nContent-Length: {length}",
            self.address
        )
    }

    pub fn posted(&self, plugin: &str, request: &str, body: &[u8]) -> Reply {
        self.answered(&self.posting(plugin, request, body.len()), body)
    }

    pub fn holding(&self, plugin: &str, request: &str, body: &[u8]) -> TcpStream {
        self.opened(&self.posting(plugin, request, body.len()), body)
    }

    pub fn relayed(&self, plugin: &str, request: &Value) -> Relayed {
        Relayed::from(&self.posted(plugin, &request.to_string(), b""))
    }

    pub fn refused(&self, plugin: &str, request: &Value, status: u16, said: &str) {
        refusal(
            &self.posted(plugin, &request.to_string(), b""),
            status,
            said,
        );
    }
}

impl From<&Reply> for Relayed {
    fn from(reply: &Reply) -> Self {
        assert_eq!(reply.status, 200, "{reply:?}");
        let kind = reply.header("content-type");
        assert_eq!(kind, Some("application/octet-stream"), "{reply:?}");
        assert_eq!(reply.header("cache-control"), Some("no-store"));
        assert_eq!(reply.header("content-encoding"), None);
        assert_eq!(reply.header("transfer-encoding"), Some("chunked"));
        let answer = reply.header("tx-response").expect("the origin's answer");
        assert!(answer.is_ascii(), "{answer}");
        let mut answer: Value = serde_json::from_str(answer).expect("an answer in JSON");
        Self {
            status: answer["status"].as_u64().expect("a status"),
            headers: answer["headers"].take(),
            body: String::from_utf8(unchunked(&reply.body)).expect("a body of text"),
        }
    }
}

pub fn refusal(reply: &Reply, status: u16, said: &str) {
    assert_eq!(reply.status, status, "{reply:?}");
    assert_eq!(reply.header("tx-response"), None, "{reply:?}");
    let kind = reply.header("content-type");
    assert_eq!(kind, Some("text/plain; charset=utf-8"), "{reply:?}");
    assert!(reply.text().contains(said), "{said}: {reply:?}");
}
