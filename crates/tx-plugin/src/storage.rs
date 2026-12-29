use std::{cell::Cell, future::Future, pin::Pin, rc::Rc};

use serde_json::json;
use tx_json::{Name, Object, minified};

use crate::capability::{Delivery, Gate, Outcome, unprovided};

pub const KEY_BOUND: usize = 80;
const DEFAULT_VALUE: u32 = 4 * 1024 * 1024;
pub const VALUE_BOUND: usize = DEFAULT_VALUE as usize;
pub const KEYS_BOUND: usize = 10_000;
const DEFAULT_TOTAL: u32 = 64 * 1024 * 1024;
pub const TOTAL_BOUND: u64 = DEFAULT_TOTAL as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageBounds {
    pub value: u32,
    pub total: u32,
}

impl Default for StorageBounds {
    fn default() -> Self {
        Self {
            value: DEFAULT_VALUE,
            total: DEFAULT_TOTAL,
        }
    }
}

const MALFORMED: &str = "the plugin's storage request is malformed";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    pub keys: usize,
    pub total: u64,
    pub replaced: Option<u64>,
}

pub type Shelving<T> = Pin<Box<dyn Future<Output = Result<T, String>>>>;

pub type Admit = Box<dyn FnOnce(Sizes) -> Result<(), String>>;

pub trait Shelf {
    fn provided(&self) -> Result<(), String> {
        Ok(())
    }

    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>>;

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()>;

    fn remove(&self, scope: &str, key: &str) -> Shelving<()>;

    fn keys(&self, scope: &str) -> Shelving<Vec<String>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    Read(Name),
    Write(Name, String),
    Remove(Name),
    List(Option<Name>),
}

impl Stored {
    fn member(&self) -> &'static str {
        match self {
            Self::Read(_) => "read",
            Self::Write(..) => "write",
            Self::Remove(_) => "remove",
            Self::List(_) => "list",
        }
    }
}

fn parse(json: &str) -> Result<Stored, String> {
    let request = Object::parse(json).ok().flatten().ok_or(MALFORMED)?;
    let field = |name: &str| request.get(&Name::of(name));
    let op = field("op").and_then(|text| serde_json::from_str::<String>(text).ok());
    let key = field("key").map(|text| Name::literal(text).ok_or(MALFORMED));
    let prefix = field("prefix").map(|text| Name::literal(text).ok_or(MALFORMED));
    match (op.as_deref(), key, field("value"), prefix) {
        (Some("read"), Some(key), None, None) => Ok(Stored::Read(key?)),
        (Some("write"), Some(key), Some(value), None) => Ok(Stored::Write(key?, minified(value))),
        (Some("remove"), Some(key), None, None) => Ok(Stored::Remove(key?)),
        (Some("list"), None, None, prefix) => Ok(Stored::List(prefix.transpose()?)),
        _ => Err(MALFORMED.to_owned()),
    }
}

#[must_use]
pub fn alters(json: &str) -> bool {
    pending(json).0
}

pub(crate) fn pending(json: &str) -> (bool, Result<Stored, String>) {
    let parsed = parse(json);
    let alters = matches!(parsed, Ok(Stored::Write(..) | Stored::Remove(_)));
    (alters, parsed)
}

fn whole(member: &str, name: &Name, what: &str) -> Result<String, String> {
    String::from_utf16(name.units()).map_err(|_| {
        format!("tx.storage.{member} is refused: the {what} contains an unpaired UTF-16 surrogate")
    })
}

fn failed(message: &str) -> String {
    format!("tx.storage failed: {message}")
}

