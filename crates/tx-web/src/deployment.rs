use std::path::PathBuf;

use serde_json::Value;
use tx_market::{
    compatibility::{self, Compatibility},
    launch::{self, Offering, Resolution},
    manifest::{MANIFEST, Manifest, Plugin as Declared},
    name::{RESERVED, is_name},
};
use tx_plugin::{Body, Cause, Failure, Fetch, Plugin};
use tx_ui::{First, Home, Launch, Start};

use crate::requested;

pub const DEPLOYMENT: &str = "marketplaces";
const INDEX: &str = "_index.json";
const HOST: &str = "tx";
const VERSION: &str = env!("CARGO_PKG_VERSION");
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

struct Offered {
    name: String,
    manifest: Option<Manifest>,
    refusal: Option<String>,
}

struct Reader<'f, F> {
    fetch: &'f F,
    names: Result<Vec<String>, Failure>,
    read: Vec<Offered>,
}

impl<'f, F: Fetch> Reader<'f, F> {
    async fn open(fetch: &'f F) -> Self {
        Self {
            fetch,
            names: marketplaces(fetch).await,
            read: Vec::new(),
        }
    }

    async fn next(&mut self) -> Result<bool, Failure> {
        let names = self.names.as_ref().map_err(Clone::clone)?;
        let Some(name) = names.get(self.read.len()).cloned() else {
            return Ok(false);
        };
        let offered = offered(self.fetch, name).await;
        self.read.push(offered);
        Ok(true)
    }

    fn offerings(&self) -> Vec<Offering<'_>> {
        self.read
            .iter()
            .map(|offered| Offering {
                name: &offered.name,
                manifest: offered.manifest.as_ref(),
                refusal: offered.refusal.as_deref(),
            })
            .collect()
    }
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

fn launch(offered: &Offered, plugin: &Declared) -> Result<Launch, Failure> {
    if plugin.is_withheld() {
        return Err(refused(format!(
            "plugin {} of marketplace {} is withheld: it declares access this tx cannot approve yet",
            plugin.name, offered.name
        )));
    }
    Ok(Launch {
        plugin: Plugin {
            marketplace: PathBuf::from(DEPLOYMENT).join(&offered.name),
            entry: plugin.entry.clone(),
        },
        name: plugin.name.clone(),
        args: Vec::new(),
    })
}

async fn find<F: Fetch>(reader: &mut Reader<'_, F>, name: &str) -> Result<Launch, Failure> {
    loop {
        if let Some(found) = launch::owner(&reader.offerings(), name) {
            return launch(&reader.read[found.marketplace], found.plugin);
        }
        if !reader.next().await? {
            break;
        }
    }
    let offerings = reader.offerings();
    if let Resolution::Incompatible { reason, .. } = launch::resolve(&offerings, name) {
        return Err(refused(reason));
    }
    Err(refused(launch::unknown(
        &offerings,
        &format!(
            "unknown plugin \"{name}\": no marketplace of this deployment offers a plugin by that name"
        ),
    )))
}

async fn home<F: Fetch>(reader: &mut Reader<'_, F>) -> Home {
    loop {
        if let Some(found) = launch::claims(&reader.offerings()).home {
            return match launch(&reader.read[found.marketplace], found.plugin) {
                Ok(launch) => Home::Claimed(launch),
                Err(failure) => Home::Refused {
                    name: found.plugin.name.clone(),
                    failure,
                },
            };
        }
        match reader.next().await {
            Ok(true) => {}
            Ok(false) => return Home::Unclaimed,
            Err(failure) => {
                return Home::Refused {
                    name: HOST.to_owned(),
                    failure,
                };
            }
        }
    }
}

async fn first<F: Fetch, I>(reader: &mut Reader<'_, F>, query: &str) -> First<I> {
    let Some(name) = requested(query) else {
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
    match find(reader, &name).await {
        Ok(launch) => First::Plugin(launch),
        Err(failure) => First::Refused { name, failure },
    }
}

pub async fn opening<F: Fetch, I>(fetch: &F, query: &str) -> Start<I> {
    let mut reader = Reader::open(fetch).await;
    let first = first(&mut reader, query).await;
    let home = home(&mut reader).await;
    Start { home, first }
}
