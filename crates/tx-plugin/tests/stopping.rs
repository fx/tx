use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs, future,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Admit, Cause, Clock, Desktop, DesktopIsolate, Ending, Engine, Failure, Grant, Halted, Handle,
    Identity, Invocation, Isolate, Limits, Offer, Plugin, Reply, Routed, STOP_BOUND, Shelf,
    Shelving, Sizes, Stopping, Streams, block_on, unnotified, unstarted,
};

const VERSION: &str = "3.0.0-test";
const FOREVER: &str = "await new Promise<void>(() => undefined);";

#[derive(Clone, Default)]
struct Manual(Arc<AtomicU64>);

impl Manual {
    fn at(&self, milliseconds: u64) {
        self.0.store(milliseconds, Ordering::SeqCst);
    }
}

impl Clock for Manual {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

type Once = Box<dyn FnOnce() + Send>;
type Hook = Box<dyn Fn(&str, &str) -> Result<(), String> + Send + Sync>;

#[derive(Clone, Default)]
struct Log {
    values: Arc<Mutex<BTreeMap<(String, String), String>>>,
    order: Arc<Mutex<Vec<String>>>,
    hook: Arc<Mutex<Option<Hook>>>,
}

impl Log {
    fn order(&self) -> Vec<String> {
        self.order
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn value(&self, scope: &str, key: &str) -> Option<String> {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(scope.to_owned(), key.to_owned()))
            .cloned()
    }

    fn hook(&self, hook: impl Fn(&str, &str) -> Result<(), String> + Send + Sync + 'static) {
        *self.hook.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
    }
}

fn answered<T: 'static>(value: Result<T, String>) -> Shelving<T> {
    Box::pin(future::ready(value))
}

impl Shelf for Log {
    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        answered(Ok(self.value(scope, key)))
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        let hooked = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map_or(Ok(()), |hook| hook(scope, key));
        let admitted = admit(Sizes::default()).and(hooked);
        if admitted.is_ok() {
            self.values
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert((scope.to_owned(), key.to_owned()), value.to_owned());
            self.order
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(format!("{scope} {key}={value}"));
        }
        answered(admitted)
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(scope.to_owned(), key.to_owned()));
        answered(Ok(()))
    }

    fn keys(&self, _: &str) -> Shelving<Vec<String>> {
        answered(Ok(Vec::new()))
    }
}

#[derive(Clone)]
struct Counted {
    desktop: Desktop,
    started: Rc<RefCell<Vec<String>>>,
    finishing: Rc<RefCell<Option<Once>>>,
}

impl Engine for Counted {
    type Isolate = DesktopIsolate;

    fn writing(&self) -> bool {
        if let Some(hook) = self.finishing.take() {
            hook();
        }
        false
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<DesktopIsolate, Failure>> {
        self.started
            .borrow_mut()
            .push(plugin.identity.plugin.clone());
        future::ready(self.desktop.start(plugin))
    }
}

struct World {
    directory: TempDir,
    clock: Manual,
    log: Log,
    lines: Arc<Mutex<Vec<String>>>,
    reported: Arc<Mutex<Option<Once>>>,
    stopping: Arc<Stopping>,
    engine: Counted,
    routed: Routed<Counted>,
    woken: mpsc::Receiver<()>,
}

fn world() -> World {
    let clock = Manual::default();
    assembled(clock.clone(), Arc::new(clock))
}

struct Real(Instant);

impl Clock for Real {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

fn world_in_real_time() -> World {
    assembled(Manual::default(), Arc::new(Real(Instant::now())))
}

fn assembled(clock: Manual, timing: Arc<dyn Clock + Send + Sync>) -> World {
    let log = Log::default();
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = Arc::clone(&lines);
    let reported: Arc<Mutex<Option<Once>>> = Arc::default();
    let reporting = Arc::clone(&reported);
    let stopping = Arc::new(Stopping::new(
        Arc::clone(&timing),
        Box::new(move |line| {
            heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line.to_owned());
            let hook = reporting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(hook) = hook {
                hook();
            }
        }),
    ));
    let (wake, woken) = mpsc::channel();
    let desktop = Desktop::new(VERSION, Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .timing(timing)
        .storing(Arc::new(log.clone()))
        .stopping(Arc::clone(&stopping));
    let engine = Counted {
        desktop,
        started: Rc::default(),
        finishing: Rc::default(),
    };
    let routed = Routed::new(engine.clone()).halting(Arc::clone(&stopping));
    World {
        directory: tempfile::tempdir().expect("a temporary directory"),
        clock,
        log,
        lines,
        reported,
        stopping,
        engine,
        routed,
        woken,
    }
}

impl World {
    fn plugin(&self, name: &str, source: &str) -> Plugin {
        fs::write(self.directory.path().join(format!("{name}.ts")), source)
            .expect("the module is written");
        Plugin {
            identity: Identity {
                marketplace: String::from("tools"),
                plugin: name.to_owned(),
            },
            marketplace: self.directory.path().to_path_buf(),
            entry: Some(format!("{name}.ts")),
            grant: Grant {
                storage: Some(format!("tools/{name}")),
                ..Grant::default()
            },
            ..Plugin::default()
        }
    }

    fn provider(&self, name: &str, source: &str) -> Plugin {
        Plugin {
            provides: true,
            ..self.plugin(name, source)
        }
    }

    fn user(&self, name: &str, source: &str, provider: &Plugin) -> Plugin {
        let mut plugin = self.plugin(name, source);
        let used = provider.identity.plugin.clone();
        plugin.grant.uses = vec![used.clone()];
        plugin.uses.insert(used, Arc::new(provider.clone()));
        plugin
    }

    fn start(&self, plugin: &Plugin) -> Handle<Counted> {
        block_on(self.routed.start(plugin)).expect("the plugin starts")
    }

    fn halt(&self, about: Option<&Plugin>) -> Halted {
        block_on(
            self.routed
                .halt(about.map(|plugin| plugin.identity.clone())),
        )
    }

    fn settle(&self, about: Option<&Plugin>) -> Halted {
        loop {
            match self.halt(about) {
                Halted::Waiting(_) => self
                    .woken
                    .recv_timeout(Duration::from_secs(10))
                    .expect("an arrival wakes the stop"),
                other => return other,
            }
        }
    }

    fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn started(&self) -> Vec<String> {
        self.engine.started.borrow().clone()
    }

