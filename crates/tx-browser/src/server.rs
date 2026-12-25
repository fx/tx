use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use crate::source;

pub const PREFIX: &str = "/tools/tx/";
const DEPLOYMENT: &str = "marketplaces/";
const ENDLESS: [&str; 4] = [
    "/tools/tx/marketplaces/fixtures/endless/index.ts",
    NARROWED,
    "/tools/tx/marketplaces/fixtures/huge/big.png",
    FLOOD,
];
pub const REDIRECTS: [(&str, &str); 4] = [
    (
        "/tools/tx/marketplaces/fixtures/moved/index.ts",
        "/tools/tx/marketplaces/elsewhere/index.ts",
    ),
    (
        "/tools/tx/marketplaces/fixtures/away/lib.ts",
        "http://localhost:{port}/tools/tx/marketplaces/elsewhere/lib.ts",
    ),
    (
        "/tools/tx/marketplaces/fixtures/astray/near.png",
        "/tools/tx/marketplaces/elsewhere/red.png",
    ),
    (
        "/tools/tx/marketplaces/fixtures/astray/far.png",
        "http://localhost:{port}/tools/tx/marketplaces/elsewhere/far.png",
    ),
];
pub const NARROWED: &str = "/tools/tx/marketplaces/fixtures/narrowed/index.ts";
pub const LARGE: &str = "/tools/tx/capability/large";
pub const LARGER: &str = "/tools/tx/capability/larger";
pub const LARGE_SIZE: usize = 4 * 1024 * 1024 + 1;
pub const LARGER_SIZE: usize = 5 * 1024 * 1024 + 1;
pub const HELD: &str = "/tools/tx/marketplaces/fixtures/sizing/held.png";
pub const ECHO: &str = "/tools/tx/capability/echo";
pub const BOUNCE: &str = "/tools/tx/capability/redirect";
pub const OPENED: &str = "/tools/tx/opened/";
pub const SLOW: &str = "/tools/tx/capability/slow";
pub const SILENT: &str = "/tools/tx/capability/silent";
pub const FLOOD: &str = "/tools/tx/capability/endless";
pub const DEMO: &str = "/tools/tx/capability/demo";
pub const BURST: &str = "/tools/tx/capability/burst";
pub const WHOLE: &str = "/tools/tx/capability/whole";
pub const WHOLE_SIZE: usize = 64 * 1024 * 1024;
pub const DROPPED: &str = "/tools/tx/capability/dropped";
pub const TORN: &str = "/tools/tx/capability/torn";
pub const TEAR: &str = "/tools/tx/capability/tear";
pub const TINY: &str = "/tools/tx/capability/tiny";
pub const TINY_SIZE: usize = 2 * tx_plugin::HELD_CHUNKS;
pub const NUDGE: &str = "/tools/tx/capability/nudge";
pub const RELEASE: &str = "/tools/tx/capability/release";
pub const PIECES: [&[u8]; 4] = [b"caf\xc3", b"\xa9 one ", b"two ", b"three"];
const CHUNK: usize = 64 * 1024;
const STREAMED: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nTransfer-Encoding: chunked\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
const RELEASE_WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    pub sent: u64,
    pub ended: bool,
    pub released: usize,
}

type Streams = Mutex<HashMap<String, Stream>>;

#[derive(Clone)]
pub struct Server {
    pub port: u16,
    requests: Arc<Mutex<Vec<String>>>,
    opened: Arc<Mutex<Vec<String>>>,
    streams: Arc<Streams>,
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        _ => "text/plain; charset=utf-8",
    }
}

fn decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut decoded = Vec::new();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let escaped = (byte == b'%')
            .then(|| path.get(index + 1..index + 3))
            .flatten()
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        if let Some(value) = escaped {
            decoded.push(value);
            index += 3;
        } else {
            decoded.push(byte);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
        .then(|| root.join(relative))
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8], extra: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{extra}Connection: close\r\n\r\n",
        body.len()
    );
    drop(
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(body)),
    );
}

