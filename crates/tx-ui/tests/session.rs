use std::{
    cell::Cell,
    collections::VecDeque,
    fs,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{Cause, Desktop, Failure, Limits, Plugin, Position, SHORTEST_SLEEP, block_on};
use tx_ui::{
    Aim, Appearance, Approval, Arrival, CELL, Clock, Color, Directory, Fingerprint, First, Frame,
    Glyph, Home, Hue, Inbox, Ink, Input, KEYS, Launch, Message, Modifier, Modifiers, Opening,
    Pacer, Pointed, Press, Reserved, Session, Sessions, Size, Source, Start, Steady, Theme, Update,
    Variable, Waited, Waiting, diagnostic, layout, press, serve, unclaimed, unclaimed_on_the_web,
    width,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 8,
};

const TALL: Size = Size {
    columns: 60,
    rows: 16,
};

struct Market {
    directory: TempDir,
}

struct Served(Launch);

impl Directory for Served {
    fn open(&self, _: &str) -> Opening {
        Opening::Launch(self.0.clone())
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        Ok(())
    }
}

impl Market {
    fn new(source: &str) -> Self {
        let market = Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
        };
        market.write(source);
        market
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn write(&self, source: &str) {
        fs::write(self.root().join("index.ts"), source).expect("the entry is written");
    }

    fn launch(&self, args: &[&str]) -> Launch {
        Launch {
            plugin: Plugin {
                marketplace: self.root().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant: tx_plugin::Grant::default(),
                ..Plugin::default()
            },
            name: String::from("sample"),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    fn open_with(&self, args: &[&str], clock: &Manual) -> Session<Desktop> {
        block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            self.launch(args),
            Rc::new(clock.clone()),
            SIZE,
        ))
    }

    fn open(&self) -> Session<Desktop> {
        self.open_with(&[], &Manual::default())
    }

    fn sessions_tall(&self, clock: &Manual) -> Sessions<Desktop> {
        block_on(Sessions::start(
            Desktop::new("3.0.0-test", Limits::default()),
            Start {
                driven: false,
                home: Home::Unclaimed,
                first: First::Plugin(self.launch(&[])),
            },
            Rc::new(clock.clone()),
            Box::new(Served(self.launch(&[]))),
            TALL,
        ))
    }

    fn open_tall(&self, clock: &Manual) -> Session<Desktop> {
        block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            self.launch(&[]),
            Rc::new(clock.clone()),
            TALL,
        ))
    }
}

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Manual {
    fn advance(&self, by: Duration) {
        self.0.set(self.0.get() + by);
    }
}

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a key the table knows")
}

fn shown(session: &Session<Desktop>) -> Vec<String> {
    session.frame().text()
}

fn arrival(run: u64) -> Arrival {
    Arrival {
        run,
        source: Fingerprint::of(&Source::Asset(String::from("a.png"))),
        size: None,
    }
}

fn first(session: &Session<Desktop>) -> String {
    shown(session).into_iter().next().unwrap_or_default()
}

const COUNTER: &str = "let count = 0;\nconst seen: string[] = [];\ntx.mount({\n  view: () => ({ type: \"text\", text: `count ${count} keys ${seen.join(\",\")}` }),\n  key: (key: Key) => { count += 1; seen.push(key.key); },\n});\n";

#[test]
fn the_screen_follows_the_plugin_state_without_a_redraw_request() {
    let mut session = Market::new(COUNTER).open();
    assert_eq!(first(&session), "count 0 keys");
    block_on(session.press(&key("a")));
    block_on(session.press(&key("down")));
    assert_eq!(first(&session), "count 2 keys a,down");
    assert_eq!(session.failure(), None);
}

#[test]
fn reserved_keys_never_reach_the_plugin() {
    let mut session = Market::new(COUNTER).open();
    block_on(session.press(&key("f9")));
    block_on(session.press(&key("f10")));
    block_on(session.press(&Press::Reserved(Reserved::Home)));
    let copy = Modifiers::default()
        .with(Modifier::Ctrl, true)
        .with(Modifier::Shift, true);
    block_on(session.press(&press("c", Some("C"), copy).expect("a key the table knows")));
    block_on(session.press(&Press::Reserved(Reserved::Copy)));
    assert_eq!(first(&session), "count 0 keys");
}

#[test]
fn reloading_discards_the_state_and_reads_the_source_again() {
    let market = Market::new(COUNTER);
    let mut session = market.open();
    block_on(session.press(&key("a")));
    assert_eq!(first(&session), "count 1 keys a");
    market.write(&COUNTER.replace("count ${count}", "edited ${count}"));
    block_on(session.press(&key("f8")));
    assert_eq!(first(&session), "edited 0 keys");
}

#[test]
fn the_view_is_given_the_space_available_and_follows_a_resize() {
    let mut session = Market::new(
        "tx.mount({ view: (size: Size) => ({ type: \"text\", text: \"-\".repeat(size.columns) + `\\n${size.rows}` }) });\n",
    )
    .open();
    assert_eq!(shown(&session).first().map(String::len), Some(60));
    block_on(session.resize(Size {
        columns: 12,
        rows: 3,
    }));
    assert_eq!(
        shown(&session),
        ["-".repeat(12), String::from("3"), String::new()]
    );
    assert_eq!(
        session.frame().size(),
        Size {
            columns: 12,
            rows: 3
        }
    );
}

#[test]
fn a_frozen_view_returned_again_is_laid_out_again_only_when_the_space_changes() {
    let mut session = Market::new(
        "const kept = Object.freeze({ type: \"rule\" });\ntx.mount({ view: () => kept });\n",
    )
    .open();
    let opened = session.framed();
    block_on(session.delivered());
    assert_eq!(session.framed(), opened);
    block_on(session.resize(Size {
        columns: 5,
        rows: 1,
    }));
    assert_ne!(session.framed(), opened);
    assert_eq!(first(&session), "─────");
}

#[test]
fn a_new_description_is_asked_for_after_a_delivered_result_or_an_arrived_image() {
    let mut session = Market::new(
        "let views = 0;\ntx.mount({ view: () => { views += 1; return { type: \"text\", text: String(views) }; } });\n",
    )
    .open();
    assert_eq!(first(&session), "1");
    block_on(session.delivered());
    assert_eq!(first(&session), "2");
    block_on(session.image_arrived(&arrival(session.run())));
    assert_eq!(first(&session), "3");
    block_on(session.resize(SIZE));
    assert_eq!(first(&session), "3");
}

#[test]
fn arguments_reach_open_before_the_first_view() {
    let source = "let opened = \"never\";\ntx.mount({\n  view: () => ({ type: \"text\", text: opened }),\n  open: (args: readonly string[]) => { if (args.length === 0) { throw new Error(\"no arguments\"); } opened = args.join(\" \"); },\n});\n";
    let market = Market::new(source);
    assert_eq!(
        first(&market.open_with(&["a", "b c"], &Manual::default())),
        "a b c"
    );
    assert_eq!(first(&market.open()), "never");
    let silent = Market::new("tx.mount({ view: () => ({ type: \"text\", text: \"shown\" }) });\n");
    assert_eq!(
        first(&silent.open_with(&["ignored"], &Manual::default())),
        "shown"
    );
}

#[test]
fn an_invalid_description_is_refused_whole_and_named_on_the_failure_screen() {
    let market = Market::new(
        "tx.mount({ view: () => ({ type: \"col\", children: [{ type: \"text\", text: \"drawn?\" }, { type: \"box\", children: [{ type: \"tabel\" }] }] }) as unknown as Node, key: () => { throw new Error(\"unreachable\"); } });\n",
    );
    let mut session = market.open();
    let text = shown(&session);
    assert!(!text.iter().any(|line| line.contains("drawn?")), "{text:?}");
    assert_eq!(text.first().map(String::as_str), Some("sample failed"));
    assert_eq!(
        text.get(1..3).map(<[String]>::concat),
        Some(String::from(
            "the plugin described an invalid screen: root.children[1].children[0] has the unknown type \"tabel\""
        ))
    );
    assert!(text.iter().any(|line| line == KEYS), "{text:?}");
    block_on(session.press(&key("a")));
    assert_eq!(shown(&session), text);
    block_on(session.resize(Size {
        columns: 11,
        rows: 2,
    }));
    assert_eq!(shown(&session), ["sample fail", "F8 reload"]);
}

#[test]
fn an_exception_in_view_shows_its_message_and_position_and_reload_retries() {
    let market = Market::new(
        "const broken = true;\ntx.mount({\n  view: (): Node => {\n    if (broken) { throw new Error(\"view broke\"); }\n    return { type: \"text\", text: \"fine\" };\n  },\n});\n",
    );
    let mut session = market.open();
    assert_eq!(
        shown(&session),
        [
            "sample failed",
            "Error: view broke",
            "at index.ts:4:29",
            "",
            KEYS,
            "",
            "",
            ""
        ]
    );
    market.write("tx.mount({ view: () => ({ type: \"text\", text: \"fine\" }) });\n");
    block_on(session.press(&key("f8")));
    assert_eq!(first(&session), "fine");
    assert_eq!(session.failure(), None);
}

#[test]
fn a_view_that_returns_a_pending_promise_fails() {
    let session =
        Market::new("tx.mount({ view: () => new Promise<Node>(() => {}) as unknown as Node });\n")
            .open();
    assert_eq!(
        session.failure().map(|failure| failure.message.as_str()),
        Some("the screen's view returned a promise that has not settled, not a description")
    );
}

#[test]
fn the_failure_screen_shows_no_host_path() {
    let market = Market::new("tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\n");
    let mut launch = market.launch(&[]);
    launch.plugin.marketplace = market.root().join("missing");
    let session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        launch,
        Rc::new(Steady::started()),
        Size {
            columns: 200,
            rows: 6,
        },
    ));
    let text = shown(&session).join("\n");
    let root = market.root().display().to_string();
    assert!(!text.contains(&root), "{text}");
    assert!(
        text.contains("cannot open the marketplace <marketplace>"),
        "{text}"
    );
    assert!(
        session
            .failure()
            .is_some_and(|failure| failure.message.contains(&root))
    );
}

#[test]
fn with_no_home_claim_the_host_says_so_how_to_open_a_plugin_or_add_a_launcher_and_names_the_reserved_keys()
 {
    assert_eq!(
        layout(
            &unclaimed(),
            Size {
                columns: 70,
                rows: 5
            },
            &Theme::DEFAULT,
        )
        .text(),
        [
            "tx: no plugin claims the home screen",
            "Run tx <plugin> [arguments] to open a plugin by name.",
            "Run tx marketplace add fx/tx to install a launcher.",
            "",
            KEYS
        ]
    );
}

#[test]
fn on_the_web_with_no_plugin_the_host_names_the_address_parameter() {
    assert_eq!(
        layout(
            &unclaimed_on_the_web(),
            Size {
                columns: 70,
                rows: 4
            },
            &Theme::DEFAULT,
        )
        .text(),
        [
            "tx: no plugin claims the home screen",
            "Add ?plugin=<name> to the address to open a plugin by name.",
            "",
            KEYS
        ]
    );
}

