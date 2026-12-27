use std::{cell::Cell, collections::VecDeque, fs, rc::Rc, time::Duration};

use serde_json::json;
use tempfile::TempDir;
use tx_plugin::{Desktop, Grant, Limits, Plugin, block_on};
use tx_ui::{
    Aim, Approval, Button, Clock, Color, Corner, Corners, Delivery, Directory, First, Frame, Home,
    Inbox, Input, Launch, Message, Modifier, Modifiers, Node, Opening, Pacer, Pointed, Pointer,
    Pointing, Press, Reach, Rect, Region, Released, Screen, Session, Sessions, Size, Spot, Start,
    Target, Theme, Update, Waited, Waiting, Wheeling, layout, press, serve, validate,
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
                entry: Some(String::from("index.ts")),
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
                driven: false,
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
        id: Some(id.to_owned()),
        count,
        open: None,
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

const DELIVERED: Delivery = Delivery::Delivered;
const WITHHELD: Delivery = Delivery::Withheld;
const BEHIND: Delivery = Delivery::Behind;

fn held(held: bool) -> Reach {
    Reach {
        held,
        ..Reach::default()
    }
}

fn message(pointed: Pointed) -> Message {
    Message::Pointer(None, pointed)
}

fn clicking(released: Option<Released>) -> Option<Aim> {
    match released {
        Some(Released::Click(aim)) => Some(aim),
        other => {
            assert_eq!(other, None, "a release that is no click");
            None
        }
    }
}

fn sent(pointer: &mut Pointer, shown: &Frame, aim: Option<Aim>) -> Option<Message> {
    aim.and_then(|aim| pointer.resolve(Some(shown), Input::Pointer(aim)))
}

struct Driven {
    _market: Market,
    session: Session<Desktop>,
    pointer: Pointer,
    pacer: Pacer,
    delivered: Vec<Delivery>,
}

impl Driven {
    fn new(source: &str) -> Self {
        let market = Market::new(source);
        let session = market.open();
        let mut driven = Self {
            _market: market,
            session,
            pointer: Pointer::default(),
            pacer: Pacer::default(),
            delivered: Vec::new(),
        };
        assert_eq!(driven.sync(DELIVERED), None);
        driven
    }

    fn sync(&mut self, delivery: Delivery) -> Option<Aim> {
        let reach = Reach {
            screen: self.session.screen(),
            held: self.session.holds_pointer(),
            withheld: delivery == WITHHELD,
            behind: delivery == BEHIND,
            wheeling: Wheeling::default(),
        };
        self.pointer.receive(reach)
    }

    fn answered(&mut self, delivery: Delivery) {
        if let Some(aim) = self.sync(delivery) {
            assert_eq!(self.pacer.again(Input::Pointer(aim)), None);
        }
    }

    fn run(&mut self, mut next: Option<Input>) {
        while let Some(message) =
            self.pointer
                .dispatch(Some(self.session.frame()), &mut self.pacer, next)
        {
            let mut delivery = DELIVERED;
            self.session.follow(&message);
            if let Message::Press(pressed) = &message {
                block_on(self.session.press(pressed));
            }
            if let Message::Pointer(screen, pointed) = &message {
                assert_eq!(*screen, self.session.screen());
                delivery = block_on(self.session.point(*screen, pointed));
                self.delivered.push(delivery);
            }
            self.answered(delivery);
            next = self.pacer.presented();
        }
    }

    fn send(&mut self, aim: Option<Aim>) {
        if let Some(aim) = aim {
            let now = self.pacer.input(Input::Pointer(aim));
            self.run(now);
        }
    }

    fn inject(&mut self, pointed: &Pointed) {
        let screen = self.session.screen();
        self.session
            .follow(&Message::Pointer(screen, pointed.clone()));
        let delivery = block_on(self.session.point(screen, pointed));
        self.delivered.push(delivery);
        let caught = self.sync(delivery);
        self.send(caught);
    }

    fn moved(&mut self, at: Option<Spot>) -> Option<Aim> {
        let aim = self.pointer.moved(at);
        self.send(aim.clone());
        aim
    }

    fn queue(&mut self, at: Option<Spot>) -> Option<Input> {
        let aim = self.pointer.moved(at)?;
        self.pacer.input(Input::Pointer(aim))
    }

    fn clicked(&mut self, at: Spot, count: u32) -> Option<Aim> {
        self.pointer.pressed(primary(Some(at), count));
        let aim = clicking(
            self.pointer
                .released(Some(self.session.frame()), primary(Some(at), count)),
        );
        self.send(aim.clone());
        aim
    }

    fn key(&mut self, name: &str) {
        let pressed = press(name, None, Modifiers::default()).expect("a key the table knows");
        let now = self.pacer.input(Input::Press(pressed));
        self.run(now);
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
        click: Some(id.to_owned()),
        href: None,
        highlight: true,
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
    let topmost = |at: Spot| shown.target(at).and_then(|target| target.click.as_deref());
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
        let aim = clicking(pointer.released(Some(&shown), released));
        sent(&mut pointer, &shown, aim)
    };
    let at = Some(spot(1, 0));
    assert_eq!(
        clicked(primary(at, 1), primary(at, 1)),
        Some(message(click("open:3", 1)))
    );
    assert_eq!(
        clicked(primary(at, 2), primary(at, 2)),
        Some(message(click("open:3", 2)))
    );
    let held = Pointing {
        modifiers: Modifiers::default().with(Modifier::Ctrl, true),
        ..primary(at, 1)
    };
    assert_eq!(clicked(held, held), Some(message(click("open:3", 1))));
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
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), None);
    pointer.pressed(primary(at, 1));
    pointer.pressed(other);
    assert_eq!(pointer.released(Some(&shown), other), None);
    assert_eq!(
        pointer.released(Some(&shown), primary(at, 1)),
        Some(Released::Click(Aim::Click {
            screen: None,
            at: spot(1, 0),
            click: Some(String::from("open:3")),
            count: 1,
            seen: None,
        }))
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
    assert!(pointer.moved(at).is_some());
    assert_eq!(
        pointer
            .highlight(&shown)
            .and_then(|target| target.click.as_deref()),
        Some("open")
    );
    pointer.pressed(primary(at, 1));
    assert!(pointer.highlight(&shown).is_some());
    pointer.moved(Some(spot(2, 0)));
    assert_eq!(pointer.highlight(&shown), None);
    pointer.moved(at);
    assert_eq!(pointer.highlight(&shown), None);
    let copied = Some(Released::Copy(String::from("p")));
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), copied);
    assert!(pointer.highlight(&shown).is_some());
    pointer.pressed(primary(at, 1));
    assert_eq!(
        pointer.released(Some(&shown), primary(Some(spot(3, 0)), 1)),
        Some(Released::Copy(String::from("pen")))
    );
    pointer.pressed(primary(at, 1));
    assert!(pointer.left().is_some());
    assert_eq!(pointer.highlight(&shown), None);
    assert_eq!(pointer.selection(), None);
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), copied);
    assert_eq!(pointer.highlight(&shown), None);
    pointer.pressed(primary(at, 1));
    pointer.moved(Some(spot(2, 0)));
    pointer.moved(at);
    assert_eq!(pointer.highlight(&shown), None);
    pointer.lifted();
    assert!(pointer.highlight(&shown).is_some());
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), None);
}

fn pointing_at(shown: &Frame, at: Spot) -> [Option<String>; 2] {
    let mut pointer = Pointer::default();
    pointer.moved(Some(at));
    [pointer.target(shown), pointer.highlight(shown)]
        .map(|target| target.and_then(|target| target.click.clone()))
}

fn both(id: &str) -> [Option<String>; 2] {
    [Some(id.to_owned()), Some(id.to_owned())]
}

fn unlit(id: &str) -> [Option<String>; 2] {
    [Some(id.to_owned()), None]
}

