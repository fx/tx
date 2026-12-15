use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use base64::Engine as _;
use rcgen::{CertifiedKey, PublicKeyData, generate_simple_self_signed};
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use sha2::{Digest, Sha256};

const HEAD_BOUND: usize = 64 * 1024;
const SLOW_PIECE: usize = 1024;
const SLOW_PAUSE: Duration = Duration::from_millis(25);
const GLANCE: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    At,
    Held,
    Slow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub declared: bool,
    pub cut: bool,
    pub cors: bool,
    pub pace: Pace,
}

impl Answer {
    #[must_use]
    pub fn body(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body,
            declared: true,
            cut: false,
            cors: true,
            pace: Pace::At,
        }
    }

    #[must_use]
    pub fn status(status: u16) -> Self {
        Self {
            status,
            ..Self::body(b"no picture here".to_vec())
        }
    }

    #[must_use]
    pub fn redirect(location: &str) -> Self {
        Self::status(302).header("location", location)
    }

    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    #[must_use]
    pub fn undeclared(self) -> Self {
        Self {
            declared: false,
            ..self
        }
    }

    #[must_use]
    pub fn cut(self) -> Self {
        Self { cut: true, ..self }
    }

    #[must_use]
    pub fn private(self) -> Self {
        Self {
            cors: false,
            ..self
        }
    }

    #[must_use]
    pub fn paced(self, pace: Pace) -> Self {
        Self { pace, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub origin: usize,
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl Received {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
struct State {
    epoch: u64,
    answers: HashMap<String, Answer>,
    released: Vec<String>,
    received: Vec<Received>,
    closed: Vec<String>,
    finished: Vec<String>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    fn released(&self, path: &str) {
        let mut state = self.lock();
        let epoch = state.epoch;
        while state.epoch == epoch && !state.released.iter().any(|released| released == path) {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

pub struct Loopback {
    certificate: Vec<u8>,
    fingerprint: String,
    origins: Vec<String>,
    shared: Arc<Shared>,
}

fn reason(phrase: u16) -> &'static str {
    match phrase {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        404 => "Not Found",
        _ => "Status",
    }
}

fn head(stream: &mut impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut byte = [0; 1];
    while !bytes.ends_with(b"\r\n\r\n") && bytes.len() < HEAD_BOUND {
        if stream.read(&mut byte)? == 0 {
            break;
        }
        bytes.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn parsed(origin: usize, head: &str) -> Received {
    let mut lines = head.lines();
    let mut words = lines.next().unwrap_or_default().split_whitespace();
    let method = words.next().unwrap_or_default().to_owned();
    let path = words.next().unwrap_or_default().to_owned();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    Received {
        origin,
        method,
        path,
        headers,
    }
}

fn written(stream: &mut impl Write, bytes: &[u8]) -> bool {
    stream
        .write_all(bytes)
        .and_then(|()| stream.flush())
        .is_ok()
}

fn respond(stream: &mut impl Write, answer: &Answer, shared: &Shared, path: &str) -> bool {
    let mut lines = vec![
        format!("HTTP/1.1 {} {}", answer.status, reason(answer.status)),
        String::from("connection: close"),
    ];
    if answer.declared {
        let length = answer.body.len() + usize::from(answer.cut);
        lines.push(format!("content-length: {length}"));
    }
    if answer.cors {
        lines.push(String::from("access-control-allow-origin: *"));
    }
    lines.extend(
        answer
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}")),
    );
    let text = format!("{}\r\n\r\n", lines.join("\r\n"));
    if answer.pace == Pace::Held {
        shared.released(path);
    }
    if !written(stream, text.as_bytes()) {
        return false;
    }
    if answer.pace != Pace::Slow {
        return written(stream, &answer.body);
    }
    for piece in answer.body.chunks(SLOW_PIECE) {
        if !written(stream, piece) {
            return false;
        }
        thread::sleep(SLOW_PAUSE);
    }
    true
}

fn serve(stream: TcpStream, config: Arc<ServerConfig>, origin: usize, shared: &Shared) {
    let Ok(connection) = ServerConnection::new(config) else {
        return;
    };
    let socket = stream.try_clone();
    let mut tls = StreamOwned::new(connection, stream);
    let Ok(head) = head(&mut tls) else {
        return;
    };
    let received = parsed(origin, &head);
    let path = received.path.clone();
    let answer = {
        let mut state = shared.lock();
        state.received.push(received);
        let answer = state.answers.get(&path).cloned();
        drop(state);
        shared.changed.notify_all();
        answer.unwrap_or_else(|| Answer::status(404))
    };
    let complete = respond(&mut tls, &answer, shared, &path);
    if complete {
        tls.conn.send_close_notify();
        drop(tls.flush());
    }
    if let Ok(socket) = socket {
        drop(socket.shutdown(Shutdown::Both));
    }
    shared.change(|state| {
        if complete {
            state.finished.push(path);
        } else {
            state.closed.push(path);
        }
    });
}

fn listen(listener: TcpListener, config: &Arc<ServerConfig>, origin: usize, shared: &Arc<Shared>) {
    let config = Arc::clone(config);
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let config = Arc::clone(&config);
            let shared = Arc::clone(&shared);
            thread::spawn(move || serve(stream, config, origin, &shared));
        }
    });
}

impl Loopback {
    pub fn start() -> Result<Self, String> {
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(vec![String::from("127.0.0.1")])
                .map_err(|error| format!("no certificate could be made: {error}"))?;
        let certificate = cert.der().to_vec();
        let fingerprint = base64::engine::general_purpose::STANDARD
            .encode(Sha256::digest(signing_key.subject_public_key_info()));
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| format!("no TLS configuration could be made: {error}"))?
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(certificate.clone())], key)
            .map_err(|error| format!("the certificate cannot be served: {error}"))?;
        let config = Arc::new(config);
        let shared = Arc::new(Shared::default());
        let mut origins = Vec::new();
        for origin in 0..2 {
            let listener = TcpListener::bind("127.0.0.1:0")
                .map_err(|error| format!("no loopback port could be opened: {error}"))?;
            let port = listener
                .local_addr()
                .map_err(|error| error.to_string())?
                .port();
            origins.push(format!("https://127.0.0.1:{port}"));
            listen(listener, &config, origin, &shared);
        }
        Ok(Self {
            certificate,
            fingerprint,
            origins,
            shared,
        })
    }

    #[must_use]
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    #[must_use]
    pub fn origin(&self, which: usize) -> &str {
        self.origins.get(which).map_or("", String::as_str)
    }

    #[must_use]
    pub fn url(&self, which: usize, path: &str) -> String {
        format!("{}{path}", self.origin(which))
    }

    pub fn answer(&self, path: &str, answer: Answer) {
        self.shared.change(|state| {
            state.answers.insert(path.to_owned(), answer);
        });
    }

    pub fn release(&self, path: &str) {
        self.shared
            .change(|state| state.released.push(path.to_owned()));
    }

    pub fn reset(&self) {
        self.shared.change(|state| {
            *state = State {
                epoch: state.epoch + 1,
                ..State::default()
            };
        });
    }

    #[must_use]
    pub fn received(&self) -> Vec<Received> {
        self.shared.lock().received.clone()
    }

    #[must_use]
    pub fn count(&self, path: &str) -> usize {
        self.shared
            .lock()
            .received
            .iter()
            .filter(|received| received.path == path)
            .count()
    }

    #[must_use]
    pub fn paths(&self) -> Vec<String> {
        self.shared
            .lock()
            .received
            .iter()
            .map(|received| received.path.clone())
            .collect()
    }

    #[must_use]
    pub fn closed(&self, path: &str) -> usize {
        self.shared
            .lock()
            .closed
            .iter()
            .filter(|closed| *closed == path)
            .count()
    }

    #[must_use]
    pub fn finished(&self, path: &str) -> usize {
        self.shared
            .lock()
            .finished
            .iter()
            .filter(|finished| *finished == path)
            .count()
    }

    pub fn until(&self, patience: Duration, done: impl Fn(&Self) -> bool) -> bool {
        let started = Instant::now();
        let mut state = self.shared.lock();
        loop {
            drop(state);
            if done(self) {
                return true;
            }
            state = self.shared.lock();
            let Some(left) = patience.checked_sub(started.elapsed()) else {
                return false;
            };
            state = self
                .shared
                .changed
                .wait_timeout(state, left.min(GLANCE))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.reset();
    }
}
