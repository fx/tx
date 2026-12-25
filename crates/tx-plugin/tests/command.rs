use std::{cell::RefCell, collections::VecDeque, fs, rc::Rc, thread, time::Duration};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Cause, Desktop, DesktopIsolate, Ending, Failure, Invocation, Limits, Offer, Plugin, Position,
    Reply, Streams, Terminal,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Out(String),
    Err(String),
    Print(Value),
    Read,
}

#[derive(Clone, Default)]
struct Recorder {
    events: Rc<RefCell<Vec<Event>>>,
    input: Rc<RefCell<VecDeque<Vec<u8>>>>,
    refusal: Option<String>,
    pause: Duration,
}

impl Recorder {
    fn fed(chunks: &[&[u8]]) -> Self {
        let recorder = Self::default();
        recorder
            .input
            .borrow_mut()
            .extend(chunks.iter().map(|chunk| chunk.to_vec()));
        recorder
    }

    fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }
}

impl Streams for Recorder {
    fn out(&mut self, text: &str) {
        thread::sleep(self.pause);
        self.events.borrow_mut().push(Event::Out(text.to_owned()));
    }

    fn err(&mut self, text: &str) {
        self.events.borrow_mut().push(Event::Err(text.to_owned()));
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        self.events.borrow_mut().push(Event::Print(request.clone()));
        self.refusal.clone().map_or(Ok(()), Err)
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        self.events.borrow_mut().push(Event::Read);
        self.input.borrow_mut().pop_front()
    }
}

struct Market(TempDir);

fn plugin(source: &str) -> Market {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
    Market(directory)
}

impl Market {
    fn start(&self) -> DesktopIsolate {
        self.start_with(Limits::default())
    }

    fn start_with(&self, limits: Limits) -> DesktopIsolate {
        Desktop::new("3.0.0-test", limits)
            .start(&Plugin {
                marketplace: self.0.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant: tx_plugin::Grant::default(),
                ..Plugin::default()
            })
            .expect("the plugin starts")
    }
}

fn invocation(args: &[&str]) -> Invocation {
    Invocation {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: String::from("/work"),
        terminal: Terminal::default(),
    }
}

fn run(source: &str, recorder: &Recorder) -> Result<Ending, Failure> {
    plugin(source)
        .start()
        .command(&invocation(&[]), Box::new(recorder.clone()))
}

fn out(text: &str) -> Event {
    Event::Out(text.to_owned())
}

#[test]
fn a_command_receives_its_arguments_directory_and_terminal_facts() {
    let recorder = Recorder::default();
    let source = "tx.command((invocation: Invocation) => {\n  invocation.out(JSON.stringify([invocation.args, invocation.cwd, Object.keys(invocation.terminal).sort().map((key) => [key, invocation.terminal[key]]), \"columns\" in invocation.terminal, Object.isFrozen(invocation)]));\n});\n";
    let mut isolate = plugin(source).start();
    let given = Invocation {
        args: vec![
            String::from("--help"),
            String::from("list"),
            String::from("-V"),
            String::new(),
        ],
        cwd: String::from("/home/someone/work"),
        terminal: Terminal {
            stdin: true,
            stdout: false,
            stderr: true,
            columns: None,
        },
    };
    assert_eq!(
        isolate.command(&given, Box::new(recorder.clone())),
        Ok(Ending::Status(0))
    );
    let attached = Invocation {
        terminal: Terminal {
            stdin: false,
            stdout: true,
            stderr: false,
            columns: Some(132),
        },
        ..given
    };
    assert_eq!(
        isolate.command(&attached, Box::new(recorder.clone())),
        Ok(Ending::Status(0))
    );
    assert_eq!(
        recorder.events(),
        [
            out(
                r#"[["--help","list","-V",""],"/home/someone/work",[["stderr",true],["stdin",true],["stdout",false]],false,true]"#
            ),
            out(
                r#"[["--help","list","-V",""],"/home/someone/work",[["columns",132],["stderr",false],["stdin",false],["stdout",true]],true,true]"#
            ),
        ]
    );
}

