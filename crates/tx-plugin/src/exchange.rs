use std::{
    collections::{BTreeMap, VecDeque},
    io,
    mem::take,
    net::Ipv6Addr,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll, ready},
    time::Duration,
};

use hyper::{
    Method, Request, Response, StatusCode, Uri, Version,
    body::{Body, Bytes, Frame, Incoming, SizeHint},
    ext::ReasonPhrase,
    header::{
        CONNECTION, CONTENT_LENGTH, COOKIE, HOST, HeaderMap, HeaderName, HeaderValue,
        TRANSFER_ENCODING,
    },
    http::uri::Authority,
    rt::{Read, ReadBufCursor, Write},
};
use rustix::net::sockopt::set_socket_linger;
use serde_json::{Map, Value, json};
use tokio::{
    net::TcpStream,
    sync::{OwnedSemaphorePermit, mpsc},
    time::Instant,
};

use crate::{
    capability::{Delivery, joined},
    chunk::CHUNK_BOUND,
    coding::Coding,
    flow::{Arrival, Flow},
    gzip::{Gzip, PRESSED_BOUND, accepted},
    perform::{Post, Tap},
};

pub(crate) const HEAD_BOUND: usize = 64 * 1024;
pub(crate) const HEADERS: usize = 4096;
pub(crate) const SEPARATORS: usize = ": \r\n".len();
const READ: usize = 16 * 1024;
const NOTHING: Feed = Feed::Sized(0);
const OWNED: [&str; 7] = [
    "connection",
    "content-length",
    "keep-alive",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub(crate) enum Form {
    Empty(Option<u64>),
    Whole(u64),
    Streamed,
}

pub(crate) struct Opening {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) size: usize,
    pub(crate) form: Form,
    pub(crate) gzip: bool,
}

pub(crate) enum Said {
    Began(Opening),
    Part { bytes: Vec<u8>, more: bool },
    Ended,
    Failed,
}

pub(crate) fn answered(headers: &[(String, String)]) -> Result<(HeaderMap, usize), String> {
    if headers.len() > HEADERS {
        return Err(format!("the answer has more than {HEADERS} headers"));
    }
    let size: usize = headers
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum();
    if size > HEAD_BOUND {
        return Err(format!(
            "the answer's headers are larger than {HEAD_BOUND} bytes"
        ));
    }
    let mut sent = HeaderMap::new();
    for (name, value) in headers {
        let unfit = || format!("the answer's header {name:?} is not one HTTP allows");
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| unfit())?;
        let value = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| unfit())?;
        if !OWNED.contains(&name.as_str()) {
            sent.append(name, value);
        }
    }
    Ok((sent, size + headers.len() * SEPARATORS))
}

struct Counted {
    bytes: Vec<u8>,
    unsent: Arc<AtomicUsize>,
}

impl AsRef<[u8]> for Counted {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.unsent.fetch_sub(self.bytes.len(), Ordering::SeqCst);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Feed {
    Head,
    Sized(u64),
    Chunked(Coding),
}

pub(crate) type Place = Arc<OwnedSemaphorePermit>;

pub(crate) struct Accepted {
    pub(crate) door: u32,
    pub(crate) method: String,
    pub(crate) tap: Option<Arc<Tap>>,
    pub(crate) said: mpsc::UnboundedSender<Said>,
    pub(crate) over: Arc<AtomicBool>,
    pub(crate) place: Option<Place>,
    pub(crate) gzip: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Waiting,
    Opened,
    Begun,
    Headed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Next,
    Rest,
    Asked,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Unended,
    Failed,
    Ended,
}

struct Exchange {
    id: u32,
    post: Post,
    tap: Arc<Tap>,
    over: Arc<AtomicBool>,
    unsent: Arc<AtomicUsize>,
    response: Option<Response<Outgoing>>,
    reserved: usize,
    queue: VecDeque<Bytes>,
    received: bool,
    old: bool,
    left: Option<u64>,
    gzip: Option<Gzip>,
    stage: Stage,
    want: Want,
    end: End,
}

impl Exchange {
    fn event(&self, flow: Flow, value: Value) {
        self.post
            .post(Arrival::new(self.id, flow, Ok(Delivery::value(value))));
    }

