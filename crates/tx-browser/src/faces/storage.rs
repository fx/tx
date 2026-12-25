use serde_json::json;

use super::{Context, scenarios::Scenario};

pub const SCENARIOS: &[(&str, Scenario)] = &[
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
