use std::{collections::BTreeMap, net::Ipv6Addr};

use serde_json::{Map, Value};

use crate::{
    launch::{Found, Offering, Resolution, resolve},
    manifest::{
        Capabilities, MEMORY_DEFAULT, Origins, RESPONSE_DEFAULT, STORAGE_TOTAL_DEFAULT,
        STORAGE_VALUE_DEFAULT, address, capabilities,
    },
    name::is_name,
    provided::{Granted, Graph},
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

fn canonical_listed(declared: &Origins, one: fn(&str) -> String) -> Origins {
    match declared {
        Origins::Listed(listed) => {
            Origins::Listed(sorted(listed.iter().map(|declared| one(declared))))
        }
        Origins::Any => Origins::Any,
    }
}

fn canonical_origins(declared: &Origins) -> Origins {
    canonical_listed(declared, origin)
}

fn canonical_addresses(declared: &Origins) -> Origins {
    canonical_listed(declared, |declared| {
        address(declared).map_or_else(|| declared.to_owned(), |address| address.to_string())
    })
}

fn origins_beyond(declared: Origins, approved: &Origins) -> Origins {
    match (declared, approved) {
        (_, Origins::Any) => Origins::default(),
        (Origins::Any, Origins::Listed(_)) => Origins::Any,
        (Origins::Listed(listed), approved) => Origins::Listed(
            listed
                .into_iter()
                .filter(|origin| !approved.contains(origin))
                .collect(),
        ),
    }
}

fn origins_union(one: &Origins, other: &Origins) -> Origins {
    match (one, other) {
        (Origins::Listed(one), Origins::Listed(other)) => {
            Origins::Listed(one.iter().chain(other).cloned().collect())
        }
        _ => Origins::Any,
    }
}

fn origins_within(declared: Origins, approved: Origins) -> Origins {
    match (declared, approved) {
        (Origins::Any, approved) => approved,
        (declared, Origins::Any) => declared,
        (Origins::Listed(listed), approved) => Origins::Listed(
            listed
                .into_iter()
                .filter(|origin| approved.contains(origin))
                .collect(),
        ),
    }
}

fn allowance(approved: Option<u64>, default: u64) -> u64 {
    approved.map_or(default, |approved| approved.max(default))
}

fn bound_beyond(declared: Option<u64>, approved: Option<u64>, default: u64) -> Option<u64> {
    declared.filter(|declared| *declared > allowance(approved, default))
}

fn bound_within(declared: Option<u64>, approved: Option<u64>, default: u64) -> Option<u64> {
    declared.map(|declared| declared.min(allowance(approved, default)))
}

#[must_use]
pub fn canonical(declared: &Capabilities) -> Capabilities {
    Capabilities {
        clipboard: declared.clipboard,
        browse: declared.browse,
        storage: declared.storage,
        storage_value: declared.storage_value,
        storage_total: declared.storage_total,
        fetch: canonical_origins(&declared.fetch),
        listen: canonical_addresses(&declared.listen),
        images: canonical_origins(&declared.images),
        exec: sorted(declared.exec.iter().cloned()),
        audio: declared.audio,
        plugins: declared.plugins,
        marketplaces: declared.marketplaces,
        memory: declared.memory,
        response: declared.response,
    }
}

#[must_use]
pub fn beyond(declared: &Capabilities, approved: &Capabilities) -> Capabilities {
    let declared = canonical(declared);
    let approved = canonical(approved);
    Capabilities {
        clipboard: declared.clipboard && !approved.clipboard,
        browse: declared.browse && !approved.browse,
        storage: declared.storage && !approved.storage,
        storage_value: bound_beyond(
            declared.storage_value,
            approved.storage_value,
            STORAGE_VALUE_DEFAULT,
        ),
        storage_total: bound_beyond(
            declared.storage_total,
            approved.storage_total,
            STORAGE_TOTAL_DEFAULT,
        ),
        fetch: origins_beyond(declared.fetch, &approved.fetch),
        listen: origins_beyond(declared.listen, &approved.listen),
        images: origins_beyond(declared.images, &approved.images),
        exec: declared
            .exec
            .into_iter()
            .filter(|program| !approved.exec.contains(program))
            .collect(),
        audio: declared.audio && !approved.audio,
        plugins: declared.plugins && !approved.plugins,
        marketplaces: declared.marketplaces && !approved.marketplaces,
        memory: bound_beyond(declared.memory, approved.memory, MEMORY_DEFAULT),
        response: bound_beyond(declared.response, approved.response, RESPONSE_DEFAULT),
    }
}

#[must_use]
pub fn covers(approved: &Capabilities, declared: &Capabilities) -> bool {
    beyond(declared, approved).is_empty()
}

#[must_use]
pub fn union(one: &Capabilities, other: &Capabilities) -> Capabilities {
    let fetch = origins_union(&one.fetch, &other.fetch);
    let listen = origins_union(&one.listen, &other.listen);
    let images = origins_union(&one.images, &other.images);
    let mut exec = one.exec.clone();
    exec.extend(other.exec.iter().cloned());
    canonical(&Capabilities {
        clipboard: one.clipboard || other.clipboard,
        browse: one.browse || other.browse,
        storage: one.storage || other.storage,
        storage_value: one.storage_value.max(other.storage_value),
        storage_total: one.storage_total.max(other.storage_total),
        fetch,
        listen,
        images,
        exec,
        audio: one.audio || other.audio,
        plugins: one.plugins || other.plugins,
        marketplaces: one.marketplaces || other.marketplaces,
        memory: one.memory.max(other.memory),
        response: one.response.max(other.response),
    })
}

#[must_use]
pub fn within(declared: &Capabilities, approved: &Capabilities) -> Capabilities {
    let declared = canonical(declared);
    let approved = canonical(approved);
    Capabilities {
        clipboard: declared.clipboard && approved.clipboard,
        browse: declared.browse && approved.browse,
        storage: declared.storage && approved.storage,
        storage_value: bound_within(
            declared.storage_value,
            approved.storage_value,
            STORAGE_VALUE_DEFAULT,
        ),
        storage_total: bound_within(
            declared.storage_total,
            approved.storage_total,
            STORAGE_TOTAL_DEFAULT,
        ),
        fetch: origins_within(declared.fetch, approved.fetch),
        listen: origins_within(declared.listen, approved.listen),
        images: origins_within(declared.images, approved.images),
        exec: declared
            .exec
            .into_iter()
            .filter(|program| approved.exec.contains(program))
            .collect(),
        audio: declared.audio && approved.audio,
        plugins: declared.plugins && approved.plugins,
        marketplaces: declared.marketplaces && approved.marketplaces,
        memory: bound_within(declared.memory, approved.memory, MEMORY_DEFAULT),
        response: bound_within(declared.response, approved.response, RESPONSE_DEFAULT),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    pub marketplace: String,
    pub reach: Capabilities,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approved {
    pub capabilities: Capabilities,
    pub uses: BTreeMap<String, Used>,
    pub web_uses: BTreeMap<String, Used>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub plugins: BTreeMap<String, Approved>,
}

fn shape(capabilities: &Capabilities) -> Value {
    let mut members = Map::new();
    let mut flag = |name: &str, on: bool| {
        if on {
            members.insert(name.to_owned(), Value::Bool(true));
        }
    };
    flag("clipboard", capabilities.clipboard);
    flag("browse", capabilities.browse);
    flag(
        "storage",
        capabilities.storage
            && capabilities.storage_value.is_none()
            && capabilities.storage_total.is_none(),
    );
    flag("audio", capabilities.audio);
    flag("plugins", capabilities.plugins);
    flag("marketplaces", capabilities.marketplaces);
    for (name, origins) in [
        ("fetch", &capabilities.fetch),
        ("listen", &capabilities.listen),
        ("images", &capabilities.images),
    ] {
        match origins {
            Origins::Listed(listed) if listed.is_empty() => {}
            Origins::Listed(listed) => {
                members.insert(name.to_owned(), Value::from(listed.clone()));
            }
            Origins::Any => {
                members.insert(name.to_owned(), Value::Bool(true));
            }
        }
    }
    if !capabilities.exec.is_empty() {
        members.insert("exec".to_owned(), Value::from(capabilities.exec.clone()));
    }
    for (name, bound) in [
        ("memory", capabilities.memory),
        ("response", capabilities.response),
    ] {
        if let Some(bound) = bound {
            members.insert(name.to_owned(), Value::from(bound));
        }
    }
    if capabilities.storage_value.is_some() || capabilities.storage_total.is_some() {
        let bounds = [
            ("value", capabilities.storage_value),
            ("total", capabilities.storage_total),
        ]
        .into_iter()
        .filter_map(|(name, bound)| bound.map(|bound| (name.to_owned(), Value::from(bound))))
        .collect();
        members.insert("storage".to_owned(), Value::Object(bounds));
    }
    Value::Object(members)
}

fn entry(approved: &Approved) -> Map<String, Value> {
    let mut entry = Map::new();
    entry.insert("capabilities".to_owned(), shape(&approved.capabilities));
    for (key, uses) in [("uses", &approved.uses), ("webUses", &approved.web_uses)] {
        if uses.is_empty() {
            continue;
        }
        let uses: Map<String, Value> = uses
            .iter()
            .map(|(name, used)| {
                let mut use_entry = Map::new();
                use_entry.insert(
                    "marketplace".to_owned(),
                    Value::from(used.marketplace.clone()),
                );
                use_entry.insert("reach".to_owned(), shape(&used.reach));
                (name.clone(), Value::Object(use_entry))
            })
            .collect();
        entry.insert(key.to_owned(), Value::Object(uses));
    }
    entry
}

fn used(value: &Value, field: &str) -> Result<Used, String> {
    let marketplace = value
        .get("marketplace")
        .and_then(Value::as_str)
        .filter(|name| is_name(name))
        .ok_or_else(|| format!("{field}.marketplace: must be a marketplace name"))?;
    let reach = capabilities(
        value.get("reach").unwrap_or(&Value::Null),
        &format!("{field}.reach"),
    )?;
    Ok(Used {
        marketplace: marketplace.to_owned(),
        reach: canonical(&reach),
    })
}

fn used_entries(value: &Value, field: &str) -> Result<BTreeMap<String, Used>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{field}: must be an object"))?
        .iter()
        .map(|(name, value)| Ok((name.clone(), used(value, &format!("{field}.{name}"))?)))
        .collect()
}

fn readable_entries(value: &Value) -> BTreeMap<String, Used> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.clone(), used(value, name).ok()?)))
        .collect()
}