    fn settle(&self, how: &str) {
        if !self.over.swap(true, Ordering::SeqCst) {
            if !self.received {
                self.tap.fail();
            }
            self.event(Flow::Over, json!(["over", how]));
        }
    }

    fn pressed(&mut self, bytes: Vec<u8>, last: bool) -> Vec<u8> {
        let pressing = self.gzip.as_mut();
        let Some(gzip) = pressing.filter(|_| last || !bytes.is_empty()) else {
            return bytes;
        };
        let pressed = gzip.press(&bytes, last);
        self.end = pressed.as_ref().map_or(End::Failed, |_| self.end);
        pressed.unwrap_or_default()
    }

    fn push(&mut self, bytes: Vec<u8>) {
        let bytes = self.pressed(bytes, self.want == Want::Nothing);
        if !bytes.is_empty() {
            self.unsent.fetch_add(bytes.len(), Ordering::SeqCst);
            self.queue.push_back(Bytes::from_owner(Counted {
                bytes,
                unsent: Arc::clone(&self.unsent),
            }));
        }
    }

    fn frame(&mut self) -> Poll<Option<Result<Frame<Bytes>, &'static str>>> {
        if self.end == End::Failed {
            return Poll::Ready(Some(Err("the answer failed")));
        }
        let bytes = self.queue.pop_front();
        let finished = self.want == Want::Nothing;
        if finished && self.queue.is_empty() && (self.sized() || bytes.is_none()) {
            self.end = End::Ended;
        }
        match bytes {
            Some(bytes) => Poll::Ready(Some(Ok(Frame::data(bytes)))),
            None if finished => Poll::Ready(None),
            None => Poll::Pending,
        }
    }

    fn part(&mut self, bytes: Vec<u8>, more: bool) {
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let fits = self
            .left
            .is_none_or(|left| length <= left && more == (length < left));
        if self.want != Want::Asked || !fits {
            self.end = End::Failed;
            return;
        }
        self.left = self.left.map(|left| left - length);
        self.want = match (more, self.left) {
            (true, _) => Want::Rest,
            (false, Some(_)) => Want::Nothing,
            (false, None) => Want::Next,
        };
        self.push(bytes);
    }

    fn finish(&mut self) {
        if self.want != Want::Asked || self.left.is_some() {
            self.end = End::Failed;
            return;
        }
        self.want = Want::Nothing;
        self.push(Vec::new());
    }

    fn sized(&self) -> bool {
        self.left.is_some() && self.gzip.is_none()
    }

    fn cut(&self) -> bool {
        self.old && !self.sized() && self.stage >= Stage::Begun
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        self.settle("left");
    }
}

pub(crate) struct Fresh {
    pub(crate) id: u32,
    pub(crate) body: Incoming,
    pub(crate) tap: Arc<Tap>,
    pub(crate) said: mpsc::UnboundedReceiver<Said>,
}

struct State {
    ahead: Vec<u8>,
    eof: bool,
    head: Vec<u8>,
    since: Option<Instant>,
    idle: Instant,
    feed: Feed,
    replied: bool,
    closing: bool,
    exchange: Option<Exchange>,
    fresh: Option<Fresh>,
}

impl State {
    fn feed(&mut self, room: usize) -> Vec<u8> {
        let most = room.min(self.ahead.len());
        let length = match self.feed {
            Feed::Head => {
                let most = most.min(HEAD_BOUND.saturating_sub(self.head.len()));
                let before = self.head.len();
                self.head
                    .extend_from_slice(self.ahead.get(..most).unwrap_or_default());
                let end = terminated(&self.head, before).unwrap_or(self.head.len());
                self.head.truncate(end);
                end - before
            }
            Feed::Sized(left) => {
                let length = most.min(usize::try_from(left).unwrap_or(usize::MAX));
                let left = left - u64::try_from(length).unwrap_or(left);
                self.feed = Feed::Sized(left);
                length
            }
            Feed::Chunked(mut coding) => {
                let length = coding.pass(self.ahead.get(..most).unwrap_or_default());
                self.feed = if coding == Coding::Whole {
                    NOTHING
                } else {
                    Feed::Chunked(coding)
                };
                length
            }
        };
        self.ahead.drain(..length).collect()
    }

