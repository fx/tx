use std::{
    ffi::OsStr,
    fs,
    io::{Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, PermissionsExt, symlink},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process,
    sync::mpsc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::support::{Ran, Sandbox, Served, exited, plugin};

const STARTED: &str = "void tx.storage.write(\"started\", true);\nlet presses = 0;\ntx.mount({\n  view: () => ({ type: \"text\", text: `Enter pressed ${presses} times` }),\n  key: (key: Key) => {\n    if (key.key === \"enter\") {\n      presses += 1;\n    }\n  },\n});\n";

const SPINNING: &str = "let presses = 0;\ntx.mount({\n  view: () => ({\n    type: \"col\",\n    children: [\n      { type: \"text\", text: `Enter pressed ${presses} times` },\n      { type: \"spinner\" },\n    ],\n  }),\n  key: (key: Key) => {\n    if (key.key === \"enter\") {\n      presses += 1;\n    }\n  },\n});\n";

const SLOW: &str = "const typed: string[] = [];\ntx.mount({\n  view: (size: Size) => ({\n    type: \"col\",\n    children: [\n      { type: \"text\", text: `keys ${typed.join(\"\")}` },\n      { type: \"text\", text: `size ${size.columns}x${size.rows}` },\n    ],\n  }),\n  key: (key: Key) => {\n    const until = Date.now() + 200;\n    while (Date.now() < until) {}\n    typed.push(key.key);\n  },\n  paste: (text: string) => {\n    typed.push(`[${text}]`);\n  },\n});\n";

fn installed() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &format!(
            r#"{{"name": "started", "entry": "started.ts", "capabilities": {{"storage": true}}}}, {}, {}"#,
            plugin("spinning", "spinning.ts"),
            plugin("slow", "slow.ts")
        ),
        &[
            ("started.ts", STARTED),
            ("spinning.ts", SPINNING),
            ("slow.ts", SLOW),
        ],
    );
    sandbox.approved("tools");
    sandbox
}

fn started(sandbox: &Sandbox) -> bool {
    sandbox
        .data()
        .join("tx/storage/tools/started/started.json")
        .exists()
}

fn raw(socket: &Path, line: &[u8]) -> String {
    let mut stream = UnixStream::connect(socket).expect("the socket answers");
    stream.write_all(line).expect("the line is sent");
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .expect("the reply is read to its end");
    reply
}

fn refused(ran: &Ran, path: &Path) {
    assert_eq!(ran.code, Some(1), "{ran:?}");
    let named = format!("tx: cannot serve {}: ", path.display());
    assert!(ran.err.starts_with(&named), "{ran:?}");
    assert_eq!(ran.out, "");
}

fn unique() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a time after the epoch")
        .as_nanos();
    format!("tx-drive-{}-{nanos}.sock", process::id())
}

