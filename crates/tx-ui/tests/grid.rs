use serde_json::{Value, json};
use tx_ui::{Frame, Size, Theme, Variable, layout, validate};

fn frame(description: &Value, columns: u16, rows: u16) -> Frame {
    let description = validate(description, &[]).expect("the description is valid");
    layout(&description.root, Size { columns, rows }, &Theme::DEFAULT)
}

fn drawn(description: &Value, columns: u16, rows: u16) -> Vec<String> {
    frame(description, columns, rows).text()
}

fn six() -> Value {
    json!({ "type": "grid", "layout": "flow", "rows": [["one"], ["two"], ["three"], ["four"], ["five"], ["six"]] })
}

#[test]
fn a_grid_node_draws_the_lines_its_content_lays_out_to() {
    let table = json!({
        "type": "col",
        "children": [
            { "type": "grid", "headers": ["host", "state"], "rows": [["alpha", "up"], ["b", { "text": "down", "variable": "danger" }]], "summary": "2 hosts" },
            { "type": "text", "text": "after" },
        ],
    });
    assert_eq!(
        drawn(&table, 30, 6),
        [
            "host   state",
            "alpha  up",
            "b      down",
            "",
            "2 hosts",
            "after"
        ]
    );
    let frame = frame(&table, 30, 6);
    let cell = |column, row| frame.cell(column, row).map(|cell| cell.ink);
    assert_eq!(
        cell(0, 0),
        Some(Theme::DEFAULT.paint(Variable::Strong, None))
    );
    assert_eq!(
        cell(7, 2),
        Some(Theme::DEFAULT.paint(Variable::Danger, None))
    );
    assert_eq!(
        cell(0, 4),
        Some(Theme::DEFAULT.paint(Variable::Muted, None))
    );
    assert_eq!(
        cell(0, 1),
        Some(Theme::DEFAULT.paint(Variable::Content, None))
    );
}

#[test]
fn a_flow_follows_the_width_it_is_given() {
    assert_eq!(
        drawn(&six(), 12, 4),
        ["one    four", "two    five", "three  six", ""]
    );
    assert_eq!(
        drawn(&six(), 19, 3),
        ["one    three  five", "two    four   six", ""]
    );
    let boxed = json!({ "type": "col", "children": [{ "type": "box", "title": "t", "children": [six()] }, { "type": "text", "text": "below" }] });
    assert_eq!(
        drawn(&boxed, 14, 6),
        [
            "┌─t──────────┐",
            "│one    four │",
            "│two    five │",
            "│three  six  │",
            "└────────────┘",
            "below"
        ]
    );
    let mut sized = six_members();
    sized.insert(String::from("width"), json!(12));
    let declared = json!({ "type": "col", "children": [sized] });
    assert_eq!(
        drawn(&declared, 40, 3),
        ["one    four", "two    five", "three  six"]
    );
}

fn six_members() -> serde_json::Map<String, Value> {
    six().as_object().cloned().unwrap_or_default()
}

#[test]
fn a_flow_in_a_row_takes_the_width_its_siblings_leave() {
    let row = json!({ "type": "row", "gap": 1, "children": [{ "type": "text", "text": "list:" }, six(), { "type": "text", "text": "|" }] });
    assert_eq!(
        drawn(&row, 27, 3),
        ["list: one    three  five  |", "      two    four   six", ""]
    );
    let shared = json!({ "type": "row", "children": [six(), six()] });
    assert_eq!(drawn(&shared, 24, 3)[0], "one    four one    four");
}

#[test]
fn a_table_wider_than_its_space_is_cut_off_and_never_reflowed() {
    let wide = json!({ "type": "grid", "rows": [["alpha", "a cell far too wide"], ["b", "c"]] });
    assert_eq!(drawn(&wide, 12, 3), ["alpha  a cel", "b      c", ""]);
    assert_eq!(drawn(&wide, 30, 1), ["alpha  a cell far too wide"]);
}

#[test]
fn a_grid_with_nothing_to_draw_occupies_no_lines() {
    let empty = json!({ "type": "col", "children": [
        { "type": "grid", "rows": [] },
        { "type": "text", "text": "next" },
        { "type": "grid", "rows": [], "empty": "Nothing to show." },
    ] });
    assert_eq!(drawn(&empty, 20, 3), ["next", "Nothing to show.", ""]);
}

#[test]
fn an_invalid_grid_is_refused_whole_with_its_path() {
    let refused = validate(
        &json!({ "type": "col", "children": [{ "type": "grid", "rows": [["a", 2]] }] }),
        &[],
    )
    .expect_err("the grid is invalid");
    assert_eq!(
        refused.to_string(),
        "the plugin described an invalid screen: root.children[0] has an invalid grid: grid.rows[0][1] is a number, not a string or a cell"
    );
}

