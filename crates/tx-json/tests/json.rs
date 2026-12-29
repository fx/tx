use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tx_json::{Name, Object, minified};

fn literal(text: &str) -> Name {
    Name::literal(text).expect("a JSON string")
}

#[test]
fn a_name_of_text_is_its_json_string_and_its_utf_16_units() {
    let name = Name::of("a\"é😀");
    assert_eq!(name.text(), r#""a\"é😀""#);
    assert_eq!(
        name.units(),
        "a\"é😀".encode_utf16().collect::<Vec<_>>().as_slice()
    );
}

#[test]
fn a_name_read_from_json_keeps_its_spelling_and_compares_by_utf_16_units() {
    let unpaired = literal(r#""k\ud800""#);
    assert_eq!(unpaired.text(), r#""k\ud800""#);
    assert_eq!(unpaired.units(), [0x6b, 0xd800]);
    assert_eq!(literal(r#""\uDC00""#).units(), [0xdc00]);
    assert_eq!(literal(r#""\ud83d\ude00""#).units(), Name::of("😀").units());
    assert_eq!(literal(r#""\u0061""#).units(), Name::of("a").units());
    assert_eq!(
        literal(r#""\b\f\n\r\t\"\\\/é""#).units(),
        Name::of("\u{8}\u{c}\n\r\t\"\\/é").units()
    );
    assert_eq!(literal(" \"a\" ").text(), "\"a\"");
    assert_eq!(Name::literal("1"), None);
    assert_eq!(Name::literal("\"open"), None);
}

const MEMBERS: &str = r#" {
  "nested" : [1, {"x": "]}\"\\", "y": [[], {}]}] ,
  "flag":true, "\ud800":"\udc00",
  "number": -1.50e2,
  "nested": "again", "last": null
} "#;

#[test]
fn an_object_keeps_each_member_s_text_and_takes_the_last_of_a_repeated_name() {
    let object = Object::parse(MEMBERS)
        .expect("valid JSON")
        .expect("an object");
    assert_eq!(object.len(), 5);
    assert_eq!(object.get(&Name::of("nested")), Some(r#""again""#));
    assert_eq!(object.get(&Name::of("flag")), Some("true"));
    assert_eq!(object.get(&literal(r#""\uD800""#)), Some(r#""\udc00""#));
    assert_eq!(object.get(&Name::of("number")), Some("-1.50e2"));
    assert_eq!(object.get(&Name::of("last")), Some("null"));
    assert_eq!(object.get(&Name::of("absent")), None);
    assert_eq!(
        object.compact(),
        r#"{"nested":"again","flag":true,"\ud800":"\udc00","number":-1.50e2,"last":null}"#
    );
    let nested = Object::parse(r#"{"n": [1, {"x": "]}\"\\", "y": [[], {}]}], "m": 2}"#)
        .expect("valid JSON")
        .expect("an object");
    assert_eq!(
        nested.get(&Name::of("n")),
        Some(r#"[1, {"x": "]}\"\\", "y": [[], {}]}]"#)
    );
    assert_eq!(nested.get(&Name::of("m")), Some("2"));
}

#[test]
fn only_an_object_is_an_object_and_invalid_json_is_an_error() {
    assert_eq!(Object::parse("[1]").expect("valid JSON"), None);
    assert_eq!(Object::parse("\"x\"").expect("valid JSON"), None);
    assert_eq!(
        Object::parse(" {} ").expect("valid JSON"),
        Some(Object::default())
    );
    assert!(
        Object::parse("{\"a\"")
            .expect_err("invalid JSON")
            .to_string()
            .starts_with("EOF while parsing")
    );
}

#[test]
fn members_are_set_replaced_removed_and_kept_in_order() {
    let mut object = Object::default();
    assert!(object.is_empty());
    assert_eq!(object.text(0), "{}");
    object.set(Name::of("b"), String::from("1"));
    object.set(literal(r#""\u0061""#), String::from("[ 2 ]"));
    object.set(Name::of("b"), String::from("3"));
    assert_eq!(object.compact(), r#"{"b":3,"\u0061":[2]}"#);
    assert_eq!(object.text(0), "{\n  \"b\": 3,\n  \"\\u0061\": [ 2 ]\n}");
    assert_eq!(
        object.text(1),
        "{\n    \"b\": 3,\n    \"\\u0061\": [ 2 ]\n  }"
    );
    assert!(object.remove(&Name::of("a")));
    assert!(!object.remove(&Name::of("a")));
    object.set(Name::of("c"), String::from("4"));
    assert!(object.retain(|name| name.units() != Name::of("b").units()));
    assert!(!object.retain(|_| true));
    assert_eq!(object.compact(), r#"{"c":4}"#);
}

#[test]
fn minifying_drops_only_the_space_between_tokens() {
    assert_eq!(
        minified(" { \"a b\" : [ 1 , \"\\\" x\\\\\" , \"\\ud800 \" ] }\n"),
        r#"{"a b":[1,"\" x\\","\ud800 "]}"#
    );
}

#[test]
fn spreading_puts_each_member_on_its_own_line_with_its_value_compact() {
    let object = Object::parse(r#"{"a": [ 1, { "b" : [] } ], "\ud800": "x y"}"#)
        .expect("valid JSON")
        .expect("an object");
    assert_eq!(
        object.spread(2),
        "{\n      \"a\": [1,{\"b\":[]}],\n      \"\\ud800\": \"x y\"\n    }"
    );
    assert_eq!(Object::default().spread(2), "{}");
    let plain = Object::parse(r#"{"a": [ 1, { "b" : [] } ], "c": "x y"}"#)
        .expect("valid JSON")
        .expect("an object");
    let reparsed: Value = serde_json::from_str(&plain.spread(0)).expect("JSON");
    assert_eq!(reparsed, json!({ "a": [1, { "b": [] }], "c": "x y" }));
}

#[test]
fn an_object_of_many_members_is_parsed_and_rewritten_in_linear_time() {
    let members: Vec<String> = (0..100_000)
        .map(|index| format!("\"k{index}\":{index}"))
        .collect();
    let text = format!("{{{},\"k0\":\"last\"}}", members.join(","));
    let started = Instant::now();
    let mut object = Object::parse(&text)
        .expect("valid JSON")
        .expect("an object");
    for index in (0..100_000).step_by(7) {
        assert!(object.get(&Name::of(&format!("k{index}"))).is_some());
        object.set(Name::of(&format!("n{index}")), String::from("0"));
    }
    let rewritten = object.compact();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(object.len(), 100_000 + 100_000_usize.div_ceil(7));
    assert!(rewritten.starts_with("{\"k0\":\"last\",\"k1\":1,"));
}

#[test]
fn a_quote_ends_a_string_only_after_an_even_number_of_backslashes() {
    let source = r#"{ "a\\\" b" : [ "é\\\" ] 中", "😀\\\\" ], "tail": 1 }"#;
    let compact = r#"{"a\\\" b":["é\\\" ] 中","😀\\\\"],"tail":1}"#;
    let object = Object::parse(source).expect("JSON").expect("an object");
    assert_eq!(object.get(&Name::of("tail")), Some("1"));
    assert_eq!(object.compact(), compact);
    assert_eq!(minified(source), compact);
    let open = r#""é\" still open "#;
    assert_eq!(minified(open), open);
    assert!(Object::parse(&format!("{{\"key\":{open}}}")).is_err());
}
