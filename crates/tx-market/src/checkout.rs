use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    git::{self, Environment, Git},
    manifest::{Declaration, MANIFEST, Manifest, ManifestError},
    objects::{Lookup, Tree},
};

pub const PIN: &str = "tx.pin";
pub const TIP: &str = "refs/tx/tip";
const HELD: &str = "refs/tx/held/";
const KEPT: u64 = 7 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tag,
    Branch,
    Commit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub commit: String,
    pub kind: Kind,
    pub name: String,
}

pub struct Checkout<'a> {
    git: &'a dyn Git,
    path: &'a Path,
    environment: Environment,
    remote: Environment,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn is_hex(text: &str) -> bool {
    (4..=64).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte.to_ascii_lowercase()))
}

fn contents(found: Result<Lookup, String>, field: &str) -> Result<Vec<u8>, ManifestError> {
    found
        .map_err(|cause| ManifestError::Unread {
            problem: format!("{field}: cannot be read"),
            cause,
        })?
        .contents()
        .map_err(|problem| ManifestError::Path(format!("{field}: {problem}")))
}

#[must_use]
pub fn is_repository(path: &Path) -> bool {
    path.join(".git").exists()
}

fn moving(commit: &str) -> [&str; 5] {
    [
        "checkout",
        "--quiet",
        "--no-recurse-submodules",
        "--detach",
        commit,
    ]
}

impl<'a> Checkout<'a> {
    #[must_use]
    pub fn new(git: &'a dyn Git, path: &'a Path, environment: &Environment) -> Self {
        Self {
            git,
            path,
            environment: environment.clone(),
            remote: git::remote_environment(git, path, environment),
        }
    }

    #[must_use]
    pub fn offline(git: &'a dyn Git, path: &'a Path, environment: &Environment) -> Self {
        let environment = environment
            .clone()
            .with("GIT_DIR", path.join(".git"))
            .with("GIT_ALLOW_PROTOCOL", "")
            .with("GIT_NO_LAZY_FETCH", "1");
        Self {
            git,
            path,
            remote: environment.clone(),
            environment,
        }
    }

