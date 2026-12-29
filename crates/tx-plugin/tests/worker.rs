mod addresses;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    fs, future,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use rquickjs::{
    Context, Ctx, Exception, Filter, Function, Object, Persistent, Runtime, TypedArray,
    Value as JsValue, context::EvalOptions,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    AUDIO_BOUND, Answer, Asked, Body, CHUNK_BOUND, CLIPBOARD_BOUND, Cause, Completion,
    Context as Moment, Delivery, Desktop, DesktopIsolate, Effect, ExecRequest, Failure, Fetch,
    FetchRequest, Fetched, Gate, Grant, HELD_BOUND, HostRequest, Limits, Member, Offer, Offered,
    Origins, Plugin, PluginInfo, Position, Posted, Reply, Script, Settlement, SpawnRequest, Target,
    block_on, listing, oversized_clipboard, unentered,
};
use tx_plugin::{Admit, KEYS_BOUND, Shelf, Shelving, Sizes, long_key, many_keys, stored};
use url::Url;

const VERSION: &str = "3.0.0-test";
const SOURCE: &str = "blob:http://127.0.0.1:8000/0b1c2d3e";
const MISSING: &str = "no such file in the deployment (HTTP 404)";
const READY: &str = r#"{"ready":true}"#;
const HARNESS: &str = r#"(() => {
  const queue = [];
  const apply = Reflect.apply;
  const shift = Array.prototype.shift;
  const add = (task) => { queue[queue.length] = task; };
  const slots = { message: null, rejection: null };
  const send = globalThis.send;
  const kinds = { message: "message", unhandledrejection: "rejection" };
  globalThis.addEventListener = function (kind, listener) {
    if (this !== globalThis) {
      throw new TypeError("addEventListener called on another object");
    }
    slots[kinds[kind]] = listener;
  };
  globalThis.postMessage = (message) => send(message);
  const decode = globalThis.decodeUtf8;
  globalThis.TextDecoder = class {
    decode(bytes) { return decode(bytes); }
  };
  const parse = globalThis.parseUrl;
  globalThis.URL = class {
    constructor(text) {
      const parsed = parse(String(text));
      if (parsed === null) {
        throw new TypeError("Invalid URL");
      }
      Object.assign(this, JSON.parse(parsed));
    }
  };
  globalThis.MessageChannel = class {
    constructor() {
      const port1 = { onmessage: null };
      this.port1 = port1;
      this.port2 = { postMessage: () => { add(() => port1.onmessage()); } };
    }
  };
  return {
    step: () => {
      const next = apply(shift, queue, []);
      if (next === undefined) {
        return false;
      }
      next();
      return true;
    },
    deliver: (data) => slots.message({ data }),
    reject: (reason) => {
      add(() => slots.rejection({ reason, preventDefault: () => undefined }));
    },
  };
})()"#;

fn parsed(text: &str) -> Option<String> {
    let address = Url::parse(text).ok()?;
    let fields = json!({
        "href": address.as_str(),
        "protocol": format!("{}:", address.scheme()),
        "username": address.username(),
        "password": address.password().unwrap_or_default(),
        "hostname": address.host_str().unwrap_or_default(),
    });
    Some(fields.to_string())
}

struct Files(HashMap<String, String>);

fn streamed(text: &str, limit: u64) -> Body {
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > limit {
        return Body::Over;
    }
    Body::Within(text.as_bytes().to_vec())
}

impl Fetch for Files {
    fn fetch(&self, name: &str, limit: u64) -> impl Future<Output = Result<Body, String>> {
        future::ready(
            self.0
                .get(name)
                .map(|text| streamed(text, limit))
                .ok_or_else(|| MISSING.to_owned()),
        )
    }
}

struct Recorded {
    files: Files,
    asked: RefCell<Vec<(String, u64)>>,
}

impl Fetch for Recorded {
    fn fetch(&self, name: &str, limit: u64) -> impl Future<Output = Result<Body, String>> {
        self.asked.borrow_mut().push((name.to_owned(), limit));
        self.files.fetch(name, limit)
    }
}

struct Sent(Result<Body, String>);

impl Fetch for Sent {
    fn fetch(&self, _: &str, _: u64) -> impl Future<Output = Result<Body, String>> {
        future::ready(self.0.clone())
    }
}

type Rejections = Rc<RefCell<Vec<(Persistent<JsValue<'static>>, Persistent<JsValue<'static>>)>>>;

enum Cloned {
    Copied(Posted),
    Shared {
        header: String,
        view: Persistent<TypedArray<'static, u8>>,
    },
}

type Outbox = Rc<RefCell<Vec<Cloned>>>;

const SHARED: &str = r#"(() => {
  const apply = Reflect.apply;
  const typed = Reflect.getPrototypeOf(Uint8Array.prototype);
  const viewed = Reflect.getOwnPropertyDescriptor(typed, "buffer").get;
  const sized = Reflect.getOwnPropertyDescriptor(SharedArrayBuffer.prototype, "byteLength").get;
  const shared = (view) => {
    try {
      apply(sized, apply(viewed, view, []), []);
      return true;
    } catch {
      return false;
    }
  };
  return (post) => (message) => post(message, shared);
})()"#;

#[expect(
    unsafe_code,
    reason = "rquickjs reads the bytes of a typed array only through an unsafe call; they are copied out before any JavaScript runs again, as a structured clone copies them"
)]
fn cloned(bytes: &TypedArray<'_, u8>) -> Option<Vec<u8>> {
    unsafe { bytes.as_bytes() }.map(<[u8]>::to_vec)
}

fn member(value: JsValue<'_>) -> rquickjs::Result<Member<TypedArray<'_, u8>>> {
    Ok(match value.as_string() {
        Some(text) => Member::Text(text.to_string()?),
        None => TypedArray::<u8>::from_value(value).map_or(Member::Other, Member::Bytes),
    })
}

fn enumerated<'js>(
    object: &Object<'js>,
) -> rquickjs::Result<Vec<(String, Member<TypedArray<'js, u8>>)>> {
    let mut members = Vec::new();
    if object.is_array() {
        members.push((String::from("length"), Member::Other));
    }
    for key in object.own_keys::<String>(Filter::new().string().enum_only()) {
        let key = key?;
        let value: JsValue = object.get(key.as_str())?;
        members.push((key, member(value)?));
    }
    Ok(members)
}

fn posted<'js>(
    ctx: &Ctx<'js>,
    shared: &Function<'js>,
    message: &JsValue<'js>,
) -> rquickjs::Result<Cloned> {
    if let Some(text) = message.as_string() {
        return Ok(Cloned::Copied(Posted::Text(text.to_string()?)));
    }
    let Some(object) = message.as_object() else {
        return Ok(Cloned::Copied(Posted::Unreadable));
    };
    let Some((header, array)) = Posted::shaped(enumerated(object)?) else {
        return Ok(Cloned::Copied(Posted::Unreadable));
    };
    let Some(array) = array else {
        return Ok(Cloned::Copied(Posted::Request {
            header,
            bytes: None,
        }));
    };
    if shared.call::<_, bool>((array.clone(),))? {
        return Ok(Cloned::Shared {
            header,
            view: Persistent::save(ctx, array),
        });
    }
    let bytes = cloned(&array)
        .ok_or_else(|| Exception::throw_type(ctx, "DataCloneError: a detached array"))?;
    Ok(Cloned::Copied(Posted::Request {
        header,
        bytes: Some(bytes),
    }))
}

fn delivered(ctx: &Ctx<'_>, outbox: &Outbox) -> Vec<Posted> {
    outbox
        .borrow_mut()
        .drain(..)
        .map(|sent| match sent {
            Cloned::Copied(posted) => posted,
            Cloned::Shared { header, view } => Posted::Request {
                header,
                bytes: cloned(&view.restore(ctx).expect("the shared view")),
            },
        })
        .collect()
}

fn poster<'js>(ctx: &Ctx<'js>, outbox: &Outbox) -> rquickjs::Result<Function<'js>> {
    let outbox = Rc::downgrade(outbox);
    let post = Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>,
              message: JsValue<'js>,
              shared: Function<'js>|
              -> rquickjs::Result<()> {
            let sent = posted(&ctx, &shared, &message)?;
            if let Some(outbox) = outbox.upgrade() {
                outbox.borrow_mut().push(sent);
            }
            Ok(())
        },
    )?;
    let wrapped: Function = ctx.eval(SHARED)?;
    wrapped.call((post,))
}

#[derive(Default)]
struct Kept {
    values: RefCell<BTreeMap<(String, String), String>>,
    absent: RefCell<Option<String>>,
}

impl Kept {
    fn put(&self, scope: &str, key: &str, text: &str) {
        self.values
            .borrow_mut()
            .insert((scope.to_owned(), key.to_owned()), text.to_owned());
    }

    fn is_empty(&self) -> bool {
        self.values.borrow().is_empty()
    }
}

fn kept<T: 'static>(value: T) -> Shelving<T> {
    Box::pin(future::ready(Ok(value)))
}

impl Shelf for Kept {
    fn provided(&self) -> Result<(), String> {
        self.absent.borrow().clone().map_or(Ok(()), Err)
    }

    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        kept(
            self.values
                .borrow()
                .get(&(scope.to_owned(), key.to_owned()))
                .cloned(),
        )
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        let sizes = Sizes {
            keys: self.values.borrow().len(),
            ..Sizes::default()
        };
        if let Err(reason) = admit(sizes) {
            return Box::pin(future::ready(Err(reason)));
        }
        self.put(scope, key, value);
        kept(())
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        self.values
            .borrow_mut()
            .remove(&(scope.to_owned(), key.to_owned()));
        kept(())
    }

    fn keys(&self, scope: &str) -> Shelving<Vec<String>> {
        kept(
            self.values
                .borrow()
                .keys()
                .filter(|(held, _)| held == scope)
                .map(|(_, key)| key.clone())
                .collect(),
        )
    }
}

struct Page {
    gate: Gate,
    kept: Rc<Kept>,
    moment: Moment,
    names: Vec<String>,
    asked: Vec<Asked>,
    effects: Vec<Effect>,
    script: Script,
    limits: Limits,
    deadline: Rc<Cell<Option<Instant>>>,
    expired: Rc<Cell<bool>>,
    sent: Outbox,
    rejections: Rejections,
    harness: Persistent<Object<'static>>,
    offered: Offered,
    failed: Option<Failure>,
    context: Context,
    _runtime: Runtime,
}

fn drain(ctx: &Ctx<'_>) {
    while ctx.drain_jobs().is_err() {}
}

impl Page {
    fn start(files: &[(&str, &str)], entry: &str, limits: Limits) -> Result<Self, Failure> {
        Self::granted(
            files,
            entry,
            limits,
            Gate::new(Grant::default(), Target::Web),
        )
    }

    fn granted(
        files: &[(&str, &str)],
        entry: &str,
        limits: Limits,
        gate: Gate,
    ) -> Result<Self, Failure> {
        Self::declared(files, entry, limits, gate, false)
    }

    fn declared(
        files: &[(&str, &str)],
        entry: &str,
        limits: Limits,
        gate: Gate,
        provides: bool,
    ) -> Result<Self, Failure> {
        let files = Files(
            files
                .iter()
                .map(|(name, source)| ((*name).to_owned(), (*source).to_owned()))
                .collect(),
        );
        let names = vec![String::from("notes")];
        let verdicts = gate.verdicts(Moment::default(), &names);
        let script = block_on(Script::prepare(&files, entry, VERSION, limits, &verdicts))?
            .providing(provides);
        Self::open(script, limits, "", gate)
    }

    fn boot(script: Script, limits: Limits, setup: &str) -> Result<Self, Failure> {
        Self::open(
            script,
            limits,
            setup,
            Gate::new(Grant::default(), Target::Web),
        )
    }

    fn open(script: Script, limits: Limits, setup: &str, gate: Gate) -> Result<Self, Failure> {
        let mut page = Self::spawned(script, limits, setup, gate)?;
        page.begun()?;
        Ok(page)
    }

    fn spawned(script: Script, limits: Limits, setup: &str, gate: Gate) -> Result<Self, Failure> {
        let runtime = Runtime::new().expect("a runtime");
        runtime.set_memory_limit(Limits::default().memory);
        let context = Context::full(&runtime).expect("a context");
        let deadline: Rc<Cell<Option<Instant>>> = Rc::default();
        let expired: Rc<Cell<bool>> = Rc::default();
        let (watched, flag) = (Rc::clone(&deadline), Rc::clone(&expired));
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let over = watched
                .get()
                .is_some_and(|deadline| Instant::now() > deadline);
            if over {
                flag.set(true);
            }
            over
        })));
        let rejections: Rejections = Rc::default();
        let tracked = Rc::downgrade(&rejections);
        runtime.set_host_promise_rejection_tracker(Some(Box::new(
            move |ctx, promise, reason, handled| {
                if let Some(tracked) = tracked.upgrade() {
                    if handled {
                        tracked.borrow_mut().retain(|(stored, _)| {
                            stored.clone().restore(&ctx).ok().as_ref() != Some(&promise)
                        });
                    } else {
                        tracked.borrow_mut().push((
                            Persistent::save(&ctx, promise),
                            Persistent::save(&ctx, reason),
                        ));
                    }
                }
            },
        )));
        let sent = Outbox::default();
        let harness = context.with(|ctx| {
            let outgoing = poster(&ctx, &sent).expect("a send function");
            ctx.globals()
                .set("send", outgoing)
                .expect("send is installed");
            let parser =
                Function::new(ctx.clone(), |text: String| parsed(&text)).expect("a parse function");
            ctx.globals()
                .set("parseUrl", parser)
                .expect("the parser is installed");
            let decode = Function::new(ctx.clone(), |bytes: TypedArray<u8>| {
                String::from_utf8(cloned(&bytes).expect("the bytes")).expect("UTF-8")
            })
            .expect("a UTF-8 decoder");
            ctx.globals()
                .set("decodeUtf8", decode)
                .expect("the decoder is installed");
            let harness: Object = ctx.eval(HARNESS).expect("the harness installs");
            let _: () = ctx.eval(setup).expect("the setup runs");
            Persistent::save(&ctx, harness)
        });
        let mut page = Self {
            gate,
            kept: Rc::default(),
            moment: Moment::default(),
            names: vec![String::from("notes")],
            asked: Vec::new(),
            effects: Vec::new(),
            script,
            limits,
            deadline,
            expired,
            sent,
            rejections,
            harness,
            offered: Offered::default(),
            failed: None,
            context,
            _runtime: runtime,
        };
        let messages = page.run(None, |ctx, script, _| {
            let mut options = EvalOptions::default();
            options.strict = false;
            options.filename = Some(SOURCE.to_owned());
            let _: rquickjs::Result<()> = ctx.eval_with_options(script.text(), options);
        })?;
        match page.answers(messages) {
            None => Err(Script::stalled()),
            Some(Answer::Ready) => Ok(page),
            Some(Answer::Failed(failure)) => Err(failure),
            Some(other) => panic!("a worker answered {other:?} before it was told to begin"),
        }
    }

    fn begun(&mut self) -> Result<(), Failure> {
        let mut answer = self.delivered(&Script::beginning());
        while answer == Answer::Loading {
            let asked = self.asked.remove(0);
            let completion = self.respond(asked);
            answer = self.settlement(completion);
        }
        match answer {
            Answer::Started(offered) => {
                self.offered = offered;
                Ok(())
            }
            Answer::Failed(failure) => Err(failure),
            other => panic!("a start answered {other:?}"),
        }
    }

    fn delivered(&mut self, text: &str) -> Answer {
        self.exchange(Some(self.limits.time), |_, _, harness| {
            let deliver: Function = harness.get("deliver").expect("a deliver function");
            let _: rquickjs::Result<()> = deliver.call((text,));
        })
    }

    fn unanswered(&mut self, text: &str) -> Vec<Posted> {
        self.run(Some(self.limits.time), |_, _, harness| {
            let deliver: Function = harness.get("deliver").expect("a deliver function");
            let _: rquickjs::Result<()> = deliver.call((text,));
        })
        .expect("the worker stays within its bound")
    }

    fn exchange(
        &mut self,
        bound: Option<Duration>,
        send: impl for<'js> FnOnce(&Ctx<'js>, &Script, &Object<'js>),
    ) -> Answer {
        match self.run(bound, send) {
            Ok(messages) => self.answers(messages).expect("the worker answers"),
            Err(failure) => Answer::Failed(failure),
        }
    }

    fn run(
        &mut self,
        bound: Option<Duration>,
        send: impl for<'js> FnOnce(&Ctx<'js>, &Script, &Object<'js>),
    ) -> Result<Vec<Posted>, Failure> {
        self.sent.borrow_mut().clear();
        self.expired.set(false);
        self.deadline.set(bound.map(|bound| Instant::now() + bound));
        let script = &self.script;
        let harness = &self.harness;
        let rejections = &self.rejections;
        let outbox = &self.sent;
        let messages = self.context.with(|ctx| {
            let harness = harness.clone().restore(&ctx).expect("the harness");
            send(&ctx, script, &harness);
            drop(ctx.catch());
            let step: Function = harness.get("step").expect("a step function");
            let reject: Function = harness.get("reject").expect("a reject function");
            loop {
                drain(&ctx);
                let pending: Vec<_> = rejections.borrow_mut().drain(..).collect();
                for (_, reason) in pending {
                    let reason = reason.restore(&ctx).expect("a reason");
                    let _: rquickjs::Result<()> = reject.call((reason,));
                }
                drain(&ctx);
                if !step.call::<_, bool>(()).unwrap_or(false) {
                    break;
                }
            }
            drop(ctx.catch());
            delivered(&ctx, outbox)
        });
        self.deadline.set(None);
        if self.expired.get() {
            return Err(self.script.overdue());
        }
        Ok(messages)
    }

    fn answers(&mut self, messages: Vec<Posted>) -> Option<Answer> {
        let mut answers: Vec<Answer> = messages
            .into_iter()
            .map(|message| self.script.received(message, SOURCE))
            .collect();
        let last = answers.pop();
        for answer in answers {
            match answer {
                Answer::Asked(asked) => self.asked.push(asked),
                other => panic!("the worker answered {other:?} before it finished"),
            }
        }
        last
    }

    fn respond(&self, asked: Asked) -> Completion {
        let outcome = match asked.kind.as_str() {
            "list" => self.gate.list().map(|()| {
                Delivery::value(listing(
                    &self
                        .names
                        .iter()
                        .map(|name| PluginInfo {
                            name: name.clone(),
                            marketplace: String::from("tools"),
                            description: None,
                            entry: true,
                        })
                        .collect::<Vec<_>>(),
                ))
            }),
            "exec" => ExecRequest::parse(&asked.json, asked.bytes)
                .and_then(|request| self.gate.exec(self.moment, &request))
                .map(|()| Delivery::value(Value::Null)),
            "storage" => block_on(stored(&self.gate, Some(&*self.kept), &asked.json)),
            _ => FetchRequest::parse(&asked.json, asked.bytes).and_then(|request| {
                let origin = request
                    .url
                    .splitn(4, '/')
                    .take(3)
                    .collect::<Vec<_>>()
                    .join("/");
                self.gate
                    .fetch(&request.url, Some(&origin), &request.origins)
                    .map(|()| {
                        Fetched {
                            status: 200,
                            headers: Vec::new(),
                            bytes: b"fetched".to_vec(),
                        }
                        .delivery()
                    })
            }),
        };
        Completion {
            id: asked.id,
            outcome,
        }
    }

    fn settlement(&mut self, completion: Completion) -> Answer {
        let (settle, bytes) = Script::settlement(completion);
        self.exchange(Some(self.limits.time), |ctx, _, harness| {
            let deliver: Function = harness.get("deliver").expect("a deliver function");
            let message = Object::new(ctx.clone()).expect("a message");
            message
                .set("settle", settle)
                .expect("the settlement is set");
            if let Some(bytes) = bytes {
                let bytes = TypedArray::<u8>::new(ctx.clone(), bytes).expect("the bytes");
                message.set("bytes", bytes).expect("the bytes are set");
            }
            let _: rquickjs::Result<()> = deliver.call((message,));
        })
    }

    fn complete(&mut self, completion: Completion) -> Result<(), Failure> {
        match self.settlement(completion) {
            Answer::Settled => Ok(()),
            Answer::Failed(failure) => {
                self.failed = Some(failure.clone());
                Err(failure)
            }
            other => panic!("a settlement answered {other:?}"),
        }
    }

    fn call(&mut self, offer: Offer, member: &str, arguments: &[Value]) -> Result<Reply, Failure> {
        self.moment = Moment::answering(offer, member, arguments);
        let request = Script::request(
            offer,
            member,
            arguments,
            &self.gate.verdicts(self.moment, &self.names),
        );
        let outcome = self.sent(&request);
        self.browsed();
        self.moment = Moment::default();
        outcome
    }

    fn browsed(&mut self) {
        let mut moment = self.moment;
        let (browsing, others): (Vec<Asked>, Vec<Asked>) = std::mem::take(&mut self.asked)
            .into_iter()
            .partition(|asked| asked.kind == "browse");
        self.asked = others;
        for asked in browsing {
            let text: String = serde_json::from_str(&asked.json).expect("an address as text");
            if let Ok(address) = self.gate.browse(moment, &text) {
                moment.browsed = true;
                self.effects.push(Effect::Browse(address));
            }
        }
    }

    fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        Script::requested(self.sent(&Script::asking())?)
    }

    fn settle(&mut self, id: u64, settlement: &Settlement) -> Result<(), Failure> {
        self.sent(&Script::settling(id, settlement)).map(drop)
    }

    fn show(&mut self, shown: bool) -> Result<(), Failure> {
        self.sent(&Script::showing(shown)).map(drop)
    }

    fn sent(&mut self, request: &str) -> Result<Reply, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let answer = self.delivered(request);
        let outcome = match answer {
            Answer::Reply(reply) => Ok(reply),
            Answer::Failed(failure) => Err(failure),
            other => panic!("a call answered {other:?}"),
        };
        if let Err(failure) = &outcome {
            self.failed = Some(failure.clone());
        }
        outcome
    }
}

struct Marketplace(TempDir);

impl Marketplace {
    fn new(files: &[(&str, &str)]) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, source) in files {
            let path = directory.path().join(name);
            fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
            fs::write(path, source).expect("the file is written");
        }
        Self(directory)
    }

    fn plugin(&self, entry: &str) -> Plugin {
        Plugin {
            marketplace: self.0.path().to_path_buf(),
            entry: Some(entry.to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        }
    }
}

type Call<'a> = (Offer, &'a str, Value);

