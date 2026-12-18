use std::{collections::BTreeSet, fs, path::Path, process::Command};

use serde_json::{Value, json};

use crate::{
    Failure, classification,
    language::{self, Language},
};

pub const COMMENTS: &str = "^comment-";
pub const PROJECT: &str = "^project-";
pub const WORKFLOWS: &str = ".github/workflows/";
const RULES: &str = "lint/rules";

#[derive(Default)]
struct Targets {
    files: Vec<String>,
    shell_names: BTreeSet<String>,
    uncovered: Vec<String>,
}

fn targets(root: &Path, filter: &str) -> Result<Targets, Failure> {
    let mut targets = Targets::default();
    for (path, language) in language::sources(root)? {
        match language {
            None => targets.uncovered.push(path),
            Some(Language::Bash) => {
                let name = Path::new(&path).file_name().unwrap_or_default();
                targets
                    .shell_names
                    .insert(globset::escape(&name.to_string_lossy()));
                targets.files.push(path);
            }
            Some(_) => targets.files.push(path),
        }
    }
    if filter == PROJECT {
        let configuration = classification::configuration(root)?;
        targets.files.extend(
            configuration
                .into_iter()
                .filter(|file| file.starts_with(WORKFLOWS)),
        );
    }
    Ok(targets)
}

fn workflow_runs() -> Value {
    json!({
        "hostLanguage": "yaml",
        "injected": "bash",
        "rule": {
            "kind": "block_mapping_pair",
            "all": [
                { "has": { "field": "key", "regex": "^run$" } },
                {
                    "has": {
                        "field": "value",
                        "has": {
                            "pattern": "$CONTENT",
                            "any": [
                                { "kind": "block_scalar", "regex": "^\\|" },
                                { "kind": "plain_scalar", "regex": "^[^\\n]*$" }
                            ]
                        }
                    }
                }
            ]
        }
    })
}

fn configuration(root: &Path, shell_names: &BTreeSet<String>) -> Result<Value, Failure> {
    let mut configuration = json!({
        "ruleDirs": [root.canonicalize()?.join(RULES)],
        "languageInjections": [workflow_runs()],
    });
    if !shell_names.is_empty() {
        configuration["languageGlobs"] = json!({ "bash": shell_names });
    }
    Ok(configuration)
}

pub fn scan(root: &Path, filter: &str) -> Result<Vec<String>, Failure> {
    let targets = targets(root, filter)?;
    let mut findings: Vec<String> = if filter == COMMENTS {
        targets
            .uncovered
            .iter()
            .map(|path| format!("{path}: no comment check covers the language of this source file"))
            .collect()
    } else {
        Vec::new()
    };
    if targets.files.is_empty() {
        return Ok(findings);
    }
    let directory = tempfile::tempdir()?;
    let settings = directory.path().join("sgconfig.yml");
    let written = configuration(root, &targets.shell_names)?.to_string();
    fs::write(&settings, written)?;
    let output = Command::new("ast-grep")
        .arg("scan")
        .arg("--config")
        .arg(&settings)
        .args(["--filter", filter])
        .args(["--report-style", "short", "--color", "never", "--"])
        .args(&targets.files)
        .current_dir(root)
        .output()?;
    let reported: Vec<String> = String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect();
    if output.status.success() || !reported.is_empty() {
        findings.extend(reported);
        Ok(findings)
    } else {
        let reason = String::from_utf8_lossy(&output.stderr);
        Err(format!("ast-grep failed: {}", reason.trim()).into())
    }
}
