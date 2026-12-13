use serde_json::{Value, json};
use tx_ui::{
    CHROME, Cell, Color, Frame, Glyph, Placement, Rect, Size, Source, Style, layout, validate,
};

fn frame(description: &Value, columns: u16, rows: u16) -> Frame {
    let description = validate(description, &["probe"]).expect("the description is valid");
    layout(&description.root, Size { columns, rows })
}

fn drawn(description: &Value, columns: u16, rows: u16) -> Vec<String> {
    frame(description, columns, rows).text()
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn style(frame: &Frame, column: u16, row: u16) -> Style {
    frame
        .cell(column, row)
        .map(|cell| cell.style.clone())
        .expect("the cell is on screen")
}

fn color(text: &str) -> Option<Color> {
    Color::parse(text)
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
    assert_eq!(style(&frame, 3, 0).bg, color("#101010"));
    assert_eq!(style(&frame, 3, 1).bg, None);
    let sized = json!({ "type": "text", "text": "abcdef", "width": 2, "bg": "#202020" });
    let frame = self::frame(&sized, 4, 1);
    assert_eq!(frame.text(), ["ab"]);
    assert_eq!(style(&frame, 1, 0).bg, color("#202020"));
    assert_eq!(style(&frame, 2, 0).bg, None);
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
        ["┌─tasks─┐", "│one    │", "│two    │", "└───────┘", ""]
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
    assert_eq!(drawn(&clipped, 6, 3), ["┌─t─┐", "", ""]);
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
    assert_eq!(
        style(&frame, 0, 0),
        Style {
            variable: Some(String::from("muted")),
            fg: color("#111111"),
            bg: None,
            bold: Some(true),
        }
    );
    assert_eq!(
        style(&frame, 0, 1),
        Style {
            variable: Some(String::from("danger")),
            fg: color("#222222"),
            bg: None,
            bold: Some(false),
        }
    );
    let row = Style {
        variable: Some(String::from("muted")),
        fg: color("#111111"),
        bg: color("#333333"),
        bold: Some(true),
    };
    assert_eq!(style(&frame, 0, 2), row);
    assert_eq!(style(&frame, 2, 2), row);
    assert_eq!(style(&frame, 3, 2), Style::default());
}

#[test]
fn a_box_frame_is_chrome_unless_the_box_sets_its_own() {
    let plain = json!({
        "type": "row",
        "bg": "#010101",
        "fg": "#020202",
        "children": [
            { "type": "box", "title": "t", "children": [text("x")] },
            { "type": "box", "variable": "danger", "fg": "#030303", "bold": true, "children": [text("y")] },
        ],
    });
    let frame = frame(&plain, 10, 3);
    let chrome = Style {
        variable: Some(CHROME.to_owned()),
        fg: None,
        bg: color("#010101"),
        bold: None,
    };
    assert_eq!(style(&frame, 0, 0), chrome);
    assert_eq!(style(&frame, 2, 0), chrome);
    assert_eq!(
        style(&frame, 1, 1),
        Style {
            variable: None,
            fg: color("#020202"),
            bg: color("#010101"),
            bold: None,
        }
    );
    assert_eq!(
        style(&frame, 5, 0),
        Style {
            variable: Some(String::from("danger")),
            fg: color("#030303"),
            bg: color("#010101"),
            bold: Some(true),
        }
    );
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
            style: Style::default(),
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
            "┌─left─┐ ┌─right─┐",
            "│1     │ │3      │",
            "│2     │ └───────┘",
            "└──────┘",
            "status"
        ]
    );
}
