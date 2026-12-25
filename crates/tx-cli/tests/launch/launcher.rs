use std::{
    fs, thread,
    time::{Duration, Instant},
};

use crate::support::{PATIENCE, Sandbox, Served, standard};

const NAMED: &str =
    "tx.mount({ view: () => ({ type: \"text\", text: \"the chosen plugin\" }) });\n";

const ORCHARD: &str = "tx.mount({ view: () => ({ type: \"text\", text: \"the orchard\" }) });\n";

const HINTS: &str = " ↑↓ move · Enter select · type to filter · Esc cancel";

const EVERY: [&str; 9] = [
    "╔═ Plugins ═══════════════════════════════════╗",
    "║ zebra    Counts the stripes                 ║",
    "║ apple    Peels fruit                        ║",
    "║ plain                                       ║",
    "║ web      Serves plugins' faces as web pages ║",
    "║ notes    Keeps notes while its server runs  ║",
    "║ orchard  Grows apples and counters          ║",
    "╚═ ›   ═══════════════════════════════════════╝",
    HINTS,
];

fn alone() -> Sandbox {
    let sandbox = Sandbox::new();
    let [launcher, list] = ["index.ts", "list.ts"].map(|name| {
        fs::read_to_string(standard().join("plugins/launcher").join(name)).expect("the launcher")
    });
    sandbox.marketplace(
        "only",
        r#"{"name": "launcher", "entry": "index.ts", "home": true, "capabilities": {"plugins": true}}"#,
        &[("index.ts", &launcher), ("list.ts", &list)],
    );
    sandbox.approved("only");
    sandbox
}

fn installed() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.with_standard();
    furnished(sandbox)
}

fn furnished(sandbox: Sandbox) -> Sandbox {
    sandbox.marketplace(
        "alpha",
        r#"{"name": "zebra", "entry": "named.ts", "description": "Counts the stripes"},
           {"name": "page", "web": "named.ts", "description": "Counts for a browser alone"},
           {"name": "apple", "entry": "named.ts", "description": "Peels fruit"},
           {"name": "plain", "entry": "named.ts"}"#,
        &[("named.ts", NAMED)],
    );
    sandbox.marketplace(
        "tools",
        r#"{"name": "orchard", "entry": "orchard.ts", "description": "Grows apples and counters"}"#,
        &[("orchard.ts", ORCHARD)],
    );
    sandbox
}

fn rows(screen: &str) -> Vec<String> {
    screen
        .trim_end()
        .lines()
        .map(|line| line.replace('█', " "))
        .collect()
}

fn shows(served: &Served, expected: &[&str]) {
    let started = Instant::now();
    loop {
        let shown = rows(&served.screen());
        if shown == expected {
            return;
        }
        assert!(
            started.elapsed() < PATIENCE,
            "expected\n{}\nbut the screen stayed\n{}",
            expected.join("\n"),
            shown.join("\n")
        );
        thread::sleep(Duration::from_millis(50));
    }
}

