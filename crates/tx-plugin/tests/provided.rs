use std::{
    cell::{Cell, RefCell},
    fs, future,
    rc::Rc,
    sync::{Arc, mpsc},
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Cause, Desktop, DesktopIsolate, Ending, Engine, Failure, Grant, Handle, Identity, Invocation,
    Isolate, Library, Limits, MarketplaceFile, Offer, Plugin, PluginInfo, Reply, Routed,
    Settlement, Signal, Streams, Ticket, Updating, block_on,
};

const VERSION: &str = "3.0.0-test";
const SIZE: &str = r#"{ "columns": 80, "rows": 24 }"#;

const PROVIDER: &str = r#"let calls: string[] = [];
let counted = 0;
const pending = (): Promise<never> => new Promise<never>(() => undefined);
tx.provide({
  echo: (_call: Call, value: unknown) => value,
  who: (call: Call) => call.caller,
  fail: () => { throw new Error("the provider says no"); },
  later: async () => { throw new Error("the provider says no later"); },
  order: (_call: Call, value: number) => { calls = [...calls, String(value)]; return calls.join(","); },
  impure: () => () => 1,
  big: () => "x".repeat(1100000),
  nothing: () => undefined,
  ask: () => tx.select({ message: "Pick", options: [{ label: "a", value: 1 }] }),
  spin: () => { for (;;) { counted += 0; } },
  hang: pending,
  listed: async () => (await tx.plugins.list()).map((plugin) => plugin.name),
  count: () => { counted += 1; return counted; },
  installed: async () => (await tx.marketplaces.list()).map((marketplace) => marketplace.name),
  stocked: async () => Array.from(await tx.marketplaces.read({ marketplace: "tools", path: "a.bin" })),
  compiled: () => tx.marketplaces.module({ marketplace: "tools", path: "a.js" }),
});
tx.mount({ view: () => ({ type: "text", text: String(counted) }), key: () => { counted += 1; } });
"#;

const CALLER: &str = r#"type Remote = Record<string, (...args: unknown[]) => Promise<unknown>>;
const provider = tx.use<Remote>("provider");
let shown = "none";
const show = (value: unknown): void => { shown = JSON.stringify(value) ?? "undefined"; };
const fail = (error: unknown): void => { shown = `rejected ${error instanceof Error ? error.message : String(error)}`; };
const special: Record<string, () => Promise<unknown>> = {
  plainless: () => provider.echo(() => 1),
  ordered: () => Promise.all([provider.order(1), provider.order(2), provider.order(3)]),
  undeclared: async () => tx.use("other"),
  chain: async () => { for (let index = 0; index < 1500; index += 1) { await provider.echo(index); } return "done"; },
  huge: () => provider.echo("y".repeat(1100000)),
  forged: () => provider.who({ marketplace: "forged", plugin: "forged" }),
  symbol: async () => typeof (provider as unknown as Record<symbol, unknown>)[Symbol.iterator],
};
tx.mount({
  view: () => ({ type: "text", text: shown }),
  key: (key: Key) => {
    const asked = key as unknown as { key: string; args?: unknown[] };
    const run = special[asked.key] ?? (() => provider[asked.key](...(asked.args ?? [])));
    run().then(show, fail);
  },
});
tx.command(async (invocation: Invocation) => {
  const named = invocation.args[0] ?? "echo";
  if (named === "print") {
    tx.grid.print((await provider.echo({ columns: ["a"] })) as never);
    return 0;
  }
  try {
    invocation.out(JSON.stringify(await provider[named]("from a command")));
    return 0;
  } catch (error) {
    invocation.err(error instanceof Error ? error.message : String(error));
    return 1;
  }
});
"#;

#[derive(Clone)]
struct Counted {
    desktop: Desktop,
    started: Rc<RefCell<Vec<String>>>,
}

impl Counted {
    fn new(desktop: Desktop) -> Self {
        Self {
            desktop,
            started: Rc::default(),
        }
    }

    fn started(&self) -> Vec<String> {
        self.started.borrow().clone()
    }
}

impl Engine for Counted {
    type Isolate = DesktopIsolate;

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<DesktopIsolate, Failure>> {
        self.started
            .borrow_mut()
            .push(plugin.identity.plugin.clone());
        future::ready(self.desktop.start(plugin))
    }
}

struct Market(TempDir);

