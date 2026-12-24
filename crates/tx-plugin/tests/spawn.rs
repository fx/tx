use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Desktop, DesktopIsolate, Ending, Grant, Invocation, Limits, OUTPUT_BOUND, Offer, Plugin,
    QUEUED_BOUND, Reply, Streams, Terminal,
};

const PRELUDE: &str = r#"
const settled = (promise: Promise<unknown>): Promise<unknown> =>
  promise.then((value) => value === undefined ? "resolved" : value, (error) => `${error.name}: ${error.message}`);
const big = (length: number): Uint8Array => new Uint8Array(length).fill(97);
"#;

#[derive(Clone, Default)]
struct Recorded(Rc<RefCell<Vec<String>>>);

impl Streams for Recorded {
    fn out(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }

    fn err(&mut self, text: &str) {
        self.0.borrow_mut().push(format!("err: {text}"));
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        self.0.borrow_mut().push(format!("print: {request}"));
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

struct Rig {
    isolate: DesktopIsolate,
    woken: mpsc::Receiver<()>,
    place: TempDir,
    _market: TempDir,
}

fn granted(programs: &[&str]) -> Grant {
    Grant {
        exec: programs.iter().map(|&program| program.to_owned()).collect(),
        ..Grant::default()
    }
}

fn rig(grant: Grant, source: &str) -> Rig {
    let market = tempfile::tempdir().expect("a temporary directory");
    fs::write(market.path().join("index.ts"), format!("{PRELUDE}{source}"))
        .expect("the entry is written");
    let (wake, woken) = mpsc::channel();
    let isolate = Desktop::new("3.0.0-test", Limits::default())
        .serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        )
        .start(&Plugin {
            marketplace: market.path().to_path_buf(),
            entry: Some(String::from("index.ts")),
            grant,
            ..Plugin::default()
        })
        .expect("the plugin starts");
    Rig {
        isolate,
        woken,
        place: tempfile::tempdir().expect("a temporary directory"),
        _market: market,
    }
}

impl Rig {
    fn place(&self) -> PathBuf {
        self.place
            .path()
            .canonicalize()
            .expect("the directory resolves")
    }

    fn command(&mut self) -> Value {
        let recorded = Recorded::default();
        let place = self.place().display().to_string();
        let ending = self
            .isolate
            .command(
                &Invocation {
                    args: vec![place],
                    cwd: String::from("/"),
                    terminal: Terminal::default(),
                },
                Box::new(recorded.clone()),
            )
            .expect("the command runs");
        assert_eq!(ending, Ending::Status(0));
        let lines = recorded.0.borrow().clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        serde_json::from_str(&lines[0]).expect("JSON")
    }