fn large(stream: &mut TcpStream, path: &str) {
    let size = if path == LARGE {
        LARGE_SIZE
    } else {
        LARGER_SIZE
    };
    respond(stream, "200 OK", "text/plain", &vec![b'l'; size], "");
}

fn endless(stream: &mut TcpStream, path: &str, streams: &Streams) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    let chunk = format!("{CHUNK:x}\r\n{}\r\n", "/".repeat(CHUNK));
    let mut written = stream.write_all(head.as_bytes());
    while written.is_ok() {
        written = stream.write_all(chunk.as_bytes());
        if written.is_ok()
            && let Ok(mut streams) = streams.lock()
        {
            streams.entry(path.to_owned()).or_default().sent += CHUNK as u64;
        }
    }
    if let Ok(mut streams) = streams.lock() {
        streams.entry(path.to_owned()).or_default().ended = true;
    }
}

fn record(streams: &Streams, path: &str, change: impl FnOnce(&mut Stream)) {
    if let Ok(mut streams) = streams.lock() {
        change(streams.entry(path.to_owned()).or_default());
    }
}

fn released(streams: &Streams, path: &str) -> usize {
    streams
        .lock()
        .ok()
        .and_then(|streams| streams.get(path).map(|stream| stream.released))
        .unwrap_or_default()
}

fn framed(bytes: &[u8]) -> Vec<u8> {
    let mut framed = format!("{:x}\r\n", bytes.len()).into_bytes();
    framed.extend_from_slice(bytes);
    framed.extend_from_slice(b"\r\n");
    framed
}

fn waited(streams: &Streams, path: &str, index: usize) -> bool {
    let started = Instant::now();
    while released(streams, path) <= index {
        if started.elapsed() > RELEASE_WAIT {
            return false;
        }
        thread::sleep(POLL);
    }
    true
}

fn piece(stream: &mut TcpStream, streams: &Streams, index: usize, bytes: &[u8]) -> bool {
    if !waited(streams, SLOW, index) {
        return false;
    }
    let written = stream.write_all(&framed(bytes)).is_ok();
    if written {
        record(streams, SLOW, |slow| slow.sent += bytes.len() as u64);
    }
    written
}

fn slow(stream: &mut TcpStream, streams: &Streams) {
    if stream.write_all(STREAMED.as_bytes()).is_err() {
        return;
    }
    for (index, bytes) in PIECES.iter().enumerate() {
        if !piece(stream, streams, index, bytes) {
            return;
        }
    }
    if stream.write_all(b"0\r\n\r\n").is_ok() {
        record(streams, SLOW, |slow| slow.ended = true);
    }
}

fn silent(stream: &mut TcpStream, streams: &Streams) {
    if stream.write_all(STREAMED.as_bytes()).is_err() {
        return;
    }
    let mut byte = [0];
    while stream.read(&mut byte).is_ok_and(|read| read > 0) {}
    record(streams, SILENT, |silent| silent.ended = true);
}

fn placed(index: usize) -> Vec<u8> {
    let first = index * CHUNK / 4;
    (first..first + CHUNK / 4)
        .flat_map(|word| {
            [0, 6, 12, 18].map(|shift| b'0' + u8::try_from(word >> shift & 63).unwrap_or_default())
        })
        .collect()
}

fn poured(stream: &mut TcpStream, streams: &Streams, path: &str, size: usize) -> bool {
    if stream.write_all(STREAMED.as_bytes()).is_err() {
        return false;
    }
    for index in 0..size / CHUNK {
        if stream.write_all(&framed(&placed(index))).is_err() {
            return false;
        }
        record(streams, path, |poured| poured.sent += CHUNK as u64);
    }
    true
}

fn whole(stream: &mut TcpStream, streams: &Streams) {
    if poured(stream, streams, WHOLE, WHOLE_SIZE) && stream.write_all(b"0\r\n\r\n").is_ok() {
        record(streams, WHOLE, |whole| whole.ended = true);
    }
}