impl Market {
    fn new(provider: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("provider.ts"), provider).expect("the provider");
        fs::write(directory.path().join("caller.ts"), CALLER).expect("the caller");
        Self(directory)
    }

    fn write(&self, name: &str, source: &str) {
        fs::write(self.0.path().join(name), source).expect("the module is written");
    }

    fn plugin(&self, marketplace: &str, name: &str, entry: &str) -> Plugin {
        Plugin {
            identity: Identity {
                marketplace: marketplace.to_owned(),
                plugin: name.to_owned(),
            },
            marketplace: self.0.path().to_path_buf(),
            entry: Some(entry.to_owned()),
            ..Plugin::default()
        }
    }

    fn provider(&self) -> Plugin {
        Plugin {
            provides: true,
            grant: Grant {
                plugins: true,
                marketplaces: true,
                ..Grant::default()
            },
            ..self.plugin("tools", "provider", "provider.ts")
        }
    }

    fn caller(&self, marketplace: &str, name: &str) -> Plugin {
        let mut caller = self.plugin(marketplace, name, "caller.ts");
        caller.grant.uses = vec![String::from("provider")];
        caller
            .uses
            .insert(String::from("provider"), Arc::new(self.provider()));
        caller
    }
}

fn listing() -> Vec<PluginInfo> {
    ["caller", "provider"]
        .into_iter()
        .map(|name| PluginInfo {
            name: name.to_owned(),
            marketplace: String::from("tools"),
            description: None,
            entry: true,
        })
        .collect()
}

struct Stock;

impl Library for Stock {
    fn list(&self) -> Result<Value, String> {
        Ok(json!([{ "name": "tools" }]))
    }

    fn read(&self, file: &MarketplaceFile) -> Result<Vec<u8>, String> {
        match file.path.as_str() {
            "a.js" => Ok(b"import \"b\";".to_vec()),
            _ => Ok(vec![0, 255]),
        }
    }

    fn update(&self, marketplace: &str, _: Arc<Ticket>, done: Updating) {
        done(Ok(json!({ "commit": marketplace, "moved": false })));
    }
}

struct Fixture {
    market: Market,
    engine: Counted,
    routed: Routed<Counted>,
    woken: mpsc::Receiver<()>,
    wakes: Rc<Cell<usize>>,
}

fn fixture_with(provider: &str, limits: Limits, signal: Option<Arc<Signal>>) -> Fixture {
    let (wake, woken) = mpsc::channel();
    let raised = signal.clone();
    let desktop = Desktop::new(VERSION, limits).serving(
        Some(Arc::new(move || {
            if let Some(signal) = &raised {
                signal.raise();
            }
            let _ = wake.send(());
        })),
        Arc::new(listing),
    );
    let engine = Counted::new(desktop.reading(Arc::new(Stock)));
    let wakes = Rc::new(Cell::new(0));
    let counted = Rc::clone(&wakes);
    let routed =
        Routed::new(engine.clone()).waking(Rc::new(move || counted.set(counted.get() + 1)), signal);
    Fixture {
        market: Market::new(provider),
        engine,
        routed,
        woken,
        wakes,
    }
}

fn fixture() -> Fixture {
    fixture_with(PROVIDER, Limits::default(), None)
}

fn start(routed: &Routed<Counted>, plugin: &Plugin) -> Handle<Counted> {
    block_on(routed.start(plugin)).expect("the plugin starts")
}

fn press(handle: &mut Handle<Counted>, key: &str, args: &Value) {
    let key = json!({ "key": key, "args": args, "ctrl": false, "alt": false, "shift": false, "meta": false });
    block_on(handle.call(Offer::Screen, "key", &[key])).expect("the key is handled");
    let asked = block_on(handle.requests()).expect("the requests are read");
    assert_eq!(asked, []);
}

fn shown(handle: &mut Handle<Counted>) -> String {
    let size: Value = serde_json::from_str(SIZE).expect("a size");
    match block_on(handle.call(Offer::Screen, "view", &[size])) {
        Ok(Reply::Value(value)) => value["text"].as_str().unwrap_or_default().to_owned(),
        other => panic!("the view must return a description, not {other:?}"),
    }
}

fn asked(handle: &mut Handle<Counted>, key: &str, args: &Value) -> String {
    press(handle, key, args);
    shown(handle)
}