#[test]
fn failures_in_key_event_and_open_replace_the_screen() {
    let throwing = |member: &str, view: &str| {
        Market::new(&format!(
            "tx.mount({{ view: () => ({view}) as unknown as Node, {member}: () => {{ throw new Error(\"{member} broke\"); }} }});\n"
        ))
    };
    let text = "{ type: \"text\", text: \"\" }";
    let mut keyed = throwing("key", text).open();
    block_on(keyed.press(&key("a")));
    assert_eq!(failed(&keyed), Some("Error: key broke"));
    let input = "{ type: \"input\", id: \"p\", focus: true, request: { message: \"Name\" } }";
    let clock = Manual::default();
    let mut evented = throwing("event", input).open_with(&[], &clock);
    block_on(evented.press(&key("enter")));
    clock.advance(Duration::from_secs(1));
    block_on(evented.tick());
    assert_eq!(failed(&evented), Some("Error: event broke"));
    let opened = throwing("open", text).open_with(&["a"], &Manual::default());
    assert_eq!(failed(&opened), Some("Error: open broke"));
}

#[test]
fn a_description_that_is_not_plain_data_fails_with_the_path_to_it() {
    let cases = [
        (
            "class Text { type = \"text\"; text = \"classy\"; }\ntx.mount({ view: () => ({ type: \"col\", children: [new Text()] }) as unknown as Node });\n",
            "root.children[0] is an instance of Text",
        ),
        (
            "tx.mount({ view: () => ({ type: \"text\", text: \"x\", onClick: () => 1 }) as unknown as Node });\n",
            "root.onClick is a function",
        ),
        (
            "tx.mount({ view: () => ({ type: \"text\", text: \"x\", toJSON: () => ({ type: \"text\", text: \"y\" }) }) as unknown as Node });\n",
            "root.toJSON is a function",
        ),
        (
            "const node: { type: string; children: unknown[] } = { type: \"col\", children: [] };\nnode.children.push({ type: \"box\", children: [node] });\ntx.mount({ view: () => node as unknown as Node });\n",
            "root.children[0].children[0] refers to a node that contains it",
        ),
        (
            "tx.mount({ view: () => ({ type: \"text\", text: \"x\", at: new Date(0) }) as unknown as Node });\n",
            "root.at is an instance of Date",
        ),
        (
            "tx.mount({ view: () => ({ type: \"row\", children: [{ type: \"text\", text: \"x\", id: Symbol(\"s\") }] }) as unknown as Node });\n",
            "root.children[0].id is a symbol",
        ),
        (
            "tx.mount({ view: () => ({ type: \"text\", text: \"x\", n: 1n }) as unknown as Node });\n",
            "root.n is a bigint",
        ),
        (
            "class Many extends Array<unknown> {}\ntx.mount({ view: () => ({ type: \"col\", children: Many.of({ type: \"text\", text: \"x\" }) }) as unknown as Node });\n",
            "root.children is not a plain array",
        ),
        (
            "tx.mount({ view: () => ({ type: \"col\", children: [Object.create(Object.create(null))] }) as unknown as Node });\n",
            "root.children[0] is not a plain object",
        ),
        (
            "tx.mount({ view: () => ({ type: \"col\", children: new Proxy([], { get: (target: unknown[], key: string | symbol): unknown => (key === \"length\" ? \"many\" : Reflect.get(target, key)) }) }) as unknown as Node });\n",
            "root.children is not a plain array",
        ),
        (
            "tx.mount({ view: () => { const children: unknown[] = [{ type: \"text\", text: \"x\" }]; Object.assign(children, { extra: () => 1 }); return { type: \"col\", children } as unknown as Node; } });\n",
            "root.children is not a plain array",
        ),
        (
            "tx.mount({ view: () => { const children: unknown[] = [{ type: \"text\", text: \"x\" }]; Object.assign(children, { extra: \"plain\" }); return { type: \"col\", children } as unknown as Node; } });\n",
            "root.children is not a plain array",
        ),
        (
            "tx.mount({ view: () => { const children: unknown[] = [{ type: \"text\", text: \"x\" }]; Object.assign(children, { \"01\": 1 }); return { type: \"col\", children } as unknown as Node; } });\n",
            "root.children is not a plain array",
        ),
        (
            "tx.mount({ view: () => ({ type: \"col\", gap: Number.NaN, children: [{ type: \"text\", text: undefined }, { type: \"row\", children: [{ type: \"text\", text: \"x\", at: [0, () => 1] }] }] }) as unknown as Node });\n",
            "root.children[1].children[0].at[1] is a function",
        ),
        (
            "tx.mount({ view: () => { const node: Record<string, unknown> = { type: \"col\", gap: undefined, children: [] }; node.children = [{ type: \"box\", [\"__proto__\"]: [node] }]; return node as unknown as Node; } });\n",
            "root.children[0].__proto__[0] refers to a node that contains it",
        ),
    ];
    for (source, path) in cases {
        let session = Market::new(source).open();
        assert_eq!(
            session.failure().map(|failure| failure.message.clone()),
            Some(format!(
                "the plugin returned a value that is not plain data: {path}"
            )),
            "{source}"
        );
    }
}

#[test]
fn plain_data_may_share_a_node_and_leave_members_undefined() {
    let session = Market::new(
        "const shared = { type: \"text\", text: \"twice\" };\ntx.mount({ view: () => ({ type: \"col\", fg: undefined, children: [shared, Object.assign(Object.create(null), shared)] }) as unknown as Node });\n",
    )
    .open();
    assert_eq!(session.failure(), None);
    assert_eq!(shown(&session)[..2], ["twice", "twice"]);
}

#[test]
fn what_a_key_handler_returns_is_not_read() {
    let mut session = Market::new(
        "let pressed = 0;\ntx.mount({ view: () => ({ type: \"text\", text: `pressed ${pressed}` }), key: () => { pressed += 1; return new Map(); } });\n",
    )
    .open();
    block_on(session.press(&key("a")));
    assert_eq!(session.failure(), None);
    assert_eq!(first(&session), "pressed 1");
}

#[test]
fn a_message_longer_than_the_window_leaves_the_name_and_the_keys_in_view() {
    let market = Market::new(
        "tx.mount({ view: (): Node => { throw new Error(\"long \".repeat(200)); } });\n",
    );
    let mut session = market.open();
    let text = shown(&session);
    assert_eq!(text.len(), usize::from(SIZE.rows));
    assert_eq!(text[0], "sample failed");
    assert!(text[1].starts_with("Error: long long"), "{text:?}");
    assert!(text[6].starts_with("g long long"), "{text:?}");
    assert_eq!(text[7], KEYS);
    for rows in [3, 2] {
        block_on(session.resize(Size { columns: 60, rows }));
        let text = shown(&session);
        assert_eq!(text.first().map(String::as_str), Some("sample failed"));
        assert_eq!(text.last().map(String::as_str), Some(KEYS), "{rows}");
    }
    block_on(session.resize(Size {
        columns: 60,
        rows: 1,
    }));
    assert_eq!(shown(&session), [KEYS]);
}

fn keyed(name: &str) -> Input {
    Input::Press(key(name))
}

#[test]
fn each_key_is_answered_and_drawn_before_the_next_is_delivered() {
    let market = Market::new(COUNTER);
    let mut session = market.open();
    let mut pacer = Pacer::default();
    let mut drawn = Vec::new();
    let mut deliver = |session: &mut Session<Desktop>, input: Option<Input>| {
        if let Some(Input::Press(press)) = input {
            block_on(session.press(&press));
            drawn.push(first(session));
        }
    };
    let delivered = pacer.input(keyed("a"));
    assert_eq!(delivered, Some(keyed("a")));
    deliver(&mut session, delivered);
    assert_eq!(pacer.input(keyed("b")), None);
    assert_eq!(pacer.input(keyed("c")), None);
    assert_eq!(first(&session), "count 1 keys a");
    let next = pacer.presented();
    assert_eq!(next, Some(keyed("b")));
    deliver(&mut session, next);
    let next = pacer.presented();
    assert_eq!(next, Some(keyed("c")));
    deliver(&mut session, next);
    assert_eq!(pacer.presented(), None);
    assert_eq!(
        drawn,
        ["count 1 keys a", "count 2 keys a,b", "count 3 keys a,b,c"]
    );
    assert_eq!(pacer.input(keyed("d")), Some(keyed("d")));
}

#[test]
fn an_input_asked_again_goes_ahead_of_the_inputs_already_waiting() {
    let mut pacer = Pacer::default();
    let again = Input::Pointer(Aim::Hover {
        screen: None,
        at: None,
    });
    assert_eq!(pacer.again(again.clone()), Some(again.clone()));
    assert_eq!(pacer.input(keyed("a")), None);
    assert_eq!(pacer.again(again.clone()), None);
    assert_eq!(pacer.presented(), Some(again));
    assert_eq!(pacer.presented(), Some(keyed("a")));
    assert_eq!(pacer.presented(), None);
}

#[test]
fn reload_waits_for_the_key_being_answered_and_drops_the_keys_behind_it() {
    let mut pacer = Pacer::default();
    let reload = keyed("f8");
    let click = Input::Pointer(Aim::Hover {
        screen: None,
        at: None,
    });
    assert_eq!(pacer.input(keyed("a")), Some(keyed("a")));
    assert_eq!(pacer.input(keyed("b")), None);
    assert_eq!(pacer.input(click.clone()), None);
    assert_eq!(pacer.input(reload.clone()), None);
    assert_eq!(pacer.input(keyed("c")), None);
    assert_eq!(pacer.presented(), Some(reload));
    assert_eq!(pacer.presented(), Some(keyed("c")));
    assert_eq!(pacer.presented(), None);
    assert_eq!(pacer.presented(), None);
    assert_eq!(pacer.input(keyed("f8")), Some(keyed("f8")));
    assert_eq!(pacer.input(click.clone()), None);
    assert_eq!(pacer.presented(), Some(click));
}

#[test]
fn a_description_is_read_once_and_drawn_exactly_as_it_was_checked() {
    let cases = [
        (
            "let reads = 0;\ntx.mount({ view: () => { reads = 0; return { type: \"text\", get text(): unknown { reads += 1; if (reads === 1) { return \"first read\"; } return () => 1; } } as unknown as Node; } });\n",
            "first read",
        ),
        (
            "tx.mount({ view: () => { const node = { type: \"text\", text: \"as checked\" }; Object.defineProperty(node, \"toJSON\", { value: () => ({ type: \"text\", text: \"swapped\" }), enumerable: false }); return node as Node; } });\n",
            "as checked",
        ),
        (
            "tx.mount({ view: () => { let reads = 0; return new Proxy({ type: \"text\", text: \"\" }, { get: (target: Record<string, unknown>, key: string | symbol): unknown => { if (key !== \"text\") { return Reflect.get(target, key); } reads += 1; if (reads === 1) { return \"proxied once\"; } return () => 1; } }) as unknown as Node; } });\n",
            "proxied once",
        ),
        (
            "Object.defineProperty(Array.prototype, \"toJSON\", { value: () => [{ type: \"text\", text: \"hooked\" }] });\nObject.defineProperty(Object.prototype, \"toJSON\", { value: () => ({ type: \"text\", text: \"hooked\" }), writable: true });\nObject.keys = (): string[] => [];\nReflect.get = (): unknown => \"hooked\";\nArray.isArray = (_: unknown): _ is unknown[] => false;\nArray.prototype[Symbol.iterator] = function* (): Generator<never> {};\ntx.mount({ view: () => Object.assign(Object.create(null), { type: \"col\", children: [Object.assign(Object.create(null), { type: \"text\", text: \"not hooked\" })] }) as Node });\n",
            "not hooked",
        ),
    ];
    for (source, text) in cases {
        let session = Market::new(source).open();
        assert_eq!(session.failure(), None, "{source}");
        assert_eq!(first(&session), text, "{source}");
    }
}

