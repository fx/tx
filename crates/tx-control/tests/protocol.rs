use std::time::Duration;

use tx_control::{Command, Reply, Status, escape, line, most, parse, unescape};
use tx_ui::{Key, Modifier, Modifiers, Press, Reserved, Size};

fn key(name: &str, typed: Option<&str>, modifiers: Modifiers) -> Press {
    Press::Key(Key {
        key: name.to_owned(),
        char: typed.map(str::to_owned),
        modifiers,
        seen: None,
    })
}

fn pressed(line: &str) -> Vec<Press> {
    match parse(line) {
        Ok(Command::Press(presses)) => presses,
        other => panic!("{line:?} is not a press: {other:?}"),
    }
}

fn refused(line: &str) -> String {
    parse(line).expect_err("the command is refused")
}

fn shift() -> Modifiers {
    Modifiers::default().with(Modifier::Shift, true)
}

#[test]
fn escapes_round_trip_and_any_other_backslash_is_refused() {
    let text = "a\\b\nc\rd\te";
    assert_eq!(escape(text), "a\\\\b\\nc\\rd\\te");
    assert_eq!(unescape(&escape(text)), Ok(text.to_owned()));
    assert_eq!(unescape("plain"), Ok(String::from("plain")));
    assert_eq!(
        unescape("a\\qb"),
        Err(String::from(
            "\\q is not an escape: write \\\\, \\n, \\r or \\t"
        ))
    );
    assert_eq!(
        unescape("end\\"),
        Err(String::from("a backslash ends the line"))
    );
}

#[test]
fn a_key_names_a_character_or_a_named_key_with_modifiers_each_at_most_once() {
    assert_eq!(
        pressed("key enter"),
        [key("enter", None, Modifiers::default())]
    );
    assert_eq!(
        pressed("key a"),
        [key("a", Some("a"), Modifiers::default())]
    );
    assert_eq!(pressed("key a shift"), [key("a", Some("A"), shift())]);
    assert_eq!(
        pressed("key A"),
        [key("a", Some("a"), Modifiers::default())]
    );
    assert_eq!(
        pressed("key space"),
        [key("space", Some(" "), Modifiers::default())]
    );
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    assert_eq!(pressed("key a ctrl"), [key("a", None, ctrl)]);
    assert_eq!(
        pressed("key space alt"),
        [key(
            "space",
            None,
            Modifiers::default().with(Modifier::Alt, true)
        )]
    );
    let all = ctrl
        .with(Modifier::Alt, true)
        .with(Modifier::Shift, true)
        .with(Modifier::Meta, true);
    assert_eq!(
        pressed("key f5 meta shift alt ctrl"),
        [key("f5", None, all)]
    );
    assert_eq!(
        pressed("key é"),
        [key("é", Some("é"), Modifiers::default())]
    );
}

#[test]
fn reserved_keys_and_shortcuts_are_the_window_s() {
    assert_eq!(pressed("key f8"), [Press::Reserved(Reserved::Reload)]);
    assert_eq!(pressed("key f9"), [Press::Reserved(Reserved::Home)]);
    assert_eq!(pressed("key f10"), [Press::Reserved(Reserved::Quit)]);
    assert_eq!(
        pressed("key c ctrl shift"),
        [Press::Reserved(Reserved::Copy)]
    );
    assert_eq!(pressed("key v ctrl"), [Press::Pasting]);
    assert_eq!(pressed("key insert shift"), [Press::Pasting]);
}

#[test]
fn an_unknown_key_or_modifier_a_repeated_one_or_a_missing_name_is_refused() {
    assert_eq!(refused("key enter hyper"), "unknown modifier \"hyper\"");
    assert_eq!(
        refused("key enter ctrl ctrl"),
        "the modifier ctrl is given twice"
    );
    assert_eq!(refused("key back"), "unknown key \"back\"");
    assert_eq!(refused("key Enter"), "unknown key \"Enter\"");
    assert_eq!(refused("key \\n"), "unknown key \"\\n\"");
    assert_eq!(refused("key"), "key needs the name of a key");
    assert_eq!(refused("key enter  ctrl"), "unknown modifier \"\"");
    assert_eq!(
        refused("key \\q"),
        "\\q is not an escape: write \\\\, \\n, \\r or \\t"
    );
}

#[test]
fn typed_text_becomes_one_press_a_character() {
    assert_eq!(
        pressed("type aB 1\\n\\t"),
        [
            key("a", Some("a"), Modifiers::default()),
            key("b", Some("B"), shift()),
            key("space", Some(" "), Modifiers::default()),
            key("1", Some("1"), Modifiers::default()),
            key("enter", None, Modifiers::default()),
            key("tab", None, Modifiers::default()),
        ]
    );
    assert_eq!(pressed("type"), []);
    assert_eq!(pressed("type "), []);
    assert_eq!(pressed("type a  b").len(), 4);
    assert_eq!(
        refused("type a\\rb"),
        "type cannot carry the control character U+000D"
    );
    assert_eq!(
        refused("type a\u{1b}"),
        "type cannot carry the control character U+001B"
    );
}

