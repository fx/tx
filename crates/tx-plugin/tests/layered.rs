use std::{
    cell::RefCell,
    fs, future,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Desktop, DesktopIsolate, Ending, Engine, Failure, Grant, Handle, Identity, Invocation, Isolate,
    Limits, Offer, Plugin, Reply, Routed, Signal, Streams, block_on,
};

const SIZE: &str = r#"{ "columns": 80, "rows": 24 }"#;

const LOWEST: &str = r"let calls = 0;
tx.provide({
  get: (call: Call) => {
    calls += 1;
    return `c for ${call.caller.plugin}`;
  },
  calls: () => calls,
});
";

const MIDDLE: &str = r#"const lowest = tx.use<{ get: () => Promise<string> }>("c");
tx.provide({
  relay: async (call: Call) => `b for ${call.caller.plugin} after ${await lowest.get()}`,
  repeat: async (_call: Call, times: number) => {
    let last = "";
    for (let index = 0; index < times; index += 1) {
      last = await lowest.get();
    }
    return last;
  },
});
"#;

const TOP: &str = r#"type Remote = Record<string, (...args: unknown[]) => Promise<unknown>>;
let shown = "none";
const show = (value: unknown): void => { shown = JSON.stringify(value) ?? "undefined"; };
const fail = (error: unknown): void => { shown = `rejected ${error instanceof Error ? error.message : String(error)}`; };
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    if (key.key === "r") {
      tx.use<Remote>("b").relay().then(show, fail);
    }
    if (key.key === "c") {
      tx.use<Remote>("c").calls().then(show, fail);
    }
    if (key.key === "k") {
      tx.use<Remote>("c").crash().then(show, fail);
    }
    if (key.key === "x") {
      void tx.use<Remote>("c").get("y".repeat(1100000));
      void tx.use<Remote>("c").get();
    }
  },
});
tx.command(async (invocation: Invocation) => {
  invocation.out(String(await tx.use<Remote>("b").repeat(Number(invocation.args[0]))));
  return 0;
});
"#;

const REFUSED: &str = "tx.use is answered only after the plugin's entry module has evaluated; await a provider from a command, a key or a view";

const EAGER: &str = r#"type Lowest = { get: () => Promise<string>; calls: () => Promise<number> };
const lowest = tx.use<Lowest>("c");
const message = (error: unknown): string => (error instanceof Error ? error.message : String(error));
let shown = "none";
try {
  shown = await lowest.get();
} catch (error) {
  shown = `refused ${message(error)}`;
}
const early = lowest.get().then((value) => `answered ${value}`, (error: unknown) => `refused later ${message(error)}`);
const show = (value: unknown): void => { shown = String(value); };
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    if (key.key === "e") {
      early.then(show);
    }
    if (key.key === "l") {
      lowest.get().then(show);
    }
    if (key.key === "n") {
      lowest.calls().then(show);
    }
  },
});
"#;

const UNCAUGHT: &str = r#"const value = await tx.use<{ get: () => Promise<string> }>("c").get();
tx.mount({ view: () => ({ type: "text", text: value }) });
"#;

const RELOADED: &str = r#"tx.provide({
  get: (call: Call) => `c2 for ${call.caller.plugin}`,
  calls: () => "v2",
  crash: () => {
    void Promise.reject(new Error("crashed"));
    return 1;
  },
});
"#;

const HOLDING: &str = r#"const held: ((value: string) => void)[] = [];
tx.provide({
  wait: () => new Promise<string>((resolve) => { held.push(resolve); }),
  release: () => {
    for (const resolve of held.splice(0)) {
      resolve("released");
    }
    return "ok";
  },
});
"#;

const ORDERING: &str = r#"const calls: string[] = [];
tx.provide({
  order: (call: Call) => {
    calls.push(call.caller.plugin);
    return calls.join(",");
  },
});
"#;

const CALLING: &str = r#"type Remote = Record<string, (...args: unknown[]) => Promise<unknown>>;
let shown = "none";
const show = (value: unknown): void => { shown = String(value); };
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    if (key.key === "w") {
      tx.use<Remote>("q").wait().then(() => tx.use<Remote>("p").order()).then(show);
    }
    if (key.key === "r") {
      tx.use<Remote>("q").release().then(show);
    }
    if (key.key === "o") {
      tx.use<Remote>("p").order().then(show);
    }
  },
});
"#;

#[derive(Clone)]
struct Counted {
    desktop: Desktop,
    started: Rc<RefCell<Vec<Plugin>>>,
}

