#![cfg(target_os = "linux")]

use std::{
    cell::RefCell,
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    os::unix::fs::symlink,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use rustix::{
    io::Errno,
    process::{Pid, WaitOptions, set_child_subreaper, test_kill_process_group, waitpgid},
};
use tx_plugin::{
    Desktop, Ending, Grant, Invocation, Limits, OUTPUT_BOUND, Plugin, Streams, Terminal, Value,
};

const ROLE: &str = "TX_OVERRUN_ROLE";
const RECORD: &str = "TX_OVERRUN_RECORD";
const FLOOD: &str = "tx-overrun-flood";
const TEST: &str =
    "a_program_whose_descendant_holds_its_pipes_is_stopped_with_its_group_on_an_overrun";
const GONE: &str = "the group is gone";
const PLUGIN: &str = r#"
tx.command(async (invocation) => {
  try {
    await tx.exec({ program: "PROGRAM", args: ["TEST", "--exact", "--nocapture"] });
    invocation.out("resolved");
  } catch (error) {
    invocation.out((error as Error).message);
  }
});
"#;

#[derive(Clone, Default)]
struct Recorded(Rc<RefCell<String>>);

impl Streams for Recorded {
    fn out(&mut self, text: &str) {
        self.0.borrow_mut().push_str(text);
    }

    fn err(&mut self, text: &str) {
        self.0.borrow_mut().push_str(text);
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        self.0.borrow_mut().push_str(&request.to_string());
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

fn linger() -> ! {
    loop {
        thread::park();
    }
}

fn flood() -> ! {
    let record = env::var_os(RECORD).expect("a record path");
    let mut descendant = Command::new(env::current_exe().expect("this program"))
        .args([TEST, "--exact"])
        .env(ROLE, "linger")
        .stdout(Stdio::null())
        .spawn()
        .expect("the descendant starts");
    fs::write(
        record,
        format!("{} {}", std::process::id(), descendant.id()),
    )
    .expect("the record is written");
    let chunk = vec![b'x'; 64 * 1024];
    let mut out = io::stdout().lock();
    let mut written = 0;
    while written <= 2 * OUTPUT_BOUND {
        if out.write_all(&chunk).is_err() {
            break;
        }
        written += chunk.len();
    }
    drop(out.flush());
    drop(descendant.wait());
    linger()
}

fn host() {
    set_child_subreaper(rustix::process::getpid().into())
        .expect("orphans are reparented to this process");
    let market = tempfile::tempdir().expect("a marketplace");
    fs::write(
        market.path().join("index.ts"),
        PLUGIN.replace("PROGRAM", FLOOD).replace("TEST", TEST),
    )
    .expect("the entry is written");
    let mut isolate = Desktop::new("3.0.0-test", Limits::default())
        .start(&Plugin {
            marketplace: market.path().to_path_buf(),
            entry: Some(String::from("index.ts")),
            grant: Grant {
                exec: vec![FLOOD.to_owned()],
                ..Grant::default()
            },
            ..Plugin::default()
        })
        .expect("the plugin starts");
    let recorded = Recorded::default();
    let started = Instant::now();
    let ending = isolate
        .command(
            &Invocation {
                args: Vec::new(),
                cwd: String::from("/"),
                terminal: Terminal::default(),
            },
            Box::new(recorded.clone()),
        )
        .expect("the command runs");
    let took = started.elapsed();
    assert_eq!(ending, Ending::Status(0));
    assert_eq!(
        *recorded.0.borrow(),
        format!(
            "tx.exec failed: \"{FLOOD}\" wrote more than {OUTPUT_BOUND} bytes to one stream, and was stopped"
        )
    );
    assert!(took < Duration::from_secs(10), "the call took {took:?}");
    let record = fs::read_to_string(env::var_os(RECORD).expect("a record path"))
        .expect("the program recorded its group");
    let group: Vec<i32> = record
        .split(' ')
        .map(|pid| pid.parse().expect("a process id"))
        .collect();
    let leader = Pid::from_raw(group[0]).expect("a group leader");
    while waitpgid(leader, WaitOptions::empty()).is_ok() {}
    assert_eq!(test_kill_process_group(leader), Err(Errno::SRCH));
    print!("{GONE}");
}

#[test]
fn a_program_whose_descendant_holds_its_pipes_is_stopped_with_its_group_on_an_overrun() {
    let argv0 = env::args_os().next().unwrap_or_default();
    if PathBuf::from(argv0).ends_with(FLOOD) {
        flood();
    }
    match env::var(ROLE).as_deref() {
        Ok("linger") => linger(),
        Ok("host") => return host(),
        _ => {}
    }
    let bin = tempfile::tempdir().expect("a directory on PATH");
    symlink(
        env::current_exe().expect("this program"),
        bin.path().join(FLOOD),
    )
    .expect("the fixture is linked");
    let mut path = OsString::from(bin.path());
    path.push(":");
    path.push(env::var_os("PATH").unwrap_or_default());
    let output = Command::new(env::current_exe().expect("this program"))
        .args([TEST, "--exact", "--nocapture"])
        .env(ROLE, "host")
        .env(RECORD, bin.path().join("record"))
        .env("PATH", path)
        .output()
        .expect("the host runs");
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && printed.contains(GONE),
        "{printed}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