#[test]
fn a_target_that_turns_its_highlight_off_lights_nothing_and_a_target_nested_in_it_lights_as_usual()
{
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "layer", "height": 1, "children": [
                { "type": "text", "text": "beneath it", "click": "beneath" },
                { "type": "row", "width": 8, "click": "quiet", "highlight": false, "children": [
                    { "type": "text", "text": "abc", "click": "nested" },
                ] },
            ] },
            { "type": "text", "text": "asked", "click": "asked", "highlight": true },
            { "type": "text", "text": "plain", "highlight": true },
        ] }),
        SIZE,
    );
    assert_eq!(pointing_at(&shown, spot(5, 0)), unlit("quiet"));
    assert_eq!(pointing_at(&shown, spot(1, 0)), both("nested"));
    assert_eq!(pointing_at(&shown, spot(9, 0)), both("beneath"));
    assert_eq!(pointing_at(&shown, spot(1, 1)), both("asked"));
    assert_eq!(pointing_at(&shown, spot(1, 2)), [None, None]);
}

#[test]
fn a_new_description_turns_the_highlight_off_and_on_under_a_still_pointer() {
    let shown = |highlight: bool| {
        frame(
            &json!({ "type": "text", "text": "open", "click": "open", "highlight": highlight }),
            SIZE,
        )
    };
    let mut pointer = Pointer::default();
    pointer.moved(Some(spot(1, 0)));
    for highlight in [true, false, true] {
        let frame = shown(highlight);
        assert!(pointer.target(&frame).is_some());
        assert_eq!(pointer.highlight(&frame).is_some(), highlight);
    }
}

#[test]
fn each_movement_into_another_cell_asks_for_the_topmost_region_at_that_cell() {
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
    let far = Some(spot(20, 0));
    let aim = pointer.moved(far);
    assert_eq!(
        aim,
        Some(Aim::Hover {
            screen: None,
            at: far
        })
    );
    assert_eq!(
        sent(&mut pointer, &shown, aim),
        Some(message(hover(Some("menu"))))
    );
    assert_eq!(pointer.moved(far), None);
    let also = pointer.moved(Some(spot(6, 0)));
    assert!(also.is_some());
    assert_eq!(sent(&mut pointer, &shown, also), None);
    let first = pointer.moved(Some(spot(1, 0)));
    let below = pointer.moved(Some(spot(2, 3)));
    let back = pointer.moved(Some(spot(2, 0)));
    assert_eq!(
        sent(&mut pointer, &shown, first),
        Some(message(hover(Some("help"))))
    );
    assert_eq!(
        sent(&mut pointer, &shown, below),
        Some(message(hover(None)))
    );
    assert_eq!(
        sent(&mut pointer, &shown, back),
        Some(message(hover(Some("help"))))
    );
    let left = pointer.left();
    assert_eq!(
        left,
        Some(Aim::Hover {
            screen: None,
            at: None
        })
    );
    assert_eq!(sent(&mut pointer, &shown, left), Some(message(hover(None))));
    let unframed = pointer.moved(far).expect("a movement into another cell");
    assert_eq!(pointer.resolve(None, Input::Pointer(unframed)), None);
    assert_eq!(
        pointer.moved(far),
        Some(Aim::Hover {
            screen: None,
            at: far
        })
    );
}

#[test]
fn while_delivery_is_held_nothing_is_reported_and_the_first_movement_after_catches_up() {
    let shown = frame(
        &json!({ "type": "text", "text": "open", "click": "open", "hover": "open" }),
        SIZE,
    );
    let mut pointer = Pointer::default();
    let at = Some(spot(1, 0));
    let open = Some(message(hover(Some("open"))));
    let aim = pointer.moved(at);
    assert_eq!(sent(&mut pointer, &shown, aim), open);
    assert_eq!(pointer.receive(held(true)), None);
    assert_eq!(pointer.highlight(&shown), None);
    assert_eq!(pointer.moved(Some(spot(1, 3))), None);
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), None);
    assert_eq!(pointer.moved(at), None);
    assert_eq!(pointer.receive(held(false)), None);
    assert!(pointer.highlight(&shown).is_some());
    let aim = pointer.moved(at);
    assert_eq!(sent(&mut pointer, &shown, aim), open);
    assert_eq!(pointer.moved(at), None);
    let withheld = Reach {
        withheld: true,
        ..Reach::default()
    };
    assert_eq!(pointer.receive(withheld), None);
    let aim = pointer.moved(at);
    assert_eq!(sent(&mut pointer, &shown, aim), open);
    let behind = Reach {
        behind: true,
        ..Reach::default()
    };
    let aim = pointer.receive(behind);
    assert_eq!(sent(&mut pointer, &shown, aim), open);
    let behind_and_held = Reach {
        held: true,
        ..behind
    };
    assert_eq!(pointer.receive(behind_and_held), None);
    assert_eq!(pointer.receive(held(false)), None);
    let aim = pointer.moved(at);
    assert!(aim.is_some());
    assert_eq!(pointer.receive(held(true)), None);
    assert_eq!(sent(&mut pointer, &shown, aim), None);
    assert_eq!(pointer.receive(held(false)), None);
    let aim = pointer.moved(at);
    assert_eq!(sent(&mut pointer, &shown, aim), open);
}

#[test]
fn a_double_click_reaches_the_screen_twice_with_a_description_after_each() {
    let mut driven = Driven::new(SCREEN);
    assert!(driven.clicked(spot(20, 0), 1).is_some());
    assert_eq!(driven.seen(), "1 click:rowx1");
    assert!(driven.clicked(spot(20, 0), 2).is_some());
    assert_eq!(driven.seen(), "2 click:rowx1 click:rowx2");
}

#[test]
fn a_click_that_only_opens_a_link_is_delivered_without_calling_the_plugin() {
    let mut driven = Driven::new(SCREEN);
    driven.inject(&Pointed::Click {
        id: None,
        count: 1,
        open: Some(String::from("https://example.com/")),
    });
    assert_eq!(driven.delivered, [DELIVERED]);
    assert_eq!(driven.seen().trim_end(), "0");
    assert_eq!(driven.session.opens(), ["https://example.com/"]);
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
    assert_eq!(driven.delivered, [DELIVERED; 3]);
}

#[test]
fn a_target_without_a_highlight_still_hears_clicks_and_the_pointer_entering_and_leaving() {
    let source = SCREEN.replace(
        "click: \"row\",",
        "click: \"row\",\n        highlight: false,",
    );
    let mut driven = Driven::new(&source);
    driven.moved(Some(spot(20, 0)));
    assert_eq!(driven.seen(), "1 enter:menu");
    assert_eq!(driven.pointer.highlight(driven.session.frame()), None);
    driven.clicked(spot(20, 0), 1);
    assert_eq!(driven.seen(), "2 enter:menu click:rowx1");
    driven.moved(Some(spot(20, 5)));
    assert_eq!(driven.seen(), "3 click:rowx1 leave:menu");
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
    assert_eq!(
        driven.delivered,
        [DELIVERED, BEHIND, DELIVERED, BEHIND, DELIVERED, DELIVERED]
    );
}

