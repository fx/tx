use std::{
    cell::RefCell,
    collections::VecDeque,
    future::{Future, poll_fn},
    path::{Component, Path},
    pin::pin,
    rc::Rc,
    task::{Poll, Waker},
};

use js_sys::{Array, Function, JsString, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, BlobPropertyBag, ErrorEvent, MessageEvent, ReadableStreamDefaultReader, RequestCache,
    RequestInit, RequestRedirect, Response, ResponseType, Url, Window, Worker,
};

use crate::{
    Answer, Body, Chunks, Engine, Failure, Fetch, HostRequest, Isolate, Limits, Offer, Offered,
    Plugin, Reply, Script, Settlement, Value, bounded, worker::misunderstood,
};

const NOT_FOUND: u16 = 404;

#[derive(Clone)]
pub struct Web {
    version: String,
    limits: Limits,
}

impl Web {
    #[must_use]
    pub fn new(version: &str, limits: Limits) -> Self {
        Self {
            version: version.to_owned(),
            limits,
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
    messages: VecDeque<Result<String, String>>,
    waker: Option<Waker>,
}

type Shared = Rc<RefCell<Mailbox>>;

fn deliver(mailbox: &Shared, message: Result<String, String>) {
    let mut mailbox = mailbox.borrow_mut();
    mailbox.messages.push_back(message);
    if let Some(waker) = mailbox.waker.take() {
        waker.wake();
    }
}

pub struct WebIsolate {
    script: Script,
    worker: Worker,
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
        self.worker.terminate();
        let _ = Url::revoke_object_url(&self.url);
    }
}

fn spawn(script: Script, limits: Limits) -> Result<WebIsolate, Failure> {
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
        deliver(&inbox, Ok(event.data().as_string().unwrap_or_default()));
    });
    worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
    let inbox = Rc::clone(&mailbox);
    let error = Closure::<dyn FnMut(ErrorEvent)>::new(move |event: ErrorEvent| {
        event.prevent_default();
        deliver(&inbox, Err(event.message()));
    });
    worker.set_onerror(Some(error.as_ref().unchecked_ref()));
    Ok(WebIsolate {
        script,
        worker,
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

impl WebIsolate {
    async fn receive(&mut self) -> Answer {
        let Ok(window) = window() else {
            return Answer::Failed(Script::crashed("the page has no window"));
        };
        let milliseconds = i32::try_from(self.limits.time.as_millis()).unwrap_or(i32::MAX);
        let (promise, handle) = sleep(&window, milliseconds);
        let mut timer = pin!(JsFuture::from(promise));
        let mailbox = &self.mailbox;
        let outcome = poll_fn(|context| {
            let mut mailbox = mailbox.borrow_mut();
            if let Some(message) = mailbox.messages.pop_front() {
                return Poll::Ready(Some(message));
            }
            mailbox.waker = Some(context.waker().clone());
            timer.as_mut().poll(context).map(|_| None)
        })
        .await;
        if let Some(handle) = handle {
            window.clear_timeout_with_handle(handle);
        }
        match outcome {
            Some(Ok(text)) => self.script.answer(&text, &self.url),
            Some(Err(message)) => Answer::Failed(Script::crashed(&message)),
            None => {
                self.worker.terminate();
                Answer::Failed(self.script.overdue())
            }
        }
    }

    async fn exchange(&mut self, request: &str) -> Result<Reply, Failure> {
        self.mailbox.borrow_mut().messages.clear();
        self.worker
            .post_message(&JsValue::from_str(request))
            .map_err(|error| Script::crashed(&described(&error)))?;
        match self.receive().await {
            Answer::Reply(reply) => Ok(reply),
            Answer::Failed(failure) => Err(failure),
            Answer::Started(_) => Err(misunderstood()),
        }
    }

    async fn sent(&mut self, request: &str) -> Result<Reply, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let outcome = self.exchange(request).await;
        if let Err(failure) = &outcome {
            self.failed = Some(failure.clone());
            self.worker.terminate();
        }
        outcome
    }
}

impl Engine for Web {
    type Isolate = WebIsolate;

    async fn start(&self, plugin: &Plugin) -> Result<WebIsolate, Failure> {
        let deployment = Deployment::at(&plugin.marketplace);
        let script =
            Script::prepare(&deployment, &plugin.entry, &self.version, self.limits).await?;
        let mut isolate = spawn(script, self.limits)?;
        match isolate.receive().await {
            Answer::Started(offered) => {
                isolate.offered = offered;
                Ok(isolate)
            }
            Answer::Failed(failure) => Err(failure),
            Answer::Reply(_) => Err(misunderstood()),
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
        self.sent(&Script::request(offer, member, arguments)).await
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
}