    fn stored(&self, plugin: &str, key: &str) -> Option<String> {
        self.log.value(&format!("tools/{plugin}"), key)
    }
}

fn press(handle: &mut Handle<Counted>, key: &str) -> Result<(), Failure> {
    let key = json!({ "key": key, "ctrl": false, "alt": false, "shift": false, "meta": false });
    handle.call(Offer::Screen, "key", &[key]).now()?;
    block_on(handle.requests()).map(|_| ())
}

fn shown(handle: &mut Handle<Counted>) -> String {
    match block_on(handle.call(
        Offer::Screen,
        "view",
        &[json!({ "columns": 80, "rows": 24 })],
    )) {
        Ok(Reply::Value(value)) => value["text"].as_str().unwrap_or_default().to_owned(),
        other => panic!("the view must describe the screen, not {other:?}"),
    }
}

trait Now<T> {
    fn now(self) -> T;
}

impl<F: Future> Now<F::Output> for F {
    fn now(self) -> F::Output {
        block_on(self)
    }
}

fn screen(handler: &str) -> String {
    format!(
        "let count = 0;\ntx.mount({{ view: () => ({{ type: \"text\", text: String(count) }}), key: () => {{ count += 1; }} }});\ntx.stopping({handler});\n"
    )
}

fn writes(key: &str) -> String {
    format!("async () => {{ await tx.storage.write(\"{key}\", count); }}")
}

#[test]
fn a_stop_that_notifies_nobody_ends_at_once() {
    let world = world();
    let quiet = world.plugin(
        "quiet",
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\n",
    );
    let _quiet = world.start(&quiet);
    assert!(!world.stopping.asked());
    assert_eq!(world.settle(None), Halted::Quit);
    world.stopping.quit(None);
    assert!(world.stopping.ends(&quiet.identity));
    assert_eq!(world.settle(Some(&quiet)), Halted::Quit);
    assert!(!world.stopping.asked());
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn handlers_are_called_in_turn_the_plugin_the_stop_is_about_first() {
    let world = world();
    let plugins: Vec<Plugin> = ["a", "b", "c"]
        .into_iter()
        .map(|name| world.plugin(name, &screen(&writes("stopped"))))
        .collect();
    let _handles: Vec<_> = plugins.iter().map(|plugin| world.start(plugin)).collect();
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugins[1])), Halted::Quit);
    assert_eq!(
        world.log.order(),
        [
            "tools/b stopped=0",
            "tools/a stopped=0",
            "tools/c stopped=0"
        ]
    );
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn the_end_of_a_command_notifies_its_plugin_first_then_the_rest_in_the_order_they_started() {
    let world = world();
    let plugins: Vec<Plugin> = ["a", "b", "c"]
        .into_iter()
        .map(|name| world.plugin(name, &screen(&writes("stopped"))))
        .collect();
    let _handles: Vec<_> = plugins.iter().map(|plugin| world.start(plugin)).collect();
    world.stopping.command(&plugins[2].identity);
    world.stopping.command(&plugins[0].identity);
    assert_eq!(world.settle(None), Halted::Quit);
    assert_eq!(
        world.log.order(),
        [
            "tools/c stopped=0",
            "tools/a stopped=0",
            "tools/b stopped=0"
        ]
    );
}

#[test]
fn a_handler_that_awaits_keeps_the_stop_until_it_settles_and_works_without_capabilities() {
    let world = world();
    let screen_plugin = Plugin {
        grant: Grant::default(),
        ..world.plugin(
            "plain",
            &screen("async () => { await tx.sleep(500); count = 100; }"),
        )
    };
    let provider = Plugin {
        grant: Grant::default(),
        ..world.provider(
            "helper",
            "tx.provide({ ping: () => 1 });\ntx.stopping(async () => { await tx.sleep(800); });\n",
        )
    };
    let user = world.user(
        "user",
        "const helper = tx.use<{ ping: () => Promise<number> }>(\"helper\");\ntx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: () => { void helper.ping(); } });\n",
        &provider,
    );
    let mut plain = world.start(&screen_plugin);
    let mut caller = world.start(&user);
    press(&mut caller, "x").expect("the provider is called");
    assert_eq!(world.started(), ["plain", "user", "helper"]);
    world.stopping.quit(None);
    assert_eq!(
        world.halt(Some(&screen_plugin)),
        Halted::Waiting(Some(Duration::from_millis(500)))
    );
    world.clock.at(500);
    assert_eq!(
        world.halt(Some(&screen_plugin)),
        Halted::Waiting(Some(Duration::from_millis(300)))
    );
    world.clock.at(800);
    assert_eq!(world.settle(Some(&screen_plugin)), Halted::Quit);
    assert_eq!(world.lines(), Vec::<String>::new());
    assert!(press(&mut plain, "x").is_err());
}

#[test]
fn a_handler_that_never_finishes_is_named_when_the_bound_passes() {
    let world = world();
    let plugin = world.plugin("slow", &screen(&format!("async () => {{ {FOREVER} }}")));
    let _handle = world.start(&plugin);
    world.clock.at(1_000);
    world.stopping.quit(None);
    world.clock.at(1_500);
    assert_eq!(
        world.halt(Some(&plugin)),
        Halted::Waiting(Some(Duration::from_millis(1_500)))
    );
    world.clock.at(2_999);
    assert_eq!(
        world.halt(Some(&plugin)),
        Halted::Waiting(Some(Duration::from_millis(1)))
    );
    world.clock.at(3_000);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(world.lines(), ["tx: slow did not finish stopping"]);
}

#[test]
fn the_bound_stops_a_busy_handler_and_the_next_is_never_called() {
    let world = world();
    let first = world.plugin(
        "first",
        &screen("() => { void tx.storage.write(\"saved\", true); for (;;) {} }"),
    );
    let second = world.plugin("second", &screen(&writes("stopped")));
    let _first = world.start(&first);
    let _second = world.start(&second);
    let clock = world.clock.clone();
    world.log.hook(move |_, _| {
        clock.at(STOP_BOUND.as_millis().try_into().unwrap_or(u64::MAX));
        Ok(())
    });
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&first)), Halted::Quit);
    assert_eq!(world.log.order(), ["tools/first saved=true"]);
    assert_eq!(
        world.lines(),
        [
            "tx: first did not finish stopping",
            "tx: second was stopped before it was notified"
        ]
    );
}

#[test]
fn a_repeated_request_stops_a_busy_handler_at_once_and_keeps_its_write() {
    let world = world();
    let plugin = world.plugin(
        "busy",
        &screen("() => { void tx.storage.write(\"draft\", \"saved\"); for (;;) {} }"),
    );
    let _handle = world.start(&plugin);
    let stopping = Arc::clone(&world.stopping);
    world.log.hook(move |_, _| {
        stopping.quit(None);
        Ok(())
    });
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.stored("busy", "draft"),
        Some(String::from("\"saved\""))
    );
    assert_eq!(world.lines(), ["tx: busy did not finish stopping"]);
}

fn computed() -> Duration {
    Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).expect("the thread's processor time")
}

#[test]
fn a_slow_write_finishes_and_its_run_is_stopped_as_it_returns_not_as_a_failure() {
    let world = world();
    let plugin = world.plugin(
        "slow",
        &screen(
            "async () => { await tx.storage.write(\"draft\", \"x\".repeat(4096)); await tx.storage.write(\"after\", true); }",
        ),
    );
    let _handle = world.start(&plugin);
    let stopping = Arc::clone(&world.stopping);
    world.log.hook(move |_, _| {
        let over = computed() + Limits::default().time + Duration::from_millis(200);
        while computed() < over {}
        stopping.quit(None);
        Ok(())
    });
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(world.log.order().len(), 1);
    assert_eq!(world.stored("slow", "after"), None);
    assert_eq!(
        world.stored("slow", "draft").map(|value| value.len()),
        Some(4098)
    );
    assert_eq!(world.lines(), ["tx: slow did not finish stopping"]);
}

