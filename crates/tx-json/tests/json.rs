use serde_json::{Value, json};
use tx_json::{Name, Object, indented, minified};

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
fn indenting_matches_serde_s_pretty_form_at_each_depth() {
    let value = json!({ "a": [1, { "b": {}, "c": [] }], "d": "x, y: {z} [w]", "e": { "f": null } });
    let pretty = serde_json::to_string_pretty(&value).expect("pretty");
    for depth in [0, 1, 3] {
        assert_eq!(
            indented(&value.to_string(), depth),
            pretty.replace('\n', &format!("\n{}", "  ".repeat(depth + 1)))
        );
    }
    assert_eq!(indented("1.50e2", 0), "1.50e2");
    assert_eq!(indented(" [ ] ", 0), "[]");
    assert_eq!(
        indented(r#"{"\ud800":["\udc00"]}"#, 0),
        "{\n    \"\\ud800\": [\n      \"\\udc00\"\n    ]\n  }"
    );
    let reparsed: Value = serde_json::from_str(&indented(&value.to_string(), 2)).expect("JSON");
    assert_eq!(reparsed, value);
}
