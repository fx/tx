use std::{
    cell::Cell,
    collections::VecDeque,
    fs,
    future::{Future, pending},
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{
    Desktop, DesktopIsolate, Effect, Engine, Failure, HostRequest, Identity, Isolate, Limits,
    Offer, Offered, Plugin, Reply, Routed, Settlement, Value, block_on,
};
use tx_ui::{
    Aim, Approval, Arrival, Button, Clock, Delivery, Dimensions, Directory, Fingerprint, First,
    Home, Inbox, Input, Launch, Message, Modifier, Modifiers, Opening, Pacer, Pointed, Pointer,
    Pointing, Press, Reach, Rect, Released, Session, Sessions, Size, Source, Spot, Start, Update,
    Waited, Waiting, Wheeling, press, serve,
};

const SIZE: Size = Size {
    columns: 40,
    rows: 10,
};

const A: &str = "https://example.com/a";
const B: &str = "https://example.org/b";
const HARBOUR: &str = "https://example.com/photos/harbour.png";

fn source(view: &str) -> String {
    format!(
        r#"let views = 0;
const seen: string[] = [];
let at = 0;
const status = () => ({{ type: "text", text: `views ${{views}} ${{seen.join(" ")}}` }});
tx.mount({{
  view: () => {{
    views += 1;
    return ({view}) as unknown as Node;
  }},
  key: (key: Key) => {{
    seen.push(key.ctrl ? `ctrl+${{key.key}}` : key.key);
    if (key.key === "down") {{
      at = 1;
    }}
    if (key.key === "s") {{
      void tx.select({{ message: "Pick", options: [{{ label: "a", value: 1 }}] }});
    }}
  }},
  event: (happened: NodeEvent) => {{
    seen.push(happened.type === "click" ? `${{happened.id}}x${{happened.count}}` : `${{happened.type}}:${{happened.id}}`);
  }},
}});
"#
    )
}

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

struct Market {
    directory: TempDir,
}

impl Market {
    fn new(source: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
        Self { directory }
    }

    fn plugin(&self, name: &str, entry: &str) -> Plugin {
        Plugin {
            identity: Identity {
                marketplace: String::from("links"),
                plugin: name.to_owned(),
            },
            marketplace: self.directory.path().to_path_buf(),
            entry: Some(entry.to_owned()),
            ..Plugin::default()
        }
    }

    fn launch(&self) -> Launch {
        Launch {
            plugin: self.plugin("linked", "index.ts"),
            name: String::from("linked"),
            args: Vec::new(),
        }
    }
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

fn spot(column: u16, row: u16) -> Spot {
    Spot { column, row }
}

fn primary(at: Spot, count: u32) -> Pointing {
    Pointing {
        at: Some(at),
        button: Button::Primary,
        modifiers: Modifiers::default(),
        count,
    }
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a key the table knows")
}

struct Driven<E: Engine> {
    _market: Market,
    clock: Manual,
    session: Session<E>,
    pointer: Pointer,
    pacer: Pacer,
    opened: Vec<String>,
}

impl Driven<Desktop> {
    fn new(view: &str, size: Size) -> Self {
        let market = Market::new(&source(view));
        let clock = Manual::default();
        let session = block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            market.launch(),
            Rc::new(clock.clone()),
            size,
        ));
        Self::driving(market, clock, session)
    }
}

impl<E: Engine> Driven<E> {
    fn driving(market: Market, clock: Manual, session: Session<E>) -> Self {
        let mut driven = Self {
            _market: market,
            clock,
            session,
            pointer: Pointer::default(),
            pacer: Pacer::default(),
            opened: Vec::new(),
        };
        assert_eq!(driven.sync(Delivery::Delivered), None);
        driven.draw();
        driven
    }

    fn draw(&mut self) {
        self.pointer.show(self.session.frame());
    }

    fn sync(&mut self, delivery: Delivery) -> Option<Aim> {
        self.pointer.receive(Reach {
            screen: self.session.screen(),
            held: self.session.holds_pointer(),
            withheld: delivery == Delivery::Withheld,
            behind: delivery == Delivery::Behind,
            wheeling: Wheeling::default(),
        })
    }

    fn run(&mut self, mut next: Option<Input>) {
        while let Some(message) =
            self.pointer
                .dispatch(Some(self.session.frame()), &mut self.pacer, next)
        {
            let mut delivery = Delivery::Delivered;
            self.session.follow(&message);
            if let Message::Press(pressed) = &message {
                block_on(self.session.press(pressed));
            }
            if let Message::Pointer(screen, pointed) = &message {
                delivery = block_on(self.session.point(*screen, pointed));
            }
            self.opened.extend(self.session.opens());
            if let Some(aim) = self.sync(delivery) {
                assert_eq!(self.pacer.again(Input::Pointer(aim)), None);
            }
            self.draw();
            next = self.pacer.presented();
        }
    }

