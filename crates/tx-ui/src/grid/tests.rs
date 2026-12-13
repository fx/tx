use std::{ffi::OsString, time::Duration};

use serde_json::{Value, json};
use tx_plugin::{Terminal, UNDEFINED};

use super::{
    cells::grid,
    driven::{picked, request},
    geometry::{lines, size},
    print::{printed, text},
};
use crate::{
    Appearance, Hue, Run, Theme, Variable,
    dialog::{Act, Dialog, Outcome, request::Choice},
};

fn laid(value: &Value, available: u32) -> Vec<Vec<Run>> {
    lines(&grid(value, "grid").expect("the grid is valid"), available)
}

fn plain(value: &Value, available: u32) -> Vec<String> {
    laid(value, available)
        .iter()
        .map(|line| line.iter().map(|run| run.text.as_str()).collect())
        .collect()
}

fn variables(line: &[Run]) -> Vec<(&str, Variable)> {
    line.iter()
        .map(|run| (run.text.as_str(), run.variable))
        .collect()
}

fn nowhere(_: &str) -> Option<OsString> {
    None
}

const PIPE: Terminal = Terminal {
    stdin: false,
    stdout: false,
    stderr: false,
    columns: None,
};

#[test]
fn aligned_columns_begin_two_cells_after_the_widest_cell() {
    let shown = plain(
        &json!({ "rows": [["alpha", "one"], ["b", "two"], ["charlie-delta", "three"]] }),
        80,
    );
    assert_eq!(
        shown,
        [
            "alpha          one",
            "b              two",
            "charlie-delta  three",
        ]
    );
    for (line, second) in shown.iter().zip(["one", "two", "three"]) {
        assert_eq!(line.get(15..), Some(second), "{line}");
    }
}

#[test]
fn headers_are_strong_count_toward_widths_and_end_alignment_pads_at_the_start() {
    let value = json!({
        "headers": ["name", "count"],
        "rows": [
            ["a", { "text": "7", "align": "end" }],
            [{ "text": "long-name", "variable": "danger" }, { "text": "1234", "align": "end" }],
        ],
    });
    assert_eq!(
        plain(&value, 80),
        ["name       count", "a              7", "long-name   1234"]
    );
    let laid = laid(&value, 80);
    assert_eq!(
        variables(&laid[0]),
        [
            ("name", Variable::Strong),
            ("       ", Variable::Content),
            ("count", Variable::Strong),
        ]
    );
    assert_eq!(
        variables(&laid[2]),
        [
            ("long-name", Variable::Danger),
            ("   ", Variable::Content),
            ("1234", Variable::Content),
        ]
    );
}

#[test]
fn missing_and_empty_cells_show_the_placeholder_and_headers_stay_blank() {
    assert_eq!(
        plain(
            &json!({ "headers": ["a", "", "c", ""], "rows": [["x", ""], ["\u{1b}", "y", "z"]] }),
            80
        ),
        ["a     c", "x  —  —  —", "—  y  z  —"]
    );
}

#[test]
fn the_grid_adds_no_trailing_whitespace_and_keeps_a_cells_own() {
    let shown = plain(
        &json!({ "rows": [["a", "short"], ["b", "much longer"], ["c", "own  "]] }),
        80,
    );
    assert_eq!(shown, ["a  short", "b  much longer", "c  own  "]);
}

#[test]
fn an_empty_grid_shows_its_message_and_no_header_row() {
    let empty = json!({ "headers": ["name"], "rows": [], "empty": "Nothing to show." });
    assert_eq!(plain(&empty, 80), ["Nothing to show."]);
    let summarised = json!({ "headers": ["name"], "rows": [], "empty": "Nothing to show.", "summary": "0 hosts" });
    assert_eq!(plain(&summarised, 80), ["Nothing to show.", "", "0 hosts"]);
    let unworded = json!({ "rows": [], "summary": "0 hosts" });
    assert_eq!(plain(&unworded, 80), ["0 hosts"]);
    assert_eq!(
        variables(&laid(&unworded, 80)[0]),
        [("0 hosts", Variable::Muted)]
    );
    assert_eq!(plain(&json!({ "rows": [] }), 80), Vec::<String>::new());
    assert_eq!(
        plain(&json!({ "rows": [], "empty": "", "summary": "" }), 80),
        ["", "", ""]
    );
    assert_eq!(
        plain(&json!({ "rows": [["a"]], "summary": "1 host" }), 80),
        ["a", "", "1 host"]
    );
}