#[test]
fn a_flow_nested_in_a_row_takes_the_width_its_siblings_leave_at_any_depth() {
    let beside = |inner: Value| json!({ "type": "row", "gap": 1, "children": [{ "type": "text", "text": "list:" }, inner, { "type": "text", "text": "|" }] });
    let expected = [
        "list: one    four  |",
        "      two    five",
        "      three  six",
    ];
    for inner in [
        json!({ "type": "col", "children": [six()] }),
        json!({ "type": "col", "children": [{ "type": "row", "children": [six()] }] }),
        json!({ "type": "col", "children": [{ "type": "col", "children": [six()] }] }),
    ] {
        let drawn = drawn(&beside(inner.clone()), 24, 4);
        assert_eq!(drawn[..3], expected, "{inner}");
    }
    assert_eq!(
        drawn(
            &beside(json!({ "type": "box", "children": [six()] })),
            24,
            5
        ),
        [
            "list: ┌────────────┐ |",
            "      │one    four │",
            "      │two    five │",
            "      │three  six  │",
            "      └────────────┘",
        ]
    );
}

#[test]
fn a_growing_flow_is_measured_at_the_width_it_is_drawn_at() {
    let mut growing = six_members();
    growing.insert(String::from("grow"), json!(true));
    let nested = json!({ "type": "col", "children": [
        { "type": "row", "children": [{ "type": "text", "text": "ab", "grow": true }, growing.clone()] },
        { "type": "text", "text": "below" },
    ] });
    assert_eq!(
        drawn(&nested, 20, 8),
        [
            "ab        one",
            "          two",
            "          three",
            "          four",
            "          five",
            "          six",
            "below",
            ""
        ]
    );
    let fixed = json!({ "type": "col", "children": [
        { "type": "row", "width": 16, "children": [{ "type": "text", "text": "ab" }, growing.clone()] },
        { "type": "text", "text": "below" },
    ] });
    let expected = [
        "abone    four",
        "  two    five",
        "  three  six",
        "below",
        "",
    ];
    assert_eq!(drawn(&fixed, 30, 5), expected);
    let deeper = json!({ "type": "col", "children": [
        { "type": "row", "width": 16, "children": [
            { "type": "text", "text": "ab" },
            { "type": "row", "grow": true, "children": [growing] },
        ] },
        { "type": "text", "text": "below" },
    ] });
    assert_eq!(drawn(&deeper, 30, 5), expected);
}

#[test]
fn a_summary_or_empty_message_wider_than_a_flow_is_cut_off_and_never_widens_its_plan() {
    let mut summarised = six_members();
    summarised.insert(
        String::from("summary"),
        json!("six items in a list longer than any width here"),
    );
    let summarised = Value::Object(summarised);
    let expected = [
        "one    four",
        "two    five",
        "three  six",
        "",
        "six items in",
    ];
    for nested in [
        json!({ "type": "col", "children": [summarised.clone()] }),
        json!({ "type": "row", "children": [summarised.clone()] }),
        json!({ "type": "col", "children": [{ "type": "row", "children": [summarised.clone()] }] }),
    ] {
        let wide = json!({ "type": "row", "width": 12, "children": [nested.clone()] });
        assert_eq!(drawn(&wide, 30, 6)[..5], expected, "{nested}");
    }
    let boxed = json!({ "type": "row", "width": 14, "children": [{ "type": "box", "children": [summarised.clone()] }] });
    assert_eq!(
        drawn(&boxed, 30, 7),
        [
            "┌────────────┐",
            "│one    four │",
            "│two    five │",
            "│three  six  │",
            "│            │",
            "│six items in│",
            "└────────────┘",
        ]
    );
    let beside = json!({ "type": "row", "gap": 1, "children": [
        { "type": "text", "text": "list:" },
        { "type": "col", "children": [summarised] },
    ] });
    assert_eq!(
        drawn(&beside, 18, 6)[..5],
        [
            "list: one    four",
            "      two    five",
            "      three  six",
            "",
            "      six items in",
        ]
    );
    let empty = json!({ "type": "row", "width": 6, "children": [{ "type": "col", "children": [
        { "type": "grid", "layout": "flow", "rows": [], "empty": "nothing to show", "summary": "0 items here" },
        { "type": "text", "text": "below" },
    ] }] });
    assert_eq!(drawn(&empty, 30, 5), ["nothin", "", "0 item", "below", ""]);
}
