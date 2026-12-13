use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    convert::identity,
    rc::Rc,
    time::{Duration, Instant},
};

use rquickjs::{
    Coerced, Context, Ctx, Error, Exception, Function, Module, Object, Persistent, Promise,
    Runtime, String as JsString, Value as JsValue,
    context::intrinsic,
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
    promise::PromiseState,
};

use crate::{
    Engine, Isolate, Limits, Offer, Offered, Plugin, Reply, Value,
    failure::{Cause, Failure, Position},
    marketplace::Marketplace,
    strip::{Language, Stripped, strip},
};

const PRELUDE: &str = include_str!("prelude.ts");
const PRELUDE_NAME: &str = "tx:prelude";
const AMBIENT: [&str; 4] = ["InternalError", "queueMicrotask", "atob", "btoa"];
const OUT_OF_MEMORY: &str = "out of memory";
const STACK: usize = 512 * 1024;
const MIB: usize = 1024 * 1024;
const TEXT_LIMIT: usize = 16 * 1024;
const TRUNCATED: &str = " [truncated]";
const RESULT_SHARE: usize = 16;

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

pub struct Desktop {
    version: String,
    limits: Limits,
}

impl Desktop {
    #[must_use]
    pub fn new(version: &str, limits: Limits) -> Self {
        Self {
            version: version.to_owned(),
            limits,
        }
    }
}

struct Thrown {
    message: String,
    stack: Option<String>,
}

fn capped(text: JsString<'_>) -> Option<String> {
    let text = text.to_cstring().ok()?;
    let bytes = text.as_bytes();
    let kept = String::from_utf8_lossy(bytes.get(..TEXT_LIMIT).unwrap_or(bytes));
    let marker = if bytes.len() > TEXT_LIMIT {
        TRUNCATED
    } else {
        ""
    };
    Some(format!("{kept}{marker}"))
}

fn property(exception: &Exception<'_>, key: &str) -> Option<String> {
    let text: Option<Coerced<JsString>> = exception.get(key).ok()?;
    text.and_then(|text| capped(text.0))
}

fn describe(value: &JsValue<'_>) -> Thrown {
    if let Some(exception) = value.as_exception() {
        let name: Option<JsString> = exception.get("name").ok().flatten();
        let message = [name.and_then(capped), property(exception, "message")]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(": ");
        let stack = property(exception, "stack");
        drop(value.ctx().catch());
        return Thrown { message, stack };
    }
    let message = value
        .as_string()
        .and_then(|text| capped(text.clone()))
        .unwrap_or_else(|| format!("a thrown {}", value.type_name()));
    Thrown {
        message,
        stack: None,
    }
}

fn thrown(ctx: &Ctx<'_>, error: &Error) -> Thrown {
    let caught = describe(&ctx.catch());
    let engine = (!error.is_exception()).then_some(error.to_string());
    Thrown {
        message: engine.unwrap_or(caught.message),
        stack: caught.stack,
    }
}

#[derive(Default)]
struct Watch {
    deadline: Cell<Option<Instant>>,
    expired: Cell<bool>,
}

struct Armed<'a>(&'a Watch);

impl Drop for Armed<'_> {
    fn drop(&mut self) {
        self.0.deadline.set(None);
    }
}

impl Watch {
    fn arm(&self, bound: Duration) -> Armed<'_> {
        self.expired.set(false);
        self.deadline.set(Some(Instant::now() + bound));
        Armed(self)
    }

    fn interrupt(&self) -> bool {
        let expired = self
            .deadline
            .get()
            .is_some_and(|deadline| Instant::now() > deadline);
        if expired {
            self.expired.set(true);
        }
        expired
    }
}

struct Modules {
    marketplace: Marketplace,
    stripped: HashMap<String, Stripped>,
    refusal: Option<Failure>,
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
        stack.lines().find_map(|frame| {
            let location = frame.trim().strip_prefix("at ")?;
            let location = location
                .rsplit_once(" (")
                .map_or(location, |(_, inside)| inside.trim_end_matches(')'));
            let (rest, column) = location.rsplit_once(':')?;
            let (file, line) = rest.rsplit_once(':')?;
            self.stripped
                .get(file)?
                .original(line.parse().ok()?, column.parse().ok()?)
        })
    }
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
    modules.borrow_mut().refusal = Some(failure);
    Exception::from_message(ctx.clone(), &message)
        .map_or_else(identity, |exception| ctx.throw(exception.into_value()))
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
}

