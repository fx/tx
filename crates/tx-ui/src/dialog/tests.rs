use std::time::Duration;

use serde_json::{Value, json};

use super::{Act, Dialog, FLASH, Look, Outcome, Space};
use crate::{Drawing, Key, Modifier, Modifiers, Variable};

const AT_REST: Duration = Duration::ZERO;

fn space(width: u32, height: u32) -> Space {
    Space { width, height }
}

fn look(now: Duration) -> Look {
    Look {
        hints: true,
        focused: true,
        now,
    }
}

fn select(request: &Value) -> Dialog {
    Dialog::open("select", request, AT_REST).expect("the request is valid")
}

fn input(request: &Value) -> Dialog {
    Dialog::open("input", request, AT_REST).expect("the request is valid")
}

fn labelled(message: &str, labels: &[&str]) -> Value {
    let options: Vec<Value> = labels
        .iter()
        .map(|label| json!({ "label": label, "value": label }))
        .collect();
    json!({ "message": message, "options": options })
}

fn numbered(count: usize) -> Value {
    let labels: Vec<String> = (1..=count).map(|n| format!("option {n}")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    labelled("Pick", &labels)
}

fn text(drawing: &Drawing) -> Vec<String> {
    drawing
        .rows
        .iter()
        .map(|row| row.iter().map(|run| run.text.as_str()).collect())
        .collect()
}

fn shown(dialog: &Dialog, space: Space) -> Vec<String> {
    text(&dialog.draw(space, look(AT_REST)))
}

fn typed(text: &str) -> Vec<Act> {
    text.chars()
        .map(|typed| Act::Type(typed.to_string()))
        .collect()
}

fn press(dialog: &mut Dialog, acts: &[Act], space: Space) -> Option<Outcome> {
    let mut outcome = None;
    for act in acts {
        drop(dialog.draw(space, look(AT_REST)));
        outcome = dialog.act(act, AT_REST);
    }
    drop(dialog.draw(space, look(AT_REST)));
    outcome
}

fn settled(dialog: &mut Dialog) -> Option<Outcome> {
    dialog.tick(FLASH)
}

fn chosen(value: &Value) -> Outcome {
    Outcome::Submit(json!({ "value": value, "values": {}, "selected": [value] }))
}

fn variable_at(drawing: &Drawing, row: usize, column: u32) -> Option<Variable> {
    let mut at = 0;
    for run in drawing.rows.get(row)? {
        let cells = crate::width(&run.text);
        if column < at + cells {
            return Some(run.variable);
        }
        at += cells;
    }
    None
}

const WIDE: Space = Space {
    width: 80,
    height: 40,
};

#[test]
fn keys_are_read_as_what_a_dialog_does_with_them() {
    let key = |name: &str, typed: Option<&str>, modifier: Option<Modifier>| Key {
        key: name.to_owned(),
        char: typed.map(str::to_owned),
        modifiers: modifier.map_or(Modifiers::default(), |modifier| {
            Modifiers::default().with(modifier, true)
        }),
    };
    let cases = [
        (key("up", None, None), Act::Up),
        (key("down", None, Some(Modifier::Shift)), Act::Down),
        (key("home", None, None), Act::Home),
        (key("end", None, None), Act::End),
        (key("pageup", None, None), Act::PageUp),
        (key("pagedown", None, None), Act::PageDown),
        (key("left", None, None), Act::Left),
        (key("right", None, None), Act::Right),
        (key("enter", None, None), Act::Enter),
        (key("escape", None, None), Act::Escape),
        (key("backspace", None, None), Act::Backspace),
        (key("tab", None, Some(Modifier::Shift)), Act::Tab),
        (key("space", Some(" "), None), Act::Space),
        (
            key("space", Some(" "), Some(Modifier::Shift)),
            Act::Type(String::from(" ")),
        ),
        (
            key("a", Some("A"), Some(Modifier::Shift)),
            Act::Type(String::from("A")),
        ),
        (key("a", Some("a"), Some(Modifier::Ctrl)), Act::Other),
        (key("up", None, Some(Modifier::Alt)), Act::Other),
        (key("enter", None, Some(Modifier::Meta)), Act::Other),
        (key("f2", None, None), Act::Other),
        (
            key("v", Some("v"), Some(Modifier::Ctrl)),
            Act::Paste(String::new()),
        ),
    ];
    for (key, act) in cases {
        assert_eq!(Act::of(&key, None), act, "{key:?}");
    }
    assert_eq!(
        Act::of(&key("v", None, Some(Modifier::Ctrl)), Some("ab\ncd")),
        Act::Paste(String::from("ab\ncd"))
    );
}

#[test]
fn only_select_and_input_are_dialogs() {
    assert_eq!(
        Dialog::open("confirm", &json!({}), AT_REST),
        Err(String::from("confirm is not a dialog"))
    );
    assert!(Dialog::open("select", &json!({ "message": "m", "options": [] }), AT_REST).is_err());
    assert!(Dialog::open("input", &json!({}), AT_REST).is_err());
}

#[test]
fn the_reference_select_is_drawn_cell_for_cell() {
    let mut dialog = select(&labelled(
        "Which branch?",
        &[
            "main",
            "release/0.9-with-a-long-name-for-its",
            "release/1.4",
            "release/1.5",
            "release/1.6",
            "release/2.0-rc",
            "release/2.1",
            "release/2.2",
            "release/3.0",
            "release/3.1",
        ],
    ));
    let mut acts = typed("rel");
    acts.extend(std::iter::repeat_n(Act::Down, 6));
    acts.extend(std::iter::repeat_n(Act::Up, 5));
    let reference = space(80, 9);
    assert_eq!(press(&mut dialog, &acts, reference), None);
    assert_eq!(
        shown(&dialog, reference),
        [
            "╔═ Which branch? ═════════════════ ▲ 1 ╗",
            "║ release/1.4                          ║",
            "║ release/1.5                          ║",
            "║ release/1.6                          ║",
            "║ release/2.0-rc                       ║",
            "║ release/2.1                          ║",
            "║ release/2.2                          ║",
            "╚═ › rel█ ════════════════════════ ▼ 2 ╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel",
        ]
    );
}

#[test]
fn down_and_enter_flash_the_bar_and_then_take_the_second_option() {
    let mut dialog = select(&labelled("Pick", &["a", "b", "c"]));
    assert_eq!(press(&mut dialog, &[Act::Down, Act::Enter], WIDE), None);
    let flashing = dialog.draw(WIDE, look(FLASH / 2));
    assert_eq!(variable_at(&flashing, 2, 2), Some(Variable::Content));
    let lit = dialog.draw(WIDE, look(Duration::from_millis(10)));
    assert_eq!(variable_at(&lit, 2, 2), Some(Variable::Cursor));
    assert_eq!(dialog.act(&Act::Escape, Duration::from_millis(50)), None);
    assert_eq!(dialog.tick(Duration::from_millis(100)), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("b"))));
    assert_eq!(dialog.act(&Act::Escape, FLASH), None);
    assert_eq!(dialog.tick(FLASH * 2), None);
    let rested = dialog.draw(WIDE, look(FLASH * 2));
    assert_eq!(variable_at(&rested, 2, 2), Some(Variable::Cursor));
}

