use std::ffi::OsStr;

use crate::{manifest::Manifest, version::Version};

pub const OVERRIDE: &str = "TX_IGNORE_COMPATIBILITY";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compatibility {
    Compatible,
    Refused(String),
    Overridden(String),
}

#[must_use]
pub fn check(
    name: &str,
    manifest: &Manifest,
    cloned: bool,
    running: &str,
    ignore: Option<&OsStr>,
) -> Compatibility {
    let Some(requirement) = &manifest.tx else {
        return Compatibility::Compatible;
    };
    if Version::parse(running).is_some_and(|version| requirement.range.matches(&version)) {
        return Compatibility::Compatible;
    }
    let range = &requirement.text;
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