fn approved_entry(value: &Value, field: &str) -> Result<Approved, String> {
    let declared = capabilities(
        value.get("capabilities").unwrap_or(&Value::Null),
        &format!("{field}.capabilities"),
    )?;
    let uses = match value.get("uses") {
        Some(listed) => used_entries(listed, &format!("{field}.uses"))?,
        None => BTreeMap::new(),
    };
    Ok(Approved {
        capabilities: canonical(&declared),
        uses,
        web_uses: value.get("webUses").map_or_default(readable_entries),
    })
}

fn web_marker(value: &Value, field: &str) -> Result<bool, String> {
    match value.get("web") {
        Some(web) => web
            .as_bool()
            .ok_or_else(|| format!("{field}.web: must be a boolean")),
        None => Ok(false),
    }
}

fn asked_entry(plugin: &str, value: &Value) -> Result<Asked, String> {
    let field = format!("plugins.{plugin}");
    let web_only = web_marker(value, &field)?;
    let web_uses = match value.get("webUses") {
        Some(listed) => used_entries(listed, &format!("{field}.webUses"))?,
        None => BTreeMap::new(),
    };
    let running = if web_only {
        Approved::default()
    } else {
        approved_entry(value, &field)?
    };
    Ok(Asked {
        plugin: plugin.to_owned(),
        declared: running.capabilities,
        new: None,
        uses: restored(running.uses),
        web: false,
        web_uses: restored(web_uses),
        web_only,
    })
}