#[test]
fn movement_stops_at_either_end_and_jumps_by_the_window() {
    let mut dialog = select(&labelled("Pick", &["a", "b", "c"]));
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Up, Act::End, Act::Down, Act::Down],
            WIDE
        ),
        None
    );
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("c"))));
    let mut long = select(&numbered(30));
    assert_eq!(press(&mut long, &[Act::End, Act::PageUp], WIDE), None);
    let lines = shown(&long, WIDE);
    assert_eq!(lines[1], "║ option 20   ║");
    assert_eq!(
        press(&mut long, &[Act::PageDown, Act::Home, Act::PageDown], WIDE),
        None
    );
    assert_eq!(press(&mut long, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut long), Some(chosen(&json!("option 11"))));
}

#[test]
fn escape_cancels_whatever_the_filter_holds() {
    let mut dialog = select(&labelled("Pick", &["a", "b"]));
    assert_eq!(press(&mut dialog, &typed("zz"), WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
    assert_eq!(press(&mut dialog, &[Act::Escape], WIDE), None);
}

#[test]
fn repeated_labels_and_values_stay_where_they_were_supplied() {
    let request = json!({ "message": "Pick", "options": [
        { "label": "same", "value": 1 },
        { "label": "same", "value": 1 },
        { "label": "other", "value": 2 },
    ] });
    let mut dialog = select(&request);
    assert_eq!(
        shown(&dialog, WIDE)[1..4],
        ["║ same   ║", "║ same   ║", "║ other  ║"]
    );
    assert_eq!(press(&mut dialog, &[Act::Down, Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!(1))));
}

#[test]
fn typing_brings_the_filter_up_without_moving_a_row() {
    let mut dialog = select(&labelled("Pick", &["alpha", "beta", "gamma"]));
    let before = shown(&dialog, WIDE);
    assert_eq!(before[4], "╚════════╝");
    assert_eq!(press(&mut dialog, &typed("a"), WIDE), None);
    let after = shown(&dialog, WIDE);
    assert_eq!(
        after[1..5],
        ["║ alpha  ║", "║ beta   ║", "║ gamma  ║", "╚═ › a█ ═╝"]
    );
    let always = select(
        &json!({ "message": "Pick", "filter": "always", "options": [{ "label": "a", "value": 1 }] }),
    );
    assert_eq!(shown(&always, WIDE)[2], "╚═ › █ ══╝");
}

#[test]
fn the_filter_narrows_by_every_term_in_any_order_and_keeps_the_order() {
    let mut dialog = select(&labelled("Pick", &["Alpha", "Beta", "Gamma", "Alphabet"]));
    assert_eq!(press(&mut dialog, &typed("ALP"), WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[1..3], ["║ Alpha    ║", "║ Alphabet ║"]);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("Alpha"))));
    let mut terms = select(&labelled(
        "Pick",
        &["release branch", "branch backup", "main"],
    ));
    assert_eq!(press(&mut terms, &typed("branch rel"), WIDE), None);
    let lines = shown(&terms, WIDE);
    assert_eq!(lines[1], "║ release branch ║");
    assert_eq!(lines[2], "╚═ › branch rel█ ╝");
}

#[test]
fn a_term_must_occur_within_one_cell() {
    let mut dialog = select(&json!({ "message": "Pick", "options": [
        { "cells": ["alpha", "beta"], "value": 1 },
        { "cells": ["alphabet", "x"], "value": 2 },
    ] }));
    assert_eq!(press(&mut dialog, &typed("alphab"), WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[1], "║ alphabet  x ║");
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!(2))));
}

#[test]
fn backspace_widens_the_match_and_the_first_option_becomes_active() {
    let mut dialog = select(&labelled("Pick", &["Alpha", "Beta", "Gamma"]));
    assert_eq!(press(&mut dialog, &[Act::Down], WIDE), None);
    assert_eq!(press(&mut dialog, &typed("gam"), WIDE), None);
    assert_eq!(shown(&dialog, WIDE).len(), 4);
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Backspace, Act::Backspace, Act::Backspace],
            WIDE
        ),
        None
    );
    assert_eq!(press(&mut dialog, &[Act::Backspace], WIDE), None);
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(drawing.rows.len(), 6);
    assert_eq!(variable_at(&drawing, 1, 2), Some(Variable::Cursor));
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("Alpha"))));
}

#[test]
fn an_option_that_collects_input_stays_reachable_and_nothing_else_may_match() {
    let request = json!({ "message": "Branch", "options": [
        { "label": "main", "value": "main" },
        { "label": "Other…", "value": "other", "fields": [{ "type": "text", "name": "branch", "message": "Branch name" }] },
    ] });
    let mut dialog = select(&request);
    assert_eq!(press(&mut dialog, &typed("zzz"), WIDE), None);
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(text(&drawing)[1], "║ Other…   ║");
    assert_eq!(variable_at(&drawing, 1, 2), Some(Variable::Cursor));
    let mut plain = select(&labelled("Pick", &["a", "b"]));
    assert_eq!(press(&mut plain, &typed("zzz"), WIDE), None);
    assert_eq!(shown(&plain, WIDE)[1], "║ no match ║");
    assert_eq!(
        press(
            &mut plain,
            &[Act::Enter, Act::Down, Act::End, Act::Right, Act::Space],
            WIDE
        ),
        None
    );
    assert_eq!(dialog.tick(FLASH), None);
    assert_eq!(
        press(&mut plain, &[Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
}

#[test]
fn navigation_counts_visible_options_only() {
    let mut dialog = select(&labelled("Pick", &["ab", "x", "ac", "y", "ad"]));
    assert_eq!(press(&mut dialog, &typed("a"), WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Down, Act::Down, Act::Enter], WIDE),
        None
    );
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("ad"))));
}

