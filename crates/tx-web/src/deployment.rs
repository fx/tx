use std::path::PathBuf;

use serde_json::{Value, json};
use tx_market::{
    approval::{self, Record, Request},
    compatibility::{self, Compatibility},
    launch::{self, Offering},
    manifest::{MANIFEST, Manifest},
    name::{RESERVED, is_name},
};
use tx_plugin::{Body, Cause, Failure, Fetch, PluginInfo};
use tx_ui::{Approval, Directory, First, Home, Located, Opening, Start, admitted, refusal};

use crate::{Requested, requested};

pub const DEPLOYMENT: &str = "marketplaces";
const INDEX: &str = "_index.json";
const HOST: &str = "tx";
const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const FILE_BOUND: u64 = 1024 * 1024;
const APPROVALS: &str = "tx.approvals";
const STORED: &str = "tx.storage";

fn kept_key(kind: &str, pathname: &str, name: &str) -> String {
    json!([kind, pathname, name]).to_string()
}

#[must_use]
pub fn approvals_key(pathname: &str, marketplace: &str) -> String {
    kept_key(APPROVALS, pathname, marketplace)
}

#[must_use]
pub fn storage_database(pathname: &str) -> String {
    json!([STORED, pathname]).to_string()
}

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

pub trait Ledger {
    fn read(&self, marketplace: &str) -> Result<Record, String>;

    fn write(&self, marketplace: &str, record: &Record) -> Result<(), String>;
}

struct Offered {
    name: String,
    manifest: Option<Manifest>,
    refusal: Option<String>,
}

async fn manifest<F: Fetch>(fetch: &F, name: &str) -> Result<Manifest, String> {
    let bytes = fetched(fetch, &format!("{name}/{MANIFEST}"), MANIFEST)
        .await
        .map_err(|failure| failure.message)?;
    Manifest::parse(&bytes).map_err(|error| error.to_string())
}

async fn offered<F: Fetch>(fetch: &F, name: String) -> Offered {
    let (manifest, refusal) = match manifest(fetch, &name).await {
        Ok(manifest) => {
            let refusal = match compatibility::deployed(&name, &manifest, VERSION) {
                Compatibility::Refused(reason) => Some(reason),
                Compatibility::Compatible | Compatibility::Overridden(_) => None,
            };
            (Some(manifest), refusal)
        }
        Err(reason) => (None, Some(reason)),
    };
    Offered {
        name,
        manifest,
        refusal,
    }
}

pub struct Deployed {
    read: Result<Vec<Offered>, Failure>,
    ledger: Box<dyn Ledger>,
}

impl Deployed {
    pub async fn read<F: Fetch>(fetch: &F, ledger: Box<dyn Ledger>) -> Self {
        let read = match marketplaces(fetch).await {
            Ok(names) => {
                let mut read = Vec::with_capacity(names.len());
                for name in names {
                    read.push(offered(fetch, name).await);
                }
                Ok(read)
            }
            Err(failure) => Err(failure),
        };
        Self { read, ledger }
    }

    fn offerings(read: &[Offered]) -> Vec<Offering<'_>> {
        read.iter()
            .map(|offered| Offering {
                name: &offered.name,
                manifest: offered.manifest.as_ref(),
                refusal: offered.refusal.as_deref(),
            })
            .collect()
    }

    #[must_use]
    pub fn plugins(&self) -> Vec<PluginInfo> {
        let Ok(read) = &self.read else {
            return Vec::new();
        };
        launch::owners(&Self::offerings(read))
            .into_iter()
            .map(|found| PluginInfo {
                name: found.plugin.name.clone(),
                marketplace: read[found.marketplace].name.clone(),
                description: found.plugin.description.clone(),
                entry: found.plugin.entry.is_some(),
            })
            .collect()
    }

    fn home(&self) -> Home {
        let read = match &self.read {
            Ok(read) => read,
            Err(failure) => {
                return Home::Refused {
                    name: HOST.to_owned(),
                    failure: failure.clone(),
                };
            }
        };
        let Some(found) = launch::claims(&Self::offerings(read)).home else {
            return Home::Unclaimed;
        };
        match self.open(&found.plugin.name) {
            Opening::Launch(launch) => Home::Claimed(launch),
            Opening::Approval(approval) => Home::Approval(approval),
            Opening::Refused { name, failure } => Home::Refused { name, failure },
        }
    }
}

impl Deployed {
    fn recorded(&self, marketplace: &str) -> Result<Record, String> {
        self.ledger.read(marketplace).map_err(|problem| {
            format!("cannot read the approvals of marketplace {marketplace}: {problem}")
        })
    }
}

impl Directory for Deployed {
    fn open(&self, name: &str) -> Opening {
        let read = match &self.read {
            Ok(read) => read,
            Err(failure) => return refusal(name, failure.message.clone()),
        };
        let offerings = Self::offerings(read);
        let records = |marketplace: &str| self.recorded(marketplace);
        let marketplaces: Vec<_> = read
            .iter()
            .map(|offered| {
                (
                    offered.name.clone(),
                    PathBuf::from(DEPLOYMENT).join(&offered.name),
                )
            })
            .collect();
        admitted(
            approval::admit(&offerings, name, &records),
            &Located {
                name,
                marketplaces: &marketplaces,
                unknown: launch::unknown(
                    &offerings,
                    &format!(
                        "unknown plugin \"{name}\": no marketplace of this deployment offers a plugin by that name"
                    ),
                ),
            },
        )
    }

    fn approve(&self, approval: &Approval) -> Result<(), String> {
        let request = Request::from_value(&approval.request)?;
        request.apply(
            &|marketplace| self.recorded(marketplace),
            &mut |marketplace, record| self.ledger.write(marketplace, record),
        )
    }
}

fn first<I>(deployed: &Deployed, query: &str) -> First<I> {
    let Some(Requested { name, args }) = requested(query) else {
        return First::Home;
    };
    if !is_name(&name) {
        return First::Refused {
            name: HOST.to_owned(),
            failure: refused("unknown plugin: the address names no plugin by a valid plugin name"),
        };
    }
    if RESERVED.contains(&name.as_str()) {
        return First::Refused {
            name: HOST.to_owned(),
            failure: refused(format!(
                "unknown plugin: {name:?} is reserved for a command of tx"
            )),
        };
    }
    match deployed.open(&name).with(args) {
        Opening::Launch(launch) => First::Plugin(launch),
        Opening::Approval(approval) => First::Approval(approval),
        Opening::Refused { name, failure } => First::Refused { name, failure },
    }
}

pub async fn opening<F: Fetch, I>(
    fetch: &F,
    query: &str,
    ledger: Box<dyn Ledger>,
) -> (Start<I>, Deployed) {
    let deployed = Deployed::read(fetch, ledger).await;
    let start = Start {
        driven: false,
        home: deployed.home(),
        first: first(&deployed, query),
    };
    (start, deployed)
}