#[test]
fn a_getter_that_reads_as_something_not_plain_is_refused_with_its_path() {
    let session = Market::new(
        "tx.mount({ view: () => ({ type: \"col\", children: [{ type: \"text\", get text(): unknown { return Symbol(\"s\"); } }] }) as unknown as Node });\n",
    )
    .open();
    assert_eq!(
        session.failure().map(|failure| failure.message.as_str()),
        Some(
            "the plugin returned a value that is not plain data: root.children[0].text is a symbol"
        )
    );
}

#[test]
fn the_host_screens_take_every_appearance_from_the_theme() {
    let mut theme = Theme::DEFAULT;
    theme.variables.strong = Appearance {
        hue: Some(Hue::Yellow),
        ..Appearance::default()
    };
    theme.variables.content.hue = Some(Hue::Green);
    theme.variables.chrome.hue = Some(Hue::Blue);
    let size = Size {
        columns: 70,
        rows: 5,
    };
    let failure = Failure {
        cause: Cause::Exception,
        message: String::from("it broke"),
        position: None,
    };
    for (shown, keys) in [
        (unclaimed(), 4),
        (
            diagnostic("sample", &failure, Path::new("/nowhere"), size),
            3,
        ),
    ] {
        let frame = layout(&shown, size, &theme);
        let ink = |row: u16| frame.cell(0, row).map(|cell| cell.ink);
        assert_eq!(ink(0), Some(theme.paint(Variable::Strong, None)));
        assert_eq!(ink(1), Some(theme.paint(Variable::Content, None)));
        assert_eq!(ink(keys), Some(theme.paint(Variable::Chrome, None)));
    }
}

fn screen(position: bool, message: &str, rows: u16) -> Vec<String> {
    let failure = Failure {
        cause: Cause::Exception,
        message: message.to_owned(),
        position: position.then(|| Position {
            file: String::from("index.ts"),
            line: 3,
            column: 7,
        }),
    };
    let size = Size { columns: 40, rows };
    layout(
        &diagnostic("sample", &failure, Path::new("/nowhere"), size),
        size,
        &Theme::DEFAULT,
    )
    .text()
}

#[test]
fn a_short_failure_screen_drops_the_spacer_then_the_position_before_the_message() {
    let with = |rows| screen(true, "it broke", rows);
    let without = |rows| screen(false, "it broke", rows);
    assert_eq!(
        with(5),
        ["sample failed", "it broke", "at index.ts:3:7", "", KEYS]
    );
    assert_eq!(
        with(4),
        ["sample failed", "it broke", "at index.ts:3:7", KEYS]
    );
    assert_eq!(with(3), ["sample failed", "it broke", KEYS]);
    assert_eq!(with(2), ["sample failed", KEYS]);
    assert_eq!(without(4), ["sample failed", "it broke", "", KEYS]);
    assert_eq!(without(3), ["sample failed", "it broke", KEYS]);
    assert_eq!(without(2), ["sample failed", KEYS]);
}

#[test]
fn a_long_message_is_cut_only_after_the_spacer_and_the_position_are_gone() {
    let message = "one\ntwo\nthree";
    assert_eq!(
        screen(true, message, 6),
        [
            "sample failed",
            "one",
            "two",
            "three",
            "at index.ts:3:7",
            KEYS
        ]
    );
    assert_eq!(
        screen(true, message, 5),
        ["sample failed", "one", "two", "three", KEYS]
    );
    assert_eq!(
        screen(true, message, 4),
        ["sample failed", "one", "two", KEYS]
    );
    assert_eq!(
        screen(false, message, 4),
        ["sample failed", "one", "two", KEYS]
    );
}

#[test]
fn holes_read_as_nothing_and_symbol_keyed_members_are_never_read() {
    let session = Market::new(
        "tx.mount({ view: () => { const node = { type: \"col\", gap: 0, children: [{ type: \"text\", text: \"after a hole\" }] }; Object.assign(node, { [Symbol(\"hidden\")]: () => 1 }); const holey: unknown[] = []; holey[2] = { type: \"text\", text: \"x\" }; Object.assign(node.children[0] ?? {}, { [Symbol(\"also\")]: new Map() }); return { type: \"col\", children: [node, { type: \"row\", children: holey }] } as unknown as Node; } });\n",
    )
    .open();
    assert_eq!(
        session.failure().map(|failure| failure.message.as_str()),
        Some(
            "the plugin described an invalid screen: root.children[1].children[0] is null, not a node"
        )
    );
    let session = Market::new(
        "tx.mount({ view: () => { const node = { type: \"text\", text: \"symbols ignored\" }; Object.assign(node, { [Symbol(\"hidden\")]: () => 1 }); return node as Node; } });\n",
    )
    .open();
    assert_eq!(session.failure(), None);
    assert_eq!(first(&session), "symbols ignored");
}

fn typed(text: &str) -> Vec<Press> {
    text.chars()
        .map(|typed| {
            let name = typed.to_string();
            press(&name, Some(&name), Modifiers::default()).expect("a key the table knows")
        })
        .collect()
}

fn presses(session: &mut Session<Desktop>, presses: &[Press]) {
    for each in presses {
        block_on(session.press(each));
    }
}

fn ctrl_v() -> Press {
    press(
        "v",
        Some("v"),
        Modifiers::default().with(Modifier::Ctrl, true),
    )
    .expect("a key the table knows")
}

fn keys(session: &mut Session<Desktop>, names: &[&str]) {
    for name in names {
        block_on(session.press(&key(name)));
    }
}

fn failed(session: &Session<Desktop>) -> Option<&str> {
    session.failure().map(|failure| failure.message.as_str())
}

const EMBEDDED: &str = r#"const log: string[] = [];
let message = "Branch";
let focusOn = "branch";
let hints: unknown = true;
const request = () => ({ message, options: [
  { label: "main", value: "main" },
  { label: "dev", value: "dev" },
  { label: "origin", value: "origin", dialog: { message: "Remote", options: [{ label: "one", value: 1 }] } },
] });
tx.mount({
  view: () => ({ type: "col", children: [
    { type: "text", text: log.join(" ") },
    { type: "select", id: "branch", request: request(), focus: focusOn === "branch", keyHints: hints },
    { type: "input", id: "name", request: { message: "Name" }, focus: focusOn === "name", keyHints: false },
  ] }) as unknown as Node,
  key: (key: Key) => {
    log.push(`key:${key.key}${key.ctrl ? "+ctrl" : ""}`);
    if (key.key === "n") { focusOn = "name"; }
    if (key.key === "b") { focusOn = "branch"; }
    if (key.key === "o") { focusOn = "none"; }
    if (key.key === "m") { message = "Renamed"; }
    if (key.key === "h") { hints = "yes"; }
  },
  event: (event: NodeEvent) => { log.push(`${event.type}:${event.id}${event.type === "submit" ? `:${JSON.stringify((event.result as { selected: unknown }).selected)}` : ""}`); },
});
"#;

