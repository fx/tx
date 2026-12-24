use std::{cell::Cell, fs, path::Path, rc::Rc, time::Duration};

use tempfile::TempDir;
use tx_plugin::{Desktop, Limits, Plugin, block_on};
use tx_ui::{
    Approval, Arrival, CELL, Clock, Delivery, Dimensions, Directory, Fingerprint, First, Home,
    Launch, Modifiers, Opening, Pointed, Press, Session, Sessions, Size, Source, Start, press,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 16,
};

const NARROW: Size = Size {
    columns: 20,
    rows: 16,
};

const KEEPING: &str = r#"let views = 0;
let said = "nothing";
let kept: Node | undefined;
const frozen = <T>(value: T): T => {
  if (typeof value === "object" && value !== null) {
    for (const held of Object.values(value)) { frozen(held); }
    Object.freeze(value);
  }
  return value;
};
const say = (text: string): void => { said = text; kept = undefined; };
tx.mount({
  view: () => {
    views += 1;
    kept ??= frozen({ type: "col", children: [{ type: "text", text: `view ${views} ${said}` }, NODE] } as unknown as Node);
    return kept;
  },
  key: async (key: Key) => {
    if (key.key === "s") {
      const chosen = await tx.select({ message: "Pick", options: [{ label: "a", value: "a" }, { label: "b", value: "b" }] });
      if (chosen !== undefined) { say(JSON.stringify(chosen.selected)); }
    } else if (key.key === "n") {
      say("n");
    }
  },
  event: (event: NodeEvent) => { say(`${event.type} ${event.id}`); },
});
"#;

const EMPTY: &str = r#"{ type: "text", text: "" }"#;

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Manual {
    fn advance(&self, milliseconds: u64) {
        self.0
            .set(self.0.get() + Duration::from_millis(milliseconds));
    }
}

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

struct Market(TempDir);

impl Market {
    fn holding(node: &str) -> Self {
        Self::new(&KEEPING.replace("NODE", node))
    }

    fn new(source: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
        Self(directory)
    }

    fn open(&self, clock: &Manual) -> Session<Desktop> {
        block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            launch(self.0.path(), "first"),
            Rc::new(clock.clone()),
            SIZE,
        ))
    }
}

fn launch(marketplace: &Path, name: &str) -> Launch {
    Launch {
        plugin: Plugin {
            marketplace: marketplace.to_path_buf(),
            entry: Some(String::from("index.ts")),
            ..Plugin::default()
        },
        name: name.to_owned(),
        args: Vec::new(),
    }
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a known key")
}

fn keys(session: &mut Session<Desktop>, names: &[&str]) {
    for name in names {
        block_on(session.press(&key(name)));
    }
}

fn line(session: &Session<Desktop>, row: usize) -> String {
    session.frame().text()[row].clone()
}

fn delivered(session: &mut Session<Desktop>) -> (u64, u64) {
    block_on(session.delivered());
    (session.framed(), session.described())
}

#[test]
fn a_kept_description_keeps_its_frame_until_the_plugin_returns_another() {
    let mut session = Market::holding(EMPTY).open(&Manual::default());
    assert_eq!(line(&session, 0), "view 1 nothing");
    let opened = (session.framed(), session.described());
    assert_eq!(delivered(&mut session), opened);
    keys(&mut session, &["x"]);
    assert_eq!((session.framed(), session.described()), opened);
    keys(&mut session, &["n"]);
    assert_eq!(line(&session, 0), "view 4 n");
    assert_ne!(session.framed(), opened.0);
    assert_ne!(session.described(), opened.1);
    assert_eq!(session.failure(), None);
}

#[test]
fn a_tree_changed_in_place_under_a_frozen_root_is_drawn_as_it_is() {
    let market = Market::new(
        "const children: Node[] = [];\nconst root: Node = Object.freeze({ type: \"col\", children });\ntx.mount({ view: () => root, key: (key: Key) => { children.push({ type: \"text\", text: key.key }); } });\n",
    );
    let mut session = market.open(&Manual::default());
    keys(&mut session, &["a", "b"]);
    assert_eq!(session.frame().text()[..3], ["a", "b", ""]);
}

