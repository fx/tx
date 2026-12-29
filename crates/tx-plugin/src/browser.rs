use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, VecDeque},
    future::{Future, poll_fn},
    path::{Component, Path},
    pin::pin,
    rc::{Rc, Weak},
    sync::Arc,
    task::{Poll, Waker},
    time::Duration,
};

use js_sys::{Array, Function, JsString, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, Blob, BlobPropertyBag, ErrorEvent, Headers, MessageEvent, Performance,
    ReadableStreamDefaultReader, ReferrerPolicy, RequestCache, RequestCredentials, RequestInit,
    RequestMode, RequestRedirect, Response, ResponseType, Url, Window, Worker,
};

use crate::{
    Answer, Asked, Body, Chunks, Engine, Failure, Fetch, HostRequest, Identity, Isolate, Limits,
    Member, Offer, Offered, Plugin, Posted, Reply, Request, Script, Settlement, Stopping, Value,
    address::{PICTURE_BOUND, Received, requested},
    bounded,
    capability::{
        Completion, Context, Delivery, Effect, ExecRequest, FetchRequest, Fetched, Gate,
        MARKETPLACES, Origins, PluginInfo, SpawnRequest, Target, UNKNOWN, joined, listing, origin,
    },
    chunk::{HELD_BOUND, HELD_CHUNKS, Piece, Splitter},
    flow::{Arrival, Arrivals, Flow, Tapped, ended, opened},
    output::{Output, Respond},
    sleep::{Clock, Sleeps},
    stop::{Stop, stopped},
    storage::{self, Shelf},
    worker::misunderstood,
};

pub type Notify = Rc<dyn Fn()>;
pub type Listing = Rc<dyn Fn() -> Vec<PluginInfo>>;
pub type Shelved = Rc<dyn Shelf>;

const NOT_FOUND: u16 = 404;

struct Measured(Option<Performance>);

impl Clock for Measured {
    fn now(&self) -> Duration {
        let milliseconds = self.0.as_ref().map_or(0.0, Performance::now);
        Duration::from_secs_f64(milliseconds.max(0.0) / 1000.0)
    }
}

pub struct PageClock;

impl Clock for PageClock {
    fn now(&self) -> Duration {
        Measured(web_sys::window().and_then(|window| window.performance())).now()
    }
}

struct Notice {
    worker: Worker,
    identity: Option<Identity>,
    message: String,
    stopping: Cell<bool>,
    notified: Cell<bool>,
}

#[derive(Clone)]
pub struct Web {
    version: String,
    limits: Limits,
    notify: Option<Notify>,
    listing: Listing,
    shelf: Option<Shelved>,
    clock: Rc<dyn Clock>,
    stopping: Option<Arc<Stopping>>,
    writes: Rc<Cell<usize>>,
    notices: Rc<RefCell<Vec<Weak<Notice>>>>,
}

impl Web {
    #[must_use]
    pub fn new(version: &str, limits: Limits) -> Self {
        let performance = web_sys::window().and_then(|window| window.performance());
        Self {
            version: version.to_owned(),
            limits,
            notify: None,
            listing: Rc::new(Vec::new),
            shelf: None,
            clock: Rc::new(Measured(performance)),
            stopping: None,
            writes: Rc::default(),
            notices: Rc::default(),
        }
    }

    #[must_use]
    pub fn stopping(self, stopping: Arc<Stopping>) -> Self {
        Self {
            stopping: Some(stopping),
            ..self
        }
    }

    pub fn discarded(&self) {
        if let Some(stopping) = &self.stopping {
            stopping.discard();
        }
        let cut = self
            .stopping
            .as_ref()
            .map_or_else(BTreeSet::new, |stopping| stopping.cut_short());
        let notices: Vec<Rc<Notice>> = self
            .notices
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for notice in notices {
            let kept = notice
                .identity
                .as_ref()
                .is_none_or(|identity| !cut.contains(identity));
            if notice.stopping.get() && kept && !notice.notified.replace(true) {
                drop(
                    notice
                        .worker
                        .post_message(&JsValue::from_str(&notice.message)),
                );
            }
        }
    }

    #[must_use]
    pub fn serving(self, notify: Option<Notify>, listing: Listing) -> Self {
        Self {
            notify,
            listing,
            ..self
        }
    }

    #[must_use]
    pub fn storing(self, store: Shelved) -> Self {
        Self {
            shelf: Some(store),
            ..self
        }
    }
}

fn redirected(url: &str) -> String {
    format!(
        "tx.fetch failed: the response to {url} is a redirect, and tx.fetch on the web follows no redirect"
    )
}

fn in_transit(url: &str, reason: &str) -> String {
    format!("tx.fetch failed: the request to {url} failed: {reason}")
}

fn web_origin(url: &str) -> Option<String> {
    let parsed = Url::new(url).ok()?;
    if !parsed.username().is_empty() || !parsed.password().is_empty() {
        return None;
    }
    let port = parsed.port();
    let port = if port.is_empty() {
        None
    } else {
        Some(port.parse().ok()?)
    };
    origin(&parsed.protocol(), &parsed.hostname(), port)
}

