use serde_json::json;
use tx_json::{Name, Object, minified};

use crate::capability::{Delivery, Gate, Outcome, unprovided};

pub const STORAGE_BOUND: usize = 1024 * 1024;

const MALFORMED: &str = "the plugin's storage request is malformed";

pub type Entry = Object;

pub type Change<'a> = &'a mut dyn FnMut(&mut Entry) -> bool;

pub trait Shelf {
    fn entry(&self, scope: &str) -> Result<Entry, String>;

    fn change(&self, scope: &str, change: Change<'_>) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
enum Stored {
    Read(Name),
    Write(Name, String),
    Remove(Name),
}

fn parse(json: &str) -> Result<Stored, String> {
    let request = Object::parse(json).ok().flatten().ok_or(MALFORMED)?;
    let key = request
        .get(&Name::of("key"))
        .and_then(Name::literal)
        .ok_or(MALFORMED)?;
    let op = request
        .get(&Name::of("op"))
        .and_then(|text| serde_json::from_str::<String>(text).ok());
    match (op.as_deref(), request.get(&Name::of("value"))) {
        (Some("read"), None) => Ok(Stored::Read(key)),
        (Some("write"), Some(value)) => Ok(Stored::Write(key, minified(value))),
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
    entry.compact().len()
}

pub fn stored(gate: &Gate, shelf: Option<&dyn Shelf>, json: &str) -> Outcome {
    let scope = gate.storage()?;
    let Some(shelf) = shelf else {
        return Err(unprovided("storage", ""));
    };
    match parse(json)? {
        Stored::Read(key) => {
            let entry = shelf.entry(scope).map_err(|message| failed(&message))?;
            Ok(Delivery::value(
                entry
                    .get(&key)
                    .map_or_else(|| json!({}), |text| json!({ "text": text })),
            ))
        }
        Stored::Write(key, value) => {
            let mut over = false;
            let mut write = |entry: &mut Entry| {
                entry.set(key.clone(), value.clone());
                over = stored_size(entry) > STORAGE_BOUND;
                !over
            };
            shelf
                .change(scope, &mut write)
                .map_err(|message| failed(&message))?;
            if over {
                return Err(oversized_storage());
            }
            Ok(Delivery::value(json!({})))
        }
        Stored::Remove(key) => {
            let mut remove = |entry: &mut Entry| entry.remove(&key);
            shelf
                .change(scope, &mut remove)
                .map_err(|message| failed(&message))?;
            Ok(Delivery::value(json!({})))
        }
    }
}

pub fn kept(text: Option<&str>) -> Result<Entry, String> {
    match text.map(Object::parse) {
        None => Ok(Entry::default()),
        Some(Ok(Some(entry))) => Ok(entry),
        Some(_) => Err(String::from(
            "the values this browser keeps for the plugin are not a JSON object",
        )),
    }
}

pub fn rewritten(text: Option<&str>, change: Change<'_>) -> Result<Option<String>, String> {
    let mut entry = kept(text)?;
    Ok(change(&mut entry).then(|| entry.compact()))
}
