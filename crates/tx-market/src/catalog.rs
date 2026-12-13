use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use crate::{
    compatibility::{self, Compatibility, OVERRIDE},
    git::{self, Environment, Git},
    launch::{self, Claims, Offering},
    manifest::{Manifest, Plugin},
    source::credential_free,
    store::{Installed, Kind, Store},
};

pub const UNKNOWN_SOURCE: &str = "<unknown source>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Ready {
        manifest: Box<Manifest>,
        compatibility: Compatibility,
    },
    Broken(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marketplace {
    pub name: String,
    pub path: PathBuf,
    pub source: Option<String>,
    pub cloned: bool,
    pub state: State,
}

impl Marketplace {
    #[must_use]
    pub fn source_or_placeholder(&self) -> &str {
        self.source.as_deref().unwrap_or(UNKNOWN_SOURCE)
    }

    #[must_use]
    pub fn owning_manifest(&self) -> Option<&Manifest> {
        match &self.state {
            State::Ready {
                compatibility: Compatibility::Refused(_),
                ..
            } => None,
            _ => self.manifest(),
        }
    }

    #[must_use]
    pub fn manifest(&self) -> Option<&Manifest> {
        match &self.state {
            State::Ready { manifest, .. } => Some(manifest),
            State::Broken(_) => None,
        }
    }

    #[must_use]
    pub fn offering(&self) -> Offering<'_> {
        let refusal = match &self.state {
            State::Ready {
                compatibility: Compatibility::Refused(reason),
                ..
            }
            | State::Broken(reason) => Some(reason.as_str()),
            State::Ready { .. } => None,
        };
        Offering {
            name: &self.name,
            manifest: self.manifest(),
            refusal,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub plugin: String,
    pub hidden: String,
    pub owner: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub marketplaces: Vec<Marketplace>,
}

fn checkout_source(git: &dyn Git, path: &Path, environment: &Environment) -> Option<String> {
    git::run(
        git,
        path,
        &git::args(&["config", "--get", "remote.origin.url"]),
        environment,
    )
    .ok()
    .map(|url| credential_free(url.trim()))
}

fn reference_problem(target: &Path) -> Option<String> {
    match fs::metadata(target) {
        Ok(metadata) if metadata.is_dir() => None,
        Ok(_) => Some(format!(
            "the referenced path {} is no longer a directory",
            target.display()
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(format!(
            "the referenced directory {} no longer exists",
            target.display()
        )),
        Err(error) => Some(format!(
            "the referenced directory {} cannot be inspected: {error}",
            target.display()
        )),
    }
}

fn marketplace(
    installed: Installed,
    git: Option<&dyn Git>,
    environment: &Environment,
    running: &str,
) -> Marketplace {
    let (source, problem) = match &installed.kind {
        Kind::Checkout => (
            git.and_then(|git| checkout_source(git, &installed.path, environment)),
            None,
        ),
        Kind::Reference(target) => (
            Some(target.display().to_string()),
            reference_problem(&installed.path),
        ),
        Kind::Unrecognised => (
            None,
            Some("it is neither a checkout nor a reference to a directory".to_owned()),
        ),
    };
    let cloned = installed.kind == Kind::Checkout;
    let state = match problem {
        Some(problem) => State::Broken(problem),
        None => match Manifest::load(&installed.path) {
            Ok(manifest) => State::Ready {
                compatibility: compatibility::check(
                    &installed.name,
                    &manifest,
                    cloned,
                    running,
                    environment.get(OVERRIDE),
                ),
                manifest: Box::new(manifest),
            },
            Err(error) => State::Broken(error.to_string()),
        },
    };
    Marketplace {
        name: installed.name,
        path: installed.path,
        source,
        cloned,
        state,
    }
}

impl Catalog {
    pub fn load(
        store: &Store,
        git: &dyn Git,
        environment: &Environment,
        running: &str,
    ) -> Result<Self, String> {
        Self::gather(store, Some(git), environment, running)
    }

    pub fn read(store: &Store, environment: &Environment, running: &str) -> Result<Self, String> {
        Self::gather(store, None, environment, running)
    }

    fn gather(
        store: &Store,
        git: Option<&dyn Git>,
        environment: &Environment,
        running: &str,
    ) -> Result<Self, String> {
        let installed = crate::describe(
            store.installed(),
            format_args!("cannot read {}", store.marketplaces().display()),
        )?;
        Ok(Self {
            marketplaces: installed
                .into_iter()
                .map(|installed| marketplace(installed, git, environment, running))
                .collect(),
        })
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Marketplace> {
        self.marketplaces
            .iter()
            .find(|marketplace| marketplace.name == name)
    }

    #[must_use]
    pub fn offerings(&self) -> Vec<Offering<'_>> {
        self.marketplaces
            .iter()
            .map(Marketplace::offering)
            .collect()
    }

    #[must_use]
    pub fn owner(&self, plugin: &str) -> Option<(&Marketplace, &Plugin)> {
        let found = launch::owner(&self.offerings(), plugin)?;
        Some((self.marketplaces.get(found.marketplace)?, found.plugin))
    }

    #[must_use]
    pub fn claims(&self) -> Claims<'_> {
        launch::claims(&self.offerings())
    }

    #[must_use]
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut conflicts = Vec::new();
        for marketplace in &self.marketplaces {
            let Some(manifest) = marketplace.owning_manifest() else {
                continue;
            };
            for plugin in &manifest.plugins {
                if let Some((owner, _)) = self.owner(&plugin.name)
                    && owner.name != marketplace.name
                {
                    conflicts.push(Conflict {
                        plugin: plugin.name.clone(),
                        hidden: marketplace.name.clone(),
                        owner: owner.name.clone(),
                    });
                }
            }
        }
        conflicts
    }
}
