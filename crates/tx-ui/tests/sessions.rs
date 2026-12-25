use std::{
    cell::RefCell,
    collections::VecDeque,
    fs, future,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Cause, Desktop, DesktopIsolate, Effect, Engine, Failure, Grant, HostRequest, Identity, Isolate,
    Limits, Offer, Offered, Plugin, PluginInfo, Reply, Settlement, block_on,
};
use tx_ui::{
    Approval, Arrival, Clock, Directory, Fingerprint, First, Home, Inbox, KEYS, Launch, Message,
    Modifier, Modifiers, Opening, Press, Reserved, Sessions, Size, Source, Start, Steady, Update,
    Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 6,
};

const COUNTER: &str = "let count = 0;\nlet opened = \"\";\ntx.mount({\n  view: (size: Size) => ({ type: \"text\", text: `NAME ${count} ${opened} ${size.columns}x${size.rows}` }),\n  key: () => { count += 1; },\n  open: (args: readonly string[]) => { opened = args.join(\",\"); },\n});\ntx.command(() => { count += 10; });\n";

fn arrival(run: u64) -> Arrival {
    Arrival {
        run,
        source: Fingerprint::of(&Source::Asset(String::from("a.png"))),
        size: None,
    }
}

struct Market(TempDir);

impl Market {
    fn new() -> Self {
        let market = Self(tempfile::tempdir().expect("a temporary directory"));
        for name in ["home", "board", "notes"] {
            market.write(name, &COUNTER.replace("NAME", name));
        }
        market.write("tool", "tx.command(() => 0);\n");
        market
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, name: &str, source: &str) {
        fs::write(self.root().join(format!("{name}.ts")), source).expect("the entry is written");
    }

    fn launch(&self, name: &str, args: &[&str]) -> Launch {
        Launch {
            plugin: Plugin {
                marketplace: self.root().to_path_buf(),
                entry: Some(format!("{name}.ts")),
                grant: tx_plugin::Grant::default(),
                ..Plugin::default()
            },
            name: name.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }
}

#[derive(Clone)]
struct Listed {
    root: PathBuf,
    approved: Rc<RefCell<Vec<String>>>,
    grants: Rc<RefCell<Vec<(String, Grant)>>>,
}

impl Listed {
    fn of(market: &Market) -> Self {
        Self {
            root: market.root().to_path_buf(),
            approved: Rc::default(),
            grants: Rc::default(),
        }
    }

    fn launch(&self, name: &str) -> Launch {
        let grant = self
            .grants
            .borrow()
            .iter()
            .find(|(granted, _)| granted == name)
            .map_or_else(Grant::default, |(_, grant)| grant.clone());
        Launch {
            plugin: Plugin {
                marketplace: self.root.clone(),
                entry: Some(format!("{name}.ts")),
                grant,
                ..Plugin::default()
            },
            name: name.to_owned(),
            args: Vec::new(),
        }
    }
}

impl Directory for Listed {
    fn open(&self, name: &str) -> Opening {
        if name == "missing" {
            return tx_ui::refusal(name, "no plugin is named missing");
        }
        if name.starts_with("gated") && !self.approved.borrow().iter().any(|known| known == name) {
            return Opening::Approval(Approval {
                name: name.to_owned(),
                marketplace: String::from("market"),
                text: vec![String::from(
                    "Marketplace market declares access that needs your approval:",
                )],
                request: json!({ "plugin": name }),
                args: Vec::new(),
            });
        }
        Opening::Launch(self.launch(name))
    }

