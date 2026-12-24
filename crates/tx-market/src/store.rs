use std::{
    fs, io,
    io::{ErrorKind, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use rustix::fs::{CWD, RenameFlags, renameat_with};
use tempfile::TempDir;

use crate::{approval::Record, describe, git::Environment, name::is_name};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Checkout,
    Reference(PathBuf),
    Unrecognised,
}

impl Kind {
    #[must_use]
    pub fn of(path: &Path) -> Self {
        match fs::read_link(path) {
            Ok(target) => Self::Reference(target),
            Err(_) if path.is_dir() => Self::Checkout,
            Err(_) => Self::Unrecognised,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}

fn absolute(environment: &Environment, key: &str) -> Option<PathBuf> {
    environment
        .get(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

impl Store {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn locate(environment: &Environment) -> Result<Self, String> {
        let data = absolute(environment, "XDG_DATA_HOME")
            .or_else(|| absolute(environment, "HOME").map(|home| home.join(".local/share")))
            .ok_or_else(|| {
                "cannot locate the data directory: neither XDG_DATA_HOME nor HOME is an absolute path"
                    .to_owned()
            })?;
        Ok(Self::new(data.join("tx")))
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn marketplaces(&self) -> PathBuf {
        self.root.join("marketplaces")
    }

    #[must_use]
    pub fn document(&self) -> PathBuf {
        self.root.join("config.json")
    }

    #[must_use]
    pub fn path(&self, name: &str) -> PathBuf {
        self.marketplaces().join(name)
    }

    #[must_use]
    pub fn storage(&self) -> PathBuf {
        self.root.join("storage")
    }

    #[must_use]
    pub fn removed(&self) -> PathBuf {
        self.root.join("removed")
    }

    #[must_use]
    pub fn approvals(&self) -> PathBuf {
        self.root.join("approvals")
    }

    fn approval(&self, name: &str) -> PathBuf {
        self.approvals().join(format!("{name}.json"))
    }

    pub fn approved(&self, name: &str) -> Result<Record, String> {
        let path = self.approval(name);
        let text = match fs::read(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Record::default()),
            read => describe(read, format_args!("cannot read {}", path.display()))?,
        };
        Record::parse(&text)
            .map_err(|problem| format!("{} is not an approval record: {problem}", path.display()))
    }

    pub fn approve(&self, name: &str, record: &Record) -> Result<(), String> {
        let directory = self.approvals();
        let path = self.approval(name);
        let written = fs::create_dir_all(&directory)
            .and_then(|()| tempfile::NamedTempFile::new_in(&directory))
            .and_then(|mut file| {
                file.write_all(record.to_text().as_bytes())?;
                file.as_file().sync_all()?;
                file.persist(&path)
                    .map(drop)
                    .map_err(|failure| failure.error)
            });
        describe(
            written,
            format_args!("cannot record the approval in {}", path.display()),
        )
    }

    pub fn forget_approvals(&self, name: &str) -> Result<(), String> {
        let path = self.approval(name);
        match fs::remove_file(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            removed => describe(
                removed,
                format_args!(
                    "cannot delete the approvals of marketplace {name} in {}",
                    path.display()
                ),
            ),
        }
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        fs::symlink_metadata(self.path(name)).is_ok()
    }

    pub fn installed(&self) -> io::Result<Vec<Installed>> {
        let entries = match fs::read_dir(self.marketplaces()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut installed = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Some(name) = entry
                .file_name()
                .to_str()
                .filter(|name| is_name(name))
                .map(str::to_owned)
            else {
                continue;
            };
            let path = entry.path();
            let kind = Kind::of(&path);
            installed.push(Installed { name, path, kind });
        }
        installed.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(installed)
    }

    pub fn stage(&self) -> io::Result<TempDir> {
        let parent = self.marketplaces();
        fs::create_dir_all(&parent)?;
        tempfile::Builder::new()
            .prefix(".staging-")
            .tempdir_in(parent)
    }

    pub fn publish(&self, staging: TempDir, name: &str) -> Result<(), (Published, TempDir)> {
        let target = self.path(name);
        let renamed = renameat_with(CWD, staging.path(), CWD, &target, RenameFlags::NOREPLACE);
        match Published::check(renamed.map_err(io::Error::from), name) {
            Ok(()) => {
                let _published = staging.keep();
                Ok(())
            }
            Err(failure) => Err((failure, staging)),
        }
    }

    pub fn reference(&self, target: &Path, name: &str) -> Result<(), Published> {
        let parent = self.marketplaces();
        describe(
            fs::create_dir_all(&parent),
            format_args!("cannot create {}", parent.display()),
        )
        .map_err(Published::Failed)?;
        Published::check(symlink(target, self.path(name)), name)
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        let path = self.path(name);
        let removed = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && is_name(name) => fs::remove_dir_all(&path),
            Ok(_) if is_name(name) => fs::remove_file(&path),
            Ok(_) => return Err(format!("marketplace {name} is not installed")),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(format!("marketplace {name} is not installed"));
            }
            Err(error) => Err(error),
        };
        describe(removed, format_args!("cannot remove marketplace {name}"))
    }
}

#[must_use]
pub fn discard(staging: TempDir) -> Option<String> {
    let path = staging.path().display().to_string();
    staging
        .close()
        .err()
        .map(|error| format!("the staging directory {path} could not be removed: {error}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Published {
    Exists(String),
    Failed(String),
}

impl From<Published> for String {
    fn from(failure: Published) -> Self {
        match failure {
            Published::Exists(name) => format!("marketplace {name} is already installed"),
            Published::Failed(message) => message,
        }
    }
}

impl Published {
    fn check(result: io::Result<()>, name: &str) -> Result<(), Self> {
        match result {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                Err(Self::Exists(name.to_owned()))
            }
            result => describe(result, format_args!("cannot publish marketplace {name}"))
                .map_err(Self::Failed),
        }
    }
}
