use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    convert::identity,
    future,
    iter::once,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use rquickjs::{
    Coerced, Context, Ctx, Error, Exception, Function, Module, Object, Persistent, Promise,
    Runtime, String as JsString, TypedArray, Value as JsValue,
    context::intrinsic,
    function::This,
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
    promise::PromiseState,
};
use rustix::time::{ClockId, clock_gettime};

use crate::{
    Ending, Engine, HostRequest, Invocation, Isolate, Limits, Offer, Offered, Plugin, Reply,
    Settlement, Stopping, Streams, Value,
    audio::{Output, Speakers},
    capability::{Completion, Context as Moment, Effect, Gate, Target},
    doors::{Doors, Reporter},
    failure::{
        Cause, Failure, Position, RESULT_SHARE, TEXT_LIMIT, TRUNCATED, frames, oversized, overtime,
    },
    marketplace::Marketplace,
    network::{Network, Reception},
    perform::{Clocked, Host, Listing, Notify, Shelved, Stocked},
    sleep::Clock,
    speaker::System,
    stop::{Stop, stopped},
    strip::{Language, Lines, Stripped, line_ends, number, strip},
    text::Utf8,
};

const PRELUDE: &str = include_str!("prelude.ts");
const PRELUDE_NAME: &str = "tx:prelude";
const PLAIN: &str = include_str!("plain.ts");
const CAPABILITIES: &str = include_str!("capabilities.ts");
const CAPABILITIES_NAME: &str = "tx:capabilities";
const MAKERS: [(&str, &str, &str); 5] = [
    ("sending", "tx:sending", include_str!("sending.ts")),
    ("fetching", "tx:fetch", include_str!("fetch.ts")),
    ("programs", "tx:programs", include_str!("programs.ts")),
    (
        "library",
        "tx:marketplaces",
        include_str!("marketplaces.ts"),
    ),
    ("sounds", "tx:audio", include_str!("audio.ts")),
];
const LISTENING: [(&str, &str, &str); 3] = [
    ("replying", "tx:reply", include_str!("reply.ts")),
    ("talking", "tx:talk", include_str!("talk.ts")),
    ("listening", "tx:listen", include_str!("listen.ts")),
];
const PLAIN_NAME: &str = "tx:plain";
const REQUESTS: &str = include_str!("requests.ts");
const REQUESTS_NAME: &str = "tx:requests";
const PROVIDED: &str = include_str!("provided.ts");
const PROVIDED_NAME: &str = "tx:provided";
const INVOCATION: &str = include_str!("invocation.ts");
const INVOCATION_NAME: &str = "tx:invocation";
const AMBIENT: [&str; 4] = ["InternalError", "queueMicrotask", "atob", "btoa"];
const CUT: &str = "tx stopped the plugin";
const SEPARATORS: [char; 2] = ['\u{2028}', '\u{2029}'];
const OUT_OF_MEMORY: &str = "InternalError: out of memory";
const UNFINISHED: &str =
    "the entry module did not finish evaluating: it awaits something that never settles";
const UNSETTLED: &str = "the command did not finish: it awaits something that never settles";
const ERR: i32 = 2;
const PRINTED: i32 = 3;
const STACK: usize = 512 * 1024;
const MIB: usize = 1024 * 1024;

type Intrinsics = (
    intrinsic::Date,
    intrinsic::Eval,
    intrinsic::RegExpCompiler,
    intrinsic::RegExp,
    intrinsic::Json,
    intrinsic::Proxy,
    intrinsic::MapSet,
    intrinsic::TypedArrays,
    intrinsic::Promise,
    intrinsic::WeakRef,
);

struct Started(Instant);

impl Clock for Started {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

#[derive(Clone)]
pub struct Desktop {
    version: String,
    limits: Limits,
    notify: Option<Notify>,
    listing: Listing,
    shelf: Option<Shelved>,
    library: Option<Stocked>,
    clock: Clocked,
    stopping: Option<Arc<Stopping>>,
    output: Output,
    network: Arc<Network>,
    reporter: Reporter,
}

impl Desktop {
    #[must_use]
    pub fn new(version: &str, limits: Limits) -> Self {
        Self {
            version: version.to_owned(),
            limits,
            notify: None,
            listing: Arc::new(Vec::new),
            shelf: None,
            library: None,
            clock: Arc::new(Started(Instant::now())),
            stopping: None,
            output: Output::new(Arc::new(System)),
            network: Arc::new(Network::new(Reception::default())),
            reporter: Arc::new(|line| eprintln!("{line}")),
        }
    }

    #[must_use]
    pub fn receiving(self, reception: Reception) -> Self {
        Self {
            network: Arc::new(Network::new(reception)),
            ..self
        }
    }

    #[must_use]
    pub fn reporting(self, reporter: Reporter) -> Self {
        Self { reporter, ..self }
    }

    #[must_use]
    pub fn sounding(self, speaker: Speakers) -> Self {
        Self {
            output: Output::new(speaker),
            ..self
        }
    }

    #[must_use]
    pub fn stopping(self, stopping: Arc<Stopping>) -> Self {
        Self {
            stopping: Some(stopping),
            ..self
        }
    }

