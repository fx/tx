use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

pub const PREFIX: &str = "/tools/tx/";
const DEPLOYMENT: &str = "marketplaces/";

#[derive(Clone)]
pub struct Server {
    pub port: u16,
    requests: Arc<Mutex<Vec<String>>>,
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

fn serve(mut stream: TcpStream, bundle: &Path, deployment: &Path, requests: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut header = String::new();
    while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
        header.clear();
    }
    let target = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let path = decoded(target.split(['?', '#']).next().unwrap_or("/"));
    if let Ok(mut log) = requests.lock() {
        log.push(path.clone());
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
        let log = Arc::clone(&requests);
        thread::spawn(move || {
            let bundle = Arc::new(bundle);
            let deployment = Arc::new(deployment);
            for stream in listener.incoming().flatten() {
                let (bundle, deployment, log) = (
                    Arc::clone(&bundle),
                    Arc::clone(&deployment),
                    Arc::clone(&log),
                );
                thread::spawn(move || serve(stream, &bundle, &deployment, &log));
            }
        });
        Ok(Self { port, requests })
    }

    pub fn address(&self, query: &str) -> String {
        format!("http://127.0.0.1:{}{PREFIX}{query}", self.port)
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().map_or_default(|log| log.clone())
    }
}
