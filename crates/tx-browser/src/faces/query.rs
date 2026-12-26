use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{Context, Face, fixtures, scenarios::Scenario};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "a query is read back exactly as it was written, after navigate and after loading its address",
        returned,
    ),
    (
        "the address of a query escapes only what it must, and has no ? without pairs",
        readable,
    ),
    (
        "href and navigate take a query of any pairs, and a plugin by name or as an option",
        taken,
    ),
    (
        "half of a surrogate pair in a query and an empty plugin are refused, and the address stays",
        refused,
    ),
    (
        "useQuery draws a component again below memo and pages, for navigate, a followed link, back and forward",
        drawn,
    ),
    (
        "useQuery gives each component an object of its own, the same until the query changes",
        owned,
    ),
    (
        "navigate with keepScroll stays where the page is scrolled to, and without it or by a link the page starts at the top",
        kept,
    ),
    (
        "navigate with keepScroll to the address shown changes no history and draws nothing, and without it loads the page",
        still,
    ),
    (
        "navigate with keepScroll draws a face that changed the address by itself once, and changes no history",
        caught,
    ),
    (
        "navigate with keepScroll to another plugin loads its page, also when the face has put its address in place",
        led,
    ),
    (
        "typing in the middle of a field that rewrites the address keeps the scroll position, the focus and the caret",
        typed,
    ),
    (
        "the manual's field writes the address when typing pauses, and drops what was typed when the query changes",
        paused,
    ),
];

const AT: &str = "location.pathname + location.search";
const STILL: &str = "document.querySelector(\"#still\")?.innerText ?? null";
const READ: &str = "[\"still\", \"below\"].map((name) => JSON.parse(document.querySelector(`#${name}`).innerText))";
const FIELD: &str = "(({ id, value, selectionStart }) => [id, value, selectionStart, scrollY])(document.activeElement)";
const FOUND: &str =
    "[document.querySelector(\"input\")?.value, document.querySelectorAll(\"li\").length]";
const WATCH: &str = "globalThis.events = []; globalThis.drawn = seen.inner.length; navigation.addEventListener(\"navigate\", ({ navigationType }) => events.push(navigationType))";
const WATCHED: &str =
    "[events, history.state, seen.inner.length - drawn, scrollY, history.length - entries, stayed]";
const FIND: &str = "document.querySelector(\"input\")?.focus()";

const QUERIED: &str = r#"import { memo } from "react";
import { href, navigate, pages, useQuery } from "tx:web";
const seen: Record<string, URLSearchParams[]> = { still: [], below: [], inner: [] };
const together: string[] = [];
Object.assign(globalThis, { href, navigate, seen, together });
const Reader = ({ name }: { name: string }) => {
  const query = useQuery();
  seen[name]?.push(query);
  return <output id={name}>{JSON.stringify([...query])}</output>;
};
const Still = memo(() => <Reader name="still" />);
const Below = memo(() => <Reader name="below" />);
const Field = () => {
  const query = useQuery();
  return (
    <input
      id="field"
      value={query.get("q") ?? ""}
      onChange={({ target }) => {
        const next = new URLSearchParams(query);
        next.set("q", target.value);
        navigate([], { query: next, replace: true, keepScroll: true });
      }}
    />
  );
};
const Page = ({ args }: { args: readonly string[] }) => {
  together.push(`${args.join()}?${useQuery()}`);
  return (
    <div style={{ height: 5000, paddingTop: 2000 }}>
      <Below />
      <Reader name="inner" />
      <Field />
      <a id="link" href="?by=link">link</a>
    </div>
  );
};
const Routes = pages({ "": Page, ":one": Page });
export default ({ args }: { args: readonly string[] }) => <><Still /><Routes args={args} /></>;
"#;