    fn approve(&self, approval: &Approval) -> Result<(), String> {
        if approval.name == "gated-broken" {
            return Err(String::from("the approval could not be recorded"));
        }
        self.approved.borrow_mut().push(approval.name.clone());
        Ok(())
    }
}

fn engine() -> Desktop {
    Desktop::new("3.0.0-test", Limits::default())
}

fn start_with(
    directory: &Listed,
    home: Home,
    first: First<<Desktop as tx_plugin::Engine>::Isolate>,
) -> Sessions<Desktop> {
    block_on(Sessions::start(
        engine(),
        Start {
            home,
            first,
            driven: false,
        },
        Rc::new(Steady::started()),
        Box::new(directory.clone()),
        SIZE,
    ))
}

fn start(home: Home, first: First<<Desktop as tx_plugin::Engine>::Isolate>) -> Sessions<Desktop> {
    let directory = Listed {
        root: std::env::temp_dir(),
        approved: Rc::default(),
        grants: Rc::default(),
    };
    start_with(&directory, home, first)
}

fn shown<E: Engine + Clone>(sessions: &Sessions<E>) -> String {
    sessions.frame().text().join("\n").trim_end().to_owned()
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a key the table knows")
}

#[test]
fn the_application_opens_on_the_home_claim_and_returns_to_it_as_it_was_left() {
    let market = Market::new();
    let mut sessions = start(Home::Claimed(market.launch("home", &[])), First::Home);
    assert_eq!(shown(&sessions), "home 0  60x6");
    assert_eq!(sessions.plugin(), Some(&market.launch("home", &[]).plugin));
    block_on(sessions.press(&key("a")));
    block_on(sessions.open(market.launch("board", &[])));
    assert_eq!(shown(&sessions), "board 0  60x6");
    block_on(sessions.press(&key("a")));
    block_on(sessions.press(&key("b")));
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    assert_eq!(shown(&sessions), "home 1  60x6");
    block_on(sessions.open(market.launch("board", &["ignored"])));
    assert_eq!(shown(&sessions), "board 2  60x6");
}

#[test]
fn reserved_keys_never_reach_the_plugin_on_screen() {
    let market = Market::new();
    let mut sessions = start(
        Home::Claimed(market.launch("home", &[])),
        First::Plugin(market.launch("board", &["sprint-12"])),
    );
    assert_eq!(shown(&sessions), "board 0 sprint-12 60x6");
    for reserved in ["f9", "f10"] {
        block_on(sessions.open(market.launch("board", &[])));
        block_on(sessions.press(&key(reserved)));
    }
    block_on(sessions.press(&Press::Reserved(Reserved::Quit)));
    let copy = Modifiers::default()
        .with(Modifier::Ctrl, true)
        .with(Modifier::Shift, true);
    block_on(sessions.press(&press("c", None, copy).expect("a key the table knows")));
    block_on(sessions.open(market.launch("board", &[])));
    assert_eq!(shown(&sessions), "board 0 sprint-12 60x6");
}

#[test]
fn reloading_restarts_only_the_plugin_on_screen() {
    let market = Market::new();
    let mut sessions = start_with(
        &Listed::of(&market),
        Home::Claimed(market.launch("home", &[])),
        First::Plugin(market.launch("board", &["first"])),
    );
    block_on(sessions.press(&key("a")));
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    block_on(sessions.press(&key("a")));
    block_on(sessions.open(market.launch("board", &[])));
    market.write("board", &COUNTER.replace("NAME", "edited"));
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "edited 0 first 60x6");
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    assert_eq!(shown(&sessions), "home 1  60x6");
}

#[test]
fn a_failed_plugin_has_no_run_so_the_shell_lets_go_of_what_it_kept_for_it() {
    let market = Market::new();
    market.write(
        "broken",
        "tx.mount({ view: () => ({ type: \"text\", text: \"fine\" }), key: () => { throw new Error(\"broke\"); } });\n",
    );
    let mut sessions = start_with(
        &Listed::of(&market),
        Home::Unclaimed,
        First::Plugin(market.launch("broken", &[])),
    );
    let run = sessions.run().expect("the plugin runs");
    block_on(sessions.press(&key("a")));
    assert_eq!(sessions.run(), None);
    assert!(sessions.plugin().is_some());
    block_on(sessions.press(&key("f8")));
    assert!(sessions.run().is_some_and(|reloaded| reloaded != run));
}

#[test]
fn a_running_plugin_is_adopted_with_its_state_and_its_arguments() {
    let market = Market::new();
    let mut isolate = engine()
        .start(&market.launch("board", &[]).plugin)
        .expect("the plugin starts");
    isolate
        .call(Offer::Command, "", &[json!({})])
        .expect("the command runs");
    let mut sessions = start_with(
        &Listed::of(&market),
        Home::Unclaimed,
        First::Running {
            launch: market.launch("board", &["sprint-12"]),
            isolate,
        },
    );
    assert_eq!(shown(&sessions), "board 10 sprint-12 60x6");
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "board 0 sprint-12 60x6");
}

#[test]
fn the_screen_a_command_handed_over_to_shows_its_dialogs() {
    let market = Market::new();
    market.write(
        "asker",
        "tx.mount({ view: () => ({ type: \"text\", text: \"asker\" }), key: () => { void tx.input({ message: \"Branch name\" }); } });\ntx.command(() => 0);\n",
    );
    let mut isolate = engine()
        .start(&market.launch("asker", &[]).plugin)
        .expect("the plugin starts");
    isolate
        .call(Offer::Command, "", &[json!({})])
        .expect("the command runs");
    let mut sessions = start(
        Home::Unclaimed,
        First::Running {
            launch: market.launch("asker", &[]),
            isolate,
        },
    );
    block_on(sessions.press(&key("a")));
    assert!(
        shown(&sessions).contains("Branch name"),
        "{}",
        shown(&sessions)
    );
}

