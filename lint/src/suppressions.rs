use std::{fs, path::Path};

use serde::Deserialize;

use crate::{Failure, classification};

const CONFIGURATION: &str = "lint/suppressions.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    directive: Vec<Directive>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directive {
    pub tool: String,
    pub token: String,
    pub fixture: String,
}

pub fn directives(root: &Path) -> Result<Vec<Directive>, Failure> {
    let configuration: Configuration =
        toml::from_str(&fs::read_to_string(root.join(CONFIGURATION))?)?;
    Ok(configuration.directive)
}

#[must_use]
pub fn find(path: &str, text: &str, directives: &[Directive]) -> Vec<String> {
    text.lines()
        .zip(1..)
        .flat_map(|(line, number)| {
            directives
                .iter()
                .filter(move |directive| line.contains(&directive.token))
                .map(move |directive| {
                    format!(
                        "{path}:{number}: suppression directive `{}` of {}",
                        directive.token, directive.tool
                    )
                })
        })
        .collect()
}

pub fn check(root: &Path) -> Result<Vec<String>, Failure> {
    let directives = directives(root)?;
    let mut findings = Vec::new();
    for path in classification::sources(root)? {
        let text = fs::read_to_string(root.join(&path))?;
        findings.extend(find(&path, &text, &directives));
    }
    Ok(findings)
}