fn prepared(request: &FetchRequest) -> Result<RequestInit, JsValue> {
    let init = RequestInit::new();
    init.set_method(&request.method);
    init.set_credentials(RequestCredentials::Omit);
    init.set_redirect(RequestRedirect::Manual);
    init.set_cache(RequestCache::NoStore);
    init.set_mode(RequestMode::Cors);
    init.set_referrer("");
    init.set_referrer_policy(ReferrerPolicy::NoReferrer);
    let headers = Headers::new()?;
    for (name, value) in &request.headers {
        headers.append(name, value)?;
    }
    init.set_headers(&headers);
    if let Some(body) = &request.body {
        init.set_body(&Uint8Array::from(body.as_slice()));
    }
    Ok(init)
}

async fn answered(request: &FetchRequest, init: &RequestInit) -> Result<Response, String> {
    let url = &request.url;
    let response = JsFuture::from(window()?.fetch_with_str_and_init(url, init))
        .await
        .map_err(|error| in_transit(url, &described(&error)))?;
    let response: Response = response.unchecked_into();
    if response.type_() == ResponseType::Opaqueredirect || response.redirected() {
        return Err(redirected(url));
    }
    Ok(response)
}

fn fields(response: &Response) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    if let Ok(Some(entries)) = js_sys::try_iter(&response.headers()) {
        for entry in entries.flatten() {
            let pair = Array::from(&entry);
            fields.push((
                pair.get(0).as_string().unwrap_or_default(),
                pair.get(1).as_string().unwrap_or_default(),
            ));
        }
    }
    joined(fields)
}

async fn fetched(request: FetchRequest, bound: u64) -> Result<Delivery, String> {
    let url = request.url.clone();
    let init = prepared(&request).map_err(|error| in_transit(&url, &described(&error)))?;
    let response = answered(&request, &init).await?;
    let status = response.status();
    let headers = fields(&response);
    let declared = response
        .headers()
        .get("content-length")
        .ok()
        .flatten()
        .and_then(|length| length.trim().parse().ok());
    let bytes = match response.body() {
        None => Vec::new(),
        Some(stream) => {
            let reader: ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
            match bounded(Reader { reader, declared }, bound)
                .await
                .map_err(|reason| in_transit(&url, &reason))?
            {
                Body::Within(bytes) => bytes,
                Body::Over => return Err(crate::capability::too_large(&url, bound)),
            }
        }
    };
    Ok(Fetched {
        status,
        headers,
        bytes,
    }
    .delivery())
}

struct Tap {
    controller: AbortController,
    held: Cell<u64>,
    queued: Cell<usize>,
    failed: Cell<bool>,
    waker: Cell<Option<Waker>>,
}

impl Tapped for Rc<Tap> {
    fn failed(&self) -> bool {
        self.failed.get()
    }
}

impl Tap {
    fn cancel(&self) {
        self.controller.abort();
        self.waker.take().into_iter().for_each(Waker::wake);
    }

    fn queued(&self) {
        self.queued.set(self.queued.get().saturating_add(1));
    }

    fn taken(&self, bytes: u64) {
        self.queued.set(self.queued.get().saturating_sub(1));
        self.held.set(self.held.get().saturating_sub(bytes));
        self.waker.take().into_iter().for_each(Waker::wake);
    }

    fn arrived(&self, bytes: u32) {
        self.held
            .set(self.held.get().saturating_add(u64::from(bytes)));
    }

    async fn below(&self, bound: u64) -> Option<()> {
        poll_fn(|context| {
            if self.controller.signal().aborted() {
                return Poll::Ready(None);
            }
            if self.held.get() < bound && self.queued.get() < HELD_CHUNKS {
                return Poll::Ready(Some(()));
            }
            self.waker.set(Some(context.waker().clone()));
            Poll::Pending
        })
        .await
    }
}

struct Stream {
    id: u32,
    tap: Rc<Tap>,
    completions: Completions,
    notify: Option<Notify>,
}

impl Stream {
    fn part(&self, flow: Flow, outcome: Result<Delivery, String>) {
        arrived(
            &self.completions,
            Arrival::new(self.id, flow, outcome),
            self.notify.as_ref(),
        );
    }

    fn piece(&self, piece: Piece) {
        self.tap.queued();
        self.part(Flow::Part, Ok(piece.delivery()));
    }

    async fn opened(&self, request: &FetchRequest) -> Result<Response, String> {
        let init =
            prepared(request).map_err(|error| in_transit(&request.url, &described(&error)))?;
        init.set_signal(Some(&self.tap.controller.signal()));
        answered(request, &init).await
    }

    async fn read(&self, reader: &ReadableStreamDefaultReader, url: &str) -> Result<(), String> {
        let mut splitter = Splitter::default();
        while self.tap.below(HELD_BOUND).await.is_some() {
            let read = JsFuture::from(reader.read())
                .await
                .map_err(|error| in_transit(url, &described(&error)))?;
            let field =
                |name: &str| Reflect::get(&read, &JsValue::from_str(name)).unwrap_or_default();
            if field("done").as_bool().unwrap_or(true) {
                if let Some(piece) = splitter.finish() {
                    self.piece(piece);
                }
                self.part(Flow::Ended, Ok(ended()));
                return Ok(());
            }
            let chunk = Uint8Array::new(&field("value"));
            self.tap.arrived(chunk.length());
            for piece in splitter.push(&chunk.to_vec()) {
                self.piece(piece);
            }
        }
        Ok(())
    }

