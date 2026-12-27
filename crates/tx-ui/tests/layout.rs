use serde_json::{Value, json};
use tx_ui::{
    Cell, Color, Drawing, Frame, Glyph, Hue, Ink, Interactive, Nodes, Placement, Proportions, Rect,
    Run, Size, Source, Theme, Variable, compose, layout, validate,
};

const THEME: Theme = Theme::DEFAULT;

fn frame(description: &Value, columns: u16, rows: u16) -> Frame {
    themed(description, columns, rows, &THEME)
}

fn themed(description: &Value, columns: u16, rows: u16, theme: &Theme) -> Frame {
    let description = validate(description, &["probe"]).expect("the description is valid");
    layout(&description.root, Size { columns, rows }, theme)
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

fn bar_colour() -> String {
    format!("#{:06x}", THEME.foreground.rgb())
}

fn paint(variable: Variable, beneath: Option<Color>) -> Ink {
    THEME.paint(variable, beneath)
}

const COLOURS: [(&str, Color); 10] = [
    ("chrome", THEME.dim),
    ("content", THEME.foreground),
    ("cursor", THEME.foreground),
    ("marker", THEME.dim),
    ("muted", THEME.dim),
    ("strong", THEME.foreground),
    ("positive", THEME.hues.green),
    ("caution", THEME.hues.yellow),
    ("danger", THEME.hues.red),
    ("sparkle", THEME.foreground),
];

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
            fg: THEME.foreground,
            bg: Some(color("#020202")),
            bold: false,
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
            fg: THEME.background,
            bg: Some(THEME.foreground),
            bold: false,
        }
    );
}

fn placeholders(frame: &Frame) -> Vec<Color> {
    frame
        .images()
        .iter()
        .map(|placement| placement.placeholder)
        .collect()
}

fn image() -> Value {
    json!({ "type": "image", "src": "a.png", "width": 4, "height": 2 })
}

#[test]
fn a_placeholder_is_muted_on_the_nearest_background() {
    let bar = bar_colour();
    for (description, colour) in [
        (image(), THEME.dim),
        (
            json!({ "type": "row", "bg": "#202020", "children": [image()] }),
            THEME.dim,
        ),
        (
            json!({ "type": "row", "variable": "cursor", "children": [image()] }),
            THEME.background,
        ),
        (
            json!({ "type": "row", "bg": bar, "fg": "#010101", "children": [image()] }),
            THEME.background,
        ),
        (
            json!({ "type": "row", "variable": "cursor", "children": [
                { "type": "col", "bg": "#202020", "children": [image()] },
            ] }),
            THEME.dim,
        ),
    ] {
        let drawn = placeholders(&frame(&description, 6, 2));
        assert_eq!(drawn, [colour], "{description}");
    }
}

