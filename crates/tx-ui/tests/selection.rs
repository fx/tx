use std::{fs, rc::Rc, time::Duration};

use serde_json::{Value, json};
use tx_plugin::{Desktop, Limits, Plugin, block_on};
use tx_ui::{
    Aim, Button, Clock, Color, Frame, Keyed, Launch, Modifier, Modifiers, Pointer, Pointing, Press,
    Reach, Rect, Released, Reserved, Selection, Session, Shape, Size, Spot, Theme, layout,
    lone_modifier, press, validate,
};

const BOXES: Size = Size {
    columns: 30,
    rows: 4,
};

fn frame(value: &Value, size: Size) -> Frame {
    let description = validate(value, &[]).expect("the description is valid");
    layout(&description.root, size, &Theme::DEFAULT)
}

fn boxes() -> Frame {
    frame(
        &json!({ "type": "row", "children": [
            { "type": "box", "width": 12, "children": [{ "type": "text", "text": "left 中x" }] },
            { "type": "box", "width": 12, "children": [{ "type": "text", "text": "right one" }] },
        ] }),
        BOXES,
    )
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

fn alt(at: Spot) -> Pointing {
    Pointing {
        modifiers: Modifiers::default().with(Modifier::Alt, true),
        ..primary(at, 1)
    }
}

fn drag(pointer: &mut Pointer, shown: &Frame, from: Pointing, to: Spot) -> Option<Released> {
    pointer.pressed(None, from);
    pointer.moved(Some(to));
    pointer.released(
        Some(shown),
        Pointing {
            at: Some(to),
            ..from
        },
    )
}

fn clicks(pointer: &mut Pointer, shown: &Frame, at: Spot, count: u32) -> Option<Released> {
    pointer.pressed(None, primary(at, count));
    pointer.released(Some(shown), primary(at, count))
}

fn copy(text: &str) -> Option<Released> {
    (!text.is_empty()).then(|| Released::Copy(text.to_owned()))
}

fn ctrl_shift_c() -> Press {
    let held = Modifiers::default()
        .with(Modifier::Ctrl, true)
        .with(Modifier::Shift, true);
    press("c", None, held).expect("a key the table knows")
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a key the table knows")
}

#[test]
fn a_selection_across_boxes_leaves_the_frames_out() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(0, 1), 1), spot(29, 1)),
        copy(" left 中x    right one")
    );
    assert_eq!(
        pointer.selected(BOXES),
        [Rect {
            x: 0,
            y: 1,
            width: 30,
            height: 1,
        }]
    );
}

#[test]
fn a_backward_drag_selects_what_a_forward_drag_does() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    let backward = drag(&mut pointer, &shown, primary(spot(19, 1), 1), spot(1, 1));
    let cells = pointer.selected(BOXES);
    assert_eq!(backward, copy("left 中x    right o"));
    let forward = drag(&mut pointer, &shown, primary(spot(1, 1), 1), spot(19, 1));
    assert_eq!(forward, backward);
    assert_eq!(pointer.selected(BOXES), cells);
    let down = drag(&mut pointer, &shown, primary(spot(20, 0), 1), spot(3, 2));
    let rows = pointer.selected(BOXES);
    assert_eq!(down, copy("\n left 中x    right one\n"));
    assert_eq!(
        rows,
        [
            Rect {
                x: 20,
                y: 0,
                width: 10,
                height: 1,
            },
            Rect {
                x: 0,
                y: 1,
                width: 30,
                height: 1,
            },
            Rect {
                x: 0,
                y: 2,
                width: 4,
                height: 1,
            },
        ]
    );
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(3, 2), 1), spot(20, 0)),
        down
    );
    assert_eq!(pointer.selected(BOXES), rows);
}

