use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt,
    future::{Future, poll_fn},
    io::{self, Read, Write},
    mem,
    os::unix::process::CommandExt,
    pin::pin,
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    task::{Poll, Waker},
    thread,
    time::Duration,
};

use reqwest::{
    Method, Url,
    blocking::{Client, Response},
    header::{HeaderMap, LOCATION},
    redirect::Policy,
};
use rustix::{
    io::Errno,
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};
use serde_json::{Value, json};

use crate::capability::{
    Completion, Context, Delivery, Effect, ExecRequest, FetchRequest, Fetched, Gate, HOPS,
    MALFORMED, MARKETPLACES, OUTPUT_BOUND, Origins, Outcome, PluginInfo, SpawnRequest, UNKNOWN,
    is_redirect, joined, listing, optional, origin, text, too_large, unowned, unprovided,
};
use crate::{
    Failure, Listener,
    audio::{Output, Playing},
    block::block_on,
    chunk::{HELD_BOUND, HELD_CHUNKS, Piece, Splitter},
    doors::Doors,
    flow::{Arrival, Arrivals, Flow, Tapped, ended, opened},
    served::{Dialect, MODULE_STACK, module},
    sleep::{Clock, Sleeps},
    sound::AudioRequest,
    spawn::Running,
    stop::{Stop, refused_while_stopping},
    storage::{Shelf, stored},
};

const EXTENSIONS: &str = "tx.marketplaces.module takes a .ts, .mts, .tsx, .js or .mjs file";

pub type Notify = Arc<dyn Fn() + Send + Sync>;
pub type Clocked = Arc<dyn Clock + Send + Sync>;
pub type Listing = Arc<dyn Fn() -> Vec<PluginInfo> + Send + Sync>;
pub type Shelved = Arc<dyn Shelf + Send + Sync>;
pub type Stocked = Arc<dyn Library + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketplaceFile {
    pub marketplace: String,
    pub path: String,
    pub commit: Option<String>,
}

pub trait Library {
    fn list(&self) -> Result<Value, String>;

    fn read(&self, file: &MarketplaceFile) -> Result<Vec<u8>, String>;

    fn update(&self, marketplace: &str, ticket: Arc<Ticket>, done: Updating);
}

pub type Updating = Box<dyn FnOnce(Result<Value, String>) + Send>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Waiting,
    Begun,
    Abandoned,
}

#[derive(Debug, Default)]
pub struct Ticket(Mutex<Stage>);

impl Ticket {
    fn leave(&self, next: Stage) -> Stage {
        let mut stage = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if *stage == Stage::Waiting {
            *stage = next;
        }
        *stage
    }

    pub fn begin(&self) -> bool {
        self.leave(Stage::Begun) == Stage::Begun
    }

    pub fn abandon(&self) {
        self.leave(Stage::Abandoned);
    }

    #[must_use]
    pub fn abandoned(&self) -> bool {
        self.leave(Stage::Waiting) == Stage::Abandoned
    }
}

impl MarketplaceFile {
    fn parse(json: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|_| MALFORMED.to_owned())?;
        Ok(Self {
            marketplace: text(&value, "marketplace").ok_or(MALFORMED)?,
            path: text(&value, "path").ok_or(MALFORMED)?,
            commit: optional(&value, "commit")?,
        })
    }
}

fn compiled(library: &dyn Library, file: &MarketplaceFile, dialect: Dialect) -> Outcome {
    let bytes = reason(library.read(file), "tx.marketplaces.module failed")?;
    Ok(Delivery::value(match module(&file.path, &bytes, dialect) {
        Ok(served) => served.to_value(),
        Err(problem) => problem.to_value(),
    }))
}

pub(crate) fn reason<T, E: fmt::Display>(result: Result<T, E>, context: &str) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}

fn desktop_origin(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    origin(parsed.scheme(), parsed.host_str()?, parsed.port())
}

fn client() -> Result<Client, String> {
    reason(
        Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .build(),
        UNMADE,
    )
}

pub(crate) fn asynchronous() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .referer(false)
        .no_proxy()
}

fn too_many(url: &str) -> String {
    format!("tx.fetch failed: the request to {url} was redirected more than {HOPS} times")
}

const UNMADE: &str = "tx.fetch failed: no HTTP client could be made";

fn ran(status: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Delivery {
    Delivery::value(json!({
        "status": status,
        "stdout": String::from_utf8_lossy(stdout),
        "stderr": String::from_utf8_lossy(stderr),
    }))
}

const STRIPPED: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];

pub(crate) struct Hop {
    pub(crate) url: Url,
    pub(crate) method: Method,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Option<Vec<u8>>,
}

fn send(client: &Client, hop: &Hop) -> reqwest::Result<Response> {
    let mut builder = client.request(hop.method.clone(), hop.url.clone());
    for (name, value) in &hop.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = &hop.body {
        builder = builder.body(body.clone());
    }
    builder.send()
}

pub(crate) type Check<'a> = &'a (dyn Fn(&Url) -> Result<(), String> + Sync);

fn gated<'a>(
    gate: &'a Gate,
    within: &'a Origins,
) -> impl Fn(&Url) -> Result<(), String> + Sync + 'a {
    move |url| {
        gate.fetch(
            url.as_str(),
            desktop_origin(url.as_str()).as_deref(),
            within,
        )
    }
}

fn next(
    check: Check<'_>,
    mut hop: Hop,
    status: u16,
    location: &str,
    first: &str,
) -> Result<Hop, String> {
    let url = reason(
        hop.url.join(location),
        &format!(
            "tx.fetch failed: the request to {first} redirected to a location that is not a URL"
        ),
    )?;
    check(&url)?;
    if desktop_origin(url.as_str()) != desktop_origin(hop.url.as_str()) {
        hop.headers
            .retain(|(name, _)| !STRIPPED.contains(&name.to_ascii_lowercase().as_str()));
    }
    if status == 303 || (matches!(status, 301 | 302) && hop.method == Method::POST) {
        hop.method = Method::GET;
        hop.body = None;
    }
    hop.url = url;
    Ok(hop)
}

fn fields(headers: &HeaderMap) -> Vec<(String, String)> {
    joined(
        headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect(),
    )
}

fn located(status: u16, headers: &HeaderMap) -> Option<String> {
    headers
        .get(LOCATION)
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
        .filter(|_| is_redirect(status, true))
}

fn received(response: Response, first: &str, bound: u64) -> Outcome {
    let status = response.status().as_u16();
    if response
        .content_length()
        .is_some_and(|length| length > bound)
    {
        return Err(too_large(first, bound));
    }
    let headers = fields(response.headers());
    let mut bytes = Vec::new();
    reason(
        response.take(bound + 1).read_to_end(&mut bytes),
        &format!("tx.fetch failed: the response to {first} could not be read"),
    )?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > bound {
        return Err(too_large(first, bound));
    }
    Ok(Fetched {
        status,
        headers,
        bytes,
    }
    .delivery())
}

fn begin(request: FetchRequest) -> Result<(String, Hop), String> {
    let first = request.url;
    let parsed = Url::parse(&first);
    let unparsed = format!("tx.fetch failed: {first:?} is not a URL");
    let url = reason(parsed, &unparsed)?;
    let hop = Hop {
        url,
        method: reason(
            Method::from_bytes(request.method.as_bytes()),
            &format!(
                "tx.fetch failed: {:?} is not an HTTP method",
                request.method
            ),
        )?,
        headers: request.headers,
        body: request.body,
    };
    Ok((first, hop))
}