    async fn streamed(self, request: FetchRequest) {
        let response = match self.opened(&request).await {
            Ok(response) => response,
            Err(message) => return self.part(Flow::Shut, Err(message)),
        };
        self.part(
            Flow::Opened,
            Ok(opened(response.status(), fields(&response))),
        );
        let Some(body) = response.body() else {
            return self.part(Flow::Ended, Ok(ended()));
        };
        let reader: ReadableStreamDefaultReader = body.get_reader().unchecked_into();
        if let Err(message) = self.read(&reader, &request.url).await {
            self.tap.failed.set(true);
            self.part(Flow::Ended, Err(message));
        }
    }
}

pub struct Pictures;

pub struct Transfer(Option<AbortController>);

impl Drop for Transfer {
    fn drop(&mut self) {
        if let Some(controller) = self.0.take() {
            controller.abort();
        }
    }
}

async fn pictured(url: String, init: RequestInit) -> Received {
    let request = FetchRequest {
        url,
        method: String::from("GET"),
        headers: Vec::new(),
        body: None,
        origins: Origins::Any,
    };
    let response = answered(&request, &init).await?;
    let url = &request.url;
    if !response.ok() {
        return Err(format!("{url} answered HTTP {}", response.status()));
    }
    let declared = response
        .headers()
        .get("content-length")
        .ok()
        .flatten()
        .and_then(|length| length.trim().parse().ok());
    let Some(stream) = response.body() else {
        return Ok(Vec::new());
    };
    let reader: ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
    match bounded(Reader { reader, declared }, PICTURE_BOUND)
        .await
        .map_err(|reason| in_transit(url, &reason))?
    {
        Body::Within(bytes) => Ok(bytes),
        Body::Over => Err(format!(
            "the picture at {url} is larger than {PICTURE_BOUND} bytes"
        )),
    }
}

impl Pictures {
    pub fn new() -> Result<Self, String> {
        Ok(Self)
    }

    pub fn transfer(
        &self,
        url: &str,
        images: &Origins,
        done: impl FnOnce(Received) + 'static,
    ) -> Transfer {
        let address = match requested(url, images) {
            Ok(address) => address,
            Err(refused) => {
                done(Err(refused));
                return Transfer(None);
            }
        };
        let request = FetchRequest {
            url: address,
            method: String::from("GET"),
            headers: Vec::new(),
            body: None,
            origins: Origins::Any,
        };
        let prepared = prepared(&request)
            .and_then(|init| AbortController::new().map(|controller| (init, controller)));
        match prepared {
            Ok((init, controller)) => {
                init.set_signal(Some(&controller.signal()));
                spawn_local(async move { done(pictured(request.url, init).await) });
                Transfer(Some(controller))
            }
            Err(error) => {
                done(Err(in_transit(url, &described(&error))));
                Transfer(None)
            }
        }
    }
}

fn described(value: &JsValue) -> String {
    value
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| value.as_string())
        .unwrap_or_else(|| String::from("an unknown error"))
}

fn window() -> Result<Window, String> {
    web_sys::window().ok_or_else(|| String::from("the page has no window"))
}

fn encoded(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .map(|part| String::from(js_sys::encode_uri_component(&part)))
        .collect::<Vec<_>>()
        .join("/")
}

pub struct Deployment {
    directory: String,
}

impl Deployment {
    #[must_use]
    pub fn at(directory: &Path) -> Self {
        Self {
            directory: encoded(directory),
        }
    }

    async fn response(&self, name: &str) -> Result<Response, String> {
        let url = if self.directory.is_empty() {
            encoded(Path::new(name))
        } else {
            format!("{}/{}", self.directory, encoded(Path::new(name)))
        };
        let init = RequestInit::new();
        init.set_cache(RequestCache::NoStore);
        init.set_redirect(RequestRedirect::Manual);
        let response = JsFuture::from(window()?.fetch_with_str_and_init(&url, &init))
            .await
            .map_err(|error| {
                format!(
                    "the deployment could not be reached ({})",
                    described(&error)
                )
            })?;
        let response: Response = response.unchecked_into();
        if response.type_() == ResponseType::Opaqueredirect || response.redirected() {
            return Err(format!(
                "the deployment redirected the request for {name}, which is refused"
            ));
        }
        if !response.ok() {
            let status = response.status();
            if status == NOT_FOUND {
                return Err(format!("no such file in the deployment (HTTP {status})"));
            }
            return Err(format!("the deployment answered HTTP {status}"));
        }
        Ok(response)
    }

