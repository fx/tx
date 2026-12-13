use std::{cell::RefCell, fs, path::Path, rc::Rc};

use serde_json::json;
use tempfile::TempDir;
use tx_plugin::{Cause, Desktop, Failure, Limits, Plugin, Position, block_on};
use tx_ui::{
    Answer, Appearance, Hue, Inert, Interaction, Interactive, KEYS, Key, Launch, Modifiers,
    NodeEvent, Pacer, Press, Reserved, Session, Size, Theme, Variable, diagnostic, layout, press,
    unclaimed, unclaimed_on_the_web,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 8,
};

struct Market {
    directory: TempDir,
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
                entry: String::from("index.ts"),
            },
            name: String::from("sample"),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    fn open_with(&self, args: &[&str], interaction: Box<dyn Interaction>) -> Session<Desktop> {
        block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            self.launch(args),
            interaction,
            SIZE,
        ))
    }

    fn open(&self) -> Session<Desktop> {
        self.open_with(&[], Box::new(Inert))
    }
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a key the table knows")
}

fn shown(session: &Session<Desktop>) -> Vec<String> {
    session.frame().text()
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
fn a_new_description_is_asked_for_after_a_delivered_result_or_an_arrived_image() {
    let mut session = Market::new(
        "let views = 0;\ntx.mount({ view: () => { views += 1; return { type: \"text\", text: String(views) }; } });\n",
    )
    .open();
    assert_eq!(first(&session), "1");
    block_on(session.delivered());
    assert_eq!(first(&session), "2");
    block_on(session.image_arrived());
    assert_eq!(first(&session), "3");
    block_on(session.resize(SIZE));
    assert_eq!(first(&session), "3");
}

#[test]
fn arguments_reach_open_before_the_first_view() {
    let source = "let opened = \"never\";\ntx.mount({\n  view: () => ({ type: \"text\", text: opened }),\n  open: (args: readonly string[]) => { if (args.length === 0) { throw new Error(\"no arguments\"); } opened = args.join(\" \"); },\n});\n";
    let market = Market::new(source);
    assert_eq!(
        first(&market.open_with(&["a", "b c"], Box::new(Inert))),
        "a b c"
    );
    assert_eq!(first(&market.open()), "never");
    let silent = Market::new("tx.mount({ view: () => ({ type: \"text\", text: \"shown\" }) });\n");
    assert_eq!(
        first(&silent.open_with(&["ignored"], Box::new(Inert))),
        "shown"
    );
}

struct Probe {
    offered: Rc<RefCell<Vec<String>>>,
}

impl Interaction for Probe {
    fn kinds(&self) -> &[&'static str] {
        &["probe"]
    }

    fn offer(&mut self, node: &Interactive, key: &Key) -> Answer {
        self.offered
            .borrow_mut()
            .push(format!("{}:{}", node.id, key.key));
        match key.key.as_str() {
            "down" => Answer::Consumed,
            "enter" => Answer::Settled(NodeEvent::Submit {
                id: node.id.clone(),
                result: node.members.get("value").cloned().unwrap_or_default(),
            }),
            "escape" => Answer::Settled(NodeEvent::Cancel {
                id: node.id.clone(),
            }),
            _ => Answer::Passed,
        }
    }
}

const ROUTED: &str = "const log: string[] = [];\nlet focusOn = \"second\";\ntx.mount({\n  view: () => ({ type: \"col\", children: [\n    { type: \"text\", text: log.join(\" \") },\n    { type: \"probe\", id: \"first\", value: 1, focus: focusOn === \"first\" },\n    { type: \"probe\", id: \"second\", value: 2, focus: focusOn === \"second\" },\n  ] }) as unknown as Node,\n  key: (key: Key) => { log.push(`key:${key.key}`); if (key.key === \"x\") { focusOn = \"none\"; } },\n  event: (event: NodeEvent) => { log.push(`${event.type}:${event.id}:${event.type === \"submit\" ? JSON.stringify(event.result) : \"\"}`); },\n});\n";

#[test]
fn a_focused_node_takes_its_keys_first() {
    let offered = Rc::new(RefCell::new(Vec::new()));
    let probe = Probe {
        offered: Rc::clone(&offered),
    };
    let mut session = Market::new(ROUTED).open_with(&[], Box::new(probe));
    block_on(session.press(&key("down")));
    assert_eq!(first(&session), "");
    block_on(session.press(&key("enter")));
    assert_eq!(first(&session), "submit:second:2");
    block_on(session.press(&key("escape")));
    assert_eq!(first(&session), "submit:second:2 cancel:second:");
    block_on(session.press(&key("x")));
    assert_eq!(first(&session), "submit:second:2 cancel:second: key:x");
    block_on(session.press(&key("down")));
    assert_eq!(
        first(&session),
        "submit:second:2 cancel:second: key:x key:down"
    );
    assert_eq!(
        *offered.borrow(),
        ["second:down", "second:enter", "second:escape", "second:x"]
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
fn failures_in_key_event_and_open_replace_the_screen() {
    let throwing = |member: &str| {
        Market::new(&format!(
            "tx.mount({{ view: () => ({{ type: \"probe\", id: \"p\", focus: true }}) as unknown as Node, {member}: () => {{ throw new Error(\"{member} broke\"); }} }});\n"
        ))
    };
    let probe = || {
        Box::new(Probe {
            offered: Rc::default(),
        })
    };
    let mut keyed = throwing("key").open_with(&[], probe());
    block_on(keyed.press(&key("a")));
    assert_eq!(
        keyed.failure().map(|failure| failure.message.as_str()),
        Some("Error: key broke")
    );
    let mut evented = throwing("event").open_with(&[], probe());
    block_on(evented.press(&key("enter")));
    assert_eq!(
        evented.failure().map(|failure| failure.message.as_str()),
        Some("Error: event broke")
    );
    let opened = throwing("open").open_with(&["a"], probe());
    assert_eq!(
        opened.failure().map(|failure| failure.message.as_str()),
        Some("Error: open broke")
    );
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
        Box::new(Inert),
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
fn with_no_home_claim_the_host_says_so_how_to_open_a_plugin_and_names_the_reserved_keys() {
    assert_eq!(
        layout(
            &unclaimed(),
            Size {
                columns: 70,
                rows: 4
            },
            &Theme::DEFAULT,
        )
        .text(),
        [
            "tx: no plugin claims the home screen",
            "Run tx <plugin> [arguments] to open a plugin by name.",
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
fn a_node_event_is_delivered_as_plain_data() {
    assert_eq!(
        NodeEvent::Submit {
            id: String::from("a"),
            result: json!([1])
        }
        .to_value(),
        json!({ "id": "a", "type": "submit", "result": [1] })
    );
    assert_eq!(
        NodeEvent::Cancel {
            id: String::from("b")
        }
        .to_value(),
        json!({ "id": "b", "type": "cancel" })
    );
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

#[test]
fn each_key_is_answered_and_drawn_before_the_next_is_delivered() {
    let market = Market::new(COUNTER);
    let mut session = market.open();
    let mut pacer = Pacer::default();
    let mut drawn = Vec::new();
    let mut deliver = |session: &mut Session<Desktop>, press: Option<Press>| {
        if let Some(press) = press {
            block_on(session.press(&press));
            drawn.push(first(session));
        }
    };
    let delivered = pacer.press(key("a"));
    assert_eq!(delivered, Some(key("a")));
    deliver(&mut session, delivered);
    assert_eq!(pacer.press(key("b")), None);
    assert_eq!(pacer.press(key("c")), None);
    assert_eq!(first(&session), "count 1 keys a");
    let next = pacer.presented();
    assert_eq!(next, Some(key("b")));
    deliver(&mut session, next);
    let next = pacer.presented();
    assert_eq!(next, Some(key("c")));
    deliver(&mut session, next);
    assert_eq!(pacer.presented(), None);
    assert_eq!(
        drawn,
        ["count 1 keys a", "count 2 keys a,b", "count 3 keys a,b,c"]
    );
    assert_eq!(pacer.press(key("d")), Some(key("d")));
}

#[test]
fn reload_waits_for_the_key_being_answered_and_drops_the_keys_behind_it() {
    let mut pacer = Pacer::default();
    let reload = key("f8");
    assert_eq!(pacer.press(key("a")), Some(key("a")));
    assert_eq!(pacer.press(key("b")), None);
    assert_eq!(pacer.press(reload.clone()), None);
    assert_eq!(pacer.press(key("c")), None);
    assert_eq!(pacer.presented(), Some(reload));
    assert_eq!(pacer.presented(), Some(key("c")));
    assert_eq!(pacer.presented(), None);
    assert_eq!(pacer.presented(), None);
    assert_eq!(pacer.press(key("f8")), Some(key("f8")));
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
        rows: 4,
    };
    let failure = Failure {
        cause: Cause::Exception,
        message: String::from("it broke"),
        position: None,
    };
    for shown in [
        unclaimed(),
        diagnostic("sample", &failure, Path::new("/nowhere"), size),
    ] {
        let frame = layout(&shown, size, &theme);
        let ink = |row: u16| frame.cell(0, row).map(|cell| cell.ink);
        assert_eq!(ink(0), Some(theme.paint(Variable::Strong, None)));
        assert_eq!(ink(1), Some(theme.paint(Variable::Content, None)));
        assert_eq!(ink(3), Some(theme.paint(Variable::Chrome, None)));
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
