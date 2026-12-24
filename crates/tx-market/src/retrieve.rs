use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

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

fn directories(manifest: &Manifest) -> BTreeSet<PathBuf> {
    manifest
        .plugins
        .iter()
        .flat_map(crate::manifest::Plugin::directories)
        .filter(|directory| !directory.as_os_str().is_empty())
        .collect()
}

fn widen(
    git: &dyn Git,
    path: &Path,
    remote: &Environment,
    directories: &BTreeSet<PathBuf>,
) -> Result<(), String> {
    if directories.is_empty() {
        return Ok(());
    }
    let mut arguments = git::args(&["sparse-checkout", "add", "--"]);
    arguments.extend(directories.iter().map(|directory| directory.as_os_str()));
    git::run(git, path, &arguments, remote).map(drop)
}

fn complete(git: &dyn Git, path: &Path, remote: &Environment) -> Result<(), String> {
    git::run(
        git,
        path,
        &git::args(&["sparse-checkout", "disable"]),
        remote,
    )
    .map(drop)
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
        Err(ManifestError::Path(_) | ManifestError::Unread { .. }) => return Reduction::Complete,
        Err(error) => return Reduction::Rejected(error),
    };
    if widen(git, staging, remote, &directories(&manifest)).is_err() {
        return Reduction::Unsupported;
    }
    match manifest.check_files(staging) {
        Ok(()) => Reduction::Validated(manifest),
        Err(_) => Reduction::Complete,
    }
}

fn flag(git: &dyn Git, path: &Path, remote: &Environment, key: &str) -> bool {
    git::run(
        git,
        path,
        &git::args(&["config", "--bool", "--default", "false", "--get", key]),
        remote,
    )
    .is_ok_and(|value| value.trim() == "true")
}

fn plain(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.contains(&"..") || matches!(parts.last(), Some(&("" | "."))) {
        return None;
    }
    let named: Vec<&str> = parts
        .into_iter()
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    Some(named.join("/"))
}

fn has_pattern(directory: &Path) -> bool {
    directory
        .to_str()
        .is_some_and(|name| !name.contains('\n') && name.trim() == name)
}

pub struct Target<'a> {
    checkout: &'a Checkout<'a>,
    commit: &'a str,
    pub manifest: Manifest,
    directories: Option<BTreeSet<PathBuf>>,
}

impl<'a> Target<'a> {
    pub fn validate(checkout: &'a Checkout<'a>, commit: &'a str) -> Result<Self, ManifestError> {
        let manifest = checkout.manifest_at(commit)?;
        let files = manifest.files();
        let named: Vec<String> = files.iter().filter_map(|(_, path)| plain(path)).collect();
        let mut paths = vec![MANIFEST];
        paths.extend(named.iter().map(String::as_str));
        let regular = checkout.regular_files(commit, &paths).unwrap_or_default();
        let mut reducible = regular.contains(MANIFEST);
        for (field, path) in files {
            if !plain(path).is_some_and(|path| regular.contains(&path)) {
                checkout.check_file(commit, path, &field)?;
                reducible = false;
            }
        }
        let directories = Some(directories(&manifest))
            .filter(|named| reducible && named.iter().all(|directory| has_pattern(directory)));
        Ok(Self {
            checkout,
            commit,
            manifest,
            directories,
        })
    }

    pub fn bring(&self, git: &dyn Git, store: &Store, path: &Path) -> Result<(), String> {
        let remote = self.checkout.remote();
        if flag(git, path, remote, "core.sparseCheckout") {
            if let Some(directories) = &self.directories
                && widen(git, path, remote, directories).is_ok()
                && self.rehearse(git, store, path).is_ok()
            {
                return Ok(());
            }
            complete(git, path, remote)?;
        }
        self.rehearse(git, store, path)
    }

    fn rehearse(&self, git: &dyn Git, store: &Store, path: &Path) -> Result<(), String> {
        let remote = self.checkout.remote();
        if !flag(git, path, remote, "remote.origin.promisor") {
            return Ok(());
        }
        let context = format_args!("cannot create a staging directory");
        let staging = describe(store.stage(), context)?;
        let tree = staging.path().join("tree");
        describe(fs::create_dir(&tree), context)?;
        let environment = remote
            .clone()
            .with("GIT_INDEX_FILE", staging.path().join("index"))
            .with("GIT_WORK_TREE", tree);
        git::run(
            git,
            path,
            &git::args(&[
                "read-tree",
                "--reset",
                "--no-recurse-submodules",
                "-u",
                self.commit,
            ]),
            &environment,
        )
        .map(drop)
    }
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
                    if complete(self.git, staging.path(), remote).is_err() {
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