fn on_desktop(
    files: &[(&str, &str)],
    entry: &str,
    limits: Limits,
    calls: &[Call<'_>],
) -> (Result<Offered, Failure>, Vec<Result<Reply, Failure>>) {
    let marketplace = Marketplace::new(files);
    match Desktop::new(VERSION, limits).start(&marketplace.plugin(entry)) {
        Ok(mut isolate) => {
            let offered = tx_plugin::Isolate::offered(&isolate);
            let replies = calls
                .iter()
                .map(|(offer, member, arguments)| {
                    isolate.call(*offer, member, &arguments_of(arguments))
                })
                .collect();
            (Ok(offered), replies)
        }
        Err(failure) => (Err(failure), Vec::new()),
    }
}

fn on_the_web(
    files: &[(&str, &str)],
    entry: &str,
    limits: Limits,
    calls: &[Call<'_>],
) -> (Result<Offered, Failure>, Vec<Result<Reply, Failure>>) {
    match Page::start(files, entry, limits) {
        Ok(mut page) => {
            let offered = page.offered;
            let replies = calls
                .iter()
                .map(|(offer, member, arguments)| {
                    page.call(*offer, member, &arguments_of(arguments))
                })
                .collect();
            (Ok(offered), replies)
        }
        Err(failure) => (Err(failure), Vec::new()),
    }
}

fn arguments_of(arguments: &Value) -> Vec<Value> {
    arguments.as_array().cloned().unwrap_or_default()
}

fn ample() -> Limits {
    Limits {
        time: Duration::from_secs(60),
        ..Limits::default()
    }
}

fn parity(
    files: &[(&str, &str)],
    calls: &[Call<'_>],
) -> (Result<Offered, Failure>, Vec<Result<Reply, Failure>>) {
    parity_within(files, ample(), calls)
}

fn parity_within(
    files: &[(&str, &str)],
    limits: Limits,
    calls: &[Call<'_>],
) -> (Result<Offered, Failure>, Vec<Result<Reply, Failure>>) {
    let (started, replies) = on_desktop(files, "index.ts", limits, calls);
    let desktop = (
        started.map_err(unpositioned_in_time),
        replies
            .into_iter()
            .map(|reply| reply.map_err(unpositioned_in_time))
            .collect::<Vec<_>>(),
    );
    let web = on_the_web(files, "index.ts", limits, calls);
    assert_eq!(
        web, desktop,
        "the web and the desktop disagree on {files:?}"
    );
    web
}

fn unpositioned_in_time(failure: Failure) -> Failure {
    if failure.cause == Cause::Time {
        Failure {
            position: None,
            ..failure
        }
    } else {
        failure
    }
}

fn start_failure(files: &[(&str, &str)]) -> Failure {
    parity(files, &[]).0.expect_err("the plugin fails to start")
}

fn web_failure(files: &[(&str, &str)]) -> Failure {
    on_the_web(files, "index.ts", ample(), &[])
        .0
        .expect_err("the plugin fails to start on the web")
}

fn command(files: &[(&str, &str)]) -> Result<Reply, Failure> {
    let (offered, mut replies) = parity(files, &[(Offer::Command, "", json!([]))]);
    assert!(offered.expect("the plugin starts").command);
    replies.remove(0)
}

fn position(file: &str, line: u32, column: u32) -> Position {
    Position {
        file: file.to_owned(),
        line,
        column,
    }
}

fn prepared(files: &[(&str, &str)]) -> Script {
    let files = Files(
        files
            .iter()
            .map(|(name, source)| ((*name).to_owned(), (*source).to_owned()))
            .collect(),
    );
    block_on(Script::prepare(
        &files,
        "index.ts",
        VERSION,
        Limits::default(),
        &Value::Null,
    ))
    .expect("the script is prepared")
}

#[test]
fn a_plugin_runs_on_the_web_as_it_runs_on_the_desktop() {
    let (offered, replies) = parity(
        &[
            (
                "index.ts",
                "import { Colour, paint } from \"./lib/paint.ts\";\nexport * from \"./lib/paint.ts\";\nlet count = 0;\ntx.mount({ view: (width: number) => [paint(Colour.Blue), width, count], key: () => { count += 1; } });\ntx.command(() => ({ version: tx.version, colour: Colour.Red }));\n",
            ),
            (
                "lib/paint.ts",
                "export enum Colour { Red = 1, Blue = 4 }\nexport const paint = (colour: Colour): string => `colour ${colour}`;\n",
            ),
        ],
        &[
            (Offer::Screen, "view", json!([80])),
            (Offer::Screen, "key", json!(["enter"])),
            (Offer::Screen, "view", json!([40])),
            (Offer::Screen, "event", json!(["anything"])),
            (Offer::Command, "", json!([{"args": []}])),
        ],
    );
    assert_eq!(
        offered,
        Ok(Offered {
            screen: true,
            command: true,
            provider: false,
            stopping: false,
        })
    );
    assert_eq!(
        replies,
        vec![
            Ok(Reply::Value(json!(["colour 4", 80, 0]))),
            Ok(Reply::Value(Value::Null)),
            Ok(Reply::Value(json!(["colour 4", 40, 1]))),
            Ok(Reply::Value(Value::Null)),
            Ok(Reply::Value(json!({"version": VERSION, "colour": 1}))),
        ]
    );
}

#[test]
fn modules_that_import_each_other_evaluate_once() {
    let reply = command(&[
        (
            "index.ts",
            "import { later, order } from \"./a.ts\";\nimport \"./b.ts\";\ntx.command(() => [order, later()]);\n",
        ),
        (
            "a.ts",
            "import { mark } from \"./b.ts\";\nexport const order: string[] = [];\nmark(\"a\");\nexport const later = (): string => \"later\";\n",
        ),
        (
            "b.ts",
            "import { order } from \"./a.ts\";\nexport const mark = (name: string): void => { void order; globalThis.marks = [...(globalThis.marks ?? []), name]; };\n",
        ),
    ]);
    assert_eq!(reply, Ok(Reply::Value(json!([[], "later"]))));
}

#[test]
fn a_module_imported_again_after_it_evaluated_is_the_same_module() {
    let reply = command(&[
        (
            "index.ts",
            "import { count } from \"./counter.ts\";\nconst again = await import(\"./counter.ts\");\nconst third = await import(\"./counter.ts\");\ntx.command(() => [count, again.count, third.count, again === third, (globalThis as { runs?: number }).runs]);\n",
        ),
        (
            "counter.ts",
            "const scope = globalThis as { runs?: number };\nscope.runs = (scope.runs ?? 0) + 1;\nexport const count = scope.runs;\n",
        ),
    ]);
    assert_eq!(reply, Ok(Reply::Value(json!([1, 1, 1, true, 1]))));
}

#[test]
fn an_import_of_a_module_still_evaluating_waits_for_it_unless_it_closes_a_cycle() {
    let reply = command(&[
        (
            "index.ts",
            "const [first, second] = await Promise.all([import(\"./slow.ts\"), import(\"./slow.ts\")]);\nconst pending = import(\"./later.ts\");\nconst other = await import(\"./other.ts\");\nconst late = await pending;\ntx.command(() => [first.ready, second.ready, first === second, other.seen, late.ready]);\n",
        ),
        (
            "slow.ts",
            "await Promise.resolve();\nawait Promise.resolve();\nexport const ready = \"ready\";\n",
        ),
        (
            "later.ts",
            "await Promise.resolve();\nawait Promise.resolve();\nexport const ready = \"later ready\";\n",
        ),
        (
            "other.ts",
            "import { ready } from \"./later.ts\";\nexport const seen = ready;\n",
        ),
    ]);
    assert_eq!(
        reply,
        Ok(Reply::Value(json!([
            "ready",
            "ready",
            true,
            "later ready",
            "later ready"
        ])))
    );
}

#[test]
fn a_cycle_sees_the_partial_module_statically_and_the_finished_one_dynamically() {
    let reply = command(&[
        (
            "index.ts",
            "import { value, read, later } from \"./a.ts\";\ntx.command(async () => [value, read(), await later]);\n",
        ),
        (
            "a.ts",
            "import { reader, eventually } from \"./b.ts\";\nexport const value = \"a\";\nexport const read = (): string => reader();\nexport const later = eventually;\n",
        ),
        (
            "b.ts",
            "import * as a from \"./a.ts\";\nexport const reader = (): string => `read ${a.value}`;\nexport const eventually = import(\"./a.ts\").then((finished) => `later ${finished.value}`);\n",
        ),
    ]);
    assert_eq!(reply, Ok(Reply::Value(json!(["a", "read a", "later a"]))));
    let (started, _) = parity(
        &[
            ("index.ts", "import \"./a.ts\";\ntx.command(() => 1);\n"),
            ("a.ts", "import \"./b.ts\";\nexport const value = 1;\n"),
            (
                "b.ts",
                "const a = await import(\"./a.ts\");\nexport const seen = a.value;\n",
            ),
        ],
        &[],
    );
    assert_eq!(
        started.err().map(|failure| failure.cause),
        Some(Cause::Load)
    );
}

#[test]
fn every_import_of_a_module_that_failed_rejects_with_its_error() {
    let reply = command(&[
        (
            "index.ts",
            "const errors: unknown[] = [];\nfor (const load of [() => import(\"./bad.ts\"), () => import(\"./bad.ts\"), () => import(\"./user.ts\")]) {\n  errors.push(await load().then(() => \"loaded\", (error: unknown) => error));\n}\ntx.command(() => [...errors.map((error) => (error as Error).message ?? error), errors[0] === errors[1], errors[1] === errors[2]]);\n",
        ),
        (
            "bad.ts",
            "export const before = 1;\nthrow new Error(\"bad\");\n",
        ),
        (
            "user.ts",
            "import { before } from \"./bad.ts\";\nexport const used = before;\n",
        ),
    ]);
    assert_eq!(
        reply,
        Ok(Reply::Value(json!(["bad", "bad", "bad", true, true])))
    );
    let concurrent = command(&[
        (
            "index.ts",
            "const outcomes = await Promise.allSettled([import(\"./bad.ts\"), import(\"./bad.ts\")]);\ntx.command(() => outcomes.map((outcome) => outcome.status === \"rejected\" ? (outcome.reason as Error).message : \"loaded\"));\n",
        ),
        (
            "bad.ts",
            "await Promise.resolve();\nthrow new Error(\"bad later\");\n",
        ),
    ]);
    assert_eq!(
        concurrent,
        Ok(Reply::Value(json!(["bad later", "bad later"])))
    );
    let statically = start_failure(&[
        (
            "index.ts",
            "await import(\"./bad.ts\").catch(() => undefined);\nawait import(\"./user.ts\");\n",
        ),
        ("bad.ts", "throw new Error(\"bad\");\n"),
        ("user.ts", "import \"./bad.ts\";\n"),
    ]);
    assert_eq!(statically.cause, Cause::Exception);
    assert_eq!(statically.message, "Error: bad");
}

#[test]
fn load_failures_match_the_desktop() {
    let syntax = start_failure(&[("index.ts", "const answer = ;\n")]);
    assert_eq!(syntax.cause, Cause::Load);
    assert_eq!(syntax.position, Some(position("index.ts", 1, 16)));
    for (specifier, column) in [("lodash", 19), ("@fx/tx/plugin", 19), ("../outside.ts", 19)] {
        let failure = start_failure(&[(
            "index.ts",
            &format!("import {{ x }} from \"{specifier}\";\ntx.command(() => x);\n"),
        )]);
        assert_eq!(failure.cause, Cause::Load, "{specifier}");
        assert_eq!(
            failure.position,
            Some(position("index.ts", 1, column)),
            "{specifier}"
        );
    }
    let language = start_failure(&[
        (
            "index.ts",
            "import \"./data.json\";\ntx.command(() => 1);\n",
        ),
        ("data.json", "{}"),
    ]);
    assert!(language.message.contains("only TypeScript and JavaScript"));
    let thrown = start_failure(&[
        ("index.ts", "import \"./lib.ts\";\ntx.command(() => 1);\n"),
        (
            "lib.ts",
            "const limit = 1;\nif (limit < 2) {\n  throw new RangeError(`too small: ${limit}`);\n}\n",
        ),
    ]);
    assert_eq!(thrown.cause, Cause::Exception);
    assert_eq!(thrown.message, "RangeError: too small: 1");
    assert_eq!(thrown.position, Some(position("lib.ts", 3, 38)));
    let nested = start_failure(&[
        ("index.ts", "import \"./a.ts\";\ntx.command(() => 1);\n"),
        ("a.ts", "import \"./b.ts\";\n"),
        ("b.ts", "export const broken = ;\n"),
    ]);
    assert_eq!(nested.position, Some(position("b.ts", 1, 23)));
}

fn thrown_late(script: &Script) -> String {
    let (before, _) = script
        .text()
        .split_once("new Error(\"late\")")
        .expect("the script throws");
    let before = before.replace("\r\n", "\n");
    let lines: Vec<&str> = before.split(['\n', '\r', '\u{2028}', '\u{2029}']).collect();
    let column = lines.last().map_or(0, |line| line.encode_utf16().count()) + 1;
    json!({ "failure": {
        "cause": "exception",
        "message": "Error: late",
        "stack": format!("Error: late\n    at {SOURCE}:{}:{column}", lines.len()),
    } })
    .to_string()
}

#[test]
fn every_line_end_of_the_language_counts_when_an_error_is_located() {
    for spread in [
        "export const text = `one\u{2028}two\u{2028}three`;",
        "export const text = `one\u{2029}two\u{2029}three`;",
        "\"one\u{2028}two\u{2028}three\";",
        "\"one\u{2029}two\u{2029}three\";",
        "\"one\\\rtwo\\\rthree\";",
        "\"one\\\r\ntwo\\\r\nthree\";",
    ] {
        let same = format!("{spread}\nthrow new Error(\"late\");\n");
        let earlier = format!("{spread}\nimport \"./lib.ts\";\n");
        for (script, place) in [
            (prepared(&[("index.ts", &same)]), position("index.ts", 4, 7)),
            (
                prepared(&[
                    ("index.ts", &earlier),
                    ("lib.ts", "throw new Error(\"late\");\n"),
                ]),
                position("lib.ts", 1, 7),
            ),
        ] {
            assert_eq!(
                script.answer(&thrown_late(&script), SOURCE),
                Answer::Failed(Failure {
                    cause: Cause::Exception,
                    message: String::from("Error: late"),
                    position: Some(place),
                }),
                "{spread:?}"
            );
        }
    }
}

#[test]
fn the_entry_is_checked_before_anything_is_fetched() {
    for entry in ["../escape.ts", "data.json"] {
        assert_eq!(
            on_the_web(&[], entry, Limits::default(), &[]).0,
            on_desktop(&[("data.json", "{}")], entry, Limits::default(), &[]).0,
            "{entry}"
        );
    }
}

#[test]
fn a_missing_file_is_named_with_the_reason_the_deployment_gave() {
    assert_eq!(
        on_the_web(&[], "index.ts", Limits::default(), &[]).0,
        Err(Failure {
            cause: Cause::Load,
            message: format!("cannot load the entry \"index.ts\": {MISSING}"),
            position: None,
        })
    );
    let import = web_failure(&[(
        "index.ts",
        "import \"./gone.ts\";\nimport \"./gone.ts\";\ntx.command(() => 1);\n",
    )]);
    assert_eq!(
        import.message,
        format!("cannot load the import \"./gone.ts\": {MISSING}")
    );
    assert_eq!(import.position, Some(position("index.ts", 1, 8)));
    let twice = web_failure(&[
        (
            "index.ts",
            "import \"./a.ts\";\nimport \"./b.ts\";\ntx.command(() => 1);\n",
        ),
        (
            "a.ts",
            "export const a = await import(\"./gone.ts\").catch(() => 0);\n",
        ),
        ("b.ts", "import \"./gone.ts\";\n"),
    ]);
    assert_eq!(twice.position, Some(position("b.ts", 1, 8)));
    let (_, replies) = on_the_web(
        &[
            (
                "index.ts",
                "import { b } from \"./b.ts\";\nconst a = await import(\"./gone.ts\").then(() => \"loaded\", (error: Error) => error.message);\nconst c = await b;\ntx.command(() => [a, c]);\n",
            ),
            (
                "b.ts",
                "export const b = import(\"./gone.ts\").then(() => \"loaded\", (error: Error) => error.message);\n",
            ),
        ],
        "index.ts",
        ample(),
        &[(Offer::Command, "", json!([]))],
    );
    let refused = format!("cannot load the import \"./gone.ts\": {MISSING}");
    assert_eq!(replies, vec![Ok(Reply::Value(json!([refused, refused])))]);
}

#[test]
fn a_polluted_object_prototype_does_not_turn_a_refused_import_into_a_module() {
    let caught = command(&[
        (
            "index.ts",
            "const proto = Object.prototype as Record<string, unknown>;\nproto.module = \"lib.ts\";\nproto.found = \"lib.ts\";\nconst outcome = await import(\"lodash\").then((module: { value?: number }) => `loaded ${module.value}`, (error: Error) => error.message);\ndelete proto.module;\ndelete proto.found;\ntx.command(() => outcome);\n",
        ),
        ("lib.ts", "export const value = 3;\n"),
    ]);
    assert_eq!(
        caught,
        Ok(Reply::Value(json!(
            "cannot load the import \"lodash\": a plugin imports only files of its own marketplace, by a relative path"
        )))
    );
}

#[test]
fn a_dynamic_import_follows_the_rules_of_a_static_one() {
    let caught = command(&[
        (
            "index.ts",
            "const outcomes: string[] = [];\nfor (const load of [() => import(\"lodash\"), () => import(\"./lib.ts\"), () => import(\"./broken.ts\"), () => import(\"./lib.ts\")]) {\n  outcomes.push(await load().then((module: { value?: number }) => `loaded ${module.value}`, (error: Error) => error.message));\n}\ntx.command(() => outcomes);\n",
        ),
        ("lib.ts", "export const value = 3;\n"),
        (
            "broken.ts",
            "import \"./lib.ts\";\nexport const broken = ;\n",
        ),
    ]);
    let Ok(Reply::Value(outcomes)) = caught else {
        panic!("the command returns the outcomes, not {caught:?}");
    };
    assert_eq!(
        outcomes[0],
        json!(
            "cannot load the import \"lodash\": a plugin imports only files of its own marketplace, by a relative path"
        )
    );
    assert_eq!(outcomes[1], json!("loaded 3"));
    assert_eq!(outcomes[3], json!("loaded 3"));
    let rethrown = start_failure(&[(
        "index.ts",
        "try {\n  await import(\"lodash\");\n} catch (error: unknown) {\n  throw error;\n}\n",
    )]);
    assert_eq!(rethrown.cause, Cause::Load);
    assert_eq!(rethrown.position, None);
    let inner = start_failure(&[
        (
            "index.ts",
            "await import(\"./a.ts\");\ntx.command(() => 1);\n",
        ),
        ("a.ts", "import \"./b.ts\";\nimport \"lodash\";\n"),
        ("b.ts", "await import(\"./c.ts\").then(() => undefined);\n"),
        ("c.ts", "export {};\n"),
    ]);
    assert_eq!(inner.position, Some(position("a.ts", 2, 8)));
}

#[test]
fn an_import_named_at_run_time_is_refused_on_the_web() {
    let failure = web_failure(&[
        (
            "index.ts",
            "const name = \"./lib.ts\";\nawait import(name);\ntx.command(() => 1);\n",
        ),
        ("lib.ts", "export {};\n"),
    ]);
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(
        failure.message,
        "Error: cannot load the import \"./lib.ts\": on the web, a plugin imports only modules it names by a string literal"
    );
}

fn web_command(files: &[(&str, &str)]) -> Result<Reply, Failure> {
    let (offered, mut replies) = on_the_web(
        files,
        "index.ts",
        ample(),
        &[(Offer::Command, "", json!([]))],
    );
    assert!(offered.expect("the plugin starts on the web").command);
    replies.remove(0)
}

fn desktop_command(files: &[(&str, &str)]) -> Result<Reply, Failure> {
    let (offered, mut replies) = on_desktop(
        files,
        "index.ts",
        ample(),
        &[(Offer::Command, "", json!([]))],
    );
    assert!(offered.expect("the plugin starts on the desktop").command);
    replies.remove(0)
}

const COMPUTED: &str = "on the web, a plugin imports only modules it names by a string literal";

#[test]
fn an_import_computed_at_run_time_is_refused_even_when_its_value_was_prefetched() {
    let index = "import \"./lib.ts\";\nawait import(\"./other.ts\");\nconst outcomes: string[] = [];\nfor (const name of [\"./lib.ts\", \"./other.ts\"]) {\n  outcomes.push(await import(name).then((module: { value: number }) => `loaded ${module.value}`, (error: Error) => error.message));\n}\ntx.command(() => outcomes);\n";
    let files = [
        ("index.ts", index),
        ("lib.ts", "export const value = 1;\n"),
        ("other.ts", "export const value = 2;\n"),
    ];
    assert_eq!(
        web_command(&files),
        Ok(Reply::Value(json!([
            format!("cannot load the import \"./lib.ts\": {COMPUTED}"),
            format!("cannot load the import \"./other.ts\": {COMPUTED}"),
        ])))
    );
    assert_eq!(
        desktop_command(&files),
        Ok(Reply::Value(json!(["loaded 1", "loaded 2"])))
    );
}

#[test]
fn an_import_named_by_a_template_without_substitutions_is_a_literal_on_both_targets() {
    let (_, replies) = parity(
        &[
            (
                "index.ts",
                "const module: { value: number } = await import(`./lib.ts`);\ntx.command(() => module.value);\n",
            ),
            ("lib.ts", "export const value = 4;\n"),
        ],
        &[(Offer::Command, "", json!([]))],
    );
    assert_eq!(replies[0], Ok(Reply::Value(json!(4))));
}

#[test]
fn a_computed_import_names_what_it_was_given_however_it_converts() {
    let reply = web_command(&[(
        "index.ts",
        "const outcomes: string[] = [];\nfor (const name of [7, Symbol(\"s\"), { toString: (): string => { throw new Error(\"no\"); } }]) {\n  outcomes.push(await import(name as never).then(() => \"loaded\", (error: Error) => error.message));\n}\ntx.command(() => outcomes);\n",
    )]);
    assert_eq!(
        reply,
        Ok(Reply::Value(json!([
            format!("cannot load the import \"7\": {COMPUTED}"),
            format!("cannot load the import \"Symbol(s)\": {COMPUTED}"),
            format!("cannot load the import \"a value computed at run time\": {COMPUTED}"),
        ])))
    );
}

#[test]
fn the_host_s_module_hooks_are_out_of_a_plugin_s_reach_on_the_web() {
    for hook in [
        "__vite_ssr_import__",
        "__vite_ssr_dynamic_import__",
        "__vite_ssr_exports__",
        "__vite_ssr_exportAll__",
        "__vite_ssr_import_meta__",
        "__vite_ssr_import_0__",
    ] {
        let failure = web_failure(&[
            (
                "index.ts",
                &format!("const found = typeof {hook};\ntx.command(() => found);\n"),
            ),
            ("lib.ts", "export {};\n"),
        ]);
        assert_eq!(failure.cause, Cause::Load, "{hook}");
        assert_eq!(
            failure.message,
            format!("cannot load index.ts: the name {hook} is reserved by the host on the web"),
            "{hook}"
        );
        assert_eq!(
            failure.position,
            Some(position("index.ts", 1, 22)),
            "{hook}"
        );
    }
    let declared = web_failure(&[(
        "index.ts",
        "const __vite_ssr_import__ = 1;\ntx.command(() => __vite_ssr_import__);\n",
    )]);
    assert_eq!(declared.position, Some(position("index.ts", 1, 7)));
    assert_eq!(
        web_command(&[(
            "index.ts",
            "const holder = { __vite_ssr_import__: 1 };\ntx.command(() => holder.__vite_ssr_import__);\n",
        )]),
        Ok(Reply::Value(json!(1)))
    );
}

#[test]
fn a_module_s_arguments_do_not_reach_the_host_s_importers_on_the_web() {
    assert_eq!(
        web_command(&[
            (
                "index.ts",
                "import \"./lib.ts\";\nconst found = typeof arguments === \"undefined\" ? [] : Array.from(arguments as ArrayLike<unknown>, (part) => typeof part);\ntx.command(() => found);\n",
            ),
            ("lib.ts", "export {};\n"),
        ]),
        Ok(Reply::Value(json!([])))
    );
}

#[test]
fn registration_failures_match_the_desktop() {
    let nothing = start_failure(&[("index.ts", "export {};\n")]);
    assert_eq!(nothing.cause, Cause::Registration);
    let twice = start_failure(&[(
        "index.ts",
        "tx.command(() => 1);\ntry { tx.command(() => 2); } catch { }\n",
    )]);
    assert_eq!(twice.cause, Cause::Registration);
    let (offered, replies) = parity(
        &[(
            "index.ts",
            "tx.command(() => { tx.mount({ view: () => [] }); return 1; });\n",
        )],
        &[
            (Offer::Command, "", json!([])),
            (Offer::Command, "", json!([])),
        ],
    );
    assert!(offered.is_ok());
    assert!(replies[0].is_err());
    assert_eq!(replies[1], replies[0]);
}

#[test]
fn thrown_values_are_described_as_on_the_desktop() {
    for source in [
        "throw \"plain text\";\n",
        "throw 42;\n",
        "throw 4.5;\n",
        "throw null;\n",
        "throw undefined;\n",
        "throw true;\n",
        "throw [1];\n",
        "throw {};\n",
        "throw Symbol(\"s\");\n",
        "throw 7n;\n",
        "throw () => 1;\n",
        "throw function named() {};\n",
        "throw Promise.resolve(1);\n",
        "throw new Error();\n",
        "const error = new Error(\"quiet\");\nObject.defineProperty(error, \"name\", { value: 7 });\nthrow error;\n",
        "const error = new Error(\"loud\");\nObject.defineProperty(error, \"message\", { get() { throw new Error(\"no\"); } });\nthrow error;\n",
        "const error = new Error(\"empty\");\nObject.defineProperty(error, \"stack\", { value: null });\nthrow error;\n",
        &format!("throw new Error(\"{}\");\n", "x".repeat(20_000)),
        &format!("throw \"{}\";\n", "y".repeat(20_000)),
    ] {
        start_failure(&[("index.ts", source)]);
    }
}

#[test]
fn asynchronous_results_settle_or_wait_as_on_the_desktop() {
    let calls = [
        (Offer::Command, "", json!([])),
        (Offer::Command, "", json!([])),
        (Offer::Command, "", json!([])),
    ];
    let (_, replies) = parity(
        &[(
            "index.ts",
            "let calls = 0;\ntx.command(async (): Promise<number> => { calls += 1; if (calls === 1) { return 5; } if (calls === 2) { return await new Promise<number>(() => {}); } throw new Error(\"rejected\"); });\n",
        )],
        &calls,
    );
    assert_eq!(replies[0], Ok(Reply::Value(json!(5))));
    assert_eq!(replies[1], Ok(Reply::Waiting));
    assert_eq!(
        replies[2]
            .as_ref()
            .map_err(|failure| failure.message.as_str()),
        Err("Error: rejected")
    );
    let never = start_failure(&[(
        "index.ts",
        "await new Promise<void>(() => {});\ntx.command(() => 1);\n",
    )]);
    assert_eq!(never.cause, Cause::Load);
    let unhandled = start_failure(&[(
        "index.ts",
        "void Promise.reject(new Error(\"ignored\"));\ntx.command(() => 1);\n",
    )]);
    assert_eq!(unhandled.message, "Error: ignored");
    let late = command(&[(
        "index.ts",
        "tx.command(() => { void Promise.reject(new Error(\"stray\")); return 1; });\n",
    )]);
    assert_eq!(
        late.map_err(|failure| failure.message),
        Err(String::from("Error: stray"))
    );
    assert_eq!(
        command(&[(
            "index.ts",
            "const late = Promise.reject(new Error(\"later\"));\nlet seen = \"\";\nlate.catch((error: unknown) => { seen = String(error); });\nawait Promise.resolve();\ntx.command(() => seen);\n",
        )]),
        Ok(Reply::Value(json!("Error: later")))
    );
    let thrown = command(&[(
        "index.ts",
        "tx.command(() => { throw new TypeError(\"sync\"); });\n",
    )]);
    assert_eq!(
        thrown.map_err(|failure| failure.position),
        Err(Some(position("index.ts", 1, 30)))
    );
}

#[test]
fn a_rejection_left_unhandled_while_a_reply_is_copied_fails_the_plugin_as_on_the_desktop() {
    let (started, replies) = parity(
        &[(
            "index.ts",
            "tx.mount({ view: () => ({ type: \"text\", get text() { void Promise.reject(new Error(\"copied view\")); return \"shown\"; } }) });\n",
        )],
        &[
            (Offer::Screen, "view", json!([80, 24])),
            (Offer::Screen, "view", json!([80, 24])),
        ],
    );
    assert!(started.is_ok(), "{started:?}");
    for reply in replies {
        assert_eq!(
            reply.map_err(|failure| failure.message),
            Err(String::from("Error: copied view"))
        );
    }
    let result = command(&[(
        "index.ts",
        "tx.command(() => ({ get value() { void Promise.reject(new Error(\"copied result\")); return 1; } }));\n",
    )]);
    assert_eq!(
        result.map_err(|failure| failure.message),
        Err(String::from("Error: copied result"))
    );
    let impure = command(&[(
        "index.ts",
        "tx.command(() => ({ get value() { void Promise.reject(new Error(\"copied impurity\")); return () => 1; } }));\n",
    )]);
    assert_eq!(
        impure.map_err(|failure| failure.message),
        Err(String::from("Error: copied impurity"))
    );
    let awaited = command(&[(
        "index.ts",
        "tx.command(async () => { await Promise.resolve(); return { get value() { void Promise.reject(new Error(\"copied later\")); return 1; } }; });\n",
    )]);
    assert_eq!(
        awaited.map_err(|failure| failure.message),
        Err(String::from("Error: copied later"))
    );
}

#[test]
fn a_rejection_left_unhandled_while_a_failure_is_described_changes_nothing_as_on_the_desktop() {
    let (_, replies) = parity(
        &[(
            "index.ts",
            "tx.command(() => {\n  const error = new Error(\"plain\");\n  Object.defineProperty(error, \"message\", { get() { void Promise.reject(new Error(\"described\")); return \"thrown anyway\"; } });\n  throw error;\n});\n",
        )],
        &[
            (Offer::Command, "", json!([])),
            (Offer::Command, "", json!([])),
        ],
    );
    for reply in replies {
        assert_eq!(
            reply.map_err(|failure| failure.message),
            Err(String::from("Error: thrown anyway"))
        );
    }
    let starting = start_failure(&[(
        "index.ts",
        "const error = new Error(\"plain\");\nObject.defineProperty(error, \"message\", { get() { void Promise.reject(new Error(\"described\")); return \"thrown while starting\"; } });\nthrow error;\n",
    )]);
    assert_eq!(starting.message, "Error: thrown while starting");
    let screen = parity(
        &[(
            "index.ts",
            "tx.mount({ get view() { void Promise.reject(new Error(\"mounted\")); return () => ({ type: \"text\", text: \"shown\" }); } });\n",
        )],
        &[(Offer::Screen, "view", json!([80, 24]))],
    );
    assert_eq!(
        screen.0.map_err(|failure| failure.message),
        Err(String::from("Error: mounted"))
    );
}

#[test]
fn results_cross_as_plain_data_as_on_the_desktop() {
    for result in [
        "({ a: [1, \"two\", null, true], b: { c: 1.5 } })",
        "new Map()",
        "({ deep: { fn: () => 1 } })",
        "undefined",
        "\"x\".repeat(5_000_000)",
    ] {
        command(&[("index.ts", &format!("tx.command(() => {result});\n"))]).ok();
    }
    let (_, replies) = parity(
        &[("index.ts", "tx.command(() => new Map());\n")],
        &[
            (Offer::Command, "", json!([])),
            (Offer::Command, "", json!([])),
        ],
    );
    assert_eq!(replies[1], replies[0]);
    assert!(replies[0].is_err());
}

#[test]
fn a_run_past_the_time_bound_is_stopped_as_on_the_desktop() {
    let (_, replies) = parity_within(
        &[("index.ts", "tx.command(() => { for (;;) {} });\n")],
        Limits::default(),
        &[(Offer::Command, "", json!([]))],
    );
    assert_eq!(
        replies[0].as_ref().map_err(|failure| failure.cause),
        Err(Cause::Time)
    );
    let start = parity_within(&[("index.ts", "for (;;) {}\n")], Limits::default(), &[]).0;
    assert_eq!(start.map_err(|failure| failure.cause), Err(Cause::Time));
}

#[test]
fn the_time_a_worker_takes_to_start_is_not_charged_to_the_time_bound() {
    let limits = Limits::default();
    let slow = limits.time + Duration::from_millis(200);
    let setup = &format!(
        "const Pair = globalThis.MessageChannel; globalThis.MessageChannel = class {{ constructor() {{ const end = Date.now() + {}; while (Date.now() < end) {{}} return new Pair(); }} }};",
        slow.as_millis()
    );
    let script = prepared(&[("index.ts", "tx.command(() => 1);\n")]);
    let mut page = Page::boot(script, limits, setup).expect("the plugin starts");
    assert_eq!(
        page.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(1)))
    );
    let script = prepared(&[("index.ts", "for (;;) {}\n")]);
    let failure = Page::boot(script, limits, setup)
        .err()
        .map(|failure| failure.cause);
    assert_eq!(failure, Some(Cause::Time));
}

fn spawned(source: &str, limits: Limits, setup: &str) -> Result<Page, Failure> {
    Page::spawned(
        prepared(&[("index.ts", source)]),
        limits,
        setup,
        Gate::new(Grant::default(), Target::Web),
    )
}

#[test]
fn the_entry_module_waits_for_the_page_to_begin_and_a_late_beginning_is_not_charged() {
    let limits = Limits::default();
    let mut page = spawned(
        "tx.fetch({ url: \"https://example.com/\" }).catch(() => undefined);\ntx.command(() => 1);\n",
        limits,
        "",
    )
    .expect("the worker reports ready");
    assert_eq!(page.asked, []);
    std::thread::sleep(limits.time + Duration::from_millis(200));
    page.begun().expect("the plugin starts");
    assert_eq!(page.asked.len(), 1);
    assert_eq!(page.asked[0].kind, "fetch");
    assert_eq!(
        page.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(1)))
    );
}

