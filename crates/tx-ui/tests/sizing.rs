use std::{fs, path::Path, rc::Rc, time::Duration};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{Desktop, Limits, Plugin, block_on};
use tx_ui::{
    Arrival, Assets, CELL, Dimensions, Drawing, Fingerprint, First, Frame, Home, Inbox,
    Interactive, Launch, Message, Modifiers, Nodes, PROPORTIONS_BOUND, Placement, Proportions,
    Rect, Request, Run, Session, Sessions, Size, Source, Start, Steady, Theme, Update, Variable,
    Waited, Waiting, compose, load, press, serve, validate,
};

const WIDE: Size = Size {
    columns: 80,
    rows: 24,
};

struct Probe;

impl Nodes for Probe {
    fn measure(&self, _: &Interactive) -> (u32, u32) {
        (3, 1)
    }

    fn draw(&self, _: &Interactive, _: u32, _: u32) -> Drawing {
        Drawing {
            rows: vec![vec![Run {
                text: String::from("p"),
                variable: Variable::Muted,
            }]],
        }
    }
}

fn size(width: f32, height: f32) -> Dimensions {
    Dimensions::new(width, height).expect("a drawable size")
}

fn asset(src: &str) -> Source {
    Source::Asset(src.to_owned())
}

fn known(pictures: &[(Source, Dimensions)]) -> Proportions {
    let mut proportions = Proportions::default();
    for (source, size) in pictures {
        proportions.arrived(&Arrival {
            run: 0,
            source: Fingerprint::of(source),
            size: Some(*size),
        });
    }
    proportions
}

fn laid(description: &Value, space: Size, proportions: &Proportions) -> Frame {
    let root = validate(description, &["probe"])
        .expect("the description is valid")
        .root;
    compose(&root, space, &Theme::DEFAULT, &Probe, proportions, None)
}

fn areas(frame: &Frame) -> Vec<(u32, u32, u32, u32, bool)> {
    frame
        .images()
        .iter()
        .map(|placement| {
            let Rect {
                x,
                y,
                width,
                height,
            } = placement.area;
            (x, y, width, height, placement.sized)
        })
        .collect()
}

fn wide() -> (Source, Dimensions) {
    (asset("wide.png"), size(84.0, 60.0))
}

fn image(members: &Value) -> Value {
    let mut node = json!({ "type": "image", "src": "wide.png" });
    if let (Some(node), Some(members)) = (node.as_object_mut(), members.as_object()) {
        node.extend(members.clone());
    }
    node
}

fn column(children: &[Value]) -> Value {
    json!({ "type": "col", "children": children })
}

#[test]
fn one_axis_given_derives_the_other_from_a_square_then_from_the_picture() {
    let description = column(&[image(&json!({ "width": 20 }))]);
    let loading = laid(&description, WIDE, &Proportions::default());
    assert_eq!(areas(&loading), [(0, 0, 20, 8, false)]);
    let loaded = laid(&description, WIDE, &known(&[wide()]));
    assert_eq!(areas(&loaded), [(0, 0, 20, 6, true)]);
}

#[test]
fn the_height_given_derives_the_width() {
    let description = column(&[image(&json!({ "height": 3 }))]);
    assert_eq!(
        areas(&laid(&description, WIDE, &known(&[wide()]))),
        [(0, 0, 10, 3, true)]
    );
    assert_eq!(
        areas(&laid(&description, WIDE, &Proportions::default())),
        [(0, 0, 7, 3, false)]
    );
}

#[test]
fn both_axes_given_occupy_exactly_those_cells_and_are_sized_at_once() {
    let description = column(&[image(&json!({ "width": 4, "height": 9 }))]);
    assert_eq!(
        areas(&laid(&description, WIDE, &Proportions::default())),
        [(0, 0, 4, 9, true)]
    );
}