#[test]
fn a_dialog_holds_the_pointer_and_the_first_movement_after_it_delivers_the_leave() {
    let mut driven = Driven::new(SCREEN);
    driven.moved(Some(spot(20, 0)));
    assert_eq!(driven.seen(), "1 enter:menu");
    driven.key("s");
    assert!(driven.session.holds_pointer());
    assert_eq!(driven.clicked(spot(20, 0), 1), None);
    assert_eq!(driven.moved(Some(spot(20, 5))), None);
    assert_eq!(driven.pointer.highlight(driven.session.frame()), None);
    let screen = driven.session.screen();
    assert_eq!(
        block_on(driven.session.point(screen, &click("row", 1))),
        WITHHELD
    );
    assert_eq!(
        block_on(driven.session.point(screen, &hover(None))),
        WITHHELD
    );
    driven.key("escape");
    assert!(!driven.session.holds_pointer());
    assert_eq!(
        driven.moved(Some(spot(20, 5))),
        Some(Aim::Hover {
            screen,
            at: Some(spot(20, 5))
        })
    );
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
fn a_hover_message_that_names_another_region_leaves_the_old_one_and_the_shell_asks_again() {
    let mut driven = Driven::new(SCREEN);
    driven.moved(Some(spot(2, 0)));
    assert_eq!(driven.seen(), "1 enter:help");
    driven.inject(&hover(Some("menu")));
    assert_eq!(driven.seen(), "3 leave:help enter:help");
    assert_eq!(driven.delivered, [DELIVERED, BEHIND, DELIVERED]);
}

#[test]
fn a_leave_that_fails_the_plugin_or_opens_a_dialog_withholds_the_enter() {
    let mut driven = Driven::new(SCREEN);
    driven.inject(&hover(Some("asks")));
    driven.inject(&hover(Some("menu")));
    assert_eq!(driven.delivered, [DELIVERED, BEHIND]);
    assert!(driven.session.holds_pointer());
    let mut failing = Driven::new(SCREEN);
    failing.inject(&hover(Some("fails")));
    failing.inject(&hover(Some("menu")));
    assert_eq!(failing.delivered, [DELIVERED, BEHIND]);
    assert!(failing.session.failure().is_some());
    assert!(failing.session.holds_pointer());
    assert_eq!(failing.session.screen(), None);
}

#[test]
fn a_reloaded_plugin_is_told_again_which_region_the_pointer_is_in() {
    let mut driven = Driven::new(SCREEN);
    driven.moved(Some(spot(20, 0)));
    driven.key("f8");
    assert_eq!(driven.seen(), "0");
    let screen = driven.session.screen();
    assert_eq!(
        driven.moved(Some(spot(20, 0))),
        Some(Aim::Hover {
            screen,
            at: Some(spot(20, 0))
        })
    );
    assert_eq!(driven.seen(), "1 enter:menu");
}

#[test]
fn a_hidden_session_holds_the_pointer() {
    let mut session = Market::new(SCREEN).open();
    let screen = session.screen();
    assert!(screen.is_some());
    block_on(session.shown(false));
    assert!(session.holds_pointer());
    assert_eq!(session.screen(), None);
    assert_eq!(
        block_on(session.point(screen, &hover(Some("menu")))),
        WITHHELD
    );
    block_on(session.shown(true));
    assert_eq!(session.screen(), screen);
    assert_eq!(
        block_on(session.point(screen, &hover(Some("menu")))),
        DELIVERED
    );
}

#[test]
fn the_approval_screen_holds_the_pointer_until_the_plugin_is_shown() {
    let market = Market::new(SCREEN);
    let approval = Approval {
        name: String::from("pointed"),
        marketplace: String::from("market"),
        text: vec![String::from("Marketplace market declares the clipboard.")],
        request: serde_json::Value::Null,
        args: Vec::new(),
    };
    let mut sessions = market.sessions(First::Approval(approval));
    assert!(sessions.holds_pointer());
    assert_eq!(sessions.screen(), None);
    assert_eq!(block_on(sessions.point(None, &click("row", 1))), WITHHELD);
    let yes = press("y", Some("y"), Modifiers::default()).expect("a key the table knows");
    block_on(sessions.press(&yes));
    assert!(!sessions.holds_pointer());
    let screen = sessions.screen();
    assert_eq!(
        block_on(sessions.point(screen, &click("row", 1))),
        DELIVERED
    );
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
    let screen = sessions.screen();
    let key = |name: &str| {
        Waited::Message(Message::Press(
            press(name, None, Modifiers::default()).expect("a key the table knows"),
        ))
    };
    let mut inbox = Scripted(VecDeque::from([
        Waited::Message(Message::Pointer(screen, hover(Some("menu")))),
        Waited::Message(Message::Pointer(screen, click("row", 1))),
        key("s"),
        Waited::Message(Message::Pointer(screen, click("row", 2))),
        key("escape"),
        Waited::Message(Message::Pointer(screen, hover(Some("help")))),
        Waited::Message(Message::Resize(SIZE)),
    ]));
    let mut seen = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        seen.push((
            update.frame.text()[1].clone(),
            update.answered,
            update.reach.held,
            update.reach.withheld,
            update.clipboard,
            update.reach.behind,
            update.reach.screen,
        ));
        true
    }));
    let row = |text: &str, answered, held, withheld| {
        (
            text.to_owned(),
            answered,
            held,
            withheld,
            None::<String>,
            false,
            screen,
        )
    };
    assert!(screen.is_some());
    assert_eq!(seen.len(), 8);
    assert_eq!(seen[0], row("0", false, false, false));
    assert_eq!(seen[1], row("1 enter:menu", true, false, false));
    assert_eq!(seen[2], row("2 enter:menu click:rowx1", true, false, false));
    assert!(seen[3].1 && seen[3].2 && !seen[3].3);
    assert!(seen[4].1 && seen[4].2 && seen[4].3);
    assert!(seen[5].1 && !seen[5].2 && !seen[5].3);
    let left = "3 enter:menu click:rowx1 leave:menu";
    assert_eq!(seen[6].0, "3 click:rowx1 leave:menu");
    assert!(seen[6].1 && seen[6].5, "{left}");
    assert_eq!(
        seen[7],
        row("3 click:rowx1 leave:menu", false, false, false)
    );
}