fn failed(first: &str) -> String {
    format!("tx.fetch failed: the request to {first} failed")
}

fn fetch(client: &Client, gate: &Gate, mut request: FetchRequest) -> Outcome {
    let within = mem::take(&mut request.origins);
    let (first, mut hop) = begin(request)?;
    for _ in 0..=HOPS {
        let response = reason(send(client, &hop), &failed(&first))?;
        let status = response.status().as_u16();
        match located(status, response.headers()) {
            Some(location) => hop = next(&gated(gate, &within), hop, status, &location, &first)?,
            None => return received(response, &first, gate.response()),
        }
    }
    Err(too_many(&first))
}

#[derive(Default)]
struct Cut {
    cancelled: bool,
    waker: Option<Waker>,
}

#[derive(Default)]
pub(crate) struct Tap {
    cut: Mutex<Cut>,
    held: AtomicU64,
    queued: AtomicUsize,
    failed: AtomicBool,
}

impl Tapped for Arc<Tap> {
    fn failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }
}

impl Tap {
    fn cut(&self) -> std::sync::MutexGuard<'_, Cut> {
        self.cut.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn cancel(&self) {
        let mut cut = self.cut();
        cut.cancelled = true;
        cut.waker.take().into_iter().for_each(Waker::wake);
    }

    pub(crate) fn fail(&self) {
        self.failed.store(true, Ordering::SeqCst);
    }

    pub(crate) fn arrived(&self, bytes: usize) {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        self.held.fetch_add(bytes, Ordering::SeqCst);
    }

    pub(crate) fn queued(&self) {
        self.queued.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn taken(&self, bytes: u64) {
        self.queued
            .update(Ordering::SeqCst, Ordering::SeqCst, |queued| {
                queued.saturating_sub(1)
            });
        self.held
            .update(Ordering::SeqCst, Ordering::SeqCst, |held| {
                held.saturating_sub(bytes)
            });
        self.cut().waker.take().into_iter().for_each(Waker::wake);
    }

    pub(crate) async fn below(&self, bound: u64) -> Option<()> {
        self.until(poll_fn(|_| {
            let queued = self.queued.load(Ordering::SeqCst);
            if self.held.load(Ordering::SeqCst) < bound && queued < HELD_CHUNKS {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }))
        .await
    }

    pub(crate) async fn until<F: Future>(&self, future: F) -> Option<F::Output> {
        let mut future = pin!(future);
        poll_fn(|context| {
            {
                let mut cut = self.cut();
                if cut.cancelled {
                    return Poll::Ready(None);
                }
                cut.waker = Some(context.waker().clone());
            }
            future.as_mut().poll(context).map(Some)
        })
        .await
    }
}

type Sent = (Flow, String);

fn shut(message: String) -> Sent {
    (Flow::Shut, message)
}

fn broken(message: String) -> Sent {
    (Flow::Ended, message)
}

async fn sent(client: &reqwest::Client, hop: &Hop) -> reqwest::Result<reqwest::Response> {
    let mut builder = client.request(hop.method.clone(), hop.url.clone());
    for (name, value) in &hop.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = &hop.body {
        builder = builder.body(body.clone());
    }
    builder.send().await
}

pub(crate) async fn reached(
    client: &reqwest::Client,
    check: Check<'_>,
    first: &str,
    mut hop: Hop,
) -> Result<reqwest::Response, String> {
    for _ in 0..=HOPS {
        let response = reason(sent(client, &hop).await, &failed(first))?;
        let status = response.status().as_u16();
        match located(status, response.headers()) {
            Some(location) => hop = next(check, hop, status, &location, first)?,
            None => return Ok(response),
        }
    }
    Err(too_many(first))
}

struct Stream<'a> {
    id: u32,
    gate: &'a Gate,
    tap: &'a Tap,
    send: &'a dyn Fn(Arrival),
}

impl Stream<'_> {
    fn part(&self, flow: Flow, outcome: Outcome) {
        (self.send)(Arrival::new(self.id, flow, outcome));
    }

    fn piece(&self, piece: Piece) {
        self.tap.queued();
        self.part(Flow::Part, Ok(piece.delivery()));
    }

    async fn flow(&self, client: &reqwest::Client, mut request: FetchRequest) -> Result<(), Sent> {
        let within = mem::take(&mut request.origins);
        let (first, hop) = begin(request).map_err(shut)?;
        let Some(reached) = self
            .tap
            .until(reached(client, &gated(self.gate, &within), &first, hop))
            .await
        else {
            return Ok(());
        };
        let mut response = reached.map_err(shut)?;
        let status = response.status().as_u16();
        self.part(Flow::Opened, Ok(opened(status, fields(response.headers()))));
        let unread = format!("tx.fetch failed: the response to {first} could not be read");
        let mut splitter = Splitter::default();
        while self.tap.below(HELD_BOUND).await.is_some()
            && let Some(read) = self.tap.until(response.chunk()).await
        {
            let Some(bytes) = reason(read, &unread).map_err(broken)? else {
                if let Some(piece) = splitter.finish() {
                    self.piece(piece);
                }
                self.part(Flow::Ended, Ok(ended()));
                return Ok(());
            };
            self.tap.arrived(bytes.len());
            for piece in splitter.push(&bytes) {
                self.piece(piece);
            }
        }
        Ok(())
    }

    fn run(&self, request: FetchRequest) -> Result<(), Sent> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let runtime = reason(runtime, UNMADE).map_err(shut)?;
        let client = reason(asynchronous().build(), UNMADE).map_err(shut)?;
        runtime.block_on(self.flow(&client, request))
    }

    fn streamed(&self, request: FetchRequest) {
        if let Err((flow, message)) = self.run(request) {
            self.tap.fail();
            self.part(flow, Err(message));
        }
    }
}

#[derive(Clone)]
pub(crate) struct Post {
    sender: mpsc::Sender<Option<Arrival>>,
    sent: Arc<AtomicU64>,
    notify: Option<Notify>,
}

impl Post {
    pub(crate) fn post(&self, arrival: Arrival) {
        drop(self.sender.send(Some(arrival)));
        self.sent.fetch_add(1, Ordering::SeqCst);
        if let Some(notify) = &self.notify {
            notify();
        }
    }
}

#[cfg(test)]
impl Post {
    pub(crate) fn detached() -> (Self, mpsc::Receiver<Option<Arrival>>) {
        let (sender, receiver) = mpsc::channel();
        let post = Self {
            sender,
            sent: Arc::default(),
            notify: None,
        };
        (post, receiver)
    }

    pub(crate) fn notifying(notify: Notify) -> (Self, mpsc::Receiver<Option<Arrival>>) {
        let (post, receiver) = Self::detached();
        let notify = Some(notify);
        (Self { notify, ..post }, receiver)
    }
}

fn empty() -> Box<dyn Read + Send> {
    Box::new(io::empty())
}

fn boxed(stream: impl Read + Send + 'static) -> Box<dyn Read + Send> {
    Box::new(stream)
}

pub(crate) fn stop(group: Pid) {
    let _ = kill_process_group(group, Signal::KILL);
}

type Collecting = thread::JoinHandle<Option<Vec<u8>>>;