    pub async fn read(&self, name: &str, limit: u64) -> Result<Body, String> {
        let response = self.response(name).await?;
        let headers = response.headers();
        let header = |name: &str| headers.get(name).ok().flatten();
        let encoded = header("content-encoding")
            .is_some_and(|coding| !coding.trim().eq_ignore_ascii_case("identity"));
        let declared = header("content-length")
            .filter(|_| !encoded)
            .and_then(|length| length.trim().parse().ok());
        let Some(stream) = response.body() else {
            return Ok(Body::Within(Vec::new()));
        };
        let reader: ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
        bounded(Reader { reader, declared }, limit).await
    }
}

struct Reader {
    reader: ReadableStreamDefaultReader,
    declared: Option<u64>,
}

impl Chunks for Reader {
    fn declared(&self) -> Option<u64> {
        self.declared
    }

    async fn next(&mut self, most: usize) -> Result<Option<Vec<u8>>, String> {
        let read = JsFuture::from(self.reader.read())
            .await
            .map_err(|error| described(&error))?;
        let field = |name: &str| Reflect::get(&read, &JsValue::from_str(name)).unwrap_or_default();
        if field("done").as_bool().unwrap_or(true) {
            return Ok(None);
        }
        let chunk = Uint8Array::new(&field("value"));
        let end = u32::try_from(most).unwrap_or(u32::MAX).min(chunk.length());
        Ok(Some(chunk.subarray(0, end).to_vec()))
    }

    fn cancel(&mut self) {
        drop(self.reader.cancel());
    }
}

impl Fetch for Deployment {
    fn fetch(&self, name: &str, limit: u64) -> impl Future<Output = Result<Body, String>> {
        self.read(name, limit)
    }
}

#[derive(Default)]
struct Mailbox {
    messages: VecDeque<Result<Posted, String>>,
    waker: Option<Waker>,
}

type Shared = Rc<RefCell<Mailbox>>;

fn member(data: &JsValue, name: &JsValue) -> Member<Uint8Array> {
    let value = Reflect::get(data, name).unwrap_or(JsValue::UNDEFINED);
    if let Some(text) = value.as_string() {
        return Member::Text(text);
    }
    value
        .dyn_into::<Uint8Array>()
        .map_or(Member::Other, Member::Bytes)
}

fn posted(data: &JsValue) -> Posted {
    if let Some(text) = data.as_string() {
        return Posted::Text(text);
    }
    if !data.is_object() {
        return Posted::Unreadable;
    }
    let Ok(keys) = Reflect::own_keys(data) else {
        return Posted::Unreadable;
    };
    let members = keys.into_iter().map(|name| {
        let member = member(data, &name);
        (name.as_string().unwrap_or_default(), member)
    });
    Posted::shaped(members).map_or(Posted::Unreadable, |(header, bytes)| Posted::Request {
        header,
        bytes: bytes.map(|bytes| bytes.to_vec()),
    })
}

fn deliver(mailbox: &Shared, message: Result<Posted, String>) {
    let mut mailbox = mailbox.borrow_mut();
    mailbox.messages.push_back(message);
    if let Some(waker) = mailbox.waker.take() {
        waker.wake();
    }
}

#[derive(Default)]
struct Queue {
    completions: VecDeque<Arrival>,
    waker: Option<Waker>,
}

type Completions = Rc<RefCell<Queue>>;

fn completed(completions: &Completions, completion: Completion, notify: Option<&Notify>) {
    arrived(
        completions,
        Arrival {
            completion,
            flow: Flow::Once,
        },
        notify,
    );
}

fn arrived(completions: &Completions, arrival: Arrival, notify: Option<&Notify>) {
    let mut queue = completions.borrow_mut();
    queue.completions.push_back(arrival);
    if let Some(waker) = queue.waker.take() {
        waker.wake();
    }
    drop(queue);
    if let Some(notify) = notify {
        notify();
    }
}

struct Page {
    gate: Gate,
    stop: Option<Stop>,
    writes: Rc<Cell<usize>>,
    context: Cell<Context>,
    completions: Completions,
    arrivals: RefCell<Arrivals<Rc<Tap>>>,
    effects: RefCell<Vec<Effect>>,
    notify: Option<Notify>,
    listing: Listing,
    shelf: Option<Shelved>,
    sleeps: RefCell<Sleeps>,
    clock: Rc<dyn Clock>,
    output: Output,
}

fn milliseconds(until: Duration) -> i32 {
    i32::try_from(until.as_micros().div_ceil(1000)).unwrap_or(i32::MAX)
}

impl Page {
    fn names(&self) -> Vec<String> {
        (self.listing)()
            .into_iter()
            .map(|plugin| plugin.name)
            .collect()
    }

    fn moment(&self) -> Context {
        Context {
            stopping: self.stop.as_ref().is_some_and(Stop::ends),
            ..self.context.get()
        }
    }

    fn verdicts(&self) -> Value {
        self.gate.verdicts(self.moment(), &self.names())
    }

    fn complete(&self, id: u32, outcome: Result<Delivery, String>) {
        completed(
            &self.completions,
            Completion { id, outcome },
            self.notify.as_ref(),
        );
    }

    fn until(&self) -> Option<Duration> {
        self.sleeps.borrow().until(self.clock.now())
    }