#[test]
fn wide_characters_are_measured_in_cells() {
    assert_eq!(
        plain(
            &json!({ "rows": [["漢字", "x"], ["ab", "y"], ["🎉", "z"]] }),
            80
        ),
        ["漢字  x", "ab    y", "🎉    z"]
    );
}

#[test]
fn a_flow_reads_down_each_column_before_across() {
    let six = json!({ "layout": "flow", "rows": [["one"], ["two"], ["three"], ["four"], ["five"], ["six"]] });
    assert_eq!(
        plain(&six, 12),
        ["one    four", "two    five", "three  six"]
    );
    assert_eq!(plain(&six, 19), ["one    three  five", "two    four   six"]);
    assert_eq!(plain(&six, 1).len(), 6);
    assert_eq!(plain(&six, 80), ["one    two    three  four   five   six"]);
}

#[test]
fn no_line_of_a_flow_widens_the_width_it_is_measured_or_printed_at() {
    let flow = |summary: &str| json!({ "layout": "flow", "rows": [["one"], ["two"], ["three"], ["four"], ["five"], ["six"]], "summary": summary });
    let measured = |value: &Value, available: u32| {
        size(&grid(value, "grid").expect("the grid is valid"), available)
    };
    let long = flow("six items in a list longer than any width here");
    assert_eq!(measured(&long, 12), (12, 5));
    assert_eq!(measured(&long, 3), (5, 8));
    assert_eq!(measured(&flow("6"), 30), (19, 4));
    assert_eq!(measured(&flow("six items, every one of them"), 30), (28, 4));
    assert_eq!(measured(&long, 30), (30, 4));
    let empty = json!({ "layout": "flow", "rows": [], "empty": "nothing to show", "summary": "0 items here" });
    assert_eq!(measured(&empty, 6), (6, 3));
    assert_eq!(measured(&empty, 80), (15, 3));
    let table = json!({ "rows": [["a"]], "summary": "a summary wider than the space" });
    assert_eq!(measured(&table, 6), (30, 3));
    let narrow = Terminal {
        columns: Some(12),
        ..PIPE
    };
    assert_eq!(
        printed(&long, &narrow, nowhere),
        Ok(String::from(
            "one    four\ntwo    five\nthree  six\n\n\u{1b}[2msix items in a list longer than any width here\u{1b}[0m\n"
        ))
    );
}

#[test]
fn a_flow_flattens_rows_and_ignores_headers_and_alignment_but_keeps_variables() {
    let value = json!({
        "layout": "flow",
        "headers": ["ignored"],
        "rows": [["alpha", { "text": "beta", "align": "end", "variable": "positive" }], [""]],
        "summary": "3 items",
    });
    assert_eq!(plain(&value, 80), ["alpha  beta   —", "", "3 items"]);
    assert_eq!(
        variables(&laid(&value, 80)[0]),
        [
            ("alpha", Variable::Content),
            ("  ", Variable::Content),
            ("beta", Variable::Positive),
            ("   ", Variable::Content),
            ("—", Variable::Content),
        ]
    );
    assert_eq!(
        plain(
            &json!({ "layout": "flow", "rows": [], "empty": "none" }),
            80
        ),
        ["none"]
    );
}

#[test]
fn printed_lines_carry_appearances_as_terminal_attributes() {
    let theme = Theme {
        variables: crate::Variables {
            danger: Appearance {
                hue: Some(Hue::Red),
                ..Appearance::default()
            },
            cursor: Appearance {
                inverse: true,
                hue: Some(Hue::Gray),
                ..Appearance::default()
            },
            ..Theme::DEFAULT.variables
        },
        ..Theme::DEFAULT
    };
    let run = |text: &str, variable| Run {
        text: text.to_owned(),
        variable,
    };
    let line = vec![
        run("head", Variable::Strong),
        run("  ", Variable::Content),
        run("low  ", Variable::Muted),
        run("bad ", Variable::Danger),
        run("bar  ", Variable::Cursor),
        run("   ", Variable::Muted),
        run("", Variable::Strong),
    ];
    assert_eq!(
        text(&[line.clone(), Vec::new()], &theme, true),
        "\u{1b}[1mhead\u{1b}[0m  \u{1b}[2mlow\u{1b}[0m  \u{1b}[31mbad\u{1b}[0m \u{1b}[7;90mbar  \u{1b}[0m   \n\n"
    );
    assert_eq!(
        text(&[line], &theme, false),
        "\u{1b}[1mhead\u{1b}[0m  \u{1b}[2mlow\u{1b}[0m  bad \u{1b}[7mbar  \u{1b}[0m   \n"
    );
    let every: Vec<&str> = Hue::ALL
        .into_iter()
        .map(|hue| {
            let painted = Appearance {
                hue: Some(hue),
                ..Appearance::default()
            };
            let theme = Theme {
                variables: crate::Variables {
                    content: painted,
                    ..Theme::DEFAULT.variables
                },
                ..Theme::DEFAULT
            };
            let output = text(&[vec![run("x", Variable::Content)]], &theme, true);
            match output.as_str() {
                "\u{1b}[30mx\u{1b}[0m\n" => "black",
                "\u{1b}[31mx\u{1b}[0m\n" => "red",
                "\u{1b}[32mx\u{1b}[0m\n" => "green",
                "\u{1b}[33mx\u{1b}[0m\n" => "yellow",
                "\u{1b}[34mx\u{1b}[0m\n" => "blue",
                "\u{1b}[35mx\u{1b}[0m\n" => "magenta",
                "\u{1b}[36mx\u{1b}[0m\n" => "cyan",
                "\u{1b}[37mx\u{1b}[0m\n" => "white",
                "\u{1b}[90mx\u{1b}[0m\n" => "gray",
                _ => "unknown",
            }
        })
        .collect();
    assert_eq!(
        every,
        [
            "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "gray"
        ]
    );
}