#[test]
fn a_second_beginning_is_ignored() {
    let mut page = Page::start(
        &[(
            "index.ts",
            "let runs = 0;\nruns += 1;\ntx.command(() => runs);\n",
        )],
        "index.ts",
        ample(),
    )
    .expect("the plugin starts");
    assert_eq!(page.unanswered(&Script::beginning()), Vec::<Posted>::new());
    assert_eq!(
        page.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(1)))
    );
    assert_eq!(page.unanswered(&Script::beginning()), Vec::<Posted>::new());
    assert_eq!(
        page.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(1)))
    );
}

#[test]
fn a_worker_that_fails_to_boot_fails_the_start_with_its_reason() {
    let failure = spawned(
        "tx.command(() => 1);\n",
        Limits::default(),
        "globalThis.MessageChannel = class { constructor() { throw new Error(\"no channel\"); } };",
    )
    .err()
    .expect("the plugin does not start");
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        "the plugin's worker could not start: no channel"
    );
}

#[test]
fn a_worker_that_never_reports_fails_at_the_start_up_watchdog() {
    let failure = spawned(
        "tx.command(() => 1);\n",
        Limits::default(),
        "globalThis.postMessage = () => undefined;",
    )
    .err()
    .expect("the plugin does not start");
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        "the plugin's worker did not start within 30000 ms"
    );
}

#[test]
fn the_names_the_worker_script_declares_around_the_modules_are_beyond_plugin_code() {
    let (_, replies) = parity(
        &[(
            "index.ts",
            "const g = globalThis as Record<string, unknown>;\nconst names = [\"post\", \"hosts\", \"host\", \"units\", \"settings\"];\nconst seen = [typeof post, typeof hosts, typeof host, typeof units, typeof settings, ...names.map((name) => typeof g[name])];\nlet called = \"refused\";\ntry {\n  post(\"{\\\"ready\\\":true}\");\n  called = \"reached\";\n} catch (error) {\n  called = String(error).split(\" \")[0];\n}\ntx.command(() => [...seen, called]);\n",
        )],
        &[(Offer::Command, "", json!([]))],
    );
    assert_eq!(
        replies[0],
        Ok(Reply::Value(json!([
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "ReferenceError:"
        ])))
    );
}

#[test]
fn the_worker_leaves_the_plugin_only_the_language() {
    let (_, replies) = parity(
        &[(
            "index.ts",
            "const names = Object.getOwnPropertyNames(globalThis).filter((name) => ![\"Intl\", \"WebAssembly\", \"Float16Array\", \"Iterator\", \"SuppressedError\", \"DisposableStack\", \"AsyncDisposableStack\", \"escape\", \"unescape\"].includes(name)).sort();\ntx.command(() => names);\n",
        )],
        &[(Offer::Command, "", json!([]))],
    );
    let Ok(Reply::Value(Value::Array(names))) = &replies[0] else {
        panic!("the names are listed");
    };
    for absent in [
        "send",
        "parseUrl",
        "URL",
        "postMessage",
        "MessageChannel",
        "onmessage",
        "console",
    ] {
        assert!(!names.contains(&json!(absent)), "{absent}");
    }
}

#[test]
fn a_constant_the_browser_will_not_let_go_is_left_in_place() {
    let script = prepared(&[(
        "index.ts",
        "tx.command(() => [typeof TEMPORARY, Object.getOwnPropertyNames(globalThis).includes(\"PERSISTENT\")]);\n",
    )]);
    let setup = "for (const [name, value] of [[\"TEMPORARY\", 0], [\"PERSISTENT\", 1]]) { Object.defineProperty(globalThis, name, { value, enumerable: true }); }";
    let mut page = Page::boot(script, ample(), setup).expect("the plugin starts");
    assert_eq!(
        page.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(["number", true])))
    );
}

#[test]
fn a_facility_the_browser_will_not_let_go_stops_the_plugin_from_starting() {
    for setup in [
        "Object.defineProperty(globalThis, \"held\", { value: () => 1 });",
        "Object.defineProperty(globalThis, \"held\", { value: {} });",
        "Object.defineProperty(globalThis, \"held\", { get: () => 1 });",
        "Object.defineProperty(globalThis, \"held\", { value: 1, writable: true });",
    ] {
        let script = prepared(&[("index.ts", "tx.command(() => 1);\n")]);
        let failure = Page::boot(script, Limits::default(), setup)
            .err()
            .expect("the plugin does not start");
        assert_eq!(failure.cause, Cause::Load, "{setup}");
        assert_eq!(
            failure.message, "the plugin's worker cannot remove held before the plugin runs",
            "{setup}"
        );
    }
}

fn chain() -> Vec<(String, String)> {
    let names: Vec<String> = "abcdefghijklmnopqrs"
        .chars()
        .map(|letter| format!("{letter}.ts"))
        .collect();
    let mut sources = vec![(
        String::from("index.ts"),
        String::from("import \"./a.ts\";\n"),
    )];
    for pair in names.windows(2) {
        sources.push((pair[0].clone(), format!("import \"./{}\";\n", pair[1])));
    }
    sources
}

const TINY: Limits = Limits {
    time: Duration::from_secs(1),
    memory: 320,
};

#[test]
fn each_module_is_read_only_up_to_what_the_budget_has_left() {
    let recorded = Recorded {
        files: Files(chain().into_iter().collect()),
        asked: RefCell::default(),
    };
    let refused = block_on(Script::prepare(
        &recorded,
        "index.ts",
        VERSION,
        TINY,
        &Value::Null,
    ))
    .err()
    .expect("the chain outgrows the budget");
    assert_eq!(
        refused.message,
        "cannot read r.ts: the modules of one plugin are at most 320 bytes together, the memory bound"
    );
    let asked = recorded.asked.into_inner();
    assert_eq!(asked.len(), 19);
    assert_eq!(asked[0], (String::from("index.ts"), 20));
    assert_eq!(asked[17], (String::from("q.ts"), 20));
    assert_eq!(asked[18], (String::from("r.ts"), 14));
}

#[test]
fn a_body_over_the_limit_or_not_in_utf8_is_refused() {
    let over = block_on(Script::prepare(
        &Sent(Ok(Body::Over)),
        "index.ts",
        VERSION,
        Limits::default(),
        &Value::Null,
    ))
    .err()
    .expect("the entry is refused");
    assert_eq!(
        over.message,
        "cannot read index.ts: a module is at most 4194304 bytes, a sixteenth of the memory bound"
    );
    let garbled = block_on(Script::prepare(
        &Sent(Ok(Body::Within(vec![0xff, 0xfe]))),
        "index.ts",
        VERSION,
        Limits::default(),
        &Value::Null,
    ))
    .err()
    .expect("the entry is refused");
    assert_eq!(
        garbled.message,
        "cannot read index.ts: stream did not contain valid UTF-8"
    );
}

#[test]
fn a_plugin_s_own_memory_bound_sets_its_module_and_result_bounds_on_the_web() {
    let limits = Limits::default().of(&Grant {
        memory: Some(128 * 1024 * 1024),
        ..Grant::default()
    });
    assert_eq!(limits.memory, 128 * 1024 * 1024);
    assert_eq!(Limits::default().of(&Grant::default()), Limits::default());
    let over = block_on(Script::prepare(
        &Sent(Ok(Body::Over)),
        "index.ts",
        VERSION,
        limits,
        &Value::Null,
    ))
    .err()
    .expect("the entry is refused");
    assert_eq!(
        over.message,
        "cannot read index.ts: a module is at most 8388608 bytes, a sixteenth of the memory bound"
    );
    let files = Files(HashMap::from([(
        String::from("index.ts"),
        String::from("tx.command(() => 1);\n"),
    )]));
    let script = block_on(Script::prepare(
        &files,
        "index.ts",
        VERSION,
        limits,
        &Value::Null,
    ))
    .expect("the script is prepared");
    assert!(
        script.text().contains(r#"\"limit\":8388608"#),
        "the worker's result limit is a sixteenth of the plugin's memory"
    );
    let within = format!(r#"{{"reply":"{}"}}"#, "z".repeat(4 * 1024 * 1024 + 1));
    assert_eq!(
        script.answer(&within, SOURCE),
        Answer::Reply(Reply::Value(json!("z".repeat(4 * 1024 * 1024 + 1))))
    );
    let oversized = format!(r#"{{"reply":"{}"}}"#, "z".repeat(8 * 1024 * 1024 + 1));
    assert_eq!(
        script.answer(&oversized, SOURCE),
        Answer::Failed(Failure {
            cause: Cause::Exception,
            message: String::from(
                "the plugin returned more than 8388608 bytes of data, a sixteenth of the memory bound"
            ),
            position: None,
        })
    );
}

#[test]
fn the_module_budget_applies_on_the_web() {
    let limits = Limits {
        memory: 16 * 1024,
        ..ample()
    };
    let large = format!("export const padding = \"{}\";\n", "p".repeat(2_000));
    let failure = on_the_web(&[("index.ts", &large)], "index.ts", limits, &[]).0;
    assert_eq!(
        failure.map_err(|failure| failure.message),
        Err(String::from(
            "cannot read index.ts: a module is at most 1024 bytes, a sixteenth of the memory bound"
        ))
    );
    let small = "export const padding = 1;\n";
    let lazily = on_the_web(
        &[
            (
                "index.ts",
                "import \"./other.ts\";\nconst outcome = await import(\"./large.ts\").then(() => \"loaded\", (error: Error) => error.message);\nconst again = await import(\"./large.ts\").then(() => \"loaded\", (error: Error) => error.message);\ntx.command(() => [outcome, again]);\n",
            ),
            ("large.ts", &large),
            ("small.ts", small),
            (
                "other.ts",
                "export const other = await import(\"./large.ts\").catch(() => 0);\n",
            ),
        ],
        "index.ts",
        limits,
        &[(Offer::Command, "", json!([]))],
    );
    assert_eq!(
        lazily.1,
        vec![Ok(Reply::Value(json!([
            "cannot read large.ts: a module is at most 1024 bytes, a sixteenth of the memory bound",
            "cannot read large.ts: a module is at most 1024 bytes, a sixteenth of the memory bound"
        ])))]
    );
}

#[test]
fn a_pending_or_unchanged_reply_to_a_request_for_dialogs_is_not_understood() {
    for reply in [Reply::Waiting, Reply::Unchanged] {
        assert_eq!(
            Script::requested(reply),
            Err(Failure {
                cause: Cause::Exception,
                message: String::from(
                    "the plugin's worker sent a message the host does not understand"
                ),
                position: None,
            })
        );
    }
}

const FROZEN: &str = r#"const frozen = <T>(value: T): T => {
  if (typeof value === "object" && value !== null) {
    for (const held of Object.values(value)) { frozen(held); }
    Object.freeze(value);
  }
  return value;
};
"#;

fn viewed(source: &str) -> Vec<Result<Reply, Failure>> {
    let source = format!("{FROZEN}{source}");
    let view: Call<'_> = (Offer::Screen, "view", json!([{ "columns": 60, "rows": 8 }]));
    let (offered, replies) = parity(
        &[("index.ts", &source)],
        &[view.clone(), view.clone(), view],
    );
    assert!(offered.expect("the plugin starts").screen);
    replies
}

fn line(text: &str) -> Reply {
    Reply::Value(json!({ "type": "text", "text": text }))
}

#[test]
fn the_same_object_frozen_throughout_is_unchanged_the_next_time_view_returns_it() {
    let tree = "const kept = frozen({ type: \"col\", gap: undefined, children: [{ type: \"text\", text: \"a\" }] });\n";
    let read = Ok(Reply::Value(
        json!({ "type": "col", "children": [{ "type": "text", "text": "a" }] }),
    ));
    for view in [
        "() => kept",
        "() => Promise.resolve(kept)",
        "async () => { await 0; return kept; }",
    ] {
        assert_eq!(
            viewed(&format!("{tree}tx.mount({{ view: {view} }});\n")),
            [read.clone(), Ok(Reply::Unchanged), Ok(Reply::Unchanged)],
            "{view}"
        );
    }
}

#[test]
fn an_object_that_could_have_changed_is_read_each_time_view_returns_it() {
    let sources = [
        "const kept = { type: \"text\", text: \"a\" };",
        "const kept = Object.freeze({ type: \"col\", children: [frozen({ type: \"text\", text: \"a\" })] });",
        "const kept = Object.freeze({ type: \"col\", children: Object.freeze([{ type: \"text\", text: \"a\" }]) });",
        "const kept = { type: \"col\", children: frozen([{ type: \"text\", text: \"a\" }]) };",
        "const kept = Object.freeze({ type: \"col\", children: Object.freeze([frozen({ type: \"text\", text: \"a\" }), , ]) });",
        "const kept = undefined;",
    ];
    for source in sources {
        let replies = viewed(&format!("{source}\ntx.mount({{ view: () => kept }});\n"));
        assert!(matches!(replies[0], Ok(Reply::Value(_))), "{source}");
        assert_eq!(
            replies[1..],
            [replies[0].clone(), replies[0].clone()],
            "{source}"
        );
    }
}

#[test]
fn an_accessor_in_a_frozen_object_or_array_is_read_each_time() {
    let read = [Ok(line("read 1")), Ok(line("read 2")), Ok(line("read 3"))];
    let member = "let reads = 0;\nconst kept = Object.freeze({ type: \"text\", get text() { reads += 1; return `read ${reads}`; } });\ntx.mount({ view: () => kept });\n";
    assert_eq!(viewed(member), read);
    let element = "let reads = 0;\nconst children = [];\nObject.defineProperty(children, 0, { enumerable: true, get: () => { reads += 1; return frozen({ type: \"text\", text: `read ${reads}` }); } });\nconst kept = Object.freeze({ type: \"col\", children: Object.freeze(children) });\ntx.mount({ view: () => kept });\n";
    assert_eq!(
        viewed(element),
        read.map(|reply| {
            reply.map(|reply| match reply {
                Reply::Value(node) => Reply::Value(json!({ "type": "col", "children": [node] })),
                other => other,
            })
        })
    );
}

#[test]
fn a_proxy_whose_trap_throws_only_when_asked_whether_it_is_frozen_is_read_each_time() {
    let extensible = "const kept = new Proxy(frozen({ type: \"text\", text: \"a\" }), { isExtensible: () => { throw new Error(\"extensible\"); } });\ntx.mount({ view: () => kept });\n";
    let descriptor = "let reading = false;\nconst kept = new Proxy(frozen({ type: \"text\", text: \"a\" }), {\n  get: (held, name) => { reading ||= name === \"type\"; return Reflect.get(held, name); },\n  getOwnPropertyDescriptor: (held, name) => { if (reading) { throw new Error(\"descriptor\"); } return Reflect.getOwnPropertyDescriptor(held, name); },\n});\ntx.mount({ view: () => { reading = false; return kept; } });\n";
    for source in [extensible, descriptor] {
        assert_eq!(
            viewed(source),
            [Ok(line("a")), Ok(line("a")), Ok(line("a"))],
            "{source}"
        );
    }
}

#[test]
fn a_proxy_that_reports_itself_frozen_is_unchanged_even_once_it_is_revoked() {
    let source = "let views = 0;\nconst kept = Proxy.revocable(frozen({ type: \"text\", text: \"a\" }), {});\ntx.mount({ view: () => { views += 1; if (views === 2) { kept.revoke(); } return kept.proxy; } });\n";
    assert_eq!(
        viewed(source),
        [Ok(line("a")), Ok(Reply::Unchanged), Ok(Reply::Unchanged)]
    );
}

#[test]
fn an_object_changed_and_then_frozen_between_two_views_is_read_once_more() {
    let source = "let views = 0;\nconst kept = { type: \"text\", text: \"a\" };\ntx.mount({ view: () => { views += 1; if (views === 2) { kept.text = \"b\"; Object.freeze(kept); } return kept; } });\n";
    assert_eq!(
        viewed(source),
        [Ok(line("a")), Ok(line("b")), Ok(Reply::Unchanged)]
    );
}

#[test]
fn an_equal_object_that_is_not_the_same_is_read_and_replaces_the_one_remembered() {
    let equal = "tx.mount({ view: () => frozen({ type: \"text\", text: \"a\" }) });\n";
    assert_eq!(viewed(equal), [Ok(line("a")), Ok(line("a")), Ok(line("a"))]);
    let between = "let views = 0;\nconst kept = frozen({ type: \"text\", text: \"a\" });\ntx.mount({ view: () => { views += 1; return views === 2 ? { type: \"text\", text: \"b\" } : kept; } });\n";
    assert_eq!(
        viewed(between),
        [Ok(line("a")), Ok(line("b")), Ok(line("a"))]
    );
}

#[test]
fn a_rejection_nothing_handles_fails_an_unchanged_view_too() {
    let source = "let views = 0;\nconst kept = frozen({ type: \"text\", text: \"a\" });\ntx.mount({ view: () => { views += 1; if (views === 2) { void Promise.reject(new Error(\"dropped\")); } return kept; } });\n";
    let replies = viewed(source);
    assert_eq!(replies[0], Ok(line("a")));
    assert_eq!(
        replies[1].clone().map_err(|failure| failure.cause),
        Err(Cause::Exception)
    );
}

#[test]
fn only_what_the_screen_s_view_returned_is_compared_with_the_last_description() {
    let source = format!(
        "{FROZEN}const kept = frozen({{ type: \"text\", text: \"a\" }});\ntx.mount({{ view: () => kept }});\ntx.command(() => kept);\n"
    );
    let view: Call<'_> = (Offer::Screen, "view", json!([{ "columns": 60, "rows": 8 }]));
    let command: Call<'_> = (Offer::Command, "", json!([]));
    let (_, replies) = parity(
        &[("index.ts", &source)],
        &[view.clone(), command.clone(), command, view],
    );
    assert_eq!(
        replies,
        [
            Ok(line("a")),
            Ok(line("a")),
            Ok(line("a")),
            Ok(Reply::Unchanged)
        ]
    );
}

#[test]
fn the_page_reads_only_messages_it_understands() {
    let script = prepared(&[("index.ts", "tx.command(() => 1);\n")]);
    let not_understood = Answer::Failed(Failure {
        cause: Cause::Exception,
        message: String::from("the plugin's worker sent a message the host does not understand"),
        position: None,
    });
    for message in [
        "",
        "[]",
        "{}",
        r#"{"started":{"screen":true,"command":false},"reply":1}"#,
        r#"{"started":{"screen":true}}"#,
        r#"{"started":{"screen":1,"command":true,"provider":false}}"#,
        r#"{"started":{"screen":true,"command":false}}"#,
        r#"{"started":{"screen":true,"command":false,"provider":false}}"#,
        r#"{"started":{"screen":true,"command":false,"provider":false,"stopping":0}}"#,
        r#"{"waiting":false}"#,
        r#"{"unchanged":false}"#,
        r#"{"unchanged":1}"#,
        r#"{"failure":{"refused":0}}"#,
        r#"{"failure":{"refused":-1}}"#,
        r#"{"failure":{"cause":"time","message":"x","stack":null}}"#,
        r#"{"failure":{"cause":"load","message":1,"stack":null}}"#,
        r#"{"failure":{"cause":"load","message":"x","stack":1}}"#,
        r#"{"failure":{"cause":"load","message":"x"}}"#,
        r#"{"failure":{"message":"x","stack":null}}"#,
        r#"{"other":1}"#,
    ] {
        assert_eq!(script.answer(message, SOURCE), not_understood, "{message}");
    }
    assert_eq!(
        script.answer(
            r#"{"started":{"screen":false,"command":false,"provider":false,"stopping":true}}"#,
            SOURCE
        ),
        Answer::Failed(Failure {
            cause: Cause::Registration,
            message: String::from(
                "the plugin offers nothing: its entry module must call tx.mount, tx.command or tx.provide"
            ),
            position: None,
        })
    );
    let oversized = format!(r#"{{"reply":"{}"}}"#, "z".repeat(4 * 1024 * 1024));
    assert_eq!(
        script.answer(&oversized, SOURCE),
        Answer::Failed(Failure {
            cause: Cause::Exception,
            message: String::from(
                "the plugin returned more than 4194304 bytes of data, a sixteenth of the memory bound"
            ),
            position: None,
        })
    );
    let long = format!(
        r#"{{"failure":{{"cause":"exception","message":"{}","stack":"at elsewhere:1:1\nat {SOURCE}:99999:1"}}}}"#,
        "m".repeat(70_000)
    );
    let Answer::Failed(failure) = script.answer(&long, SOURCE) else {
        panic!("a failure is read");
    };
    assert!(failure.message.ends_with(" [truncated]"));
    assert_eq!(failure.position, None);
    assert_eq!(
        Script::crashed("SyntaxError: unexpected token"),
        Failure {
            cause: Cause::Load,
            message: String::from("the plugin's worker stopped: SyntaxError: unexpected token"),
            position: None,
        }
    );
}

#[test]
fn the_script_names_its_modules_and_its_requests() {
    let script = prepared(&[
        ("index.ts", "import \"./lib/a.ts\";\ntx.command(() => 1);\n"),
        ("lib/a.ts", "export {};\n"),
    ]);
    assert_eq!(script.modules(), vec!["index.ts", "lib/a.ts"]);
    assert!(script.text().starts_with("\"use strict\";\n"));
    assert_eq!(
        Script::request(Offer::Screen, "view", &[json!(80), json!(24)], &json!({})),
        r#"["screen","view",[80,24],{}]"#
    );
    assert_eq!(
        Script::request(Offer::Command, "", &[], &Value::Null),
        r#"["command","",[],null]"#
    );
}

const ASKING: &str = r#"
const inputs: Record<string, () => unknown> = {
  getter: () => ({ get url(): string { throw new Error("getter"); }, get program(): string { throw new Error("getter"); } }),
  trap: () => new Proxy({}, { get: () => { throw new Error("trap"); }, ownKeys: () => { throw new Error("trap"); }, getPrototypeOf: () => { throw new Error("trap"); } }),
  revoked: () => { const made = Proxy.revocable({}, {}); made.revoke(); return made.proxy; },
  number: () => 5,
};
const probes: Record<string, (input: any) => Promise<unknown>> = {
  read: (input) => tx.storage.read(input),
  remove: (input) => tx.storage.remove(input),
  list: (input) => tx.storage.list(input),
  key: (input) => tx.storage.write(input, 1),
  write: (input) => tx.storage.write("kept", [input, () => 1]),
  fetch: (input) => tx.fetch(input),
  headers: (input) => tx.fetch({ url: "https://api.example.com/", headers: input }),
  body: (input) => tx.fetch({ url: "https://api.example.com/", body: input }),
  exec: (input) => tx.exec(input),
  args: (input) => tx.exec({ program: "printf", args: input }),
  spawn: (input) => tx.spawn(input),
};
const hostile = (): Promise<unknown> => {
  const outcomes: Record<string, string> = {};
  const settling: Promise<void>[] = [];
  for (const probe of Object.keys(probes)) {
    for (const input of Object.keys(inputs)) {
      const name = `${probe} ${input}`;
      try {
        settling.push(probes[probe](inputs[input]()).then(
          () => { outcomes[name] = "resolved"; },
          (error) => { outcomes[name] = error.name === "Error" ? `rejected ${error.message}` : `rejected ${error.name}`; },
        ));
      } catch (error) {
        outcomes[name] = `thrown ${(error as Error).message}`;
      }
    }
  }
  return Promise.all(settling).then(() => outcomes);
};
class Lying extends Uint8Array {
  [Symbol.iterator]() { return [7][Symbol.iterator](); }
  get length() { return 1; }
  get [Symbol.toStringTag]() { return "Lying"; }
}
let held: Uint8Array | undefined;
const sized = (size: number): Uint8Array => {
  held = undefined;
  const data = new Uint8Array(size);
  for (let index = 0; index < 251 && index < size; index += 1) data[index] = index;
  for (let filled = 251; filled < size; filled *= 2) data.copyWithin(filled, 0, filled);
  held = data;
  return data;
};
const shaped = (given: any): Uint8Array | undefined => {
  if (given.size !== undefined) return sized(given.size);
  if (given.shape === "view") return new Uint8Array(new Uint8Array([9, 9, 1, 2, 3, 9]).buffer, 2, 3);
  if (given.shape === "detached") {
    const buffer = new ArrayBuffer(3);
    const view = new Uint8Array(buffer);
    (buffer as any).transfer();
    return view;
  }
  if (given.shape === "shared") {
    const data = new Uint8Array(new SharedArrayBuffer(3));
    data.set([1, 2, 3]);
    return data;
  }
  if (given.shape === "sharedView") {
    const data = new Uint8Array(new SharedArrayBuffer(6), 2, 3);
    new Uint8Array(data.buffer).set([9, 9, 1, 2, 3, 9]);
    return data;
  }
  if (given.shape === "forged") return Object.create(Uint8Array.prototype);
  if (given.shape === "iterated") return Object.defineProperty(Object.create(Uint8Array.prototype), Symbol.iterator, { value: () => [7][Symbol.iterator]() });
  if (given.shape === "reprototyped") return Object.setPrototypeOf(new Uint8Array([1, 2, 3]), null);
  if (given.binary) return new (given.lying ? Lying : Uint8Array)(given.binary);
  return undefined;
};
const sent = (given: any, key: string, call: (request: any) => Promise<any>): Promise<any> => {
  const bytes = shaped(given);
  const request = bytes === undefined ? given : { ...given, [key]: bytes };
  if (given.touched !== undefined) request.args = Object.defineProperty([...given.args ?? []], "toJSON", { value: () => { (bytes as Uint8Array).fill(given.touched); return given.args ?? []; } });
  const asked = call(request);
  if (given.mutated) (bytes as Uint8Array).fill(0);
  return asked;
};
let result: unknown = null;
const act = (order: any): Promise<unknown> => {
  if (order.fetch) {
    return sent(order.fetch, "body", tx.fetch).then((response) => ({
      status: response.status,
      headers: response.headers,
      text: response.text,
      bytes: response.bytes === undefined ? null : Array.from(response.bytes),
    }));
  }
  if (order.exec) return sent(order.exec, "stdin", tx.exec);
  if (order.play) {
    const data = shaped(order.play);
    const touched = order.play.touched;
    const asked = tx.audio.play({ format: "pcm", encoding: "s16le", get rate() { if (touched !== undefined) (data as Uint8Array).fill(touched); return 8000; }, channels: 1, data } as AudioRequest);
    if (order.play.mutated) (data as Uint8Array).fill(0);
    return asked;
  }
  if (order.write) return tx.audio.play({ format: "wav" }).then((played) => sent(order.write, "data", (request) => played.write(request.data)));
  if (order.spawn) return tx.spawn(order.spawn);
  if (order.after) return tx.fetch(order.after).then(() => act(order.next));
  if (order.held) return Promise.resolve(held === undefined ? null : { length: held.length, buffer: held.buffer.byteLength, last: held[held.length - 1] });
  if (order.storage) return tx.storage.read("key");
  if (order.hostile) return hostile();
  if (order.store) {
    const [member, ...given] = order.store;
    return (tx.storage as any)[member](...given).then((value: unknown) => value === undefined ? { absent: true } : { value });
  }
  if (order.cyclic) {
    const value: Record<string, unknown> = {};
    value.self = value;
    return tx.storage.write("key", value);
  }
  if (order.lost) return tx.storage.write("key", { lost: undefined });
  if (order.unpaired) {
    const value = { list: ["\udc00x", { "\ud83d": "z\ud800" }], pair: "\ud83d\ude00" };
    return tx.storage.write("k", value)
      .then(() => tx.storage.read("k"))
      .then((back: any) => ({
        same: JSON.stringify(back) === JSON.stringify(value),
        unit: back.list[0].charCodeAt(0),
        named: Object.keys(back.list[1])[0].charCodeAt(0),
      }));
  }
  if (order.lone) {
    const lone = "a\ud800";
    const calls: Record<string, () => Promise<unknown>> = {
      read: () => tx.storage.read(lone),
      write: () => tx.storage.write(lone, 1),
      remove: () => tx.storage.remove(lone),
      list: () => tx.storage.list(lone),
    };
    return calls[order.lone]();
  }
  if (order.listed !== undefined) {
    const listing = order.listed === true ? tx.storage.list() : tx.storage.list(order.listed);
    return listing.then((keys) => ({ keys, frozen: Object.isFrozen(keys) }));
  }
  if (order.listen) return tx.listen({ address: order.listen, answer: () => ({}) }).catch((error: Error) => { throw new Error(`${error.name}: ${error.message}`); });
  if (order.installed) return tx.marketplaces.list();
  if (order.file) return tx.marketplaces.read(order.file);
  if (order.module) return tx.marketplaces.module(order.module);
  if (order.update) return tx.marketplaces.update(order.update);
  if (order.list) return tx.plugins.list().then((listed) => ({ listed, frozen: Object.isFrozen(listed) }));
  if (order.clip !== undefined) return new Promise((resolve) => { tx.clipboard.write(order.clip); resolve("written"); });
  if (order.open !== undefined) return new Promise((resolve) => { tx.plugins.open(order.open); resolve("opened"); });
  return Promise.resolve(null);
};
const viewing: string[] = [];
tx.mount({
  view: () => {
    for (const attempt of viewing) {
      try { tx.clipboard.write(attempt); } catch (error) { result = { error: (error as Error).message }; }
    }
    viewing.length = 0;
    return { type: "text", text: JSON.stringify(result) };
  },
  key: (key: { key: string }) => {
    const order = JSON.parse(key.key);
    if (order.inView !== undefined) { viewing.push(order.inView); return; }
    if (order.unhandled) { tx.plugins.list().then(() => { throw new Error("after the answer"); }); return; }
    result = null;
    return act(order).then(
      (ok) => { result = { ok }; },
      (error) => { result = { error: error.message }; },
    );
  },
});
"#;

fn asking(grant: Grant) -> Page {
    Page::granted(
        &[("index.ts", ASKING)],
        "index.ts",
        ample(),
        Gate::new(grant, Target::Web),
    )
    .expect("the plugin starts")
}

impl Page {
    fn order(&mut self, order: &Value) -> Reply {
        self.call(Offer::Screen, "key", &[json!({ "key": order.to_string() })])
            .expect("the key is answered")
    }

    fn shown(&mut self) -> Value {
        let Ok(Reply::Value(described)) = self.call(
            Offer::Screen,
            "view",
            &[json!({ "columns": 80, "rows": 24 })],
        ) else {
            panic!("the view answers");
        };
        serde_json::from_str(described["text"].as_str().expect("a text node")).expect("JSON")
    }

    fn asked(&mut self) -> Vec<Asked> {
        std::mem::take(&mut self.asked)
    }
}

fn web_refused(capability: &str) -> Value {
    json!({ "error": format!(
        "tx.{capability} is refused: the plugin has not declared the {capability} capability, or it was not approved"
    ) })
}

#[test]
fn on_the_web_the_clipboard_and_open_are_asked_of_the_page_only_from_a_key() {
    let mut page = asking(Grant {
        clipboard: true,
        plugins: true,
        ..Grant::default()
    });
    page.order(&json!({ "clip": "copied" }));
    assert_eq!(page.shown(), json!({ "ok": "written" }));
    page.order(&json!({ "open": "notes" }));
    assert_eq!(page.shown(), json!({ "ok": "opened" }));
    assert_eq!(
        page.asked(),
        [
            Asked {
                id: 0,
                kind: String::from("clipboard"),
                json: String::from("\"copied\""),
                bytes: None,
            },
            Asked {
                id: 0,
                kind: String::from("open"),
                json: String::from("\"notes\""),
                bytes: None,
            },
        ]
    );
    page.order(&json!({ "open": "nosuch" }));
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.plugins.open is refused: no plugin is named \"nosuch\"" })
    );
    page.order(&json!({ "clip": "€".repeat(CLIPBOARD_BOUND / 3 + 1) }));
    assert_eq!(page.shown(), json!({ "error": oversized_clipboard() }));
    page.order(&json!({ "clip": "😀".repeat(CLIPBOARD_BOUND / 4) }));
    assert_eq!(page.shown(), json!({ "ok": "written" }));
    page.order(&json!({ "clip": "\u{e9}a" }));
    assert_eq!(page.shown(), json!({ "ok": "written" }));
    page.order(&json!({ "inView": "viewed" }));
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.clipboard.write is refused: it is honoured only while the plugin's screen answers a key the user pressed" })
    );
    assert_eq!(page.asked().len(), 2);
    let mut plain = asking(Grant::default());
    plain.order(&json!({ "clip": "copied" }));
    assert_eq!(plain.shown(), web_refused("clipboard"));
    plain.order(&json!({ "open": "notes" }));
    assert_eq!(plain.shown(), web_refused("plugins"));
    assert_eq!(plain.asked(), []);
}

