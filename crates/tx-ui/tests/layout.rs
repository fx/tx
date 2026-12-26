use serde_json::{Value, json};
use tx_ui::{
    Cell, Color, Drawing, Frame, Glyph, Ink, Interactive, Nodes, Placement, Proportions, Rect, Run,
    Size, Source, Theme, Variable, compose, layout, validate,
};

const THEME: Theme = Theme::DEFAULT;

fn frame(description: &Value, columns: u16, rows: u16) -> Frame {
    let description = validate(description, &["probe"]).expect("the description is valid");
    layout(&description.root, Size { columns, rows }, &THEME)
}

fn drawn(description: &Value, columns: u16, rows: u16) -> Vec<String> {
    frame(description, columns, rows).text()
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn ink(frame: &Frame, column: u16, row: u16) -> Ink {
    frame
        .cell(column, row)
        .map(|cell| cell.ink)
        .expect("the cell is on screen")
}

fn color(text: &str) -> Color {
    Color::parse(text).expect("the colour is #rrggbb")
}

fn paint(variable: Variable, beneath: Option<Color>) -> Ink {
    THEME.paint(variable, beneath)
}

#[test]
fn text_draws_line_by_line_and_is_cut_off_at_the_edge() {
    assert_eq!(
        drawn(&text("hello\nworld, wide\n!"), 8, 2),
        ["hello", "world, w"]
    );
    assert_eq!(drawn(&text("a\n"), 3, 3), ["a", "", ""]);
}

#[test]
fn a_two_cell_cluster_that_does_not_fit_is_not_drawn() {
    let frame = frame(&text("ab中"), 3, 1);
    assert_eq!(frame.text(), ["ab"]);
    assert_eq!(
        frame.cell(2, 0).map(|cell| &cell.glyph),
        Some(&Glyph::Blank)
    );
    let fits = self::frame(&text("a中b\u{301}\u{200b}"), 5, 1);
    assert_eq!(fits.text(), ["a中b\u{301}"]);
    assert_eq!(
        fits.rows().next().map(|row| row
            .iter()
            .map(|cell| cell.glyph.clone())
            .collect::<Vec<_>>()),
        Some(vec![
            Glyph::Narrow(String::from("a")),
            Glyph::Wide(String::from("中")),
            Glyph::Covered,
            Glyph::Narrow(String::from("b\u{301}")),
            Glyph::Blank,
        ])
    );
}

#[test]
fn rows_and_cols_place_their_children_with_gaps() {
    let description = json!({
        "type": "col",
        "gap": 1,
        "children": [
            { "type": "row", "gap": 2, "children": [text("a"), text("bb"), text("c")] },
            { "type": "row", "children": [text("x"), text("y")] },
        ],
    });
    assert_eq!(drawn(&description, 10, 4), ["a  bb  c", "", "xy", ""]);
}

#[test]
fn growing_children_share_the_space_left_and_the_remainder_goes_first_to_last() {
    let description = json!({
        "type": "row",
        "children": [
            { "type": "text", "text": "[", "width": 1 },
            { "type": "text", "text": "aaaaaaaa", "grow": true },
            { "type": "text", "text": "bbbbbbbb", "grow": true },
            { "type": "text", "text": "cccccccc", "grow": true },
            text("]"),
        ],
    });
    assert_eq!(drawn(&description, 13, 1), ["[aaaabbbbccc]"]);
    assert_eq!(drawn(&description, 10, 1), ["[aaabbbcc]"]);
    assert_eq!(drawn(&description, 1, 1), ["["]);
    let column = json!({
        "type": "col",
        "children": [text("top"), { "type": "text", "text": "x\ny", "grow": true }, text("end")],
    });
    assert_eq!(drawn(&column, 4, 6), ["top", "x", "y", "", "", "end"]);
}

#[test]
fn a_fixed_size_wins_over_grow_and_over_the_content() {
    let description = json!({
        "type": "row",
        "children": [
            { "type": "text", "text": "abcdef", "width": 3, "grow": true },
            { "type": "text", "text": "x", "grow": true },
            { "type": "text", "text": "one\ntwo", "height": 1 },
        ],
    });
    assert_eq!(drawn(&description, 10, 2), ["abcx   one", ""]);
}

#[test]
fn a_fixed_size_is_cut_off_by_a_parent_with_less_and_pushes_nothing() {
    let description = json!({
        "type": "row",
        "width": 5,
        "children": [
            { "type": "text", "text": "0123456789", "width": 10 },
            text("hidden"),
        ],
    });
    assert_eq!(drawn(&description, 20, 1), ["01234"]);
    let column = json!({
        "type": "col",
        "children": [
            { "type": "box", "width": 4, "height": 5, "children": [text("inside")] },
            text("below"),
        ],
    });
    assert_eq!(
        drawn(&column, 8, 7),
        ["┌──┐", "│in│", "│  │", "│  │", "└──┘", "below", ""]
    );
}

#[test]
fn the_root_is_given_the_whole_space_or_its_own_size() {
    let growing = json!({ "type": "row", "children": [{ "type": "text", "text": "", "grow": true, "bg": "#101010" }] });
    let frame = frame(&growing, 4, 2);
    assert_eq!(ink(&frame, 3, 0).bg, Some(color("#101010")));
    assert_eq!(ink(&frame, 3, 1).bg, None);
    let sized = json!({ "type": "text", "text": "abcdef", "width": 2, "bg": "#202020" });
    let frame = self::frame(&sized, 4, 1);
    assert_eq!(frame.text(), ["ab"]);
    assert_eq!(ink(&frame, 1, 0).bg, Some(color("#202020")));
    assert_eq!(ink(&frame, 2, 0).bg, None);
}

#[test]
fn boxes_frame_their_children_and_set_the_title_into_the_top_edge() {
    let description = json!({
        "type": "box",
        "title": "tasks",
        "children": [text("one"), text("two")],
    });
    assert_eq!(
        drawn(&description, 12, 5),
        [
            "┌─tasks────┐",
            "│one       │",
            "│two       │",
            "│          │",
            "└──────────┘"
        ]
    );
    let natural = json!({ "type": "row", "children": [description] });
    assert_eq!(
        drawn(&natural, 12, 5),
        [
            "┌─tasks─┐",
            "│one    │",
            "│two    │",
            "│       │",
            "└───────┘"
        ]
    );
    let narrow = json!({ "type": "box", "title": "a long title", "width": 8, "children": [] });
    assert_eq!(drawn(&narrow, 12, 3), ["┌─a lo─┐", "│      │", "└──────┘"]);
    let wide = json!({ "type": "box", "title": "中文字", "width": 7, "children": [] });
    assert_eq!(drawn(&wide, 12, 2), ["┌─中──┐", "└─────┘"]);
}

#[test]
fn degenerate_boxes_draw_what_fits() {
    let sized = |width: u32, height: u32| {
        drawn(
            &json!({ "type": "box", "title": "t", "width": width, "height": height, "children": [text("x")] }),
            4,
            3,
        )
    };
    assert_eq!(sized(0, 3), ["", "", ""]);
    assert_eq!(sized(1, 3), ["┌", "│", "└"]);
    assert_eq!(sized(3, 1), ["┌─┐", "", ""]);
    assert_eq!(sized(2, 2), ["┌┐", "└┘", ""]);
    assert_eq!(sized(3, 0), ["", "", ""]);
    let clipped = json!({ "type": "col", "height": 1, "children": [{ "type": "box", "title": "t", "children": [text("x")] }] });
    assert_eq!(drawn(&clipped, 6, 3), ["┌─t──┐", "", ""]);
}

#[test]
fn a_container_style_is_the_default_for_its_children() {
    let description = json!({
        "type": "col",
        "fg": "#111111",
        "bold": true,
        "variable": "muted",
        "children": [
            text("a"),
            { "type": "text", "text": "b", "fg": "#222222", "bold": false, "variable": "danger" },
            { "type": "row", "bg": "#333333", "width": 3, "children": [text("c")] },
        ],
    });
    let frame = frame(&description, 4, 3);
    let column = Ink {
        fg: color("#111111"),
        bg: None,
        bold: true,
    };
    assert_eq!(ink(&frame, 0, 0), column);
    assert_eq!(
        ink(&frame, 0, 1),
        Ink {
            fg: color("#222222"),
            bg: None,
            bold: false,
        }
    );
    let row = Ink {
        bg: Some(color("#333333")),
        ..column
    };
    assert_eq!(ink(&frame, 0, 2), row);
    assert_eq!(ink(&frame, 2, 2), row);
    assert_eq!(ink(&frame, 3, 2), THEME.canvas());
}

#[test]
fn a_node_without_a_style_is_drawn_as_content_on_the_canvas() {
    let frame = frame(&text("a"), 2, 2);
    assert_eq!(ink(&frame, 0, 0), paint(Variable::Content, None));
    assert_eq!(ink(&frame, 1, 1), THEME.canvas());
    assert_eq!(
        THEME.canvas(),
        Ink {
            fg: THEME.foreground,
            bg: None,
            bold: false,
        }
    );
}

#[test]
fn a_variable_is_drawn_as_the_theme_resolves_it() {
    for variable in Variable::ALL {
        let description = json!({ "type": "text", "text": "x", "variable": variable.name() });
        assert_eq!(
            ink(&frame(&description, 1, 1), 0, 0),
            paint(variable, None),
            "{}",
            variable.name()
        );
    }
}

#[test]
fn a_variable_this_release_does_not_define_is_drawn_as_content() {
    let description = json!({
        "type": "col",
        "variable": "strong",
        "children": [{ "type": "text", "text": "x", "variable": "sparkle" }],
    });
    assert_eq!(
        ink(&frame(&description, 1, 1), 0, 0),
        paint(Variable::Content, None)
    );
}

#[test]
fn explicit_members_on_a_node_take_precedence_over_its_variable() {
    let description = json!({
        "type": "text",
        "text": "x",
        "variable": "cursor",
        "fg": "#010101",
        "bold": true,
    });
    assert_eq!(
        ink(&frame(&description, 1, 1), 0, 0),
        Ink {
            fg: color("#010101"),
            bg: paint(Variable::Cursor, None).bg,
            bold: true,
        }
    );
    let background = json!({ "type": "text", "text": "x", "variable": "cursor", "bg": "#020202" });
    assert_eq!(
        ink(&frame(&background, 1, 1), 0, 0),
        Ink {
            bg: Some(color("#020202")),
            ..paint(Variable::Cursor, None)
        }
    );
}

#[test]
fn a_node_variable_takes_precedence_over_its_container_style() {
    let description = json!({
        "type": "col",
        "fg": "#010101",
        "bold": true,
        "bg": "#020202",
        "children": [
            { "type": "text", "text": "x", "variable": "muted" },
            { "type": "text", "text": "y", "variable": "cursor" },
        ],
    });
    let frame = frame(&description, 1, 2);
    assert_eq!(
        ink(&frame, 0, 0),
        paint(Variable::Muted, Some(color("#020202")))
    );
    assert_eq!(
        ink(&frame, 0, 1),
        Ink {
            fg: color("#020202"),
            bg: Some(THEME.foreground),
            bold: false,
        }
    );
}

#[test]
fn an_inverted_container_fills_the_cells_it_has() {
    let description = json!({
        "type": "col",
        "children": [
            { "type": "row", "width": 4, "variable": "cursor", "children": [text("ab")] },
            text("c"),
        ],
    });
    let frame = frame(&description, 5, 2);
    let bar = paint(Variable::Cursor, None);
    assert_eq!(ink(&frame, 0, 0), bar);
    assert_eq!(ink(&frame, 3, 0), bar);
    assert_eq!(
        frame.cell(3, 0).map(|cell| &cell.glyph),
        Some(&Glyph::Blank)
    );
    assert_eq!(ink(&frame, 4, 0), THEME.canvas());
    assert_eq!(ink(&frame, 0, 1), paint(Variable::Content, None));
}

#[test]
fn state_on_a_cursor_row_is_drawn_in_the_background_colour() {
    let description = json!({
        "type": "row",
        "variable": "cursor",
        "children": [
            { "type": "text", "text": "a", "variable": "danger" },
            { "type": "rule", "vertical": true, "variable": "danger" },
            { "type": "box", "variable": "danger", "children": [text("b")] },
            { "type": "spinner", "variable": "danger" },
            { "type": "grid", "rows": [[{ "text": "c", "variable": "danger" }]] },
            { "type": "text", "text": "d", "variable": "danger", "bg": "#000000" },
        ],
    });
    let frame = frame(&description, 8, 3);
    assert_eq!(frame.text(), ["a│┌─┐◐cd", " ││b│", " │└─┘"]);
    let bar = paint(Variable::Cursor, None);
    for column in 0..7 {
        assert_eq!(ink(&frame, column, 0), bar, "column {column}");
    }
    assert_eq!(ink(&frame, 3, 1), bar);
    assert!(
        frame
            .lines()
            .iter()
            .all(|line| line.colour == THEME.background)
    );
    assert_eq!(
        ink(&frame, 7, 0),
        paint(Variable::Danger, Some(color("#000000")))
    );
}

#[test]
fn a_box_frame_is_chrome_unless_the_box_sets_its_own() {
    let plain = json!({
        "type": "row",
        "bg": "#010101",
        "fg": "#020202",
        "bold": true,
        "children": [
            { "type": "box", "title": "t", "children": [text("x")] },
            { "type": "box", "variable": "danger", "fg": "#030303", "children": [text("y")] },
        ],
    });
    let frame = frame(&plain, 10, 3);
    let chrome = paint(Variable::Chrome, Some(color("#010101")));
    assert_eq!(ink(&frame, 0, 0), chrome);
    assert_eq!(ink(&frame, 2, 0), chrome);
    assert_eq!(
        ink(&frame, 1, 1),
        Ink {
            fg: color("#020202"),
            bg: Some(color("#010101")),
            bold: true,
        }
    );
    let danger = Ink {
        fg: color("#030303"),
        ..paint(Variable::Danger, Some(color("#010101")))
    };
    assert_eq!(ink(&frame, 5, 0), danger);
    assert_eq!(ink(&frame, 6, 1), danger);
}

#[test]
fn images_occupy_their_declared_cells_and_record_what_is_visible() {
    let description = json!({
        "type": "col",
        "children": [
            text("top"),
            {
                "type": "row",
                "gap": 1,
                "children": [
                    { "type": "image", "svg": "<svg/>", "width": 4, "height": 3 },
                    { "type": "image", "src": "a.png", "width": 4, "height": 2 },
                    { "type": "image", "src": "hidden.png", "width": 2, "height": 2 },
                ],
            },
            text("bottom"),
        ],
    });
    let frame = frame(&description, 8, 3);
    assert_eq!(frame.text(), ["top", "", ""]);
    assert_eq!(
        frame.images(),
        [
            Placement {
                source: Source::Svg(String::from("<svg/>")),
                area: Rect {
                    x: 0,
                    y: 1,
                    width: 4,
                    height: 3
                },
                visible: Rect {
                    x: 0,
                    y: 1,
                    width: 4,
                    height: 2
                },
                sized: true,
            },
            Placement {
                source: Source::Asset(String::from("a.png")),
                area: Rect {
                    x: 5,
                    y: 1,
                    width: 4,
                    height: 2
                },
                visible: Rect {
                    x: 5,
                    y: 1,
                    width: 3,
                    height: 2
                },
                sized: true,
            },
        ]
    );
    let below = json!({ "type": "col", "children": [
        { "type": "text", "text": "", "height": 3 },
        { "type": "image", "src": "a.png", "width": 2, "height": 2 },
    ] });
    assert_eq!(self::frame(&below, 4, 3).images(), []);
}

#[test]
fn interactive_nodes_take_their_space_and_draw_nothing_of_their_own() {
    let description = json!({
        "type": "row",
        "children": [
            text("a"),
            { "type": "probe", "id": "p", "width": 3 },
            { "type": "probe", "id": "q" },
            text("b"),
        ],
    });
    assert_eq!(drawn(&description, 8, 1), ["a   b"]);
}

#[test]
fn the_frame_reports_its_size_and_cells() {
    let frame = frame(&text("ab\ncd"), 3, 2);
    assert_eq!(
        frame.size(),
        Size {
            columns: 3,
            rows: 2
        }
    );
    assert_eq!(
        frame.cell(1, 1),
        Some(&Cell {
            glyph: Glyph::Narrow(String::from("d")),
            ink: THEME.canvas(),
        })
    );
    assert_eq!(frame.cell(3, 0), None);
    assert_eq!(frame.cell(0, 2), None);
    assert_eq!(frame.rows().count(), 2);
    let empty = self::frame(&text("ab"), 0, 0);
    assert_eq!(empty.rows().count(), 0);
    assert_eq!(empty.text(), Vec::<String>::new());
    let flat = self::frame(&text("ab"), 0, 2);
    assert_eq!(flat.text(), ["", ""]);
}

#[test]
fn the_size_is_given_to_the_plugin_as_columns_and_rows() {
    assert_eq!(
        Size {
            columns: 80,
            rows: 24
        }
        .to_value(),
        json!({ "columns": 80, "rows": 24 })
    );
}

#[test]
fn the_same_description_and_size_lay_out_the_same() {
    let description = json!({
        "type": "col",
        "children": [
            { "type": "row", "gap": 1, "children": [
                { "type": "box", "title": "left", "children": [text("1"), text("2")] },
                { "type": "box", "title": "right", "grow": true, "children": [text("3")] },
            ] },
            { "type": "text", "text": "status", "grow": true },
        ],
    });
    assert_eq!(frame(&description, 80, 24), frame(&description, 80, 24));
    assert_eq!(
        drawn(&description, 20, 5),
        [
            "┌─left─┐ ┌─right───┐",
            "│1     │ │3        │",
            "│2     │ │         │",
            "└──────┘ └─────────┘",
            "status"
        ]
    );
}

#[test]
fn the_inks_of_a_frame_are_listed_row_by_row_in_runs() {
    let frame = frame(
        &json!({ "type": "col", "children": [
            { "type": "row", "children": [
                { "type": "text", "text": "ab", "variable": "strong" },
                { "type": "text", "text": "cd", "variable": "muted" },
            ] },
            { "type": "text", "text": "cursor", "variable": "cursor", "grow": true },
        ] }),
        6,
        3,
    );
    assert_eq!(
        frame.inks(),
        [
            "0-1 d4d4d4/- bold 2-3 8a8a8a/- 4-5 d4d4d4/-",
            "0-5 121212/d4d4d4",
            "0-5 121212/d4d4d4",
        ]
    );
}

struct Plain;

impl Nodes for Plain {
    fn measure(&self, _: &Interactive) -> (u32, u32) {
        (0, 0)
    }

    fn draw(&self, _: &Interactive, _: u32, _: u32) -> Drawing {
        Drawing::default()
    }
}

fn under_cover(image: Rect) -> Frame {
    let description = json!({
        "type": "col",
        "children": [{
            "type": "row",
            "children": [
                { "type": "text", "text": "", "width": image.x },
                { "type": "image", "src": "a.png", "width": image.width, "height": image.height },
            ],
            "height": image.height,
        }],
    });
    let shifted = json!({ "type": "col", "children": [
        { "type": "text", "text": "", "height": image.y },
        description,
    ]});
    let root = validate(&shifted, &[])
        .expect("the description is valid")
        .root;
    let cover = Drawing {
        rows: ["┌──┐", "│ab│", "└──┘"]
            .into_iter()
            .map(|text| {
                vec![Run {
                    text: String::from(text),
                    variable: Variable::Chrome,
                }]
            })
            .collect(),
    };
    compose(
        &root,
        Size {
            columns: 10,
            rows: 5,
        },
        &THEME,
        &Plain,
        &Proportions::default(),
        Some(&cover),
    )
}

fn placed(area: Rect, visible: &[Rect]) -> Vec<Placement> {
    visible
        .iter()
        .map(|visible| Placement {
            source: Source::Asset(String::from("a.png")),
            area,
            visible: *visible,
            sized: true,
        })
        .collect()
}

fn rect(x: u32, y: u32, width: u32, height: u32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn a_dialog_hides_the_parts_of_images_it_draws_over() {
    let drawn = ["┌──┐", "│ab│", "└──┘", "", ""];
    let entirely = under_cover(rect(1, 0, 2, 3));
    assert_eq!(entirely.text(), drawn);
    assert_eq!(entirely.images(), []);
    let area = rect(2, 1, 5, 3);
    let partly = under_cover(area);
    assert_eq!(partly.text(), drawn);
    assert_eq!(
        partly.images(),
        placed(area, &[rect(4, 1, 3, 2), rect(2, 3, 5, 1)])
    );
    let beside = rect(5, 0, 3, 4);
    let clear = under_cover(beside);
    assert_eq!(clear.text(), drawn);
    assert_eq!(clear.images(), placed(beside, &[beside]));
}
