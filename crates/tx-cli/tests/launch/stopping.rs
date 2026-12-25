use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read},
    os::unix::process::ExitStatusExt,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use rustix::{
    process::{Pid, Signal, kill_process},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
};
use tx_plugin::Value;

use crate::support::Sandbox;

const VAULT: &str = "tx.provide({ keep: async (_call: Call, value: string) => { await tx.storage.write(\"kept\", value); return value; } });\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n";

fn installed(tool: &str) -> Sandbox {
    let sandbox = Sandbox::in_memory();
    sandbox.marketplace(
        "tools",
        r#"{"name": "tool", "entry": "tool.ts", "capabilities": {"storage": true, "exec": ["cat"]}, "uses": {"vault": "^1.0.0"}}, {"name": "vault", "entry": "vault.ts", "provides": {"version": "1.0.0"}, "capabilities": {"storage": true}}"#,
        &[("tool.ts", tool), ("vault.ts", VAULT)],
    );
    let approved = sandbox.run(&["marketplace", "approve", "tools", "--approve"]);
    assert_eq!(approved.code, Some(0), "{approved:?}");
    sandbox
}

fn stored(sandbox: &Sandbox, plugin: &str, key: &str) -> Option<Value> {
    let path = sandbox
        .data()
        .join(format!("tx/storage/tools/{plugin}/{key}.json"));
    let text = fs::read_to_string(path).ok()?;
    Some(serde_json::from_str(&text).expect("a stored value is JSON"))
}

fn ready(child: &mut Child) -> (BufReader<ChildStdout>, Option<ChildStdin>) {
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("the command is ready");
    assert_eq!(line, "ready\n");
    (stdout, child.stdin.take())
}

fn errors(child: &mut Child) -> String {
    let mut text = String::new();
    child
        .stderr
        .take()
        .expect("stderr is piped")
        .read_to_string(&mut text)
        .expect("stderr is read");
    text
}

const WAITING: &str = "type Vault = { keep: (value: string) => Promise<string> };\nconst vault = tx.use<Vault>(\"vault\");\ntx.command(async (invocation: Invocation) => {\n  await vault.keep(\"kept\");\n  invocation.out(\"ready\\n\");\n  await invocation.read();\n  return 0;\n});\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n";

#[test]
fn a_command_saves_in_its_stop_handler_and_exits_with_its_own_status() {
    let sandbox = installed(
        "tx.command(async () => 3);\ntx.stopping(async () => { await tx.storage.write(\"draft\", \"saved\"); });\n",
    );
    let ran = sandbox.run(&["tool"]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(3), ""), "{ran:?}");
    assert_eq!(
        stored(&sandbox, "tool", "draft"),
        Some(Value::from("saved"))
    );
    assert_eq!(stored(&sandbox, "vault", "stopped"), None);
}

#[test]
fn a_signal_during_a_command_notifies_it_and_the_provider_it_called_and_sets_the_status() {
    for (signal, status) in [(Signal::INT, 130), (Signal::TERM, 143)] {
        let sandbox = installed(WAITING);
        let mut child = sandbox.spawn(&["tool"]);
        let _streams = ready(&mut child);
        kill_process(Pid::from_child(&child), signal).expect("the signal is sent");
        let exited = child.wait().expect("tx exits");
        assert_eq!(exited.code(), Some(status));
        assert_eq!(errors(&mut child), "");
        assert_eq!(stored(&sandbox, "tool", "stopped"), Some(Value::Bool(true)));
        assert_eq!(stored(&sandbox, "vault", "kept"), Some(Value::from("kept")));
        assert_eq!(
            stored(&sandbox, "vault", "stopped"),
            Some(Value::Bool(true))
        );
    }
}