#[test]
fn on_the_web_a_fetch_is_asked_of_the_page_and_settled_with_its_response() {
    let mut page = asking(Grant {
        fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
        ..Grant::default()
    });
    let request = json!({ "url": "https://api.example.com/a", "method": "POST", "headers": { "x": "y" }, "body": "text" });
    assert_eq!(page.order(&json!({ "fetch": request })), Reply::Waiting);
    let asked = page.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, "fetch");
    assert_eq!(
        serde_json::from_str::<Value>(&asked[0].json).expect("JSON"),
        request
    );
    let delivery = Fetched {
        status: 404,
        headers: vec![(String::from("x-one"), String::from("a, b"))],
        bytes: b"\xef\xbb\xbfgone".to_vec(),
    }
    .delivery();
    page.complete(Completion {
        id: asked[0].id,
        outcome: Ok(delivery),
    })
    .expect("the response is settled");
    assert_eq!(
        page.shown(),
        json!({ "ok": { "status": 404, "headers": { "x-one": "a, b" }, "text": "gone", "bytes": [239, 187, 191, 103, 111, 110, 101] } })
    );
    page.order(&json!({ "fetch": { "url": "https://api.example.com/b", "binary": [1, 2, 3] } }));
    let asked = page.asked();
    assert_eq!(asked[0].bytes, Some(vec![1, 2, 3]));
    page.complete(Completion {
        id: asked[0].id,
        outcome: Err(String::from("tx.fetch failed: blocked")),
    })
    .expect("the failure is settled");
    assert_eq!(page.shown(), json!({ "error": "tx.fetch failed: blocked" }));
    page.complete(Completion {
        id: 999,
        outcome: Err(String::from("nobody waits")),
    })
    .expect("an unknown settlement is ignored");
    assert_eq!(page.shown(), json!({ "error": "tx.fetch failed: blocked" }));
}

#[test]
fn on_the_web_bytes_are_the_elements_of_the_view_at_the_call() {
    let mut page = asking(Grant {
        fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
        exec: vec![String::from("git")],
        audio: true,
        ..Grant::default()
    });
    for (given, bytes) in [
        (json!({ "shape": "view" }), Some(vec![1, 2, 3])),
        (
            json!({ "binary": [1, 2, 3], "lying": true }),
            Some(vec![1, 2, 3]),
        ),
        (
            json!({ "binary": [1, 2, 3], "mutated": true }),
            Some(vec![1, 2, 3]),
        ),
        (json!({ "shape": "detached" }), Some(Vec::new())),
        (json!({ "shape": "reprototyped" }), Some(vec![1, 2, 3])),
        (json!({ "shape": "shared" }), Some(vec![1, 2, 3])),
        (
            json!({ "shape": "shared", "mutated": true }),
            Some(vec![1, 2, 3]),
        ),
        (json!({ "shape": "sharedView" }), Some(vec![1, 2, 3])),
        (
            json!({ "shape": "sharedView", "mutated": true }),
            Some(vec![1, 2, 3]),
        ),
    ] {
        for (kind, mut order) in [
            ("fetch", json!({ "url": "https://api.example.com/" })),
            ("exec", json!({ "program": "git" })),
            ("play", json!({})),
        ] {
            order
                .as_object_mut()
                .expect("an object")
                .extend(given.as_object().expect("an object").clone());
            assert_eq!(page.order(&json!({ kind: order })), Reply::Waiting);
            let asked = page.asked().remove(0);
            assert_eq!(asked.kind, kind);
            assert_eq!(asked.bytes, bytes, "{kind} {given}");
            page.complete(Completion {
                id: asked.id,
                outcome: Err(String::from("settled")),
            })
            .expect("the request is settled");
            assert_eq!(page.shown(), json!({ "error": "settled" }));
        }
    }
    for kind in ["exec", "play"] {
        let order = json!({ kind: { "program": "git", "binary": [1, 2, 3], "touched": 7 } });
        assert_eq!(page.order(&order), Reply::Waiting);
        let asked = page.asked().remove(0);
        assert_eq!(asked.bytes, Some(vec![7, 7, 7]), "{kind}");
        page.complete(Completion {
            id: asked.id,
            outcome: Err(String::from("settled")),
        })
        .expect("the request is settled");
        assert_eq!(page.shown(), json!({ "error": "settled" }));
    }
    for shape in ["forged", "iterated"] {
        for (kind, message) in [
            (
                "fetch",
                "tx.fetch expects request.body to be a string or a Uint8Array",
            ),
            (
                "exec",
                "tx.exec expects request.stdin to be a string or a Uint8Array",
            ),
            (
                "play",
                "tx.audio.play expects request.data to be a Uint8Array",
            ),
        ] {
            page.order(&json!({ kind: { "url": "https://api.example.com/", "program": "git", "shape": shape } }));
            assert_eq!(page.asked(), []);
            assert_eq!(page.shown(), json!({ "error": message }), "{kind} {shape}");
        }
    }
}

fn patterned(size: usize) -> Vec<u8> {
    (0..size)
        .map(|index| u8::try_from(index % 251).expect("a byte"))
        .collect()
}

#[test]
fn on_the_web_bytes_as_large_as_the_audio_bound_reach_the_page_whole_at_the_default_memory_bound() {
    let mut page = asking(Grant {
        exec: vec![String::from("git")],
        audio: true,
        ..Grant::default()
    });
    let whole = patterned(AUDIO_BOUND);
    for (order, kind) in [
        (json!({ "play": { "size": AUDIO_BOUND } }), "play"),
        (
            json!({ "exec": { "program": "git", "size": AUDIO_BOUND } }),
            "exec",
        ),
        (json!({ "write": { "size": AUDIO_BOUND } }), "audio.write"),
    ] {
        assert_eq!(page.order(&order), Reply::Waiting, "{kind}");
        let mut asked = page.asked().remove(0);
        if asked.kind == "play" && kind == "audio.write" {
            page.complete(Completion {
                id: asked.id,
                outcome: Ok(Delivery::value(Value::Null)),
            })
            .expect("the playback starts");
            asked = page.asked().remove(0);
        }
        assert_eq!(asked.kind, kind);
        let bytes = asked.bytes.expect("the bytes");
        assert_eq!(bytes.len(), AUDIO_BOUND, "{kind}");
        assert!(bytes == whole, "{kind}");
        page.complete(Completion {
            id: asked.id,
            outcome: Err(String::from("settled")),
        })
        .expect("the request is settled");
        assert_eq!(page.shown(), json!({ "error": "settled" }), "{kind}");
        page.order(&json!({ "held": true }));
        assert_eq!(
            page.shown(),
            json!({ "ok": { "length": AUDIO_BOUND, "buffer": AUDIO_BOUND, "last": whole[AUDIO_BOUND - 1] } }),
            "{kind}"
        );
    }
}

#[test]
fn the_harness_posts_what_a_structured_clone_would_and_refuses_a_detached_array() {
    let runtime = Runtime::new().expect("a runtime");
    let context = Context::full(&runtime).expect("a context");
    let outbox = Outbox::default();
    let messages = context.with(|ctx| {
        let post = poster(&ctx, &outbox).expect("a send function");
        ctx.globals().set("post", post).expect("post is installed");
        let _: () = ctx
            .eval(
                r#"
post("text");
post(5);
post({});
post({ request: 1 });
post({ request: "[7]" });
post({ request: "[8]", bytes: new Uint8Array([1, 2]) });
post({ request: "[9]", bytes: [1, 2] });
post({ request: "[11]", reply: true });
post({ request: "[12]", bytes: new Uint8Array([1]), reply: true });
post({ request: "[13]", bytes: undefined });
post({ request: "[14]", bytes: "text" });
post({ request: new Uint8Array([1]) });
post({ bytes: new Uint8Array([1]) });
post([]);
post(Object.assign([], { request: "[15]" }));
post(Object.assign([], { request: "[16]", bytes: new Uint8Array([1]) }));
post(Object.defineProperty({ request: "[17]" }, "hidden", { value: 1 }));
post(Object.defineProperty({ request: "[18]" }, "hidden", { value: "text" }));
post({ request: "[19]", [Symbol("extra")]: 1 });
post(Object.defineProperty({ request: "[20]", bytes: new Uint8Array([3]) }, "hidden", { value: new Uint8Array([4]) }));
post(Object.defineProperty([], "request", { value: "[21]" }));
const shared = new Uint8Array(new SharedArrayBuffer(4), 1, 2);
shared.set([5, 6]);
post({ request: "[22]", bytes: shared });
shared.fill(8);
"#,
            )
            .expect("the messages are posted");
        let detached: rquickjs::Result<()> = ctx.eval(
            "const buffer = new ArrayBuffer(2);\nconst view = new Uint8Array(buffer);\nbuffer.transfer();\npost({ request: \"[10]\", bytes: view });\n",
        );
        assert!(detached.is_err());
        let thrown: String = ctx
            .catch()
            .as_exception()
            .and_then(rquickjs::Exception::message)
            .unwrap_or_default();
        assert_eq!(thrown, "DataCloneError: a detached array");
        delivered(&ctx, &outbox)
    });
    assert_eq!(
        messages,
        [
            Posted::Text(String::from("text")),
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Request {
                header: String::from("[7]"),
                bytes: None,
            },
            Posted::Request {
                header: String::from("[8]"),
                bytes: Some(vec![1, 2]),
            },
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Unreadable,
            Posted::Request {
                header: String::from("[17]"),
                bytes: None,
            },
            Posted::Request {
                header: String::from("[18]"),
                bytes: None,
            },
            Posted::Request {
                header: String::from("[19]"),
                bytes: None,
            },
            Posted::Request {
                header: String::from("[20]"),
                bytes: Some(vec![3]),
            },
            Posted::Unreadable,
            Posted::Request {
                header: String::from("[22]"),
                bytes: Some(vec![8, 8]),
            },
        ]
    );
}

#[test]
fn a_posted_object_is_a_request_only_with_exactly_its_text_and_optionally_its_bytes() {
    let text = |value: &str| Member::<Vec<u8>>::Text(String::from(value));
    let bytes = || Member::Bytes(vec![1, 2]);
    let named = |members: Vec<(&str, Member<Vec<u8>>)>| {
        members
            .into_iter()
            .map(|(name, member)| (String::from(name), member))
            .collect::<Vec<_>>()
    };
    for (members, shaped) in [
        (
            named(vec![("request", text("[7]"))]),
            Some((String::from("[7]"), None)),
        ),
        (
            named(vec![("request", text("[7]")), ("bytes", bytes())]),
            Some((String::from("[7]"), Some(vec![1, 2]))),
        ),
        (
            named(vec![("bytes", bytes()), ("request", text("[7]"))]),
            Some((String::from("[7]"), Some(vec![1, 2]))),
        ),
        (named(vec![]), None),
        (named(vec![("bytes", bytes())]), None),
        (
            named(vec![("request", text("[7]")), ("reply", text("yes"))]),
            None,
        ),
        (
            named(vec![
                ("request", text("[7]")),
                ("bytes", bytes()),
                ("reply", Member::Other),
            ]),
            None,
        ),
        (
            named(vec![("request", text("[7]")), ("bytes", Member::Other)]),
            None,
        ),
        (
            named(vec![("request", text("[7]")), ("bytes", text("[1,2]"))]),
            None,
        ),
        (named(vec![("request", bytes())]), None),
        (named(vec![("request", Member::Other)]), None),
        (
            named(vec![("request", text("[7]")), ("request", text("[8]"))]),
            None,
        ),
        (
            named(vec![
                ("request", text("[7]")),
                ("bytes", bytes()),
                ("bytes", bytes()),
            ]),
            None,
        ),
    ] {
        assert_eq!(Posted::shaped(members.clone()), shaped, "{members:?}");
    }
}

#[test]
fn the_page_refuses_a_request_with_any_other_own_key_enumerable_or_not_symbols_included() {
    let request = (String::from("request"), Member::Text(String::from("[7]")));
    let bytes = (String::from("bytes"), Member::Bytes(vec![1, 2]));
    for extra in [
        (String::from("hidden"), Member::Other),
        (String::from("hidden"), Member::Text(String::from("text"))),
        (String::from("hidden"), Member::Bytes(vec![3])),
        (String::new(), Member::Other),
        (String::new(), Member::Text(String::from("text"))),
        (String::from("length"), Member::Other),
    ] {
        assert_eq!(
            Posted::shaped([request.clone(), extra.clone()]),
            None,
            "{extra:?}"
        );
        assert_eq!(
            Posted::shaped([request.clone(), bytes.clone(), extra.clone()]),
            None,
            "{extra:?}"
        );
    }
}

#[test]
fn on_the_web_a_playback_write_takes_the_elements_of_the_view_at_the_call() {
    let mut page = asking(Grant {
        audio: true,
        ..Grant::default()
    });
    for (given, bytes) in [
        (json!({ "shape": "view" }), Some(vec![1, 2, 3])),
        (
            json!({ "binary": [1, 2, 3], "lying": true }),
            Some(vec![1, 2, 3]),
        ),
        (
            json!({ "binary": [1, 2, 3], "mutated": true }),
            Some(vec![1, 2, 3]),
        ),
        (json!({ "shape": "detached" }), Some(Vec::new())),
        (
            json!({ "shape": "shared", "mutated": true }),
            Some(vec![1, 2, 3]),
        ),
        (
            json!({ "shape": "sharedView", "mutated": true }),
            Some(vec![1, 2, 3]),
        ),
    ] {
        assert_eq!(page.order(&json!({ "write": given })), Reply::Waiting);
        let play = page.asked().remove(0);
        assert_eq!(play.kind, "play");
        page.complete(Completion {
            id: play.id,
            outcome: Ok(Delivery::value(Value::Null)),
        })
        .expect("the playback starts");
        let written = page.asked().remove(0);
        assert_eq!(written.kind, "audio.write");
        assert_eq!(
            serde_json::from_str::<Value>(&written.json).expect("JSON"),
            json!({ "playback": play.id }),
        );
        assert_eq!(written.bytes, bytes, "{given}");
        page.complete(Completion {
            id: written.id,
            outcome: Err(String::from("settled")),
        })
        .expect("the write is settled");
        assert_eq!(page.shown(), json!({ "error": "settled" }));
    }
}

#[test]
fn on_the_web_exec_is_refused_and_plugins_are_listed_by_the_page() {
    let gate = Gate::new(
        Grant {
            exec: vec![String::from("git")],
            plugins: true,
            ..Grant::default()
        },
        Target::Web,
    );
    let mut page = asking(Grant {
        exec: vec![String::from("git")],
        plugins: true,
        ..Grant::default()
    });
    for (order, stdin) in [
        (json!({ "program": "git", "args": ["status"] }), None),
        (
            json!({ "program": "git", "binary": [0, 255] }),
            Some(vec![0, 255]),
        ),
    ] {
        page.order(&json!({ "exec": order }));
        let asked = page.asked().remove(0);
        assert_eq!(asked.kind, "exec");
        let request = ExecRequest::parse(&asked.json, asked.bytes).expect("a request");
        assert_eq!(request.stdin, stdin);
        let refusal = gate
            .exec(Moment::default(), &request)
            .expect_err("the web refuses exec");
        page.complete(Completion {
            id: asked.id,
            outcome: Err(refusal),
        })
        .expect("the refusal is settled");
        assert_eq!(
            page.shown(),
            json!({ "error": "tx.exec is refused: this target does not provide the exec capability, because a browser cannot run a local program" })
        );
    }
    page.order(&json!({ "spawn": { "program": "git", "args": ["status"] } }));
    let asked = page.asked().remove(0);
    assert_eq!(asked.kind, "spawn");
    let request = SpawnRequest::parse(&asked.json).expect("a request");
    assert_eq!(request.args, ["status"]);
    let refusal = gate
        .spawn(&request.program)
        .expect_err("the web refuses spawn");
    page.complete(Completion {
        id: asked.id,
        outcome: Err(refusal),
    })
    .expect("the refusal is settled");
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.spawn is refused: this target does not provide the exec capability, because a browser cannot run a local program" })
    );
    page.order(&json!({ "list": true }));
    let asked = page.asked();
    assert_eq!(
        (asked[0].kind.as_str(), asked[0].json.as_str()),
        ("list", "null")
    );
    let listed = vec![
        PluginInfo {
            name: String::from("notes"),
            marketplace: String::from("tools"),
            description: None,
            entry: true,
        },
        PluginInfo {
            name: String::from("clock"),
            marketplace: String::from("tools"),
            description: None,
            entry: false,
        },
    ];
    page.complete(Completion {
        id: asked[0].id,
        outcome: Ok(Delivery::value(listing(&listed))),
    })
    .expect("the listing is settled");
    assert_eq!(
        page.shown(),
        json!({ "ok": { "listed": [
            { "name": "notes", "marketplace": "tools", "entry": true },
            { "name": "clock", "marketplace": "tools", "entry": false }
        ], "frozen": true } })
    );
}

#[test]
fn on_the_web_listening_is_refused_although_approved() {
    let granted = Grant {
        listen: Origins::Any,
        ..Grant::default()
    };
    let gate = Gate::new(granted.clone(), Target::Web);
    let mut page = asking(granted);
    for (address, message) in [
        (
            "127.0.0.1:8080",
            "Error: tx.listen is refused: this target does not provide the listen capability, because a browser cannot accept connections",
        ),
        (
            "localhost:8080",
            "TypeError: tx.listen expects request.address to be an IP address and a port, such as \"127.0.0.1:8080\"",
        ),
    ] {
        assert_eq!(page.order(&json!({ "listen": address })), Reply::Waiting);
        let asked = page.asked().remove(0);
        assert_eq!(asked.kind, "listen");
        assert_eq!(asked.json, json!(address).to_string());
        let outcome = gate.listen(&asked.json);
        page.complete(Completion {
            id: asked.id,
            outcome: outcome.map(|_| Delivery::value(Value::Null)),
        })
        .expect("the refusal is settled");
        assert_eq!(page.shown(), json!({ "error": message }));
    }
}

#[test]
fn on_the_web_marketplaces_are_refused_although_approved() {
    let granted = Grant {
        marketplaces: true,
        ..Grant::default()
    };
    let gate = Gate::new(granted.clone(), Target::Web);
    let mut page = asking(granted);
    let file = json!({ "marketplace": "tools", "path": "a.ts", "commit": "c" });
    for (order, kind, json) in [
        (
            json!({ "installed": true }),
            "marketplaces.list",
            json!(null),
        ),
        (json!({ "file": file }), "marketplaces.read", file.clone()),
        (
            json!({ "module": file }),
            "marketplaces.module",
            file.clone(),
        ),
        (
            json!({ "update": "tools" }),
            "marketplaces.update",
            json!("tools"),
        ),
    ] {
        assert_eq!(page.order(&order), Reply::Waiting);
        let asked = page.asked().remove(0);
        assert_eq!(asked.kind, kind);
        assert_eq!(
            serde_json::from_str::<Value>(&asked.json).expect("JSON"),
            json
        );
        page.complete(Completion {
            id: asked.id,
            outcome: Err(gate.marketplaces().expect_err("the web refuses")),
        })
        .expect("the refusal is settled");
        assert_eq!(
            page.shown(),
            json!({ "error": "tx.marketplaces is refused: this target does not provide the marketplaces capability, because a deployment has no installed marketplaces to read or update" })
        );
    }
}

#[test]
fn on_the_web_a_key_that_awaits_capabilities_one_after_another_sees_each_result() {
    let mut page = asking(Grant {
        plugins: true,
        fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
        ..Grant::default()
    });
    let link = json!({ "url": "https://api.example.com/" });
    let order = json!({ "after": link, "next": { "after": link, "next": { "list": true } } });
    assert_eq!(page.order(&order), Reply::Waiting);
    for kind in ["fetch", "fetch", "list"] {
        let asked = page.asked();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].kind, kind);
        let completion = page.respond(asked[0].clone());
        page.complete(completion).expect("the next await waits");
    }
    assert_eq!(page.asked(), []);
    assert_eq!(
        page.shown(),
        json!({ "ok": { "listed": [{ "name": "notes", "marketplace": "tools", "entry": true }], "frozen": true } })
    );
}

#[test]
fn on_the_web_a_rejection_left_unhandled_after_a_settlement_fails_the_plugin() {
    let mut page = asking(Grant {
        plugins: true,
        ..Grant::default()
    });
    page.order(&json!({ "unhandled": true }));
    let asked = page.asked();
    let failure = page
        .complete(Completion {
            id: asked[0].id,
            outcome: Ok(Delivery::value(json!([]))),
        })
        .expect_err("the plugin fails");
    assert_eq!(failure.message, "Error: after the answer");
}