    fn taken(&self) -> Option<Completion> {
        self.next_of(&mut || self.completions.borrow_mut().completions.pop_front())
    }

    fn gather(&self) {
        let queued = std::mem::take(&mut self.completions.borrow_mut().completions);
        self.arrivals.borrow_mut().gather(queued);
    }

    fn gathered(&self) -> Option<Completion> {
        self.next_of(&mut || None)
    }

    fn next_of(&self, fresh: &mut dyn FnMut() -> Option<Arrival>) -> Option<Completion> {
        let next = self.arrivals.borrow_mut().next(fresh);
        next.map(|arrival| arrival.completion)
            .or_else(|| self.sleeps.borrow_mut().due(self.clock.now()))
    }

    fn forget(&self) {
        self.sleeps.borrow_mut().clear();
        self.output.forget();
        for tap in self.arrivals.borrow_mut().clear() {
            tap.cancel();
        }
    }

    fn requested(&self, json: &str, bytes: Option<Vec<u8>>) -> Result<FetchRequest, String> {
        let request = FetchRequest::parse(json, bytes)?;
        self.gate.fetch(
            &request.url,
            web_origin(&request.url).as_deref(),
            &request.origins,
        )?;
        Ok(request)
    }

    fn fetch(&self, asked: Asked) {
        match self.requested(&asked.json, asked.bytes) {
            Ok(request) => {
                let completions = Rc::clone(&self.completions);
                let notify = self.notify.clone();
                let id = asked.id;
                let bound = self.gate.response();
                spawn_local(async move {
                    let outcome = fetched(request, bound).await;
                    completed(&completions, Completion { id, outcome }, notify.as_ref());
                });
            }
            Err(refusal) => self.complete(asked.id, Err(refusal)),
        }
    }

    fn stream(&self, asked: Asked) {
        let request = self
            .requested(&asked.json, asked.bytes)
            .and_then(|request| {
                AbortController::new()
                    .map(|controller| (request, controller))
                    .map_err(|error| described(&error))
            });
        let (request, controller) = match request {
            Ok(opened) => opened,
            Err(refusal) => return self.complete(asked.id, Err(refusal)),
        };
        let tap = Rc::new(Tap {
            controller,
            held: Cell::new(0),
            queued: Cell::new(0),
            failed: Cell::new(false),
            waker: Cell::default(),
        });
        self.arrivals.borrow_mut().open(asked.id, Rc::clone(&tap));
        let stream = Stream {
            id: asked.id,
            tap,
            completions: Rc::clone(&self.completions),
            notify: self.notify.clone(),
        };
        spawn_local(stream.streamed(request));
    }

    fn close(&self, json: &str) {
        let Ok(id) = serde_json::from_str::<u32>(json) else {
            return;
        };
        if let Some(tap) = self.arrivals.borrow_mut().close(id) {
            tap.cancel();
        }
    }

    fn taken_by(&self, json: &str) {
        let Ok((id, bytes)) = serde_json::from_str::<(u32, u64)>(json) else {
            return;
        };
        if let Ok(Some(tap)) = self.arrivals.borrow_mut().credit(id, bytes) {
            tap.taken(bytes);
        }
    }

    async fn next(&self) -> Option<Completion> {
        loop {
            if let Some(completion) = self.taken() {
                return Some(completion);
            }
            if self.stop.as_ref().is_some_and(Stop::cut) {
                return None;
            }
            let asked = self.stop.as_ref().and_then(|stop| stop.stopping.current());
            let bound = self
                .stop
                .as_ref()
                .and_then(|stop| stop.stopping.remaining(Some(&stop.identity)));
            self.arrival(self.until().into_iter().chain(bound).min(), asked.as_ref())
                .await;
        }
    }

    async fn arrival(&self, until: Option<Duration>, asked: Option<&Request>) {
        let window = window().ok();
        let armed = until
            .zip(window.as_ref())
            .map(|(until, window)| sleep(window, milliseconds(until)));
        let handle = armed.as_ref().and_then(|(_, handle)| *handle);
        let mut timer = armed.map(|(promise, _)| Box::pin(JsFuture::from(promise)));
        poll_fn(|context| {
            if let Some(stop) = &self.stop {
                if stop.cut() || stop.stopping.current().as_ref() != asked {
                    return Poll::Ready(());
                }
                stop.stopping.wake_on(context.waker());
            }
            let mut queue = self.completions.borrow_mut();
            if !queue.completions.is_empty() {
                return Poll::Ready(());
            }
            queue.waker = Some(context.waker().clone());
            match &mut timer {
                Some(timer) => timer.as_mut().poll(context).map(drop),
                None => Poll::Pending,
            }
        })
        .await;
        if let (Some(window), Some(handle)) = (window, handle) {
            window.clear_timeout_with_handle(handle);
        }
    }