    fn noticed(&mut self) {
        if self.feed == Feed::Head && self.since.is_none() && !self.ahead.is_empty() {
            self.since = Some(Instant::now());
        }
    }

    fn flushed(&mut self) {
        let Some(exchange) = self
            .exchange
            .as_mut()
            .filter(|exchange| exchange.stage >= Stage::Begun)
        else {
            return;
        };
        exchange
            .unsent
            .fetch_sub(take(&mut exchange.reserved), Ordering::SeqCst);
        exchange.stage = Stage::Headed;
        if exchange.end != End::Ended {
            return;
        }
        exchange.settle("sent");
        self.closing |= !exchange.received;
        self.exchange = None;
        self.feed = if self.closing { NOTHING } else { Feed::Head };
        self.head.clear();
        self.since = None;
        self.replied = false;
        self.idle = Instant::now();
        self.noticed();
    }
}

fn terminated(head: &[u8], before: usize) -> Option<usize> {
    (before.saturating_sub(2)..head.len()).find_map(|at| {
        let rest = head.get(at..)?;
        let length = if rest.starts_with(b"\n\n") {
            2
        } else if rest.starts_with(b"\n\r\n") {
            3
        } else {
            return None;
        };
        Some(at + length).filter(|end| *end > before)
    })
}

fn target(head: &[u8]) -> Option<&[u8]> {
    head.split(|byte| matches!(byte, b' ' | b'\r' | b'\n'))
        .filter(|word| !word.is_empty())
        .nth(1)
}

fn placed(authority: &str) -> bool {
    let bracketed = authority
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .map(|(host, port)| (host.parse::<Ipv6Addr>().is_ok(), port));
    let (sound, port) = bracketed.unwrap_or_else(|| {
        let (host, port) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        let named = !host.is_empty() && !host.contains(['@', '[', ']']);
        (named && host.parse::<Authority>().is_ok(), port)
    });
    let numbered = |port: &str| {
        let digits = port.bytes().all(|digit| digit.is_ascii_digit());
        digits && (port.is_empty() || port.parse::<u16>().is_ok())
    };
    sound && (port.is_empty() || port.strip_prefix(':').is_some_and(numbered))
}

fn hosted(headers: &HeaderMap, version: Version, uri: &Uri) -> bool {
    let mut named = headers.get_all(HOST).iter();
    let first = named.next();
    if named.next().is_some() || (first.is_none() && version == Version::HTTP_11) {
        return false;
    }
    if first.is_some_and(|host| !host.is_empty() && !host.to_str().is_ok_and(placed)) {
        return false;
    }
    uri.authority()
        .is_none_or(|authority| placed(authority.as_str()))
}

fn located(method: &Method, uri: &Uri, head: &[u8]) -> Option<String> {
    if *method == Method::CONNECT || target(head)?.contains(&b'#') {
        return None;
    }
    let path = uri.path_and_query()?.as_str();
    if path == "*" && *method != Method::OPTIONS {
        return None;
    }
    let root = if path.starts_with('?') { "/" } else { "" };
    Some(format!("{root}{path}"))
}

fn coded(headers: &HeaderMap) -> bool {
    let mut codings = headers.get_all(TRANSFER_ENCODING).iter();
    let first = codings.next();
    first.is_none_or(|coding| coding.as_bytes().eq_ignore_ascii_case(b"chunked"))
        && codings.next().is_none()
}