#[test]
fn a_request_or_settlement_message_of_another_shape_is_not_understood() {
    let script = prepared(&[("index.ts", "tx.command(() => 1);\n")]);
    let not_understood = Answer::Failed(Failure {
        cause: Cause::Exception,
        message: String::from("the plugin's worker sent a message the host does not understand"),
        position: None,
    });
    for message in [
        r#"{"request":[7,"fetch","{}"]}"#,
        r#"{"request":[7,"fetch","{}",[1,2]]}"#,
        r#"{"request":[7,"fetch","{}",null]}"#,
        r#"{"settled":false}"#,
        r#"{"loading":false}"#,
        r#"{"ready":false}"#,
    ] {
        assert_eq!(script.answer(message, SOURCE), not_understood, "{message}");
    }
    for header in [
        "",
        "no",
        r#""no""#,
        r#"{"id":7}"#,
        r#"[7,"fetch"]"#,
        r#"[7,"fetch","{}",null]"#,
        r#"[-1,"fetch","{}"]"#,
        r#"[4294967296,"fetch","{}"]"#,
        r#"[7,1,"{}"]"#,
        r#"[7,"fetch",{}]"#,
    ] {
        assert_eq!(
            Script::asked(header, Some(vec![1, 2])),
            not_understood,
            "{header}"
        );
    }
    for bytes in [Some(vec![1, 2]), Some(Vec::new()), None] {
        let asked = Answer::Asked(Asked {
            id: 7,
            kind: String::from("fetch"),
            json: String::from("{}"),
            bytes: bytes.clone(),
        });
        assert_eq!(Script::asked(r#"[7,"fetch","{}"]"#, bytes.clone()), asked);
        assert_eq!(
            script.received(
                Posted::Request {
                    header: String::from(r#"[7,"fetch","{}"]"#),
                    bytes,
                },
                SOURCE
            ),
            asked
        );
    }
    assert_eq!(script.received(Posted::Unreadable, SOURCE), not_understood);
    assert_eq!(
        script.received(Posted::Text(String::from(READY)), SOURCE),
        Answer::Ready
    );
    assert_eq!(
        script.answer(r#"{"settled":true}"#, SOURCE),
        Answer::Settled
    );
    assert_eq!(
        script.answer(r#"{"loading":true}"#, SOURCE),
        Answer::Loading
    );
    assert_eq!(script.answer(r#"{"ready":true}"#, SOURCE), Answer::Ready);
}

const AWAITED: &str = r#"
const listed = await tx.plugins.list();
const ran = await tx.exec({ program: "printf", args: ["ran"] }).then(() => "ran", (error) => error.message);
const fetched = await tx.fetch({ url: "https://api.example.com/" });
const refused = await tx.fetch({ url: "https://elsewhere.example/" }).then(() => "fetched", (error) => error.message);
const shown = JSON.stringify({ listed: listed.map((plugin) => plugin.name), ran, fetched: fetched.text, refused });
tx.mount({ view: () => ({ type: "text", text: shown }) });
"#;

fn awaiting(source: &str, grant: Grant) -> Result<Page, Failure> {
    awaiting_within(source, ample(), grant)
}

fn awaiting_within(source: &str, limits: Limits, grant: Grant) -> Result<Page, Failure> {
    Page::granted(
        &[("index.ts", source)],
        "index.ts",
        limits,
        Gate::new(grant, Target::Web),
    )
}

#[test]
fn on_the_web_an_entry_module_may_await_each_capability_before_it_offers_a_screen() {
    let mut page = awaiting(
        AWAITED,
        Grant {
            plugins: true,
            exec: vec![String::from("printf")],
            fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
            ..Grant::default()
        },
    )
    .expect("the plugin starts once its awaited capabilities complete");
    let Ok(Reply::Value(described)) = page.call(
        Offer::Screen,
        "view",
        &[json!({ "columns": 80, "rows": 24 })],
    ) else {
        panic!("the view answers");
    };
    let shown: Value =
        serde_json::from_str(described["text"].as_str().expect("a text node")).expect("JSON");
    assert_eq!(
        shown,
        json!({
            "listed": ["notes"],
            "ran": "tx.exec is refused: this target does not provide the exec capability, because a browser cannot run a local program",
            "fetched": "fetched",
            "refused": "tx.fetch is refused: https://elsewhere.example is not an origin the plugin declared",
        })
    );
}

#[test]
fn on_the_web_an_entry_module_that_runs_past_the_time_bound_after_an_awaited_capability_is_stopped()
{
    let failure = awaiting_within(
        "await tx.plugins.list();\nfor (;;) {}\n",
        Limits::default(),
        Grant {
            plugins: true,
            ..Grant::default()
        },
    )
    .err()
    .expect("the plugin is stopped");
    assert_eq!(failure.cause, Cause::Time, "{failure:?}");
}

#[test]
fn on_the_web_an_entry_module_still_waiting_on_nothing_it_asked_for_is_unfinished() {
    let failure = awaiting(
        "await tx.plugins.list();\nawait new Promise(() => undefined);\n",
        Grant {
            plugins: true,
            ..Grant::default()
        },
    )
    .err()
    .expect("the load fails");
    assert_eq!(
        failure.message,
        "the entry module did not finish evaluating: it awaits something that never settles"
    );
}

const DIALOG_ASKING: &str = "let shown = \"none\";\nconst store = (value: unknown): void => { shown = JSON.stringify(value) ?? \"undefined\"; };\nconst fail = (error: unknown): void => { shown = `rejected ${error instanceof Error ? error.message : \"?\"}`; };\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: (key: Key) => {\n    if (key.key === \"s\") { tx.select({ message: \"Pick\", options: [{ label: \"a\", value: { n: 1 } }] }).then(store, fail); }\n    if (key.key === \"i\") { tx.input({ message: \"Name\" }).then(store, fail); }\n    if (key.key === \"f\") { tx.select({ message: \"Pick\", options: [{ label: \"a\", value: () => 1 }] } as unknown as SelectRequest<number>).then(store, fail); }\n    if (key.key === \"u\") { void tx.input({ message: \"Unhandled\" }); }\n  },\n});\ntx.command(async () => { try { await tx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] }); return \"shown\"; } catch (error) { return error instanceof Error ? error.message : \"?\"; } });\n";
const DIALOG_EVALUATING: &str = "Object.defineProperty(Object.prototype, \"showing\", { value: true });\nlet seen = \"none\";\nconst note = (error: unknown): void => { seen = error instanceof Error ? error.message : \"?\"; };\ntx.mount({ view: () => ({ type: \"text\", text: seen }) });\ntx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] }).then(() => { seen = \"shown\"; }, note);\n";
const DIALOG_REENTRANT: &str = "const notes: string[] = [];\nconst note = (label: string) => (outcome: unknown): void => { notes.push(`${label} ${outcome instanceof Error ? outcome.message : JSON.stringify(outcome) ?? \"undefined\"}`); };\nconst inner = (): void => { tx.select({ message: \"Inner\", options: [{ label: \"b\", value: 2 }] }).then(note(\"inner\"), note(\"inner\")); };\ntx.mount({\n  view: () => ({ type: \"text\", text: notes.join(\" | \") }),\n  key: (key: Key) => {\n    if (key.key === \"g\") { tx.select({ get message() { inner(); return \"Outer\"; }, options: [{ label: \"a\", value: 1 }] }).then(note(\"outer\"), note(\"outer\")); }\n    if (key.key === \"t\") { tx.input({ get message(): string { throw new Error(\"getter broke\"); } }).then(note(\"thrown\"), note(\"thrown\")); }\n    if (key.key === \"i\") { tx.input({ message: \"Later\" }).then(note(\"later\"), note(\"later\")); }\n  },\n});\n";
const DIALOG_CONTINUING: &str = "tx.mount({\n  view: () => ({ type: \"text\", text: \"\" }),\n  key: () => { void tx.input({ message: \"Name\" }).then(() => { throw new Error(\"continuation broke\"); }); },\n});\n";
const DIALOG_REPLACING: &str = "Object.defineProperty(Array.prototype, \"toJSON\", { value: () => [{ id: 9, member: \"input\", argument: {} }] });\nObject.defineProperty(Object.prototype, \"toJSON\", { value: () => ({ hooked: true }), writable: true });\nArray.prototype.push = (): number => 0;\nObject.assign = <T,>(target: T): T => target;\nMap.prototype.get = (): undefined => undefined;\nlet shown = \"none\";\ntx.mount({\n  view: () => { const node: Record<string, string> = Object.create(null); node.type = \"text\"; node.text = shown; return node as unknown as Node; },\n  key: async () => { const typed = await tx.input({ message: \"Name\" }); shown = typed ?? \"cancelled\"; },\n});\n";
const DIALOG_SCREENLESS: &str = "let seen = \"none\";\ntx.input({ message: \"Name\" }).then(() => { seen = \"shown\"; }, (error: unknown) => { seen = error instanceof Error ? error.message : \"?\"; });\ntx.command(() => seen);\n";
const DIALOG_COMMANDING: &str = "tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\ntx.command(async () => {\n  const reasons: string[] = [];\n  const note = (error: unknown): void => { reasons.push(error instanceof Error ? error.message : \"?\"); };\n  const first = tx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] });\n  await first.then(undefined, note);\n  await Promise.resolve();\n  await tx.input({ message: \"Name\" }).then(undefined, note);\n  return reasons;\n});\n";
const DIALOG_ASKING_TWICE: &str = "let seen = \"none\";\nconst note = (error: unknown): void => { seen = error instanceof Error ? error.message : \"?\"; };\ntx.mount({\n  view: () => ({ type: \"text\", text: seen }),\n  key: async () => {\n    try {\n      const first = await tx.input({ message: \"First\" });\n      const second = await tx.input({ message: `after ${first ?? \"nothing\"}` });\n      seen = second ?? \"cancelled\";\n    } catch (error) { note(error); }\n  },\n});\n";

#[derive(Clone)]
enum Step {
    Show(bool),
    Key(&'static str),
    Event(&'static str),
    Paste(&'static str),
    Open(&'static [&'static str]),
    View,
    Command,
    Requests,
    Settle(u64, Settlement),
}

#[derive(Debug, PartialEq)]
enum Seen {
    Done(Result<(), Failure>),
    Replied(Result<Reply, Failure>),
    Asked(Result<Vec<HostRequest>, Failure>),
}

trait Dialogs {
    fn call(&mut self, offer: Offer, member: &str, arguments: &[Value]) -> Result<Reply, Failure>;
    fn requests(&mut self) -> Result<Vec<HostRequest>, Failure>;
    fn settle(&mut self, id: u64, settlement: &Settlement) -> Result<(), Failure>;
    fn show(&mut self, shown: bool) -> Result<(), Failure>;
}

impl Dialogs for DesktopIsolate {
    fn call(&mut self, offer: Offer, member: &str, arguments: &[Value]) -> Result<Reply, Failure> {
        DesktopIsolate::call(self, offer, member, arguments)
    }

    fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        DesktopIsolate::requests(self)
    }

    fn settle(&mut self, id: u64, settlement: &Settlement) -> Result<(), Failure> {
        DesktopIsolate::settle(self, id, settlement.clone())
    }

    fn show(&mut self, shown: bool) -> Result<(), Failure> {
        DesktopIsolate::show(self, shown)
    }
}

impl Dialogs for Page {
    fn call(&mut self, offer: Offer, member: &str, arguments: &[Value]) -> Result<Reply, Failure> {
        Page::call(self, offer, member, arguments)
    }

    fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        Page::requests(self)
    }

    fn settle(&mut self, id: u64, settlement: &Settlement) -> Result<(), Failure> {
        Page::settle(self, id, settlement)
    }

    fn show(&mut self, shown: bool) -> Result<(), Failure> {
        Page::show(self, shown)
    }
}

fn stepped(isolate: &mut impl Dialogs, steps: &[Step]) -> Vec<Seen> {
    steps
        .iter()
        .map(|step| match step {
            Step::Show(shown) => Seen::Done(isolate.show(*shown)),
            Step::Key(name) => {
                let key = json!({ "key": name, "ctrl": false, "alt": false, "shift": false, "meta": false });
                Seen::Replied(isolate.call(Offer::Screen, "key", &[key]))
            }
            Step::Event(kind) => {
                let mut event = json!({ "id": "node", "type": kind });
                if *kind == "click" {
                    event["count"] = json!(1);
                }
                if *kind == "wheel" {
                    event["rows"] = json!(1);
                }
                Seen::Replied(isolate.call(Offer::Screen, "event", &[event]))
            }
            Step::Paste(text) => {
                Seen::Replied(isolate.call(Offer::Screen, "paste", &[json!(text)]))
            }
            Step::Open(args) => {
                Seen::Replied(isolate.call(Offer::Screen, "open", &[json!(args)]))
            }
            Step::View => Seen::Replied(isolate.call(
                Offer::Screen,
                "view",
                &[json!({ "columns": 80, "rows": 24 })],
            )),
            Step::Command => Seen::Replied(isolate.call(Offer::Command, "", &[])),
            Step::Requests => Seen::Asked(isolate.requests()),
            Step::Settle(id, settlement) => Seen::Done(isolate.settle(*id, settlement)),
        })
        .collect()
}

fn dialogs(source: &str, steps: &[Step]) -> Vec<Seen> {
    let files = [("index.ts", source)];
    let marketplace = Marketplace::new(&files);
    let mut desktop = Desktop::new(VERSION, ample())
        .start(&marketplace.plugin("index.ts"))
        .expect("the plugin starts on the desktop");
    let mut page = Page::start(&files, "index.ts", ample()).expect("the plugin starts on the web");
    let on_desktop = stepped(&mut desktop, steps);
    let on_the_web = stepped(&mut page, steps);
    assert_eq!(
        on_the_web, on_desktop,
        "the web and the desktop disagree on the dialogs of {source}"
    );
    on_the_web
}

fn text(seen: &Seen) -> Value {
    match seen {
        Seen::Replied(Ok(Reply::Value(value))) => value["text"].clone(),
        other => panic!("the view must return a description, not {other:?}"),
    }
}

fn asked(id: u64, member: &str, argument: Value) -> Seen {
    Seen::Asked(Ok(vec![HostRequest {
        id,
        member: member.to_owned(),
        argument,
    }]))
}

fn nothing_asked() -> Seen {
    Seen::Asked(Ok(Vec::new()))
}

#[test]
fn a_dialog_is_handed_over_and_settled_on_the_web_as_on_the_desktop() {
    let result = json!({ "selected": [{ "n": 1 }], "value": { "n": 1 }, "values": {} });
    let seen = dialogs(
        DIALOG_ASKING,
        &[
            Step::Show(true),
            Step::Requests,
            Step::Key("s"),
            Step::Requests,
            Step::Requests,
            Step::View,
            Step::Settle(1, Settlement::Fulfil(Some(result.clone()))),
            Step::View,
            Step::Key("i"),
            Step::Requests,
            Step::Settle(2, Settlement::Fulfil(None)),
            Step::View,
            Step::Settle(2, Settlement::Fulfil(Some(json!("late")))),
            Step::View,
        ],
    );
    assert_eq!(seen[0], Seen::Done(Ok(())));
    assert_eq!(seen[1], nothing_asked());
    assert_eq!(
        seen[3],
        asked(
            1,
            "select",
            json!({ "message": "Pick", "options": [{ "label": "a", "value": { "n": 1 } }] })
        )
    );
    assert_eq!(seen[4], nothing_asked());
    assert_eq!(text(&seen[5]), json!("none"));
    assert_eq!(seen[6], Seen::Done(Ok(())));
    assert_eq!(text(&seen[7]), json!(result.to_string()));
    assert_eq!(seen[9], asked(2, "input", json!({ "message": "Name" })));
    assert_eq!(text(&seen[11]), json!("undefined"));
    assert_eq!(text(&seen[13]), json!("undefined"));
}

#[test]
fn one_dialog_at_a_time_and_only_plain_requests_on_the_web_as_on_the_desktop() {
    let twice = dialogs(
        DIALOG_ASKING,
        &[
            Step::Show(true),
            Step::Key("s"),
            Step::Key("i"),
            Step::View,
            Step::Requests,
            Step::Settle(
                1,
                Settlement::Reject(String::from("its request is invalid")),
            ),
            Step::View,
            Step::Key("i"),
            Step::Requests,
        ],
    );
    assert_eq!(
        text(&twice[3]),
        json!("rejected tx.input is refused: a dialog is already open")
    );
    assert_eq!(text(&twice[6]), json!("rejected its request is invalid"));
    assert_eq!(twice[8], asked(2, "input", json!({ "message": "Name" })));
    let impure = dialogs(
        DIALOG_ASKING,
        &[
            Step::Show(true),
            Step::Key("f"),
            Step::View,
            Step::Requests,
            Step::Key("i"),
            Step::Requests,
        ],
    );
    assert_eq!(
        text(&impure[2]),
        json!("rejected tx.select expects plain data: request.options[0].value is a function")
    );
    assert_eq!(impure[3], nothing_asked());
    assert_eq!(impure[5], asked(1, "input", json!({ "message": "Name" })));
}

#[test]
fn a_dialog_is_offered_only_while_the_screen_is_shown_on_the_web_as_on_the_desktop() {
    let evaluating = dialogs(
        DIALOG_EVALUATING,
        &[Step::Requests, Step::Show(true), Step::View, Step::Requests],
    );
    assert_eq!(
        text(&evaluating[2]),
        json!("tx.select is refused: the plugin's screen is not being shown")
    );
    assert_eq!(evaluating[3], nothing_asked());
    let screenless = dialogs(
        DIALOG_SCREENLESS,
        &[Step::Show(true), Step::Command, Step::Requests],
    );
    assert_eq!(
        screenless[1],
        Seen::Replied(Ok(Reply::Value(json!(
            "tx.input is refused: the plugin offers no screen"
        ))))
    );
    let commanding = dialogs(
        DIALOG_COMMANDING,
        &[Step::Show(true), Step::Command, Step::Requests],
    );
    assert_eq!(
        commanding[1],
        Seen::Replied(Ok(Reply::Value(json!([
            "tx.select is refused: a command cannot show a dialog",
            "tx.input is refused: a command cannot show a dialog",
        ]))))
    );
    assert_eq!(commanding[2], nothing_asked());
    let unshown = dialogs(DIALOG_ASKING, &[Step::Command, Step::Requests]);
    assert_eq!(
        unshown[0],
        Seen::Replied(Ok(Reply::Value(json!(
            "tx.select is refused: a command cannot show a dialog"
        ))))
    );
}

#[test]
fn a_shown_screen_asks_until_it_is_hidden_on_the_web_as_on_the_desktop() {
    let seen = dialogs(
        DIALOG_ASKING_TWICE,
        &[
            Step::Key("a"),
            Step::Requests,
            Step::View,
            Step::Show(true),
            Step::Key("a"),
            Step::Requests,
            Step::Settle(1, Settlement::Fulfil(Some(json!("one")))),
            Step::Requests,
            Step::Settle(2, Settlement::Fulfil(Some(json!("two")))),
            Step::View,
            Step::Show(false),
            Step::Key("a"),
            Step::Requests,
            Step::View,
        ],
    );
    assert_eq!(
        text(&seen[2]),
        json!("tx.input is refused: the plugin's screen is not being shown")
    );
    assert_eq!(seen[5], asked(1, "input", json!({ "message": "First" })));
    assert_eq!(
        seen[7],
        asked(2, "input", json!({ "message": "after one" }))
    );
    assert_eq!(text(&seen[9]), json!("two"));
    assert_eq!(seen[12], nothing_asked());
    assert_eq!(
        text(&seen[13]),
        json!("tx.input is refused: the plugin's screen is not being shown")
    );
}

#[test]
fn a_dialog_asked_for_during_a_copy_is_refused_on_the_web_as_on_the_desktop() {
    let seen = dialogs(
        DIALOG_REENTRANT,
        &[
            Step::Show(true),
            Step::Key("g"),
            Step::Requests,
            Step::View,
            Step::Settle(
                1,
                Settlement::Fulfil(Some(json!({ "selected": [1], "value": 1, "values": {} }))),
            ),
            Step::View,
            Step::Requests,
            Step::Key("t"),
            Step::Requests,
            Step::Key("i"),
            Step::Requests,
        ],
    );
    assert_eq!(
        seen[2],
        asked(
            1,
            "select",
            json!({ "message": "Outer", "options": [{ "label": "a", "value": 1 }] })
        )
    );
    assert_eq!(
        text(&seen[3]),
        json!("inner tx.select is refused: a dialog is already open")
    );
    assert_eq!(seen[6], nothing_asked());
    assert_eq!(seen[8], nothing_asked());
    assert_eq!(seen[10], asked(2, "input", json!({ "message": "Later" })));
}

#[test]
fn a_failing_continuation_fails_the_plugin_on_the_web_as_on_the_desktop() {
    let seen = dialogs(
        DIALOG_CONTINUING,
        &[
            Step::Show(true),
            Step::Key("a"),
            Step::Settle(1, Settlement::Fulfil(Some(json!("x")))),
            Step::Requests,
            Step::Show(true),
            Step::Settle(1, Settlement::Fulfil(None)),
        ],
    );
    let Seen::Done(Err(failure)) = &seen[2] else {
        panic!("the continuation must fail the plugin, not {:?}", seen[2]);
    };
    assert_eq!(failure.message, "Error: continuation broke");
    assert_eq!(seen[3], Seen::Asked(Err(failure.clone())));
    assert_eq!(seen[4], Seen::Done(Err(failure.clone())));
    let unhandled = dialogs(
        DIALOG_ASKING,
        &[
            Step::Show(true),
            Step::Key("u"),
            Step::Settle(1, Settlement::Reject(String::from("refused"))),
        ],
    );
    let Seen::Done(Err(failure)) = &unhandled[2] else {
        panic!(
            "an unhandled refusal must fail the plugin, not {:?}",
            unhandled[2]
        );
    };
    assert_eq!(failure.message, "Error: refused");
}

#[test]
fn replaced_globals_change_nothing_handed_over_on_the_web_as_on_the_desktop() {
    let seen = dialogs(
        DIALOG_REPLACING,
        &[
            Step::Show(true),
            Step::Requests,
            Step::Key("a"),
            Step::Requests,
            Step::Settle(1, Settlement::Fulfil(Some(json!("typed")))),
            Step::View,
        ],
    );
    assert_eq!(seen[1], nothing_asked());
    assert_eq!(seen[3], asked(1, "input", json!({ "message": "Name" })));
    assert_eq!(text(&seen[5]), json!("typed"));
}

const GESTURES: &str = "let shown = \"none\";\nconst attempt = (label: string): void => {\n  const results: string[] = [];\n  try { tx.clipboard.write(label); results.push(\"written\"); } catch (error) { results.push((error as Error).message); }\n  try { tx.plugins.open(\"notes\"); results.push(\"opened\"); } catch (error) { results.push((error as Error).message); }\n  shown = `${label}: ${results.join(\" / \")}`;\n};\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: (key: Key) => {\n    if (key.key === \"d\") { void tx.input({ message: \"Name\" }).then(() => { attempt(\"dialog\"); }); }\n    if (key.key === \"l\") { void tx.plugins.list().then(() => { attempt(\"listed\"); }); }\n  },\n  event: (happened: { type: string }) => { attempt(happened.type); },\n  paste: (text: string) => { attempt(`paste ${text}`); },\n  open: (args: readonly string[]) => {\n    attempt(`open ${args.join(\",\")}`);\n    try { tx.browse(\"https://example.com/\"); shown += \" / browsed\"; } catch (error) { shown += ` / ${(error as Error).message}`; }\n  },\n});\n";

fn gestured(steps: &[Step]) -> Vec<Seen> {
    let files = [("index.ts", GESTURES)];
    let grant = Grant {
        clipboard: true,
        browse: true,
        plugins: true,
        ..Grant::default()
    };
    let marketplace = Marketplace::new(&files);
    let mut plugin = marketplace.plugin("index.ts");
    plugin.grant = grant.clone();
    let listing = || {
        vec![PluginInfo {
            name: String::from("notes"),
            marketplace: String::from("tools"),
            description: None,
            entry: true,
        }]
    };
    let mut desktop = Desktop::new(VERSION, ample())
        .serving(None, Arc::new(listing))
        .start(&plugin)
        .expect("the plugin starts on the desktop");
    let mut page = Page::granted(&files, "index.ts", ample(), Gate::new(grant, Target::Web))
        .expect("the plugin starts on the web");
    let on_desktop = stepped(&mut desktop, steps);
    let on_the_web = stepped(&mut page, steps);
    assert_eq!(on_the_web, on_desktop, "the web and the desktop disagree");
    on_the_web
}

fn ungestured(label: &str) -> Value {
    json!(format!(
        "{label}: tx.clipboard.write is refused: it is honoured only while the plugin's screen answers a key the user pressed / tx.plugins.open is refused: it is honoured only while the plugin's screen answers a key the user pressed"
    ))
}

#[test]
fn a_pointer_event_is_no_gesture_on_the_web_or_the_desktop_and_a_node_s_submission_is() {
    let kinds = ["submit", "cancel", "click", "enter", "leave", "wheel"];
    let mut steps = vec![Step::Show(true)];
    for kind in kinds {
        steps.extend([Step::Event(kind), Step::View]);
    }
    let seen = gestured(&steps);
    for (index, kind) in kinds.into_iter().enumerate() {
        let shown = text(&seen[2 + 2 * index]);
        if matches!(kind, "submit" | "cancel") {
            assert_eq!(shown, json!(format!("{kind}: written / opened")), "{kind}");
        } else {
            assert_eq!(shown, ungestured(kind), "{kind}");
        }
    }
}

#[test]
fn a_paste_is_no_gesture_on_the_web_or_the_desktop() {
    let seen = gestured(&[Step::Show(true), Step::Paste("ab"), Step::View]);
    assert_eq!(seen[1], Seen::Replied(Ok(Reply::Value(Value::Null))));
    assert_eq!(text(&seen[2]), ungestured("paste ab"));
}

#[test]
fn opening_with_arguments_is_no_gesture_on_the_web_or_the_desktop() {
    let seen = gestured(&[Step::Show(true), Step::Open(&["open", "42"]), Step::View]);
    assert_eq!(seen[1], Seen::Replied(Ok(Reply::Value(Value::Null))));
    let refused = ungestured("open open,42");
    let refused = refused.as_str().expect("a line of text");
    assert_eq!(
        text(&seen[2]),
        json!(format!(
            "{refused} / tx.browse is refused: it is honoured only while the plugin's screen answers a key the user pressed"
        ))
    );
}

#[test]
fn a_dialog_result_after_a_key_is_no_gesture_on_the_web_or_the_desktop() {
    let seen = gestured(&[
        Step::Show(true),
        Step::Key("d"),
        Step::Requests,
        Step::Settle(1, Settlement::Fulfil(Some(json!("typed")))),
        Step::View,
    ]);
    assert_eq!(text(&seen[4]), ungestured("dialog"));
}

impl Page {
    fn store(&mut self, given: &Value) -> Value {
        if self.order(&json!({ "store": given })) == Reply::Waiting {
            for asked in self.asked() {
                let completion = self.respond(asked);
                self.complete(completion).expect("the storage call settles");
            }
        }
        self.shown()
    }
}

fn storing(scope: &str) -> Page {
    asking(Grant {
        storage: Some(scope.to_owned()),
        ..Grant::default()
    })
}

#[test]
fn on_the_web_storage_is_asked_of_the_page_in_the_desktop_s_form() {
    let mut page = storing("tools/notes");
    assert_eq!(
        page.order(&json!({ "store": ["write", "key", { "a": [1, null] }] })),
        Reply::Waiting
    );
    let asked = page.asked();
    assert_eq!(
        (asked[0].kind.as_str(), asked[0].json.as_str()),
        (
            "storage",
            r#"{"op":"write","key":"key","value":{"a":[1,null]}}"#
        )
    );
    let completion = page.respond(asked[0].clone());
    page.complete(completion).expect("the write settles");
    assert_eq!(page.shown(), json!({ "ok": { "absent": true } }));
    assert_eq!(
        page.store(&json!(["read", "key"])),
        json!({ "ok": { "value": { "a": [1, null] } } })
    );
    assert_eq!(
        page.store(&json!(["read", "other"])),
        json!({ "ok": { "absent": true } })
    );
    assert_eq!(
        page.store(&json!(["remove", "key"])),
        json!({ "ok": { "absent": true } })
    );
    assert_eq!(
        page.store(&json!(["remove", "key"])),
        json!({ "ok": { "absent": true } })
    );
    assert_eq!(
        page.store(&json!(["read", "key"])),
        json!({ "ok": { "absent": true } })
    );
}

#[test]
fn the_worker_parses_stored_json_from_utf8_bytes_without_another_round_of_escaping() {
    let mut page = storing("tools/notes");
    let text = r#""\\\"🍏""#;
    page.kept.put("tools/notes", "key", text);
    let delivery = block_on(stored(
        &page.gate,
        Some(&*page.kept),
        r#"{"op":"read","key":"key"}"#,
    ))
    .expect("the stored text");
    assert_eq!(delivery.bytes.as_deref(), Some(text.as_bytes()));
    assert_eq!(delivery.value, Value::Null);
    assert_eq!(
        page.store(&json!(["read", "key"])),
        json!({ "ok": { "value": "\\\"🍏" } })
    );
    page.kept.put("tools/notes", "key", "\u{feff}null");
    assert!(page.store(&json!(["read", "key"]))["error"].is_string());
    page.kept.put("tools/notes", "key", "null");
    assert_eq!(
        page.store(&json!(["read", "key"])),
        json!({ "ok": { "value": null } })
    );
}

#[test]
fn on_the_web_keys_are_listed_sorted_by_code_point_and_by_prefix() {
    let mut page = storing("tools/notes");
    for key in ["chat/2", "chat/10", "settings", "\u{fffd}", "\u{1f600}"] {
        page.store(&json!(["write", key, 1]));
    }
    page.kept.put("other/notes", "chat/3", "1");
    assert_eq!(
        page.store(&json!(["list", "chat/"])),
        json!({ "ok": { "value": ["chat/10", "chat/2"] } })
    );
    assert_eq!(
        page.store(&json!(["list"])),
        json!({ "ok": { "value": ["chat/10", "chat/2", "settings", "\u{fffd}", "\u{1f600}"] } })
    );
    if page.order(&json!({ "listed": "chat/1" })) == Reply::Waiting {
        for asked in page.asked() {
            let completion = page.respond(asked);
            page.complete(completion).expect("the listing settles");
        }
    }
    assert_eq!(
        page.shown(),
        json!({ "ok": { "keys": ["chat/10"], "frozen": true } })
    );
    assert_eq!(
        page.store(&json!(["list", 5])),
        json!({ "error": "tx.storage.list expects a string prefix" })
    );
}

#[test]
fn on_the_web_a_key_or_prefix_with_an_unpaired_surrogate_is_refused_before_the_store() {
    let mut page = storing("tools/notes");
    for (member, what) in [
        ("read", "key"),
        ("write", "key"),
        ("remove", "key"),
        ("list", "prefix"),
    ] {
        if page.order(&json!({ "lone": member })) == Reply::Waiting {
            for asked in page.asked() {
                let completion = page.respond(asked);
                page.complete(completion).expect("the call settles");
            }
        }
        assert_eq!(
            page.shown(),
            json!({ "error": format!("tx.storage.{member} is refused: the {what} contains an unpaired UTF-16 surrogate") })
        );
    }
    assert!(page.kept.is_empty());
}

#[test]
fn on_the_web_a_value_holding_an_unpaired_surrogate_reads_back_exactly() {
    let mut page = storing("tools/notes");
    assert_eq!(page.order(&json!({ "unpaired": true })), Reply::Waiting);
    let mut asked = page.asked();
    assert_eq!(
        asked[0].json,
        r#"{"op":"write","key":"k","value":{"list":["\udc00x",{"\ud83d":"z\ud800"}],"pair":"😀"}}"#
    );
    while !asked.is_empty() {
        for request in asked {
            let completion = page.respond(request);
            page.complete(completion).expect("the storage call settles");
        }
        asked = page.asked();
    }
    assert_eq!(
        page.shown(),
        json!({ "ok": { "same": true, "unit": 0xdc00, "named": 0xd83d } })
    );
}

#[test]
fn on_the_web_a_value_too_deep_for_the_isolate_to_parse_rejects_the_read() {
    let mut page = storing("tools/notes");
    page.kept.put(
        "tools/notes",
        "deep",
        &format!("{}{}", "[".repeat(100_000), "]".repeat(100_000)),
    );
    page.kept.put("tools/notes", "shallow", "1");
    assert_eq!(
        page.store(&json!(["read", "deep"])),
        json!({ "error": "Maximum call stack size exceeded" })
    );
    assert_eq!(
        page.store(&json!(["read", "shallow"])),
        json!({ "ok": { "value": 1 } })
    );
}

#[test]
fn on_the_web_two_plugins_writing_one_key_each_read_their_own_value() {
    let mut notes = storing("tools/notes");
    let mut board = storing("other/notes");
    board.kept = Rc::clone(&notes.kept);
    notes.store(&json!(["write", "settings", "notes"]));
    board.store(&json!(["write", "settings", "board"]));
    assert_eq!(
        notes.store(&json!(["read", "settings"])),
        json!({ "ok": { "value": "notes" } })
    );
    assert_eq!(
        board.store(&json!(["read", "settings"])),
        json!({ "ok": { "value": "board" } })
    );
    assert_eq!(
        board.store(&json!(["list"])),
        json!({ "ok": { "value": ["settings"] } })
    );
}

#[test]
fn on_the_web_a_write_past_a_bound_is_refused_alike() {
    let mut page = storing("tools/notes");
    for index in 0..3 {
        page.kept.put("tools/notes", &format!("k{index}"), "1");
    }
    page.kept
        .values
        .borrow_mut()
        .extend((3..KEYS_BOUND).map(|index| {
            (
                (String::from("other/notes"), format!("k{index}")),
                String::from("1"),
            )
        }));
    assert_eq!(
        page.store(&json!(["write", "more", 1])),
        json!({ "error": many_keys() })
    );
    assert_eq!(
        page.store(&json!(["write", "k".repeat(81), 1])),
        json!({ "error": long_key(81) })
    );
}

#[test]
fn on_the_web_a_value_json_cannot_represent_never_reaches_the_page() {
    let mut page = storing("tools/notes");
    page.order(&json!({ "cyclic": true }));
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.storage.write cannot store the value: value.self refers to a node that contains it" })
    );
    page.order(&json!({ "lost": true }));
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.storage.write cannot store the value: value.lost is undefined" })
    );
    assert_eq!(page.asked(), []);
    assert!(page.kept.is_empty());
}

fn every_storage_call() -> [Value; 5] {
    [
        json!(["read", "key"]),
        json!(["write", "key", 1]),
        json!(["remove", "key"]),
        json!(["list"]),
        json!(["list", "k"]),
    ]
}

#[test]
fn on_the_web_an_unapproved_plugin_stores_and_lists_nothing() {
    let mut page = asking(Grant::default());
    for given in every_storage_call() {
        assert_eq!(page.store(&given), web_refused("storage"));
    }
    assert!(page.kept.is_empty());
}

#[test]
fn on_the_web_a_browser_without_indexed_db_refuses_every_storage_call() {
    let mut page = storing("tools/notes");
    *page.kept.absent.borrow_mut() = Some(String::from(
        "this browser offers no IndexedDB to keep values in",
    ));
    for given in every_storage_call() {
        assert_eq!(
            page.store(&given),
            json!({ "error": "tx.storage is refused: this target does not provide the storage capability: this browser offers no IndexedDB to keep values in" })
        );
    }
    assert!(page.kept.is_empty());
}

#[test]
fn on_the_web_a_bad_key_or_prefix_is_refused_before_indexed_db_is_looked_for() {
    let mut page = storing("tools/notes");
    *page.kept.absent.borrow_mut() = Some(String::from(
        "this browser offers no IndexedDB to keep values in",
    ));
    for (member, what) in [
        ("read", "key"),
        ("write", "key"),
        ("remove", "key"),
        ("list", "prefix"),
    ] {
        if page.order(&json!({ "lone": member })) == Reply::Waiting {
            for asked in page.asked() {
                let completion = page.respond(asked);
                page.complete(completion).expect("the call settles");
            }
        }
        assert_eq!(
            page.shown(),
            json!({ "error": format!("tx.storage.{member} is refused: the {what} contains an unpaired UTF-16 surrogate") })
        );
    }
    assert_eq!(
        page.store(&json!(["write", "k".repeat(81), 1])),
        json!({ "error": long_key(81) })
    );
    assert!(page.kept.is_empty());
}

fn every_failure_rejected() -> Value {
    let thrown = [
        "write getter",
        "write trap",
        "fetch getter",
        "fetch trap",
        "headers getter",
        "headers trap",
        "exec getter",
        "exec trap",
        "spawn getter",
        "spawn trap",
    ];
    let mut outcomes = serde_json::Map::new();
    for probe in [
        "read", "remove", "list", "key", "write", "fetch", "headers", "body", "exec", "args",
        "spawn",
    ] {
        for input in ["getter", "trap", "revoked", "number"] {
            let name = format!("{probe} {input}");
            let mut outcome = String::from("rejected TypeError");
            if thrown.contains(&name.as_str()) {
                outcome = format!("rejected {input}");
            }
            outcomes.insert(name, Value::String(outcome));
        }
    }
    Value::Object(outcomes)
}

#[test]
fn on_the_web_a_throwing_getter_a_throwing_proxy_or_a_wrong_argument_rejects_and_never_throws() {
    let mut page = asking(Grant::default());
    assert_eq!(
        page.order(&json!({ "hostile": true })),
        Reply::Value(Value::Null)
    );
    assert_eq!(page.shown(), json!({ "ok": every_failure_rejected() }));
    assert_eq!(page.asked(), []);
}

const PROVIDING: &str = r#"
tx.provide({
  count(call, text) {
    return { from: `${call.caller.plugin} of ${call.caller.marketplace}`, words: text.split(" ").length };
  },
  refused() {
    try {
      tx.use("other");
      return "allowed";
    } catch (error) {
      return String(error);
    }
  },
  calls() {
    tx.use("words").count("a b");
    return "asked";
  },
});
"#;

fn provider_steps(isolate: &mut impl Dialogs) -> Vec<Seen> {
    let caller = json!({ "marketplace": "notes", "plugin": "issues" });
    let mut seen = Vec::new();
    for (id, function, args) in [
        (1, "count", json!(["a b c"])),
        (2, "refused", json!([])),
        (3, "nosuch", json!([])),
        (4, "calls", json!([])),
    ] {
        seen.push(Seen::Replied(isolate.call(
            Offer::Provider,
            "",
            &[json!(id), caller.clone(), json!(function), args],
        )));
        seen.push(Seen::Asked(isolate.requests()));
    }
    seen
}

fn providers(source: &str) -> (DesktopIsolate, Page) {
    providers_granted(
        source,
        &Desktop::new(VERSION, ample()),
        &Grant {
            uses: vec![String::from("words")],
            ..Grant::default()
        },
    )
}

fn providers_granted(source: &str, engine: &Desktop, grant: &Grant) -> (DesktopIsolate, Page) {
    let files = [("index.ts", source)];
    let marketplace = Marketplace::new(&files);
    let desktop = engine
        .start(&Plugin {
            provides: true,
            grant: grant.clone(),
            ..marketplace.plugin("index.ts")
        })
        .expect("the provider starts on the desktop");
    let page = Page::declared(
        &files,
        "index.ts",
        ample(),
        Gate::new(grant.clone(), Target::Web),
        true,
    )
    .expect("the provider starts on the web");
    assert!(page.offered.provider);
    (desktop, page)
}

#[test]
fn a_provider_answers_and_uses_only_what_it_declares_on_the_web_as_on_the_desktop() {
    let (mut desktop, mut page) = providers(PROVIDING);
    let on_desktop = provider_steps(&mut desktop);
    let on_the_web = provider_steps(&mut page);
    assert_eq!(on_the_web, on_desktop);
    let answer = |id: u64, ok: bool, value: Value| HostRequest {
        id,
        member: String::from("answer"),
        argument: json!({ "call": id.min(4), "ok": ok, "value": value }),
    };
    let returned = || Seen::Replied(Ok(Reply::Value(Value::Null)));
    assert_eq!(
        on_the_web,
        [
            returned(),
            Seen::Asked(Ok(vec![answer(
                1,
                true,
                json!({ "from": "issues of notes", "words": 3 })
            )])),
            returned(),
            Seen::Asked(Ok(vec![answer(
                2,
                true,
                json!(
                    "Error: tx.use is refused: the plugin's manifest does not declare that it uses \"other\""
                )
            )])),
            returned(),
            Seen::Asked(Ok(vec![answer(
                3,
                false,
                json!("the provider offers no function named nosuch")
            )])),
            returned(),
            Seen::Asked(Ok(vec![
                HostRequest {
                    id: 4,
                    member: String::from("call"),
                    argument: json!({ "provider": "words", "function": "count", "args": ["a b"] }),
                },
                answer(5, true, json!("asked")),
            ])),
        ]
    );
}

const UNCOPYABLE: &str = r#"
const revoked = (): object => {
  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  return proxy;
};
const broken: Record<string, () => unknown> = {
  getter: () => ({
    get bad(): never {
      throw new Error("getter broke");
    },
  }),
  trap: () =>
    new Proxy(
      {},
      {
        getPrototypeOf(): never {
          throw new Error("trap broke");
        },
      },
    ),
  revoked: () => revoked(),
  nested: () => ({ inner: revoked() }),
  species: () => {
    const promise = Promise.resolve("species");
    Object.defineProperty(promise, "constructor", {
      get(): never {
        throw new Error("constructor broke");
      },
    });
    return promise;
  },
};
tx.provide({
  returns: (_call: Call, kind: string) => broken[kind](),
  later: (_call: Call, kind: string) => Promise.resolve().then(() => broken[kind]()),
  fine: () => Promise.resolve().then(() => "fine"),
  sends: (_call: Call, kind: string) =>
    tx
      .use<{ count: (value: unknown) => Promise<unknown> }>("words")
      .count(broken[kind]())
      .then(
        () => "sent",
        (error: unknown) => `rejected: ${String(error)}`,
      ),
});
"#;

fn unmade(isolate: &mut impl Dialogs) -> Vec<HostRequest> {
    let asked = isolate.requests().expect("the requests are read");
    let mut seen = Vec::new();
    for request in asked {
        if request.argument == json!({ "provider": "words" }) {
            isolate
                .settle(request.id, &Settlement::Fulfil(None))
                .expect("the call is settled");
        } else {
            seen.push(request);
        }
    }
    seen.extend(isolate.requests().expect("the requests are read"));
    seen
}

fn uncopyable_steps(isolate: &mut impl Dialogs) -> Vec<Seen> {
    let caller = json!({ "marketplace": "notes", "plugin": "issues" });
    let mut call = |id: u64, function: &str, kind: &str| {
        isolate.call(
            Offer::Provider,
            "",
            &[json!(id), caller.clone(), json!(function), json!([kind])],
        )
    };
    let mut seen = Vec::new();
    let mut id = 0;
    for kind in ["getter", "trap", "revoked", "nested", "species"] {
        for function in ["returns", "later", "sends"] {
            id += 2;
            seen.push(Seen::Replied(call(id - 1, function, kind)));
            seen.push(Seen::Replied(call(id, "fine", kind)));
        }
    }
    seen.push(Seen::Asked(Ok(unmade(isolate))));
    seen
}

#[test]
fn a_value_that_cannot_be_copied_rejects_only_its_own_call_on_the_web_as_on_the_desktop() {
    let (mut desktop, mut page) = providers(UNCOPYABLE);
    let on_desktop = uncopyable_steps(&mut desktop);
    let on_the_web = uncopyable_steps(&mut page);
    assert_eq!(on_the_web, on_desktop);
    let Some(Seen::Asked(Ok(asked))) = on_the_web.last() else {
        panic!("the answers are asked for, not {on_the_web:?}");
    };
    let answers: Vec<(u64, bool, String)> = asked
        .iter()
        .map(|request| {
            let argument = &request.argument;
            (
                argument["call"].as_u64().unwrap_or_default(),
                argument["ok"].as_bool().unwrap_or_default(),
                argument["value"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let unplain =
        |reason: &str| format!("the provider returned a value that is not plain data: {reason}");
    let mut expected = Vec::new();
    for (index, (returned, sent)) in [
        (unplain("getter broke"), "rejected: Error: getter broke"),
        (unplain("trap broke"), "rejected: Error: trap broke"),
        (
            String::from("revoked proxy"),
            "rejected: TypeError: revoked proxy",
        ),
        (
            unplain("revoked proxy"),
            "rejected: TypeError: revoked proxy",
        ),
        (
            String::from("constructor broke"),
            "rejected: TypeError: words.count expects plain data: arguments[0] is an instance of Promise",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let base = 6 * u64::try_from(index).unwrap_or_default();
        expected.push((base + 1, false, returned.clone()));
        expected.push((base + 3, false, returned));
        expected.push((base + 5, true, sent.to_owned()));
        for fine in [2, 4, 6] {
            expected.push((base + fine, true, String::from("fine")));
        }
    }
    expected.sort();
    let mut answered = answers;
    answered.sort();
    assert_eq!(answered, expected);
}

const INEXACT: &str = r#"
const kinds: Record<string, () => unknown> = {
  nan: () => ({ value: Number.NaN }),
  infinity: () => [Number.POSITIVE_INFINITY],
  negative: () => ({ deep: [Number.NEGATIVE_INFINITY] }),
  property: () => ({ kept: 1, lost: undefined }),
  element: () => [1, undefined],
  zero: () => ({ zero: -0 }),
  surrogate: () => ({ text: "a\ud800" }),
  key: () => ({ ["k\udc00"]: 1 }),
  nothing: () => undefined,
  exact: () => ({ tiny: 1.0715660391465826e-75, marked: { "tx:undefined": ["kept"], kept: 1 }, pair: "😀", zero: 0 }),
};
type Words = Record<string, (value?: unknown) => Promise<unknown>>;
const told = (sent: Promise<unknown>): Promise<string> =>
  sent.then(
    () => "sent",
    (error: unknown) => `rejected: ${String(error)}`,
  );
tx.provide({
  returns: (_call: Call, kind: string) => kinds[kind](),
  sends: (_call: Call, kind: string) => told(tx.use<Words>("words").count(kinds[kind]())),
  throws: () => {
    throw new Error("broke \ud800");
  },
  named: () => told(tx.use<Words>("words")["count\udfff"]()),
});
"#;

const INEXACT_KINDS: [&str; 10] = [
    "nan",
    "infinity",
    "negative",
    "property",
    "element",
    "zero",
    "surrogate",
    "key",
    "nothing",
    "exact",
];

fn inexact_steps(isolate: &mut impl Dialogs) -> Vec<Seen> {
    let caller = json!({ "marketplace": "notes", "plugin": "issues" });
    let mut call = |id: u64, function: &str, kind: &str| {
        isolate.call(
            Offer::Provider,
            "",
            &[json!(id), caller.clone(), json!(function), json!([kind])],
        )
    };
    let mut seen = Vec::new();
    let mut id = 0;
    for kind in INEXACT_KINDS {
        for function in ["returns", "sends"] {
            id += 1;
            seen.push(Seen::Replied(call(id, function, kind)));
        }
    }
    seen.push(Seen::Replied(call(101, "throws", "")));
    seen.push(Seen::Replied(call(102, "named", "")));
    seen.push(Seen::Asked(Ok(unmade(isolate))));
    seen
}

type Answered = BTreeMap<u64, (bool, Value)>;

fn inexact_answers(asked: &[HostRequest]) -> (Answered, Vec<Value>) {
    let mut answers = BTreeMap::new();
    let mut sent = Vec::new();
    for request in asked {
        let argument = &request.argument;
        match request.member.as_str() {
            "answer" => {
                let call = argument["call"].as_u64().unwrap_or_default();
                answers.insert(
                    call,
                    (argument["ok"] == json!(true), argument["value"].clone()),
                );
            }
            _ => sent.push(argument.clone()),
        }
    }
    (answers, sent)
}

fn inexact_expected(exact: &Value) -> Answered {
    let unplain = |reason: &str| {
        json!(format!(
            "the provider returned a value that is not plain data: {reason}"
        ))
    };
    let refused = |reason: &str| {
        json!(format!(
            "rejected: TypeError: words.count expects plain data: {reason}"
        ))
    };
    BTreeMap::from([
        (1, (false, unplain("result.value is not a finite number"))),
        (
            2,
            (true, refused("arguments[0].value is not a finite number")),
        ),
        (3, (false, unplain("result[0] is not a finite number"))),
        (4, (true, refused("arguments[0][0] is not a finite number"))),
        (5, (false, unplain("result.deep[0] is not a finite number"))),
        (
            6,
            (true, refused("arguments[0].deep[0] is not a finite number")),
        ),
        (7, (false, unplain("result.lost is undefined"))),
        (8, (true, refused("arguments[0].lost is undefined"))),
        (9, (false, unplain("result[1] is undefined"))),
        (10, (true, refused("arguments[0][1] is undefined"))),
        (11, (false, unplain("result.zero is negative zero"))),
        (12, (true, refused("arguments[0].zero is negative zero"))),
        (
            13,
            (false, unplain("result.text holds an unpaired surrogate")),
        ),
        (
            14,
            (
                true,
                refused("arguments[0].text holds an unpaired surrogate"),
            ),
        ),
        (
            15,
            (
                false,
                unplain("a key of result holds an unpaired surrogate"),
            ),
        ),
        (
            16,
            (
                true,
                refused("a key of arguments[0] holds an unpaired surrogate"),
            ),
        ),
        (17, (true, Value::Null)),
        (18, (true, refused("arguments[0] is undefined"))),
        (19, (true, exact.clone())),
        (101, (false, json!("broke \u{fffd}"))),
        (
            102,
            (
                true,
                json!(
                    "rejected: TypeError: tx.use(\"words\") cannot call a function whose name holds an unpaired surrogate"
                ),
            ),
        ),
    ])
}

#[test]
fn a_value_json_cannot_carry_exactly_is_refused_both_ways_on_the_web_as_on_the_desktop() {
    let (mut desktop, mut page) = providers(INEXACT);
    let on_desktop = inexact_steps(&mut desktop);
    let on_the_web = inexact_steps(&mut page);
    assert_eq!(on_the_web, on_desktop);
    let Some(Seen::Asked(Ok(asked))) = on_the_web.last() else {
        panic!("the answers are asked for, not {on_the_web:?}");
    };
    let (answers, sent) = inexact_answers(asked);
    let exact = json!({
        "tiny": 1.071_566_039_146_582_6e-75,
        "marked": { "tx:undefined": ["kept"], "kept": 1 },
        "pair": "\u{1f600}",
        "zero": 0,
    });
    let expected = inexact_expected(&exact);
    assert_eq!(answers, expected);
    assert_eq!(
        sent,
        [json!({ "provider": "words", "function": "count", "args": [exact] })]
    );
    let tiny = sent[0]["args"][0]["tiny"].as_f64().unwrap_or_default();
    assert_eq!(tiny.to_bits(), 1.071_566_039_146_582_6e-75_f64.to_bits());
}

const PLAIN_KINDS: &str = r#"
const lone = "k\ud800";
const log: string[] = [];
const named = (target: object, names: string[]): unknown =>
  new Proxy(target, { ownKeys: () => names });
const sized = (target: unknown[], length: number, names?: string[]): unknown =>
  new Proxy(target, {
    get: (held: unknown[], key: string | symbol): unknown =>
      key === "length" ? length : Reflect.get(held, key),
    ownKeys: (held: unknown[]) => [...(names ?? Reflect.ownKeys(held))],
    getOwnPropertyDescriptor: (held: unknown[], key: string | symbol) =>
      Reflect.getOwnPropertyDescriptor(held, key) ??
      { value: 1, writable: true, enumerable: true, configurable: true },
  });
const extra = (name: string): unknown => Object.assign(new Array(200).fill(1), { [name]: 1 });
const ring = (levels: number): unknown => {
  const innermost: unknown[] = [];
  let value: unknown[] = innermost;
  for (let level = 1; level < levels; level += 1) {
    value = [value];
  }
  innermost.push(value);
  return value;
};
const looped = (rest: object): unknown => {
  const value: Record<string, unknown> = { ...rest, inner: {} };
  value.inner = { back: [value] };
  return value;
};
const throwing = (rest: object): unknown =>
  Object.defineProperty({ ...rest }, "broken", {
    enumerable: true,
    get: () => {
      log.push("broken");
      throw new Error("getter broke");
    },
  });
const watched = (name: string, target: object): unknown =>
  new Proxy(target, {
    getPrototypeOf: (held: object) => {
      log.push(`${name} prototype`);
      return Reflect.getPrototypeOf(held);
    },
    ownKeys: (held: object) => {
      log.push(`${name} keys`);
      return Reflect.ownKeys(held);
    },
    getOwnPropertyDescriptor: (held: object, key: string | symbol) => {
      log.push(`${name} has ${String(key)}`);
      return Reflect.getOwnPropertyDescriptor(held, key);
    },
    get: (held: object, key: string | symbol) => {
      log.push(`${name} reads ${String(key)}`);
      return Reflect.get(held, key);
    },
  });
const kinds: Record<string, () => unknown> = {
  "number then function": () => ({ bad: Number.NaN, list: [1, () => 1] }),
  "undefined then symbol": () => [undefined, { deep: Symbol("s") }],
  "zero then cycle": () => looped({ bad: -0 }),
  "number then cycle": () => looped({ bad: Number.POSITIVE_INFINITY }),
  "key then instance": () => ({ [lone]: 1, at: new Date(0) }),
  "number then getter": () => throwing({ bad: Number.NaN }),
  "surrogate then getter": () => [[lone], throwing({})],
  "function then getter": () => throwing({ bad: () => 1 }),
  "undefined then number": () => ({ a: [0, { b: undefined }], c: Number.NaN }),
  "surrogate then number": () => ({ text: lone, n: Number.NaN }),
  "zero then undefined": () => [-0, undefined],
  "key and its value": () => ({ fine: 1, [lone]: -0 }),
  "value then key": () => ({ a: undefined, [lone]: 1 }),
  "key then value": () => ({ [lone]: 1, a: undefined }),
  "inner value then outer key": () => ({ a: { b: [-0] }, [lone]: 1 }),
  "unordered values": () => named({ 1: Number.NaN, b: undefined }, ["b", "1"]),
  "unordered functions": () => named({ 1: () => 1, b: Symbol("s") }, ["b", "1"]),
  "whole key": () => ({ 2: 1, 1: Number.NaN, "01": undefined }),
  "own __proto__": () => ({ ["__proto__"]: { b: [undefined] } }),
  "function in own __proto__": () => ({ ["__proto__"]: { b: [() => 1] } }),
  "mixed path": () => ({ a: [0, { b: undefined }] }),
  "mixed path to a function": () => ({ a: [0, { b: [[() => 1]] }] }),
  "array key 1e2": () => extra("1e2"),
  "array key -0": () => extra("-0"),
  "array key -1": () => extra("-1"),
  "array key empty": () => extra(""),
  "array key 01": () => extra("01"),
  "array key 00": () => extra("00"),
  "array key 1.5": () => extra("1.5"),
  "array key spaced": () => extra(" 1"),
  "array key after a value": () => Object.assign([Number.NaN, () => 1], { x: 1 }),
  "array key past a short length": () => sized([1, 2], 1),
  "array key at a fractional length": () => sized([1, 2, 3], 1.5),
  "array key Infinity": () => sized([], Number.NaN, ["length", "Infinity"]),
  "array of missing length": () => sized([7, () => 1], Number.NaN),
  "array of fractional length": () => sized([7, 8], 1.5),
  "array of negative length": () => sized([], -1),
  "array key in exponent form": () => sized([], Number.NaN, ["length", "1e+21"]),
  "array keys beyond every array": () =>
    sized([], Number.NaN, ["length", "4294967295", "9007199254740991", "100000000000000000000"]),
  "array key rounded": () => sized([], Number.NaN, ["length", "9007199254740993"]),
  "array keys out of order": () => sized([5, 6, 7], 3, ["length", "2", "0", "1"]),
  "array key repeated by position": () => sized([5, 6, 7], 3, ["length", "1", "7"]),
  "kept __proto__": () => ({ ["__proto__"]: { b: 1 }, 2: "two", 1: "one" }),
  "ring inside the bound": () => ring(63),
  "ring at the bound": () => ring(64),
  "watched values": () => [
    watched("outer", {
      bad: Number.NaN,
      list: watched("list", [undefined, 2]),
      inner: watched("inner", { [""]: undefined }),
      last: -0,
    }),
  ],
  "watched to a function": () => [
    watched("outer", { bad: Number.NaN, list: watched("list", [() => 1, 2]), last: 1 }),
  ],
  "watched with a bad array key": () => [
    watched("outer", { list: watched("list", Object.assign([1], { x: 1, y: 2 })), last: 1 }),
  ],
  logged: () => log.splice(0).join(", "),
};
"#;

const PLAIN_CALLS: &str = r#"
tx.provide({
  returns: (_call: Call, kind: string) => kinds[kind](),
  sends: (_call: Call, kind: string) =>
    tx.use<{ count: (value: unknown) => Promise<unknown> }>("words").count(kinds[kind]()),
  stores: (_call: Call, kind: string) => tx.storage.write("kept", kinds[kind]()),
  logged: () => kinds.logged(),
});
"#;

const PLAIN_RESULT: &str = "tx.command((invocation) => kinds[invocation.args[0]]());\n";

const UNSHELVED: &str =
    "tx.storage is refused: this target does not provide the storage capability";

#[derive(Default)]
struct Ledger(Mutex<Vec<String>>);

impl Shelf for Ledger {
    fn read(&self, _scope: &str, _key: &str) -> Shelving<Option<String>> {
        kept(None)
    }

    fn write(&self, _scope: &str, _key: &str, value: &str, _admit: Admit) -> Shelving<()> {
        self.0.lock().expect("the ledger").push(value.to_owned());
        kept(())
    }

    fn remove(&self, _scope: &str, _key: &str) -> Shelving<()> {
        kept(())
    }

    fn keys(&self, _scope: &str) -> Shelving<Vec<String>> {
        kept(Vec::new())
    }
}

#[derive(Debug, Default, PartialEq)]
struct Handed {
    answer: Option<(bool, Value)>,
    sent: Vec<Value>,
    written: Vec<String>,
}

type Writes<I> = Box<dyn Fn(&mut I) -> Vec<String>>;

struct Walker<I> {
    isolate: I,
    writes: Writes<I>,
    calls: u64,
}

impl<I: Dialogs> Walker<I> {
    fn new(isolate: I, writes: impl Fn(&mut I) -> Vec<String> + 'static) -> Self {
        Self {
            isolate,
            writes: Box::new(writes),
            calls: 0,
        }
    }

    fn call(&mut self, function: &str, kind: &str) -> Handed {
        self.calls += 1;
        let caller = json!({ "marketplace": "notes", "plugin": "issues" });
        self.isolate
            .call(
                Offer::Provider,
                "",
                &[json!(self.calls), caller, json!(function), json!([kind])],
            )
            .expect("the provider is called");
        let mut handed = self.requested();
        handed.written = (self.writes)(&mut self.isolate);
        handed
    }

    fn requested(&mut self) -> Handed {
        let mut handed = Handed::default();
        for request in unmade(&mut self.isolate) {
            let argument = request.argument;
            if request.member == "answer" {
                assert_eq!(argument["call"], json!(self.calls));
                handed.answer = Some((argument["ok"] == json!(true), argument["value"].clone()));
            } else {
                handed.sent.push(argument);
            }
        }
        handed
    }

    fn log(&mut self) -> Value {
        let (ok, log) = self.call("logged", "").answer.expect("the log is answered");
        assert!(ok);
        log
    }
}

fn page_writes(page: &mut Page) -> Vec<String> {
    page.asked()
        .into_iter()
        .map(|asked| {
            assert_eq!(asked.kind, "storage");
            asked
                .json
                .strip_prefix(r#"{"op":"write","key":"kept","value":"#)
                .and_then(|rest| rest.strip_suffix('}'))
                .expect("a write under the key")
                .to_owned()
        })
        .collect()
}

fn walker_isolates(engine: &Desktop) -> (DesktopIsolate, Page) {
    providers_granted(
        &format!("{PLAIN_KINDS}{PLAIN_CALLS}"),
        engine,
        &Grant {
            uses: vec![String::from("words")],
            storage: Some(String::from("tools/notes")),
            ..Grant::default()
        },
    )
}

fn plain_walkers() -> (Walker<DesktopIsolate>, Walker<Page>) {
    let ledger = Arc::new(Ledger::default());
    let shelf = Arc::clone(&ledger);
    let (desktop, page) = walker_isolates(&Desktop::new(VERSION, ample()).storing(shelf));
    (
        Walker::new(desktop, move |_| {
            std::mem::take(&mut *ledger.0.lock().expect("the ledger"))
        }),
        Walker::new(page, page_writes),
    )
}

fn plain_results(kinds: &[&str]) -> Vec<Result<Reply, Failure>> {
    let source = format!("{PLAIN_KINDS}{PLAIN_RESULT}");
    let calls: Vec<_> = kinds
        .iter()
        .map(|kind| (Offer::Command, "", json!([{ "args": [kind] }])))
        .collect();
    parity(&[("index.ts", &source)], &calls).1
}

fn copied_problem(kind: &str) -> String {
    plain_results(&[kind])
        .remove(0)
        .expect_err("the result is refused")
        .message
}

#[derive(Clone, Copy)]
enum Walk<'a> {
    Accepted(&'a str),
    Refused(&'a str),
}

fn refused_with(message: &str) -> Handed {
    Handed {
        answer: Some((false, json!(message))),
        ..Handed::default()
    }
}

fn walk_refused(function: &str, problem: &str) -> Handed {
    let (root, prefix) = match function {
        "stores" => ("value", "tx.storage.write cannot store the value: "),
        "returns" => (
            "result",
            "the provider returned a value that is not plain data: ",
        ),
        _ => ("arguments[0]", "words.count expects plain data: "),
    };
    refused_with(&format!("{prefix}{}", problem.replace('@', root)))
}

fn walk_accepted(function: &str, copy: &str) -> Handed {
    let value = || serde_json::from_str::<Value>(copy).expect("the copy is JSON");
    match function {
        "stores" => Handed {
            written: vec![copy.to_owned()],
            ..Handed::default()
        },
        "returns" => Handed {
            answer: Some((true, value())),
            ..Handed::default()
        },
        _ => Handed {
            sent: vec![json!({ "provider": "words", "function": "count", "args": [value()] })],
            ..Handed::default()
        },
    }
}

fn assert_walked(cases: &[(&str, Walk<'_>, Walk<'_>)]) {
    let (mut desktop, mut page) = plain_walkers();
    for (kind, stored, carried) in cases {
        for (function, walk) in [("stores", stored), ("returns", carried), ("sends", carried)] {
            let expected = || match walk {
                Walk::Accepted(copy) => walk_accepted(function, copy),
                Walk::Refused(problem) => walk_refused(function, problem),
            };
            assert_eq!(
                desktop.call(function, kind),
                expected(),
                "{function} {kind}"
            );
            assert_eq!(page.call(function, kind), expected(), "{function} {kind}");
        }
    }
}

fn assert_copy_refused(kind: &str, problem: &str) {
    assert_eq!(
        copied_problem(kind),
        format!(
            "the plugin returned a value that is not plain data: {}",
            problem.replace('@', "root")
        ),
        "{kind}"
    );
}

fn assert_refused_everywhere(cases: &[(&str, &str)]) {
    for (kind, problem) in cases {
        assert_walked(&[(*kind, Walk::Refused(problem), Walk::Refused(problem))]);
        assert_copy_refused(kind, problem);
    }
}

#[test]
fn a_member_that_is_not_plain_data_is_reported_over_an_earlier_value_json_cannot_hold() {
    assert_refused_everywhere(&[
        ("number then function", "@.list[1] is a function"),
        ("undefined then symbol", "@[1].deep is a symbol"),
        (
            "zero then cycle",
            "@.inner.back[0] refers to a node that contains it",
        ),
        (
            "number then cycle",
            "@.inner.back[0] refers to a node that contains it",
        ),
        ("key then instance", "@.at is an instance of Date"),
        ("array key after a value", "@ is not a plain array"),
    ]);
}

#[test]
fn a_getter_that_throws_wins_over_an_earlier_value_json_cannot_hold_but_not_over_a_function() {
    let (mut desktop, mut page) = plain_walkers();
    for kind in ["number then getter", "surrogate then getter"] {
        for (function, message) in [
            ("stores", "getter broke"),
            (
                "returns",
                "the provider returned a value that is not plain data: getter broke",
            ),
            ("sends", "getter broke"),
        ] {
            let expected = || refused_with(message);
            assert_eq!(
                desktop.call(function, kind),
                expected(),
                "{function} {kind}"
            );
            assert_eq!(page.call(function, kind), expected(), "{function} {kind}");
        }
        assert_eq!(copied_problem(kind), "Error: getter broke");
    }
    let reads = json!("broken, broken, broken, broken, broken, broken");
    assert_eq!([desktop.log(), page.log()], [reads.clone(), reads]);
    for function in ["stores", "returns", "sends"] {
        desktop.call(function, "function then getter");
        page.call(function, "function then getter");
    }
    assert_eq!([desktop.log(), page.log()], [json!(""), json!("")]);
    assert_refused_everywhere(&[("function then getter", "@.bad is a function")]);
}

#[test]
fn the_first_of_several_values_json_cannot_hold_is_the_one_reported() {
    use Walk::{Accepted, Refused};
    let key = Refused("a key of @ holds an unpaired surrogate");
    assert_walked(&[
        (
            "undefined then number",
            Refused("@.a[1].b is undefined"),
            Refused("@.a[1].b is undefined"),
        ),
        (
            "surrogate then number",
            Refused("@.n is not a finite number"),
            Refused("@.text holds an unpaired surrogate"),
        ),
        (
            "zero then undefined",
            Refused("@[1] is undefined"),
            Refused("@[0] is negative zero"),
        ),
        (
            "key and its value",
            Accepted(r#"{"fine":1,"k\ud800":0}"#),
            key,
        ),
        (
            "value then key",
            Refused("@.a is undefined"),
            Refused("@.a is undefined"),
        ),
        ("key then value", Refused("@.a is undefined"), key),
        (
            "inner value then outer key",
            Accepted(r#"{"a":{"b":[0]},"k\ud800":1}"#),
            Refused("@.a.b[0] is negative zero"),
        ),
        (
            "whole key",
            Refused("@.1 is not a finite number"),
            Refused("@.1 is not a finite number"),
        ),
        (
            "own __proto__",
            Refused("@.__proto__.b[0] is undefined"),
            Refused("@.__proto__.b[0] is undefined"),
        ),
        (
            "mixed path",
            Refused("@.a[1].b is undefined"),
            Refused("@.a[1].b is undefined"),
        ),
    ]);
    assert_eq!(
        plain_results(&[
            "undefined then number",
            "zero then undefined",
            "own __proto__"
        ]),
        [
            json!({ "a": [0, {}], "c": null }),
            json!([0, null]),
            json!({ "__proto__": { "b": [null] } }),
        ]
        .map(|copy| Ok(Reply::Value(copy)))
    );
    assert_refused_everywhere(&[
        (
            "function in own __proto__",
            "@.__proto__.b[0] is a function",
        ),
        ("mixed path to a function", "@.a[1].b[0][0] is a function"),
    ]);
}

#[test]
fn a_proxy_naming_whole_keys_last_is_read_in_its_order_and_reported_in_the_copy_s() {
    let number = Walk::Refused("@.1 is not a finite number");
    assert_walked(&[("unordered values", number, number)]);
    assert_refused_everywhere(&[("unordered functions", "@.b is a symbol")]);
}

#[test]
fn an_array_holding_any_name_but_its_own_whole_indices_is_refused() {
    let cases = [
        "array key 1e2",
        "array key -0",
        "array key -1",
        "array key empty",
        "array key 01",
        "array key 00",
        "array key 1.5",
        "array key spaced",
        "array key past a short length",
        "array key at a fractional length",
        "array key Infinity",
        "array key rounded",
        "array key repeated by position",
    ]
    .map(|kind| (kind, "@ is not a plain array"));
    assert_refused_everywhere(&cases);
}

#[test]
fn an_array_is_copied_up_to_the_length_it_reports_and_a_key_keeps_its_name() {
    for (kind, copy) in [
        ("array of missing length", "[]"),
        ("array of fractional length", "[7,8]"),
        ("array of negative length", "[]"),
        ("array key in exponent form", "[]"),
        ("array keys beyond every array", "[]"),
        ("array keys out of order", "[5,6,7]"),
        (
            "kept __proto__",
            r#"{"1":"one","2":"two","__proto__":{"b":1}}"#,
        ),
    ] {
        let value = serde_json::from_str(copy).expect("the copy is JSON");
        assert_eq!(plain_results(&[kind]), [Ok(Reply::Value(value))], "{kind}");
        assert_walked(&[(kind, Walk::Accepted(copy), Walk::Accepted(copy))]);
    }
}

#[test]
fn storage_a_target_does_not_provide_is_reported_only_for_a_value_it_could_keep() {
    let (desktop, page) = walker_isolates(&Desktop::new(VERSION, ample()));
    let mut desktop = Walker::new(desktop, |_| Vec::new());
    *page.kept.absent.borrow_mut() = Some(String::from("no database"));
    let mut page = Walker::new(page, page_writes);
    for (kind, problem) in [
        ("mixed path", "@.a[1].b is undefined"),
        ("mixed path to a function", "@.a[1].b[0][0] is a function"),
    ] {
        let expected = || walk_refused("stores", problem);
        assert_eq!(desktop.call("stores", kind), expected(), "{kind}");
        assert_eq!(page.call("stores", kind), expected(), "{kind}");
    }
    let kind = "array of fractional length";
    assert_eq!(desktop.call("stores", kind), refused_with(UNSHELVED));
    page.writes = Box::new(|_| Vec::new());
    assert_eq!(page.call("stores", kind), Handed::default());
    for asked in page.isolate.asked() {
        let completion = page.isolate.respond(asked);
        page.isolate
            .complete(completion)
            .expect("the write settles");
    }
    assert_eq!(
        page.requested(),
        refused_with(&format!("{UNSHELVED}: no database"))
    );
    assert!(page.isolate.kept.is_empty());
}

#[test]
fn a_cycle_is_reported_inside_the_nesting_bound_and_the_bound_at_it() {
    let cycle = |levels: usize| {
        format!(
            "@{} refers to a node that contains it",
            "[0]".repeat(levels)
        )
    };
    let deep = format!(
        "@{} nests deeper than 64 levels of arrays and objects, the bound on a call",
        "[0]".repeat(64)
    );
    assert_walked(&[
        (
            "ring inside the bound",
            Walk::Refused(&cycle(63)),
            Walk::Refused(&cycle(63)),
        ),
        (
            "ring at the bound",
            Walk::Refused(&cycle(64)),
            Walk::Refused(&deep),
        ),
    ]);
    assert_copy_refused("ring inside the bound", &cycle(63));
    assert_copy_refused("ring at the bound", &cycle(64));
}

#[test]
fn each_member_is_read_once_in_order_whatever_is_wrong_with_the_value() {
    let whole = "outer prototype, outer keys, outer has bad, outer has list, outer has inner, outer has last, outer reads bad, outer reads list, list prototype, list reads length, list keys, list has 0, list has 1, list has length, list reads 0, list reads 1, outer reads inner, inner prototype, inner keys, inner has , inner reads , outer reads last";
    let stopped = "outer prototype, outer keys, outer has bad, outer has list, outer has last, outer reads bad, outer reads list, list prototype, list reads length, list keys, list has 0, list has 1, list has length, list reads 0";
    let unread = "outer prototype, outer keys, outer has list, outer has last, outer reads list, list prototype, list reads length, list keys, list has 0, list has length, list has x, list has y";
    let (mut desktop, mut page) = plain_walkers();
    for (kind, log) in [
        ("watched values", whole),
        ("watched to a function", stopped),
        ("watched with a bad array key", unread),
    ] {
        for function in ["returns", "sends", "stores"] {
            desktop.call(function, kind);
            page.call(function, kind);
            assert_eq!(desktop.log(), json!(log), "{function} {kind}");
            assert_eq!(page.log(), json!(log), "{function} {kind}");
        }
    }
    assert_eq!(
        plain_results(&["watched values", "logged"])[1],
        Ok(Reply::Value(json!(whole)))
    );
}

const NESTED: &str = r#"
const nest = (levels: number): unknown => {
  let value: unknown = [];
  for (let level = 1; level < levels; level += 1) {
    value = [value];
  }
  return value;
};
tx.provide({
  returns: (_call: Call, levels: number) => nest(levels),
  sends: (_call: Call, levels: number) =>
    tx
      .use<{ count: (value: unknown) => Promise<unknown> }>("words")
      .count(nest(levels))
      .then(
        () => "sent",
        (error: unknown) => `rejected: ${String(error)}`,
      ),
});
"#;

const CALL_DEPTH: usize = 64;

fn nested_steps(isolate: &mut impl Dialogs) -> Vec<Seen> {
    let caller = json!({ "marketplace": "notes", "plugin": "issues" });
    let mut seen = Vec::new();
    for (id, function, levels) in [
        (1, "returns", CALL_DEPTH),
        (2, "returns", CALL_DEPTH + 1),
        (3, "sends", CALL_DEPTH),
        (4, "sends", CALL_DEPTH + 1),
    ] {
        seen.push(Seen::Replied(isolate.call(
            Offer::Provider,
            "",
            &[json!(id), caller.clone(), json!(function), json!([levels])],
        )));
    }
    seen.push(Seen::Asked(Ok(unmade(isolate))));
    seen
}

fn nested(levels: usize) -> Value {
    (1..levels).fold(json!([]), |inner, _| json!([inner]))
}

#[test]
fn a_call_value_at_the_nesting_bound_crosses_and_one_level_deeper_is_refused_on_both_targets() {
    let (mut desktop, mut page) = providers(NESTED);
    let on_desktop = nested_steps(&mut desktop);
    let on_the_web = nested_steps(&mut page);
    assert_eq!(on_the_web, on_desktop);
    let Some(Seen::Asked(Ok(asked))) = on_the_web.last() else {
        panic!("the answers are asked for, not {on_the_web:?}");
    };
    let deep = "nests deeper than 64 levels of arrays and objects, the bound on a call";
    let inner = "[0]".repeat(CALL_DEPTH);
    let answer = |call: u64, ok: bool, value: Value| {
        (
            String::from("answer"),
            json!({ "call": call, "ok": ok, "value": value }),
        )
    };
    let seen: Vec<(String, Value)> = asked
        .iter()
        .map(|request| (request.member.clone(), request.argument.clone()))
        .collect();
    assert_eq!(
        seen,
        [
            answer(1, true, nested(CALL_DEPTH)),
            answer(
                2,
                false,
                json!(format!(
                    "the provider returned a value that is not plain data: result{inner} {deep}"
                )),
            ),
            (
                String::from("call"),
                json!({ "provider": "words", "function": "count", "args": [nested(CALL_DEPTH)] }),
            ),
            answer(
                4,
                true,
                json!(format!(
                    "rejected: TypeError: words.count expects plain data: arguments[0]{inner} {deep}"
                )),
            ),
        ]
    );
}

const EVALUATING: &str = "tx.use is answered only after the plugin's entry module has evaluated; await a provider from a command, a key or a view";

const EAGER_USER: &str = r#"const words = tx.use<{ get: () => Promise<string> }>("words");
const message = (error: unknown): string => (error instanceof Error ? error.message : String(error));
let shown = "none";
try {
  shown = await words.get();
} catch (error) {
  shown = `refused ${message(error)}`;
}
const early = words.get().then((value) => `answered ${value}`, (error: unknown) => `refused later ${message(error)}`);
const show = (value: unknown): void => { shown = String(value); };
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    if (key.key === "e") {
      early.then(show);
    }
    if (key.key === "l") {
      words.get().then(show);
    }
  },
});
"#;

const UNCAUGHT_USER: &str = r#"const words = tx.use<{ get: () => Promise<string> }>("words");
const value = await words.get();
tx.mount({ view: () => ({ type: "text", text: value }) });
"#;

fn users(source: &str) -> (Result<DesktopIsolate, Failure>, Result<Page, Failure>) {
    users_within(source, ample())
}

fn users_within(
    source: &str,
    limits: Limits,
) -> (Result<DesktopIsolate, Failure>, Result<Page, Failure>) {
    let files = [("index.ts", source)];
    let grant = || Grant {
        uses: vec![String::from("words")],
        ..Grant::default()
    };
    let marketplace = Marketplace::new(&files);
    let desktop = Desktop::new(VERSION, limits).start(&Plugin {
        grant: grant(),
        ..marketplace.plugin("index.ts")
    });
    let page = Page::granted(&files, "index.ts", limits, Gate::new(grant(), Target::Web));
    (desktop, page)
}

const STUCK_TWICE: &str = r#"const words = tx.use<{ get: () => Promise<string> }>("words");
try {
  await words.get();
} catch {}
const value = await words.get();
tx.mount({ view: () => ({ type: "text", text: value }) });
"#;

#[test]
fn a_provider_awaited_while_the_entry_module_evaluates_is_refused_and_one_not_awaited_is_answered_on_the_web_as_on_the_desktop()
 {
    let (desktop, page) = users(EAGER_USER);
    let mut desktop = desktop.expect("the plugin catches and mounts on the desktop");
    let mut page = page.expect("the plugin catches and mounts on the web");
    let steps = [
        Step::View,
        Step::Requests,
        Step::Settle(2, Settlement::Fulfil(Some(json!("words answers")))),
        Step::Key("e"),
        Step::View,
        Step::Key("l"),
        Step::Requests,
        Step::Settle(3, Settlement::Fulfil(Some(json!("words answers again")))),
        Step::View,
    ];
    let on_desktop = stepped(&mut desktop, &steps);
    let on_the_web = stepped(&mut page, &steps);
    assert_eq!(on_the_web, on_desktop);
    let text =
        |text: String| Seen::Replied(Ok(Reply::Value(json!({ "type": "text", "text": text }))));
    let nothing = || Seen::Replied(Ok(Reply::Value(Value::Null)));
    let call = |id: u64| {
        Seen::Asked(Ok(vec![HostRequest {
            id,
            member: String::from("call"),
            argument: json!({ "provider": "words", "function": "get", "args": [] }),
        }]))
    };
    assert_eq!(
        on_the_web,
        [
            text(format!("refused {EVALUATING}")),
            call(2),
            Seen::Done(Ok(())),
            nothing(),
            text(String::from("answered words answers")),
            nothing(),
            call(3),
            Seen::Done(Ok(())),
            text(String::from("words answers again")),
        ]
    );
}

#[test]
fn an_entry_module_still_stuck_after_its_provider_calls_are_refused_is_unfinished_on_the_web_as_on_the_desktop()
 {
    let (desktop, page) = users(STUCK_TWICE);
    let on_desktop = desktop
        .err()
        .expect("the module is unfinished on the desktop");
    let on_the_web = page.err().expect("the module is unfinished on the web");
    assert_eq!(on_the_web, on_desktop);
    assert_eq!(
        on_the_web,
        Failure {
            cause: Cause::Load,
            message: String::from(
                "the entry module did not finish evaluating: it awaits something that never settles"
            ),
            position: None,
        }
    );
}

#[test]
fn the_demonstration_wordcount_asks_for_its_greeting_while_it_evaluates_on_the_web_as_on_the_desktop()
 {
    let (desktop, page) = users(include_str!("../../../plugins/demo/wordcount.ts"));
    let mut desktop = desktop.expect("wordcount starts on the desktop");
    let mut page = page.expect("wordcount starts on the web");
    let steps = [
        Step::Requests,
        Step::Settle(1, Settlement::Fulfil(Some(json!("words greets wordcount")))),
        Step::Settle(
            2,
            Settlement::Fulfil(Some(json!("words has not been stopped yet"))),
        ),
        Step::View,
    ];
    let on_desktop = stepped(&mut desktop, &steps);
    let on_the_web = stepped(&mut page, &steps);
    assert_eq!(on_the_web, on_desktop);
    assert_eq!(
        on_the_web[0],
        Seen::Asked(Ok(vec![
            HostRequest {
                id: 1,
                member: String::from("call"),
                argument: json!({ "provider": "words", "function": "greet", "args": [] }),
            },
            HostRequest {
                id: 2,
                member: String::from("call"),
                argument: json!({ "provider": "words", "function": "recall", "args": [] }),
            },
        ]))
    );
    let Seen::Replied(Ok(Reply::Value(view))) = &on_the_web[3] else {
        panic!("the view is described, not {on_the_web:?}");
    };
    assert!(
        view.to_string().contains("words greets wordcount")
            && view.to_string().contains("words has not been stopped yet"),
        "{view}"
    );
}

#[test]
fn an_entry_module_that_awaits_a_provider_uncaught_fails_with_the_refusal_on_the_web_as_on_the_desktop()
 {
    let (desktop, page) = users(UNCAUGHT_USER);
    let on_desktop = desktop
        .err()
        .expect("the refusal is uncaught on the desktop");
    let on_the_web = page.err().expect("the refusal is uncaught on the web");
    assert_eq!(on_the_web, on_desktop);
    assert_eq!(
        on_the_web,
        Failure {
            cause: Cause::Exception,
            message: format!("Error: {EVALUATING}"),
            position: None,
        }
    );
}

#[test]
fn an_entry_module_that_runs_on_after_its_provider_call_is_refused_is_stopped_by_the_time_bound_on_the_web_as_on_the_desktop()
 {
    let source = r#"const words = tx.use<{ get: () => Promise<string> }>("words");
try {
  await words.get();
} catch {}
for (;;) {}
"#;
    let limits = Limits {
        time: Duration::from_millis(50),
        ..Limits::default()
    };
    let (desktop, page) = users_within(source, limits);
    let on_desktop = desktop.err().expect("the run is stopped on the desktop");
    let on_the_web = page.err().expect("the run is stopped on the web");
    assert_eq!(on_the_web, unpositioned_in_time(on_desktop));
    assert_eq!(
        on_the_web,
        Failure {
            cause: Cause::Time,
            message: String::from("the plugin ran longer than the time bound of 50 ms"),
            position: None,
        }
    );
}

const AWAITED_USE: &str = r#"type Words = { get: () => Promise<string> };
const words = await tx.use<Words>("words");
let shown = `then is ${typeof (words as unknown as Record<string, unknown>).then}`;
const show = (value: unknown): void => { shown = String(value); };
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    if (key.key === "g") {
      words.get().then(show);
    }
    if (key.key === "a") {
      (async () => (await tx.use<Words>("words")).get())().then(show);
    }
  },
});
"#;

#[test]
fn what_tx_use_returns_can_be_awaited_and_then_called_on_the_web_as_on_the_desktop() {
    let (desktop, page) = users(AWAITED_USE);
    let mut desktop = desktop.expect("the plugin awaits tx.use and mounts on the desktop");
    let mut page = page.expect("the plugin awaits tx.use and mounts on the web");
    let steps = [
        Step::View,
        Step::Key("g"),
        Step::Requests,
        Step::Settle(1, Settlement::Fulfil(Some(json!("words answers")))),
        Step::View,
        Step::Key("a"),
        Step::Requests,
        Step::Settle(2, Settlement::Fulfil(Some(json!("words answers again")))),
        Step::View,
    ];
    let on_desktop = stepped(&mut desktop, &steps);
    let on_the_web = stepped(&mut page, &steps);
    assert_eq!(on_the_web, on_desktop);
    let text =
        |text: &str| Seen::Replied(Ok(Reply::Value(json!({ "type": "text", "text": text }))));
    let nothing = || Seen::Replied(Ok(Reply::Value(Value::Null)));
    let call = |id: u64| {
        Seen::Asked(Ok(vec![HostRequest {
            id,
            member: String::from("call"),
            argument: json!({ "provider": "words", "function": "get", "args": [] }),
        }]))
    };
    assert_eq!(
        on_the_web,
        [
            text("then is undefined"),
            nothing(),
            call(1),
            Seen::Done(Ok(())),
            text("words answers"),
            nothing(),
            call(2),
            Seen::Done(Ok(())),
            text("words answers again"),
        ]
    );
}

const LISTING_PROVIDER: &str = r"tx.provide({
  listed: async (call: Call) =>
    `${call.caller.plugin} sees ${(await tx.plugins.list()).map((plugin) => plugin.name).join(' ')}`,
});
";

#[test]
fn on_the_web_a_provider_that_awaits_a_capability_while_it_answers_asks_the_page_and_then_answers()
{
    let files = [("index.ts", LISTING_PROVIDER)];
    let grant = Grant {
        plugins: true,
        ..Grant::default()
    };
    let mut page = Page::declared(
        &files,
        "index.ts",
        ample(),
        Gate::new(grant, Target::Web),
        true,
    )
    .expect("the provider starts on the web");
    let caller = json!({ "marketplace": "notes", "plugin": "issues" });
    assert_eq!(
        page.call(
            Offer::Provider,
            "",
            &[json!(1), caller, json!("listed"), json!([])]
        ),
        Ok(Reply::Value(Value::Null))
    );
    let asked = page.asked();
    assert_eq!(
        asked
            .iter()
            .map(|asked| (asked.kind.as_str(), asked.json.as_str()))
            .collect::<Vec<_>>(),
        [("list", "null")]
    );
    assert_eq!(page.requests(), Ok(Vec::new()));
    let listed = vec![PluginInfo {
        name: String::from("notes"),
        marketplace: String::from("tools"),
        description: None,
        entry: true,
    }];
    page.complete(Completion {
        id: asked[0].id,
        outcome: Ok(Delivery::value(listing(&listed))),
    })
    .expect("the listing is settled");
    assert_eq!(
        page.requests(),
        Ok(vec![HostRequest {
            id: 1,
            member: String::from("answer"),
            argument: json!({ "call": 1, "ok": true, "value": "issues sees notes" }),
        }])
    );
}

const SLEEPER: &str = "let shown = \"awake\";\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: async () => {\n    const value = await tx.sleep(250);\n    shown = `slept ${String(value)}`;\n  },\n});\ntx.command(() => Promise.all([Number.NaN, Number.NEGATIVE_INFINITY, \"10\"].map((ms) => tx.sleep(ms as number).then(() => \"slept\", (error: unknown) => String(error)))));\n";

#[test]
fn on_the_web_a_sleep_is_asked_of_the_page_and_settled_as_any_result() {
    let mut page = Page::start(&[("index.ts", SLEEPER)], "index.ts", ample()).expect("it starts");
    assert_eq!(
        page.call(Offer::Screen, "key", &[json!({ "key": "s" })]),
        Ok(Reply::Waiting)
    );
    let asked = page.asked();
    assert_eq!(
        asked,
        [Asked {
            id: 1,
            kind: String::from("sleep"),
            json: String::from("250"),
            bytes: None,
        }]
    );
    page.complete(Completion {
        id: 1,
        outcome: Ok(Delivery::value(Value::Null)),
    })
    .expect("the sleep is settled");
    assert_eq!(
        page.call(
            Offer::Screen,
            "view",
            &[json!({ "columns": 80, "rows": 24 })]
        ),
        Ok(Reply::Value(
            json!({ "type": "text", "text": "slept undefined" })
        ))
    );
}

#[test]
fn a_sleep_that_is_not_a_finite_number_rejects_as_on_the_desktop() {
    let refused = "TypeError: tx.sleep expects a finite number of milliseconds";
    assert_eq!(
        command(&[("index.ts", SLEEPER)]),
        Ok(Reply::Value(json!([refused, refused, refused])))
    );
}

const STREAMING: &str = r#"
let current: any;
let shown: unknown = null;
tx.mount({
  view: () => ({ type: "text", text: JSON.stringify(shown) }),
  key: (key: { key: string }) => {
    const order = JSON.parse(key.key);
    const done = (value: unknown): void => { shown = { ok: value }; };
    const failed = (error: Error): void => { shown = { error: error.message, name: error.name }; };
    if (order.open) {
      return tx.fetch({ url: order.open, stream: order.stream }).then((opened: any) => {
        current = opened;
        done({ status: opened.status, headers: opened.headers });
      }, failed);
    }
    if (order.next) {
      return current.body.next().then((step: any) => done(step.done ? "done" : step.value.text), failed);
    }
    current.close();
    done("closed");
  },
});
"#;

fn streaming() -> Page {
    Page::granted(
        &[("index.ts", STREAMING)],
        "index.ts",
        ample(),
        Gate::new(
            Grant {
                fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
                ..Grant::default()
            },
            Target::Web,
        ),
    )
    .expect("the plugin starts")
}

fn told(asked: &[Asked]) -> Vec<(u32, &str, &str)> {
    asked
        .iter()
        .map(|asked| (asked.id, asked.kind.as_str(), asked.json.as_str()))
        .collect()
}

#[test]
fn on_the_web_a_stream_is_opened_by_the_page_fed_in_chunks_and_closed_by_the_worker() {
    let mut page = streaming();
    let url = "https://api.example.com/answer";
    assert_eq!(
        page.order(&json!({ "open": url, "stream": true })),
        Reply::Waiting
    );
    let asked = page.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, "stream");
    assert_eq!(
        serde_json::from_str::<Value>(&asked[0].json).expect("JSON"),
        json!({ "url": url, "headers": {} })
    );
    let id = asked[0].id;
    page.complete(Completion {
        id,
        outcome: Ok(Delivery::value(
            json!({ "status": 200, "headers": { "x-kind": "stream" } }),
        )),
    })
    .expect("the headers are settled");
    assert_eq!(
        page.shown(),
        json!({ "ok": { "status": 200, "headers": { "x-kind": "stream" } } })
    );
    assert_eq!(page.order(&json!({ "next": true })), Reply::Waiting);
    page.complete(Completion {
        id,
        outcome: Ok(Delivery {
            value: json!({ "text": "café" }),
            bytes: Some("café".as_bytes().to_vec()),
        }),
    })
    .expect("a chunk is settled");
    assert_eq!(page.shown(), json!({ "ok": "café" }));
    let taken = format!("[{id},5]");
    assert_eq!(told(&page.asked()), [(0, "taken", taken.as_str())]);
    page.complete(Completion {
        id,
        outcome: Ok(Delivery {
            value: json!({ "text": "held" }),
            bytes: Some(b"held".to_vec()),
        }),
    })
    .expect("a chunk is held");
    assert_eq!(
        page.order(&json!({ "close": true })),
        Reply::Value(Value::Null)
    );
    let closed = id.to_string();
    assert_eq!(told(&page.asked()), [(0, "close", closed.as_str())]);
    page.order(&json!({ "next": true }));
    assert_eq!(page.shown(), json!({ "ok": "done" }));
    page.complete(Completion {
        id,
        outcome: Ok(Delivery::value(json!({ "end": true }))),
    })
    .expect("a late end is ignored");
    page.order(&json!({ "close": true }));
    assert_eq!(page.asked(), []);
}

#[test]
fn on_the_web_a_stream_fails_or_ends_as_the_page_settles_it() {
    let mut page = streaming();
    page.order(&json!({ "open": "https://api.example.com/a", "stream": "yes" }));
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.fetch expects request.stream to be a boolean", "name": "TypeError" })
    );
    page.order(&json!({ "open": "https://api.example.com/a", "stream": true }));
    let id = page.asked()[0].id;
    page.complete(Completion {
        id,
        outcome: Err(String::from("tx.fetch failed: blocked")),
    })
    .expect("a failure before the headers is settled");
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.fetch failed: blocked", "name": "Error" })
    );
    page.order(&json!({ "open": "https://api.example.com/b", "stream": true }));
    let id = page.asked()[0].id;
    page.complete(Completion {
        id,
        outcome: Ok(Delivery::value(json!({ "status": 200, "headers": {} }))),
    })
    .expect("the headers are settled");
    page.order(&json!({ "next": true }));
    page.complete(Completion {
        id,
        outcome: Err(String::from("tx.fetch failed: the connection dropped")),
    })
    .expect("a failure after the headers is settled");
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.fetch failed: the connection dropped", "name": "Error" })
    );
    page.order(&json!({ "next": true }));
    assert_eq!(page.shown(), json!({ "ok": "done" }));
    page.order(&json!({ "open": "https://api.example.com/c", "stream": false }));
    assert_eq!(page.asked()[0].kind, "fetch");
}

#[test]
fn on_the_web_the_page_is_told_of_each_chunk_as_it_is_taken_and_of_nothing_while_none_is() {
    let mut page = streaming();
    page.order(&json!({ "open": "https://api.example.com/large", "stream": true }));
    let id = page.asked()[0].id;
    page.complete(Completion {
        id,
        outcome: Ok(Delivery::value(json!({ "status": 200, "headers": {} }))),
    })
    .expect("the headers are settled");
    let text = |index: usize| ["a", "b", "c", "d", "e"][index % 5].repeat(CHUNK_BOUND);
    let full = usize::try_from(HELD_BOUND).expect("a size") / CHUNK_BOUND;
    let told_once = format!("[{id},{CHUNK_BOUND}]");
    let mut given = 0;
    for round in 1..=3 {
        while given < round * full {
            page.complete(Completion {
                id,
                outcome: Ok(Delivery {
                    value: json!({ "text": text(given) }),
                    bytes: Some(text(given).into_bytes()),
                }),
            })
            .expect("a chunk is held");
            given += 1;
        }
        assert_eq!(page.asked(), []);
        for index in given - full..given {
            page.order(&json!({ "next": true }));
            assert_eq!(told(&page.asked()), [(0, "taken", told_once.as_str())]);
            assert_eq!(page.shown(), json!({ "ok": text(index) }));
        }
    }
}

#[test]
fn on_the_web_a_failure_found_after_a_pause_discards_the_chunks_still_held() {
    let mut page = streaming();
    page.order(&json!({ "open": "https://api.example.com/dropped", "stream": true }));
    let id = page.asked()[0].id;
    page.complete(Completion {
        id,
        outcome: Ok(Delivery::value(json!({ "status": 200, "headers": {} }))),
    })
    .expect("the headers are settled");
    for text in ["first", "second", "third"] {
        page.complete(Completion {
            id,
            outcome: Ok(Delivery {
                value: json!({ "text": text }),
                bytes: Some(text.as_bytes().to_vec()),
            }),
        })
        .expect("a chunk is held");
    }
    page.order(&json!({ "next": true }));
    assert_eq!(page.shown(), json!({ "ok": "first" }));
    page.asked();
    page.complete(Completion {
        id,
        outcome: Err(String::from("tx.fetch failed: the connection dropped")),
    })
    .expect("the failure is settled");
    page.order(&json!({ "next": true }));
    assert_eq!(
        page.shown(),
        json!({ "error": "tx.fetch failed: the connection dropped", "name": "Error" })
    );
    page.order(&json!({ "next": true }));
    assert_eq!(page.shown(), json!({ "ok": "done" }));
    assert_eq!(page.asked(), []);
}

const TOP_LEVEL_STREAM: &str = r#"
const opened = await tx.fetch({ url: "https://api.example.com/top", stream: true });
let text = "";
for await (const chunk of opened.body) text += chunk.text;
tx.mount({ view: () => ({ type: "text", text: JSON.stringify(text) }) });
"#;

#[test]
fn on_the_web_an_entry_module_takes_the_chunks_held_when_its_stream_ended_and_finishes() {
    let grant = Grant {
        fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
        ..Grant::default()
    };
    let files = Files(HashMap::from([(
        String::from("index.ts"),
        TOP_LEVEL_STREAM.to_owned(),
    )]));
    let gate = Gate::new(grant, Target::Web);
    let verdicts = gate.verdicts(Moment::default(), &[]);
    let script = block_on(Script::prepare(
        &files,
        "index.ts",
        VERSION,
        Limits::default(),
        &verdicts,
    ))
    .expect("the script is prepared");
    let mut page = Page::spawned(script, ample(), "", gate).expect("the worker is ready");
    assert_eq!(page.delivered(&Script::beginning()), Answer::Loading);
    let id = page.asked()[0].id;
    let headers = Completion {
        id,
        outcome: Ok(Delivery::value(json!({ "status": 200, "headers": {} }))),
    };
    assert_eq!(page.settlement(headers), Answer::Loading);
    let part = |text: &str| Completion {
        id,
        outcome: Ok(Delivery {
            value: json!({ "text": text }),
            bytes: Some(text.as_bytes().to_vec()),
        }),
    };
    let burst = [
        part("held "),
        part("then "),
        part("ended"),
        Completion {
            id,
            outcome: Ok(Delivery::value(json!({ "end": true }))),
        },
    ]
    .map(Script::settlement);
    let messages = page.run(Some(ample().time), |ctx, _, harness| {
        let deliver: Function = harness.get("deliver").expect("a deliver function");
        for (settle, bytes) in burst {
            let message = Object::new(ctx.clone()).expect("a message");
            message
                .set("settle", settle)
                .expect("the settlement is set");
            if let Some(bytes) = bytes {
                let bytes = TypedArray::<u8>::new(ctx.clone(), bytes).expect("the bytes");
                message.set("bytes", bytes).expect("the bytes are set");
            }
            let _: rquickjs::Result<()> = deliver.call((message,));
        }
    });
    let answers: Vec<Answer> = messages
        .expect("the worker stays within its bound")
        .into_iter()
        .map(|message| page.script.received(message, SOURCE))
        .collect();
    assert!(
        answers
            .iter()
            .any(|answer| matches!(answer, Answer::Started(_))),
        "{answers:?}"
    );
    assert!(
        !answers
            .iter()
            .any(|answer| matches!(answer, Answer::Failed(_))),
        "{answers:?}"
    );
    assert_eq!(page.shown(), json!("held then ended"));
}

const BROWSING: &str = r#"let shown = "none";
const home = "https://example.com/";
const tries = (label: string, urls: readonly unknown[]): string => {
  const results = urls.map((url) => {
    try {
      tx.browse(url as string);
      return "opened";
    } catch (error) {
      return `${(error as Error).name}: ${(error as Error).message}`;
    }
  });
  shown = `${label}: ${results.join(" / ")}`;
  return shown;
};
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: async (key: Key) => {
    if (key.key === "t") { tries("twice", ["HTTPS://Example.COM/a b", home]); }
    if (key.key === "r") { tries("refused", ["file:///etc/passwd", "/docs", home, "javascript:alert(1)"]); }
    if (key.key === "x") { tries("typed", [1]); }
    if (key.key === "a") { tries("table", TABLE); }
    if (key.key === "s") {
      await tx.sleep(10);
      tries("slept", [home]);
    }
  },
  event: (happened: NodeEvent) => { tries(happened.type, [home]); },
  paste: (text: string) => { tries(`paste ${text}`, [home]); },
});
tx.provide({ open: () => tries("provided", [home]) });
"#;