    fn send(&mut self, aim: Option<Aim>) {
        if let Some(aim) = aim {
            let now = self.pacer.input(Input::Pointer(aim));
            self.run(now);
        }
    }

    fn moved(&mut self, at: Spot) {
        let aim = self.pointer.moved(Some(at));
        self.send(aim);
        self.draw();
    }

    fn click(&mut self, at: Spot, count: u32) {
        self.pointer.pressed(primary(at, count));
        let released = self
            .pointer
            .released(Some(self.session.frame()), primary(at, count));
        match released {
            Some(Released::Click(aim)) => self.send(Some(aim)),
            other => assert_eq!(other, None, "a release that is no click"),
        }
    }

    fn queued(&mut self, pressed: Press) -> Option<Input> {
        let noticed = self.pointer.noticed(pressed);
        self.pacer.input(Input::Press(noticed))
    }

    fn pressed(&mut self, pressed: Press) {
        let now = self.queued(pressed);
        self.run(now);
    }

    fn key(&mut self, name: &str) {
        self.pressed(key(name));
    }

    fn settle(&mut self) {
        self.clock
            .0
            .set(self.clock.0.get() + Duration::from_secs(1));
        block_on(self.session.tick());
        let caught = self.sync(Delivery::Delivered);
        self.send(caught);
    }

    fn lines(&self) -> Vec<(u16, String)> {
        self.pointer
            .destinations(self.session.frame())
            .lines
            .into_iter()
            .map(|line| (line.row, line.text))
            .collect()
    }

    fn text(&self, row: usize) -> String {
        self.session.frame().text()[row].clone()
    }
}

fn line(row: u16, text: &str) -> Vec<(u16, String)> {
    vec![(row, text.to_owned())]
}

fn enter(address: &str) -> String {
    format!("Enter {address}")
}

#[test]
fn a_click_opens_a_link_without_running_the_plugin() {
    let mut driven = Driven::new(
        r#"{ type: "col", children: [{ type: "text", text: "docs", href: "https://example.com/docs" }, status()] }"#,
        SIZE,
    );
    assert_eq!(driven.text(1), "views 1");
    driven.moved(spot(1, 0));
    let highlighted = driven
        .pointer
        .highlight(driven.session.frame())
        .cloned()
        .expect("the link is highlighted");
    assert_eq!(
        highlighted.href.as_deref(),
        Some("https://example.com/docs")
    );
    assert_eq!(highlighted.click, None);
    driven.click(spot(1, 0), 1);
    assert_eq!(driven.opened, ["https://example.com/docs"]);
    assert_eq!(driven.text(1), "views 1");
}

#[test]
fn the_address_shown_is_the_serialisation_and_is_what_opens() {
    let mut driven = Driven::new(
        r#"{ type: "text", text: "spaced", href: "HTTPS://Example.COM/a b" }"#,
        SIZE,
    );
    assert_eq!(driven.lines(), []);
    driven.moved(spot(2, 0));
    assert_eq!(driven.lines(), line(9, "https://example.com/a%20b"));
    driven.click(spot(2, 0), 1);
    assert_eq!(driven.opened, ["https://example.com/a%20b"]);
}

#[test]
fn an_address_the_host_does_not_accept_fails_the_description() {
    let long = format!("https://example.com/{}", "a".repeat(2049 - 20));
    for (href, reason) in [
        (
            "javascript:alert(1)",
            "its scheme javascript is not http, https or mailto",
        ),
        (
            "file:///etc/passwd",
            "its scheme file is not http, https or mailto",
        ),
        (
            "https://user:secret@example.com/",
            "it carries a username or a password",
        ),
        (
            long.as_str(),
            "it is 2049 characters long, more than the 2048 an address may have",
        ),
    ] {
        let view = format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "x", href: {href:?} }}] }}"#
        );
        let driven = Driven::new(&view, SIZE);
        let failure = driven.session.failure().expect("the description fails");
        assert!(
            failure.message.starts_with(
                "the plugin described an invalid screen: root.children[0] has href \""
            ),
            "{}",
            failure.message
        );
        assert!(failure.message.ends_with(reason), "{}", failure.message);
        assert_eq!(driven.text(0), "linked failed");
    }
}

#[test]
fn a_link_that_also_reports_clicks_opens_on_the_first_click_of_a_run_only() {
    let mut driven = Driven::new(
        r#"{ type: "col", children: [{ type: "row", href: "https://example.org/", click: "visit", children: [{ type: "text", text: "visit" }] }, status()] }"#,
        SIZE,
    );
    driven.moved(spot(1, 0));
    driven.click(spot(1, 0), 1);
    driven.click(spot(1, 0), 2);
    driven.click(spot(1, 0), 3);
    assert_eq!(driven.opened, ["https://example.org/"]);
    assert_eq!(driven.text(1), "views 4 visitx1 visitx2 visitx3");
}