impl Engine for Counted {
    type Isolate = DesktopIsolate;

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<DesktopIsolate, Failure>> {
        self.started.borrow_mut().push(plugin.clone());
        future::ready(self.desktop.start(plugin))
    }
}

struct Layers {
    directory: TempDir,
    engine: Counted,
    routed: Routed<Counted>,
}

impl Layers {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, source) in [
            ("c.ts", LOWEST),
            ("b.ts", MIDDLE),
            ("a.ts", TOP),
            ("eager.ts", EAGER),
            ("uncaught.ts", UNCAUGHT),
            ("c2.ts", RELOADED),
            ("q.ts", HOLDING),
            ("p.ts", ORDERING),
            ("caller.ts", CALLING),
        ] {
            fs::write(directory.path().join(name), source).expect("the module is written");
        }
        let engine = Counted {
            desktop: Desktop::new("3.0.0-test", Limits::default()),
            started: Rc::default(),
        };
        let routed = Routed::new(engine.clone());
        Self {
            directory,
            engine,
            routed,
        }
    }

    fn plugin(&self, name: &str, uses: &[Plugin]) -> Plugin {
        Plugin {
            identity: Identity {
                marketplace: String::from("tools"),
                plugin: name.to_owned(),
            },
            marketplace: self.directory.path().to_path_buf(),
            entry: Some(format!("{name}.ts")),
            provides: matches!(name, "b" | "c"),
            grant: Grant {
                uses: uses
                    .iter()
                    .map(|used| used.identity.plugin.clone())
                    .collect(),
                ..Grant::default()
            },
            uses: uses
                .iter()
                .map(|used| (used.identity.plugin.clone(), Arc::new(used.clone())))
                .collect(),
        }
    }

    fn lowest(&self) -> Plugin {
        self.plugin("c", &[])
    }

    fn reloaded(&self) -> Plugin {
        Plugin {
            entry: Some(String::from("c2.ts")),
            grant: Grant {
                plugins: true,
                ..Grant::default()
            },
            ..self.lowest()
        }
    }

    fn top(&self) -> Plugin {
        self.user("a", &self.lowest())
    }

    fn user(&self, name: &str, lowest: &Plugin) -> Plugin {
        let middle = self.plugin("b", std::slice::from_ref(lowest));
        Plugin {
            entry: Some(String::from("a.ts")),
            ..self.plugin(name, &[middle, lowest.clone()])
        }
    }

    fn last(&self) -> (String, bool) {
        let started = self.engine.started.borrow();
        let last = started.last().expect("a plugin was started");
        (last.entry.clone().unwrap_or_default(), last.grant.plugins)
    }

    fn started(&self) -> Vec<String> {
        self.engine
            .started
            .borrow()
            .iter()
            .map(|plugin| plugin.identity.plugin.clone())
            .collect()
    }
}

fn press(handle: &mut Handle<Counted>, key: &str) -> Result<(), Failure> {
    let key = json!({ "key": key, "ctrl": false, "alt": false, "shift": false, "meta": false });
    block_on(handle.call(Offer::Screen, "key", &[key]))?;
    block_on(handle.requests()).map(drop)
}

fn shown(handle: &mut Handle<Counted>) -> Result<String, Failure> {
    let size: Value = serde_json::from_str(SIZE).expect("a size");
    match block_on(handle.call(Offer::Screen, "view", &[size]))? {
        Reply::Value(value) => Ok(value["text"].as_str().unwrap_or_default().to_owned()),
        Reply::Unchanged => Ok(String::from("unchanged")),
        Reply::Waiting => Ok(String::from("waiting")),
    }
}

#[test]
fn a_provider_that_awaits_the_provider_it_uses_answers_through_three_layers() {
    let layers = Layers::new();
    let mut top = block_on(layers.routed.start(&layers.top())).expect("the top layer starts");
    assert_eq!(press(&mut top, "r"), Ok(()));
    assert_eq!(
        shown(&mut top),
        Ok(String::from("\"b for a after c for b\""))
    );
    assert_eq!(layers.started(), ["a", "b", "c"]);
}

#[test]
fn a_call_its_caller_queued_before_failing_never_reaches_the_provider() {
    let layers = Layers::new();
    let mut top = block_on(layers.routed.start(&layers.top())).expect("the top layer starts");
    let failure = press(&mut top, "x").expect_err("the unhandled refusal fails the caller");
    assert!(failure.message.contains("exceeds the bound"), "{failure:?}");
    assert_eq!(layers.started(), ["a"]);
    let mut again = block_on(layers.routed.reload(&layers.top())).expect("the caller restarts");
    assert_eq!(press(&mut again, "c"), Ok(()));
    assert_eq!(shown(&mut again), Ok(String::from("0")));
}

