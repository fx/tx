use std::{cell::Cell, collections::VecDeque, fs, rc::Rc, time::Duration};

use serde_json::json;
use tempfile::TempDir;
use tx_plugin::{Desktop, Grant, Limits, Plugin, block_on};
use tx_ui::{
    Approval, Button, Clock, Color, Corner, Corners, Directory, First, Frame, Home, Inbox, Input,
    Launch, Message, Modifier, Modifiers, Node, Opening, Pointed, Pointer, Pointing, Rect, Region,
    Session, Sessions, Size, Spot, Start, Target, Theme, Update, Waited, Waiting, layout, press,
    serve, validate,
};

const SIZE: Size = Size {
    columns: 40,
    rows: 8,
};

const SCREEN: &str = r##"const seen: string[] = [];
let note = "";
tx.mount({
  view: () => ({
    type: "col",
    children: [
      {
        type: "row",
        click: "row",
        hover: "menu",
        children: [
          { type: "text", text: "remove", click: "remove", hover: "help" },
          { type: "text", text: " keep", hover: "menu" },
        ],
      },
      { type: "text", text: `${seen.length} ${seen.slice(-2).join(" ")}` },
      { type: "text", text: " pill ", click: "pill", round: true, bg: "#334455" },
      { type: "text", text: note },
    ],
  }),
  key: (key: Key) => {
    if (key.key === "s") {
      void tx.select({ message: "Pick", options: [{ label: "a", value: 1 }] });
    }
  },
  event: (happened: NodeEvent) => {
    const count = happened.type === "click" ? `x${happened.count}` : "";
    seen.push(`${happened.type}:${happened.id}${count}`);
    try {
      tx.clipboard.write(happened.id);
      note = "written";
    } catch (error) {
      note = (error as Error).message.slice(0, 40);
    }
    if (happened.type === "leave" && happened.id === "fails") {
      throw new Error("left");
    }
    if (happened.type === "leave" && happened.id === "asks") {
      void tx.input({ message: "Name" });
    }
  },
});
"##;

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

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

impl Market {
    fn new(source: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
        Self { directory }
    }

    fn launch(&self) -> Launch {
        Launch {
            plugin: Plugin {
                marketplace: self.directory.path().to_path_buf(),
                entry: String::from("index.ts"),
                grant: Grant {
                    clipboard: true,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("pointed"),
            args: Vec::new(),
        }
    }

    fn open(&self) -> Session<Desktop> {
        block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            self.launch(),
            Rc::new(Manual::default()),
            SIZE,
        ))
    }

    fn sessions(&self, first: First<<Desktop as tx_plugin::Engine>::Isolate>) -> Sessions<Desktop> {
        block_on(Sessions::start(
            Desktop::new("3.0.0-test", Limits::default()),
            Start {
                home: Home::Unclaimed,
                first,
            },
            Rc::new(Manual::default()),
            Box::new(Served(self.launch())),
            SIZE,
        ))
    }
}

fn spot(column: u16, row: u16) -> Spot {
    Spot { column, row }
}

fn primary(at: Option<Spot>, count: u32) -> Pointing {
    Pointing {
        at,
        button: Button::Primary,
        modifiers: Modifiers::default(),
        count,
    }
}

fn click(id: &str, count: u32) -> Pointed {
    Pointed::Click {
        id: id.to_owned(),
        count,
    }
}

fn hover(id: Option<&str>) -> Pointed {
    Pointed::Hover(id.map(str::to_owned))
}

fn line(session: &Session<Desktop>, row: usize) -> String {
    session.frame().text()[row].clone()
}

fn frame(value: &serde_json::Value, size: Size) -> Frame {
    let description = validate(value, &[]).expect("the description is valid");
    layout(&description.root, size, &Theme::DEFAULT)
}

struct Driven {
    _market: Market,
    session: Session<Desktop>,
    pointer: Pointer,
    delivered: Vec<bool>,
}

