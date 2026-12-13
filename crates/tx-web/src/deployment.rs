use std::path::PathBuf;

use serde_json::Value;
use tx_market::{
    manifest::{MANIFEST, Manifest},
    name::{RESERVED, is_name},
};
use tx_plugin::{Body, Cause, Failure, Fetch, Plugin};
use tx_ui::{Launch, Opening};

use crate::requested;

pub const DEPLOYMENT: &str = "marketplaces";
const INDEX: &str = "_index.json";
const HOST: &str = "tx";
pub const FILE_BOUND: u64 = 1024 * 1024;

fn refused(message: impl Into<String>) -> Failure {
    Failure {
        cause: Cause::Load,
        message: message.into(),
        position: None,
    }
}

async fn fetched<F: Fetch>(fetch: &F, name: &str, what: &str) -> Result<Vec<u8>, Failure> {
    let cannot = |reason: &str| refused(format!("cannot read {what}: {reason}"));
    let body = fetch
        .fetch(name, FILE_BOUND)
        .await
        .map_err(|reason| cannot(&reason))?;
    let Body::Within(bytes) = body else {
        return Err(cannot(&format!("it is larger than {FILE_BOUND} bytes")));
    };
    Ok(bytes)
}

async fn read<F: Fetch>(fetch: &F, name: &str, what: &str) -> Result<Value, Failure> {
    let bytes = fetched(fetch, name, what).await?;
    serde_json::from_slice(&bytes)
        .map_err(|error| refused(format!("{what} is not valid JSON: {error}")))
}

async fn marketplaces<F: Fetch>(fetch: &F) -> Result<Vec<String>, Failure> {
    let what = format!("the marketplace index {DEPLOYMENT}/{INDEX} of this deployment");
    let listed = read(fetch, INDEX, &what).await?;
    let names = listed
        .get("marketplaces")
        .and_then(Value::as_array)
        .ok_or_else(|| refused(format!("{what} carries no marketplaces array")))?;
    let mut names = names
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
        .collect::<Result<Vec<_>, _>>()?;
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

async fn entry<F: Fetch>(
    fetch: &F,
    marketplace: &str,
    name: &str,
) -> Result<Option<String>, Failure> {
    let what = format!("the manifest of the marketplace \"{marketplace}\"");
    let bytes = fetched(fetch, &format!("{marketplace}/{MANIFEST}"), &what).await?;
    let manifest = Manifest::parse(&bytes)
        .map_err(|error| refused(format!("marketplace \"{marketplace}\": {error}")))?;
    Ok(manifest
        .plugins
        .into_iter()
        .find(|plugin| plugin.name == name)
        .map(|plugin| plugin.entry))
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
    if RESERVED.contains(&name.as_str()) {
        return Opening::Refused {
            name: HOST.to_owned(),
            failure: refused(format!(
                "unknown plugin: {name:?} is reserved for a command of tx"
            )),
        };
    }
    match find(fetch, &name).await {
        Ok(launch) => Opening::Plugin(launch),
        Err(failure) => Opening::Refused { name, failure },
    }
}
