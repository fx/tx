use std::{
    path::{Path, PathBuf},
    thread,
    time::Instant,
};

use serde_json::{Value, json};

use super::{Context, NAMED, PATIENCE, STEP, command, scenarios::Scenario};
use crate::fixtures::{addresses::addresses, write};

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "tx has a plugin's members and version before a face or a provider runs, and refuses what the plugin does not declare as the host refuses it",
        undeclared,
    ),
    (
        "tx refuses by name what a browser does not provide, tx.use, and the fetch and storage a face or its provider declares",
        unprovided,
    ),
    (
        "tx.browse opens exactly the addresses the host opens, as the host writes them, and refuses the others in its words",
        judged,
    ),
    (
        "tx.browse opens a tab with no opener and no referrer",
        browsed,
    ),
    (
        "tx.clipboard.write copies on a secure origin and over plain HTTP under another name",
        copied,
    ),
    (
        "tx.plugins lists what is installed and opens a plugin at its address with no arguments",
        opened,
    ),
    ("tx.sleep waits as long as it is asked to", slept),
];

const MEMBERS: &str = r#"type Call = () => unknown;
const outcome = async (call: Call): Promise<string> => {
  let made: unknown;
  try {
    made = call();
  } catch (error) {
    return `threw ${error}`;
  }
  return Promise.resolve(made).then(() => "done", (error) => `rejected ${error}`);
};
const shape = (value: object): unknown =>
  Object.fromEntries(Object.entries(value).toSorted().map(([name, member]) =>
    [name, typeof member === "object" ? shape(member) : typeof member]));
const wrong = 1 as never;
export const seen = tx.version;
export const report = async () => ({
  version: tx.version,
  shape: shape(tx),
  frozen: Object.isFrozen(tx) && Object.isFrozen(tx.plugins),
  outcomes: await Promise.all([
    () => tx.browse("https://example.com/"),
    () => tx.browse("file:///etc/passwd"),
    () => tx.browse(wrong),
    () => tx.clipboard.write("text"),
    () => tx.clipboard.write(wrong),
    () => tx.plugins.list(),
    () => tx.plugins.open("mirror"),
    () => tx.plugins.open(wrong),
    () => tx.fetch({ url: "https://example.com/" }),
    () => tx.storage.read("key"),
    () => tx.storage.write("key", 1),
    () => tx.storage.remove("key"),
    () => tx.storage.list(),
    () => tx.sleep("1" as never),
    () => tx.sleep(Number.NaN),
  ].map(outcome)),
});
export const refused = async () => {
  const each = (value: object, path: string): (readonly [string, Call])[] =>
    Object.entries(value).flatMap(([name, member]) =>
      typeof member === "object" ? each(member, `${path}${name}.`)
        : typeof member === "function" ? [[`${path}${name}`, () => member({})] as const] : []);
  const offered = /^(browse|clipboard|plugins|sleep|use)/;
  const calls = each(tx, "").filter(([name]) => !offered.test(name));
  return Object.fromEntries(await Promise.all(calls.map(async ([name, call]) => [name, await outcome(call)])));
};
"#;

const COMMAND: &str = r#"import { report } from "./members.ts";
tx.command(async ({ out }) => out(JSON.stringify(await report())));
"#;

const BARE: &str = r#"import { seen } from "tx:lender";
import { refused, report } from "./members.ts";
const version = tx.version;
Object.assign(globalThis, { refused, report });
export default () => String(version === seen && seen !== "");
"#;

const GRANTED: &str = r#"import { refused } from "./members.ts";
Object.assign(globalThis, { refused });
export default ({ args }: { args: readonly string[] }) => (
  <>
    <output>{JSON.stringify(args)}</output>
    <button id="copy" onClick={() => tx.clipboard.write(`caf\u{e9} <b> ${location.origin}`)} />
    <button id="browse" onClick={() => tx.browse(`${location.origin}/mirror/opened`)} />
    <textarea id="field" />
  </>
);
"#;

