use std::{collections::BTreeSet, ffi::OsStr, path::Path};

use tempfile::TempDir;

use crate::{
    describe,
    git::{self, Environment, Git},
    manifest::{MANIFEST, Manifest, ManifestError},
    source::{credential_free, derive_ssh, redact, redactions},
    store::{Store, discard},
};

#[derive(Debug)]
pub struct Retrieved {
    pub staging: TempDir,
    pub manifest: Manifest,
    pub leftovers: Vec<String>,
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
    Retrieved(Manifest, TempDir),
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
}

fn rejected(error: &ManifestError) -> Attempt {
    Attempt::Rejected(Failure::new(error.to_string()))
}

impl Retrieval<'_> {
    fn git(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> Result<String, String> {
        git::run(self.git, directory, arguments, environment)
    }

    fn manifest_in_tree(&self, staging: &Path, remote: &Environment) -> Result<bool, String> {
        let listing = self.git(
            staging,
            &git::args(&["ls-tree", "-z", "HEAD", "--", ".tx", MANIFEST]),
            remote,
        )?;
        Ok(listing.split('\0').any(|entry| {
            let (description, path) = entry.split_once('\t').unwrap_or_default();
            path == MANIFEST || (path == ".tx" && description.starts_with("120000 "))
        }))
    }

    fn reduce(&self, staging: &Path, remote: &Environment) -> Reduction {
        if self
            .git(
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
                return match self.manifest_in_tree(staging, remote) {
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
            .map(crate::manifest::Plugin::directory)
            .filter(|directory| !directory.as_os_str().is_empty())
            .collect();
        if !directories.is_empty() {
            let mut arguments = git::args(&["sparse-checkout", "add", "--"]);
            arguments.extend(directories.iter().map(|directory| directory.as_os_str()));
            if self.git(staging, &arguments, remote).is_err() {
                return Reduction::Unsupported;
            }
        }
        match manifest.check_entries(staging) {
            Ok(()) => Reduction::Validated(manifest),
            Err(_) => Reduction::Complete,
        }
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
        if reduced {
            match self.reduce(staging.path(), remote) {
                Reduction::Validated(manifest) => return Attempt::Retrieved(manifest, staging),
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
            Ok(manifest) => Attempt::Retrieved(manifest, staging),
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
                Attempt::Retrieved(manifest, staging) => {
                    return Ok(Retrieved {
                        staging,
                        manifest,
                        leftovers,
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