    fn key(&mut self, key: &str) -> Result<Reply, tx_plugin::Failure> {
        let place = self.place().display().to_string();
        let reply = self.isolate.call(
            Offer::Screen,
            "key",
            &[json!({ "key": key, "place": place })],
        )?;
        if reply == Reply::Waiting {
            self.woken.recv().expect("a capability completes");
            assert_eq!(self.isolate.resume(), Ok(true));
        }
        Ok(reply)
    }
}

fn ran(programs: &[&str], body: &str) -> Value {
    let mut rig = rig(
        granted(programs),
        &format!(
            "tx.command(async (invocation) => {{\n  const place = invocation.args[0];\n  const outcome = await (async () => {{\n{body}\n  }})().then((ok) => ({{ ok }}), (error) => ({{ error: `${{error.name}}: ${{error.message}}` }}));\n  invocation.out(JSON.stringify(outcome));\n  return 0;\n}});\n"
        ),
    );
    rig.command()
}

fn running_in(place: &Path) -> usize {
    fs::read_dir("/proc")
        .expect("the process list is read")
        .flatten()
        .filter(|entry| fs::read_link(entry.path().join("cwd")).is_ok_and(|cwd| cwd == place))
        .count()
}

fn gone(place: &Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while running_in(place) > 0 {
        assert!(
            Instant::now() < deadline,
            "a program still runs in {}",
            place.display()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn bytes_and_text_written_in_pieces_reach_the_program_in_order() {
    assert_eq!(
        ran(
            &["od", "cat"],
            r#"
    const dumped = await tx.spawn({ program: "od", args: ["-An", "-v", "-tx1"] });
    await dumped.write(new Uint8Array([0, 255]));
    await dumped.write("h");
    await dumped.write(new Uint8Array([0xc3]));
    await dumped.write(new Uint8Array(0));
    await dumped.write("");
    await dumped.write(new Uint8Array([0xa9]));
    dumped.close();
    const copied = await tx.spawn({ program: "cat" });
    const pieces = [copied.write("a"), copied.write(new Uint8Array([0xc3])), copied.write(new Uint8Array([0xa9])), copied.write("z")];
    copied.close();
    return { dumped: await dumped.wait(), copied: await copied.wait(), written: await Promise.all(pieces.map(settled)) };
"#
        ),
        json!({ "ok": {
            "dumped": { "status": 0, "stdout": " 00 ff 68 c3 a9\n", "stderr": "" },
            "copied": { "status": 0, "stdout": "aéz", "stderr": "" },
            "written": ["resolved", "resolved", "resolved", "resolved"],
        } })
    );
}

#[test]
fn a_write_takes_a_uint8array_by_what_it_is_not_by_its_prototype() {
    assert_eq!(
        ran(
            &["od"],
            r#"
    const dumped = await tx.spawn({ program: "od", args: ["-An", "-v", "-tx1"] });
    const write = dumped.write as (data: unknown) => Promise<void>;
    const iterated = Object.defineProperty(Object.create(Uint8Array.prototype), Symbol.iterator, { value: () => [7][Symbol.iterator]() });
    const forged = await settled(write(iterated));
    const genuine = await settled(write(Object.setPrototypeOf(new Uint8Array([1, 2, 3]), null)));
    dumped.close();
    return { forged, genuine, dumped: await dumped.wait() };
"#
        ),
        json!({ "ok": {
            "forged": "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
            "genuine": "resolved",
            "dumped": { "status": 0, "stdout": " 01 02 03\n", "stderr": "" },
        } })
    );
}

#[test]
fn a_large_write_is_taken_as_the_program_reads_it() {
    assert_eq!(
        ran(
            &["wc"],
            r#"
    const counted = await tx.spawn({ program: "wc", args: ["-c"] });
    const writes = [1, 2, 3, 4].map(() => counted.write(big(1024 * 1024)));
    counted.close();
    return { written: await Promise.all(writes.map(settled)), counted: await counted.wait() };
"#
        ),
        json!({ "ok": {
            "written": ["resolved", "resolved", "resolved", "resolved"],
            "counted": { "status": 0, "stdout": "4194304\n", "stderr": "" },
        } })
    );
}

#[test]
fn a_single_write_at_the_input_bound_fits_the_default_memory_limit() {
    assert_eq!(
        ran(
            &["wc"],
            r#"
    const counted = await tx.spawn({ program: "wc", args: ["-c"] });
    const written = settled(counted.write(big(4 * 1024 * 1024)));
    counted.close();
    return { written: await written, counted: await counted.wait() };
"#
        ),
        json!({ "ok": {
            "written": "resolved",
            "counted": { "status": 0, "stdout": "4194304\n", "stderr": "" },
        } })
    );
}

#[test]
fn a_detached_write_is_written_empty() {
    assert_eq!(
        ran(
            &["od"],
            r#"
    const dumped = await tx.spawn({ program: "od", args: ["-An", "-v", "-tx1"] });
    const buffer = new ArrayBuffer(3);
    const view = new Uint8Array(buffer);
    (buffer as any).transfer();
    const detached = await settled(dumped.write(view));
    const after = await settled(dumped.write(new Uint8Array([1, 2])));
    dumped.close();
    return { detached, after, dumped: await dumped.wait() };
"#
        ),
        json!({ "ok": {
            "detached": "resolved",
            "after": "resolved",
            "dumped": { "status": 0, "stdout": " 01 02\n", "stderr": "" },
        } })
    );
}

#[test]
fn wait_settles_once_the_program_exits_and_is_the_same_promise_each_time() {
    assert_eq!(
        ran(
            &["cat", "false", "pwd"],
            r#"
    const copied = await tx.spawn({ program: "cat" });
    const waited = copied.wait();
    await copied.write("kept");
    copied.close();
    copied.close();
    const ended = await waited;
    const failing = await tx.spawn({ program: "false" });
    const placed = await tx.spawn({ program: "pwd", cwd: place, args: [] });
    return {
      ended,
      same: copied.wait() === waited,
      frozen: Object.isFrozen(copied) && Object.isFrozen(ended),
      failed: await failing.wait(),
      placed: (await placed.wait()).stdout === `${place}\n`,
    };
"#
        ),
        json!({ "ok": {
            "ended": { "status": 0, "stdout": "kept", "stderr": "" },
            "same": true,
            "frozen": true,
            "failed": { "status": 1, "stdout": "", "stderr": "" },
            "placed": true,
        } })
    );
}

#[test]
fn a_killed_program_ends_without_a_status_and_takes_no_more_input() {
    assert_eq!(
        ran(
            &["cat", "true"],
            r#"
    const copied = await tx.spawn({ program: "cat" });
    const typedBefore = await settled(copied.write(42 as unknown as string));
    await copied.write("partial");
    copied.kill();
    const empty = await settled(copied.write(""));
    const killed = await copied.wait();
    const after = await settled(copied.write("more"));
    const typedAfter = await settled(copied.write(42 as unknown as string));
    const revocable = Proxy.revocable({}, {});
    revocable.revoke();
    let revoked: unknown;
    try {
      const pending = copied.write(revocable.proxy as unknown as string);
      revoked = await settled(pending.then(() => "resolved", (error) => `rejected ${error.name}`));
    } catch (thrown) {
      revoked = `threw ${String(thrown)}`;
    }
    copied.kill();
    copied.close();
    const closedAfter = await settled(copied.write("more"));
    const shut = await tx.spawn({ program: "cat" });
    shut.close();
    const closed = await settled(shut.write(""));
    await shut.wait();
    const quick = await tx.spawn({ program: "true" });
    const exited = await quick.wait();
    const late = await settled(quick.write("late"));
    quick.close();
    return { killed: killed.status, empty, after, typedBefore, typedAfter, revoked, closedAfter, closed, exited, late, lateClosed: await settled(quick.write("")) };
"#
        ),
        json!({ "ok": {
            "killed": null,
            "empty": "Error: tx.spawn failed: \"cat\" no longer reads its standard input",
            "after": "Error: tx.spawn failed: \"cat\" no longer reads its standard input",
            "typedBefore": "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
            "typedAfter": "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
            "revoked": "rejected TypeError",
            "closedAfter": "Error: tx.spawn failed: \"cat\" no longer reads its standard input",
            "closed": "Error: tx.spawn failed: the standard input of \"cat\" is closed",
            "exited": { "status": 0, "stdout": "", "stderr": "" },
            "late": "Error: tx.spawn failed: \"true\" no longer reads its standard input",
            "lateClosed": "Error: tx.spawn failed: \"true\" no longer reads its standard input",
        } })
    );
}

#[test]
fn empty_writes_count_against_the_bound_on_input_not_yet_taken() {
    assert_eq!(
        ran(
            &["sleep"],
            &format!(
                r#"
    const asleep = await tx.spawn({{ program: "sleep", args: ["60"] }});
    const held = [1, 2, 3].map(() => settled(asleep.write(big({QUEUED_BOUND} / 4))));
    held.push(settled(asleep.write(big({QUEUED_BOUND} / 4 - 1))));
    held.push(settled(asleep.write("")));
    const over = await settled(asleep.write(""));
    asleep.kill();
    await asleep.wait();
    return {{ over, held: await Promise.all(held) }};
"#
            )
        ),
        json!({ "ok": {
            "over": format!("Error: tx.spawn failed: more than {QUEUED_BOUND} bytes written to \"sleep\" are waiting to be taken"),
            "held": [
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "resolved",
            ],
        } })
    );
}

#[test]
fn an_idle_program_that_is_killed_ends_without_a_status() {
    assert_eq!(
        ran(
            &["cat"],
            r#"
    const statuses = [];
    for (let round = 0; round < 200; round += 1) {
      const idle = await tx.spawn({ program: "cat" });
      idle.kill();
      statuses.push((await idle.wait()).status);
    }
    return statuses;
"#
        ),
        json!({ "ok": vec![Value::Null; 200] })
    );
}

#[test]
fn a_write_the_program_stops_reading_rejects() {
    assert_eq!(
        ran(
            &["head"],
            r#"
    const first = await tx.spawn({ program: "head", args: ["-c", "1"] });
    const written = settled(first.write(big(1024 * 1024)));
    return { written: await written, first: await first.wait() };
"#
        ),
        json!({ "ok": {
            "written": "Error: tx.spawn failed: \"head\" no longer reads its standard input",
            "first": { "status": 0, "stdout": "a", "stderr": "" },
        } })
    );
}

#[test]
fn input_the_program_has_not_taken_is_bounded_and_the_program_keeps_running() {
    assert_eq!(
        ran(
            &["sleep"],
            &format!(
                r#"
    const asleep = await tx.spawn({{ program: "sleep", args: ["60"] }});
    const held = Promise.all([1, 2, 3, 4].map(() => settled(asleep.write(big({QUEUED_BOUND} / 4)))));
    const over = await settled(asleep.write("a"));
    asleep.kill();
    return {{ over, held: await held, ended: (await asleep.wait()).status }};
"#
            )
        ),
        json!({ "ok": {
            "over": format!("Error: tx.spawn failed: more than {QUEUED_BOUND} bytes written to \"sleep\" are waiting to be taken"),
            "held": [
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
                "Error: tx.spawn failed: \"sleep\" no longer reads its standard input",
            ],
            "ended": null,
        } })
    );
}

#[test]
fn output_beyond_the_bound_stops_the_program_and_rejects_wait() {
    assert_eq!(
        ran(
            &["cat"],
            &format!(
                r#"
    const copied = await tx.spawn({{ program: "cat" }});
    void settled(copied.write(big({OUTPUT_BOUND})));
    void settled(copied.write("a"));
    copied.close();
    return await copied.wait();
"#
            )
        ),
        json!({ "error": format!("Error: tx.spawn failed: \"cat\" wrote more than {OUTPUT_BOUND} bytes to one stream, and was stopped") })
    );
}

#[test]
fn a_wait_rejection_nobody_handles_fails_the_command() {
    let mut rig = rig(
        granted(&["cat"]),
        &format!(
            r#"
tx.command(async () => {{
  const copied = await tx.spawn({{ program: "cat" }});
  void copied.wait();
  await settled(copied.write(big({OUTPUT_BOUND} + 1)));
  copied.close();
  await tx.sleep(60000);
  return 0;
}});
"#
        ),
    );
    let failure = rig
        .isolate
        .command(
            &Invocation {
                args: Vec::new(),
                cwd: String::from("/"),
                terminal: Terminal::default(),
            },
            Box::new(Recorded::default()),
        )
        .map_err(|failure| failure.message);
    assert_eq!(
        failure,
        Err(format!(
            "Error: tx.spawn failed: \"cat\" wrote more than {OUTPUT_BOUND} bytes to one stream, and was stopped"
        ))
    );
}

#[test]
fn a_program_that_cannot_start_rejects() {
    assert_eq!(
        ran(
            &["tx-no-such-program", "true"],
            r#"
    return {
      missing: await settled(tx.spawn({ program: "tx-no-such-program" })),
      nowhere: await settled(tx.spawn({ program: "true", cwd: "/nonexistent-tx-path" })),
    };
"#
        ),
        json!({ "ok": {
            "missing": "Error: tx.spawn could not start \"tx-no-such-program\": No such file or directory (os error 2)",
            "nowhere": "Error: tx.spawn could not start \"true\": No such file or directory (os error 2)",
        } })
    );
}

#[test]
fn a_malformed_request_or_write_rejects_with_a_type_error() {
    assert_eq!(
        ran(
            &["cat"],
            r#"
    const spawn = tx.spawn as (request: unknown) => Promise<Spawned>;
    const requests = [
      5,
      null,
      { program: 1 },
      { program: "cat", args: [1] },
      { program: "cat", args: "a" },
      { program: "cat", cwd: 1 },
      { program: "cat", stdin: "a" },
      { program: "cat", attach: false },
      { get program(): string { throw new Error("getter"); } },
    ];
    const refused = await Promise.all(requests.map((request) => settled(spawn(request))));
    const copied = await tx.spawn({ program: "cat" });
    const write = copied.write as (data: unknown) => Promise<void>;
    const writes = await Promise.all([5, [1], undefined, null].map((data) => settled(write(data))));
    copied.kill();
    await copied.wait();
    return { refused, writes };
"#
        ),
        json!({ "ok": {
            "refused": [
                "TypeError: tx.spawn expects a request object",
                "TypeError: tx.spawn expects a request object",
                "TypeError: tx.spawn expects request.program to be a string",
                "TypeError: tx.spawn expects request.args to be an array of strings",
                "TypeError: tx.spawn expects request.args to be an array of strings",
                "TypeError: tx.spawn expects request.cwd to be a string",
                "TypeError: tx.spawn takes no request.stdin: write it through the handle",
                "TypeError: tx.spawn takes no request.attach: a spawned program is never attached",
                "Error: getter",
            ],
            "writes": [
                "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
                "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
                "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
                "TypeError: tx.spawn expects write to be given a string or a Uint8Array",
            ],
        } })
    );
}

#[test]
fn spawn_is_refused_without_the_exec_capability_or_for_an_undeclared_program() {
    let body = r#"
    return {
      cat: await settled(tx.spawn({ program: "cat" }).then((spawned) => typeof spawned.wait)),
      sh: await settled(tx.spawn({ program: "sh", args: ["-c", "true"] })),
    };
"#;
    assert_eq!(
        ran(&[], body),
        json!({ "ok": {
            "cat": "Error: tx.spawn is refused: the plugin has not declared the exec capability, or it was not approved",
            "sh": "Error: tx.spawn is refused: the plugin has not declared the exec capability, or it was not approved",
        } })
    );
    assert_eq!(
        ran(&["cat"], body),
        json!({ "ok": {
            "cat": "function",
            "sh": "Error: tx.spawn is refused: \"sh\" is not a program the plugin declared",
        } })
    );
}

const SCREEN: &str = r#"
let held: Spawned | undefined;
tx.mount({
  view: () => ({ type: "text", text: "" }),
  key: (key: { key: string; place: string }) => {
    if (key.key === "fail") throw new Error("failed on purpose");
    return tx.spawn({ program: "sleep", args: ["1000"], cwd: key.place }).then((spawned) => { held = spawned; });
  },
});
tx.command(async (invocation) => {
  await tx.spawn({ program: "sleep", args: ["1000"], cwd: invocation.args[0] });
  invocation.out(JSON.stringify(held === undefined));
  return 0;
});
"#;

#[test]
fn a_running_program_ends_when_its_plugin_is_unloaded() {
    let mut rig = rig(granted(&["sleep"]), SCREEN);
    assert_eq!(rig.key("spawn"), Ok(Reply::Waiting));
    let place = rig.place();
    assert_eq!(running_in(&place), 1);
    let Rig {
        isolate,
        place: kept,
        ..
    } = rig;
    drop(isolate);
    gone(&place);
    drop(kept);
}

#[test]
fn a_running_program_ends_when_its_plugin_fails() {
    let mut rig = rig(granted(&["sleep"]), SCREEN);
    assert_eq!(rig.key("spawn"), Ok(Reply::Waiting));
    let place = rig.place();
    assert_eq!(running_in(&place), 1);
    assert!(rig.key("fail").is_err());
    gone(&place);
}

#[test]
fn a_running_program_ends_with_the_command_that_spawned_it() {
    let mut rig = rig(granted(&["sleep"]), SCREEN);
    assert_eq!(rig.command(), json!(true));
    gone(&rig.place());
}

#[test]
fn a_program_a_command_hands_to_its_screen_is_killed_and_can_still_be_awaited() {
    let mut rig = rig(
        granted(&["cat"]),
        r#"
let held: Spawned | undefined;
let seen = "";
tx.mount({
  view: () => ({ type: "text", text: seen }),
  key: async () => {
    if (held === undefined) return;
    const written = await settled(held.write("a"));
    const ended = await held.wait();
    seen = JSON.stringify({ ended, written });
  },
});
tx.command(async (invocation) => {
  held = await tx.spawn({ program: "cat", cwd: invocation.args[0] });
  invocation.open();
  return 0;
});
"#,
    );
    let place = rig.place();
    let ending = rig.isolate.command(
        &Invocation {
            args: vec![place.display().to_string()],
            cwd: String::from("/"),
            terminal: Terminal::default(),
        },
        Box::new(Recorded::default()),
    );
    assert_eq!(ending, Ok(Ending::Open(Vec::new())));
    gone(&place);
    assert_eq!(
        rig.isolate.call(Offer::Screen, "key", &[json!({})]),
        Ok(Reply::Waiting)
    );
    let viewed = (0..100).find_map(|_| {
        rig.woken
            .recv_timeout(Duration::from_secs(10))
            .expect("a capability completes");
        assert!(rig.isolate.resume().is_ok());
        let view = rig.isolate.call(Offer::Screen, "view", &[]);
        let Ok(Reply::Value(view)) = view else {
            panic!("the screen is viewed: {view:?}");
        };
        let text = view["text"].as_str().unwrap_or_default().to_owned();
        (!text.is_empty()).then(|| serde_json::from_str::<Value>(&text).expect("JSON"))
    });
    assert_eq!(
        viewed,
        Some(json!({
            "written": "Error: tx.spawn failed: \"cat\" no longer reads its standard input",
            "ended": { "status": null, "stdout": "", "stderr": "" },
        }))
    );
}
