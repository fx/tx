use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{Context, Face, Web, added, current, fixtures, scenarios::Scenario};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "the launcher's face lists the plugins with a served face in order, itself left out, narrows them by name and description, tells a screen reader the active one, and opens one by key and by click",
        listed,
    ),
    (
        "the launcher's face says when no other face is installed and lists one that is added while it is open",
        nothing,
    ),
];

const ROWS: &str = "[...document.querySelectorAll(\".launcher-link\")].map((link) => [link.getAttribute(\"href\"), ...[...link.children].map(({ innerText }) => innerText)])";
const ACTIVE: &str = "((named) => [...document.querySelectorAll(\".launcher-link[aria-selected=true]\")].map((row) => row === named && row.getAttribute(\"href\")))(document.getElementById(document.querySelector(\"[role=combobox]\")?.getAttribute(\"aria-activedescendant\")))";
const FACE: &str = "export default () => \"opened\";\n";

pub fn bare(root: &Path) -> PathBuf {
    current::cloned(root, "bare")
}

pub fn copied(from: &Path, to: &Path) -> Result<(), String> {
    let failed = |error| format!("{} is not copied: {error}", from.display());
    for entry in fs::read_dir(from).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let to = to.join(entry.file_name());
        if entry.file_type().map_err(failed)?.is_dir() {
            copied(&entry.path(), &to)?;
        } else {
            write(&to, &fs::read(entry.path()).map_err(failed)?)?;
        }
    }
    Ok(())
}

fn without_notes(manifest: &Path) -> Result<(), String> {
    let written = fs::read(manifest).map_err(|error| error.to_string())?;
    let mut declared: Value =
        serde_json::from_slice(&written).map_err(|error| error.to_string())?;
    declared["plugins"]
        .as_array_mut()
        .ok_or("the manifest lists no plugins")?
        .retain(|plugin| plugin["name"] != "notes");
    write(manifest, declared.to_string().as_bytes())
}

pub fn write_bare(executable: &Path, repository: &Path, root: &Path) -> Result<(), String> {
    let to = bare(root);
    for directory in [".tx", "plugins/launcher", "plugins/web"] {
        copied(&repository.join(directory), &to.join(directory))?;
    }
    without_notes(&to.join(".tx/config.json"))?;
    fixtures::committed(&to)?;
    current::approve(executable, root, "bare")
}

fn add(web: &Web, executable: &Path, name: &str, plugins: &Value) -> Result<(), String> {
    let root = web.root.path().join(name);
    let declared = json!({ "plugins": plugins });
    write(
        &root.join(".tx/config.json"),
        declared.to_string().as_bytes(),
    )?;
    write(&root.join("face.tsx"), FACE.as_bytes())?;
    added(executable, web.root.path(), &root, name)
}

fn started(face: &mut Face<'_>) -> Result<(), String> {
    face.until("document.title", |title| title == "launcher")?;
    face.becomes(
        "document.activeElement.className",
        &json!("launcher-filter"),
    )
}

fn listed(context: &mut Context<'_>) -> Result<(), String> {
    let web = Web::bare(context.executable, context.repository)?;
    let mut context = Context {
        executable: context.executable,
        repository: context.repository,
        browser: context.browser,
        web: &web,
    };
    add(
        &web,
        context.executable,
        "alpha",
        &json!([
            { "name": "zebra", "web": "face.tsx", "description": "Counts the stripes" },
            { "name": "screen", "entry": "face.tsx", "description": "Counts on a screen" },
            { "name": "apart", "web": { "module": "face.tsx", "sandbox": true } },
            { "name": "apple", "web": "face.tsx", "description": "Peels fruit" },
        ]),
    )?;
    add(
        &web,
        context.executable,
        "tools",
        &json!([{ "name": "orchard", "web": "face.tsx", "description": "Grows apples and counters" }, { "name": "plain", "web": "face.tsx" }]),
    )?;
    let (zebra, apple, orchard, plain) = (
        json!(["/zebra", "zebra", "Counts the stripes"]),
        json!(["/apple", "apple", "Peels fruit"]),
        json!(["/orchard", "orchard", "Grows apples and counters"]),
        json!(["/plain", "plain", ""]),
    );
    let mut face = context.open("/")?;
    face.becomes(ROWS, &json!([zebra, apple, orchard, plain]))?;
    started(&mut face)?;
    face.is("location.pathname", &json!("/launcher"))?;
    face.is(ACTIVE, &json!(["/zebra"]))?;
    face.key("ArrowUp", 0)?;
    face.is(ACTIVE, &json!(["/zebra"]))?;
    for active in ["/apple", "/orchard", "/plain", "/plain"] {
        face.key("ArrowDown", 0)?;
        face.is(ACTIVE, &json!([active]))?;
    }
    face.chosen(&["plain"])?;
    face.types("APPLE")?;
    face.chosen(&["apple Peels fruit"])?;
    face.is(ROWS, &json!([apple, orchard]))?;
    face.is(ACTIVE, &json!(["/apple"]))?;
    face.evaluate("document.execCommand(\"insertText\", false, \"\u{85}\")")?;
    face.types("grows")?;
    face.is(ROWS, &json!([orchard]))?;
    face.types("x")?;
    face.is(ROWS, &json!([]))?;
    face.is(
        "document.querySelector(\"[role=status]\").innerText",
        &json!("no match"),
    )?;
    face.chosen(&[])?;
    face.key("Enter", 0)?;
    face.is("location.pathname", &json!("/launcher"))?;
    face.quiet()?;
    let mut face = context.open("/launcher")?;
    started(&mut face)?;
    face.types("count")?;
    face.is(ROWS, &json!([zebra, orchard]))?;
    face.key("ArrowDown", 0)?;
    face.evaluate(
        "document.activeElement.dispatchEvent(new KeyboardEvent(\"keydown\", { key: \"Enter\", isComposing: true, bubbles: true }))",
    )?;
    face.evaluate(
        "document.activeElement.dispatchEvent(new KeyboardEvent(\"keydown\", { key: \"Enter\", repeat: true, bubbles: true }))",
    )?;
    face.is(ACTIVE, &json!(["/orchard"]))?;
    face.key("Enter", 0)?;
    face.until("document.title", |title| title == "orchard")?;
    face.shows("opened")?;
    face.quiet()?;
    let mut face = context.open("/launcher")?;
    started(&mut face)?;
    face.press("a[href='/apple']")?;
    face.until("document.title", |title| title == "apple")?;
    face.quiet()
}

fn nothing(context: &mut Context<'_>) -> Result<(), String> {
    let executable = context.executable;
    let web = Web::bare(context.executable, context.repository)?;
    let mut context = Context {
        executable: context.executable,
        repository: context.repository,
        browser: context.browser,
        web: &web,
    };
    let mut face = context.open("/")?;
    face.until(fixtures::SHOWN, |shown| {
        shown.as_str().is_some_and(|shown| {
            shown.contains("No other plugin with a face is installed.")
                && shown.contains("tx marketplace add <source> adds plugins.")
        })
    })?;
    face.evaluate("globalThis.kept = true")?;
    add(
        &web,
        executable,
        "tools",
        &json!([{ "name": "notes", "web": "face.tsx" }]),
    )?;
    face.becomes(ROWS, &json!([["/notes", "notes", ""]]))?;
    started(&mut face)?;
    face.is("kept", &json!(true))?;
    face.key("Enter", 0)?;
    face.until("document.title", |title| title == "notes")?;
    face.quiet()
}
