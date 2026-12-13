use std::path::Path;

use serde_json::{Map, Value};

use crate::{
    document,
    name::{derive_git_name, derive_local_name, is_name},
    source::{Source, classify_requested},
};

pub const PROPERTY: &str = "marketplace";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub source: String,
    pub name: Option<String>,
}

impl Entry {
    pub fn resolve_name(&self, directory: &Path) -> Result<String, String> {
        if let Some(name) = &self.name {
            return if is_name(name) {
                Ok(name.clone())
            } else {
                Err(format!("{name:?} is not a marketplace name"))
            };
        }
        let derived = match classify_requested(&self.source, directory)?.0 {
            Source::Local(path) => derive_local_name(&path),
            Source::Git(source) => derive_git_name(&source),
        };
        derived.ok_or_else(|| format!("cannot derive a marketplace name from {}", self.source))
    }
}

fn entries(value: Option<&Value>, path: &Path) -> Result<Vec<Entry>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let invalid = || {
        format!(
            "the `{PROPERTY}` property of {} must be an array of objects with a `source` string and an optional `name` string",
            path.display()
        )
    };
    let elements = value.as_array().ok_or_else(invalid)?;
    let mut entries = Vec::new();
    for element in elements {
        let source = element.get("source").and_then(Value::as_str);
        let name = element.get("name");
        match (source, name) {
            (Some(source), None) => entries.push(Entry {
                source: source.to_owned(),
                name: None,
            }),
            (Some(source), Some(Value::String(name))) => entries.push(Entry {
                source: source.to_owned(),
                name: Some(name.clone()),
            }),
            _ => return Err(invalid()),
        }
    }
    Ok(entries)
}

pub fn read(path: &Path) -> Result<Vec<Entry>, String> {
    entries(document::read(path)?.property(PROPERTY)?.as_ref(), path)
}

fn update(path: &Path, change: &dyn Fn(Vec<(Entry, Value)>) -> Vec<Value>) -> Result<(), String> {
    document::update(path, &mut |document| {
        let values = document.property(PROPERTY)?;
        let parsed = entries(values.as_ref(), path)?;
        let values = values
            .and_then(|values| values.as_array().cloned())
            .unwrap_or_default();
        let changed = change(parsed.into_iter().zip(values).collect());
        document.set(PROPERTY, &Value::Array(changed));
        Ok(true)
    })
}

pub fn record(path: &Path, directory: &Path, source: &str, name: &str) -> Result<(), String> {
    update(path, &|entries| {
        let mut recorded = Map::new();
        recorded.insert("source".to_owned(), Value::String(source.to_owned()));
        recorded.insert("name".to_owned(), Value::String(name.to_owned()));
        let mut replacement = Some(Value::Object(recorded));
        let mut values = Vec::new();
        for (entry, value) in entries {
            if entry.resolve_name(directory).as_deref() != Ok(name) {
                values.push(value);
            } else if let Some(replacement) = replacement.take() {
                values.push(replacement);
            }
        }
        values.extend(replacement);
        values
    })
}

pub fn forget(path: &Path, directory: &Path, name: &str) -> Result<(), String> {
    update(path, &|entries| {
        entries
            .into_iter()
            .filter(|(entry, _)| entry.resolve_name(directory).as_deref() != Ok(name))
            .map(|(_, value)| value)
            .collect()
    })
}