#[test]
fn pasted_text_reaches_the_filter_without_its_control_characters() {
    let mut dialog = select(&labelled("Pick", &["release branch", "main"]));
    assert_eq!(
        press(&mut dialog, &[Act::Paste(String::from("rel\n br"))], WIDE),
        None
    );
    assert_eq!(shown(&dialog, WIDE)[2], "╚═ › rel br█ ════╝");
}

#[test]
fn an_input_resolves_with_what_was_typed() {
    let mut dialog = input(&json!({ "message": "Name" }));
    assert_eq!(press(&mut dialog, &typed("main"), WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Enter], WIDE),
        Some(Outcome::Submit(json!("main")))
    );
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
}

#[test]
fn an_input_edits_its_initial_value_and_ignores_other_keys() {
    let mut dialog = input(&json!({ "message": "Branch", "initialValue": "main" }));
    assert_eq!(shown(&dialog, WIDE)[1], "│ main█    │");
    let backspaces = vec![Act::Backspace; 5];
    assert_eq!(press(&mut dialog, &backspaces, WIDE), None);
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Up, Act::Left, Act::Tab, Act::Other],
            WIDE
        ),
        None
    );
    assert_eq!(press(&mut dialog, &typed("dev"), WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[1], "│ dev█     │");
    assert_eq!(
        press(&mut dialog, &[Act::Enter], WIDE),
        Some(Outcome::Submit(json!("dev")))
    );
}

#[test]
fn an_empty_submission_differs_from_cancellation() {
    let mut submitted = input(&json!({ "message": "Name" }));
    assert_eq!(
        press(&mut submitted, &[Act::Enter], WIDE),
        Some(Outcome::Submit(json!("")))
    );
    let mut cancelled = input(&json!({ "message": "Name" }));
    assert_eq!(
        press(&mut cancelled, &[Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
}

#[test]
fn a_pasted_line_break_does_not_submit() {
    let mut dialog = input(&json!({ "message": "Name" }));
    assert_eq!(
        press(&mut dialog, &[Act::Paste(String::from("ab\ncd"))], WIDE),
        None
    );
    assert_eq!(press(&mut dialog, &[Act::Space], WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Enter], WIDE),
        Some(Outcome::Submit(json!("abcd ")))
    );
}

#[test]
fn an_input_is_framed_in_a_single_line_with_its_hint_beneath() {
    let dialog = input(&json!({ "message": "Name" }));
    assert_eq!(
        shown(&dialog, WIDE),
        [
            "┌─ Name ─┐",
            "│ █      │",
            "└────────┘",
            " Enter submit · Esc cancel"
        ]
    );
    let drawing = dialog.draw(
        WIDE,
        Look {
            hints: false,
            focused: true,
            now: AT_REST,
        },
    );
    assert_eq!(drawing.rows.len(), 3);
    assert_eq!(variable_at(&drawing, 0, 3), Some(Variable::Chrome));
    assert_eq!(variable_at(&drawing, 1, 2), Some(Variable::Content));
}

#[test]
fn the_caret_blinks_without_delaying_input() {
    let mut dialog = input(&json!({ "message": "Name" }));
    let half = Duration::from_millis(500);
    let hidden = dialog.draw(WIDE, look(half));
    assert_eq!(text(&hidden)[1], "│        │");
    assert_eq!(dialog.due(look(half)), Some(half * 2));
    assert_eq!(dialog.act(&Act::Type(String::from("x")), half), None);
    assert_eq!(text(&dialog.draw(WIDE, look(half)))[1], "│ x█     │");
    assert_eq!(dialog.due(look(half)), Some(half * 2));
    assert_eq!(text(&dialog.draw(WIDE, look(half * 2)))[1], "│ x      │");
    let unfocused = Look {
        hints: true,
        focused: false,
        now: half,
    };
    assert_eq!(dialog.due(unfocused), None);
    assert_eq!(text(&dialog.draw(WIDE, unfocused))[1], "│ x      │");
    assert_eq!(dialog.act(&Act::Escape, half), Some(Outcome::Cancel));
    assert_eq!(dialog.due(look(half)), None);
    assert_eq!(dialog.tick(half), None);
}

#[test]
fn a_value_wider_than_the_frame_keeps_its_end_visible() {
    let mut dialog = input(&json!({ "message": "Name" }));
    let narrow = space(20, 10);
    assert_eq!(
        press(&mut dialog, &typed("abcdefghijklmnopqrstuvwxyz"), narrow),
        None
    );
    assert_eq!(
        shown(&dialog, narrow),
        [
            "┌─ Name ───────────┐",
            "│ …mnopqrstuvwxyz█ │",
            "└──────────────────┘",
            " Enter submit · Esc…",
        ]
    );
    assert_eq!(shown(&dialog, space(4, 2)), shown(&dialog, narrow));
}

#[test]
fn an_input_consumes_only_the_keys_it_answers() {
    let dialog = input(&json!({ "message": "Name" }));
    for act in [
        Act::Enter,
        Act::Escape,
        Act::Backspace,
        Act::Space,
        Act::Type(String::from("a")),
        Act::Paste(String::new()),
    ] {
        assert!(dialog.consumes(&act), "{act:?}");
    }
    for act in [
        Act::Up,
        Act::Down,
        Act::Tab,
        Act::Left,
        Act::Right,
        Act::Other,
    ] {
        assert!(!dialog.consumes(&act), "{act:?}");
    }
    assert_eq!(dialog.measure(look(AT_REST)), (26, 4));
}

fn collected(value: &Value, values: &Value) -> Outcome {
    Outcome::Submit(json!({ "value": value, "values": values, "selected": [value] }))
}

fn ticked(value: &Value, selected: &Value) -> Outcome {
    Outcome::Submit(json!({ "value": value, "values": {}, "selected": selected }))
}

fn field(name: &str, message: &str) -> Value {
    json!({ "type": "text", "name": name, "message": message })
}

#[test]
fn a_long_list_opens_at_the_top_and_the_window_follows_the_active_option() {
    let mut dialog = select(&numbered(30));
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines.len(), 13);
    assert_eq!(lines[1], "║ option 1    ║");
    assert_eq!(lines[10], "║ option 10   ║");
    assert_eq!(lines[11], "╚═══════ ▼ 20 ╝");
    assert_eq!(press(&mut dialog, &vec![Act::Down; 10], WIDE), None);
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines[0], "╔═ Pick ═ ▲ 1 ╗");
    assert_eq!(lines[1], "║ option 2    ║");
    assert_eq!(lines[10], "║ option 11   ║");
    assert_eq!(lines[11], "╚═══════ ▼ 19 ╝");
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(variable_at(&drawing, 10, 2), Some(Variable::Cursor));
}

