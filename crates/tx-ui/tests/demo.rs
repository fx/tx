use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use serde_json::{Value, json};
use tx_market::manifest::{Manifest, Origins};
use tx_plugin::{
    Admit, Desktop, Effect, Grant, Library, Limits, MarketplaceFile, Plugin, PluginInfo, Shelf,
    Shelving, Sizes, Ticket, Updating, block_on,
};
use tx_ui::{
    Arrival, Assets, Button, Clock, Color, Corners, Delivery, Fingerprint, Input, Launch, Message,
    Modifiers, Pointed, Pointer, Pointing, Press, Reach, Rect, Released, Request, Session, Size,
    Source, Spot, Stroke, Theme, Variable, load, press,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 24,
};

fn demo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo")
}

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

const WIDE: Size = Size {
    columns: 160,
    rows: 24,
};

fn open() -> Session<Desktop> {
    open_with(&Manual::default(), SIZE)
}

fn open_with(clock: &Manual, size: Size) -> Session<Desktop> {
    open_on(clock, size, &[])
}

fn open_on(clock: &Manual, size: Size, args: &[&str]) -> Session<Desktop> {
    block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("index.ts")),
                grant: tx_plugin::Grant::default(),
                ..Plugin::default()
            },
            name: String::from("demo"),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        },
        Rc::new(clock.clone()),
        size,
    ))
}

#[test]
fn the_demonstration_plugin_draws_every_kind_of_node() {
    let session = open();
    assert_eq!(session.failure(), None);
    assert_eq!(
        session.frame().text()[..11],
        [
            "┌─tasks────────────────────────────────────────────────────┐",
            "│> [x] describe a screen as a tree of nodes                │",
            "│  [x] lay it out in cells                                 │",
            "│  [x] measure 漢字 and emoji 🎉 as two cells              │",
            "│  [x] reload the plugin on screen                         │",
            "│  [x] draw vector and raster images                       │",
            "│  [x] resolve theme variables                             │",
            "│  [ ] run on the web                                      │",
            "└──────────────────────────────────────────────────────────┘",
            "",
            "┌─progress (svg)────────────────┐  ┌─asset (png)─┐",
        ]
    );
    let areas: Vec<Rect> = session
        .frame()
        .images()
        .iter()
        .map(|placement| placement.area)
        .collect();
    assert_eq!(
        areas,
        [
            Rect {
                x: 1,
                y: 11,
                width: 31,
                height: 5,
            },
            Rect {
                x: 36,
                y: 11,
                width: 10,
                height: 5,
            },
        ]
    );
    assert_eq!(
        session.frame().images()[1].source,
        Source::Asset(String::from("assets/disc.png"))
    );
}

#[test]
fn the_demonstration_plugin_images_load() {
    let session = open();
    let assets = Assets::new(&demo(), "index.ts");
    for placement in session.frame().images() {
        let picture = load(&assets, &Request::new(placement.source.clone(), 62, 40));
        assert!(picture.is_ok(), "{picture:?}");
    }
}

#[test]
fn the_demonstration_plugin_follows_its_keys() {
    let mut session = open();
    for name in ["down", "space"] {
        block_on(session.press(&press(name, None, Modifiers::default()).expect("a known key")));
    }
    let text = session.frame().text();
    assert_eq!(
        text[2],
        "│> [ ] lay it out in cells                                 │"
    );
    assert_eq!(
        text[18],
        "5/7 done  key: space                                   60x24"
    );
}

#[test]
fn the_demonstration_plugin_names_roles_for_the_theme_to_draw() {
    let session = open();
    let theme = Theme::DEFAULT;
    let ink = |column: u16, row: u16| session.frame().cell(column, row).map(|cell| cell.ink);
    assert_eq!(ink(0, 0), Some(theme.paint(Variable::Chrome, None)));
    assert_eq!(ink(1, 1), Some(theme.paint(Variable::Cursor, None)));
    assert_eq!(ink(58, 1), Some(theme.paint(Variable::Cursor, None)));
    assert_eq!(ink(59, 1), Some(theme.paint(Variable::Chrome, None)));
    assert_eq!(ink(3, 2), Some(theme.paint(Variable::Muted, None)));
    assert_eq!(ink(3, 7), Some(theme.paint(Variable::Content, None)));
    assert_eq!(ink(0, 18), Some(theme.paint(Variable::Strong, None)));
    assert_eq!(ink(0, 20), Some(theme.paint(Variable::Chrome, None)));
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a known key")
}

fn keys(session: &mut Session<Desktop>, names: &[&str]) {
    for name in names {
        block_on(session.press(&key(name)));
    }
}

fn typed(session: &mut Session<Desktop>, text: &str) {
    for typed in text.chars() {
        let name = typed.to_string();
        block_on(
            session.press(&press(&name, Some(&name), Modifiers::default()).expect("a known key")),
        );
    }
}

fn settle(session: &mut Session<Desktop>, clock: &Manual) {
    clock.0.set(clock.0.get() + Duration::from_millis(120));
    block_on(session.tick());
}

fn status(session: &Session<Desktop>) -> String {
    let text = session.frame().text();
    text.iter()
        .rev()
        .find(|line| !line.is_empty() && !line.starts_with("Esc back"))
        .cloned()
        .unwrap_or_default()
}

fn chosen(session: &mut Session<Desktop>, clock: &Manual, downs: usize) {
    for _ in 0..downs {
        keys(session, &["down"]);
    }
    keys(session, &["enter"]);
    settle(session, clock);
}

#[test]
fn the_demonstration_plugin_lists_a_dialog_scenario_for_each_behaviour() {
    let mut session = open();
    keys(&mut session, &["tab"]);
    assert_eq!(session.failure(), None);
    let text = session.frame().text();
    assert_eq!(
        text[..13],
        [
            "╔═ Dialogs ════════════╗",
            "║ pick a branch        ║",
            "║ provide a value      ║",
            "║ browse columns       ║",
            "║ open with Tab        ║",
            "║ tick hosts           ║",
            "║ a table of cells     ║",
            "║ type a name          ║",
            "║ select without hints ║",
            "║ input without hints  ║",
            "║ ask with tx.select   ║",
            "╚═════════════════ ▼ 3 ╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel",
        ]
    );
    keys(&mut session, &["escape"]);
    assert_eq!(
        session.frame().text()[1],
        "│> [x] describe a screen as a tree of nodes                │"
    );
}

