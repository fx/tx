use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Context, Web, added, fixtures, launcher, scenarios::Scenario};
use crate::fixtures::write;

const UPDATED: &str = "web was updated. Stop tx web and start it again.";
const OFFLINE: &str = "globalThis.fetch = () => { globalThis.asked = true; return Promise.reject(new Error(\"offline\")); };";
const UNLOADED: &str = "This page cannot be loaded.";
const UNFETCHED: &str = "TypeError: Failed to fetch dynamically imported module: http://";
const UNRESOLVED: &str = "TypeError: Failed to resolve module specifier \"lodash\"";

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "a module that cannot be loaded is shown with the browser's message and then the first problem in the face's modules",
        found,
    ),
    (
        "the browser's message is shown when the check cannot be asked for",
        offline,
    ),
    (
        "a page that fails to load or to draw says that web was updated, once it was",
        updated,
    ),
    (
        "a launcher that needs a newer web than the one running is shown with the browser's message and what to do",
        behind,
    ),
];

pub fn write_faulty(root: &Path) -> Result<PathBuf, String> {
    let faulty = root.join("faulty");
    let provides = json!({ "version": "1.0.0" });
    let declared = json!({ "plugins": [
        { "name": "unparsed", "web": "unparsed.ts" },
        { "name": "missing", "web": "missing.ts" },
        { "name": "unnamed", "web": "unnamed.ts" },
        { "name": "undeclared", "web": "undeclared.ts" },
        { "name": "faceless", "web": "faceless.ts", "uses": { "library": "^1.0.0" } },
        { "name": "pictured", "web": "pictured.ts" },
        { "name": "listed", "web": "listed.ts" },
        { "name": "itself", "web": "itself.ts" },
        { "name": "library", "entry": "library.ts", "provides": provides },
    ] });
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        ("unparsed.ts", "import \"./wrong.ts\";\nexport default 1;\n"),
        ("wrong.ts", "\nexport const = 1;\n"),
        ("missing.ts", "import \"./gone.ts\";\nexport default 1;\n"),
        ("unnamed.ts", "import \"lodash\";\nexport default 1;\n"),
        ("undeclared.ts", "import \"tx:base\";\nexport default 1;\n"),
        ("faceless.ts", "import \"tx:library\";\nexport default 1;\n"),
        ("library.ts", ""),
        (
            "pictured.ts",
            "import logo from \"./logo.svg\";\nexport default logo;\n",
        ),
        ("logo.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        (
            "listed.ts",
            "import list from \"./list.json\" with { type: \"json\" };\nexport default list;\n",
        ),
        ("list.json", "[1,]"),
        ("itself.ts", "import \"tx:itself\";\nexport default 1;\n"),
    ] {
        write(&faulty.join(name), text.as_bytes())?;
    }
    Ok(faulty)
}

fn shows(context: &mut Context<'_>, address: &str, parts: &[&str]) -> Result<(), String> {
    let mut face = context.open(address)?;
    let last = parts.last().copied().unwrap_or_default();
    let shown = face.until(fixtures::SHOWN, |shown| {
        shown.as_str().is_some_and(|shown| shown.contains(last))
    })?;
    let shown = shown.as_str().unwrap_or_default();
    let mut rest = shown;
    for part in parts {
        rest = rest
            .split_once(part)
            .ok_or_else(|| format!("{address}: {part:?} is not shown in its place in {shown}"))?
            .1;
    }
    if !parts.contains(&UPDATED) && shown.contains(UPDATED) {
        return Err(format!("{address} says that web was updated: {shown}"));
    }
    face.close()
}

