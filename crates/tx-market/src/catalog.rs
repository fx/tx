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
const UNRECOGNISED: &str = "it is neither a checkout nor a reference to a directory";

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
    pub told: Option<String>,
    pub reachable: bool,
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

struct Problem {
    problem: String,
    told: String,
}

fn reference_problem(target: &Path) -> Option<Problem> {
    let shown = target.display();
    let (problem, told) = match fs::metadata(target) {
        Ok(metadata) if metadata.is_dir() => return None,
        Ok(_) => (
            format!("the referenced path {shown} is no longer a directory"),
            "the path it refers to is no longer a directory",
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => (
            format!("the referenced directory {shown} no longer exists"),
            "the directory it refers to no longer exists",
        ),
        Err(error) => (
            format!("the referenced directory {shown} cannot be inspected: {error}"),
            "the directory it refers to cannot be inspected",
        ),
    };
    Some(Problem {
        problem,
        told: told.to_owned(),
    })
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
            Some(Problem {
                problem: UNRECOGNISED.to_owned(),
                told: UNRECOGNISED.to_owned(),
            }),
        ),
    };
    let cloned = installed.kind == Kind::Checkout;
    let reachable = problem.is_none();
    let loaded = match problem {
        Some(problem) => Err(problem),
        None => Manifest::load(&installed.path).map_err(|error| Problem {
            problem: error.to_string(),
            told: error.told(),
        }),
    };
    let (state, told) = match loaded {
        Ok(manifest) => (
            State::Ready {
                compatibility: compatibility::check(
                    &installed.name,
                    &manifest,
                    cloned,
                    running,
                    environment.get(OVERRIDE),
                ),
                manifest: Box::new(manifest),
            },
            None,
        ),
        Err(Problem { problem, told }) => (State::Broken(problem), Some(told)),
    };
    Marketplace {
        name: installed.name,
        path: installed.path,
        source,
        cloned,
        state,
        told,
        reachable,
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
    pub fn hidden(&self, marketplace: &Marketplace, plugin: &str) -> Option<&str> {
        marketplace.owning_manifest()?;
        let (owner, _) = self.owner(plugin)?;
        (owner.name != marketplace.name).then_some(owner.name.as_str())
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
