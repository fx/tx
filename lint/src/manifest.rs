use std::{fs, path::Path, process::Command};

use serde::Deserialize;
use toml::{Table, Value};

use crate::Failure;

const RENDERERS: [&str; 1] = ["tx-render"];

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: String,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
}

fn packages(root: &Path) -> Result<Vec<Package>, Failure> {
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(format!("cargo metadata failed: {}", reason.trim()).into());
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)?;
    Ok(metadata.packages)
}

fn inherits_workspace_lints(manifest: &Table) -> bool {
    match manifest.get("lints") {
        Some(Value::Table(lints)) => {
            lints.len() == 1 && lints.get("workspace") == Some(&Value::Boolean(true))
        }
        _ => false,
    }
}

pub fn lints(root: &Path) -> Result<Vec<String>, Failure> {
    let mut findings = Vec::new();
    for package in packages(root)? {
        let manifest: Table = fs::read_to_string(&package.manifest_path)?.parse()?;
        if !inherits_workspace_lints(&manifest) {
            findings.push(format!(
                "crate `{}` must inherit the workspace lint table with `[lints] workspace = true` and nothing else",
                package.name
            ));
        }
    }
    Ok(findings)
}

fn is_ui_framework(name: &str) -> bool {
    name == "gpui" || name.starts_with("gpui_") || name.starts_with("gpui-")
}

pub fn boundary(root: &Path) -> Result<Vec<String>, Failure> {
    let mut findings = Vec::new();
    for package in packages(root)? {
        if RENDERERS.contains(&package.name.as_str()) {
            continue;
        }
        for dependency in package.dependencies {
            if is_ui_framework(&dependency.name) {
                findings.push(format!(
                    "crate `{}` depends on the UI framework crate `{}`; only {} may",
                    package.name,
                    dependency.name,
                    RENDERERS.join(", ")
                ));
            }
        }
    }
    Ok(findings)
}