fn dropped(stream: &mut TcpStream, streams: &Streams) {
    let held = usize::try_from(tx_plugin::HELD_BOUND).unwrap_or(usize::MAX);
    if poured(stream, streams, DROPPED, held) && waited(streams, DROPPED, 0) {
        drop(stream.shutdown(Shutdown::Both));
        record(streams, DROPPED, |dropped| dropped.ended = true);
    }
}

fn torn(stream: &mut TcpStream, streams: &Streams) {
    if stream.write_all(STREAMED.as_bytes()).is_ok()
        && waited(streams, TORN, 0)
        && stream.write_all(&framed(b"overtaken")).is_ok()
        && waited(streams, TORN, 1)
    {
        drop(stream.shutdown(Shutdown::Both));
    }
}

fn tiny(stream: &mut TcpStream, streams: &Streams) {
    drop(stream.set_nodelay(true));
    if stream.write_all(STREAMED.as_bytes()).is_err() {
        return;
    }
    let body = placed(0);
    let mut bytes = body.chunks(1).take(TINY_SIZE).enumerate();
    let written = bytes.all(|(index, byte)| {
        let asked = index == 0 || waited(streams, TINY, index - 1);
        let written = asked && stream.write_all(&framed(byte)).is_ok();
        if written {
            record(streams, TINY, |tiny| tiny.sent += 1);
        }
        written
    });
    if written && stream.write_all(b"0\r\n\r\n").is_ok() {
        record(streams, TINY, |tiny| tiny.ended = true);
    }
}

fn burst(stream: &mut TcpStream, streams: &Streams) {
    let first = stream.write_all(STREAMED.as_bytes()).is_ok()
        && stream.write_all(&framed(b"first ")).is_ok();
    if first
        && waited(streams, BURST, 0)
        && stream.write_all(&framed(b"second")).is_ok()
        && stream.write_all(b"0\r\n\r\n").is_ok()
    {
        record(streams, BURST, |burst| burst.ended = true);
    }
}

fn demonstrated(stream: &mut TcpStream, streams: &Streams) {
    source::speak(stream, &|sent| {
        record(streams, DEMO, |demo| demo.sent += sent);
    });
    record(streams, DEMO, |demo| demo.ended = true);
}

fn opened(stream: &mut TcpStream, path: &str, referer: &str, log: &Mutex<Vec<String>>) {
    if let Ok(mut log) = log.lock() {
        log.push(format!("{path} referer {referer}"));
    }
    respond(
        stream,
        "200 OK",
        "text/html; charset=utf-8",
        b"<!doctype html><title>opened</title>opened",
        "",
    );
}

struct Logs<'a> {
    requests: &'a Mutex<Vec<String>>,
    opened: &'a Mutex<Vec<String>>,
    streams: &'a Streams,
}

fn requested(stream: &TcpStream) -> Option<(String, Vec<String>)> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut header = String::new();
    let mut sent = Vec::new();
    while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
        if let Some((name, _)) = header.split_once(':') {
            sent.push(name.trim().to_ascii_lowercase());
        }
        header.clear();
    }
    Some((line, sent))
}