#[test]
fn coalesced_updates_keep_the_newest_frame_and_every_answer_copy_and_withheld_event() {
    let blank = layout(&Node::col(Vec::new()), SIZE, &Theme::DEFAULT);
    let update = |answered, clipboard: Option<&str>, held, withheld| Update {
        frame: blank.clone(),
        answered,
        plugin: None,
        run: None,
        clipboard: clipboard.map(str::to_owned),
        open: clipboard
            .iter()
            .map(|text| format!("https://example.com/{text}"))
            .collect(),
        recorded: Vec::new(),
        reach: Reach {
            screen: None,
            held,
            withheld,
            behind: withheld,
            wheeling: Wheeling::default(),
        },
        paced: None,
        stop: 0,
        quit: false,
    };
    assert_eq!(
        update(true, Some("a"), true, true).merged(update(false, None, false, false)),
        Update {
            reach: Reach {
                withheld: true,
                behind: true,
                wheeling: Wheeling::Interrupted,
                ..Reach::default()
            },
            ..update(true, Some("a"), false, true)
        }
    );
    let merged =
        update(false, Some("a"), false, false).merged(update(false, Some("b"), true, false));
    assert_eq!(
        merged.open,
        ["https://example.com/a", "https://example.com/b"]
    );
    assert_eq!(
        merged,
        Update {
            open: merged.open.clone(),
            ..update(false, Some("b"), true, false)
        }
    );
    let stopped = |stop| Update {
        stop,
        ..update(false, None, false, false)
    };
    assert_eq!(stopped(1).merged(stopped(2)).stop, 2);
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
fn the_shell_skips_what_no_longer_resolves_and_sends_the_next_input_paced() {
    let shown = frame(
        &json!({ "type": "col", "children": [{ "type": "text", "text": "open", "click": "open" }] }),
        SIZE,
    );
    let pressed = press("j", Some("j"), Modifiers::default()).expect("a key the table knows");
    let mut pointer = Pointer::default();
    let mut pacer = Pacer::default();
    let stale = Aim::Click {
        screen: None,
        at: spot(1, 3),
        click: Some(String::from("open")),
        count: 1,
        seen: None,
    };
    assert_eq!(
        pacer.input(Input::Pointer(stale.clone())),
        Some(Input::Pointer(stale.clone()))
    );
    assert_eq!(pacer.input(Input::Press(pressed.clone())), None);
    assert_eq!(
        pointer.dispatch(
            Some(&shown),
            &mut pacer,
            Some(Input::Pointer(stale.clone()))
        ),
        Some(Message::Press(pressed))
    );
    assert_eq!(pacer.presented(), None);
    assert_eq!(
        pacer.input(Input::Pointer(stale.clone())),
        Some(Input::Pointer(stale.clone()))
    );
    assert_eq!(
        pointer.dispatch(None, &mut pacer, Some(Input::Pointer(stale))),
        None
    );
    assert_eq!(pointer.dispatch(Some(&shown), &mut pacer, None), None);
}

fn other(market: &Market) -> Launch {
    Launch {
        name: String::from("other"),
        ..market.launch()
    }
}

#[test]
fn a_pointer_event_from_a_screen_no_longer_shown_is_never_delivered() {
    let first = Market::new(SCREEN);
    let second = Market::new(SCREEN);
    let mut sessions = first.sessions(First::Plugin(first.launch()));
    let before = sessions.screen();
    block_on(sessions.open(other(&second)));
    let after = sessions.screen();
    assert!(after.is_some() && after != before);
    assert_eq!(block_on(sessions.point(before, &click("row", 1))), WITHHELD);
    assert_eq!(block_on(sessions.point(None, &click("row", 1))), WITHHELD);
    assert_eq!(sessions.frame().text()[1], "0");
    assert_eq!(block_on(sessions.point(after, &click("row", 1))), DELIVERED);
    assert_eq!(sessions.frame().text()[1], "1 click:rowx1");
    block_on(sessions.press(&press("f8", None, Modifiers::default()).expect("a known key")));
    assert_ne!(sessions.screen(), after);
    assert_eq!(block_on(sessions.point(after, &click("row", 1))), WITHHELD);
    block_on(sessions.home());
    assert_eq!(sessions.screen(), None);
    assert_eq!(block_on(sessions.point(after, &click("row", 1))), WITHHELD);
    block_on(sessions.open(first.launch()));
    assert_eq!(sessions.screen(), before);
    assert_eq!(
        block_on(sessions.point(before, &click("row", 1))),
        DELIVERED
    );
    assert_eq!(sessions.frame().text()[1], "1 click:rowx1");
}

#[test]
fn the_pointer_tags_what_it_sends_with_the_screen_it_was_drawn_from_and_starts_afresh_on_another() {
    let shown = frame(
        &json!({ "type": "text", "text": "open", "click": "open", "hover": "open" }),
        SIZE,
    );
    let first = Market::new(SCREEN).open();
    let second = Market::new(SCREEN).open();
    let on = |session: &Session<Desktop>| Reach {
        screen: session.screen(),
        ..Reach::default()
    };
    let mut pointer = Pointer::default();
    let at = Some(spot(1, 0));
    assert_eq!(pointer.receive(on(&first)), None);
    let aim = pointer.moved(at);
    assert_eq!(
        sent(&mut pointer, &shown, aim),
        Some(Message::Pointer(first.screen(), hover(Some("open"))))
    );
    pointer.pressed(primary(at, 1));
    let clicked = clicking(pointer.released(Some(&shown), primary(at, 1)));
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.receive(on(&second)), None);
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), None);
    assert_eq!(sent(&mut pointer, &shown, clicked), None);
    let aim = pointer.moved(at);
    assert_eq!(
        sent(&mut pointer, &shown, aim),
        Some(Message::Pointer(second.screen(), hover(Some("open"))))
    );
    pointer.pressed(primary(at, 1));
    let clicked = clicking(pointer.released(Some(&shown), primary(at, 1)));
    assert_eq!(
        sent(&mut pointer, &shown, clicked),
        Some(Message::Pointer(second.screen(), click("open", 1)))
    );
    let screens: [Option<Screen>; 2] = [first.screen(), second.screen()];
    assert_ne!(screens[0], screens[1]);
}

#[test]
fn a_change_of_region_is_two_deliveries_with_a_description_between() {
    let mut session = Market::new(SCREEN).open();
    let screen = session.screen();
    assert_eq!(
        block_on(session.point(screen, &hover(Some("menu")))),
        DELIVERED
    );
    assert_eq!(
        block_on(session.point(screen, &hover(Some("help")))),
        BEHIND
    );
    assert_eq!(line(&session, 1), "2 enter:menu leave:menu");
    assert_eq!(
        block_on(session.point(screen, &hover(Some("help")))),
        DELIVERED
    );
    assert_eq!(line(&session, 1), "3 leave:menu enter:help");
}

#[test]
fn a_hidden_session_restored_under_another_region_catches_up_one_event_at_a_time() {
    let mut driven = Driven::new(SCREEN);
    driven.moved(Some(spot(20, 0)));
    block_on(driven.session.shown(false));
    assert_eq!(driven.sync(DELIVERED), None);
    assert_eq!(driven.moved(Some(spot(2, 0))), None);
    block_on(driven.session.shown(true));
    assert_eq!(driven.sync(DELIVERED), None);
    assert!(driven.moved(Some(spot(2, 0))).is_some());
    assert_eq!(driven.seen(), "3 leave:menu enter:help");
    assert_eq!(driven.delivered, [DELIVERED, BEHIND, DELIVERED]);
}

#[test]
fn a_press_begun_or_held_across_a_hold_is_never_a_click() {
    let shown = frame(
        &json!({ "type": "text", "text": "open", "click": "open" }),
        SIZE,
    );
    let mut pointer = Pointer::default();
    let at = Some(spot(1, 0));
    assert_eq!(pointer.receive(held(true)), None);
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.receive(held(false)), None);
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), None);
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.receive(held(true)), None);
    assert_eq!(pointer.receive(held(false)), None);
    assert_eq!(pointer.released(Some(&shown), primary(at, 1)), None);
    pointer.pressed(primary(at, 1));
    let clicked = clicking(pointer.released(Some(&shown), primary(at, 1)));
    assert_eq!(pointer.receive(held(true)), None);
    assert_eq!(sent(&mut pointer, &shown, clicked.clone()), None);
    assert_eq!(pointer.receive(held(false)), None);
    assert_eq!(
        sent(&mut pointer, &shown, clicked),
        Some(message(click("open", 1)))
    );
}

#[test]
fn a_dialog_dismissed_by_key_before_the_release_leaves_no_click() {
    let mut driven = Driven::new(SCREEN);
    driven.key("s");
    driven.pointer.pressed(primary(Some(spot(20, 0)), 1));
    driven.key("escape");
    assert!(!driven.session.holds_pointer());
    let released = driven
        .pointer
        .released(Some(driven.session.frame()), primary(Some(spot(20, 0)), 1));
    assert_eq!(released, None);
    assert_eq!(driven.seen(), "0");
}

const REGIONS: &str = r#"let layout = "plain";
const seen: string[] = [];
const neighbour = (): Node => {
  if (layout === "gone") {
    return { type: "text", text: "    " };
  }
  if (layout === "moved") {
    return { type: "text", text: "cccc", hover: "c" };
  }
  return { type: "text", text: "bbbb", hover: "b", click: "b" };
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      {
        type: "row",
        children: [
          { type: "text", text: "aaaa", hover: "a" },
          neighbour(),
          { type: "text", text: "dddd", hover: "d" },
        ],
      },
      { type: "text", text: `${seen.length} ${seen.slice(-4).join(" ")}` },
    ],
  }),
  key: (key: Key) => {
    seen.push(`key:${key.key}`);
    if (key.key === "g") {
      layout = "gone";
    }
  },
  event: (happened: NodeEvent) => {
    seen.push(`${happened.type}:${happened.id}`);
    if (happened.type === "leave" && happened.id === "a") {
      layout = "AFTER";
    }
  },
  paste: (text: string) => {
    seen.push(`paste:${text}`);
  },
});
"#;