fn exemplified(repository: &Path) -> Result<(String, Value), String> {
    let manual = repository.join("docs/manual/plugins.md");
    let text = fs::read_to_string(&manual)
        .map_err(|error| format!("cannot read {}: {error}", manual.display()))?;
    let (_, rest) = text
        .split_once("\n### Keep state in the address\n")
        .ok_or("the manual has no section about state in the address")?;
    let section = rest.split("\n### ").next().unwrap_or(rest);
    let block = |language: &str| {
        section
            .split_once(&format!("```{language}\n"))
            .and_then(|(_, rest)| rest.split_once("```"))
            .map(|(example, _)| example)
            .ok_or_else(|| format!("the manual has no {language} example of state in the address"))
    };
    let entry = serde_json::from_str(block("json")?)
        .map_err(|error| format!("the manual's entry of state in the address: {error}"))?;
    Ok((block("tsx")?.to_owned(), entry))
}

pub fn write_querying(repository: &Path, root: &Path) -> Result<PathBuf, String> {
    let querying = root.join("querying");
    let (example, entry) = exemplified(repository)?;
    let module = entry["web"]
        .as_str()
        .ok_or("the manual's entry of state in the address names no module")?;
    let declared = json!({ "plugins": [
        { "name": "queried", "web": "queried.tsx" },
        entry,
    ] });
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        ("queried.tsx", QUERIED),
        (module, example.as_str()),
    ] {
        write(&querying.join(name), text.as_bytes())?;
    }
    Ok(querying)
}

impl Face<'_> {
    fn reads(&mut self, pairs: &Value) -> Result<(), String> {
        self.until(STILL, |shown| !shown.is_null())?;
        self.is(READ, &json!([pairs, pairs]))
    }
}

fn queried<'a>(context: &'a mut Context<'_>, query: &str) -> Result<Face<'a>, String> {
    let mut face = context.open(&format!("/queried{query}"))?;
    face.until(STILL, |shown| !shown.is_null())?;
    face.evaluate("globalThis.stayed = true; globalThis.entries = history.length")?;
    Ok(face)
}

fn returned(context: &mut Context<'_>) -> Result<(), String> {
    let ascii: String = (0..=127u8).map(char::from).collect();
    for pairs in [
        json!([]),
        json!([["", ""]]),
        json!([["", "x"], ["x", ""], ["", ""]]),
        json!([["b", "2"], ["a", "1"], ["b", "1"], ["b", "2"]]),
        json!([["a=b+c&d%e#f", "a=b+c&d%e#f"], ["=", "=="], ["%3D", "%26"]]),
        json!([["?a", "?b"], ["+", " "], ["%20", "+ +"]]),
        json!([
            ["caf\u{e9} \u{1f600}", "\u{65e5}\u{672c}\u{2028}\u{ffff}"],
            ["\u{0}\r\n\t", "\n\r"]
        ]),
        json!([[ascii, ascii]]),
    ] {
        let mut face = queried(context, "?before=1")?;
        let address = face.evaluate(&format!("href([\"a b\"], {{ query: {pairs} }})"))?;
        face.evaluate(&format!("navigate([\"a b\"], {{ query: {pairs} }})"))?;
        face.is(AT, &address)?;
        face.reads(&pairs)?;
        face.is("stayed", &json!(true))?;
        face.quiet()?;
        let mut face = context.open(address.as_str().unwrap_or_default())?;
        face.reads(&pairs)?;
        face.quiet()?;
    }
    Ok(())
}

fn readable(context: &mut Context<'_>) -> Result<(), String> {
    let printable: String = (b' '..=b'~').map(char::from).collect();
    let name = "+!%22%23$%25%26%27()*%2B,-./0123456789:;%3C%3D%3E?@ABCDEFGHIJKLMNOPQRSTUVWXYZ%5B%5C%5D%5E_%60abcdefghijklmnopqrstuvwxyz%7B%7C%7D~";
    let value = name.replace("%3D", "=");
    let mut face = queried(context, "")?;
    for (pairs, address) in [
        (
            json!([["tag", "work/urgent"]]),
            "/queried?tag=work/urgent".to_owned(),
        ),
        (
            json!([
                ["at", "2026-01-02T03:04"],
                ["to", "a b"],
                ["to", "\u{e9}"],
                ["none", ""],
                ["", "x"]
            ]),
            "/queried?at=2026-01-02T03:04&to=a+b&to=%C3%A9&none=&=x".to_owned(),
        ),
        (
            json!([[printable, printable]]),
            format!("/queried?{name}={value}"),
        ),
        (json!([]), "/queried".to_owned()),
    ] {
        face.is(&format!("href([], {{ query: {pairs} }})"), &json!(address))?;
        face.evaluate(&format!("navigate([], {{ query: {pairs} }})"))?;
        face.is(&format!("{AT} + location.hash"), &json!(address))?;
    }
    face.is("location.href.includes(\"?\")", &json!(false))?;
    face.is(
        "[href([\"\"], { query: [[\"a\", \"b\"]] }), href([\"x\"], { query: [[\"a\", \"b\"]] })]",
        &json!(["/queried//?a=b", "/queried/x?a=b"]),
    )?;
    face.quiet()
}