#[test]
fn a_screen_embeds_a_select_and_hears_its_submission_after_the_flash() {
    let clock = Manual::default();
    let mut session = Market::new(EMBEDDED).open_tall(&clock);
    assert_eq!(session.failure(), None);
    assert_eq!(
        shown(&session)[..7],
        [
            "",
            "╔═ Branch ═╗",
            "║ main     ║",
            "║ dev      ║",
            "║ origin ▸ ║",
            "╚══════════╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel",
        ]
    );
    assert_eq!(shown(&session)[7], "┌─ Name ─┐");
    assert_eq!(session.due(), None);
    keys(&mut session, &["down", "enter", "escape"]);
    assert_eq!(first(&session), "");
    assert_eq!(session.due(), Some(Duration::from_millis(60)));
    clock.advance(Duration::from_millis(60));
    block_on(session.tick());
    assert_eq!(first(&session), "");
    assert_eq!(session.due(), Some(Duration::from_millis(120)));
    clock.advance(Duration::from_millis(60));
    block_on(session.tick());
    assert_eq!(first(&session), r#"submit:branch:["dev"]"#);
    assert_eq!(session.due(), None);
    keys(&mut session, &["down"]);
    assert_eq!(first(&session), r#"submit:branch:["dev"] key:down"#);
}

#[test]
fn only_the_focused_node_takes_keys_and_focus_moves_nothing() {
    let mut session = Market::new(EMBEDDED).open_tall(&Manual::default());
    keys(&mut session, &["down", "n"]);
    assert_eq!(first(&session), "key:n");
    presses(&mut session, &typed("x"));
    assert_eq!(first(&session), "key:n");
    assert_eq!(shown(&session)[8], "│ x█     │");
    keys(&mut session, &["up", "o"]);
    assert_eq!(first(&session), "key:n key:up key:o");
    assert_eq!(shown(&session)[8], "│ x      │");
    keys(&mut session, &["down", "b", "enter"]);
    assert_eq!(first(&session), "key:n key:up key:o key:down key:b");
    let frame = session.frame();
    assert_eq!(
        frame.cell(2, 3).map(|cell| cell.ink),
        Some(Theme::DEFAULT.paint(Variable::Cursor, None))
    );
}

#[test]
fn a_new_description_keeps_state_and_a_changed_request_starts_afresh() {
    let clock = Manual::default();
    let mut session = Market::new(EMBEDDED).open_tall(&clock);
    keys(&mut session, &["down"]);
    block_on(session.delivered());
    let cursor = Some(Theme::DEFAULT.paint(Variable::Cursor, None));
    assert_eq!(session.frame().cell(2, 3).map(|cell| cell.ink), cursor);
    block_on(session.resize(Size {
        columns: 50,
        rows: 12,
    }));
    assert_eq!(session.frame().cell(2, 3).map(|cell| cell.ink), cursor);
    keys(&mut session, &["o", "m", "b"]);
    assert_eq!(shown(&session)[1], "╔═ Renamed ═╗");
    assert_eq!(session.frame().cell(2, 2).map(|cell| cell.ink), cursor);
}

#[test]
fn cancelling_at_the_root_reports_a_cancel_after_a_column_closes_quietly() {
    let mut session = Market::new(EMBEDDED).open_tall(&Manual::default());
    keys(&mut session, &["end", "right"]);
    assert_eq!(shown(&session)[1], "╔═ Branch › Remote ═╗");
    keys(&mut session, &["escape"]);
    assert_eq!(first(&session), "");
    assert_eq!(shown(&session)[1], "╔═ Branch ═╗");
    keys(&mut session, &["escape"]);
    assert_eq!(first(&session), "cancel:branch");
    keys(&mut session, &["escape"]);
    assert_eq!(first(&session), "cancel:branch key:escape");
}

#[test]
fn keys_a_node_does_not_use_reach_the_screen() {
    let mut session = Market::new(EMBEDDED).open_tall(&Manual::default());
    keys(&mut session, &["tab", "f2"]);
    block_on(session.press(&Press::Paste(String::from("ma"))));
    assert_eq!(first(&session), "key:tab key:f2");
    assert_eq!(shown(&session)[3], "╚═ › ma█ ══╝");
    keys(&mut session, &["o"]);
    block_on(session.press(&Press::Paste(String::from("ignored"))));
    block_on(session.press(&ctrl_v()));
    assert_eq!(first(&session), "key:tab key:f2 key:o");
}

#[test]
fn key_hints_can_be_switched_off_and_must_be_a_boolean() {
    let mut session = Market::new(EMBEDDED).open_tall(&Manual::default());
    let text = shown(&session);
    assert_eq!(text[7..10], ["┌─ Name ─┐", "│        │", "└────────┘"]);
    assert_eq!(text[10], "");
    keys(&mut session, &["h"]);
    assert_eq!(
        failed(&session),
        Some(
            "the plugin described an invalid screen: root.children[1] has keyHints a string, not a boolean"
        )
    );
}

#[test]
fn an_invalid_node_request_fails_the_description_naming_the_node() {
    let cases = [
        (
            r#"{ type: "select", id: "s", request: { message: "m", options: [] } }"#,
            "root has an invalid request: request.options is empty: a select needs an option to select",
        ),
        (
            r#"{ type: "input", id: "i" }"#,
            "root is a input node without request",
        ),
        (
            r#"{ type: "input", id: "i", request: { message: 1 } }"#,
            "root has an invalid request: request.message is a number, not a string",
        ),
    ];
    for (node, reason) in cases {
        let session = Market::new(&format!(
            "tx.mount({{ view: () => ({node}) as unknown as Node }});\n"
        ))
        .open_tall(&Manual::default());
        assert_eq!(
            session.failure().map(|failure| failure.message.clone()),
            Some(format!("the plugin described an invalid screen: {reason}")),
            "{node}"
        );
    }
}

#[test]
fn a_finished_input_passes_its_keys_and_an_event_failure_fails_the_plugin() {
    let source = r#"const log: string[] = [];
tx.mount({
  view: () => ({ type: "col", children: [
    { type: "text", text: log.join(" ") },
    { type: "input", id: "name", request: { message: "Name" }, focus: true },
  ] }) as unknown as Node,
  key: (key: Key) => { log.push(key.key); },
  event: (event: NodeEvent) => { if (event.type === "submit" && event.result === "boom") { throw new Error("event broke"); } log.push(JSON.stringify(event)); },
});
"#;
    let market = Market::new(source);
    let mut session = market.open_tall(&Manual::default());
    presses(&mut session, &typed("ab"));
    keys(&mut session, &["enter", "c"]);
    assert_eq!(
        first(&session),
        r#"{"id":"name","result":"ab","type":"submit"} c"#
    );
    let mut broken = market.open_tall(&Manual::default());
    presses(&mut broken, &typed("boom"));
    keys(&mut broken, &["enter"]);
    assert_eq!(failed(&broken), Some("Error: event broke"));
    assert_eq!(broken.due(), None);
    block_on(broken.tick());
    assert_eq!(failed(&broken), Some("Error: event broke"));
}

#[test]
fn a_flash_settled_event_that_fails_fails_the_plugin() {
    let clock = Manual::default();
    let mut session = Market::new(
        r#"tx.mount({ view: () => ({ type: "select", id: "s", focus: true, request: { message: "m", options: [{ label: "a", value: 1 }] } }) as unknown as Node, event: () => { throw new Error("late"); } });
"#,
    )
    .open_tall(&clock);
    keys(&mut session, &["enter"]);
    assert_eq!(session.failure(), None);
    clock.advance(Duration::from_millis(120));
    block_on(session.tick());
    assert_eq!(failed(&session), Some("Error: late"));
}

#[test]
fn the_caret_blinks_on_the_host_clock_without_running_the_plugin() {
    let clock = Manual::default();
    let mut session = Market::new(
        r#"let views = 0;
tx.mount({ view: () => { views += 1; return { type: "col", children: [{ type: "text", text: String(views) }, { type: "input", id: "i", focus: true, request: { message: "Name" } }] } as unknown as Node; } });
"#,
    )
    .open_tall(&clock);
    assert_eq!(shown(&session)[..3], ["1", "┌─ Name ─┐", "│ █      │"]);
    assert_eq!(session.due(), Some(Duration::from_millis(500)));
    clock.advance(Duration::from_millis(500));
    block_on(session.tick());
    assert_eq!(shown(&session)[..3], ["1", "┌─ Name ─┐", "│        │"]);
    presses(&mut session, &typed("x"));
    assert_eq!(shown(&session)[..3], ["1", "┌─ Name ─┐", "│ x█     │"]);
    assert_eq!(session.due(), Some(Duration::from_millis(1000)));
}

fn styled(row: &str, node: &str) -> Session<Desktop> {
    let session = Market::new(&format!(
        "tx.mount({{ view: () => ({{ type: \"row\", {row} children: [{{ id: \"n\", focus: true, keyHints: false, {node} }}] }}) as unknown as Node }});\n"
    ))
    .open_tall(&Manual::default());
    assert_eq!(session.failure(), None);
    session
}

const SELECT: &str = r#"type: "select", request: { message: "Pick", multiple: true, options: [
  { label: "one", value: 1, dialog: { message: "More", options: [{ label: "two", value: 2 }] } },
  { label: "three", value: 3 },
] }"#;

const GRID_SELECT: &str = r#"type: "grid-select", request: { message: "Pick", rows: [
  { cells: ["a", "b"], value: 1 },
  { cells: ["c", "d"], value: 2 },
] }"#;

const INPUT: &str = r#"type: "input", request: { message: "Name" }"#;

