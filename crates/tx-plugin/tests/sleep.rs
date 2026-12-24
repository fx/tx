use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    fs,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Admit, Cause, Clock, Desktop, DesktopIsolate, Ending, Engine, Grant, Handle, Identity,
    Invocation, Isolate, Limits, Offer, Plugin, Reply, Routed, SHORTEST_SLEEP, Shelf, Shelving,
    Signal, Sizes, Streams, block_on,
};

const VERSION: &str = "3.0.0-test";
const NOT_FINITE: &str = "TypeError: tx.sleep expects a finite number of milliseconds";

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

#[derive(Clone, Default)]
struct Kept(Arc<Mutex<HashMap<String, BTreeMap<String, String>>>>);

impl Kept {
    fn written(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter(|values| !values.is_empty())
            .count()
    }
}

fn answered<T: 'static>(value: T) -> Shelving<T> {
    Box::pin(std::future::ready(Ok(value)))
}

impl Shelf for Kept {
    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        answered(held.get(scope).and_then(|values| values.get(key)).cloned())
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        let admitted = admit(Sizes::default());
        if admitted.is_ok() {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(scope.to_owned())
                .or_default()
                .insert(key.to_owned(), value.to_owned());
        }
        Box::pin(std::future::ready(admitted))
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        if let Some(values) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(scope)
        {
            values.remove(key);
        }
        answered(())
    }

    fn keys(&self, scope: &str) -> Shelving<Vec<String>> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        answered(
            held.get(scope)
                .map_or_else(Vec::new, |values| values.keys().cloned().collect()),
        )
    }
}

#[derive(Clone, Default)]
struct Recorder(Rc<RefCell<Vec<String>>>);