#[test]
fn a_run_in_progress_counts_against_the_bound_and_is_stopped_with_it() {
    let world = world();
    let plugin = world.plugin(
        "keyed",
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: () => { void tx.storage.write(\"pressed\", true); for (;;) {} } });\ntx.stopping(() => undefined);\n",
    );
    let mut handle = world.start(&plugin);
    let stopping = Arc::clone(&world.stopping);
    let clock = world.clock.clone();
    world.log.hook(move |_, _| {
        stopping.quit(None);
        clock.at(2_000);
        Ok(())
    });
    let stopped = press(&mut handle, "x").expect_err("the run is stopped");
    assert_eq!(stopped.cause, Cause::Stopped);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(world.stored("keyed", "pressed"), Some(String::from("true")));
    assert_eq!(
        world.lines(),
        ["tx: keyed was stopped before it was notified"]
    );
}

#[test]
fn a_run_in_progress_goes_on_and_the_handler_is_called_once_it_returns() {
    let world = world();
    let plugin = world.plugin(
        "keyed",
        &format!(
            "let count = 0;\ntx.mount({{ view: () => ({{ type: \"text\", text: String(count) }}), key: () => {{ void tx.storage.write(\"pressed\", true); for (let step = 0; step < 1000; step += 1) {{ count += 1; }} }} }});\ntx.stopping({});\n",
            writes("count")
        ),
    );
    let mut handle = world.start(&plugin);
    let stopping = Arc::clone(&world.stopping);
    world.log.hook(move |_, key| {
        if key == "pressed" {
            stopping.quit(None);
        }
        Ok(())
    });
    press(&mut handle, "x").expect("the run goes on to its end");
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(world.stored("keyed", "count"), Some(String::from("1000")));
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_handler_that_throws_or_rejects_is_named_and_the_others_go_on() {
    let world = world();
    let thrower = world.plugin(
        "thrower",
        &screen("() => { throw new Error(\"disk full\"); }"),
    );
    let rejecter = world.plugin(
        "rejecter",
        &screen("async () => { await tx.sleep(100); throw new Error(\"later\"); }"),
    );
    let fine = world.plugin("fine", &screen(&writes("stopped")));
    let _handles: Vec<_> = [&thrower, &rejecter, &fine]
        .into_iter()
        .map(|plugin| world.start(plugin))
        .collect();
    world.stopping.quit(None);
    assert_eq!(
        world.halt(Some(&thrower)),
        Halted::Waiting(Some(Duration::from_millis(100)))
    );
    world.clock.at(100);
    assert_eq!(world.settle(Some(&thrower)), Halted::Quit);
    assert_eq!(world.log.order(), ["tools/fine stopped=0"]);
    let lines = world.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("tx: thrower failed while stopping: "));
    assert!(lines[0].contains("disk full"), "{lines:?}");
    assert!(lines[1].starts_with("tx: rejecter failed while stopping: "));
    assert!(lines[1].contains("later"), "{lines:?}");
}

#[test]
fn a_failed_plugin_is_not_notified() {
    let world = world();
    let plugin = world.plugin(
        "failing",
        &format!(
            "tx.mount({{ view: () => ({{ type: \"text\", text: \"\" }}), key: () => {{ throw new Error(\"broken\"); }} }});\nconst count = 0;\ntx.stopping({});\n",
            writes("stopped")
        ),
    );
    let mut handle = world.start(&plugin);
    assert!(press(&mut handle, "x").is_err());
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(world.log.order(), Vec::<String>::new());
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn registering_a_handler_follows_the_rules_of_the_other_registrations() {
    let world = world();
    let late = world.plugin(
        "late",
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: () => { tx.stopping(() => undefined); } });\n",
    );
    let mut handle = world.start(&late);
    let failure = press(&mut handle, "x").expect_err("a late registration fails");
    assert!(
        failure
            .message
            .contains("tx.stopping was called after the entry module finished evaluating"),
        "{failure:?}"
    );
    let twice = world.plugin(
        "twice",
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\ntx.stopping(() => undefined);\ntx.stopping(() => undefined);\n",
    );
    let failure = block_on(world.routed.start(&twice))
        .err()
        .expect("twice fails");
    assert!(
        failure
            .message
            .contains("tx.stopping was called more than once"),
        "{failure:?}"
    );
    let wrong = world.plugin(
        "wrong",
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\ntx.stopping(1 as never);\n",
    );
    let failure = block_on(world.routed.start(&wrong))
        .err()
        .expect("wrong fails");
    assert!(
        failure.message.contains("tx.stopping expects a function"),
        "{failure:?}"
    );
    let alone = world.plugin("alone", "tx.stopping(() => undefined);\n");
    let failure = block_on(world.routed.start(&alone))
        .err()
        .expect("alone fails");
    assert_eq!(failure.cause, Cause::Registration);
    assert_eq!(
        failure.message,
        "the plugin offers nothing: its entry module must call tx.mount, tx.command or tx.provide"
    );
}

#[test]
fn dialogs_and_the_members_a_key_gates_are_refused_while_stopping() {
    let world = world();
    let plugin = Plugin {
        grant: Grant {
            storage: Some(String::from("tools/asker")),
            clipboard: true,
            browse: true,
            plugins: true,
            ..Grant::default()
        },
        ..world.plugin(
            "asker",
            "const refusals: string[] = [];\nconst note = (error: unknown): void => { refusals.push(error instanceof Error ? error.message : String(error)); };\nconst attempt = async (work: () => unknown): Promise<void> => { try { await work(); refusals.push(\"allowed\"); } catch (error) { note(error); } };\ntx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\ntx.stopping(async () => {\n  await attempt(() => tx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] }));\n  await attempt(() => tx.input({ message: \"Name\" }));\n  await attempt(() => tx.grid.select({ columns: [\"a\"], rows: [[\"1\"]] } as never));\n  await attempt(() => tx.clipboard.write(\"copied\"));\n  await attempt(() => tx.browse(\"https://example.com/\"));\n  await attempt(() => tx.plugins.open(\"other\"));\n  await tx.storage.write(\"refusals\", refusals);\n});\n",
        )
    };
    let mut handle = world.start(&plugin);
    block_on(handle.show(true)).expect("the screen is shown");
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    let refusals: Value = serde_json::from_str(
        &world
            .stored("asker", "refusals")
            .expect("the refusals are written"),
    )
    .expect("the refusals are JSON");
    assert_eq!(
        refusals,
        json!([
            "tx.select is refused: tx is stopping the plugin",
            "tx.input is refused: tx is stopping the plugin",
            "tx.grid.select is refused: tx is stopping the plugin",
            "tx.clipboard.write is refused: tx is stopping the plugin",
            "tx.browse is refused: tx is stopping the plugin",
            "tx.plugins.open is refused: tx is stopping the plugin",
        ])
    );
    assert_eq!(handle.effects(), []);
}

const VAULT: &str = "tx.provide({\n  keep: async (_call: Call, value: string) => { await tx.storage.write(\"kept\", value); return value; },\n  spin: () => { for (;;) {} },\n  hang: () => new Promise<never>(() => undefined),\n  ping: () => \"pong\",\n});\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n";

const NOTES: &str = "type Vault = Record<string, (...args: unknown[]) => Promise<unknown>>;\nconst vault = tx.use<Vault>(\"vault\");\nlet shown = \"none\";\ntx.mount({ view: () => ({ type: \"text\", text: shown }), key: (key: Key) => { vault[key.key]().then((value) => { shown = String(value); }, (error: unknown) => { shown = `rejected ${error instanceof Error ? error.message : String(error)}`; }); } });\n";

fn notes(handler: &str) -> String {
    format!("{NOTES}tx.stopping({handler});\n")
}

#[test]
fn no_provider_is_started_while_stopping() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = world.user(
        "notes",
        &notes(
            "async () => { try { await vault.keep(\"draft\"); } catch (error) { await tx.storage.write(\"refused\", error instanceof Error ? error.message : String(error)); } }",
        ),
        &vault,
    );
    let _notes = world.start(&plugin);
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.stored("notes", "refused"),
        Some(serde_json::to_string(&unstarted("vault")).expect("a string"))
    );
    assert_eq!(world.started(), ["notes"]);
}