const ON_THE_BAR: [(&str, &str); 4] = [
    (r#"variable: "cursor","#, ""),
    ("", r#"variable: "cursor","#),
    ("", r##"bg: "#d4d4d4","##),
    (r##"bg: "#d4d4d4","##, r#"variable: "danger","#),
];

const BAR: Option<Ink> = Some(Ink {
    fg: Theme::DEFAULT.background,
    bg: Some(Theme::DEFAULT.foreground),
    bold: false,
});

const EXCHANGED: Option<Ink> = Some(Ink {
    fg: Theme::DEFAULT.foreground,
    bg: Some(Theme::DEFAULT.background),
    bold: false,
});

#[test]
fn the_active_row_of_a_select_on_the_bar_is_the_bar_with_its_colours_exchanged() {
    for (row, style) in ON_THE_BAR {
        let mut session = styled(row, &format!("{style} {SELECT}"));
        assert_eq!(
            shown(&session)[1..3],
            ["║ □ one   ▸ ║", "║ □ three   ║"],
            "{row} {style}"
        );
        for (active, other) in [(1, 2), (2, 1)] {
            let frame = session.frame();
            assert_eq!(
                inks(frame, active, 2..=10),
                vec![EXCHANGED; 9],
                "{row} {style}, row {active}"
            );
            assert_eq!(
                inks(frame, other, 0..=12),
                vec![BAR; 13],
                "{row} {style}, row {other}"
            );
            for edge in [0..=1, 11..=12] {
                assert_eq!(
                    inks(frame, active, edge),
                    vec![BAR; 2],
                    "{row} {style}, row {active}"
                );
            }
            keys(&mut session, &["down"]);
        }
    }
}

#[test]
fn the_active_row_of_a_grid_select_on_the_bar_is_exchanged_too() {
    let session = styled(r#"variable: "cursor","#, GRID_SELECT);
    assert_eq!(shown(&session)[1..3], ["║ a  b   ║", "║ c  d   ║"]);
    assert_eq!(inks(session.frame(), 1, 2..=7), vec![EXCHANGED; 6]);
    assert_eq!(inks(session.frame(), 2, 2..=7), vec![BAR; 6]);
}

#[test]
fn the_active_row_of_a_select_off_the_bar_is_the_bar() {
    for (row, style, beneath) in [
        ("", "", None),
        ("", r##"bg: "#202020","##, Color::parse("#202020")),
        (
            r#"variable: "cursor","#,
            r##"bg: "#202020","##,
            Color::parse("#202020"),
        ),
    ] {
        let session = styled(row, &format!("{style} {SELECT}"));
        let frame = session.frame();
        let theme = Theme::DEFAULT;
        assert_eq!(inks(frame, 1, 2..=10), vec![BAR; 9]);
        assert_eq!(
            inks(frame, 2, 4..=10),
            vec![Some(theme.paint(Variable::Content, beneath)); 7]
        );
        assert_eq!(
            inks(frame, 2, 2..=3),
            vec![Some(theme.paint(Variable::Marker, beneath)); 2]
        );
    }
}

#[test]
fn the_caret_of_an_input_and_of_a_filter_is_dark_on_the_bar() {
    for (row, style) in ON_THE_BAR {
        let session = styled(row, &format!("{style} {INPUT}"));
        assert_eq!(shown(&session)[1], "│ █      │");
        assert_eq!(inks(session.frame(), 1, 2..=2), [BAR], "{row} {style}");
        let mut session = styled(row, &format!("{style} {SELECT}"));
        presses(&mut session, &typed("e"));
        assert_eq!(shown(&session)[3], "╚═ › e█ ════╝");
        assert_eq!(inks(session.frame(), 3, 6..=6), [BAR], "{row} {style}");
    }
}

const ASKING: &str = r#"let said = "nothing";
tx.mount({
  view: () => ({ type: "col", children: [
    { type: "text", text: `said ${said}` },
    { type: "text", text: "x".repeat(70) },
    { type: "text", text: "x".repeat(70) },
    { type: "text", text: "x".repeat(70) },
    { type: "text", text: "x".repeat(70) },
    { type: "text", text: "x".repeat(70) },
  ] }) as unknown as Node,
  key: async (key: Key) => {
    if (key.key === "s") {
      const chosen = await tx.select({ message: "Pick", options: [{ label: "a", value: "a" }, { label: "b", value: "b" }] });
      said = chosen === undefined ? "cancelled" : JSON.stringify(chosen.selected);
    } else if (key.key === "i") {
      const typed = await tx.input({ message: "Name", initialValue: "n" });
      said = typed === undefined ? "cancelled" : typed;
    } else if (key.key === "t") {
      const first = tx.input({ message: "First" });
      try { await tx.input({ message: "Second" }); } catch (error) { said = (error as Error).message; }
      await first;
    } else if (key.key === "r") {
      try { await tx.select({ message: "m", options: [] }); } catch (error) { said = (error as Error).message; }
    } else if (key.key === "l") {
      const again = async (): Promise<void> => { try { await tx.select({ message: "m", options: [] }); } catch { await again(); } };
      await again();
    } else if (key.key === "f") {
      await tx.input({ message: "Fails" });
      throw new Error("after the answer");
    } else {
      said = `key ${key.key}`;
    }
  },
});
"#;

#[test]
fn a_screen_asks_and_waits_and_the_dialog_takes_every_key() {
    let clock = Manual::default();
    let mut session = Market::new(ASKING).open_tall(&clock);
    keys(&mut session, &["s"]);
    let xs = |count: usize| "x".repeat(count);
    assert_eq!(
        shown(&session)[..6],
        [
            String::from("╔═ Pick ═╗ng"),
            format!("║ a      ║{}", xs(50)),
            format!("║ b      ║{}", xs(50)),
            format!("╚════════╝{}", xs(50)),
            format!(
                " ↑↓ move · Enter select · type to filter · Esc cancel{}",
                xs(7)
            ),
            xs(60),
        ]
    );
    keys(&mut session, &["down", "q", "enter"]);
    assert_eq!(session.due(), Some(Duration::from_millis(60)));
    clock.advance(Duration::from_millis(60));
    block_on(session.tick());
    clock.advance(Duration::from_millis(60));
    block_on(session.tick());
    assert_eq!(session.failure(), None);
    assert_eq!(first(&session), r#"said ["b"]"#);
    keys(&mut session, &["s", "escape"]);
    assert_eq!(first(&session), "said cancelled");
    keys(&mut session, &["z"]);
    assert_eq!(first(&session), "said key z");
}

#[test]
fn an_input_promise_takes_a_paste_and_covers_only_its_own_cells() {
    let mut session = Market::new(ASKING).open_tall(&Manual::default());
    keys(&mut session, &["i"]);
    let xs = |count: usize| "x".repeat(count);
    assert_eq!(
        shown(&session)[..5],
        [
            String::from("┌─ Name ─┐ng"),
            format!("│ n█     │{}", xs(50)),
            format!("└────────┘{}", xs(50)),
            format!(" Enter submit · Esc cancel{}", xs(34)),
            xs(60),
        ]
    );
    let paste = tx_ui::pasted(ctrl_v(), || Some(String::from("ab\ncd")));
    block_on(session.press(&paste));
    keys(&mut session, &["enter"]);
    assert_eq!(first(&session), "said nabcd");
}

#[test]
fn a_second_question_and_an_invalid_request_are_refused() {
    let mut session = Market::new(ASKING).open_tall(&Manual::default());
    keys(&mut session, &["t"]);
    assert_eq!(
        shown(&session)[0],
        "┌─ First ─┐ut is refused: a dialog is already open"
    );
    keys(&mut session, &["escape"]);
    assert_eq!(
        first(&session),
        "said tx.input is refused: a dialog is already open"
    );
    keys(&mut session, &["r"]);
    block_on(session.resize(Size {
        columns: 100,
        rows: 16,
    }));
    assert_eq!(
        first(&session),
        "said tx.select was refused: request.options is empty: a select needs an option to select"
    );
}

#[test]
fn a_plugin_that_asks_again_after_every_refusal_fails() {
    let mut session = Market::new(ASKING).open_tall(&Manual::default());
    keys(&mut session, &["l"]);
    assert_eq!(
        failed(&session),
        Some("the plugin asked for a dialog again each time it was refused, 100 times")
    );
}

#[test]
fn a_failure_after_an_answer_fails_the_plugin_and_reload_drops_the_dialog() {
    let market = Market::new(ASKING);
    let mut session = market.open_tall(&Manual::default());
    keys(&mut session, &["f", "enter"]);
    assert_eq!(failed(&session), Some("Error: after the answer"));
    keys(&mut session, &["f8", "i"]);
    assert_eq!(session.failure(), None);
    keys(&mut session, &["f8"]);
    assert_eq!(first(&session), "said nothing");
    assert_eq!(session.due(), None);
}

#[test]
fn the_steady_clock_starts_at_zero_and_moves_forward() {
    let clock = Steady::started();
    let earlier = clock.now();
    assert!(earlier < Duration::from_secs(60));
    assert!(clock.now() >= earlier);
}

#[test]
fn a_width_bounds_an_input_node_frame() {
    let mut session = Market::new(&format!(
        "tx.mount({{ view: () => ({{ type: \"row\", children: [{{ type: \"input\", id: \"i\", width: 30, request: {{ message: \"{}\" }} }}, {{ type: \"text\", text: \"beside\" }}] }}) as unknown as Node }});\n",
        "m".repeat(60)
    ))
    .open_tall(&Manual::default());
    block_on(session.resize(Size {
        columns: 120,
        rows: 16,
    }));
    let text = shown(&session);
    assert_eq!(text[0], format!("┌─ {}… ┐beside", "m".repeat(24)));
    assert_eq!(text[1], format!("│{}│", " ".repeat(28)));
}

#[test]
fn an_entry_under_a_promise_select_covers_its_own_width() {
    let source = r#"tx.mount({
  view: () => ({ type: "col", children: Array.from({ length: 12 }, () => ({ type: "text", text: "x".repeat(60) })) }) as unknown as Node,
  key: async (key: Key) => {
    const message = key.key === "w" ? "a field message far wider than the select" : "X";
    await tx.select({ message: "A select title", options: [{ label: "Other…", value: 1, fields: [{ type: "text", name: "x", message }] }] });
  },
});
"#;
    let market = Market::new(source);
    let xs = |count: usize| "x".repeat(count);
    for (name, entry, frame) in [("w", 47, 20), ("n", 7, 20)] {
        let mut session = market.open_tall(&Manual::default());
        keys(&mut session, &[name, "enter"]);
        let text = shown(&session);
        assert_eq!(
            text[0],
            format!("╔═ A select title ═╗{}", xs(60 - frame)),
            "{name}"
        );
        assert_eq!(text[3].chars().count(), 60, "{name}");
        assert_eq!(text[3].chars().take(entry).last(), Some('┐'), "{name}");
        assert_eq!(
            text[3].chars().skip(entry).collect::<String>(),
            xs(60 - entry),
            "{name}"
        );
        assert_eq!(
            text[6],
            format!(" Enter submit · Esc cancel{}", xs(34)),
            "{name}"
        );
    }
}

const REFERENCE: Size = Size {
    columns: 80,
    rows: 9,
};

const REFERENCES: &str = r#"tx.mount({
  view: () => ({ type: "col", children: [] }),
  key: async (key: Key) => {
    if (key.key === "b") {
      await tx.select({ message: "Which branch?", options: ["main", "release/0.9-with-a-long-name-for-its", "release/1.4", "release/1.5", "release/1.6", "release/2.0-rc", "release/2.1", "release/2.2", "release/3.0", "release/3.1"].map((label) => ({ label, value: label })) });
    }
    if (key.key === "h") {
      await tx.select({ message: "Which hosts?", multiple: true, options: ["alpha", "beta", "gamma", "delta"].map((label) => ({ label, value: label })) });
    }
  },
});
"#;

fn grid(frame: &Frame) -> Vec<Vec<Glyph>> {
    frame
        .rows()
        .map(<[_]>::to_vec)
        .map(|row| row.into_iter().map(|cell| cell.glyph).collect())
        .collect()
}

fn drawn(lines: &[&str], size: Size) -> Vec<Vec<Glyph>> {
    (0..usize::from(size.rows))
        .map(|row| {
            let line = lines.get(row).copied().unwrap_or("");
            let mut glyphs: Vec<Glyph> = line
                .chars()
                .map(|glyph| Glyph::Narrow(glyph.to_string()))
                .collect();
            assert_eq!(
                usize::try_from(width(line)).ok(),
                Some(glyphs.len()),
                "{line}"
            );
            glyphs.resize(usize::from(size.columns), Glyph::Blank);
            glyphs
        })
        .collect()
}

fn inks(frame: &Frame, row: u16, columns: std::ops::RangeInclusive<u16>) -> Vec<Option<Ink>> {
    columns
        .map(|column| frame.cell(column, row).map(|cell| cell.ink))
        .collect()
}

fn reference_session() -> Session<Desktop> {
    let market = Market::new(REFERENCES);
    block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        market.launch(&[]),
        Rc::new(Manual::default()),
        REFERENCE,
    ))
}

#[test]
fn the_reference_select_is_laid_out_cell_for_cell() {
    let mut session = reference_session();
    keys(&mut session, &["b"]);
    presses(&mut session, &typed("rel"));
    for _ in 0..6 {
        keys(&mut session, &["down"]);
    }
    for _ in 0..5 {
        keys(&mut session, &["up"]);
    }
    let frame = session.frame();
    assert_eq!(
        grid(frame),
        drawn(
            &[
                "╔═ Which branch? ═════════════════ ▲ 1 ╗",
                "║ release/1.4                          ║",
                "║ release/1.5                          ║",
                "║ release/1.6                          ║",
                "║ release/2.0-rc                       ║",
                "║ release/2.1                          ║",
                "║ release/2.2                          ║",
                "╚═ › rel█ ════════════════════════ ▼ 2 ╝",
                " ↑↓ move · Enter select · type to filter · Esc cancel",
            ],
            REFERENCE
        )
    );
    let theme = Theme::DEFAULT;
    let cursor = Some(theme.paint(Variable::Cursor, None));
    let content = Some(theme.paint(Variable::Content, None));
    assert_eq!(inks(frame, 1, 2..=37), vec![cursor; 36]);
    assert_eq!(inks(frame, 1, 1..=1), vec![content]);
    assert_eq!(inks(frame, 1, 38..=38), vec![content]);
    for row in 2..=6 {
        assert_eq!(inks(frame, row, 2..=37), vec![content; 36], "{row}");
    }
}

#[test]
fn the_reference_multiple_column_is_laid_out_cell_for_cell() {
    let mut session = reference_session();
    keys(&mut session, &["h", "space", "down", "down", "space", "up"]);
    let frame = session.frame();
    assert_eq!(
        grid(frame),
        drawn(
            &[
                "╔═ Which hosts? ═╗",
                "║ ■ alpha        ║",
                "║ □ beta         ║",
                "║ ■ gamma        ║",
                "║ □ delta        ║",
                "╚════════════════╝",
                " ↑↓ move · Space tick · Enter select · type to filter · Esc cancel",
            ],
            REFERENCE
        )
    );
    let theme = Theme::DEFAULT;
    let cursor = Some(theme.paint(Variable::Cursor, None));
    let content = Some(theme.paint(Variable::Content, None));
    let marker = Some(theme.paint(Variable::Marker, None));
    assert_eq!(inks(frame, 2, 2..=15), vec![cursor; 14]);
    for row in [1, 3, 4] {
        assert_eq!(inks(frame, row, 2..=3), vec![marker; 2], "{row}");
        assert_eq!(inks(frame, row, 4..=15), vec![content; 12], "{row}");
    }
}

struct Scripted {
    clock: Manual,
    step: Duration,
    script: VecDeque<Waited>,
    timeouts: Vec<Option<Duration>>,
}

impl Inbox for Scripted {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
        self.timeouts.push(timeout);
        self.clock.advance(self.step);
        Box::pin(std::future::ready(
            self.script.pop_front().unwrap_or(Waited::Closed),
        ))
    }
}

fn scripted(clock: &Manual, step: Duration, script: Vec<Waited>) -> Scripted {
    Scripted {
        clock: clock.clone(),
        step,
        script: script.into(),
        timeouts: Vec::new(),
    }
}

#[test]
fn a_flood_of_messages_does_not_hold_back_the_confirmation_flash() {
    let clock = Manual::default();
    let sessions = Market::new(EMBEDDED).sessions_tall(&clock);
    let mut script = vec![
        Waited::Message(Message::Press(key("down"))),
        Waited::Message(Message::Press(key("enter"))),
    ];
    for at in 0..60 {
        script.push(Waited::Message(match at % 3 {
            0 => Message::Resize(TALL),
            1 => Message::ImageArrived(arrival(0)),
            _ => Message::Cell(CELL),
        }));
    }
    let step = Duration::from_millis(10);
    let mut inbox = scripted(&clock, step, script);
    let mut seen: Vec<(Duration, String, bool)> = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        let line = update.frame.text().into_iter().next().unwrap_or_default();
        seen.push((clock.now(), line, update.answered));
        true
    }));
    let entered = Duration::from_millis(20);
    assert_eq!(seen[2], (entered, String::new(), true));
    let settled = seen
        .iter()
        .find(|(_, line, _)| line.starts_with("submit:branch"))
        .map(|(at, _, _)| *at)
        .expect("the selection settles while messages keep arriving");
    assert_eq!(settled, entered + Duration::from_millis(120));
    assert_eq!(seen.len(), 63);
    assert!(seen[3..].iter().all(|(_, _, answered)| !answered));
}