fn asked_entries(value: &Value) -> Result<Vec<Asked>, String> {
    let plugins: BTreeMap<&String, &Value> = value
        .get("plugins")
        .and_then(Value::as_object)
        .ok_or_else(|| "the approval carries no plugins object".to_owned())?
        .iter()
        .collect();
    plugins
        .into_iter()
        .map(|(plugin, entry)| asked_entry(plugin, entry))
        .collect()
}

fn listed(entries: &BTreeMap<String, Approved>) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(name, approved)| (name.clone(), Value::Object(entry(approved))))
            .collect(),
    )
}

impl Record {
    pub fn parse(text: &[u8]) -> Result<Self, String> {
        let value: Value = serde_json::from_slice(text)
            .map_err(|error| format!("it is not valid JSON: {error}"))?;
        let listed = value
            .get("plugins")
            .and_then(Value::as_object)
            .ok_or("it carries no plugins object")?;
        Ok(Self {
            plugins: listed
                .iter()
                .filter_map(|(name, entry)| {
                    let approved = approved_entry(entry, &format!("plugins.{name}")).ok()?;
                    Some((name.clone(), approved))
                })
                .collect(),
        })
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut document = Map::new();
        document.insert("plugins".to_owned(), listed(&self.plugins));
        let mut text = serde_json::to_string_pretty(&Value::Object(document)).unwrap_or_default();
        text.push('\n');
        text
    }