#[test]
fn with_no_claim_the_home_screen_is_the_host_s_notice() {
    let market = Market::new();
    let mut sessions = start(Home::Unclaimed, First::Home);
    let notice = [
        "tx: no plugin claims the home screen",
        "Run tx <plugin> [arguments] to open a plugin by name.",
        "Run tx marketplace add fx/tx to install a launcher.",
        "",
        KEYS,
    ];
    assert_eq!(shown(&sessions), notice.join("\n"));
    assert_eq!(sessions.plugin(), None);
    for pressed in [key("a"), key("f8"), key("f9")] {
        block_on(sessions.press(&pressed));
    }
    block_on(sessions.image_arrived(&arrival(0)));
    assert_eq!(shown(&sessions), notice.join("\n"));
    block_on(sessions.resize(Size {
        columns: 14,
        rows: 2,
    }));
    assert_eq!(sessions.frame().size().columns, 14);
    block_on(sessions.open(market.launch("notes", &[])));
    assert_eq!(shown(&sessions), "notes 0  14x2");
    block_on(sessions.resize(SIZE));
    let run = sessions.run().expect("notes runs");
    block_on(sessions.image_arrived(&arrival(run)));
    assert_eq!(shown(&sessions), "notes 0  60x6");
    block_on(sessions.press(&key("f9")));
    assert_eq!(shown(&sessions), notice.join("\n"));
}

fn refusal(message: &str) -> Failure {
    Failure {
        cause: Cause::Load,
        message: message.to_owned(),
        position: None,
    }
}

#[test]
fn a_refused_home_claim_or_plugin_is_shown_as_a_diagnostic() {
    let mut sessions = start(
        Home::Refused {
            name: String::from("launcher"),
            failure: refusal("plugin launcher is withheld"),
        },
        First::Refused {
            name: String::from("nosuch"),
            failure: refusal("unknown plugin \"nosuch\""),
        },
    );
    assert_eq!(
        shown(&sessions),
        ["nosuch failed", "unknown plugin \"nosuch\"", "", KEYS].join("\n")
    );
    block_on(sessions.press(&key("f9")));
    assert_eq!(
        shown(&sessions),
        ["launcher failed", "plugin launcher is withheld", "", KEYS].join("\n")
    );
}

#[test]
fn a_home_claim_that_offers_no_screen_is_its_own_diagnostic() {
    let market = Market::new();
    let sessions = start(Home::Claimed(market.launch("tool", &[])), First::Home);
    assert_eq!(
        shown(&sessions),
        [
            "tool failed",
            "Error: the plugin offers no screen",
            "",
            KEYS
        ]
        .join("\n")
    );
}

type Taps = Rc<RefCell<Vec<Rc<RefCell<DesktopIsolate>>>>>;

#[derive(Clone, Default)]
struct Tapped {
    taps: Taps,
}

struct Tap(Rc<RefCell<DesktopIsolate>>);

impl Engine for Tapped {
    type Isolate = Tap;

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Tap, Failure>> {
        let started = engine().start(plugin).map(|isolate| {
            let shared = Rc::new(RefCell::new(isolate));
            self.taps.borrow_mut().push(Rc::clone(&shared));
            Tap(shared)
        });
        future::ready(started)
    }
}

impl Isolate for Tap {
    fn offered(&self) -> Offered {
        Isolate::offered(&*self.0.borrow())
    }

    fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> impl Future<Output = Result<Reply, Failure>> {
        future::ready(self.0.borrow_mut().call(offer, member, arguments))
    }

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
        future::ready(self.0.borrow_mut().requests())
    }

    fn settle(
        &mut self,
        id: u64,
        settlement: Settlement,
    ) -> impl Future<Output = Result<(), Failure>> {
        future::ready(self.0.borrow_mut().settle(id, settlement))
    }

    fn show(&mut self, shown: bool) -> impl Future<Output = Result<(), Failure>> {
        future::ready(self.0.borrow_mut().show(shown))
    }

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
        future::ready(self.0.borrow_mut().resume())
    }

    fn effects(&mut self) -> Vec<Effect> {
        Isolate::effects(&mut *self.0.borrow_mut())
    }
}

const ASKER: &str = "let seen = \"none\";\ntx.mount({\n  view: () => ({ type: \"text\", text: seen }),\n  key: (key: Key) => {\n    if (key.key === \"x\") { throw new Error(\"broke while hidden\"); }\n    tx.input({ message: \"Branch name\" }).then((typed) => { seen = `typed ${typed}`; }, (error: unknown) => { seen = error instanceof Error ? error.message : \"?\"; });\n  },\n});\n";

fn hidden(isolate: &Rc<RefCell<DesktopIsolate>>, name: &str) -> Result<Value, Failure> {
    let key = json!({ "key": name, "ctrl": false, "alt": false, "shift": false, "meta": false });
    let mut isolate = isolate.borrow_mut();
    isolate.call(Offer::Screen, "key", &[key])?;
    match isolate.call(
        Offer::Screen,
        "view",
        &[json!({ "columns": 60, "rows": 6 })],
    )? {
        Reply::Value(value) => Ok(value["text"].clone()),
        Reply::Unchanged | Reply::Waiting => Ok(Value::Null),
    }
}