#[test]
fn drive_explains_its_usage_and_refuses_what_it_cannot_send() {
    let sandbox = Sandbox::new();
    for args in [
        &["drive"][..],
        &["drive", "serve"],
        &["drive", "send", "x.sock"],
        &["drive", "bogus", "x"],
    ] {
        let ran = sandbox.run(args);
        assert_eq!(ran.code, Some(1), "{args:?}: {ran:?}");
        assert!(
            ran.err.starts_with("usage: tx drive serve <socket>"),
            "{ran:?}"
        );
        assert_eq!(ran.out, "");
    }
    let ran = sandbox.run(&["drive", "--help"]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    assert!(
        ran.out.starts_with("usage: tx drive serve <socket>"),
        "{ran:?}"
    );
    let ran: Ran = sandbox
        .command(&["drive", "send", "x.sock", "type"])
        .arg(OsStr::from_bytes(b"\xff"))
        .output()
        .expect("tx runs")
        .into();
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (Some(1), "tx: the command to send is not valid UTF-8\n")
    );
    let ran = sandbox.run(&["drive", "send", "nothing.sock", "screen"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(
        ran.err.starts_with("tx: nothing answers at nothing.sock: "),
        "{ran:?}"
    );
    assert!(!sandbox.path("work/nothing.sock").exists());
}

#[test]
fn send_prints_the_reply_and_exits_1_for_busy_and_error() {
    let served = installed().serve(&["slow"]);
    assert_eq!(
        served.screen(),
        format!("keys\nsize 80x24\n{}", "\n".repeat(22))
    );
    let ran = served.send(&["size", "0", "24"]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(1), "", "tx: 0 is outside 1 to 1000\n")
    );
    assert_eq!(served.ok(&["type", "abcdefghij"]), "");
    let ran = served.send(&["wait", "0", "0"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert_eq!(ran.err, "tx: the screen did not settle in time\n");
    assert!(ran.out.starts_with("keys"), "{ran:?}");
    let screen = served.ok(&["wait", "250", "10000"]);
    assert!(screen.starts_with("keys abcdefghij\n"), "{screen}");
}

#[test]
fn a_command_that_is_refused_is_answered_with_an_error_and_changes_nothing() {
    let served = installed().serve(&["slow"]);
    served.screen();
    served.ok(&["stats"]);
    assert_eq!(
        raw(&served.socket, b"key enter hyper\n"),
        "error unknown modifier \"hyper\"\n"
    );
    assert_eq!(
        raw(&served.socket, b"size 0 24\n"),
        "error 0 is outside 1 to 1000\n"
    );
    assert_eq!(
        raw(&served.socket, b"paste a\\qb\n"),
        "error \\q is not an escape: write \\\\, \\n, \\r or \\t\n"
    );
    let screen = served.screen();
    assert!(screen.starts_with("keys\nsize 80x24\n"), "{screen}");
    assert_eq!(
        served.ok(&["stats"]).lines().next(),
        Some("updates 0 gap 0.0 pending 0")
    );
}

#[test]
fn a_file_a_link_or_a_live_socket_in_the_way_is_left_alone() {
    let sandbox = installed();
    let runtime = sandbox.runtime();
    let notes = runtime.join("notes.sock");
    fs::write(&notes, "kept").expect("a file in the way");
    let target = runtime.join("target");
    fs::write(&target, "the target").expect("a link's target");
    let link = runtime.join("link.sock");
    symlink(&target, &link).expect("a link in the way");
    let live = runtime.join("live.sock");
    let other = Sandbox::new();
    other.marketplace(
        "tools",
        &plugin("spinning", "spinning.ts"),
        &[("spinning.ts", SPINNING)],
    );
    let serving = Served::at(other, live.clone(), &["spinning"]);
    serving.ok(&["wait", "0"]);
    for path in [&notes, &link, &live] {
        let ran = exited(&sandbox, path, &["started"]);
        refused(&ran, path);
    }
    assert!(!started(&sandbox));
    assert_eq!(fs::read_to_string(&notes).expect("the file"), "kept");
    assert_eq!(fs::read_link(&link).expect("the link"), target);
    assert_eq!(
        fs::read_to_string(&target).expect("the target"),
        "the target"
    );
    assert!(
        serving
            .ok(&["screen"])
            .starts_with("Enter pressed 0 times\n")
    );
}

#[test]
fn a_directory_others_can_change_is_refused_and_nothing_is_created_in_it() {
    let sandbox = installed();
    let in_tmp = Path::new("/tmp").join(unique());
    let ran = exited(&sandbox, &in_tmp, &["started"]);
    refused(&ran, &in_tmp);
    assert!(
        ran.err
            .ends_with(": the directory /tmp is not owned by you\n"),
        "{ran:?}"
    );
    assert!(!in_tmp.exists());
    let shared = sandbox.path("shared");
    fs::create_dir(&shared).expect("a shared directory");
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o770)).expect("its group can write");
    let socket = shared.join("tx.sock");
    let ran = exited(&sandbox, &socket, &["started"]);
    refused(&ran, &socket);
    assert!(
        ran.err.contains("can be written by its group or others"),
        "{ran:?}"
    );
    assert_eq!(fs::read_dir(&shared).expect("the directory").count(), 0);
    assert!(!started(&sandbox));
}

#[test]
fn a_stale_socket_is_replaced_by_one_only_its_owner_can_use() {
    let sandbox = installed();
    let socket = sandbox.runtime().join("tx.sock");
    drop(UnixListener::bind(&socket).expect("a socket left behind"));
    let served = Served::at(sandbox, socket, &["started"]);
    assert!(served.screen().starts_with("Enter pressed 0 times\n"));
    let metadata = fs::symlink_metadata(&served.socket).expect("the socket");
    assert!(metadata.file_type().is_socket());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_directory_moved_while_serving_does_not_redirect_the_removal() {
    let sandbox = installed();
    let real = sandbox.path("real");
    let elsewhere = sandbox.path("elsewhere");
    for directory in [&real, &elsewhere] {
        fs::create_dir(directory).expect("a directory");
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
            .expect("the user's alone");
    }
    let stale = elsewhere.join("tx.sock");
    drop(UnixListener::bind(&stale).expect("a stale socket elsewhere"));
    let run = sandbox.path("run");
    symlink(&real, &run).expect("a link to the real directory");
    let mut served = Served::at(sandbox, run.join("tx.sock"), &["started"]);
    served.screen();
    fs::remove_file(&run).expect("the link is removed");
    symlink(&elsewhere, &run).expect("the link now points elsewhere");
    let path = real.join("tx.sock").display().to_string();
    let quit = served.sandbox.run(&["drive", "send", &path, "quit"]);
    assert_eq!(quit.code, Some(0), "{quit:?}");
    assert_eq!(served.exited().code, Some(0));
    assert!(!real.join("tx.sock").exists());
    let left = fs::symlink_metadata(&stale).expect("the other socket is left");
    assert!(left.file_type().is_socket());
}

#[test]
fn stalled_clients_stall_no_one() {
    let mut served = installed().serve(&["spinning"]);
    served.ok(&["wait", "0"]);
    let mut partial = UnixStream::connect(&served.socket).expect("the socket answers");
    partial.write_all(b"scr").expect("part of a line");
    served.ok(&["size", "1000", "1000"]);
    served.ok(&["key", "x"]);
    assert_eq!(served.ok(&["wait", "0"]).lines().count(), 1000);
    let mut unread = UnixStream::connect(&served.socket).expect("the socket answers");
    unread.write_all(b"screen\n").expect("the line is sent");
    assert_eq!(served.ok(&["key", "enter"]), "");
    assert!(
        served
            .ok(&["wait", "0"])
            .starts_with("Enter pressed 1 times\n")
    );
    assert_eq!(served.ok(&["quit"]), "");
    let ran = served.exited();
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    assert!(!served.socket.exists());
}

#[test]
fn a_client_that_leaves_during_a_wait_changes_nothing() {
    let served = installed().serve(&["spinning"]);
    served.ok(&["wait", "0"]);
    let mut leaving = UnixStream::connect(&served.socket).expect("the socket answers");
    leaving
        .write_all(b"wait 250 60000\n")
        .expect("the wait is sent");
    thread::sleep(Duration::from_millis(100));
    drop(leaving);
    let screen = served.ok(&["screen"]);
    assert!(screen.starts_with("Enter pressed 0 times\n"), "{screen}");
}

fn waiting(socket: PathBuf, line: &'static str, done: mpsc::Sender<(&'static str, String)>) {
    thread::spawn(move || {
        let reply = raw(&socket, line.as_bytes());
        drop(done.send((line, reply)));
    });
}

#[test]
fn a_wait_holds_no_other_command_and_each_wait_is_answered_on_its_own() {
    let served = installed().serve(&["spinning"]);
    served.ok(&["wait", "0"]);
    let (done, replies) = mpsc::channel();
    waiting(served.socket.clone(), "wait 250 5000\n", done.clone());
    thread::sleep(Duration::from_millis(100));
    assert!(
        served
            .ok(&["screen"])
            .starts_with("Enter pressed 0 times\n")
    );
    assert_eq!(served.ok(&["key", "enter"]), "");
    assert_eq!(served.ok(&["effects"]), "");
    waiting(served.socket.clone(), "wait 250 1000\n", done);
    let (first, reply) = replies.recv().expect("a wait is answered");
    assert_eq!(first, "wait 250 1000\n");
    assert!(
        reply.starts_with("busy\nEnter pressed 1 times\n"),
        "{reply}"
    );
    let (second, reply) = replies.recv().expect("the other wait is answered");
    assert_eq!(second, "wait 250 5000\n");
    assert!(
        reply.starts_with("busy\nEnter pressed 1 times\n"),
        "{reply}"
    );
}
