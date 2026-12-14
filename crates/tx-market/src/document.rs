use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
    sync::{Mutex, PoisonError},
};

use serde_json::Value;
use tx_json::{Name, Object};

use crate::describe;

static WRITING: Mutex<()> = Mutex::new(());

fn rendered(value: &Value) -> String {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.replace('\n', "\n  ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    path: String,
    members: Object,
}

impl Document {
    pub fn property(&self, name: &str) -> Result<Option<Value>, String> {
        self.members
            .get(&Name::of(name))
            .map(|text| {
                serde_json::from_str(text).map_err(|error| {
                    format!(
                        "the `{name}` property of {} cannot be read: {error}",
                        self.path
                    )
                })
            })
            .transpose()
    }

    pub fn set(&mut self, name: &str, value: &Value) {
        self.members.set(Name::of(name), rendered(value));
    }

    fn text(&self) -> String {
        let mut text = self.members.text(0);
        text.push('\n');
        text
    }
}

pub fn read(path: &Path) -> Result<Document, String> {
    let shown = path.display().to_string();
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(Document {
                path: shown,
                members: Object::default(),
            });
        }
        Err(error) => return describe(Err(error), format_args!("cannot read {shown}")),
    };
    let parsed = String::from_utf8(text)
        .map_err(|error| error.utf8_error().to_string())
        .and_then(|text| Object::parse(&text).map_err(|error| error.to_string()));
    match parsed {
        Ok(Some(members)) => Ok(Document {
            path: shown,
            members,
        }),
        Ok(None) => Err(format!("{shown} must hold a JSON object")),
        Err(error) => Err(format!("{shown} is not valid JSON: {error}")),
    }
}

fn write(path: &Path, document: &Document) -> Result<(), String> {
    let directory = path.parent().unwrap_or(path);
    let written = fs::create_dir_all(directory)
        .and_then(|()| tempfile::NamedTempFile::new_in(directory))
        .and_then(|mut file| {
            file.write_all(document.text().as_bytes())?;
            file.as_file().sync_all()?;
            file.persist(path)
                .map(drop)
                .map_err(|failure| failure.error)
        });
    describe(written, format_args!("cannot write {}", path.display()))
}

pub fn update(
    path: &Path,
    change: &mut dyn FnMut(&mut Document) -> Result<bool, String>,
) -> Result<(), String> {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut document = read(path)?;
    if change(&mut document)? {
        write(path, &document)?;
    }
    Ok(())
}
