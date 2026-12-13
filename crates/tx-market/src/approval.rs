use std::{collections::BTreeMap, net::Ipv6Addr};

use serde_json::{Map, Value};

use crate::{
    launch::{Found, Offering, Resolution, resolve},
    manifest::{Capabilities, Plugin, capabilities},
};

const NEW: &str = " (new)";

#[must_use]
pub fn origin(declared: &str) -> String {
    let (scheme, rest) = declared.split_once("://").unwrap_or(("", declared));
    let scheme = scheme.to_ascii_lowercase();
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, port.parse::<u16>().ok()),
        _ => (rest, None),
    };
    let host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .map_or_else(
            || host.to_ascii_lowercase(),
            |inner| match inner.parse::<Ipv6Addr>() {
                Ok(address) => format!("[{address}]"),
                Err(_) => format!("[{}]", inner.to_ascii_lowercase()),
            },
        );
    let default = match scheme.as_str() {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    };
    match port.filter(|port| Some(*port) != default) {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    }
}

fn sorted(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut items: Vec<String> = items.collect();
    items.sort_unstable();
    items.dedup();
    items
}

#[must_use]
pub fn canonical(declared: &Capabilities) -> Capabilities {
    Capabilities {
        clipboard: declared.clipboard,
        storage: declared.storage,
        fetch: sorted(declared.fetch.iter().map(|declared| origin(declared))),
        exec: sorted(declared.exec.iter().cloned()),
        plugins: declared.plugins,
    }
}

#[must_use]
pub fn beyond(declared: &Capabilities, approved: &Capabilities) -> Capabilities {
    let declared = canonical(declared);
    let approved = canonical(approved);
    Capabilities {
        clipboard: declared.clipboard && !approved.clipboard,
        storage: declared.storage && !approved.storage,
        fetch: declared
            .fetch
            .into_iter()
            .filter(|origin| !approved.fetch.contains(origin))
            .collect(),
        exec: declared
            .exec
            .into_iter()
            .filter(|program| !approved.exec.contains(program))
            .collect(),
        plugins: declared.plugins && !approved.plugins,
    }
}

#[must_use]
pub fn covers(approved: &Capabilities, declared: &Capabilities) -> bool {
    beyond(declared, approved).is_empty()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub plugins: BTreeMap<String, Capabilities>,
}

fn shape(capabilities: &Capabilities) -> Value {
    let mut members = Map::new();
    let mut flag = |name: &str, on: bool| {
        if on {
            members.insert(name.to_owned(), Value::Bool(true));
        }
    };
    flag("clipboard", capabilities.clipboard);
    flag("storage", capabilities.storage);
    flag("plugins", capabilities.plugins);
    if !capabilities.fetch.is_empty() {
        members.insert("fetch".to_owned(), Value::from(capabilities.fetch.clone()));
    }
    if !capabilities.exec.is_empty() {
        members.insert("exec".to_owned(), Value::from(capabilities.exec.clone()));
    }
    Value::Object(members)
}

impl Record {
    pub fn parse(text: &[u8]) -> Result<Self, String> {
        let value: Value = serde_json::from_slice(text)
            .map_err(|error| format!("it is not valid JSON: {error}"))?;
        let plugins = value
            .get("plugins")
            .and_then(Value::as_object)
            .ok_or_else(|| "it carries no plugins object".to_owned())?;
        let mut record = Self::default();
        for (name, entry) in plugins {
            let field = format!("plugins.{name}.capabilities");
            let approved = capabilities(entry.get("capabilities").unwrap_or(&Value::Null), &field)?;
            record.plugins.insert(name.clone(), canonical(&approved));
        }
        Ok(record)
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let plugins: Map<String, Value> = self
            .plugins
            .iter()
            .map(|(name, approved)| {
                let mut entry = Map::new();
                entry.insert("capabilities".to_owned(), shape(approved));
                (name.clone(), Value::Object(entry))
            })
            .collect();
        let mut document = Map::new();
        document.insert("plugins".to_owned(), Value::Object(plugins));
        let mut text = serde_json::to_string_pretty(&Value::Object(document)).unwrap_or_default();
        text.push('\n');
        text
    }