#[test]
fn neither_axis_takes_the_picture_s_own_size_narrowed_to_the_parent() {
    let badge = (asset("badge.png"), size(50.4, 40.0));
    let proportions = known(&[badge]);
    let description = json!({ "type": "row", "children": [
        { "type": "col", "width": 40, "children": [{ "type": "image", "src": "badge.png" }] },
        { "type": "col", "width": 3, "children": [{ "type": "image", "src": "badge.png" }] },
    ] });
    assert_eq!(
        areas(&laid(&description, WIDE, &proportions)),
        [(0, 0, 6, 2, true), (40, 0, 3, 1, true)]
    );
    let narrowest =
        json!({ "type": "col", "width": 0, "children": [{ "type": "image", "src": "badge.png" }] });
    assert_eq!(areas(&laid(&narrowest, WIDE, &proportions)), []);
}

#[test]
fn an_image_given_zero_cells_along_one_axis_takes_none_along_the_other() {
    for given in [json!({ "width": 0 }), json!({ "height": 0 })] {
        let description = json!({ "type": "row", "children": [image(&given), { "type": "text", "text": "end" }] });
        let frame = laid(&description, WIDE, &known(&[wide()]));
        assert_eq!(areas(&frame), [], "{given}");
        assert_eq!(frame.text()[0], "end", "{given}");
    }
}

#[test]
fn a_picture_that_never_loads_keeps_the_size_of_a_square() {
    let description = column(&[
        json!({ "type": "image", "src": "missing.png", "width": 10 }),
        json!({ "type": "image", "src": "missing.png" }),
    ]);
    let mut proportions = Proportions::default();
    proportions.arrived(&Arrival {
        run: 0,
        source: Fingerprint::of(&asset("missing.png")),
        size: None,
    });
    assert!(proportions.is_empty());
    assert_eq!(
        areas(&laid(&description, WIDE, &proportions)),
        [(0, 0, 10, 4, false), (0, 4, 2, 1, false)]
    );
}

#[test]
fn growing_stretching_and_a_layer_s_filling_do_not_size_an_image() {
    let proportions = known(&[wide()]);
    let row = json!({ "type": "row", "width": 40, "children": [
        image(&json!({ "height": 3, "grow": true })),
        { "type": "text", "text": "end" },
    ] });
    let frame = laid(&row, WIDE, &proportions);
    assert_eq!(areas(&frame), [(0, 0, 10, 3, true)]);
    assert_eq!(frame.text()[0], "          end");
    let stretched = json!({ "type": "row", "children": [
        { "type": "text", "text": "a\nb\nc\nd" },
        image(&json!({ "width": 10 })),
    ] });
    assert_eq!(
        areas(&laid(&stretched, WIDE, &proportions)),
        [(1, 0, 10, 3, true)]
    );
    let layer = json!({ "type": "layer", "children": [
        image(&json!({ "grow": true })),
        image(&json!({ "width": 5, "grow": true })),
    ] });
    assert_eq!(
        areas(&laid(&layer, WIDE, &proportions)),
        [(0, 0, 10, 3, true), (0, 0, 5, 2, true)]
    );
    let growing = json!({ "type": "col", "children": [
        image(&json!({ "width": 10, "grow": true })),
        { "type": "text", "text": "under", "grow": true },
    ] });
    let frame = laid(&growing, WIDE, &proportions);
    assert_eq!(areas(&frame), [(0, 0, 10, 3, true)]);
    assert_eq!(frame.text()[3], "under");
}

#[test]
fn placements_are_written_with_their_source_cells_and_whether_they_are_settled() {
    let description = json!({ "type": "row", "children": [
        image(&json!({ "width": 4 })),
        { "type": "image", "svg": "<svg/>", "width": 2, "height": 1 },
    ] });
    let frame = laid(
        &description,
        Size {
            columns: 5,
            rows: 1,
        },
        &Proportions::default(),
    );
    assert_eq!(
        frame.placements(),
        [
            "wide.png 0,0 4x2 visible 0,0 4x1 provisional",
            "svg 4,0 2x1 visible 4,0 1x1 settled",
        ]
    );
}

#[test]
fn an_image_at_the_root_takes_its_own_size_not_the_screen() {
    let frame = laid(&image(&json!({})), WIDE, &known(&[wide()]));
    assert_eq!(areas(&frame), [(0, 0, 10, 3, true)]);
}

