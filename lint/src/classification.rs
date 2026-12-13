use std::{collections::BTreeSet, fs, path::Path};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Deserialize;

use crate::{Failure, repository};

pub const CONFIGURATION: &str = "lint/files.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Classes {
    source: Vec<String>,
    rejected_fixture: Vec<String>,
    configuration: Vec<String>,
    documentation: Vec<String>,
    asset: Vec<String>,
    #[serde(default)]
    excluded: Vec<Exclusion>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exclusion {
    reason: String,
    files: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Source,
    RejectedFixture,
    Configuration,
    Documentation,
    Asset,
}

impl Class {
    fn name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::RejectedFixture => "rejected fixture",
            Self::Configuration => "configuration",
            Self::Documentation => "documentation",
            Self::Asset => "asset",
        }
    }
}

struct Classification {
    classes: Vec<(Class, GlobSet)>,
    excluded: BTreeSet<String>,
    unexplained: Vec<String>,
}

impl Classification {
    fn load(root: &Path) -> Result<Self, Failure> {
        Self::parse(&fs::read_to_string(root.join(CONFIGURATION))?)
    }

    fn parse(text: &str) -> Result<Self, Failure> {
        let configuration: Classes = toml::from_str(text)?;
        let classes = vec![
            (Class::Source, globs(&configuration.source)?),
            (
                Class::RejectedFixture,
                globs(&configuration.rejected_fixture)?,
            ),
            (Class::Configuration, globs(&configuration.configuration)?),
            (Class::Documentation, globs(&configuration.documentation)?),
            (Class::Asset, globs(&configuration.asset)?),
        ];
        let mut excluded = BTreeSet::new();
        let mut unexplained = Vec::new();
        for exclusion in configuration.excluded {
            if exclusion.reason.trim().is_empty() {
                unexplained.extend(exclusion.files.iter().cloned());
            }
            excluded.extend(exclusion.files);
        }
        Ok(Self {
            classes,
            excluded,
            unexplained,
        })
    }

    fn classes_of(&self, path: &str) -> Vec<Class> {
        self.classes
            .iter()
            .filter(|(_, globs)| globs.is_match(path))
            .map(|(class, _)| *class)
            .collect()
    }

    fn findings(&self, files: &[String]) -> Vec<String> {
        let present: BTreeSet<&str> = files.iter().map(String::as_str).collect();
        let mut findings: Vec<String> = self
            .unexplained
            .iter()
            .map(|path| format!("{path}: excluded without a reason"))
            .collect();
        findings.extend(
            self.excluded
                .iter()
                .filter(|path| !present.contains(path.as_str()))
                .map(|path| format!("{path}: excluded, but no such file exists")),
        );
        for path in files.iter().filter(|path| !self.excluded.contains(*path)) {
            match self.classes_of(path).as_slice() {
                [] => findings.push(format!("{path}: not classified in {CONFIGURATION}")),
                [_] => {}
                several => {
                    let names: Vec<&str> = several.iter().map(|class| class.name()).collect();
                    findings.push(format!("{path}: classified as {}", names.join(" and ")));
                }
            }
        }
        findings
    }

    fn files_of(&self, class: Class, files: &[String]) -> Vec<String> {
        files
            .iter()
            .filter(|path| !self.excluded.contains(*path))
            .filter(|path| self.classes_of(path) == [class])
            .cloned()
            .collect()
    }
}

fn globs(patterns: &[String]) -> Result<GlobSet, Failure> {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        set.add(GlobBuilder::new(pattern).literal_separator(true).build()?);
    }
    Ok(set.build()?)
}

pub fn check(root: &Path) -> Result<Vec<String>, Failure> {
    Ok(Classification::load(root)?.findings(&repository::files(root)?))
}

pub fn sources(root: &Path) -> Result<Vec<String>, Failure> {
    Ok(Classification::load(root)?.files_of(Class::Source, &repository::files(root)?))
}

pub fn configuration(root: &Path) -> Result<Vec<String>, Failure> {
    Ok(Classification::load(root)?.files_of(Class::Configuration, &repository::files(root)?))
}
