use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Child, Stdio},
    thread,
    time::Instant,
};

use serde_json::{Value, json};

use super::{
    Context, Face, PATIENCE, STEP, announced, command,
    fixtures::{CLOCK, CONCEALABLE},
    launcher::copied,
    scenarios::Scenario,
};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "the face of notes says which command to run while its server does not run, each time, and lists the notes once it does",
        stopped,
    ),
    (
        "a note added on one page of notes is shown on another with no reload",
        told,
    ),
    (
        "the form of notes keeps its text when a note is refused or no answer comes, saying which, sends it once and is empty afterwards",
        kept,
    ),
    (
        "a page of another origin that writes to the server of notes directly is refused and adds nothing",
        refused,
    ),
];

const DECLARED: &str = "127.0.0.1:7359";
const ANOTHER_LOOPBACK_NETWORK: u8 = 0x80;
const LIST: &str =
    "[...document.querySelectorAll(\".notes li\")].map(({ innerText }) => innerText)";
const EMPTY: &str = "document.querySelector(\".notes\")?.innerText.includes(\"No notes yet.\")";
const ALERT: &str = "document.querySelectorAll(\".notes > [role=alert]\")[1]?.innerText ?? null";
const REFUSAL: &str = "document.querySelectorAll(\".notes > [role=alert]\")[0]?.innerText ?? null";
const FIELD: &str = "document.querySelector(\".notes input\").value";
const FOCUS: &str = "document.querySelector(\".notes input\").focus()";
const COMMAND: &str = "Run tx notes serve on the machine that runs tx web";
const NEXT: &str = "advance(waits()[0])";
const COUNTED: &str = "{ const send = fetch; globalThis.followed = 0; globalThis.asking = 0; globalThis.fetch = async (address, options) => { const watching = options?.headers?.[\"tx-request\"]?.includes(\"/changes\"); asking += 1; const answer = await send(address, options); if (!watching) { await answer.clone().arrayBuffer(); } else if (answer.ok) { followed += 1; } asking -= 1; return answer; }; }";
const HELD: &str = "{ const send = fetch; const { promise, resolve } = Promise.withResolvers(); globalThis.sent = 0; globalThis.release = resolve; globalThis.fetch = async (address, options) => { const adding = options?.headers?.[\"tx-request\"]?.includes(\"/add\"); if (adding) { sent += 1; await promise; } const answer = await send(address, options); if (adding && globalThis.lost) { throw new TypeError(\"lost\"); } return answer; }; }";

fn address() -> String {
    let [_, high, middle, low] = process::id().to_be_bytes();
    format!(
        "127.{}.{middle}.{low}:7359",
        high | ANOTHER_LOOPBACK_NETWORK
    )
}

fn relocate(file: &Path) -> Result<(), String> {
    let text = fs::read_to_string(file).map_err(|error| error.to_string())?;
    if !text.contains(DECLARED) {
        return Err(format!("{} does not name {DECLARED}", file.display()));
    }
    write(file, text.replace(DECLARED, &address()).as_bytes())
}

pub fn write_example(repository: &Path, root: &Path) -> Result<PathBuf, String> {
    let example = root.join("example");
    let own = example.join("plugins/notes");
    copied(&repository.join("plugins/notes"), &own)?;
    let manifest =
        fs::read(repository.join(".tx/config.json")).map_err(|error| error.to_string())?;
    let mut declared: Value =
        serde_json::from_slice(&manifest).map_err(|error| error.to_string())?;
    let notes = declared["plugins"]
        .as_array_mut()
        .and_then(|plugins| plugins.iter_mut().find(|plugin| plugin["name"] == "notes"))
        .ok_or("the repository's manifest does not list notes")?
        .take();
    let manifest = example.join(".tx/config.json");
    write(
        &manifest,
        json!({ "plugins": [notes] }).to_string().as_bytes(),
    )?;
    for file in [manifest, own.join("index.ts"), own.join("web/face.tsx")] {
        relocate(&file)?;
    }
    Ok(example)
}

struct Server(Child);

impl Server {
    fn start(context: &Context<'_>) -> Result<Self, String> {
        let child = command(context.executable, context.web.root.path())
            .args(["notes", "serve"])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("tx notes serve does not start: {error}"))?;
        let mut server = Self(child);
        let line = announced(&mut server.0);
        if line.starts_with(&format!("keeping notes on {}; ", address())) {
            return Ok(server);
        }
        Err(format!(
            "tx notes serve printed no address in time: {line:?}"
        ))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

impl Face<'_> {
    fn note(&mut self, text: &str) -> Result<(), String> {
        self.evaluate(FOCUS)?;
        self.types(text)?;
        self.key("Enter", 0)
    }

    fn names_the_command(&mut self, place: &str) -> Result<(), String> {
        self.until(place, |said| {
            said.as_str().is_some_and(|said| said.contains(COMMAND))
        })
        .map(drop)
    }

    fn arrives(&mut self, wanted: &Value) -> Result<(), String> {
        let started = Instant::now();
        loop {
            let found = self.evaluate("[location.href, document.body?.innerText]");
            if found.as_ref() == Ok(wanted) {
                return Ok(());
            }
            if started.elapsed() > PATIENCE {
                return Err(format!("{wanted} never came: {found:?}"));
            }
            thread::sleep(STEP);
        }
    }
}

fn opened<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let mut face = context.prepared("/notes", &[CONCEALABLE])?;
    face.becomes(EMPTY, &json!(true))?;
    Ok(face)
}