impl Driven {
    fn new(source: &str) -> Self {
        let market = Market::new(source);
        let session = market.open();
        let mut pointer = Pointer::default();
        pointer.receive(session.holds_pointer(), false);
        Self {
            _market: market,
            session,
            pointer,
            delivered: Vec::new(),
        }
    }

    fn deliver(&mut self, pointed: Vec<Pointed>) {
        for pointed in pointed {
            let delivered = block_on(self.session.point(&pointed));
            self.delivered.push(delivered);
            self.pointer
                .receive(self.session.holds_pointer(), !delivered);
        }
    }

    fn moved(&mut self, at: Option<Spot>) -> Vec<Pointed> {
        let pointed = self.pointer.moved(self.session.frame(), at);
        self.deliver(pointed.clone());
        pointed
    }

    fn clicked(&mut self, at: Spot, count: u32) -> Option<Pointed> {
        self.pointer.pressed(primary(Some(at), count));
        let pointed = self
            .pointer
            .released(self.session.frame(), primary(Some(at), count));
        self.deliver(pointed.clone().into_iter().collect());
        pointed
    }

    fn key(&mut self, name: &str) {
        let pressed = press(name, None, Modifiers::default()).expect("a key the table knows");
        block_on(self.session.press(&pressed));
        self.pointer.receive(self.session.holds_pointer(), false);
    }

    fn seen(&self) -> String {
        line(&self.session, 1)
    }
}

#[test]
fn targets_and_regions_are_recorded_in_paint_order_with_their_visible_areas() {
    let shown = frame(
        &json!({
            "type": "col",
            "children": [
                { "type": "row", "click": "row", "hover": "menu", "round": true, "children": [
                    { "type": "text", "text": "abc", "click": "inner", "hover": "help" },
                ] },
                { "type": "text", "text": "gone", "click": "gone", "hover": "gone", "height": 0 },
                { "type": "layer", "height": 2, "children": [
                    { "type": "text", "text": "under", "click": "under" },
                    { "type": "text", "text": "ov", "click": "over", "round": true },
                ] },
                { "type": "row", "height": 3, "children": [
                    { "type": "col", "width": 4, "height": 3, "click": "cut", "round": true, "children": [] },
                ] },
            ],
        }),
        Size {
            columns: 10,
            rows: 5,
        },
    );
    let rect = |x, y, width, height| Rect {
        x,
        y,
        width,
        height,
    };
    let target = |id: &str, area, corners| Target {
        id: id.to_owned(),
        area,
        corners,
    };
    assert_eq!(
        shown.targets(),
        [
            target("row", rect(0, 0, 10, 1), Corners::ROUND),
            target("inner", rect(0, 0, 3, 1), Corners::SQUARE),
            target("under", rect(0, 1, 5, 1), Corners::SQUARE),
            target("over", rect(0, 1, 2, 1), Corners::ROUND),
            target(
                "cut",
                rect(0, 3, 4, 2),
                Corners::ROUND
                    .without(Corner::BottomLeft, true)
                    .without(Corner::BottomRight, true)
            ),
        ]
    );
    assert_eq!(
        shown.regions(),
        [
            Region {
                id: String::from("menu"),
                area: rect(0, 0, 10, 1)
            },
            Region {
                id: String::from("help"),
                area: rect(0, 0, 3, 1)
            },
        ]
    );
    let topmost = |at: Spot| shown.target(at).map(|target| target.id.as_str());
    assert_eq!(topmost(spot(1, 0)), Some("inner"));
    assert_eq!(topmost(spot(5, 0)), Some("row"));
    assert_eq!(topmost(spot(1, 1)), Some("over"));
    assert_eq!(topmost(spot(3, 1)), Some("under"));
    assert_eq!(topmost(spot(6, 1)), None);
    assert_eq!(topmost(spot(3, 4)), Some("cut"));
    assert_eq!(topmost(spot(4, 4)), None);
    let region = |at: Spot| shown.region(at).map(|region| region.id.as_str());
    assert_eq!(region(spot(2, 0)), Some("help"));
    assert_eq!(region(spot(3, 0)), Some("menu"));
    assert_eq!(region(spot(0, 1)), None);
    assert_eq!(region(spot(40, 40)), None);
}

