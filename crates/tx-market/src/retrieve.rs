use std::{collections::BTreeSet, ffi::OsStr, path::Path};

use tempfile::TempDir;

use crate::{
    checkout::Checkout,
    describe,
    git::{self, Environment, Git},
    manifest::{MANIFEST, Manifest, ManifestError},
    select::{Selection, select},
    source::{credential_free, derive_ssh, redact, redactions},
    store::{Store, discard},
};

#[derive(Debug)]
pub struct Retrieved {
    pub staging: TempDir,
    pub manifest: Manifest,
    pub leftovers: Vec<String>,
    pub selected: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub causes: Vec<String>,
    pub leftovers: Vec<String>,
}

impl Failure {
    fn new(message: String) -> Self {
        Self {
            message,
            causes: Vec::new(),
            leftovers: Vec::new(),
        }
    }
}

enum Attempt {
    Retrieved(Manifest, TempDir, Option<String>),
    Rejected(Failure),
    Failed(String),
}

enum Reduction {
    Validated(Manifest),
    Rejected(ManifestError),
    Complete,
    Unsupported,
}

pub struct Retrieval<'a> {
    pub git: &'a dyn Git,
    pub store: &'a Store,
    pub directory: &'a Path,
    pub environment: &'a Environment,
    pub full: bool,
    pub reference: Option<&'a str>,
    pub running: &'a str,
}

fn rejected(error: &ManifestError) -> Attempt {
    Attempt::Rejected(Failure::new(error.to_string()))
}

fn manifest_in_tree(git: &dyn Git, staging: &Path, remote: &Environment) -> Result<bool, String> {
    let listing = git::run(
        git,
        staging,
        &git::args(&["ls-tree", "-z", "HEAD", "--", ".tx", MANIFEST]),
        remote,
    )?;
    Ok(listing.split('\0').any(|entry| {
        let (description, path) = entry.split_once('\t').unwrap_or_default();
        path == MANIFEST || (path == ".tx" && description.starts_with("120000 "))
    }))
}

fn reduce(git: &dyn Git, staging: &Path, remote: &Environment) -> Reduction {
    if git::run(
        git,
        staging,
        &git::args(&["sparse-checkout", "set", ".tx"]),
        remote,
    )
    .is_err()
    {
        return Reduction::Unsupported;
    }
    let manifest = match Manifest::read(staging) {
        Ok(manifest) => manifest,
        Err(ManifestError::Missing) => {
            return match manifest_in_tree(git, staging, remote) {
                Ok(false) => Reduction::Rejected(ManifestError::Missing),
                Ok(true) => Reduction::Complete,
                Err(_) => Reduction::Unsupported,
            };
        }
        Err(ManifestError::Path(_)) => return Reduction::Complete,
        Err(error) => return Reduction::Rejected(error),
    };
    let directories: BTreeSet<_> = manifest
        .plugins
        .iter()
        .flat_map(crate::manifest::Plugin::directories)
        .filter(|directory| !directory.as_os_str().is_empty())
        .collect();
    if !directories.is_empty() {
        let mut arguments = git::args(&["sparse-checkout", "add", "--"]);
        arguments.extend(directories.iter().map(|directory| directory.as_os_str()));
        if git::run(git, staging, &arguments, remote).is_err() {
            return Reduction::Unsupported;
        }
    }
    match manifest.check_files(staging) {
        Ok(()) => Reduction::Validated(manifest),
        Err(_) => Reduction::Complete,
    }
}

fn sparse(git: &dyn Git, path: &Path, remote: &Environment) -> bool {
    git::run(
        git,
        path,
        &git::args(&[
            "config",
            "--bool",
            "--default",
            "false",
            "--get",
            "core.sparseCheckout",
        ]),
        remote,
    )
    .is_ok_and(|value| value.trim() == "true")
}

pub fn materialize(
    git: &dyn Git,
    path: &Path,
    remote: &Environment,
) -> Result<Manifest, ManifestError> {
    if sparse(git, path, remote) {
        match reduce(git, path, remote) {
            Reduction::Validated(manifest) => return Ok(manifest),
            Reduction::Rejected(error) => return Err(error),
            Reduction::Complete | Reduction::Unsupported => {
                drop(git::run(
                    git,
                    path,
                    &git::args(&["sparse-checkout", "disable"]),
                    remote,
                ));
            }
        }
    }
    Manifest::load(path)
}