fn fields(headers: &HeaderMap, host: Option<&Authority>) -> Map<String, Value> {
    let decoded = |value: &HeaderValue| String::from_utf8_lossy(value.as_bytes()).into_owned();
    let (cookies, others): (Vec<_>, Vec<_>) = headers
        .iter()
        .map(|(name, value)| (name.as_str().to_owned(), decoded(value)))
        .partition(|(name, _)| name == COOKIE.as_str());
    let mut fields: Map<String, Value> = joined(others)
        .into_iter()
        .map(|(name, value)| (name, Value::from(value)))
        .collect();
    if !cookies.is_empty() {
        let cookies: Vec<String> = cookies.into_iter().map(|(_, value)| value).collect();
        fields.insert(COOKIE.as_str().to_owned(), Value::from(cookies.join("; ")));
    }
    if let Some(host) = host {
        fields.insert(HOST.as_str().to_owned(), Value::from(host.as_str()));
    }
    fields
}

pub(crate) type Accepting = Arc<Mutex<BTreeMap<u32, Accepted>>>;

pub(crate) struct Guest {
    pub(crate) id: u32,
    pub(crate) door: u32,
    pub(crate) post: Post,
    pub(crate) accepting: Accepting,
}

pub(crate) struct Wire {
    stream: TcpStream,
    place: Place,
    state: Mutex<State>,
}

impl Wire {
    pub(crate) fn new(stream: TcpStream, place: Place) -> Self {
        Self {
            stream,
            place,
            state: Mutex::new(State {
                ahead: Vec::new(),
                eof: false,
                head: Vec::new(),
                since: None,
                idle: Instant::now(),
                feed: Feed::Head,
                replied: false,
                closing: false,
                exchange: None,
                fresh: None,
            }),
        }
    }