#[test]
fn a_press_and_release_in_one_cell_of_a_target_is_a_click_with_the_platform_s_count() {
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "text", "text": "open", "click": "open:3" },
            { "type": "text", "text": "plain" },
        ] }),
        SIZE,
    );
    let mut pointer = Pointer::default();
    let mut clicked = |pressed: Pointing, released: Pointing| {
        pointer.pressed(pressed);
        pointer.released(&shown, released)
    };
    let at = Some(spot(1, 0));
    assert_eq!(
        clicked(primary(at, 1), primary(at, 1)),
        Some(click("open:3", 1))
    );
    assert_eq!(
        clicked(primary(at, 2), primary(at, 2)),
        Some(click("open:3", 2))
    );
    let held = Pointing {
        modifiers: Modifiers::default().with(Modifier::Ctrl, true),
        ..primary(at, 1)
    };
    assert_eq!(clicked(held, held), Some(click("open:3", 1)));
    assert_eq!(clicked(primary(at, 1), primary(Some(spot(2, 0)), 1)), None);
    assert_eq!(
        clicked(primary(Some(spot(1, 1)), 1), primary(Some(spot(1, 1)), 1)),
        None
    );
    assert_eq!(clicked(primary(None, 1), primary(None, 1)), None);
    let other = Pointing {
        button: Button::Other,
        ..primary(at, 1)
    };
    assert_eq!(clicked(other, other), None);
    assert_eq!(pointer.released(&shown, primary(at, 1)), None);
    pointer.pressed(primary(at, 1));
    pointer.pressed(other);
    assert_eq!(pointer.released(&shown, other), None);
    assert_eq!(
        pointer.released(&shown, primary(at, 1)),
        Some(click("open:3", 1))
    );
}

#[test]
fn a_press_that_moves_to_another_cell_is_never_a_click_and_hides_the_highlight() {
    let shown = frame(
        &json!({ "type": "text", "text": "open", "click": "open" }),
        SIZE,
    );
    let mut pointer = Pointer::default();
    let at = Some(spot(1, 0));
    assert_eq!(pointer.moved(&shown, at), [hover(None)]);
    assert_eq!(
        pointer.highlight(&shown).map(|target| target.id.as_str()),
        Some("open")
    );
    pointer.pressed(primary(at, 1));
    assert!(pointer.highlight(&shown).is_some());
    pointer.moved(&shown, Some(spot(2, 0)));
    assert_eq!(pointer.highlight(&shown), None);
    pointer.moved(&shown, at);
    assert_eq!(pointer.highlight(&shown), None);
    assert_eq!(pointer.released(&shown, primary(at, 1)), None);
    assert!(pointer.highlight(&shown).is_some());
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.left(&shown), [hover(None)]);
    assert_eq!(pointer.highlight(&shown), None);
    assert_eq!(pointer.released(&shown, primary(at, 1)), None);
    assert_eq!(pointer.highlight(&shown), None);
    pointer.pressed(primary(at, 1));
    pointer.moved(&shown, Some(spot(2, 0)));
    pointer.moved(&shown, at);
    assert_eq!(pointer.highlight(&shown), None);
    pointer.lifted();
    assert!(pointer.highlight(&shown).is_some());
    assert_eq!(pointer.released(&shown, primary(at, 1)), None);
}