#[test]
fn a_derived_or_own_size_is_bounded_at_8192_pixels() {
    let thin = (asset("thin.png"), size(1.0, 100_000_000.0));
    let flat = (asset("flat.png"), size(100_000_000.0, 1.0));
    let proportions = known(&[thin, flat]);
    let tall = column(&[json!({ "type": "image", "src": "thin.png", "width": 20 })]);
    assert_eq!(
        areas(&laid(&tall, WIDE, &proportions)),
        [(0, 0, 20, 409, true)]
    );
    let broad = column(&[json!({ "type": "image", "src": "flat.png", "height": 1 })]);
    assert_eq!(
        areas(&laid(&broad, WIDE, &proportions)),
        [(0, 0, 975, 1, true)]
    );
    let own = image(&json!({ "src": "flat.png" }));
    let huge = Size {
        columns: 2000,
        rows: 2,
    };
    assert_eq!(
        areas(&laid(&own, huge, &proportions)),
        [(0, 0, 975, 1, true)]
    );
    let given =
        column(&[json!({ "type": "image", "src": "thin.png", "width": 3, "height": 5000 })]);
    assert_eq!(
        areas(&laid(&given, WIDE, &proportions)),
        [(0, 0, 3, 5000, true)]
    );
}

#[test]
fn halves_round_up_and_the_shape_of_a_cell_converts_pixels() {
    let half = (asset("half.png"), size(84.0, 50.0));
    let mut proportions = known(&[half]);
    let description = column(&[json!({ "type": "image", "src": "half.png" })]);
    assert_eq!(
        areas(&laid(&description, WIDE, &proportions)),
        [(0, 0, 10, 3, true)]
    );
    assert!(proportions.measure(size(10.0, 10.0)));
    assert!(!proportions.measure(size(10.0, 10.0)));
    assert_eq!(proportions.cell(), size(10.0, 10.0));
    assert_eq!(
        areas(&laid(&description, WIDE, &proportions)),
        [(0, 0, 8, 5, true)]
    );
}

#[test]
fn a_half_rounds_up_and_just_short_of_one_rounds_down_with_a_single_precision_cell() {
    let cell = 8.4_f32;
    for (columns, height, rows) in [
        (5, 100.0, 3),
        (5, 99.9999, 2),
        (401, 100.0, 201),
        (401, 99.99995, 200),
    ] {
        let mut proportions = known(&[(asset("tall.png"), size(84.0, height))]);
        proportions.measure(size(cell, 20.0));
        let description =
            column(&[json!({ "type": "image", "src": "tall.png", "width": columns })]);
        assert_eq!(
            areas(&laid(&description, WIDE, &proportions)),
            [(0, 0, columns, rows, true)],
            "{columns} columns of a picture 84 by {height}"
        );
    }
}

#[test]
fn a_source_is_remembered_by_a_fixed_size_fingerprint_of_its_kind_and_content() {
    let markup = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='84' height='60'><desc>{}</desc></svg>",
        "x".repeat(1 << 20)
    );
    let large = Source::Svg(markup.clone());
    assert_eq!(
        Fingerprint::of(&large),
        Fingerprint::of(&Source::Svg(markup))
    );
    assert_ne!(
        Fingerprint::of(&large),
        Fingerprint::of(&Source::Svg(String::from("<svg/>")))
    );
    assert_ne!(
        Fingerprint::of(&Source::Svg(String::from("a.png"))),
        Fingerprint::of(&asset("a.png"))
    );
    assert!(std::mem::size_of::<Fingerprint>() <= 48);
    let arrival = Arrival {
        run: 0,
        source: Fingerprint::of(&large),
        size: Some(size(84.0, 60.0)),
    };
    let mut proportions = Proportions::default();
    proportions.arrived(&arrival);
    proportions.arrived(&arrival);
    assert_eq!(proportions.len(), 1);
    assert_eq!(proportions.get(&large), Some(size(84.0, 60.0)));
}

