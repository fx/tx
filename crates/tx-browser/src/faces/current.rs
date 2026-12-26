use std::{
    fs,
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    thread,
    time::Instant,
};

use serde_json::{Value, json};

use super::{
    Context, Face, PATIENCE, STEP, Web, command,
    fixtures::{self, CLOCK, CONCEALABLE, STREAMS},
    scenarios::Scenario,
};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "an update of the open face, and not one of another marketplace, shows a notice that leaves the face as it was until its button loads the page again",
        updated,
    ),
    (
        "an update of a provider's marketplace shows the notice",
        supplied,
    ),
    (
        "approval withdrawn from the face or from a provider shows the notice, and given again takes it away",
        withdrawn,
    ),
    ("a page that failed shows the notice too", mended),
    (
        "a page hidden during an update holds no stream and shows the notice once it is shown",
        hidden,
    ),
    (
        "a page opened in the background lists the plugins with no stream, and shows the notice of an update since once it is shown",
        background,
    ),
    (
        "a page catches up with a server that was stopped and started again",
        restarted,
    ),
    (
        "ten pages of which one is shown all load and hold one stream",
        crowded,
    ),
    (
        "a page that cannot open the stream works without it and asks for it again, ever later",
        unreached,
    ),
];

const NOTICE: &str = "document.querySelector(\".tx-update\")?.innerText ?? null";
const DESCRIBED: &str = "tx.plugins.list().then((list) => list.find(({ name }) => name === \"steady\").description ?? null)";
const SAID: &str = "This page was updated. Load again";
const CLOSED: u8 = 2;
const BAD_GATEWAY: &[u8] =
    b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";

const FORM: &str = r#"export default () => <form><input id="name" /><p>first</p></form>;"#;

pub fn cloned(root: &Path, name: &str) -> PathBuf {
    root.join("data/tx/marketplaces").join(name)
}

pub fn approve(executable: &Path, root: &Path, name: &str) -> Result<(), String> {
    let output = command(executable, root)
        .args(["marketplace", "approve", name, "--approve"])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!("{name} was not approved: {}", output.status))
}

pub fn write_cloned(executable: &Path, root: &Path) -> Result<(), String> {
    let provides = json!({ "version": "1.0.0" });
    let plain = |name: &str| json!([{ "name": name, "web": "face.tsx" }]);
    for (name, plugins, face) in [
        ("forms", plain("form"), FORM),
        ("apart", plain("aside"), FORM),
        (
            "supply",
            json!([{ "name": "parts", "web": "face.tsx", "provides": provides }]),
            FORM,
        ),
        (
            "demand",
            json!([{ "name": "whole", "web": "face.tsx", "uses": { "parts": "^1.0.0" } }]),
            "export { default } from \"tx:parts\";",
        ),
        (
            "lent",
            json!([{ "name": "lens", "web": "face.tsx", "provides": provides, "capabilities": { "browse": true } }]),
            FORM,
        ),
        (
            "borrowed",
            json!([{ "name": "camera", "web": "face.tsx", "uses": { "lens": "^1.0.0" } }]),
            FORM,
        ),
        (
            "failing",
            plain("faulted"),
            "export default () => { throw new Error(\"first\"); };",
        ),
        ("unseen", plain("covert"), FORM),
        (
            "later",
            json!([{ "name": "unopened", "web": "face.tsx", "capabilities": { "plugins": true } }]),
            FORM,
        ),
        (
            "lasting",
            json!([{ "name": "steady", "web": "face.tsx", "capabilities": { "plugins": true } }]),
            FORM,
        ),
    ] {
        let path = cloned(root, name);
        let declared = json!({ "plugins": plugins });
        write(
            &path.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&path.join("face.tsx"), face.as_bytes())?;
        fixtures::committed(&path)?;
    }
    for name in ["demand", "lent", "borrowed", "later", "lasting"] {
        approve(executable, root, name)?;
    }
    Ok(())
}

pub fn update(web: &Web, name: &str) -> Result<(), String> {
    let path = cloned(web.root.path(), name);
    write(
        &path.join("face.tsx"),
        FORM.replace("first", "second").as_bytes(),
    )?;
    fixtures::git(&path, &["commit", "--quiet", "--all", "-m", "update"])
}