#[test]
fn the_demonstration_plugin_picks_a_branch_with_the_filter() {
    let clock = Manual::default();
    let mut session = open_with(&clock, WIDE);
    keys(&mut session, &["tab"]);
    chosen(&mut session, &clock, 0);
    typed(&mut session, "rel");
    keys(&mut session, &["down", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"branches-1: {"selected":["release/1.4"],"value":"release/1.4","values":{}}"#
    );
}

#[test]
fn the_demonstration_plugin_collects_fields_and_browses_columns() {
    let clock = Manual::default();
    let mut session = open_with(&clock, WIDE);
    keys(&mut session, &["tab"]);
    chosen(&mut session, &clock, 1);
    keys(&mut session, &["end", "enter"]);
    typed(&mut session, "fx");
    keys(&mut session, &["enter", "enter"]);
    assert_eq!(
        status(&session),
        r#"clone-1: {"selected":["other"],"value":"other","values":{"owner":"fx","repository":"tx"}}"#
    );
    chosen(&mut session, &clock, 2);
    keys(&mut session, &["enter", "down", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"columns-3: {"selected":["dev"],"value":"dev","values":{}}"#
    );
    chosen(&mut session, &clock, 3);
    keys(
        &mut session,
        &["down", "tab", "tab", "escape", "escape", "enter"],
    );
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"tab-5: {"selected":["upstream"],"value":"upstream","values":{}}"#
    );
}

#[test]
fn the_demonstration_plugin_ticks_hosts_and_reads_a_table() {
    let clock = Manual::default();
    let mut session = open_with(&clock, WIDE);
    keys(&mut session, &["tab"]);
    chosen(&mut session, &clock, 4);
    keys(&mut session, &["space", "end", "right", "space", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"hosts-1: {"selected":["alpha","beta","edge-1"],"value":"edge-1","values":{}}"#
    );
    chosen(&mut session, &clock, 5);
    assert_eq!(
        session.frame().text()[..8],
        [
            "╔═ Branches ═════════════════════╗",
            "║ name             age  author   ║",
            "║ main             2d   ada      ║",
            "║ release/1.4      3w   grace    ║",
            "║ feature/columns  1h   linus    ║",
            "║ topic            -    -      ▸ ║",
            "╚═ › █ ══════════════════════════╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel",
        ]
    );
    typed(&mut session, "gra");
    keys(&mut session, &["enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"table-3: {"selected":["release/1.4"],"value":"release/1.4","values":{}}"#
    );
    chosen(&mut session, &clock, 6);
    keys(&mut session, &["backspace", "backspace"]);
    typed(&mut session, "ux");
    keys(&mut session, &["enter"]);
    assert_eq!(status(&session), r#"name-5: "ux""#);
    chosen(&mut session, &clock, 7);
    keys(&mut session, &["end", "enter"]);
    assert_eq!(
        session.frame().text()[..8],
        [
            "╔═ No key hints ═╗",
            "║ one            ║",
            "║ two            ║",
            "║ Other…         ║",
            "╚════════════════╝",
            "┌─ Name ─┐",
            "│ █      │",
            "└────────┘",
        ]
    );
    keys(&mut session, &["escape"]);
    assert_eq!(status(&session), "quiet-select-7: cancelled");
    chosen(&mut session, &clock, 8);
    assert_eq!(
        session.frame().text()[..4],
        ["┌─ Quiet ─┐", "│ █       │", "└─────────┘", ""]
    );
    keys(&mut session, &["enter"]);
    assert_eq!(status(&session), r#"quiet-input-9: """#);
}

#[test]
fn the_demonstration_plugin_asks_with_the_promise_forms() {
    let clock = Manual::default();
    let mut session = open_with(&clock, WIDE);
    keys(&mut session, &["tab"]);
    chosen(&mut session, &clock, 9);
    assert_eq!(
        session.frame().text()[..6],
        [
            "╔═ Pick a colour ═╗════╗",
            "║ red             ║    ║",
            "║ green           ║    ║",
            "║ blue            ║    ║",
            "╚═════════════════╝    ║",
            " ↑↓ move · Enter select · type to filter · Esc cancel",
        ]
    );
    assert_eq!(status(&session), "asking…");
    keys(&mut session, &["down", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"tx.select: {"selected":["green"],"value":"green","values":{}}"#
    );
    chosen(&mut session, &clock, 10);
    typed(&mut session, "fix");
    keys(&mut session, &["enter"]);
    assert_eq!(status(&session), r#"tx.input: "fix""#);
    chosen(&mut session, &clock, 11);
    keys(&mut session, &["escape"]);
    assert_eq!(
        status(&session),
        "tx.select is refused: a dialog is already open; first: undefined"
    );
    chosen(&mut session, &clock, 12);
    assert_eq!(
        status(&session),
        "tx.select was refused: request.options is empty: a select needs an option to select"
    );
}

#[test]
fn the_demonstration_plugin_opens_on_its_dialogs_when_asked() {
    let session = open_on(&Manual::default(), SIZE, &["dialogs"]);
    assert_eq!(session.frame().text()[0], "╔═ Dialogs ════════════╗");
    let other = open_on(&Manual::default(), SIZE, &["elsewhere"]);
    assert_eq!(other.frame().text()[0], open().frame().text()[0]);
}

fn listed() -> Vec<PluginInfo> {
    ["launcher", "demo"]
        .into_iter()
        .map(|name| PluginInfo {
            name: name.to_owned(),
            marketplace: String::from("demo"),
            description: None,
            entry: true,
        })
        .collect()
}

#[test]
fn the_demonstration_marketplace_claims_the_home_screen_for_its_launcher() {
    let manifest = Manifest::load(&demo()).expect("the demonstration manifest");
    let claims: Vec<(&str, bool, bool)> = manifest
        .plugins
        .iter()
        .map(|plugin| {
            (
                plugin.name.as_str(),
                plugin.home,
                plugin.capabilities.plugins,
            )
        })
        .collect();
    assert_eq!(
        claims,
        [
            ("launcher", true, true),
            ("demo", false, false),
            ("words", false, false),
            ("wordcount", false, false),
            ("request", false, false),
            ("serve", false, false),
            ("installed", false, false),
            ("idle", false, false),
            ("clock", false, false)
        ]
    );
    let pages: Vec<(&str, bool)> = manifest
        .plugins
        .iter()
        .filter(|plugin| plugin.web.is_some())
        .map(|plugin| (plugin.name.as_str(), plugin.entry.is_some()))
        .collect();
    assert_eq!(pages, [("clock", false)]);
    let fetch: Vec<(&str, &Origins)> = manifest
        .plugins
        .iter()
        .filter(|plugin| !plugin.capabilities.fetch.is_empty())
        .map(|plugin| (plugin.name.as_str(), &plugin.capabilities.fetch))
        .collect();
    assert_eq!(
        fetch,
        [
            (
                "demo",
                &Origins::Listed(vec![String::from("http://127.0.0.1:7357")])
            ),
            ("request", &Origins::Any)
        ]
    );
}

#[test]
fn the_launcher_lists_the_installed_plugins_and_opens_the_chosen_one() {
    let (wake, woken) = mpsc::channel();
    let engine = Desktop::new("3.0.0-test", Limits::default()).serving(
        Some(Arc::new(move || {
            let _ = wake.send(());
        })),
        Arc::new(listed),
    );
    let mut session = block_on(Session::open(
        engine,
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("launcher.ts")),
                grant: Grant {
                    plugins: true,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("launcher"),
            args: Vec::new(),
        },
        Rc::new(Manual::default()),
        SIZE,
    ));
    assert_eq!(session.failure(), None);
    assert_eq!(
        session.frame().text()[1],
        "│listing the installed plugins                             │"
    );
    woken.recv().expect("the listing completes");
    block_on(session.resume());
    block_on(session.describe());
    let text = session.frame().text();
    assert!(text[1].starts_with("│> launcher"), "{text:?}");
    assert!(text[2].starts_with("│  demo"), "{text:?}");
    for name in ["down", "enter"] {
        block_on(session.press(&press(name, None, Modifiers::default()).expect("a known key")));
    }
    assert_eq!(session.effects(), [Effect::Open(String::from("demo"))]);
}

const PATIENCE: Duration = Duration::from_secs(60);

const EVERY: Option<&[&str]> = Some(&["demo", "tools", "broken"]);

struct Stock {
    asked: AtomicUsize,
    lists: &'static [Option<&'static [&'static str]>],
    hold: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Library for Stock {
    fn list(&self) -> Result<Value, String> {
        let names = self.lists[self.asked.fetch_add(1, Ordering::SeqCst)];
        let hold = self.hold.lock().expect("the hold").take();
        for () in hold.iter().flatten().take(2) {}
        let names = names.ok_or("the marketplaces cannot be read")?;
        let manifest: Value =
            serde_json::from_slice(&fs::read(demo().join(".tx/config.json")).expect("a manifest"))
                .expect("JSON");
        let known = [
            json!({ "name": "demo", "live": true, "withheld": [], "withheldWeb": [{ "plugin": "away" }], "manifest": manifest }),
            json!({ "name": "tools", "live": false, "commit": "0123456789", "withheld": ["notes", "board"], "withheldWeb": [{ "plugin": "held", "problem": "p" }], "manifest": { "plugins": [
                { "name": "notes", "web": "notes.ts" },
                { "name": "held", "web": "held.ts" },
                { "name": "chart", "web": { "module": "./chart.ts" } },
                { "name": "dotted", "web": "ui/./dotted.ts" },
                { "name": "doubled", "web": { "module": ".//ui//doubled.ts" } },
                { "name": "above", "web": "ui/../above.ts" },
                { "name": "types", "web": "types.ts" },
                { "name": "gone", "web": "gone.ts" }
            ] } }),
            json!({ "name": "broken", "live": false, "withheld": [], "withheldWeb": [], "problem": "it is broken" }),
            json!({ "name": "older", "live": true, "withheld": ["notes"], "manifest": { "plugins": [{ "name": "types", "web": "types.ts" }] } }),
        ];
        Ok(names
            .iter()
            .flat_map(|name| known.iter().filter(move |listed| listed["name"] == **name))
            .cloned()
            .collect())
    }

    fn read(&self, file: &MarketplaceFile) -> Result<Vec<u8>, String> {
        match file.path.as_str() {
            "chart.ts" => Ok(b"const = 1;".to_vec()),
            "types.ts" | "ui/dotted.ts" | "ui/doubled.ts" | "ui/../above.ts" => Ok(Vec::new()),
            path => fs::read(demo().join(path)).map_err(|_| String::from("the file is missing")),
        }
    }

    fn update(&self, marketplace: &str, _: Arc<Ticket>, done: Updating) {
        done(match marketplace {
            "tools" => Ok(json!({ "commit": "9876543210", "moved": true, "detail": "pinned" })),
            "demo" => Ok(json!({ "commit": "0123456789", "moved": false })),
            _ => Err(String::from("it is blocked")),
        });
    }
}

fn listing(
    lists: &'static [Option<&'static [&'static str]>],
) -> (Session<Desktop>, mpsc::Receiver<()>) {
    holding(lists, None)
}

fn holding(
    lists: &'static [Option<&'static [&'static str]>],
    hold: Option<mpsc::Receiver<()>>,
) -> (Session<Desktop>, mpsc::Receiver<()>) {
    let (wake, woken) = mpsc::channel();
    let engine = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .reading(Arc::new(Stock {
            asked: AtomicUsize::new(0),
            lists,
            hold: Mutex::new(hold),
        }));
    let session = block_on(Session::open(
        engine,
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("installed.ts")),
                grant: Grant {
                    marketplaces: true,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("installed"),
            args: Vec::new(),
        },
        Rc::new(Manual::default()),
        SIZE,
    ));
    (session, woken)
}

fn arrive(session: &mut Session<Desktop>, woken: &mpsc::Receiver<()>, expected: &str) {
    woken.recv_timeout(PATIENCE).expect(expected);
    block_on(session.resume());
    block_on(session.describe());
}

#[test]
fn the_demonstration_keeps_the_marketplace_chosen_when_the_list_changes() {
    let (mut session, woken) = listing(&[
        EVERY,
        Some(&["broken", "demo", "tools"]),
        Some(&["broken", "demo"]),
        Some(&[]),
        Some(&["broken", "tools", "demo"]),
    ]);
    let until = |session: &mut Session<Desktop>, expected: &[&str]| loop {
        let text = session.frame().text();
        let shown: Vec<_> = text[1..]
            .iter()
            .take_while(|line| line.starts_with('│'))
            .map(|line| {
                line.trim_matches(['│', ' '])
                    .split(' ')
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        if shown == expected {
            break;
        }
        arrive(session, &woken, "the list is answered");
    };
    until(&mut session, &["> demo", "tools 0123456", "broken commit"]);
    keys(&mut session, &["down", "r"]);
    until(&mut session, &["broken commit", "demo live", "> tools"]);
    keys(&mut session, &["r"]);
    until(&mut session, &["broken commit", "> demo"]);
    keys(&mut session, &["r"]);
    until(&mut session, &["no marketplace"]);
    keys(&mut session, &["r"]);
    until(&mut session, &["broken commit", "tools 0123456", "> demo"]);
}

#[test]
fn the_demonstration_ignores_a_list_answered_after_a_newer_one() {
    const FAILED: &str = "tx.marketplaces.list failed: the marketplaces";
    let cases: [(&'static [_], _); 2] =
        [(&[EVERY, None], FAILED), (&[None, EVERY], "> demo live ")];
    for (lists, newest) in cases {
        let (step, hold) = mpsc::sync_channel(0);
        let (mut session, woken) = holding(lists, Some(hold));
        step.send(()).expect("the first list is asked for");
        keys(&mut session, &["r"]);
        while !session.frame().text()[1].contains(newest) {
            arrive(&mut session, &woken, "the second list is answered");
        }
        while woken.try_recv().is_ok() {}
        step.send(()).expect("the first list is waiting");
        arrive(&mut session, &woken, "the first list is answered");
        let text = session.frame().text();
        assert!(text[1].contains(newest), "{text:?}");
    }
}

#[test]
fn the_demonstration_lists_the_installed_marketplaces_and_shows_their_modules() {
    let (mut session, woken) = listing(&[EVERY, Some(&["demo", "tools"]), EVERY, None]);
    assert_eq!(session.failure(), None);
    assert!(session.frame().text()[1].starts_with("│listing the installed marketplaces"));
    woken.recv().expect("the list completes");
    block_on(session.resume());
    block_on(session.describe());
    let text = session.frame().text();
    assert!(text[1].starts_with("│> demo live "), "{text:?}");
    assert!(
        text[1].contains("live browser modules held: away "),
        "{text:?}"
    );
    assert!(
        text[2].starts_with("│  tools 0123456 withheld: notes, board"),
        "{text:?}"
    );
    assert!(
        text[3].starts_with("│  broken commit unknown it is broken"),
        "{text:?}"
    );
    let pressed = |name: &str| press(name, None, Modifiers::default()).expect("a known key");
    for (key, expected, broken) in [
        ("up", "demo: nothing to move, at 0123456", false),
        ("down", "tools: moved to 9876543; pinned", true),
        ("down", "tx.marketplaces.update failed: it is blocked", true),
    ] {
        block_on(session.press(&pressed(key)));
        block_on(session.press(&pressed("u")));
        while {
            let text = session.frame().text().join("\n");
            !text.contains(expected) || text.contains("broken commit unknown") != broken
        } {
            arrive(
                &mut session,
                &woken,
                "the update and the list after it are answered",
            );
        }
    }
    for expected in [
        [
            "─demo/clock.ts─",
            "│imports ./digits.ts at 1:24 ",
            "│import { padded } from \"./digits.ts\"; ",
        ]
        .as_slice(),
        &["─tools/chart.ts─", " at 1:7 "],
        &["─tools/ui/dotted.ts─"],
        &["─tools/ui/doubled.ts─"],
        &["─tools/ui/../above.ts─"],
        &["─tools/types.ts─"],
        &[
            "─tools/gone.ts─",
            "tx.marketplaces.module failed: the file is missing",
        ],
        &["─demo/clock.ts─"],
    ] {
        block_on(session.press(&press("m", None, Modifiers::default()).expect("a known key")));
        assert!(session.frame().text().join("\n").contains("compiling"));
        while session.frame().text().join("\n").contains("compiling") {
            arrive(&mut session, &woken, "the module is answered");
        }
        let text = session.frame().text().join("\n");
        for part in expected {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    block_on(session.press(&press("r", None, Modifiers::default()).expect("a known key")));
    while !session.frame().text()[1].contains("tx.marketplaces.list failed: the marketplaces") {
        arrive(&mut session, &woken, "the list fails");
    }
    block_on(session.press(&press("m", None, Modifiers::default()).expect("a known key")));
    let text = session.frame().text().join("\n");
    assert!(
        text.contains("no plugin declares a browser module"),
        "{text}"
    );
}

#[test]
fn the_demonstration_reads_a_list_that_tells_of_no_held_browser_modules() {
    let (mut session, woken) = listing(&[Some(&["older"])]);
    arrive(&mut session, &woken, "the list is answered");
    assert_eq!(session.failure(), None);
    let text = session.frame().text();
    assert!(
        text[1].starts_with("│> older live withheld: notes "),
        "{text:?}"
    );
    keys(&mut session, &["m"]);
    while session.frame().text().join("\n").contains("compiling") {
        arrive(&mut session, &woken, "the module is answered");
    }
    let text = session.frame().text().join("\n");
    assert!(text.contains("─older/types.ts─"), "{text}");
}

#[test]
fn the_demonstration_plugin_draws_shapes_on_a_screen_of_its_own() {
    let session = open_on(&Manual::default(), SIZE, &["drawing"]);
    assert_eq!(session.failure(), None);
    let frame = session.frame();
    assert_eq!(
        frame.text()[..17],
        [
            "╭─drawing──────────────────────────────────────────────────╮",
            "│ ╭─round─╮ │ ┌─outline──┐ │                               │",
            "│ │       │ │ │  padX 2  │ │ padY 1, outlined in a colour  │",
            "│ │ pad 1 │ │ │          │ │                               │",
            "│ │       │ │ │          │ │                               │",
            "│ ╰───────╯ │ └──────────┘ │                               │",
            "│ ──────────────────────────────────────────────────────── │",
            "│  ready    3 new                                          │",
            "│ ◐                                                        │",
            "│ fetching ◐ turned by the host, not the plugin            │",
            "│ a─b │ c: text keeps its own lines when copied            │",
            "│ ┌─under─── over the frame ─────────────────────────────┐ │",
            "│ │                                                      │ │",
            "│ └──────────────────────────────────────────────────────┘ │",
            "╰──────────────────────────────────────────────────────────╯",
            "",
            "drag to select, release to copy   Tab pointer",
        ]
    );
    let strokes: Vec<Stroke> = frame.lines().iter().map(|line| line.stroke).collect();
    assert_eq!(
        strokes,
        [
            Stroke::Frame,
            Stroke::Frame,
            Stroke::Down,
            Stroke::Frame,
            Stroke::Down,
            Stroke::Across,
            Stroke::Frame,
        ]
    );
    assert_eq!(frame.lines()[1].corners, Corners::ROUND);
    let outlines: Vec<Color> = frame.edges().iter().map(|edge| edge.colour).collect();
    let theme = Theme::DEFAULT;
    assert_eq!(
        outlines,
        [
            theme.paint(Variable::Chrome, None).fg,
            Color::new(0x7d, 0xd3, 0xfc)
        ]
    );
    let rounded: Vec<Rect> = frame
        .areas()
        .iter()
        .filter(|area| area.corners == Corners::ROUND)
        .map(|area| area.rect)
        .collect();
    assert_eq!(
        rounded,
        [
            Rect {
                x: 2,
                y: 1,
                width: 9,
                height: 5,
            },
            Rect {
                x: 2,
                y: 7,
                width: 7,
                height: 1,
            },
            Rect {
                x: 11,
                y: 7,
                width: 7,
                height: 1,
            },
        ]
    );
}

#[test]
fn the_demonstration_plugin_s_drawing_copies_its_text_without_the_lines_it_drew() {
    let session = open_on(&Manual::default(), SIZE, &["drawing"]);
    let frame = session.frame();
    let mut pointer = Pointer::default();
    let mut dragged = |from: Spot, to: Spot| {
        let pressing = Pointing {
            at: Some(from),
            button: Button::Primary,
            modifiers: Modifiers::default(),
            count: 1,
        };
        pointer.pressed(pressing);
        pointer.moved(Some(to));
        pointer.released(
            Some(frame),
            Pointing {
                at: Some(to),
                ..pressing
            },
        )
    };
    let copied = |text: &str| Some(Released::Copy(text.to_owned()));
    assert_eq!(
        dragged(Spot { column: 0, row: 2 }, Spot { column: 59, row: 2 }),
        copied("                 padX 2      padY 1, outlined in a colour")
    );
    assert_eq!(
        dragged(
            Spot {
                column: 59,
                row: 10
            },
            Spot { column: 0, row: 10 }
        ),
        copied("  a─b │ c: text keeps its own lines when copied")
    );
    assert_eq!(
        dragged(
            Spot { column: 0, row: 11 },
            Spot {
                column: 59,
                row: 11
            }
        ),
        copied("    under    over the frame")
    );
    assert_eq!(
        dragged(Spot { column: 0, row: 8 }, Spot { column: 59, row: 9 }),
        copied("\n  fetching   turned by the host, not the plugin")
    );
}

#[test]
fn the_demonstration_plugin_s_drawing_turns_its_spinners_without_running_the_plugin() {
    let clock = Manual::default();
    let mut session = open_on(&clock, SIZE, &["drawing"]);
    let spinners = |session: &Session<Desktop>| {
        let text = session.frame().text();
        (text[8].clone(), text[9].clone())
    };
    assert_eq!(
        spinners(&session),
        (
            String::from("│ ◐                                                        │"),
            String::from("│ fetching ◐ turned by the host, not the plugin            │")
        )
    );
    assert_eq!(session.due(), Some(Duration::from_millis(125)));
    clock.0.set(Duration::from_millis(250));
    block_on(session.tick());
    assert_eq!(
        spinners(&session),
        (
            String::from("│ ◑                                                        │"),
            String::from("│ fetching ◑ turned by the host, not the plugin            │")
        )
    );
    assert_eq!(
        session.frame().cell(11, 9).map(|cell| cell.ink.fg),
        Some(Theme::DEFAULT.paint(Variable::Marker, None).fg)
    );
}

#[test]
fn the_demonstration_plugin_reaches_its_drawing_pointer_paste_timer_storage_stream_and_sound_screens_and_returns_by_tab()
 {
    let mut session = open();
    keys(&mut session, &["tab", "tab", "tab"]);
    assert!(session.frame().text()[0].starts_with("╭─drawing"));
    keys(&mut session, &["j", "tab"]);
    assert!(session.frame().text()[0].starts_with("╭─pointer"));
    keys(&mut session, &["tab"]);
    assert!(session.frame().text()[0].starts_with("╭─links"));
    keys(&mut session, &["tab"]);
    assert!(session.frame().text()[0].starts_with("┌─pasted"));
    keys(&mut session, &["tab"]);
    assert!(session.frame().text()[0].starts_with("╭─timer"));
    keys(&mut session, &["tab"]);
    assert!(session.frame().text()[0].starts_with("┌─storage"));
    keys(&mut session, &["w", "tab"]);
    assert!(
        session.frame().text()[0].starts_with("┌─stream from http://127.0.0.1:7357/"),
        "{:?}",
        session.frame().text()
    );
    keys(&mut session, &["tab"]);
    assert!(session.frame().text()[0].starts_with("┌─width 12"));
    keys(&mut session, &["tab"]);
    assert!(session.frame().text()[0].starts_with("╭─sound"));
    keys(&mut session, &["tab"]);
    assert_eq!(
        session.frame().text()[1],
        "│> [x] describe a screen as a tree of nodes                │"
    );
}

fn sized(session: &Session<Desktop>) -> Vec<(u32, u32, u32, u32, bool)> {
    session
        .frame()
        .images()
        .iter()
        .map(|placement| {
            let area = placement.area;
            (area.x, area.y, area.width, area.height, placement.sized)
        })
        .collect()
}

#[test]
fn the_demonstration_plugin_sizes_images_by_one_axis_by_the_other_by_neither_and_when_missing() {
    let mut session = open_on(&Manual::default(), WIDE, &["images"]);
    assert_eq!(
        sized(&session),
        [
            (1, 1, 12, 5, false),
            (17, 1, 7, 3, false),
            (31, 1, 2, 1, false),
            (44, 1, 2, 1, false),
            (1, 13, 12, 5, true),
            (22, 13, 12, 5, true),
            (45, 13, 12, 5, true),
        ]
    );
    let assets = Assets::new(&demo(), "index.ts");
    let placements = session.frame().images().to_vec();
    for placement in placements {
        let loaded = load(&assets, &Request::new(placement.source.clone(), 0, 0));
        let run = session.run();
        block_on(session.image_arrived(&Arrival {
            run,
            source: Fingerprint::of(&placement.source),
            size: loaded.ok().map(|loaded| loaded.size),
        }));
    }
    assert_eq!(
        sized(&session),
        [
            (1, 1, 12, 5, true),
            (17, 1, 7, 3, true),
            (31, 1, 11, 5, true),
            (46, 1, 2, 1, false),
            (1, 13, 12, 5, true),
            (22, 13, 12, 5, true),
            (45, 13, 12, 5, true),
        ]
    );
    assert_eq!(
        session.frame().text()[0],
        "┌─width 12───┐  ┌─height 3─┐  ┌─neither───┐  ┌─missing─┐"
    );
}

#[test]
fn the_demonstration_plugin_shows_a_remote_picture_only_from_its_declared_origin() {
    let declared = "https://pictures.example.com/demo/disc.png";
    let undeclared = "https://example.org/demo/disc.png";
    let plain = "http://example.com/demo/disc.png";
    let remote = |session: &Session<Desktop>| -> Vec<Source> {
        session.frame().images()[4..]
            .iter()
            .map(|placement| placement.source.clone())
            .collect()
    };
    let mut session = open_on(&Manual::default(), WIDE, &["images"]);
    assert_eq!(
        remote(&session),
        [
            Source::Refused(declared.to_owned()),
            Source::Refused(undeclared.to_owned()),
            Source::Asset(plain.to_owned()),
        ]
    );
    let mut launch = session.launch().clone();
    launch.plugin.grant.images =
        tx_plugin::Origins::Listed(vec![String::from("https://pictures.example.com")]);
    block_on(session.reload(launch));
    assert_eq!(
        remote(&session),
        [
            Source::Remote(declared.to_owned()),
            Source::Refused(undeclared.to_owned()),
            Source::Asset(plain.to_owned()),
        ]
    );
    assert_eq!(
        session.frame().text()[12],
        "┌─declared origin─┐  ┌─undeclared origin─┐  ┌─http address─┐"
    );
}

fn pointed(
    session: &mut Session<Desktop>,
    pointer: &mut Pointer,
    column: u16,
    row: u16,
    count: u32,
) {
    let at = Some(Spot { column, row });
    let pointing = Pointing {
        at,
        button: Button::Primary,
        modifiers: Modifiers::default(),
        count,
    };
    let screen = session.screen();
    let reach = Reach {
        screen,
        ..Reach::default()
    };
    assert_eq!(pointer.receive(reach), None);
    let hovered = pointer.moved(at);
    pointer.show(session.frame());
    pointer.pressed(pointing);
    let clicked = match pointer.released(Some(session.frame()), pointing) {
        Some(Released::Click(aim)) => Some(aim),
        other => {
            assert_eq!(other, None);
            None
        }
    };
    let mut sent = Vec::new();
    for aim in [hovered, clicked].into_iter().flatten() {
        let message = pointer.resolve(Some(session.frame()), Input::Pointer(aim));
        if let Some(Message::Pointer(tag, event)) = message {
            assert_eq!(tag, screen);
            session.follow(&Message::Pointer(tag, event.clone()));
            sent.push(block_on(session.point(tag, &event)));
        }
    }
    assert_ne!(sent, Vec::<Delivery>::new());
    assert!(sent.iter().all(|delivery| *delivery == Delivery::Delivered));
}

#[test]
fn the_demonstration_plugin_s_pointer_screen_lays_out_its_targets_and_region() {
    let session = open_on(&Manual::default(), SIZE, &["pointer"]);
    assert_eq!(session.failure(), None);
    let frame = session.frame();
    assert_eq!(
        frame.text()[..14],
        [
            "╭─pointer──────────────────────────────────────────────────╮",
            "│ > alpha                                             pin  │",
            "│   beta                                              pin  │",
            "│   gamma                                             pin  │",
            "│ ──────────────────────────────────────────────────────── │",
            "│ opened none                                       clear  │",
            "│ ┌─help─────────────────────────────────────────────────┐ │",
            "│ │point here, click, or press h                         │ │",
            "│ │                                                      │ │",
            "│ └──────────────────────────────────────────────────────┘ │",
            "│ heard -                                                  │",
            "╰──────────────────────────────────────────────────────────╯",
            "",
            "j/k choose  enter open  p pin  c clear  h help  Tab links",
        ]
    );
    let targets: Vec<(&str, Rect, Corners)> = frame
        .targets()
        .iter()
        .map(|target| {
            (
                target.click.as_deref().unwrap_or_default(),
                target.area,
                target.corners,
            )
        })
        .collect();
    let row = |y| Rect {
        x: 2,
        y,
        width: 56,
        height: 1,
    };
    let pin = |y| Rect {
        x: 53,
        y,
        width: 5,
        height: 1,
    };
    assert_eq!(
        targets,
        [
            ("item:0", row(1), Corners::default()),
            ("pin:0", pin(1), Corners::ROUND),
            ("item:1", row(2), Corners::default()),
            ("pin:1", pin(2), Corners::ROUND),
            ("item:2", row(3), Corners::default()),
            ("pin:2", pin(3), Corners::ROUND),
            (
                "clear",
                Rect {
                    x: 51,
                    y: 5,
                    width: 7,
                    height: 1,
                },
                Corners::ROUND
            ),
            (
                "help",
                Rect {
                    x: 2,
                    y: 6,
                    width: 56,
                    height: 4,
                },
                Corners::default()
            ),
        ]
    );
    let regions: Vec<(&str, Rect)> = frame
        .regions()
        .iter()
        .map(|region| (region.id.as_str(), region.area))
        .collect();
    assert_eq!(
        regions,
        [(
            "help",
            Rect {
                x: 2,
                y: 6,
                width: 56,
                height: 4,
            }
        )]
    );
}

#[test]
fn the_demonstration_plugin_s_pointer_screen_answers_clicks_and_hovering() {
    let mut session = open_on(&Manual::default(), SIZE, &["pointer"]);
    let mut pointer = Pointer::default();
    pointed(&mut session, &mut pointer, 10, 2, 1);
    assert_eq!(
        session.frame().text()[2],
        "│ > beta                                              pin  │"
    );
    assert_eq!(
        session.frame().text()[10],
        "│ heard click item:1 x1                                    │"
    );
    pointed(&mut session, &mut pointer, 10, 3, 1);
    pointed(&mut session, &mut pointer, 10, 3, 2);
    assert_eq!(
        session.frame().text()[5],
        "│ opened gamma                                      clear  │"
    );
    assert_eq!(
        session.frame().text()[10],
        "│ heard click item:2 x2                                    │"
    );
    pointed(&mut session, &mut pointer, 55, 1, 1);
    assert_eq!(
        session.frame().text()[1],
        "│   alpha                                          pinned  │"
    );
    assert_eq!(
        session.frame().text()[3],
        "│ > gamma                                             pin  │"
    );
    assert!(pointer.highlight(session.frame()).is_some());
    assert_eq!(session.frame().edges(), []);
    pointed(&mut session, &mut pointer, 30, 7, 1);
    assert_eq!(
        session.frame().text()[10],
        "│ heard click help x1                                      │"
    );
    assert_eq!(
        session.frame().text()[7],
        "│ │point here, click, or press h                         │ │"
    );
    assert!(pointer.target(session.frame()).is_some());
    assert_eq!(pointer.highlight(session.frame()), None);
    let outlined: Vec<String> = session
        .frame()
        .edges()
        .iter()
        .map(|edge| edge.rect.to_string())
        .collect();
    assert_eq!(outlined, ["2,6 56x4"]);
    pointed(&mut session, &mut pointer, 30, 7, 1);
    assert_eq!(
        session.frame().text()[7],
        "│ │click a row to choose it, double click to open it     │ │"
    );
    pointed(&mut session, &mut pointer, 54, 5, 1);
    assert_eq!(
        session.frame().text()[10],
        "│ heard click clear x1                                     │"
    );
    assert_eq!(session.frame().edges(), []);
    assert_eq!(
        session.frame().text()[7],
        "│ │point here, click, or press h                         │ │"
    );
    assert_eq!(
        session.frame().text()[1],
        "│ > alpha                                             pin  │"
    );
    assert_eq!(
        session.frame().text()[5],
        "│ opened none                                       clear  │"
    );
}

#[test]
fn the_demonstration_plugin_s_pointer_screen_moves_its_choice_with_the_wheel_and_stops_at_its_ends()
{
    let mut session = open_on(&Manual::default(), SIZE, &["pointer"]);
    let mut pointer = Pointer::default();
    let screen = session.screen();
    let reach = Reach {
        screen,
        ..Reach::default()
    };
    assert_eq!(pointer.receive(reach), None);
    let wheels: Vec<(&str, String)> = session
        .frame()
        .wheels()
        .iter()
        .map(|region| (region.id.as_str(), region.area.to_string()))
        .collect();
    assert_eq!(wheels, [("items", String::from("2,1 56x3"))]);
    let over = Some(Spot { column: 55, row: 2 });
    for (rows, chosen, heard) in [
        (1.0, 2, "│ heard wheel items 1"),
        (5.0, 3, "│ heard wheel items 5"),
        (-1.0, 2, "│ heard wheel items -1"),
        (-9.0, 1, "│ heard wheel items -9"),
    ] {
        let aim = pointer
            .wheel(over, Some(session.frame()), rows)
            .expect("a whole row over the items");
        let message = pointer.resolve(Some(session.frame()), Input::Pointer(aim));
        let Some(Message::Pointer(tag, event)) = message else {
            panic!("the wheel is delivered, not {message:?}");
        };
        assert_eq!(block_on(session.point(tag, &event)), Delivery::Delivered);
        let text = session.frame().text();
        assert!(text[chosen].starts_with("│ > "), "{rows}: {text:?}");
        assert!(text[10].starts_with(heard), "{rows}: {text:?}");
    }
}

fn entered(session: &mut Session<Desktop>, pointer: &mut Pointer) {
    pointer.show(session.frame());
    let press = pointer.noticed(key("enter"));
    session.follow(&Message::Press(press.clone()));
    block_on(session.press(&press));
}

#[test]
fn the_demonstration_plugin_s_links_screen_opens_its_links_by_pointer_and_by_key() {
    let mut session = open_on(&Manual::default(), SIZE, &["links"]);
    assert_eq!(session.failure(), None);
    assert_eq!(
        session.frame().text()[..17],
        [
            "╭─links────────────────────────────────────────────────────╮",
            "│ example.com                                              │",
            "│ the links guide on example.org                           │",
            "│ write to links@example.com                               │",
            "│ ──────────────────────────────────────────────────────── │",
            "│ a counted link, clicked 0 times                          │",
            "│ a row clicked 0 times, holding                   a link  │",
            "│             click the disc, or focus it                  │",
            "│             and press enter, to open its                 │",
            "│             full-size version                            │",
            "│                                                          │",
            "│                                                          │",
            "│ heard -                                                  │",
            "│ browse -                                                 │",
            "╰──────────────────────────────────────────────────────────╯",
            "",
            "j/k focus  enter open  o browse  x refused  Tab paste",
        ]
    );
    let mut pointer = Pointer::default();
    let lines = |session: &Session<Desktop>, pointer: &Pointer| {
        pointer
            .destinations(session.frame())
            .lines
            .into_iter()
            .map(|line| (line.row, line.text))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines(&session, &pointer),
        [(23, String::from("Enter https://example.com/"))]
    );
    entered(&mut session, &mut pointer);
    keys(&mut session, &["j", "j"]);
    entered(&mut session, &mut pointer);
    keys(&mut session, &["j"]);
    entered(&mut session, &mut pointer);
    assert_eq!(
        session.opens(),
        [
            "https://example.com/",
            "https://example.org/demo/disc.png",
            "mailto:links@example.com?subject=tx",
        ]
    );
    pointed(&mut session, &mut pointer, 8, 2, 1);
    pointed(&mut session, &mut pointer, 8, 5, 1);
    pointed(&mut session, &mut pointer, 8, 5, 2);
    pointed(&mut session, &mut pointer, 10, 6, 1);
    pointed(&mut session, &mut pointer, 53, 6, 1);
    pointed(&mut session, &mut pointer, 6, 9, 1);
    assert_eq!(
        lines(&session, &pointer),
        [
            (
                22,
                String::from("Enter mailto:links@example.com?subject=tx")
            ),
            (23, String::from("https://example.org/demo/disc.png")),
        ]
    );
    assert_eq!(
        session.opens(),
        [
            "https://example.org/guide/links",
            "https://example.com/counted",
            "https://example.org/guide/nesting",
            "https://example.org/demo/disc.png",
        ]
    );
    let text = session.frame().text();
    assert_eq!(
        text[5],
        "│ a counted link, clicked 2 times                          │"
    );
    assert_eq!(
        text[6],
        "│ a row clicked 1 times, holding                   a link  │"
    );
    assert_eq!(
        text[12],
        "│ heard click row x1                                       │"
    );
}

fn browsing_demo(grant: Grant) -> Session<Desktop> {
    block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("index.ts")),
                grant,
                ..Plugin::default()
            },
            name: String::from("demo"),
            args: vec![String::from("links")],
        },
        Rc::new(Manual::default()),
        SIZE,
    ))
}

fn browse_lines(session: &Session<Desktop>) -> Vec<String> {
    session.frame().text()[13..16]
        .iter()
        .filter(|line| line.starts_with('│'))
        .map(|line| {
            line.trim_matches(|character| character == '│' || character == ' ')
                .to_owned()
        })
        .collect()
}

#[test]
fn the_demonstration_plugin_s_links_screen_opens_the_focused_address_from_its_code() {
    let mut session = browsing_demo(Grant {
        browse: true,
        ..Grant::default()
    });
    keys(&mut session, &["o"]);
    assert_eq!(
        session.effects(),
        [Effect::Browse(String::from("https://example.com/"))]
    );
    keys(&mut session, &["j", "j", "j", "o"]);
    assert_eq!(
        session.effects(),
        [Effect::Browse(String::from(
            "mailto:links@example.com?subject=tx"
        ))]
    );
    assert_eq!(
        browse_lines(&session)[0],
        "browse opened mailto:links@example.com?subject=tx"
    );
    keys(&mut session, &["x"]);
    assert_eq!(session.effects(), []);
    assert_eq!(
        browse_lines(&session),
        [
            "browse tx.browse is refused: the address cannot be",
            "opened because its scheme ftp is not http, https or",
            "mailto",
        ]
    );
    assert_eq!(session.opens(), Vec::<String>::new());
    let mut refused = browsing_demo(Grant::default());
    keys(&mut refused, &["o"]);
    assert_eq!(refused.effects(), []);
    assert_eq!(
        browse_lines(&refused),
        [
            "browse tx.browse is refused: the plugin has not declared",
            "the browse capability, or it was not approved",
        ]
    );
}

#[test]
fn the_demonstration_plugin_s_pointer_screen_does_by_key_what_the_pointer_does() {
    let mut session = open_on(&Manual::default(), SIZE, &["pointer"]);
    keys(&mut session, &["j", "j", "enter", "k", "p", "h"]);
    let text = session.frame().text();
    assert_eq!(
        text[2],
        "│ > beta                                           pinned  │"
    );
    assert_eq!(
        text[5],
        "│ opened gamma                                      clear  │"
    );
    assert_eq!(
        text[7],
        "│ │click a row to choose it, double click to open it     │ │"
    );
    assert_eq!(
        text[8],
        "│ │pin pins a row, clear starts again, the wheel chooses │ │"
    );
    keys(&mut session, &["p", "c", "h", "down", "up"]);
    let text = session.frame().text();
    assert_eq!(
        text[1],
        "│ > alpha                                             pin  │"
    );
    assert_eq!(
        text[2],
        "│   beta                                              pin  │"
    );
    assert_eq!(
        text[5],
        "│ opened none                                       clear  │"
    );
    assert_eq!(
        text[7],
        "│ │point here, click, or press h                         │ │"
    );
}

#[test]
fn the_demonstration_plugin_hears_no_pointer_event_off_its_pointer_screen() {
    let mut session = open();
    let before = session.frame().text().clone();
    for event in [
        Pointed::Click {
            id: Some(String::from("item:1")),
            count: 1,
            open: None,
        },
        Pointed::Hover(Some(String::from("help"))),
        Pointed::Hover(None),
    ] {
        let screen = session.screen();
        assert_eq!(block_on(session.point(screen, &event)), Delivery::Delivered);
    }
    assert_eq!(session.frame().text(), before);
    keys(&mut session, &["tab"]);
    let screen = session.screen();
    let help = Pointed::Hover(Some(String::from("help")));
    assert_eq!(block_on(session.point(screen, &help)), Delivery::Delivered);
    let dialogs = session.frame().text().clone();
    assert!(dialogs[0].starts_with("╔═ Dialogs"), "{dialogs:?}");
    let left = block_on(session.point(screen, &Pointed::Hover(None)));
    assert_eq!(left, Delivery::Delivered);
    assert_eq!(session.frame().text(), dialogs);
}

#[test]
fn the_demonstration_plugin_s_paste_screen_shows_what_the_input_leaves_to_it() {
    let mut session = open_on(&Manual::default(), SIZE, &["paste"]);
    let pasted = |session: &mut Session<Desktop>, text: &str| {
        block_on(session.press(&Press::Paste(text.to_owned())));
    };
    let screen = |session: &Session<Desktop>| session.frame().text()[..8].to_vec();
    assert_eq!(
        screen(&session),
        [
            "┌─pasted─────────────────────┐  ┌─ Input ─┐",
            "│characters 0, lines 0       │  │ █       │",
            "│nothing pasted yet          │  └─────────┘",
            "└────────────────────────────┘   Enter submit · Esc cancel",
            "",
            "the input takes a paste",
            "",
            "Ctrl+V paste   Up/Down scroll   F2 move focus   Tab timer",
        ]
    );
    pasted(&mut session, "ab\r\ncd");
    assert_eq!(
        screen(&session)[1],
        "│characters 0, lines 0       │  │ abcd█   │"
    );
    keys(&mut session, &["f2"]);
    pasted(&mut session, "one\r\ntwo\tthree\r漢字\u{1b}");
    assert_eq!(
        screen(&session),
        [
            "┌─pasted─────────────────────┐  ┌─ Input ─┐",
            "│characters 16, lines 3      │  │ abcd    │",
            "│0 above, 0 below            │  └─────────┘",
            "│one                         │   Enter submit · Esc cancel",
            "│two  three                  │",
            "│漢字                        │",
            "└────────────────────────────┘",
            "",
        ]
    );
    assert_eq!(session.frame().text()[8], "the screen takes a paste");
    keys(&mut session, &["f2"]);
    pasted(&mut session, "x");
    assert_eq!(
        screen(&session)[1],
        "│characters 16, lines 3      │  │ abcdx█  │"
    );
    keys(&mut session, &["enter", "f2"]);
    pasted(&mut session, "y");
    assert_eq!(
        screen(&session)[1],
        "│characters 1, lines 1       │  │ abcdx   │"
    );
    assert_eq!(session.failure(), None);
}

#[test]
fn the_demonstration_plugin_s_paste_screen_shows_every_line_and_scrolls_to_those_that_do_not_fit() {
    let mut session = open_on(&Manual::default(), SIZE, &["paste"]);
    keys(&mut session, &["f2"]);
    let mut text: Vec<String> = (1..=20).map(|line| format!("line {line}")).collect();
    text.push(String::from(
        "wrapped 漢字 0123456789012345678901234567890123456789",
    ));
    block_on(session.press(&Press::Paste(text.join("\n"))));
    let rows = |session: &Session<Desktop>| -> Vec<String> {
        session.frame().text()[1..19]
            .iter()
            .map(|row| {
                row.chars()
                    .skip(1)
                    .take_while(|character| *character != '│')
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    };
    let lines = |from: usize, to: usize| (from..=to).map(|line| format!("line {line}"));
    let mut expected = vec![
        String::from("characters 202, lines 21"),
        String::from("0 above, 5 below"),
    ];
    expected.extend(lines(1, 16));
    assert_eq!(rows(&session), expected);
    keys(&mut session, &["up", "down", "down", "down", "down"]);
    let mut expected = vec![
        String::from("characters 202, lines 21"),
        String::from("4 above, 1 below"),
    ];
    expected.extend(lines(5, 20));
    assert_eq!(rows(&session), expected);
    keys(&mut session, &["down"; 30]);
    assert_eq!(
        rows(&session)[..4],
        [
            "characters 202, lines 21",
            "20 above, 0 below",
            "wrapped 漢字 012345678901234",
            "5678901234567890123456789",
        ]
    );
    block_on(session.resize(Size {
        columns: 60,
        rows: 9,
    }));
    keys(&mut session, &["up"; 30]);
    assert_eq!(
        session.frame().text()[..4],
        [
            "┌─pasted─────────────────────┐  ┌─ Input ─┐",
            "│characters 202, lines 21    │  │         │",
            "│0 above, 20 below           │  └─────────┘",
            "│line 1                      │   Enter submit · Esc cancel",
        ]
    );
    block_on(session.press(&Press::Paste(String::from("short"))));
    keys(&mut session, &["down"]);
    assert_eq!(
        session.frame().text()[2],
        "│0 above, 0 below            │  └─────────┘"
    );
    assert_eq!(session.failure(), None);
}

#[derive(Clone, Default)]
struct Ticking(Arc<std::sync::atomic::AtomicU64>);

impl Ticking {
    fn advance(&self, milliseconds: u64) {
        self.0
            .fetch_add(milliseconds, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Clock for Ticking {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(std::sync::atomic::Ordering::SeqCst))
    }
}

#[test]
fn the_demonstration_idle_plugin_draws_nothing_new_while_it_polls_until_it_rebuilds() {
    let clock = Ticking::default();
    let mut session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()).timing(Arc::new(clock.clone())),
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("idle.ts")),
                ..Plugin::default()
            },
            name: String::from("idle"),
            args: Vec::new(),
        },
        Rc::new(clock.clone()),
        SIZE,
    ));
    let poll = |session: &mut Session<Desktop>| {
        clock.advance(50);
        assert!(block_on(session.resume()));
        block_on(session.describe());
        session.framed()
    };
    let lines = |session: &Session<Desktop>| session.frame().text()[..5].to_vec();
    assert_eq!(
        lines(&session),
        [
            "keeping: view returns the description it returned before",
            "no key pressed yet",
            "k keep or rebuild   any other key count again",
            "┌─cells────────────────────────────────────────────────────┐",
            "│000 001 002 003 004 005 006 007 008 009 010 011 012 013 01│",
        ]
    );
    let opened = session.framed();
    assert_eq!([(); 3].map(|()| poll(&mut session)), [opened; 3]);
    keys(&mut session, &["a"]);
    assert_eq!(lines(&session)[1], "3 polls before key 1");
    let counted = session.framed();
    assert_ne!(counted, opened);
    assert_eq!(poll(&mut session), counted);
    keys(&mut session, &["k"]);
    assert_eq!(
        lines(&session)[..2],
        [
            "rebuilding: view returns a new description each time",
            "4 polls before key 2",
        ]
    );
    let rebuilt = poll(&mut session);
    assert_ne!(poll(&mut session), rebuilt);
    keys(&mut session, &["k"]);
    let kept = session.framed();
    assert_eq!(poll(&mut session), kept);
    assert_eq!(lines(&session)[1], "6 polls before key 3");
}

#[test]
fn the_demonstration_timer_counts_seconds_with_sleeps_and_a_key_starts_and_stops_it() {
    let clock = Ticking::default();
    let mut session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()).timing(Arc::new(clock.clone())),
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("index.ts")),
                ..Plugin::default()
            },
            name: String::from("demo"),
            args: vec![String::from("timer")],
        },
        Rc::new(clock.clone()),
        SIZE,
    ));
    let lines = |session: &Session<Desktop>| session.frame().text()[..5].to_vec();
    assert_eq!(
        lines(&session),
        [
            "╭─timer────────────────────────────────────────────────────╮",
            "│ 00:00                                                    │",
            "│ stopped                                                  │",
            "╰──────────────────────────────────────────────────────────╯",
            "",
        ]
    );
    assert_eq!(
        session.frame().text()[5],
        "space start or stop   r reset   Tab storage"
    );
    assert_eq!(session.slept(), None);
    keys(&mut session, &["space"]);
    assert_eq!(
        session.frame().text()[2],
        "│ running: tx.sleep wakes the plugin each second           │"
    );
    assert_eq!(session.slept(), Some(Duration::from_secs(1)));
    for second in 1..=61 {
        clock.advance(1000);
        block_on(session.resume());
        block_on(session.describe());
        assert_eq!(session.slept(), Some(Duration::from_secs(1)), "{second}");
    }
    assert_eq!(
        session.frame().text()[1],
        "│ 01:01                                                    │"
    );
    keys(&mut session, &["space", "space"]);
    clock.advance(1000);
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(
        session.frame().text()[1],
        "│ 01:02                                                    │"
    );
    keys(&mut session, &["space"]);
    assert_eq!(
        session.frame().text()[2],
        "│ stopped                                                  │"
    );
    clock.advance(1000);
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(session.slept(), None);
    keys(&mut session, &["r"]);
    assert_eq!(
        session.frame().text()[1],
        "│ 00:00                                                    │"
    );
}

#[derive(Default)]
struct Kept(Mutex<BTreeMap<String, String>>);

fn kept<T: 'static>(value: T) -> Shelving<T> {
    Box::pin(std::future::ready(Ok(value)))
}