    pub(crate) fn stream(&self) -> &TcpStream {
        &self.stream
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn poll_fill(&self, context: &mut Context<'_>) -> Poll<()> {
        let mut bytes = [0; READ];
        loop {
            let ready = ready!(self.stream.poll_read_ready(context));
            let read = ready.and_then(|()| self.stream.try_read(&mut bytes));
            let mut state = self.state();
            match read {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                Ok(length) if length > 0 => {
                    state
                        .ahead
                        .extend_from_slice(bytes.get(..length).unwrap_or_default());
                    state.noticed();
                }
                Ok(_) | Err(_) => state.eof = true,
            }
            return Poll::Ready(());
        }
    }

    pub(crate) fn poll_left(&self, context: &mut Context<'_>) -> Poll<()> {
        loop {
            {
                let state = self.state();
                if state.eof {
                    return Poll::Ready(());
                }
                if state.feed != NOTHING || state.ahead.len() >= HEAD_BOUND {
                    return Poll::Pending;
                }
            }
            ready!(self.poll_fill(context));
        }
    }

    pub(crate) fn poll_drained(&self, context: &mut Context<'_>) -> Poll<()> {
        loop {
            {
                let mut state = self.state();
                if state.eof {
                    return Poll::Ready(());
                }
                state.ahead.clear();
            }
            ready!(self.poll_fill(context));
        }
    }

    pub(crate) fn arrived(
        &self,
        request: Request<Incoming>,
        guest: Guest,
    ) -> Option<Response<Outgoing>> {
        let (parts, body) = request.into_parts();
        let mut state = self.state();
        state.replied = true;
        state.feed = NOTHING;
        state.since = None;
        let url = located(&parts.method, &parts.uri, &state.head);
        let sound = hosted(&parts.headers, parts.version, &parts.uri) && coded(&parts.headers);
        let Some(url) = url.filter(|_| sound) else {
            state.closing = true;
            return Some(refused());
        };
        let received = body.is_end_stream();
        if !received {
            let length = body.size_hint().exact();
            state.feed = length.map_or(Feed::Chunked(Coding::Start), Feed::Sized);
        }
        let (said, heard) = mpsc::unbounded_channel();
        let over = Arc::new(AtomicBool::new(false));
        let tap = Arc::new(Tap::default());
        let exchange = Exchange {
            id: guest.id,
            post: guest.post,
            tap: Arc::clone(&tap),
            over: Arc::clone(&over),
            unsent: Arc::default(),
            response: None,
            reserved: 0,
            queue: VecDeque::new(),
            received,
            old: parts.version == Version::HTTP_10,
            left: None,
            gzip: None,
            stage: Stage::Waiting,
            want: Want::Next,
            end: End::Unended,
        };
        let accepted = Accepted {
            door: guest.door,
            method: parts.method.as_str().to_owned(),
            tap: (!received).then(|| Arc::clone(&tap)),
            said,
            over,
            place: Some(Arc::clone(&self.place)),
            gzip: accepted(&parts.headers),
        };
        guest
            .accepting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(guest.id, accepted);
        exchange.event(
            Flow::Request,
            json!(["request", guest.door, {
                "method": parts.method.as_str(),
                "url": url,
                "headers": fields(&parts.headers, parts.uri.authority()),
            }, received]),
        );
        state.exchange = Some(exchange);
        state.fresh = Some(Fresh {
            id: guest.id,
            body,
            tap,
            said: heard,
        });
        None
    }

    pub(crate) fn fresh(&self) -> Option<Fresh> {
        self.state().fresh.take()
    }

    pub(crate) fn response(&self) -> Poll<Response<Outgoing>> {
        let mut state = self.state();
        let answered = state.exchange.as_mut().and_then(|exchange| {
            let response = exchange.response.take()?;
            exchange.stage = Stage::Begun;
            if response.body().is_end_stream() {
                exchange.end = End::Ended;
            }
            Some(response)
        });
        answered.map_or(Poll::Pending, Poll::Ready)
    }

    pub(crate) fn hear(self: &Arc<Self>, said: Said) {
        let mut state = self.state();
        let answering = state.exchange.as_mut();
        let _ = answering.map(|exchange| self.told(exchange, said));
    }

    fn told(self: &Arc<Self>, exchange: &mut Exchange, said: Said) {
        match said {
            Said::Began(opening) if exchange.stage == Stage::Waiting => {
                self.open(exchange, opening);
            }
            Said::Part { bytes, more } => exchange.part(bytes, more),
            Said::Ended => exchange.finish(),
            Said::Began(_) | Said::Failed if exchange.stage > Stage::Waiting => {
                exchange.end = End::Failed;
            }
            Said::Began(_) | Said::Failed => {
                let opening = Opening {
                    status: StatusCode::INTERNAL_SERVER_ERROR,
                    headers: HeaderMap::new(),
                    size: 0,
                    form: Form::Empty(None),
                    gzip: false,
                };
                self.open(exchange, opening);
            }
        }
    }

    fn open(self: &Arc<Self>, exchange: &mut Exchange, opening: Opening) {
        exchange.stage = Stage::Opened;
        exchange.reserved = opening.size;
        exchange.unsent.fetch_add(opening.size, Ordering::SeqCst);
        let mut headers = opening.headers;
        let plain = !opening.gzip;
        exchange.left = match opening.form {
            Form::Empty(length) => {
                exchange.want = Want::Nothing;
                if let Some(length) = length.filter(|_| plain) {
                    headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
                }
                Some(0)
            }
            Form::Whole(length) => {
                exchange.want = Want::Rest;
                Some(length)
            }
            Form::Streamed => None,
        };
        let bodied = exchange.want != Want::Nothing;
        exchange.gzip = (opening.gzip && bodied).then(Gzip::new);
        let mut response = Response::new(Outgoing {
            wire: Some(Arc::clone(self)),
            length: exchange.left.filter(|_| exchange.sized()),
        });
        if opening.status.canonical_reason().is_none() {
            response
                .extensions_mut()
                .insert(ReasonPhrase::from_static(b""));
        }
        *response.status_mut() = opening.status;
        *response.headers_mut() = headers;
        exchange.response = Some(response);
    }

    pub(crate) fn received(&self, whole: bool) {
        let mut state = self.state();
        state.feed = NOTHING;
        let answering = state.exchange.iter_mut();
        answering.for_each(|exchange| exchange.received = whole);
    }

    pub(crate) fn ask(&self, bound: usize) {
        let mut state = self.state();
        let Some(exchange) = state.exchange.as_mut().filter(|exchange| {
            let unsent = exchange.unsent.load(Ordering::SeqCst);
            let most = exchange
                .gzip
                .as_ref()
                .map_or(CHUNK_BOUND, |_| PRESSED_BOUND);
            let room = unsent == 0 || unsent.saturating_add(most) <= bound;
            exchange.stage == Stage::Headed && exchange.end == End::Unended && room
        }) else {
            return;
        };
        match exchange.want {
            Want::Next => exchange.event(Flow::Next, json!(["next"])),
            Want::Rest => exchange.event(Flow::Take, json!(["take"])),
            Want::Asked | Want::Nothing => return,
        }
        exchange.want = Want::Asked;
    }

    pub(crate) fn abandon(&self) -> bool {
        let exchange = self.state().exchange.take();
        let cut = exchange.is_some_and(|exchange| exchange.cut());
        if cut {
            let _ = set_socket_linger(&self.stream, Some(Duration::ZERO));
        }
        cut
    }

    #[cfg(test)]
    pub(crate) fn unsent(&self) -> usize {
        let state = self.state();
        let exchange = state.exchange.as_ref();
        exchange.map_or(0, |exchange| exchange.unsent.load(Ordering::SeqCst))
    }

    pub(crate) fn answering(&self) -> bool {
        self.state().exchange.is_some()
    }

    pub(crate) fn closing(&self) -> bool {
        self.state().closing
    }

    pub(crate) fn unanswered(&self) -> bool {
        !self.state().replied
    }

    pub(crate) fn waiting(&self) -> Option<(Instant, bool)> {
        let state = self.state();
        state
            .exchange
            .is_none()
            .then(|| (state.since.unwrap_or(state.idle), state.since.is_some()))
    }
}

fn refused() -> Response<Outgoing> {
    let mut response = Response::new(Outgoing {
        wire: None,
        length: Some(0),
    });
    *response.status_mut() = StatusCode::BAD_REQUEST;
    response
        .headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("close"));
    response
}