    #[must_use]
    pub fn timing(self, clock: Clocked) -> Self {
        Self { clock, ..self }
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

    #[must_use]
    pub fn reading(self, library: Stocked) -> Self {
        Self {
            library: Some(library),
            ..self
        }
    }
}

struct Thrown {
    message: String,
    stack: Option<String>,
    exhausted: bool,
}

type Slice = Persistent<Function<'static>>;

fn original_slice(ctx: &Ctx<'_>) -> rquickjs::Result<Slice> {
    let string: Object = ctx.globals().get("String")?;
    let prototype: Object = string.get("prototype")?;
    let slice: Function = prototype.get("slice")?;
    Ok(Persistent::save(ctx, slice))
}

fn capped(slice: &Slice, text: JsString<'_>) -> Option<String> {
    let ctx = text.ctx().clone();
    let head = slice
        .clone()
        .restore(&ctx)
        .and_then(|slice| slice.call::<_, JsString>((This(text), 0, TEXT_LIMIT + 1)))
        .and_then(JsString::to_cstring);
    drop(ctx.catch());
    let head = head.ok()?;
    let bytes = head.as_bytes();
    let kept = String::from_utf8_lossy(bytes.get(..TEXT_LIMIT).unwrap_or(bytes));
    let marker = if bytes.len() > TEXT_LIMIT {
        TRUNCATED
    } else {
        ""
    };
    Some(format!("{kept}{marker}"))
}

fn property(slice: &Slice, exception: &Exception<'_>, key: &str) -> Option<String> {
    let text: Option<Coerced<JsString>> = exception.get(key).ok()?;
    text.and_then(|text| capped(slice, text.0))
}

fn describe(slice: &Slice, value: &JsValue<'_>) -> Thrown {
    if let Some(exception) = value.as_exception() {
        let name: Option<JsString> = exception.get("name").ok().flatten();
        let message = [
            name.and_then(|name| capped(slice, name)),
            property(slice, exception, "message"),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(": ");
        let stack = property(slice, exception, "stack");
        drop(value.ctx().catch());
        let exhausted = value.is_uncatchable_error() && message == OUT_OF_MEMORY;
        return Thrown {
            message,
            stack,
            exhausted,
        };
    }
    let message = value
        .as_string()
        .and_then(|text| capped(slice, text.clone()))
        .unwrap_or_else(|| format!("a thrown {}", value.type_name()));
    Thrown {
        message,
        stack: None,
        exhausted: false,
    }
}

fn thrown(described: Thrown, error: &Error) -> Thrown {
    let engine = (!error.is_exception()).then_some(error.to_string());
    Thrown {
        message: engine.unwrap_or(described.message),
        stack: described.stack,
        exhausted: described.exhausted,
    }
}

fn computed() -> Duration {
    let spent = clock_gettime(ClockId::ThreadCPUTime);
    Duration::from_secs(spent.tv_sec.unsigned_abs())
        + Duration::from_nanos(spent.tv_nsec.unsigned_abs())
}

struct Watch {
    limit: Cell<Option<Duration>>,
    expired: Cell<bool>,
    stopped: Cell<bool>,
    stop: Option<Stop>,
}

struct Armed<'a>(&'a Watch);

impl Drop for Armed<'_> {
    fn drop(&mut self) {
        self.0.limit.set(None);
    }
}

impl Watch {
    fn arm(&self, bound: Duration) -> Armed<'_> {
        self.expired.set(false);
        self.limit.set(Some(computed() + bound));
        Armed(self)
    }

    fn cut(&self) -> bool {
        let cut = self.stop.as_ref().is_some_and(Stop::cut);
        if cut {
            self.stopped.set(true);
        }
        cut
    }

    fn asked(&self) -> bool {
        self.stop.as_ref().is_some_and(Stop::ends)
    }

    fn new(stop: Option<Stop>) -> Rc<Self> {
        Rc::new(Self {
            limit: Cell::new(None),
            expired: Cell::new(false),
            stopped: Cell::new(false),
            stop,
        })
    }

    fn interrupt(&self) -> bool {
        if self.cut() {
            return true;
        }
        let expired = self.limit.get().is_some_and(|limit| computed() > limit);
        if expired {
            self.expired.set(true);
        }
        expired
    }
}

struct Modules {
    marketplace: Marketplace,
    stripped: HashMap<String, Stripped>,
    refusal: Option<(Failure, Persistent<JsValue<'static>>)>,
}

impl Modules {
    fn prepare(&mut self, name: &str) -> Result<String, Failure> {
        let language = Language::of(name).unwrap_or(Language::JavaScript);
        let stripped = self
            .marketplace
            .read(name)
            .and_then(|source| strip(name, &source, language));
        let stripped = stripped?;
        let code = stripped.code.clone();
        self.stripped.insert(name.to_owned(), stripped);
        Ok(code)
    }

    fn locate(&self, stack: &str) -> Option<Position> {
        frames(stack).find_map(|(file, line, column)| {
            let stripped = self.stripped.get(file)?;
            let place = generated(&stripped.code, file, line, column)?;
            stripped.original(place.line, place.column)
        })
    }
}

fn generated(code: &str, file: &str, line: u32, column: u32) -> Option<Position> {
    let starts = line_ends(code).filter(|end| !code[..*end].ends_with(SEPARATORS));
    let start = once(0).chain(starts).nth(line.checked_sub(1)? as usize)?;
    let offset = code.floor_char_boundary(start + column.saturating_sub(1) as usize);
    Some(Lines::new(code).position(file, number(offset)))
}

type Shared = Rc<RefCell<Modules>>;

struct Resolve(Shared);

impl Resolver for Resolve {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        let resolved = {
            let modules = self.0.borrow();
            modules.marketplace.resolve(base, name).map_err(|failure| {
                let position = modules
                    .stripped
                    .get(base)
                    .and_then(|stripped| stripped.request(name));
                failure.at(position)
            })
        };
        resolved.map_err(|failure| refuse(ctx, &self.0, failure))
    }
}