#[test]
fn a_rectangle_takes_the_same_columns_on_every_row_from_any_corner() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    let corners = [
        (spot(1, 0), spot(4, 2)),
        (spot(4, 2), spot(1, 0)),
        (spot(4, 0), spot(1, 2)),
        (spot(1, 2), spot(4, 0)),
    ];
    for (from, to) in corners {
        assert_eq!(
            drag(&mut pointer, &shown, alt(from), to),
            copy("\nleft\n"),
            "{from:?} to {to:?}"
        );
        assert_eq!(
            pointer.selected(BOXES),
            (0..3)
                .map(|row| Rect {
                    x: 1,
                    y: row,
                    width: 4,
                    height: 1,
                })
                .collect::<Vec<_>>()
        );
    }
    let sideways = Pointing {
        modifiers: Modifiers::default()
            .with(Modifier::Alt, true)
            .with(Modifier::Shift, true),
        ..primary(spot(14, 1), 1)
    };
    assert_eq!(
        drag(&mut pointer, &shown, sideways, spot(13, 2)),
        copy("ri\n")
    );
}

#[test]
fn box_drawing_characters_in_text_are_copied_and_belong_to_words() {
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "box", "width": 20, "children": [{ "type": "text", "text": "a─b │ c" }] },
        ] }),
        Size {
            columns: 30,
            rows: 3,
        },
    );
    let mut pointer = Pointer::default();
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(0, 1), 1), spot(29, 1)),
        copy(" a─b │ c")
    );
    assert_eq!(clicks(&mut pointer, &shown, spot(1, 1), 1), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(1, 1), 2), copy("a─b"));
    assert_eq!(clicks(&mut pointer, &shown, spot(5, 1), 2), copy("│"));
    assert_eq!(clicks(&mut pointer, &shown, spot(0, 1), 2), None);
    assert_eq!(pointer.selection(), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(4, 0), 2), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(19, 1), 2), None);
    assert_eq!(pointer.selection(), None);
}

#[test]
fn a_spinner_copies_as_a_space_and_bounds_a_word_but_a_plugin_s_own_glyph_does_not() {
    let shown = frame(
        &json!({ "type": "row", "children": [
            { "type": "text", "text": "load" },
            { "type": "spinner" },
            { "type": "text", "text": "ing ◐x" },
            { "type": "spinner" },
        ] }),
        Size {
            columns: 12,
            rows: 1,
        },
    );
    assert_eq!(shown.text(), ["load◐ing ◐x◐"]);
    let mut pointer = Pointer::default();
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(0, 0), 1), spot(11, 0)),
        copy("load ing ◐x")
    );
    assert_eq!(clicks(&mut pointer, &shown, spot(1, 0), 2), copy("load"));
    assert_eq!(clicks(&mut pointer, &shown, spot(6, 0), 2), copy("ing"));
    assert_eq!(clicks(&mut pointer, &shown, spot(9, 0), 2), copy("◐x"));
    assert_eq!(clicks(&mut pointer, &shown, spot(4, 0), 2), None);
    assert_eq!(pointer.selection(), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(11, 0), 2), None);
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(4, 0), 1), spot(4, 0)),
        None
    );
}

#[test]
fn a_double_click_takes_a_word_and_a_triple_click_the_row() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    assert_eq!(clicks(&mut pointer, &shown, spot(15, 1), 1), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(15, 1), 2), copy("right"));
    assert_eq!(
        pointer.selection(),
        Some(Selection {
            anchor: spot(13, 1),
            head: spot(17, 1),
            shape: Shape::Stream,
        })
    );
    assert_eq!(
        clicks(&mut pointer, &shown, spot(15, 1), 3),
        copy(" left 中x    right one")
    );
    assert_eq!(clicks(&mut pointer, &shown, spot(3, 1), 2), copy("left"));
    assert_eq!(clicks(&mut pointer, &shown, spot(6, 1), 2), copy("中x"));
    assert_eq!(clicks(&mut pointer, &shown, spot(7, 1), 2), copy("中x"));
    assert_eq!(
        clicks(&mut pointer, &shown, spot(8, 1), 4),
        copy(" left 中x    right one")
    );
    assert_eq!(clicks(&mut pointer, &shown, spot(5, 2), 3), None);
    assert_eq!(
        pointer.selected(BOXES),
        [Rect {
            x: 0,
            y: 2,
            width: 30,
            height: 1,
        }]
    );
}