    #[must_use]
    pub fn approved(&self, plugin: &str) -> Capabilities {
        self.plugins
            .get(plugin)
            .map_or_else(Capabilities::default, |approved| {
                approved.capabilities.clone()
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Granted,
    Withheld,
    Blocked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub marketplace: String,
    pub reach: Capabilities,
    pub new: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub name: String,
    pub range: String,
    pub provider: Result<Reached, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub plugin: String,
    pub declared: Capabilities,
    pub new: Option<Capabilities>,
    pub uses: Vec<Shown>,
    pub web: bool,
    pub web_uses: Vec<Shown>,
    pub web_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub marketplace: String,
    pub plugin: String,
    pub uses: String,
    pub provider: String,
    pub reach: Capabilities,
    pub web: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub marketplace: String,
    pub plugins: Vec<Asked>,
    pub users: Vec<User>,
}

fn marker(new: Option<&Capabilities>, is_new: impl Fn(&Capabilities) -> bool) -> &'static str {
    if new.is_some_and(is_new) { NEW } else { "" }
}

struct Reach<'a> {
    indent: &'a str,
    listed: &'a str,
    any: &'a str,
    note: fn(&str) -> &'static str,
}

fn unnoted(_: &str) -> &'static str {
    ""
}

fn listeners(declared: &str) -> &'static str {
    if address(declared).is_some_and(|address| address.ip().is_loopback()) {
        " (this machine only, including web pages open in a browser on it)"
    } else {
        " (any machine that can reach this one)"
    }
}

fn origin_lines(
    declared: &Origins,
    new: Option<&Origins>,
    reach: &Reach<'_>,
    lines: &mut Vec<String>,
) {
    let Reach {
        indent,
        listed: heading,
        any,
        note,
    } = reach;
    let marked = |is_new: bool| if is_new { NEW } else { "" };
    match declared {
        Origins::Listed(listed) if listed.is_empty() => {}
        Origins::Listed(listed) => {
            lines.push(format!("{indent}{heading}"));
            for origin in listed {
                lines.push(format!(
                    "{indent}  {origin}{}{}",
                    note(origin),
                    marked(new.is_some_and(|new| new.contains(origin)))
                ));
            }
        }
        Origins::Any => lines.push(format!(
            "{indent}{any}{}",
            marked(new == Some(&Origins::Any))
        )),
    }
}