fn refuse(ctx: &Ctx<'_>, modules: &Shared, failure: Failure) -> Error {
    let message = failure.message.clone();
    Exception::from_message(ctx.clone(), &message).map_or_else(identity, |exception| {
        let value = exception.into_value();
        modules.borrow_mut().refusal = Some((failure, Persistent::save(ctx, value.clone())));
        ctx.throw(value)
    })
}

struct Load(Shared);

impl Loader for Load {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let prepared = self.0.borrow_mut().prepare(name);
        let code = prepared.map_err(|failure| refuse(ctx, &self.0, failure))?;
        Module::declare(ctx.clone(), name, code)
    }
}

type Rejections = Rc<RefCell<Vec<(Persistent<JsValue<'static>>, Persistent<JsValue<'static>>)>>>;

struct Sandbox {
    limits: Limits,
    watch: Rc<Watch>,
    modules: Shared,
    rejections: Rejections,
    slice: Slice,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let refusal = self
            .modules
            .try_borrow_mut()
            .ok()
            .and_then(|mut modules| modules.refusal.take());
        drop(refusal);
    }
}

impl Sandbox {
    fn failure<'js>(&self, ctx: &Ctx<'js>, value: &JsValue<'js>, thrown: Thrown) -> Failure {
        let refusal = self.modules.borrow_mut().refusal.take();
        if let Some((refusal, _)) = refusal
            .filter(|(_, exception)| exception.clone().restore(ctx).ok().as_ref() == Some(value))
        {
            return refusal;
        }
        let position = thrown
            .stack
            .as_deref()
            .and_then(|stack| self.modules.borrow().locate(stack));
        let failure = if self.watch.stopped.get() {
            stopped()
        } else if self.watch.expired.get() {
            overtime(self.limits)
        } else if thrown.exhausted {
            exhausted(self.limits)
        } else {
            Failure::new(Cause::Exception, thrown.message)
        };
        failure.at(position)
    }

    fn caught(&self, ctx: &Ctx<'_>, error: &Error) -> Failure {
        let value = ctx.catch();
        let described = thrown(describe(&self.slice, &value), error);
        self.failure(ctx, &value, described)
    }

    fn arm(&self) -> Armed<'_> {
        self.watch.arm(self.limits.time)
    }

    fn run<T>(
        &self,
        ctx: &Ctx<'_>,
        work: impl FnOnce() -> rquickjs::Result<T>,
    ) -> Result<T, Failure> {
        if self.watch.cut() {
            return Err(stopped());
        }
        self.modules.borrow_mut().refusal = None;
        self.rejections.borrow_mut().clear();
        let outcome = work().and_then(|value| Self::drain(ctx).map(|()| value));
        let unhandled = self.rejections.borrow_mut().drain(..).next();
        let value = outcome.map_err(|error| self.caught(ctx, &error))?;
        let reason = unhandled.and_then(|(_, reason)| reason.restore(ctx).ok());
        self.unhandled(ctx, reason)?;
        Ok(value)
    }

    fn drain(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
        ctx.drain_jobs().map_err(|job| {
            job.into_value(ctx)
                .map_or_else(identity, |reason| ctx.throw(reason))
        })
    }

    fn unhandled<'js>(&self, ctx: &Ctx<'js>, reason: Option<JsValue<'js>>) -> Result<(), Failure> {
        reason.map_or(Ok(()), |reason| {
            Err(self.failure(ctx, &reason, describe(&self.slice, &reason)))
        })
    }

    fn settle<'js>(
        &self,
        ctx: &Ctx<'js>,
        promise: &Promise<'js>,
    ) -> Result<Option<JsValue<'js>>, Failure> {
        if promise.state() == PromiseState::Pending {
            return Ok(None);
        }
        promise
            .finish::<JsValue>()
            .map(Some)
            .map_err(|error| self.caught(ctx, &error))
    }
}

fn exhausted(limits: Limits) -> Failure {
    let bound = if limits.memory.is_multiple_of(MIB) {
        format!("{} MiB", limits.memory / MIB)
    } else {
        format!("{} bytes", limits.memory)
    };
    Failure::new(
        Cause::Memory,
        format!("the plugin exceeded the memory bound of {bound}"),
    )
}

type Slot = Rc<RefCell<Option<Box<dyn Streams>>>>;

fn emitter<'js>(ctx: &Ctx<'js>, slot: &Slot) -> rquickjs::Result<Function<'js>> {
    let slot = Rc::clone(slot);
    Function::new(ctx.clone(), move |stream: i32, text: JsString<'js>| {
        let text = text.to_string_lossy().unwrap_or_default();
        let mut held = slot.borrow_mut();
        let streams = held.as_mut()?;
        match stream {
            ERR => streams.err(&text),
            PRINTED => {
                let request = serde_json::from_str(&text).unwrap_or_default();
                return streams.print(&request).err();
            }
            _ => streams.out(&text),
        }
        None
    })
}

fn delivered<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    host: &Object<'js>,
    completion: Completion,
) -> Result<(), Failure> {
    let (ok, text, bytes) = match completion.outcome {
        Ok(delivery) => (true, delivery.value.to_string(), delivery.bytes),
        Err(message) => (false, message, None),
    };
    sandbox.run(ctx, || {
        let bytes = bytes.map(|b| TypedArray::new(ctx.clone(), b)).transpose()?;
        host.get::<_, Function>("complete")?
            .call::<_, ()>((completion.id, ok, text, bytes))
    })
}