#[test]
fn printing_lays_out_against_the_terminal_width_or_eighty() {
    let items: Vec<Value> = (0..30).map(|at| json!([format!("item-{at:02}")])).collect();
    let flow = json!({ "layout": "flow", "rows": items });
    let piped = printed(&flow, &PIPE, nowhere).expect("printable");
    assert_eq!(piped.lines().count(), 4);
    assert_eq!(
        piped.lines().next(),
        Some("item-00  item-04  item-08  item-12  item-16  item-20  item-24  item-28")
    );
    let narrow = Terminal {
        stdout: true,
        columns: Some(20),
        ..PIPE
    };
    assert_eq!(
        printed(&flow, &narrow, nowhere)
            .expect("printable")
            .lines()
            .count(),
        15
    );
    let wide = Terminal {
        columns: Some(80),
        ..narrow
    };
    assert_eq!(printed(&flow, &wide, nowhere), Ok(piped));
}

#[test]
fn the_colour_request_reaches_the_decision_unchanged() {
    let value = json!({ "headers": ["h"], "rows": [["a"]], "colour": false });
    assert_eq!(
        printed(&value, &PIPE, |name| (name == "FORCE_COLOR")
            .then(|| OsString::from("1"))),
        Ok(String::from("\u{1b}[1mh\u{1b}[0m\na\n"))
    );
    assert_eq!(
        printed(&json!({ "rows": [], "colour": "yes" }), &PIPE, nowhere),
        Err(String::from("request.colour is a string, not a boolean"))
    );
    assert_eq!(
        printed(&json!([]), &PIPE, nowhere),
        Err(String::from("request is an array, not an object"))
    );
    assert_eq!(
        printed(&json!({ "rows": 1 }), &PIPE, nowhere),
        Err(String::from("request.rows is a number, not an array"))
    );
}

fn fleet() -> Value {
    json!({
        "message": "Fleet\u{1b}[2J",
        "headers": ["host"],
        "rows": [
            { "cells": ["alpha", "up"], "value": { "id": 1 }, "actions": [
                { "label": "connect", "value": "connect" },
                { "label": "open\u{7} logs", "value": { "logs": true } },
            ] },
            { "cells": [{ "text": "beta", "variable": "danger", "align": "end" }], "value": 2, "actions": [] },
            { "cells": ["gamma", ""] },
            { "cells": ["delta"], "value": 4, "actions": [{ "label": "drain" }] },
        ],
    })
}

fn driven(value: &Value) -> Dialog {
    Dialog::open("grid-select", value, Duration::ZERO).expect("the request is valid")
}

fn acted(dialog: &mut Dialog, acts: &[Act]) -> Option<Outcome> {
    let mut outcome = None;
    for act in acts {
        outcome = dialog.act(act, Duration::ZERO);
    }
    outcome.or_else(|| dialog.tick(Duration::from_secs(1)))
}

