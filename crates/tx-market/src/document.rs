use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Write},
    path::Path,
    sync::{Mutex, PoisonError},
};

use serde_json::{Map, Value, value::RawValue};

use crate::describe;

pub const PLUGINS: &str = "plugins";

static WRITING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Members(Vec<(String, String)>);

impl Members {
    fn parse(text: &[u8]) -> Result<Option<Self>, serde_json::Error> {
        let Value::Object(ordered) = serde_json::from_slice::<Value>(text)? else {
            return Ok(None);
        };
        let mut raw: BTreeMap<String, Box<RawValue>> = serde_json::from_slice(text)?;
        Ok(Some(Self(
            ordered
                .keys()
                .filter_map(|name| {
                    raw.remove(name)
                        .map(|value| (name.clone(), value.get().to_owned()))
                })
                .collect(),
        )))
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(member, _)| member == name)
            .map(|(_, text)| text.as_str())
    }

    fn set(&mut self, name: &str, text: String) {
        match self.0.iter_mut().find(|(member, _)| member == name) {
            Some((_, kept)) => *kept = text,
            None => self.0.push((name.to_owned(), text)),
        }
    }

    fn retain(&mut self, keep: impl Fn(&str) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|(name, _)| keep(name));
        self.0.len() != before
    }

    fn text(&self, depth: usize) -> String {
        if self.0.is_empty() {
            return String::from("{}");
        }
        let indent = "  ".repeat(depth);
        let members: Vec<String> = self
            .0
            .iter()
            .map(|(name, text)| format!("{indent}  {}: {text}", Value::from(name.as_str())))
            .collect();
        format!("{{\n{}\n{indent}}}", members.join(",\n"))
    }
}

fn rendered(value: &Value, depth: usize) -> String {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.replace('\n', &format!("\n{}", "  ".repeat(depth + 1)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    path: String,
    members: Members,
}

impl Document {
    #[must_use]
    pub fn property(&self, name: &str) -> Option<Value> {
        self.members
            .get(name)
            .map(|text| serde_json::from_str(text).unwrap_or_default())
    }

    pub fn set(&mut self, name: &str, value: &Value) {
        self.members.set(name, rendered(value, 0));
    }

    fn plugins(&self) -> Result<Members, String> {
        let Some(text) = self.members.get(PLUGINS) else {
            return Ok(Members::default());
        };
        match Members::parse(text.as_bytes()) {
            Ok(Some(plugins)) => Ok(plugins),
            _ => Err(format!(
                "the `{PLUGINS}` property of {} is not a JSON object",
                self.path
            )),
        }
    }

    pub fn entry(&self, scope: &str) -> Result<Map<String, Value>, String> {
        let plugins = self.plugins()?;
        match plugins.get(scope).map(serde_json::from_str::<Value>) {
            None => Ok(Map::new()),
            Some(Ok(Value::Object(entry))) => Ok(entry),
            Some(_) => Err(format!(
                "the entry {} under `{PLUGINS}` in {} is not a JSON object",
                Value::from(scope),
                self.path
            )),
        }
    }

    pub fn set_entry(&mut self, scope: &str, entry: Map<String, Value>) -> Result<(), String> {
        let mut plugins = self.plugins()?;
        plugins.set(scope, rendered(&Value::Object(entry), 1));
        self.members.set(PLUGINS, plugins.text(1));
        Ok(())
    }

    pub fn forget_plugins(&mut self, marketplace: &str) -> Result<bool, String> {
        let mut plugins = self.plugins()?;
        let prefix = format!("{marketplace}/");
        let forgotten = plugins.retain(|scope| !scope.starts_with(&prefix));
        if forgotten {
            self.members.set(PLUGINS, plugins.text(1));
        }
        Ok(forgotten)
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
                members: Members::default(),
            });
        }
        Err(error) => return describe(Err(error), format_args!("cannot read {shown}")),
    };
    match Members::parse(&text) {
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

pub fn entry(path: &Path, scope: &str) -> Result<Map<String, Value>, String> {
    read(path)?.entry(scope)
}

pub fn change_entry(
    path: &Path,
    scope: &str,
    change: &mut dyn FnMut(&mut Map<String, Value>) -> bool,
) -> Result<(), String> {
    update(path, &mut |document| {
        let mut entry = document.entry(scope)?;
        if !change(&mut entry) {
            return Ok(false);
        }
        document.set_entry(scope, entry)?;
        Ok(true)
    })
}

pub fn forget_plugins(path: &Path, marketplace: &str) -> Result<(), String> {
    update(path, &mut |document| document.forget_plugins(marketplace)).map_err(|message| {
        format!(
            "cannot delete the values stored by the plugins of marketplace {marketplace} in {}: {message}",
            path.display()
        )
    })
}