impl Shelf for Kept {
    fn read(&self, _: &str, key: &str) -> Shelving<Option<String>> {
        kept(self.0.lock().expect("the values").get(key).cloned())
    }

    fn write(&self, _: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        let outcome = admit(Sizes::default()).map(|()| {
            self.0
                .lock()
                .expect("the values")
                .insert(key.to_owned(), value.to_owned());
        });
        Box::pin(std::future::ready(outcome))
    }

    fn remove(&self, _: &str, key: &str) -> Shelving<()> {
        self.0.lock().expect("the values").remove(key);
        kept(())
    }

    fn keys(&self, _: &str) -> Shelving<Vec<String>> {
        kept(self.0.lock().expect("the values").keys().cloned().collect())
    }
}

#[test]
fn the_demonstration_plugin_keeps_reads_lists_and_removes_values_on_a_screen_of_its_own() {
    let (wake, woken) = mpsc::channel();
    let shelf = Arc::new(Kept::default());
    shelf
        .0
        .lock()
        .expect("the values")
        .insert(String::from("settings"), String::from("1"));
    let engine = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .storing(Arc::clone(&shelf) as Arc<dyn Shelf + Send + Sync>);
    let mut session = block_on(Session::open(
        engine,
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("index.ts")),
                grant: Grant {
                    storage: Some(String::from("demo/demo")),
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("demo"),
            args: vec![String::from("storage")],
        },
        Rc::new(Manual::default()),
        SIZE,
    ));
    assert_eq!(session.failure(), None);
    woken.recv().expect("the draft is looked for");
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(
        session.frame().text()[2..5],
        [
            "│nothing yet                                               │",
            "│draft: empty, n adds a word                               │",
            "│no draft was restored                                     │",
        ]
    );
    keys(&mut session, &["n", "n", "n", "n"]);
    assert!(session.frame().text()[3].starts_with("│draft: kept between runs kept "));
    let mut shown = |name: &str| {
        keys(&mut session, &[name]);
        woken.recv().expect("the storage call completes");
        block_on(session.resume());
        block_on(session.describe());
        session.frame().text()[2].clone()
    };
    assert!(shown("w").starts_with("│write: notes/1 "));
    assert!(shown("w").starts_with("│write: notes/2 "));
    assert!(shown("r").starts_with(r#"│read: {"note":2,"words":["kept","between","runs"]} "#));
    assert!(shown("l").starts_with("│list: notes/1, notes/2, settings "));
    assert!(shown("p").starts_with("│list notes/: notes/1, notes/2 "));
    assert!(shown("d").starts_with("│remove: notes/2 "));
    assert!(shown("r").starts_with("│read: notes/2 is empty "));
    assert_eq!(
        shelf
            .0
            .lock()
            .expect("the values")
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        ["notes/1", "settings"]
    );
}

#[test]
fn the_demonstration_plugin_shows_a_refused_storage_call() {
    let mut session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: Some(String::from("index.ts")),
                grant: Grant::default(),
                ..Plugin::default()
            },
            name: String::from("demo"),
            args: vec![String::from("storage")],
        },
        Rc::new(Manual::default()),
        WIDE,
    ));
    keys(&mut session, &["l"]);
    assert!(
        session.frame().text()[2].starts_with(
            "│list failed: tx.storage is refused: the plugin has not declared the storage capability"
        ),
        "{:?}",
        session.frame().text()
    );
}