#[test]
fn the_pointer_reports_the_topmost_region_and_splits_a_change_between_two() {
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "row", "hover": "menu", "children": [
                { "type": "text", "text": "help", "hover": "help" },
                { "type": "text", "text": " also", "hover": "menu" },
            ] },
        ] }),
        SIZE,
    );
    let mut pointer = Pointer::default();
    assert_eq!(
        pointer.moved(&shown, Some(spot(20, 0))),
        [hover(Some("menu"))]
    );
    assert_eq!(pointer.moved(&shown, Some(spot(20, 0))), []);
    assert_eq!(
        pointer.moved(&shown, Some(spot(6, 0))),
        [hover(Some("menu"))]
    );
    assert_eq!(
        pointer.moved(&shown, Some(spot(1, 0))),
        [hover(None), hover(Some("help"))]
    );
    assert_eq!(
        pointer.moved(&shown, Some(spot(2, 0))),
        [hover(Some("help"))]
    );
    assert_eq!(pointer.moved(&shown, Some(spot(2, 3))), [hover(None)]);
    assert_eq!(pointer.left(&shown), [hover(None)]);
    assert_eq!(pointer.left(&shown), []);
}

#[test]
fn while_delivery_is_held_nothing_is_reported_and_the_first_movement_after_catches_up() {
    let shown = frame(
        &json!({ "type": "text", "text": "open", "click": "open", "hover": "open" }),
        SIZE,
    );
    let mut pointer = Pointer::default();
    let at = Some(spot(1, 0));
    assert_eq!(pointer.moved(&shown, at), [hover(Some("open"))]);
    pointer.receive(true, false);
    assert_eq!(pointer.highlight(&shown), None);
    assert_eq!(pointer.moved(&shown, Some(spot(1, 3))), []);
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.released(&shown, primary(at, 1)), None);
    assert_eq!(pointer.moved(&shown, at), []);
    pointer.receive(false, false);
    assert!(pointer.highlight(&shown).is_some());
    assert_eq!(pointer.moved(&shown, at), [hover(Some("open"))]);
    assert_eq!(pointer.moved(&shown, at), []);
    pointer.receive(false, true);
    assert_eq!(pointer.moved(&shown, at), [hover(Some("open"))]);
}

#[test]
fn a_double_click_reaches_the_screen_twice_with_a_description_after_each() {
    let mut driven = Driven::new(SCREEN);
    assert_eq!(driven.clicked(spot(20, 0), 1), Some(click("row", 1)));
    assert_eq!(driven.seen(), "1 click:rowx1");
    assert_eq!(driven.clicked(spot(20, 0), 2), Some(click("row", 2)));
    assert_eq!(driven.seen(), "2 click:rowx1 click:rowx2");
}

#[test]
fn the_topmost_target_alone_takes_the_click() {
    let mut driven = Driven::new(SCREEN);
    driven.clicked(spot(2, 0), 1);
    driven.clicked(spot(8, 0), 1);
    driven.clicked(spot(3, 1), 1);
    driven.clicked(spot(2, 2), 1);
    assert_eq!(driven.seen(), "3 click:rowx1 click:pillx1");
    assert_eq!(line(&driven.session, 2), " pill");
    assert_eq!(driven.delivered, [true, true, true]);
}

#[test]
fn entering_and_leaving_alternate_from_the_outer_region_to_the_inner_and_out() {
    let mut driven = Driven::new(SCREEN);
    let mut log = Vec::new();
    for at in [
        Some(spot(20, 0)),
        Some(spot(2, 0)),
        Some(spot(3, 0)),
        Some(spot(20, 0)),
        None,
    ] {
        driven.moved(at);
        log.push(driven.seen());
    }
    assert_eq!(
        log,
        [
            "1 enter:menu",
            "3 leave:menu enter:help",
            "3 leave:menu enter:help",
            "5 leave:help enter:menu",
            "6 enter:menu leave:menu",
        ]
    );
    assert!(driven.delivered.iter().all(|delivered| *delivered));
}