fn stopped(context: &mut Context<'_>) -> Result<(), String> {
    const IDLE: &str = "[followed, asking, waits().length]";
    let session = context.prepared("/notes", &[CLOCK, COUNTED])?.session;
    let mut face = context.on(&session);
    face.becomes(IDLE, &json!([0, 0, 1]))?;
    face.names_the_command(ALERT)?;
    let server = Server::start(context)?;
    let mut face = context.on(&session);
    face.press(".notes > button")?;
    face.becomes(EMPTY, &json!(true))?;
    face.holds(ALERT, &json!(""))?;
    face.note("milk")?;
    face.becomes(LIST, &json!(["milk"]))?;
    face.evaluate(NEXT)?;
    face.becomes(IDLE, &json!([1, 0, 0]))?;
    drop(server);
    face.becomes(IDLE, &json!([1, 0, 1]))?;
    face.holds(ALERT, &json!(""))?;
    face.evaluate(NEXT)?;
    face.names_the_command(ALERT)?;
    face.becomes(IDLE, &json!([1, 0, 1]))?;
    let _server = Server::start(context)?;
    let mut face = context.on(&session);
    face.evaluate(NEXT)?;
    face.becomes(ALERT, &json!(""))?;
    face.becomes(EMPTY, &json!(true))?;
    face.becomes(IDLE, &json!([2, 0, 0]))?;
    face.unlogged()
}

fn told(context: &mut Context<'_>) -> Result<(), String> {
    let _server = Server::start(context)?;
    let adding = opened(context)?.session;
    let mut other = opened(context)?;
    other.evaluate("globalThis.kept = true")?;
    let other = other.session;
    for (note, list) in [("milk", json!(["milk"])), ("tea", json!(["milk", "tea"]))] {
        context.on(&adding).note(note)?;
        context.on(&other).becomes(LIST, &list)?;
        context.on(&adding).becomes(LIST, &list)?;
        context.on(&adding).becomes(FIELD, &json!(""))?;
    }
    context.on(&other).holds("kept", &json!(true))?;
    context.on(&adding).quiet()?;
    context.on(&other).quiet()
}

fn kept(context: &mut Context<'_>) -> Result<(), String> {
    let session = context.prepared("/notes", &[HELD, "release();"])?.session;
    let mut face = context.on(&session);
    face.names_the_command(ALERT)?;
    face.note("milk")?;
    face.names_the_command(REFUSAL)?;
    face.holds(
        &format!("({REFUSAL}).includes(\"was not added\")"),
        &json!(false),
    )?;
    face.holds(FIELD, &json!("milk"))?;
    let _server = Server::start(context)?;
    let mut face = context.on(&session);
    face.key("Enter", 0)?;
    face.becomes(LIST, &json!(["milk"]))?;
    face.becomes(FIELD, &json!(""))?;
    face.holds(REFUSAL, &json!(""))?;
    face.evaluate(FOCUS)?;
    face.evaluate("document.execCommand(\"insertText\", false, \"a\".repeat(4097))")?;
    face.key("Enter", 0)?;
    face.until(REFUSAL, |said| {
        said.as_str().is_some_and(|said| {
            said == "The note was not added. A note is at most 4096 bytes long."
        })
    })?;
    face.holds(&format!("{FIELD}.length"), &json!(4097))?;
    face.holds(LIST, &json!(["milk"]))?;
    face.unlogged()?;

    let mut face = context.prepared("/notes", &[HELD])?;
    face.becomes(LIST, &json!(["milk"]))?;
    face.note("tea")?;
    face.key("Enter", 0)?;
    face.holds("sent", &json!(1))?;
    face.holds(FIELD, &json!("tea"))?;
    face.evaluate("release()")?;
    face.becomes(LIST, &json!(["milk", "tea"]))?;
    face.becomes(FIELD, &json!(""))?;
    face.evaluate("globalThis.lost = true")?;
    face.note("jam")?;
    face.until(REFUSAL, |said| {
        said.as_str().is_some_and(|said| {
            said.starts_with("No answer came.")
                && said.ends_with("Look whether the note is in the list before you add it again.")
        })
    })?;
    face.holds(FIELD, &json!("jam"))?;
    face.becomes(LIST, &json!(["milk", "tea", "jam"]))?;
    face.quiet()
}

fn refused(context: &mut Context<'_>) -> Result<(), String> {
    const SAID: &str = "A web page may not ask this server.";
    let _server = Server::start(context)?;
    let other = context.web.open.address();
    let to = format!("http://{}/add", address());
    let mut page = context.at(&other, &[])?;
    page.is("location.origin", &json!(other))?;
    page.is(
        &format!("fetch(\"{to}\", {{ method: \"POST\", mode: \"no-cors\", body: \"written\" }}).then(({{ type }}) => type)"),
        &json!("opaque"),
    )?;
    page.evaluate(&format!(
        "{{ const form = document.createElement(\"form\"); Object.assign(form, {{ action: \"{to}\", method: \"post\", enctype: \"text/plain\" }}); const field = document.createElement(\"input\"); Object.assign(field, {{ name: \"note\", value: \"written\" }}); form.append(field); document.documentElement.append(form); setTimeout(() => form.submit()); }}"
    ))?;
    page.arrives(&json!([to, SAID]))?;
    page.close()?;
    let mut face = opened(context)?;
    face.holds(LIST, &json!([]))?;
    face.quiet()
}
