use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    process::Stdio,
    thread,
};

use rustix::{
    process::{Pid, Signal, kill_process},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{Winsize, tcsetwinsize},
};

use crate::support::{Sandbox, plugin, window_failed};

const FACTS: &str = "tx.command((invocation: Invocation) => {\n  invocation.out(JSON.stringify({ cwd: invocation.cwd, terminal: invocation.terminal }) + \"\\n\");\n});\n";

fn installed(source: &str) -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &plugin("tool", "index.ts"),
        &[("index.ts", source)],
    );
    sandbox
}

#[test]
fn headless_without_a_display_runs_a_command_and_the_marketplace_commands() {
    let sandbox = installed("tx.command(() => 0);\n");
    let ran = sandbox.run(&["tool"]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(0), "", "")
    );
    let listed = sandbox.run(&["marketplace", "list"]);
    assert_eq!(listed.code, Some(0), "{listed:?}");
    assert!(listed.out.starts_with("tools "), "{listed:?}");
}

#[test]
fn the_exit_status_is_the_value_the_command_returns() {
    for (returned, status) in [("", 0), ("return 7;", 7), ("return 255;", 255)] {
        let sandbox = installed(&format!(
            "tx.command(async () => {{ await Promise.resolve(); {returned} }});\n"
        ));
        let ran = sandbox.run(&["tool"]);
        assert_eq!(ran.code, Some(status), "{ran:?}");
    }
}

#[test]
fn a_failing_command_writes_its_message_to_standard_error_and_exits_non_zero() {
    let thrown =
        installed("tx.command(() => {\n  throw new Error(\"broken\");\n});\n").run(&["tool"]);
    assert_eq!(thrown.code, Some(1));
    assert_eq!(thrown.out, "");
    assert_eq!(
        thrown.err,
        "tx: tool failed: index.ts:2:13: Error: broken\n"
    );
    let returned = installed("tx.command(() => null as unknown as number);\n").run(&["tool"]);
    assert_eq!(returned.code, Some(1));
    assert_eq!(
        returned.err,
        "tx: tool failed: the command returned null, which is not an exit status: a command returns nothing or an integer from 0 to 255\n"
    );
    let unloaded = installed("throw new Error(\"no load\");\n").run(&["tool"]);
    assert_eq!(unloaded.code, Some(1));
    assert_eq!(
        unloaded.err,
        "tx: tool failed: index.ts:1:11: Error: no load\n"
    );
}

#[test]
fn results_go_to_standard_output_and_diagnostics_to_standard_error() {
    let ran = installed(
        "tx.command((invocation: Invocation) => { invocation.out(\"result\\n\"); invocation.err(\"note\\n\"); invocation.out(\"partial\"); });\n",
    )
    .run(&["tool"]);
    assert_eq!(ran.code, Some(0));
    assert_eq!(ran.out, "result\npartial");
    assert_eq!(ran.err, "note\n");
}

#[test]
fn a_command_learns_its_directory_and_that_its_streams_are_not_terminals() {
    let sandbox = installed(FACTS);
    let ran = sandbox.run(&["tool"]);
    let directory = sandbox.path("work").display().to_string();
    assert_eq!(
        ran.out,
        format!(
            "{{\"cwd\":{directory:?},\"terminal\":{{\"stdin\":false,\"stdout\":false,\"stderr\":false}}}}\n"
        )
    );
}