#[test]
fn clicking_an_image_opens_its_full_size_version_whatever_its_picture_shows() {
    for source in [
        r#"src: "thumbs/harbour.png""#,
        r#"svg: "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='4'/>""#,
    ] {
        let view = format!(
            r#"{{ type: "col", children: [{{ type: "image", {source}, width: 8, height: 4, href: "{HARBOUR}" }}, status()] }}"#
        );
        let mut driven = Driven::new(&view, SIZE);
        for at in [spot(0, 0), spot(7, 3), spot(4, 2)] {
            driven.moved(at);
            let highlighted = driven
                .pointer
                .highlight(driven.session.frame())
                .cloned()
                .expect("the image is highlighted");
            assert_eq!(
                highlighted.area,
                Rect {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 4
                }
            );
            assert_eq!(driven.lines(), line(9, HARBOUR));
        }
        driven.click(spot(4, 2), 1);
        assert_eq!(driven.opened, [HARBOUR]);
        assert_eq!(driven.text(4), "views 1");
    }
}

#[test]
fn a_link_and_an_image_without_a_highlight_still_show_their_address_and_open() {
    for node in [
        r#"type: "text", text: "harbour""#,
        r#"type: "image", src: "thumbs/harbour.png", width: 8, height: 4"#,
    ] {
        let view = format!(
            r#"{{ type: "col", children: [{{ {node}, href: "{HARBOUR}", highlight: false }}] }}"#
        );
        let mut driven = Driven::new(&view, SIZE);
        driven.moved(spot(1, 0));
        assert_eq!(
            driven.pointer.highlight(driven.session.frame()),
            None,
            "{node}"
        );
        assert_eq!(driven.lines(), line(9, HARBOUR));
        driven.click(spot(1, 0), 1);
        assert_eq!(driven.opened, [HARBOUR]);
    }
}

#[test]
fn an_image_link_sized_by_its_proportions_is_a_link_over_the_cells_its_picture_gives() {
    let view = format!(
        r#"{{ type: "col", children: [{{ type: "image", src: "thumbs/harbour.png", width: 8, href: "{HARBOUR}" }}, status()] }}"#
    );
    let mut driven = Driven::new(&view, SIZE);
    let area = |driven: &Driven<Desktop>| {
        driven
            .pointer
            .highlight(driven.session.frame())
            .map(|target| target.area)
    };
    driven.moved(spot(4, 2));
    assert_eq!(
        area(&driven),
        Some(Rect {
            x: 0,
            y: 0,
            width: 8,
            height: 3
        })
    );
    assert_eq!(driven.lines(), line(9, HARBOUR));
    let run = driven.session.run();
    block_on(driven.session.image_arrived(&Arrival {
        run,
        source: Fingerprint::of(&Source::Asset("thumbs/harbour.png".to_owned())),
        size: Dimensions::new(84.0, 21.0),
    }));
    driven.moved(spot(4, 1));
    assert_eq!(area(&driven), None);
    assert_eq!(driven.lines(), []);
    driven.click(spot(4, 1), 1);
    assert_eq!(driven.opened, Vec::<String>::new());
    driven.moved(spot(4, 0));
    assert_eq!(
        area(&driven),
        Some(Rect {
            x: 0,
            y: 0,
            width: 8,
            height: 1
        })
    );
    driven.click(spot(4, 0), 1);
    assert_eq!(driven.opened, [HARBOUR]);
}

#[test]
fn enter_opens_a_focused_image() {
    let view = format!(
        r#"{{ type: "col", children: [{{ type: "image", src: "thumbs/harbour.png", width: 8, height: 4, href: "{HARBOUR}", focus: true }}, status()] }}"#
    );
    let mut driven = Driven::new(
        &view,
        Size {
            columns: 60,
            rows: 10,
        },
    );
    assert_eq!(driven.lines(), line(9, &enter(HARBOUR)));
    driven.key("enter");
    assert_eq!(driven.opened, [HARBOUR]);
    assert_eq!(driven.text(4), "views 1");
}

#[test]
fn an_image_link_cut_off_by_its_container_is_a_link_only_where_it_is_visible() {
    let view = format!(
        r#"{{ type: "col", children: [{{ type: "col", height: 2, children: [{{ type: "image", src: "thumbs/harbour.png", width: 8, height: 4, href: "{HARBOUR}" }}] }}, status()] }}"#
    );
    let mut driven = Driven::new(&view, SIZE);
    driven.moved(spot(3, 1));
    assert_eq!(driven.lines(), line(9, HARBOUR));
    driven.moved(spot(3, 3));
    assert_eq!(driven.lines(), []);
    driven.click(spot(3, 3), 1);
    assert_eq!(driven.opened, Vec::<String>::new());
    driven.moved(spot(3, 0));
    driven.click(spot(3, 0), 1);
    assert_eq!(driven.opened, [HARBOUR]);
}