#[derive(Clone, Default)]
struct Still(Arc<std::sync::atomic::AtomicU64>);

impl tx_plugin::Clock for Still {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(std::sync::atomic::Ordering::SeqCst))
    }
}

fn table() -> String {
    Value::from(addresses::addresses()).to_string()
}

fn browsing(grant: &Grant, clock: &Still) -> (DesktopIsolate, Page) {
    let source = BROWSING.replace("TABLE", &table());
    let files = [("index.ts", source.as_str())];
    let marketplace = Marketplace::new(&files);
    let desktop = Desktop::new(VERSION, ample())
        .timing(Arc::new(clock.clone()))
        .start(&Plugin {
            provides: true,
            grant: grant.clone(),
            ..marketplace.plugin("index.ts")
        })
        .expect("the plugin starts on the desktop");
    let page = Page::declared(
        &files,
        "index.ts",
        ample(),
        Gate::new(grant.clone(), Target::Web),
        true,
    )
    .expect("the plugin starts on the web");
    (desktop, page)
}

fn browse_steps(isolate: &mut impl Dialogs) -> Vec<Seen> {
    let mut steps = vec![Step::Show(true)];
    for key in ["t", "r", "x"] {
        steps.extend([Step::Key(key), Step::View]);
    }
    for kind in ["submit", "cancel", "click", "enter", "leave", "wheel"] {
        steps.extend([Step::Event(kind), Step::View]);
    }
    steps.extend([Step::Paste("ab"), Step::View]);
    let mut seen = stepped(isolate, &steps);
    let caller = json!({ "marketplace": "notes", "plugin": "issues" });
    seen.push(Seen::Replied(isolate.call(
        Offer::Provider,
        "",
        &[json!(1), caller, json!("open"), json!([])],
    )));
    seen.push(Seen::Asked(isolate.requests()));
    seen
}

