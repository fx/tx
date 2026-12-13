use std::path::{Component, Path, PathBuf};

use crate::{
    failure::{Cause, Failure, shortened},
    strip::Language,
};

const EARLIER_SCOPE: &str = "@fx/tx";
const RELATIVE_ONLY: &str =
    "a plugin imports only files of its own marketplace, by a relative path";
const MODULE_SHARE: u64 = 16;

pub(crate) fn refused(subject: &str, reason: &str) -> Failure {
    Failure::new(Cause::Load, format!("cannot load {subject}: {reason}"))
}

pub(crate) fn entry_subject(entry: &str) -> String {
    format!("the entry \"{}\"", shortened(entry))
}

pub(crate) fn import_subject(specifier: &str) -> String {
    format!("the import \"{}\"", shortened(specifier))
}

pub(crate) fn relative_import<'a>(
    base: &str,
    specifier: &'a str,
) -> Result<(PathBuf, &'a str), Failure> {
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
        return Err(refused(&import_subject(specifier), &reason));
    };
    let directory = Path::new(base).parent().unwrap_or(Path::new(""));
    Ok((directory.to_path_buf(), relative))
}

pub(crate) fn lexical(directory: &Path, relative: &str, subject: &str) -> Result<PathBuf, Failure> {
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
    Ok(lexical)
}

pub(crate) fn name_of(inside: &Path) -> String {
    inside
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn loadable(name: &str, subject: &str) -> Result<(), Failure> {
    if Language::of(name).is_none() {
        return Err(refused(
            subject,
            "only TypeScript and JavaScript modules (.ts, .mts, .js, .mjs) are loaded",
        ));
    }
    Ok(())
}

pub(crate) struct Budget {
    memory: u64,
    remaining: u64,
}

impl Budget {
    pub(crate) fn new(memory: usize) -> Self {
        let memory = u64::try_from(memory).unwrap_or(u64::MAX);
        Self {
            memory,
            remaining: memory,
        }
    }

    pub(crate) fn module(&self) -> u64 {
        self.memory / MODULE_SHARE
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn readable(&self) -> u64 {
        self.module().min(self.remaining)
    }

    pub(crate) fn admit(&mut self, name: &str, source: &str) -> Result<(), Failure> {
        let unreadable =
            |reason: String| Failure::new(Cause::Load, format!("cannot read {name}: {reason}"));
        let length = u64::try_from(source.len()).unwrap_or(u64::MAX);
        let module = self.module();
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
        Ok(())
    }
}
