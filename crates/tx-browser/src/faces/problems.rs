use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde_json::json;

use super::{Context, Face, Web, added, fixtures, launcher, scenarios::Scenario};
use crate::fixtures::write;

const UPDATED: &str = "web was updated. Stop tx web and start it again.";
const NEEDED: &str = "If this import is from tx:web or React, the web that is running does not offer that name. A newer web may: run tx update, then stop tx web and start it again. If that does not help, the name may be misspelled.";
const HELD: &str = "{ const { fetch } = globalThis; globalThis.fetch = (...given) => new Promise((resolve) => { globalThis.release = async () => { const checked = await (await fetch(...given)).json(); resolve({ json: async () => ({ ...checked, problem: { problem: \"answered\" } }) }); return checked.updated; }; }); }";
const OFFLINE: &str = "globalThis.fetch = () => { globalThis.asked = true; return Promise.reject(new Error(\"offline\")); };";
const UNLOADED: &str = "This page cannot be loaded.";
const UNFETCHED: &str = "TypeError: Failed to fetch dynamically imported module: http://";
const UNDRAWN: &str = "This page failed while it was drawn.";
const UNOFFERED: &str =
    "SyntaxError: The requested module 'tx:web' does not provide an export named 'useLater'";
const UNHOOKED: &str =
    "SyntaxError: The requested module 'react' does not provide an export named 'useLater'";
const THROWN: &[(&str, &str, bool)] = &[
    (
        "shell",
        "The requested module 'http://127.0.0.1:7350/-/shell/1f0c/shell/web.tsx' doesn't provide an export named: 'useLater'",
        true,
    ),
    (
        "own",
        "The requested module 'http://127.0.0.1:7350/-/m/faulty/live/library.ts' doesn't provide an export named: 'gone'",
        false,
    ),
    (
        "provider",
        "The requested module 'tx:widgets' does not provide an export named 'gone'",
        false,
    ),
    (
        "unnamed",
        "Importing binding name 'useLater' is not found.",
        true,
    ),
    (
        "starred",
        "Importing binding name 'default' cannot be resolved by star export entries.",
        true,
    ),
    (
        "indirect",
        "Indirectly exported binding name 'default' cannot be resolved by star export entries.",
        true,
    ),
    ("parsed", "\"react\" is not valid JSON", false),
    (
        "quoted",
        "In line 1: The requested module 'tx:web' does not provide an export named 'useLater'",
        false,
    ),
    (
        "continued",
        "The requested module 'tx:web' does not provide an export named 'useLater' is an example",
        false,
    ),
    (
        "nested",
        "Importing binding name 'part' failed: Importing binding name 'useLater' is not found.",
        false,
    ),
];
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
        "an import that tx:web or React does not offer is shown with what to do, once the check has answered",
        lacking,
    ),
    (
        "that advice is shown when the check cannot be asked for",
        unanswered,
    ),
    (
        "a missing export is recognised in the words of other browsers, and nothing else is taken for one",
        worded,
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
        { "name": "lacking", "web": "lacking.ts" },
        { "name": "hooked", "web": "hooked.ts" },
        { "name": "lazy", "web": "lazy.tsx" },
        { "name": "exportless", "web": "exportless.ts" },
        { "name": "thrown", "web": "thrown.ts" },
        { "name": "library", "entry": "library.ts", "provides": provides },
    ] });
    let texts: BTreeMap<_, _> = THROWN.iter().map(|(name, text, _)| (name, text)).collect();
    let thrown = format!(
        "const texts = {};\nthrow new SyntaxError(texts[location.pathname.split(\"/\").at(-1)]);\n",
        json!(texts)
    );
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
        (
            "lacking.ts",
            "import { useLater } from \"tx:web\";\nexport default useLater;\n",
        ),
        (
            "hooked.ts",
            "import { useLater } from \"react\";\nexport default useLater;\n",
        ),
        (
            "lazy.tsx",
            "import { lazy, Suspense } from \"react\";\nconst Part = lazy(() => import(\"./lacking.ts\"));\nexport default () => <Suspense><Part /></Suspense>;\n",
        ),
        (
            "exportless.ts",
            "import { gone } from \"./library.ts\";\nexport default gone;\n",
        ),
        ("thrown.ts", &thrown),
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
    unasked(address, shown, parts)?;
    face.close()
}

fn unasked(address: &str, shown: &str, parts: &[&str]) -> Result<(), String> {
    for advice in [UPDATED, NEEDED] {
        if !parts.contains(&advice) && shown.contains(advice) {
            return Err(format!("{address} says {advice:?}: {shown}"));
        }
    }
    Ok(())
}

fn held<'a>(
    context: &'a mut Context<'_>,
    address: &str,
    begins: &str,
) -> Result<(Face<'a>, String), String> {
    let mut face = context.prepared(address, &[HELD])?;
    face.becomes("typeof globalThis.release", &json!("function"))?;
    let shown = face.evaluate(fixtures::SHOWN)?;
    let shown = shown.as_str().unwrap_or_default();
    if !shown.starts_with(begins) {
        return Err(format!(
            "{address} does not show {begins:?} at once: {shown}"
        ));
    }
    unasked(address, shown, &[])?;
    face.is("release()", &json!(false))?;
    Ok((face, shown.to_owned()))
}

fn advises(
    context: &mut Context<'_>,
    address: &str,
    message: &str,
    needed: bool,
) -> Result<(), String> {
    let failed = format!("{UNLOADED}\n\n{message}");
    let (mut face, _) = held(context, address, &failed)?;
    let advice = if needed {
        format!("\n\n{NEEDED}")
    } else {
        String::new()
    };
    face.shows(&format!("{failed}\nanswered{advice}"))?;
    face.close()
}

fn lacking(context: &mut Context<'_>) -> Result<(), String> {
    for (address, message, needed) in [
        ("/lacking", UNOFFERED, true),
        ("/hooked", UNHOOKED, true),
        (
            "/exportless",
            "SyntaxError: The requested module './library.ts' does not provide an export named 'gone'",
            false,
        ),
    ] {
        advises(context, address, message, needed)?;
    }
    let (mut face, failed) = held(context, "/lazy", &format!("{UNDRAWN}\n\n{UNOFFERED}\n"))?;
    face.shows(&format!("{failed}\n\n{NEEDED}"))?;
    face.close()
}

fn unanswered(context: &mut Context<'_>) -> Result<(), String> {
    for (address, message) in [("/lacking", UNOFFERED), ("/hooked", UNHOOKED)] {
        let mut face = context.prepared(address, &[OFFLINE])?;
        face.shows(&format!("{UNLOADED}\n\n{message}\n\n{NEEDED}"))?;
        face.holds("globalThis.asked", &json!(true))?;
        face.close()?;
    }
    let mut face = context.prepared("/lazy", &[OFFLINE])?;
    face.until(fixtures::SHOWN, |shown| {
        shown.as_str().is_some_and(|shown| {
            shown.starts_with(&format!("{UNDRAWN}\n\n{UNOFFERED}\n"))
                && shown.ends_with(&format!("\n\n{NEEDED}"))
        })
    })?;
    face.holds("globalThis.asked", &json!(true))?;
    face.close()
}

fn worded(context: &mut Context<'_>) -> Result<(), String> {
    for (name, message, needed) in THROWN {
        let address = format!("/thrown/{name}");
        advises(
            context,
            &address,
            &format!("SyntaxError: {message}"),
            *needed,
        )?;
    }
    Ok(())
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
    shows(&mut context, "/broken", &[UNDRAWN, "Inner", UPDATED])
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
