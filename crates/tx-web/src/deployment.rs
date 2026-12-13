use std::path::PathBuf;

use serde_json::Value;
use tx_plugin::{Cause, Failure, Fetch, Plugin};
use tx_ui::{Launch, Opening};

use crate::requested;

pub const DEPLOYMENT: &str = "marketplaces";
const INDEX: &str = "_index.json";
const MANIFEST: &str = ".tx/config.json";
const HOST: &str = "tx";

fn refused(message: impl Into<String>) -> Failure {
    Failure {
        cause: Cause::Load,
        message: message.into(),
        position: None,
    }
}

fn is_name(text: &str) -> bool {
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && characters.all(|rest| rest.is_ascii_alphanumeric() || ".-_".contains(rest))
}

fn parsed(text: &str, what: &str) -> Result<Value, Failure> {
    serde_json::from_str(text)
        .map_err(|error| refused(format!("{what} is not valid JSON: {error}")))
}

async fn marketplaces<F: Fetch>(fetch: &F) -> Result<Vec<String>, Failure> {
    let what = format!("the marketplace index {DEPLOYMENT}/{INDEX} of this deployment");
    let text = fetch
        .fetch(INDEX)
        .await
        .map_err(|reason| refused(format!("cannot read {what}: {reason}")))?;
    let listed = parsed(&text, &what)?;
    let names = listed
        .get("marketplaces")
        .and_then(Value::as_array)
        .ok_or_else(|| refused(format!("{what} carries no marketplaces array")))?;
    names
        .iter()
        .map(|name| {
            name.as_str()
                .filter(|name| is_name(name))
                .map(str::to_owned)
                .ok_or_else(|| {
                    refused(format!(
                        "{what} lists {name}, which is not a marketplace name"
                    ))
                })
        })
        .collect()
}

async fn entry<F: Fetch>(
    fetch: &F,
    marketplace: &str,
    name: &str,
) -> Result<Option<String>, Failure> {
    let what = format!("the manifest of the marketplace \"{marketplace}\"");
    let text = fetch
        .fetch(&format!("{marketplace}/{MANIFEST}"))
        .await
        .map_err(|reason| refused(format!("cannot read {what}: {reason}")))?;
    let manifest = parsed(&text, &what)?;
    let plugins = manifest
        .get("plugins")
        .and_then(Value::as_array)
        .ok_or_else(|| refused(format!("{what} carries no plugins array")))?;
    let Some(plugin) = plugins
        .iter()
        .find(|plugin| plugin.get("name").and_then(Value::as_str) == Some(name))
    else {
        return Ok(None);
    };
    plugin
        .get("entry")
        .and_then(Value::as_str)
        .filter(|entry| !entry.is_empty())
        .map(|entry| Some(entry.to_owned()))
        .ok_or_else(|| refused(format!("{what} gives the plugin \"{name}\" no entry")))
}

pub async fn find<F: Fetch>(fetch: &F, name: &str) -> Result<Launch, Failure> {
    for marketplace in marketplaces(fetch).await? {
        if let Some(entry) = entry(fetch, &marketplace, name).await? {
            return Ok(Launch {
                plugin: Plugin {
                    marketplace: PathBuf::from(DEPLOYMENT).join(&marketplace),
                    entry,
                },
                name: name.to_owned(),
                args: Vec::new(),
            });
        }
    }
    Err(refused(format!(
        "unknown plugin \"{name}\": no marketplace of this deployment offers a plugin by that name"
    )))
}

pub async fn opening<F: Fetch>(fetch: &F, query: &str) -> Opening {
    let Some(name) = requested(query) else {
        return Opening::Home;
    };
    if !is_name(&name) {
        return Opening::Refused {
            name: HOST.to_owned(),
            failure: refused("unknown plugin: the address names no plugin by a valid plugin name"),
        };
    }
    match find(fetch, &name).await {
        Ok(launch) => Opening::Plugin(launch),
        Err(failure) => Opening::Refused { name, failure },
    }
}