#[test]
fn a_session_left_for_another_is_not_shown_until_it_is_selected_again() {
    let market = Market::new();
    market.write("asker", ASKER);
    let tapped = Tapped::default();
    let mut sessions = block_on(Sessions::start(
        tapped.clone(),
        Start {
            driven: false,
            home: Home::Claimed(market.launch("home", &[])),
            first: First::Plugin(market.launch("asker", &[])),
        },
        Rc::new(Steady::started()),
        Box::new(Listed::of(&market)),
        SIZE,
    ));
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    assert!(shown(&sessions).starts_with("home"), "{}", shown(&sessions));
    let asker = Rc::clone(&tapped.taps.borrow()[0]);
    assert_eq!(
        hidden(&asker, "a"),
        Ok(json!(
            "tx.input is refused: the plugin's screen is not being shown"
        ))
    );
    block_on(sessions.open(market.launch("asker", &[])));
    block_on(sessions.press(&key("a")));
    assert!(
        shown(&sessions).contains("Branch name"),
        "{}",
        shown(&sessions)
    );
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    assert!(
        hidden(&asker, "x").is_err(),
        "a plugin that throws while hidden fails"
    );
    block_on(sessions.open(market.launch("asker", &[])));
    assert!(
        shown(&sessions).contains("broke while hidden"),
        "{}",
        shown(&sessions)
    );
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    assert!(shown(&sessions).starts_with("home"), "{}", shown(&sessions));
}

const OPENER: &str = "let shown = \"opener\";\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: (key: { key: string }) => {\n    const opened: Record<string, string> = { o: \"board\", g: \"gated\", m: \"missing\", b: \"gated-broken\", h: \"gated-two\" };\n    if (key.key === \"c\") tx.clipboard.write(\"copied\");\n    if (opened[key.key] !== undefined) tx.plugins.open(opened[key.key]);\n    if (key.key === \"l\") return tx.plugins.list().then((listed) => { shown = `listed ${listed.length}`; });\n    if (key.key === \"x\") return tx.plugins.list().then(() => { throw new Error(\"listing refused\"); });\n  },\n});\n";

fn names() -> Vec<PluginInfo> {
    ["board", "gated", "missing", "gated-broken", "gated-two"]
        .into_iter()
        .map(|name| PluginInfo {
            name: name.to_owned(),
            marketplace: String::from("market"),
            description: None,
            entry: true,
        })
        .collect()
}

fn windowed<I>(first: First<I>) -> Start<I> {
    Start {
        home: Home::Unclaimed,
        first,
        driven: false,
    }
}

#[test]
fn a_plugin_on_screen_writes_the_clipboard_and_opens_plugins_through_the_shell() {
    let market = Market::new();
    market.write("opener", OPENER);
    market.write("gated", &COUNTER.replace("NAME", "gated"));
    let directory = Listed::of(&market);
    directory.grants.borrow_mut().push((
        String::from("opener"),
        Grant {
            clipboard: true,
            plugins: true,
            ..Grant::default()
        },
    ));
    let (wake, woken) = mpsc::channel();
    let engine = engine().serving(
        Some(Arc::new(move || {
            let _ = wake.send(());
        })),
        Arc::new(names),
    );
    let mut sessions = block_on(Sessions::start(
        engine,
        windowed(First::Plugin(directory.launch("opener"))),
        Rc::new(Steady::started()),
        Box::new(directory.clone()),
        SIZE,
    ));
    let opener = directory.launch("opener");
    block_on(sessions.press(&key("c")));
    assert_eq!(sessions.clipboard(), Some(String::from("copied")));
    assert_eq!(sessions.clipboard(), None);
    block_on(sessions.press(&key("l")));
    assert_eq!(shown(&sessions), "opener");
    woken.recv().expect("the listing completes");
    block_on(sessions.wake());
    block_on(sessions.describe());
    assert_eq!(shown(&sessions), "listed 5");
    block_on(sessions.wake());
    block_on(sessions.press(&key("o")));
    assert_eq!(shown(&sessions), "board 0  60x6");
    block_on(sessions.open(opener.clone()));
    block_on(sessions.press(&key("g")));
    let approval = [
        "gated needs your approval",
        "Marketplace market declares access that needs your approval:",
        "",
        "Press y to approve what is shown, or F9 to go home without a",
        "pproving.",
        KEYS,
    ]
    .join("\n");
    assert_eq!(shown(&sessions), approval);
    assert_eq!(sessions.plugin(), None);
    block_on(sessions.press(&key("n")));
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), approval);
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), "gated 0  60x6");
    block_on(sessions.open(opener.clone()));
    block_on(sessions.press(&key("m")));
    assert_eq!(
        shown(&sessions),
        ["missing failed", "no plugin is named missing", "", KEYS].join("\n")
    );
    block_on(sessions.press(&key("f8")));
    block_on(sessions.open(opener.clone()));
    block_on(sessions.press(&key("b")));
    block_on(sessions.press(&key("y")));
    assert_eq!(
        shown(&sessions),
        [
            "gated-broken failed",
            "the approval could not be recorded",
            "",
            KEYS
        ]
        .join("\n")
    );
    block_on(sessions.open(opener.clone()));
    block_on(sessions.press(&key("h")));
    directory
        .approved
        .borrow_mut()
        .push(String::from("gated-two"));
    market.write("gated-two", &COUNTER.replace("NAME", "two"));
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "two 0  60x6");
    block_on(sessions.open(opener));
    block_on(sessions.press(&key("x")));
    woken.recv().expect("the listing completes");
    block_on(sessions.wake());
    block_on(sessions.describe());
    assert!(
        shown(&sessions).starts_with("opener failed"),
        "{}",
        shown(&sessions)
    );
    block_on(sessions.press(&key("c")));
    block_on(sessions.wake());
    block_on(sessions.describe());
    assert_eq!(sessions.clipboard(), None);
}