fn evaluated<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    host: &Object<'js>,
    capabilities: &Host,
    evaluation: &Promise<'js>,
) -> Result<(), Failure> {
    while sandbox.settle(ctx, evaluation)?.is_none() {
        let completion = capabilities
            .outstanding()
            .then(|| capabilities.evaluating())
            .flatten();
        let _again = sandbox.arm();
        match completion {
            Some(completion) => delivered(sandbox, ctx, host, completion)?,
            None if sandbox.watch.cut() => return Err(stopped()),
            None => {
                if !sandbox.run(ctx, || {
                    host.get::<_, Function>("refuse")?.call::<_, bool>(())
                })? {
                    return Err(Failure::new(Cause::Load, UNFINISHED));
                }
            }
        }
    }
    Ok(())
}

fn exported<'js>(
    ctx: &Ctx<'js>,
    name: &str,
    code: &str,
    export: &str,
) -> rquickjs::Result<Function<'js>> {
    let (module, _) = Module::declare(ctx.clone(), name, code)?.eval()?;
    module.get(export)
}

fn tracking(runtime: &Runtime) -> Rejections {
    let rejections: Rejections = Rc::default();
    let tracked = Rc::clone(&rejections);
    runtime.set_host_promise_rejection_tracker(Some(Box::new(
        move |ctx, promise, reason, handled| {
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
        },
    )));
    rejections
}

struct Copiers<'js> {
    copied: Function<'js>,
    stored: Function<'js>,
    carried: Function<'js>,
    viewed: Function<'js>,
}

fn copiers<'js>(ctx: &Ctx<'js>, code: &str) -> rquickjs::Result<Copiers<'js>> {
    let (module, _) = Module::declare(ctx.clone(), PLAIN_NAME, code)?.eval()?;
    Ok(Copiers {
        copied: module.get("copied")?,
        stored: module.get("stored")?,
        carried: module.get("carried")?,
        viewed: module.get("viewed")?,
    })
}

#[expect(
    unsafe_code,
    reason = "rquickjs reads the bytes of a typed array only through an unsafe call; they are copied out before any JavaScript runs again"
)]
fn copied(bytes: &TypedArray<'_, u8>) -> Vec<u8> {
    unsafe { bytes.as_bytes() }.map_or_else(
        || {
            drop(bytes.ctx().catch());
            Vec::new()
        },
        <[u8]>::to_vec,
    )
}

fn requester<'js>(
    ctx: &Ctx<'js>,
    capabilities: &Rc<Host>,
    watch: &Rc<Watch>,
) -> rquickjs::Result<Function<'js>> {
    let capabilities = Rc::clone(capabilities);
    let watch = Rc::clone(watch);
    Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>,
              id: u32,
              kind: String,
              json: String,
              bytes: Option<TypedArray<'js, u8>>| {
            let uncut = || {
                if watch.cut() {
                    Err(Exception::throw_internal(&ctx, CUT))
                } else {
                    Ok(())
                }
            };
            uncut()?;
            let refused = capabilities.request(id, &kind, &json, bytes.as_ref().map(copied));
            uncut()?;
            Ok::<_, rquickjs::Error>(refused)
        },
    )
}

type Made = (&'static str, &'static str, Stripped);

fn made() -> Result<Vec<Made>, Failure> {
    MAKERS
        .into_iter()
        .chain(LISTENING)
        .map(|(export, name, source)| {
            strip(name, source, Language::TypeScript).map(|stripped| (export, name, stripped))
        })
        .collect()
}

fn makers<'js>(
    ctx: &Ctx<'js>,
    made: &[Made],
    natives: &Object<'js>,
) -> rquickjs::Result<Object<'js>> {
    let makers = Object::new(ctx.clone())?;
    for (export, name, stripped) in made {
        makers.set(*export, exported(ctx, name, &stripped.code, export)?)?;
    }
    let mut inner = JsValue::new_undefined(ctx.clone());
    for (export, _, _) in LISTENING {
        let maker: Function = makers.get(export)?;
        inner = maker.call((natives.clone(), inner))?;
        makers.set(export, inner.clone())?;
    }
    Ok(makers)
}

fn natives<'js>(
    ctx: &Ctx<'js>,
    capabilities: &Rc<Host>,
    sandbox: &Sandbox,
) -> rquickjs::Result<Object<'js>> {
    let capabilities = Rc::clone(capabilities);
    let modules = Rc::clone(&sandbox.modules);
    let complain = move |ctx: Ctx<'js>, id: u32, reason: JsValue<'js>, slice: Function<'js>| {
        let thrown = describe(&Persistent::save(&ctx, slice), &reason);
        let position = thrown
            .stack
            .as_deref()
            .and_then(|stack| modules.borrow().locate(stack));
        let failure = Failure::new(Cause::Exception, thrown.message);
        capabilities.complain(id, &failure.at(position));
    };
    let natives = Object::new(ctx.clone())?;
    let measure = |text: String| text.len();
    natives.set("measure", Function::new(ctx.clone(), measure)?)?;
    natives.set("complain", Function::new(ctx.clone(), complain)?)?;
    Ok(natives)
}

#[derive(Default)]
struct Input {
    text: Utf8,
    ended: bool,
}

enum Step {
    Ended(Ending),
    Reading,
    Stuck,
}

pub(crate) trait Router {
    fn route(&mut self, isolate: &mut DesktopIsolate) -> Result<bool, Failure>;
}