#[test]
fn one_plugin_uses_another_loaded_on_the_first_call_and_receives_a_copy() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(fixture.engine.started(), ["caller"]);
    assert!(caller.offered().screen);
    let value = json!({ "list": [1, "two", { "three": null }] });
    assert_eq!(
        asked(&mut caller, "echo", &json!([value.clone()])),
        value.to_string()
    );
    assert_eq!(fixture.engine.started(), ["caller", "provider"]);
    let tiny = json!([1.071_566_039_146_582_6e-75, -1.819_967_304_027_17e-179]);
    assert_eq!(
        asked(&mut caller, "echo", &json!([tiny.clone()])),
        "[1.0715660391465826e-75,-1.81996730402717e-179]"
    );
    let marked = json!({ "tx:undefined": ["kept"], "kept": 1 });
    assert_eq!(
        asked(&mut caller, "echo", &json!([marked.clone()])),
        marked.to_string()
    );
    assert_eq!(asked(&mut caller, "nothing", &json!([])), "undefined");
    assert_eq!(asked(&mut caller, "symbol", &json!([])), "\"undefined\"");
    assert_eq!(fixture.engine.started(), ["caller", "provider"]);
    assert_eq!(caller.effects(), []);
}

#[test]
fn a_provider_reads_marketplaces_with_its_own_approval() {
    let compiled = json!({
        "code": "import \"b\";",
        "imports": [{ "specifier": "b", "dynamic": false, "line": 1, "column": 8 }],
    });
    for (asked, expected) in [
        ("installed", json!(["tools"])),
        ("stocked", json!([0, 255])),
        ("compiled", compiled),
    ] {
        let fixture = fixture();
        let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
        press(&mut caller, asked, &json!([]));
        while shown(&mut caller) == "none" {
            fixture.woken.recv().expect("the answer arrives");
            block_on(caller.resume()).expect("the provider continues");
        }
        let answer: Value = serde_json::from_str(&shown(&mut caller)).expect("JSON");
        assert_eq!(answer, expected);
    }
}

#[test]
fn the_provider_is_told_who_calls_and_no_caller_can_say_otherwise() {
    let fixture = fixture();
    let mut ours = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    let mut theirs = start(
        &fixture.routed,
        &fixture.market.caller("other", "elsewhere"),
    );
    assert_eq!(
        asked(&mut ours, "who", &json!([])),
        json!({ "marketplace": "tools", "plugin": "caller" }).to_string()
    );
    assert_eq!(
        asked(&mut theirs, "who", &json!([])),
        json!({ "marketplace": "other", "plugin": "elsewhere" }).to_string()
    );
    assert_eq!(
        asked(&mut theirs, "forged", &json!([])),
        json!({ "marketplace": "other", "plugin": "elsewhere" }).to_string()
    );
    assert_eq!(
        fixture.engine.started(),
        ["caller", "elsewhere", "provider"]
    );
}

#[test]
fn what_cannot_be_called_rejects_with_a_reason() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    let cases = [
        (
            "plainless",
            "rejected provider.echo expects plain data: arguments[0] is a function",
        ),
        (
            "nosuch",
            "rejected the provider offers no function named nosuch",
        ),
        ("fail", "rejected the provider says no"),
        ("later", "rejected the provider says no later"),
        (
            "impure",
            "rejected the provider returned a value that is not plain data: result is a function",
        ),
        (
            "huge",
            "rejected the call to provider.echo exceeds the bound of 1048576 bytes",
        ),
        (
            "big",
            "rejected the result of provider.big exceeds the bound of 1048576 bytes",
        ),
        (
            "ask",
            "rejected tx.select is refused: the plugin is answering a call from another plugin, not showing its screen",
        ),
        (
            "undeclared",
            "rejected tx.use is refused: the plugin's manifest does not declare that it uses \"other\"",
        ),
    ];
    for (key, expected) in cases {
        assert_eq!(asked(&mut caller, key, &json!([])), expected, "{key}");
    }
    assert_eq!(asked(&mut caller, "count", &json!([])), "1");
    assert_eq!(fixture.engine.started(), ["caller", "provider"]);
}

#[test]
fn the_host_refuses_a_call_to_a_plugin_the_caller_was_not_given() {
    let fixture = fixture();
    let mut stranger = fixture.market.caller("tools", "caller");
    stranger.uses.clear();
    let mut caller = start(&fixture.routed, &stranger);
    assert_eq!(
        asked(&mut caller, "echo", &json!([1])),
        "rejected tx.use is refused: the plugin's manifest does not declare that it uses \"provider\""
    );
    assert_eq!(fixture.engine.started(), ["caller"]);
}