#[test]
fn an_approval_is_shown_first_or_for_the_home_claim() {
    let market = Market::new();
    market.write("gated-home", &COUNTER.replace("NAME", "claimed"));
    let directory = Listed::of(&market);
    let Opening::Approval(approval) = directory.open("gated-home") else {
        panic!("the claim is withheld");
    };
    let mut sessions = start_with(
        &directory,
        Home::Approval(approval.clone()),
        First::Approval(approval),
    );
    assert!(shown(&sessions).starts_with("gated-home needs your approval"));
    block_on(sessions.press(&key("f9")));
    assert!(shown(&sessions).starts_with("gated-home needs your approval"));
    block_on(sessions.resize(Size {
        columns: 60,
        rows: 4,
    }));
    assert_eq!(
        shown(&sessions),
        [
            "gated-home needs your approval",
            "The request does not fit: enlarge the window to read all of",
            "it before approving, or press F9 to go home.",
            KEYS,
        ]
        .join("\n")
    );
    block_on(sessions.press(&key("y")));
    assert!(directory.approved.borrow().is_empty());
    block_on(sessions.resize(SIZE));
    block_on(
        sessions.press(
            &press("y", None, Modifiers::default().with(Modifier::Ctrl, true)).expect("a key"),
        ),
    );
    assert!(directory.approved.borrow().is_empty());
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), "claimed 0  60x6");
    block_on(sessions.press(&key("f9")));
    assert_eq!(shown(&sessions), "claimed 0  60x6");
    market.write("missing", "");
    block_on(sessions.open(directory.launch("missing")));
    block_on(sessions.press(&key("f8")));
    assert_eq!(
        shown(&sessions),
        ["missing failed", "no plugin is named missing", "", KEYS].join("\n")
    );
}

const WATCHER: &str = "let views = 0;\nlet state = \"idle\";\ntx.mount({\n  view: (size: Size) => { views += 1; return { type: \"text\", text: `views ${views} ${state} ${size.columns}` }; },\n  key: (key: { key: string }) => {\n    if (key.key === \"l\") return tx.plugins.list().then((listed) => { state = `listed ${listed.length}`; });\n  },\n});\n";

#[test]
fn a_session_left_for_the_home_screen_takes_its_completions_but_is_not_asked_for_a_view() {
    let market = Market::new();
    market.write("watcher", WATCHER);
    market.write("home", &COUNTER.replace("NAME", "home"));
    let directory = Listed::of(&market);
    directory.grants.borrow_mut().push((
        String::from("watcher"),
        Grant {
            plugins: true,
            ..Grant::default()
        },
    ));
    let (wake, woken) = mpsc::channel();
    let engine = engine().serving(
        Some(Arc::new(move || {
            let _ = wake.send(());
        })),
        Arc::new(names),
    );
    let mut sessions = block_on(Sessions::start(
        engine,
        Start {
            driven: false,
            home: Home::Claimed(directory.launch("home")),
            first: First::Plugin(directory.launch("watcher")),
        },
        Rc::new(Steady::started()),
        Box::new(directory.clone()),
        SIZE,
    ));
    assert_eq!(shown(&sessions), "views 1 idle 60");
    block_on(sessions.press(&key("l")));
    assert_eq!(shown(&sessions), "views 2 idle 60");
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    assert!(shown(&sessions).starts_with("home"), "{}", shown(&sessions));
    woken.recv().expect("the listing completes");
    block_on(sessions.wake());
    block_on(sessions.describe());
    block_on(sessions.resize(Size {
        columns: 50,
        rows: 6,
    }));
    assert!(shown(&sessions).starts_with("home"), "{}", shown(&sessions));
    block_on(sessions.open(directory.launch("watcher")));
    assert_eq!(shown(&sessions), "views 3 listed 5 50");
}