#[test]
fn the_height_bounds_the_window_and_the_window_reflects_a_new_height() {
    let mut dialog = select(&numbered(30));
    assert_eq!(press(&mut dialog, &[Act::End], space(80, 9)), None);
    let lines = shown(&dialog, space(80, 9));
    assert_eq!(lines.len(), 9);
    assert_eq!(lines[6], "║ option 30   ║");
    let taller = shown(&dialog, space(80, 13));
    assert_eq!(taller.len(), 13);
    assert_eq!(taller[10], "║ option 30   ║");
    let unhinted = dialog.draw(
        space(80, 9),
        Look {
            hints: false,
            focused: true,
            now: AT_REST,
        },
    );
    assert_eq!(unhinted.rows.len(), 9);
    assert_eq!(text(&unhinted)[1], "║ option 24   ║");
}

#[test]
fn a_height_affording_no_option_row_still_draws_edges_and_resolves() {
    let mut dialog = select(&labelled("Pick", &["a", "b", "c"]));
    let tight = space(80, 3);
    assert_eq!(press(&mut dialog, &[Act::Down], tight), None);
    assert_eq!(
        shown(&dialog, tight),
        [
            "╔═ Pick ═════╗",
            "╚═══════ ▼ 3 ╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel"
        ]
    );
    assert_eq!(
        press(&mut dialog, &[Act::Enter], tight),
        Some(Outcome::Submit(
            json!({ "value": "b", "values": {}, "selected": ["b"] })
        ))
    );
    let mut grown = select(&numbered(30));
    assert_eq!(press(&mut grown, &vec![Act::Down; 15], space(80, 13)), None);
    assert_eq!(press(&mut grown, &[], space(80, 3)), None);
    assert_eq!(shown(&grown, space(80, 13))[1], "║ option 7    ║");
}

#[test]
fn a_user_provided_option_collects_its_fields_one_at_a_time() {
    let request = json!({ "message": "Branch", "options": [
        { "label": "main", "value": "main" },
        { "label": "release", "value": "release" },
        { "label": "Other…", "value": "other", "fields": [field("owner", "Owner"), json!({ "type": "text", "name": "repository", "message": "Repository", "initialValue": "origin" })] },
    ] });
    let mut dialog = select(&request);
    assert_eq!(press(&mut dialog, &[Act::End, Act::Enter], WIDE), None);
    let entry = shown(&dialog, WIDE);
    assert_eq!(
        entry[5..],
        [
            "┌─ Owner ─┐",
            "│ █       │",
            "└─────────┘",
            " Enter submit · Esc cancel"
        ]
    );
    assert_eq!(entry.len(), 9);
    assert_eq!(press(&mut dialog, &[Act::Up, Act::Down], WIDE), None);
    assert_eq!(press(&mut dialog, &typed("fx"), WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[6], "│ origin█      │");
    assert_eq!(press(&mut dialog, &[Act::Backspace], WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Enter], WIDE),
        Some(collected(
            &json!("other"),
            &json!({ "owner": "fx", "repository": "origi" })
        ))
    );
}

#[test]
fn escape_during_field_collection_at_the_leftmost_column_cancels() {
    let request = json!({ "message": "Repo", "options": [
        { "label": "Other…", "value": "other", "fields": [field("owner", "Owner"), field("repository", "Repository")] },
    ] });
    let mut dialog = select(&request);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(press(&mut dialog, &typed("fx"), WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
    assert_eq!(press(&mut dialog, &[Act::Escape], WIDE), None);
}

#[test]
fn a_filter_gives_up_its_caret_while_a_field_is_collected() {
    let request = json!({ "message": "Branch", "options": [
        { "label": "main", "value": "main" },
        { "label": "Other…", "value": "other", "fields": [field("branch", "Branch")] },
    ] });
    let mut dialog = select(&request);
    assert_eq!(press(&mut dialog, &typed("ot"), WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[2], "╚═ › ot█ ══╝");
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines[2], "╚═ › ot  ══╝");
    assert_eq!(lines[3], "┌─ Branch ─┐");
    assert_eq!(press(&mut dialog, &typed("release"), WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Enter], WIDE),
        Some(collected(&json!("other"), &json!({ "branch": "release" })))
    );
}

fn nested() -> Value {
    json!({ "message": "Remote", "options": [
        { "label": "origin", "value": "origin", "dialog": { "message": "Branch", "options": [
            { "label": "main", "value": "main" },
            { "label": "dev", "value": "dev" },
            { "label": "Other…", "value": "other", "fields": [field("first", "First"), field("second", "Second")] },
        ] } },
        { "label": "tag", "value": "tag", "dialog": field("tag", "Tag") },
        { "label": "plain", "value": "plain" },
    ] })
}

#[test]
fn enter_drills_into_a_nested_select_and_takes_its_option() {
    let mut dialog = select(&nested());
    assert_eq!(
        shown(&dialog, WIDE),
        [
            "╔═ Remote ═╗",
            "║ origin ▸ ║",
            "║ tag    ▸ ║",
            "║ plain    ║",
            "╚══════════╝",
            " ↑↓ move · →/Enter open · type to filter · Esc cancel",
        ]
    );
    assert_eq!(press(&mut dialog, &[Act::Enter, Act::Down], WIDE), None);
    assert_eq!(
        shown(&dialog, WIDE),
        [
            "╔═ Remote › Branch ═╗",
            "║ origin ▸ │ main   ║",
            "║ tag    ▸ │ dev    ║",
            "║ plain    │ Other… ║",
            "╚═══════════════════╝",
            " ↑↓ move · Enter select · ←/Esc back · type to filter",
        ]
    );
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("dev"))));
}