#[test]
fn calls_reach_the_provider_in_the_order_they_were_made() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(
        asked(&mut caller, "ordered", &json!([])),
        json!(["1", "1,2", "1,2,3"]).to_string()
    );
}

#[test]
fn a_provider_acts_with_its_own_approval_and_answers_later() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(asked(&mut caller, "listed", &json!([])), "none");
    fixture.woken.recv().expect("the listing completes");
    assert_eq!(block_on(caller.resume()), Ok(true));
    assert_eq!(
        shown(&mut caller),
        json!(["caller", "provider"]).to_string()
    );
    assert_eq!(block_on(caller.resume()), Ok(false));
}

#[test]
fn a_failing_provider_rejects_every_waiting_call_and_starts_afresh_on_the_next() {
    let limits = Limits {
        time: Duration::from_millis(200),
        ..Limits::default()
    };
    let fixture = fixture_with(PROVIDER, limits, None);
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(asked(&mut caller, "count", &json!([])), "1");
    let mut screen = start(&fixture.routed, &fixture.market.provider());
    assert_eq!(shown(&mut screen), "1");
    assert_eq!(asked(&mut caller, "hang", &json!([])), "1");
    assert_eq!(
        asked(&mut caller, "spin", &json!([])),
        "rejected the provider provider failed: the plugin ran longer than the time bound of 200 ms"
    );
    let size: Value = serde_json::from_str(SIZE).expect("a size");
    let failure = block_on(screen.call(Offer::Screen, "view", std::slice::from_ref(&size)))
        .expect_err("the provider's own screen has failed");
    assert_eq!(failure.cause, Cause::Time);
    assert_eq!(asked(&mut caller, "count", &json!([])), "1");
    assert_eq!(fixture.engine.started(), ["caller", "provider", "provider"]);
    let stale = block_on(screen.call(Offer::Screen, "view", &[size]))
        .expect_err("the old screen belongs to an instance that is gone");
    assert_eq!(
        stale.message,
        "the plugin was started afresh for a plugin that uses it; reload to show it again"
    );
    assert_eq!(block_on(screen.resume()), Err(stale.clone()));
    assert_eq!(block_on(screen.requests()), Err(stale.clone()));
    assert_eq!(block_on(screen.show(true)), Err(stale));
    assert_eq!(screen.effects(), []);
}

#[test]
fn a_provider_that_cannot_start_rejects_the_call() {
    let fixture = fixture_with(
        "throw new Error(\"broken provider\");\n",
        Limits::default(),
        None,
    );
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(
        asked(&mut caller, "echo", &json!([1])),
        "rejected the provider provider failed: Error: broken provider"
    );
}

#[test]
fn every_caller_and_the_providers_own_screen_reach_one_instance() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(asked(&mut caller, "count", &json!([])), "1");
    let mut screen = start(&fixture.routed, &fixture.market.provider());
    assert_eq!(fixture.engine.started(), ["caller", "provider"]);
    assert!(screen.offered().provider);
    assert_eq!(block_on(screen.show(true)), Ok(()));
    assert_eq!(shown(&mut screen), "1");
    press(&mut screen, "k", &json!([]));
    assert_eq!(asked(&mut caller, "count", &json!([])), "3");
    assert_eq!(shown(&mut screen), "3");
    assert_eq!(block_on(screen.resume()), Ok(false));
}

#[test]
fn a_provider_screen_opened_after_it_answered_a_call_offers_its_view() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(asked(&mut caller, "count", &json!([])), "1");
    let screen = start(&fixture.routed, &fixture.market.provider());
    let offered = screen.offered();
    assert!(offered.provider);
    assert!(offered.screen);
}

#[test]
fn reloading_a_plugin_starts_its_providers_afresh_and_rejects_their_waiting_calls() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    let mut other = start(
        &fixture.routed,
        &fixture.market.caller("other", "elsewhere"),
    );
    assert_eq!(asked(&mut caller, "count", &json!([])), "1");
    assert_eq!(asked(&mut other, "hang", &json!([])), "none");
    let mut reloaded = block_on(
        fixture
            .routed
            .reload(&fixture.market.caller("tools", "caller")),
    )
    .expect("the caller reloads");
    assert_eq!(block_on(other.resume()), Ok(true));
    assert_eq!(
        shown(&mut other),
        "rejected the provider provider failed: it was started afresh because caller was reloaded"
    );
    assert_eq!(asked(&mut reloaded, "count", &json!([])), "1");
    assert_eq!(
        fixture.engine.started(),
        ["caller", "elsewhere", "provider", "caller", "provider"]
    );
    let stale =
        block_on(caller.call(Offer::Screen, "key", &[])).expect_err("the replaced caller is gone");
    assert_eq!(stale.cause, Cause::Exception);
}

