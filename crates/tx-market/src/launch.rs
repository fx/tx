use crate::manifest::{Manifest, Plugin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offering<'a> {
    pub name: &'a str,
    pub manifest: Option<&'a Manifest>,
    pub refusal: Option<&'a str>,
}

impl<'a> Offering<'a> {
    fn owning(&self) -> Option<&'a Manifest> {
        self.manifest.filter(|_| self.refusal.is_none())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found<'a> {
    pub marketplace: usize,
    pub plugin: &'a Plugin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution<'a> {
    Owned(Found<'a>),
    Incompatible { marketplace: usize, reason: &'a str },
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims<'a> {
    pub home: Option<Found<'a>>,
    pub lost: Vec<Found<'a>>,
    pub screenless: Vec<Found<'a>>,
}

fn declared<'a>(manifest: &'a Manifest, name: &str) -> Option<&'a Plugin> {
    manifest.plugins.iter().find(|plugin| plugin.name == name)
}

#[must_use]
pub fn owner<'a>(offerings: &[Offering<'a>], name: &str) -> Option<Found<'a>> {
    offerings
        .iter()
        .enumerate()
        .find_map(|(marketplace, offering)| {
            declared(offering.owning()?, name).map(|plugin| Found {
                marketplace,
                plugin,
            })
        })
}

#[must_use]
pub fn resolve<'a>(offerings: &[Offering<'a>], name: &str) -> Resolution<'a> {
    if let Some(found) = owner(offerings, name) {
        return Resolution::Owned(found);
    }
    offerings
        .iter()
        .enumerate()
        .find_map(|(marketplace, offering)| {
            let reason = offering.refusal?;
            declared(offering.manifest?, name)?;
            Some(Resolution::Incompatible {
                marketplace,
                reason,
            })
        })
        .unwrap_or(Resolution::Unknown)
}

#[must_use]
pub fn unknown(offerings: &[Offering<'_>], message: &str) -> String {
    let broken = offerings.iter().filter_map(|offering| match offering {
        Offering {
            manifest: None,
            refusal: Some(reason),
            name,
        } => Some(format!(
            "; marketplace {name} is broken and may offer it: {reason}"
        )),
        _ => None,
    });
    std::iter::once(message.to_owned()).chain(broken).collect()
}

#[must_use]
pub fn owners<'a>(offerings: &[Offering<'a>]) -> Vec<Found<'a>> {
    let mut owned = Vec::new();
    for (marketplace, offering) in offerings.iter().enumerate() {
        let Some(manifest) = offering.owning() else {
            continue;
        };
        for plugin in &manifest.plugins {
            if owner(offerings, &plugin.name).map(|found| found.marketplace) == Some(marketplace) {
                owned.push(Found {
                    marketplace,
                    plugin,
                });
            }
        }
    }
    owned
}

#[must_use]
pub fn claims<'a>(offerings: &[Offering<'a>]) -> Claims<'a> {
    let mut claims = Claims::default();
    for (marketplace, offering) in offerings.iter().enumerate() {
        let Some(manifest) = offering.owning() else {
            continue;
        };
        for plugin in manifest.plugins.iter().filter(|plugin| plugin.home) {
            let found = Found {
                marketplace,
                plugin,
            };
            let owns = owner(offerings, &plugin.name) == Some(found);
            if plugin.entry.is_none() {
                claims.screenless.push(found);
            } else if claims.home.is_none() && owns {
                claims.home = Some(found);
            } else {
                claims.lost.push(found);
            }
        }
    }
    claims
}