impl Recorder {
    fn out(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

impl Streams for Recorder {
    fn out(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }

    fn err(&mut self, text: &str) {
        self.0.borrow_mut().push(format!("err {text}"));
    }

    fn print(&mut self, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

struct Market(TempDir);

impl Market {
    fn new(files: &[(&str, &str)]) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, source) in files {
            fs::write(directory.path().join(name), source).expect("the module is written");
        }
        Self(directory)
    }

    fn plugin(&self, name: &str) -> Plugin {
        Plugin {
            identity: Identity {
                marketplace: String::from("tools"),
                plugin: name.to_owned(),
            },
            marketplace: self.0.path().to_path_buf(),
            entry: Some(format!("{name}.ts")),
            ..Plugin::default()
        }
    }
}

const TICKER: &str = r#"let count = 0;
let shown = "none";
let running = false;
const order: string[] = [];
const tick = async (): Promise<void> => {
  while (running) {
    await tx.sleep(1000);
    count += 1;
  }
};
const later = (ms: number, label: string): void => {
  void tx.sleep(ms).then((value) => {
    order.push(value === undefined ? label : "?");
  });
};
tx.mount({
  view: () => ({ type: "text", text: `${count} ${shown} ${order.join(",")}` }),
  open: () => {
    running = true;
    void tick();
  },
  key: async (key: Key) => {
    if (key.key === "stop") {
      running = false;
    }
    if (key.key === "order") {
      later(300, "a");
      later(100, "b");
      later(100, "c");
    }
    if (key.key === "empty") {
      await tx.sleep(0);
      shown = "empty";
    }
    if (key.key === "long") {
      await tx.sleep(5000);
      shown = "changed";
    }
    if (key.key === "spin") {
      await tx.sleep(20);
      for (;;) {}
    }
    if (key.key === "store") {
      await tx.sleep(10000);
      await tx.storage.write("woke", true);
    }
    if (key.key === "throw") {
      throw new Error("broken on purpose");
    }
  },
});
"#;

fn ticker(clock: &Manual, limits: Limits, kept: &Kept) -> DesktopIsolate {
    let market = Market::new(&[("ticker.ts", TICKER)]);
    let mut plugin = market.plugin("ticker");
    plugin.grant.storage = Some(String::from("tools/ticker"));
    Desktop::new(VERSION, limits)
        .timing(Arc::new(clock.clone()))
        .storing(Arc::new(kept.clone()))
        .start(&plugin)
        .expect("the plugin starts")
}

fn key(isolate: &mut DesktopIsolate, name: &str) -> Reply {
    let pressed =
        json!({ "key": name, "ctrl": false, "alt": false, "shift": false, "meta": false });
    isolate
        .call(Offer::Screen, "key", &[pressed])
        .expect("the key is answered")
}

fn text(isolate: &mut DesktopIsolate) -> String {
    match isolate.call(
        Offer::Screen,
        "view",
        &[json!({ "columns": 80, "rows": 24 })],
    ) {
        Ok(Reply::Value(value)) => value["text"].as_str().unwrap_or_default().to_owned(),
        other => panic!("the view must describe the screen, not {other:?}"),
    }
}

#[test]
fn a_screen_that_declares_nothing_ticks_by_the_clock_and_stops() {
    let clock = Manual::default();
    let mut isolate = ticker(&clock, Limits::default(), &Kept::default());
    assert_eq!(isolate.until(), None);
    isolate
        .call(Offer::Screen, "open", &[json!([])])
        .expect("the screen opens");
    assert_eq!(isolate.until(), Some(Duration::from_secs(1)));
    assert_eq!(isolate.resume(), Ok(false));
    clock.at(999);
    assert_eq!(isolate.resume(), Ok(false));
    assert_eq!(isolate.until(), Some(Duration::from_millis(1)));
    clock.at(1000);
    assert_eq!(isolate.resume(), Ok(true));
    assert_eq!(text(&mut isolate), "1 none ");
    clock.at(3000);
    assert_eq!(isolate.resume(), Ok(true));
    assert_eq!(text(&mut isolate), "2 none ");
    assert_eq!(isolate.until(), Some(Duration::from_secs(1)));
    assert_eq!(key(&mut isolate, "stop"), Reply::Value(Value::Null));
    clock.at(4000);
    assert_eq!(isolate.resume(), Ok(true));
    assert_eq!(text(&mut isolate), "3 none ");
    assert_eq!(isolate.until(), None);
}

#[test]
fn an_empty_sleep_lasts_the_shortest_sleep() {
    let clock = Manual::default();
    let mut isolate = ticker(&clock, Limits::default(), &Kept::default());
    assert_eq!(key(&mut isolate, "empty"), Reply::Waiting);
    assert_eq!(isolate.until(), Some(SHORTEST_SLEEP));
    clock.at(15);
    assert_eq!(isolate.resume(), Ok(false));
    clock.at(16);
    assert_eq!(isolate.resume(), Ok(true));
    assert_eq!(text(&mut isolate), "0 empty ");
}

#[test]
fn sleeps_resolve_by_deadline_and_then_in_the_order_they_were_made() {
    let clock = Manual::default();
    let mut isolate = ticker(&clock, Limits::default(), &Kept::default());
    key(&mut isolate, "order");
    clock.at(1000);
    assert_eq!(isolate.resume(), Ok(true));
    assert_eq!(text(&mut isolate), "0 none b,c,a");
}

#[test]
fn sleeping_is_not_running_and_what_runs_after_it_is_bounded() {
    let clock = Manual::default();
    let limits = Limits {
        time: Duration::from_millis(50),
        ..Limits::default()
    };
    let mut isolate = ticker(&clock, limits, &Kept::default());
    assert_eq!(key(&mut isolate, "long"), Reply::Waiting);
    clock.at(5000);
    assert_eq!(isolate.resume(), Ok(true));
    assert_eq!(text(&mut isolate), "0 changed ");
    assert_eq!(key(&mut isolate, "spin"), Reply::Waiting);
    clock.at(5020);
    let failure = isolate
        .resume()
        .expect_err("the loop after the sleep is stopped");
    assert_eq!(failure.cause, Cause::Time);
}

#[test]
fn a_pending_sleep_ends_with_its_plugin_and_runs_nothing() {
    let clock = Manual::default();
    let kept = Kept::default();
    let mut isolate = ticker(&clock, Limits::default(), &kept);
    assert_eq!(key(&mut isolate, "store"), Reply::Waiting);
    assert!(isolate.until().is_some());
    let pressed =
        json!({ "key": "throw", "ctrl": false, "alt": false, "shift": false, "meta": false });
    let failure = isolate
        .call(Offer::Screen, "key", &[pressed])
        .expect_err("the plugin fails");
    assert_eq!(isolate.until(), None);
    clock.at(20_000);
    assert_eq!(isolate.resume(), Err(failure));
    assert_eq!(kept.written(), 0);

    let mut exiting = ticker(&clock, Limits::default(), &kept);
    assert_eq!(key(&mut exiting, "store"), Reply::Waiting);
    drop(exiting);
    clock.at(40_000);
    assert_eq!(kept.written(), 0);

    let mut kept_running = ticker(&clock, Limits::default(), &kept);
    assert_eq!(key(&mut kept_running, "store"), Reply::Waiting);
    clock.at(50_000);
    assert_eq!(kept_running.resume(), Ok(true));
    assert_eq!(kept.written(), 1);
}

#[test]
fn a_sleep_that_is_not_a_finite_number_rejects() {
    let market = Market::new(&[(
        "bad.ts",
        "tx.command(() => Promise.all([Number.NaN, Number.POSITIVE_INFINITY, \"10\", undefined].map((ms) => tx.sleep(ms as number).then(() => \"slept\", (error: unknown) => String(error)))));\n",
    )]);
    let mut isolate = Desktop::new(VERSION, Limits::default())
        .start(&market.plugin("bad"))
        .expect("the plugin starts");
    assert_eq!(
        isolate.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!([
            NOT_FINITE, NOT_FINITE, NOT_FINITE, NOT_FINITE
        ])))
    );
    assert_eq!(isolate.until(), None);
}

