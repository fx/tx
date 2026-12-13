use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
};

use serde_json::{Map, Value};

use crate::{
    describe,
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

fn read_document(path: &Path) -> Result<Map<String, Value>, String> {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return describe(Err(error), format_args!("cannot read {}", path.display())),
    };
    match serde_json::from_slice(&text) {
        Ok(Value::Object(document)) => Ok(document),
        Ok(_) => Err(format!("{} must hold a JSON object", path.display())),
        Err(error) => Err(format!("{} is not valid JSON: {error}", path.display())),
    }
}

fn entries(document: &Map<String, Value>, path: &Path) -> Result<Vec<Entry>, String> {
    let Some(value) = document.get(PROPERTY) else {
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
    entries(&read_document(path)?, path)
}

fn write(path: &Path, document: &Map<String, Value>) -> Result<(), String> {
    let directory = path.parent().unwrap_or(path);
    describe(
        fs::create_dir_all(directory),
        format_args!("cannot create {}", directory.display()),
    )?;
    let mut text = serde_json::to_string_pretty(document).unwrap_or_default();
    text.push('\n');
    let mut file = describe(
        tempfile::NamedTempFile::new_in(directory),
        format_args!("cannot write {}", path.display()),
    )?;
    describe(
        file.write_all(text.as_bytes()),
        format_args!("cannot write {}", path.display()),
    )?;
    let temporary = file.into_temp_path();
    describe(
        fs::rename(&temporary, path),
        format_args!("cannot write {}", path.display()),
    )
}

fn update(
    path: &Path,
    change: impl FnOnce(Vec<(Entry, Value)>) -> Vec<Value>,
) -> Result<(), String> {
    let mut document = read_document(path)?;
    let parsed = entries(&document, path)?;
    let values = document
        .get(PROPERTY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let changed = change(parsed.into_iter().zip(values).collect());
    document.insert(PROPERTY.to_owned(), Value::Array(changed));
    write(path, &document)
}

pub fn record(path: &Path, directory: &Path, source: &str, name: &str) -> Result<(), String> {
    update(path, |entries| {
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
    update(path, |entries| {
        entries
            .into_iter()
            .filter(|(entry, _)| entry.resolve_name(directory).as_deref() != Ok(name))
            .map(|(_, value)| value)
            .collect()
    })
}
