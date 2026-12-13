use std::process::Command;

#[test]
fn the_marketplace_command_lists_an_empty_store() {
    let data = tempfile::tempdir().expect("a temporary data directory");
    let output = Command::new(env!("CARGO_BIN_EXE_tx"))
        .args(["marketplace", "list"])
        .env("XDG_DATA_HOME", data.path())
        .output()
        .expect("tx runs");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "No marketplaces are installed.\n"
    );
    assert_eq!(output.stderr, b"");
}

#[test]
fn a_marketplace_failure_sets_the_exit_status() {
    let data = tempfile::tempdir().expect("a temporary data directory");
    let output = Command::new(env!("CARGO_BIN_EXE_tx"))
        .args(["marketplace", "remove", "absent"])
        .env("XDG_DATA_HOME", data.path())
        .output()
        .expect("tx runs");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "tx: marketplace absent is not installed\n"
    );
}
