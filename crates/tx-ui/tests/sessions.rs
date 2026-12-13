use std::{fs, path::Path, rc::Rc};

use serde_json::json;
use tempfile::TempDir;
use tx_plugin::{Cause, Desktop, Failure, Limits, Offer, Plugin, block_on};
use tx_ui::{
    First, Home, KEYS, Launch, Modifiers, Press, Reserved, Sessions, Size, Start, Steady, press,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 6,
};

const COUNTER: &str = "let count = 0;\nlet opened = \"\";\ntx.mount({\n  view: (size: Size) => ({ type: \"text\", text: `NAME ${count} ${opened} ${size.columns}x${size.rows}` }),\n  key: () => { count += 1; },\n  open: (args: readonly string[]) => { opened = args.join(\",\"); },\n});\ntx.command(() => { count += 10; });\n";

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
                entry: format!("{name}.ts"),
            },
            name: name.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }
}

fn engine() -> Desktop {
    Desktop::new("3.0.0-test", Limits::default())
}

fn start(home: Home, first: First<<Desktop as tx_plugin::Engine>::Isolate>) -> Sessions<Desktop> {
    block_on(Sessions::start(
        engine(),
        Start { home, first },
        Rc::new(Steady::started()),
        SIZE,
    ))
}

fn shown(sessions: &Sessions<Desktop>) -> String {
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
    block_on(sessions.open(market.launch("board", &[])));
    assert_eq!(shown(&sessions), "board 0 sprint-12 60x6");
}

#[test]
fn reloading_restarts_only_the_plugin_on_screen() {
    let market = Market::new();
    let mut sessions = start(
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
fn a_running_plugin_is_adopted_with_its_state_and_its_arguments() {
    let market = Market::new();
    let mut isolate = engine()
        .start(&market.launch("board", &[]).plugin)
        .expect("the plugin starts");
    isolate
        .call(Offer::Command, "", &[json!({})])
        .expect("the command runs");
    let mut sessions = start(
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
        "",
        KEYS,
    ];
    assert_eq!(shown(&sessions), notice.join("\n"));
    assert_eq!(sessions.plugin(), None);
    for pressed in [key("a"), key("f8"), key("f9")] {
        block_on(sessions.press(&pressed));
    }
    block_on(sessions.image_arrived());
    assert_eq!(shown(&sessions), notice.join("\n"));
    block_on(sessions.resize(Size {
        columns: 14,
        rows: 2,
    }));
    assert_eq!(sessions.frame().size().columns, 14);
    block_on(sessions.open(market.launch("notes", &[])));
    assert_eq!(shown(&sessions), "notes 0  14x2");
    block_on(sessions.resize(SIZE));
    block_on(sessions.image_arrived());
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