#[test]
fn a_kept_plugin_reloaded_from_its_approval_screen_is_shown_and_drawn_once() {
    let market = Market::new();
    let viewer = |label: &str| {
        format!(
            "let views = 0;\ntx.mount({{ view: (size: Size) => {{ views += 1; return {{ type: \"text\", text: `{label} views ${{views}} ${{size.columns}}` }}; }} }});\n"
        )
    };
    market.write("gated-viewer", &viewer("first"));
    let directory = Listed::of(&market);
    directory
        .approved
        .borrow_mut()
        .push(String::from("gated-viewer"));
    let mut sessions = start_with(
        &directory,
        Home::Unclaimed,
        First::Plugin(directory.launch("gated-viewer")),
    );
    assert_eq!(shown(&sessions), "first views 1 60");
    directory.approved.borrow_mut().clear();
    block_on(sessions.press(&key("f8")));
    assert!(
        shown(&sessions).starts_with("gated-viewer needs your approval"),
        "{}",
        shown(&sessions)
    );
    directory
        .approved
        .borrow_mut()
        .push(String::from("gated-viewer"));
    market.write("gated-viewer", &viewer("fresh"));
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "fresh views 1 60");
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "fresh views 1 60");
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    block_on(sessions.open(directory.launch("gated-viewer")));
    assert_eq!(shown(&sessions), "fresh views 2 60");
}

#[test]
fn nothing_is_pasted_into_the_approval_screen_or_reaches_the_plugin_approved_after_it() {
    let market = Market::new();
    market.write(
        "gated",
        "let pasted = \"none\";\ntx.mount({\n  view: () => ({ type: \"text\", text: `pasted ${pasted}` }),\n  paste: (text: string) => { pasted = text; },\n});\n",
    );
    let directory = Listed::of(&market);
    let Opening::Approval(approval) = directory.open("gated") else {
        panic!("the plugin is withheld");
    };
    let mut sessions = start_with(&directory, Home::Unclaimed, First::Approval(approval));
    let ctrl_v = press(
        "v",
        Some("v"),
        Modifiers::default().with(Modifier::Ctrl, true),
    )
    .expect("a key the table knows");
    block_on(sessions.press(&ctrl_v));
    block_on(sessions.press(&tx_ui::pasted(ctrl_v, || Some(String::from("y")))));
    block_on(sessions.press(&Press::Paste(String::from("y"))));
    assert!(directory.approved.borrow().is_empty());
    assert!(shown(&sessions).starts_with("gated needs your approval"));
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), "pasted none");
    block_on(sessions.press(&Press::Paste(String::from("ab"))));
    assert_eq!(shown(&sessions), "pasted ab");
}

#[test]
fn a_plugin_without_an_entry_opens_as_its_diagnostic_until_a_reload_finds_one() {
    let market = Market::new();
    let mut launch = market.launch("board", &[]);
    launch.plugin.entry = None;
    launch.plugin.identity = Identity {
        marketplace: String::from("market"),
        plugin: String::from("board"),
    };
    let mut sessions = start_with(&Listed::of(&market), Home::Unclaimed, First::Plugin(launch));
    let screen = shown(&sessions).replace('\n', "");
    assert!(
        screen.contains("board has no screen or command: it declares only a browser module"),
        "{screen}"
    );
    assert_eq!(sessions.run(), None);
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "board 0  60x6");
}

#[test]
fn the_home_screen_stays_the_plugin_startup_found_when_another_takes_its_name() {
    let market = Market::new();
    let other = Market::new();
    other.write("home", &COUNTER.replace("NAME", "other"));
    for (lost, wanted) in [(false, "home 0  60x6"), (true, "home failed")] {
        let mut sessions = start_with(
            &Listed::of(&other),
            Home::Claimed(market.launch("home", &[])),
            First::Plugin(market.launch("board", &[])),
        );
        if lost {
            fs::remove_file(market.root().join("home.ts")).expect("the entry is removed");
        }
        block_on(sessions.press(&key("f9")));
        let screen = shown(&sessions);
        assert!(screen.starts_with(wanted), "{screen}");
    }
}

#[test]
fn a_plugin_withheld_on_a_reload_starts_afresh_with_its_arguments_once_approved() {
    let market = Market::new();
    market.write("gated", &COUNTER.replace("NAME", "gated"));
    let directory = Listed::of(&market);
    directory.approved.borrow_mut().push(String::from("gated"));
    let mut sessions = start_with(
        &directory,
        Home::Unclaimed,
        First::Plugin(market.launch("gated", &["open", "", "a b"])),
    );
    block_on(sessions.press(&key("a")));
    assert_eq!(shown(&sessions), "gated 1 open,,a b 60x6");
    directory.approved.borrow_mut().clear();
    market.write("gated", &COUNTER.replace("NAME", "edited"));
    for _ in 0..2 {
        block_on(sessions.press(&key("f8")));
        assert!(shown(&sessions).starts_with("gated needs your approval"));
    }
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), "edited 0 open,,a b 60x6");
}

