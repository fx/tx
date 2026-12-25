use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{
    Context, Face,
    current::{describe, update},
    fixtures::{self, STREAMS},
    scenarios::Scenario,
};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "Ctrl+K and \u{2318}K open the palette once, whatever the case of K, and neither does with Alt, Shift or both",
        opened,
    ),
    (
        "the palette opens on a face that failed, that cannot be loaded and that offers modules only",
        failed,
    ),
    (
        "the palette does not open when the face prevents or stops the key press",
        prevented,
    ),
    (
        "the palette lists the open face's commands and then the served faces in order, whatever the plugin declares, and narrows both",
        narrowed,
    ),
    (
        "the arrows move in the palette, stop at its ends and tell a screen reader the active row, and the row they reached is kept when the list changes",
        moved,
    ),
    (
        "Enter and a click run a command, the latest given, with the focus back where it was",
        run,
    ),
    (
        "the palette gives back a selection of text outside a field, before a command runs and after Escape",
        selected,
    ),
    ("Enter and a click open a plugin's page", led),
    (
        "Escape gives back the focus and the selection and leaves nothing of the palette",
        escaped,
    ),
    (
        "keys pressed in the palette do not reach the face, and Enter chooses nothing while text is composed",
        sealed,
    ),
    (
        "each key that closes the palette is kept from the face until it is released or pressed anew",
        released,
    ),
    (
        "a command that the face changes as the focus comes back is run as it then is, or not at all, and one is run though the field no longer has a selection",
        replaced,
    ),
    (
        "usePlugins gives a frozen list from the first render, the same until what is installed changes",
        kept,
    ),
    ("usePlugins refuses as tx.plugins.list does", refused),
];

const CONTROL: u32 = 2;
const COMMAND: u32 = 4;
const OPEN: &str = "document.querySelectorAll(\".tx-palette\").length";
const ROWS: &str = "[...document.querySelectorAll(\".tx-palette .tx-choice\")].map((row) => [...row.children].map(({ innerText }) => innerText))";
const ACTIVE: &str = "((named) => [...document.querySelectorAll(\".tx-palette .tx-choice[aria-selected=true]\")].map((row) => row === named && row.querySelector(\".tx-name\").innerText))(document.getElementById(document.querySelector(\"[role=combobox]\")?.getAttribute(\"aria-activedescendant\")))";
const COUNT: &str = "document.querySelector(\"#count\")?.innerText ?? null";
const UNMATCHED: &str = "document.querySelector(\".tx-unmatched\")?.innerText ?? null";
const HERE: &str = "((at) => [at.id, at.selectionStart, at.selectionEnd])(document.activeElement)";

const BENCH: &str = r#"import { useState } from "react";
import { flushSync } from "react-dom";
import { useCommands } from "tx:web";
const ran: unknown[] = [];
const note = (what: string) => { ran.push([what, document.activeElement?.id]); };
const Extra = () => {
  useCommands([{ name: "Extra", run: () => note("extra") }]);
  return null;
};
export default () => {
  const [count, setCount] = useState(0);
  const [extra, setExtra] = useState(true);
  Object.assign(globalThis, { flushSync, ran, setCount, setExtra });
  useCommands([
    { name: "Count", run: () => note(`count ${count}`) },
    { name: "Tested command", run: () => note("tested") },
  ]);
  return <><input id="field" defaultValue="some text" /><p id="count">{count}</p><b id="edited" contentEditable suppressContentEditableWarning>edited text</b><i id="plain">plain text</i>{extra && <Extra />}</>;
};
"#;

const READER: &str = r#"import { useState } from "react";
import { usePlugins } from "tx:web";
const lists: unknown[] = [];
export default () => {
  const [count, setCount] = useState(0);
  lists.push(usePlugins());
  Object.assign(globalThis, { lists, setCount });
  return <output>{count}</output>;
};
"#;

pub fn write_choosing(root: &Path) -> Result<PathBuf, String> {
    let choosing = root.join("choosing");
    let declared = json!({ "plugins": [
        { "name": "bench", "web": "bench.tsx", "description": "Tested first" },
        { "name": "anvil", "web": "anvil.tsx", "description": "Tested second" },
        { "name": "scripted", "entry": "anvil.tsx", "description": "Tested on a screen" },
        { "name": "sandboxed", "web": { "module": "anvil.tsx", "sandbox": true }, "description": "Tested apart" },
        { "name": "reader", "web": "reader.tsx", "description": "Tested last", "capabilities": { "plugins": true } },
        { "name": "reticent", "web": "reader.tsx" },
    ] });
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        ("bench.tsx", BENCH),
        ("anvil.tsx", "export default () => \"anvil\";\n"),
        ("reader.tsx", READER),
    ] {
        write(&choosing.join(name), text.as_bytes())?;
    }
    Ok(choosing)
}