const WAKER: &str = "let shown = \"asleep\";\nvoid tx.sleep(0).then(() => {\n  shown = \"awake\";\n});\ntx.mount({ view: () => ({ type: \"text\", text: shown }) });\n";

#[derive(Clone, Default)]
struct Atomic(Arc<AtomicU64>);

impl Clock for Atomic {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

struct Dozing {
    clock: Atomic,
    script: VecDeque<Waited>,
}

impl Inbox for Dozing {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let step = u64::try_from(SHORTEST_SLEEP.as_millis()).unwrap_or(u64::MAX);
        self.clock.0.fetch_add(step, Ordering::SeqCst);
        Box::pin(std::future::ready(
            self.script.pop_front().unwrap_or(Waited::Closed),
        ))
    }
}

#[test]
fn the_loop_wakes_a_plugin_whose_sleep_has_ended_and_draws_it() {
    let clock = Manual::default();
    let engine = Atomic::default();
    let market = Market::new(WAKER);
    let sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()).timing(Arc::new(engine.clone())),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(market.launch(&[])),
        },
        Rc::new(clock.clone()),
        Box::new(Served(market.launch(&[]))),
        TALL,
    ));
    let mut inbox = Dozing {
        clock: engine,
        script: VecDeque::from([Waited::Timeout]),
    };
    let mut seen = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        seen.push(update.frame.text().into_iter().next().unwrap_or_default());
        true
    }));
    assert_eq!(seen, ["asleep", "awake"]);
}

const SWITCHING: &str = r#"let count = 0;
const tick = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(1000);
    count += 1;
  }
};
void tick();
const field = (id: string, focus: boolean) => ({
  type: "input",
  id,
  focus,
  request: { message: id },
  keyHints: false,
});
tx.mount({
  view: (size: Size) => ({
    type: "col",
    children: [
      { type: "text", text: `count ${count}` },
      field("one", size.columns <= 40),
      field("two", size.columns > 40),
    ],
  }) as unknown as Node,
});
"#;

fn fields(update: &Update) -> (String, Vec<String>, bool) {
    let lines = update.frame.text();
    let entered = lines
        .iter()
        .filter(|line| line.contains('│'))
        .map(|line| line.replace('│', "").trim().to_owned())
        .collect();
    (lines[0].trim_end().to_owned(), entered, update.answered)
}

struct Hurried {
    clock: Atomic,
    script: VecDeque<(u64, Message)>,
}

impl Hurried {
    fn next(&mut self) -> Option<Waited> {
        let (after, message) = self.script.pop_front()?;
        self.clock.0.fetch_add(after, Ordering::SeqCst);
        Some(Waited::Message(message))
    }
}

impl Inbox for Hurried {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let waited = self.next().unwrap_or(Waited::Closed);
        Box::pin(std::future::ready(waited))
    }

    fn take(&mut self) -> Waited {
        self.next().unwrap_or(Waited::Timeout)
    }
}

fn switched(accepted: usize) -> Vec<(String, Vec<String>, bool)> {
    let clock = Atomic::default();
    let market = Market::new(SWITCHING);
    let sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()).timing(Arc::new(clock.clone())),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(market.launch(&[])),
        },
        Rc::new(clock.clone()),
        Box::new(Served(market.launch(&[]))),
        Size {
            columns: 40,
            rows: 12,
        },
    ));
    let wider = Size {
        columns: 50,
        rows: 12,
    };
    let typed = press("x", Some("x"), Modifiers::default()).expect("a key the table knows");
    let mut inbox = Hurried {
        clock,
        script: VecDeque::from([(1000, Message::Resize(wider)), (0, Message::Press(typed))]),
    };
    let mut seen = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        seen.push(fields(&update));
        seen.len() <= accepted
    }));
    seen
}

#[test]
fn a_key_behind_a_resize_and_a_due_sleep_lands_where_the_frame_sent_before_it_shows_the_focus() {
    let shown = |count: &str, one: &str, two: &str, answered: bool| {
        (
            count.to_owned(),
            vec![one.to_owned(), two.to_owned()],
            answered,
        )
    };
    let expected = [
        shown("count 0", "█", "", false),
        shown("count 0", "", "█", false),
        shown("count 1", "", "x█", true),
    ];
    assert_eq!(switched(3), expected);
    assert_eq!(switched(1), expected[..2]);
}

const COPIER: &str = "tx.mount({\n  view: () => ({ type: \"text\", text: \"copier\" }),\n  key: () => { tx.clipboard.write(\"copied\"); },\n});\n";

#[test]
fn the_loop_approves_through_the_directory_wakes_and_hands_on_each_clipboard_write() {
    let clock = Manual::default();
    let market = Market::new(COPIER);
    let mut launch = market.launch(&[]);
    launch.plugin.grant.clipboard = true;
    let approval = Approval {
        name: String::from("sample"),
        marketplace: String::from("market"),
        text: vec![String::from("Marketplace market declares the clipboard.")],
        request: serde_json::Value::Null,
        args: Vec::new(),
    };
    let sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Approval(approval),
        },
        Rc::new(clock.clone()),
        Box::new(Served(launch)),
        TALL,
    ));
    let script = ["y", "c"]
        .into_iter()
        .map(|name| Waited::Message(Message::Press(key(name))))
        .chain([
            Waited::Message(Message::Pointer(None, Pointed::Hover(None))),
            Waited::Message(Message::Wake),
            Waited::Message(Message::Drawn(0)),
        ])
        .collect();
    let mut inbox = scripted(&clock, Duration::from_millis(10), script);
    let mut seen = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        let line = update.frame.text().into_iter().next().unwrap_or_default();
        seen.push((line, update.clipboard));
        true
    }));
    let copied = Some(String::from("copied"));
    assert_eq!(
        seen,
        [
            (String::from("sample needs your approval"), None),
            (String::from("copier"), None),
            (String::from("copier"), copied),
            (String::from("copier"), None),
        ]
    );
}

#[test]
fn a_host_notice_has_no_deadline_and_a_tick_leaves_it_alone() {
    let mut sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Home,
        },
        Rc::new(Manual::default()),
        Box::new(Served(Market::new("").launch(&[]))),
        TALL,
    ));
    let before = sessions.frame().text();
    assert_eq!((sessions.until(), sessions.overdue()), (None, false));
    block_on(sessions.tick());
    assert_eq!(sessions.frame().text(), before);
}

#[test]
fn the_loop_ticks_on_a_timeout_and_stops_when_either_side_closes() {
    let clock = Manual::default();
    let source = r#"tx.mount({ view: () => ({ type: "input", id: "i", focus: true, request: { message: "Name" } }) as unknown as Node });
"#;
    let market = Market::new(source);
    let blink = Duration::from_millis(500);
    let mut inbox = scripted(&clock, blink, vec![Waited::Timeout, Waited::Timeout]);
    let mut rows = Vec::new();
    block_on(serve(
        market.sessions_tall(&clock),
        &mut inbox,
        &mut |update: Update| {
            rows.push(update.frame.text()[1].clone());
            true
        },
    ));
    assert_eq!(rows, ["│ █      │", "│        │", "│ █      │"]);
    assert_eq!(inbox.timeouts, [Some(blink), Some(blink), Some(blink)]);
    let mut sent = 0;
    let mut never = scripted(&clock, blink, vec![Waited::Timeout]);
    block_on(serve(
        market.sessions_tall(&clock),
        &mut never,
        &mut |_: Update| {
            sent += 1;
            false
        },
    ));
    assert_eq!((sent, never.timeouts.len()), (1, 0));
    let quiet = Market::new("tx.mount({ view: () => ({ type: \"text\", text: \"still\" }) });\n");
    let mut idle = scripted(&clock, blink, Vec::new());
    block_on(serve(
        quiet.sessions_tall(&clock),
        &mut idle,
        &mut |_: Update| true,
    ));
    assert_eq!(idle.timeouts, [None]);
    let linked = Market::new(
        "tx.mount({ view: () => ({ type: \"text\", text: \"linked\", href: \"https://example.com/\", focus: true }) });\n",
    );
    let mut enter = key("enter");
    if let Press::Key(pressed) = &mut enter {
        pressed.seen = Some(String::from("https://example.com/"));
    }
    let mut followed = scripted(&clock, blink, vec![Waited::Message(Message::Press(enter))]);
    let mut opened = Vec::new();
    block_on(serve(
        linked.sessions_tall(&clock),
        &mut followed,
        &mut |update: Update| {
            opened.push(update.open.clone());
            update.open.is_empty()
        },
    ));
    assert_eq!(opened, [vec![], vec![String::from("https://example.com/")]]);
}

#[test]
fn a_caret_clipped_away_schedules_no_blink_until_it_is_back_in_view() {
    let clock = Manual::default();
    let mut fixed = Market::new(
        r#"tx.mount({ view: () => ({ type: "col", children: [{ type: "input", id: "i", focus: true, height: 1, request: { message: "Name" } }] }) as unknown as Node });
"#,
    )
    .open_tall(&clock);
    assert_eq!(shown(&fixed)[..2], ["┌─ Name ─┐", ""]);
    assert_eq!(fixed.due(), None);
    block_on(fixed.tick());
    assert_eq!(fixed.due(), None);
    let mut moved = Market::new(
        r#"tx.mount({ view: () => ({ type: "col", children: [{ type: "text", text: "top" }, { type: "input", id: "i", focus: true, request: { message: "Name" } }] }) as unknown as Node });
"#,
    )
    .open_tall(&clock);
    assert_eq!(moved.due(), Some(Duration::from_millis(500)));
    block_on(moved.resize(Size {
        columns: 60,
        rows: 2,
    }));
    assert_eq!(shown(&moved), ["top", "┌─ Name ─┐"]);
    assert_eq!(moved.due(), None);
    clock.advance(Duration::from_millis(700));
    block_on(moved.resize(TALL));
    assert_eq!(shown(&moved)[2], "│        │");
    assert_eq!(moved.due(), Some(Duration::from_millis(1000)));
}

const OVERFLOWING: &str = r#"const log: string[] = [];
tx.mount({
  view: () => ({ type: "col", children: [
    { type: "text", text: log.join(" ") },
    ...Array.from({ length: 11 }, () => ({ type: "text", text: "-" })),
    { type: "select", id: "s", focus: true, width: 20, height: 6, keyHints: false, request: { message: "Pick", options: Array.from({ length: 10 }, (_, at) => ({ label: `o${at}`, value: at })) } },
  ] }) as unknown as Node,
  event: (event: NodeEvent) => { log.push(event.type); },
});
"#;

