use std::{
    fmt,
    fs::{self, File, Metadata, TryLockError},
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::fs::{Mode, OFlags};

use crate::store::Kind;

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
    checkout: PathBuf,
}

fn identity(metadata: io::Result<Metadata>) -> Option<(u64, u64)> {
    metadata
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

impl Claim {
    pub fn of(checkout: &Path) -> Result<Self, Refused> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        match rustix::fs::open(checkout.join(".git"), flags, Mode::empty()) {
            Ok(git) => Ok(Self {
                git: File::from(git),
                checkout: checkout.to_owned(),
            }),
            Err(error) => Err(Refused::Lock(TryLockError::Error(error.into()))),
        }
    }

    pub fn check(&self) -> Result<(), Refused> {
        let installed = identity(fs::metadata(self.checkout.join(".git")));
        if Kind::of(&self.checkout) == Kind::Checkout && identity(self.git.metadata()) == installed
        {
            Ok(())
        } else {
            Err(Refused::Replaced)
        }
    }

    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        identity(self.git.metadata()) == identity(other.git.metadata())
    }

    pub fn again(&self) -> Result<Self, Refused> {
        let own = Self::of(&self.checkout);
        self.check()?;
        own.and_then(|own| self.same(&own).then_some(own).ok_or(Refused::Replaced))
    }

    pub fn take(&self) -> Result<(), Refused> {
        self.git.try_lock().map_err(Refused::Lock)?;
        self.check()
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

#[derive(Debug)]
pub struct Entry {
    path: PathBuf,
    kind: Kind,
    opened: File,
}

impl Entry {
    pub fn look(path: PathBuf) -> io::Result<Self> {
        let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let opened = File::from(rustix::fs::open(&path, flags, Mode::empty())?);
        Ok(Self {
            kind: Kind::of(&path),
            path,
            opened,
        })
    }

    pub fn secure(&self) -> Result<Option<Claim>, Refused> {
        let mut secured = None;
        if self.kind == Kind::Checkout {
            match Claim::of(&self.path) {
                Ok(claim) => {
                    claim.take()?;
                    secured = Some(claim);
                }
                Err(Refused::Lock(TryLockError::Error(error)))
                    if error.kind() == ErrorKind::NotFound => {}
                Err(refused) => return Err(refused),
            }
        }
        if identity(self.opened.metadata()) == identity(fs::symlink_metadata(&self.path)) {
            Ok(secured)
        } else {
            Err(Refused::Replaced)
        }
    }
}