#[test]
fn the_right_arrow_opens_a_text_leaf_and_its_submission_resolves() {
    let mut dialog = select(&nested());
    assert_eq!(press(&mut dialog, &[Act::Down, Act::Right], WIDE), None);
    let lines = shown(&dialog, WIDE);
    assert_eq!(
        lines[5..],
        [
            "┌─ Tag ─┐",
            "│ █     │",
            "└───────┘",
            " Enter submit · Esc back"
        ]
    );
    assert_eq!(press(&mut dialog, &typed("nightly"), WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(dialog.act(&Act::Escape, AT_REST), None);
    assert_eq!(
        settled(&mut dialog),
        Some(collected(&json!("tag"), &json!({ "tag": "nightly" })))
    );
}

#[test]
fn escape_on_a_text_leaf_backs_out_to_its_column() {
    let mut dialog = select(&nested());
    assert_eq!(press(&mut dialog, &[Act::Down, Act::Enter], WIDE), None);
    assert_eq!(press(&mut dialog, &typed("x"), WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Escape], WIDE), None);
    assert_eq!(shown(&dialog, WIDE).len(), 6);
    assert_eq!(press(&mut dialog, &[Act::Down, Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("plain"))));
}

#[test]
fn backing_out_restores_the_parent_as_it_was_left() {
    let mut dialog = select(&nested());
    assert_eq!(press(&mut dialog, &typed("o"), WIDE), None);
    let before = shown(&dialog, WIDE);
    for back in [Act::Left, Act::Escape] {
        assert_eq!(press(&mut dialog, &[Act::Right, Act::Down], WIDE), None);
        assert_eq!(shown(&dialog, WIDE)[0], "╔═ Remote › Branch ═╗");
        assert_eq!(press(&mut dialog, &[back], WIDE), None);
        assert_eq!(shown(&dialog, WIDE), before);
    }
    assert_eq!(press(&mut dialog, &[Act::Left], WIDE), None);
    assert_eq!(shown(&dialog, WIDE), before);
}

#[test]
fn escape_during_field_collection_in_an_opened_column_backs_out() {
    let mut dialog = select(&nested());
    assert_eq!(
        press(&mut dialog, &[Act::Enter, Act::End, Act::Enter], WIDE),
        None
    );
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines[8], " Enter submit · Esc back");
    assert_eq!(press(&mut dialog, &typed("a"), WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Escape], WIDE), None);
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[3], "║ plain    │ Other… ║");
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(variable_at(&drawing, 3, 13), Some(Variable::Cursor));
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(press(&mut dialog, &typed("b"), WIDE), None);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(press(&mut dialog, &typed("c"), WIDE), None);
    assert_eq!(
        press(&mut dialog, &[Act::Enter], WIDE),
        Some(collected(
            &json!("other"),
            &json!({ "first": "b", "second": "c" })
        ))
    );
}

#[test]
fn opening_an_option_without_a_declaration_does_nothing() {
    let mut dialog = select(&nested());
    assert_eq!(press(&mut dialog, &[Act::End], WIDE), None);
    let before = shown(&dialog, WIDE);
    assert_eq!(press(&mut dialog, &[Act::Right], WIDE), None);
    assert_eq!(shown(&dialog, WIDE), before);
    assert_eq!(
        before[5],
        " ↑↓ move · Enter select · type to filter · Esc cancel"
    );
    let mut empty = select(&nested());
    assert_eq!(press(&mut empty, &typed("zzz"), WIDE), None);
    assert_eq!(
        press(&mut empty, &[Act::Right, Act::Enter, Act::Down], WIDE),
        None
    );
    assert_eq!(shown(&empty, WIDE)[1], "║ no match ║");
}

#[test]
fn the_tab_binding_opens_with_tab_and_enter_takes() {
    let mut request = nested();
    request["expand"] = json!("tab");
    let mut dialog = select(&request);
    assert!(dialog.consumes(&Act::Tab));
    assert!(!dialog.consumes(&Act::Other));
    assert_eq!(
        shown(&dialog, WIDE)[5],
        " ↑↓ move · →/Tab open · Enter select · type to filter · Esc cancel"
    );
    assert_eq!(press(&mut dialog, &[Act::Tab], WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[0], "╔═ Remote › Branch ═╗");
    assert_eq!(press(&mut dialog, &[Act::Escape, Act::Enter], WIDE), None);
    assert_eq!(settled(&mut dialog), Some(chosen(&json!("origin"))));
    let enter = select(&nested());
    assert!(!enter.consumes(&Act::Tab));
}

#[test]
fn columns_beyond_the_width_drop_from_the_left_and_the_last_is_truncated() {
    let deep = json!({ "message": "One", "options": [{ "label": "first-level-option", "value": 1, "dialog": {
        "message": "Two", "options": [{ "label": "second-level-option", "value": 2, "dialog": {
            "message": "Three", "options": [{ "label": "third-level-option-with-a-long-name", "value": 3 }],
        } }],
    } }] });
    let mut dialog = select(&deep);
    let narrow = space(64, 10);
    assert_eq!(press(&mut dialog, &[Act::Enter, Act::Enter], narrow), None);
    let lines = shown(&dialog, narrow);
    assert_eq!(
        lines[0],
        "╔═ … › Two › Three ═══════════════════════════════════════════╗"
    );
    assert_eq!(
        lines[1],
        "║ second-level-option ▸ │ third-level-option-with-a-long-name ║"
    );
    let tight = space(20, 10);
    let lines = shown(&dialog, tight);
    assert_eq!(lines[0], "╔═ … › Three ══════╗");
    assert_eq!(lines[1], "║ third-level-opt… ║");
}

#[test]
fn a_multiple_column_ticks_with_space_and_takes_the_ticks() {
    let request = json!({ "message": "Which hosts?", "multiple": true, "options": [
        { "label": "alpha", "value": "a" },
        { "label": "beta", "value": "b" },
        { "label": "gamma", "value": "g" },
        { "label": "delta", "value": "d" },
    ] });
    let mut dialog = select(&request);
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Space, Act::Down, Act::Down, Act::Space, Act::Up],
            WIDE
        ),
        None
    );
    assert_eq!(
        shown(&dialog, WIDE),
        [
            "╔═ Which hosts? ═╗",
            "║ ■ alpha        ║",
            "║ □ beta         ║",
            "║ ■ gamma        ║",
            "║ □ delta        ║",
            "╚════════════════╝",
            " ↑↓ move · Space tick · Enter select · type to filter · Esc cancel",
        ]
    );
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(variable_at(&drawing, 1, 2), Some(Variable::Marker));
    assert_eq!(variable_at(&drawing, 2, 2), Some(Variable::Cursor));
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Down, Act::Space, Act::Space, Act::Enter],
            WIDE
        ),
        None
    );
    assert_eq!(
        settled(&mut dialog),
        Some(ticked(&json!("g"), &json!(["a", "g"])))
    );
}