impl Face<'_> {
    fn summons(&mut self) -> Result<(), String> {
        self.is(OPEN, &json!(0))?;
        self.key("k", CONTROL)?;
        self.is(
            "document.activeElement === document.querySelector(\".tx-palette:modal input\")",
            &json!(true),
        )
    }

    fn ignores(&mut self, name: &str, modifiers: u32) -> Result<(), String> {
        self.key(name, modifiers)?;
        self.is(OPEN, &json!(0))
            .map_err(|error| format!("{name} with {modifiers}: {error}"))
    }

    fn stroke(&mut self, kind: &str, name: &str, code: &str, again: bool) -> Result<(), String> {
        let (text, number) = match name {
            "Enter" if kind == "keyDown" => ("\r", 13),
            "Enter" => ("", 13),
            "Escape" => ("", 27),
            _ => ("", 16),
        };
        let event = json!({
            "type": kind, "key": name, "code": code, "text": text, "autoRepeat": again, "windowsVirtualKeyCode": number,
        });
        self.browser
            .call(Some(&self.session), "Input.dispatchKeyEvent", &event)
            .map(drop)
    }

    fn dismisses(&mut self) -> Result<(), String> {
        self.key("Escape", 0)?;
        self.becomes(OPEN, &json!(0))
    }
}

fn bench<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let mut face = context.open("/bench")?;
    face.becomes(COUNT, &json!("0"))?;
    face.evaluate("new Promise((resolve) => { const field = document.querySelector(\"#field\"); field.addEventListener(\"select\", () => resolve(true), { once: true }); field.focus(); field.setSelectionRange(2, 5); })")?;
    Ok(face)
}

fn opened(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    for (name, modifiers) in [("k", CONTROL), ("k", COMMAND), ("K", CONTROL)] {
        for other in [1, 8, 9] {
            face.ignores(name, modifiers | other)?;
        }
        face.ignores(name, 0)?;
        face.ignores("j", modifiers)?;
        face.ignores(name, CONTROL | COMMAND)?;
        face.key(name, modifiers)?;
        face.is(OPEN, &json!(1))?;
        face.types("anv")?;
        face.key(name, modifiers)?;
        face.is(OPEN, &json!(1))?;
        face.is(
            "document.querySelector(\".tx-filter\").value",
            &json!("anv"),
        )?;
        face.dismisses()?;
    }
    face.evaluate("globalThis.taken = []; addEventListener(\"keydown\", (event) => { setTimeout(() => taken.push(event.defaultPrevented)); }, { capture: true })")?;
    face.key("k", CONTROL)?;
    face.key("k", CONTROL)?;
    face.becomes("taken", &json!([true, true]))?;
    face.quiet()
}

fn failed(context: &mut Context<'_>) -> Result<(), String> {
    for (address, said) in [
        ("/broken", "This page failed while it was drawn."),
        ("/unoffered", "This page cannot be loaded."),
        ("/widgets", "widgets offers modules only"),
    ] {
        let mut face = context.open(address)?;
        face.until(fixtures::SHOWN, |shown| {
            shown.as_str().is_some_and(|shown| shown.contains(said))
        })?;
        face.summons()?;
        face.types("anvil")?;
        face.is(ROWS, &json!([["anvil", "Tested second"]]))?;
        face.key("Enter", 0)?;
        face.shows("anvil")?;
        face.close()?;
    }
    Ok(())
}

fn prevented(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    for (target, act) in [
        ("globalThis", "preventDefault"),
        ("document", "preventDefault"),
        ("document", "stopPropagation"),
    ] {
        face.evaluate(&format!(
            "globalThis.held = new AbortController(); {target}.addEventListener(\"keydown\", (event) => event.{act}(), {{ signal: held.signal }})"
        ))?;
        face.ignores("k", CONTROL)?;
        face.evaluate("held.abort()")?;
        face.summons()?;
        face.dismisses()?;
    }
    face.quiet()
}

