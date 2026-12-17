use std::{fs, path::Path};

use crate::{Failure, classification};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Css,
    Bash,
}

const EXTENSIONS: [(&str, Language); 12] = [
    ("rs", Language::Rust),
    ("ts", Language::TypeScript),
    ("mts", Language::TypeScript),
    ("cts", Language::TypeScript),
    ("tsx", Language::Tsx),
    ("js", Language::JavaScript),
    ("mjs", Language::JavaScript),
    ("cjs", Language::JavaScript),
    ("jsx", Language::JavaScript),
    ("css", Language::Css),
    ("sh", Language::Bash),
    ("bash", Language::Bash),
];

const INTERPRETERS: [(&str, Language); 1] = [("bash", Language::Bash)];

const LAUNCHER: &str = "env";

fn interpreter(text: &[u8]) -> Option<&str> {
    let first = text.split(|byte| *byte == b'\n').next()?;
    let mut words = std::str::from_utf8(first)
        .ok()?
        .strip_prefix("#!")?
        .split_whitespace();
    let program = Path::new(words.next()?).file_name()?.to_str()?;
    if program == LAUNCHER {
        words.next()
    } else {
        Some(program)
    }
}

fn find(table: &[(&str, Language)], key: &str) -> Option<Language> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, language)| *language)
}

fn of(root: &Path, path: &str) -> Result<Option<Language>, Failure> {
    match Path::new(path).extension() {
        Some(extension) => Ok(find(&EXTENSIONS, &extension.to_string_lossy())),
        None => Ok(interpreter(&fs::read(root.join(path))?)
            .and_then(|program| find(&INTERPRETERS, program))),
    }
}

pub fn sources(root: &Path) -> Result<Vec<(String, Option<Language>)>, Failure> {
    classification::sources(root)?
        .into_iter()
        .map(|path| {
            let language = of(root, &path)?;
            Ok((path, language))
        })
        .collect()
}

pub fn files(root: &Path, language: Language) -> Result<Vec<String>, Failure> {
    Ok(sources(root)?
        .into_iter()
        .filter(|(_, found)| *found == Some(language))
        .map(|(path, _)| path)
        .collect())
}