#[test]
fn a_running_provider_answers_the_handler_and_is_notified_in_its_turn() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = world.user(
        "notes",
        &notes("async () => { await tx.storage.write(\"draft\", await vault.keep(\"draft\")); }"),
        &vault,
    );
    let mut notes_handle = world.start(&plugin);
    press(&mut notes_handle, "ping").expect("the provider is called");
    assert_eq!(shown(&mut notes_handle), "pong");
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.log.order(),
        [
            "tools/vault kept=\"draft\"",
            "tools/vault stopped=true",
            "tools/notes draft=\"draft\""
        ]
    );
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_reload_saves_through_a_provider_and_the_next_call_starts_it_afresh() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = world.user(
        "notes",
        &notes("async () => { await vault.keep(\"draft\"); }"),
        &vault,
    );
    let clock = world.plugin("clock", &screen(&writes("stopped")));
    let mut clock_handle = world.start(&clock);
    let mut notes_handle = world.start(&plugin);
    press(&mut notes_handle, "ping").expect("the provider is called");
    assert!(world.stopping.reload(&plugin));
    assert!(world.stopping.ends(&vault.identity));
    assert!(!world.stopping.ends(&clock.identity));
    assert_eq!(world.settle(None), Halted::Reload(plugin.identity.clone()));
    assert_eq!(
        world.log.order(),
        ["tools/vault kept=\"draft\"", "tools/vault stopped=true"]
    );
    press(&mut clock_handle, "x").expect("clock keeps running");
    assert_eq!(shown(&mut clock_handle), "1");
    let mut fresh = block_on(world.routed.reload(&plugin)).expect("notes starts afresh");
    assert_eq!(world.started(), ["clock", "notes", "vault", "notes"]);
    press(&mut fresh, "ping").expect("the provider is called again");
    assert_eq!(shown(&mut fresh), "pong");
    assert_eq!(
        world.started(),
        ["clock", "notes", "vault", "notes", "vault"]
    );
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_call_still_waiting_on_a_retired_provider_when_the_stop_ends_rejects() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = world.user("notes", &notes("() => undefined"), &vault);
    let other = world.user("other", NOTES, &vault);
    let mut other_handle = world.start(&other);
    let _notes = world.start(&plugin);
    press(&mut other_handle, "hang").expect("the provider is called");
    assert_eq!(shown(&mut other_handle), "none");
    assert!(world.stopping.reload(&plugin));
    assert_eq!(world.settle(None), Halted::Reload(plugin.identity.clone()));
    block_on(other_handle.requests()).expect("other keeps running");
    assert!(shown(&mut other_handle).starts_with("rejected "));
}

#[test]
fn a_plugin_a_reload_leaves_running_is_refused_a_provider_that_failed_during_the_stop() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = world.user(
        "notes",
        &notes(&format!(
            "async () => {{ try {{ await vault.spin(); }} catch {{ await tx.storage.write(\"rejected\", true); }} {FOREVER} }}"
        )),
        &vault,
    );
    let clock = world.user("clock", NOTES, &vault);
    let mut clock_handle = world.start(&clock);
    let mut notes_handle = world.start(&plugin);
    press(&mut notes_handle, "ping").expect("the provider is called");
    assert!(world.stopping.reload(&plugin));
    assert_eq!(
        world.halt(None),
        Halted::Waiting(Some(Duration::from_secs(2)))
    );
    assert_eq!(
        world.stored("notes", "rejected"),
        Some(String::from("true"))
    );
    let lines = world.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("tx: vault failed while stopping: "));
    press(&mut clock_handle, "ping").expect("clock keeps running");
    assert_eq!(
        shown(&mut clock_handle),
        format!("rejected {}", unstarted("vault"))
    );
    world.clock.at(2_000);
    assert_eq!(world.settle(None), Halted::Reload(plugin.identity.clone()));
    assert_eq!(
        world.lines()[1..],
        [String::from("tx: notes did not finish stopping")]
    );
    let _fresh = block_on(world.routed.reload(&plugin)).expect("notes starts afresh");
    press(&mut clock_handle, "ping").expect("clock keeps running");
    assert_eq!(shown(&mut clock_handle), "pong");
    assert_eq!(
        world.started(),
        ["clock", "notes", "vault", "notes", "vault"]
    );
}

#[test]
fn a_quit_during_a_reload_ends_it_and_stops_the_plugins_still_running() {
    let world = world();
    let plugin = world.plugin(
        "notes",
        &screen(&format!(
            "async () => {{ void tx.storage.write(\"draft\", \"saved\"); {FOREVER} }}"
        )),
    );
    let clock = world.plugin("clock", &screen(&writes("stopped")));
    let _clock = world.start(&clock);
    let _notes = world.start(&plugin);
    assert!(world.stopping.reload(&plugin));
    assert_eq!(
        world.halt(None),
        Halted::Waiting(Some(Duration::from_secs(2)))
    );
    world.clock.at(500);
    world.stopping.quit(None);
    assert!(!world.stopping.reload(&plugin));
    assert!(world.stopping.ends(&plugin.identity));
    assert_eq!(world.settle(None), Halted::Quit);
    assert_eq!(
        world.log.order(),
        ["tools/notes draft=\"saved\"", "tools/clock stopped=0"]
    );
    assert_eq!(world.lines(), ["tx: notes did not finish stopping"]);
    assert_eq!(world.started(), ["clock", "notes"]);
}

#[test]
fn a_discarded_page_is_a_stop_that_starts_no_provider_and_refuses_the_members_a_key_gates() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let mut plugin = world.user(
        "notes",
        &notes(
            "async () => {\n  const refusals: string[] = [];\n  const attempt = async (work: () => unknown): Promise<void> => { try { await work(); refusals.push(\"allowed\"); } catch (error) { refusals.push(error instanceof Error ? error.message : String(error)); } };\n  await attempt(() => vault.keep(\"draft\"));\n  await attempt(() => tx.clipboard.write(\"copied\"));\n  await attempt(() => tx.browse(\"https://example.com/\"));\n  await attempt(() => tx.plugins.open(\"other\"));\n  await tx.storage.write(\"refusals\", refusals);\n}",
        ),
        &vault,
    );
    plugin.grant.clipboard = true;
    plugin.grant.browse = true;
    plugin.grant.plugins = true;
    let mut handle = world.start(&plugin);
    block_on(handle.show(true)).expect("the screen is shown");
    world.stopping.discard();
    assert!(world.stopping.asked());
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    let refusals: Value = serde_json::from_str(
        &world
            .stored("notes", "refusals")
            .expect("the refusals are written"),
    )
    .expect("the refusals are JSON");
    assert_eq!(
        refusals,
        json!([
            unstarted("vault"),
            "tx.clipboard.write is refused: tx is stopping the plugin",
            "tx.browse is refused: tx is stopping the plugin",
            "tx.plugins.open is refused: tx is stopping the plugin",
        ])
    );
    assert_eq!(handle.effects(), []);
    assert_eq!(world.started(), ["notes"]);
}

