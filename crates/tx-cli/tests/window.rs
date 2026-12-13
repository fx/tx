use std::process::Command;

#[test]
fn a_window_that_cannot_open_is_reported_and_exits_1() {
    let output = Command::new(env!("CARGO_BIN_EXE_tx"))
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .output()
        .expect("tx runs");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic
            .lines()
            .any(|line| line == "tx: failed to open a window"),
        "{diagnostic}"
    );
}