#[test]
fn a_size_must_be_finite_and_more_than_zero() {
    for (width, height) in [
        (0.0, 1.0),
        (1.0, -1.0),
        (f32::NAN, 1.0),
        (1.0, f32::INFINITY),
    ] {
        assert_eq!(Dimensions::new(width, height), None, "{width} by {height}");
    }
    let cell = size(8.4, 20.0);
    assert_eq!(cell, CELL);
    assert_eq!((cell.width(), cell.height()), (8.4, 20.0));
    assert_ne!(cell, size(8.4, 20.5));
}

#[test]
fn proportions_are_remembered_up_to_their_bound_the_least_recently_shown_forgotten_first() {
    let name = |index: usize| asset(&format!("{index}.png"));
    let mut proportions = Proportions::default();
    for index in 0..PROPORTIONS_BOUND {
        proportions.arrived(&Arrival {
            run: 0,
            source: Fingerprint::of(&name(index)),
            size: Some(size(2.0, 1.0)),
        });
    }
    assert_eq!(proportions.len(), PROPORTIONS_BOUND);
    proportions.shown([&name(0), &asset("unknown.png")]);
    proportions.arrived(&Arrival {
        run: 0,
        source: Fingerprint::of(&asset("late.png")),
        size: Some(size(1.0, 2.0)),
    });
    assert_eq!(proportions.len(), PROPORTIONS_BOUND);
    assert_eq!(proportions.get(&name(0)), Some(size(2.0, 1.0)));
    assert_eq!(proportions.get(&name(1)), None);
    assert_eq!(proportions.get(&asset("late.png")), Some(size(1.0, 2.0)));
    assert!(!proportions.is_empty());
    proportions.forget();
    assert!(proportions.is_empty());
}

#[test]
fn an_interactive_node_beside_an_image_is_measured_and_drawn_as_before() {
    let description = json!({ "type": "row", "children": [
        { "type": "probe", "id": "p" },
        image(&json!({ "height": 1 })),
    ] });
    let frame = laid(&description, WIDE, &known(&[wide()]));
    assert_eq!(frame.text()[0], "p");
    assert_eq!(areas(&frame), [(3, 0, 3, 1, true)]);
}

type Row<'a> = (&'a str, &'a str, Option<(f32, f32)>, (u32, u32));

fn rect(width: u32, height: u32) -> String {
    format!(r#"<rect width="{width}" height="{height}"/>"#)
}

fn resolved(attributes: &str, drawn: &str) -> Result<Dimensions, String> {
    let markup = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}>{drawn}</svg>"#);
    let assets = Assets::new(Path::new("/nonexistent"), "index.ts");
    load(&assets, &Request::new(Source::Svg(markup), 0, 0)).map(|loaded| {
        assert_eq!(loaded.picture, None, "{attributes}");
        loaded.size
    })
}