    fn handle(&self, asked: Asked) {
        let context = self.moment();
        match asked.kind.as_str() {
            "clipboard" | "open" => {
                let Ok(text) = serde_json::from_str::<String>(&asked.json) else {
                    return;
                };
                if asked.kind == "clipboard" {
                    if self.gate.clipboard(context, &text).is_ok() {
                        self.effects.borrow_mut().push(Effect::Clipboard(text));
                    }
                } else if self.gate.open(context).is_ok() && self.names().contains(&text) {
                    self.effects.borrow_mut().push(Effect::Open(text));
                }
            }
            "browse" => {
                let Ok(text) = serde_json::from_str::<String>(&asked.json) else {
                    return;
                };
                if let Ok(address) = self.gate.browse(context, &text) {
                    self.context.set(Context {
                        browsed: true,
                        ..context
                    });
                    self.effects.borrow_mut().push(Effect::Browse(address));
                }
            }
            "list" => {
                let outcome = self
                    .gate
                    .list()
                    .map(|()| Delivery::value(listing(&(self.listing)())));
                self.complete(asked.id, outcome);
            }
            "fetch" => self.fetch(asked),
            "stream" => self.stream(asked),
            "close" => self.close(&asked.json),
            "taken" => self.taken_by(&asked.json),
            "exec" => {
                let outcome = ExecRequest::parse(&asked.json, asked.bytes)
                    .and_then(|request| self.gate.exec(context, &request))
                    .map(|()| Delivery::value(Value::Null));
                self.complete(asked.id, outcome);
            }
            "spawn" => {
                let outcome = SpawnRequest::parse(&asked.json)
                    .and_then(|request| self.gate.spawn(&request.program))
                    .map(|()| Delivery::value(Value::Null));
                self.complete(asked.id, outcome);
            }
            "listen" => {
                let outcome = self
                    .gate
                    .listen(&asked.json)
                    .map(|_| Delivery::value(Value::Null));
                self.complete(asked.id, outcome);
            }
            kind if kind.starts_with(MARKETPLACES) => {
                let outcome = self
                    .gate
                    .marketplaces()
                    .map(|()| Delivery::value(Value::Null));
                self.complete(asked.id, outcome);
            }
            "play" => self
                .output
                .play(asked.id, &self.gate, &asked.json, asked.bytes),
            "audio.write" => self.output.write(asked.id, &asked.json, asked.bytes),
            "audio.close" => self.output.close(&asked.json),
            "audio.stop" => self.output.stop(&asked.json),
            "audio.wait" => self.output.wait(asked.id, &asked.json),
            "audio.release" => self.output.release(&asked.json),
            "storage" => {
                let gate = self.gate.clone();
                let store = self.shelf.clone();
                let completions = Rc::clone(&self.completions);
                let notify = self.notify.clone();
                let writes = Rc::clone(&self.writes);
                let id = asked.id;
                let (alters, request) = storage::pending(&asked.json);
                let counted = usize::from(alters);
                writes.set(writes.get() + counted);
                spawn_local(async move {
                    let outcome = storage::process(&gate, store.as_deref(), || request).await;
                    writes.set(writes.get().saturating_sub(counted));
                    completed(&completions, Completion { id, outcome }, notify.as_ref());
                });
            }
            "sleep" => {
                let now = self.clock.now();
                let slept = self.sleeps.borrow_mut().sleep(asked.id, &asked.json, now);
                if let Err(refusal) = slept {
                    self.complete(asked.id, Err(refusal));
                }
            }
            _ => self.complete(asked.id, Err(UNKNOWN.to_owned())),
        }
    }
}

pub struct WebIsolate {
    page: Page,
    script: Script,
    worker: Worker,
    notice: Rc<Notice>,
    url: String,
    mailbox: Shared,
    limits: Limits,
    offered: Offered,
    failed: Option<Failure>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _error: Closure<dyn FnMut(ErrorEvent)>,
}

impl Drop for WebIsolate {
    fn drop(&mut self) {
        self.page.forget();
        self.worker.terminate();
        let _ = Url::revoke_object_url(&self.url);
    }
}

fn spawn(script: Script, limits: Limits, page: Page) -> Result<WebIsolate, Failure> {
    let crashed = |error: JsValue| Script::crashed(&described(&error));
    let options = BlobPropertyBag::new();
    options.set_type("text/javascript");
    let parts = Array::of1(&JsString::from(script.text()));
    let blob = Blob::new_with_str_sequence_and_options(&parts, &options).map_err(crashed)?;
    let url = Url::create_object_url_with_blob(&blob).map_err(crashed)?;
    let worker = Worker::new(&url).map_err(|error| {
        let _ = Url::revoke_object_url(&url);
        crashed(error)
    })?;
    let mailbox = Shared::default();
    let inbox = Rc::clone(&mailbox);
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        deliver(&inbox, Ok(posted(&event.data())));
    });
    worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
    let inbox = Rc::clone(&mailbox);
    let error = Closure::<dyn FnMut(ErrorEvent)>::new(move |event: ErrorEvent| {
        event.prevent_default();
        deliver(&inbox, Err(event.message()));
    });
    worker.set_onerror(Some(error.as_ref().unchecked_ref()));
    let quiet = Context {
        stopping: true,
        ..Context::default()
    };
    let notice = Rc::new(Notice {
        worker: worker.clone(),
        identity: page.stop.as_ref().map(|stop| stop.identity.clone()),
        message: Script::request(
            Offer::Stop,
            "",
            &[],
            &page.gate.verdicts(quiet, &page.names()),
        ),
        stopping: Cell::new(false),
        notified: Cell::new(false),
    });
    Ok(WebIsolate {
        page,
        script,
        worker,
        notice,
        url,
        mailbox,
        limits,
        offered: Offered::default(),
        failed: None,
        _message: message,
        _error: error,
    })
}