pub(crate) struct Collected {
    pub(crate) group: Pid,
    stdout: Collecting,
    stderr: Collecting,
}

impl Collected {
    pub(crate) fn of(child: &mut Child) -> Self {
        let group = Pid::from_child(child);
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        Self {
            group,
            stdout: collect(stdout.map_or(empty(), boxed), group),
            stderr: collect(stderr.map_or(empty(), boxed), group),
        }
    }

    pub(crate) fn exited(self) -> Exited {
        let exited = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        while waitid(WaitId::Pid(self.group), exited).err() == Some(Errno::INTR) {}
        stop(self.group);
        Exited {
            stdout: self.stdout.join().ok().flatten(),
            stderr: self.stderr.join().ok().flatten(),
        }
    }
}

pub(crate) struct Exited {
    stdout: Option<Vec<u8>>,
    stderr: Option<Vec<u8>>,
}

impl Exited {
    pub(crate) fn outcome(
        self,
        member: &str,
        program: &str,
        waited: io::Result<ExitStatus>,
    ) -> Outcome {
        let failed = format!("{member} failed while running {program:?}");
        let status = reason(waited, &failed)?;
        match (self.stdout, self.stderr) {
            (Some(stdout), Some(stderr)) => Ok(ran(status.code(), &stdout, &stderr)),
            _ => Err(format!(
                "{member} failed: {program:?} wrote more than {OUTPUT_BOUND} bytes to one stream, and was stopped"
            )),
        }
    }
}

fn collect(stream: Box<dyn Read + Send>, group: Pid) -> Collecting {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let most = u64::try_from(OUTPUT_BOUND).unwrap_or(u64::MAX) + 1;
        drop(stream.take(most).read_to_end(&mut bytes));
        if bytes.len() > OUTPUT_BOUND {
            stop(group);
            return None;
        }
        Some(bytes)
    })
}

fn feed(stdin: Option<ChildStdin>, input: Option<Vec<u8>>) {
    if let (Some(mut stdin), Some(input)) = (stdin, input) {
        drop(stdin.write_all(&input));
    }
}

fn finish(mut child: Child, program: &str, stdin: Option<Vec<u8>>) -> Outcome {
    let input = child.stdin.take();
    let feeding = thread::spawn(move || feed(input, stdin));
    let exited = Collected::of(&mut child).exited();
    drop(feeding.join());
    exited.outcome("tx.exec", program, child.wait())
}

fn exec(request: ExecRequest) -> Outcome {
    let mut command = Command::new(&request.program);
    command.args(&request.args);
    if let Some(cwd) = &request.cwd {
        command.current_dir(cwd);
    }
    let (stdin, output) = if request.attach {
        (Stdio::inherit(), [Stdio::inherit(), Stdio::inherit()])
    } else if request.stdin.is_some() {
        (Stdio::piped(), [Stdio::piped(), Stdio::piped()])
    } else {
        (Stdio::null(), [Stdio::piped(), Stdio::piped()])
    };
    let [stdout, stderr] = output;
    command.stdin(stdin).stdout(stdout).stderr(stderr);
    if !request.attach {
        command.process_group(0);
    }
    let program = &request.program;
    let mut child = reason(
        command.spawn(),
        &format!("tx.exec could not start {program:?}"),
    )?;
    if request.attach {
        let waited = child.wait();
        let failed = format!("tx.exec failed while running {program:?}");
        let status = reason(waited, &failed)?;
        return Ok(ran(status.code(), &[], &[]));
    }
    finish(child, program, request.stdin)
}

pub(crate) struct Host {
    gate: Gate,
    context: Cell<Context>,
    outstanding: Cell<usize>,
    moved: Cell<bool>,
    doors: Doors,
    post: Post,
    receiver: mpsc::Receiver<Option<Arrival>>,
    received: Cell<u64>,
    arrivals: RefCell<Arrivals<Arc<Tap>>>,
    effects: RefCell<Vec<Effect>>,
    listing: Listing,
    shelf: Option<Shelved>,
    library: Option<Stocked>,
    tickets: RefCell<Vec<Arc<Ticket>>>,
    client: OnceCell<Result<Client, String>>,
    sleeps: RefCell<Sleeps>,
    running: RefCell<Running>,
    playing: RefCell<Playing>,
    clock: Clocked,
    stop: Option<Stop>,
    _poke: Option<Listener>,
}

pub(crate) struct During<'a>(&'a Host, Context);

impl Drop for Host {
    fn drop(&mut self) {
        self.forget();
    }
}

impl Drop for During<'_> {
    fn drop(&mut self) {
        self.0.context.set(self.1);
    }
}

impl Host {
    pub(crate) fn new(
        gate: Gate,
        notify: Option<Notify>,
        listing: Listing,
        shelf: Option<Shelved>,
        clock: Clocked,
        stop: Option<Stop>,
        (output, doors): (Output, Doors),
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let poke = stop.as_ref().map(|stop| {
            let sender = sender.clone();
            let poke: Listener = Arc::new(move |_| drop(sender.send(None)));
            stop.stopping.listen(&poke);
            poke
        });
        Self {
            gate,
            context: Cell::new(Context::default()),
            outstanding: Cell::new(0),
            moved: Cell::new(false),
            doors,
            post: Post {
                sender,
                sent: Arc::default(),
                notify,
            },
            receiver,
            received: Cell::new(0),
            arrivals: RefCell::default(),
            effects: RefCell::default(),
            listing,
            shelf,
            library: None,
            tickets: RefCell::default(),
            client: OnceCell::new(),
            sleeps: RefCell::default(),
            running: RefCell::default(),
            playing: RefCell::new(Playing::new(output)),
            clock,
            stop,
            _poke: poke,
        }
    }

    pub(crate) fn reading(mut self, library: Option<Stocked>) -> Self {
        self.library = library;
        self
    }

    fn ending(&self) -> bool {
        self.stop.as_ref().is_some_and(Stop::ends)
    }