#[test]
fn a_vector_picture_s_size_is_resolved_from_its_markup_as_the_table_states() {
    let drawn = rect(84, 40);
    let rows: [Row<'_>; 14] = [
        (
            r#"width="84" height="40""#,
            &drawn,
            Some((84.0, 40.0)),
            (10, 2),
        ),
        (
            r#"viewBox="0 0 84 40""#,
            &drawn,
            Some((84.0, 40.0)),
            (10, 2),
        ),
        (
            r#"width="42" viewBox="0 0 84 40""#,
            &drawn,
            Some((42.0, 20.0)),
            (5, 1),
        ),
        (
            r#"width="50%" viewBox="0 0 168 80""#,
            &drawn,
            Some((84.0, 40.0)),
            (10, 2),
        ),
        (
            r#"width="50%" height="50%" viewBox="0 0 168 80""#,
            &drawn,
            Some((84.0, 40.0)),
            (10, 2),
        ),
        (
            r#"width="84" height="50%" viewBox="0 0 100 80""#,
            &drawn,
            Some((84.0, 40.0)),
            (10, 2),
        ),
        (
            r#"width="auto" height="40" viewBox="0 0 84 40""#,
            &drawn,
            Some((84.0, 40.0)),
            (10, 2),
        ),
        ("", &drawn, Some((84.0, 40.0)), (10, 2)),
        (r#"width="200""#, &drawn, Some((84.0, 40.0)), (10, 2)),
        (r#"viewBox="0 0 0 40""#, &drawn, Some((84.0, 40.0)), (10, 2)),
        ("", "", Some((100.0, 100.0)), (12, 5)),
        (r#"width="50%""#, "", Some((50.0, 100.0)), (6, 5)),
        (r#"width="0" height="40""#, &drawn, None, (2, 1)),
        (r#"width="-42" viewBox="0 0 84 40""#, &drawn, None, (2, 1)),
    ];
    for (attributes, drawn, expected, cells) in rows {
        let resolved = resolved(attributes, drawn);
        assert_eq!(
            resolved.clone().ok(),
            expected.map(|(width, height)| size(width, height)),
            "{attributes} {drawn}: {resolved:?}"
        );
        let markup = String::from("<svg/>");
        let mut proportions = Proportions::default();
        proportions.arrived(&Arrival {
            run: 0,
            source: Fingerprint::of(&Source::Svg(markup.clone())),
            size: resolved.ok(),
        });
        let description =
            json!({ "type": "col", "children": [{ "type": "image", "svg": markup }] });
        let frame = laid(&description, WIDE, &proportions);
        let placed = frame
            .images()
            .first()
            .map(|placement| (placement.area.width, placement.area.height));
        assert_eq!(placed, Some(cells), "{attributes} {drawn}");
    }
    assert_eq!(
        resolved(r#"width="1in" height="40""#, &drawn),
        Ok(size(96.0, 40.0))
    );
}

#[test]
fn a_tall_vector_picture_is_fitted_inside_its_bounded_height_and_nothing_fails() {
    let markup = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="100000000"><rect width="1" height="100000000" fill="#ff0000"/></svg>"##,
    );
    let assets = Assets::new(Path::new("/nonexistent"), "index.ts");
    let source = Source::Svg(markup.clone());
    let measured = load(&assets, &Request::new(source.clone(), 0, 0)).expect("the markup measures");
    let proportions = known(&[(source.clone(), measured.size)]);
    let description = column(&[json!({ "type": "image", "svg": markup, "width": 20 })]);
    let frame = laid(&description, WIDE, &proportions);
    let placement = frame.images().first().cloned();
    assert_eq!(
        placement.as_ref().map(|placement| placement.area),
        Some(Rect {
            x: 0,
            y: 0,
            width: 20,
            height: 409,
        })
    );
    let drawn = load(&assets, &Request::new(source, 168, 8180))
        .expect("the markup draws")
        .picture
        .expect("the picture is drawn");
    assert_eq!((drawn.width, drawn.height), (1, 8180));
}

const RECORDED: &str = r#"let showing = true;
const calls: string[] = [];
tx.mount({
  view: (...args: unknown[]) => {
    calls.push(`view ${JSON.stringify(args)}`);
    const shown: Node[] = showing ? [{ type: "image", src: "wide.png", width: 20 }] : [];
    return { type: "col", children: [...shown, { type: "text", text: `${calls.length} ${calls.join(" ")}` }] };
  },
  key: (...args: unknown[]) => {
    calls.push(`key ${JSON.stringify(args)}`);
    showing = (args[0] as Key).key === "b";
  },
  event: (...args: unknown[]) => { calls.push(`event ${JSON.stringify(args)}`); },
});
"#;

struct Market(TempDir);

impl Market {
    fn new() -> Self {
        let market = Self(tempfile::tempdir().expect("a temporary directory"));
        fs::write(market.0.path().join("index.ts"), RECORDED).expect("the entry is written");
        market
    }

    fn launch(&self) -> Launch {
        self.named("sizing")
    }

    fn named(&self, name: &str) -> Launch {
        Launch {
            plugin: Plugin {
                marketplace: self.0.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                ..Plugin::default()
            },
            name: name.to_owned(),
            args: Vec::new(),
        }
    }

    fn open(&self) -> Session<Desktop> {
        block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            self.launch(),
            Rc::new(Steady::started()),
            WIDE,
        ))
    }

    fn sessions(&self) -> Sessions<Desktop> {
        block_on(Sessions::start(
            Desktop::new("3.0.0-test", Limits::default()),
            Start {
                driven: false,
                home: Home::Unclaimed,
                first: First::Plugin(self.launch()),
            },
            Rc::new(Steady::started()),
            Box::new(Nowhere),
            WIDE,
        ))
    }
}

struct Nowhere;

impl tx_ui::Directory for Nowhere {
    fn open(&self, name: &str) -> tx_ui::Opening {
        tx_ui::Opening::Refused {
            name: name.to_owned(),
            failure: tx_plugin::Failure {
                cause: tx_plugin::Cause::Load,
                message: String::from("nothing is installed"),
                position: None,
            },
        }
    }

    fn approve(&self, _: &tx_ui::Approval) -> Result<(), String> {
        Err(String::from("nothing is approved"))
    }
}

fn arrived(run: u64, size: Option<Dimensions>) -> Arrival {
    Arrival {
        run,
        source: Fingerprint::of(&asset("wide.png")),
        size,
    }
}

fn recorded(frame: &Frame) -> String {
    frame
        .text()
        .into_iter()
        .rev()
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

fn placements(frame: &Frame) -> Vec<(u32, u32, bool)> {
    frame
        .images()
        .iter()
        .map(|Placement { area, sized, .. }| (area.width, area.height, *sized))
        .collect()
}

#[test]
fn an_arrival_asks_for_one_description_and_tells_the_plugin_nothing_of_the_picture() {
    let market = Market::new();
    let mut session = market.open();
    assert_eq!(placements(session.frame()), [(20, 8, false)]);
    assert!(recorded(session.frame()).starts_with("1 view "));
    block_on(session.image_arrived(&arrived(session.run(), Some(size(84.0, 60.0)))));
    let text = recorded(session.frame());
    assert_eq!(
        text,
        r#"2 view [{"columns":80,"rows":24}] view [{"columns":80,"rows":24}]"#
    );
    assert!(!text.contains("wide") && !text.contains("84"));
    assert_eq!(placements(session.frame()), [(20, 6, true)]);
}

#[test]
fn a_remembered_source_is_laid_out_at_once_when_it_comes_back() {
    let market = Market::new();
    let mut session = market.open();
    block_on(session.image_arrived(&arrived(session.run(), Some(size(84.0, 60.0)))));
    let pressed = |name: &str| press(name, None, Modifiers::default()).expect("a key");
    block_on(session.press(&pressed("a")));
    assert_eq!(placements(session.frame()), []);
    block_on(session.press(&pressed("b")));
    assert_eq!(placements(session.frame()), [(20, 6, true)]);
    block_on(session.reload(session.launch().plugin.clone()));
    assert!(session.proportions().is_empty());
    assert_eq!(placements(session.frame()), [(20, 8, false)]);
}

#[test]
fn a_failed_arrival_still_asks_for_a_description_and_keeps_the_square() {
    let market = Market::new();
    let mut session = market.open();
    block_on(session.image_arrived(&arrived(session.run(), None)));
    assert!(recorded(session.frame()).starts_with("2 view "));
    assert_eq!(placements(session.frame()), [(20, 8, false)]);
}

#[test]
fn the_cell_s_shape_lays_the_screen_out_again_without_asking_the_plugin() {
    let market = Market::new();
    let mut session = market.open();
    session.measure(size(10.0, 10.0));
    assert!(recorded(session.frame()).starts_with("1 view "));
    assert_eq!(placements(session.frame()), [(20, 20, false)]);
    session.measure(size(10.0, 10.0));
    block_on(session.shown(false));
    session.measure(size(20.0, 10.0));
    assert_eq!(placements(session.frame()), [(20, 20, false)]);
    block_on(session.shown(true));
    assert_eq!(placements(session.frame()), [(20, 40, false)]);
    assert_eq!(session.proportions().cell(), size(20.0, 10.0));
}

#[test]
fn a_failed_plugin_s_screen_is_not_laid_out_again_for_the_cell() {
    let market = Market::new();
    let mut launch = market.launch();
    launch.plugin.marketplace = market.0.path().join("absent");
    let mut session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        launch,
        Rc::new(Steady::started()),
        WIDE,
    ));
    let before = session.frame().clone();
    session.measure(size(10.0, 10.0));
    assert!(session.failure().is_some());
    assert_eq!(session.frame(), &before);
}

struct Scripted(Vec<Waited>);

impl Inbox for Scripted {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let next = if self.0.is_empty() {
            Waited::Closed
        } else {
            self.0.remove(0)
        };
        Box::pin(std::future::ready(next))
    }
}

#[test]
fn the_shell_s_cell_and_arrivals_reach_every_session_through_the_loop() {
    let market = Market::new();
    let mut sessions = market.sessions();
    sessions.measure(size(10.0, 10.0));
    assert_eq!(placements(sessions.frame()), [(20, 20, false)]);
    block_on(sessions.press(&press("f9", None, Modifiers::default()).expect("a key")));
    block_on(sessions.open(market.launch()));
    assert_eq!(placements(sessions.frame()), [(20, 20, false)]);
    block_on(sessions.open(market.named("other")));
    assert_eq!(placements(sessions.frame()), [(20, 20, false)]);
    assert!(recorded(sessions.frame()).starts_with("1 view "));
    let mut fresh = market.sessions();
    let wide = size(84.0, 60.0);
    let run = fresh.run().expect("the plugin runs");
    let mut inbox = Scripted(vec![
        Waited::Message(Message::Cell(size(4.2, 20.0))),
        Waited::Message(Message::ImageArrived(arrived(run, Some(wide)))),
    ]);
    let mut frames: Vec<Vec<(u32, u32, bool)>> = Vec::new();
    block_on(serve(fresh, &mut inbox, &mut |update: Update| {
        frames.push(placements(&update.frame));
        true
    }));
    assert_eq!(
        frames,
        [
            vec![(20, 8, false)],
            vec![(20, 4, false)],
            vec![(20, 3, true)]
        ]
    );
    fresh = market.sessions();
    let run = fresh.run().expect("the plugin runs");
    block_on(fresh.image_arrived(&arrived(run, Some(wide))));
    assert_eq!(placements(fresh.frame()), [(20, 6, true)]);
}

#[test]
fn an_arrival_from_before_a_restart_is_discarded() {
    let market = Market::new();
    let mut session = market.open();
    let before = session.run();
    block_on(session.reload(session.launch().plugin.clone()));
    assert_ne!(session.run(), before);
    let views = recorded(session.frame());
    block_on(session.image_arrived(&arrived(before, Some(size(84.0, 60.0)))));
    assert!(session.proportions().is_empty());
    assert_eq!(recorded(session.frame()), views);
    assert_eq!(placements(session.frame()), [(20, 8, false)]);
    block_on(session.image_arrived(&arrived(session.run(), Some(size(84.0, 60.0)))));
    assert_eq!(placements(session.frame()), [(20, 6, true)]);
}

#[test]
fn an_arrival_for_a_plugin_switched_away_from_does_not_reach_the_one_now_shown() {
    let market = Market::new();
    let mut sessions = market.sessions();
    let first = sessions.run().expect("the first plugin runs");
    block_on(sessions.open(market.named("other")));
    let other = sessions.run().expect("the other plugin runs");
    assert_ne!(first, other);
    let views = recorded(sessions.frame());
    block_on(sessions.image_arrived(&arrived(first, Some(size(84.0, 60.0)))));
    assert_eq!(recorded(sessions.frame()), views);
    assert_eq!(placements(sessions.frame()), [(20, 8, false)]);
    block_on(sessions.image_arrived(&arrived(other, Some(size(84.0, 60.0)))));
    assert_eq!(placements(sessions.frame()), [(20, 6, true)]);
}