fn narrowed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    face.summons()?;
    let all = face.evaluate(ROWS)?;
    let served = face.evaluate(
        "JSON.parse(document.querySelector(\"#tx-page\").textContent).catalog.filter(({ face }) => face).map(({ name, description = \"\" }) => [name, description])",
    )?;
    let commands = json!([["Extra", ""], ["Count", ""], ["Tested command", ""]]);
    let wanted: Vec<_> = [&commands, &served]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .collect();
    if json!(all) != json!(wanted) {
        return Err(format!("the palette lists {all}, not {wanted:?}"));
    }
    let first = json!(["bench", "Tested first"]);
    let tested = json!([
        ["Tested command", ""],
        first,
        ["anvil", "Tested second"],
        ["reader", "Tested last"]
    ]);
    face.types("TESTED")?;
    face.is(ROWS, &tested)?;
    face.is(ACTIVE, &json!(["Tested command"]))?;
    face.types(" ")?;
    face.is(ROWS, &tested)?;
    face.types(" ")?;
    face.evaluate("document.execCommand(\"insertText\", false, \"\u{85}\")")?;
    face.types("bENch")?;
    face.is(ROWS, &json!([first]))?;
    face.is(ACTIVE, &json!(["bench"]))?;
    face.is(UNMATCHED, &Value::Null)?;
    face.dismisses()?;
    face.summons()?;
    face.types("benchtested")?;
    face.is(ROWS, &json!([]))?;
    face.chosen(&[])?;
    face.is(UNMATCHED, &json!("no match"))?;
    for name in ["ArrowDown", "ArrowUp", "Enter"] {
        face.key(name, 0)?;
        face.is(UNMATCHED, &json!("no match"))?;
    }
    face.is("[ran, location.pathname]", &json!([[], "/bench"]))?;
    face.quiet()
}

fn moved(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    face.summons()?;
    face.is(ACTIVE, &json!(["Extra"]))?;
    face.types("e")?;
    face.key("ArrowDown", 0)?;
    face.is(ACTIVE, &json!(["Tested command"]))?;
    face.evaluate("setExtra(false)")?;
    face.until(ROWS, |rows| rows[0][0] == "Tested command")?;
    face.is(ACTIVE, &json!(["Tested command"]))?;
    face.evaluate("setExtra(true)")?;
    face.until(ROWS, |rows| rows[1][0] == "Extra")?;
    face.is(ACTIVE, &json!(["Tested command"]))?;
    face.key("ArrowDown", 0)?;
    face.is(ACTIVE, &json!(["Extra"]))?;
    face.evaluate("setExtra(false)")?;
    face.until(ROWS, |rows| rows[1][0] != "Extra")?;
    face.is(ACTIVE, &json!(["Tested command"]))?;
    face.dismisses()?;
    face.summons()?;
    face.types("tested")?;
    face.key("ArrowUp", 0)?;
    face.is(ACTIVE, &json!(["Tested command"]))?;
    for active in ["bench", "anvil", "reader", "reader"] {
        face.key("ArrowDown", 0)?;
        face.is(ACTIVE, &json!([active]))?;
    }
    face.key("ArrowUp", 0)?;
    face.is(ACTIVE, &json!(["anvil"]))?;
    face.chosen(&["anvil Tested second"])?;
    face.types(" la")?;
    face.is(ACTIVE, &json!(["reader"]))?;
    face.quiet()
}

fn run(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    face.summons()?;
    face.types("count")?;
    face.key("Enter", 0)?;
    face.is("ran", &json!([["count 0", "field"]]))?;
    face.becomes(OPEN, &json!(0))?;
    face.is(HERE, &json!(["field", 2, 5]))?;
    face.summons()?;
    face.types("count")?;
    face.evaluate("setCount(1)")?;
    face.becomes(COUNT, &json!("1"))?;
    face.press(".tx-choice")?;
    face.is("ran.at(-1)", &json!(["count 1", "field"]))?;
    face.becomes(OPEN, &json!(0))?;
    face.is("ran.length", &json!(2))?;
    face.quiet()
}

fn led(context: &mut Context<'_>) -> Result<(), String> {
    for clicked in [false, true] {
        let mut face = bench(context)?;
        face.summons()?;
        face.types("anvil")?;
        if clicked {
            face.press(".tx-choice")?;
        } else {
            face.key("Enter", 0)?;
        }
        face.until("document.title", |title| title == "anvil")?;
        face.shows("anvil")?;
        face.is("location.pathname", &json!("/anvil"))?;
        face.quiet()?;
    }
    Ok(())
}

