use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::Value;
use toml::Table;
use tx_lint::{directives, find};

fn lint() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn repository() -> PathBuf {
    lint().join("..")
}

#[test]
fn every_suppression_directive_is_rejected_in_its_fixture() {
    let directives = directives(&repository()).expect("the suppression directives");
    assert!(!directives.is_empty());
    for directive in &directives {
        let name = format!("fixtures/suppressions/{}", directive.fixture);
        let fixture = fs::read_to_string(lint().join(&name)).expect("a fixture for each directive");
        let findings = find(&name, &fixture, &directives);
        assert_eq!(findings.len(), 1, "{name}");
        assert!(findings[0].contains(&format!("`{}`", directive.token)));
    }
}

fn lint_codes(fixture: &str) -> Vec<String> {
    let root: Table = fs::read_to_string(repository().join("Cargo.toml"))
        .expect("the workspace manifest")
        .parse()
        .expect("the workspace manifest parses");
    let mut lints = Table::new();
    lints.insert("lints".to_owned(), root["workspace"]["lints"].clone());
    let mut workspace = Table::new();
    workspace.insert("workspace".to_owned(), lints.into());
    let manifest = format!(
        "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[lints]\nworkspace = true\n\n{}",
        toml::to_string(&workspace).expect("the lint table serializes")
    );

    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::create_dir(directory.path().join("src")).expect("a source directory");
    fs::write(directory.path().join("Cargo.toml"), manifest).expect("the manifest is written");
    fs::create_dir(directory.path().join(".cargo")).expect("a cargo configuration directory");
    fs::copy(
        repository().join(".cargo/config.toml"),
        directory.path().join(".cargo/config.toml"),
    )
    .expect("the cargo configuration is copied");
    fs::copy(
        lint().join("fixtures/lint-table").join(fixture),
        directory.path().join("src/lib.rs"),
    )
    .expect("the fixture is copied");

    let rendered = clippy(directory.path(), &[]);
    assert!(!rendered.status.success(), "{fixture} must be rejected");
    let reported = clippy(directory.path(), &["--message-format", "json"]);
    String::from_utf8_lossy(&reported.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|message| {
            message["message"]["code"]["code"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

fn clippy(directory: &Path, format: &[&str]) -> Output {
    let mut clippy = Command::new("cargo");
    clippy
        .args(["clippy", "--quiet", "--offline"])
        .args(format)
        .current_dir(directory)
        .env_clear()
        .env("CARGO_TARGET_DIR", directory.join("target"));
    for name in [
        "PATH",
        "HOME",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
    ] {
        if let Some(value) = env::var_os(name) {
            clippy.env(name, value);
        }
    }
    clippy.output().expect("cargo clippy runs")
}

#[test]
fn the_lint_table_rejects_an_allow_wrapped_in_cfg_attr() {
    assert!(lint_codes("allow-in-cfg-attr.rs").contains(&"clippy::allow_attributes".to_owned()));
}

#[test]
fn the_lint_table_rejects_an_expectation_that_no_longer_applies() {
    assert!(
        lint_codes("unfulfilled-expect.rs").contains(&"unfulfilled_lint_expectations".to_owned())
    );
}

#[test]
fn the_lint_table_rejects_an_expectation_without_a_reason() {
    assert!(
        lint_codes("expect-without-reason.rs")
            .contains(&"clippy::allow_attributes_without_reason".to_owned())
    );
}

#[test]
fn a_warning_fails_even_when_an_item_lowers_the_warnings_group() {
    assert!(lint_codes("warn-override.rs").contains(&"clippy::unwrap_used".to_owned()));
}