#[test]
fn a_discarded_page_during_a_reload_ends_it_and_starts_nothing_afresh() {
    let world = world();
    let plugin = world.plugin(
        "notes",
        &screen(&format!(
            "async () => {{ void tx.storage.write(\"draft\", \"saved\"); {FOREVER} }}"
        )),
    );
    let clock = world.plugin("clock", &screen(&writes("stopped")));
    let _clock = world.start(&clock);
    let _notes = world.start(&plugin);
    assert!(world.stopping.reload(&plugin));
    assert_eq!(
        world.halt(Some(&plugin)),
        Halted::Waiting(Some(Duration::from_secs(2)))
    );
    world.clock.at(500);
    world.stopping.discard();
    assert!(world.stopping.ends(&plugin.identity));
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.log.order(),
        ["tools/notes draft=\"saved\"", "tools/clock stopped=0"]
    );
    assert_eq!(world.lines(), ["tx: notes did not finish stopping"]);
    assert_eq!(world.started(), ["clock", "notes"]);
}

#[test]
fn a_reload_leaves_another_plugins_run_alone() {
    let world = world();
    let plugin = world.plugin("notes", &screen(&writes("stopped")));
    let clock = world.plugin(
        "clock",
        "let count = 0;\ntx.mount({ view: () => ({ type: \"text\", text: String(count) }), key: () => { void tx.storage.write(\"tick\", true); for (let step = 0; step < 1000; step += 1) { count += 1; } } });\ntx.stopping(() => undefined);\n",
    );
    let mut clock_handle = world.start(&clock);
    let _notes = world.start(&plugin);
    let stopping = Arc::clone(&world.stopping);
    let reloaded = plugin.clone();
    let clock_at = world.clock.clone();
    world.log.hook(move |_, key| {
        if key == "tick" {
            assert!(stopping.reload(&reloaded));
            assert!(stopping.reload(&reloaded));
            clock_at.at(5_000);
        }
        Ok(())
    });
    press(&mut clock_handle, "x").expect("clock's run goes on to its end");
    assert_eq!(shown(&mut clock_handle), "1000");
    assert_eq!(world.settle(None), Halted::Reload(plugin.identity.clone()));
    assert_eq!(
        world.lines(),
        ["tx: notes was stopped before it was notified"]
    );
    assert_eq!(world.stored("notes", "stopped"), None);
    assert_eq!(shown(&mut clock_handle), "1000");
}

#[test]
fn a_write_refused_while_stopping_changes_nothing() {
    let world = world();
    let mut plugin = world.plugin(
        "notes",
        &screen(
            "async () => { for (const [key, value] of [[\"draft\", \"x\".repeat(1024 * 1024 - 1)], [\"broken\", \"y\"], [\"note\", \"new\"]]) { try { await tx.storage.write(key, value); } catch (error) { await tx.storage.write(`${key}-refused`, true); } } }",
        ),
    );
    plugin.grant.storage_bounds.value = 1024 * 1024;
    world
        .log
        .values
        .lock()
        .expect("storage is available")
        .insert(
            (String::from("tools/notes"), String::from("draft")),
            String::from("\"old\""),
        );
    let unapproved = Plugin {
        grant: Grant::default(),
        ..world.plugin(
            "unapproved",
            &screen(
                "async () => { try { await tx.storage.write(\"draft\", 1); } catch { count = -1; } }",
            ),
        )
    };
    world.log.hook(|_, key| {
        if key == "broken" {
            Err(String::from("the store failed"))
        } else {
            Ok(())
        }
    });
    let _notes = world.start(&plugin);
    let _unapproved = world.start(&unapproved);
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.stored("notes", "draft"),
        Some(String::from("\"old\""))
    );
    assert_eq!(world.stored("notes", "broken"), None);
    assert_eq!(world.stored("notes", "note"), Some(String::from("\"new\"")));
    assert_eq!(
        world.log.order(),
        [
            "tools/notes draft-refused=true",
            "tools/notes broken-refused=true",
            "tools/notes note=\"new\""
        ]
    );
    assert_eq!(world.stored("unapproved", "draft"), None);
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_quit_before_a_reload_is_driven_names_the_reloaded_plugin_as_not_notified() {
    let world = world();
    let plugin = world.plugin("notes", &screen(&writes("stopped")));
    let clock = world.plugin("clock", &screen(&writes("stopped")));
    let _clock = world.start(&clock);
    let _notes = world.start(&plugin);
    assert!(world.stopping.reload(&plugin));
    world.stopping.quit(None);
    assert_eq!(world.settle(None), Halted::Quit);
    assert_eq!(world.log.order(), ["tools/clock stopped=0"]);
    assert_eq!(
        world.lines(),
        ["tx: notes was stopped before it was notified"]
    );
}

#[test]
fn a_plugin_a_reload_leaves_running_keeps_its_dialogs() {
    let world = world();
    let plugin = world.plugin("notes", &screen("async () => { await tx.sleep(1000); }"));
    let clock = world.plugin(
        "clock",
        "tx.mount({ view: () => ({ type: \"text\", text: \"clock\" }), key: () => { void tx.select({ message: \"pick\", options: [{ label: \"one\", value: 1 }] }); } });\n",
    );
    let mut clock_handle = world.start(&clock);
    let _notes = world.start(&plugin);
    block_on(clock_handle.show(true)).expect("clock is shown");
    assert!(world.stopping.reload(&plugin));
    assert!(matches!(world.halt(None), Halted::Waiting(_)));
    let key = json!({ "key": "x", "ctrl": false, "alt": false, "shift": false, "meta": false });
    clock_handle
        .call(Offer::Screen, "key", &[key])
        .now()
        .expect("clock takes the key");
    let requests = block_on(clock_handle.requests()).expect("clock asks");
    assert_eq!(
        requests
            .iter()
            .map(|request| request.member.as_str())
            .collect::<Vec<_>>(),
        ["select"]
    );
}

#[test]
fn a_provider_that_fails_to_start_after_a_reload_rejects_the_call() {
    let world = world();
    let vault = world.provider("vault", "throw new Error(\"broken on purpose\");\n");
    let plugin = world.user("notes", &notes("async () => undefined"), &vault);
    let _notes = world.start(&plugin);
    assert!(world.stopping.reload(&plugin));
    assert_eq!(world.settle(None), Halted::Reload(plugin.identity.clone()));
    let mut fresh = block_on(world.routed.reload(&plugin)).expect("notes starts afresh");
    press(&mut fresh, "ping").expect("the call is made");
    let shown = loop {
        let shown = shown(&mut fresh);
        if shown != "none" {
            break shown;
        }
        world
            .woken
            .recv_timeout(Duration::from_secs(10))
            .expect("the rejection arrives");
        block_on(fresh.resume()).expect("notes resumes");
    };
    assert!(
        shown.starts_with("rejected the provider vault failed: "),
        "{shown}"
    );
    assert_eq!(world.started(), ["notes", "notes", "vault"]);
}

fn demonstration(name: &str, entry: &str, storage: bool) -> Plugin {
    Plugin {
        identity: Identity {
            marketplace: String::from("demo"),
            plugin: name.to_owned(),
        },
        marketplace: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo"),
        entry: Some(entry.to_owned()),
        grant: Grant {
            storage: storage.then(|| format!("demo/{name}")),
            ..Grant::default()
        },
        ..Plugin::default()
    }
}

