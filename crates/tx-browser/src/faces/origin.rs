use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Instant,
};

use super::{PATIENCE, STEP};

const HEAD: &[u8] = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
const LIMITED: &[u8] = b"HTTP/1.1 429 Too Many Requests\r\ntransfer-encoding: chunked\r\n\r\n";
const PAUSED: &[&[u8]] = &[b"caf\xc3", b"\xa9", b" au", b""];
pub const PIECES: &[&[u8]] = &[
    b"\xef\xbb\xbf: ping\n\n",
    b"event: other\ndata: x\n\n: ping\n\n",
    b"data: ch",
    b"anged\r",
    b"\n\r",
    b"\n: ping\n\n",
];
const LARGE: usize = 60_000;

#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub target: String,
    pub head: String,
    body: Vec<u8>,
}

#[derive(Default)]
struct Seen {
    asked: Vec<Asked>,
    closed: Vec<String>,
}

#[derive(Clone)]
pub struct Origin {
    port: u16,
    seen: Arc<Mutex<Seen>>,
}

fn asked(stream: &TcpStream) -> io::Result<Asked> {
    let mut reader = BufReader::new(stream);
    let mut asked = Asked::default();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line.trim_end().is_empty() {
            break;
        }
        asked.head.push_str(&line);
    }
    asked.target = asked.head.split(' ').nth(1).unwrap_or_default().to_owned();
    let length = asked
        .head
        .lines()
        .filter_map(|line| line.split_once(": "))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, length)| length.parse().ok())
        .unwrap_or(0);
    asked.body.resize(length, 0);
    reader.read_exact(&mut asked.body)?;
    Ok(asked)
}

fn whole(stream: &mut TcpStream, head: &str, body: &[u8]) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

fn echoed(asked: &Asked) -> Vec<u8> {
    let sent = asked
        .head
        .lines()
        .filter(|line| line.to_lowercase().starts_with("x-"));
    let line = asked.head.lines().next().unwrap_or_default();
    let mut echo = line.as_bytes().to_vec();
    for header in sent {
        echo.push(b'\n');
        echo.extend_from_slice(header.as_bytes());
    }
    echo.push(b'\n');
    echo.extend_from_slice(&asked.body);
    echo
}

fn chunk(stream: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    write!(stream, "{:x}\r\n", bytes.len())?;
    stream.write_all(bytes)?;
    stream.write_all(b"\r\n")
}

impl Origin {
    pub fn start() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let origin = Self {
            port,
            seen: Arc::default(),
        };
        let served = origin.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let origin = served.clone();
                thread::spawn(move || drop(origin.answered(stream)));
            }
        });
        Ok(origin)
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn with<T>(&self, work: impl FnOnce(&mut Seen) -> T) -> T {
        work(&mut self.seen.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn asked(&self, target: &str) -> Vec<Asked> {
        self.with(|seen| {
            let found = seen.asked.iter().filter(|asked| asked.target == target);
            found.cloned().collect()
        })
    }

    pub fn until(&self, what: &str, done: impl Fn(&Self) -> bool) -> Result<(), String> {
        let started = Instant::now();
        while !done(self) {
            if started.elapsed() > PATIENCE {
                return Err(format!("the origin never saw {what}"));
            }
            thread::sleep(STEP);
        }
        Ok(())
    }

    pub fn closed(&self, target: &str) -> Result<(), String> {
        self.until(&format!("{target} closed"), |origin| {
            origin.with(|seen| seen.closed.iter().any(|closed| closed == target))
        })
    }

    fn paced(
        &self,
        stream: &mut TcpStream,
        pieces: &[&[u8]],
        address: impl Fn(usize) -> String,
    ) -> Result<(), String> {
        let sent = |result: io::Result<()>| result.map_err(|error| error.to_string());
        sent(stream.write_all(HEAD))?;
        for (step, bytes) in pieces.iter().enumerate() {
            let target = address(step);
            self.until(&target, |origin| !origin.asked(&target).is_empty())?;
            sent(chunk(stream, bytes))?;
        }
        Ok(())
    }

    fn left(&self, stream: &mut TcpStream, target: &str) -> io::Result<()> {
        let ended = stream.read(&mut [0]);
        self.with(|seen| seen.closed.push(target.to_owned()));
        ended.map(drop)
    }

    fn answered(&self, mut stream: TcpStream) -> Result<(), String> {
        let asked = asked(&stream).map_err(|error| error.to_string())?;
        self.with(|seen| seen.asked.push(asked.clone()));
        let target = asked.target.as_str();
        let stream = &mut stream;
        let sent = match target.split('?').next().unwrap_or_default() {
            "/echo" => whole(
                stream,
                "201 Created\r\nx-name: caf\u{e9} \u{1f600}\r\nset-cookie: a=b",
                &echoed(&asked),
            ),
            "/bytes" => whole(stream, "200 OK", b"\xef\xbb\xbfa\0\xff\xe2\x82"),
            "/large" => whole(stream, "200 OK", "\u{20ac}".repeat(LARGE).as_bytes()),
            "/dropped" => Ok(()),
            "/paced" => return self.paced(stream, PAUSED, |step| format!("/step/{step}")),
            "/pieces" => {
                let sent = self.paced(stream, PIECES, |step| format!("/next{target}/{step}"));
                let left = self.left(stream, target);
                sent?;
                left
            }
            "/cut" => {
                let part = stream.write_all(HEAD).and_then(|()| chunk(stream, b"part"));
                if target == "/cut?late" {
                    self.until("/cut/now", |origin| !origin.asked("/cut/now").is_empty())?;
                }
                part
            }
            "/endless" => {
                let zeros = vec![0; LARGE];
                let mut sent = stream.write_all(HEAD);
                while sent.is_ok() {
                    sent = chunk(stream, &zeros);
                }
                self.with(|seen| seen.closed.push(target.to_owned()));
                sent
            }
            path if path.starts_with("/silent") => {
                let opened = stream.write_all(HEAD).and_then(|()| chunk(stream, b"part"));
                opened.and(self.left(stream, target))
            }
            "/limited" => {
                let head = match self.asked(target).len() {
                    1 => LIMITED,
                    _ => HEAD,
                };
                let opened = stream.write_all(head).and_then(|()| chunk(stream, b"part"));
                opened.and(self.left(stream, target))
            }
            _ => whole(stream, "200 OK", b""),
        };
        sent.map_err(|error| error.to_string())
    }
}