fn storage_bound_lines(
    declared: &Capabilities,
    new: Option<&Capabilities>,
    indent: &str,
    lines: &mut Vec<String>,
) {
    for (field, bound, default, new) in [
        (
            "value",
            declared.storage_value,
            STORAGE_VALUE_DEFAULT,
            marker(new, |new| new.storage_value.is_some()),
        ),
        (
            "total",
            declared.storage_total,
            STORAGE_TOTAL_DEFAULT,
            marker(new, |new| new.storage_total.is_some()),
        ),
    ] {
        if let Some(bound) = bound.filter(|bound| *bound > default) {
            lines.push(format!("{indent}storage {field}: up to {bound} MiB{new}"));
        }
    }
}

fn capability_lines(
    declared: &Capabilities,
    new: Option<&Capabilities>,
    indent: &str,
    lines: &mut Vec<String>,
) {
    if declared.clipboard {
        lines.push(format!(
            "{indent}clipboard: write text to the clipboard while you press a key in it{}",
            marker(new, |new| new.clipboard)
        ));
    }
    if declared.browse {
        lines.push(format!(
            "{indent}browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it{}",
            marker(new, |new| new.browse)
        ));
    }
    if declared.storage {
        lines.push(format!(
            "{indent}storage: keep values between runs{}",
            marker(new, |new| new.storage)
        ));
    }
    origin_lines(
        &declared.fetch,
        new.map(|new| &new.fetch),
        &Reach {
            indent,
            listed: "fetch: send HTTP requests to these origins",
            any: "fetch: send HTTP requests to any address, including ones on your own machine and network",
            note: unnoted,
        },
        lines,
    );
    origin_lines(
        &declared.listen,
        new.map(|new| &new.listen),
        &Reach {
            indent,
            listed: "listen: accept HTTP requests on these addresses",
            any: "listen: accept HTTP requests on any address and port, including from other machines that can reach this one",
            note: listeners,
        },
        lines,
    );
    origin_lines(
        &declared.images,
        new.map(|new| &new.images),
        &Reach {
            indent,
            listed: "images: load and show pictures from these origins",
            any: "images: load and show pictures from any https address, including ones on your own machine and network",
            note: unnoted,
        },
        lines,
    );
    if !declared.exec.is_empty() {
        lines.push(format!(
            "{indent}exec: run these programs from PATH; each runs with your permissions and environment"
        ));
        for program in &declared.exec {
            lines.push(format!(
                "{indent}  {program}{}",
                marker(new, |new| new.exec.contains(program))
            ));
        }
    }
    if declared.audio {
        lines.push(format!(
            "{indent}audio: play sound{}",
            marker(new, |new| new.audio)
        ));
    }
    if declared.plugins {
        lines.push(format!(
            "{indent}plugins: see which plugins are installed and open any of them; a plugin it opens acts with its own approved access{}",
            marker(new, |new| new.plugins)
        ));
    }
    if declared.marketplaces {
        lines.push(format!(
            "{indent}marketplaces: read every file of your installed marketplaces, private ones and local directories included, and update them from their remotes{}",
            marker(new, |new| new.marketplaces)
        ));
    }
    if let Some(memory) = declared.memory.filter(|memory| *memory > MEMORY_DEFAULT) {
        lines.push(format!(
            "{indent}memory: up to {memory} MiB{}",
            marker(new, |new| new.memory.is_some())
        ));
    }
    storage_bound_lines(declared, new, indent, lines);
    if let Some(response) = declared
        .response
        .filter(|response| *response > RESPONSE_DEFAULT)
    {
        lines.push(format!(
            "{indent}response: fetch responses up to {response} MiB{}",
            marker(new, |new| new.response.is_some())
        ));
    }
}

const SHARED: &str = "web: its browser module may share a page with other plugins' modules; a page does not keep them apart, so whatever it lets one reach, over the network included, all can";