#[test]
fn a_reload_that_fails_leaves_the_plugin_failed() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    fixture
        .market
        .write("caller.ts", "throw new Error(\"edited badly\");\n");
    let failure = block_on(
        fixture
            .routed
            .reload(&fixture.market.caller("tools", "caller")),
    )
    .err()
    .expect("the reload fails");
    assert_eq!(failure.message, "Error: edited badly");
    assert_eq!(block_on(caller.resume()), Err(failure));
    fixture.market.write("caller.ts", CALLER);
    let mut again = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(asked(&mut again, "count", &json!([])), "1");
}

#[test]
fn a_long_chain_of_calls_hands_back_and_finishes_on_the_next_wake() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    assert_eq!(asked(&mut caller, "chain", &json!([])), "none");
    assert_eq!(fixture.wakes.get(), 1);
    assert_eq!(block_on(caller.resume()), Ok(true));
    assert_eq!(shown(&mut caller), "\"done\"");
}

#[derive(Clone, Default)]
struct Recorded {
    out: Rc<RefCell<String>>,
    err: Rc<RefCell<String>>,
}

impl Streams for Recorded {
    fn out(&mut self, text: &str) {
        self.out.borrow_mut().push_str(text);
    }

    fn err(&mut self, text: &str) {
        self.err.borrow_mut().push_str(text);
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        self.out.borrow_mut().push_str(&request.to_string());
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

fn command(handle: &mut Handle<Counted>, named: &str) -> (Result<Ending, Failure>, Recorded) {
    let recorded = Recorded::default();
    let invocation = Invocation {
        args: vec![named.to_owned()],
        ..Invocation::default()
    };
    (
        handle.command(&invocation, Box::new(recorded.clone())),
        recorded,
    )
}

#[test]
fn a_headless_command_calls_providers_in_the_same_process() {
    let signal = Arc::new(Signal::default());
    let fixture = fixture_with(PROVIDER, Limits::default(), Some(signal));
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    let (ended, recorded) = command(&mut caller, "echo");
    assert_eq!(ended, Ok(Ending::Status(0)));
    assert_eq!(*recorded.out.borrow(), "\"from a command\"");
    let (ended, recorded) = command(&mut caller, "listed");
    assert_eq!(ended, Ok(Ending::Status(0)));
    assert_eq!(*recorded.out.borrow(), r#"["caller","provider"]"#);
    let (ended, recorded) = command(&mut caller, "print");
    assert_eq!(ended, Ok(Ending::Status(0)));
    assert_eq!(*recorded.out.borrow(), r#"{"columns":["a"]}"#);
    let (ended, recorded) = command(&mut caller, "fail");
    assert_eq!(ended, Ok(Ending::Status(1)));
    assert_eq!(*recorded.err.borrow(), "the provider says no");
}

#[test]
fn a_headless_command_without_a_way_to_wait_cannot_finish_a_call_that_never_settles() {
    let fixture = fixture();
    let mut caller = start(&fixture.routed, &fixture.market.caller("tools", "caller"));
    let (ended, _) = command(&mut caller, "hang");
    assert_eq!(
        ended.map_err(|failure| failure.message),
        Err(String::from(
            "the command did not finish: it awaits something that never settles"
        ))
    );
}

#[test]
fn a_dialog_the_caller_asks_for_still_reaches_its_session() {
    let fixture = fixture();
    fixture.market.write(
        "asker.ts",
        "const provider = tx.use<Record<string, () => Promise<unknown>>>(\"provider\");\ntx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: () => { void provider.count().then(() => tx.input({ message: \"Name\" })); } });\n",
    );
    let mut plugin = fixture.market.caller("tools", "asker");
    plugin.entry = Some(String::from("asker.ts"));
    let mut asker = start(&fixture.routed, &plugin);
    assert_eq!(block_on(asker.show(true)), Ok(()));
    let key = json!({ "key": "k", "ctrl": false, "alt": false, "shift": false, "meta": false });
    block_on(asker.call(Offer::Screen, "key", &[key])).expect("the key is handled");
    let requested = block_on(asker.requests()).expect("the requests are read");
    assert_eq!(
        requested
            .iter()
            .map(|request| request.member.as_str())
            .collect::<Vec<_>>(),
        ["input"]
    );
    let id = requested[0].id;
    assert_eq!(block_on(asker.settle(id, Settlement::Fulfil(None))), Ok(()));
}

fn registration(provides: bool, source: &str) -> Failure {
    let fixture = fixture();
    fixture.market.write("entry.ts", source);
    let plugin = Plugin {
        provides,
        ..fixture.market.plugin("tools", "entry", "entry.ts")
    };
    block_on(fixture.routed.start(&plugin))
        .err()
        .expect("the plugin fails")
}

#[test]
fn providing_must_match_the_declaration_and_happen_once_while_the_entry_evaluates() {
    let cases = [
        (
            true,
            "tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\n",
            "the plugin's manifest declares provides, but its entry module did not call tx.provide",
        ),
        (
            false,
            "tx.provide({ a: () => 1 });\n",
            "the plugin called tx.provide, but its manifest does not declare provides",
        ),
        (
            true,
            "tx.provide({ a: () => 1 });\ntx.provide({ b: () => 1 });\n",
            "Error: tx.provide was called more than once",
        ),
        (
            true,
            "tx.provide(1 as unknown as Provided);\n",
            "TypeError: tx.provide expects an object of functions",
        ),
        (
            true,
            "tx.provide([] as unknown as Provided);\n",
            "TypeError: tx.provide expects an object of functions",
        ),
        (
            true,
            "tx.provide({ a: 1 } as unknown as Provided);\n",
            "TypeError: tx.provide expects functions, but a is not a function",
        ),
        (
            true,
            "tx.use(1 as unknown as string);\n",
            "TypeError: tx.use expects a plugin name",
        ),
        (
            false,
            "tx.use(\"provider\");\n",
            "Error: tx.use is refused: the plugin's manifest does not declare that it uses \"provider\"",
        ),
    ];
    for (provides, source, expected) in cases {
        assert_eq!(registration(provides, source).message, expected, "{source}");
    }
}

#[test]
fn a_signal_raised_before_the_wait_is_not_lost() {
    let signal = Signal::default();
    signal.raise();
    signal.wait();
    let shared = Arc::new(Signal::default());
    let raiser = Arc::clone(&shared);
    let thread = std::thread::spawn(move || raiser.raise());
    shared.wait();
    thread.join().expect("the signal is raised");
}

#[test]
fn the_engine_behind_the_router_is_reachable() {
    let fixture = fixture();
    assert_eq!(fixture.routed.engine().started(), Vec::<String>::new());
    let cloned = fixture.routed.clone();
    let _ = start(&cloned, &fixture.market.provider());
    assert_eq!(fixture.engine.started(), ["provider"]);
}

fn screen(handle: &mut Handle<Counted>) -> String {
    let size: Value = serde_json::from_str(SIZE).expect("a size");
    match block_on(handle.call(Offer::Screen, "view", &[size])) {
        Ok(Reply::Value(value)) => value.to_string(),
        other => panic!("the view must return a description, not {other:?}"),
    }
}

#[test]
fn the_demonstration_wordcount_counts_through_words_and_is_greeted_by_name() {
    let fixture = fixture();
    fixture
        .market
        .write("words.ts", include_str!("../../../plugins/demo/words.ts"));
    fixture.market.write(
        "wordcount.ts",
        include_str!("../../../plugins/demo/wordcount.ts"),
    );
    let words = Plugin {
        provides: true,
        ..fixture.market.plugin("demo", "words", "words.ts")
    };
    let mut wordcount = fixture.market.plugin("demo", "wordcount", "wordcount.ts");
    wordcount.grant.uses = vec![String::from("words")];
    wordcount
        .uses
        .insert(String::from("words"), Arc::new(words));
    let mut handle = start(&fixture.routed, &wordcount);
    assert_eq!(block_on(handle.requests()), Ok(Vec::new()));
    assert!(screen(&mut handle).contains("words answers wordcount of marketplace demo"));
    for typed in ["a", " ", "b"] {
        let key = json!({ "key": typed, "char": typed, "ctrl": false, "alt": false, "shift": false, "meta": false });
        block_on(handle.call(Offer::Screen, "key", &[key])).expect("the key is handled");
        assert_eq!(block_on(handle.requests()), Ok(Vec::new()));
    }
    assert!(screen(&mut handle).contains("2 words"));
}