impl Sandbox {
    fn failure(&self, thrown: Thrown) -> Failure {
        let mut modules = self.modules.borrow_mut();
        let position = thrown
            .stack
            .as_deref()
            .and_then(|stack| modules.locate(stack));
        if let Some(refusal) = modules
            .refusal
            .take_if(|refusal| thrown.message.contains(&refusal.message))
        {
            return refusal;
        }
        let failure = if self.watch.expired.get() {
            Failure::new(
                Cause::Time,
                format!(
                    "the plugin ran longer than the time bound of {} ms",
                    self.limits.time.as_millis()
                ),
            )
        } else if thrown.message.ends_with(OUT_OF_MEMORY) {
            exhausted(self.limits)
        } else {
            Failure::new(Cause::Exception, thrown.message)
        };
        failure.at(position)
    }

    fn caught(&self, ctx: &Ctx<'_>, error: &Error) -> Failure {
        self.failure(thrown(ctx, error))
    }

    fn arm(&self) -> Armed<'_> {
        self.watch.arm(self.limits.time)
    }

    fn run<T>(
        &self,
        ctx: &Ctx<'_>,
        work: impl FnOnce() -> rquickjs::Result<T>,
    ) -> Result<T, Failure> {
        self.modules.borrow_mut().refusal = None;
        self.rejections.borrow_mut().clear();
        let outcome = work().and_then(|value| Self::drain(ctx).map(|()| value));
        let unhandled = self.rejections.borrow_mut().drain(..).next();
        let value = outcome.map_err(|error| self.caught(ctx, &error))?;
        let reason = unhandled.and_then(|(_, reason)| reason.restore(ctx).ok());
        self.unhandled(reason.map(|reason| describe(&reason)))?;
        Ok(value)
    }

    fn drain(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
        ctx.drain_jobs().map_err(|job| {
            job.into_value(ctx)
                .map_or_else(identity, |reason| ctx.throw(reason))
        })
    }

    fn unhandled(&self, reason: Option<Thrown>) -> Result<(), Failure> {
        reason.map_or(Ok(()), |reason| Err(self.failure(reason)))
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

pub struct DesktopIsolate {
    sandbox: Sandbox,
    host: Persistent<Object<'static>>,
    offered: Offered,
    failed: Option<Failure>,
    context: Context,
    _runtime: Runtime,
}

impl Engine for Desktop {
    type Isolate = DesktopIsolate;

    fn start(&self, plugin: &Plugin) -> Result<DesktopIsolate, Failure> {
        let marketplace = Marketplace::open(&plugin.marketplace, self.limits.memory)?;
        let entry = marketplace.entry(&plugin.entry)?;
        let (runtime, context) = Runtime::new()
            .and_then(|runtime| {
                runtime.set_memory_limit(self.limits.memory);
                Context::custom::<Intrinsics>(&runtime).map(|context| (runtime, context))
            })
            .map_err(|_| exhausted(self.limits))?;
        runtime.set_max_stack_size(STACK);
        let watch = Rc::new(Watch::default());
        let interrupt = Rc::clone(&watch);
        runtime.set_interrupt_handler(Some(Box::new(move || interrupt.interrupt())));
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
        let modules = Rc::new(RefCell::new(Modules {
            marketplace,
            stripped: HashMap::new(),
            refusal: None,
        }));
        runtime.set_loader(Resolve(Rc::clone(&modules)), Load(Rc::clone(&modules)));
        let sandbox = Sandbox {
            limits: self.limits,
            watch,
            modules,
            rejections,
        };
        let prelude = strip(PRELUDE_NAME, PRELUDE, Language::TypeScript)?;
        let (host, offered) = context.with(|ctx| {
            let _armed = sandbox.arm();
            let host: Object = sandbox.run(&ctx, || {
                let globals = ctx.globals();
                for name in AMBIENT {
                    globals.remove(name)?;
                }
                let (module, _) = Module::declare(ctx.clone(), PRELUDE_NAME, prelude.code)?.eval()?;
                let install: Function = module.get("install")?;
                install.call((self.version.as_str(),))
            })?;
            let code = sandbox.modules.borrow_mut().prepare(&entry)?;
            let evaluation = sandbox.run(&ctx, || {
                let (_, promise) = Module::declare(ctx.clone(), entry.as_str(), code)?.eval()?;
                Ok(promise)
            })?;
            if sandbox.settle(&ctx, &evaluation)?.is_none() {
                return Err(Failure::new(
                    Cause::Load,
                    "the entry module did not finish evaluating: it awaits something that never settles",
                ));
            }
            sandbox.run(&ctx, || host.get::<_, Function>("seal")?.call::<_, ()>(()))?;
            let offered = offered_by(&sandbox, &ctx, &host)?;
            Ok((Persistent::save(&ctx, host), offered))
        })?;
        if offered == Offered::default() {
            return Err(Failure::new(
                Cause::Registration,
                "the plugin offers nothing: its entry module must call tx.mount or tx.command",
            ));
        }
        Ok(DesktopIsolate {
            sandbox,
            host,
            offered,
            failed: None,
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
            Ok((offered.get("screen")?, offered.get("command")?, problem))
        })
        .and_then(|(screen, command, problem)| {
            problem.map_or(Ok(Offered { screen, command }), |problem| {
                Err(Failure::new(Cause::Registration, problem))
            })
        })
}

impl Isolate for DesktopIsolate {
    fn offered(&self) -> Offered {
        self.offered
    }

    fn call(&mut self, offer: Offer, member: &str, arguments: &[Value]) -> Result<Reply, Failure> {
        if let Some(failure) = &self.failed {
            return Err(failure.clone());
        }
        let target = match offer {
            Offer::Screen => "screen",
            Offer::Command => "command",
        };
        let arguments = Value::Array(arguments.to_vec()).to_string();
        let sandbox = &self.sandbox;
        let host = &self.host;
        let outcome: Result<Reply, Failure> = self.context.with(|ctx| {
            let _armed = sandbox.arm();
            let (host, result) = sandbox.run(&ctx, || {
                let host = host.clone().restore(&ctx)?;
                let arguments = ctx.json_parse(arguments)?;
                let result: JsValue = host
                    .get::<_, Function>("call")?
                    .call((target, member, arguments))?;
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
            let limit = sandbox.limits.memory / RESULT_SHARE;
            let text = sandbox.run(&ctx, || {
                let Some(text) = ctx.json_stringify(value)? else {
                    return Ok(Some(String::from("null")));
                };
                let text = text.to_cstring()?;
                Ok((text.len() <= limit).then(|| String::from_utf8_lossy(text.as_bytes()).into_owned()))
            })?;
            let text = text.ok_or_else(|| {
                Failure::new(
                    Cause::Exception,
                    format!("the plugin returned more than {limit} bytes of data, a sixteenth of the memory bound"),
                )
            })?;
            serde_json::from_str(&text)
                .map(Reply::Value)
                .map_err(|error| {
                    Failure::new(
                        Cause::Exception,
                        format!("the plugin returned a value that is not plain data: {error}"),
                    )
                })
        });
        if let Err(failure) = &outcome {
            self.failed = Some(failure.clone());
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use rquickjs::{Context, Error, Runtime};

    use super::thrown;

    #[test]
    fn an_engine_error_that_threw_nothing_is_described_by_its_text() {
        let runtime = Runtime::new().expect("a runtime");
        let context = Context::full(&runtime).expect("a context");
        context.with(|ctx| {
            let thrown = thrown(&ctx, &Error::Unknown);
            assert_eq!(thrown.message, Error::Unknown.to_string());
            assert_eq!(thrown.stack, None);
        });
    }
}
