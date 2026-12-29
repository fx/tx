use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use serde_json::Value;
use tx_market::{
    approval::{Admission, Request},
    manifest::{self, Capabilities},
    provided::Granted,
};
use tx_plugin::{Cause, Failure, Grant, Identity, Origins, Plugin};

use crate::{
    Launch, Node, Size, Style, Variable,
    session::{hint, wrapped},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub name: String,
    pub marketplace: String,
    pub text: Vec<String>,
    pub request: Value,
    pub args: Vec<String>,
}

impl Approval {
    #[must_use]
    pub fn of(name: &str, request: &Request) -> Self {
        Self {
            name: name.to_owned(),
            marketplace: request.marketplace.clone(),
            text: request.text(),
            request: request.to_value(),
            args: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    Launch(Launch),
    Approval(Approval),
    Refused { name: String, failure: Failure },
}

impl Opening {
    #[must_use]
    pub fn with(self, args: Vec<String>) -> Self {
        match self {
            Self::Launch(launch) => Self::Launch(Launch { args, ..launch }),
            Self::Approval(approval) => Self::Approval(Approval { args, ..approval }),
            refused @ Self::Refused { .. } => refused,
        }
    }
}

pub trait Directory {
    fn open(&self, name: &str) -> Opening;

    fn approve(&self, approval: &Approval) -> Result<(), String>;
}

fn granted(origins: &manifest::Origins) -> Origins {
    match origins {
        manifest::Origins::Listed(listed) => Origins::Listed(listed.clone()),
        manifest::Origins::Any => Origins::Any,
    }
}

fn bytes(mebibytes: u64) -> u64 {
    mebibytes.saturating_mul(1024 * 1024)
}

#[must_use]
pub fn grant(capabilities: &Capabilities, marketplace: &str, plugin: &str) -> Grant {
    let defaults = tx_plugin::StorageBounds::default();
    Grant {
        clipboard: capabilities.clipboard,
        browse: capabilities.browse,
        storage: capabilities
            .storage
            .then(|| format!("{marketplace}/{plugin}")),
        storage_bounds: tx_plugin::StorageBounds {
            value: capabilities.storage_value.map_or(defaults.value, |limit| {
                u32::try_from(bytes(limit)).unwrap_or(u32::MAX)
            }),
            total: capabilities.storage_total.map_or(defaults.total, |limit| {
                u32::try_from(bytes(limit)).unwrap_or(u32::MAX)
            }),
        },
        fetch: granted(&capabilities.fetch),
        listen: granted(&capabilities.listen),
        images: granted(&capabilities.images),
        exec: capabilities.exec.clone(),
        audio: capabilities.audio,
        plugins: capabilities.plugins,
        marketplaces: capabilities.marketplaces,
        uses: Vec::new(),
        memory: capabilities
            .memory
            .map(|memory| usize::try_from(bytes(memory)).unwrap_or(usize::MAX)),
        response: capabilities.response.map(bytes),
    }
}

#[must_use]
pub fn refusal(name: &str, message: impl Into<String>) -> Opening {
    Opening::Refused {
        name: name.to_owned(),
        failure: Failure {
            cause: Cause::Load,
            message: message.into(),
            position: None,
        },
    }
}

pub struct Located<'a> {
    pub name: &'a str,
    pub marketplaces: &'a [(String, PathBuf)],
    pub unknown: String,
}

type Launched = BTreeMap<(usize, String), Arc<Plugin>>;

fn launched(
    granted: &Granted<'_>,
    marketplaces: &[(String, PathBuf)],
    known: &mut Launched,
) -> Plugin {
    let (marketplace, path) = &marketplaces[granted.found.marketplace];
    let mut capabilities = grant(
        &granted.capabilities,
        marketplace,
        &granted.found.plugin.name,
    );
    capabilities.uses = granted.uses.iter().map(|(name, _)| name.clone()).collect();
    Plugin {
        identity: Identity {
            marketplace: marketplace.clone(),
            plugin: granted.found.plugin.name.clone(),
        },
        marketplace: path.clone(),
        entry: granted.found.plugin.entry.clone(),
        grant: capabilities,
        provides: granted.found.plugin.provides.is_some(),
        uses: granted
            .uses
            .iter()
            .map(|(name, used)| (name.clone(), shared(used, marketplaces, known)))
            .collect(),
    }
}

fn shared(
    granted: &Granted<'_>,
    marketplaces: &[(String, PathBuf)],
    known: &mut Launched,
) -> Arc<Plugin> {
    let key = (granted.found.marketplace, granted.found.plugin.name.clone());
    if let Some(plugin) = known.get(&key) {
        return Arc::clone(plugin);
    }
    let plugin = Arc::new(launched(granted, marketplaces, known));
    known.insert(key, Arc::clone(&plugin));
    plugin
}

#[must_use]
pub fn admitted(admission: Admission<'_>, located: &Located<'_>) -> Opening {
    let name = located.name;
    match admission {
        Admission::Granted(granted) => Opening::Launch(Launch {
            plugin: launched(&granted, located.marketplaces, &mut BTreeMap::new()),
            name: granted.found.plugin.name.clone(),
            args: Vec::new(),
        }),
        Admission::Withheld { request, .. } => Opening::Approval(Approval::of(name, &request)),
        Admission::Blocked { diagnostic, .. } => refusal(name, diagnostic),
        Admission::Refused(message) => refusal(name, message),
        Admission::Unknown => refusal(name, located.unknown.clone()),
    }
}

const APPROVE: &str = "Press y to approve what is shown, or F9 to go home without approving.";
const ENLARGE: &str = "The request does not fit: enlarge the window to read all of it before approving, or press F9 to go home.";

fn lines(approval: &Approval, size: Size) -> Vec<String> {
    approval
        .text
        .iter()
        .flat_map(|line| wrapped(line, size.columns))
        .collect()
}

#[must_use]
pub fn fits(approval: &Approval, size: Size) -> bool {
    lines(approval, size).len() + wrapped(APPROVE, size.columns).len() + 3 <= usize::from(size.rows)
}

#[must_use]
pub fn screen(approval: &Approval, size: Size) -> Node {
    let title = Node::text(format!("{} needs your approval", approval.name))
        .styled(Style::from(Variable::Strong));
    if !fits(approval, size) {
        let mut shown = vec![title];
        shown.extend(wrapped(ENLARGE, size.columns).into_iter().map(Node::text));
        shown.push(hint());
        return Node::col(shown);
    }
    let mut shown = vec![title];
    shown.extend(lines(approval, size).into_iter().map(Node::text));
    shown.push(Node::text(""));
    shown.extend(wrapped(APPROVE, size.columns).into_iter().map(Node::text));
    shown.push(hint());
    Node::col(shown)
}