fn found(context: &mut Context<'_>) -> Result<(), String> {
    for (address, message, problem) in [
        ("/unparsed", UNFETCHED, "wrong.ts:2:14 in faulty: "),
        (
            "/missing",
            UNFETCHED,
            "missing.ts:1:8 in faulty: tx.marketplaces.module failed: gone.ts",
        ),
        (
            "/unnamed",
            UNRESOLVED,
            "unnamed.ts:1:8 in faulty: the page does not offer \"lodash\"",
        ),
        (
            "/undeclared",
            UNFETCHED,
            "undeclared.ts:1:8 in faulty: the page does not offer \"tx:base\"; declare base in the uses of undeclared",
        ),
        (
            "/faceless",
            UNFETCHED,
            "faceless.ts:1:8 in faulty: the page does not offer \"tx:library\", because library has no face",
        ),
        (
            "/pictured",
            UNFETCHED,
            "pictured.ts:1:18 in faulty: a browser cannot import logo.svg as a module; use its address instead",
        ),
        (
            "/itself",
            UNFETCHED,
            "itself.ts:1:8 in faulty: itself has to import its own files by relative path, not as \"tx:itself\"",
        ),
        (
            "/listed",
            "SyntaxError: ",
            "listed.ts:1:18 in faulty: list.json is not valid JSON",
        ),
    ] {
        shows(context, address, &[UNLOADED, message, problem])?;
    }
    Ok(())
}

fn offline(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.prepared("/unparsed", &[OFFLINE])?;
    face.until("globalThis.asked ?? null", |asked| *asked == json!(true))?;
    face.until(fixtures::SHOWN, |shown| {
        shown
            .as_str()
            .is_some_and(|shown| shown.starts_with(UNLOADED) && shown.contains(UNFETCHED))
    })?;
    face.is(
        "document.querySelectorAll(\".tx-notice\").length",
        &json!(1),
    )?;
    face.close()
}

fn updated(context: &mut Context<'_>) -> Result<(), String> {
    let web = Web::start(context.executable, context.repository)?;
    let mut context = Context {
        executable: context.executable,
        repository: context.repository,
        browser: context.browser,
        web: &web,
    };
    shows(&mut context, "/unparsed", &[UNFETCHED, "wrong.ts:2:14"])?;
    let newer = web.root.path().join("newer");
    write(
        &newer.join(".tx/config.json"),
        br#"{ "plugins": [{ "name": "web", "entry": "web.ts" }] }"#,
    )?;
    write(&newer.join("web.ts"), b"")?;
    added(context.executable, web.root.path(), &newer, "newer")?;
    let mut face = context.open("/mirror")?;
    face.until(
        "fetch(\"/-/check/mirror\").then((answer) => answer.json())",
        |checked| *checked == json!({ "updated": true }),
    )?;
    face.close()?;
    shows(
        &mut context,
        "/unparsed",
        &[UNFETCHED, "wrong.ts:2:14", UPDATED],
    )?;
    shows(
        &mut context,
        "/broken",
        &["This page failed while it was drawn.", "Inner", UPDATED],
    )
}

fn behind(context: &mut Context<'_>) -> Result<(), String> {
    let web = Web::bare(context.executable, context.repository)?;
    let mut context = Context {
        executable: context.executable,
        repository: context.repository,
        browser: context.browser,
        web: &web,
    };
    let mut face = context.open("/launcher")?;
    let checked = "fetch(\"/-/check/launcher\").then((answer) => answer.json())";
    face.becomes(checked, &json!({ "updated": false }))?;
    let root = launcher::bare(web.root.path());
    write(
        &root.join("plugins/launcher/web/face.tsx"),
        b"import { later } from \"tx:web\";\nexport default later;\n",
    )?;
    write(&root.join("plugins/web/later.ts"), b"export {};\n")?;
    fixtures::git(&root, &["add", "--all"])?;
    fixtures::git(&root, &["commit", "--quiet", "-m", "later"])?;
    face.becomes(checked, &json!({ "updated": true }))?;
    face.close()?;
    shows(
        &mut context,
        "/",
        &[
            UNLOADED,
            "SyntaxError: The requested module 'tx:web' does not provide an export named 'later'",
            UPDATED,
        ],
    )
}