#[test]
fn a_later_target_over_an_image_link_takes_the_cells_it_shares() {
    let view = format!(
        r#"{{ type: "col", children: [{{ type: "layer", children: [{{ type: "image", src: "thumbs/harbour.png", width: 8, height: 4, href: "{HARBOUR}" }}, {{ type: "text", text: "x", click: "close" }}] }}, status()] }}"#
    );
    let mut driven = Driven::new(&view, SIZE);
    driven.moved(spot(0, 0));
    assert_eq!(driven.lines(), []);
    driven.click(spot(0, 0), 1);
    assert_eq!(driven.opened, Vec::<String>::new());
    assert_eq!(driven.text(4), "views 2 closex1");
    driven.moved(spot(7, 3));
    assert_eq!(driven.lines(), line(9, HARBOUR));
    driven.click(spot(7, 3), 1);
    assert_eq!(driven.opened, [HARBOUR]);
    assert_eq!(driven.text(4), "views 2 closex1");
}

#[test]
fn the_topmost_target_decides_between_a_link_and_a_click() {
    let mut driven = Driven::new(
        r#"{ type: "col", children: [{ type: "row", click: "row", children: [{ type: "text", text: "go", href: "https://example.com/" }] }, status()] }"#,
        SIZE,
    );
    driven.moved(spot(1, 0));
    driven.click(spot(1, 0), 1);
    assert_eq!(driven.opened, ["https://example.com/"]);
    assert_eq!(driven.text(1), "views 1");
    driven.moved(spot(10, 0));
    assert_eq!(driven.lines(), []);
    driven.click(spot(10, 0), 1);
    assert_eq!(driven.opened, ["https://example.com/"]);
    assert_eq!(driven.text(1), "views 2 rowx1");
}

#[test]
fn the_address_lines_move_out_of_the_pointer_s_way_and_paint_no_cell() {
    let mut driven = Driven::new(
        r#"{ type: "col", children: [
          { type: "text", text: "top", href: "https://example.com/top" },
          { type: "col", grow: true, children: [] },
          { type: "text", text: "bottom", href: "https://example.org/bottom" },
        ] }"#,
        SIZE,
    );
    let cells = driven.session.frame().clone();
    driven.moved(spot(1, 0));
    assert_eq!(driven.lines(), line(9, "https://example.com/top"));
    assert_eq!(*driven.session.frame(), cells);
    driven.moved(spot(1, 9));
    assert_eq!(driven.lines(), line(0, "https://example.org/bottom"));
    assert_eq!(*driven.session.frame(), cells);
    assert_eq!(driven.text(0), "top");
    assert_eq!(driven.text(9), "bottom");
}

#[test]
fn enter_opens_the_focused_link_and_every_other_key_reaches_the_plugin() {
    let mut driven = Driven::new(
        r#"{ type: "col", children: [{ type: "text", text: "home", href: "https://example.com/", focus: true }, status()] }"#,
        SIZE,
    );
    assert_eq!(driven.lines(), line(9, &enter("https://example.com/")));
    driven.key("enter");
    assert_eq!(driven.opened, ["https://example.com/"]);
    assert_eq!(driven.text(1), "views 1");
    driven.key("down");
    driven.key("space");
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    driven.pressed(press("enter", None, ctrl).expect("a key the table knows"));
    driven.pressed(Press::Paste(String::from("pasted")));
    assert_eq!(driven.text(1), "views 5 down space ctrl+enter");
    assert_eq!(driven.opened, ["https://example.com/"]);
}

#[test]
fn both_destinations_are_shown_and_each_way_opens_its_own() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [status(), {{ type: "text", text: "" }}, {{ type: "text", text: "" }}, {{ type: "text", text: "first", href: "{A}", focus: true }}, {{ type: "text", text: "second", href: "{B}" }}] }}"#
        ),
        SIZE,
    );
    driven.moved(spot(1, 4));
    assert_eq!(driven.lines(), [(8, enter(A)), (9, B.to_owned())]);
    driven.key("enter");
    driven.click(spot(1, 4), 1);
    assert_eq!(driven.opened, [A, B]);
    assert_eq!(driven.text(0), "views 1");
}

fn moving(first: &str, second: &str) -> String {
    format!(
        r#"{{ type: "col", children: [{{ type: "text", text: "one", href: "{first}", focus: at === 0 }}, {{ type: "text", text: "two", href: "{second}", focus: at === 1 }}, status()] }}"#
    )
}

#[test]
fn enter_typed_ahead_opens_nothing_its_line_did_not_show() {
    let mut driven = Driven::new(&moving(A, B), SIZE);
    assert_eq!(driven.lines(), line(9, &enter(A)));
    let down = driven.queued(key("down"));
    assert!(down.is_some());
    assert_eq!(driven.queued(key("enter")), None);
    driven.run(down);
    assert_eq!(driven.opened, Vec::<String>::new());
    assert_eq!(driven.lines(), line(9, &enter(B)));
    assert_eq!(driven.text(2), "views 2 down");
    driven.key("enter");
    assert_eq!(driven.opened, [B]);
}