#[test]
fn nothing_ticked_takes_the_active_option_and_a_pre_tick_is_taken_untouched() {
    let request = json!({ "message": "Hosts", "multiple": true, "options": [
        { "label": "alpha", "value": "a" },
        { "label": "beta", "value": "b", "selected": true },
        { "label": "gamma", "value": "g", "selected": false },
    ] });
    let mut dialog = select(&request);
    assert_eq!(shown(&dialog, WIDE)[2], "║ ■ beta  ║");
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(
        settled(&mut dialog),
        Some(ticked(&json!("a"), &json!(["b"])))
    );
    let mut untouched = select(&json!({ "message": "Hosts", "multiple": true, "options": [
        { "label": "alpha", "value": "a" },
        { "label": "beta", "value": "b" },
    ] }));
    assert_eq!(press(&mut untouched, &[Act::Down, Act::Enter], WIDE), None);
    assert_eq!(settled(&mut untouched), Some(chosen(&json!("b"))));
}

#[test]
fn space_ticks_where_the_column_is_multiple_and_filters_elsewhere() {
    let request = json!({ "message": "Hosts", "multiple": true, "options": [
        { "label": "ab", "value": 1 },
        { "label": "release branch", "value": 2 },
        { "label": "main", "value": 3 },
    ] });
    let mut dialog = select(&request);
    assert_eq!(
        press(
            &mut dialog,
            &[
                Act::Type(String::from("a")),
                Act::Space,
                Act::Type(String::from("b"))
            ],
            WIDE
        ),
        None
    );
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines[1], "║ ■ ab    ║");
    assert_eq!(lines[2], "╚═ › ab█ ═╝");
    let mut pasted = select(&request);
    assert_eq!(
        press(&mut pasted, &[Act::Paste(String::from("rel br"))], WIDE),
        None
    );
    let lines = shown(&pasted, WIDE);
    assert_eq!(lines[1], "║ □ release branch ║");
    assert_eq!(lines[2], "╚═ › rel br█ ══════╝");
    assert_eq!(press(&mut pasted, &typed("zz"), WIDE), None);
    assert_eq!(
        press(&mut pasted, &[Act::Space, Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
    let mut single = select(&labelled("Pick", &["release branch", "main"]));
    assert_eq!(
        press(
            &mut single,
            &[
                Act::Type(String::from("e")),
                Act::Space,
                Act::Type(String::from("b"))
            ],
            WIDE
        ),
        None
    );
    assert_eq!(shown(&single, WIDE)[2], "╚═ › e b█ ═══════╝");
}

#[test]
fn a_hidden_tick_is_still_taken() {
    let request = json!({ "message": "Hosts", "multiple": true, "options": [
        { "label": "alpha", "value": "a", "selected": true },
        { "label": "beta", "value": "b" },
        { "label": "gamma", "value": "g" },
    ] });
    let mut dialog = select(&request);
    assert_eq!(press(&mut dialog, &typed("gam"), WIDE), None);
    assert_eq!(shown(&dialog, WIDE).len(), 4);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(
        settled(&mut dialog),
        Some(ticked(&json!("g"), &json!(["a"])))
    );
}

fn tree(root_multiple: bool) -> Value {
    let column = |message: &str, prefix: &str| {
        json!({ "message": message, "multiple": true, "options": [
            { "label": format!("{prefix}1"), "value": format!("{prefix}1") },
            { "label": format!("{prefix}2"), "value": format!("{prefix}2") },
        ] })
    };
    json!({ "message": "Root", "multiple": root_multiple, "options": [
        { "label": "plain", "value": "plain" },
        { "label": "second", "value": "second", "dialog": column("Second", "s") },
        { "label": "third", "value": "third", "dialog": column("Third", "t") },
    ] })
}

#[test]
fn ticks_across_columns_are_taken_in_request_order() {
    let mut dialog = select(&tree(true));
    assert_eq!(
        press(
            &mut dialog,
            &[Act::End, Act::Enter, Act::Space, Act::Left],
            WIDE
        ),
        None
    );
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Up, Act::Enter, Act::Down, Act::Space, Act::Escape],
            WIDE
        ),
        None
    );
    assert_eq!(
        press(&mut dialog, &[Act::Home, Act::Space, Act::Enter], WIDE),
        None
    );
    assert_eq!(
        settled(&mut dialog),
        Some(ticked(&json!("plain"), &json!(["plain", "s2", "t1"])))
    );
}

#[test]
fn a_tick_in_one_column_is_enough_and_survives_backing_out() {
    let mut dialog = select(&tree(false));
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Down, Act::Enter, Act::Down, Act::Space, Act::Left],
            WIDE
        ),
        None
    );
    assert_eq!(shown(&dialog, WIDE)[2], "║ second ▸ ║");
    assert_eq!(press(&mut dialog, &[Act::Right], WIDE), None);
    assert_eq!(shown(&dialog, WIDE)[2], "║ second ▸ │ ■ s2 ║");
    assert_eq!(press(&mut dialog, &[Act::Up, Act::Enter], WIDE), None);
    assert_eq!(
        settled(&mut dialog),
        Some(ticked(&json!("s1"), &json!(["s2"])))
    );
}

#[test]
fn ticks_in_a_closed_column_are_taken_and_an_unopened_column_gives_none() {
    let mut dialog = select(&tree(false));
    assert_eq!(
        press(
            &mut dialog,
            &[
                Act::Down,
                Act::Enter,
                Act::Space,
                Act::Left,
                Act::Home,
                Act::Enter
            ],
            WIDE
        ),
        None
    );
    assert_eq!(
        settled(&mut dialog),
        Some(ticked(&json!("plain"), &json!(["s1"])))
    );
    let mut request = tree(false);
    request["options"][1]["dialog"]["options"][0]["selected"] = json!(true);
    let mut unopened = select(&request);
    assert_eq!(press(&mut unopened, &[Act::Enter], WIDE), None);
    assert_eq!(settled(&mut unopened), Some(chosen(&json!("plain"))));
}

fn table() -> Value {
    json!({ "message": "Branches", "headers": ["name", "age"], "options": [
        { "cells": ["main", "2d"], "value": "main" },
        { "cells": ["release/1.4", "3w"], "value": "1.4" },
        { "cells": ["dev", "1h"], "value": "dev", "dialog": field("tag", "Tag") },
    ] })
}