const PROVIDER: &str = r"tx.provide({
  nap: async (_call: Call, ms: number): Promise<string> => {
    await tx.sleep(ms);
    return `rested ${ms}`;
  },
});
";

const CALLER: &str = r#"const provider = tx.use<{ readonly nap: (ms: number) => Promise<string> }>("provider");
let shown = "awake";
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: () => {
    void provider.nap(500).then((text) => {
      shown = text;
    });
  },
});
tx.command(async (invocation: Invocation): Promise<number> => {
  const started = Date.now();
  invocation.out(await provider.nap(30));
  invocation.out(String(Date.now() - started >= 30));
  return 0;
});
"#;

fn routed(desktop: Desktop, signal: Option<Arc<Signal>>) -> (Market, Plugin, Routed<Desktop>) {
    let market = Market::new(&[("provider.ts", PROVIDER), ("caller.ts", CALLER)]);
    let mut provider = market.plugin("provider");
    provider.provides = true;
    let mut caller = market.plugin("caller");
    caller.grant = Grant {
        uses: vec![String::from("provider")],
        ..Grant::default()
    };
    caller
        .uses
        .insert(String::from("provider"), Arc::new(provider));
    let routed = Routed::new(desktop);
    let routed = match signal {
        Some(signal) => routed.notifying(Arc::new(|| ()), signal),
        None => routed,
    };
    (market, caller, routed)
}

fn shown(handle: &mut Handle<Desktop>) -> String {
    match block_on(handle.call(
        Offer::Screen,
        "view",
        &[json!({ "columns": 80, "rows": 24 })],
    )) {
        Ok(Reply::Value(value)) => value["text"].as_str().unwrap_or_default().to_owned(),
        other => panic!("the view must describe the screen, not {other:?}"),
    }
}

#[test]
fn a_provider_that_declares_nothing_sleeps_and_its_caller_wakes_for_it() {
    let clock = Manual::default();
    let desktop = Desktop::new(VERSION, Limits::default()).timing(Arc::new(clock.clone()));
    let (_market, caller, routed) = routed(desktop, None);
    let mut handle = block_on(routed.start(&caller)).expect("the caller starts");
    assert_eq!(handle.until(), None);
    let pressed = json!({ "key": "n", "ctrl": false, "alt": false, "shift": false, "meta": false });
    block_on(handle.call(Offer::Screen, "key", &[pressed])).expect("the key is answered");
    assert_eq!(block_on(handle.requests()), Ok(Vec::new()));
    assert_eq!(handle.until(), Some(Duration::from_millis(500)));
    assert_eq!(block_on(handle.resume()), Ok(false));
    clock.at(500);
    assert_eq!(handle.until(), Some(Duration::ZERO));
    assert_eq!(block_on(handle.resume()), Ok(true));
    assert_eq!(shown(&mut handle), "rested 500");
    assert_eq!(handle.until(), None);
}

#[test]
fn a_command_waits_for_a_provider_that_sleeps() {
    let signal = Arc::new(Signal::default());
    let (_market, caller, routed) = routed(
        Desktop::new(VERSION, Limits::default()),
        Some(Arc::clone(&signal)),
    );
    let mut handle = block_on(routed.start(&caller)).expect("the caller starts");
    let recorder = Recorder::default();
    let ending = handle.command(
        &Invocation {
            args: Vec::new(),
            cwd: String::from("/work"),
            terminal: tx_plugin::Terminal::default(),
        },
        Box::new(recorder.clone()),
    );
    assert_eq!(ending, Ok(Ending::Status(0)));
    assert_eq!(recorder.out(), ["rested 30", "true"]);
}

const COMMAND: &str = r#"tx.command(async (invocation: Invocation): Promise<number> => {
  const asked = invocation.args[0];
  if (asked === "sleep") {
    const started = Date.now();
    await tx.sleep(120);
    invocation.out(String(Date.now() - started >= 120));
    return 0;
  }
  if (asked === "spin") {
    await tx.sleep(20);
    for (;;) {}
  }
  if (asked === "leave") {
    void tx.sleep(20).then(() => invocation.out("late"));
    return 3;
  }
  if (asked === "run") {
    void tx.sleep(60000).then(() => invocation.out("late"));
    const ran = await tx.exec({ program: "sleep", args: ["0.2"] });
    invocation.out(String(ran.status));
    return 0;
  }
  if (asked === "open") {
    void tx.sleep(20).then(() => invocation.out("late"));
    invocation.open(["screen"]);
    return 0;
  }
  return 1;
});
tx.mount({ view: () => ({ type: "text", text: "screen" }) });
"#;

