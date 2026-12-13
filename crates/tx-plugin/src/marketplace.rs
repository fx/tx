use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use crate::{
    failure::{Cause, Failure},
    strip::Language,
};

const EARLIER_SCOPE: &str = "@fx/tx";
const RELATIVE_ONLY: &str =
    "a plugin imports only files of its own marketplace, by a relative path";

pub struct Marketplace {
    root: PathBuf,
}

fn refused(subject: &str, reason: &str) -> Failure {
    Failure::new(Cause::Load, format!("cannot load {subject}: {reason}"))
}

impl Marketplace {
    pub fn open(root: &Path) -> Result<Self, Failure> {
        let root = root.canonicalize().map_err(|error| {
            Failure::new(
                Cause::Load,
                format!("cannot open the marketplace {}: {error}", root.display()),
            )
        })?;
        Ok(Self { root })
    }

    pub fn entry(&self, entry: &str) -> Result<String, Failure> {
        self.locate(Path::new(""), entry, &format!("the entry \"{entry}\""))
    }

    pub fn resolve(&self, base: &str, specifier: &str) -> Result<String, Failure> {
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
            return Err(refused(&format!("the import \"{specifier}\""), &reason));
        };
        let directory = Path::new(base).parent().unwrap_or(Path::new(""));
        self.locate(directory, relative, &format!("the import \"{specifier}\""))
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
        Ok(name)
    }

    pub fn read(&self, name: &str) -> Result<String, Failure> {
        fs::read_to_string(self.root.join(name))
            .map_err(|error| Failure::new(Cause::Load, format!("cannot read {name}: {error}")))
    }
}