    pub(crate) fn during(&self, context: Context) -> During<'_> {
        let before = self.context.replace(context);
        During(self, before)
    }

    pub(crate) fn effects(&self) -> Vec<Effect> {
        self.effects.take()
    }

    pub(crate) fn outstanding(&self) -> bool {
        self.outstanding.get() > 0
            || self.until().is_some()
            || self.arrivals.borrow().streaming()
            || self.serving()
    }

    pub(crate) fn serving(&self) -> bool {
        self.doors.serving()
    }

    pub(crate) fn moved(&self) -> bool {
        self.moved.take()
    }

    pub(crate) fn complain(&self, id: u32, failure: &Failure) {
        self.doors.failed(id, failure);
    }

    fn passed(&self, arrival: Arrival) -> Option<Completion> {
        let Arrival {
            mut completion,
            flow,
        } = arrival;
        let id = completion.id;
        if matches!(flow, Flow::Once | Flow::Bound) {
            self.outstanding
                .set(self.outstanding.get().saturating_sub(1));
        }
        let passed = match flow {
            Flow::Request => {
                let open = |tap| self.arrivals.borrow_mut().open(id, tap);
                self.doors.admit(id, self.ending(), open).then_some(())
            }
            Flow::Next | Flow::Take => self.doors.talking(id).then_some(()),
            Flow::Over => self.doors.over(id).then(|| {
                let mut arrivals = self.arrivals.borrow_mut();
                let whole = Value::from(arrivals.whole(id));
                arrivals.close(id);
                let told = completion.outcome.iter_mut();
                let told = told.filter_map(|delivery| delivery.value.as_array_mut());
                told.for_each(|event| event.push(whole.clone()));
            }),
            Flow::Door => self.doors.shut(id).then_some(()),
            Flow::Bound => {
                completion.outcome = self.doors.opened(id, completion.outcome, self.ending());
                Some(())
            }
            Flow::Once | Flow::Opened | Flow::Shut | Flow::Part | Flow::Ended => Some(()),
        };
        passed?;
        self.moved.set(self.moved.get() || flow != Flow::Take);
        Some(completion)
    }

    fn deliverable(&self, fresh: &mut dyn FnMut() -> Option<Arrival>) -> Option<Completion> {
        loop {
            let arrival = self.arrivals.borrow_mut().next(fresh)?;
            if let Some(completion) = self.passed(arrival) {
                return Some(completion);
            }
        }
    }

    pub(crate) fn ready(&self) -> Option<Completion> {
        self.arrived(&mut None)
    }

    fn polled(&self) -> Option<Arrival> {
        let arrival = self.receiver.try_iter().flatten().next()?;
        self.counted();
        Some(arrival)
    }

    fn counted(&self) {
        self.received.set(self.received.get() + 1);
    }

    pub(crate) fn gather(&self) {
        let sent = self.post.sent.load(Ordering::SeqCst);
        let mut queued = sent.saturating_sub(self.received.get());
        let polled = std::iter::from_fn(|| {
            queued = queued.checked_sub(1)?;
            self.polled()
        });
        self.arrivals.borrow_mut().gather(polled);
    }

    pub(crate) fn gathered(&self) -> Option<Completion> {
        self.deliverable(&mut || None).or_else(|| self.slept())
    }

    fn arrived(&self, early: &mut Option<Arrival>) -> Option<Completion> {
        self.deliverable(&mut || early.take().or_else(|| self.polled()))
            .or_else(|| self.slept())
    }

    pub(crate) fn wait(&self) -> Option<Completion> {
        self.waited(false)
    }

    pub(crate) fn evaluating(&self) -> Option<Completion> {
        self.waited(true)
    }

    fn remaining(&self) -> Option<Duration> {
        let stop = self.stop.as_ref()?;
        stop.stopping.remaining(Some(&stop.identity))
    }

    fn waited(&self, evaluating: bool) -> Option<Completion> {
        let mut early = None;
        loop {
            if let Some(ready) = self.arrived(&mut early) {
                return Some(ready);
            }
            if self.ending() && (!evaluating || self.stop.as_ref().is_some_and(Stop::cut)) {
                return None;
            }
            let bound = evaluating.then(|| self.remaining()).flatten();
            let arrival = match self.until().into_iter().chain(bound).min() {
                None => self.receiver.recv().ok()?,
                Some(until) => match self.receiver.recv_timeout(until) {
                    Ok(arrival) => arrival,
                    Err(_) => continue,
                },
            };
            early = arrival.inspect(|_| self.counted());
        }
    }

    pub(crate) fn hold(&self, held: bool) {
        self.arrivals.borrow_mut().hold(held);
    }

    pub(crate) fn chunked(&self) -> bool {
        self.arrivals.borrow_mut().chunked()
    }

    fn slept(&self) -> Option<Completion> {
        let slept = self.sleeps.borrow_mut().due(self.clock.now());
        self.moved.set(self.moved.get() || slept.is_some());
        slept
    }

    pub(crate) fn until(&self) -> Option<Duration> {
        self.sleeps.borrow().until(self.clock.now())
    }

    pub(crate) fn forget(&self) {
        self.sleeps.borrow_mut().clear();
        self.running.borrow().clear();
        self.playing.borrow_mut().clear();
        for ticket in self.tickets.take() {
            ticket.abandon();
        }
        for tap in self.arrivals.borrow_mut().clear() {
            tap.cancel();
        }
        self.doors.end();
    }

    fn expect(&self) {
        self.outstanding.set(self.outstanding.get() + 1);
    }

    fn answered(&self, id: u32, outcome: Outcome) {
        self.expect();
        self.post.post(Arrival::new(id, Flow::Once, outcome));
    }

    fn complete(&self, id: u32, work: impl FnOnce() -> Outcome + Send + 'static) {
        self.expect();
        let post = self.post.clone();
        thread::spawn(move || post.post(Arrival::new(id, Flow::Once, work())));
    }

    fn stream(&self, id: u32, request: FetchRequest) {
        let tap = Arc::new(Tap::default());
        self.arrivals.borrow_mut().open(id, Arc::clone(&tap));
        let post = self.post.clone();
        let gate = self.gate.clone();
        thread::spawn(move || {
            let send = |arrival: Arrival| post.post(arrival);
            let stream = Stream {
                id,
                gate: &gate,
                tap: &tap,
                send: &send,
            };
            stream.streamed(request);
        });
    }

    fn close(&self, json: &str) -> Result<(), String> {
        let id = serde_json::from_str::<u32>(json).map_err(|_| UNKNOWN.to_owned())?;
        if let Some(tap) = self.arrivals.borrow_mut().close(id) {
            tap.cancel();
        }
        Ok(())
    }

    fn taken(&self, json: &str) -> Result<(), String> {
        let (id, bytes) =
            serde_json::from_str::<(u32, u64)>(json).map_err(|_| UNKNOWN.to_owned())?;
        if let Some(tap) = self.arrivals.borrow_mut().credit(id, bytes)? {
            tap.taken(bytes);
        }
        Ok(())
    }

    pub(crate) fn request(
        &self,
        id: u32,
        kind: &str,
        json: &str,
        bytes: Option<Vec<u8>>,
    ) -> Option<String> {
        let context = Context {
            stopping: self.ending(),
            ..self.context.get()
        };
        let outcome = match kind {
            "clipboard" | "open" => self.effect(context, kind, json),
            "browse" => self.browse(context, json),
            "list" => self.gate.list().map(|()| {
                let value = listing(&(self.listing)());
                self.complete(id, move || Ok(Delivery::value(value)));
            }),
            "fetch" => self.fetch(id, json, bytes, false),
            "stream" => self.fetch(id, json, bytes, true),
            "listen" => self.listen(id, context, json),
            "listen.close" => self.doors.close(json),
            "answer" => self.doors.begin(json),
            "answer.part" => self.doors.part(json, bytes),
            "answer.end" => self.doors.finish(json),
            "close" => self.close(json),
            "taken" => self.taken(json),
            "exec" => self.exec(id, context, json, bytes),
            "spawn" => self.spawn(id, json),
            "write" => self
                .running
                .borrow()
                .write(id, json, bytes)
                .map(|()| self.expect()),
            "end" => self.running.borrow().end(json),
            "kill" => self.running.borrow().kill(json),
            "release" => self.running.borrow_mut().release(json),
            "wait" => self.running.borrow().wait(id, json).map(|()| self.expect()),
            "play" => self.play(id, json, bytes),
            "audio.write" => self
                .playing
                .borrow_mut()
                .write(json, bytes)
                .map(|()| self.answered(id, Ok(Delivery::value(Value::Null)))),
            "audio.close" => self.playing.borrow().close(json),
            "audio.stop" => self.playing.borrow().stop(json),
            "audio.wait" => self.playing.borrow().wait(id, json).map(|()| self.expect()),
            "audio.release" => self.playing.borrow_mut().release(json),
            "storage" => block_on(stored(
                &self.gate,
                self.shelf.as_deref().map(|shelf| shelf as &dyn Shelf),
                json,
            ))
            .map(|delivery| self.complete(id, move || Ok(delivery))),
            kind if kind.starts_with(MARKETPLACES) => self.marketplaces(id, kind, json),
            "sleep" => self.sleeps.borrow_mut().sleep(id, json, self.clock.now()),
            "opening" if context.stopping => Err(refused_while_stopping("invocation.open")),
            "opening" => Ok(()),
            "use" => serde_json::from_str::<String>(json)
                .map_err(|_| UNKNOWN.to_owned())
                .and_then(|provider| self.gate.uses(&provider)),
            "reach" => serde_json::from_str::<String>(json)
                .map_err(|_| UNKNOWN.to_owned())
                .and_then(|provider| self.gate.reaches(&provider)),
            _ => Err(UNKNOWN.to_owned()),
        };
        outcome.err()
    }

    fn effect(&self, context: Context, kind: &str, json: &str) -> Result<(), String> {
        let Ok(text) = serde_json::from_str::<String>(json) else {
            return Err(UNKNOWN.to_owned());
        };
        let effect = if kind == "open" {
            self.gate.open(context)?;
            if !(self.listing)().iter().any(|plugin| plugin.name == text) {
                return Err(unowned(&text));
            }
            Effect::Open(text)
        } else {
            self.gate.clipboard(context, &text)?;
            Effect::Clipboard(text)
        };
        self.effects.borrow_mut().push(effect);
        Ok(())
    }

    fn browse(&self, context: Context, json: &str) -> Result<(), String> {
        let Ok(text) = serde_json::from_str::<String>(json) else {
            return Err(UNKNOWN.to_owned());
        };
        let address = self.gate.browse(context, &text)?;
        self.context.set(Context {
            browsed: true,
            ..context
        });
        self.effects.borrow_mut().push(Effect::Browse(address));
        Ok(())
    }

    fn exec(
        &self,
        id: u32,
        context: Context,
        json: &str,
        bytes: Option<Vec<u8>>,
    ) -> Result<(), String> {
        let request = ExecRequest::parse(json, bytes)?;
        self.gate.exec(context, &request)?;
        self.complete(id, move || exec(request));
        Ok(())
    }

    fn marketplaces(&self, id: u32, kind: &str, json: &str) -> Result<(), String> {
        self.gate.marketplaces()?;
        let library = self
            .library
            .clone()
            .ok_or_else(|| unprovided("marketplaces", ""))?;
        if kind == "marketplaces.list" {
            self.complete(id, move || {
                reason(library.list(), "tx.marketplaces.list failed").map(Delivery::value)
            });
            return Ok(());
        }
        if kind == "marketplaces.update" {
            let name = serde_json::from_str::<String>(json).map_err(|_| MALFORMED.to_owned())?;
            self.update(id, &*library, &name);
            return Ok(());
        }
        if kind == "marketplaces.module" {
            return self.module(id, library, MarketplaceFile::parse(json)?);
        }
        if kind != "marketplaces.read" {
            return Err(UNKNOWN.to_owned());
        }
        let file = MarketplaceFile::parse(json)?;
        self.complete(id, move || {
            let bytes = reason(library.read(&file), "tx.marketplaces.read failed")?;
            Ok(Delivery {
                value: Value::Null,
                bytes: Some(bytes),
            })
        });
        Ok(())
    }

    fn update(&self, id: u32, library: &dyn Library, name: &str) {
        let ticket = Arc::new(Ticket::default());
        let mut tickets = self.tickets.borrow_mut();
        tickets.retain(|ticket| Arc::strong_count(ticket) > 1);
        tickets.push(Arc::clone(&ticket));
        self.expect();
        let post = self.post.clone();
        library.update(
            name,
            ticket,
            Box::new(move |updated| {
                let updated = reason(updated, "tx.marketplaces.update failed");
                post.post(Arrival::new(id, Flow::Once, updated.map(Delivery::value)));
            }),
        );
    }

    fn module(&self, id: u32, library: Stocked, file: MarketplaceFile) -> Result<(), String> {
        let dialect = Dialect::of(&file.path).ok_or(EXTENSIONS)?;
        let post = self.post.clone();
        let compiling = thread::Builder::new()
            .stack_size(MODULE_STACK)
            .spawn(move || {
                post.post(Arrival::new(
                    id,
                    Flow::Once,
                    compiled(&*library, &file, dialect),
                ));
            });
        reason(compiling, "tx.marketplaces.module failed")?;
        self.expect();
        Ok(())
    }

    fn spawn(&self, id: u32, json: &str) -> Result<(), String> {
        let request = SpawnRequest::parse(json)?;
        self.gate.spawn(&request.program)?;
        let quoted = Value::String(format!("{:?}", request.program));
        self.running
            .borrow_mut()
            .spawn(id, request, self.post.clone())?;
        self.complete(id, || Ok(Delivery::value(quoted)));
        Ok(())
    }

    fn listen(&self, id: u32, context: Context, json: &str) -> Result<(), String> {
        let Some(address) = self.gate.listen(json)? else {
            self.answered(id, Ok(Delivery::value(Value::Null)));
            return Ok(());
        };
        if context.stopping {
            return Err(refused_while_stopping("tx.listen"));
        }
        self.doors
            .open(id, address, self.post.clone(), self.stop.as_ref())?;
        self.expect();
        Ok(())
    }

    fn play(&self, id: u32, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        let request = AudioRequest::parse(json)?;
        self.gate.audio()?;
        self.playing
            .borrow_mut()
            .play(id, request, bytes, self.post.clone())?;
        self.expect();
        Ok(())
    }

    fn fetch(
        &self,
        id: u32,
        json: &str,
        bytes: Option<Vec<u8>>,
        streamed: bool,
    ) -> Result<(), String> {
        let request = FetchRequest::parse(json, bytes)?;
        self.gate.fetch(
            &request.url,
            desktop_origin(&request.url).as_deref(),
            &request.origins,
        )?;
        if streamed {
            self.stream(id, request);
            return Ok(());
        }
        let client = self.client.get_or_init(client).clone()?;
        let gate = self.gate.clone();
        self.complete(id, move || fetch(&client, &gate, request));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        pin::pin,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc,
        },
        task::{self, Poll, Wake, Waker},
        thread,
        time::Duration,
    };

    use serde_json::{Value, json};

    use super::{
        Clocked, Host, Library, MarketplaceFile, Tap, Ticket, Updating, desktop_origin, reason,
    };
    use crate::{
        Identity, Stopping,
        audio::{Closer, Lost, Opened, Output, Speaker},
        capability::{
            Context, Delivery, Effect, Gate, Grant, MALFORMED, Origins, Outcome, PluginInfo,
            Target, UNKNOWN, unprovided,
        },
        doors::Doors,
        flow::{Arrival, Flow},
        network::{Network, Reception},
        sleep::Clock,
        stop::Stop,
    };

    #[derive(Default)]
    struct Ticking {
        millis: AtomicU64,
        step: u64,
    }

    impl Clock for Ticking {
        fn now(&self) -> Duration {
            Duration::from_millis(self.millis.fetch_add(self.step, Ordering::SeqCst))
        }
    }

    fn still() -> Clocked {
        Arc::new(Ticking::default())
    }

    struct Unplugged;

    impl Speaker for Unplugged {
        fn open(&self, _: Lost, _: Closer) -> Result<Opened, String> {
            Err(String::from("no device"))
        }
    }

    fn unplugged() -> Output {
        Output::new(Arc::new(Unplugged))
    }

    fn doors() -> Doors {
        let network = Arc::new(Network::new(Reception::default()));
        Doors::new(network, Arc::new(|_| ()), "plugin")
    }

    fn timed(grant: Grant, clock: Clocked) -> Host {
        Host::new(
            Gate::new(grant, Target::Desktop),
            None,
            Arc::new(Vec::new),
            None,
            clock,
            None,
            (unplugged(), doors()),
        )
    }

    #[test]
    fn a_plugin_being_stopped_is_refused_what_answers_a_key_and_its_wait_is_woken() {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&lines);
        let stopping = Arc::new(Stopping::new(
            still(),
            Box::new(move |line: &str| heard.lock().expect("lines").push(line.to_owned())),
        ));
        let host = Host::new(
            Gate::new(
                Grant {
                    clipboard: true,
                    browse: true,
                    plugins: true,
                    ..Grant::default()
                },
                Target::Desktop,
            ),
            None,
            Arc::new(Vec::new),
            None,
            still(),
            Some(Stop {
                stopping: Arc::clone(&stopping),
                identity: Identity::default(),
            }),
            (unplugged(), doors()),
        );
        let _key = host.during(Context {
            key: true,
            ..Context::default()
        });
        assert_eq!(host.request(0, "opening", "null", None), None);
        assert_eq!(host.request(1, "sleep", "100000", None), None);
        stopping.quit(None);
        assert_eq!(host.wait(), None);
        for (kind, member) in [
            ("clipboard", "tx.clipboard.write"),
            ("browse", "tx.browse"),
            ("open", "tx.plugins.open"),
            ("opening", "invocation.open"),
        ] {
            assert_eq!(
                host.request(0, kind, "\"https://example.com/\"", None),
                Some(format!("{member} is refused: tx is stopping the plugin")),
                "{kind}"
            );
        }
        assert_eq!(host.effects(), Vec::new());
        stopping.report("tx: a line");
        assert_eq!(*lines.lock().expect("lines"), ["tx: a line"]);
    }

    fn host(grant: Grant) -> Host {
        timed(grant, still())
    }

    #[derive(Default)]
    struct Asked(Mutex<Vec<(Arc<Ticket>, Updating)>>);

    impl Asked {
        fn taken(&self) -> (Arc<Ticket>, Updating) {
            self.0.lock().expect("the updates").remove(0)
        }
    }

    impl Library for Asked {
        fn list(&self) -> Result<Value, String> {
            Ok(Value::Null)
        }

        fn read(&self, _: &MarketplaceFile) -> Result<Vec<u8>, String> {
            Ok(Vec::new())
        }

        fn update(&self, _: &str, ticket: Arc<Ticket>, done: Updating) {
            self.0.lock().expect("the updates").push((ticket, done));
        }
    }

    #[test]
    fn a_request_about_marketplaces_that_the_host_does_not_know_is_refused() {
        let granted = Grant {
            marketplaces: true,
            ..Grant::default()
        };
        assert_eq!(
            host(granted.clone()).request(1, "marketplaces.list", "null", None),
            Some(unprovided("marketplaces", ""))
        );
        let asked = Arc::new(Asked::default());
        let host = host(granted).reading(Some(Arc::clone(&asked) as super::Stocked));
        for (kind, json, refusal) in [
            ("marketplaces.nosuch", "null", UNKNOWN),
            ("marketplaces.read", "{", MALFORMED),
            ("marketplaces.read", "{}", MALFORMED),
            ("marketplaces.read", "{\"marketplace\": \"a\"}", MALFORMED),
            ("marketplaces.module", "{}", MALFORMED),
            ("marketplaces.update", "{}", MALFORMED),
        ] {
            assert_eq!(host.request(1, kind, json, None).as_deref(), Some(refusal));
        }
        assert!(!host.outstanding());
        let file = "{\"marketplace\": \"a\", \"path\": \"b.ts\"}";
        for (kind, json) in [
            ("marketplaces.list", "null"),
            ("marketplaces.read", file),
            ("marketplaces.module", file),
        ] {
            assert_eq!(host.request(1, kind, json, None), None);
            assert!(
                host.wait()
                    .is_some_and(|completion| completion.outcome.is_ok())
            );
        }
        assert_eq!(host.request(1, "marketplaces.update", "\"a\"", None), None);
        let (_, done) = asked.taken();
        done(Ok(Value::Null));
        assert!(
            host.wait()
                .is_some_and(|completion| completion.outcome.is_ok())
        );
    }

    #[test]
    fn an_update_that_waits_is_abandoned_with_its_plugin_and_one_begun_is_not() {
        let asked = Arc::new(Asked::default());
        let host = host(Grant {
            marketplaces: true,
            ..Grant::default()
        })
        .reading(Some(Arc::clone(&asked) as super::Stocked));
        for id in 1..=3 {
            assert_eq!(host.request(id, "marketplaces.update", "\"a\"", None), None);
        }
        let (first, done) = asked.taken();
        assert!(first.begin());
        done(Ok(json!({ "moved": true })));
        drop(first);
        let answered = host.wait().expect("an answer");
        assert_eq!(answered.id, 1);
        assert_eq!(host.request(4, "marketplaces.update", "\"a\"", None), None);
        assert_eq!(host.tickets.borrow().len(), 3);
        let (begun, _) = asked.taken();
        assert!(begun.begin());
        let (waiting, done) = asked.taken();
        assert!(!waiting.abandoned());
        drop(host);
        assert!(begun.begin());
        assert!(!begun.abandoned());
        assert!(waiting.abandoned());
        assert!(!waiting.begin());
        done(Ok(Value::Null));
    }

    #[test]
    fn a_sleep_needs_no_capability_and_comes_due_by_the_clock() {
        let host = timed(
            Grant::default(),
            Arc::new(Ticking {
                millis: AtomicU64::new(0),
                step: 10,
            }),
        );
        assert!(!host.outstanding());
        assert_eq!(host.until(), None);
        assert_eq!(host.request(1, "sleep", "100", None), None);
        assert_eq!(
            host.request(2, "sleep", "\"0\"", None),
            Some(UNKNOWN.to_owned())
        );
        assert!(host.outstanding());
        assert_eq!(host.wait().map(|completion| completion.id), Some(1));
        assert!(!host.outstanding());
        assert_eq!(host.request(3, "sleep", "100", None), None);
        assert_eq!(host.ready(), None);
        host.forget();
        assert!(!host.outstanding());
        assert_eq!(host.until(), None);
    }

    #[test]
    fn a_completion_that_arrives_while_a_sleep_is_pending_is_delivered_first() {
        let host = host(Grant {
            plugins: true,
            ..Grant::default()
        });
        assert_eq!(host.request(1, "sleep", "60000", None), None);
        assert_eq!(host.until(), Some(Duration::from_secs(60)));
        assert_eq!(host.request(2, "list", "null", None), None);
        assert_eq!(host.wait().map(|completion| completion.id), Some(2));
        assert!(host.outstanding());
    }

    #[test]
    fn a_request_in_a_form_tx_does_not_know_is_refused() {
        let host = host(Grant {
            clipboard: true,
            browse: true,
            plugins: true,
            ..Grant::default()
        });
        let _key = host.during(Context {
            key: true,
            ..Context::default()
        });
        for kind in ["clipboard", "open", "use", "reach", "browse"] {
            assert_eq!(
                host.request(1, kind, "not json", None),
                Some(UNKNOWN.to_owned())
            );
        }
        assert_eq!(
            host.request(1, "store", "{}", None),
            Some(UNKNOWN.to_owned())
        );
        assert_eq!(host.effects(), Vec::new());
        assert!(!host.outstanding());
        assert!(host.ready().is_none());
    }

    #[test]
    fn an_approved_storage_declaration_without_a_shelf_is_refused_as_not_provided() {
        let host = host(Grant {
            storage: Some(String::from("tools/notes")),
            ..Grant::default()
        });
        assert_eq!(
            host.request(1, "storage", r#"{"op": "read", "key": "k"}"#, None),
            Some(unprovided("storage", ""))
        );
        assert!(!host.outstanding());
    }

    fn board() -> Vec<PluginInfo> {
        vec![PluginInfo {
            name: String::from("board"),
            marketplace: String::from("tools"),
            description: None,
            entry: true,
        }]
    }

    #[test]
    fn every_kind_of_request_is_answered_and_a_completion_wakes_the_host() {
        let (wake, woken) = mpsc::channel();
        let host = Host::new(
            Gate::new(
                Grant {
                    clipboard: true,
                    browse: true,
                    plugins: true,
                    fetch: Origins::Listed(vec![
                        String::from("https://api.example.com"),
                        String::from("http://127.0.0.1:1"),
                    ]),
                    exec: vec![String::from("printf")],
                    ..Grant::default()
                },
                Target::Desktop,
            ),
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(board),
            None,
            still(),
            None,
            (unplugged(), doors()),
        );
        let _key = host.during(Context {
            key: true,
            ..Context::default()
        });
        assert_eq!(host.request(1, "clipboard", "\"copied\"", None), None);
        assert_eq!(
            host.request(0, "browse", "\"HTTPS://Example.COM/a b\"", None),
            None
        );
        assert!(
            host.request(0, "browse", "\"https://example.com/\"", None)
                .is_some()
        );
        assert_eq!(host.request(2, "open", "\"board\"", None), None);
        assert!(host.request(3, "open", "\"nosuch\"", None).is_some());
        assert!(host.request(4, "fetch", "not json", None).is_some());
        assert!(host.request(5, "exec", "not json", None).is_some());
        assert!(host.request(0, "close", "not json", None).is_some());
        assert!(host.request(0, "taken", "not json", None).is_some());
        assert_eq!(host.request(0, "close", "9", None), None);
        assert_eq!(host.request(0, "taken", "[9, 3]", None), None);
        let refused = r#"{"url":"http://127.0.0.1:1/"}"#;
        assert_eq!(host.request(7, "stream", refused, None), None);
        assert!(host.request(0, "taken", "[7, 3]", None).is_some());
        assert_eq!(host.request(0, "close", "7", None), None);
        assert_eq!(
            host.effects(),
            [
                Effect::Clipboard(String::from("copied")),
                Effect::Browse(String::from("https://example.com/a%20b")),
                Effect::Open(String::from("board")),
            ]
        );
        assert_eq!(host.request(6, "list", "null", None), None);
        woken.recv().expect("the listing wakes the host");
        assert_eq!(host.wait().map(|completion| completion.id), Some(6));
    }

    fn answered(host: &Host, id: u32) -> Outcome {
        std::iter::from_fn(|| host.wait())
            .find(|completion| completion.id == id)
            .expect("a completion arrives")
            .outcome
    }

    #[test]
    fn what_a_listener_is_not_asked_well_is_refused_and_a_malformed_address_is_null() {
        let host = host(Grant::default());
        for kind in ["listen.close", "answer", "answer.part", "answer.end"] {
            assert_eq!(
                host.request(0, kind, "not json", None),
                Some(MALFORMED.to_owned()),
                "{kind}"
            );
        }
        assert_eq!(host.request(1, "listen", "\"localhost:80\"", None), None);
        let told = host.ready().expect("it is answered");
        assert_eq!(told.outcome, Ok(Delivery::value(Value::Null)));
        assert!(!host.outstanding());
    }

    #[test]
    fn what_the_plugin_takes_makes_room_once() {
        let host = host(Grant::default());
        let tap = Arc::new(Tap::default());
        host.arrivals.borrow_mut().open(1, Arc::clone(&tap));
        tap.arrived(3);
        let part = Delivery {
            bytes: Some(vec![0; 3]),
            ..Delivery::value(Value::Null)
        };
        host.post.post(Arrival::new(1, Flow::Part, Ok(part)));
        assert!(host.ready().is_some());
        assert_eq!(host.request(0, "taken", "[1, 3]", None), None);
        assert_eq!(tap.held.load(Ordering::SeqCst), 0);
        assert!(host.request(0, "taken", "[1, 0]", None).is_some());
    }

    #[test]
    fn a_running_program_is_asked_about_by_the_id_of_its_spawn() {
        let host = host(Grant {
            exec: vec![String::from("true"), String::from("sleep")],
            ..Grant::default()
        });
        for kind in ["spawn", "write", "end", "kill", "wait", "release"] {
            assert!(host.request(1, kind, "not json", None).is_some(), "{kind}");
        }
        for json in [r#"{"process": 9, "text": "a"}"#, r#"{"process": 9}"#] {
            assert_eq!(
                host.request(2, "write", json, None),
                Some(UNKNOWN.to_owned())
            );
        }
        assert_eq!(host.request(2, "wait", "9", None), Some(UNKNOWN.to_owned()));
        assert_eq!(host.request(0, "end", "9", None), None);
        assert_eq!(host.request(0, "kill", "9", None), None);
        assert_eq!(host.request(0, "release", "9", None), None);
        assert_eq!(
            host.request(3, "spawn", r#"{"program": "true"}"#, None),
            None
        );
        assert_eq!(answered(&host, 3), Ok(Delivery::value(json!("\"true\""))));
        assert_eq!(
            host.request(4, "write", r#"{"process": 3, "text": 1}"#, None),
            Some(UNKNOWN.to_owned())
        );
        let unread = Some(String::from(
            "tx.spawn failed: \"true\" no longer reads its standard input",
        ));
        let id = (4..10_000)
            .find(|&id| {
                thread::sleep(Duration::from_millis(1));
                host.request(id, "write", r#"{"process": 3, "text": ""}"#, None) == unread
            })
            .expect("the program exits");
        assert_eq!(host.request(id, "wait", "3", None), None);
        assert_eq!(
            answered(&host, id),
            Ok(Delivery::value(
                json!({ "status": 0, "stdout": "", "stderr": "" })
            ))
        );
        assert_eq!(
            host.request(id + 1, "wait", "3", None),
            Some(UNKNOWN.to_owned())
        );
        let written = r#"{"process": 3, "text": "a"}"#;
        assert_eq!(host.request(id + 2, "write", written, None), unread);
        assert_eq!(host.request(0, "release", "3", None), None);
        assert_eq!(
            host.request(id + 3, "write", written, None),
            Some(UNKNOWN.to_owned())
        );
        assert_eq!(
            host.request(
                20,
                "spawn",
                r#"{"program": "sleep", "args": ["1000"]}"#,
                None
            ),
            None
        );
        assert_eq!(host.request(21, "wait", "20", None), None);
        assert_eq!(
            host.request(22, "wait", "20", None),
            Some(UNKNOWN.to_owned())
        );
        assert_eq!(host.request(0, "end", "20", None), None);
        assert_eq!(host.request(0, "end", "20", None), None);
        assert_eq!(host.request(0, "kill", "20", None), None);
        assert_eq!(
            answered(&host, 21),
            Ok(Delivery::value(
                json!({ "status": null, "stdout": "", "stderr": "" })
            ))
        );
        assert_eq!(host.request(0, "kill", "20", None), None);
    }

    #[test]
    fn a_playback_is_refused_without_the_capability_or_a_device() {
        let wav = r#"{"format": "wav"}"#;
        assert_eq!(
            host(Grant::default()).request(1, "play", wav, None),
            Some(String::from(
                "tx.audio is refused: the plugin has not declared the audio capability, or it was not approved"
            ))
        );
        let host = host(Grant {
            audio: true,
            ..Grant::default()
        });
        assert_eq!(
            host.request(1, "play", "not json", None),
            Some(String::from("the plugin's request is malformed"))
        );
        assert_eq!(host.request(1, "play", wav, None), None);
        assert!(host.outstanding());
        assert_eq!(
            answered(&host, 1),
            Err(String::from(
                "tx.audio could not open an output device: no device"
            ))
        );
        for kind in [
            "audio.write",
            "audio.close",
            "audio.stop",
            "audio.wait",
            "audio.release",
        ] {
            assert_eq!(
                host.request(2, kind, "not json", None),
                Some(UNKNOWN.to_owned()),
                "{kind}"
            );
        }
        for (kind, json, refused) in [
            (
                "audio.write",
                r#"{"playback": 9}"#,
                Some(UNKNOWN.to_owned()),
            ),
            ("audio.wait", "9", Some(UNKNOWN.to_owned())),
            ("audio.close", "9", None),
            ("audio.stop", "9", None),
            ("audio.release", "9", None),
        ] {
            assert_eq!(
                host.request(2, kind, json, Some(Vec::new())),
                refused,
                "{kind}"
            );
        }
        assert!(!host.outstanding());
    }

    #[test]
    fn only_an_http_url_without_credentials_has_an_origin() {
        assert_eq!(
            desktop_origin("HTTPS://Api.Example.com:443/a?b"),
            Some("https://api.example.com".to_owned())
        );
        assert_eq!(
            desktop_origin("http://[::1]:8080/"),
            Some("http://[::1]:8080".to_owned())
        );
        for url in [
            "not a url",
            "ftp://example.com/",
            "https://user@example.com/",
            "https://:secret@example.com/",
            "data:text/plain,hi",
        ] {
            assert_eq!(desktop_origin(url), None, "{url}");
        }
    }

    #[test]
    fn a_completion_without_anyone_to_notify_is_still_delivered() {
        let host = host(Grant {
            plugins: true,
            ..Grant::default()
        });
        assert_eq!(host.request(3, "list", "null", None), None);
        assert!(host.outstanding());
        let completion = host.wait().map(|completion| completion.id);
        assert_eq!(completion, Some(3));
        assert!(!host.outstanding());
    }

    #[test]
    fn a_failure_is_described_with_its_context() {
        let failed: Result<(), &str> = Err("gone");
        assert_eq!(reason(failed, "cannot"), Err("cannot: gone".to_owned()));
        let kept: Result<(), &str> = Ok(());
        assert_eq!(reason(kept, "cannot"), Ok(()));
    }

    #[derive(Default)]
    struct Woken(AtomicU64);

    impl Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_wait_below_a_bound_is_woken_by_each_take_and_ended_by_the_cut() {
        let woken = Arc::new(Woken::default());
        let waker = Waker::from(Arc::clone(&woken));
        let mut context = task::Context::from_waker(&waker);
        let tap = Tap::default();
        tap.arrived(9);
        assert_eq!(
            pin!(tap.below(10)).poll(&mut context),
            Poll::Ready(Some(()))
        );
        tap.arrived(6);
        let mut waiting = pin!(tap.below(10));
        assert_eq!(waiting.as_mut().poll(&mut context), Poll::Pending);
        tap.taken(5);
        assert_eq!(woken.0.load(Ordering::SeqCst), 1);
        assert_eq!(waiting.as_mut().poll(&mut context), Poll::Pending);
        tap.taken(1);
        assert_eq!(woken.0.load(Ordering::SeqCst), 2);
        assert_eq!(waiting.as_mut().poll(&mut context), Poll::Ready(Some(())));
        tap.arrived(1);
        let mut waiting = pin!(tap.below(10));
        assert_eq!(waiting.as_mut().poll(&mut context), Poll::Pending);
        tap.cancel();
        assert_eq!(woken.0.load(Ordering::SeqCst), 3);
        assert_eq!(waiting.as_mut().poll(&mut context), Poll::Ready(None));
    }

    fn once(id: u32) -> Arrival {
        Arrival::new(id, Flow::Once, Ok(Delivery::value(serde_json::json!(id))))
    }

    #[test]
    fn a_gather_takes_only_the_arrivals_counted_as_sent_before_it_began() {
        let host = host(Grant::default());
        host.post.post(once(1));
        host.post.post(once(2));
        for id in 3..=5 {
            host.post
                .sender
                .send(Some(once(id)))
                .expect("the host receives");
        }
        host.gather();
        let gathered: Vec<u32> = std::iter::from_fn(|| host.gathered())
            .map(|completion| completion.id)
            .collect();
        assert_eq!(gathered, [1, 2]);
        let later: Vec<u32> = std::iter::from_fn(|| host.ready())
            .map(|completion| completion.id)
            .collect();
        assert_eq!(later, [3, 4, 5]);
    }

    #[test]
    fn a_gather_ends_while_a_sender_keeps_sending_and_leaves_the_rest_for_later() {
        let host = host(Grant::default());
        for id in 1..=3 {
            host.post.post(once(id));
        }
        let post = host.post.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let (signal, reached) = mpsc::channel();
        let sender = std::thread::spawn(move || {
            let mut id = 4;
            loop {
                post.post(once(id));
                if id == 1000 {
                    signal.send(()).expect("the test listens");
                }
                if stopping.load(Ordering::SeqCst) {
                    return id;
                }
                id += 1;
            }
        });
        reached.recv().expect("the sender has sent 1000");
        host.gather();
        let gathered: Vec<u32> = std::iter::from_fn(|| host.gathered())
            .map(|completion| completion.id)
            .collect();
        stop.store(true, Ordering::SeqCst);
        let last = sender.join().expect("the sender stops") + 1;
        host.post.post(once(last));
        assert!(gathered.len() >= 1000, "{}", gathered.len());
        assert!(
            gathered
                .iter()
                .copied()
                .eq(1..=u32::try_from(gathered.len()).expect("a count"))
        );
        let mut next = gathered.len();
        while let Some(completion) = host.ready() {
            next += 1;
            assert_eq!(completion.id, u32::try_from(next).expect("a count"));
        }
        assert_eq!(next, usize::try_from(last).expect("a count"));
    }
}