struct Unrouted;

impl Router for Unrouted {
    fn route(&mut self, _: &mut DesktopIsolate) -> Result<bool, Failure> {
        Ok(false)
    }
}

pub struct DesktopIsolate {
    sandbox: Sandbox,
    host: Persistent<Object<'static>>,
    offered: Offered,
    failed: Option<Failure>,
    streams: Slot,
    capabilities: Rc<Host>,
    abandoned: Option<Persistent<JsValue<'static>>>,
    context: Context,
    _runtime: Runtime,
}

impl Engine for Desktop {
    type Isolate = DesktopIsolate;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        self.stopping.clone()
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<DesktopIsolate, Failure>> {
        future::ready(Desktop::start(self, plugin))
    }
}

impl Desktop {
    fn host(&self, plugin: &Plugin, stop: Option<Stop>) -> Host {
        let doors = Doors::new(
            Arc::clone(&self.network),
            Arc::clone(&self.reporter),
            &plugin.identity.plugin,
        );
        Host::new(
            Gate::of(plugin, Target::Desktop),
            self.notify.clone(),
            Arc::clone(&self.listing),
            self.shelf.clone(),
            Arc::clone(&self.clock),
            stop,
            (self.output.clone(), doors),
        )
        .reading(self.library.clone())
    }

    pub fn start(&self, plugin: &Plugin) -> Result<DesktopIsolate, Failure> {
        let limits = self.limits.of(&plugin.grant);
        let entry = plugin.entry()?;
        let marketplace = Marketplace::open(&plugin.marketplace, limits.memory)?;
        let entry = marketplace.entry(entry)?;
        let (runtime, context, slice) = Runtime::new()
            .and_then(|runtime| {
                runtime.set_memory_limit(limits.memory);
                Context::custom::<Intrinsics>(&runtime).map(|context| (runtime, context))
            })
            .and_then(|(runtime, context)| {
                let slice = context.with(|ctx| original_slice(&ctx));
                slice.map(|slice| (runtime, context, slice))
            })
            .map_err(|_| exhausted(limits))?;
        runtime.set_max_stack_size(STACK);
        let stop = self.stopping.as_ref().map(|stopping| Stop {
            stopping: Arc::clone(stopping),
            identity: plugin.identity.clone(),
        });
        let watch = Watch::new(stop.clone());
        let interrupt = Rc::clone(&watch);
        runtime.set_interrupt_handler(Some(Box::new(move || interrupt.interrupt())));
        let rejections = tracking(&runtime);
        let modules = Rc::new(RefCell::new(Modules {
            marketplace,
            stripped: HashMap::new(),
            refusal: None,
        }));
        runtime.set_loader(Resolve(Rc::clone(&modules)), Load(Rc::clone(&modules)));
        let sandbox = Sandbox {
            limits,
            watch,
            modules,
            rejections,
            slice,
        };
        let prelude = strip(PRELUDE_NAME, PRELUDE, Language::TypeScript)?;
        let plain = strip(PLAIN_NAME, PLAIN, Language::TypeScript)?;
        let requests = strip(REQUESTS_NAME, REQUESTS, Language::TypeScript)?;
        let connector = strip(CAPABILITIES_NAME, CAPABILITIES, Language::TypeScript)?;
        let made = made()?;
        let provided = strip(PROVIDED_NAME, PROVIDED, Language::TypeScript)?;
        let invocation = strip(INVOCATION_NAME, INVOCATION, Language::TypeScript)?;
        let streams: Slot = Rc::default();
        let capabilities = Rc::new(self.host(plugin, stop));
        let (host, offered) = context.with(|ctx| {
            let _armed = sandbox.arm();
            let host: Object = sandbox.run(&ctx, || {
                let globals = ctx.globals();
                for name in AMBIENT {
                    globals.remove(name)?;
                }
                let plain = copiers(&ctx, &plain.code)?;
                let ask = exported(&ctx, REQUESTS_NAME, &requests.code, "requests")?;
                let connect = exported(&ctx, CAPABILITIES_NAME, &connector.code, "connect")?;
                let request = requester(&ctx, &capabilities, &sandbox.watch)?;
                let makers = makers(&ctx, &made, &natives(&ctx, &capabilities, &sandbox)?)?;
                let connection: Object = connect.call((request, plain.stored, makers))?;
                let hooks = Object::new(ctx.clone())?;
                hooks.set("viewed", plain.viewed)?;
                hooks.set("ask", ask)?;
                hooks.set("connection", connection)?;
                hooks.set("emit", emitter(&ctx, &streams)?)?;
                let provision = exported(&ctx, PROVIDED_NAME, &provided.code, "provision")?;
                hooks.set("provision", provision.call::<_, Object>((plain.carried,))?)?;
                let invocations = exported(&ctx, INVOCATION_NAME, &invocation.code, "invocations")?;
                hooks.set("invocations", invocations.call::<_, Object>(())?)?;
                let install = exported(&ctx, PRELUDE_NAME, &prelude.code, "install")?;
                install.call((self.version.as_str(), plain.copied, hooks))
            })?;
            let code = sandbox.modules.borrow_mut().prepare(&entry)?;
            let evaluation = sandbox.run(&ctx, || {
                let (_, promise) = Module::declare(ctx.clone(), entry.as_str(), code)?.eval()?;
                Ok(promise)
            })?;
            evaluated(&sandbox, &ctx, &host, &capabilities, &evaluation)?;
            sandbox.run(&ctx, || host.get::<_, Function>("seal")?.call::<_, ()>(()))?;
            let offered = offered_by(&sandbox, &ctx, &host)?;
            Ok((Persistent::save(&ctx, host), offered))
        })?;
        let offered = offered.registered(plugin.provides)?;
        Ok(DesktopIsolate {
            sandbox,
            host,
            offered,
            failed: None,
            streams,
            capabilities,
            abandoned: None,
            context,
            _runtime: runtime,
        })
    }
}