#[test]
fn a_long_address_keeps_its_host_or_the_end_of_it() {
    let mut docs = Driven::new(
        r#"{ type: "text", text: "guide", href: "https://docs.example.com/guides/getting-started" }"#,
        Size {
            columns: 30,
            rows: 10,
        },
    );
    docs.moved(spot(1, 0));
    assert_eq!(docs.lines(), line(9, "https://docs.example.com/guid…"));
    let mut lure = Driven::new(
        r#"{ type: "text", text: "login", href: "https://example.com.attacker.example/login" }"#,
        Size {
            columns: 20,
            rows: 10,
        },
    );
    lure.moved(spot(1, 0));
    assert_eq!(lure.lines(), line(9, "…om.attacker.example"));
}

#[test]
fn enter_compares_addresses_not_the_lines_that_show_them() {
    let mut driven = Driven::new(
        &moving(
            "https://docs.example.com/guides/one",
            "https://docs.example.com/guides/two",
        ),
        Size {
            columns: 34,
            rows: 10,
        },
    );
    let shown = line(9, "Enter https://docs.example.com/gu…");
    assert_eq!(driven.lines(), shown);
    let down = driven.queued(key("down"));
    assert_eq!(driven.queued(key("enter")), None);
    driven.run(down);
    assert_eq!(driven.lines(), shown);
    assert_eq!(driven.opened, Vec::<String>::new());
}

fn pair(rows: &str) -> String {
    let (a, b) = (
        format!(r#"{{ type: "text", text: "a", href: "{A}", focus: true }}"#),
        format!(r#"{{ type: "text", text: "b", href: "{B}" }}"#),
    );
    let gap = r#"{ type: "text", text: " " }"#;
    let children = if rows == "row" {
        [a, gap.to_owned(), b]
    } else {
        [a, b, gap.to_owned()]
    };
    format!(
        r#"{{ type: "{rows}", children: [{}] }}"#,
        children.join(", ")
    )
}

#[test]
fn a_narrow_screen_shows_only_the_lines_that_fit_and_opens_only_through_them() {
    let mut wide = Driven::new(
        &pair("row"),
        Size {
            columns: 20,
            rows: 10,
        },
    );
    wide.moved(spot(2, 0));
    assert_eq!(wide.lines(), line(9, "https://example.org…"));
    wide.key("enter");
    wide.click(spot(2, 0), 1);
    assert_eq!(wide.opened, [B]);
    let mut narrow = Driven::new(
        &pair("row"),
        Size {
            columns: 15,
            rows: 10,
        },
    );
    narrow.moved(spot(2, 0));
    assert_eq!(narrow.lines(), []);
    assert!(narrow.pointer.highlight(narrow.session.frame()).is_some());
    narrow.key("enter");
    narrow.click(spot(2, 0), 1);
    assert_eq!(narrow.opened, Vec::<String>::new());
}

#[test]
fn a_short_screen_keeps_only_the_pointer_line() {
    let mut one = Driven::new(
        &pair("row"),
        Size {
            columns: 40,
            rows: 1,
        },
    );
    one.moved(spot(2, 0));
    assert_eq!(one.lines(), line(0, B));
    one.key("enter");
    one.click(spot(2, 0), 1);
    assert_eq!(one.opened, [B]);
    let mut three = Driven::new(
        &pair("col"),
        Size {
            columns: 40,
            rows: 3,
        },
    );
    three.moved(spot(0, 0));
    assert_eq!(three.lines(), [(1, enter(A)), (2, A.to_owned())]);
    three.moved(spot(0, 1));
    assert_eq!(three.lines(), line(2, B));
    three.key("enter");
    three.click(spot(0, 1), 1);
    assert_eq!(three.opened, [B]);
}

#[test]
fn focus_without_a_link_fails_the_description() {
    let driven = Driven::new(
        r#"{ type: "col", children: [{ type: "text", text: "lonely", focus: true }] }"#,
        SIZE,
    );
    assert_eq!(
        driven
            .session
            .failure()
            .map(|failure| failure.message.as_str()),
        Some(
            "the plugin described an invalid screen: root.children[0] is focused without an href: only a link takes focus on a node of this type"
        )
    );
}

#[test]
fn a_focused_select_input_or_grid_select_carrying_an_href_is_no_link() {
    for node in [
        r#"{ type: "select", id: "pick", focus: true, href: "https://example.com/", request: { message: "Pick", options: [{ label: "a", value: 1 }] } }"#,
        r#"{ type: "input", id: "name", focus: true, href: "https://example.com/", request: { message: "Name" } }"#,
        r#"{ type: "grid-select", id: "fleet", focus: true, href: "https://example.com/", request: { message: "Fleet", rows: [{ cells: ["a"], value: "a" }] } }"#,
    ] {
        let mut driven = Driven::new(
            &format!(r#"{{ type: "col", children: [status(), {node}] }}"#),
            SIZE,
        );
        assert_eq!(driven.session.failure(), None, "{node}");
        assert_eq!(driven.lines(), [], "{node}");
        driven.key("enter");
        driven.settle();
        assert!(
            driven.text(0).starts_with("views 2 submit:"),
            "{node}: {:?}",
            driven.session.frame().text()
        );
        assert_eq!(driven.opened, Vec::<String>::new(), "{node}");
    }
}

#[test]
fn a_dialog_holds_links_and_takes_enter() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [status(), {{ type: "text", text: "a", href: "{A}", focus: true }}, {{ type: "text", text: "b", href: "{B}" }}] }}"#
        ),
        SIZE,
    );
    driven.key("s");
    assert!(driven.session.holds_pointer());
    driven.moved(spot(0, 2));
    assert_eq!(driven.lines(), []);
    assert_eq!(driven.pointer.highlight(driven.session.frame()), None);
    driven.click(spot(0, 2), 1);
    driven.key("enter");
    driven.settle();
    assert_eq!(driven.opened, Vec::<String>::new());
    assert!(
        !driven.session.holds_pointer(),
        "{:?}",
        driven.session.frame().text()
    );
    driven.moved(spot(0, 1));
    assert_eq!(driven.lines(), [(8, enter(A)), (9, A.to_owned())]);
}