fn taken(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "")?;
    for (given, search) in [
        (
            "[[\"b\", \"1\"], [\"a\", \"2\"], [\"b\", \"3\"]]",
            "?b=1&a=2&b=3",
        ),
        (
            "new URLSearchParams(\"?b=1&a=x%2Fy&b=3\")",
            "?b=1&a=x/y&b=3",
        ),
        ("new Map([[\"b\", \"1\"], [\"a\", \"2\"]])", "?b=1&a=2"),
        (
            "(function* () { yield [\"b\", \"1\"]; yield [\"b\", \"2\"]; })()",
            "?b=1&b=2",
        ),
        ("new URLSearchParams()", ""),
        ("undefined", ""),
    ] {
        let wanted = json!(format!("/queried/x{search}"));
        face.is(&format!("href([\"x\"], {{ query: {given} }})"), &wanted)?;
        face.evaluate(&format!(
            "navigate([\"x\"], {{ query: {given}, replace: true }})"
        ))?;
        face.is(AT, &wanted)?;
        face.evaluate("navigate([\"start\"], { replace: true })")?;
    }
    for (to, address) in [
        ("", "/queried/x"),
        (", undefined", "/queried/x"),
        (", {}", "/queried/x"),
        (", { plugin: undefined }", "/queried/x"),
        (", \"mirror\"", "/mirror/x"),
        (", { plugin: \"mirror\" }", "/mirror/x"),
        (
            ", { plugin: \"mirror\", query: [[\"a\", \"b\"]] }",
            "/mirror/x?a=b",
        ),
    ] {
        face.is(&format!("href([\"x\"]{to})"), &json!(address))?;
    }
    face.is("stayed", &json!(true))?;
    face.quiet()
}

fn refused(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "?kept=1")?;
    let half = "no address can carry half of a surrogate pair";
    let unnamed = "an address needs the name of a plugin";
    for call in ["href", "navigate"] {
        for (to, said) in [
            ("query: [[\"a\", \"\\ud800\"]]", half),
            ("query: [[\"\\udc00x\", \"a\"]]", half),
            ("query: [[\"a\", \"b\"], [\"\\ude00\\ud83d\", \"a\"]]", half),
            ("plugin: \"\"", unnamed),
            ("plugin: \"\", query: [[\"a\", \"b\"]]", unnamed),
        ] {
            face.refused(&format!("{call}([], {{ {to} }})"), said)?;
            face.refused(&format!("{call}([], {{ {to} }})"), "TypeError")?;
        }
    }
    face.is(
        &format!("[{AT}, history.length - entries, stayed]"),
        &json!(["/queried?kept=1", 0, true]),
    )?;
    face.reads(&json!([["kept", "1"]]))?;
    face.close()
}

fn drawn(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "?q=1")?;
    face.reads(&json!([["q", "1"]]))?;
    face.evaluate("navigate([], { query: [[\"q\", \"2\"], [\"q\", \"3\"]] })")?;
    face.reads(&json!([["q", "2"], ["q", "3"]]))?;
    face.evaluate("document.querySelector(\"#link\").click()")?;
    face.becomes(READ, &json!([[["by", "link"]], [["by", "link"]]]))?;
    face.is(AT, &json!("/queried?by=link"))?;
    face.evaluate("navigate([\"x\"])")?;
    face.reads(&json!([]))?;
    for (step, pairs) in [
        ("back", json!([["by", "link"]])),
        ("back", json!([["q", "2"], ["q", "3"]])),
        ("back", json!([["q", "1"]])),
        ("forward", json!([["q", "2"], ["q", "3"]])),
    ] {
        face.evaluate(&format!("history.{step}()"))?;
        face.becomes(READ, &json!([pairs, pairs]))?;
    }
    face.is(
        "[...new Set(together)]",
        &json!(["?q=1", "?q=2&q=3", "?by=link", "x?"]),
    )?;
    face.is("stayed", &json!(true))?;
    face.quiet()
}