#[test]
fn a_leave_that_removes_the_region_entered_delivers_no_enter_for_it() {
    let mut driven = Driven::new(&REGIONS.replace("AFTER", "gone"));
    driven.moved(Some(spot(1, 0)));
    assert_eq!(driven.seen(), "1 enter:a");
    driven.moved(Some(spot(5, 0)));
    assert_eq!(driven.seen(), "2 enter:a leave:a");
}

#[test]
fn a_leave_that_moves_another_region_under_the_pointer_enters_that_one() {
    let mut driven = Driven::new(&REGIONS.replace("AFTER", "moved"));
    driven.moved(Some(spot(1, 0)));
    driven.moved(Some(spot(5, 0)));
    assert_eq!(driven.seen(), "3 enter:a leave:a enter:c");
}

#[test]
fn a_click_queued_behind_a_key_that_removes_its_target_is_dropped() {
    let queued = |key: &str| {
        let mut driven = Driven::new(&REGIONS.replace("AFTER", "plain"));
        let pressed = press(key, Some(key), Modifiers::default()).expect("a key the table knows");
        let now = driven.pacer.input(Input::Press(pressed));
        driven.pointer.pressed(primary(Some(spot(5, 0)), 1));
        let clicked = clicking(
            driven
                .pointer
                .released(Some(driven.session.frame()), primary(Some(spot(5, 0)), 1)),
        )
        .expect("a click on b");
        assert_eq!(driven.pacer.input(Input::Pointer(clicked)), None);
        driven.run(now);
        (driven.seen(), driven.delivered)
    };
    assert_eq!(queued("g"), (String::from("1 key:g"), Vec::new()));
    assert_eq!(
        queued("x"),
        (String::from("2 key:x click:b"), vec![DELIVERED])
    );
}

#[test]
fn regions_crossed_while_an_answer_is_pending_are_each_entered_and_left_in_order() {
    let mut driven = Driven::new(&REGIONS.replace("AFTER", "plain"));
    let now = driven.queue(Some(spot(1, 0)));
    assert!(now.is_some());
    assert_eq!(driven.queue(Some(spot(5, 0))), None);
    assert_eq!(driven.queue(Some(spot(9, 0))), None);
    driven.run(now);
    assert_eq!(driven.seen(), "5 leave:a enter:b leave:b enter:d");
    assert_eq!(
        driven.delivered,
        [DELIVERED, BEHIND, DELIVERED, BEHIND, DELIVERED]
    );
}

#[test]
fn a_key_pressed_between_two_movements_reaches_the_screen_between_their_hovers() {
    let mut driven = Driven::new(&REGIONS.replace("AFTER", "plain"));
    let now = driven.queue(Some(spot(1, 0)));
    let pressed = press("k", Some("k"), Modifiers::default()).expect("a key the table knows");
    assert_eq!(driven.pacer.input(Input::Press(pressed)), None);
    assert_eq!(driven.queue(Some(spot(5, 0))), None);
    driven.run(now);
    assert_eq!(driven.seen(), "4 enter:a key:k leave:a enter:b");
    assert_eq!(driven.delivered, [DELIVERED, BEHIND, DELIVERED]);
}

#[test]
fn a_paste_queued_behind_a_key_and_a_click_is_delivered_after_them_in_order() {
    let mut driven = Driven::new(&REGIONS.replace("AFTER", "plain"));
    let pressed = press("x", Some("x"), Modifiers::default()).expect("a key the table knows");
    let now = driven.pacer.input(Input::Press(pressed));
    driven.pointer.pressed(primary(Some(spot(5, 0)), 1));
    let clicked = clicking(
        driven
            .pointer
            .released(Some(driven.session.frame()), primary(Some(spot(5, 0)), 1)),
    )
    .expect("a click on b");
    assert_eq!(driven.pacer.input(Input::Pointer(clicked)), None);
    let pasted = Input::Press(Press::Paste(String::from("p")));
    assert_eq!(driven.pacer.input(pasted), None);
    let later = press("y", Some("y"), Modifiers::default()).expect("a key the table knows");
    assert_eq!(driven.pacer.input(Input::Press(later)), None);
    driven.run(now);
    assert_eq!(driven.seen(), "4 key:x click:b paste:p key:y");
    assert_eq!(driven.delivered, [DELIVERED]);
}

const WHEELED: &str = r#"let layout = "plain";
let moves = false;
const seen: string[] = [];
const first = (): Node => {
  if (layout === "gone") {
    return { type: "text", text: "    " };
  }
  return { type: "text", text: "aaaa", wheel: "a", hover: layout === "swapped" ? "i" : "h" };
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      {
        type: "row",
        children: [
          first(),
          { type: "text", text: "bbbb", wheel: "b", hover: "h", click: "b" },
          { type: "text", text: "cccc", wheel: "a", hover: "i" },
        ],
      },
      ...seen.slice(-7).map((text): Node => ({ type: "text", text })),
    ],
  }),
  key: (key: Key) => {
    seen.push(`key:${key.key}`);
    if (key.key === "g") {
      layout = "gone";
    }
    if (key.key === "w") {
      moves = true;
    }
    if (key.key === "s") {
      void tx.select({ message: "Pick", options: [{ label: "a", value: 1 }] });
    }
    if (key.key === "x") {
      throw new Error("failed");
    }
  },
  event: (happened: NodeEvent) => {
    const rows = happened.type === "wheel" ? ` ${happened.rows}` : "";
    seen.push(`${happened.type}:${happened.id}${rows}`);
    if (happened.type === "wheel" && moves) {
      layout = "swapped";
    }
  },
  paste: (text: string) => {
    seen.push(`paste:${text}`);
  },
});
"#;