#[test]
fn no_line_is_shown_while_a_selection_is_dragged() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "linked text", href: "{A}", focus: true }}] }}"#
        ),
        SIZE,
    );
    driven.moved(spot(1, 0));
    assert_eq!(driven.lines(), [(8, enter(A)), (9, A.to_owned())]);
    driven.pointer.pressed(primary(spot(1, 0), 1));
    driven.pointer.moved(Some(spot(5, 0)));
    assert_eq!(driven.lines(), []);
    let released = driven
        .pointer
        .released(Some(driven.session.frame()), primary(spot(5, 0), 1));
    assert!(matches!(released, Some(Released::Copy(_))));
    assert_eq!(driven.lines(), [(8, enter(A)), (9, A.to_owned())]);
    assert_eq!(driven.opened, Vec::<String>::new());
}

#[test]
fn a_click_whose_line_showed_another_address_opens_nothing() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "zero" }}, {{ type: "text", text: "one", href: at === 0 ? "{B}" : "{A}" }}, status()] }}"#
        ),
        SIZE,
    );
    driven.moved(spot(1, 1));
    driven.pointer.pressed(primary(spot(1, 1), 1));
    let released = driven
        .pointer
        .released(Some(driven.session.frame()), primary(spot(1, 1), 1));
    let Some(Released::Click(aim)) = released else {
        panic!("a click");
    };
    assert!(matches!(&aim, Aim::Click { seen: Some(seen), .. } if seen == B));
    let down = driven.queued(key("down"));
    assert_eq!(driven.pacer.input(Input::Pointer(aim)), None);
    driven.run(down);
    assert_eq!(driven.lines(), line(9, A));
    assert_eq!(driven.text(2), "views 2 down");
    assert_eq!(driven.opened, Vec::<String>::new());
}

const PROVIDER: &str = r#"tx.provide({
  report: (): unknown => ({ type: "text", text: "report", href: "https://example.org/report" }),
});
"#;

const USER: &str = r#"const reports = tx.use<{ readonly report: () => Promise<Node> }>("reports");
let shown: Node = { type: "text", text: "waiting" };
let views = 0;
reports.report().then((node) => {
  shown = node;
});
tx.mount({
  view: (): Node => {
    views += 1;
    return { type: "col", children: [shown, { type: "text", text: `views ${views}` }] };
  },
});
"#;

