use std::{cell::Cell, cell::RefCell, ffi::OsString, path::PathBuf, rc::Rc, time::Duration};

use tx_plugin::{
    Desktop, DesktopIsolate, Ending, Invocation, Limits, Plugin, Streams, Terminal, Value, block_on,
};
use tx_ui::{Clock, Launch, Modifiers, Session, Size, press, printed};

const SIZE: Size = Size {
    columns: 60,
    rows: 24,
};

const TABLE: [&str; 8] = [
    "host       state     load   region",
    "alpha      up         0.42  eu-west",
    "beta       down          —  eu-west",
    "gamma      up         1.07  us-east",
    "delta      draining  12.50  ap-south",
    "漢字-edge  up         0.03  ap-east",
    "",
    "5 hosts, 1 down",
];

const REFUSED: &str =
    "tx.grid.print is refused: a screen shows a grid as a grid node, and only a command prints one";

fn demo() -> Plugin {
    Plugin {
        marketplace: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo"),
        entry: Some(String::from("index.ts")),
        grant: tx_plugin::Grant::default(),
        ..Plugin::default()
    }
}

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

fn open(clock: &Manual) -> Session<Desktop> {
    block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: demo(),
            name: String::from("demo"),
            args: vec![String::from("grid")],
        },
        Rc::new(clock.clone()),
        SIZE,
    ))
}

fn keys(session: &mut Session<Desktop>, names: &[&str]) {
    for name in names {
        let pressed = press(name, None, Modifiers::default()).expect("a known key");
        block_on(session.press(&pressed));
    }
}

fn settle(session: &mut Session<Desktop>, clock: &Manual) {
    clock.0.set(clock.0.get() + Duration::from_millis(120));
    block_on(session.tick());
}

fn chosen(session: &mut Session<Desktop>, clock: &Manual, downs: usize) {
    for _ in 0..downs {
        keys(session, &["down"]);
    }
    keys(session, &["enter"]);
    settle(session, clock);
}

fn status(session: &Session<Desktop>) -> String {
    let text = session.frame().text();
    text.iter()
        .rev()
        .find(|line| !line.is_empty() && !line.starts_with("Esc back"))
        .cloned()
        .unwrap_or_default()
}

fn stripped(text: &str) -> String {
    let mut kept = String::new();
    let mut escaped = false;
    for found in text.chars() {
        match (escaped, found) {
            (false, '\u{1b}') => escaped = true,
            (false, _) => kept.push(found),
            (true, 'm') => escaped = false,
            (true, _) => {}
        }
    }
    kept
}

#[derive(Clone, Default)]
struct Captured {
    out: Rc<RefCell<String>>,
    err: Rc<RefCell<String>>,
    terminal: Terminal,
}

impl Streams for Captured {
    fn out(&mut self, text: &str) {
        self.out.borrow_mut().push_str(text);
    }