fn offered_by<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    host: &Object<'js>,
) -> Result<Offered, Failure> {
    sandbox
        .run(ctx, || {
            let offered: Object = host.get::<_, Function>("offered")?.call(())?;
            let problem: Option<String> = host.get::<_, Function>("problem")?.call(())?;
            let offered = Offered {
                screen: offered.get("screen")?,
                command: offered.get("command")?,
                provider: offered.get("provider")?,
                stopping: offered.get("stopping")?,
            };
            Ok((offered, problem))
        })
        .and_then(|(offered, problem)| {
            problem.map_or(Ok(offered), |problem| {
                Err(Failure::new(Cause::Registration, problem))
            })
        })
}

impl Isolate for DesktopIsolate {
    fn offered(&self) -> Offered {
        self.offered
    }

    fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> impl Future<Output = Result<Reply, Failure>> {
        future::ready(DesktopIsolate::call(self, offer, member, arguments))
    }

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
        future::ready(DesktopIsolate::requests(self))
    }

    fn settle(
        &mut self,
        id: u64,
        settlement: Settlement,
    ) -> impl Future<Output = Result<(), Failure>> {
        future::ready(DesktopIsolate::settle(self, id, settlement))
    }

    fn show(&mut self, shown: bool) -> impl Future<Output = Result<(), Failure>> {
        future::ready(DesktopIsolate::show(self, shown))
    }

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
        future::ready(DesktopIsolate::resume(self))
    }

    fn effects(&mut self) -> Vec<Effect> {
        self.capabilities.effects()
    }

    fn until(&self) -> Option<Duration> {
        DesktopIsolate::until(self)
    }

    fn hold(&mut self, held: bool) {
        self.capabilities.hold(held);
    }

    fn chunked(&mut self) -> bool {
        self.capabilities.chunked()
    }
}

impl DesktopIsolate {
    #[must_use]
    pub fn until(&self) -> Option<Duration> {
        if self.failed.is_some() {
            return None;
        }
        self.capabilities.until()
    }

    fn fail(&mut self, failure: &Failure) {
        self.failed = Some(failure.clone());
        self.capabilities.forget();
    }