enum Queued {
    Wheel(u16, f64),
    Move(u16),
    Click(u16),
    Key(&'static str),
    Paste(&'static str),
}

fn pressing(name: &str) -> Input {
    Input::Press(press(name, Some(name), Modifiers::default()).expect("a key the table knows"))
}

impl Driven {
    fn turned(&mut self, column: u16, rows: f64) -> Option<Aim> {
        self.pointer
            .wheel(Some(spot(column, 0)), Some(self.session.frame()), rows)
    }

    fn wheeled(&mut self, column: u16, rows: f64) {
        let aim = self.turned(column, rows);
        self.send(aim);
    }

    fn aimed(&mut self, queued: &Queued) -> Option<Input> {
        match queued {
            Queued::Wheel(column, rows) => self.turned(*column, *rows).map(Input::Pointer),
            Queued::Move(column) => self
                .pointer
                .moved(Some(spot(*column, 0)))
                .map(Input::Pointer),
            Queued::Click(column) => {
                let at = primary(Some(spot(*column, 0)), 1);
                self.pointer.pressed(at);
                clicking(self.pointer.released(Some(self.session.frame()), at)).map(Input::Pointer)
            }
            Queued::Key(name) => Some(pressing(name)),
            Queued::Paste(text) => Some(Input::Press(Press::Paste((*text).to_owned()))),
        }
    }

    fn heard(&self) -> Vec<String> {
        self.session.frame().text()[1..]
            .iter()
            .map(|line| line.trim_end().to_owned())
            .filter(|line| !line.is_empty())
            .collect()
    }
}

fn heard_behind(key: &str, waiting: &[Queued]) -> Vec<String> {
    let mut driven = Driven::new(WHEELED);
    driven.moved(Some(spot(1, 0)));
    assert_eq!(driven.heard(), ["enter:h"]);
    let now = driven.pacer.input(pressing(key));
    assert!(now.is_some());
    for queued in waiting {
        let input = driven.aimed(queued).expect("an input to queue");
        assert_eq!(driven.pacer.input(input), None);
    }
    driven.run(now);
    assert_eq!(driven.pacer.input(pressing("z")), Some(pressing("z")));
    let heard = driven.heard();
    heard.into_iter().skip(1).collect()
}

fn wheeling(pointer: &mut Pointer, shown: &Frame, at: Spot, rows: f64) -> Option<(String, i64)> {
    let aim = pointer.wheel(Some(at), Some(shown), rows);
    match sent(pointer, shown, aim)? {
        Message::Pointer(None, Pointed::Wheel { id, rows }) => Some((id, rows)),
        other => panic!("a wheel sends a wheel, not {other:?}"),
    }
}

fn rows(id: &str, rows: i64) -> (String, i64) {
    (id.to_owned(), rows)
}

fn two_lists() -> Frame {
    frame(
        &json!({ "type": "col", "children": [
            { "type": "text", "text": "list", "wheel": "list" },
            { "type": "text", "text": "more", "wheel": "list" },
            { "type": "text", "text": "side", "wheel": "side" },
            { "type": "text", "text": "none" },
        ] }),
        SIZE,
    )
}

#[test]
fn the_topmost_wheel_region_is_found_through_nodes_above_it_that_set_no_wheel() {
    let shown = frame(
        &json!({
            "type": "col",
            "children": [
                { "type": "col", "wheel": "outer", "height": 2, "children": [
                    { "type": "row", "click": "row", "hover": "row", "children": [
                        { "type": "text", "text": "abc", "wheel": "inner" },
                    ] },
                ] },
                { "type": "text", "text": "gone", "wheel": "gone", "height": 0 },
                { "type": "layer", "height": 1, "children": [
                    { "type": "text", "text": "under", "wheel": "under" },
                    { "type": "text", "text": "ov", "wheel": "over" },
                    { "type": "text", "text": "tops", "click": "top", "hover": "top" },
                ] },
                { "type": "row", "height": 3, "children": [
                    { "type": "col", "width": 4, "height": 3, "wheel": "cut", "children": [] },
                ] },
            ],
        }),
        Size {
            columns: 10,
            rows: 5,
        },
    );
    let wheels: Vec<(&str, String)> = shown
        .wheels()
        .iter()
        .map(|region| (region.id.as_str(), region.area.to_string()))
        .collect();
    assert_eq!(
        wheels,
        [
            ("outer", String::from("0,0 10x2")),
            ("inner", String::from("0,0 3x1")),
            ("under", String::from("0,2 5x1")),
            ("over", String::from("0,2 2x1")),
            ("cut", String::from("0,3 4x2")),
        ]
    );
    let topmost = |at: Spot| shown.wheel(at).map(|region| region.id.as_str());
    assert_eq!(topmost(spot(1, 0)), Some("inner"));
    assert_eq!(topmost(spot(5, 0)), Some("outer"));
    assert_eq!(topmost(spot(1, 2)), Some("over"));
    assert_eq!(topmost(spot(3, 2)), Some("under"));
    assert_eq!(topmost(spot(7, 2)), None);
    assert_eq!(topmost(spot(3, 4)), Some("cut"));
    let mut pointer = Pointer::default();
    assert_eq!(
        wheeling(&mut pointer, &shown, spot(5, 0), 2.0),
        Some(rows("outer", 2))
    );
    assert_eq!(
        wheeling(&mut pointer, &shown, spot(3, 2), -1.0),
        Some(rows("under", -1))
    );
    assert_eq!(wheeling(&mut pointer, &shown, spot(7, 2), 1.0), None);
}

#[test]
fn parts_of_a_row_add_up_and_what_is_left_over_is_kept() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    let mut turn = |row, rows| wheeling(&mut pointer, &shown, spot(1, row), rows);
    assert_eq!(turn(0, 0.25), None);
    assert_eq!(turn(0, 0.5), None);
    assert_eq!(turn(1, 0.25), Some(rows("list", 1)));
    assert_eq!(turn(1, 2.75), Some(rows("list", 2)));
    assert_eq!(turn(1, 0.25), Some(rows("list", 1)));
    assert_eq!(turn(0, -0.5), None);
    assert_eq!(turn(0, -1.75), Some(rows("list", -2)));
    assert_eq!(turn(0, -0.75), Some(rows("list", -1)));
}

#[test]
fn tenths_of_a_row_make_exactly_one_row_in_ten_reports_and_leave_nothing_over() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    let mut turn = |rows| wheeling(&mut pointer, &shown, spot(1, 0), rows);
    for (tenth, row) in [(0.1, 1), (-0.1, -1)] {
        for _ in 0..2 {
            for _ in 0..9 {
                assert_eq!(turn(tenth), None);
            }
            assert_eq!(turn(tenth), Some(rows("list", row)));
        }
    }
}

#[test]
fn what_is_left_over_is_dropped_by_another_region_none_or_the_other_direction() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    let mut turn = |row, rows| wheeling(&mut pointer, &shown, spot(1, row), rows);
    for (row, between) in [(2, 0.25), (3, 0.25), (0, -0.25)] {
        assert_eq!(turn(0, 0.75), None);
        assert_eq!(turn(row, between), None);
        assert_eq!(turn(0, 0.5), None);
        assert_eq!(turn(0, 0.5), Some(rows("list", 1)));
    }
    assert_eq!(turn(0, 0.75), None);
    assert_eq!(turn(0, -1.0), Some(rows("list", -1)));
    assert_eq!(turn(0, 0.75), None);
    assert_eq!(pointer.wheel(None, Some(&shown), 1.0), None);
    assert_eq!(wheeling(&mut pointer, &shown, spot(1, 0), 0.25), None);
    assert_eq!(pointer.wheel(Some(spot(1, 0)), None, 1.0), None);
    assert_eq!(wheeling(&mut pointer, &shown, spot(1, 0), 0.75), None);
}

#[test]
fn what_is_left_over_is_dropped_by_a_hold_and_by_another_screen() {
    let shown = two_lists();
    let at = Some(spot(1, 0));
    let mut pointer = Pointer::default();
    assert_eq!(pointer.wheel(at, Some(&shown), 0.75), None);
    assert_eq!(pointer.receive(held(true)), None);
    assert_eq!(pointer.wheel(at, Some(&shown), 5.0), None);
    assert_eq!(pointer.receive(held(false)), None);
    assert_eq!(pointer.wheel(at, Some(&shown), 0.5), None);
    let elsewhere = Reach {
        screen: Market::new(SCREEN).open().screen(),
        ..Reach::default()
    };
    assert_eq!(pointer.receive(elsewhere), None);
    assert_eq!(pointer.wheel(at, Some(&shown), 0.5), None);
    assert_eq!(pointer.receive(elsewhere), None);
    assert_eq!(
        pointer.wheel(at, Some(&shown), 0.5),
        Some(Aim::Wheel {
            screen: elsewhere.screen,
            at: spot(1, 0),
            id: String::from("list"),
            rows: 1,
        })
    );
}

fn after(updates: &[Reach], rows: f64) -> Option<i64> {
    let shown = two_lists();
    let at = Some(spot(1, 0));
    let mut pointer = Pointer::default();
    assert_eq!(pointer.wheel(at, Some(&shown), 0.75), None);
    let merged = updates.iter().copied().reduce(Reach::merged);
    assert_eq!(pointer.receive(merged.expect("an update")), None);
    match pointer.wheel(at, Some(&shown), rows) {
        Some(Aim::Wheel { rows, .. }) => Some(rows),
        other => {
            assert_eq!(other, None, "a wheel aims a wheel");
            None
        }
    }
}