#[test]
fn a_second_signal_ends_the_wait_once_the_write_taken_up_has_landed() {
    let sandbox = Sandbox::in_memory();
    let fifo = sandbox.path("signal.fifo");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let tool = format!(
        "tx.command(async (invocation: Invocation) => {{\n  invocation.out(\"ready\\n\");\n  await invocation.read();\n  return 0;\n}});\ntx.stopping(async () => {{\n  void tx.storage.write(\"draft\", \"saved\");\n  await tx.exec({{ program: \"cat\", args: [{}] }});\n}});\n",
        serde_json::to_string(&fifo).expect("the path is JSON")
    );
    let sandbox = reinstalled(sandbox, &tool);
    let mut child = sandbox.spawn(&["tool"]);
    let _streams = ready(&mut child);
    kill_process(Pid::from_child(&child), Signal::TERM).expect("the signal is sent");
    let writer = OpenOptions::new()
        .write(true)
        .open(&fifo)
        .expect("the handler opens the pipe");
    kill_process(Pid::from_child(&child), Signal::TERM).expect("the signal is sent again");
    let exited = child.wait().expect("tx exits");
    drop(writer);
    assert_eq!(exited.code(), Some(143));
    assert_eq!(errors(&mut child), "tx: tool did not finish stopping\n");
    assert_eq!(
        stored(&sandbox, "tool", "draft"),
        Some(Value::from("saved"))
    );
}

fn reinstalled(sandbox: Sandbox, tool: &str) -> Sandbox {
    sandbox.marketplace(
        "tools",
        r#"{"name": "tool", "entry": "tool.ts", "capabilities": {"storage": true, "exec": ["cat"]}}"#,
        &[("tool.ts", tool)],
    );
    let approved = sandbox.run(&["marketplace", "approve", "tools", "--approve"]);
    assert_eq!(approved.code, Some(0), "{approved:?}");
    sandbox
}

#[test]
fn a_handler_that_throws_leaves_the_status_and_writes_one_line() {
    let sandbox = installed(
        "tx.command(() => 0);\ntx.stopping(() => { throw new Error(\"disk full\"); });\n",
    );
    let ran = sandbox.run(&["tool"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.err.lines().count(), 1, "{ran:?}");
    assert!(
        ran.err.starts_with("tx: tool failed while stopping: "),
        "{ran:?}"
    );
    assert!(ran.err.contains("disk full"), "{ran:?}");
}

const STOP_BEGUN: &str = "let begin = (): void => {};\nconst begun = new Promise<void>((resolve) => { begin = resolve; });\ntx.stopping(async () => { begin(); await tx.sleep(400); });\n";

fn settling_once_stopping(settled: &str) -> Sandbox {
    installed(&format!(
        "{STOP_BEGUN}tx.command(async (invocation: Invocation) => {{\n  void tx.sleep(60000);\n  invocation.out(\"ready\\n\");\n  await begun;\n  {settled}\n}});\n"
    ))
}

#[test]
fn a_command_that_rejects_after_a_signal_began_the_stop_keeps_the_signals_status() {
    let sandbox = settling_once_stopping("throw new Error(\"late\");");
    let mut child = sandbox.spawn(&["tool"]);
    let _streams = ready(&mut child);
    kill_process(Pid::from_child(&child), Signal::TERM).expect("the signal is sent");
    let exited = child.wait().expect("tx exits");
    let said = errors(&mut child);
    assert_eq!(exited.code(), Some(143), "{said}");
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(
        said.starts_with("tx: tool failed while stopping: "),
        "{said}"
    );
    assert!(said.contains("late"), "{said}");
}

#[test]
fn a_command_that_fails_notifies_the_providers_it_called_but_not_its_own_plugin() {
    let sandbox = installed(
        "type Vault = { keep: (value: string) => Promise<string> };\nconst vault = tx.use<Vault>(\"vault\");\ntx.command(async () => {\n  await vault.keep(\"kept\");\n  throw new Error(\"broken\");\n});\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n",
    );
    let ran = sandbox.run(&["tool"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(ran.err.starts_with("tx: tool failed: "), "{ran:?}");
    assert_eq!(ran.err.lines().count(), 1, "{ran:?}");
    assert_eq!(stored(&sandbox, "tool", "stopped"), None);
    assert_eq!(
        stored(&sandbox, "vault", "stopped"),
        Some(Value::Bool(true))
    );
}

#[test]
fn a_host_command_keeps_the_default_effect_of_sigint() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "tool", "entry": "tool.ts", "capabilities": {"storage": true}}"#,
        &[("tool.ts", "tx.command(() => 0);\n")],
    );
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pseudo-terminal");
    grantpt(&master).expect("the terminal is granted");
    unlockpt(&master).expect("the terminal is unlocked");
    let name = ptsname(&master, Vec::new()).expect("the terminal has a name");
    let secondary =
        File::open(Path::new(name.to_string_lossy().as_ref())).expect("the terminal opens");
    let mut child = sandbox
        .command(&["marketplace", "approve", "tools"])
        .stdin(Stdio::from(secondary))
        .spawn()
        .expect("tx starts");
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let mut asked = Vec::new();
    let mut byte = [0; 1];
    while !String::from_utf8_lossy(&asked).contains("Approve? [y/N] ") {
        let read = stdout.read(&mut byte).expect("the prompt is read");
        assert_eq!(read, 1, "{}", String::from_utf8_lossy(&asked));
        asked.push(byte[0]);
    }
    kill_process(Pid::from_child(&child), Signal::INT).expect("the interrupt is sent");
    let exited = child.wait().expect("tx exits");
    assert_eq!(exited.signal(), Some(Signal::INT.as_raw()));
    drop(master);
}