fn owned(context: &mut Context<'_>) -> Result<(), String> {
    let counts = "[new Set(seen.still).size, new Set(seen.below).size, new Set(seen.inner).size]";
    let mut face = queried(context, "?q=1")?;
    face.is(counts, &json!([1, 1, 1]))?;
    face.evaluate("globalThis.drawn = seen.inner.length; navigate([\"x\"], { query: [[\"q\", \"1\"]] }); navigate([\"y\"], { query: [[\"q\", \"1\"]] })")?;
    face.is(AT, &json!("/queried/y?q=1"))?;
    face.is(counts, &json!([1, 1, 1]))?;
    face.is(
        "seen.inner.length > drawn + 1 && seen.still[0] !== seen.below[0]",
        &json!(true),
    )?;
    face.evaluate("seen.still.at(-1).set(\"q\", \"changed\")")?;
    face.is("seen.below.at(-1).get(\"q\")", &json!("1"))?;
    face.evaluate("navigate([\"y\"], { query: [[\"q\", \"2\"]] })")?;
    face.is(counts, &json!([2, 2, 2]))?;
    face.reads(&json!([["q", "2"]]))?;
    face.quiet()
}

fn kept(context: &mut Context<'_>) -> Result<(), String> {
    let at = format!("[{AT}, scrollY, history.length - entries]");
    let mut face = queried(context, "")?;
    face.evaluate("scrollTo(0, 1500)")?;
    for (go, wanted) in [
        (
            "navigate([], { query: [[\"q\", \"1\"]], keepScroll: true })",
            json!(["/queried?q=1", 1500, 1]),
        ),
        (
            "scrollTo(0, 1600); navigate([\"x\"], { query: [[\"q\", \"2\"]], keepScroll: true, replace: true })",
            json!(["/queried/x?q=2", 1600, 1]),
        ),
        (
            "navigate([], { query: [[\"q\", \"3\"]] })",
            json!(["/queried?q=3", 0, 2]),
        ),
        (
            "scrollTo(0, 1700); navigate([], { query: [[\"q\", \"4\"]], keepScroll: false, replace: true })",
            json!(["/queried?q=4", 0, 2]),
        ),
        (
            "scrollTo(0, 1800); document.querySelector(\"#link\").click()",
            json!(["/queried?by=link", 0, 3]),
        ),
    ] {
        face.evaluate(go)?;
        face.becomes(&at, &wanted)
            .map_err(|error| format!("after {go}: {error}"))?;
    }
    for (address, down) in [
        ("/queried?q=4", 1800),
        ("/queried/x?q=2", 1600),
        ("/queried", 1500),
    ] {
        face.evaluate("history.back()")?;
        face.becomes(&format!("[{AT}, scrollY]"), &json!([address, down]))?;
    }
    face.is("stayed", &json!(true))?;
    face.quiet()
}

fn still(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "?q=1")?;
    face.evaluate("scrollTo(0, 1500); history.replaceState({ mark: 1 }, \"\")")?;
    face.evaluate(WATCH)?;
    for replace in [false, true] {
        face.is(
            &format!("(navigate([], {{ query: [[\"q\", \"1\"]], keepScroll: true, replace: {replace} }}), {WATCHED})"),
            &json!([[], { "mark": 1 }, 0, 1500, 0, true]),
        )?;
    }
    face.evaluate("navigate([], { query: [[\"q\", \"1\"]] })")?;
    face.becomes("typeof stayed", &json!("undefined"))?;
    face.reads(&json!([["q", "1"]]))?;
    face.quiet()
}