#[test]
fn an_overflow_pulse_clipped_away_schedules_nothing_and_resumes_in_view() {
    let clock = Manual::default();
    let mut session = Market::new(OVERFLOWING).open_tall(&clock);
    assert_eq!(
        shown(&session)[12..],
        [
            "╔═ Pick ═════╗",
            "║ o0         ║",
            "║ o1         ║",
            "║ o2         ║"
        ]
    );
    assert_eq!(session.due(), None);
    block_on(session.resize(Size {
        columns: 60,
        rows: 18,
    }));
    assert_eq!(shown(&session)[17], "╚═══════ ▼ 6 ╝");
    assert_eq!(session.due(), Some(Duration::from_millis(500)));
}

#[test]
fn a_confirmation_flash_clipped_away_still_settles_on_time() {
    let clock = Manual::default();
    let mut session = Market::new(OVERFLOWING).open_with(&[], &clock);
    keys(&mut session, &["enter"]);
    assert_eq!(session.due(), Some(Duration::from_millis(120)));
    clock.advance(Duration::from_millis(120));
    block_on(session.tick());
    assert_eq!(first(&session), "submit");
    assert_eq!(session.due(), None);
}

#[test]
fn a_promise_caret_clipped_away_schedules_no_blink_until_it_is_back_in_view() {
    let clock = Manual::default();
    let mut session = Market::new(ASKING).open_tall(&clock);
    keys(&mut session, &["i"]);
    assert_eq!(session.due(), Some(Duration::from_millis(500)));
    block_on(session.resize(Size {
        columns: 60,
        rows: 1,
    }));
    assert_eq!(shown(&session), ["┌─ Name ─┐ng"]);
    assert_eq!(session.due(), None);
    block_on(session.resize(TALL));
    assert_eq!(session.due(), Some(Duration::from_millis(500)));
}

#[test]
fn a_caret_under_a_promise_dialog_leaves_the_timing_to_the_dialog_on_top() {
    let clock = Manual::default();
    let mut session = Market::new(
        r#"tx.mount({
  view: () => ({ type: "col", children: [{ type: "input", id: "i", focus: true, request: { message: "Name" } }] }) as unknown as Node,
  key: async () => { await tx.input({ message: "Over" }); },
});
"#,
    )
    .open_tall(&clock);
    assert_eq!(session.due(), Some(Duration::from_millis(500)));
    clock.advance(Duration::from_millis(200));
    keys(&mut session, &["down"]);
    assert_eq!(shown(&session)[..2], ["┌─ Over ─┐", "│ █      │"]);
    assert_eq!(session.due(), Some(Duration::from_millis(700)));
}

#[test]
fn a_hidden_session_draws_nothing_until_it_is_shown_again() {
    let mut session = Market::new("let views = 0;\ntx.mount({ view: (size: Size) => { views += 1; return { type: \"text\", text: `views ${views} ${size.columns}` }; } });\n").open();
    assert_eq!(first(&session), "views 1 60");
    block_on(session.shown(false));
    block_on(session.resize(Size {
        columns: 50,
        rows: 8,
    }));
    block_on(session.delivered());
    block_on(session.image_arrived(&arrival(session.run())));
    assert_eq!(first(&session), "views 1 60");
    block_on(session.shown(true));
    assert_eq!(first(&session), "views 2 50");
}

const UNSET: &str = r#"let shown = "none";
let node = true;
const written = (value: unknown): string =>
  Array.isArray(value) ? `[${value.map(written).join(",")}]` : JSON.stringify(value) ?? "undefined";
const members = (result: unknown): string => {
  if (typeof result !== "object" || result === null) {
    return String(result);
  }
  const held = result as Record<string, unknown>;
  return Object.keys(held).sort().map((name) => `${name}=${written(held[name])}`).join(" ");
};
const request = {
  message: "Pick",
  multiple: true,
  options: [{ label: "unset", value: undefined }, { label: "one", value: 1 }],
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      ...(node ? [{ type: "select", id: "node", request, focus: true }] : []),
      { type: "text", text: shown },
    ],
  }),
  key: (key: { key: string }) => {
    if (key.key === "p") {
      tx.select(request).then((result) => {
        shown = `promise ${members(result)}`;
      });
    }
  },
  event: (happened: { id: string; type: string; result?: unknown }) => {
    node = false;
    shown = `${happened.id} ${members(happened.result)}`;
  },
});
"#;

fn settled(session: &mut Session<Desktop>, clock: &Manual) {
    for _ in 0..2 {
        clock.advance(Duration::from_millis(200));
        block_on(session.tick());
    }
}

#[test]
fn an_undefined_option_value_reaches_the_screen_undefined_in_both_forms() {
    let clock = Manual::default();
    let mut session = Market::new(UNSET).open_tall(&clock);
    assert_eq!(session.failure(), None);
    let ticks = ["space", "down", "space", "up", "enter"];
    keys(&mut session, &ticks);
    settled(&mut session, &clock);
    assert_eq!(
        first(&session),
        "node selected=[undefined,1] value=undefined values={}"
    );
    keys(&mut session, &["p"]);
    keys(&mut session, &ticks);
    settled(&mut session, &clock);
    assert_eq!(
        first(&session),
        "promise selected=[undefined,1] value=undefined values={}"
    );
}

const PASTES: &str = r#"const log: string[] = [];
let views = 0;
let focusOn = "none";
const shown = (text: string): string => (text.length > 40 ? `${text.length}` : JSON.stringify(text));
tx.mount({
  view: () => {
    views += 1;
    return { type: "col", children: [
      { type: "text", text: log.join(" ") },
      { type: "text", text: `views ${views}` },
      { type: "input", id: "name", request: { message: "Name" }, focus: focusOn === "name", keyHints: false },
    ] } as unknown as Node;
  },
  key: async (key: Key) => {
    log.push(`key:${key.key}${key.ctrl ? "+ctrl" : ""}${key.alt ? "+alt" : ""}`);
    if (key.key === "n") { focusOn = "name"; }
    if (key.key === "o") { focusOn = "none"; }
    if (key.key === "i") {
      const typed = await tx.input({ message: "Ask" });
      log.push(`asked:${typed}`);
    }
  },
  event: (event: NodeEvent) => { log.push(`${event.type}:${event.id}`); },
  paste: (text: string) => { log.push(`paste:${shown(text)}`); },
});
"#;

fn pasting() -> Session<Desktop> {
    Market::new(PASTES).open_tall(&Manual::default())
}

fn paste(session: &mut Session<Desktop>, text: &str) {
    block_on(session.press(&Press::Paste(text.to_owned())));
}