#[test]
fn only_an_ordinary_space_bounds_a_word_or_is_trimmed() {
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "text", "text": "ab\u{3000}cd ef" },
            { "type": "text", "text": "no\u{a0}break\u{2003}em x\u{a0}" },
        ] }),
        Size {
            columns: 20,
            rows: 2,
        },
    );
    let mut pointer = Pointer::default();
    for column in [1, 2, 3, 4] {
        assert_eq!(
            clicks(&mut pointer, &shown, spot(column, 0), 2),
            copy("ab\u{3000}cd"),
            "{column}"
        );
    }
    assert_eq!(clicks(&mut pointer, &shown, spot(6, 0), 2), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(7, 0), 2), copy("ef"));
    assert_eq!(
        clicks(&mut pointer, &shown, spot(2, 1), 2),
        copy("no\u{a0}break\u{2003}em")
    );
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(12, 1), 1), spot(19, 1)),
        copy("x\u{a0}")
    );
    assert_eq!(
        clicks(&mut pointer, &shown, spot(13, 1), 3),
        copy("no\u{a0}break\u{2003}em x\u{a0}")
    );
}

#[test]
fn half_a_wide_character_copies_as_what_the_cells_show() {
    let size = Size {
        columns: 10,
        rows: 1,
    };
    let over = frame(
        &json!({ "type": "layer", "children": [
            { "type": "text", "text": "中文" },
            { "type": "text", "text": "x" },
        ] }),
        size,
    );
    let beside = frame(
        &json!({ "type": "layer", "children": [
            { "type": "text", "text": "中文" },
            { "type": "row", "padX": 1, "children": [{ "type": "text", "text": "y" }] },
        ] }),
        size,
    );
    let mut pointer = Pointer::default();
    assert_eq!(
        drag(&mut pointer, &over, primary(spot(0, 0), 1), spot(1, 0)),
        copy("x")
    );
    assert_eq!(
        drag(&mut pointer, &beside, primary(spot(0, 0), 1), spot(1, 0)),
        copy(" y")
    );
    for (from, to, copied) in [(3, 3, "文"), (2, 2, "文"), (3, 5, "文"), (1, 2, "y文")] {
        pointer.pressed(None, primary(spot(from, 0), 1));
        pointer.moved(Some(spot(9, 0)));
        pointer.moved(Some(spot(to, 0)));
        assert_eq!(
            pointer.released(Some(&beside), primary(spot(to, 0), 1)),
            copy(copied),
            "{from} to {to}"
        );
    }
}

#[test]
fn ctrl_shift_c_copies_the_selection_and_any_other_key_clears_it() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(None)
    );
    drag(&mut pointer, &shown, primary(spot(13, 1), 1), spot(17, 1));
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(Some(String::from("right")))
    );
    assert_eq!(
        pointer.key(None, Some(&ctrl_shift_c())),
        Keyed::Copied(None)
    );
    assert!(pointer.selection().is_some());
    assert_eq!(
        pointer.key(Some(&shown), Some(&key("down"))),
        Keyed::Delivered
    );
    assert_eq!(pointer.selection(), None);
    assert_eq!(pointer.selected(BOXES), []);
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(None)
    );
    for reserved in [Reserved::Home, Reserved::Reload, Reserved::Quit] {
        drag(&mut pointer, &shown, primary(spot(13, 1), 1), spot(17, 1));
        assert_eq!(
            pointer.key(Some(&shown), Some(&Press::Reserved(reserved))),
            Keyed::Delivered
        );
        assert_eq!(pointer.selection(), None);
    }
    drag(&mut pointer, &shown, primary(spot(0, 2), 1), spot(29, 2));
    assert!(pointer.selection().is_some());
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(None)
    );
}