fn describe(asked: &Asked, lines: &mut Vec<String>) {
    lines.push(format!("  {}", asked.plugin));
    capability_lines(&asked.declared, asked.new.as_ref(), "    ", lines);
    let run = asked.uses.iter().map(|shown| ("uses", shown));
    let web = asked
        .web_uses
        .iter()
        .map(|shown| ("its browser module uses", shown));
    for (uses, shown) in run.chain(web) {
        match &shown.provider {
            Ok(reached) => {
                let new = if reached.new { NEW } else { "" };
                if reached.reach.is_empty() {
                    lines.push(format!(
                        "    {uses} {} {} of marketplace {}, which reaches nothing outside itself{new}",
                        shown.name, shown.range, reached.marketplace
                    ));
                } else {
                    lines.push(format!(
                        "    {uses} {} {} of marketplace {}, which can reach:{new}",
                        shown.name, shown.range, reached.marketplace
                    ));
                    capability_lines(&reached.reach, None, "      ", lines);
                }
            }
            Err(reason) => lines.push(format!(
                "    {uses} {} {}: unsatisfied, so it cannot be approved: {reason}",
                shown.name, shown.range
            )),
        }
    }
    if asked.web {
        lines.push(format!("    {SHARED}"));
    }
}

fn user_value(user: &User) -> Value {
    let mut value = Map::new();
    value.insert(
        "marketplace".to_owned(),
        Value::from(user.marketplace.clone()),
    );
    value.insert("plugin".to_owned(), Value::from(user.plugin.clone()));
    value.insert("uses".to_owned(), Value::from(user.uses.clone()));
    value.insert("provider".to_owned(), Value::from(user.provider.clone()));
    value.insert("reach".to_owned(), shape(&user.reach));
    if user.web {
        value.insert("web".to_owned(), Value::Bool(true));
    }
    Value::Object(value)
}

fn user_from(value: &Value) -> Result<User, String> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .filter(|name| is_name(name))
            .map(str::to_owned)
            .ok_or_else(|| format!("the approval names no {key} for a plugin that uses it"))
    };
    let reach = capabilities(value.get("reach").unwrap_or(&Value::Null), "users.reach")?;
    let web = web_marker(value, "users")?;
    Ok(User {
        marketplace: text("marketplace")?,
        plugin: text("plugin")?,
        uses: text("uses")?,
        provider: text("provider")?,
        reach: canonical(&reach),
        web,
    })
}

fn recorded(shown: &[Shown]) -> BTreeMap<String, Used> {
    shown
        .iter()
        .filter_map(|shown| {
            let reached = shown.provider.as_ref().ok()?;
            Some((
                shown.name.clone(),
                Used {
                    marketplace: reached.marketplace.clone(),
                    reach: reached.reach.clone(),
                },
            ))
        })
        .collect()
}

fn restored(uses: BTreeMap<String, Used>) -> Vec<Shown> {
    uses.into_iter()
        .map(|(name, used)| Shown {
            name,
            range: String::new(),
            provider: Ok(Reached {
                marketplace: used.marketplace,
                reach: used.reach,
                new: false,
            }),
        })
        .collect()
}

impl Asked {
    fn grant(&self, record: &mut Record) {
        let approved = record.plugins.entry(self.plugin.clone()).or_default();
        if !self.web_only {
            approved.capabilities = self.declared.clone();
            approved.uses = recorded(&self.uses);
        }
        approved.web_uses = recorded(&self.web_uses);
    }

    fn value(&self) -> Value {
        let mut value = entry(&Approved {
            capabilities: self.declared.clone(),
            uses: recorded(&self.uses),
            web_uses: recorded(&self.web_uses),
        });
        if self.web_only {
            value.retain(|key, _| key == "webUses");
            value.insert("web".to_owned(), Value::Bool(true));
        }
        Value::Object(value)
    }