fn texts(node: &Value, into: &mut Vec<String>) {
    if let Some(text) = node["text"].as_str() {
        into.push(text.to_owned());
    }
    for child in node["children"].as_array().into_iter().flatten() {
        texts(child, into);
    }
}

fn described(handle: &mut Handle<Counted>) -> Vec<String> {
    let mut found = Vec::new();
    match block_on(handle.call(
        Offer::Screen,
        "view",
        &[json!({ "columns": 80, "rows": 24 })],
    )) {
        Ok(Reply::Value(Value::Array(nodes))) => {
            for node in &nodes {
                texts(node, &mut found);
            }
        }
        Ok(Reply::Value(node)) => texts(&node, &mut found),
        other => panic!("the view must describe the screen, not {other:?}"),
    }
    found
}

fn showing(world: &World, handle: &mut Handle<Counted>, wanted: &str) -> Vec<String> {
    loop {
        block_on(handle.requests()).expect("the requests are taken");
        block_on(handle.resume()).expect("the plugin resumes");
        let found = described(handle);
        if found.iter().any(|text| text == wanted) {
            return found;
        }
        world
            .woken
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("the screen never shows {wanted:?}: {found:?}"));
    }
}

fn typed(handle: &mut Handle<Counted>, char: &str) {
    let key = json!({ "key": char, "char": char, "ctrl": false, "alt": false, "shift": false, "meta": false });
    handle
        .call(Offer::Screen, "key", &[key])
        .now()
        .expect("the key is taken");
    block_on(handle.requests()).expect("the requests are taken");
}

fn storage_screen(world: &World, plugin: &Plugin) -> Handle<Counted> {
    let mut handle = world.start(plugin);
    handle
        .call(Offer::Screen, "open", &[json!(["storage"])])
        .now()
        .expect("the storage screen opens");
    handle
}

#[test]
fn the_demonstration_storage_screen_saves_its_draft_when_stopped_and_shows_it_restored() {
    let world = world();
    let demo = demonstration("demo", "index.ts", true);
    let mut handle = storage_screen(&world, &demo);
    showing(&world, &mut handle, "no draft was restored");
    typed(&mut handle, "n");
    typed(&mut handle, "n");
    assert!(described(&mut handle).contains(&String::from("draft: kept between")));
    assert_eq!(world.log.value("demo/demo", "draft"), None);
    assert!(world.stopping.reload(&demo));
    assert_eq!(world.settle(None), Halted::Reload(demo.identity.clone()));
    assert_eq!(world.log.order(), ["demo/demo draft=\"kept between\""]);
    drop(handle);
    let mut fresh = block_on(world.routed.reload(&demo)).expect("the demo starts afresh");
    fresh
        .call(Offer::Screen, "open", &[json!(["storage"])])
        .now()
        .expect("the storage screen opens");
    let found = showing(
        &world,
        &mut fresh,
        "restored the draft saved when tx last stopped",
    );
    assert!(found.contains(&String::from("draft: kept between")));
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_reload_of_the_demonstration_wordcount_notifies_it_and_the_words_provider() {
    let world = world();
    let words = Plugin {
        provides: true,
        ..demonstration("words", "words.ts", true)
    };
    let mut wordcount = demonstration("wordcount", "wordcount.ts", false);
    wordcount.grant.uses = vec![String::from("words")];
    wordcount
        .uses
        .insert(String::from("words"), Arc::new(words.clone()));
    let mut handle = world.start(&wordcount);
    showing(&world, &mut handle, "words has not been stopped yet");
    typed(&mut handle, "a");
    typed(&mut handle, "b");
    assert!(world.stopping.reload(&wordcount));
    assert_eq!(
        world.settle(None),
        Halted::Reload(wordcount.identity.clone())
    );
    assert_eq!(
        world.log.order(),
        ["demo/words kept=\"ab\"", "demo/words stops=1"]
    );
    drop(handle);
    let mut fresh = block_on(world.routed.reload(&wordcount)).expect("wordcount starts afresh");
    showing(
        &world,
        &mut fresh,
        "words was stopped 1 times and kept \"ab\"",
    );
    assert_eq!(
        world.started(),
        ["wordcount", "words", "wordcount", "words"]
    );
    assert_eq!(world.lines(), Vec::<String>::new());
}

struct Signalled(Arc<Stopping>);

impl Streams for Signalled {
    fn out(&mut self, _: &str) {}

    fn err(&mut self, _: &str) {}

    fn print(&mut self, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.0.quit(Some(130));
        None
    }
}

#[test]
fn a_command_stopped_while_it_reads_stays_unsettled_while_its_plugin_is_notified() {
    let world = world();
    let tool = world.plugin(
        "tool",
        &format!(
            "tx.command(async (invocation: Invocation) => {{ await invocation.read(); return 0; }});\ntx.stopping({});\n",
            "async () => { await tx.storage.write(\"stopped\", true); }"
        ),
    );
    let mut handle = world.start(&tool);
    let ending = handle.command(
        &Invocation::default(),
        Box::new(Signalled(Arc::clone(&world.stopping))),
    );
    assert_eq!(ending, Ok(Ending::Interrupted));
    world.stopping.command(&tool.identity);
    assert_eq!(world.settle(Some(&tool)), Halted::Quit);
    assert_eq!(world.stored("tool", "stopped").as_deref(), Some("true"));
    assert_eq!(world.stopping.status(), Some(130));
}

#[test]
fn a_command_started_after_the_stop_began_is_interrupted_and_what_it_returned_is_judged() {
    let world = world();
    let tool = world.plugin(
        "tool",
        "tx.command(() => 3);\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n",
    );
    let mut handle = world.start(&tool);
    world.stopping.quit(Some(143));
    let ending = handle.command(
        &Invocation::default(),
        Box::new(Signalled(Arc::clone(&world.stopping))),
    );
    assert_eq!(ending, Ok(Ending::Interrupted));
    world.stopping.command(&tool.identity);
    assert_eq!(world.settle(Some(&tool)), Halted::Quit);
    assert_eq!(world.stored("tool", "stopped").as_deref(), Some("true"));
    assert_eq!(world.stopping.status(), Some(143));
}

#[test]
fn an_entry_module_that_fails_while_a_stop_ends_it_is_named_on_the_line() {
    let world = world();
    let broken = world.plugin(
        "broken",
        "tx.command(() => 0);\nthrow new Error(\"late\");\n",
    );
    world.stopping.quit(None);
    let started = block_on(world.routed.start(&broken));
    assert_eq!(
        started.err().map(|failure| failure.cause),
        Some(Cause::Exception)
    );
    let lines = world.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("tx: broken failed while stopping: "),
        "{lines:?}"
    );
    assert!(lines[0].contains("late"), "{lines:?}");
}

#[test]
fn an_entry_module_still_waiting_when_the_stop_ends_is_stopped_without_a_line() {
    let world = world();
    let waiting = world.plugin("waiting", "await tx.sleep(60000);\ntx.command(() => 0);\n");
    world.stopping.quit(None);
    let stopping = Arc::clone(&world.stopping);
    let repeated = thread::spawn(move || stopping.quit(None));
    let started = block_on(world.routed.start(&waiting));
    repeated.join().expect("the repeated request is made");
    assert_eq!(
        started.err().map(|failure| failure.cause),
        Some(Cause::Stopped)
    );
    assert_eq!(world.lines(), Vec::<String>::new());
}