fn commanded(args: &[&str], limits: Limits) -> (DesktopIsolate, Recorder, Ending) {
    let market = Market::new(&[("command.ts", COMMAND)]);
    let mut isolate = Desktop::new(VERSION, limits)
        .start(&market.plugin("command"))
        .expect("the plugin starts");
    let recorder = Recorder::default();
    let ending = isolate
        .command(
            &Invocation {
                args: args.iter().map(|arg| (*arg).to_owned()).collect(),
                cwd: String::from("/work"),
                terminal: tx_plugin::Terminal::default(),
            },
            Box::new(recorder.clone()),
        )
        .expect("the command ends");
    (isolate, recorder, ending)
}

#[test]
fn a_command_that_declares_nothing_sleeps_longer_than_the_bound_on_a_run() {
    let limits = Limits {
        time: Duration::from_millis(40),
        ..Limits::default()
    };
    let started = Instant::now();
    let (isolate, recorder, ending) = commanded(&["sleep"], limits);
    assert!(started.elapsed() >= Duration::from_millis(120));
    assert_eq!(ending, Ending::Status(0));
    assert_eq!(recorder.out(), ["true"]);
    assert_eq!(isolate.until(), None);
}

#[test]
fn what_a_command_runs_after_a_sleep_is_bounded() {
    let limits = Limits {
        time: Duration::from_millis(40),
        ..Limits::default()
    };
    let market = Market::new(&[("command.ts", COMMAND)]);
    let mut isolate = Desktop::new(VERSION, limits)
        .start(&market.plugin("command"))
        .expect("the plugin starts");
    let failure = isolate
        .command(
            &Invocation {
                args: vec![String::from("spin")],
                cwd: String::from("/work"),
                terminal: tx_plugin::Terminal::default(),
            },
            Box::new(Recorder::default()),
        )
        .expect_err("the loop after the sleep is stopped");
    assert_eq!(failure.cause, Cause::Time);
    assert_eq!(isolate.until(), None);
}

#[test]
fn a_sleep_still_pending_when_its_command_ends_never_resolves() {
    for (asked, expected) in [
        ("leave", Ending::Status(3)),
        ("open", Ending::Open(vec![String::from("screen")])),
    ] {
        let (mut isolate, recorder, ending) = commanded(&[asked], Limits::default());
        assert_eq!(ending, expected);
        assert_eq!(isolate.until(), None);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(isolate.resume(), Ok(false));
        assert_eq!(recorder.out(), Vec::<String>::new());
    }
}

#[test]
fn a_command_takes_a_result_that_arrives_while_a_sleep_is_pending() {
    let market = Market::new(&[("command.ts", COMMAND)]);
    let mut plugin = market.plugin("command");
    plugin.grant.exec = vec![String::from("sleep")];
    let mut isolate = Desktop::new(VERSION, Limits::default())
        .start(&plugin)
        .expect("the plugin starts");
    let recorder = Recorder::default();
    let started = Instant::now();
    let ending = isolate
        .command(
            &Invocation {
                args: vec![String::from("run")],
                cwd: String::from("/work"),
                terminal: tx_plugin::Terminal::default(),
            },
            Box::new(recorder.clone()),
        )
        .expect("the command ends");
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(ending, Ending::Status(0));
    assert_eq!(recorder.out(), ["0"]);
    assert_eq!(isolate.until(), None);
}

#[test]
fn a_pending_sleep_ends_when_its_plugin_is_reloaded() {
    let clock = Manual::default();
    let kept = Kept::default();
    let market = Market::new(&[("ticker.ts", TICKER)]);
    let mut plugin = market.plugin("ticker");
    plugin.grant.storage = Some(String::from("tools/ticker"));
    let routed = Routed::new(
        Desktop::new(VERSION, Limits::default())
            .timing(Arc::new(clock.clone()))
            .storing(Arc::new(kept.clone())),
    );
    let mut handle = block_on(routed.start(&plugin)).expect("the plugin starts");
    let pressed =
        json!({ "key": "store", "ctrl": false, "alt": false, "shift": false, "meta": false });
    assert_eq!(
        block_on(handle.call(Offer::Screen, "key", &[pressed])),
        Ok(Reply::Waiting)
    );
    clock.at(1000);
    assert_eq!(handle.until(), Some(Duration::from_secs(9)));
    let mut reloaded = block_on(routed.reload(&plugin)).expect("the plugin starts afresh");
    assert_eq!(reloaded.until(), None);
    clock.at(20_000);
    assert_eq!(block_on(reloaded.resume()), Ok(false));
    assert_eq!(kept.written(), 0);
    assert_eq!(shown(&mut reloaded), "0 none ");
}