fn escaped(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    let before = face.evaluate("document.body.innerHTML")?;
    face.is(HERE, &json!(["field", 2, 5]))?;
    face.evaluate("field.setSelectionRange(2, 5, \"backward\")")?;
    face.summons()?;
    face.types("anvil")?;
    face.evaluate("field.setSelectionRange(0, 0)")?;
    face.dismisses()?;
    face.is(HERE, &json!(["field", 2, 5]))?;
    face.is("field.selectionDirection", &json!("backward"))?;
    face.is("document.body.innerHTML", &before)?;
    face.is("[ran, location.pathname]", &json!([[], "/bench"]))?;
    face.summons()?;
    face.is("document.querySelector(\".tx-filter\").value", &json!(""))?;
    face.dismisses()?;
    face.evaluate("const box = document.createElement(\"input\"); box.type = \"checkbox\"; document.body.append(box); box.focus()")?;
    face.summons()?;
    face.dismisses()?;
    face.is("document.activeElement.type", &json!("checkbox"))?;
    face.quiet()
}

fn selected(context: &mut Context<'_>) -> Result<(), String> {
    const SELECTED: &str =
        "((at) => [String(at), at.anchorOffset, at.focusOffset])(getSelection())";
    let mut face = bench(context)?;
    for (chosen, offsets, text) in [
        ("edited", "2, 5", "ite"),
        ("edited", "4, 4", ""),
        ("plain", "2, 5", "ain"),
        ("edited", "5, 2", "ite"),
        ("plain", "5, 2", "ain"),
    ] {
        let select = format!(
            "document.activeElement.blur(); if (\"{chosen}\" === \"edited\") {{ {chosen}.focus(); }} getSelection().setBaseAndExtent(...[{offsets}].flatMap((at) => [{chosen}.firstChild, at]))"
        );
        face.evaluate(&select)?;
        let wanted = face.evaluate(&format!("[\"{text}\", {offsets}]"))?;
        face.is(SELECTED, &wanted)?;
        face.summons()?;
        face.dismisses()?;
        face.is(SELECTED, &wanted)?;
        face.summons()?;
        face.types("count")?;
        face.evaluate(&format!(
            "globalThis.at = undefined; ran.push = () => {{ globalThis.at = {SELECTED}; }}"
        ))?;
        face.key("Enter", 0)?;
        face.is("at", &wanted)?;
        face.becomes(OPEN, &json!(0))?;
        face.is(SELECTED, &wanted)?;
    }
    face.quiet()
}

fn sealed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    face.summons()?;
    face.evaluate("globalThis.heard = []; for (const target of [document, globalThis]) { for (const kind of [\"keydown\", \"keypress\", \"keyup\"]) { target.addEventListener(kind, ({ type, key }) => heard.push([type, key])); } }")?;
    face.types("tested")?;
    face.key("ArrowDown", 0)?;
    face.key("k", CONTROL)?;
    face.evaluate(
        "document.activeElement.dispatchEvent(new KeyboardEvent(\"keydown\", { key: \"Enter\", isComposing: true, bubbles: true }))",
    )?;
    face.is(ACTIVE, &json!(["bench"]))?;
    face.is("heard", &json!([]))?;
    face.key("Escape", 0)?;
    face.becomes(OPEN, &json!(0))?;
    face.evaluate("heard.length = 0")?;
    face.key("x", 0)?;
    face.is("heard.length", &json!(6))?;
    face.quiet()
}