#[test]
fn a_driven_grid_is_a_select_of_padded_sanitised_cells() {
    let (mapped, table) = request(&fleet()).expect("the request is valid");
    assert_eq!(mapped.message, "Fleet[2J");
    assert_eq!(mapped.cells, Some(2));
    assert_eq!(mapped.headers, ["host", ""]);
    let rows: Vec<&[String]> = mapped.options.iter().map(Choice::runs).collect();
    assert_eq!(
        rows,
        [
            [String::from("alpha"), String::from("up")],
            [String::from("beta"), String::from("—")],
            [String::from("gamma"), String::from("—")],
            [String::from("delta"), String::from("—")],
        ]
    );
    assert_eq!(
        table,
        [
            json!({ "value": { "id": 1 }, "action": "connect" }),
            json!({ "value": { "id": 1 }, "action": { "logs": true } }),
            json!({ "value": 2 }),
            json!({ UNDEFINED: ["value"] }),
            json!({ "value": 4, UNDEFINED: ["action"] }),
        ]
    );
    let (unheaded, _) =
        request(&json!({ "message": "m", "rows": [{ "cells": ["a"] }] })).expect("valid");
    assert_eq!(unheaded.headers, Vec::<String>::new());
}

#[test]
fn selecting_a_row_reports_its_value_and_acting_reports_both() {
    let mut select = driven(&fleet());
    assert_eq!(
        acted(&mut select, &[Act::Down, Act::Enter]),
        Some(Outcome::Submit(json!({ "value": 2 })))
    );
    let mut act = driven(&fleet());
    assert_eq!(acted(&mut act, &[Act::Enter]), None);
    let shown: Vec<String> = act
        .draw(crate::dialog::Space::NATURAL, look())
        .rows
        .iter()
        .map(|row| row.iter().map(|run| run.text.as_str()).collect())
        .collect();
    assert!(shown[0].contains("Fleet[2J › alpha"), "{shown:?}");
    assert!(
        shown.iter().any(|row| row.contains("open logs")),
        "{shown:?}"
    );
    assert_eq!(
        acted(&mut act, &[Act::Down, Act::Enter]),
        Some(Outcome::Submit(
            json!({ "value": { "id": 1 }, "action": { "logs": true } })
        ))
    );
    let mut unvalued = driven(&fleet());
    assert_eq!(
        acted(&mut unvalued, &[Act::End, Act::Enter, Act::Enter]),
        Some(Outcome::Submit(
            json!({ "value": 4, UNDEFINED: ["action"] })
        ))
    );
    let mut back = driven(&fleet());
    assert_eq!(
        acted(&mut back, &[Act::Enter, Act::Escape, Act::Down]),
        None
    );
    assert_eq!(
        acted(&mut back, &[Act::Up, Act::Right, Act::Left, Act::Escape]),
        Some(Outcome::Cancel)
    );
}

fn look() -> crate::dialog::Look {
    crate::dialog::Look {
        hints: true,
        focused: true,
        now: Duration::ZERO,
    }
}

#[test]
fn an_outcome_that_names_no_entry_reports_nothing() {
    assert_eq!(
        picked(Outcome::Submit(json!({ "value": 9 })), &[]),
        Outcome::Submit(Value::Null)
    );
    assert_eq!(picked(Outcome::Cancel, &[]), Outcome::Cancel);
}

#[test]
fn every_mistake_in_a_driven_request_is_named_by_its_path() {
    let cases = [
        (json!("x"), "request is a string, not an object"),
        (json!({ "rows": [] }), "request has no message"),
        (json!({ "message": "m" }), "request has no rows"),
        (
            json!({ "message": "m", "rows": [] }),
            "request.rows is empty: a driven grid needs a row to select",
        ),
        (
            json!({ "message": "m", "rows": [1] }),
            "request.rows[0] is a number, not an object",
        ),
        (
            json!({ "message": "m", "rows": [{ "value": 1 }] }),
            "request.rows[0] has no cells",
        ),
        (
            json!({ "message": "m", "rows": [{ "cells": [] }] }),
            "request.rows[0].cells is empty: a row needs a cell",
        ),
        (
            json!({ "message": "m", "rows": [{ "cells": [1] }] }),
            "request.rows[0].cells[0] is a number, not a string or a cell",
        ),
        (
            json!({ "message": "m", "rows": [{ "cells": ["a"], "actions": {} }] }),
            "request.rows[0].actions is an object, not an array",
        ),
        (
            json!({ "message": "m", "rows": [{ "cells": ["a"], "actions": [{ "value": 1 }] }] }),
            "request.rows[0].actions[0] has no label",
        ),
        (
            json!({ "message": "m", "rows": [{ "cells": ["a"] }], "headers": [true] }),
            "request.headers[0] is a boolean, not a string",
        ),
    ];
    for (value, reason) in cases {
        assert_eq!(
            Dialog::open("grid.select", &value, Duration::ZERO).err(),
            Some(String::from(reason)),
            "{value}"
        );
    }
}
