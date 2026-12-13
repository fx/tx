use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

pub const PREFIX: &str = "/tools/tx/";
const DEPLOYMENT: &str = "marketplaces/";
const ENDLESS: [&str; 2] = [
    "/tools/tx/marketplaces/fixtures/endless/index.ts",
    "/tools/tx/marketplaces/fixtures/huge/big.png",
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
pub const ECHO: &str = "/tools/tx/capability/echo";
pub const BOUNCE: &str = "/tools/tx/capability/redirect";
const CHUNK: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    pub sent: u64,
    pub ended: bool,
}

type Streams = Mutex<HashMap<String, Stream>>;

#[derive(Clone)]
pub struct Server {
    pub port: u16,
    requests: Arc<Mutex<Vec<String>>>,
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

fn serve(
    mut stream: TcpStream,
    port: u16,
    bundle: &Path,
    deployment: &Path,
    requests: &Mutex<Vec<String>>,
    streams: &Streams,
) {
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut header = String::new();
    let mut sent = Vec::new();
    while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
        if let Some((name, _)) = header.split_once(':') {
            sent.push(name.trim().to_ascii_lowercase());
        }
        header.clear();
    }
    let target = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let path = decoded(target.split(['?', '#']).next().unwrap_or("/"));
    if let Ok(mut log) = requests.lock() {
        log.push(path.clone());
    }
    if ENDLESS.contains(&path.as_str()) {
        endless(&mut stream, &path, streams);
        return;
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
        let carried = |name: &str| {
            if sent.iter().any(|header| header == name) {
                "sent"
            } else {
                "absent"
            }
        };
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
        let streams: Arc<Streams> = Arc::default();
        let (log, endless) = (Arc::clone(&requests), Arc::clone(&streams));
        thread::spawn(move || {
            let bundle = Arc::new(bundle);
            let deployment = Arc::new(deployment);
            for stream in listener.incoming().flatten() {
                let (bundle, deployment, log, endless) = (
                    Arc::clone(&bundle),
                    Arc::clone(&deployment),
                    Arc::clone(&log),
                    Arc::clone(&endless),
                );
                thread::spawn(move || serve(stream, port, &bundle, &deployment, &log, &endless));
            }
        });
        Ok(Self {
            port,
            requests,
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

    pub fn reset(&self) {
        if let Ok(mut streams) = self.streams.lock() {
            streams.clear();
        }
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().map_or_default(|log| log.clone())
    }
}