fn quit_on_write(world: &World, key: &'static str, status: Option<u8>) {
    let stopping = Arc::clone(&world.stopping);
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |_, written| {
        if written == key {
            stopping.quit(status);
        }
        Ok(())
    }));
}

fn writes_of(world: &World, scope: &str) -> usize {
    world
        .log
        .order()
        .iter()
        .filter(|line| line.starts_with(scope))
        .count()
}

#[test]
fn a_quit_while_a_reloaded_plugins_handler_runs_notifies_every_other_plugin_once_and_quits() {
    for status in [None, Some(143)] {
        let world = world();
        let notes = world.plugin("notes", &screen(&writes("draft")));
        let clock = world.plugin("clock", &screen(&writes("stopped")));
        let timer = world.plugin("timer", &screen(&writes("stopped")));
        let _clock = world.start(&clock);
        let _notes = world.start(&notes);
        let _timer = world.start(&timer);
        quit_on_write(&world, "draft", status);
        assert!(world.stopping.reload(&notes));
        assert_eq!(world.settle(Some(&notes)), Halted::Quit);
        assert_eq!(world.stored("notes", "draft").as_deref(), Some("0"));
        assert_eq!(writes_of(&world, "tools/clock stopped="), 1);
        assert_eq!(writes_of(&world, "tools/timer stopped="), 1);
        assert_eq!(writes_of(&world, "tools/notes "), 1);
        assert_eq!(world.started(), ["clock", "notes", "timer"]);
        assert_eq!(world.stopping.status(), status);
        assert!(!world.stopping.asked());
    }
}

#[test]
fn a_reload_asked_for_during_the_quit_that_took_over_a_reload_is_ignored() {
    let world = world();
    let notes = world.plugin("notes", &screen(&writes("draft")));
    let clock = world.plugin(
        "clock",
        &screen("async () => { await tx.sleep(800); await tx.storage.write(\"stopped\", count); }"),
    );
    let _clock = world.start(&clock);
    let _notes = world.start(&notes);
    quit_on_write(&world, "draft", None);
    assert!(world.stopping.reload(&notes));
    assert!(matches!(world.halt(Some(&notes)), Halted::Waiting(_)));
    assert!(!world.stopping.reload(&notes));
    world.clock.at(800);
    assert_eq!(world.settle(Some(&notes)), Halted::Quit);
    assert_eq!(writes_of(&world, "tools/clock stopped="), 1);
    assert_eq!(world.started(), ["clock", "notes"]);
}

#[test]
fn a_second_quit_during_the_quit_that_took_over_a_reload_ends_the_wait_at_once() {
    let world = world();
    let notes = world.plugin("notes", &screen(&writes("draft")));
    let clock = world.plugin(
        "clock",
        &screen("async () => { await tx.sleep(800); await tx.storage.write(\"stopped\", count); }"),
    );
    let _clock = world.start(&clock);
    let _notes = world.start(&notes);
    quit_on_write(&world, "draft", None);
    assert!(world.stopping.reload(&notes));
    assert!(matches!(world.halt(Some(&notes)), Halted::Waiting(_)));
    world.stopping.quit(None);
    assert_eq!(world.halt(Some(&notes)), Halted::Quit);
    assert_eq!(world.stored("clock", "stopped"), None);
    assert_eq!(
        world.lines(),
        [
            "tx: notes did not finish stopping",
            "tx: clock did not finish stopping"
        ]
    );
    assert_eq!(world.started(), ["clock", "notes"]);
}

#[test]
fn a_quit_while_a_reloaded_plugins_handler_resumes_takes_over_the_stop() {
    let world = world();
    let notes = world.plugin(
        "notes",
        &screen("async () => { await tx.sleep(100); await tx.storage.write(\"draft\", count); }"),
    );
    let clock = world.plugin("clock", &screen(&writes("stopped")));
    let _clock = world.start(&clock);
    let _notes = world.start(&notes);
    quit_on_write(&world, "draft", Some(130));
    assert!(world.stopping.reload(&notes));
    assert!(matches!(world.halt(Some(&notes)), Halted::Waiting(_)));
    world.clock.at(100);
    assert_eq!(world.settle(Some(&notes)), Halted::Quit);
    assert_eq!(world.stored("notes", "draft").as_deref(), Some("0"));
    assert_eq!(writes_of(&world, "tools/clock stopped="), 1);
    assert_eq!(world.started(), ["clock", "notes"]);
    assert_eq!(world.stopping.status(), Some(130));
}

fn quitting(world: &World) -> Once {
    let stopping = Arc::clone(&world.stopping);
    Box::new(move || {
        stopping.quit(None);
    })
}

#[test]
fn a_quit_asked_for_as_a_reload_finishes_is_a_stop_of_its_own() {
    let world = world();
    let notes = world.plugin("notes", &screen(&writes("draft")));
    let clock = world.plugin("clock", &screen(&writes("stopped")));
    let _clock = world.start(&clock);
    let _notes = world.start(&notes);
    world.engine.finishing.replace(Some(quitting(&world)));
    assert!(world.stopping.reload(&notes));
    assert_eq!(world.settle(Some(&notes)), Halted::Quit);
    assert_eq!(
        world.log.order(),
        ["tools/notes draft=0", "tools/clock stopped=0"]
    );
    assert_eq!(world.lines(), Vec::<String>::new());
    assert_eq!(world.started(), ["clock", "notes"]);
    assert!(!world.stopping.asked());
}

#[test]
fn a_quit_asked_for_as_a_reload_reports_a_handler_still_notifies_the_plugins_it_left_running() {
    let world = world();
    let notes = world.plugin("notes", &screen(&format!("async () => {{ {FOREVER} }}")));
    let clock = world.plugin(
        "clock",
        &screen("async () => { await tx.sleep(800); await tx.storage.write(\"stopped\", count); }"),
    );
    let _clock = world.start(&clock);
    let _notes = world.start(&notes);
    *world
        .reported
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(quitting(&world));
    assert!(world.stopping.reload(&notes));
    assert_eq!(world.halt(Some(&notes)), Halted::Waiting(Some(STOP_BOUND)));
    world.clock.at(2_000);
    assert_eq!(
        world.halt(Some(&notes)),
        Halted::Waiting(Some(Duration::from_millis(800)))
    );
    world.clock.at(2_800);
    assert_eq!(world.settle(Some(&notes)), Halted::Quit);
    assert_eq!(world.log.order(), ["tools/clock stopped=0"]);
    assert_eq!(world.lines(), ["tx: notes did not finish stopping"]);
    assert_eq!(world.started(), ["clock", "notes"]);
    assert!(!world.stopping.asked());
}

#[test]
fn a_reload_driven_while_a_stop_is_asked_for_is_refused_and_leaves_the_plugin_to_the_stop() {
    let world = world();
    let notes = world.plugin("notes", &screen(&writes("draft")));
    let _notes = world.start(&notes);
    world.stopping.quit(None);
    assert_eq!(
        block_on(world.routed.reload(&notes))
            .err()
            .map(|failure| failure.cause),
        Some(Cause::Stopped)
    );
    assert_eq!(world.settle(Some(&notes)), Halted::Quit);
    assert_eq!(world.log.order(), ["tools/notes draft=0"]);
    assert_eq!(world.lines(), Vec::<String>::new());
    assert_eq!(world.started(), ["notes"]);
}