    pub fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> Result<Reply, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let target = offer.target();
        let moment = Moment::answering(offer, member, arguments);
        let arguments = Value::Array(arguments.to_vec()).to_string();
        let sandbox = &self.sandbox;
        let host = &self.host;
        let during = self.capabilities.during(moment);
        let outcome: Result<Reply, Failure> = self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let (host, result) = sandbox.run(&ctx, || {
                let host = host.clone().restore(&ctx)?;
                let arguments = ctx.json_parse(arguments)?;
                let call: Function = host.get("call")?;
                let result: JsValue = call.call((target, member, arguments))?;
                Ok((host, result))
            })?;
            let settled = match result.as_promise() {
                Some(promise) => sandbox.settle(&ctx, promise)?,
                None => Some(result),
            };
            offered_by(sandbox, &ctx, &host)?;
            let Some(value) = settled else {
                return Ok(Reply::Waiting);
            };
            let judged: Option<(Option<JsString>, JsValue)> = sandbox.run(&ctx, || {
                let judge: Function = host.get("judged")?;
                let Some(checked) = judge.call::<_, Option<Object>>((value,))? else {
                    return Ok(None);
                };
                Ok(Some((checked.get("problem")?, checked.get("copy")?)))
            })?;
            let Some((impure, value)) = judged else {
                return Ok(Reply::Unchanged);
            };
            if let Some(impurity) = impure {
                let impurity = capped(&sandbox.slice, impurity).unwrap_or_default();
                return Err(Failure::new(
                    Cause::Exception,
                    format!("the plugin returned a value that is not plain data: {impurity}"),
                ));
            }
            let limit = sandbox.limits.memory / RESULT_SHARE;
            let text = sandbox.run(&ctx, || {
                let Some(text) = ctx.json_stringify(value)? else {
                    return Ok(Some(String::from("null")));
                };
                let length: usize = host.get::<_, Function>("length")?.call((text.clone(),))?;
                let text = (length <= limit)
                    .then_some(text)
                    .map(JsString::to_cstring)
                    .transpose()?;
                Ok(text
                    .filter(|text| text.len() <= limit)
                    .map(|text| String::from_utf8_lossy(text.as_bytes()).into_owned()))
            })?;
            let text = text.ok_or_else(|| oversized(limit))?;
            serde_json::from_str(&text)
                .map(Reply::Value)
                .map_err(|error| {
                    Failure::new(
                        Cause::Exception,
                        format!("the plugin returned a value that is not plain data: {error}"),
                    )
                })
        });
        drop(during);
        if let Err(failure) = &outcome {
            self.fail(failure);
        }
        outcome
    }

    pub fn command(
        &mut self,
        invocation: &Invocation,
        streams: Box<dyn Streams>,
    ) -> Result<Ending, Failure> {
        self.routed(invocation, streams, &mut Unrouted)
    }

    pub(crate) fn routed(
        &mut self,
        invocation: &Invocation,
        streams: Box<dyn Streams>,
        router: &mut dyn Router,
    ) -> Result<Ending, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        self.streams.replace(Some(streams));
        let capabilities = Rc::clone(&self.capabilities);
        let during = capabilities.during(Moment {
            headless: true,
            ..Moment::default()
        });
        let outcome = self.drive(invocation, router);
        drop(during);
        let handed = matches!(outcome, Ok(Ending::Open(_)));
        if handed || self.sandbox.watch.stop.is_none() {
            capabilities.forget();
        }
        self.streams.replace(None);
        if let Err(failure) = &outcome {
            self.fail(failure);
        }
        outcome
    }

    pub fn resume(&mut self) -> Result<bool, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        self.capabilities.moved();
        self.capabilities.gather();
        while let Some(completion) = self.capabilities.gathered() {
            if let Err(failure) = self.complete(completion) {
                self.fail(&failure);
                return Err(failure);
            }
        }
        let abandoned = self.abandoned.take();
        if let Some(result) = abandoned {
            match self.judged(&result) {
                Ok(true) => {}
                Ok(false) => self.abandoned = Some(result),
                Err(failure) => {
                    self.fail(&failure);
                    return Err(failure);
                }
            }
        }
        Ok(self.capabilities.moved())
    }

    fn judged(&self, result: &Persistent<JsValue<'static>>) -> Result<bool, Failure> {
        let sandbox = &self.sandbox;
        self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let host = sandbox.run(&ctx, || self.host.clone().restore(&ctx))?;
            let value = sandbox.run(&ctx, || result.clone().restore(&ctx))?;
            let settled = match value.as_promise() {
                Some(promise) => sandbox.settle(&ctx, promise)?,
                None => Some(value.clone()),
            };
            let Some(value) = settled else {
                return Ok(false);
            };
            let verdict = || -> rquickjs::Result<Option<String>> {
                let verdict: Object = host.get::<_, Function>("verdict")?.call((value,))?;
                verdict.get("problem")
            };
            let problem = sandbox.run(&ctx, verdict)?;
            problem.map_or(Ok(true), |problem| {
                Err(Failure::new(Cause::Exception, problem))
            })
        })
    }

    fn complete(&self, completion: Completion) -> Result<(), Failure> {
        let sandbox = &self.sandbox;
        self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let host = sandbox.run(&ctx, || self.host.clone().restore(&ctx))?;
            delivered(sandbox, &ctx, &host, completion)
        })
    }

    fn drive(
        &mut self,
        invocation: &Invocation,
        router: &mut dyn Router,
    ) -> Result<Ending, Failure> {
        let arguments = Value::Array(vec![invocation.to_value()]).to_string();
        let sandbox = &self.sandbox;
        let host = &self.host;
        let result = self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let result = sandbox.run(&ctx, || {
                let host = host.clone().restore(&ctx)?;
                let arguments = ctx.json_parse(arguments)?;
                let call: Function = host.get("call")?;
                call.call::<_, JsValue>(("command", "", arguments))
            })?;
            Ok::<_, Failure>(Persistent::save(&ctx, result))
        })?;
        let mut input = Input::default();
        loop {
            if self.sandbox.watch.asked() {
                self.abandoned = Some(result);
                return Ok(Ending::Interrupted);
            }
            let step = self.step(&result)?;
            if !matches!(step, Step::Ended(_))
                && (self.completed(self.capabilities.ready())?
                    || router.route(self)?
                    || self.completed(self.blocking())?
                    || self.sandbox.watch.asked())
            {
                continue;
            }
            match step {
                Step::Ended(ending) => return Ok(ending),
                Step::Stuck => return Err(Failure::new(Cause::Exception, UNSETTLED)),
                Step::Reading => {
                    let text = self.input(&mut input);
                    if self.sandbox.watch.asked() {
                        self.abandoned = Some(result);
                        return Ok(Ending::Interrupted);
                    }
                    let sandbox = &self.sandbox;
                    let host = &self.host;
                    self.context.with(|ctx| {
                        let _armed = sandbox.arm();
                        sandbox.run(&ctx, || {
                            let host = host.clone().restore(&ctx)?;
                            host.get::<_, Function>("deliver")?.call::<_, ()>((text,))
                        })
                    })?;
                }
            }
        }
    }

    fn completed(&self, completion: Option<Completion>) -> Result<bool, Failure> {
        completion.map_or(Ok(false), |completion| {
            self.complete(completion).map(|()| true)
        })
    }

    pub(crate) fn outstanding(&self) -> bool {
        self.capabilities.outstanding()
    }

    pub(crate) fn serving(&self) -> bool {
        self.capabilities.serving()
    }

    fn blocking(&self) -> Option<Completion> {
        self.capabilities
            .outstanding()
            .then(|| self.capabilities.wait())
            .flatten()
    }

    fn step(&self, result: &Persistent<JsValue<'static>>) -> Result<Step, Failure> {
        let sandbox = &self.sandbox;
        self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let host = sandbox.run(&ctx, || self.host.clone().restore(&ctx))?;
            offered_by(sandbox, &ctx, &host)?;
            let asked = sandbox.run(&ctx, || {
                let opened = host.get::<_, Function>("opened")?.call(())?;
                let reading = host.get::<_, Function>("reading")?.call(())?;
                Ok((opened, reading))
            });
            let (opened, reading): (Option<Vec<String>>, bool) = asked?;
            if let Some(args) = opened {
                return Ok(Step::Ended(Ending::Open(args)));
            }
            let value = sandbox.run(&ctx, || result.clone().restore(&ctx))?;
            let settled = match value.as_promise() {
                Some(promise) => sandbox.settle(&ctx, promise)?,
                None => Some(value),
            };
            let Some(value) = settled else {
                return Ok(if reading { Step::Reading } else { Step::Stuck });
            };
            let judged = sandbox.run(&ctx, || {
                let verdict: Object = host.get::<_, Function>("verdict")?.call((value,))?;
                Ok((verdict.get("status")?, verdict.get("problem")?))
            });
            let (status, problem): (u8, Option<String>) = judged?;
            problem.map_or(Ok(Step::Ended(Ending::Status(status))), |problem| {
                Err(Failure::new(Cause::Exception, problem))
            })
        })
    }

    fn input(&self, input: &mut Input) -> Option<String> {
        while !input.ended {
            let chunk = self
                .streams
                .borrow_mut()
                .as_mut()
                .and_then(|streams| streams.read());
            let Some(bytes) = chunk else {
                input.ended = true;
                return input.text.finish();
            };
            let text = input.text.push(&bytes);
            if !text.is_empty() {
                return Some(text);
            }
        }
        None
    }

    pub fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let sandbox = &self.sandbox;
        let host = &self.host;
        let text = self.context.with(|ctx| {
            let _armed = sandbox.arm();
            sandbox.run(&ctx, || {
                let host = host.clone().restore(&ctx)?;
                host.get::<_, Function>("taken")?.call::<_, String>(())
            })
        });
        let list = serde_json::from_str::<Value>(&text?).map_err(|error| {
            Failure::new(
                Cause::Exception,
                format!("the host cannot read the requests the plugin made: {error}"),
            )
        });
        if let Err(failure) = &list {
            self.fail(failure);
        }
        Ok(HostRequest::listed(&list?))
    }

    pub fn settle(&mut self, id: u64, settlement: Settlement) -> Result<(), Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let (fulfilled, outcome) = match settlement {
            Settlement::Fulfil(value) => (true, value.map(|value| value.to_string())),
            Settlement::Reject(reason) => (false, Some(Value::from(reason).to_string())),
        };
        let sandbox = &self.sandbox;
        let host = &self.host;
        let settled = self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let host = sandbox.run(&ctx, || {
                let host = host.clone().restore(&ctx)?;
                let outcome = match outcome {
                    Some(text) => ctx.json_parse(text)?,
                    None => JsValue::new_undefined(ctx.clone()),
                };
                host.get::<_, Function>("settle")?
                    .call::<_, ()>((id, fulfilled, outcome))?;
                Ok(host)
            })?;
            offered_by(sandbox, &ctx, &host).map(drop)
        });
        if let Err(failure) = &settled {
            self.fail(failure);
        }
        settled
    }

    pub fn show(&mut self, shown: bool) -> Result<(), Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let sandbox = &self.sandbox;
        let host = &self.host;
        self.context.with(|ctx| {
            let _armed = sandbox.arm();
            sandbox.run(&ctx, || {
                let host = host.clone().restore(&ctx)?;
                host.get::<_, Function>("show")?.call::<_, ()>((shown,))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use rquickjs::{Context, Error, Function, Module, Runtime};

    use super::{REQUESTS, Thrown, thrown};
    use crate::strip::{Language, strip};

    const QUEUE: &str = include_str!("queue.ts");

    fn drained(name: &str, source: &str, export: &str, script: &str) -> String {
        let runtime = Runtime::new().expect("a runtime");
        let context = Context::full(&runtime).expect("a context");
        let stripped = strip(name, source, Language::TypeScript).expect("the module strips");
        context.with(|ctx| {
            let (module, _) = Module::declare(ctx.clone(), name, stripped.code)
                .and_then(Module::eval)
                .expect("the module evaluates");
            let made: Function = module.get(export).expect("the export");
            ctx.globals()
                .set(export, made)
                .expect("the export is reachable");
            ctx.eval::<String, _>(script).expect("the script runs")
        })
    }

    #[test]
    fn a_queue_keeps_nothing_it_has_handed_out_or_cleared() {
        let script = "const held = Object.create(null);\nconst made = queue(held);\nmade.add(1); made.add(2); made.add(3);\nconst taken = [made.take(), made.take()];\nmade.clear();\nmade.add(4);\ntaken.push(made.take(), made.take());\n`${JSON.stringify(taken)} ${Reflect.ownKeys(held).length}`";
        assert_eq!(
            drained("tx:queue", QUEUE, "queue", script),
            "[1,2,4,null] 0"
        );
    }

    #[test]
    fn a_settled_request_leaves_no_waiter_behind() {
        let script = "const waiting = Object.create(null);\nconst copied = (value) => ({ problem: undefined, copy: value });\nconst made = requests(copied, () => true, () => undefined, waiting);\nmade.show(true);\nmade.input({ message: \"a\" });\nconst one = Reflect.ownKeys(waiting).length;\nmade.settle(1, true, \"x\");\n`${one} ${Reflect.ownKeys(waiting).length}`";
        assert_eq!(drained("tx:requests", REQUESTS, "requests", script), "1 0");
    }

    #[test]
    fn an_engine_error_that_threw_nothing_is_described_by_its_text() {
        let described = Thrown {
            message: String::from("InternalError: out of memory"),
            stack: None,
            exhausted: true,
        };
        let thrown = thrown(described, &Error::Unknown);
        assert_eq!(thrown.message, Error::Unknown.to_string());
        assert_eq!(thrown.stack, None);
        assert!(thrown.exhausted);
    }
}