#[test]
fn a_provider_awaited_while_the_entry_module_evaluates_is_refused_and_one_not_awaited_is_answered()
{
    let layers = Layers::new();
    let eager = layers.plugin("eager", &[layers.lowest()]);
    let mut handle = block_on(layers.routed.start(&eager)).expect("the plugin catches and mounts");
    assert_eq!(shown(&mut handle), Ok(format!("refused {REFUSED}")));
    assert_eq!(press(&mut handle, "e"), Ok(()));
    assert_eq!(shown(&mut handle), Ok(String::from("answered c for eager")));
    assert_eq!(press(&mut handle, "n"), Ok(()));
    assert_eq!(shown(&mut handle), Ok(String::from("1")));
    assert_eq!(press(&mut handle, "l"), Ok(()));
    assert_eq!(shown(&mut handle), Ok(String::from("c for eager")));
    assert_eq!(press(&mut handle, "n"), Ok(()));
    assert_eq!(shown(&mut handle), Ok(String::from("2")));
    assert_eq!(layers.started(), ["eager", "c"]);
}

#[test]
fn an_entry_module_that_awaits_a_provider_uncaught_fails_with_the_refusal() {
    let layers = Layers::new();
    let uncaught = layers.plugin("uncaught", &[layers.lowest()]);
    let failure = block_on(layers.routed.start(&uncaught))
        .err()
        .expect("the refusal is uncaught");
    assert!(failure.message.contains(REFUSED), "{failure:?}");
    assert_eq!(layers.started(), ["uncaught"]);
}

struct Out(Arc<std::sync::Mutex<String>>);

impl Streams for Out {
    fn out(&mut self, text: &str) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push_str(text);
    }

    fn err(&mut self, _: &str) {}

    fn print(&mut self, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

#[test]
fn a_headless_command_whose_call_chain_outlasts_one_pump_keeps_pumping_and_finishes() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let layers = Layers::new();
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&wakes);
        let routed = layers.routed.clone().notifying(
            Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::new(Signal::default()),
        );
        let mut top = block_on(routed.start(&layers.top())).expect("the top layer starts");
        let printed = Arc::new(std::sync::Mutex::new(String::new()));
        let invocation = Invocation {
            args: vec![String::from("3000")],
            ..Invocation::default()
        };
        let ended = top.command(&invocation, Box::new(Out(Arc::clone(&printed))));
        let printed = printed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        drop(sender.send((ended, printed, wakes.load(Ordering::SeqCst))));
    });
    let (ended, printed, wakes) = receiver
        .recv_timeout(Duration::from_secs(60))
        .expect("the command finishes instead of waiting for a wake no one sends");
    assert_eq!(ended, Ok(Ending::Status(0)));
    assert_eq!(printed, "c for b");
    assert!(wakes >= 1, "the chain outlasted one pump {wakes} times");
}

#[test]
fn a_provider_reloaded_on_its_own_answers_its_running_users_as_the_new_instance() {
    let layers = Layers::new();
    let mut top = block_on(layers.routed.start(&layers.top())).expect("the top layer starts");
    assert_eq!(press(&mut top, "r"), Ok(()));
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("1")));
    let reloaded = block_on(layers.routed.reload(&layers.lowest())).expect("the provider reloads");
    assert!(!reloaded.offered().screen);
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("0")));
    assert_eq!(press(&mut top, "r"), Ok(()));
    assert_eq!(
        shown(&mut top),
        Ok(String::from("\"b for a after c for b\""))
    );
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("1")));
    assert_eq!(layers.started(), ["a", "b", "c", "c"]);
}

#[test]
fn a_provider_that_fails_after_it_was_reloaded_restarts_from_its_reloaded_definition() {
    let layers = Layers::new();
    let mut top = block_on(layers.routed.start(&layers.top())).expect("the top layer starts");
    assert_eq!(press(&mut top, "r"), Ok(()));
    block_on(layers.routed.reload(&layers.reloaded())).expect("the provider reloads");
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("\"v2\"")));
    assert_eq!(press(&mut top, "k"), Ok(()));
    assert!(
        shown(&mut top).is_ok_and(|text| text.starts_with("rejected ")),
        "the call to the failing provider rejects"
    );
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("\"v2\"")));
    assert_eq!(layers.last(), (String::from("c2.ts"), true));
    assert_eq!(layers.started(), ["a", "b", "c", "c", "c"]);
}