#[test]
fn a_header_names_its_fields_and_stays_put() {
    let mut dialog = select(&table());
    assert_eq!(
        shown(&dialog, WIDE),
        [
            "╔═ Branches ═════════╗",
            "║ name         age   ║",
            "║ main         2d    ║",
            "║ release/1.4  3w    ║",
            "║ dev          1h  ▸ ║",
            "╚════════════════════╝",
            " ↑↓ move · Enter select · type to filter · Esc cancel",
        ]
    );
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(variable_at(&drawing, 1, 2), Some(Variable::Chrome));
    assert_eq!(variable_at(&drawing, 2, 2), Some(Variable::Cursor));
    assert_eq!(press(&mut dialog, &typed("dev"), WIDE), None);
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines[1], "║ name  age   ║");
    assert_eq!(lines[2], "║ dev   1h  ▸ ║");
    let short = space(80, 6);
    let mut scrolled = select(&table());
    assert_eq!(press(&mut scrolled, &[Act::End], short), None);
    let lines = shown(&scrolled, short);
    assert_eq!(lines[1], "║ name         age   ║");
    assert_eq!(lines[2], "║ release/1.4  3w    ║");
    assert_eq!(lines[3], "║ dev          1h  ▸ ║");
}

#[test]
fn cells_align_and_truncate_within_their_field() {
    let request = json!({ "message": "Pick", "options": [
        { "cells": ["a", "first"], "value": 1, "dialog": field("x", "X") },
        { "cells": ["long-name", "second"], "value": 2 },
    ] });
    let dialog = select(&request);
    assert_eq!(
        shown(&dialog, WIDE)[1..3],
        ["║ a          first  ▸ ║", "║ long-name  second   ║"]
    );
    let narrow = shown(&dialog, space(20, 10));
    assert_eq!(
        narrow[1..3],
        ["║ a          fi… ▸ ║", "║ long-name  se…   ║"]
    );
    let squeezed = shown(&dialog, space(14, 10));
    assert_eq!(squeezed, shown(&dialog, space(20, 10)));
}

#[test]
fn a_long_label_is_truncated_within_forty_cells() {
    let label = "a".repeat(60);
    let dialog = select(&labelled(&"t".repeat(50), &[label.as_str()]));
    let lines = shown(&dialog, space(40, 10));
    assert_eq!(lines[0], format!("╔═ {}… ╗", "t".repeat(34)));
    assert_eq!(lines[1], format!("║ {}… ║", "a".repeat(35)));
    assert!(
        lines
            .iter()
            .all(|line| crate::width(line) <= 40 || line.starts_with(' '))
    );
    assert_eq!(lines[3], " ↑↓ move · Enter select · type to filte…");
}

#[test]
fn a_static_select_asks_for_no_redraw_and_animations_ask_for_one() {
    let mut dialog = select(&labelled("Pick", &["a", "b", "c"]));
    drop(dialog.draw(WIDE, look(AT_REST)));
    assert_eq!(dialog.due(look(Duration::from_secs(1))), None);
    assert_eq!(dialog.tick(Duration::from_secs(1)), None);
    assert_eq!(press(&mut dialog, &typed("a"), WIDE), None);
    assert_eq!(dialog.due(look(AT_REST)), Some(Duration::from_millis(500)));
    assert_eq!(
        dialog.due(Look {
            hints: true,
            focused: false,
            now: AT_REST
        }),
        None
    );
    let mut long = select(&numbered(30));
    drop(long.draw(WIDE, look(AT_REST)));
    assert_eq!(
        long.due(look(Duration::from_millis(700))),
        Some(Duration::from_secs(1))
    );
    assert_eq!(press(&mut long, &[Act::Enter], WIDE), None);
    assert_eq!(long.due(look(AT_REST)), Some(FLASH / 2));
    assert_eq!(long.due(look(FLASH / 2)), Some(FLASH));
    assert_eq!(
        long.tick(FLASH),
        Some(Outcome::Submit(
            json!({ "value": "option 1", "values": {}, "selected": ["option 1"] })
        ))
    );
    assert_eq!(long.due(look(FLASH)), None);
}

#[test]
fn an_overflow_count_pulses_at_the_caret_interval() {
    let dialog = select(&numbered(30));
    let lit = dialog.draw(WIDE, look(AT_REST));
    let bottom = lit.rows.len() - 2;
    assert_eq!(variable_at(&lit, bottom, 9), Some(Variable::Chrome));
    let dim = dialog.draw(WIDE, look(Duration::from_millis(500)));
    assert_eq!(variable_at(&dim, bottom, 9), Some(Variable::Content));
    let resting = dialog.draw(
        WIDE,
        Look {
            hints: true,
            focused: false,
            now: Duration::from_millis(500),
        },
    );
    assert_eq!(variable_at(&resting, bottom, 9), Some(Variable::Chrome));
}

#[test]
fn a_select_draws_its_chrome_and_content_through_the_theme() {
    let mut dialog = select(&nested());
    assert_eq!(
        press(
            &mut dialog,
            &[Act::Enter, Act::Type(String::from("d"))],
            WIDE
        ),
        None
    );
    let drawing = dialog.draw(WIDE, look(AT_REST));
    assert_eq!(variable_at(&drawing, 0, 0), Some(Variable::Chrome));
    assert_eq!(variable_at(&drawing, 0, 4), Some(Variable::Chrome));
    assert_eq!(variable_at(&drawing, 1, 2), Some(Variable::Cursor));
    assert_eq!(variable_at(&drawing, 1, 9), Some(Variable::Cursor));
    assert_eq!(variable_at(&drawing, 2, 2), Some(Variable::Content));
    assert_eq!(variable_at(&drawing, 2, 9), Some(Variable::Marker));
    assert_eq!(variable_at(&drawing, 1, 11), Some(Variable::Chrome));
    assert_eq!(variable_at(&drawing, 1, 13), Some(Variable::Cursor));
    let bottom = drawing.rows.len() - 2;
    assert_eq!(variable_at(&drawing, bottom, 3), Some(Variable::Chrome));
    assert_eq!(variable_at(&drawing, bottom, 5), Some(Variable::Content));
    assert_eq!(
        variable_at(&drawing, bottom + 1, 0),
        Some(Variable::Content)
    );
    assert_eq!(variable_at(&drawing, bottom + 1, 1), Some(Variable::Chrome));
}

