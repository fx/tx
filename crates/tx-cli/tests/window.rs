use std::{
    io::Read,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(30);

fn finish(mut child: Child) -> (Option<i32>, String, String) {
    let deadline = Instant::now() + PATIENCE;
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child can be polled") {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().expect("the child can be stopped");
            child.wait().expect("the stopped child is reaped");
            panic!("tx did not exit within {PATIENCE:?}; it may have opened a window");
        }
        thread::sleep(Duration::from_millis(20));
    };
    let mut stdout = String::new();
    let mut stderr = String::new();
    child
        .stdout
        .take()
        .expect("stdout is piped")
        .read_to_string(&mut stdout)
        .expect("stdout is read");
    child
        .stderr
        .take()
        .expect("stderr is piped")
        .read_to_string(&mut stderr)
        .expect("stderr is read");
    (status.code(), stdout, stderr)
}

fn without_a_display(args: &[&str]) {
    let runtime = tempfile::tempdir().expect("an empty runtime directory");
    let child = Command::new(env!("CARGO_BIN_EXE_tx"))
        .args(args)
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env("WAYLAND_DISPLAY", "tx-test-no-compositor")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("tx starts");
    let (code, stdout, stderr) = finish(child);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, "");
    assert!(
        stderr
            .lines()
            .any(|line| line == "tx: failed to open a window"),
        "{stderr}"
    );
}

#[test]
fn a_window_that_cannot_open_is_reported_and_exits_1() {
    without_a_display(&[]);
}

#[test]
fn a_plugin_given_by_path_without_a_display_is_reported_and_exits_1() {
    without_a_display(&["plugins/demo/index.ts", "first", "second"]);
}