#[test]
fn a_running_provider_reached_by_a_user_launched_with_another_definition_restarts_from_its_own() {
    let layers = Layers::new();
    let mut first =
        block_on(layers.routed.start(&layers.user("a", &layers.reloaded()))).expect("a starts");
    assert_eq!(press(&mut first, "c"), Ok(()));
    assert_eq!(shown(&mut first), Ok(String::from("\"v2\"")));
    let mut second =
        block_on(layers.routed.start(&layers.user("d", &layers.lowest()))).expect("d starts");
    assert_eq!(press(&mut second, "c"), Ok(()));
    assert_eq!(shown(&mut second), Ok(String::from("\"v2\"")));
    assert_eq!(press(&mut first, "k"), Ok(()));
    assert!(
        shown(&mut first).is_ok_and(|text| text.starts_with("rejected ")),
        "the call to the failing provider rejects"
    );
    assert_eq!(press(&mut second, "c"), Ok(()));
    assert_eq!(shown(&mut second), Ok(String::from("\"v2\"")));
    assert_eq!(layers.last(), (String::from("c2.ts"), true));
    assert_eq!(layers.started(), ["a", "c", "d", "c"]);
}

#[test]
fn reloading_a_user_restarts_its_provider_from_the_reloaded_definition_and_so_does_its_failure() {
    let layers = Layers::new();
    let mut top = block_on(layers.routed.start(&layers.top())).expect("the top layer starts");
    assert_eq!(press(&mut top, "r"), Ok(()));
    let middle = layers.plugin("b", &[layers.reloaded()]);
    block_on(layers.routed.reload(&middle)).expect("the middle layer reloads");
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("\"v2\"")));
    assert_eq!(press(&mut top, "k"), Ok(()));
    assert!(
        shown(&mut top).is_ok_and(|text| text.starts_with("rejected ")),
        "the call to the failing provider rejects"
    );
    assert_eq!(press(&mut top, "c"), Ok(()));
    assert_eq!(shown(&mut top), Ok(String::from("\"v2\"")));
    assert_eq!(layers.last(), (String::from("c2.ts"), true));
    assert_eq!(layers.started(), ["a", "b", "c", "b", "c", "c"]);
}

#[test]
fn calls_from_several_callers_reach_a_provider_in_the_order_they_were_made() {
    let layers = Layers::new();
    let provider = |name: &str| Plugin {
        provides: true,
        ..layers.plugin(name, &[])
    };
    let caller = |name: &str| Plugin {
        entry: Some(String::from("caller.ts")),
        ..layers.plugin(name, &[provider("q"), provider("p")])
    };
    let mut z = block_on(layers.routed.start(&caller("z"))).expect("z starts");
    let mut a = block_on(layers.routed.start(&caller("a"))).expect("a starts");
    assert_eq!(press(&mut z, "w"), Ok(()));
    assert_eq!(press(&mut a, "w"), Ok(()));
    assert_eq!(press(&mut z, "r"), Ok(()));
    assert_eq!(press(&mut z, "o"), Ok(()));
    assert_eq!(shown(&mut z), Ok(String::from("z,a,z")));
}

const UNENTERED: &str = r#"type Remote = Record<string, (...args: unknown[]) => Promise<unknown>>;
const lowest = tx.use<Remote>("c");
let shown = "none";
const show = (value: unknown): void => { shown = String(value); };
await lowest.get().then(show, show);
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    const asked: Record<string, () => Promise<unknown>> = {
      g: () => lowest.get(),
      f: () => lowest.get(() => 1),
      x: () => lowest.get("y".repeat(1100000)),
    };
    asked[key.key]().then(show, show);
  },
});
"#;

const NO_ENTRY: &str =
    "Error: tx.use is refused: c declares no entry, so it offers no functions here";

impl Layers {
    fn asking(&self, name: &str, lowest: &Plugin) -> Plugin {
        fs::write(self.directory.path().join("asking.ts"), UNENTERED).expect("the module");
        Plugin {
            entry: Some(String::from("asking.ts")),
            ..self.plugin(name, std::slice::from_ref(lowest))
        }
    }

    fn unentered(&self) -> Plugin {
        Plugin {
            entry: None,
            ..self.lowest()
        }
    }
}

fn answer(handle: &mut Handle<Counted>, key: &str) -> String {
    assert_eq!(press(handle, key), Ok(()));
    shown(handle).expect("the screen is described")
}