#[test]
fn what_a_command_settles_to_after_a_signal_never_sets_the_status() {
    for (returned, lines) in [("0", 0), ("\"not a status\"", 1)] {
        let sandbox = settling_once_stopping(&format!("return {returned};"));
        let mut child = sandbox.spawn(&["tool"]);
        let _streams = ready(&mut child);
        kill_process(Pid::from_child(&child), Signal::TERM).expect("the signal is sent");
        let exited = child.wait().expect("tx exits");
        let said = errors(&mut child);
        assert_eq!(exited.code(), Some(143), "{said}");
        assert_eq!(said.lines().count(), lines, "{said}");
        assert!(
            said.lines()
                .all(|line| line.starts_with("tx: tool failed while stopping: ")),
            "{said}"
        );
    }
}

const UNTIL_STOPPING: &str = "const stopping = (): boolean => {\n  try {\n    tx.clipboard.write(\"\");\n    return false;\n  } catch (error) {\n    return String(error).includes(\"tx is stopping the plugin\");\n  }\n};\nawait tx.exec({ program: \"cat\", args: [FIFO] });\nfor (let left = 1000; !stopping(); left -= 1) {\n  if (left === 0) {\n    throw new Error(\"the stop did not begin\");\n  }\n  await tx.sleep(10);\n}\n";

fn evaluating(tool: &str) -> (Sandbox, std::path::PathBuf) {
    let sandbox = Sandbox::in_memory();
    let fifo = sandbox.path("evaluating.fifo");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let path = serde_json::to_string(&fifo).expect("the path is JSON");
    let tool = format!("{}{tool}", UNTIL_STOPPING.replace("FIFO", &path));
    sandbox.marketplace(
        "tools",
        r#"{"name": "tool", "entry": "tool.ts", "capabilities": {"storage": true, "clipboard": true, "exec": ["cat"]}, "uses": {"vault": "^1.0.0"}}, {"name": "vault", "entry": "vault.ts", "provides": {"version": "1.0.0"}, "capabilities": {"storage": true}}"#,
        &[("tool.ts", &tool), ("vault.ts", VAULT)],
    );
    let approved = sandbox.run(&["marketplace", "approve", "tools", "--approve"]);
    assert_eq!(approved.code, Some(0), "{approved:?}");
    (sandbox, fifo)
}

fn signalled_while_evaluating(tool: &str, signal: Signal) -> (Sandbox, Option<i32>, String) {
    let (sandbox, fifo) = evaluating(tool);
    let mut child = sandbox.spawn(&["tool"]);
    let writer = OpenOptions::new()
        .write(true)
        .open(&fifo)
        .expect("the entry module opens the pipe");
    kill_process(Pid::from_child(&child), signal).expect("the signal is sent");
    drop(writer);
    let exited = child.wait().expect("tx exits");
    let said = errors(&mut child);
    (sandbox, exited.code(), said)
}