fn released(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    face.evaluate("globalThis.heard = []; for (const target of [document, globalThis]) { for (const capture of [false, true]) { for (const kind of [\"keydown\", \"keypress\", \"keyup\"]) { target.addEventListener(kind, ({ type, code }) => heard.push(`${type} ${code}`), { capture }); } } }")?;
    face.evaluate("globalThis.clicks = 0; const button = document.createElement(\"button\"); button.addEventListener(\"click\", () => { clicks += 1; }); document.body.append(button); button.focus()")?;
    let told = "[clicks, ...new Set(heard)]";
    for (name, code) in [
        ("Enter", "Enter"),
        ("Enter", "NumpadEnter"),
        ("Escape", "Escape"),
    ] {
        let clicks = u32::from(name == "Enter");
        let [down, up] = ["keydown", "keyup"].map(|kind| format!("{kind} {code}"));
        for lost in [false, true] {
            face.summons()?;
            face.types("tested")?;
            face.stroke("keyDown", name, code, false)?;
            face.becomes(OPEN, &json!(0))?;
            face.evaluate("clicks = 0; heard.length = 0")?;
            face.stroke("keyDown", name, code, true)?;
            face.stroke("keyDown", name, code, true)?;
            face.is(told, &json!([0]))?;
            face.stroke("keyDown", "Shift", "ShiftLeft", false)?;
            face.stroke("keyUp", "Shift", "ShiftLeft", false)?;
            face.is(told, &json!([0, "keydown ShiftLeft", "keyup ShiftLeft"]))?;
            face.evaluate("heard.length = 0")?;
            if !lost {
                face.stroke("keyUp", name, code, false)?;
                face.is(told, &json!([0]))?;
            }
            face.stroke("keyDown", name, code, false)?;
            face.stroke("keyUp", name, code, false)?;
            face.is("clicks", &json!(clicks))?;
            face.is(&format!("[\"{down}\", \"{up}\"].map((wanted) => heard.filter((one) => one === wanted).length)"), &json!([4, 4]))?;
        }
    }
    face.summons()?;
    face.stroke("keyDown", "Escape", "Escape", false)?;
    face.becomes(OPEN, &json!(0))?;
    face.summons()?;
    face.types("tested")?;
    face.stroke("keyDown", "Enter", "Enter", false)?;
    face.becomes(OPEN, &json!(0))?;
    face.evaluate("clicks = 0; heard.length = 0")?;
    face.stroke("keyUp", "Escape", "Escape", false)?;
    face.stroke("keyUp", "Enter", "Enter", false)?;
    face.is(told, &json!([0]))?;
    face.quiet()
}

fn replaced(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = bench(context)?;
    for (command, change, ran) in [
        ("count", "setCount(7)", json!(["count 7"])),
        ("extra", "setExtra(false)", json!([])),
        ("count", "field.type = \"number\"", json!(["count 7"])),
    ] {
        face.summons()?;
        face.types(command)?;
        face.evaluate(&format!("ran.length = 0; document.querySelector(\"#field\").addEventListener(\"focus\", () => flushSync(() => {change}), {{ once: true }})"))?;
        face.key("Enter", 0)?;
        face.is("ran.map(([what]) => what)", &ran)?;
        face.becomes(OPEN, &json!(0))?;
    }
    face.quiet()
}

fn kept(context: &mut Context<'_>) -> Result<(), String> {
    let web = context.web;
    let mut face = context.prepared("/reader", &[STREAMS])?;
    face.shows("0")?;
    face.is(
        "Object.isFrozen(lists[0]) && lists[0].every(Object.isFrozen)",
        &json!(true),
    )?;
    face.is(
        "lists[0].filter(({ marketplace }) => marketplace === \"choosing\")",
        &json!([
            { "name": "bench", "marketplace": "choosing", "description": "Tested first", "entry": false, "face": true },
            { "name": "anvil", "marketplace": "choosing", "description": "Tested second", "entry": false, "face": true },
            { "name": "scripted", "marketplace": "choosing", "description": "Tested on a screen", "entry": true, "face": false },
            { "name": "sandboxed", "marketplace": "choosing", "description": "Tested apart", "entry": false, "face": false },
            { "name": "reader", "marketplace": "choosing", "description": "Tested last", "entry": false, "face": true },
            { "name": "reticent", "marketplace": "choosing", "entry": false, "face": true },
        ]),
    )?;
    face.is(
        "tx.plugins.list().then((list) => JSON.stringify(list) === JSON.stringify(lists[0].map(({ face, ...plugin }) => plugin)))",
        &json!(true),
    )?;
    face.hears()?;
    face.evaluate("globalThis.before = heard")?;
    update(web, "lasting")?;
    face.until("heard !== before", |changed| *changed == json!(true))?;
    face.evaluate("setCount(1)")?;
    face.shows("1")?;
    face.is("new Set(lists).size", &json!(1))?;
    describe(web, "lasting", "changed")?;
    face.becomes(
        "lists.at(-1).find(({ name }) => name === \"steady\").description ?? null",
        &json!("changed"),
    )?;
    face.is("new Set(lists).size", &json!(2))?;
    face.quiet()
}

fn refused(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/reticent")?;
    face.until("document.querySelector(\".tx-notice\") !== null", |found| {
        *found == json!(true)
    })?;
    let said = face.evaluate("tx.plugins.list().catch(String)")?;
    let said = said.as_str().unwrap_or_default().to_owned();
    if !said.contains("the plugin has not declared the plugins capability") {
        return Err(format!("tx.plugins.list says {said:?}"));
    }
    face.until(fixtures::SHOWN, |shown| {
        shown.as_str().is_some_and(|shown| {
            shown.starts_with("This page failed while it was drawn.") && shown.contains(&said)
        })
    })?;
    face.close()
}