    fn err(&mut self, text: &str) {
        self.err.borrow_mut().push_str(text);
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        let nothing = |_: &str| -> Option<OsString> { None };
        let text = printed(request, &self.terminal, nothing)?;
        self.out(&text);
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

fn isolate() -> DesktopIsolate {
    Desktop::new("3.0.0-test", Limits::default())
        .start(&demo())
        .expect("the demo starts")
}

fn command(args: &[&str], streams: &Captured) -> Ending {
    let invocation = Invocation {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: String::from("/work"),
        terminal: streams.terminal,
    };
    isolate()
        .command(&invocation, Box::new(streams.clone()))
        .expect("the command runs")
}

#[test]
fn the_demonstration_plugin_lists_its_grid_scenarios_and_draws_a_table() {
    let clock = Manual::default();
    let mut session = open(&clock);
    assert_eq!(session.failure(), None);
    assert_eq!(
        session.frame().text()[..8],
        [
            "╔═ Grid ══════════════════════╗",
            "║ a table of hosts            ║",
            "║ tags flowing across         ║",
            "║ an empty grid               ║",
            "║ pick a host, then an action ║",
            "║ ask with tx.grid.select     ║",
            "║ print from the screen       ║",
            "╚═════════════════════════════╝",
        ]
    );
    chosen(&mut session, &clock, 0);
    assert_eq!(session.frame().text()[..8], TABLE);
    keys(&mut session, &["escape"]);
    assert_eq!(session.frame().text()[0], "╔═ Grid ══════════════════════╗");
    chosen(&mut session, &clock, 1);
    assert_eq!(
        session.frame().text()[..5],
        [
            "build    lint     review   triage   watch",
            "deploy   release  test     update",
            "",
            "9 tags",
            "",
        ]
    );
    keys(&mut session, &["escape"]);
    chosen(&mut session, &clock, 2);
    assert_eq!(
        session.frame().text()[..4],
        ["No hosts match.", "", "0 hosts", ""]
    );
    keys(&mut session, &["escape", "escape"]);
    assert_eq!(
        session.frame().text()[1],
        "│> [x] describe a screen as a tree of nodes                │"
    );
}

#[test]
fn the_demonstration_plugin_drives_a_grid_and_acts_on_a_row() {
    let clock = Manual::default();
    let mut session = open(&clock);
    chosen(&mut session, &clock, 3);
    assert_eq!(
        session.frame().text()[..8],
        [
            "╔═ Fleet ════════════════════════════════╗",
            "║ host       state     load   region     ║",
            "║ alpha      up        0.42   eu-west  ▸ ║",
            "║ beta       down      —      eu-west  ▸ ║",
            "║ gamma      up        1.07   us-east  ▸ ║",
            "║ delta      draining  12.50  ap-south   ║",
            "║ 漢字-edge  up        0.03   ap-east  ▸ ║",
            "╚════════════════════════════════════════╝",
        ]
    );
    keys(&mut session, &["enter", "down", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(status(&session), r#"rows-1: value="alpha" action="logs""#);
    chosen(&mut session, &clock, 3);
    keys(&mut session, &["end", "up", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(status(&session), r#"rows-3: value="delta""#);
    chosen(&mut session, &clock, 3);
    keys(&mut session, &["down", "enter", "down", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(status(&session), r#"rows-5: value="beta" action=undefined"#);
    chosen(&mut session, &clock, 3);
    keys(&mut session, &["down", "enter", "escape"]);
    keys(&mut session, &["escape"]);
    assert_eq!(status(&session), "rows-7: cancelled");
}

#[test]
fn the_demonstration_plugin_asks_with_tx_grid_select_and_cannot_print_from_its_screen() {
    let clock = Manual::default();
    let mut session = open(&clock);
    chosen(&mut session, &clock, 4);
    assert_eq!(status(&session), "asking…");
    keys(&mut session, &["down", "enter", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"tx.grid.select: value="beta" action="logs""#
    );
    chosen(&mut session, &clock, 4);
    keys(&mut session, &["down", "enter", "down", "enter"]);
    settle(&mut session, &clock);
    assert_eq!(
        status(&session),
        r#"tx.grid.select: value="beta" action=undefined"#
    );
    chosen(&mut session, &clock, 4);
    keys(&mut session, &["escape"]);
    assert_eq!(status(&session), "tx.grid.select: cancelled");
    chosen(&mut session, &clock, 5);
    assert_eq!(status(&session), REFUSED[..60]);
}

#[test]
fn the_demonstration_command_prints_the_rows_its_screen_draws() {
    let piped = Captured::default();
    assert_eq!(command(&["print"], &piped), Ending::Status(0));
    let out = piped.out.borrow().clone();
    assert_eq!(
        out.lines().next(),
        Some(
            "\u{1b}[1mhost\u{1b}[0m       \u{1b}[1mstate\u{1b}[0m     \u{1b}[1mload\u{1b}[0m   \u{1b}[1mregion\u{1b}[0m"
        )
    );
    assert_eq!(
        out.lines().last(),
        Some("\u{1b}[2m5 hosts, 1 down\u{1b}[0m")
    );
    let printed: Vec<String> = stripped(&out).lines().map(str::to_owned).collect();
    assert_eq!(printed, TABLE);
    let coloured = Captured::default();
    assert_eq!(
        command(&["print", "fleet", "--colour"], &coloured),
        Ending::Status(0)
    );
    let hued = coloured.out.borrow().clone();
    let printed: Vec<String> = stripped(&hued).lines().map(str::to_owned).collect();
    assert_eq!(printed, TABLE);
    let mut lines = hued.lines().map(str::to_owned).collect::<Vec<_>>();
    for (line, code, state) in [
        (1, 32, "up"),
        (2, 31, "down"),
        (3, 32, "up"),
        (4, 33, "draining"),
        (5, 32, "up"),
    ] {
        let cell = format!("\u{1b}[{code}m{state}\u{1b}[0m");
        assert!(lines[line].contains(&cell), "{:?}", lines[line]);
        lines[line] = lines[line].replace(&cell, state);
    }
    assert_eq!(lines, out.lines().collect::<Vec<_>>());
    assert_eq!(*piped.err.borrow(), "");
}

#[test]
fn the_demonstration_command_flows_to_the_terminal_width_and_hands_other_arguments_to_its_screen() {
    let narrow = Captured {
        terminal: Terminal {
            stdout: true,
            columns: Some(30),
            ..Terminal::default()
        },
        ..Captured::default()
    };
    assert_eq!(command(&["print", "tags"], &narrow), Ending::Status(0));
    assert_eq!(
        stripped(&narrow.out.borrow()),
        "build    release  triage\ndeploy   review   update\nlint     test     watch\n\n9 tags\n"
    );
    let empty = Captured::default();
    assert_eq!(command(&["print", "none"], &empty), Ending::Status(0));
    assert_eq!(
        stripped(&empty.out.borrow()),
        "No hosts match.\n\n0 hosts\n"
    );
    let unknown = Captured::default();
    assert_eq!(command(&["print", "nope"], &unknown), Ending::Status(2));
    assert_eq!(
        *unknown.err.borrow(),
        "demo: no grid named nope; try fleet, tags, none\n"
    );
    assert_eq!(*unknown.out.borrow(), "");
    let shown = Captured::default();
    assert_eq!(command(&[], &shown), Ending::Open(Vec::new()));
    assert_eq!(
        command(&["grid"], &shown),
        Ending::Open(vec![String::from("grid")])
    );
    assert_eq!(shown.clone().read(), None);
}
