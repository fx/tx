use std::{ffi::OsStr, path::PathBuf};

use tx_market::{Version, git::Environment};

use crate::{
    Item, Outcome, Report, manager,
    programs::Programs,
    release::{self, Release, Releases, Transport},
    replace,
};

pub const PUBLISHED: [&str; 2] = ["linux-x64", "linux-arm64"];
pub const RELEASES: &str = "https://api.github.com/repos/fx/tx/releases/latest";
pub const RELEASES_OVERRIDE: &str = "TX_UPDATE_RELEASES";
const NAME: &str = "tx";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub version: String,
    pub release: bool,
    pub platform: String,
}

#[must_use]
pub fn platform(os: &str, arch: &str) -> String {
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}-{arch}")
}

#[must_use]
pub fn releases(build: &Build, environment: &Environment) -> Releases {
    match environment.get(RELEASES_OVERRIDE).and_then(OsStr::to_str) {
        Some(url) if !build.release && !url.is_empty() => Releases {
            url: url.to_owned(),
            authenticated: false,
            loopback: true,
        },
        _ => Releases {
            url: RELEASES.to_owned(),
            authenticated: true,
            loopback: false,
        },
    }
}

struct Executable<'a> {
    build: &'a Build,
    environment: &'a Environment,
    programs: &'a dyn Programs,
    location: &'a Result<PathBuf, String>,
    transport: Transport,
    release: Release,
    newer: bool,
    report: Report,
}

fn published(platform: &str) -> bool {
    PUBLISHED.contains(&platform)
}

pub fn gather<'a>(
    build: &'a Build,
    releases: &Releases,
    environment: &'a Environment,
    programs: &'a dyn Programs,
    location: &'a Result<PathBuf, String>,
) -> Result<Box<dyn Item + 'a>, String> {
    let transport = Transport::new(&build.version, releases.loopback)?;
    let token = release::token(environment);
    let release = transport.latest(releases, token.as_deref())?;
    let newer = Version::parse(&build.version)
        .is_some_and(|running| release.version.precedence(&running).is_gt());
    let version = release.version.to_string();
    let (available, detail) = if !newer {
        (None, None)
    } else if !build.release {
        (
            None,
            Some(format!(
                "tx {version} is published; this development build is never replaced"
            )),
        )
    } else if !published(&build.platform) {
        (
            None,
            Some(format!(
                "tx {version} is published, but not for {}; it is published for {}",
                build.platform,
                PUBLISHED.join(", ")
            )),
        )
    } else {
        (Some(version), None)
    };
    Ok(Box::new(Executable {
        build,
        environment,
        programs,
        location,
        transport,
        release,
        newer,
        report: Report {
            name: NAME.to_owned(),
            current: build.version.clone(),
            available,
            detail,
            failure: None,
        },
    }))
}

impl Item for Executable<'_> {
    fn report(&self) -> &Report {
        &self.report
    }

    fn apply(&mut self) -> Outcome {
        if !self.newer {
            return Outcome::Nothing(vec![format!(
                "tx {} is not newer than this tx",
                self.release.version
            )]);
        }
        if !self.build.release {
            return Outcome::Nothing(vec![
                "this is a development build, which tx update never replaces".to_owned(),
            ]);
        }
        if !published(&self.build.platform) {
            return Outcome::Nothing(vec![format!(
                "no executable is published for {}; executables are published for {}",
                self.build.platform,
                PUBLISHED.join(", ")
            )]);
        }
        let location = match self.location {
            Ok(location) => location,
            Err(message) => {
                return Outcome::Failed(format!("cannot locate the running executable: {message}"));
            }
        };
        let managers = manager::recognize(location, self.environment);
        if !managers.is_empty() {
            return manager::delegate(
                &managers,
                self.programs,
                location,
                self.environment,
                &self.build.version,
            );
        }
        replace::replace(&replace::Replacement {
            transport: &self.transport,
            release: &self.release,
            platform: &self.build.platform,
            programs: self.programs,
            location,
            environment: self.environment,
        })
    }
}
