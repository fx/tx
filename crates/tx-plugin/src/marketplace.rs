use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use crate::{
    failure::{Cause, Failure},
    module::{self, Budget, refused},
};

const NOT_REGULAR: &str = "it is not a regular file";

pub struct Marketplace {
    root: PathBuf,
    budget: Budget,
}

fn regular(metadata: io::Result<Metadata>) -> io::Result<()> {
    if metadata?.is_file() {
        Ok(())
    } else {
        Err(io::Error::other(NOT_REGULAR))
    }
}

impl Marketplace {
    pub fn open(root: &Path, memory: usize) -> Result<Self, Failure> {
        let root = root.canonicalize().map_err(|error| {
            Failure::new(
                Cause::Load,
                format!("cannot open the marketplace {}: {error}", root.display()),
            )
        })?;
        Ok(Self {
            root,
            budget: Budget::new(memory),
        })
    }

    pub fn entry(&self, entry: &str) -> Result<String, Failure> {
        self.locate(Path::new(""), entry, &module::entry_subject(entry))
    }

    pub fn resolve(&self, base: &str, specifier: &str) -> Result<String, Failure> {
        let (directory, relative) = module::relative_import(base, specifier)?;
        self.locate(&directory, relative, &module::import_subject(specifier))
    }

    fn locate(&self, directory: &Path, relative: &str, subject: &str) -> Result<String, Failure> {
        let lexical = module::lexical(directory, relative, subject)?;
        let canonical = self.root.join(&lexical).canonicalize().map_err(|error| {
            refused(
                subject,
                &format!("no such file in the marketplace ({error})"),
            )
        })?;
        let Ok(inside) = canonical.strip_prefix(&self.root) else {
            return Err(refused(
                subject,
                "it leaves the marketplace through a symbolic link",
            ));
        };
        let name = module::name_of(inside);
        module::loadable(&name, subject)?;
        regular(fs::metadata(&canonical)).map_err(|error| refused(subject, &error.to_string()))?;
        Ok(name)
    }

    fn open_regular(&self, name: &str) -> io::Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(self.root.join(name))?;
        regular(file.metadata())?;
        Ok(file)
    }

    pub fn read(&mut self, name: &str) -> Result<String, Failure> {
        let limit = self.budget.readable();
        let mut source = String::new();
        self.open_regular(name)
            .and_then(|file| {
                file.take(limit.saturating_add(1))
                    .read_to_string(&mut source)
            })
            .map_err(|error| Failure::new(Cause::Load, format!("cannot read {name}: {error}")))?;
        self.budget
            .admit(name, u64::try_from(source.len()).unwrap_or(u64::MAX))?;
        Ok(source)
    }
}