#[test]
fn a_dialog_holds_the_pointer_and_the_first_movement_after_it_delivers_the_leave() {
    let mut driven = Driven::new(SCREEN);
    driven.moved(Some(spot(20, 0)));
    assert_eq!(driven.seen(), "1 enter:menu");
    driven.key("s");
    assert!(driven.session.holds_pointer());
    assert_eq!(driven.clicked(spot(20, 0), 1), None);
    assert_eq!(driven.moved(Some(spot(20, 5))), []);
    assert_eq!(driven.pointer.highlight(driven.session.frame()), None);
    assert!(!block_on(driven.session.point(&click("row", 1))));
    assert!(!block_on(driven.session.point(&hover(None))));
    driven.key("escape");
    assert!(!driven.session.holds_pointer());
    assert_eq!(driven.moved(Some(spot(20, 5))), [hover(None)]);
    assert_eq!(driven.seen(), "2 enter:menu leave:menu");
}

#[test]
fn a_pointer_event_is_not_a_key_press_for_the_clipboard() {
    let mut driven = Driven::new(SCREEN);
    driven.clicked(spot(2, 2), 1);
    let refused = "tx.clipboard.write is refused: it is hon";
    assert_eq!(line(&driven.session, 3), refused);
    driven.moved(Some(spot(20, 0)));
    assert_eq!(line(&driven.session, 3), refused);
    driven.moved(None);
    assert_eq!(line(&driven.session, 3), refused);
    assert_eq!(driven.session.effects(), []);
    assert_eq!(driven.seen(), "3 enter:menu leave:menu");
}

#[test]
fn a_hover_message_that_names_another_region_leaves_the_old_one_first() {
    let mut driven = Driven::new(SCREEN);
    driven.deliver(vec![
        hover(Some("menu")),
        hover(Some("help")),
        hover(Some("help")),
    ]);
    assert_eq!(driven.seen(), "3 leave:menu enter:help");
    assert_eq!(driven.delivered, [true, true, true]);
}

#[test]
fn a_leave_that_fails_the_plugin_or_opens_a_dialog_withholds_the_enter() {
    let mut driven = Driven::new(SCREEN);
    driven.deliver(vec![hover(Some("asks")), hover(Some("menu"))]);
    assert_eq!(driven.delivered, [true, false]);
    assert!(driven.session.holds_pointer());
    let mut failing = Driven::new(SCREEN);
    failing.deliver(vec![hover(Some("fails")), hover(Some("menu"))]);
    assert_eq!(failing.delivered, [true, false]);
    assert!(failing.session.failure().is_some());
    assert!(failing.session.holds_pointer());
    assert!(!block_on(failing.session.point(&click("row", 1))));
}

#[test]
fn a_reloaded_plugin_is_told_again_which_region_the_pointer_is_in() {
    let mut driven = Driven::new(SCREEN);
    driven.moved(Some(spot(20, 0)));
    driven.key("f8");
    assert_eq!(driven.seen(), "0");
    driven.deliver(vec![hover(Some("menu"))]);
    assert_eq!(driven.seen(), "1 enter:menu");
}

#[test]
fn a_hidden_session_holds_the_pointer() {
    let mut session = Market::new(SCREEN).open();
    block_on(session.shown(false));
    assert!(session.holds_pointer());
    assert!(!block_on(session.point(&hover(Some("menu")))));
    block_on(session.shown(true));
    assert!(block_on(session.point(&hover(Some("menu")))));
}

#[test]
fn the_approval_screen_holds_the_pointer_until_the_plugin_is_shown() {
    let market = Market::new(SCREEN);
    let approval = Approval {
        name: String::from("pointed"),
        marketplace: String::from("market"),
        text: vec![String::from("Marketplace market declares the clipboard.")],
        request: serde_json::Value::Null,
    };
    let mut sessions = market.sessions(First::Approval(approval));
    assert!(sessions.holds_pointer());
    assert!(!block_on(sessions.point(&click("row", 1))));
    let yes = press("y", Some("y"), Modifiers::default()).expect("a key the table knows");
    block_on(sessions.press(&yes));
    assert!(!sessions.holds_pointer());
    assert!(block_on(sessions.point(&click("row", 1))));
    assert_eq!(sessions.frame().text()[1], "1 click:rowx1");
}