fn shown_after(seen: &[Seen], index: usize) -> String {
    text(&seen[index]).as_str().unwrap_or_default().to_owned()
}

const NO_KEY: &str = "Error: tx.browse is refused: it is honoured only while the plugin's screen answers a key the user pressed";

#[test]
fn an_address_opens_once_for_each_key_on_the_web_as_on_the_desktop() {
    let clock = Still::default();
    let grant = Grant {
        browse: true,
        ..Grant::default()
    };
    let (mut desktop, mut page) = browsing(&grant, &clock);
    let on_desktop = browse_steps(&mut desktop);
    let on_the_web = browse_steps(&mut page);
    assert_eq!(on_the_web, on_desktop, "the web and the desktop disagree");
    let again = format!("Error: {}", tx_plugin::browsed_again());
    let unopenable = |reason: &str| format!("Error: {}", tx_plugin::unopenable(reason));
    assert_eq!(
        shown_after(&on_the_web, 2),
        format!("twice: opened / {again}")
    );
    assert_eq!(
        shown_after(&on_the_web, 4),
        format!(
            "refused: {} / {} / opened / {}",
            unopenable("its scheme file is not http, https or mailto"),
            unopenable("it is not an address"),
            unopenable("its scheme javascript is not http, https or mailto"),
        )
    );
    assert_eq!(
        shown_after(&on_the_web, 6),
        "typed: TypeError: tx.browse expects a string"
    );
    for (index, kind) in ["submit", "cancel", "click", "enter", "leave", "wheel"]
        .into_iter()
        .enumerate()
    {
        let shown = shown_after(&on_the_web, 8 + 2 * index);
        if matches!(kind, "submit" | "cancel") {
            assert_eq!(shown, format!("{kind}: opened"), "{kind}");
        } else {
            assert_eq!(shown, format!("{kind}: {NO_KEY}"), "{kind}");
        }
    }
    assert_eq!(shown_after(&on_the_web, 20), format!("paste ab: {NO_KEY}"));
    assert_eq!(
        on_the_web[22],
        Seen::Asked(Ok(vec![HostRequest {
            id: 1,
            member: String::from("answer"),
            argument: json!({ "call": 1, "ok": true, "value": format!("provided: {NO_KEY}") }),
        }]))
    );
    let home = Effect::Browse(String::from("https://example.com/"));
    let opened = vec![
        Effect::Browse(String::from("https://example.com/a%20b")),
        home.clone(),
        home.clone(),
        home,
    ];
    assert_eq!(tx_plugin::Isolate::effects(&mut desktop), opened);
    assert_eq!(std::mem::take(&mut page.effects), opened);
    let pressed = json!({ "key": "s", "ctrl": false, "alt": false, "shift": false, "meta": false });
    assert_eq!(
        desktop.call(Offer::Screen, "key", std::slice::from_ref(&pressed)),
        Ok(Reply::Waiting)
    );
    clock.0.store(20, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(desktop.resume(), Ok(true));
    assert_eq!(
        page.call(Offer::Screen, "key", &[pressed]),
        Ok(Reply::Waiting)
    );
    let slept = page.asked().remove(0);
    page.complete(Completion {
        id: slept.id,
        outcome: Ok(Delivery::value(Value::Null)),
    })
    .expect("the sleep settles");
    let viewed = [Step::View];
    let slept_desktop = stepped(&mut desktop, &viewed);
    let slept_web = stepped(&mut page, &viewed);
    assert_eq!(slept_web, slept_desktop);
    assert_eq!(shown_after(&slept_web, 0), format!("slept: {NO_KEY}"));
    assert_eq!(tx_plugin::Isolate::effects(&mut desktop), []);
    assert_eq!(page.effects, []);
}

#[test]
fn browse_is_refused_by_name_on_the_web_as_on_the_desktop_when_it_is_not_granted() {
    let (mut desktop, mut page) = browsing(&Grant::default(), &Still::default());
    let steps = [Step::Show(true), Step::Key("r"), Step::View];
    let on_desktop = stepped(&mut desktop, &steps);
    let on_the_web = stepped(&mut page, &steps);
    assert_eq!(on_the_web, on_desktop);
    let undeclared = "Error: tx.browse is refused: the plugin has not declared the browse capability, or it was not approved";
    assert_eq!(
        shown_after(&on_the_web, 2),
        format!("refused: {undeclared} / {undeclared} / {undeclared} / {undeclared}")
    );
    assert_eq!(page.asked(), []);
    assert_eq!(page.effects, []);
}

fn agreed(text: &str, worker: &str, honoured: bool) -> Result<(), String> {
    let wanted = match tx_plugin::address(text) {
        Ok(_) if honoured => String::from("opened"),
        Ok(_) => format!("Error: {}", tx_plugin::browsed_again()),
        Err(reason) => format!("Error: {}", tx_plugin::unopenable(&reason)),
    };
    if worker == wanted {
        Ok(())
    } else {
        Err(format!(
            "{text:?}: the worker says {worker:?}, tx-plugin {wanted:?}"
        ))
    }
}

#[test]
fn the_worker_s_address_check_agrees_with_tx_plugin_s_on_one_table() {
    let grant = Grant {
        browse: true,
        ..Grant::default()
    };
    let (_, mut page) = browsing(&grant, &Still::default());
    let seen = stepped(&mut page, &[Step::Show(true), Step::Key("a"), Step::View]);
    let shown = shown_after(&seen, 2);
    let results: Vec<&str> = shown
        .strip_prefix("table: ")
        .expect("the table was tried")
        .split(" / ")
        .collect();
    let listed: Vec<String> = serde_json::from_str(&table()).expect("the table");
    assert_eq!(results.len(), listed.len());
    let mut honoured = true;
    for (text, worker) in listed.iter().zip(results) {
        let accepted = tx_plugin::address(text).is_ok();
        assert_eq!(agreed(text, worker, honoured && accepted), Ok(()));
        honoured &= !accepted;
    }
    assert_eq!(
        page.effects,
        [Effect::Browse(String::from("https://example.com/docs"))]
    );
}

#[test]
fn the_address_table_holds_every_host_character_the_worker_forbids_and_an_overlong_address() {
    let verdicts = include_str!("../src/verdicts.ts");
    let line = verdicts
        .lines()
        .find(|line| line.starts_with("const FORBIDDEN_HOST"))
        .expect("the worker names the host characters it forbids");
    let characters = line
        .strip_prefix("const FORBIDDEN_HOST = /[")
        .and_then(|rest| rest.strip_suffix("]/u;"))
        .unwrap_or_else(|| panic!("{line} is not a class of literal characters"));
    assert!(
        !characters.is_empty()
            && !characters.starts_with('^')
            && !characters.contains(['-', '\\', '[', ']']),
        "{line} is not a class of literal characters"
    );
    let forbidden: Vec<char> = characters.chars().collect();
    let listed = addresses::addresses();
    let hosts: Vec<&str> = listed
        .iter()
        .filter_map(|text| text.split_once("://"))
        .map(|(_, rest)| rest.split('/').next().unwrap_or_default())
        .collect();
    assert_ne!(forbidden, Vec::<char>::new());
    for character in forbidden {
        assert!(
            hosts.iter().any(|host| host.contains(character)),
            "no address in the table has {character} in its host"
        );
    }
    assert!(
        listed
            .iter()
            .any(|text| text.len() == tx_plugin::ADDRESS_BOUND + 1)
    );
}

const UNENTERED_USER: &str = r#"type Remote = Record<string, (...args: unknown[]) => Promise<unknown>>;
const words = tx.use<Remote>("words");
const kept = tx.use<Remote>("kept");
const seen: string[] = [];
const noted = (call: Promise<unknown>): Promise<unknown> =>
  call.then((value) => seen.push(String(value)), (error: unknown) => seen.push(String(error)));
void noted(kept.get());
await noted(words.get());
await noted(words.get(() => 1));
await noted(words["\ud800"]());
await noted(kept.get(() => 1));
tx.mount({
  view: () => ({ type: "text", text: seen.splice(0).join("|") }),
  key: (key: Key) => {
    if (key.key === "g") {
      void noted(words.get());
    } else {
      void noted(words.get(() => 1));
      void noted(words["\ud800"]());
    }
  },
});
"#;

#[test]
fn a_provider_without_an_entry_refuses_first_while_its_user_evaluates_and_leaves_later_calls_to_the_host_on_both_targets()
 {
    let files = [("index.ts", UNENTERED_USER)];
    let grant = Grant {
        uses: vec![String::from("words"), String::from("kept")],
        ..Grant::default()
    };
    let marketplace = Marketplace::new(&files);
    let provider = |entry: Option<&str>| {
        Arc::new(Plugin {
            entry: entry.map(String::from),
            ..marketplace.plugin("index.ts")
        })
    };
    let plugin = Plugin {
        grant,
        uses: BTreeMap::from([
            (String::from("words"), provider(None)),
            (String::from("kept"), provider(Some("index.ts"))),
        ]),
        ..marketplace.plugin("index.ts")
    };
    let mut desktop = Desktop::new(VERSION, ample())
        .start(&plugin)
        .expect("the plugin runs on past the refusals on the desktop");
    let mut page = Page::granted(&files, "index.ts", ample(), Gate::of(&plugin, Target::Web))
        .expect("the plugin runs on past the refusals on the web");
    let refused = || Settlement::Reject(unentered("words"));
    let steps = [
        Step::View,
        Step::Requests,
        Step::Settle(1, Settlement::Fulfil(Some(json!("kept answers")))),
        Step::View,
        Step::Key("g"),
        Step::Requests,
        Step::Settle(2, refused()),
        Step::View,
        Step::Key("b"),
        Step::Requests,
        Step::Settle(3, refused()),
        Step::Settle(4, Settlement::Fulfil(None)),
        Step::View,
    ];
    let on_desktop = stepped(&mut desktop, &steps);
    let on_the_web = stepped(&mut page, &steps);
    assert_eq!(on_the_web, on_desktop);
    let text = |lines: &[&str]| {
        Seen::Replied(Ok(Reply::Value(
            json!({ "type": "text", "text": lines.join("|") }),
        )))
    };
    let call = |id: u64, argument: Value| HostRequest {
        id,
        member: String::from("call"),
        argument,
    };
    let nothing = || Seen::Replied(Ok(Reply::Value(Value::Null)));
    let refusal =
        "Error: tx.use is refused: words declares no entry, so it offers no functions here";
    assert_eq!(
        on_the_web,
        [
            text(&[
                refusal,
                refusal,
                refusal,
                "TypeError: kept.get expects plain data: arguments[0] is a function",
            ]),
            Seen::Asked(Ok(vec![call(
                1,
                json!({ "provider": "kept", "function": "get", "args": [] })
            )])),
            Seen::Done(Ok(())),
            text(&["kept answers"]),
            nothing(),
            Seen::Asked(Ok(vec![call(
                2,
                json!({ "provider": "words", "function": "get", "args": [] })
            )])),
            Seen::Done(Ok(())),
            text(&[refusal]),
            nothing(),
            Seen::Asked(Ok(vec![
                call(3, json!({ "provider": "words" })),
                call(4, json!({ "provider": "words" })),
            ])),
            Seen::Done(Ok(())),
            Seen::Done(Ok(())),
            text(&[
                refusal,
                "TypeError: tx.use(\"words\") cannot call a function whose name holds an unpaired surrogate",
            ]),
        ]
    );
}

#[test]
fn the_worker_sends_the_storage_request_as_json_once() {
    let mut page = storing("tools/notes");
    let order = json!({ "store": ["write", "draft\n7", "é\n\"line\"\\"] });
    let request = Script::request(
        Offer::Screen,
        "key",
        &[json!({ "key": order.to_string() })],
        &page.gate.verdicts(Moment::default(), &page.names),
    );
    let sent = page.unanswered(&request);
    let body = r#"{"op":"write","key":"draft\n7","value":"é\n\"line\"\\"}"#;
    assert_eq!(
        sent[0],
        Posted::Request {
            header: format!("storage\n1\n{body}"),
            bytes: None,
        }
    );
    assert_eq!(
        page.script.received(sent[0].clone(), SOURCE),
        Answer::Asked(Asked {
            id: 1,
            kind: String::from("storage"),
            json: body.to_owned(),
            bytes: None,
        })
    );
}

#[test]
fn a_storage_header_needs_an_id_and_body_and_takes_no_bytes() {
    for header in [
        "storage\n7",
        "storage\n7\n",
        "storage\n\n{}",
        "storage\n-1\n{}",
        "storage\n4294967296\n{}",
        "storage\n7x\n{}",
        "storageX\n7\n{}",
    ] {
        assert!(
            matches!(Script::asked(header, None), Answer::Failed(_)),
            "{header}"
        );
    }
    assert!(matches!(
        Script::asked("storage\n7\n{}", Some(vec![1])),
        Answer::Failed(_)
    ));
}