    fn label(&self) -> String {
        if self.web_only {
            format!("the browser module of {}", self.plugin)
        } else {
            self.plugin.clone()
        }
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
        if !self.users.is_empty() {
            lines.push(
                "These installed plugins use it, and can cause more once this is approved:"
                    .to_owned(),
            );
            for user in &self.users {
                let module = if user.web {
                    "the browser module of "
                } else {
                    ""
                };
                lines.push(format!(
                    "  {module}{} of marketplace {}, through {}",
                    user.plugin, user.marketplace, user.uses
                ));
            }
        }
        lines
    }

    pub fn grant(&self, record: &mut Record) {
        for asked in &self.plugins {
            asked.grant(record);
        }
    }

    pub fn apply(
        &self,
        read: &dyn Fn(&str) -> Result<Record, String>,
        write: &mut dyn FnMut(&str, &Record) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut record = read(&self.marketplace)?;
        self.grant(&mut record);
        let mut touched: BTreeMap<String, Record> = BTreeMap::new();
        touched.insert(self.marketplace.clone(), record);
        let mut changed = vec![self.marketplace.clone()];
        for user in &self.users {
            if !touched.contains_key(&user.marketplace) {
                touched.insert(user.marketplace.clone(), read(&user.marketplace)?);
            }
            if let Some(approved) = touched
                .get_mut(&user.marketplace)
                .and_then(|record| record.plugins.get_mut(&user.plugin))
            {
                let uses = if user.web {
                    &mut approved.web_uses
                } else {
                    &mut approved.uses
                };
                uses.insert(
                    user.uses.clone(),
                    Used {
                        marketplace: user.provider.clone(),
                        reach: user.reach.clone(),
                    },
                );
                if !changed.contains(&user.marketplace) {
                    changed.push(user.marketplace.clone());
                }
            }
        }
        for marketplace in &changed {
            write(marketplace, &touched[marketplace])?;
        }
        Ok(())
    }

    #[must_use]
    pub fn names(&self) -> String {
        self.plugins
            .iter()
            .map(Asked::label)
            .collect::<Vec<_>>()
            .join(", ")
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let plugins: BTreeMap<String, Value> = self
            .plugins
            .iter()
            .map(|asked| (asked.plugin.clone(), asked.value()))
            .collect();
        let mut value = Map::new();
        value.insert(
            "marketplace".to_owned(),
            Value::from(self.marketplace.clone()),
        );
        value.insert(
            "plugins".to_owned(),
            Value::Object(plugins.into_iter().collect()),
        );
        value.insert(
            "users".to_owned(),
            Value::Array(self.users.iter().map(user_value).collect()),
        );
        Value::Object(value)
    }

    pub fn from_value(value: &Value) -> Result<Self, String> {
        let marketplace = value
            .get("marketplace")
            .and_then(Value::as_str)
            .ok_or_else(|| "the approval names no marketplace".to_owned())?;
        let plugins = asked_entries(value)?;
        let users = match value.get("users") {
            None => Vec::new(),
            Some(listed) => listed
                .as_array()
                .ok_or_else(|| "the approval's users must be a list".to_owned())?
                .iter()
                .map(user_from)
                .collect::<Result<_, _>>()?,
        };
        Ok(Self {
            marketplace: marketplace.to_owned(),
            plugins,
            users,
        })
    }
}

#[must_use]
pub fn approve_with(marketplace: &str) -> String {
    format!("tx marketplace approve {marketplace}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admission<'a> {
    Granted(Granted<'a>),
    Withheld {
        found: Found<'a>,
        request: Request,
    },
    Blocked {
        found: Found<'a>,
        diagnostic: String,
    },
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
    let graph = Graph::new(offerings, records);
    let assessment = graph.assess(found);
    if let Err(message) = &assessment.approved {
        return Admission::Refused(message.clone());
    }
    if assessment.pending() {
        return Admission::Withheld {
            found,
            request: graph.request(offerings[found.marketplace].name),
        };
    }
    match assessment.problem() {
        Some(diagnostic) => Admission::Blocked {
            found,
            diagnostic: graph.cannot_run(found, &diagnostic),
        },
        None => Admission::Granted(assessment.granted()),
    }
}
