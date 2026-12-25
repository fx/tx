use std::ffi::OsStr;

use crate::{
    manifest::{Manifest, Requirement},
    version::Version,
};

pub const OVERRIDE: &str = "TX_IGNORE_COMPATIBILITY";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compatibility {
    Compatible,
    Refused(String),
    Overridden(String),
}

#[must_use]
pub fn unsatisfied<'a>(manifest: &'a Manifest, running: &str) -> Option<&'a str> {
    excluding(manifest.tx.as_ref(), running)
}

pub(crate) fn excluding<'a>(
    requirement: Option<&'a Requirement>,
    running: &str,
) -> Option<&'a str> {
    let requirement = requirement?;
    let satisfied =
        Version::parse(running).is_some_and(|version| requirement.range.matches(&version));
    (!satisfied).then_some(requirement.text.as_str())
}

#[must_use]
pub fn deployed(name: &str, manifest: &Manifest, running: &str) -> Compatibility {
    unsatisfied(manifest, running).map_or(Compatibility::Compatible, |range| {
        Compatibility::Refused(format!(
            "marketplace {name} requires tx {range}, but this is tx {running}; the deployment must offer a version of it that supports this tx"
        ))
    })
}

#[must_use]
pub fn check(
    name: &str,
    manifest: &Manifest,
    cloned: bool,
    running: &str,
    ignore: Option<&OsStr>,
) -> Compatibility {
    let Some(range) = unsatisfied(manifest, running) else {
        return Compatibility::Compatible;
    };
    if ignore == Some(OsStr::new("1")) {
        return Compatibility::Overridden(format!(
            "loading marketplace {name}, which requires tx {range}, under tx {running} because {OVERRIDE}=1"
        ));
    }
    let remedies = if cloned {
        format!(
            "run `tx update` for a tx it supports, pin a compatible version with `tx marketplace pin {name} <ref>`, or set {OVERRIDE}=1 to load it anyway"
        )
    } else {
        format!("set {OVERRIDE}=1 to load it anyway")
    };
    Compatibility::Refused(format!(
        "marketplace {name} requires tx {range}, but this is tx {running}; {remedies}"
    ))
}