pub fn describe(web: &Web, name: &str, text: &str) -> Result<(), String> {
    let path = cloned(web.root.path(), name);
    let manifest = path.join(".tx/config.json");
    let written = fs::read(&manifest).map_err(|error| error.to_string())?;
    let mut declared: Value =
        serde_json::from_slice(&written).map_err(|error| error.to_string())?;
    declared["plugins"][0]["description"] = json!(text);
    write(&manifest, declared.to_string().as_bytes())?;
    fixtures::git(&path, &["commit", "--quiet", "--all", "-m", "describe"])
}

impl Face<'_> {
    pub fn notified(&mut self) -> Result<(), String> {
        self.becomes(NOTICE, &json!(SAID))
    }

    pub fn unnotified(&mut self) -> Result<(), String> {
        self.becomes(NOTICE, &Value::Null)
    }

    pub fn hears(&mut self) -> Result<(), String> {
        self.until("typeof heard", |kind| kind == "string")
            .map(drop)
    }

    fn reloaded(&mut self, text: &str) -> Result<(), String> {
        self.press(".tx-update button")?;
        self.shows(text)?;
        self.hears()?;
        self.unnotified()
    }
}

fn opened<'a>(context: &'a mut Context<'_>, address: &str) -> Result<Face<'a>, String> {
    let mut face = context.prepared(address, &[CONCEALABLE, STREAMS])?;
    face.shows("first")?;
    face.hears()?;
    face.unnotified()?;
    Ok(face)
}

fn updated(context: &mut Context<'_>) -> Result<(), String> {
    const FACE: &str = "[document.querySelector(\"#name\").value, document.activeElement.id, document.querySelector(\"#name\").selectionStart, JSON.stringify(document.querySelector(\"form\").getBoundingClientRect()), document.documentElement.scrollHeight, document.querySelector(\"#tx-root\").innerHTML, globalThis.kept ?? null]";
    let web = context.web;
    let mut face = opened(context, "/form")?;
    face.evaluate("globalThis.kept = heard; { const name = document.querySelector(\"#name\"); name.focus(); name.value = \"half\"; name.setSelectionRange(2, 2); }")?;
    let before = face.evaluate(FACE)?;
    update(web, "apart")?;
    face.until("heard !== kept", |changed| *changed == json!(true))?;
    face.unnotified()?;
    update(web, "forms")?;
    face.notified()?;
    face.is(FACE, &before)?;
    face.reloaded("second")?;
    face.is("globalThis.kept ?? null", &Value::Null)?;
    face.quiet()
}

fn supplied(context: &mut Context<'_>) -> Result<(), String> {
    let web = context.web;
    let mut face = opened(context, "/whole")?;
    update(web, "supply")?;
    face.notified()?;
    face.reloaded("second")?;
    face.quiet()
}

fn withdrawn(context: &mut Context<'_>) -> Result<(), String> {
    let (web, executable) = (context.web, context.executable);
    for (address, name) in [
        ("/lens", "lent"),
        ("/camera", "lent"),
        ("/camera", "borrowed"),
    ] {
        let mut face = opened(context, address)?;
        let approval = web.root.path().join("data/tx/approvals").join(name);
        fs::remove_file(approval.with_extension("json"))
            .map_err(|error| format!("{} is not removed: {error}", approval.display()))?;
        face.notified()?;
        approve(executable, web.root.path(), name)?;
        face.unnotified()?;
        face.quiet()?;
    }
    Ok(())
}

fn mended(context: &mut Context<'_>) -> Result<(), String> {
    let web = context.web;
    let mut face = context.prepared("/faulted", &[STREAMS])?;
    face.until(fixtures::SHOWN, |shown| {
        shown
            .as_str()
            .is_some_and(|shown| shown.starts_with("This page failed while it was drawn."))
    })?;
    face.hears()?;
    face.unnotified()?;
    update(web, "failing")?;
    face.notified()?;
    face.reloaded("second")?;
    face.close()
}

fn hidden(context: &mut Context<'_>) -> Result<(), String> {
    let web = context.web;
    let mut face = opened(context, "/covert")?;
    face.is("streams()", &json!([1]))?;
    face.evaluate("conceal(true)")?;
    face.is("streams()", &json!([CLOSED]))?;
    update(web, "unseen")?;
    face.is("streams()", &json!([CLOSED]))?;
    face.unnotified()?;
    face.evaluate("conceal(false)")?;
    face.notified()?;
    face.is("streams()", &json!([CLOSED, 1]))?;
    face.quiet()
}