#[test]
fn a_key_the_table_does_not_know_clears_the_selection_and_a_modifier_alone_is_no_key() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    for name in [
        "shift", "control", "alt", "platform", "function", "capslock", "compose", "process",
    ] {
        assert!(lone_modifier(name), "{name}");
        assert_eq!(press(name, None, Modifiers::default()), None);
    }
    for name in ["printscreen", "c", "f25", "", "shiftlock"] {
        assert!(!lone_modifier(name), "{name}");
    }
    drag(&mut pointer, &shown, primary(spot(13, 1), 1), spot(17, 1));
    assert_eq!(press("printscreen", None, Modifiers::default()), None);
    assert_eq!(pointer.key(Some(&shown), None), Keyed::Delivered);
    assert_eq!(pointer.selection(), None);
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(None)
    );
}

#[test]
fn a_click_without_moving_or_a_new_selection_clears_the_last() {
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "text", "text": "plain words" },
            { "type": "text", "text": "open", "click": "open" },
        ] }),
        Size {
            columns: 20,
            rows: 3,
        },
    );
    let mut pointer = Pointer::default();
    drag(&mut pointer, &shown, primary(spot(0, 0), 1), spot(4, 0));
    pointer.pressed(None, primary(spot(8, 0), 1));
    assert!(pointer.selection().is_some());
    assert_eq!(pointer.released(Some(&shown), primary(spot(8, 0), 1)), None);
    assert_eq!(pointer.selection(), None);
    drag(&mut pointer, &shown, primary(spot(0, 0), 1), spot(4, 0));
    assert_eq!(
        clicks(&mut pointer, &shown, spot(1, 1), 1),
        Some(Released::Click(Aim::Click {
            screen: None,
            at: spot(1, 1),
            click: Some(String::from("open")),
            count: 1,
            seen: None,
        }))
    );
    assert_eq!(pointer.selection(), None);
    drag(&mut pointer, &shown, primary(spot(0, 0), 1), spot(4, 0));
    let first = pointer.selection();
    pointer.pressed(None, primary(spot(6, 0), 1));
    assert_eq!(pointer.selection(), first);
    pointer.moved(Some(spot(10, 0)));
    assert_ne!(pointer.selection(), first);
    assert_eq!(
        pointer.released(Some(&shown), primary(spot(10, 0), 1)),
        copy("words")
    );
}

#[test]
fn a_double_or_triple_click_over_a_target_is_a_click_with_its_count() {
    let shown = frame(
        &json!({ "type": "col", "children": [
            { "type": "row", "click": "row:3", "children": [{ "type": "text", "text": "open the row" }] },
        ] }),
        Size {
            columns: 20,
            rows: 2,
        },
    );
    let mut pointer = Pointer::default();
    for count in 1..=3 {
        assert_eq!(
            clicks(&mut pointer, &shown, spot(2, 0), count),
            Some(Released::Click(Aim::Click {
                screen: None,
                at: spot(2, 0),
                click: Some(String::from("row:3")),
                count,
                seen: None,
            }))
        );
        assert_eq!(pointer.selection(), None);
    }
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(0, 0), 1), spot(3, 0)),
        copy("open")
    );
}

#[test]
fn the_selection_keeps_its_cells_across_descriptions_and_is_cut_to_a_smaller_screen() {
    let size = Size {
        columns: 20,
        rows: 4,
    };
    let text = |words: &[&str], size: Size| {
        let children: Vec<Value> = words
            .iter()
            .map(|word| json!({ "type": "text", "text": word }))
            .collect();
        frame(&json!({ "type": "col", "children": children }), size)
    };
    let before = text(&["alpha beta", "gamma"], size);
    let mut pointer = Pointer::default();
    assert_eq!(
        drag(&mut pointer, &before, primary(spot(6, 0), 1), spot(2, 3)),
        copy("beta\ngamma\n\n")
    );
    let after = text(&["one two three", "four", "five"], size);
    assert_eq!(
        pointer.key(Some(&after), Some(&ctrl_shift_c())),
        Keyed::Copied(Some(String::from("o three\nfour\nfive\n")))
    );
    let smaller = Size {
        columns: 5,
        rows: 2,
    };
    let cut = text(&["one two three", "four", "five"], smaller);
    assert_eq!(
        pointer.selected(smaller),
        [Rect {
            x: 0,
            y: 1,
            width: 5,
            height: 1,
        }]
    );
    assert_eq!(
        pointer.key(Some(&cut), Some(&ctrl_shift_c())),
        Keyed::Copied(Some(String::from("four")))
    );
    let empty = Size {
        columns: 0,
        rows: 0,
    };
    assert_eq!(pointer.selected(empty), []);
    assert_eq!(
        pointer.key(Some(&text(&[], empty)), Some(&ctrl_shift_c())),
        Keyed::Copied(None)
    );
}