const FAILING_ENTRY: &str = "tx.command(() => 0);\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\nthrow new Error(\"late\");\n";

#[test]
fn a_signal_during_an_entry_module_that_then_fails_sets_the_status_and_writes_one_line() {
    for (signal, status) in [(Signal::INT, 130), (Signal::TERM, 143)] {
        let (sandbox, code, said) = signalled_while_evaluating(FAILING_ENTRY, signal);
        assert_eq!(code, Some(status), "{said}");
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(
            said.starts_with("tx: tool failed while stopping: "),
            "{said}"
        );
        assert!(said.contains("late"), "{said}");
        assert_eq!(stored(&sandbox, "tool", "stopped"), None);
    }
}

const SCREEN_ENTRY: &str = "tx.mount({ view: () => ({ type: \"text\", text: \"screen\" }) });\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n";

#[test]
fn a_signal_while_a_plugin_without_a_command_starts_stops_it_without_opening_a_window() {
    let (sandbox, code, said) = signalled_while_evaluating(SCREEN_ENTRY, Signal::INT);
    assert_eq!(code, Some(130), "{said}");
    assert_eq!(said, "");
    assert_eq!(stored(&sandbox, "tool", "stopped"), Some(Value::Bool(true)));
}

fn signalled_during_the_stop(
    command: &str,
    before: Option<Signal>,
    during: Signal,
) -> (Option<i32>, String) {
    let sandbox = Sandbox::new();
    let fifo = sandbox.path("stopping.fifo");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let tool = format!(
        "tx.command({command});\ntx.stopping(async () => {{\n  await tx.exec({{ program: \"cat\", args: [{}] }});\n}});\n",
        serde_json::to_string(&fifo).expect("the path is JSON")
    );
    let sandbox = reinstalled(sandbox, &tool);
    let mut child = sandbox.spawn(&["tool"]);
    let streams = before.map(|signal| {
        let streams = ready(&mut child);
        kill_process(Pid::from_child(&child), signal).expect("the first signal is sent");
        streams
    });
    let writer = OpenOptions::new()
        .write(true)
        .open(&fifo)
        .expect("the handler opens the pipe");
    kill_process(Pid::from_child(&child), during).expect("the signal is sent");
    let exited = child.wait().expect("tx exits");
    drop(writer);
    drop(streams);
    (exited.code(), errors(&mut child))
}

#[test]
fn a_signal_during_the_stop_after_a_command_ends_sets_the_status() {
    let (code, said) = signalled_during_the_stop("() => 0", None, Signal::TERM);
    assert_eq!(code, Some(143), "{said}");
    assert_eq!(said, "tx: tool did not finish stopping\n");
}

#[test]
fn the_first_of_two_signals_sets_the_status() {
    let (code, said) = signalled_during_the_stop(
        "async (invocation: Invocation) => {\n  invocation.out(\"ready\\n\");\n  await invocation.read();\n  return 0;\n}",
        Some(Signal::INT),
        Signal::TERM,
    );
    assert_eq!(code, Some(130), "{said}");
    assert_eq!(said, "tx: tool did not finish stopping\n");
}

const COMMAND_ENTRY: &str = "tx.command(async () => { await tx.storage.write(\"ran\", true); return 0; });\ntx.stopping(async () => { await tx.storage.write(\"stopped\", true); });\n";

#[test]
fn a_signal_while_a_command_plugin_starts_stops_it_without_running_the_command() {
    let (sandbox, code, said) = signalled_while_evaluating(COMMAND_ENTRY, Signal::INT);
    assert_eq!(code, Some(130), "{said}");
    assert_eq!(said, "");
    assert_eq!(stored(&sandbox, "tool", "ran"), None);
    assert_eq!(stored(&sandbox, "tool", "stopped"), Some(Value::Bool(true)));
}