#[test]
fn a_link_drawn_by_another_plugin_opens_without_running_either() {
    let market = Market::new(USER);
    fs::write(market.directory.path().join("reports.ts"), PROVIDER).expect("the provider");
    let mut user = market.plugin("user", "index.ts");
    user.grant.uses = vec![String::from("reports")];
    let provider = Plugin {
        provides: true,
        ..market.plugin("reports", "reports.ts")
    };
    user.uses
        .insert(String::from("reports"), Arc::new(provider));
    let launch = Launch {
        plugin: user,
        name: String::from("user"),
        args: Vec::new(),
    };
    let engine = Routed::new(Desktop::new("3.0.0-test", Limits::default()));
    let clock = Manual::default();
    let mut session = block_on(Session::open(engine, launch, Rc::new(clock.clone()), SIZE));
    for _ in 0..10 {
        if session.frame().text()[0] == "report" {
            break;
        }
        block_on(session.resume());
        block_on(session.describe());
    }
    assert_eq!(session.failure(), None);
    assert_eq!(session.frame().text()[0], "report");
    let views = session.frame().text()[1].clone();
    let mut driven = Driven::driving(market, clock, session);
    driven.moved(spot(1, 0));
    assert_eq!(driven.lines(), line(9, "https://example.org/report"));
    driven.click(spot(1, 0), 1);
    assert_eq!(driven.opened, ["https://example.org/report"]);
    assert_eq!(driven.text(1), views);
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
fn opens_leave_the_session_with_the_next_update() {
    let market = Market::new(&source(&format!(
        r#"{{ type: "col", children: [{{ type: "text", text: "a", href: "{A}", focus: true }}, {{ type: "text", text: "b", href: "{B}" }}, status()] }}"#
    )));
    let sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(market.launch()),
        },
        Rc::new(Manual::default()),
        Box::new(Served(market.launch())),
        SIZE,
    ));
    let screen = sessions.screen();
    let mut pointer = Pointer::default();
    pointer.receive(Reach {
        screen,
        ..Reach::default()
    });
    let frame = sessions.frame().clone();
    pointer.moved(Some(spot(0, 1)));
    pointer.show(&frame);
    pointer.pressed(primary(spot(0, 1), 1));
    let Some(Released::Click(aim)) = pointer.released(Some(&frame), primary(spot(0, 1), 1)) else {
        panic!("a click");
    };
    let Some(Message::Pointer(screen, clicked)) =
        pointer.resolve(Some(&frame), Input::Pointer(aim))
    else {
        panic!("the click resolves");
    };
    let entered = pointer.noticed(key("enter"));
    let mut inbox = Scripted(VecDeque::from([
        Waited::Message(Message::Press(entered)),
        Waited::Message(Message::Press(key("x"))),
        Waited::Message(Message::Pointer(screen, clicked)),
    ]));
    let mut updates: Vec<Update> = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    let opened: Vec<Vec<String>> = updates.iter().map(|update| update.open.clone()).collect();
    let answered: Vec<bool> = updates.iter().map(|update| update.answered).collect();
    assert_eq!(
        opened,
        [
            vec![],
            vec![A.to_owned()],
            vec![],
            vec![],
            vec![B.to_owned()],
            vec![]
        ]
    );
    assert_eq!(answered, [false, false, true, true, false, true]);
    assert_eq!(updates[5].frame.text()[2], "views 2 x");
}

#[derive(Clone)]
struct Stalled(Desktop);

struct Stalling(DesktopIsolate);

impl Engine for Stalled {
    type Isolate = Stalling;

    async fn start(&self, plugin: &Plugin) -> Result<Stalling, Failure> {
        Engine::start(&self.0, plugin).await.map(Stalling)
    }
}

impl Isolate for Stalling {
    fn offered(&self) -> Offered {
        Isolate::offered(&self.0)
    }

    async fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> Result<Reply, Failure> {
        if member == "event" || member == "key" {
            return pending().await;
        }
        Isolate::call(&mut self.0, offer, member, arguments).await
    }

    async fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        Isolate::requests(&mut self.0).await
    }

    async fn settle(&mut self, id: u64, settlement: Settlement) -> Result<(), Failure> {
        Isolate::settle(&mut self.0, id, settlement).await
    }

    async fn show(&mut self, shown: bool) -> Result<(), Failure> {
        Isolate::show(&mut self.0, shown).await
    }

    async fn resume(&mut self) -> Result<bool, Failure> {
        Isolate::resume(&mut self.0).await
    }

    fn effects(&mut self) -> Vec<Effect> {
        Isolate::effects(&mut self.0)
    }
}

fn stalled(view: &str) -> (Market, Sessions<Stalled>) {
    let market = Market::new(&source(view));
    let sessions = block_on(Sessions::start(
        Stalled(Desktop::new("3.0.0-test", Limits::default())),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(market.launch()),
        },
        Rc::new(Manual::default()),
        Box::new(Served(market.launch())),
        SIZE,
    ));
    (market, sessions)
}

fn clicked<E: Engine + Clone>(sessions: &Sessions<E>, id: &str, open: &str) -> Message {
    Message::Pointer(
        sessions.screen(),
        Pointed::Click {
            id: Some(id.to_owned()),
            count: 1,
            open: Some(open.to_owned()),
        },
    )
}

fn entered(seen: &str) -> Message {
    let mut entered = key("enter");
    if let Press::Key(enter) = &mut entered {
        enter.seen = Some(seen.to_owned());
    }
    Message::Press(entered)
}

#[test]
fn an_open_reaches_the_renderer_before_a_handler_that_never_settles_is_called() {
    let (_market, sessions) = stalled(&format!(
        r#"{{ type: "col", children: [{{ type: "text", text: "a", href: "{A}", focus: true }}, {{ type: "text", text: "b", href: "{B}", click: "b" }}, status()] }}"#
    ));
    let (enter, click) = (entered(A), clicked(&sessions, "b", B));
    let mut inbox = Scripted(VecDeque::from([
        Waited::Message(enter),
        Waited::Message(click),
    ]));
    let mut updates: Vec<Update> = Vec::new();
    let mut send = |update: Update| {
        updates.push(update);
        true
    };
    {
        let mut served = pin!(serve(sessions, &mut inbox, &mut send));
        let polled = served
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        assert_eq!(polled, Poll::Pending);
    }
    let seen: Vec<(Vec<String>, bool, String)> = updates
        .iter()
        .map(|update| {
            (
                update.open.clone(),
                update.answered,
                update.frame.text()[2].clone(),
            )
        })
        .collect();
    let views = String::from("views 1");
    assert_eq!(
        seen,
        [
            (vec![], false, views.clone()),
            (vec![A.to_owned()], false, views.clone()),
            (vec![], true, views.clone()),
            (vec![B.to_owned()], false, views),
        ]
    );
}

