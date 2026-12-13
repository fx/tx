use std::{path::Path, process::Command};

use crate::{Failure, classification};

pub const COMMENTS: &str = "^comment-";
pub const PROJECT: &str = "^project-";
pub const WORKFLOWS: &str = ".github/workflows/";

fn targets(root: &Path, filter: &str) -> Result<Vec<String>, Failure> {
    let mut files = classification::sources(root)?;
    if filter == PROJECT {
        let configuration = classification::configuration(root)?;
        files.extend(
            configuration
                .into_iter()
                .filter(|file| file.starts_with(WORKFLOWS)),
        );
    }
    Ok(files)
}

pub fn scan(root: &Path, filter: &str) -> Result<Vec<String>, Failure> {
    let files = targets(root, filter)?;
    if files.is_empty() {
        return Ok(files);
    }
    let output = Command::new("ast-grep")
        .args(["scan", "--config", "lint/sgconfig.yml", "--filter", filter])
        .args(["--report-style", "short", "--color", "never", "--"])
        .args(&files)
        .current_dir(root)
        .output()?;
    let findings: Vec<String> = String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect();
    if output.status.success() || !findings.is_empty() {
        Ok(findings)
    } else {
        let reason = String::from_utf8_lossy(&output.stderr);
        Err(format!("ast-grep failed: {}", reason.trim()).into())
    }
}
