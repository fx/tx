use std::path::PathBuf;

use serde_json::Value;
use tx_market::{
    approval::{Admission, Request},
    manifest::Capabilities,
};
use tx_plugin::{Cause, Failure, Grant, Plugin};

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
}

impl Approval {
    #[must_use]
    pub fn of(name: &str, request: &Request) -> Self {
        Self {
            name: name.to_owned(),
            marketplace: request.marketplace.clone(),
            text: request.text(),
            request: request.to_value(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    Launch(Launch),
    Approval(Approval),
    Refused { name: String, failure: Failure },
}

pub trait Directory {
    fn open(&self, name: &str) -> Opening;

    fn approve(&self, approval: &Approval) -> Result<(), String>;
}

#[must_use]
pub fn grant(capabilities: &Capabilities, marketplace: &str, plugin: &str) -> Grant {
    Grant {
        clipboard: capabilities.clipboard,
        storage: capabilities
            .storage
            .then(|| format!("{marketplace}/{plugin}")),
        fetch: capabilities.fetch.clone(),
        exec: capabilities.exec.clone(),
        plugins: capabilities.plugins,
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

#[must_use]
pub fn unsupported(plugin: &str, marketplace: &str) -> String {
    format!(
        "plugin {plugin} of marketplace {marketplace} is withheld: it declares access this tx cannot approve yet"
    )
}

pub struct Located<'a> {
    pub name: &'a str,
    pub marketplaces: &'a [(String, PathBuf)],
    pub unknown: String,
    pub remedy: fn(&str) -> String,
}

#[must_use]
pub fn admitted(admission: Admission<'_>, located: &Located<'_>) -> Opening {
    let name = located.name;
    match admission {
        Admission::Granted {
            found,
            capabilities,
        } => {
            let (marketplace, path) = &located.marketplaces[found.marketplace];
            Opening::Launch(Launch {
                plugin: Plugin {
                    marketplace: path.clone(),
                    entry: found.plugin.entry.clone(),
                    grant: grant(&capabilities, marketplace, &found.plugin.name),
                },
                name: found.plugin.name.clone(),
                args: Vec::new(),
            })
        }
        Admission::Withheld { request, .. } => Opening::Approval(Approval::of(name, &request)),
        Admission::Unsupported(found) => {
            let marketplace = &located.marketplaces[found.marketplace].0;
            refusal(
                name,
                format!(
                    "{}{}",
                    unsupported(name, marketplace),
                    (located.remedy)(marketplace)
                ),
            )
        }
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