fn serve(mut stream: TcpStream, port: u16, bundle: &Path, deployment: &Path, logs: &Logs<'_>) {
    let streams = logs.streams;
    let Some((line, sent)) = requested(&stream) else {
        return;
    };
    let target = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let path = decoded(target.split(['?', '#']).next().unwrap_or("/"));
    if let Ok(mut log) = logs.requests.lock() {
        log.push(path.clone());
    }
    if ENDLESS.contains(&path.as_str()) {
        endless(&mut stream, &path, streams);
        return;
    }
    let carried = |name: &str| {
        if sent.iter().any(|header| header == name) {
            "sent"
        } else {
            "absent"
        }
    };
    if path.starts_with(OPENED) {
        return opened(&mut stream, &path, carried("referer"), logs.opened);
    }
    if path == HELD && !waited(streams, HELD, 0) {
        return;
    }
    match path.as_str() {
        SLOW => return slow(&mut stream, streams),
        SILENT => return silent(&mut stream, streams),
        DEMO => return demonstrated(&mut stream, streams),
        LARGE | LARGER => return large(&mut stream, &path),
        WHOLE => return whole(&mut stream, streams),
        DROPPED => return dropped(&mut stream, streams),
        TORN => return torn(&mut stream, streams),
        TEAR => {
            record(streams, TORN, |torn| torn.released += 1);
            return respond(&mut stream, "200 OK", "text/plain", b"torn", "");
        }
        TINY => return tiny(&mut stream, streams),
        NUDGE => {
            record(streams, TINY, |tiny| tiny.released += 1);
            return respond(&mut stream, "200 OK", "text/plain", b"nudged", "");
        }
        BURST => return burst(&mut stream, streams),
        RELEASE => {
            record(streams, BURST, |burst| burst.released += 1);
            return respond(&mut stream, "200 OK", "text/plain", b"released", "");
        }
        _ => {}
    }
    if let Some((_, location)) = REDIRECTS.iter().find(|(source, _)| *source == path) {
        let location = location.replace("{port}", &port.to_string());
        respond(
            &mut stream,
            "302 Found",
            "text/plain",
            b"",
            &format!("Location: {location}\r\n"),
        );
        return;
    }
    if path == ECHO {
        let body = format!(
            "cookie {} referer {}",
            carried("cookie"),
            carried("referer")
        );
        respond(&mut stream, "200 OK", "text/plain", body.as_bytes(), "");
        return;
    }
    if path == BOUNCE {
        respond(
            &mut stream,
            "302 Found",
            "text/plain",
            b"",
            &format!("Location: {ECHO}\r\n"),
        );
        return;
    }
    if path == PREFIX.trim_end_matches('/') {
        respond(
            &mut stream,
            "301 Moved Permanently",
            "text/plain",
            b"",
            &format!("Location: {PREFIX}\r\n"),
        );
        return;
    }
    let file = path.strip_prefix(PREFIX).and_then(|relative| {
        if relative.is_empty() {
            inside(bundle, "index.html")
        } else if let Some(offered) = relative.strip_prefix(DEPLOYMENT) {
            inside(deployment, offered)
        } else {
            inside(bundle, relative)
        }
    });
    match file.and_then(|file| fs::read(&file).ok().map(|body| (file, body))) {
        Some((file, body)) => respond(&mut stream, "200 OK", content_type(&file), &body, ""),
        None => respond(&mut stream, "404 Not Found", "text/plain", b"not found", ""),
    }
}

impl Server {
    pub fn start(bundle: PathBuf, deployment: PathBuf) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let streams: Arc<Streams> = Arc::default();
        let (log, links, endless) = (
            Arc::clone(&requests),
            Arc::clone(&opened),
            Arc::clone(&streams),
        );
        thread::spawn(move || {
            let bundle = Arc::new(bundle);
            let deployment = Arc::new(deployment);
            for stream in listener.incoming().flatten() {
                let (bundle, deployment, log, links, endless) = (
                    Arc::clone(&bundle),
                    Arc::clone(&deployment),
                    Arc::clone(&log),
                    Arc::clone(&links),
                    Arc::clone(&endless),
                );
                thread::spawn(move || {
                    let logs = Logs {
                        requests: &log,
                        opened: &links,
                        streams: &endless,
                    };
                    serve(stream, port, &bundle, &deployment, &logs);
                });
            }
        });
        Ok(Self {
            port,
            requests,
            opened,
            streams,
        })
    }

    pub fn address(&self, query: &str) -> String {
        format!("http://127.0.0.1:{}{PREFIX}{query}", self.port)
    }

    pub fn stream(&self, path: &str) -> Stream {
        self.streams
            .lock()
            .ok()
            .and_then(|streams| streams.get(path).copied())
            .unwrap_or_default()
    }

    pub fn release(&self, path: &str) {
        record(&self.streams, path, |stream| stream.released += 1);
    }

    pub fn reset(&self) {
        if let Ok(mut streams) = self.streams.lock() {
            streams.clear();
        }
    }

    pub fn opened(&self) -> Vec<String> {
        self.opened.lock().map_or_default(|log| log.clone())
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().map_or_default(|log| log.clone())
    }
}