fn sleep(window: &Window, milliseconds: i32) -> (Promise, Option<i32>) {
    let mut handle = None;
    let promise = Promise::new(&mut |resolve: Function, _| {
        handle = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, milliseconds)
            .ok();
    });
    (promise, handle)
}

fn settlement(completion: Completion) -> Result<JsValue, Failure> {
    let (settle, bytes) = Script::settlement(completion);
    let message = Object::new();
    let crashed = |error: JsValue| Script::crashed(&described(&error));
    Reflect::set(&message, &"settle".into(), &settle.into()).map_err(crashed)?;
    if let Some(bytes) = bytes {
        Reflect::set(
            &message,
            &"bytes".into(),
            &Uint8Array::from(bytes.as_slice()),
        )
        .map_err(crashed)?;
    }
    Ok(message.into())
}

impl WebIsolate {
    async fn receive(&mut self, deadline: f64, late: Failure) -> Answer {
        let Ok(window) = window() else {
            return Answer::Failed(Script::crashed("the page has no window"));
        };
        let stop = self.page.stop.clone();
        let mailbox = &self.mailbox;
        let (outcome, cutting) = loop {
            let asked = stop.as_ref().and_then(|stop| stop.stopping.current());
            let stopping = stop
                .as_ref()
                .and_then(|stop| stop.stopping.remaining(Some(&stop.identity)))
                .map_or(f64::INFINITY, |remaining| remaining.as_secs_f64() * 1000.0);
            let left = (deadline - js_sys::Date::now()).max(0.0);
            let cutting = stopping <= left;
            let remaining = left.min(stopping).ceil();
            let milliseconds = format!("{remaining:.0}").parse::<i32>().unwrap_or(i32::MAX);
            let (promise, handle) = sleep(&window, milliseconds);
            let mut timer = pin!(JsFuture::from(promise));
            let waited = poll_fn(|context| {
                if let Some(stop) = &stop {
                    if stop.cut() {
                        return Poll::Ready(Some(None));
                    }
                    if stop.stopping.current() != asked {
                        return Poll::Ready(None);
                    }
                    stop.stopping.wake_on(context.waker());
                }
                let mut mailbox = mailbox.borrow_mut();
                if let Some(message) = mailbox.messages.pop_front() {
                    return Poll::Ready(Some(Some(message)));
                }
                mailbox.waker = Some(context.waker().clone());
                timer.as_mut().poll(context).map(|_| Some(None))
            })
            .await;
            if let Some(handle) = handle {
                window.clear_timeout_with_handle(handle);
            }
            if let Some(outcome) = waited {
                break (outcome, cutting);
            }
        };
        match outcome {
            Some(Ok(posted)) => self.script.received(posted, &self.url),
            Some(Err(message)) => Answer::Failed(Script::crashed(&message)),
            None => {
                self.worker.terminate();
                self.mailbox.borrow_mut().messages.clear();
                if cutting || stop.as_ref().is_some_and(Stop::cut) {
                    Answer::Failed(stopped())
                } else {
                    Answer::Failed(late)
                }
            }
        }
    }

    fn cut(&mut self) -> Result<(), Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        if self.page.stop.as_ref().is_some_and(Stop::cut) {
            return self.failing(Err(stopped()));
        }
        Ok(())
    }

    fn deadline(&self) -> f64 {
        js_sys::Date::now() + self.limits.time.as_secs_f64() * 1000.0
    }

    async fn bounded(&mut self, deadline: f64) -> Answer {
        let overdue = self.script.overdue();
        self.receive(deadline, overdue).await
    }

    fn post(&self, message: &JsValue) -> Result<(), Failure> {
        self.worker
            .post_message(message)
            .map_err(|error| Script::crashed(&described(&error)))
    }

    async fn answered(&mut self, message: &JsValue) -> Result<Answer, Failure> {
        self.mailbox.borrow_mut().messages.clear();
        self.post(message)?;
        let deadline = self.deadline();
        loop {
            match self.bounded(deadline).await {
                Answer::Asked(asked) => self.page.handle(asked),
                Answer::Failed(failure) => return Err(failure),
                answer => return Ok(answer),
            }
        }
    }

    async fn sent(&mut self, request: &str) -> Result<Reply, Failure> {
        self.cut()?;
        let outcome = self.exchange(request).await;
        self.failing(outcome)
    }

    async fn exchange(&mut self, request: &str) -> Result<Reply, Failure> {
        match self.answered(&JsValue::from_str(request)).await? {
            Answer::Reply(reply) => Ok(reply),
            _ => Err(misunderstood()),
        }
    }

    async fn complete(&mut self, completion: Completion) -> Result<(), Failure> {
        let message = settlement(completion)?;
        match self.answered(&message).await? {
            Answer::Settled => Ok(()),
            _ => Err(misunderstood()),
        }
    }

    async fn resumed(&mut self) -> Result<bool, Failure> {
        let mut resumed = false;
        self.page.gather();
        loop {
            let Some(completion) = self.page.gathered() else {
                return Ok(resumed);
            };
            resumed = true;
            self.complete(completion).await?;
        }
    }

    fn failing<T>(&mut self, outcome: Result<T, Failure>) -> Result<T, Failure> {
        if let Err(failure) = &outcome {
            self.failed = Some(failure.clone());
            self.page.forget();
            self.worker.terminate();
            self.mailbox.borrow_mut().messages.clear();
        }
        outcome
    }
}