#[test]
fn a_renderer_gone_before_an_open_stops_the_session_before_the_plugin_is_called() {
    let (_market, sessions) = stalled(&format!(
        r#"{{ type: "col", children: [{{ type: "text", text: "b", href: "{B}", click: "b" }}, status()] }}"#
    ));
    let click = clicked(&sessions, "b", B);
    let mut inbox = Scripted(VecDeque::from([Waited::Message(click)]));
    let mut opened = Vec::new();
    let mut send = |update: Update| {
        opened.push(update.open.clone());
        update.open.is_empty()
    };
    {
        let mut served = pin!(serve(sessions, &mut inbox, &mut send));
        let polled = served
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        assert_eq!(polled, Poll::Ready(()));
    }
    assert_eq!(opened, [vec![], vec![B.to_owned()]]);
}

#[test]
fn nothing_opens_while_no_plugin_s_screen_is_shown() {
    let market = Market::new(&source(r#"{ type: "text", text: "a" }"#));
    let mut sessions = block_on(Sessions::start(
        Desktop::new("3.0.0-test", Limits::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Home,
        },
        Rc::new(Manual::default()),
        Box::new(Served(market.launch())),
        SIZE,
    ));
    assert!(!sessions.follow(&entered(A)));
    assert_eq!(sessions.opens(), Vec::<String>::new());
}

#[test]
fn a_press_while_no_pointer_line_is_drawn_opens_nothing_and_still_clicks() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "linked", href: "{A}", click: "linked" }}, status()] }}"#
        ),
        SIZE,
    );
    driven.click(spot(1, 0), 1);
    assert_eq!(driven.opened, Vec::<String>::new());
    assert_eq!(driven.text(1), "views 2 linkedx1");
}

#[test]
fn a_press_remembers_the_line_drawn_not_the_link_the_pointer_has_just_reached() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "a", href: "{A}" }}, {{ type: "text", text: "b", href: "{B}", click: "b" }}, status()] }}"#
        ),
        SIZE,
    );
    driven.moved(spot(0, 0));
    assert_eq!(driven.lines(), line(9, A));
    driven.pointer.moved(Some(spot(0, 1)));
    driven.click(spot(0, 1), 1);
    assert_eq!(driven.opened, Vec::<String>::new());
    assert_eq!(driven.text(2), "views 2 bx1");
    driven.moved(spot(0, 1));
    driven.click(spot(0, 1), 1);
    assert_eq!(driven.opened, [B]);
}

#[test]
fn enter_remembers_the_focus_line_drawn_not_a_focus_not_yet_drawn() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "one", href: at === 0 ? "{A}" : "{B}", focus: true }}, status()] }}"#
        ),
        SIZE,
    );
    driven.moved(spot(30, 5));
    assert_eq!(driven.lines(), line(9, &enter(A)));
    block_on(driven.session.press(&key("down")));
    assert_eq!(driven.text(1), "views 2 down");
    driven.key("enter");
    assert_eq!(driven.opened, Vec::<String>::new());
    driven.key("enter");
    assert_eq!(driven.opened, [B]);
}

#[test]
fn the_lines_are_redrawn_when_the_pointer_moves_them_and_only_then() {
    let mut driven = Driven::new(
        &format!(
            r#"{{ type: "col", children: [{{ type: "text", text: "focused", href: "{A}", focus: true }}, {{ type: "col", height: 8, href: "{B}", children: [] }}, status()] }}"#
        ),
        SIZE,
    );
    let frame = driven.session.frame().clone();
    driven.moved(spot(20, 4));
    assert_eq!(driven.lines(), [(8, enter(A)), (9, B.to_owned())]);
    assert!(!driven.pointer.outdated(&frame));
    driven.pointer.moved(Some(spot(21, 5)));
    assert!(!driven.pointer.outdated(&frame));
    driven.pointer.moved(Some(spot(21, 8)));
    assert!(driven.pointer.outdated(&frame));
    assert_eq!(
        driven.pointer.show(&frame).lines,
        driven.pointer.destinations(&frame).lines
    );
    assert_eq!(driven.lines(), [(0, enter(A)), (1, B.to_owned())]);
    assert!(!driven.pointer.outdated(&frame));
    driven.pointer.moved(Some(spot(21, 9)));
    assert!(driven.pointer.outdated(&frame));
    driven.pointer.show(&frame);
    assert_eq!(driven.lines(), line(0, &enter(A)));
    driven.pointer.moved(Some(spot(22, 9)));
    assert!(!driven.pointer.outdated(&frame));
    driven.pointer.moved(Some(spot(22, 4)));
    assert!(driven.pointer.outdated(&frame));
}