#[test]
fn an_entry_under_a_select_draws_to_its_own_width() {
    let wide_field = json!({ "message": "Pick", "options": [
        { "label": "Other…", "value": "other", "fields": [field("x", "A rather long field message")] },
    ] });
    let mut dialog = select(&wide_field);
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    let lines = shown(&dialog, WIDE);
    assert_eq!(lines[0], "╔═ Pick ═╗");
    assert_eq!(lines[3], "┌─ A rather long field message ─┐");
    let narrow_field = json!({ "message": "A select with a long title", "options": [
        { "label": "Other…", "value": "other", "fields": [field("x", "X")] },
    ] });
    let mut narrow = select(&narrow_field);
    assert_eq!(press(&mut narrow, &[Act::Enter], WIDE), None);
    let lines = shown(&narrow, WIDE);
    assert_eq!(lines[0], "╔═ A select with a long title ═╗");
    assert_eq!(lines[3], "┌─ X ─┐");
    assert_eq!(lines[6], " Enter submit · Esc cancel");
    let unhinted = narrow.draw(
        WIDE,
        Look {
            hints: false,
            focused: true,
            now: AT_REST,
        },
    );
    assert_eq!(unhinted.rows.len(), 6);
}

#[test]
fn a_select_lays_itself_out_at_twenty_cells_below_that() {
    let dialog = select(&labelled("Pick", &["an option label wider than twenty"]));
    assert_eq!(shown(&dialog, space(5, 10)), shown(&dialog, space(20, 10)));
    assert_eq!(shown(&dialog, space(20, 10))[1], "║ an option label… ║");
    assert_eq!(dialog.measure(look(AT_REST)), (53, 4));
}

#[test]
fn a_settled_select_takes_no_more_keys() {
    let mut dialog = select(&labelled("Pick", &["a"]));
    assert_eq!(
        press(&mut dialog, &[Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
    assert_eq!(press(&mut dialog, &[Act::Enter, Act::Down], WIDE), None);
    assert_eq!(dialog.due(look(AT_REST)), None);
}

#[test]
fn an_option_without_a_value_resolves_without_one() {
    let mut dialog = select(&json!({ "message": "Pick", "options": [{ "label": "a" }] }));
    assert_eq!(press(&mut dialog, &[Act::Enter], WIDE), None);
    assert_eq!(
        settled(&mut dialog),
        Some(Outcome::Submit(json!({ "values": {}, "selected": [null] })))
    );
}

#[test]
fn a_select_without_key_hints_gives_their_row_to_the_options() {
    let mut dialog = select(&numbered(30));
    let quiet = Look {
        hints: false,
        focused: true,
        now: AT_REST,
    };
    let nine = space(80, 9);
    let drawing = dialog.draw(nine, quiet);
    let lines = text(&drawing);
    assert_eq!(lines.len(), 9);
    assert_eq!(lines[8], "╚═══════ ▼ 23 ╝");
    assert!(lines.iter().all(|line| !line.contains("move")));
    assert_eq!(dialog.act(&Act::PageDown, AT_REST), None);
    let lines = text(&dialog.draw(nine, quiet));
    assert_eq!(lines[1], "║ option 2    ║");
    assert_eq!(lines[7], "║ option 8    ║");
    assert_eq!(
        variable_at(&dialog.draw(nine, quiet), 7, 2),
        Some(Variable::Cursor)
    );
}

#[test]
fn an_entry_collected_without_key_hints_leaves_a_row_more_for_options() {
    let mut request = numbered(30);
    request["options"][0]["fields"] = json!([field("x", "X")]);
    let twelve = space(80, 12);
    for (hints, rows) in [(true, 6), (false, 7)] {
        let look = Look {
            hints,
            focused: true,
            now: AT_REST,
        };
        let mut dialog = select(&request);
        drop(dialog.draw(twelve, look));
        assert_eq!(dialog.act(&Act::Enter, AT_REST), None);
        let lines = text(&dialog.draw(twelve, look));
        assert_eq!(lines.len(), 2 + rows + 3 + usize::from(hints), "{hints}");
        assert_eq!(lines[rows + 2], "┌─ X ─┐");
        assert_eq!(lines.iter().any(|line| line.contains("Enter")), hints);
    }
}

fn carets(dialog: &Dialog, look: Look) -> usize {
    text(&dialog.draw(WIDE, look))
        .iter()
        .map(|line| line.matches(super::entry::CARET).count())
        .sum()
}

#[test]
fn no_line_carries_a_caret_once_it_stops_taking_keys() {
    let unfocused = Look {
        hints: true,
        focused: false,
        now: AT_REST,
    };
    let mut leaf = select(&nested());
    assert_eq!(press(&mut leaf, &[Act::Down, Act::Right], WIDE), None);
    assert_eq!(press(&mut leaf, &typed("x"), WIDE), None);
    assert_eq!(shown(&leaf, WIDE)[6], "│ x█    │");
    assert_eq!(carets(&leaf, unfocused), 0);
    assert_eq!(press(&mut leaf, &[Act::Enter], WIDE), None);
    assert_eq!(shown(&leaf, WIDE)[6], "│ x     │");
    assert_eq!(carets(&leaf, look(AT_REST)), 0);
    let mut filtered = select(&labelled("Pick", &["a", "b"]));
    assert_eq!(press(&mut filtered, &typed("a"), WIDE), None);
    assert_eq!(carets(&filtered, look(AT_REST)), 1);
    assert_eq!(carets(&filtered, unfocused), 0);
    assert_eq!(press(&mut filtered, &[Act::Enter], WIDE), None);
    assert_eq!(carets(&filtered, look(AT_REST)), 0);
    assert_eq!(filtered.due(look(AT_REST)), Some(FLASH / 2));
    let mut cancelled = select(&labelled("Pick", &["a", "b"]));
    assert_eq!(press(&mut cancelled, &typed("a"), WIDE), None);
    assert_eq!(
        press(&mut cancelled, &[Act::Escape], WIDE),
        Some(Outcome::Cancel)
    );
    assert_eq!(carets(&cancelled, look(AT_REST)), 0);
    let mut entered = input(&json!({ "message": "Name" }));
    assert_eq!(
        press(&mut entered, &[Act::Enter], WIDE),
        Some(Outcome::Submit(json!("")))
    );
    assert_eq!(carets(&entered, look(AT_REST)), 0);
}