#[test]
fn a_provider_without_an_entry_refuses_every_call_before_anything_else_and_its_user_runs_on() {
    let layers = Layers::new();
    let user = layers.asking("user", &layers.unentered());
    let mut user = block_on(layers.routed.start(&user)).expect("the user runs");
    assert_eq!(shown(&mut user), Ok(String::from(NO_ENTRY)));
    for key in ["g", "f", "x"] {
        assert_eq!(answer(&mut user, key), NO_ENTRY, "{key}");
    }
    assert_eq!(layers.started(), ["user"]);
}

#[test]
fn a_plugin_without_an_entry_is_not_started_and_nothing_of_it_is_read() {
    let layers = Layers::new();
    let plugin = Plugin {
        marketplace: layers.directory.path().join("absent"),
        ..layers.unentered()
    };
    let failure = block_on(layers.routed.start(&plugin))
        .err()
        .expect("there is nothing to run");
    assert_eq!(
        failure.message,
        "c has no screen or command: it declares only a browser module"
    );
}

#[test]
fn whether_a_provider_has_an_entry_is_what_was_read_last_for_every_user() {
    let layers = Layers::new();
    let mut first = block_on(
        layers
            .routed
            .start(&layers.asking("first", &layers.unentered())),
    )
    .expect("the first user runs");
    assert_eq!(answer(&mut first, "g"), NO_ENTRY);
    let entered = layers.asking("second", &layers.lowest());
    let mut second = block_on(layers.routed.start(&entered)).expect("the second user runs");
    assert_eq!(answer(&mut first, "g"), "c for first");
    assert_eq!(answer(&mut second, "g"), "c for second");
    let mut third = block_on(
        layers
            .routed
            .start(&layers.asking("third", &layers.unentered())),
    )
    .expect("the third user runs");
    assert_eq!(answer(&mut third, "g"), "c for third");
    assert_eq!(layers.started(), ["first", "second", "c", "third"]);

    let layers = Layers::new();
    let mut first = block_on(
        layers
            .routed
            .start(&layers.asking("first", &layers.lowest())),
    )
    .expect("the first user runs");
    let _second = block_on(
        layers
            .routed
            .start(&layers.asking("second", &layers.unentered())),
    )
    .expect("the second user runs");
    assert_eq!(answer(&mut first, "g"), NO_ENTRY);
    assert_eq!(layers.started(), ["first", "second"]);
}

#[test]
fn a_provider_that_gained_an_entry_starts_on_the_next_call_of_any_plugin_that_uses_it() {
    let layers = Layers::new();
    let before = layers.unentered();
    let _first =
        block_on(layers.routed.start(&layers.asking("first", &before))).expect("the first runs");
    let mut second =
        block_on(layers.routed.start(&layers.asking("second", &before))).expect("the second runs");
    assert_eq!(answer(&mut second, "g"), NO_ENTRY);
    let after = layers.asking("first", &layers.lowest());
    let _first = block_on(layers.routed.reload(&after)).expect("the first is reloaded");
    assert_eq!(layers.started(), ["first", "second", "first"]);
    assert_eq!(answer(&mut second, "g"), "c for second");
    assert_eq!(layers.started(), ["first", "second", "first", "c"]);
}

#[test]
fn a_changed_provider_that_never_ran_is_replaced_by_what_the_next_user_reads() {
    let layers = Layers::new();
    let before = layers.asking("first", &layers.lowest());
    let mut first = block_on(layers.routed.start(&before)).expect("the first user runs");
    assert_eq!(answer(&mut first, "g"), "c for first");
    let changed = layers.asking("first", &layers.reloaded());
    let mut first = block_on(layers.routed.reload(&changed)).expect("the first is reloaded");
    let mut second = block_on(
        layers
            .routed
            .start(&layers.asking("second", &layers.unentered())),
    )
    .expect("the second user runs");
    assert_eq!(answer(&mut second, "g"), NO_ENTRY);
    assert_eq!(answer(&mut first, "g"), NO_ENTRY);
    assert_eq!(layers.started(), ["first", "c", "first", "second"]);
}

#[test]
fn a_running_provider_that_lost_its_entry_opens_as_its_diagnostic_and_still_answers_calls() {
    let layers = Layers::new();
    let user = layers.asking("user", &layers.lowest());
    let mut user = block_on(layers.routed.start(&user)).expect("the user runs");
    assert_eq!(answer(&mut user, "g"), "c for user");
    let failure = block_on(layers.routed.start(&layers.unentered()))
        .err()
        .expect("there is nothing to show");
    assert_eq!(
        failure.message,
        "c has no screen or command: it declares only a browser module"
    );
    assert_eq!(answer(&mut user, "g"), "c for user");
    assert_eq!(layers.started(), ["user", "c"]);
}