#[test]
fn a_placeholder_keeps_its_colour_in_the_parts_a_dialog_leaves() {
    let description = json!({ "type": "row", "variable": "cursor", "children": [image()] });
    let root = validate(&description, &[])
        .expect("the description is valid")
        .root;
    let frame = compose(
        &root,
        Size {
            columns: 4,
            rows: 2,
        },
        &THEME,
        &Plain,
        &Proportions::default(),
        Some(&danger_run()),
    );
    let shown = frame.images().iter().map(|placement| &placement.shown);
    assert_eq!(
        shown.collect::<Vec<_>>(),
        [&[rect(1, 0, 3, 1), rect(0, 1, 4, 1)]]
    );
    assert_eq!(placeholders(&frame), [THEME.background]);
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
fn every_variable_on_a_cursor_row_is_drawn_in_the_background_colour() {
    for (name, colour) in COLOURS {
        let description = json!({
            "type": "row",
            "variable": "cursor",
            "children": [
                { "type": "text", "text": "a", "variable": name },
                { "type": "rule", "vertical": true, "variable": name },
                { "type": "box", "title": "t", "outline": true, "variable": name, "children": [text("b")] },
                { "type": "spinner", "variable": name },
                { "type": "grid", "rows": [[{ "text": "c", "variable": name }]] },
                { "type": "row", "variable": name, "children": [
                    text("d"),
                    { "type": "text", "text": "e", "bg": "#202020" },
                ] },
                { "type": "text", "text": "f", "variable": name, "bg": "#202020" },
            ],
        });
        let frame = frame(&description, 12, 3);
        assert_eq!(frame.text(), ["a│┌─t─┐◐cdef", " ││b  │", " │└───┘"]);
        let bar = Ink {
            bold: name == "strong",
            ..THEME.paint(Variable::Cursor, None)
        };
        for column in 0..10 {
            assert_eq!(ink(&frame, column, 0), bar, "{name}, column {column}");
        }
        assert_eq!(ink(&frame, 3, 1), bar, "{name}");
        let lines = frame.lines().iter().map(|line| line.colour);
        let edges = frame.edges().iter().map(|edge| edge.colour);
        assert!(
            lines.chain(edges).all(|drawn| drawn == THEME.background),
            "{name}"
        );
        let own = Ink {
            fg: colour,
            bg: Some(color("#202020")),
            ..bar
        };
        assert_eq!(ink(&frame, 11, 0), own, "{name}");
        assert_eq!(ink(&frame, 10, 0), own, "{name}, inherited");
    }
}

#[test]
fn a_node_with_the_colour_of_the_bar_is_dark_outside_a_cursor_row() {
    let bar = bar_colour();
    let plain = json!({ "type": "text", "text": "a", "bg": bar });
    for (name, _) in COLOURS {
        let description = json!({ "type": "row", "children": [
            plain,
            { "type": "text", "text": "b", "variable": name, "bg": bar },
            { "type": "row", "variable": name, "children": [plain] },
        ] });
        let frame = frame(&description, 3, 1);
        for column in 0..3 {
            let drawn = ink(&frame, column, 0);
            assert_eq!(drawn.fg, THEME.background, "{name}, column {column}");
            assert_eq!(drawn.bg, Some(THEME.foreground), "{name}, column {column}");
        }
    }
}

#[test]
fn an_inherited_cursor_is_dark_on_every_background_in_the_colour_of_the_bar() {
    let bar = bar_colour();
    let description = json!({ "type": "row", "variable": "cursor", "children": [
        { "type": "col", "variable": "cursor", "bg": "#202020", "children": [
            { "type": "text", "text": "a", "bg": bar },
            text("b"),
        ] },
    ] });
    let frame = frame(&description, 1, 2);
    let drawn = [ink(&frame, 0, 0), ink(&frame, 0, 1)];
    assert_eq!(
        drawn.map(|ink| (ink.fg, ink.bg)),
        [
            (THEME.background, Some(THEME.foreground)),
            (THEME.foreground, Some(color("#202020"))),
        ]
    );
}

#[test]
fn a_background_of_its_own_on_the_bar_takes_the_colour_that_reads_better_on_it() {
    for (own, fg) in [
        ("#202020", THEME.foreground),
        ("#166534", THEME.foreground),
        ("#c0c0c0", THEME.background),
    ] {
        let description = json!({ "type": "row", "children": [
            { "type": "row", "variable": "cursor", "children": [
                { "type": "text", "text": "a", "bg": own },
                { "type": "text", "text": "b", "variable": "cursor", "bg": own },
                { "type": "col", "bg": own, "children": [text("c")] },
            ] },
            { "type": "text", "text": "d", "variable": "cursor", "bg": own },
            { "type": "row", "variable": "cursor", "bg": own, "children": [text("e")] },
        ] });
        let frame = frame(&description, 5, 1);
        assert_eq!(frame.text(), ["abcde"]);
        for column in 0..5 {
            assert_eq!(
                ink(&frame, column, 0),
                Ink {
                    fg,
                    bg: Some(color(own)),
                    bold: false,
                },
                "{own}, column {column}"
            );
        }
    }
}

#[test]
fn an_explicit_foreground_on_the_bar_is_drawn_as_given_on_every_background() {
    for own in ["#202020", "#c0c0c0"] {
        let description = json!({ "type": "row", "children": [
            { "type": "row", "variable": "cursor", "children": [
                { "type": "text", "text": "a", "bg": own, "fg": "#303030" },
            ] },
            { "type": "row", "variable": "cursor", "fg": "#303030", "children": [
                { "type": "text", "text": "b", "bg": own },
            ] },
            { "type": "text", "text": "c", "variable": "cursor", "bg": own, "fg": "#303030" },
        ] });
        let frame = frame(&description, 3, 1);
        for column in 0..3 {
            let drawn = ink(&frame, column, 0);
            assert_eq!(drawn.fg, color("#303030"), "{own}, column {column}");
            assert_eq!(drawn.bg, Some(color(own)), "{own}, column {column}");
        }
    }
}

#[test]
fn a_cursor_row_is_dark_over_any_background() {
    for beneath in ["#c0c0c0", "#202020"] {
        let description = json!({ "type": "col", "bg": beneath, "children": [
            { "type": "row", "variable": "cursor", "children": [
                text("a"),
                { "type": "text", "text": "b", "variable": "cursor" },
            ] },
        ] });
        let frame = frame(&description, 2, 1);
        let bar = paint(Variable::Cursor, None);
        assert_eq!(ink(&frame, 0, 0), bar, "{beneath}");
        assert_eq!(ink(&frame, 1, 0), bar, "{beneath}, nested");
    }
}

#[test]
fn an_inherited_hue_follows_the_nearest_background() {
    let bar = bar_colour();
    let children = json!([
        text("a"),
        { "type": "text", "text": "b", "bg": "#121212" },
        { "type": "spinner", "bg": "#121212" },
        { "type": "row", "bg": "#202020", "children": [
            text("c"),
            { "type": "text", "text": "d", "bg": bar },
        ] },
        { "type": "row", "bg": bar, "children": [
            text("e"),
            { "type": "text", "text": "f", "bg": "#121212" },
        ] },
        { "type": "layer", "children": [{ "type": "text", "text": "g", "bg": "#121212" }] },
    ]);
    let container = json!({ "type": "row", "variable": "danger", "children": children });
    let on_bar = json!({ "type": "row", "variable": "cursor", "children": [container.clone()] });
    let red = THEME.hues.red;
    let dark = THEME.background;
    for (description, first) in [(on_bar, dark), (container, red)] {
        let frame = frame(&description, 8, 1);
        assert_eq!(frame.text(), ["ab◐cdefg"]);
        let colours = (0..8)
            .map(|column| ink(&frame, column, 0).fg)
            .collect::<Vec<_>>();
        assert_eq!(colours, [first, red, red, red, dark, dark, red, red]);
    }
}

#[test]
fn a_box_passes_its_hue_to_its_contents() {
    let description = json!({
        "type": "box",
        "variable": "danger",
        "bg": bar_colour(),
        "children": [{ "type": "box", "bg": "#121212", "children": [text("a")] }],
    });
    let frame = frame(&description, 5, 5);
    assert_eq!(ink(&frame, 0, 0).fg, THEME.background);
    assert_eq!(ink(&frame, 1, 1).fg, THEME.dim);
    assert_eq!(ink(&frame, 2, 2).fg, THEME.hues.red);
}

#[test]
fn an_explicit_foreground_ends_an_inherited_hue() {
    let bar = bar_colour();
    let description = json!({
        "type": "row",
        "variable": "danger",
        "children": [
            { "type": "text", "text": "a", "fg": "#010101", "bg": bar },
            { "type": "text", "text": "b", "variable": "danger", "fg": "#010101", "bg": bar },
            { "type": "row", "fg": "#010101", "children": [
                text("c"),
                { "type": "text", "text": "d", "bg": bar },
                { "type": "text", "text": "e", "variable": "danger" },
            ] },
            { "type": "row", "variable": "danger", "fg": "#010101", "children": [
                { "type": "text", "text": "f", "bg": bar },
            ] },
        ],
    });
    let frame = frame(&description, 6, 1);
    for column in [0, 1, 2, 3, 5] {
        assert_eq!(ink(&frame, column, 0).fg, color("#010101"), "{column}");
    }
    assert_eq!(ink(&frame, 4, 0).fg, THEME.hues.red);
}

#[test]
fn a_nested_variable_replaces_an_inherited_hue() {
    let bar = bar_colour();
    let description = json!({
        "type": "row",
        "variable": "danger",
        "children": [
            { "type": "row", "variable": "caution", "children": [
                text("a"),
                { "type": "text", "text": "b", "bg": bar },
            ] },
            { "type": "row", "variable": "muted", "children": [
                text("c"),
                { "type": "text", "text": "d", "bg": bar },
            ] },
            { "type": "text", "text": "e", "variable": "content", "bg": bar },
        ],
    });
    let frame = frame(&description, 5, 1);
    let colours = (0..5)
        .map(|column| ink(&frame, column, 0).fg)
        .collect::<Vec<_>>();
    assert_eq!(
        colours,
        [
            THEME.hues.yellow,
            THEME.background,
            THEME.dim,
            THEME.background,
            THEME.background,
        ]
    );
}

#[test]
fn an_inverted_hue_fills_its_background_on_a_cursor_row_too() {
    let mut theme = THEME;
    theme.variables.danger.inverse = true;
    let description = json!({
        "type": "row",
        "variable": "cursor",
        "children": [
            { "type": "row", "variable": "danger", "children": [
                text("a"),
                { "type": "text", "text": "b", "bg": "#121212" },
            ] },
            { "type": "box", "variable": "danger", "children": [text("c")] },
        ],
    });
    let frame = themed(&description, 5, 3, &theme);
    let inverted = Ink {
        fg: theme.background,
        bg: Some(theme.hues.red),
        bold: false,
    };
    assert_eq!(ink(&frame, 0, 0), inverted);
    assert_eq!(ink(&frame, 1, 0).fg, theme.hues.red);
    assert_eq!(ink(&frame, 2, 0), inverted);
    assert_eq!(ink(&frame, 3, 1), inverted);
}

#[test]
fn a_hue_on_the_canvas_passes_to_the_whole_screen() {
    let mut theme = THEME;
    theme.variables.content.hue = Some(Hue::Red);
    let description = json!({ "type": "row", "children": [
        text("a"),
        { "type": "text", "text": "b", "bg": bar_colour() },
    ] });
    let frame = themed(&description, 2, 1, &theme);
    assert_eq!(ink(&frame, 0, 0).fg, theme.hues.red);
    assert_eq!(ink(&frame, 1, 0).fg, theme.background);
}

#[test]
fn a_hue_on_chrome_is_drawn_for_the_background_it_is_on() {
    let mut theme = THEME;
    theme.variables.chrome.hue = Some(Hue::Blue);
    for (variable, colour) in [("cursor", theme.background), ("content", theme.hues.blue)] {
        let description = json!({ "type": "row", "variable": variable, "children": [
            { "type": "box", "title": "t", "outline": true, "children": [] },
            { "type": "rule", "vertical": true },
        ] });
        let frame = themed(&description, 6, 2, &theme);
        assert_eq!(frame.text(), ["┌─t─┐│", "└───┘│"]);
        for column in 0..6 {
            assert_eq!(ink(&frame, column, 0).fg, colour, "{variable} {column}");
        }
        let lines = frame.lines().iter().map(|line| line.colour);
        assert_eq!(lines.collect::<Vec<_>>(), [colour, colour]);
        let edges = frame.edges().iter().map(|edge| edge.colour);
        assert_eq!(edges.collect::<Vec<_>>(), [colour]);
    }
}

#[test]
fn the_bar_is_the_colour_the_theme_gives_the_cursor() {
    let mut theme = THEME;
    theme.variables.cursor.hue = Some(Hue::Cyan);
    let description = json!({ "type": "row", "variable": "cursor", "children": [
        { "type": "text", "text": "a", "variable": "danger" },
        { "type": "text", "text": "b", "variable": "danger", "bg": bar_colour() },
    ] });
    let frame = themed(&description, 2, 1, &theme);
    assert_eq!(ink(&frame, 0, 0).bg, Some(theme.hues.cyan));
    assert_eq!(ink(&frame, 0, 0).fg, theme.background);
    assert_eq!(ink(&frame, 1, 0).fg, theme.hues.red);
}

#[test]
fn a_drawn_run_and_a_cover_are_drawn_for_the_background_they_are_on() {
    let run = |id| json!({ "type": "probe", "id": id });
    let description = json!({ "type": "col", "children": [
        { "type": "row", "variable": "cursor", "children": [text("a"), run("bar")] },
        run("canvas"),
        { "type": "grid", "rows": [[{ "text": "g", "variable": "danger" }]] },
    ] });
    let root = validate(&description, &["probe"])
        .expect("the description is valid")
        .root;
    let size = Size {
        columns: 2,
        rows: 3,
    };
    let cover = danger_run();
    let frame = compose(
        &root,
        size,
        &THEME,
        &Plain,
        &Proportions::default(),
        Some(&cover),
    );
    assert_eq!(frame.text(), ["xx", "x", "g"]);
    let red = THEME.paint(Variable::Danger, None);
    assert_eq!(ink(&frame, 0, 0), red);
    assert_eq!(ink(&frame, 1, 0), THEME.paint(Variable::Cursor, None));
    assert_eq!(ink(&frame, 0, 1), red);
    assert_eq!(ink(&frame, 0, 2), red);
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
                shown: vec![rect(0, 1, 4, 2)],
                sized: true,
                placeholder: THEME.dim,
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
                shown: vec![rect(5, 1, 3, 2)],
                sized: true,
                placeholder: THEME.dim,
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
        (1, 1)
    }

    fn draw(&self, _: &Interactive, _: u32, _: u32) -> Drawing {
        danger_run()
    }
}

fn danger_run() -> Drawing {
    Drawing {
        rows: vec![vec![Run {
            text: String::from("x"),
            variable: Variable::Danger,
        }]],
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

fn placed(area: Rect, shown: &[Rect]) -> [Placement; 1] {
    [Placement {
        source: Source::Asset(String::from("a.png")),
        area,
        visible: area,
        shown: shown.to_vec(),
        sized: true,
        placeholder: THEME.dim,
    }]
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
    let beneath = rect(1, 0, 2, 3);
    let entirely = under_cover(beneath);
    assert_eq!(entirely.text(), drawn);
    assert_eq!(entirely.images(), placed(beneath, &[]));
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