#[test]
fn a_plugin_started_afresh_once_approved_may_ask_from_open() {
    let market = Market::new();
    market.write(
        "gated",
        "let said = \"asked\";\ntx.mount({\n  view: () => ({ type: \"text\", text: said }),\n  open: () => { tx.input({ message: \"a name\" }).then((name) => { said = `given ${name}`; }, (error: unknown) => { said = String(error); }); },\n});\n",
    );
    let directory = Listed::of(&market);
    directory.approved.borrow_mut().push(String::from("gated"));
    let first = First::Plugin(market.launch("gated", &["open"]));
    let mut sessions = start_with(&directory, Home::Unclaimed, first);
    let asked = shown(&sessions);
    assert!(asked.contains("a name"), "{asked}");
    directory.approved.borrow_mut().clear();
    block_on(sessions.press(&key("f8")));
    assert!(shown(&sessions).starts_with("gated needs your approval"));
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), asked);
    block_on(sessions.press(&key("enter")));
    assert_eq!(shown(&sessions), "given");
}

const OPENED: &str = "let opens = 0;\nlet given = \"nothing\";\nlet keys = 0;\ntx.mount({\n  view: () => ({ type: \"text\", text: `opens ${opens} ${given} keys ${keys}` }),\n  key: () => { keys += 1; },\n  open: (args: readonly string[]) => { opens += 1; given = JSON.stringify(args); },\n});\n";

fn opening_from(
    market: &Market,
    directory: &Listed,
    first: First<<Desktop as tx_plugin::Engine>::Isolate>,
) -> Sessions<Desktop> {
    market.write("opener", OPENER);
    market.write("board", OPENED);
    market.write("gated", OPENED);
    directory.grants.borrow_mut().push((
        String::from("opener"),
        Grant {
            plugins: true,
            ..Grant::default()
        },
    ));
    let listed = engine().serving(None, Arc::new(names));
    block_on(Sessions::start(
        listed,
        Start {
            home: Home::Claimed(directory.launch("opener")),
            first,
            driven: false,
        },
        Rc::new(Steady::started()),
        Box::new(directory.clone()),
        SIZE,
    ))
}

#[test]
fn an_approved_plugin_opens_with_the_arguments_its_request_carried() {
    for approved_elsewhere in [false, true] {
        let market = Market::new();
        let directory = Listed::of(&market);
        let request = directory
            .open("gated")
            .with(vec![String::from("open"), String::new()]);
        let Opening::Approval(approval) = request else {
            panic!("the plugin is withheld");
        };
        let mut sessions = opening_from(&market, &directory, First::Approval(approval));
        block_on(sessions.press(&key("f8")));
        assert!(shown(&sessions).starts_with("gated needs your approval"));
        if approved_elsewhere {
            directory.approved.borrow_mut().push(String::from("gated"));
            block_on(sessions.press(&key("f8")));
        } else {
            block_on(sessions.press(&key("y")));
        }
        assert_eq!(shown(&sessions), "opens 1 [\"open\",\"\"] keys 0");
        block_on(sessions.press(&key("a")));
        block_on(sessions.press(&key("f8")));
        assert_eq!(shown(&sessions), "opens 1 [\"open\",\"\"] keys 0");
    }
}

#[test]
fn returning_to_a_screen_opened_with_arguments_shows_it_as_it_was_left() {
    let market = Market::new();
    let directory = Listed::of(&market);
    let first = First::Plugin(market.launch("board", &["sprint-12"]));
    let mut sessions = opening_from(&market, &directory, first);
    block_on(sessions.press(&key("a")));
    let left = "opens 1 [\"sprint-12\"] keys 1";
    assert_eq!(shown(&sessions), left);
    block_on(sessions.press(&key("f9")));
    assert_eq!(shown(&sessions), "opener");
    block_on(sessions.press(&key("o")));
    assert_eq!(shown(&sessions), left);
}

#[test]
fn a_plugin_first_opened_from_a_launcher_gets_no_arguments() {
    let market = Market::new();
    let directory = Listed::of(&market);
    let request = directory.open("gated").with(vec![String::from("open")]);
    let Opening::Approval(approval) = request else {
        panic!("the plugin is withheld");
    };
    let mut sessions = opening_from(&market, &directory, First::Approval(approval));
    block_on(sessions.press(&key("f9")));
    block_on(sessions.press(&key("o")));
    assert_eq!(shown(&sessions), "opens 0 nothing keys 0");
    block_on(sessions.press(&key("f9")));
    block_on(sessions.press(&key("g")));
    assert!(shown(&sessions).starts_with("gated needs your approval"));
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), "opens 0 nothing keys 0");
}