#[test]
fn a_paste_carries_its_text_whole() {
    assert_eq!(
        pressed("paste one\\ntwo  three"),
        [Press::Paste(String::from("one\ntwo  three"))]
    );
    assert_eq!(pressed("paste"), [Press::Paste(String::new())]);
    assert_eq!(
        refused("paste a\\qb"),
        "\\q is not an escape: write \\\\, \\n, \\r or \\t"
    );
}

#[test]
fn a_size_is_two_whole_numbers_from_1_to_1000() {
    assert_eq!(
        parse("size 120 40"),
        Ok(Command::Size(Size {
            columns: 120,
            rows: 40
        }))
    );
    assert_eq!(
        parse("size 1 1000"),
        Ok(Command::Size(Size {
            columns: 1,
            rows: 1000
        }))
    );
    assert_eq!(refused("size 0 24"), "0 is outside 1 to 1000");
    assert_eq!(refused("size 80 1001"), "1001 is outside 1 to 1000");
    assert_eq!(
        refused("size 80"),
        "size takes a number of columns and a number of rows"
    );
    assert_eq!(
        refused("size 80 24 1"),
        "size takes a number of columns and a number of rows"
    );
    assert_eq!(refused("size +80 24"), "\"+80\" is not a whole number");
    assert_eq!(refused("size 80 x"), "\"x\" is not a whole number");
    assert_eq!(
        refused("size 80 99999999999999999999999"),
        "\"99999999999999999999999\" is not a whole number"
    );
    assert_eq!(
        refused("size"),
        "size takes a number of columns and a number of rows"
    );
}

#[test]
fn a_wait_takes_a_quiet_time_and_a_longest_time_with_defaults() {
    let wait = |quiet, most| Command::Wait {
        quiet: Duration::from_millis(quiet),
        most: Duration::from_millis(most),
    };
    assert_eq!(parse("wait"), Ok(wait(250, 10_000)));
    assert_eq!(parse("wait 0"), Ok(wait(0, 10_000)));
    assert_eq!(parse("wait 100 600000"), Ok(wait(100, 600_000)));
    assert_eq!(refused("wait 100 600001"), "600001 is outside 0 to 600000");
    assert_eq!(
        refused("wait 1 2 3"),
        "wait takes at most a quiet time and a longest time"
    );
    assert_eq!(refused("wait -1"), "\"-1\" is not a whole number");
}

#[test]
fn bare_commands_take_no_arguments_and_unknown_verbs_are_refused() {
    assert_eq!(parse("screen"), Ok(Command::Screen));
    assert_eq!(parse("stats"), Ok(Command::Stats));
    assert_eq!(parse("effects"), Ok(Command::Effects));
    assert_eq!(parse("quit"), Ok(Command::Quit));
    assert_eq!(refused("screen now"), "screen takes no arguments");
    assert_eq!(refused("quit "), "quit takes no arguments");
    assert_eq!(refused("scr"), "unknown command \"scr\"");
    assert_eq!(refused(""), "unknown command \"\"");
    assert_eq!(refused("screen\r"), "unknown command \"screen\\r\"");
}

#[test]
fn a_reply_is_a_status_line_and_its_lines() {
    assert_eq!(Reply::ok(Vec::new()).encode(), b"ok\n");
    assert_eq!(
        Reply::ok(vec![String::from("a"), String::new()]).encode(),
        b"ok\na\n\n"
    );
    assert_eq!(Reply::busy(vec![String::from("x")]).encode(), b"busy\nx\n");
    let error = Reply::error("unknown command \"scr\"");
    assert_eq!(
        error.status,
        Status::Error(String::from("unknown command \"scr\""))
    );
    assert_eq!(error.encode(), b"error unknown command \"scr\"\n");
}

#[test]
fn a_client_joins_its_arguments_escaped_and_waits_longer_for_a_wait() {
    let arguments = |words: &[&str]| {
        words
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        line(&arguments(&["paste", "a b\nc\\"])),
        "paste a b\\nc\\\\\n"
    );
    assert_eq!(line(&arguments(&["screen"])), "screen\n");
    assert_eq!(most(&arguments(&["screen"])), Duration::ZERO);
    assert_eq!(most(&arguments(&["wait"])), Duration::from_millis(10_000));
    assert_eq!(
        most(&arguments(&["wait", "100", "2500"])),
        Duration::from_millis(2_500)
    );
    assert_eq!(
        most(&arguments(&["wait", "100", "x"])),
        Duration::from_millis(10_000)
    );
}