#[test]
fn what_is_left_over_is_dropped_by_a_hold_or_another_screen_merged_away() {
    let elsewhere = Reach {
        screen: Market::new(SCREEN).open().screen(),
        ..Reach::default()
    };
    let here = Reach::default();
    for updates in [
        vec![held(true), here],
        vec![here, held(true), here],
        vec![held(true), here, here],
        vec![elsewhere, here],
        vec![here, elsewhere, here],
        vec![elsewhere, here, here],
    ] {
        assert_eq!(after(&updates, 0.25), None, "{updates:?}");
        assert_eq!(after(&updates, 1.0), Some(1), "{updates:?}");
        let nested = updates[1..].iter().copied().reduce(Reach::merged);
        let nested = updates[0].merged(nested.expect("a newer update"));
        assert_eq!(after(&[nested], 0.25), None, "{updates:?}");
    }
}

#[test]
fn what_is_left_over_is_kept_across_merged_updates_without_a_hold_or_another_screen() {
    let here = Reach::default();
    let withheld = Reach {
        withheld: true,
        ..here
    };
    for updates in [vec![here], vec![here, here], vec![withheld, here, here]] {
        assert_eq!(after(&updates, 0.25), Some(1), "{updates:?}");
    }
}

#[test]
fn a_hold_merged_away_leaves_hover_highlight_and_press_as_they_were() {
    let shown = frame(
        &json!({ "type": "text", "text": "go", "click": "go", "hover": "go" }),
        SIZE,
    );
    let at = Some(spot(1, 0));
    let mut pointer = Pointer::default();
    let aim = pointer.moved(at);
    assert_eq!(
        sent(&mut pointer, &shown, aim),
        Some(message(hover(Some("go"))))
    );
    pointer.pressed(primary(at, 1));
    assert_eq!(pointer.receive(held(true).merged(held(false))), None);
    assert_eq!(pointer.moved(at), None);
    assert!(pointer.highlight(&shown).is_some());
    let aim = clicking(pointer.released(Some(&shown), primary(at, 1)));
    assert_eq!(
        sent(&mut pointer, &shown, aim),
        Some(message(click("go", 1)))
    );
}

#[test]
fn a_wheel_that_turns_nothing_changes_nothing_and_a_huge_one_stops_at_the_largest_count() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    let mut turn = |row, rows| wheeling(&mut pointer, &shown, spot(1, row), rows);
    assert_eq!(turn(0, 0.5), None);
    for nothing in [0.0, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(turn(2, nothing), None);
        assert_eq!(turn(0, nothing), None);
    }
    assert_eq!(turn(0, 0.5), Some(rows("list", 1)));
    assert_eq!(turn(0, f64::MAX), Some(rows("list", i64::from(u32::MAX))));
    assert_eq!(turn(0, f64::MIN), Some(rows("list", -i64::from(u32::MAX))));
    assert_eq!(turn(0, -1.0), Some(rows("list", -1)));
}

#[test]
fn a_wheel_is_dropped_when_its_region_is_gone_or_another_as_it_is_delivered() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    let aim = pointer
        .wheel(Some(spot(1, 0)), Some(&shown), 1.0)
        .map(Input::Pointer)
        .expect("a whole row");
    let other = |wheel: &str| {
        frame(
            &json!({ "type": "text", "text": "list", "wheel": wheel }),
            SIZE,
        )
    };
    assert_eq!(pointer.resolve(None, aim.clone()), None);
    assert_eq!(pointer.resolve(Some(&other("side")), aim.clone()), None);
    let empty = frame(&json!({ "type": "text", "text": "list" }), SIZE);
    assert_eq!(pointer.resolve(Some(&empty), aim.clone()), None);
    assert_eq!(pointer.receive(held(true)), None);
    assert_eq!(pointer.resolve(Some(&shown), aim.clone()), None);
    assert_eq!(pointer.receive(held(false)), None);
    let delivered = message(Pointed::Wheel {
        id: String::from("list"),
        rows: 1,
    });
    assert_eq!(pointer.resolve(Some(&other("list")), aim), Some(delivered));
}

#[test]
fn the_wheel_reaches_the_screen_in_rows_and_never_while_pointer_events_are_held() {
    let mut driven = Driven::new(WHEELED);
    driven.wheeled(1, 3.0);
    driven.wheeled(5, -2.0);
    assert_eq!(driven.heard(), ["wheel:a 3", "wheel:b -2"]);
    driven.key("s");
    assert!(driven.session.holds_pointer());
    let screen = driven.session.screen();
    let wheel = Pointed::Wheel {
        id: String::from("a"),
        rows: 1,
    };
    assert_eq!(driven.turned(1, 4.0), None);
    assert_eq!(block_on(driven.session.point(screen, &wheel)), WITHHELD);
    driven.key("escape");
    assert_eq!(driven.heard(), ["wheel:a 3", "wheel:b -2", "key:s"]);
    driven.wheeled(1, 1.0);
    assert_eq!(
        driven.heard(),
        ["wheel:a 3", "wheel:b -2", "key:s", "wheel:a 1"]
    );
    block_on(driven.session.shown(false));
    assert_eq!(driven.sync(DELIVERED), None);
    assert_eq!(driven.turned(1, 4.0), None);
    assert_eq!(block_on(driven.session.point(screen, &wheel)), WITHHELD);
    block_on(driven.session.shown(true));
    assert_eq!(driven.sync(DELIVERED), None);
    assert_eq!(driven.heard().len(), 4);
    driven.key("x");
    assert!(driven.session.failure().is_some());
    assert_eq!(driven.turned(1, 4.0), None);
    assert_eq!(block_on(driven.session.point(screen, &wheel)), WITHHELD);
}

#[test]
fn the_wheel_turns_through_a_click_target_and_leaves_a_focused_input_alone() {
    let mut driven = Driven::new(
        r#"const seen: string[] = [];
tx.mount({
  view: () => ({
    type: "col",
    children: [
      { type: "text", text: seen.join(" ") },
      {
        type: "row",
        children: [
          {
            type: "col",
            width: 8,
            wheel: "list",
            children: [
              { type: "text", text: "one", click: "one" },
              { type: "text", text: "two", click: "two" },
            ],
          },
          { type: "input", id: "name", focus: true, request: { message: "Name" } },
        ],
      },
    ],
  }),
  key: (key: Key) => {
    seen.push(`key:${key.key}`);
  },
  event: (happened: NodeEvent) => {
    const rows = happened.type === "wheel" ? ` ${happened.rows}` : "";
    seen.push(`${happened.type}:${happened.id}${rows}`);
  },
});
"#,
    );
    let below = |driven: &Driven| driven.session.frame().text()[1..].join("\n");
    let typed = |driven: &mut Driven, name| {
        let now = driven.pacer.input(pressing(name));
        driven.run(now);
    };
    typed(&mut driven, "q");
    let before = below(&driven);
    assert!(before.contains('q'), "{before}");
    let over = spot(1, 2);
    let target = driven.session.frame().target(over);
    assert_eq!(
        target.and_then(|target| target.click.as_deref()),
        Some("two")
    );
    for rows in [3.0, -1.0] {
        let aim = driven
            .pointer
            .wheel(Some(over), Some(driven.session.frame()), rows);
        driven.send(aim);
        assert_eq!(below(&driven), before);
    }
    typed(&mut driven, "z");
    assert!(below(&driven).contains("qz"), "{}", below(&driven));
    assert_eq!(line(&driven.session, 0), "wheel:list 3 wheel:list -1");
}

#[test]
fn the_approval_screen_holds_the_wheel() {
    let market = Market::new(WHEELED);
    let approval = Approval {
        name: String::from("pointed"),
        marketplace: String::from("market"),
        text: vec![String::from("Marketplace market declares the clipboard.")],
        request: serde_json::Value::Null,
        args: Vec::new(),
    };
    let mut sessions = market.sessions(First::Approval(approval));
    let wheel = Pointed::Wheel {
        id: String::from("a"),
        rows: 2,
    };
    assert_eq!(block_on(sessions.point(None, &wheel)), WITHHELD);
    let yes = press("y", Some("y"), Modifiers::default()).expect("a key the table knows");
    block_on(sessions.press(&yes));
    let screen = sessions.screen();
    assert_eq!(sessions.frame().text()[1].trim_end(), "");
    assert_eq!(block_on(sessions.point(screen, &wheel)), DELIVERED);
    assert_eq!(sessions.frame().text()[1].trim_end(), "wheel:a 2");
}