#[test]
fn a_drag_follows_the_pointer_back_to_the_cell_pressed_and_holds_while_it_is_outside() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    pointer.pressed(None, primary(spot(1, 1), 1));
    pointer.moved(Some(spot(4, 1)));
    pointer.moved(None);
    assert_eq!(
        pointer.selected(BOXES),
        [Rect {
            x: 1,
            y: 1,
            width: 4,
            height: 1,
        }]
    );
    pointer.moved(Some(spot(1, 1)));
    assert_eq!(
        pointer.released(
            Some(&shown),
            Pointing {
                at: None,
                ..primary(spot(1, 1), 1)
            }
        ),
        copy("l")
    );
    pointer.pressed(None, primary(spot(1, 1), 1));
    pointer.moved(Some(spot(4, 1)));
    pointer.lifted();
    assert_eq!(pointer.released(Some(&shown), primary(spot(4, 1), 1)), None);
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(Some(String::from("left")))
    );
    let other = Pointing {
        button: Button::Other,
        ..primary(spot(13, 1), 1)
    };
    pointer.pressed(None, other);
    pointer.moved(Some(spot(17, 1)));
    assert_eq!(pointer.released(Some(&shown), other), None);
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(Some(String::from("left")))
    );
}

#[derive(Clone, Default)]
struct Still;

impl Clock for Still {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

#[test]
fn selecting_works_while_pointer_events_are_held_and_copies_a_diagnostic() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::write(
        directory.path().join("index.ts"),
        "tx.mount({ view: (): Node => { throw new Error(\"the view broke at 42\"); } });\n",
    )
    .expect("the entry is written");
    let session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: Plugin {
                marketplace: directory.path().to_path_buf(),
                entry: String::from("index.ts"),
                ..Plugin::default()
            },
            name: String::from("broken"),
            args: Vec::new(),
        },
        Rc::new(Still),
        Size {
            columns: 60,
            rows: 10,
        },
    ));
    assert!(session.holds_pointer());
    let shown = session.frame();
    let row = shown
        .text()
        .iter()
        .position(|line| line.contains("the view broke at 42"))
        .expect("the diagnostic shows the message");
    let mut pointer = Pointer::default();
    let reach = Reach {
        screen: session.screen(),
        held: true,
        ..Reach::default()
    };
    assert_eq!(pointer.receive(reach), None);
    let line = shown.text()[row].clone();
    let column = line[..line.find("broke").expect("the word")]
        .chars()
        .count();
    let at = spot(
        u16::try_from(column).expect("a column"),
        u16::try_from(row).expect("a row"),
    );
    assert_eq!(clicks(&mut pointer, shown, at, 1), None);
    assert_eq!(clicks(&mut pointer, shown, at, 2), copy("broke"));
    assert_eq!(clicks(&mut pointer, shown, at, 3), copy(&line));
    assert_eq!(pointer.highlight(shown), None);
}

