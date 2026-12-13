use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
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
        let name = format!("fixtures/suppressions/{}.rs", directive.tool);
        let fixture = fs::read_to_string(lint().join(&name)).expect("a fixture for each tool");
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
    fs::copy(
        lint().join("fixtures/lint-table").join(fixture),
        directory.path().join("src/lib.rs"),
    )
    .expect("the fixture is copied");

    let mut clippy = Command::new("cargo");
    clippy
        .args(["clippy", "--quiet", "--offline", "--message-format", "json"])
        .current_dir(directory.path())
        .env_clear()
        .env("CARGO_TARGET_DIR", directory.path().join("target"));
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
    let output = clippy.output().expect("cargo clippy runs");
    assert!(!output.status.success(), "{fixture} must be rejected");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|message| {
            message["message"]["code"]["code"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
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