#[test]
fn output_reaches_the_streams_in_order_as_it_is_written() {
    let recorder = Recorder::default();
    let source = "tx.command(async (invocation: Invocation) => {\n  invocation.out(\"one\\n\");\n  invocation.err(\"two\");\n  invocation.out(\"\");\n  invocation.out(\"\\uD800\");\n  await invocation.read();\n  invocation.out(\"after\");\n});\n";
    assert_eq!(run(source, &recorder), Ok(Ending::Status(0)));
    assert_eq!(
        recorder.events(),
        [
            out("one\n"),
            Event::Err(String::from("two")),
            out(""),
            out("\u{fffd}\u{fffd}\u{fffd}"),
            Event::Read,
            out("after"),
        ]
    );
}

#[test]
fn writing_something_other_than_text_fails_the_command() {
    for member in ["out", "err"] {
        let failure = run(
            &format!("tx.command((invocation: Invocation) => {{ invocation.{member}(3 as unknown as string); }});\n"),
            &Recorder::default(),
        )
        .expect_err("a number is not text");
        assert_eq!(
            failure.message,
            format!("TypeError: invocation.{member} expects a string")
        );
    }
}

fn after_a_pause_past_the_bound(work: &str) -> Result<Ending, Failure> {
    let limits = Limits {
        time: Duration::from_millis(50),
        ..Limits::default()
    };
    let recorder = Recorder {
        pause: 4 * limits.time,
        ..Recorder::default()
    };
    let source =
        format!("tx.command((invocation) => {{ invocation.out(\"written\"); {work} }});\n");
    let ending = plugin(&source)
        .start_with(limits)
        .command(&invocation(&[]), Box::new(recorder.clone()));
    assert_eq!(recorder.events(), [out("written")]);
    ending
}

#[test]
fn a_run_that_waits_past_the_time_bound_goes_on() {
    assert_eq!(
        after_a_pause_past_the_bound("for (let step = 0; step < 20_000; step += 1) {}"),
        Ok(Ending::Status(0))
    );
}

#[test]
fn a_run_that_never_returns_after_a_wait_is_stopped() {
    let failure = after_a_pause_past_the_bound("for (;;) {}").expect_err("the loop is stopped");
    assert_eq!(failure.cause, Cause::Time);
}

#[test]
fn standard_input_is_delivered_piece_by_piece_as_it_arrives() {
    let split = "漢".as_bytes();
    let recorder = Recorder::fed(&[b"ab", &split[..1], &split[1..], b"\xff", b"c\xe6"]);
    let source = "tx.command(async (invocation: Invocation) => {\n  for (;;) {\n    const piece = await invocation.read();\n    invocation.out(piece === undefined ? \"<end>\" : `[${piece}]`);\n    if (piece === undefined) {\n      break;\n    }\n  }\n  invocation.out(String(await invocation.read()));\n  return 4;\n});\n";
    assert_eq!(run(source, &recorder), Ok(Ending::Status(4)));
    assert_eq!(
        recorder.events(),
        [
            Event::Read,
            out("[ab]"),
            Event::Read,
            Event::Read,
            out("[漢]"),
            Event::Read,
            out("[\u{fffd}]"),
            Event::Read,
            out("[c]"),
            Event::Read,
            out("[\u{fffd}]"),
            out("<end>"),
            out("undefined"),
        ]
    );
}

