use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Context, command, scenarios::Scenario};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "tx.storage does in a face what it does in a command, refusals and their words included",
        shared,
    ),
    (
        "a provider's storage is not open to a face that declares none",
        borrowed,
    ),
    (
        "two plugins with one key each keep their own value over a reload, under their marketplace and name",
        apart,
    ),
    (
        "a browser with no IndexedDB, or one that fails, rejects saying why",
        failing,
    ),
    (
        "a write that the browser does not keep rejects and leaves the value before it",
        unkept,
    ),
];

const CASES: &str = r#"type Case = () => unknown;
const shown = (value: unknown): string =>
  JSON.stringify(value, (_, item: unknown) => Object.is(item, -0) ? "-0" : item === undefined ? "undefined" : item) ?? "undefined";
const outcome = async (call: Case): Promise<string> => {
  let made: unknown;
  try {
    made = call();
  } catch (error) {
    return `threw ${error}`;
  }
  return Promise.resolve(made).then(shown, (error) => `rejected ${error}`);
};
const lying = (items: unknown[], iterate: () => Iterator<unknown>) => Object.assign(items, { [Symbol.iterator]: iterate });
const none = () => [][Symbol.iterator]();
const throwing = () => { throw new RangeError("iterated"); };
const long = (length: unknown) => new Proxy(["a"], { get: (target, name) => name === "length" ? length : Reflect.get(target, name) });
const { storage } = tx;
const wrong = (value: unknown) => value as string;
const kept = (value: unknown) => async () => {
  const written = await storage.write("kept", value);
  const [one, two] = [await storage.read("kept"), await storage.read("kept")];
  return [written, one, two, typeof one === "object" && one !== null && one === two, Object.keys(one ?? {})];
};
const refused = (value: unknown) => () => storage.write("refused", value);
class Named { readonly a = 1; }
const cyclic: Record<string, unknown> = { list: [] };
(cyclic["list"] as unknown[]).push({ cyclic });
const twice = { a: 1 };
let reads = 0;
const listed = async (prefix?: string) => {
  const keys = await storage.list(prefix);
  return [keys, Object.isFrozen(keys)];
};
const stores: Case[] = [
  () => storage.read(wrong(1)),
  () => storage.write(wrong(undefined), () => 1),
  () => storage.remove(wrong(null)),
  () => storage.list(wrong(1)),
  () => storage.list(wrong(null)),
  () => storage.read("\ud800"),
  () => storage.write("\udc00a", 1),
  () => storage.write("\udc00a", undefined),
  () => storage.remove("a\ud800"),
  () => storage.list("\ud800"),
  ...[() => 1, Symbol("a"), 1n, undefined, Number.NaN, -Infinity, new Date(0), new Map(), new Named(), new (class {})(), Uint8Array.of(1),
    Object.create({}), Object.create(null, { constructor: { value: Named } }), { a: [{ b: undefined }] }, { a: undefined, b: { c: () => 1 } }, [1, , 2], [[Number.NaN]], cyclic,
    lying([() => 1], none), lying([1, undefined], none), long("1"), Object.assign([1], { extra: 1 }), Object.assign([], { "-1": 1 }), new (class extends Array {})(), { "a.b": [Symbol()] }, Promise.resolve(1),
  ].map(refused),
  refused({ get a() { throw new RangeError("own"); } }),
  () => storage.read("refused"),
  () => storage.remove("refused"),
  ...[null, true, "", 0, -0, 1e300, [], {}, [1, [null, "\ud800"]], { b: 1, a: { "": [] }, 1: 2 }, JSON.parse("{\"__proto__\":{\"a\":1}}"),
    Object.assign(Object.create(null), { a: 1 }), [twice, twice], "caf\u{e9} \u{1f600}", new Proxy({ a: 1 }, {}), lying([1, 2], none), lying([1, [lying([3], throwing)]], throwing), long(0), long(1), long(-1), long(Number.NaN)].map(kept),
  kept({ get a() { reads += 1; return reads; } }),
  async () => {
    const value = { a: 1 };
    const writing = storage.write("kept", value);
    value.a = 2;
    await writing;
    return storage.read("kept");
  },
  () => Promise.all([storage.write("order", 1), storage.write("order", 2), storage.read("order"), storage.remove("order"), storage.read("order")]),
  () => storage.remove("absent"),
  () => storage.remove("kept"),
  () => storage.read("kept"),
  () => Promise.all(["b", "a", "\uffff", "\u{10000}", "\u{10001}", "ab", "a\0", "caf\u{e9}", "a", ""].map((key) => storage.write(key, key))),
  () => storage.read(""),
  () => listed(),
  () => listed(undefined),
  () => listed(""),
  () => listed("a"),
  () => listed("none"),
  () => Promise.all(["b", "a", "\uffff", "\u{10000}", "\u{10001}", "ab", "a\0", "caf\u{e9}", ""].map((key) => storage.remove(key))),
  () => listed(),
];
export const report = async (): Promise<readonly string[]> => {
  const outcomes: string[] = [];
  for (const call of stores) {
    outcomes.push(`${call} ${await outcome(call)}`);
  }
  return outcomes;
};
"#;

const COMMAND: &str = r#"import { report } from "./cases.ts";
tx.command(async ({ out }) => out(JSON.stringify(await report())));
"#;

const ASKER: &str = r#"import { report } from "./cases.ts";
Object.assign(globalThis, { report });
export default () => "asker";
"#;

const NAMED: &str = r#"import "tx:web";
export default () => "ready";
"#;