    #[must_use]
    pub fn approved(&self, plugin: &str) -> Capabilities {
        self.plugins.get(plugin).cloned().unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Granted(Capabilities),
    Withheld,
    Unsupported,
}

#[must_use]
pub fn standing(plugin: &Plugin, record: &Record) -> Standing {
    if plugin.provides || plugin.uses.is_some() {
        return Standing::Unsupported;
    }
    let declared = canonical(&plugin.capabilities);
    if covers(&record.approved(&plugin.name), &declared) {
        Standing::Granted(declared)
    } else {
        Standing::Withheld
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub plugin: String,
    pub declared: Capabilities,
    pub new: Option<Capabilities>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub marketplace: String,
    pub plugins: Vec<Asked>,
}

#[must_use]
pub fn request(marketplace: &str, plugins: &[Plugin], record: &Record) -> Request {
    let plugins = plugins
        .iter()
        .filter(|plugin| standing(plugin, record) == Standing::Withheld)
        .map(|plugin| {
            let declared = canonical(&plugin.capabilities);
            let new = record
                .plugins
                .get(&plugin.name)
                .map(|approved| beyond(&declared, approved));
            Asked {
                plugin: plugin.name.clone(),
                declared,
                new,
            }
        })
        .collect();
    Request {
        marketplace: marketplace.to_owned(),
        plugins,
    }
}

fn marker(new: Option<&Capabilities>, is_new: impl Fn(&Capabilities) -> bool) -> &'static str {
    if new.is_some_and(is_new) { NEW } else { "" }
}

fn describe(asked: &Asked, lines: &mut Vec<String>) {
    let declared = &asked.declared;
    let new = asked.new.as_ref();
    lines.push(format!("  {}", asked.plugin));
    if declared.clipboard {
        lines.push(format!(
            "    clipboard: write text to the clipboard while you press a key in it{}",
            marker(new, |new| new.clipboard)
        ));
    }
    if declared.storage {
        lines.push(format!(
            "    storage: keep values between runs{}",
            marker(new, |new| new.storage)
        ));
    }
    if !declared.fetch.is_empty() {
        lines.push("    fetch: send HTTP requests to these origins".to_owned());
        for origin in &declared.fetch {
            lines.push(format!(
                "      {origin}{}",
                marker(new, |new| new.fetch.contains(origin))
            ));
        }
    }
    if !declared.exec.is_empty() {
        lines.push(
            "    exec: run these programs from PATH; each runs with your permissions and environment"
                .to_owned(),
        );
        for program in &declared.exec {
            lines.push(format!(
                "      {program}{}",
                marker(new, |new| new.exec.contains(program))
            ));
        }
    }
    if declared.plugins {
        lines.push(format!(
            "    plugins: see which plugins are installed and open any of them; a plugin it opens acts with its own approved access{}",
            marker(new, |new| new.plugins)
        ));
    }
}

impl Request {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    #[must_use]
    pub fn text(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "Marketplace {} declares access that needs your approval:",
            self.marketplace
        )];
        for asked in &self.plugins {
            describe(asked, &mut lines);
        }
        lines
    }

    pub fn grant(&self, record: &mut Record) {
        for asked in &self.plugins {
            record
                .plugins
                .insert(asked.plugin.clone(), asked.declared.clone());
        }
    }

    #[must_use]
    pub fn names(&self) -> String {
        self.plugins
            .iter()
            .map(|asked| asked.plugin.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let plugins: Map<String, Value> = self
            .plugins
            .iter()
            .map(|asked| (asked.plugin.clone(), shape(&asked.declared)))
            .collect();
        let mut value = Map::new();
        value.insert(
            "marketplace".to_owned(),
            Value::from(self.marketplace.clone()),
        );
        value.insert("plugins".to_owned(), Value::Object(plugins));
        Value::Object(value)
    }

    pub fn from_value(value: &Value) -> Result<Self, String> {
        let marketplace = value
            .get("marketplace")
            .and_then(Value::as_str)
            .ok_or_else(|| "the approval names no marketplace".to_owned())?;
        let plugins = value
            .get("plugins")
            .and_then(Value::as_object)
            .ok_or_else(|| "the approval names no plugins".to_owned())?;
        let mut asked = Vec::new();
        for (plugin, declared) in plugins {
            asked.push(Asked {
                plugin: plugin.clone(),
                declared: canonical(&capabilities(declared, plugin)?),
                new: None,
            });
        }
        Ok(Self {
            marketplace: marketplace.to_owned(),
            plugins: asked,
        })
    }
}

#[must_use]
pub fn approve_with(marketplace: &str) -> String {
    format!("tx marketplace approve {marketplace}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admission<'a> {
    Granted {
        found: Found<'a>,
        capabilities: Capabilities,
    },
    Withheld {
        found: Found<'a>,
        request: Request,
    },
    Unsupported(Found<'a>),
    Refused(String),
    Unknown,
}

pub type Records<'r> = &'r dyn Fn(&str) -> Result<Record, String>;

#[must_use]
pub fn admit<'a>(offerings: &[Offering<'a>], name: &str, records: Records<'_>) -> Admission<'a> {
    let found = match resolve(offerings, name) {
        Resolution::Owned(found) => found,
        Resolution::Incompatible { reason, .. } => return Admission::Refused(reason.to_owned()),
        Resolution::Unknown => return Admission::Unknown,
    };
    let offering = offerings[found.marketplace];
    let record = match records(offering.name) {
        Ok(record) => record,
        Err(message) => return Admission::Refused(message),
    };
    match standing(found.plugin, &record) {
        Standing::Granted(capabilities) => Admission::Granted {
            found,
            capabilities,
        },
        Standing::Withheld => {
            let plugins = offering
                .manifest
                .map_or(&[][..], |manifest| manifest.plugins.as_slice());
            Admission::Withheld {
                found,
                request: request(offering.name, plugins, &record),
            }
        }
        Standing::Unsupported => Admission::Unsupported(found),
    }
}