#[test]
fn a_stop_asked_for_while_a_provider_starts_keeps_it_out_and_refuses_the_call() {
    let world = world();
    let vault = world.provider(
        "vault",
        &format!("await tx.storage.write(\"began\", true);\n{VAULT}"),
    );
    let plugin = world.user("notes", &notes("() => undefined"), &vault);
    let mut handle = world.start(&plugin);
    quit_on_write(&world, "began", None);
    press(&mut handle, "ping").expect("notes keeps running");
    assert_eq!(
        shown(&mut handle),
        format!("rejected {}", unstarted("vault"))
    );
    assert_eq!(world.started(), ["notes", "vault"]);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(world.stored("vault", "began").as_deref(), Some("true"));
    assert_eq!(world.stored("vault", "stopped"), None);
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_reload_cuts_a_provider_it_ends_that_is_starting_at_the_deadline_not_before() {
    let world = world_in_real_time();
    let vault = world.provider(
        "vault",
        &format!(
            "await tx.storage.write(\"began\", true);\nawait tx.sleep(60000);\nawait tx.storage.write(\"evaluated\", true);\n{VAULT}"
        ),
    );
    let plugin = world.user(
        "notes",
        &notes("async () => { await tx.storage.write(\"stopped\", 0); }"),
        &vault,
    );
    let pager = world.user("pager", &notes("() => undefined"), &vault);
    let _notes = world.start(&plugin);
    let mut handle = world.start(&pager);
    let stopping = Arc::clone(&world.stopping);
    let asked: Arc<Mutex<Option<Instant>>> = Arc::default();
    let stamped = Arc::clone(&asked);
    let reloaded = plugin.clone();
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |_, written| {
        if written == "began" {
            *stamped.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            assert!(stopping.reload(&reloaded));
        }
        Ok(())
    }));
    press(&mut handle, "ping").expect("pager keeps running");
    let asked = asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .expect("the reload was asked for while vault started");
    let cut = asked.elapsed();
    assert_eq!(
        shown(&mut handle),
        format!("rejected {}", unstarted("vault"))
    );
    assert_eq!(
        world.settle(Some(&plugin)),
        Halted::Reload(plugin.identity.clone())
    );
    let ended = asked.elapsed();
    assert!(cut >= STOP_BOUND, "vault was cut {cut:?} after the reload");
    assert!(
        ended < STOP_BOUND * 3,
        "the reload's stop ended {ended:?} after it was asked for"
    );
    assert_eq!(world.stored("vault", "began").as_deref(), Some("true"));
    assert_eq!(world.stored("vault", "evaluated"), None);
    assert_eq!(world.stored("notes", "stopped"), None);
    assert_eq!(world.started(), ["notes", "pager", "vault"]);
    assert_eq!(world.lines(), [unnotified("notes")]);
}

fn running_in(place: &std::path::Path) -> usize {
    fs::read_dir("/proc")
        .expect("the process list is read")
        .flatten()
        .filter(|entry| fs::read_link(entry.path().join("cwd")).is_ok_and(|cwd| cwd == place))
        .count()
}

#[test]
fn a_handler_feeds_a_program_and_a_program_still_running_ends_with_the_quit() {
    let world = world();
    let place = tempfile::tempdir().expect("a temporary directory");
    let place = place.path().canonicalize().expect("the directory resolves");
    let cwd = Value::from(place.display().to_string());
    let source = format!(
        "let count = 0;\ntx.mount({{ view: () => ({{ type: \"text\", text: String(count) }}), key: () => tx.spawn({{ program: \"sleep\", args: [\"1000\"], cwd: {cwd} }}).then(() => {{ count += 1; }}) }});\ntx.stopping(async () => {{\n  const copied = await tx.spawn({{ program: \"cat\" }});\n  await copied.write(\"saved\");\n  copied.close();\n  await tx.storage.write(\"stopped\", (await copied.wait()).stdout);\n}});\n"
    );
    let mut plugin = world.plugin("runner", &source);
    plugin.grant.exec = vec![String::from("cat"), String::from("sleep")];
    let mut handle = world.start(&plugin);
    press(&mut handle, "x").expect("the program is spawned");
    assert_eq!(running_in(&place), 1);
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.stored("runner", "stopped").as_deref(),
        Some("\"saved\"")
    );
    assert_eq!(world.lines(), Vec::<String>::new());
    let deadline = Instant::now() + Duration::from_secs(10);
    while running_in(&place) > 0 {
        assert!(Instant::now() < deadline, "the program outlived the quit");
        thread::sleep(Duration::from_millis(10));
    }
}

fn unentered(plugin: &Plugin) -> Plugin {
    let uses = plugin.uses.iter().map(|(name, provider)| {
        let provider = Plugin {
            entry: None,
            ..Plugin::clone(provider)
        };
        (name.clone(), Arc::new(provider))
    });
    Plugin {
        uses: uses.collect(),
        ..plugin.clone()
    }
}

const NO_ENTRY: &str = "tx.use is refused: vault declares no entry, so it offers no functions here";

#[test]
fn a_provider_without_an_entry_refuses_a_call_during_a_stop_as_at_any_other_time() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = unentered(&world.user(
        "notes",
        &notes(
            "async () => { try { await vault.keep(\"draft\"); } catch (error) { await tx.storage.write(\"refused\", error instanceof Error ? error.message : String(error)); } }",
        ),
        &vault,
    ));
    let _notes = world.start(&plugin);
    world.stopping.quit(None);
    assert_eq!(world.settle(Some(&plugin)), Halted::Quit);
    assert_eq!(
        world.stored("notes", "refused"),
        Some(Value::from(NO_ENTRY).to_string())
    );
    assert_eq!(world.started(), ["notes"]);
}

#[test]
fn a_provider_that_loses_its_entry_answers_every_user_until_the_stop_has_ended() {
    let world = world();
    let vault = world.provider("vault", VAULT);
    let plugin = world.user(
        "notes",
        &notes("async () => { await tx.sleep(500); await vault.keep(\"draft\"); }"),
        &vault,
    );
    let mut reloaded = world.start(&plugin);
    let mut other = world.start(&world.user("other", NOTES, &vault));
    for handle in [&mut reloaded, &mut other] {
        press(handle, "ping").expect("the provider is called");
        assert_eq!(shown(handle), "pong");
    }
    assert!(world.stopping.reload(&plugin));
    assert!(matches!(world.halt(None), Halted::Waiting(Some(_))));
    press(&mut other, "nosuch").expect("the running provider is called during the stop");
    assert_eq!(
        shown(&mut other),
        "rejected the provider offers no function named nosuch"
    );
    world.clock.at(500);
    assert_eq!(world.settle(None), Halted::Reload(plugin.identity.clone()));
    assert_eq!(
        world.stored("vault", "kept"),
        Some(String::from("\"draft\""))
    );
    let mut reloaded =
        block_on(world.routed.reload(&unentered(&plugin))).expect("notes starts afresh");
    for handle in [&mut reloaded, &mut other] {
        press(handle, "ping").expect("the call is made");
        assert_eq!(shown(handle), format!("rejected {NO_ENTRY}"));
    }
    assert_eq!(world.started(), ["notes", "other", "vault", "notes"]);
    assert_eq!(world.lines(), Vec::<String>::new());
}
