use std::{collections::BTreeSet, ffi::OsStr, fs, path::Path};

use tempfile::TempDir;

use crate::{
    describe,
    git::{self, Environment, Git},
    manifest::{MANIFEST, Manifest, ManifestError},
    source::{credential_free, derive_ssh, redact, redactions},
    store::Store,
};

#[derive(Debug)]
pub struct Retrieved {
    pub staging: TempDir,
    pub manifest: Manifest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub causes: Vec<String>,
}

impl Failure {
    fn new(message: String) -> Self {
        Self {
            message,
            causes: Vec::new(),
        }
    }
}

enum Attempt {
    Retrieved(Manifest),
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

fn empty(directory: &Path) -> Result<(), String> {
    let entries = describe(
        fs::read_dir(directory),
        format_args!("cannot read the staging directory {}", directory.display()),
    )?;
    for entry in entries {
        let path = describe(
            entry,
            format_args!("cannot read the staging directory {}", directory.display()),
        )?
        .path();
        let removed = if is_real_directory(&path) {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        describe(
            removed,
            format_args!("cannot empty {}", directory.display()),
        )?;
    }
    Ok(())
}

fn is_real_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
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
        staging: &Path,
    ) -> Result<Attempt, String> {
        empty(staging)?;
        let mut arguments = git::args(&["clone", "--quiet"]);
        if reduced {
            arguments.extend(git::args(&["--filter=blob:none", "--sparse"]));
        }
        arguments.extend([OsStr::new("--"), OsStr::new(candidate), staging.as_os_str()]);
        if let Err(message) = self.git(self.directory, &arguments, remote) {
            if reduced {
                return self.clone(candidate, false, remote, staging);
            }
            return Ok(Attempt::Failed(message));
        }
        if reduced {
            match self.reduce(staging, remote) {
                Reduction::Validated(manifest) => return Ok(Attempt::Retrieved(manifest)),
                Reduction::Rejected(error) => return Ok(rejected(&error)),
                Reduction::Unsupported => return self.clone(candidate, false, remote, staging),
                Reduction::Complete => {
                    if self
                        .git(staging, &git::args(&["sparse-checkout", "disable"]), remote)
                        .is_err()
                    {
                        return self.clone(candidate, false, remote, staging);
                    }
                }
            }
        }
        Ok(match Manifest::load(staging) {
            Ok(manifest) => Attempt::Retrieved(manifest),
            Err(error) => rejected(&error),
        })
    }

    pub fn retrieve(&self, source: &str) -> Result<Retrieved, Failure> {
        let mut attempts = vec![source.to_owned()];
        attempts.extend(derive_ssh(source));
        let remote = git::remote_environment(self.git, self.directory, self.environment);
        let reduced = !self.full
            && git::supports_reduced_retrieval(self.git, self.directory, self.environment);
        let staging = describe(
            self.store.stage(),
            format_args!("cannot create a staging directory"),
        )
        .map_err(Failure::new)?;
        let mut failures = Vec::new();
        for candidate in &attempts {
            match self
                .clone(candidate, reduced, &remote, staging.path())
                .map_err(Failure::new)?
            {
                Attempt::Retrieved(manifest) => return Ok(Retrieved { staging, manifest }),
                Attempt::Rejected(failure) => return Err(failure),
                Attempt::Failed(message) => failures.push(message),
            }
        }
        if failures.len() == 1 {
            return Err(Failure::new(failures.remove(0)));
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
        })
    }
}
