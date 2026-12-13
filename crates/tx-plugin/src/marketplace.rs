use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
};

use crate::{
    failure::{Cause, Failure, shortened},
    strip::Language,
};

const EARLIER_SCOPE: &str = "@fx/tx";
const RELATIVE_ONLY: &str =
    "a plugin imports only files of its own marketplace, by a relative path";
const NOT_REGULAR: &str = "it is not a regular file";
const MODULE_SHARE: u64 = 16;

pub struct Marketplace {
    root: PathBuf,
    memory: u64,
    remaining: u64,
}

fn regular(metadata: io::Result<Metadata>) -> io::Result<()> {
    if metadata?.is_file() {
        Ok(())
    } else {
        Err(io::Error::other(NOT_REGULAR))
    }
}

fn refused(subject: &str, reason: &str) -> Failure {
    Failure::new(Cause::Load, format!("cannot load {subject}: {reason}"))
}

impl Marketplace {
    pub fn open(root: &Path, memory: usize) -> Result<Self, Failure> {
        let root = root.canonicalize().map_err(|error| {
            Failure::new(
                Cause::Load,
                format!("cannot open the marketplace {}: {error}", root.display()),
            )
        })?;
        let memory = u64::try_from(memory).unwrap_or(u64::MAX);
        Ok(Self {
            root,
            memory,
            remaining: memory,
        })
    }

    pub fn entry(&self, entry: &str) -> Result<String, Failure> {
        self.locate(
            Path::new(""),
            entry,
            &format!("the entry \"{}\"", shortened(entry)),
        )
    }

    pub fn resolve(&self, base: &str, specifier: &str) -> Result<String, Failure> {
        let subject = format!("the import \"{}\"", shortened(specifier));
        let Some(relative) = specifier
            .strip_prefix("./")
            .or_else(|| specifier.starts_with("../").then_some(specifier))
        else {
            let earlier = specifier == EARLIER_SCOPE || specifier.starts_with("@fx/tx/");
            let reason = if earlier {
                format!(
                    "{RELATIVE_ONLY}; {EARLIER_SCOPE} held the plugin contracts of an earlier major version of tx, so this plugin targets an earlier major version"
                )
            } else {
                RELATIVE_ONLY.to_owned()
            };
            return Err(refused(&subject, &reason));
        };
        let directory = Path::new(base).parent().unwrap_or(Path::new(""));
        self.locate(directory, relative, &subject)
    }

    fn locate(&self, directory: &Path, relative: &str, subject: &str) -> Result<String, Failure> {
        let mut lexical = directory.to_path_buf();
        for component in Path::new(relative).components() {
            match component {
                Component::Normal(part) => lexical.push(part),
                Component::CurDir => {}
                Component::ParentDir if lexical.pop() => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(refused(subject, "it leaves the marketplace"));
                }
            }
        }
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
        let name = inside
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if Language::of(&name).is_none() {
            return Err(refused(
                subject,
                "only TypeScript and JavaScript modules (.ts, .mts, .js, .mjs) are loaded",
            ));
        }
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
        let unreadable =
            |reason: String| Failure::new(Cause::Load, format!("cannot read {name}: {reason}"));
        let module = self.memory / MODULE_SHARE;
        let limit = module.min(self.remaining);
        let mut source = String::new();
        self.open_regular(name)
            .and_then(|file| {
                file.take(limit.saturating_add(1))
                    .read_to_string(&mut source)
            })
            .map_err(|error| unreadable(error.to_string()))?;
        let length = u64::try_from(source.len()).unwrap_or(u64::MAX);
        if length > module {
            return Err(unreadable(format!(
                "a module is at most {module} bytes, a sixteenth of the memory bound"
            )));
        }
        if length > self.remaining {
            return Err(unreadable(format!(
                "the modules of one plugin are at most {} bytes together, the memory bound",
                self.memory
            )));
        }
        self.remaining -= length;
        Ok(source)
    }
}
