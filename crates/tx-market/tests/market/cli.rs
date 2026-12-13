use std::{ffi::OsString, os::unix::ffi::OsStringExt};

use tx_market::{
    command::{self, Context, USAGE},
    git::{Environment, SystemGit},
};

use crate::support::{Sandbox, VERSION};

#[test]
fn help_prints_the_usage() {
    let sandbox = Sandbox::new();
    for argument in ["help", "--help", "-h"] {
        let outcome = sandbox.run(&[argument]);
        assert_eq!(
            (outcome.code, outcome.out.as_str()),
            (0, format!("{USAGE}\n").as_str())
        );
    }
    for arguments in [vec![], vec!["unknown"], vec!["help", "extra"]] {
        let outcome = sandbox.run(&arguments);
        assert_eq!(
            (outcome.code, outcome.err.as_str()),
            (1, format!("{USAGE}\n").as_str())
        );
    }
}

#[test]
fn arguments_must_be_text() {
    let sandbox = Sandbox::new();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut input: &[u8] = &[];
    let mut context = Context {
        directory: sandbox.path("work"),
        environment: sandbox.environment(),
        version: VERSION.to_owned(),
        git: &SystemGit,
        terminal: false,
        input: &mut input,
        out: &mut out,
        err: &mut err,
    };
    let arguments = [OsString::from("add"), OsString::from_vec(vec![0xff])];
    assert_eq!(command::run(&arguments, &mut context), 1);
    assert_eq!(err, b"tx: arguments must be valid UTF-8\n");
}

#[test]
fn the_store_needs_an_absolute_data_directory() {
    let sandbox = Sandbox::new();
    let environment = Environment::default()
        .with("HOME", "relative")
        .with("XDG_DATA_HOME", "also-relative");
    let outcome = sandbox.run_with(&SystemGit, environment, &["list"]);
    assert_eq!(
        outcome.err,
        "tx: cannot locate the data directory: neither XDG_DATA_HOME nor HOME is an absolute path\n"
    );
    let home = sandbox.environment().with("XDG_DATA_HOME", "");
    let listed = sandbox.run_with(&SystemGit, home, &["list"]);
    assert_eq!(listed.code, 0);
}