impl Retrieval<'_> {
    fn choose(&self, staging: &Path) -> Result<Option<String>, String> {
        let checkout = Checkout::new(self.git, staging, self.environment);
        if let Some(reference) = self.reference {
            let resolved = checkout.resolve(reference).ok_or_else(|| {
                format!("the remote publishes no tag, branch or commit named {reference}")
            })?;
            checkout.set_pin(reference)?;
            checkout.move_to(&resolved.commit)?;
            return Ok(None);
        }
        let tip = checkout.head()?;
        match select(&checkout, &tip, self.running) {
            Selection::Tip => Ok(None),
            Selection::History {
                commit,
                version,
                tip,
                range,
            } => {
                checkout.move_to(&commit)?;
                Ok(Some(format!(
                    "Installed version {version}: {tip} requires tx {range}, which tx {} does not satisfy.",
                    self.running
                )))
            }
            Selection::Nothing { tip, range, reason } => {
                let reason = reason.map_or(String::new(), |reason| format!("; {reason}"));
                Err(format!(
                    "no version of this marketplace supports tx {}: {tip} requires tx {range}{reason}; add a specific version with <source>@<ref>",
                    self.running
                ))
            }
        }
    }

    fn git(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> Result<String, String> {
        git::run(self.git, directory, arguments, environment)
    }

    fn clone(
        &self,
        candidate: &str,
        reduced: bool,
        remote: &Environment,
        leftovers: &mut Vec<String>,
    ) -> Attempt {
        let staging = match describe(
            self.store.stage(),
            format_args!("cannot create a staging directory"),
        ) {
            Ok(staging) => staging,
            Err(message) => return Attempt::Rejected(Failure::new(message)),
        };
        let mut arguments = git::args(&["clone", "--quiet"]);
        if reduced {
            arguments.extend(git::args(&["--filter=blob:none", "--sparse"]));
        }
        arguments.extend([
            OsStr::new("--"),
            OsStr::new(candidate),
            staging.path().as_os_str(),
        ]);
        if let Err(message) = self.git(self.directory, &arguments, remote) {
            if reduced {
                leftovers.extend(discard(staging));
                return self.clone(candidate, false, remote, leftovers);
            }
            leftovers.extend(discard(staging));
            return Attempt::Failed(message);
        }
        let selected = match self.choose(staging.path()) {
            Ok(selected) => selected,
            Err(message) => {
                leftovers.extend(discard(staging));
                return Attempt::Rejected(Failure::new(message));
            }
        };
        if reduced {
            match reduce(self.git, staging.path(), remote) {
                Reduction::Validated(manifest) => {
                    return Attempt::Retrieved(manifest, staging, selected);
                }
                Reduction::Rejected(error) => {
                    leftovers.extend(discard(staging));
                    return rejected(&error);
                }
                Reduction::Unsupported => {
                    leftovers.extend(discard(staging));
                    return self.clone(candidate, false, remote, leftovers);
                }
                Reduction::Complete => {
                    if self
                        .git(
                            staging.path(),
                            &git::args(&["sparse-checkout", "disable"]),
                            remote,
                        )
                        .is_err()
                    {
                        leftovers.extend(discard(staging));
                        return self.clone(candidate, false, remote, leftovers);
                    }
                }
            }
        }
        match Manifest::load(staging.path()) {
            Ok(manifest) => Attempt::Retrieved(manifest, staging, selected),
            Err(error) => {
                leftovers.extend(discard(staging));
                rejected(&error)
            }
        }
    }

    pub fn retrieve(&self, source: &str) -> Result<Retrieved, Failure> {
        let mut attempts = vec![source.to_owned()];
        attempts.extend(derive_ssh(source));
        let remote = git::remote_environment(self.git, self.directory, self.environment);
        let reduced = !self.full
            && git::supports_reduced_retrieval(self.git, self.directory, self.environment);
        let mut failures = Vec::new();
        let mut leftovers = Vec::new();
        for candidate in &attempts {
            match self.clone(candidate, reduced, &remote, &mut leftovers) {
                Attempt::Retrieved(manifest, staging, selected) => {
                    return Ok(Retrieved {
                        staging,
                        manifest,
                        leftovers,
                        selected,
                    });
                }
                Attempt::Rejected(failure) => {
                    return Err(Failure {
                        leftovers,
                        ..failure
                    });
                }
                Attempt::Failed(message) => failures.push(message),
            }
        }
        if failures.len() == 1 {
            return Err(Failure {
                leftovers,
                ..Failure::new(failures.remove(0))
            });
        }
        let removals = redactions(source);
        let causes: Vec<String> = failures
            .iter()
            .map(|message| redact(message, &removals))
            .collect();
        Err(Failure {
            message: format!(
                "cloning {} failed: {}; the SSH retry {} failed too: {}",
                credential_free(source),
                causes[0],
                attempts[1],
                causes[1]
            ),
            causes,
            leftovers,
        })
    }
}
