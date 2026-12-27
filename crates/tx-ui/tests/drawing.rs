use serde_json::{Value, json};
use tx_ui::{
    Area, Color, Corner, Corners, Drawing, Edge, Frame, Glyph, Ink, Interactive, Line, Nodes,
    Ornament, Placement, Proportions, Rect, Run, Size, Source, Stroke, Theme, Variable, compose,
    layout, requested, validate,
};

const THEME: Theme = Theme::DEFAULT;

fn frame(description: &Value, columns: u16, rows: u16) -> Frame {
    let description = validate(description, &["probe"]).expect("the description is valid");
    layout(&description.root, Size { columns, rows }, &THEME)
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn rect(x: u32, y: u32, width: u32, height: u32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn color(text: &str) -> Color {
    Color::parse(text).expect("the colour is #rrggbb")
}

fn chrome() -> Color {
    THEME.paint(Variable::Chrome, None).fg
}

fn glyph(frame: &Frame, column: u16, row: u16) -> Glyph {
    frame
        .cell(column, row)
        .map(|cell| cell.glyph.clone())
        .expect("the cell is on screen")
}

fn ink(frame: &Frame, column: u16, row: u16) -> Ink {
    frame
        .cell(column, row)
        .map(|cell| cell.ink)
        .expect("the cell is on screen")
}

fn narrow(text: &str) -> Glyph {
    Glyph::Narrow(text.to_owned())
}

fn wide(text: &str) -> Glyph {
    Glyph::Wide(text.to_owned())
}

fn drawn(glyph: char) -> Glyph {
    Glyph::Drawn(Ornament::Line(glyph))
}

fn row_of(frame: &Frame, row: u16, columns: u16) -> Vec<Glyph> {
    (0..columns)
        .map(|column| glyph(frame, column, row))
        .collect()
}

fn frame_line(area: Rect, corners: Corners, shown: Vec<Rect>) -> Line {
    Line {
        stroke: Stroke::Frame,
        rect: area,
        colour: chrome(),
        corners,
        shown,
    }
}

fn rounded(corners: &[Corner]) -> Corners {
    Corner::ALL
        .into_iter()
        .fold(Corners::ROUND, |kept, corner| {
            kept.without(corner, !corners.contains(&corner))
        })
}

#[test]
fn padding_grows_a_container() {
    let description = json!({ "type": "col", "children": [
        { "type": "row", "children": [
            { "type": "box", "pad": 1, "children": [text("hello")] },
        ] },
    ] });
    assert_eq!(
        frame(&description, 20, 7).text(),
        [
            "┌───────┐",
            "│       │",
            "│ hello │",
            "│       │",
            "└───────┘",
            "",
            ""
        ]
    );
}

#[test]
fn padding_insets_children_in_each_form() {
    let row = json!({ "type": "row", "padX": 2, "padY": 1, "children": [text("a")] });
    assert_eq!(frame(&row, 6, 3).text(), ["", "  a", ""]);
    let column = json!({ "type": "col", "children": [{ "type": "row", "children": [
        { "type": "col", "pad": 1, "children": [text("ab")] },
        text("z"),
    ] }] });
    assert_eq!(frame(&column, 8, 4).text(), ["    z", " ab", "", ""]);
    let layer = json!({ "type": "layer", "padX": 1, "children": [text("q")] });
    assert_eq!(frame(&layer, 4, 2).text(), [" q", ""]);
    let fixed = json!({ "type": "col", "children": [{ "type": "row", "children": [
        { "type": "box", "width": 6, "pad": 1, "children": [text("abcdef")] },
    ] }] });
    assert_eq!(
        frame(&fixed, 10, 6).text(),
        ["┌────┐", "│    │", "│ ab │", "│    │", "└────┘", ""]
    );
    let undefined = json!({ "type": "col", "children": [
        { "type": "text", "text": "t", "pad": 3 },
        { "type": "rule", "padY": 2 },
    ] });
    assert_eq!(frame(&undefined, 3, 3).text(), ["t", "───", ""]);
}

#[test]
fn a_layer_draws_one_child_over_another() {
    let description = json!({ "type": "layer", "children": [
        { "type": "col", "bg": "#202020", "children": [] },
        text("badge"),
    ] });
    let frame = frame(&description, 20, 3);
    assert_eq!(frame.text(), ["badge", "", ""]);
    assert_eq!(
        frame.areas(),
        [Area {
            rect: rect(0, 0, 20, 3),
            colour: color("#202020"),
            corners: Corners::SQUARE,
        }]
    );
    assert_eq!(ink(&frame, 0, 0).bg, Some(color("#202020")));
    assert_eq!(ink(&frame, 19, 2).bg, Some(color("#202020")));
}

#[test]
fn a_layer_is_as_large_as_its_largest_child_and_places_the_rest_at_its_corner() {
    let description = json!({ "type": "col", "children": [{ "type": "row", "children": [
        { "type": "layer", "children": [text("abc"), text("de\nf"), { "type": "text", "text": "!", "grow": true, "bg": "#010101" }] },
        text("z"),
    ] }] });
    let frame = frame(&description, 6, 3);
    assert_eq!(frame.text(), ["!  z", "", ""]);
    assert_eq!(
        frame.areas(),
        [Area {
            rect: rect(0, 0, 3, 2),
            colour: color("#010101"),
            corners: Corners::SQUARE,
        }]
    );
}

#[test]
fn an_outline_takes_no_space() {
    let outlined =
        json!({ "type": "col", "children": [{ "type": "text", "text": "abc", "outline": true }] });
    let plain = json!({ "type": "col", "children": [text("abc")] });
    let outlined = frame(&outlined, 10, 2);
    let plain = frame(&plain, 10, 2);
    assert!(outlined.rows().eq(plain.rows()));
    assert_eq!(
        outlined.edges(),
        [Edge {
            rect: rect(0, 0, 3, 1),
            colour: chrome(),
            corners: Corners::SQUARE,
            shown: vec![rect(0, 0, 3, 1)],
        }]
    );
    assert_eq!(plain.edges(), []);
}

#[test]
fn a_rounded_frame() {
    let description = json!({ "type": "box", "round": true, "title": "logs", "children": [] });
    let frame = frame(&description, 12, 4);
    assert_eq!(
        frame.text(),
        [
            "╭─logs─────╮",
            "│          │",
            "│          │",
            "╰──────────╯"
        ]
    );
    assert_eq!(glyph(&frame, 0, 0), drawn('╭'));
    assert_eq!(glyph(&frame, 2, 0), narrow("l"));
    assert_eq!(
        frame.lines(),
        [frame_line(
            rect(0, 0, 12, 4),
            Corners::ROUND,
            vec![
                rect(0, 0, 2, 1),
                rect(6, 0, 6, 1),
                rect(0, 1, 1, 2),
                rect(11, 1, 1, 2),
                rect(0, 3, 12, 1),
            ],
        )]
    );
}

#[test]
fn a_rule_spans_its_column() {
    let description =
        json!({ "type": "col", "children": [text("a"), { "type": "rule" }, text("b")] });
    let frame = frame(&description, 30, 5);
    assert_eq!(frame.text()[1], "─".repeat(30));
    assert_eq!(
        frame.lines(),
        [Line {
            stroke: Stroke::Across,
            rect: rect(0, 1, 30, 1),
            colour: chrome(),
            corners: Corners::SQUARE,
            shown: vec![rect(0, 1, 30, 1)],
        }]
    );
}

#[test]
fn a_rule_is_drawn_through_the_middle_of_its_space() {
    let down = json!({ "type": "row", "children": [text("a"), { "type": "rule", "vertical": true }, text("b")] });
    let frame = frame(&down, 5, 3);
    assert_eq!(frame.text(), ["a│b", " │", " │"]);
    assert_eq!(
        frame.lines(),
        [Line {
            stroke: Stroke::Down,
            rect: rect(1, 0, 1, 3),
            colour: chrome(),
            corners: Corners::SQUARE,
            shown: vec![rect(1, 0, 1, 3)],
        }]
    );
    let across = json!({ "type": "layer", "children": [{ "type": "rule" }] });
    assert_eq!(self::frame(&across, 4, 3).text(), ["", "────", ""]);
    let middle = json!({ "type": "layer", "children": [{ "type": "rule", "vertical": true }] });
    assert_eq!(self::frame(&middle, 5, 2).text(), ["  │", "  │"]);
    let empty = json!({ "type": "row", "children": [{ "type": "rule" }] });
    let empty = self::frame(&empty, 4, 2);
    assert_eq!(empty.text(), ["", ""]);
    assert_eq!(empty.lines(), []);
}

#[test]
fn an_image_stays_on_top() {
    let description = json!({ "type": "layer", "children": [
        { "type": "box", "children": [] },
        { "type": "image", "svg": "<svg/>", "width": 6, "height": 2 },
        text("over"),
    ] });
    let frame = frame(&description, 20, 4);
    assert_eq!(
        frame.images(),
        [Placement {
            source: Source::Svg(String::from("<svg/>")),
            area: rect(0, 0, 6, 2),
            visible: rect(0, 0, 6, 2),
            shown: vec![rect(0, 0, 6, 2)],
            sized: true,
            placeholder: THEME.dim,
        }]
    );
    assert_eq!(&frame.text()[0][..10], "over──");
    assert_eq!(frame.text()[1], format!("│{}│", " ".repeat(18)));
    assert_eq!(
        frame.lines()[0].shown,
        [
            rect(4, 0, 16, 1),
            rect(0, 1, 1, 2),
            rect(19, 1, 1, 2),
            rect(0, 3, 20, 1)
        ]
    );
}

#[test]
fn half_a_wide_character_is_never_shown() {
    let left = json!({ "type": "layer", "children": [text("中文"), text("x")] });
    let left = frame(&left, 10, 1);
    assert_eq!(left.text(), ["x 文"]);
    assert_eq!(
        row_of(&left, 0, 4),
        [narrow("x"), Glyph::Blank, wide("文"), Glyph::Covered]
    );
    let right = json!({ "type": "layer", "children": [
        text("中文"),
        { "type": "row", "padX": 1, "children": [text("y")] },
    ] });
    let right = frame(&right, 10, 1);
    assert_eq!(right.text(), [" y文"]);
    assert_eq!(
        row_of(&right, 0, 4),
        [Glyph::Blank, narrow("y"), wide("文"), Glyph::Covered]
    );
}

#[test]
fn a_line_glyph_or_a_background_clears_a_wide_character_whole() {
    let line = |padded: bool| {
        let rule = json!({ "type": "rule", "vertical": true, "width": 1 });
        let over = if padded {
            json!({ "type": "row", "padX": 1, "children": [rule] })
        } else {
            rule
        };
        row_of(
            &frame(
                &json!({ "type": "layer", "children": [text("中文"), over] }),
                6,
                1,
            ),
            0,
            3,
        )
    };
    assert_eq!(line(false), [drawn('│'), Glyph::Blank, wide("文")]);
    assert_eq!(line(true), [Glyph::Blank, drawn('│'), wide("文")]);
    let filled = |padded: bool| {
        let fill = json!({ "type": "text", "text": "", "width": 1, "bg": "#0000ff" });
        let over = if padded {
            json!({ "type": "row", "padX": 1, "children": [fill] })
        } else {
            fill
        };
        let frame = frame(
            &json!({ "type": "layer", "children": [text("中文"), over] }),
            6,
            1,
        );
        (
            row_of(&frame, 0, 3),
            ink(&frame, 0, 0).bg,
            ink(&frame, 1, 0).bg,
        )
    };
    assert_eq!(
        filled(false),
        (
            vec![Glyph::Blank, Glyph::Blank, wide("文")],
            Some(color("#0000ff")),
            None
        )
    );
    assert_eq!(
        filled(true),
        (
            vec![Glyph::Blank, Glyph::Blank, wide("文")],
            None,
            Some(color("#0000ff"))
        )
    );
}

#[test]
fn a_later_child_hides_an_earlier_line() {
    let description = json!({ "type": "layer", "children": [
        { "type": "box", "children": [] },
        { "type": "col", "children": [text("note"), { "type": "rule" }] },
    ] });
    let frame = frame(&description, 20, 3);
    assert_eq!(
        frame.text(),
        [
            format!("note{}┐", "─".repeat(15)),
            "─".repeat(20),
            format!("└{}┘", "─".repeat(18)),
        ]
    );
    assert_eq!(
        frame.lines(),
        [
            frame_line(
                rect(0, 0, 20, 3),
                Corners::SQUARE,
                vec![rect(4, 0, 16, 1), rect(0, 2, 20, 1)]
            ),
            Line {
                stroke: Stroke::Across,
                rect: rect(0, 1, 20, 1),
                colour: chrome(),
                corners: Corners::SQUARE,
                shown: vec![rect(0, 1, 20, 1)],
            },
        ]
    );
}

#[test]
fn containers_stretch_across_their_parent() {
    let description = json!({ "type": "col", "children": [
        { "type": "text", "text": "0123456789", "bg": "#111111" },
        { "type": "box", "children": [text("abcde")] },
    ] });
    let frame = frame(&description, 40, 10);
    assert_eq!(ink(&frame, 9, 0).bg, Some(color("#111111")));
    assert_eq!(ink(&frame, 10, 0).bg, None);
    assert_eq!(frame.text()[1], format!("┌{}┐", "─".repeat(38)));
    assert_eq!(frame.lines()[0].rect, rect(0, 1, 40, 3));
}

#[test]
fn an_explicit_size_wins_over_grow_the_stretch_and_a_layer() {
    let sized = json!({ "type": "box", "width": 3, "height": 2, "grow": true, "children": [] });
    let placed = |container: &str| {
        let frame = frame(
            &json!({ "type": container, "children": [sized.clone()] }),
            10,
            5,
        );
        frame
            .lines()
            .last()
            .map(|line| line.rect)
            .expect("the sized box is drawn")
    };
    assert_eq!(placed("row"), rect(0, 0, 3, 2));
    assert_eq!(placed("col"), rect(0, 0, 3, 2));
    assert_eq!(placed("layer"), rect(0, 0, 3, 2));
    assert_eq!(placed("box"), rect(1, 1, 3, 2));
}

#[test]
fn a_line_glyph_is_recorded_apart_from_the_character() {
    let description =
        json!({ "type": "col", "children": [text("─│"), { "type": "box", "children": [] }] });
    let frame = frame(&description, 4, 3);
    assert_eq!(glyph(&frame, 0, 0), narrow("─"));
    assert_eq!(glyph(&frame, 1, 0), narrow("│"));
    assert_eq!(glyph(&frame, 0, 1), drawn('┌'));
    assert_eq!(glyph(&frame, 1, 1), drawn('─'));
    assert_eq!(frame.text(), ["─│", "┌──┐", "└──┘"]);
}

#[test]
fn a_frame_is_drawn_on_the_box_background_and_rounds_with_it() {
    let description = json!({ "type": "row", "children": [
        { "type": "box", "bg": "#303030", "round": true, "children": [text("a")] },
    ] });
    let frame = frame(&description, 6, 3);
    assert_eq!(
        frame.areas(),
        [Area {
            rect: rect(0, 0, 3, 3),
            colour: color("#303030"),
            corners: Corners::ROUND,
        }]
    );
    assert_eq!(
        ink(&frame, 0, 0),
        THEME.paint(Variable::Chrome, Some(color("#303030")))
    );
    assert_eq!(frame.lines()[0].corners, Corners::ROUND);
    assert_eq!(frame.text(), ["╭─╮", "│a│", "╰─╯"]);
}

#[test]
fn a_rounded_background_one_row_tall_is_rounded_at_every_corner() {
    let description = json!({ "type": "col", "children": [
        { "type": "text", "text": "pill", "bg": "#404040", "round": true },
        { "type": "text", "text": "square", "variable": "cursor", "round": false },
    ] });
    let frame = frame(&description, 8, 2);
    assert_eq!(
        frame.areas(),
        [
            Area {
                rect: rect(0, 0, 4, 1),
                colour: color("#404040"),
                corners: Corners::ROUND,
            },
            Area {
                rect: rect(0, 1, 6, 1),
                colour: THEME.foreground,
                corners: Corners::SQUARE,
            },
        ]
    );
}

#[test]
fn a_container_edge_cuts_rounding_square_and_an_outline_runs_along_it() {
    let below = json!({ "type": "col", "height": 2, "children": [
        { "type": "box", "round": true, "bg": "#505050", "outline": true, "children": [text("a"), text("b")] },
    ] });
    let frame = frame(&below, 10, 5);
    let top = rounded(&[Corner::TopLeft, Corner::TopRight]);
    assert_eq!(
        frame.areas(),
        [Area {
            rect: rect(0, 0, 10, 2),
            colour: color("#505050"),
            corners: top,
        }]
    );
    assert_eq!(frame.lines()[0].corners, top);
    assert_eq!(frame.lines()[0].rect, rect(0, 0, 10, 4));
    assert_eq!(
        frame.edges(),
        [Edge {
            rect: rect(0, 0, 10, 2),
            colour: THEME.paint(Variable::Chrome, Some(color("#505050"))).fg,
            corners: top,
            shown: vec![rect(0, 0, 10, 2)],
        }]
    );
    let beside = json!({ "type": "row", "width": 5, "children": [
        { "type": "text", "text": "abcdefgh", "bg": "#606060", "round": true },
    ] });
    assert_eq!(
        self::frame(&beside, 10, 1).areas()[0].corners,
        rounded(&[Corner::TopLeft, Corner::BottomLeft])
    );
}

#[test]
fn shapes_take_the_colours_their_nodes_resolve() {
    let description = json!({ "type": "col", "bg": "#0a0a0a", "children": [
        { "type": "rule", "fg": "#ff0000" },
        { "type": "rule", "variable": "danger" },
        { "type": "box", "fg": "#00ff00", "children": [] },
        { "type": "text", "text": "o", "outline": "#0000ff" },
        { "type": "text", "text": "c", "outline": true },
    ] });
    let frame = frame(&description, 6, 6);
    let colours: Vec<Color> = frame.lines().iter().map(|line| line.colour).collect();
    assert_eq!(
        colours,
        [
            color("#ff0000"),
            THEME.paint(Variable::Danger, None).fg,
            color("#00ff00")
        ]
    );
    let edges: Vec<Color> = frame.edges().iter().map(|edge| edge.colour).collect();
    assert_eq!(
        edges,
        [
            color("#0000ff"),
            THEME.paint(Variable::Chrome, Some(color("#0a0a0a"))).fg
        ]
    );
}

#[test]
fn a_later_background_hides_an_earlier_background_line_and_outline() {
    let description = json!({ "type": "layer", "children": [
        { "type": "box", "bg": "#101010", "outline": true, "children": [] },
        { "type": "row", "bg": "#202020", "height": 1, "children": [] },
    ] });
    let frame = frame(&description, 10, 3);
    assert_eq!(
        frame.areas(),
        [
            Area {
                rect: rect(0, 0, 10, 3),
                colour: color("#101010"),
                corners: Corners::SQUARE,
            },
            Area {
                rect: rect(0, 0, 10, 1),
                colour: color("#202020"),
                corners: Corners::SQUARE,
            },
        ]
    );
    let hidden = vec![rect(0, 1, 1, 1), rect(9, 1, 1, 1), rect(0, 2, 10, 1)];
    assert_eq!(frame.lines()[0].shown, hidden);
    assert_eq!(frame.edges()[0].shown, hidden);
    assert_eq!(frame.text(), ["", "│        │", "└────────┘"]);
}

#[test]
fn later_text_frames_and_images_leave_an_outline_shown() {
    let description = json!({ "type": "layer", "children": [
        { "type": "col", "outline": true, "children": [] },
        text("hi"),
        { "type": "box", "width": 3, "height": 2, "children": [] },
        { "type": "image", "src": "a.png", "width": 2, "height": 2 },
    ] });
    let frame = frame(&description, 10, 3);
    assert_eq!(
        frame.edges()[0].shown,
        [
            rect(0, 0, 10, 1),
            rect(0, 1, 1, 1),
            rect(9, 1, 1, 1),
            rect(0, 2, 10, 1)
        ]
    );
}

#[test]
fn an_image_stays_drawn_over_earlier_and_later_cells_which_keep_their_content() {
    let description = json!({ "type": "layer", "children": [
        { "type": "image", "src": "a.png", "width": 3, "height": 2 },
        { "type": "box", "children": [] },
        text("abc"),
        { "type": "image", "src": "b.png", "width": 2, "height": 1 },
    ] });
    let frame = frame(&description, 10, 3);
    assert_eq!(frame.text(), ["abc──────┐", "│        │", "└────────┘"]);
    let sources: Vec<Source> = frame
        .images()
        .iter()
        .map(|placement| placement.source.clone())
        .collect();
    assert_eq!(
        sources,
        [
            Source::Asset(String::from("a.png")),
            Source::Asset(String::from("b.png"))
        ]
    );
}

fn spun(glyph: char) -> Glyph {
    Glyph::Drawn(Ornament::Spinner(glyph))
}

#[test]
fn a_spinner_is_one_cell_the_host_draws_in_the_node_s_style() {
    let description = json!({ "type": "row", "bg": "#202020", "children": [
        text("a"),
        { "type": "spinner", "fg": "#00ff00", "bold": true },
        text("◐"),
        { "type": "spinner", "width": 3, "outline": "#ff0000" },
        text("b"),
    ] });
    let frame = frame(&description, 10, 2);
    assert_eq!(frame.text(), ["a◐◐◐  b", ""]);
    assert_eq!(
        row_of(&frame, 0, 7),
        [
            narrow("a"),
            spun('◐'),
            narrow("◐"),
            spun('◐'),
            Glyph::Blank,
            Glyph::Blank,
            narrow("b"),
        ]
    );
    assert_eq!(
        ink(&frame, 1, 0),
        Ink {
            fg: color("#00ff00"),
            bg: Some(color("#202020")),
            bold: true,
        }
    );
    assert_eq!(ink(&frame, 2, 0).bg, Some(color("#202020")));
    assert_eq!(frame.areas().len(), 1);
    assert_eq!(frame.shapes()[1], "outline 3,0 3x1 ff0000 shown 3,0 3x1");
    assert!(frame.spins());
}

#[test]
fn a_spinner_cut_off_or_painted_over_is_not_on_screen() {
    for description in [
        json!({ "type": "col", "height": 1, "children": [text("a"), { "type": "spinner" }] }),
        json!({ "type": "row", "children": [text("abcd"), { "type": "spinner" }] }),
        json!({ "type": "row", "children": [{ "type": "spinner", "width": 0 }] }),
        json!({ "type": "layer", "children": [{ "type": "spinner" }, text("x")] }),
        json!({ "type": "layer", "children": [{ "type": "spinner" }, { "type": "row", "bg": "#000000", "children": [] }] }),
    ] {
        let frame = frame(&description, 4, 2);
        assert!(!frame.spins(), "{description}");
        assert!(!frame.text().concat().contains('◐'), "{description}");
    }
    let over = frame(
        &json!({ "type": "layer", "children": [text("xyz"), { "type": "spinner" }] }),
        4,
        2,
    );
    assert_eq!(over.text(), ["◐yz", ""]);
    assert!(over.spins());
}

#[test]
fn nothing_is_drawn_for_a_node_cut_off_whole() {
    let description = json!({ "type": "col", "height": 1, "children": [
        text("a"),
        { "type": "box", "bg": "#707070", "outline": true, "children": [{ "type": "rule" }] },
    ] });
    let frame = frame(&description, 4, 3);
    assert_eq!(frame.text(), ["a", "", ""]);
    assert_eq!(frame.areas(), []);
    assert_eq!(frame.lines(), []);
    assert_eq!(frame.edges(), []);
}

struct Cursor;

impl Nodes for Cursor {
    fn measure(&self, _: &Interactive) -> (u32, u32) {
        (4, 1)
    }

    fn draw(&self, _: &Interactive, _: u32, _: u32) -> Drawing {
        Drawing {
            rows: vec![vec![
                Run {
                    text: String::from("a"),
                    variable: Variable::Content,
                },
                Run {
                    text: String::from("bcd"),
                    variable: Variable::Cursor,
                },
            ]],
        }
    }
}

fn composed(description: &Value, size: Size, cover: Option<&Drawing>) -> Frame {
    let root = validate(description, &["probe"])
        .expect("the description is valid")
        .root;
    compose(&root, size, &THEME, &Cursor, &Proportions::default(), cover)
}

#[test]
fn a_drawn_run_with_a_background_of_its_own_paints_it() {
    let description = json!({ "type": "row", "children": [{ "type": "probe", "id": "p" }] });
    let frame = composed(
        &description,
        Size {
            columns: 3,
            rows: 1,
        },
        None,
    );
    assert_eq!(frame.text(), ["abc"]);
    assert_eq!(
        frame.areas(),
        [Area {
            rect: rect(1, 0, 2, 1),
            colour: THEME.foreground,
            corners: Corners::SQUARE,
        }]
    );
    assert_eq!(ink(&frame, 1, 0), THEME.paint(Variable::Cursor, None));
}

#[test]
fn a_background_of_its_own_in_the_colour_beneath_still_clears_and_hides() {
    let description = json!({ "type": "layer", "bg": "#d4d4d4", "children": [
        { "type": "box", "outline": true, "children": [{ "type": "rule" }] },
        text("ab"),
        { "type": "col", "variable": "cursor", "height": 2, "children": [] },
    ] });
    let frame = frame(&description, 10, 3);
    assert_eq!(frame.text(), ["", "", "└────────┘"]);
    assert_eq!(
        frame.areas(),
        [
            Area {
                rect: rect(0, 0, 10, 3),
                colour: THEME.foreground,
                corners: Corners::SQUARE,
            },
            Area {
                rect: rect(0, 0, 10, 2),
                colour: THEME.foreground,
                corners: Corners::SQUARE,
            },
        ]
    );
    assert_eq!(
        frame.lines(),
        [Line {
            colour: THEME.background,
            ..frame_line(rect(0, 0, 10, 3), Corners::SQUARE, vec![rect(0, 2, 10, 1)])
        }]
    );
    assert_eq!(frame.edges()[0].shown, [rect(0, 2, 10, 1)]);
}

#[test]
fn an_explicit_background_in_the_colour_beneath_still_clears_and_hides() {
    let description = json!({ "type": "layer", "bg": "#303030", "children": [
        { "type": "box", "outline": true, "children": [] },
        { "type": "row", "bg": "#303030", "height": 1, "children": [] },
    ] });
    let frame = frame(&description, 10, 3);
    assert_eq!(frame.text(), ["", "│        │", "└────────┘"]);
    assert_eq!(frame.areas().len(), 2);
    let hidden = vec![rect(0, 1, 1, 1), rect(9, 1, 1, 1), rect(0, 2, 10, 1)];
    assert_eq!(frame.edges()[0].shown, hidden);
}

#[test]
fn a_drawn_run_with_a_background_in_the_colour_beneath_still_hides_an_outline() {
    let description = json!({ "type": "layer", "bg": "#d4d4d4", "children": [
        { "type": "col", "outline": true, "children": [text("uvwxyz")] },
        { "type": "grid", "rows": [[{ "text": "a" }, { "text": "bcd", "variable": "cursor" }]] },
    ] });
    let frame = frame(&description, 10, 2);
    assert_eq!(frame.text(), ["a  bcd", ""]);
    assert_eq!(
        frame.areas()[1],
        Area {
            rect: rect(3, 0, 3, 1),
            colour: THEME.foreground,
            corners: Corners::SQUARE,
        }
    );
    assert_eq!(
        frame.edges()[0].shown,
        [rect(0, 0, 3, 1), rect(6, 0, 4, 1), rect(0, 1, 10, 1)]
    );
}

fn image(width: u32, height: u32) -> Value {
    json!({ "type": "image", "src": "a.png", "width": width, "height": height })
}

fn panel(place: Rect, children: &[Value]) -> Value {
    json!({ "type": "row", "children": [
        { "type": "text", "text": "", "width": place.x },
        { "type": "col", "children": [
            { "type": "text", "text": "", "height": place.y },
            {
                "type": "layer", "bg": "#205020", "children": children,
                "width": place.width, "height": place.height,
            },
        ] },
    ] })
}

fn layered(children: &[Value]) -> Frame {
    frame(&json!({ "type": "layer", "children": children }), 12, 6)
}

fn shown(frame: &Frame) -> Vec<Vec<Rect>> {
    frame
        .images()
        .iter()
        .map(|placement| placement.shown.clone())
        .collect()
}

#[test]
fn a_later_background_hides_every_image_drawn_before_it_and_none_drawn_after_it() {
    let frame = layered(&[
        image(6, 3),
        image(4, 2),
        panel(rect(0, 0, 8, 5), &[image(3, 2)]),
        image(2, 1),
    ]);
    assert_eq!(
        shown(&frame),
        [
            vec![],
            vec![],
            vec![rect(0, 0, 3, 2)],
            vec![rect(0, 0, 2, 1)],
        ]
    );
    assert_eq!(
        frame.placements(),
        [
            "a.png 0,0 6x3 visible 0,0 6x3 shown nowhere settled",
            "a.png 0,0 4x2 visible 0,0 4x2 shown nowhere settled",
            "a.png 0,0 3x2 visible 0,0 3x2 settled",
            "a.png 0,0 2x1 visible 0,0 2x1 settled",
        ]
    );
}

#[test]
fn a_hidden_image_is_requested_as_one_that_is_shown() {
    let request = |frame: &Frame| {
        frame
            .images()
            .iter()
            .map(|placement| requested(placement, 8.0, 20.0, 1.0))
            .collect::<Vec<_>>()
    };
    let hidden = layered(&[image(6, 3), panel(rect(0, 0, 8, 5), &[])]);
    assert_eq!(shown(&hidden), [[]]);
    assert_eq!(request(&hidden), request(&layered(&[image(6, 3)])));
    assert_eq!(request(&hidden).len(), 1);
}

#[test]
fn a_later_background_cuts_an_image_only_where_it_covers_it() {
    for (place, left) in [
        (rect(0, 0, 2, 2), vec![rect(2, 0, 4, 2), rect(0, 2, 6, 2)]),
        (
            rect(2, 1, 2, 2),
            vec![
                rect(0, 0, 6, 1),
                rect(0, 1, 2, 2),
                rect(4, 1, 2, 2),
                rect(0, 3, 6, 1),
            ],
        ),
        (rect(4, 0, 8, 6), vec![rect(0, 0, 4, 4)]),
        (rect(6, 0, 2, 4), vec![rect(0, 0, 6, 4)]),
    ] {
        let frame = layered(&[image(6, 4), panel(place, &[])]);
        assert_eq!(frame.areas()[0].rect, place);
        assert_eq!(shown(&frame), [left], "{place}");
        assert_eq!(frame.images()[0].visible, rect(0, 0, 6, 4), "{place}");
    }
    let holed = layered(&[image(6, 4), panel(rect(4, 0, 8, 1), &[])]);
    assert_eq!(
        holed.placements(),
        ["a.png 0,0 6x4 visible 0,0 6x4 shown 0,0 4x1; 0,1 6x3 settled"]
    );
}

#[test]
fn an_image_a_container_cuts_off_is_cut_again_by_a_later_background() {
    let frame = layered(&[
        json!({ "type": "col", "width": 5, "height": 3, "children": [image(8, 4)] }),
        panel(rect(3, 0, 9, 1), &[]),
    ]);
    assert_eq!(frame.images()[0].visible, rect(0, 0, 5, 3));
    assert_eq!(shown(&frame), [[rect(0, 0, 3, 1), rect(0, 1, 5, 2)]]);
}

#[test]
fn many_small_backgrounds_leave_an_image_between_them() {
    let mut children = vec![image(4, 3)];
    for (x, y) in [(1, 0), (3, 0), (0, 1), (2, 1), (1, 2), (3, 2)] {
        children.push(panel(rect(x, y, 1, 1), &[]));
    }
    assert_eq!(
        shown(&layered(&children)),
        [[
            rect(0, 0, 1, 1),
            rect(2, 0, 1, 1),
            rect(1, 1, 1, 1),
            rect(3, 1, 1, 1),
            rect(0, 2, 1, 1),
            rect(2, 2, 1, 1),
        ]]
    );
}

#[test]
fn what_paints_no_background_leaves_an_image_whole() {
    let frame = layered(&[
        image(6, 3),
        text("over"),
        json!({ "type": "box", "outline": true, "children": [{ "type": "rule" }] }),
    ]);
    assert_eq!(shown(&frame), [[rect(0, 0, 6, 3)]]);
}

#[test]
fn an_image_is_drawn_over_the_background_of_its_own_container() {
    let frame = layered(&[json!({ "type": "col", "bg": "#205020", "children": [
        { "type": "row", "bg": "#502020", "children": [image(6, 3)] },
        { "type": "row", "bg": "#202050", "children": [text("below")] },
    ] })]);
    assert_eq!(shown(&frame), [[rect(0, 0, 6, 3)]]);
}

#[test]
fn a_drawn_run_with_a_background_of_its_own_hides_an_image_beneath_it() {
    let frame = layered(&[
        image(6, 2),
        json!({ "type": "grid", "rows": [
            [{ "text": "a" }, { "text": "bcd", "variable": "cursor" }],
        ] }),
    ]);
    assert_eq!(frame.text()[0], "a  bcd");
    assert_eq!(shown(&frame), [[rect(0, 0, 3, 1), rect(0, 1, 6, 1)]]);
}

#[test]
fn a_spinner_turns_over_an_image_only_where_a_background_hides_the_image() {
    let spinner = json!({ "type": "spinner" });
    let above = layered(&[
        image(6, 2),
        panel(rect(1, 0, 2, 1), std::slice::from_ref(&spinner)),
    ]);
    assert!(above.spins());
    let beneath = layered(&[
        panel(rect(1, 0, 2, 1), std::slice::from_ref(&spinner)),
        image(6, 2),
    ]);
    assert!(!beneath.spins());
    let beside = layered(&[image(6, 2), spinner, panel(rect(1, 0, 2, 1), &[])]);
    assert!(!beside.spins());
}

fn dialog(rows: &[&str]) -> Drawing {
    Drawing {
        rows: rows
            .iter()
            .map(|text| {
                vec![Run {
                    text: (*text).to_owned(),
                    variable: Variable::Content,
                }]
            })
            .collect(),
    }
}

#[test]
fn a_dialog_hides_an_image_and_an_outline_beneath_it() {
    let description = json!({ "type": "layer", "children": [
        { "type": "col", "outline": true, "bg": "#121212", "children": [] },
        { "type": "image", "src": "a.png", "width": 6, "height": 3 },
    ] });
    let frame = composed(
        &description,
        Size {
            columns: 10,
            rows: 3,
        },
        Some(&dialog(&["xx", "xx"])),
    );
    assert_eq!(
        frame.edges()[0].shown,
        [rect(2, 0, 8, 1), rect(9, 1, 1, 1), rect(0, 2, 10, 1)]
    );
    assert_eq!(shown(&frame), [[rect(2, 0, 4, 2), rect(0, 2, 6, 1)]]);
    assert_eq!(
        frame.areas()[1],
        Area {
            rect: rect(0, 0, 2, 2),
            colour: THEME.background,
            corners: Corners::SQUARE,
        }
    );
    assert_eq!(ink(&frame, 0, 0).bg, None);
    assert_eq!(ink(&frame, 2, 0).bg, Some(color("#121212")));
}

#[test]
fn a_dialog_clears_a_wide_character_it_draws_over() {
    let description = json!({ "type": "col", "children": [text("a中b"), text("中")] });
    let frame = composed(
        &description,
        Size {
            columns: 5,
            rows: 2,
        },
        Some(&dialog(&["xy", "z"])),
    );
    assert_eq!(frame.text(), ["xy b", "z"]);
    assert_eq!(row_of(&frame, 1, 2), [narrow("z"), Glyph::Blank]);
}

#[test]
fn the_shapes_of_a_frame_are_listed_for_comparison() {
    let description = json!({ "type": "layer", "children": [
        { "type": "box", "round": true, "bg": "#010203", "outline": "#0a0b0c", "children": [] },
        { "type": "rule" },
        { "type": "row", "children": [{ "type": "rule", "vertical": true }] },
    ] });
    assert_eq!(
        frame(&description, 6, 3).shapes(),
        [
            "background 0,0 6x3 010203 top-left top-right bottom-right bottom-left",
            "frame 0,0 6x3 8a8a8a top-left top-right bottom-right bottom-left shown 1,0 5x1; 1,2 5x1",
            "rule across 0,1 6x1 8a8a8a shown 1,1 5x1",
            "rule down 0,0 1x3 8a8a8a shown 0,0 1x3",
            "outline 0,0 6x3 0a0b0c top-left top-right bottom-right bottom-left shown 0,0 6x1; 0,1 1x1; 5,1 1x1; 0,2 6x1",
        ]
    );
}