fn background(context: &mut Context<'_>) -> Result<(), String> {
    let web = context.web;
    let mut face = context.prepared("/unopened", &[CONCEALABLE, "conceal(true);", STREAMS])?;
    face.shows("first")?;
    face.is(
        "tx.plugins.list().then((list) => list.some(({ name }) => name === \"unopened\"))",
        &json!(true),
    )?;
    update(web, "later")?;
    face.is("streams()", &json!([]))?;
    face.unnotified()?;
    face.evaluate("conceal(false)")?;
    face.notified()?;
    face.is("streams()", &json!([1]))?;
    face.press(".tx-update button")?;
    face.shows("second")?;
    face.unnotified()?;
    face.quiet()
}

fn refusing(address: &str) -> Result<TcpListener, String> {
    TcpListener::bind(address)
        .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
        .map_err(|error| format!("{address} is taken: {error}"))
}

fn refuse(mut stream: TcpStream) -> io::Result<bool> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    let asked = stream.read(&mut [0; 4096])? > 0;
    if asked {
        stream.write_all(BAD_GATEWAY)?;
    }
    Ok(asked)
}

fn refused(listener: &TcpListener) -> Result<(), String> {
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        match listener.accept().and_then(|(stream, _)| refuse(stream)) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(STEP),
            Err(error) => return Err(format!("the page's request was not refused: {error}")),
        }
    }
    Err(String::from(
        "the page did not ask for the stream again in time",
    ))
}

fn restarted(context: &mut Context<'_>) -> Result<(), String> {
    let web = Web::start(context.executable, context.repository)?;
    let mut context = Context {
        executable: context.executable,
        repository: context.repository,
        browser: context.browser,
        web: &web,
    };
    let executable = context.executable;
    let mut face = context.prepared("/steady", &[CLOCK, STREAMS])?;
    face.shows("first")?;
    face.hears()?;
    face.holds("[streams(), waits()]", &json!([[1], []]))?;
    web.stop();
    face.becomes("[streams(), waits()]", &json!([[CLOSED], [1000]]))?;
    let proxy = refusing(web.listen())?;
    face.evaluate("advance(1000)")?;
    refused(&proxy)?;
    drop(proxy);
    face.becomes("[streams(), waits()]", &json!([[CLOSED, CLOSED], [2000]]))?;
    face.holds(DESCRIBED, &Value::Null)?;
    describe(&web, "lasting", "changed")?;
    web.restart(executable)?;
    face.unnotified()?;
    face.holds(DESCRIBED, &Value::Null)?;
    face.evaluate("advance(2000)")?;
    face.notified()?;
    face.holds(DESCRIBED, &json!("changed"))?;
    describe(&web, "lasting", "changed again")?;
    face.becomes(DESCRIBED, &json!("changed again"))?;
    face.holds("[streams(), waits()]", &json!([[CLOSED, CLOSED, 1], []]))?;
    face.unlogged()
}

fn crowded(context: &mut Context<'_>) -> Result<(), String> {
    const PAGES: usize = 10;
    let mut sessions = Vec::new();
    for page in 0..PAGES {
        let concealed = format!("conceal({});", page + 1 < PAGES);
        sessions.push(
            context
                .prepared("/mirror", &[CONCEALABLE, &concealed, STREAMS])?
                .session,
        );
    }
    for (page, session) in sessions.into_iter().enumerate() {
        let mut face = Face {
            browser: context.browser,
            session,
        };
        face.shows("[]")?;
        let open: &[u8] = if page + 1 < PAGES { &[] } else { &[1] };
        face.becomes("streams()", &json!(open))?;
    }
    Ok(())
}

fn unreached(context: &mut Context<'_>) -> Result<(), String> {
    let elsewhere = "globalThis.elsewhere = \"/-/nothing\";";
    let mut face = context.prepared("/granted", &[CLOCK, STREAMS, elsewhere])?;
    face.shows("[]")?;
    face.holds(
        "tx.plugins.list().then((list) => list.length > 0)",
        &json!(true),
    )?;
    for wait in [1000, 2000, 4000, 8000, 16_000, 30_000, 30_000] {
        face.becomes("waits()", &json!([wait]))?;
        face.holds("typeof heard", &json!("undefined"))?;
        face.evaluate(&format!("advance({wait})"))?;
    }
    face.becomes("waits()", &json!([30_000]))?;
    face.unnotified()?;
    face.evaluate("globalThis.elsewhere = undefined; advance(30000)")?;
    face.hears()?;
    face.unlogged()
}