#[test]
fn a_resize_lays_a_kept_description_out_in_the_new_space() {
    let mut session = Market::holding(r#"{ type: "rule" }"#).open(&Manual::default());
    assert_eq!(line(&session, 1), "─".repeat(60));
    let opened = session.described();
    block_on(session.resize(NARROW));
    assert_eq!(session.frame().size(), NARROW);
    assert_eq!(line(&session, 0), "view 1 nothing");
    assert_eq!(line(&session, 1), "─".repeat(20));
    assert_ne!(session.described(), opened);
    let resized = (session.framed(), session.described());
    assert_eq!(delivered(&mut session), resized);
}

#[test]
fn every_node_that_holds_others_is_searched_for_what_moves_by_itself() {
    let around = |held: &str| {
        [
            format!("{{ type: \"row\", children: [{held}] }}"),
            format!("{{ type: \"col\", children: [{held}] }}"),
            format!("{{ type: \"box\", children: [{held}] }}"),
            format!("{{ type: \"layer\", children: [{held}] }}"),
        ]
    };
    for node in around(EMPTY) {
        let mut session = Market::holding(&node).open(&Manual::default());
        let opened = (session.framed(), session.described());
        assert_eq!(delivered(&mut session), opened, "{node}");
    }
    for node in around(r#"{ type: "spinner" }"#) {
        let mut session = Market::holding(&node).open(&Manual::default());
        let opened = session.framed();
        assert_ne!(delivered(&mut session).0, opened, "{node}");
    }
}

#[test]
fn a_spinner_keeps_turning_in_a_kept_description() {
    let clock = Manual::default();
    let mut session = Market::holding(r#"{ type: "spinner" }"#).open(&clock);
    assert_eq!(line(&session, 1), "◐");
    clock.advance(125);
    block_on(session.tick());
    assert_eq!(line(&session, 1), "◓");
    clock.advance(125);
    block_on(session.delivered());
    assert_eq!(line(&session, 1), "◑");
    assert_eq!(line(&session, 0), "view 1 nothing");
}

fn height(session: &Session<Desktop>) -> (u32, bool) {
    let placement = &session.frame().images()[0];
    (placement.area.height, placement.sized)
}

#[test]
fn a_picture_that_arrives_and_a_changed_cell_shape_size_an_image_of_a_kept_description() {
    let mut session =
        Market::holding(r#"{ type: "image", src: "a.png", width: 20 }"#).open(&Manual::default());
    assert_eq!(height(&session), (8, false));
    let run = session.run();
    block_on(session.image_arrived(&Arrival {
        run,
        source: Fingerprint::of(&Source::Asset(String::from("a.png"))),
        size: Dimensions::new(84.0, 60.0),
    }));
    assert_eq!(height(&session), (6, true));
    let square = Dimensions::new(10.0, 10.0).expect("a cell");
    session.measure(square);
    let (tall, _) = height(&session);
    assert!(tall > 6, "{tall}");
    let measured = (session.framed(), session.described());
    session.measure(square);
    assert_eq!(delivered(&mut session), measured);
    block_on(session.shown(false));
    session.measure(CELL);
    assert_eq!(height(&session), (tall, true));
    block_on(session.shown(true));
    assert_eq!(height(&session), (6, true));
    assert_eq!(line(&session, 0), "view 1 nothing");
}

#[test]
fn a_kept_description_still_hears_the_pointer() {
    let mut session = Market::holding(r#"{ type: "text", text: "go", click: "go", hover: "go" }"#)
        .open(&Manual::default());
    let mut point = |pointed: Pointed| {
        block_on(session.delivered());
        let screen = session.screen();
        assert_eq!(
            block_on(session.point(screen, &pointed)),
            Delivery::Delivered
        );
        line(&session, 0)
    };
    let id = || Some(String::from("go"));
    assert_eq!(point(Pointed::Hover(id())), "view 3 enter go");
    assert_eq!(point(Pointed::Hover(None)), "view 5 leave go");
    let click = Pointed::Click {
        id: id(),
        count: 1,
        open: None,
    };
    assert_eq!(point(click), "view 7 click go");
}

#[test]
fn a_dialog_opens_moves_and_closes_over_a_kept_description() {
    let clock = Manual::default();
    let mut session = Market::holding(EMPTY).open(&clock);
    let opened = session.frame().clone();
    keys(&mut session, &["s"]);
    assert!(line(&session, 0).starts_with("╔═ Pick ═╗"));
    let asked = session.frame().clone();
    block_on(session.delivered());
    assert_eq!(session.frame(), &asked);
    keys(&mut session, &["down"]);
    assert_ne!(session.frame(), &asked);
    keys(&mut session, &["escape"]);
    assert_eq!(session.frame(), &opened);
    let closed = (session.framed(), session.described());
    assert_eq!(delivered(&mut session), closed);
    keys(&mut session, &["s", "down", "enter"]);
    clock.advance(60);
    block_on(session.tick());
    clock.advance(60);
    block_on(session.tick());
    assert!(line(&session, 0).ends_with(r#"["b"]"#));
    assert_eq!(session.failure(), None);
}

#[test]
fn a_node_that_takes_keys_keeps_its_state_in_a_kept_description() {
    let clock = Manual::default();
    let mut session = Market::holding(
        r#"{ type: "input", id: "name", focus: true, request: { message: "Name" } }"#,
    )
    .open(&clock);
    let typed = press("h", Some("h"), Modifiers::default()).expect("a known key");
    block_on(session.press(&typed));
    assert_eq!(line(&session, 2), "│ h█     │");
    block_on(session.delivered());
    assert_eq!(line(&session, 2), "│ h█     │");
    assert_eq!(line(&session, 0), "view 1 nothing");
    keys(&mut session, &["enter"]);
    for _ in 0..2 {
        clock.advance(60);
        block_on(session.tick());
    }
    assert!(line(&session, 0).ends_with("submit name"));
}

#[test]
fn a_reload_reads_the_description_afresh() {
    let market = Market::holding(EMPTY);
    let mut session = market.open(&Manual::default());
    block_on(session.delivered());
    let before = session.framed();
    keys(&mut session, &["n", "f8"]);
    assert_eq!(line(&session, 0), "view 1 nothing");
    let reloaded = session.framed();
    assert_ne!(reloaded, before);
    assert_eq!(delivered(&mut session).0, reloaded);
}

struct Nowhere;

impl Directory for Nowhere {
    fn open(&self, _: &str) -> Opening {
        unreachable!("the test opens each plugin itself")
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        unreachable!("no plugin needs approval")
    }
}

#[test]
fn a_plugin_left_and_opened_again_shows_its_kept_description_in_the_space_there_is() {
    let first = Market::holding(r#"{ type: "rule" }"#);
    let second = Market::holding(EMPTY);
    let mut sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(launch(first.0.path(), "first")),
        },
        Rc::new(Manual::default()),
        Box::new(Nowhere),
        SIZE,
    ));
    let (opened, frame) = (sessions.framed(), sessions.frame().clone());
    block_on(sessions.open(launch(second.0.path(), "second")));
    let other = sessions.framed();
    assert_ne!(other, opened);
    block_on(sessions.open(launch(first.0.path(), "first")));
    assert_eq!((sessions.framed(), sessions.frame()), (opened, &frame));
    block_on(sessions.home());
    let notice = sessions.framed();
    assert!(![opened, other].contains(&notice));
    assert!(!sessions.carries());
    block_on(sessions.resize(NARROW));
    assert_ne!(sessions.framed(), notice);
    block_on(sessions.open(launch(first.0.path(), "first")));
    assert_eq!(
        sessions.frame().text()[..2],
        [String::from("view 1 nothing"), "─".repeat(20)]
    );
}