struct Scripted(VecDeque<Waited>);

impl Inbox for Scripted {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        Box::pin(std::future::ready(
            self.0.pop_front().unwrap_or(Waited::Closed),
        ))
    }
}

#[test]
fn the_loop_answers_pointer_messages_in_order_with_keys_and_says_when_one_was_withheld() {
    let market = Market::new(SCREEN);
    let sessions = market.sessions(First::Plugin(market.launch()));
    let key = |name: &str| {
        Waited::Message(Message::Press(
            press(name, None, Modifiers::default()).expect("a key the table knows"),
        ))
    };
    let mut inbox = Scripted(VecDeque::from([
        Waited::Message(Message::Pointer(hover(Some("menu")))),
        Waited::Message(Message::Pointer(click("row", 1))),
        key("s"),
        Waited::Message(Message::Pointer(click("row", 2))),
        key("escape"),
        Waited::Message(Message::Resize(SIZE)),
    ]));
    let mut seen = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        seen.push((
            update.frame.text()[1].clone(),
            update.answered,
            update.held,
            update.withheld,
            update.clipboard,
        ));
        true
    }));
    let row = |text: &str, answered, held, withheld| {
        (text.to_owned(), answered, held, withheld, None::<String>)
    };
    assert_eq!(seen.len(), 7);
    assert_eq!(seen[0], row("0", false, false, false));
    assert_eq!(seen[1], row("1 enter:menu", true, false, false));
    assert_eq!(seen[2], row("2 enter:menu click:rowx1", true, false, false));
    assert!(seen[3].1 && seen[3].2 && !seen[3].3);
    assert!(seen[4].1 && seen[4].2 && seen[4].3);
    assert!(seen[5].1 && !seen[5].2 && !seen[5].3);
    assert_eq!(
        seen[6],
        row("2 enter:menu click:rowx1", false, false, false)
    );
}

#[test]
fn coalesced_updates_keep_the_newest_frame_and_every_answer_copy_and_withheld_event() {
    let blank = layout(&Node::col(Vec::new()), SIZE, &Theme::DEFAULT);
    let update = |answered, clipboard: Option<&str>, held, withheld| Update {
        frame: blank.clone(),
        answered,
        plugin: None,
        clipboard: clipboard.map(str::to_owned),
        held,
        withheld,
    };
    assert_eq!(
        update(true, Some("a"), true, true).merged(update(false, None, false, false)),
        update(true, Some("a"), false, true)
    );
    assert_eq!(
        update(false, Some("a"), false, false).merged(update(false, Some("b"), true, false)),
        update(false, Some("b"), true, false)
    );
}

#[test]
fn the_hover_highlight_is_the_dimmed_colour_at_fifteen_percent() {
    let hover = Theme::DEFAULT.highlights.hover;
    assert_eq!(hover.colour, Color::grey(0x8a));
    assert_eq!(hover.percent, 15);
    assert_eq!(hover.rgba(), 0x8a8a_8a26);
    let alpha = f64::from(hover.rgba() & 0xff) / 255.0;
    let over = |beneath: u8| {
        let blended =
            f64::from(beneath) + (f64::from(hover.colour.red) - f64::from(beneath)) * alpha;
        blended.round()
    };
    assert!((over(Theme::DEFAULT.background.red) - f64::from(0x24_u8)).abs() < 1.0);
    let full = tx_ui::Highlight {
        colour: Color::new(1, 2, 3),
        percent: 250,
    };
    assert_eq!(full.rgba(), 0x0102_03ff);
}

#[test]
fn an_input_the_shell_paces_becomes_the_message_the_server_answers() {
    let pressed = press("j", Some("j"), Modifiers::default()).expect("a key the table knows");
    assert_eq!(
        Message::from(Input::Press(pressed.clone())),
        Message::Press(pressed)
    );
    assert_eq!(
        Message::from(Input::Pointer(click("row", 2))),
        Message::Pointer(click("row", 2))
    );
}