#[test]
fn a_command_on_a_terminal_learns_its_width() {
    let sandbox = installed(FACTS);
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pseudo-terminal");
    grantpt(&master).expect("the terminal is granted");
    unlockpt(&master).expect("the terminal is unlocked");
    let name = ptsname(&master, Vec::new()).expect("the terminal has a name");
    let secondary = OpenOptions::new()
        .read(true)
        .write(true)
        .open(name.to_string_lossy().as_ref())
        .expect("the terminal opens");
    tcsetwinsize(
        &secondary,
        Winsize {
            ws_row: 30,
            ws_col: 97,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .expect("the width is set");
    let input = secondary.try_clone().expect("a second handle");
    let mut child = sandbox
        .command(&["tool"])
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(secondary))
        .spawn()
        .expect("tx starts");
    let status = child.wait().expect("tx exits");
    let mut output = String::new();
    let mut master = File::from(master);
    let mut buffer = [0; 1024];
    loop {
        match master.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => output.push_str(&String::from_utf8_lossy(&buffer[..read])),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    assert_eq!(status.code(), Some(0));
    assert!(
        output.contains(r#""terminal":{"stdin":true,"stdout":true,"stderr":false,"columns":97}"#),
        "{output:?}"
    );
}

#[test]
fn standard_input_is_read_as_it_arrives_and_output_is_not_held() {
    let sandbox = installed(
        "tx.command(async (invocation: Invocation) => {\n  for (;;) {\n    const piece = await invocation.read();\n    if (piece === undefined) {\n      invocation.out(\"end\\n\");\n      return 5;\n    }\n    invocation.out(`<${piece.trim()}>\\n`);\n  }\n});\n",
    );
    let mut child = sandbox.spawn(&["tool"]);
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let mut line = String::new();
    for piece in ["one", "two"] {
        stdin
            .write_all(format!("{piece}\n").as_bytes())
            .expect("input is written");
        stdin.flush().expect("input is flushed");
        line.clear();
        stdout.read_line(&mut line).expect("a line arrives");
        assert_eq!(line, format!("<{piece}>\n"));
    }
    drop(stdin);
    line.clear();
    stdout.read_line(&mut line).expect("the last line arrives");
    assert_eq!(line, "end\n");
    assert_eq!(child.wait().expect("tx exits").code(), Some(5));
}

#[test]
fn a_command_in_a_pipeline_keeps_its_exit_status_when_the_reader_stops() {
    let sandbox = installed(
        "tx.command((invocation: Invocation) => {\n  for (let line = 0; line < 20000; line += 1) {\n    invocation.out(`note ${line}\\n`);\n  }\n  return 3;\n});\n",
    );
    let mut child = sandbox.spawn(&["tool"]);
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("a line arrives");
    assert_eq!(line, "note 0\n");
    drop(stdout);
    let output = child.wait_with_output().expect("tx exits");
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stderr, b"");
}

#[test]
fn an_interrupt_ends_a_command_waiting_for_input() {
    let sandbox = installed(
        "tx.command(async (invocation: Invocation) => {\n  invocation.out(\"ready\\n\");\n  await invocation.read();\n  return 0;\n});\n",
    );
    let mut child = sandbox.spawn(&["tool"]);
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("the command is ready");
    assert_eq!(line, "ready\n");
    let open = child.stdin.take();
    kill_process(Pid::from_child(&child), Signal::INT).expect("the interrupt is sent");
    assert_eq!(child.wait().expect("tx exits").code(), Some(130));
    drop(open);
}

#[test]
fn a_command_hands_over_to_its_screen() {
    let sandbox = installed(
        "tx.mount({ view: () => ({ type: \"text\", text: \"screen\" }) });\ntx.command((invocation: Invocation) => {\n  invocation.out(\"opening\\n\");\n  invocation.open([\"sprint-12\"]);\n});\n",
    );
    let ran = sandbox.run(&["tool"]);
    window_failed(&ran);
    assert_eq!(ran.out, "opening\n");
}

#[test]
fn a_command_cannot_open_a_screen_its_plugin_does_not_offer() {
    let ran = installed("tx.command((invocation: Invocation) => { invocation.open(); });\n")
        .run(&["tool"]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        "tx: tool failed: index.ts:1:53: Error: invocation.open was called, but the plugin offers no screen to open\n"
    );
}

#[test]
fn a_screen_only_plugin_opens_the_application_with_its_arguments() {
    let ran = installed("tx.mount({ view: () => ({ type: \"text\", text: \"board\" }) });\n")
        .run(&["tool", "sprint-12"]);
    window_failed(&ran);
    assert_eq!(ran.out, "");
}

fn executing(source: &str) -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "tool", "entry": "index.ts", "capabilities": {"exec": ["cat"]}}"#,
        &[("index.ts", source)],
    );
    let approved = sandbox.run(&["marketplace", "approve", "tools", "--approve"]);
    assert_eq!(approved.code, Some(0), "{approved:?}");
    sandbox
}

#[test]
fn input_is_read_only_when_the_command_asks_so_a_fast_producer_is_held_back() {
    let sandbox = installed(
        "tx.command(async (invocation: Invocation) => {\n  await invocation.read();\n  invocation.out(\"read\\n\");\n  await tx.sleep(500);\n  return 0;\n});\n",
    );
    let mut child = sandbox.spawn(&["tool"]);
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let producer = thread::spawn(move || {
        let block = vec![b'x'; 64 * 1024];
        let mut written = 0_usize;
        while stdin.write_all(&block).is_ok() {
            written += block.len();
        }
        written
    });
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("the command reads once");
    assert_eq!(line, "read\n");
    assert_eq!(child.wait().expect("tx exits").code(), Some(0));
    let written = producer.join().expect("the producer stops");
    assert!(
        written < 1024 * 1024,
        "{written} bytes were taken from the pipe"
    );
}

#[test]
fn a_program_attached_after_a_read_receives_the_input_the_command_did_not_read() {
    let sandbox = executing(
        "tx.command(async (invocation: Invocation) => {\n  const first = await invocation.read();\n  invocation.out(`got ${first ?? \"\"}`);\n  const ran = await tx.exec({ program: \"cat\", attach: true });\n  return ran.status ?? 1;\n});\n",
    );
    let mut child = sandbox.spawn(&["tool"]);
    let mut stdin = child.stdin.take().expect("stdin is piped");
    stdin
        .write_all(b"first\n")
        .expect("the first line is written");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let mut line = String::new();
    stdout
        .read_line(&mut line)
        .expect("the command reads the first line");
    assert_eq!(line, "got first\n");
    stdin.write_all(b"rest\n").expect("the rest is written");
    drop(stdin);
    let mut rest = String::new();
    stdout
        .read_to_string(&mut rest)
        .expect("the program writes");
    assert_eq!(rest, "rest\n");
    assert_eq!(child.wait().expect("tx exits").code(), Some(0));
}