    fn tree<'b>(&'b self, commit: &'b str, environment: &'b Environment) -> Tree<'b> {
        Tree {
            git: self.git,
            directory: self.path,
            environment,
            commit,
        }
    }

    pub(crate) fn read(&self, commit: &str, path: &str) -> Result<Lookup, String> {
        self.tree(commit, &self.environment).look_up_within(path)
    }

    #[must_use]
    pub fn remote(&self) -> &Environment {
        &self.remote
    }

    fn local(&self, arguments: &[&str]) -> Result<String, String> {
        git::run(
            self.git,
            self.path,
            &git::args(arguments),
            &self.environment,
        )
    }

    fn network(&self, arguments: &[&OsStr]) -> Result<String, String> {
        git::run(self.git, self.path, arguments, &self.remote)
    }

    pub fn head(&self) -> Result<String, String> {
        self.commit("HEAD")
            .ok_or_else(|| format!("{} holds no commit", self.path.display()))
    }

    fn commit(&self, name: &str) -> Option<String> {
        self.local(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ])
        .ok()
        .map(|commit| commit.trim().to_owned())
    }

    pub fn label(&self, commit: &str) -> Result<String, String> {
        self.local(&["describe", "--tags", "--always", commit])
            .map(|label| label.trim().to_owned())
    }

    pub fn pin(&self) -> Result<Option<String>, String> {
        let pin = self.local(&["config", "--default", "", "--get", PIN])?;
        let pin = pin.trim();
        Ok((!pin.is_empty()).then(|| pin.to_owned()))
    }

    pub fn set_pin(&self, reference: &str) -> Result<(), String> {
        self.local(&["config", PIN, reference]).map(drop)
    }

    pub fn clear_pin(&self) -> Result<bool, String> {
        if self.pin()?.is_none() {
            return Ok(false);
        }
        self.local(&["config", "--unset-all", PIN]).map(|_| true)
    }

    pub fn fetch(&self) -> Result<(), String> {
        let tip = format!("+HEAD:{TIP}");
        self.network(&git::args(&[
            "fetch",
            "--quiet",
            "--no-recurse-submodules",
            "--prune",
            "origin",
            "+refs/heads/*:refs/remotes/origin/*",
            "+refs/tags/*:refs/tags/*",
            &tip,
        ]))
        .map(drop)
    }

    #[must_use]
    pub fn tip(&self) -> Option<String> {
        self.commit(TIP)
    }

    #[must_use]
    pub fn resolve(&self, reference: &str) -> Option<Resolved> {
        let mut names = vec![reference.to_owned()];
        if reference.starts_with(|first: char| first.is_ascii_digit()) {
            names.push(format!("v{reference}"));
        }
        names.iter().find_map(|name| self.resolve_exactly(name))
    }

    fn resolve_exactly(&self, name: &str) -> Option<Resolved> {
        let found = |kind: Kind, commit: String| Resolved {
            commit,
            kind,
            name: name.to_owned(),
        };
        if let Some(commit) = self.commit(&format!("refs/tags/{name}")) {
            return Some(found(Kind::Tag, commit));
        }
        if let Some(commit) = self.commit(&format!("refs/remotes/origin/{name}")) {
            return Some(found(Kind::Branch, commit));
        }
        if !is_hex(name) {
            return None;
        }
        self.commit(name)
            .or_else(|| self.fetched(name))
            .filter(|commit| commit.starts_with(&name.to_ascii_lowercase()))
            .map(|commit| found(Kind::Commit, commit))
    }

    fn fetched(&self, name: &str) -> Option<String> {
        if !matches!(name.len(), 40 | 64) || self.fetch_commit(name).is_err() {
            return None;
        }
        self.commit(name)
    }

    pub fn tags(&self) -> Result<Vec<String>, String> {
        Ok(self
            .local(&["tag", "--list"])?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    pub fn manifest_at(&self, commit: &str) -> Result<Manifest, ManifestError> {
        Manifest::parse(&self.manifest_text(commit)?)
    }

    pub fn declaration_at(&self, commit: &str) -> Result<Declaration, ManifestError> {
        Declaration::parse(&self.manifest_text(commit)?)
    }

    fn manifest_text(&self, commit: &str) -> Result<Vec<u8>, ManifestError> {
        match self.look_up(commit, MANIFEST) {
            Ok(Lookup::Absent) => Err(ManifestError::Missing),
            found => contents(found, MANIFEST),
        }
    }

    fn look_up(&self, commit: &str, path: &str) -> Result<Lookup, String> {
        self.tree(commit, &self.remote).look_up(path)
    }

    pub(crate) fn check_file(
        &self,
        commit: &str,
        path: &str,
        field: &str,
    ) -> Result<(), ManifestError> {
        contents(self.look_up(commit, path), field).map(drop)
    }

    pub(crate) fn regular_files(
        &self,
        commit: &str,
        paths: &[&str],
    ) -> Result<BTreeSet<String>, String> {
        let mut arguments = vec!["ls-tree", "-z", commit, "--"];
        arguments.extend(paths);
        Ok(self
            .local(&arguments)?
            .split('\0')
            .filter(|entry| entry.starts_with("100"))
            .filter_map(|entry| entry.split_once('\t'))
            .map(|(_, path)| path.to_owned())
            .collect())
    }

    pub fn hold(&self, commit: &str) -> Result<(), String> {
        let name = format!("{HELD}{}-{commit}", now());
        self.local(&["update-ref", &name, commit]).map(drop)
    }

    fn held(&self) -> Result<Vec<(u64, String)>, String> {
        let held = self.local(&["for-each-ref", "--format=%(refname)", HELD])?;
        Ok(held
            .lines()
            .filter_map(|name| {
                let (time, commit) = name.strip_prefix(HELD)?.split_once('-')?;
                Some((time.parse().ok()?, commit.to_owned()))
            })
            .collect())
    }

    #[must_use]
    pub fn keeps(&self, commit: &str) -> bool {
        self.held()
            .is_ok_and(|held| held.iter().any(|(_, held)| held == commit))
    }

    pub fn expire(&self) -> Result<(), String> {
        let now = now();
        let mut outcome = Ok(());
        for (time, commit) in self.held()? {
            if now.saturating_sub(time) >= KEPT {
                let name = format!("{HELD}{time}-{commit}");
                outcome = outcome.and(self.local(&["update-ref", "-d", &name]).map(drop));
            }
        }
        outcome
    }

    #[must_use]
    pub fn contains(&self, commit: &str) -> bool {
        self.commit(commit).is_some()
    }

    pub fn fetch_commit(&self, commit: &str) -> Result<(), String> {
        self.network(&git::args(&[
            "fetch",
            "--quiet",
            "--no-recurse-submodules",
            "origin",
            commit,
        ]))
        .map(drop)
    }

    #[must_use]
    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> bool {
        self.local(&["merge-base", "--is-ancestor", ancestor, descendant])
            .is_ok()
    }

    pub fn modified(&self) -> Result<Vec<String>, String> {
        let mut modified: BTreeSet<String> = self
            .local(&[
                "status",
                "--porcelain=v1",
                "-z",
                "--no-renames",
                "--untracked-files=no",
                "--ignore-submodules=all",
            ])?
            .split('\0')
            .filter_map(|entry| entry.get(3..))
            .map(str::to_owned)
            .collect();
        let staged = self.local(&[
            "diff-index",
            "--cached",
            "--name-only",
            "-z",
            "--ignore-submodules=none",
            "HEAD",
        ])?;
        modified.extend(staged.split('\0').map(str::to_owned));
        modified.remove("");
        Ok(modified.into_iter().collect())
    }

    pub fn in_the_way(&self, target: &str) -> Result<Vec<String>, String> {
        let untracked = self.local(&["ls-files", "--others", "-z"])?;
        let tracked = self.local(&["ls-tree", "-r", "-z", target])?;
        let tracked: BTreeMap<&str, bool> = tracked
            .split('\0')
            .filter_map(|entry| entry.split_once('\t'))
            .map(|(described, path)| (path, described.starts_with("160000 ")))
            .collect();
        Ok(untracked
            .split('\0')
            .filter(|entry| !entry.is_empty())
            .filter(|entry| {
                let path = entry.trim_end_matches('/');
                let below = format!("{path}/");
                tracked
                    .get(path)
                    .is_some_and(|module| !module || path == *entry)
                    || tracked
                        .range(below.as_str()..)
                        .next()
                        .is_some_and(|(next, _)| next.starts_with(&below))
                    || Path::new(path)
                        .ancestors()
                        .skip(1)
                        .filter_map(Path::to_str)
                        .any(|ancestor| tracked.contains_key(ancestor))
            })
            .map(str::to_owned)
            .collect())
    }

    #[must_use]
    pub fn index_is_locked(&self) -> bool {
        self.path.join(".git/index.lock").exists()
    }

    pub fn move_to(&self, commit: &str) -> Result<(), String> {
        self.network(&git::args(&moving(commit))).map(drop)
    }

    pub fn carry_to(&self, commit: &str, lock: &File) -> Result<(), String> {
        let arguments = moving(commit);
        git::printed(
            self.git
                .carry(self.path, &git::args(&arguments), &self.remote, lock),
        )
        .map(drop)
    }
}