pub fn write_granted(root: &Path) -> Result<PathBuf, String> {
    let granted = root.join("granted");
    let provides = json!({ "version": "1.0.0" });
    let all = json!({ "browse": true, "clipboard": true, "plugins": true, "storage": true, "fetch": true });
    let declared = json!({ "plugins": [
        { "name": "bare", "web": "bare.ts", "entry": "command.ts", "uses": { "lender": "^1.0.0" } },
        { "name": "lender", "web": "members.ts", "provides": provides, "capabilities": { "browse": true } },
        { "name": "granted", "web": "granted.tsx", "capabilities": all },
        { "name": "borrower", "web": "granted.tsx", "uses": { "origins": "^1.0.0" } },
        { "name": "origins", "web": "members.ts", "provides": provides, "capabilities": { "fetch": ["https://example.com"], "storage": true } },
    ] });
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        ("members.ts", MEMBERS),
        ("command.ts", COMMAND),
        ("bare.ts", BARE),
        ("granted.tsx", GRANTED),
    ] {
        write(&granted.join(name), text.as_bytes())?;
    }
    Ok(granted)
}

fn undeclared(context: &mut Context<'_>) -> Result<(), String> {
    let output = command(context.executable, context.web.root.path())
        .arg("bare")
        .output()
        .map_err(|error| format!("cannot start tx bare: {error}"))?;
    let said: Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        format!(
            "tx bare reported nothing: {error}: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    let mut face = context.open("/bare")?;
    face.shows("true")?;
    face.is("report()", &said)?;
    face.quiet()
}

fn unprovided(context: &mut Context<'_>) -> Result<(), String> {
    let absent = |how: &str, member: &str| {
        json!(format!(
            "{how} Error: tx.{member} is refused: a browser does not provide it to a face"
        ))
    };
    let mut wanted = json!({});
    for member in ["mount", "command", "provide", "stopping", "grid.print"] {
        wanted[member] = absent("threw", member);
    }
    for member in [
        "select",
        "input",
        "grid.select",
        "listen",
        "exec",
        "spawn",
        "audio.play",
        "marketplaces.list",
        "marketplaces.read",
        "marketplaces.module",
        "marketplaces.update",
    ] {
        wanted[member] = absent("rejected", member);
    }
    for (address, storing) in [
        ("/granted", "tx web does not provide it yet"),
        (
            "/borrower",
            "the plugin has not declared the storage capability, or it was not approved",
        ),
    ] {
        wanted["fetch"] =
            json!("rejected Error: tx.fetch is refused: tx web does not provide it yet");
        for member in ["read", "write", "remove", "list"] {
            let refused = if address == "/granted" {
                format!("storage.{member}")
            } else {
                String::from("storage")
            };
            wanted[format!("storage.{member}")] = json!(format!(
                "rejected Error: tx.{refused} is refused: {storing}"
            ));
        }
        let mut face = context.open(address)?;
        face.shows("[]")?;
        face.is("refused()", &wanted)?;
        face.refused(
            "tx.use(\"widgets\")",
            "tx.use is refused: a face imports tx:widgets instead",
        )?;
        face.quiet()?;
    }
    Ok(())
}

fn judged(context: &mut Context<'_>) -> Result<(), String> {
    let listed = addresses();
    let wanted: Vec<String> = listed
        .iter()
        .map(|text| match tx_plugin::address(text) {
            Ok(address) => format!("{address} _blank noopener,noreferrer"),
            Err(reason) => format!("Error: {}", tx_plugin::unopenable(&reason)),
        })
        .collect();
    let mut face = context.open("/granted")?;
    face.shows("[]")?;
    face.is(
        &format!(
            "{}.map((address) => {{ const given = []; globalThis.open = (...all) => {{ given.push(all.join(\" \")); }}; try {{ tx.browse(address); }} catch (error) {{ given.push(String(error)); }} return given.join(); }})",
            json!(listed)
        ),
        &json!(wanted),
    )?;
    face.quiet()
}

fn browsed(context: &mut Context<'_>) -> Result<(), String> {
    let address = format!("{}/mirror/opened", context.web.address);
    context.browser.discover()?;
    let mut face = context.open("/granted")?;
    face.shows("[]")?;
    face.press("#browse")?;
    let started = Instant::now();
    let tab = loop {
        if let Some(tab) = face.browser.pages(&address).into_iter().next() {
            break tab;
        }
        if started.elapsed() > PATIENCE {
            return Err(format!("no tab was opened at {address}"));
        }
        face.evaluate("0")?;
        thread::sleep(STEP);
    };
    let found = face
        .browser
        .inspect(&tab, "[opener === null, document.referrer]")?;
    if found != json!([true, ""]) {
        return Err(format!("the tab has an opener or a referrer: {found}"));
    }
    face.quiet()
}

fn copied(context: &mut Context<'_>) -> Result<(), String> {
    let named = context.web.address.replace("127.0.0.1", NAMED);
    for (origin, secure) in [(context.web.address.clone(), true), (named, false)] {
        context.browser.grant_clipboard(&origin)?;
        let mut face = context.at(&format!("{origin}/granted"), &[])?;
        face.shows("[]")?;
        face.is(
            "[isSecureContext, \"clipboard\" in navigator]",
            &json!([secure, secure]),
        )?;
        face.press("#copy")?;
        let wanted = json!(format!("caf\u{e9} <b> {origin}"));
        let started = Instant::now();
        loop {
            face.evaluate("document.querySelector(\"#field\").select()")?;
            face.browser.key(
                &face.session,
                &json!({
                    "type": "rawKeyDown", "key": "v", "code": "KeyV",
                    "windowsVirtualKeyCode": 86, "modifiers": 2,
                }),
            )?;
            let pasted = face.evaluate("document.querySelector(\"#field\").value")?;
            if pasted == wanted {
                break;
            }
            if started.elapsed() > PATIENCE {
                return Err(format!("{pasted} was pasted, not {wanted}"));
            }
            thread::sleep(STEP);
        }
        face.quiet()?;
    }
    Ok(())
}

fn opened(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/granted/a?q")?;
    face.shows("[\"a\"]")?;
    face.is(
        "tx.plugins.list().then(async (list) => [Object.isFrozen(list) && list.every(Object.isFrozen), JSON.stringify(list) === await (await fetch(\"/-/plugins\")).text(), list.filter(({ name }) => [\"web\", \"mirror\"].includes(name))])",
        &json!([true, true, [
            { "name": "web", "marketplace": "standard", "description": "Serves plugins' faces as web pages", "entry": true },
            { "name": "mirror", "marketplace": "tools", "entry": false },
        ]]),
    )?;
    face.evaluate("globalThis.kept = true; tx.plugins.open(\"granted\")")?;
    face.shows("[]")?;
    face.is("[location.pathname, kept]", &json!(["/granted", true]))?;
    face.evaluate("tx.plugins.open(\"mirror\")")?;
    face.until("document.title", |title| title == "mirror")?;
    face.shows("[]")?;
    face.is("location.pathname", &json!("/mirror"))?;
    face.quiet()
}

fn slept(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/bare")?;
    face.shows("true")?;
    face.is(
        "Promise.all([[60, 60], [0, 16], [-1, 16]].map(async ([asked, least]) => { const from = performance.now(); const given = await tx.sleep(asked); return given === undefined && performance.now() - from >= least; }))",
        &json!([true, true, true]),
    )?;
    face.is(
        "Promise.race([tx.sleep(2 ** 31).then(() => \"woke\"), tx.sleep(60).then(() => \"waits\")])",
        &json!("waits"),
    )?;
    face.quiet()
}