#[test]
fn a_target_beneath_a_hold_is_selected_like_any_text() {
    let shown = frame(
        &json!({ "type": "text", "text": "open it", "click": "open" }),
        Size {
            columns: 20,
            rows: 1,
        },
    );
    let mut pointer = Pointer::default();
    let held = Reach {
        held: true,
        ..Reach::default()
    };
    assert_eq!(pointer.receive(held), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(1, 0), 1), None);
    assert_eq!(clicks(&mut pointer, &shown, spot(1, 0), 2), copy("open"));
    assert_eq!(
        drag(&mut pointer, &shown, primary(spot(0, 0), 1), spot(6, 0)),
        copy("open it")
    );
    pointer.pressed(None, primary(spot(1, 0), 2));
    assert_eq!(pointer.receive(Reach::default()), None);
    assert_eq!(pointer.released(Some(&shown), primary(spot(1, 0), 2)), None);
    assert_eq!(pointer.selection(), None);
    pointer.pressed(None, primary(spot(1, 0), 1));
    assert_eq!(pointer.receive(held), None);
    pointer.moved(Some(spot(3, 0)));
    assert_eq!(pointer.receive(Reach::default()), None);
    assert_eq!(
        pointer.released(Some(&shown), primary(spot(3, 0), 1)),
        copy("pen")
    );
}

#[test]
fn ctrl_shift_c_never_reaches_a_plugin_whatever_would_receive_it() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::write(
        directory.path().join("index.ts"),
        "const keys: string[] = [];\ntx.mount({ view: () => ({ type: \"text\", text: keys.join(\" \") || \"none\" }), key: (key: Key) => { keys.push(key.key); } });\n",
    )
    .expect("the entry is written");
    let mut session = block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: Plugin {
                marketplace: directory.path().to_path_buf(),
                entry: String::from("index.ts"),
                ..Plugin::default()
            },
            name: String::from("keys"),
            args: Vec::new(),
        },
        Rc::new(Still),
        Size {
            columns: 20,
            rows: 1,
        },
    ));
    let mut pointer = Pointer::default();
    for pressed in [ctrl_shift_c(), key("a"), ctrl_shift_c()] {
        if pointer.key(Some(session.frame()), Some(&pressed)) == Keyed::Delivered {
            block_on(session.press(&pressed));
        }
    }
    block_on(session.press(&ctrl_shift_c()));
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    block_on(session.press(&press("c", None, ctrl).expect("a key the table knows")));
    assert_eq!(session.frame().text()[0], "a c");
}

#[test]
fn the_selection_highlight_is_the_dimmed_colour_at_thirty_percent() {
    let selection = Theme::DEFAULT.highlights.selection;
    assert_eq!(selection.colour, Color::grey(0x8a));
    assert_eq!(selection.percent, 30);
    assert_eq!(selection.rgba(), 0x8a8a_8a4d);
    let alpha = f64::from(selection.rgba() & 0xff) / 255.0;
    let beneath = f64::from(Theme::DEFAULT.background.red);
    let blended = beneath + (f64::from(selection.colour.red) - beneath) * alpha;
    assert!((blended.round() - f64::from(0x36_u8)).abs() < 1.0);
}

#[test]
fn a_release_with_no_frame_shown_ends_the_press_and_copies_nothing() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    pointer.pressed(None, primary(spot(1, 1), 2));
    assert_eq!(pointer.released(None, primary(spot(1, 1), 2)), None);
    assert_eq!(pointer.selection(), None);
    pointer.pressed(None, primary(spot(1, 1), 1));
    pointer.moved(Some(spot(4, 1)));
    assert_eq!(pointer.released(None, primary(spot(4, 1), 1)), None);
    assert_eq!(pointer.released(Some(&shown), primary(spot(4, 1), 1)), None);
    assert_eq!(
        pointer.key(Some(&shown), Some(&ctrl_shift_c())),
        Keyed::Copied(Some(String::from("left")))
    );
}

#[test]
fn a_paste_or_a_paste_shortcut_clears_the_selection_and_is_still_delivered() {
    let shown = boxes();
    let mut pointer = Pointer::default();
    let ctrl_v = press(
        "v",
        Some("v"),
        Modifiers::default().with(Modifier::Ctrl, true),
    )
    .expect("a key the table knows");
    for pressed in [ctrl_v, Press::Paste(String::from("ab"))] {
        drag(&mut pointer, &shown, primary(spot(13, 1), 1), spot(17, 1));
        assert!(pointer.selection().is_some());
        assert_eq!(pointer.key(Some(&shown), Some(&pressed)), Keyed::Delivered);
        assert_eq!(pointer.selection(), None);
    }
}