impl Engine for Web {
    type Isolate = WebIsolate;

    fn writing(&self) -> bool {
        self.writes.get() > 0
    }

    async fn start(&self, plugin: &Plugin) -> Result<WebIsolate, Failure> {
        let entry = plugin.entry()?;
        let deployment = Deployment::at(&plugin.marketplace);
        let limits = self.limits.of(&plugin.grant);
        let completions = Completions::default();
        let answered = Rc::clone(&completions);
        let notify = self.notify.clone();
        let reply: Respond = Rc::new(move |completion| {
            completed(&answered, completion, notify.as_ref());
        });
        let page = Page {
            gate: Gate::of(plugin, Target::Web),
            stop: self.stopping.as_ref().map(|stopping| Stop {
                stopping: Arc::clone(stopping),
                identity: plugin.identity.clone(),
            }),
            writes: Rc::clone(&self.writes),
            context: Cell::new(Context::default()),
            completions,
            arrivals: RefCell::default(),
            effects: RefCell::default(),
            notify: self.notify.clone(),
            listing: Rc::clone(&self.listing),
            shelf: self.shelf.clone(),
            sleeps: RefCell::default(),
            clock: Rc::clone(&self.clock),
            output: Output::new(reply),
        };
        let script = Script::prepare(&deployment, entry, &self.version, limits, &page.verdicts())
            .await?
            .providing(plugin.provides);
        let mut isolate = spawn(script, limits, page)?;
        let watchdog = js_sys::Date::now() + Script::START_UP.as_secs_f64() * 1000.0;
        match isolate.receive(watchdog, Script::stalled()).await {
            Answer::Ready => {}
            Answer::Failed(failure) => return Err(failure),
            _ => return Err(misunderstood()),
        }
        let mut deadline = isolate.deadline();
        isolate.post(&JsValue::from_str(&Script::beginning()))?;
        loop {
            match isolate.bounded(deadline).await {
                Answer::Asked(asked) => isolate.page.handle(asked),
                Answer::Loading => {
                    let completion = isolate.page.next().await.ok_or_else(stopped)?;
                    let message = settlement(completion)?;
                    isolate.post(&message)?;
                    deadline = isolate.deadline();
                }
                Answer::Started(offered) => {
                    isolate.offered = offered;
                    isolate.notice.stopping.set(offered.stopping);
                    self.notices
                        .borrow_mut()
                        .retain(|notice| notice.strong_count() > 0);
                    self.notices
                        .borrow_mut()
                        .push(Rc::downgrade(&isolate.notice));
                    return Ok(isolate);
                }
                Answer::Failed(failure) => return Err(failure),
                _ => return Err(misunderstood()),
            }
        }
    }
}

impl Isolate for WebIsolate {
    fn offered(&self) -> Offered {
        self.offered
    }

    async fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> Result<Reply, Failure> {
        self.cut()?;
        if offer == Offer::Stop && self.notice.notified.replace(true) {
            return Ok(Reply::Value(Value::Null));
        }
        self.page
            .context
            .set(Context::answering(offer, member, arguments));
        let request = Script::request(offer, member, arguments, &self.page.verdicts());
        let outcome = self.exchange(&request).await;
        self.page.context.set(Context::default());
        self.failing(outcome)
    }

    async fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        let reply = self.sent(&Script::asking()).await?;
        Script::requested(reply)
    }

    async fn settle(&mut self, id: u64, settlement: Settlement) -> Result<(), Failure> {
        self.sent(&Script::settling(id, &settlement))
            .await
            .map(drop)
    }

    async fn show(&mut self, shown: bool) -> Result<(), Failure> {
        self.sent(&Script::showing(shown)).await.map(drop)
    }

    async fn resume(&mut self) -> Result<bool, Failure> {
        self.cut()?;
        let outcome = self.resumed().await;
        self.failing(outcome)
    }

    fn effects(&mut self) -> Vec<Effect> {
        self.page.effects.take()
    }

    fn until(&self) -> Option<Duration> {
        if self.failed.is_some() {
            return None;
        }
        self.page.until()
    }

    fn hold(&mut self, held: bool) {
        self.page.arrivals.borrow_mut().hold(held);
    }

    fn chunked(&mut self) -> bool {
        self.page.arrivals.borrow_mut().chunked()
    }
}