#[test]
fn wheels_waiting_for_one_region_are_delivered_as_one_with_their_rows_added() {
    use Queued::{Move, Wheel};
    for (waiting, delivered) in [
        (
            vec![Wheel(1, 1.0), Wheel(2, 2.0), Wheel(9, 1.0)],
            "wheel:a 4",
        ),
        (vec![Wheel(1, 3.0), Wheel(1, -1.0)], "wheel:a 2"),
        (vec![Wheel(1, 1.0e300), Wheel(1, 1.0)], "wheel:a 4294967296"),
        (vec![Wheel(1, 1.0), Move(5), Wheel(1, 1.0)], "wheel:a 2"),
    ] {
        assert_eq!(heard_behind("k", &waiting), ["key:k", delivered]);
    }
}

#[test]
fn waiting_wheels_that_cancel_out_deliver_nothing_and_let_the_next_input_through() {
    use Queued::{Key, Wheel};
    assert_eq!(
        heard_behind("k", &[Wheel(1, 2.0), Wheel(1, -2.0)]),
        ["key:k"]
    );
    assert_eq!(
        heard_behind("k", &[Wheel(1, 2.0), Wheel(1, -2.0), Key("j")]),
        ["key:k", "key:j"]
    );
}

#[test]
fn the_largest_waiting_wheels_add_up_in_full_before_they_cancel_out() {
    use Queued::Wheel;
    let most = f64::from(u32::MAX);
    let waiting = [most, most, 1.0, -most, -most, -1.0].map(|rows| Wheel(1, rows));
    assert_eq!(heard_behind("k", &waiting), ["key:k"]);
}

#[test]
fn waiting_wheels_never_pass_a_key_a_click_a_paste_another_region_or_a_change_of_hover() {
    use Queued::{Click, Key, Move, Paste, Wheel};
    for (between, delivered) in [
        (Key("j"), vec!["key:j"]),
        (Click(5), vec!["click:b"]),
        (Paste("p"), vec!["paste:p"]),
        (Wheel(5, 1.0), vec!["wheel:b 1"]),
        (Move(9), vec!["leave:h", "enter:i"]),
    ] {
        let mut wanted = vec!["key:k", "wheel:a 1"];
        wanted.extend(delivered);
        wanted.push("wheel:a 1");
        assert_eq!(
            heard_behind("k", &[Wheel(1, 1.0), between, Wheel(1, 1.0)]),
            wanted
        );
    }
}

#[test]
fn a_waiting_wheel_whose_region_has_gone_is_dropped_and_joins_no_other() {
    use Queued::Wheel;
    assert_eq!(
        heard_behind("g", &[Wheel(1, 1.0), Wheel(1, 1.0)]),
        ["key:g"]
    );
    assert_eq!(
        heard_behind("g", &[Wheel(9, 1.0), Wheel(1, 4.0), Wheel(9, 1.0)]),
        ["key:g", "wheel:a 1", "wheel:a 1"]
    );
}

#[test]
fn a_movement_the_wheel_passed_still_enters_the_region_the_wheel_brought_under_it() {
    use Queued::{Move, Wheel};
    assert_eq!(
        heard_behind("w", &[Wheel(1, 1.0), Move(2), Wheel(2, 1.0)]),
        ["key:w", "wheel:a 2", "leave:h", "enter:i"]
    );
}

#[test]
fn a_reload_drops_the_wheels_waiting_before_it() {
    use Queued::{Key, Wheel};
    assert_eq!(
        heard_behind("k", &[Wheel(1, 1.0), Key("f8"), Key("j"), Key("l")]),
        ["key:l"]
    );
}

#[test]
fn a_wheel_joins_only_wheels_of_its_own_screen_and_passes_a_movement_of_another() {
    let shown = two_lists();
    let (first, second) = (Market::new(SCREEN).open(), Market::new(SCREEN).open());
    let mut pointer = Pointer::default();
    let reach = Reach {
        screen: second.screen(),
        ..Reach::default()
    };
    assert_eq!(pointer.receive(reach), None);
    let wheel = |session: &Session<Desktop>| {
        Input::Pointer(Aim::Wheel {
            screen: session.screen(),
            at: spot(1, 0),
            id: String::from("list"),
            rows: 1,
        })
    };
    let moved = Input::Pointer(Aim::Hover {
        screen: first.screen(),
        at: Some(spot(1, 0)),
    });
    let mut pacer = Pacer::default();
    let now = pacer.input(wheel(&second));
    for waiting in [moved, wheel(&second), wheel(&first), wheel(&second)] {
        assert_eq!(pacer.input(waiting), None);
    }
    let delivered = |rows| {
        Some(Message::Pointer(
            second.screen(),
            Pointed::Wheel {
                id: String::from("list"),
                rows,
            },
        ))
    };
    assert_eq!(
        pointer.dispatch(Some(&shown), &mut pacer, now),
        delivered(2)
    );
    let next = pacer.presented();
    assert_eq!(
        pointer.dispatch(Some(&shown), &mut pacer, next),
        delivered(1)
    );
    assert_eq!(pacer.presented(), None);
}

#[test]
fn movements_between_waiting_wheels_keep_their_order_ahead_of_the_next_key() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    let first = pointer.moved(Some(spot(3, 0)));
    assert!(sent(&mut pointer, &shown, first).is_some());
    let mut pacer = Pacer::default();
    let turned = pointer.wheel(Some(spot(0, 0)), Some(&shown), 1.0);
    let now = pacer.input(Input::Pointer(turned.expect("a wheel over the list")));
    let mut kept = Vec::new();
    for column in 0..3 {
        let at = Some(spot(column, 0));
        let moved = Input::Pointer(pointer.moved(at).expect("a movement into another cell"));
        let turned = pointer.wheel(at, Some(&shown), 1.0);
        assert_eq!(pacer.input(moved.clone()), None);
        let wheel = Input::Pointer(turned.expect("a wheel over the list"));
        assert_eq!(pacer.input(wheel), None);
        kept.push(moved);
    }
    assert_eq!(pacer.input(pressing("j")), None);
    kept.push(pressing("j"));
    let id = String::from("list");
    assert_eq!(
        pointer.dispatch(Some(&shown), &mut pacer, now),
        Some(Message::Pointer(None, Pointed::Wheel { id, rows: 4 }))
    );
    let left: Vec<Input> = std::iter::from_fn(|| pacer.presented()).collect();
    assert_eq!(left, kept);
}

#[test]
fn the_wheel_is_delivered_during_a_drag_and_leaves_the_selection_as_it_was() {
    let shown = two_lists();
    let mut pointer = Pointer::default();
    pointer.pressed(primary(Some(spot(0, 0)), 1));
    pointer.moved(Some(spot(2, 0)));
    let selection = pointer.selection();
    assert!(selection.is_some());
    assert_eq!(
        wheeling(&mut pointer, &shown, spot(2, 0), 1.0),
        Some(rows("list", 1))
    );
    assert_eq!(pointer.selection(), selection);
    assert_eq!(
        pointer.released(Some(&shown), primary(Some(spot(2, 0)), 1)),
        Some(Released::Copy(String::from("lis")))
    );
    assert_eq!(
        wheeling(&mut pointer, &shown, spot(1, 1), 1.0),
        Some(rows("list", 1))
    );
    assert_eq!(pointer.selection(), selection);
}
