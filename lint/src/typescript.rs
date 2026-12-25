use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use jsonc_parser::{
    CollectOptions, CommentCollectionStrategy, CommentMap, ParseOptions, ast, parse_to_ast,
    parse_to_serde_value,
};
use serde_json::{Map, Value};

use crate::{Failure, classification, repository};

const FACES: &str = "lint/tsconfig.faces.json";
const BASES: [&str; 2] = ["lint/tsconfig.json", FACES];
const FORMATTER: &str = "lint/biome.jsonc";
const PROJECT: &str = "tsconfig.json";
const REJECTED: &str = "rejected";
const EXTENSIONS: [&str; 8] = ["ts", "mts", "cts", "tsx", "js", "mjs", "cjs", "jsx"];
const STYLESHEETS: [&str; 1] = ["css"];
const PROJECT_KEYS: [&str; 3] = ["extends", "include", "files"];
const LINTER_CONFIGURATIONS: [&str; 2] = ["biome.json", "biome.jsonc"];
const EXCEPTION_KEYS: [&str; 2] = ["includes", "linter"];

fn has_extension(path: &str, extensions: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extensions.contains(&extension))
}

fn sources_with(root: &Path, extensions: &[&str]) -> Result<Vec<String>, Failure> {
    Ok(classification::sources(root)?
        .into_iter()
        .filter(|path| has_extension(path, extensions))
        .collect())
}

fn scripts(root: &Path) -> Result<Vec<String>, Failure> {
    sources_with(root, &EXTENSIONS)
}

pub fn lines(output: &Output) -> Vec<String> {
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

fn only<T>(items: &[T]) -> Option<&T> {
    match items {
        [item] => Some(item),
        _ => None,
    }
}

fn exception_scope(entry: &ast::Object<'_>, sources: &[String]) -> Option<(String, String)> {
    let keys: BTreeSet<&str> = entry
        .properties
        .iter()
        .map(|property| property.name.as_str())
        .collect();
    if entry.properties.len() != EXCEPTION_KEYS.len() || keys != BTreeSet::from(EXCEPTION_KEYS) {
        return None;
    }
    let file = only(&entry.get_array("includes")?.elements)?
        .as_string_lit()?
        .value
        .to_string();
    let linter = entry.get_object("linter")?;
    let rules = only(&linter.properties)
        .filter(|property| property.name.as_str() == "rules")?
        .value
        .as_object()?;
    let group = only(&rules.properties)?;
    let rule = only(&group.value.as_object()?.properties)?;
    sources.contains(&file).then(|| {
        (
            file,
            format!("{}/{}", group.name.as_str(), rule.name.as_str()),
        )
    })
}

fn exception_finding(
    entry: &ast::Value<'_>,
    comments: &CommentMap<'_>,
    sources: &[String],
) -> Option<String> {
    let Some((file, rule)) = entry
        .as_object()
        .and_then(|entry| exception_scope(entry, sources))
    else {
        return Some(format!(
            "{FORMATTER}: an exception names one source file under `includes` and one rule under `linter.rules`, and nothing else"
        ));
    };
    let reasoned = comments
        .get(&entry.as_object()?.range.start)
        .is_some_and(|found| !found.is_empty());
    (!reasoned).then(|| {
        format!("{FORMATTER}: the exception for {rule} in {file} states no reason in a comment before it")
    })
}

fn exceptions(root: &Path, sources: &[String]) -> Result<Vec<String>, Failure> {
    let text = fs::read_to_string(root.join(FORMATTER))?;
    let collect = CollectOptions {
        comments: CommentCollectionStrategy::Separate,
        tokens: false,
    };
    let parsed = parse_to_ast(&text, &collect, &ParseOptions::default())?;
    let comments = parsed.comments.unwrap_or_default();
    let entries = parsed
        .value
        .as_ref()
        .and_then(ast::Value::as_object)
        .and_then(|configuration| configuration.get_array("overrides"))
        .map_or(&[][..], |overrides| &overrides.elements);
    Ok(entries
        .iter()
        .filter_map(|entry| exception_finding(entry, &comments, sources))
        .collect())
}

fn configurations(root: &Path) -> Result<Vec<String>, Failure> {
    Ok(classification::configuration(root)?
        .into_iter()
        .filter(|path| path != FORMATTER)
        .filter(|path| {
            Path::new(path)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| LINTER_CONFIGURATIONS.contains(&name))
        })
        .map(|path| format!("{path}: the linter is configured once, in {FORMATTER}"))
        .collect())
}

pub fn format_and_lint(root: &Path) -> Result<Vec<String>, Failure> {
    let mut files = scripts(root)?;
    files.extend(sources_with(root, &STYLESHEETS)?);
    let mut findings = configurations(root)?;
    findings.extend(exceptions(root, &files)?);
    if files.is_empty() || !findings.is_empty() {
        return Ok(findings);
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

fn base_from(directory: &Path, base: &str) -> String {
    let depth = directory.components().count();
    format!("{}{base}", "../".repeat(depth))
}

fn inherits_base(project: &Map<String, Value>, directory: &Path) -> bool {
    project
        .keys()
        .all(|key| PROJECT_KEYS.contains(&key.as_str()))
        && BASES.iter().any(|&base| {
            project.get("extends") == Some(&Value::String(base_from(directory, base)))
                && !(base == FACES && project.contains_key("files"))
        })
}

fn rejected_code(name: &str) -> Option<&str> {
    let (code, _) = name.split_once('-')?;
    let digits = code.strip_prefix("TS")?;
    let well_formed = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    well_formed.then_some(code)
}

fn settings(path: &Path) -> Result<Map<String, Value>, Failure> {
    Ok(parse_to_serde_value(
        &fs::read_to_string(path)?,
        &ParseOptions::default(),
    )?)
}

fn inherited_files(project: &Path) -> Result<Vec<PathBuf>, Failure> {
    let base = settings(project)?
        .get("extends")
        .and_then(Value::as_str)
        .map_or_default(|base| project.with_file_name(base));
    let settings = settings(&base)?;
    let listed = settings.get("files").and_then(Value::as_array);
    let mut files = Vec::new();
    for file in listed.into_iter().flatten().filter_map(Value::as_str) {
        files.push(base.with_file_name(file).canonicalize()?);
    }
    Ok(files)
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
    let project = root.join(project).canonicalize()?;
    let mut files = inherited_files(&project)?;
    files.push(root.join(fixture).canonicalize()?);
    let settings = serde_json::json!({
        "extends": project,
        "files": files,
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
        .filter(|path| {
            Path::new(path).file_name() == Some(PROJECT.as_ref()) && !BASES.contains(&path.as_str())
        })
        .collect();
    let mut findings = Vec::new();
    let mut compiled = BTreeSet::new();
    let canonical_root = root.canonicalize()?;
    for project in &projects {
        let path = Path::new(project);
        let directory = path.parent().unwrap_or(Path::new(""));
        let settings = settings(&root.join(path))?;
        if !inherits_base(&settings, directory) {
            findings.push(format!(
                "{project}: a TypeScript project extends {} as `{}`, or {} beside it, and sets nothing but include and, with the first, files",
                BASES[0],
                base_from(directory, BASES[0]),
                BASES[1]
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
                format!(
                    "{script}: not compiled by any TypeScript project extending {}",
                    BASES.join(" or ")
                )
            }),
    );
    Ok(findings)
}