pub fn write_asking(root: &Path) -> Result<PathBuf, String> {
    let asking = root.join("asking");
    let declared = json!({ "plugins": [
        { "name": "asker", "web": "asker.ts", "entry": "command.ts", "capabilities": { "storage": true } },
        { "name": "keeper", "web": "named.ts", "capabilities": { "storage": true } },
        { "name": "borrowing", "web": "named.ts", "uses": { "lending": "^1.0.0" } },
        { "name": "lending", "web": "named.ts", "provides": { "version": "1.0.0" }, "capabilities": { "storage": true } },
    ] });
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        ("cases.ts", CASES),
        ("command.ts", COMMAND),
        ("asker.ts", ASKER),
        ("named.ts", NAMED),
    ] {
        write(&asking.join(name), text.as_bytes())?;
    }
    Ok(asking)
}

fn shared(context: &mut Context<'_>) -> Result<(), String> {
    let output = command(context.executable, context.web.root.path())
        .arg("asker")
        .output()
        .map_err(|error| format!("cannot start tx asker: {error}"))?;
    let wanted: Vec<String> = serde_json::from_slice(&output.stdout).map_err(|error| {
        format!(
            "tx asker reported nothing: {error}: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    let mut face = context.open("/asker")?;
    face.shows("asker")?;
    let found = face.evaluate("report()")?;
    let found = found.as_array().ok_or("the face reported nothing")?;
    let apart: Vec<String> = wanted
        .iter()
        .zip(found)
        .filter(|(wanted, found)| *found != wanted.as_str())
        .map(|(wanted, found)| format!("command {wanted}\nface    {found}"))
        .collect();
    if found.len() != wanted.len() || !apart.is_empty() {
        return Err(format!(
            "{} of {} outcomes differ\n{}",
            apart.len(),
            wanted.len(),
            apart.join("\n")
        ));
    }
    face.quiet()
}

fn apart(context: &mut Context<'_>) -> Result<(), String> {
    let addresses = ["/keeper", "/lending", "/granted"];
    for address in addresses {
        let mut face = context.open(address)?;
        face.until("typeof tx", |kind| kind == "object")?;
        face.is(
            "tx.storage.list().then(async (before) => { await tx.storage.write(\"key\", { at: location.pathname }); return before; })",
            &json!([]),
        )?;
        face.quiet()?;
    }
    let mut face = context.open("/keeper")?;
    face.shows("ready")?;
    face.is(
        "new Promise((resolve) => { const opening = indexedDB.open(\"tx-faces\"); opening.onsuccess = () => { const { result } = opening; const every = result.transaction(\"values\").objectStore(\"values\").getAllKeys(); every.onsuccess = () => { result.close(); resolve(every.result); }; }; })",
        &json!([["asking", "keeper", "key"], ["asking", "lending", "key"], ["granted", "granted", "key"]]),
    )?;
    face.quiet()?;
    for address in addresses {
        let mut face = context.open(address)?;
        face.until("typeof tx", |kind| kind == "object")?;
        face.is(
            "Promise.all([tx.storage.read(\"key\"), tx.storage.list()])",
            &json!([{ "at": address }, ["key"]]),
        )?;
        face.is(
            "tx.storage.remove(\"key\").then(() => tx.storage.list())",
            &json!([]),
        )?;
        face.quiet()?;
    }
    Ok(())
}

const CALLS: &str = "Promise.all([tx.storage.read(\"a\"), tx.storage.write(\"a\", 1), tx.storage.remove(\"a\"), tx.storage.list()].map((made) => made.catch(String))).then((said) => [...new Set(said)])";

fn borrowed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/borrowing")?;
    face.shows("ready")?;
    face.is(CALLS, &json!(["Error: tx.storage is refused: the plugin has not declared the storage capability, or it was not approved"]))?;
    face.quiet()
}

fn failing(context: &mut Context<'_>) -> Result<(), String> {
    let absent = "Error: tx.storage is refused: this target does not provide the storage capability: this browser offers no IndexedDB to keep values in";
    for (prepared, said) in [
        (
            "Object.defineProperty(globalThis, \"indexedDB\", { value: undefined });",
            absent,
        ),
        (
            "Object.defineProperty(globalThis, \"indexedDB\", { get: () => { throw new DOMException(\"no\", \"SecurityError\"); } });",
            absent,
        ),
        (
            "IDBFactory.prototype.open = () => { throw new DOMException(\"not here\", \"SecurityError\"); };",
            "Error: tx.storage failed: SecurityError: not here",
        ),
        (
            "{ const { transaction } = IDBDatabase.prototype; IDBDatabase.prototype.transaction = function (...given) { const made = transaction.apply(this, given); queueMicrotask(() => made.abort()); return made; }; }",
            "Error: tx.storage failed: the browser's IndexedDB did not keep the change",
        ),
    ] {
        let mut face = context.prepared("/keeper", &[prepared])?;
        face.shows("ready")?;
        face.is(CALLS, &json!([said]))?;
        face.quiet()?;
    }
    Ok(())
}

fn unkept(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/keeper")?;
    face.shows("ready")?;
    face.evaluate("tx.storage.write(\"kept\", 1)")?;
    face.evaluate(
        "IDBObjectStore.prototype.put = function (...given) { return this.add(...given); }; 0",
    )?;
    let said = face.evaluate("tx.storage.write(\"kept\", 2).catch(String)")?;
    if !said
        .as_str()
        .is_some_and(|said| said.starts_with("Error: tx.storage failed: ConstraintError: "))
    {
        return Err(format!("a write that was not kept gave {said}"));
    }
    face.is("tx.storage.read(\"kept\")", &json!(1))?;
    face.evaluate("tx.storage.remove(\"kept\")")?;
    face.quiet()
}