fn caught(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "?q=1")?;
    face.evaluate("scrollTo(0, 1500); history.replaceState({ mark: 1 }, \"\", \"?q=own\")")?;
    face.reads(&json!([["q", "1"]]))?;
    face.evaluate(WATCH)?;
    face.is(
        &format!("(navigate([], {{ query: [[\"q\", \"own\"]], keepScroll: true }}), {WATCHED})"),
        &json!([[], { "mark": 1 }, 1, 1500, 0, true]),
    )?;
    face.reads(&json!([["q", "own"]]))?;
    face.is(AT, &json!("/queried?q=own"))?;
    face.quiet()
}

fn led(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "")?;
    face.evaluate(
        "navigate([\"x\"], { plugin: \"mirror\", query: [[\"tag\", \"a/b\"]], keepScroll: true })",
    )?;
    face.shows("[\"x\"]?tag=a/b")?;
    face.is(
        "[document.title, typeof stayed]",
        &json!(["mirror", "undefined"]),
    )?;
    face.quiet()?;
    let mut face = queried(context, "")?;
    face.evaluate("history.replaceState(null, \"\", \"/mirror/x\"); navigate([\"x\"], { plugin: \"mirror\", keepScroll: true })")?;
    face.shows("[\"x\"]")?;
    face.is(
        "[document.title, typeof stayed]",
        &json!(["mirror", "undefined"]),
    )?;
    face.quiet()
}

fn typed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = queried(context, "?q=ac&tag=x/y")?;
    face.evaluate("scrollTo(0, 1900)")?;
    face.press("#field")?;
    face.evaluate("field.setSelectionRange(1, 1)")?;
    let mut text = String::from("ac");
    for (index, character) in "b =+/1".chars().enumerate() {
        let caret = index + 1;
        text.insert(caret, character);
        face.key(&character.to_string(), 0)?;
        face.is(FIELD, &json!(["field", text, caret + 1, 1900]))?;
        face.reads(&json!([["q", text], ["tag", "x/y"]]))?;
    }
    face.is(AT, &json!("/queried?q=ab+=%2B/1c&tag=x/y"))?;
    face.is("[stayed, history.length - entries]", &json!([true, 0]))?;
    face.quiet()
}

fn paused(context: &mut Context<'_>) -> Result<(), String> {
    let slow = fixtures::CLOCK.replace("ms < 1000", "ms !== 300");
    let mut face = context.prepared("/cities?sort=name&find=br", &[&slow])?;
    face.becomes(FOUND, &json!(["br", 2]))?;
    face.evaluate(FIND)?;
    face.evaluate(
        "globalThis.entries = history.length; document.activeElement.setSelectionRange(2, 2)",
    )?;
    face.types("at")?;
    face.is(FOUND, &json!(["brat", 1]))?;
    face.is(
        &format!("[{AT}, waits()]"),
        &json!(["/cities?sort=name&find=br", [300]]),
    )?;
    face.evaluate("advance(300)")?;
    face.is(
        &format!("[{AT}, waits()]"),
        &json!(["/cities?sort=name&find=brat", []]),
    )?;
    face.types("i")?;
    face.is(
        "[document.activeElement.value, history.length - entries]",
        &json!(["brati", 0]),
    )?;
    face.evaluate("history.pushState(null, \"\", \"/cities?find=x\"); dispatchEvent(new PopStateEvent(\"popstate\"))")?;
    face.becomes(FOUND, &json!(["x", 0]))?;
    face.types("y")?;
    face.is("waits()", &json!([300]))?;
    face.evaluate("history.back()")?;
    face.becomes(FOUND, &json!(["brat", 1]))?;
    face.is("waits()", &json!([]))?;
    face.types("i")?;
    face.is(
        &format!("[{FOUND}, waits()]"),
        &json!([["brati", 1], [300]]),
    )?;
    face.evaluate("history.forward()")?;
    face.becomes(FOUND, &json!(["x", 0]))?;
    face.is("waits()", &json!([]))?;
    face.evaluate("advance(300)")?;
    face.is(
        &format!("[{AT}, {FOUND}]"),
        &json!(["/cities?find=x", ["x", 0]]),
    )?;
    face.evaluate("document.activeElement.select()")?;
    face.evaluate("document.execCommand(\"delete\")")?;
    face.becomes(FOUND, &json!(["", 5]))?;
    face.evaluate("advance(300)")?;
    face.is("location.pathname + location.search", &json!("/cities"))?;
    face.quiet()
}