fn removed(served: &Served, marketplace: &str) {
    let ran = served.sandbox.run(&["marketplace", "remove", marketplace]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
}

#[test]
fn the_launcher_lists_every_other_plugin_with_an_entry_in_order_with_its_description() {
    let served = installed().serve(&[]);
    shows(&served, &EVERY);
}

#[test]
fn typing_narrows_the_launcher_by_name_and_by_description_until_escape_clears_it() {
    let served = installed().serve(&[]);
    shows(&served, &EVERY);
    served.ok(&["type", "ZEB"]);
    shows(
        &served,
        &[
            "╔═ Plugins ═════════════════╗",
            "║ zebra  Counts the stripes ║",
            "╚═ › ZEB  ══════════════════╝",
            HINTS,
        ],
    );
    served.ok(&["key", "escape"]);
    shows(&served, &EVERY);
    served.ok(&["type", "fruit"]);
    shows(
        &served,
        &[
            "╔═ Plugins ══════════╗",
            "║ apple  Peels fruit ║",
            "╚═ › fruit  ═════════╝",
            HINTS,
        ],
    );
    served.ok(&["key", "escape"]);
    shows(&served, &EVERY);
    served.ok(&["type", "apple"]);
    shows(
        &served,
        &[
            "╔═ Plugins ══════════════════════════╗",
            "║ apple    Peels fruit               ║",
            "║ orchard  Grows apples and counters ║",
            "╚═ › apple  ═════════════════════════╝",
            HINTS,
        ],
    );
}

#[test]
fn terms_from_the_name_and_the_description_narrow_the_launcher_together_in_either_order() {
    let served = installed().serve(&[]);
    for (typed, filter) in [
        ("apple peels", "╚═ › apple peels  ═══╝"),
        ("peels apple", "╚═ › peels apple  ═══╝"),
    ] {
        shows(&served, &EVERY);
        served.ok(&["type", typed]);
        shows(
            &served,
            &[
                "╔═ Plugins ══════════╗",
                "║ apple  Peels fruit ║",
                filter,
                HINTS,
            ],
        );
        served.ok(&["key", "escape"]);
    }
}

#[test]
fn the_launcher_says_when_nothing_matches_and_enter_then_opens_nothing() {
    let served = installed().serve(&[]);
    shows(&served, &EVERY);
    let unmatched = [
        "╔═ Plugins ═══╗",
        "║ no match    ║",
        "╚═ › browser  ╝",
        HINTS,
    ];
    served.ok(&["type", "browser"]);
    shows(&served, &unmatched);
    served.ok(&["key", "enter"]);
    shows(&served, &unmatched);
}

#[test]
fn enter_opens_the_chosen_plugin_and_f9_returns_to_the_whole_list() {
    let served = installed().serve(&[]);
    shows(&served, &EVERY);
    served.ok(&["type", "apple"]);
    served.ok(&["key", "down"]);
    served.ok(&["key", "enter"]);
    shows(&served, &["the orchard"]);
    served.ok(&["key", "f9"]);
    shows(&served, &EVERY);
    served.ok(&["key", "enter"]);
    shows(&served, &["the chosen plugin"]);
}

#[test]
fn with_no_other_plugin_the_launcher_says_so_and_how_to_add_one_and_f8_lists_it() {
    let served = alone().serve(&[]);
    shows(
        &served,
        &[
            "No other plugin with a screen is installed.",
            "On the desktop, tx marketplace add <source> adds plugins. Then press F8.",
        ],
    );
    served.sandbox.marketplace(
        "tools",
        r#"{"name": "notes", "entry": "named.ts"}"#,
        &[("named.ts", NAMED)],
    );
    served.ok(&["key", "f8"]);
    shows(
        &served,
        &["╔═ Plugins ═╗", "║ notes     ║", "╚═ ›   ═════╝", HINTS],
    );
}

#[test]
fn choosing_a_plugin_that_has_gone_says_so_and_lists_what_is_left() {
    let served = furnished(alone()).serve(&[]);
    shows(
        &served,
        &[
            "╔═ Plugins ══════════════════════════╗",
            "║ zebra    Counts the stripes        ║",
            "║ apple    Peels fruit               ║",
            "║ plain                              ║",
            "║ orchard  Grows apples and counters ║",
            "╚═ ›   ══════════════════════════════╝",
            HINTS,
        ],
    );
    removed(&served, "alpha");
    served.ok(&["key", "enter"]);
    shows(
        &served,
        &[
            "╔═ tx.plugins.open is refused: no plugin is named \"zebra\" ═╗",
            "║ orchard  Grows apples and counters                       ║",
            "╚═ ›   ════════════════════════════════════════════════════╝",
            HINTS,
        ],
    );
    served.ok(&["key", "enter"]);
    shows(&served, &["the orchard"]);
    served.ok(&["key", "f9"]);
    shows(
        &served,
        &[
            "╔═ Plugins ══════════════════════════╗",
            "║ orchard  Grows apples and counters ║",
            "╚═ ›   ══════════════════════════════╝",
            HINTS,
        ],
    );
    removed(&served, "tools");
    served.ok(&["key", "enter"]);
    shows(
        &served,
        &[
            "tx.plugins.open is refused: no plugin is named \"orchard\"",
            "No other plugin with a screen is installed.",
            "On the desktop, tx marketplace add <source> adds plugins. Then press F8.",
        ],
    );
}