pub(crate) struct Outgoing {
    wire: Option<Arc<Wire>>,
    length: Option<u64>,
}

impl Body for Outgoing {
    type Data = Bytes;
    type Error = &'static str;

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, &'static str>>> {
        let mut state = self.wire.as_ref().map(|wire| wire.state());
        state
            .as_mut()
            .and_then(|state| state.exchange.as_mut())
            .map_or(Poll::Ready(None), Exchange::frame)
    }

    fn is_end_stream(&self) -> bool {
        self.length == Some(0)
    }

    fn size_hint(&self) -> SizeHint {
        self.length
            .map_or_else(SizeHint::default, SizeHint::with_exact)
    }
}

pub(crate) struct Io(pub(crate) Arc<Wire>);

impl Read for Io {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        mut cursor: ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            {
                let mut state = self.0.state();
                if state.feed == NOTHING {
                    return Poll::Pending;
                }
                if !state.ahead.is_empty() {
                    cursor.put_slice(&state.feed(cursor.remaining()));
                    return Poll::Ready(Ok(()));
                }
                if state.eof {
                    return Poll::Ready(Ok(()));
                }
            }
            ready!(self.0.poll_fill(context));
        }
    }
}

impl Write for Io {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.poll_write_vectored(context, &[io::IoSlice::new(bytes)])
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        slices: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.0.state().replied = true;
        loop {
            ready!(self.0.stream.poll_write_ready(context))?;
            match self.0.stream.try_write_vectored(slices) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                written => return Poll::Ready(written),
            }
        }
    }

    fn is_write_vectored(&self) -> bool {
        true
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.0.state().flushed();
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