#[test]
fn pasted_text_reaches_the_screen_normalised_and_never_as_a_key() {
    let mut session = pasting();
    paste(&mut session, "one\r\ntwo\rthree\tfour\u{1b}x");
    assert_eq!(first(&session), r#"paste:"one\ntwo\nthree\tfourx""#);
    assert_eq!(shown(&session)[1], "views 2");
    assert_eq!(session.failure(), None);
}

#[test]
fn every_paste_shortcut_pastes_and_another_modifier_makes_it_a_key() {
    let mut session = pasting();
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    let shift = Modifiers::default().with(Modifier::Shift, true);
    for (name, typed, modifiers) in [
        ("v", Some("v"), ctrl),
        ("v", Some("V"), ctrl.with(Modifier::Shift, true)),
        ("insert", None, shift),
        ("v", Some("v"), ctrl.with(Modifier::Alt, true)),
    ] {
        let pressed = press(name, typed, modifiers).expect("a key the table knows");
        block_on(session.press(&tx_ui::pasted(pressed, || Some(String::from("ab")))));
    }
    assert_eq!(
        first(&session),
        r#"paste:"ab" paste:"ab" paste:"ab" key:v+ctrl+alt"#
    );
}

#[test]
fn a_paste_shortcut_whose_text_was_never_read_delivers_nothing() {
    let mut session = pasting();
    block_on(session.press(&ctrl_v()));
    assert_eq!(first(&session), "");
    assert_eq!(shown(&session)[1], "views 1");
}

#[test]
fn a_focused_input_takes_the_paste_without_its_control_characters() {
    let mut session = pasting();
    keys(&mut session, &["n"]);
    paste(&mut session, "a\r\nb");
    assert_eq!(first(&session), "key:n");
    assert_eq!(shown(&session)[3], "│ ab█    │");
    keys(&mut session, &["o"]);
    paste(&mut session, "c");
    assert_eq!(first(&session), r#"key:n key:o paste:"c""#);
}

#[test]
fn a_dialog_over_a_focused_input_takes_the_paste_alone() {
    let mut session = pasting();
    keys(&mut session, &["n", "i"]);
    paste(&mut session, "ab");
    assert_eq!(shown(&session)[1], "│ ab█   │");
    keys(&mut session, &["enter"]);
    assert_eq!(first(&session), "key:n key:i asked:ab");
    assert_eq!(shown(&session)[3], "│ █      │");
}

#[test]
fn a_screen_without_a_paste_handler_gets_nothing() {
    let mut session = Market::new(COUNTER).open();
    paste(&mut session, "ab");
    block_on(session.press(&ctrl_v()));
    assert_eq!(first(&session), "count 0 keys");
    assert_eq!(session.failure(), None);
}

#[test]
fn an_empty_paste_or_one_past_the_bound_is_delivered_in_no_part() {
    let mut session = pasting();
    paste(&mut session, "");
    paste(&mut session, "\u{1b}\u{7f}\u{85}");
    assert_eq!(first(&session), "");
    assert_eq!(shown(&session)[1], "views 1");
    let exact = "a".repeat(tx_ui::PASTE_BOUND);
    paste(&mut session, &exact);
    paste(&mut session, &format!("{exact}b"));
    assert_eq!(first(&session), format!("paste:{}", tx_ui::PASTE_BOUND));
    assert_eq!(shown(&session)[1], "views 2");
}

#[test]
fn nothing_is_pasted_into_a_failed_plugin() {
    let mut session = Market::new(
        "tx.mount({ view: () => { throw new Error(\"broken\"); }, paste: () => {} });\n",
    )
    .open();
    let before = shown(&session);
    assert!(session.failure().is_some());
    paste(&mut session, "ab");
    assert_eq!(shown(&session), before);
}

fn shortcuts() -> [Press; 3] {
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    [
        press("v", Some("v"), ctrl),
        press("v", Some("V"), ctrl.with(Modifier::Shift, true)),
        press(
            "insert",
            None,
            Modifiers::default().with(Modifier::Shift, true),
        ),
    ]
    .map(|pressed| pressed.expect("a key the table knows"))
}

fn paste_with(session: &mut Session<Desktop>, shortcut: &Press, text: &str) {
    block_on(session.press(&tx_ui::pasted(shortcut.clone(), || Some(text.to_owned()))));
}

#[test]
fn every_paste_shortcut_pastes_into_a_focused_input_and_into_a_dialog_over_it() {
    let mut session = pasting();
    keys(&mut session, &["n"]);
    for (shortcut, text) in shortcuts().iter().zip(["c\nd", "e", "f"]) {
        paste_with(&mut session, shortcut, text);
    }
    assert_eq!(shown(&session)[3], "│ cdef█  │");
    keys(&mut session, &["i"]);
    for (shortcut, text) in shortcuts().iter().zip(["w\r\nx", "y", "z"]) {
        paste_with(&mut session, shortcut, text);
    }
    assert_eq!(shown(&session)[1], "│ wxyz█ │");
    keys(&mut session, &["enter"]);
    assert_eq!(first(&session), "key:n key:i asked:wxyz");
    assert_eq!(shown(&session)[3], "│ cdef█  │");
}

#[test]
fn every_paste_shortcut_filters_a_focused_select_and_a_select_dialog() {
    let mut session = Market::new(EMBEDDED).open_tall(&Manual::default());
    for (shortcut, text) in shortcuts().iter().zip(["d", "\u{1b}e", "v"]) {
        paste_with(&mut session, shortcut, text);
    }
    assert_eq!(
        shown(&session)[2..5],
        [
            "║ dev      ║",
            "╚═ › dev█ ═╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel"
        ]
    );
    assert_eq!(first(&session), "");
    let clock = Manual::default();
    let mut asked = Market::new(ASKING).open_tall(&clock);
    keys(&mut asked, &["s"]);
    for shortcut in &shortcuts() {
        paste_with(&mut asked, shortcut, "b");
        assert!(shown(&asked)[2].starts_with("╚═ › b█ ═╝"), "{shortcut:?}");
        keys(&mut asked, &["backspace"]);
    }
    paste_with(&mut asked, &shortcuts()[2], "b");
    keys(&mut asked, &["enter"]);
    clock.advance(Duration::from_millis(120));
    block_on(asked.tick());
    assert_eq!(first(&asked), r#"said ["b"]"#);
}

const SPINNING: &str = r#"let views = 0;
let spinning = true;
tx.mount({
  view: () => {
    views += 1;
    const spinner = spinning ? [{ type: "spinner" }] : [];
    return { type: "row", gap: 1, children: [...spinner, { type: "text", text: `loading ${views}` }] } as unknown as Node;
  },
  key: (key: Key) => { if (key.key === "s") { spinning = !spinning; } },
});
"#;

fn millis(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn turned(session: &mut Session<Desktop>, clock: &Manual) -> String {
    let due = session
        .due()
        .expect("a spinner on screen schedules its next step");
    clock.advance(due.saturating_sub(clock.now()));
    block_on(session.tick());
    first(session)
}

#[test]
fn a_spinner_turns_on_the_host_clock_without_running_the_plugin() {
    let clock = Manual::default();
    let mut session = Market::new(SPINNING).open_with(&[], &clock);
    assert_eq!(first(&session), "◐ loading 1");
    assert_eq!(session.due(), Some(millis(125)));
    let seen: Vec<String> = (0..4).map(|_| turned(&mut session, &clock)).collect();
    assert_eq!(
        seen,
        ["◓ loading 1", "◑ loading 1", "◒ loading 1", "◐ loading 1"]
    );
    assert_eq!(clock.now(), millis(500));
    assert_eq!(session.due(), Some(millis(625)));
}

#[test]
fn a_spinner_keeps_its_phase_across_descriptions_and_never_delays_a_key() {
    let clock = Manual::default();
    let mut session = Market::new(SPINNING).open_with(&[], &clock);
    clock.advance(millis(60));
    keys(&mut session, &["x"]);
    assert_eq!(first(&session), "◐ loading 2");
    assert_eq!(session.due(), Some(millis(125)));
    for _ in 0..4 {
        clock.advance(millis(50));
        keys(&mut session, &["x"]);
    }
    assert_eq!(clock.now(), millis(260));
    assert_eq!(first(&session), "◑ loading 6");
    assert_eq!(session.due(), Some(millis(375)));
    let still = Manual::default();
    let mut unchanged = Market::new(SPINNING).open_with(&[], &still);
    turned(&mut unchanged, &still);
    turned(&mut unchanged, &still);
    still.advance(millis(10));
    block_on(unchanged.tick());
    assert_eq!(first(&unchanged), "◑ loading 1");
}

const CLIPPED: &str = r#"tx.mount({
  view: () => ({ type: "col", children: [
    { type: "row", children: [{ type: "text", text: "x".repeat(60) }, { type: "spinner" }] },
    { type: "col", height: 0, children: [{ type: "spinner" }] },
  ] }) as unknown as Node,
});
"#;

#[test]
fn no_spinner_on_screen_schedules_nothing_and_runs_nothing() {
    let clock = Manual::default();
    let mut session = Market::new(SPINNING).open_with(&[], &clock);
    keys(&mut session, &["s"]);
    assert_eq!(first(&session), "loading 2");
    assert_eq!(session.due(), None);
    clock.advance(millis(1000));
    assert_eq!((session.until(), session.overdue()), (None, false));
    assert_eq!(first(&session), "loading 2");
    keys(&mut session, &["s"]);
    assert_eq!(first(&session), "◐ loading 3");
    assert_eq!(session.due(), Some(millis(1125)));
    let mut clipped = Market::new(CLIPPED).open_with(&[], &clock);
    assert_eq!(clipped.due(), None);
    block_on(clipped.resize(Size {
        columns: 61,
        rows: 8,
    }));
    assert!(first(&clipped).ends_with('◐'));
    assert_eq!(clipped.due(), Some(millis(1125)));
}

#[test]
fn a_hidden_screen_s_spinner_schedules_nothing_until_it_is_shown() {
    let clock = Manual::default();
    let mut session = Market::new(SPINNING).open_with(&[], &clock);
    block_on(session.shown(false));
    assert_eq!(session.due(), None);
    clock.advance(millis(300));
    block_on(session.shown(true));
    assert_eq!(first(&session), "◑ loading 2");
    assert_eq!(session.due(), Some(millis(375)));
}

#[test]
fn the_loop_turns_a_spinner_at_each_step_and_waits_without_limit_once_it_is_gone() {
    let clock = Manual::default();
    let step = millis(125);
    let mut inbox = scripted(
        &clock,
        step,
        vec![
            Waited::Timeout,
            Waited::Timeout,
            Waited::Message(Message::Press(key("s"))),
        ],
    );
    let mut seen = Vec::new();
    block_on(serve(
        Market::new(SPINNING).sessions_tall(&clock),
        &mut inbox,
        &mut |update: Update| {
            seen.push(update.frame.text()[0].clone());
            true
        },
    ));
    assert_eq!(
        seen,
        ["◐ loading 1", "◓ loading 1", "◑ loading 1", "loading 2"]
    );
    assert_eq!(inbox.timeouts, [Some(step), Some(step), Some(step), None]);
}

const PICTURED: &str = r#"const picture = { type: "image", svg: "<svg xmlns='http://www.w3.org/2000/svg'/>", width: 3, height: 1 };
let shown = "covered";
const screens: Record<string, unknown> = {
  covered: { type: "layer", children: [{ type: "row", padX: 1, children: [{ type: "spinner" }] }, picture] },
  under: { type: "layer", children: [picture, { type: "spinner" }] },
  beside: { type: "layer", children: [{ type: "row", padX: 3, children: [{ type: "spinner" }] }, picture] },
  partly: { type: "layer", children: [{ type: "row", padX: 2, children: [{ type: "spinner" }] }, { ...picture, width: 2 }] },
  clipped: { type: "layer", children: [{ type: "spinner" }, { type: "row", padX: 1, children: [picture] }] },
};
tx.mount({
  view: () => screens[shown] as Node,
  key: (key: Key) => { shown = { c: "covered", u: "under", b: "beside", p: "partly", l: "clipped" }[key.key] ?? shown; },
});
"#;

#[test]
fn a_spinner_under_an_image_schedules_nothing_and_one_beside_or_uncovered_turns() {
    let clock = Manual::default();
    let mut session = Market::new(PICTURED).open_with(&[], &clock);
    let mut scheduled = |name: &str| {
        keys(&mut session, &[name]);
        assert_eq!(session.failure(), None, "{name}");
        assert_eq!(session.frame().images().len(), 1, "{name}");
        assert!(first(&session).contains('◐'), "{name}");
        session.due()
    };
    assert_eq!(scheduled("c"), None);
    assert_eq!(scheduled("u"), None);
    assert_eq!(scheduled("b"), Some(millis(125)));
    assert_eq!(scheduled("p"), Some(millis(125)));
    assert_eq!(scheduled("l"), Some(millis(125)));
}

const COVERING: &str = r#"tx.mount({
  view: () => ({ type: "row", children: [{ type: "spinner" }, { type: "text", text: " waiting" }] }) as unknown as Node,
  key: () => { void tx.select({ message: "Pick", options: [{ label: "a", value: "a" }] }); },
});
"#;

#[test]
fn a_spinner_under_a_dialog_schedules_no_step_of_its_own() {
    let clock = Manual::default();
    let mut session = Market::new(COVERING).open_tall(&clock);
    assert_eq!(session.due(), Some(millis(125)));
    keys(&mut session, &["x"]);
    assert!(!first(&session).contains('◐'));
    assert!(!session.frame().spins());
    assert_ne!(session.due(), Some(millis(125)));
    keys(&mut session, &["escape"]);
    assert_eq!(first(&session), "◐ waiting");
    assert_eq!(session.due(), Some(millis(125)));
}

const SPAWNING: &str = r#"let invalid = false;
tx.mount({
  view: () => (invalid ? { type: "tabel" } : { type: "text", text: "running" }) as unknown as Node,
  open: (args: readonly string[]) => { void tx.spawn({ program: "sleep", args: ["1000"], cwd: args[0] }); },
  key: async (key: Key) => {
    if (key.key === "v") {
      invalid = true;
    } else if (key.key === "l") {
      const again = async (): Promise<void> => { try { await tx.select({ message: "m", options: [] }); } catch { await again(); } };
      await again();
    }
  },
});
"#;

fn routed(launch: Launch) -> Session<tx_plugin::Routed<Desktop>> {
    block_on(Session::open(
        tx_plugin::Routed::new(Desktop::new("3.0.0-test", Limits::default())),
        launch,
        Rc::new(Manual::default()),
        TALL,
    ))
}

fn running_in(place: &Path) -> bool {
    fs::read_dir("/proc")
        .expect("the process list is read")
        .flatten()
        .any(|entry| fs::read_link(entry.path().join("cwd")).is_ok_and(|cwd| cwd == place))
}

fn spawned_then_refused(name: &str) -> Option<String> {
    let market = Market::new(SPAWNING);
    let place = tempfile::tempdir().expect("a temporary directory");
    let path = place.path().canonicalize().expect("the directory resolves");
    let mut launch = market.launch(&[&path.display().to_string()]);
    launch.plugin.grant.exec = vec![String::from("sleep")];
    let mut session = routed(launch);
    assert_eq!(session.failure(), None);
    assert_eq!(session.frame().text()[0], "running");
    assert!(running_in(&path));
    block_on(session.press(&key(name)));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while running_in(&path) {
        assert!(std::time::Instant::now() < deadline, "a program still runs");
        std::thread::sleep(Duration::from_millis(10));
    }
    session.failure().map(|failure| failure.message.clone())
}

#[test]
fn a_program_a_screen_spawned_ends_when_its_description_is_refused() {
    assert_eq!(
        spawned_then_refused("v").as_deref(),
        Some("the plugin described an invalid screen: root has the unknown type \"tabel\"")
    );
    let thrown = Market::new("tx.mount({ view: () => { throw new Error(\"thrown\"); } });\n");
    assert!(routed(thrown.launch(&[])).failure().is_some());
    let broken = Market::new("throw new Error(\"broken\");\n");
    assert!(routed(broken.launch(&[])).failure().is_some());
}

#[test]
fn a_program_a_screen_spawned_ends_when_its_dialogs_are_refused_too_often() {
    assert_eq!(
        spawned_then_refused("l").as_deref(),
        Some("the plugin asked for a dialog again each time it was refused, 100 times")
    );
}