#[test]
fn reads_waiting_together_are_answered_in_the_order_they_were_made() {
    let recorder = Recorder::fed(&[b"first", b"second"]);
    let source = "tx.command(async (invocation: Invocation) => {\n  const pieces = await Promise.all([invocation.read(), invocation.read(), invocation.read()]);\n  invocation.out(JSON.stringify(pieces));\n});\n";
    assert_eq!(run(source, &recorder), Ok(Ending::Status(0)));
    assert_eq!(
        recorder.events().last(),
        Some(&out(r#"["first","second",null]"#))
    );
}

#[test]
fn the_returned_value_is_the_exit_status() {
    for (returned, status) in [
        ("undefined", 0),
        ("0", 0),
        ("-0", 0),
        ("3", 3),
        ("255", 255),
        ("Promise.resolve(7)", 7),
    ] {
        assert_eq!(
            run(
                &format!("tx.command(() => {returned});\n"),
                &Recorder::default()
            ),
            Ok(Ending::Status(status)),
            "{returned}"
        );
    }
    assert_eq!(
        run(
            "tx.command(async (): Promise<void> => {});\n",
            &Recorder::default()
        ),
        Ok(Ending::Status(0))
    );
}

#[test]
fn any_other_returned_value_fails_the_command_without_being_converted() {
    for (returned, described) in [
        ("null", "null"),
        ("NaN", "NaN"),
        ("Infinity", "Infinity"),
        ("-Infinity", "-Infinity"),
        ("256", "256"),
        ("-1", "-1"),
        ("1.5", "1.5"),
        ("true", "true"),
        ("\"3\"", "a string"),
        ("[3]", "an array"),
        ("({ status: 3 })", "an object"),
        ("({ then: () => 3 })", "an object"),
        ("(() => 3)", "a function"),
        ("3n", "a bigint"),
        ("Symbol(\"three\")", "a symbol"),
        ("Promise.resolve(null)", "null"),
    ] {
        let failure = run(
            &format!("tx.command(() => {returned} as unknown as number);\n"),
            &Recorder::default(),
        )
        .expect_err("not an exit status");
        assert_eq!(failure.cause, Cause::Exception, "{returned}");
        assert_eq!(
            failure.message,
            format!(
                "the command returned {described}, which is not an exit status: a command returns nothing or an integer from 0 to 255"
            ),
            "{returned}"
        );
    }
}

#[test]
fn a_throw_or_a_rejection_fails_the_command_with_its_message_and_position() {
    let thrown = run(
        "tx.command(() => {\n  throw new Error(\"broken\");\n});\n",
        &Recorder::default(),
    )
    .expect_err("the command throws");
    assert_eq!(thrown.message, "Error: broken");
    assert_eq!(
        thrown.position,
        Some(Position {
            file: String::from("index.ts"),
            line: 2,
            column: 13,
        })
    );
    let rejected = run(
        "tx.command(async (invocation: Invocation) => {\n  await invocation.read();\n  throw new Error(\"after input\");\n});\n",
        &Recorder::default(),
    )
    .expect_err("the command rejects");
    assert_eq!(rejected.message, "Error: after input");
}

#[test]
fn a_command_waiting_on_nothing_that_can_settle_fails() {
    let failure = run(
        "tx.command(() => new Promise<number>(() => {}));\n",
        &Recorder::default(),
    )
    .expect_err("the command never settles");
    assert_eq!(
        failure.message,
        "the command did not finish: it awaits something that never settles"
    );
}

#[test]
fn a_command_may_end_by_opening_its_screen() {
    let screen = "tx.mount({ view: () => ({ type: \"text\", text: \"screen\" }) });\n";
    for (call, args) in [
        (
            "invocation.open([\"sprint-12\", \"x\"])",
            vec!["sprint-12", "x"],
        ),
        ("invocation.open()", vec![]),
        (
            "invocation.open([\"first\"]); invocation.open([\"second\"])",
            vec!["first"],
        ),
        (
            "invocation.open([\"later\"]); return new Promise<number>(() => {})",
            vec!["later"],
        ),
    ] {
        let source = format!(
            "{screen}tx.command((invocation: Invocation) => {{ invocation.out(\"handing over\"); {call}; }});\n"
        );
        let recorder = Recorder::default();
        assert_eq!(
            run(&source, &recorder),
            Ok(Ending::Open(
                args.into_iter().map(String::from).collect::<Vec<_>>()
            )),
            "{call}"
        );
        assert_eq!(recorder.events(), [out("handing over")]);
    }
    let after_input = format!(
        "{screen}tx.command(async (invocation: Invocation) => {{ await invocation.read(); invocation.open([\"read\"]); return 3; }});\n"
    );
    assert_eq!(
        run(&after_input, &Recorder::fed(&[b"x"])),
        Ok(Ending::Open(vec![String::from("read")]))
    );
}

#[test]
fn open_takes_only_an_array_of_strings() {
    let screen = "tx.mount({ view: () => ({ type: \"text\", text: \"screen\" }) });\n";
    for given in ["[1]", "\"one\"", "null"] {
        let failure = run(
            &format!("{screen}tx.command((invocation: Invocation) => {{ invocation.open({given} as unknown as string[]); }});\n"),
            &Recorder::default(),
        )
        .expect_err("not an array of strings");
        assert_eq!(
            failure.message, "TypeError: invocation.open expects an array of strings",
            "{given}"
        );
    }
}

#[test]
fn opening_a_screen_the_plugin_does_not_offer_fails_even_when_caught() {
    let failure = run(
        "tx.command((invocation: Invocation) => { try { invocation.open(); } catch {} return 0; });\n",
        &Recorder::default(),
    )
    .expect_err("there is no screen to open");
    assert_eq!(failure.cause, Cause::Registration);
    assert_eq!(
        failure.message,
        "invocation.open was called, but the plugin offers no screen to open"
    );
}

#[test]
fn a_failed_command_stays_failed() {
    let market = plugin("tx.command(() => { throw new Error(\"once\"); });\n");
    let mut isolate = market.start();
    let first = isolate
        .command(&invocation(&[]), Box::new(Recorder::default()))
        .expect_err("the command throws");
    assert_eq!(
        isolate.command(&invocation(&[]), Box::new(Recorder::default())),
        Err(first.clone())
    );
    assert_eq!(isolate.call(Offer::Command, "", &[]), Err(first));
}

#[test]
fn a_command_runs_in_the_isolate_its_screen_uses() {
    let market = plugin(
        "let runs = 0;\ntx.mount({ view: () => ({ type: \"text\", text: `runs ${runs}` }) });\ntx.command(() => { runs += 1; });\n",
    );
    let mut isolate = market.start();
    assert_eq!(
        isolate.command(&invocation(&[]), Box::new(Recorder::default())),
        Ok(Ending::Status(0))
    );
    let size = serde_json::json!({ "columns": 10, "rows": 1 });
    assert_eq!(
        isolate.call(Offer::Screen, "view", &[size]),
        Ok(Reply::Value(
            serde_json::json!({ "type": "text", "text": "runs 1" })
        ))
    );
}

#[test]
fn writing_outside_a_command_run_by_the_host_goes_nowhere() {
    let market = plugin(
        "tx.command((invocation: Invocation) => { invocation.out(\"lost\"); invocation.err(\"lost\"); return 2; });\n",
    );
    let mut isolate = market.start();
    assert_eq!(
        isolate.call(Offer::Command, "", &[]),
        Ok(Reply::Value(serde_json::json!(2)))
    );
}

#[test]
fn a_read_or_an_open_made_after_awaiting_is_seen() {
    let screen = "tx.mount({ view: () => ({ type: \"text\", text: \"screen\" }) });\n";
    for awaits in [
        "await Promise.resolve();",
        "await Promise.resolve(); await null;",
        "await (async () => { await Promise.resolve(); await Promise.resolve(); })();",
    ] {
        let recorder = Recorder::fed(&[b"typed"]);
        let reading = format!(
            "tx.command(async (invocation: Invocation) => {{ {awaits} invocation.out(String(await invocation.read())); {awaits} invocation.out(String(await invocation.read())); return 6; }});\n"
        );
        assert_eq!(run(&reading, &recorder), Ok(Ending::Status(6)), "{awaits}");
        assert_eq!(
            recorder.events(),
            [Event::Read, out("typed"), Event::Read, out("undefined")],
            "{awaits}"
        );
        let opening = format!(
            "{screen}tx.command(async (invocation: Invocation) => {{ {awaits} invocation.open([\"later\"]); {awaits} return 9; }});\n"
        );
        assert_eq!(
            run(&opening, &Recorder::default()),
            Ok(Ending::Open(vec![String::from("later")])),
            "{awaits}"
        );
        let after_input = format!(
            "{screen}tx.command(async (invocation: Invocation) => {{ await invocation.read(); {awaits} invocation.open([\"read\"]); return 9; }});\n"
        );
        assert_eq!(
            run(&after_input, &Recorder::fed(&[b"x"])),
            Ok(Ending::Open(vec![String::from("read")])),
            "{awaits}"
        );
    }
}

#[test]
fn a_printed_grid_reaches_the_streams_in_order_with_the_rest_of_the_output() {
    let recorder = Recorder::default();
    let source = "tx.command((invocation: Invocation) => {\n  invocation.out(\"before\\n\");\n  tx.grid.print({ headers: [\"host\"], rows: [[\"alpha\"], [{ text: \"beta\", variable: \"danger\" }]], colour: true });\n  (tx.grid.print as (request?: unknown) => void)();\n  invocation.out(\"after\\n\");\n});\n";
    assert_eq!(run(source, &recorder), Ok(Ending::Status(0)));
    assert_eq!(
        recorder.events(),
        [
            out("before\n"),
            Event::Print(json!({
                "headers": ["host"],
                "rows": [["alpha"], [{ "text": "beta", "variable": "danger" }]],
                "colour": true,
            })),
            Event::Print(Value::Null),
            out("after\n"),
        ]
    );
}

#[test]
fn a_print_the_host_refuses_throws_its_reason_and_impure_data_never_leaves() {
    let recorder = Recorder {
        refusal: Some(String::from("request has no rows")),
        ..Recorder::default()
    };
    let source = "tx.command((invocation: Invocation) => {\n  for (const request of [{}, { rows: [], colour: () => true }]) {\n    try {\n      tx.grid.print(request as GridRequest);\n    } catch (error) {\n      invocation.out(`${(error as Error).name}: ${(error as Error).message}\\n`);\n    }\n  }\n  tx.grid.select({ message: \"m\", rows: [] }).catch((error: Error) => invocation.err(error.message));\n});\n";
    assert_eq!(run(source, &recorder), Ok(Ending::Status(0)));
    let events = recorder.events();
    assert_eq!(events[0], Event::Print(json!({})));
    assert_eq!(
        events[1],
        out("TypeError: tx.grid.print was refused: request has no rows\n")
    );
    let Event::Out(impure) = &events[2] else {
        panic!("the impure request was refused: {events:?}");
    };
    assert!(
        impure.starts_with("TypeError: tx.grid.print expects plain data: request.colour"),
        "{impure}"
    );
    assert_eq!(
        events[3..],
        [Event::Err(String::from(
            "tx.grid.select is refused: a command cannot show a dialog"
        ))]
    );
}

#[test]
fn printing_outside_a_command_is_refused_naming_the_grid_node() {
    let market = plugin(
        "let said = \"\";\ntry {\n  tx.grid.print({ rows: [] });\n} catch (error) {\n  said = (error as Error).message;\n}\ntx.mount({ view: () => ({ type: \"text\", text: said }) });\n",
    );
    let mut isolate = market.start();
    let size = json!({ "columns": 10, "rows": 1 });
    assert_eq!(
        isolate.call(Offer::Screen, "view", &[size]),
        Ok(Reply::Value(json!({
            "type": "text",
            "text": "tx.grid.print is refused: a screen shows a grid as a grid node, and only a command prints one",
        })))
    );
}