#[test]
fn a_home_claim_withheld_on_a_reload_is_not_returned_to_before_it_is_approved() {
    let market = Market::new();
    market.write("gated", &COUNTER.replace("NAME", "gated"));
    let directory = Listed::of(&market);
    directory.approved.borrow_mut().push(String::from("gated"));
    let home = Home::Claimed(directory.launch("gated"));
    let mut sessions = start_with(&directory, home, First::Home);
    assert_eq!(shown(&sessions), "gated 0  60x6");
    directory.approved.borrow_mut().clear();
    market.write("gated", &COUNTER.replace("NAME", "edited"));
    for reserved in ["f8", "f9"] {
        block_on(sessions.press(&key(reserved)));
        assert!(shown(&sessions).starts_with("gated needs your approval"));
    }
    block_on(sessions.press(&key("y")));
    assert_eq!(shown(&sessions), "edited 0  60x6");
    block_on(sessions.press(&key("a")));
    block_on(sessions.press(&key("f9")));
    assert_eq!(shown(&sessions), "edited 1  60x6");
}

#[test]
fn reloading_a_request_approved_meanwhile_shows_a_plugin_still_running_as_it_was_left() {
    let market = Market::new();
    let directory = Listed::of(&market);
    directory.approved.borrow_mut().push(String::from("gated"));
    let first = First::Plugin(market.launch("gated", &["open"]));
    let mut sessions = opening_from(&market, &directory, first);
    block_on(sessions.press(&key("a")));
    let left = "opens 1 [\"open\"] keys 1";
    assert_eq!(shown(&sessions), left);
    directory.approved.borrow_mut().clear();
    block_on(sessions.press(&key("f9")));
    block_on(sessions.press(&key("g")));
    assert!(shown(&sessions).starts_with("gated needs your approval"));
    directory.approved.borrow_mut().push(String::from("gated"));
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), left);
    block_on(sessions.press(&key("f8")));
    assert_eq!(shown(&sessions), "opens 1 [\"open\"] keys 0");
}

#[derive(Clone, Default)]
struct Manual(Arc<AtomicU64>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

struct Scripted {
    waited: VecDeque<Waited>,
    clock: Manual,
}

impl Inbox for Scripted {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let next = self.waited.pop_front().unwrap_or(Waited::Closed);
        if next == Waited::Timeout {
            self.clock.0.fetch_add(1000, Ordering::SeqCst);
        }
        Box::pin(future::ready(next))
    }
}

const SUBMITTING: &str = r#"tx.mount({
  view: () => (NODE),
  event: (event: NodeEvent) => {
    if (event.type === "submit") {
      tx.clipboard.write("copied");
      tx.browse("https://example.com/");
      tx.plugins.open("board");
    }
  },
});
"#;

fn submitted(node: &str, waited: Vec<Waited>) -> Vec<Update> {
    let market = Market::new();
    market.write("submitting", &SUBMITTING.replace("NODE", node));
    let directory = Listed::of(&market);
    directory.grants.borrow_mut().push((
        String::from("submitting"),
        Grant {
            clipboard: true,
            browse: true,
            plugins: true,
            ..Grant::default()
        },
    ));
    let clock = Manual::default();
    let sessions = block_on(Sessions::start(
        engine()
            .serving(None, Arc::new(names))
            .timing(Arc::new(clock.clone())),
        windowed(First::Plugin(directory.launch("submitting"))),
        Rc::new(clock.clone()),
        Box::new(directory),
        SIZE,
    ));
    let mut inbox = Scripted {
        waited: VecDeque::from(waited),
        clock,
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    updates
}

fn taken(updates: &[Update]) -> (String, Vec<String>, Vec<String>) {
    let last = updates.last().expect("an update");
    (
        last.frame.text().join("\n").trim_end().to_owned(),
        updates
            .iter()
            .filter_map(|update| update.clipboard.clone())
            .collect(),
        updates
            .iter()
            .flat_map(|update| update.open.clone())
            .collect(),
    )
}

fn everything_asked() -> (String, Vec<String>, Vec<String>) {
    (
        String::from("board 0  60x6"),
        vec![String::from("copied")],
        vec![String::from("https://example.com/")],
    )
}

#[test]
fn what_a_plugin_asks_for_as_its_select_submits_happens_without_another_key() {
    let updates = submitted(
        r#"{ type: "select", id: "pick", focus: true, request: { message: "Pick", options: [{ label: "a", value: 1 }] } }"#,
        vec![
            Waited::Message(Message::Press(key("enter"))),
            Waited::Timeout,
        ],
    );
    assert_eq!(taken(&updates), everything_asked());
}

#[test]
fn what_a_plugin_asks_for_as_its_input_submits_happens_without_another_key() {
    let updates = submitted(
        r#"{ type: "input", id: "name", focus: true, request: { message: "Name", initialValue: "a" } }"#,
        vec![Waited::Message(Message::Press(key("enter")))],
    );
    assert_eq!(taken(&updates), everything_asked());
}
