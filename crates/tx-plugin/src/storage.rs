use serde_json::{Map, Value, json};

use crate::capability::{Delivery, Gate, Outcome, unprovided};

pub const STORAGE_BOUND: usize = 1024 * 1024;

const MALFORMED: &str = "the plugin's storage request is malformed";

pub type Entry = Map<String, Value>;

pub type Change<'a> = &'a mut dyn FnMut(&mut Entry) -> bool;

pub trait Shelf {
    fn entry(&self, scope: &str) -> Result<Entry, String>;

    fn change(&self, scope: &str, change: Change<'_>) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
enum Stored {
    Read(String),
    Write(String, Value),
    Remove(String),
}

fn parse(json: &str) -> Result<Stored, String> {
    let request: Value = serde_json::from_str(json).map_err(|_| MALFORMED.to_owned())?;
    let key = request
        .get("key")
        .and_then(Value::as_str)
        .ok_or(MALFORMED)?
        .to_owned();
    match (
        request.get("op").and_then(Value::as_str),
        request.get("value"),
    ) {
        (Some("read"), None) => Ok(Stored::Read(key)),
        (Some("write"), Some(value)) => Ok(Stored::Write(key, value.clone())),
        (Some("remove"), None) => Ok(Stored::Remove(key)),
        _ => Err(MALFORMED.to_owned()),
    }
}

#[must_use]
pub fn oversized_storage() -> String {
    format!(
        "tx.storage.write is refused: the plugin's stored values would be larger than {STORAGE_BOUND} bytes"
    )
}

fn failed(message: &str) -> String {
    format!("tx.storage failed: {message}")
}

#[must_use]
pub fn stored_size(entry: &Entry) -> usize {
    serde_json::to_vec(entry).unwrap_or_default().len()
}

pub fn stored(gate: &Gate, shelf: Option<&dyn Shelf>, json: &str) -> Outcome {
    let scope = gate.storage()?;
    let Some(shelf) = shelf else {
        return Err(unprovided("storage", ""));
    };
    match parse(json)? {
        Stored::Read(key) => {
            let entry = shelf.entry(scope).map_err(|message| failed(&message))?;
            Ok(Delivery::value(entry.get(&key).map_or_else(
                || json!({}),
                |value| json!({ "value": value }),
            )))
        }
        Stored::Write(key, value) => {
            let mut over = false;
            let mut write = |entry: &mut Entry| {
                entry.insert(key.clone(), value.clone());
                over = stored_size(entry) > STORAGE_BOUND;
                !over
            };
            shelf
                .change(scope, &mut write)
                .map_err(|message| failed(&message))?;
            if over {
                return Err(oversized_storage());
            }
            Ok(Delivery::value(Value::Null))
        }
        Stored::Remove(key) => {
            let mut remove = |entry: &mut Entry| entry.remove(&key).is_some();
            shelf
                .change(scope, &mut remove)
                .map_err(|message| failed(&message))?;
            Ok(Delivery::value(Value::Null))
        }
    }
}

pub fn kept(text: Option<&str>) -> Result<Entry, String> {
    match text.map(serde_json::from_str::<Value>) {
        None => Ok(Entry::new()),
        Some(Ok(Value::Object(entry))) => Ok(entry),
        Some(_) => Err(String::from(
            "the values this browser keeps for the plugin are not a JSON object",
        )),
    }
}

pub fn rewritten(text: Option<&str>, change: Change<'_>) -> Result<Option<String>, String> {
    let mut entry = kept(text)?;
    Ok(change(&mut entry).then(|| Value::Object(entry).to_string()))
}
