mod ast_grep;
mod classification;
mod language;
mod manifest;
mod repository;
mod shell;
mod suppressions;
mod typescript;

use std::{error::Error, path::Path};

pub use suppressions::{Directive, directives, find};

pub type Failure = Box<dyn Error>;

pub const USAGE: &str =
    "usage: tx-lint <files|comments|rules|suppressions|lints|boundary|typescript|shell|types>";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Error,
}

impl Verdict {
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::Pass => 0,
            Self::Fail => 1,
            Self::Error => 2,
        }
    }
}

#[must_use]
pub fn run(arguments: &[String], root: &Path) -> (Verdict, Vec<String>) {
    let outcome = match arguments {
        [command] => check(command, root),
        _ => Err(USAGE.into()),
    };
    match outcome {
        Ok(findings) if findings.is_empty() => (Verdict::Pass, findings),
        Ok(findings) => (Verdict::Fail, findings),
        Err(error) => (Verdict::Error, vec![format!("tx-lint: {error}")]),
    }
}

fn check(command: &str, root: &Path) -> Result<Vec<String>, Failure> {
    match command {
        "files" => classification::check(root),
        "comments" => ast_grep::scan(root, ast_grep::COMMENTS),
        "rules" => ast_grep::scan(root, ast_grep::PROJECT),
        "suppressions" => suppressions::check(root),
        "lints" => manifest::lints(root),
        "boundary" => manifest::boundary(root),
        "typescript" => typescript::format_and_lint(root),
        "shell" => shell::format_and_lint(root),
        "types" => typescript::types(root),
        unknown => Err(format!("unknown check `{unknown}`; {USAGE}").into()),
    }
}
