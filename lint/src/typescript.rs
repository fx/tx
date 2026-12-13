use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::{Map, Value};

use crate::{Failure, classification, repository};

pub const BASE: &str = "lint/tsconfig.json";
const FORMATTER: &str = "lint/biome.jsonc";
const PROJECT: &str = "tsconfig.json";
const REJECTED: &str = "rejected";
const EXTENSIONS: [&str; 8] = ["ts", "mts", "cts", "tsx", "js", "mjs", "cjs", "jsx"];
const PROJECT_KEYS: [&str; 3] = ["extends", "include", "files"];

fn is_script(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension))
}

fn scripts(root: &Path) -> Result<Vec<String>, Failure> {
    Ok(classification::sources(root)?
        .into_iter()
        .filter(|path| is_script(path))
        .collect())
}

fn lines(output: &Output) -> Vec<String> {
    [&output.stdout, &output.stderr]
        .into_iter()
        .flat_map(|stream| {
            String::from_utf8_lossy(stream)
                .into_owned()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|line| !line.trim().is_empty())
        .collect()
}

pub fn format_and_lint(root: &Path) -> Result<Vec<String>, Failure> {
    let files = scripts(root)?;
    if files.is_empty() {
        return Ok(files);
    }
    let output = Command::new("biome")
        .args(["ci", "--config-path", FORMATTER, "--error-on-warnings"])
        .args(["--colors", "off", "--max-diagnostics", "none", "--"])
        .args(&files)
        .current_dir(root)
        .output()?;
    if output.status.success() {
        Ok(Vec::new())
    } else {
        Ok(lines(&output))
    }
}

fn compile(root: &Path, project: &Path, extra: &[&str]) -> Result<Output, Failure> {
    Ok(Command::new("tsc")
        .arg("--project")
        .arg(project)
        .args(["--pretty", "false"])
        .args(extra)
        .current_dir(root)
        .output()?)
}

fn base_from(directory: &Path) -> String {
    let depth = directory.components().count();
    format!("{}{BASE}", "../".repeat(depth))
}

fn inherits_base(project: &Map<String, Value>, directory: &Path) -> bool {
    project
        .keys()
        .all(|key| PROJECT_KEYS.contains(&key.as_str()))
        && project.get("extends") == Some(&Value::String(base_from(directory)))
}

fn rejected_code(name: &str) -> Option<&str> {
    let (code, _) = name.split_once('-')?;
    let digits = code.strip_prefix("TS")?;
    let well_formed = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    well_formed.then_some(code)
}

fn check_rejected(root: &Path, project: &Path, fixture: &str) -> Result<Option<String>, Failure> {
    let name = Path::new(fixture)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let Some(code) = rejected_code(name) else {
        return Ok(Some(format!(
            "{fixture}: a rejected type fixture is named `TS<code>-<name>.ts` after the diagnostic it expects"
        )));
    };
    let directory = tempfile::tempdir()?;
    let configuration = directory.path().join(PROJECT);
    let settings = serde_json::json!({
        "extends": root.join(project).canonicalize()?,
        "files": [root.join(fixture).canonicalize()?],
    });
    fs::write(&configuration, settings.to_string())?;
    let output = compile(root, &configuration, &[])?;
    let marker = format!("{REJECTED}/{name}(");
    let expected = format!("error {code}:");
    let reported = lines(&output);
    if reported
        .iter()
        .any(|line| line.contains(&marker) && line.contains(&expected))
    {
        Ok(None)
    } else {
        Ok(Some(format!(
            "{fixture}: expected the compiler to report {code}, but it reported: {}",
            reported.join(" | ")
        )))
    }
}

pub fn types(root: &Path) -> Result<Vec<String>, Failure> {
    let files = repository::files(root)?;
    let projects: Vec<String> = classification::configuration(root)?
        .into_iter()
        .filter(|path| Path::new(path).file_name() == Some(PROJECT.as_ref()) && path != BASE)
        .collect();
    let mut findings = Vec::new();
    let mut compiled = BTreeSet::new();
    let canonical_root = root.canonicalize()?;
    for project in &projects {
        let path = Path::new(project);
        let directory = path.parent().unwrap_or(Path::new(""));
        let settings: Map<String, Value> =
            serde_json::from_str(&fs::read_to_string(root.join(path))?)?;
        if !inherits_base(&settings, directory) {
            findings.push(format!(
                "{project}: a TypeScript project extends {BASE} as `{}` and sets nothing but include and files",
                base_from(directory)
            ));
            continue;
        }
        let output = compile(root, path, &[])?;
        if !output.status.success() {
            findings.extend(lines(&output));
        }
        let listed = compile(root, path, &["--listFilesOnly"])?;
        compiled.extend(
            String::from_utf8_lossy(&listed.stdout)
                .lines()
                .filter_map(|line| {
                    PathBuf::from(line)
                        .strip_prefix(&canonical_root)
                        .ok()
                        .map(|relative| relative.to_string_lossy().into_owned())
                }),
        );
        let rejected_directory = directory.join(REJECTED);
        for fixture in files
            .iter()
            .filter(|file| Path::new(file).parent() == Some(&rejected_directory))
        {
            findings.extend(check_rejected(root, path, fixture)?);
        }
    }
    findings.extend(
        scripts(root)?
            .into_iter()
            .filter(|script| !compiled.contains(script))
            .map(|script| {
                format!("{script}: not compiled by any TypeScript project extending {BASE}")
            }),
    );
    Ok(findings)
}
