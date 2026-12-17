use std::{path::Path, process::Command};

use crate::{
    Failure,
    language::{self, Language},
    typescript::lines,
};

pub const LINTER: &str = "lint/shellcheckrc";
const FORMATTER: [&str; 7] = [
    "--language-dialect",
    "bash",
    "--indent",
    "2",
    "--simplify",
    "--diff",
    "--",
];

pub fn format_and_lint(root: &Path) -> Result<Vec<String>, Failure> {
    let files = language::files(root, Language::Bash)?;
    if files.is_empty() {
        return Ok(files);
    }
    let formatted = Command::new("shfmt")
        .args(FORMATTER)
        .args(&files)
        .current_dir(root)
        .output()?;
    let linted = Command::new("shellcheck")
        .args(["--rcfile", LINTER, "--format", "gcc", "--"])
        .args(&files)
        .current_dir(root)
        .output()?;
    Ok([formatted, linted]
        .iter()
        .filter(|output| !output.status.success())
        .flat_map(lines)
        .collect())
}
