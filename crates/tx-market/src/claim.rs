use std::{
    fmt,
    fs::{self, File, Metadata, TryLockError},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::{
    checkout::is_repository,
    store::{Installed, Kind},
};

#[derive(Debug)]
pub enum Refused {
    Lock(TryLockError),
    Replaced,
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lock(TryLockError::WouldBlock) => {
                formatter.write_str("it is being updated or removed by another tx; run it again")
            }
            Self::Lock(TryLockError::Error(error)) => {
                write!(formatter, "its .git directory cannot be locked: {error}")
            }
            Self::Replaced => {
                formatter.write_str("it was removed or installed again meanwhile; run it again")
            }
        }
    }
}

#[derive(Debug)]
pub struct Claim {
    git: File,
    path: PathBuf,
}

fn identity(metadata: io::Result<Metadata>) -> Option<(u64, u64)> {
    metadata
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

impl Claim {
    pub fn of(checkout: &Path) -> Result<Self, Refused> {
        let path = checkout.join(".git");
        match File::open(&path) {
            Ok(git) => Ok(Self { git, path }),
            Err(error) => Err(Refused::Lock(TryLockError::Error(error))),
        }
    }

    pub fn take(&self) -> Result<(), Refused> {
        self.git.try_lock().map_err(Refused::Lock)?;
        if identity(self.git.metadata()) == identity(fs::metadata(&self.path)) {
            Ok(())
        } else {
            Err(Refused::Replaced)
        }
    }

    #[must_use]
    pub fn lock(&self) -> &File {
        &self.git
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        drop(self.git.unlock());
    }
}

pub fn secure(installed: &Installed) -> Result<Option<Claim>, Refused> {
    let claim = if installed.kind == Kind::Checkout && is_repository(&installed.path) {
        let claim = Claim::of(&installed.path)?;
        claim.take()?;
        Some(claim)
    } else {
        None
    };
    if Kind::of(&installed.path) == installed.kind {
        Ok(claim)
    } else {
        Err(Refused::Replaced)
    }
}