fn length(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

#[must_use]
pub fn long_key(length: usize) -> String {
    format!(
        "tx.storage.write is refused: a key is at most {KEY_BOUND} bytes of UTF-8, and this one is {length}"
    )
}

#[must_use]
pub fn large_value(length: usize, bound: usize) -> String {
    format!(
        "tx.storage.write is refused: a value is at most {bound} bytes of JSON, and this one is {length}"
    )
}

#[must_use]
pub fn many_keys() -> String {
    format!(
        "tx.storage.write is refused: the plugin already holds {KEYS_BOUND} keys, the most it may hold"
    )
}

#[must_use]
pub fn large_total(total: u64, bound: u64) -> String {
    format!(
        "tx.storage.write is refused: the plugin's keys and values would come to {total} bytes, more than the {bound} bytes it may hold"
    )
}

pub fn admit(key: usize, value: usize, bound: u64, sizes: Sizes) -> Result<(), String> {
    let record = length(key).saturating_add(length(value));
    let total = sizes
        .total
        .saturating_sub(sizes.replaced.unwrap_or(0))
        .saturating_add(record);
    if sizes.replaced.is_none() && sizes.keys >= KEYS_BOUND {
        return Err(many_keys());
    }
    if total > bound {
        return Err(large_total(total, bound));
    }
    Ok(())
}

fn written(
    key: usize,
    value: usize,
    (value_bound, total_bound): (usize, u64),
) -> Result<Admit, String> {
    if key > KEY_BOUND {
        return Err(long_key(key));
    }
    if value > value_bound {
        return Err(large_value(value, value_bound));
    }
    Ok(Box::new(move |sizes| admit(key, value, total_bound, sizes)))
}

enum Request {
    Read(String),
    Write(String, String, Admit),
    Remove(String),
    List(String),
}

fn validated(request: Stored, bounds: (usize, u64)) -> Result<Request, String> {
    let member = request.member();
    Ok(match request {
        Stored::Read(key) => Request::Read(whole(member, &key, "key")?),
        Stored::Write(key, value) => {
            let key = whole(member, &key, "key")?;
            let admit = written(key.len(), value.len(), bounds)?;
            Request::Write(key, value, admit)
        }
        Stored::Remove(key) => Request::Remove(whole(member, &key, "key")?),
        Stored::List(prefix) => Request::List(match prefix {
            Some(prefix) => whole(member, &prefix, "prefix")?,
            None => String::new(),
        }),
    })
}

pub async fn stored(gate: &Gate, shelf: Option<&dyn Shelf>, json: &str) -> Outcome {
    process(gate, shelf, || parse(json)).await
}

pub(crate) async fn process(
    gate: &Gate,
    shelf: Option<&dyn Shelf>,
    request: impl FnOnce() -> Result<Stored, String>,
) -> Outcome {
    let scope = gate.storage()?;
    let bounds = gate.storage_bounds();
    let request = validated(request()?, (bounds.value as usize, u64::from(bounds.total)))?;
    let Some(shelf) = shelf else {
        return Err(unprovided("storage", ""));
    };
    shelf
        .provided()
        .map_err(|reason| unprovided("storage", &format!(": {reason}")))?;
    match request {
        Request::Read(key) => {
            let text = shelf
                .read(scope, &key)
                .await
                .map_err(|message| failed(&message))?;
            Ok(text.map_or_else(
                || Delivery::value(json!({})),
                |text| gate.stored_value(text),
            ))
        }
        Request::Write(key, value, admit) => {
            let refusal = Rc::new(Cell::new(None));
            let noted = Rc::clone(&refusal);
            let checked: Admit = Box::new(move |sizes| {
                admit(sizes).inspect_err(|reason| noted.set(Some(reason.clone())))
            });
            match shelf.write(scope, &key, &value, checked).await {
                Ok(()) => Ok(Delivery::value(json!({}))),
                Err(message) => Err(refusal.take().unwrap_or_else(|| failed(&message))),
            }
        }
        Request::Remove(key) => {
            shelf
                .remove(scope, &key)
                .await
                .map_err(|message| failed(&message))?;
            Ok(Delivery::value(json!({})))
        }
        Request::List(prefix) => {
            let mut keys = shelf
                .keys(scope)
                .await
                .map_err(|message| failed(&message))?;
            keys.retain(|key| key.starts_with(&prefix));
            keys.sort_unstable();
            keys.dedup();
            Ok(Delivery::value(json!(keys)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Gate, Sizes, large_total, large_value, long_key, pending, process, stored, written,
    };
    use crate::{Grant, Target, block_on};

    #[test]
    fn a_full_value_fits_if_there_is_room_for_its_key_too() {
        let value = 128 * 1024 * 1024;
        let total = 512 * 1024 * 1024;
        let held = Sizes {
            keys: 3,
            total: total - 128 * 1024 * 1024 - 2,
            replaced: None,
        };
        assert_eq!(
            written(2, value, (value, total)).expect("a full value")(held),
            Ok(())
        );
        assert_eq!(
            written(2, value + 1, (value, total)).err(),
            Some(large_value(value + 1, value))
        );
        assert_eq!(written(81, value, (value, total)).err(), Some(long_key(81)));
        assert_eq!(
            written(3, value, (value, total)).expect("a full value")(held),
            Err(large_total(total + 1, total))
        );
    }

    #[test]
    fn a_pending_write_is_counted_even_when_its_key_will_be_refused() {
        let gate = Gate::new(
            Grant {
                storage: Some(String::from("tools/notes")),
                ..Grant::default()
            },
            Target::Web,
        );
        let (counted, request) = pending(r#"{"op":"write","key":"\ud800","value":1}"#);
        assert!(counted);
        assert_eq!(
            block_on(process(&gate, None, || request)),
            Err(String::from(
                "tx.storage.write is refused: the key contains an unpaired UTF-16 surrogate"
            ))
        );
        let malformed = r#"{"op":"write","key":"k","value":"open}"#;
        let (counted, _) = pending(malformed);
        assert!(!counted);
        let denied = Gate::new(Grant::default(), Target::Web);
        assert_eq!(
            block_on(stored(&denied, None, malformed)),
            Err(denied.storage().expect_err("no approval"))
        );
    }
}
