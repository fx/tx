use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use rustix::time::{ClockId, clock_gettime};
use serde_json::json;
use tempfile::TempDir;
use tx_plugin::{
    Cause, Desktop, DesktopIsolate, Failure, Isolate, Limits, Offer, Offered, Plugin, Position,
    Reply,
};

const VERSION: &str = "3.0.0-test";

struct Marketplace {
    directory: TempDir,
}

impl Marketplace {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
        }
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn with(self, name: &str, source: &str) -> Self {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory is created");
        fs::write(path, source).expect("the file is written");
        self
    }

    fn plugin(&self, entry: &str) -> Plugin {
        Plugin {
            marketplace: self.root().to_path_buf(),
            entry: Some(entry.to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        }
    }

    fn start_with(&self, entry: &str, limits: Limits) -> Result<DesktopIsolate, Failure> {
        Desktop::new(VERSION, limits).start(&self.plugin(entry))
    }

    fn start(&self, entry: &str) -> Result<DesktopIsolate, Failure> {
        self.start_with(entry, Limits::default())
    }

    fn failure(&self, entry: &str) -> Failure {
        match self.start(entry) {
            Ok(_) => panic!("{entry} must fail to load"),
            Err(failure) => failure,
        }
    }
}

fn single(source: &str) -> Marketplace {
    Marketplace::new().with("index.ts", source)
}

fn run(isolate: &mut DesktopIsolate) -> Result<Reply, Failure> {
    isolate.call(Offer::Command, "", &[])
}

fn value(isolate: &mut DesktopIsolate) -> serde_json::Value {
    match run(isolate) {
        Ok(Reply::Value(value)) => value,
        other => panic!("the command must return a value, not {other:?}"),
    }
}

fn command_value(source: &str) -> serde_json::Value {
    value(&mut single(source).start("index.ts").expect("the plugin starts"))
}

fn position(file: &str, line: u32, column: u32) -> Position {
    Position {
        file: file.to_owned(),
        line,
        column,
    }
}

#[test]
fn typescript_runs_without_a_build_and_enums_keep_their_values() {
    let marketplace = Marketplace::new()
        .with(
            "index.ts",
            "import { Colour, label } from \"./colour.ts\";\nimport type { Shape } from \"./shape.ts\";\n\ninterface Swatch {\n  readonly colour: Colour;\n}\n\nconst swatch: Swatch = { colour: Colour.Green };\nconst shape: Shape = { sides: 4 };\ntx.command((): number => 0);\ntx.command;\nexport const shown: string = label(swatch.colour);\nconst result = [Colour.Red, Colour.Green, Colour.Blue, Colour[2], shown, shape.sides];\ntx.mount({ view: () => ({ type: \"text\", text: JSON.stringify(result) }) });\n",
        )
        .with(
            "colour.ts",
            "export enum Colour {\n  Red = 1,\n  Green,\n  Blue = \"blue\",\n}\n\nexport function label(colour: Colour): string {\n  return `colour ${String(colour)}`;\n}\n",
        )
        .with("shape.ts", "export interface Shape {\n  readonly sides: number;\n}\n");
    let mut isolate = marketplace.start("index.ts").expect("the plugin starts");
    assert_eq!(
        isolate.offered(),
        Offered {
            screen: true,
            command: true,
            provider: false,
            stopping: false,
        }
    );
    let view = isolate
        .call(
            Offer::Screen,
            "view",
            &[json!({ "columns": 80, "rows": 24 })],
        )
        .expect("the view is described");
    assert_eq!(
        view,
        Reply::Value(json!({ "type": "text", "text": "[1,2,\"blue\",\"Green\",\"colour 2\",4]" }))
    );
    assert_eq!(value(&mut isolate), json!(0));
}

#[test]
fn javascript_modules_run_as_written() {
    let marketplace = Marketplace::new()
        .with(
            "index.js",
            "import { answer } from \"./answer.mjs\";\ntx.command(() => answer);\n",
        )
        .with("answer.mjs", "export const answer = 42;\n");
    let mut isolate = marketplace.start("index.js").expect("the plugin starts");
    assert_eq!(value(&mut isolate), json!(42));
}

#[test]
fn a_syntax_error_is_reported_with_its_file_and_position() {
    let marketplace = Marketplace::new()
        .with(
            "index.ts",
            "import { broken } from \"./lib/broken.ts\";\ntx.command(() => broken);\n",
        )
        .with(
            "lib/broken.ts",
            "export const fine = 1;\nexport const broken: number = ;\n",
        );
    let failure = marketplace.failure("index.ts");
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(failure.position, Some(position("lib/broken.ts", 2, 31)));
    assert_eq!(failure.message, "Unexpected token");
    assert_eq!(failure.to_string(), "lib/broken.ts:2:31: Unexpected token");

    let entry = single("const x: = 1;\n").failure("index.ts");
    assert_eq!(entry.position, Some(position("index.ts", 1, 10)));
}

#[test]
fn a_construct_the_engine_rejects_is_reported_at_its_original_position() {
    let failure =
        single("const value: number = 1;\n@sealed class Shape {}\ntx.command(() => value);\n")
            .failure("index.ts");
    assert_eq!(failure.cause, Cause::Exception);
    assert!(failure.message.starts_with("SyntaxError"), "{failure}");
    assert_eq!(failure.position.map(|position| position.line), Some(2));
}

#[test]
fn every_import_that_is_not_a_relative_path_is_refused_by_its_specifier() {
    for specifier in [
        "lodash",
        "node:fs",
        "/etc/passwd",
        "https://example.com/module.ts",
        ".",
    ] {
        let failure = single(&format!(
            "import {{ value }} from \"{specifier}\";\ntx.command(() => value);\n"
        ))
        .failure("index.ts");
        assert_eq!(failure.cause, Cause::Load, "{specifier}");
        assert_eq!(
            failure.message,
            format!(
                "cannot load the import \"{specifier}\": a plugin imports only files of its own marketplace, by a relative path"
            )
        );
        assert_eq!(
            failure.position,
            Some(position("index.ts", 1, 23)),
            "{specifier}"
        );
    }
}

#[test]
fn an_import_from_the_earlier_plugin_contracts_names_the_major_version() {
    for specifier in ["@fx/tx", "@fx/tx/plugin"] {
        let failure = single(&format!(
            "import type {{ Plugin }} from \"{specifier}\";\nimport {{ definePlugin }} from \"{specifier}\";\nexport const plugin: Plugin = definePlugin();\n"
        ))
        .failure("index.ts");
        assert!(
            failure.message.contains(&format!("\"{specifier}\"")),
            "{failure}"
        );
        assert!(
            failure
                .message
                .contains("this plugin targets an earlier major version"),
            "{failure}"
        );
    }
}

#[test]
fn an_import_that_leaves_the_marketplace_is_refused_without_reading_it() {
    let outside = tempfile::tempdir().expect("a temporary directory");
    fs::write(outside.path().join("secret.ts"), "this is not a module").expect("written");
    let marketplace = Marketplace::new().with(
        "market/nested/index.ts",
        "import \"../../secret.ts\";\ntx.command(() => 1);\n",
    );
    fs::write(marketplace.root().join("secret.ts"), "this is not a module").expect("written");
    let nested = Plugin {
        marketplace: marketplace.root().join("market"),
        entry: Some("nested/index.ts".to_owned()),
        grant: tx_plugin::Grant::default(),
        ..Plugin::default()
    };
    let failure = Desktop::new(VERSION, Limits::default())
        .start(&nested)
        .err()
        .expect("the import is refused");
    assert_eq!(
        failure.message,
        "cannot load the import \"../../secret.ts\": it leaves the marketplace"
    );
    assert_eq!(failure.position, Some(position("nested/index.ts", 1, 8)));

    let link = Marketplace::new().with(
        "index.ts",
        "import \"./linked.ts\";\ntx.command(() => 1);\n",
    );
    std::os::unix::fs::symlink(
        outside.path().join("secret.ts"),
        link.root().join("linked.ts"),
    )
    .expect("the link is created");
    let failure = link.failure("index.ts");
    assert_eq!(
        failure.message,
        "cannot load the import \"./linked.ts\": it leaves the marketplace through a symbolic link"
    );
}

#[test]
fn a_symbolic_link_inside_the_marketplace_is_followed_and_named_by_its_target() {
    let marketplace = Marketplace::new()
        .with(
            "index.ts",
            "import { value } from \"./alias/value.ts\";\ntx.command(() => value);\n",
        )
        .with("real/value.ts", "export const value: number = 7;\n");
    std::os::unix::fs::symlink(
        marketplace.root().join("real"),
        marketplace.root().join("alias"),
    )
    .expect("the link is created");
    let mut isolate = marketplace.start("index.ts").expect("the plugin starts");
    assert_eq!(value(&mut isolate), json!(7));
}

#[test]
fn a_missing_file_another_language_or_a_directory_is_refused() {
    let missing = single("import \"./missing.ts\";\ntx.command(() => 1);\n").failure("index.ts");
    assert!(
        missing.message.starts_with(
            "cannot load the import \"./missing.ts\": no such file in the marketplace"
        ),
        "{missing}"
    );
    let data = single("import \"./data.json\";\ntx.command(() => 1);\n")
        .with("data.json", "{}")
        .failure("index.ts");
    assert_eq!(
        data.message,
        "cannot load the import \"./data.json\": only TypeScript and JavaScript modules (.ts, .mts, .js, .mjs) are loaded"
    );
    let marketplace = single("import \"./folder.ts\";\ntx.command(() => 1);\n");
    fs::create_dir(marketplace.root().join("folder.ts")).expect("the directory is created");
    let directory = marketplace.failure("index.ts");
    assert_eq!(
        directory.message,
        "cannot load the import \"./folder.ts\": it is not a regular file"
    );
    assert_eq!(directory.position, Some(position("index.ts", 1, 8)));
}

#[test]
fn the_entry_and_the_marketplace_are_contained_too() {
    let marketplace = single("tx.command(() => 1);\n");
    assert!(marketplace.start("./index.ts").is_ok());
    for entry in ["../index.ts", "/index.ts"] {
        assert_eq!(
            marketplace.failure(entry).message,
            format!("cannot load the entry \"{entry}\": it leaves the marketplace")
        );
    }
    assert!(
        marketplace
            .failure("absent.ts")
            .message
            .starts_with("cannot load the entry \"absent.ts\": no such file")
    );
    let gone = Plugin {
        marketplace: marketplace.root().join("gone"),
        entry: Some("index.ts".to_owned()),
        grant: tx_plugin::Grant::default(),
        ..Plugin::default()
    };
    let failure = Desktop::new(VERSION, Limits::default())
        .start(&gone)
        .err()
        .expect("the marketplace is missing");
    assert_eq!(failure.cause, Cause::Load);
    assert!(failure.message.starts_with("cannot open the marketplace "));
}

#[test]
fn a_dynamic_import_follows_the_rules_of_a_static_one() {
    let marketplace = Marketplace::new()
        .with(
            "index.ts",
            "const loaded = await import(\"./lib.ts\");\nconst refused = await import(\"../outside.ts\").then(() => \"loaded\", (error: unknown) => String(error));\ntx.command(() => [loaded.value, refused]);\n",
        )
        .with("lib.ts", "export const value: string = \"contained\";\n");
    let mut isolate = marketplace.start("index.ts").expect("the plugin starts");
    let reply = value(&mut isolate);
    assert_eq!(reply[0], json!("contained"));
    let refused = reply[1].as_str().expect("a message");
    assert!(
        refused.contains("cannot load the import \"../outside.ts\": it leaves the marketplace"),
        "{refused}"
    );

    let uncaught = single("void import(\"lodash\");\ntx.command(() => 1);\n").failure("index.ts");
    assert!(uncaught.message.contains("\"lodash\""), "{uncaught}");
}

#[test]
fn the_tx_object_carries_the_version_and_the_offered_entries() {
    let mut isolate = single(
        "let opened: readonly string[] = [];\ntx.mount({\n  view: (size: Size): Node => ({ type: \"text\", text: `${String(size.columns)}x${String(size.rows)} ${opened.join(\",\")}` }),\n  open: (args: readonly string[]): void => { opened = args; },\n});\ntx.command(() => tx.version);\n",
    )
    .start("index.ts")
    .expect("the plugin starts");
    assert_eq!(
        isolate.offered(),
        Offered {
            screen: true,
            command: true,
            provider: false,
            stopping: false,
        }
    );
    assert_eq!(value(&mut isolate), json!(VERSION));
    assert_eq!(
        isolate.call(Offer::Screen, "open", &[json!(["a", "b"])]),
        Ok(Reply::Value(serde_json::Value::Null))
    );
    assert_eq!(
        isolate.call(
            Offer::Screen,
            "view",
            &[json!({ "columns": 80, "rows": 24 })]
        ),
        Ok(Reply::Value(json!({ "type": "text", "text": "80x24 a,b" })))
    );
}

#[test]
fn a_screen_alone_or_a_command_alone_is_enough() {
    let screen = single("tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\n")
        .start("index.ts")
        .expect("the plugin starts");
    assert_eq!(
        screen.offered(),
        Offered {
            screen: true,
            command: false,
            provider: false,
            stopping: false,
        }
    );
    let mut screen = screen;
    let failure = run(&mut screen).expect_err("no command");
    assert_eq!(failure.message, "Error: the plugin offers no command");
    let mut command = single("tx.command(() => undefined);\n")
        .start("index.ts")
        .expect("starts");
    assert_eq!(value(&mut command), serde_json::Value::Null);
    let failure = command
        .call(Offer::Screen, "view", &[])
        .expect_err("no screen");
    assert_eq!(failure.message, "Error: the plugin offers no screen");
}

#[test]
fn a_plugin_that_offers_nothing_or_twice_fails() {
    let nothing = single("export const idle = true;\n").failure("index.ts");
    assert_eq!(nothing.cause, Cause::Registration);
    assert_eq!(
        nothing.to_string(),
        "the plugin offers nothing: its entry module must call tx.mount, tx.command or tx.provide"
    );
    let screen = "{ view: () => ({ type: \"text\" as const, text: \"\" }) }";
    let twice = single(&format!(
        "tx.mount({screen});\ntry {{\n  tx.mount({screen});\n}} catch {{}}\n"
    ))
    .failure("index.ts");
    assert_eq!(twice.cause, Cause::Registration);
    assert_eq!(twice.message, "tx.mount was called more than once");
    let inner = "{ view: () => ({ type: \"text\" as const, text: \"inner\" }) }";
    let reentrant = single(&format!(
        "tx.mount({{ get view() {{ try {{ tx.mount({inner}); }} catch {{}} return () => ({{ type: \"text\" as const, text: \"outer\" }}); }} }});\n"
    ))
    .failure("index.ts");
    assert_eq!(
        reentrant.message,
        "Error: tx.mount was called more than once"
    );
    let commands = single("tx.command(() => 1);\ntx.command(() => 2);\n").failure("index.ts");
    assert_eq!(commands.cause, Cause::Exception);
    assert_eq!(
        commands.message,
        "Error: tx.command was called more than once"
    );
}

#[test]
fn offering_after_the_entry_module_finished_fails_the_plugin() {
    let mut isolate = single("tx.command(() => { tx.command(() => 2); return 1; });\n")
        .start("index.ts")
        .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("a late offer");
    assert_eq!(
        failure.message,
        "Error: tx.command was called after the entry module finished evaluating"
    );
    assert_eq!(run(&mut isolate), Err(failure));

    let mut caught = single("tx.command(() => { try { tx.mount({ view: () => ({ type: \"text\", text: \"\" }) }); } catch {} return 1; });\n")
        .start("index.ts")
        .expect("the plugin starts");
    let failure = run(&mut caught).expect_err("a late offer");
    assert_eq!(failure.cause, Cause::Registration);
}

#[test]
fn what_is_offered_must_have_the_right_shape() {
    let screen = single("tx.mount({} as Screen);\n").failure("index.ts");
    assert_eq!(
        screen.message,
        "TypeError: tx.mount expects a screen: an object with a view function"
    );
    let empty = single("tx.mount(null as unknown as Screen);\n").failure("index.ts");
    assert_eq!(empty.message, screen.message);
    let command = single("tx.command(1 as unknown as Command);\n").failure("index.ts");
    assert_eq!(command.message, "TypeError: tx.command expects a function");
    let mut isolate = single("tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\n")
        .start("index.ts")
        .expect("the plugin starts");
    let unknown = isolate
        .call(Offer::Screen, "draw", &[])
        .expect_err("no such member");
    assert_eq!(
        unknown.message,
        "TypeError: the plugin's screen has no draw function"
    );
    let mut wrong = single("tx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: 1 } as unknown as Screen);\n")
        .start("index.ts")
        .expect("the plugin starts");
    let missing = wrong
        .call(Offer::Screen, "key", &[])
        .expect_err("a key member that is not a function");
    assert_eq!(
        missing.message,
        "TypeError: the plugin's screen has no key function"
    );
}

#[test]
fn a_screen_may_leave_out_its_optional_members() {
    let mut isolate = single("tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\n")
        .start("index.ts")
        .expect("the plugin starts");
    for member in ["key", "event", "open", "paste"] {
        assert_eq!(
            isolate.call(Offer::Screen, member, &[json!({})]),
            Ok(Reply::Value(serde_json::Value::Null)),
            "{member}"
        );
    }
    assert_eq!(
        isolate.call(Offer::Screen, "view", &[json!({})]),
        Ok(Reply::Value(json!({ "type": "text", "text": "" })))
    );
}

#[test]
fn every_capability_member_exists_and_refuses() {
    let messages = command_value(
        "const refusals: string[] = [];\nconst attempt = (run: () => unknown): void => {\n  try {\n    run();\n  } catch (error: unknown) {\n    refusals.push(String(error));\n  }\n};\nconst pending: Promise<unknown>[] = [\n  tx.storage.read(\"key\"),\n  tx.storage.write(\"key\", 1),\n  tx.storage.remove(\"key\"),\n  tx.storage.list(),\n  tx.storage.list(\"key\"),\n  tx.fetch({ url: \"https://example.com\" }),\n  tx.exec({ program: \"git\" }),\n  tx.plugins.list(),\n];\nattempt(() => tx.clipboard.write(\"text\"));\nattempt(() => tx.plugins.open(\"other\"));\nconst rejected = await Promise.allSettled(pending);\nfor (const outcome of rejected) {\n  refusals.push(outcome.status === \"rejected\" ? String(outcome.reason) : \"resolved\");\n}\ntx.command(() => refusals);\n",
    );
    let refusal = |capability: &str| {
        format!(
            "Error: tx.{capability} is refused: the plugin has not declared the {capability} capability, or it was not approved"
        )
    };
    assert_eq!(
        messages,
        json!([
            refusal("clipboard"),
            refusal("plugins"),
            refusal("storage"),
            refusal("storage"),
            refusal("storage"),
            refusal("storage"),
            refusal("storage"),
            refusal("fetch"),
            refusal("exec"),
            refusal("plugins"),
        ])
    );
}

#[test]
fn a_thrown_error_that_only_says_out_of_memory_is_an_exception() {
    for (source, message) in [
        (
            "throw new Error(\"out of memory\");\n",
            "Error: out of memory",
        ),
        ("throw \"out of memory\";\n", "out of memory"),
        (
            "const error = new Error(\"out of memory\");\nerror.name = \"InternalError\";\nthrow error;\n",
            "InternalError: out of memory",
        ),
    ] {
        let failure = single(source).failure("index.ts");
        assert_eq!(failure.cause, Cause::Exception, "{source}");
        assert_eq!(failure.message, message, "{source}");
    }
}

#[test]
fn a_refusal_is_recognised_by_its_error_not_by_its_text() {
    let copied = single(
        "const message = await import(\"lodash\").then(() => \"loaded\", (error: unknown) => (error as Error).message);\nthrow new Error(message);\n",
    )
    .failure("index.ts");
    assert_eq!(copied.cause, Cause::Exception);
    assert_eq!(
        copied.message,
        "Error: cannot load the import \"lodash\": a plugin imports only files of its own marketplace, by a relative path"
    );
    let rethrown = single(
        "try {\n  await import(\"lodash\");\n} catch (error: unknown) {\n  throw error;\n}\n",
    )
    .failure("index.ts");
    assert_eq!(rethrown.cause, Cause::Load);
    assert_eq!(
        rethrown.message,
        "cannot load the import \"lodash\": a plugin imports only files of its own marketplace, by a relative path"
    );
}

#[test]
fn there_is_no_ambient_authority() {
    let names = command_value(
        "const names = Object.getOwnPropertyNames(globalThis).sort();\ntx.command(() => names);\n",
    );
    let mut expected = vec![
        "AggregateError",
        "Array",
        "ArrayBuffer",
        "AsyncDisposableStack",
        "Atomics",
        "BigInt",
        "BigInt64Array",
        "BigUint64Array",
        "Boolean",
        "DataView",
        "Date",
        "DisposableStack",
        "Error",
        "EvalError",
        "FinalizationRegistry",
        "Float16Array",
        "Float32Array",
        "Float64Array",
        "Function",
        "Infinity",
        "Int16Array",
        "Int32Array",
        "Int8Array",
        "Iterator",
        "JSON",
        "Map",
        "Math",
        "NaN",
        "Number",
        "Object",
        "Promise",
        "Proxy",
        "RangeError",
        "ReferenceError",
        "Reflect",
        "RegExp",
        "Set",
        "SharedArrayBuffer",
        "String",
        "SuppressedError",
        "Symbol",
        "SyntaxError",
        "TypeError",
        "URIError",
        "Uint16Array",
        "Uint32Array",
        "Uint8Array",
        "Uint8ClampedArray",
        "WeakMap",
        "WeakRef",
        "WeakSet",
        "decodeURI",
        "decodeURIComponent",
        "encodeURI",
        "encodeURIComponent",
        "escape",
        "eval",
        "globalThis",
        "isFinite",
        "isNaN",
        "parseFloat",
        "parseInt",
        "tx",
        "undefined",
        "unescape",
    ];
    expected.sort_unstable();
    assert_eq!(names, json!(expected));
}

#[test]
fn a_synchronous_run_that_exceeds_the_time_bound_is_stopped() {
    let limits = Limits {
        time: Duration::from_millis(50),
        ..Limits::default()
    };
    let failure = single("for (;;) {}\n")
        .start_with("index.ts", limits)
        .err()
        .expect("the entry never returns");
    assert_eq!(failure.cause, Cause::Time);
    assert_eq!(
        failure.message,
        "the plugin ran longer than the time bound of 50 ms"
    );

    let mut isolate = single(
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: () => { for (;;) {} } });\n",
    )
    .start("index.ts")
    .expect("the plugin starts");
    let failure = isolate
        .call(Offer::Screen, "key", &[json!({})])
        .expect_err("stopped");
    assert_eq!(failure.cause, Cause::Time);
    assert_eq!(failure.position, Some(position("index.ts", 1, 54)));
    assert_eq!(isolate.call(Offer::Screen, "view", &[]), Err(failure));

    let jobs = single("const again = (): Promise<void> => Promise.resolve().then(again);\nvoid again();\ntx.command(() => 1);\n")
        .start_with("index.ts", limits)
        .err()
        .expect("the jobs never end");
    assert_eq!(jobs.cause, Cause::Time);
}

fn computed() -> Duration {
    Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).expect("the thread's processor time")
}

#[test]
fn an_endless_loop_is_stopped_once_it_has_computed_for_the_time_bound() {
    let limits = Limits {
        time: Duration::from_millis(500),
        ..Limits::default()
    };
    let mut isolate = single("tx.command(() => { for (;;) {} });\n")
        .start_with("index.ts", limits)
        .expect("the plugin starts");
    let before = computed();
    let failure = run(&mut isolate).expect_err("the command never returns");
    let spent = computed().saturating_sub(before);
    assert_eq!(failure.cause, Cause::Time);
    assert!(spent >= limits.time, "{spent:?}");
    assert!(spent < 10 * limits.time, "{spent:?}");
}

#[test]
fn the_default_bounds_are_the_initial_limits() {
    assert_eq!(
        Limits::default(),
        Limits {
            time: Duration::from_secs(1),
            memory: 64 * 1024 * 1024
        }
    );
    let started = Instant::now();
    let failure = single("for (;;) {}\n").failure("index.ts");
    assert_eq!(failure.cause, Cause::Time);
    assert!(started.elapsed() >= Duration::from_secs(1));
}

#[test]
fn the_memory_bound_is_enforced_and_the_host_survives() {
    let failure = single("const kept: number[][] = [];\nfor (;;) {\n  kept.push(new Array<number>(1_000_000).fill(1));\n}\n")
        .failure("index.ts");
    assert_eq!(failure.cause, Cause::Memory);
    assert_eq!(
        failure.message,
        "the plugin exceeded the memory bound of 64 MiB"
    );
    let small = Limits {
        memory: 8 * 1024 * 1024,
        ..Limits::default()
    };
    let mut isolate = single("tx.command(() => { const kept: string[] = []; for (;;) { kept.push(\"x\".repeat(1_000_000)); } });\n")
        .start_with("index.ts", small)
        .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("out of memory");
    assert_eq!(failure.cause, Cause::Memory);
    assert_eq!(
        failure.message,
        "the plugin exceeded the memory bound of 8 MiB"
    );
    assert_eq!(
        command_value("tx.command(() => \"still running\");\n"),
        json!("still running")
    );
}

fn granted_memory(source: &str, memory: Option<usize>) -> Result<Reply, Failure> {
    let marketplace = single(source);
    let plugin = Plugin {
        grant: tx_plugin::Grant {
            memory,
            ..tx_plugin::Grant::default()
        },
        ..marketplace.plugin("index.ts")
    };
    Desktop::new(VERSION, Limits::default())
        .start(&plugin)
        .and_then(|mut isolate| run(&mut isolate))
}

#[test]
fn a_plugin_s_own_memory_bound_replaces_the_default() {
    let holding = |count: usize| {
        format!(
            "tx.command(() => {{ const kept: string[] = []; for (let index = 0; index < {count}; index += 1) {{ kept.push(\"x\".repeat(1_000_000) + index); }} return kept.length; }});\n"
        )
    };
    let failure = granted_memory(&holding(96), None).expect_err("over the default bound");
    assert_eq!(failure.cause, Cause::Memory);
    assert_eq!(
        failure.message,
        "the plugin exceeded the memory bound of 64 MiB"
    );
    assert_eq!(
        granted_memory(&holding(96), Some(256 * 1024 * 1024)),
        Ok(Reply::Value(json!(96)))
    );
    let failure =
        granted_memory(&holding(1024), Some(256 * 1024 * 1024)).expect_err("over the raised bound");
    assert_eq!(failure.cause, Cause::Memory);
    assert_eq!(
        failure.message,
        "the plugin exceeded the memory bound of 256 MiB"
    );
    assert_eq!(
        granted_memory(&holding(24), None),
        Ok(Reply::Value(json!(24)))
    );
    let failure =
        granted_memory(&holding(24), Some(16 * 1024 * 1024)).expect_err("over the lowered bound");
    assert_eq!(failure.cause, Cause::Memory);
    assert_eq!(
        failure.message,
        "the plugin exceeded the memory bound of 16 MiB"
    );
}

#[test]
fn a_description_the_plugin_no_longer_holds_does_not_count_towards_its_memory() {
    let source = "tx.mount({ view: () => Object.freeze(Object.defineProperty({ type: \"text\", text: \"a\" }, \"weight\", { value: \"x\".repeat(40_000_000) })) });\n";
    let mut isolate = single(source).start("index.ts").expect("the plugin starts");
    for _ in 0..4 {
        assert_eq!(
            isolate.call(
                Offer::Screen,
                "view",
                &[json!({ "columns": 80, "rows": 24 })]
            ),
            Ok(Reply::Value(json!({ "type": "text", "text": "a" })))
        );
    }
}

#[test]
fn a_plugin_s_own_memory_bound_sets_its_module_and_result_bounds() {
    let oversized = format!(
        "export type Text = \"{}\";\ntx.command(() => 1);\n",
        "a".repeat(64 * 1024)
    );
    let failure = granted_memory(&oversized, Some(1024 * 1024)).expect_err("a module too large");
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        "cannot read index.ts: a module is at most 65536 bytes, a sixteenth of the memory bound"
    );
    assert_eq!(granted_memory(&oversized, None), Ok(Reply::Value(json!(1))));
    let returning = "tx.command(() => \"r\".repeat(70_000));\n";
    let failure = granted_memory(returning, Some(1024 * 1024)).expect_err("a result too large");
    assert_eq!(
        failure.message,
        "the plugin returned more than 65536 bytes of data, a sixteenth of the memory bound"
    );
    assert!(granted_memory(returning, None).is_ok());
}

#[test]
fn unbounded_recursion_is_a_failure_not_a_crash() {
    let failure = single("const deeper = (depth: number): number => deeper(depth + 1) + 1;\ntx.command(() => deeper(0));\n")
        .start("index.ts")
        .and_then(|mut isolate| run(&mut isolate))
        .expect_err("the stack overflows");
    assert_eq!(failure.cause, Cause::Exception);
    assert!(failure.message.starts_with("RangeError"), "{failure}");
}

#[test]
fn a_failure_carries_its_position_in_the_original_source() {
    let marketplace = Marketplace::new()
        .with("index.ts", "import { compute } from \"./lib.ts\";\ntx.command((): number => compute(2));\n")
        .with(
            "lib.ts",
            "interface Input {\n  readonly value: number;\n}\n\nexport function compute(value: number): number {\n  const input: Input = { value };\n  if (input.value > 1) { throw new Error(\"too large: \" + String(input.value)); }\n  return input.value;\n}\n",
        );
    let mut isolate = marketplace.start("index.ts").expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("the command throws");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, "Error: too large: 2");
    assert_eq!(failure.position, Some(position("lib.ts", 7, 65)));
    assert_eq!(failure.to_string(), "lib.ts:7:65: Error: too large: 2");
}

#[test]
fn every_line_end_of_the_language_counts_the_same_in_every_position() {
    for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        for (last, place) in [
            ("  throw new Error(\"late\");", (3, 13)),
            ("  import \"lodash\";", (3, 10)),
            ("  const 1;", (3, 9)),
        ] {
            let source = format!("const one: number = 1;{end}{end}{last}");
            let failure = single(&source).failure("index.ts");
            assert_eq!(
                failure.position,
                Some(position("index.ts", place.0, place.1)),
                "{end:?} {last}"
            );
        }
    }
}

#[test]
fn a_line_separator_or_wide_text_does_not_move_an_error_on_the_desktop() {
    let first = "export const first = 1;";
    let late = "throw new Error(\"late\");";
    let nested = "${(() => { throw new Error(\"late\"); })()}";
    for (source, line, column) in [
        (
            format!("{first}\nexport const text = `one\u{2028}two\u{2028}three`;\n{late}\n"),
            5,
            11,
        ),
        (
            format!("{first}\nexport const text = `one\u{2029}two\u{2029}three`;\n{late}\n"),
            5,
            11,
        ),
        (
            format!("\"one\u{2028}two\u{2028}three\";\n{first}\n{late}\n"),
            5,
            11,
        ),
        (
            format!("\"one\u{2029}two\u{2029}three\";\n{first}\n{late}\n"),
            5,
            11,
        ),
        (
            format!("\"one\\\rtwo\\\rthree\";\n{first}\n{late}\n"),
            5,
            11,
        ),
        (
            format!("\"one\\\r\ntwo\\\r\nthree\";\n{first}\n{late}\n"),
            5,
            11,
        ),
        (
            format!("{first}\nexport const text = `one\u{2028}two{nested}`;\n"),
            3,
            25,
        ),
        (
            format!("{first}\nexport const text = `one\u{2028}two${{missing}}`;\n"),
            3,
            6,
        ),
        (
            format!("{first}\nexport const text = `one\u{2029}é😀${{missing}}${{first}}`;\n"),
            3,
            6,
        ),
        (
            format!("{first}\nexport const text = \"é😀é😀é😀é😀\" + missing + first;\n"),
            2,
            38,
        ),
    ] {
        let failure = single(&source).failure("index.ts");
        assert_eq!(
            failure.position,
            Some(position("index.ts", line, column)),
            "{source:?}"
        );
    }
}

#[test]
fn thrown_values_that_are_not_errors_are_described() {
    assert_eq!(
        single("throw \"plain text\";\n")
            .failure("index.ts")
            .message,
        "plain text"
    );
    assert!(
        single("throw 42;\n")
            .failure("index.ts")
            .message
            .starts_with("a thrown ")
    );
    assert_eq!(
        single("throw new Error();\n").failure("index.ts").message,
        "Error"
    );
    let unnamed = single("const error = new Error(\"quiet\");\nObject.defineProperty(error, \"name\", { value: 7 });\nthrow error;\n")
        .failure("index.ts");
    assert_eq!(unnamed.message, "quiet");
}

#[test]
fn asynchronous_results_settle_or_wait() {
    let mut isolate = single(
        "let calls = 0;\ntx.command(async (): Promise<number> => { calls += 1; if (calls === 1) { return 5; } if (calls === 2) { return await new Promise<number>(() => {}); } throw new Error(\"rejected\"); });\n",
    )
    .start("index.ts")
    .expect("the plugin starts");
    assert_eq!(run(&mut isolate), Ok(Reply::Value(json!(5))));
    assert_eq!(run(&mut isolate), Ok(Reply::Waiting));
    let failure = run(&mut isolate).expect_err("the promise rejects");
    assert_eq!(failure.message, "Error: rejected");

    let mut handled = single("tx.command(() => { const refused = Promise.reject(new Error(\"handled elsewhere\")); refused.catch(() => undefined); return refused; });\n")
        .start("index.ts")
        .expect("the plugin starts");
    let failure = run(&mut handled).expect_err("the returned promise rejected");
    assert_eq!(failure.message, "Error: handled elsewhere");
    assert_eq!(failure.position, Some(position("index.ts", 1, 55)));

    let never =
        single("await new Promise<void>(() => {});\ntx.command(() => 1);\n").failure("index.ts");
    assert_eq!(never.cause, Cause::Load);
    assert!(
        never
            .message
            .starts_with("the entry module did not finish evaluating")
    );
}

#[test]
fn a_rejection_nobody_handles_fails_the_plugin_and_a_handled_one_does_not() {
    let unhandled = single("void Promise.reject(new Error(\"ignored\"));\ntx.command(() => 1);\n")
        .failure("index.ts");
    assert_eq!(unhandled.message, "Error: ignored");
    let handled = command_value(
        "const late = Promise.reject(new Error(\"later\"));\nlet seen = \"\";\nlate.catch((error: unknown) => { seen = String(error); });\nawait Promise.resolve();\ntx.command(() => seen);\n",
    );
    assert_eq!(handled, json!("Error: later"));
}

#[test]
fn results_cross_as_plain_data() {
    let mut isolate = single("let call = 0;\ntx.command(() => { call += 1; return call === 1 ? { nested: [1, \"two\", true, null] } : 10n; });\n")
        .start("index.ts")
        .expect("the plugin starts");
    assert_eq!(
        run(&mut isolate),
        Ok(Reply::Value(json!({ "nested": [1, "two", true, null] })))
    );
    let failure = run(&mut isolate).expect_err("a big integer is not plain data");
    assert_eq!(
        failure.message,
        "the plugin returned a value that is not plain data: root is a bigint"
    );
    let mut isolate = single("tx.command(() => \"\\uD800\");\n")
        .start("index.ts")
        .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("a lone surrogate is not text");
    assert_eq!(failure.cause, Cause::Exception);
    assert!(
        failure
            .message
            .starts_with("the plugin returned a value that is not plain data: "),
        "{failure}"
    );
}

#[test]
fn a_result_that_is_not_plain_data_is_named_by_its_path_before_it_is_copied() {
    let mut isolate =
        single("class Point { x = 1; }\ntx.command(() => ({ list: [1, { at: new Point() }] }));\n")
            .start("index.ts")
            .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("a class instance is not plain data");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(
        failure.message,
        "the plugin returned a value that is not plain data: root.list[1].at is an instance of Point"
    );
}

#[test]
fn the_path_to_a_result_that_is_not_plain_data_is_bounded() {
    let mut isolate =
        single("const name = \"n\".repeat(1_000_000);\ntx.command(() => ({ [name]: () => 1 }));\n")
            .start("index.ts")
            .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("a function is not plain data");
    let prefix = "the plugin returned a value that is not plain data: root.nnn";
    assert!(
        failure.message.starts_with(prefix),
        "{}",
        &failure.message[..80]
    );
    assert_eq!(
        failure.message,
        format!(
            "the plugin returned a value that is not plain data: root.{} [truncated]",
            "n".repeat(16 * 1024 - "root.".len())
        )
    );
}

#[test]
fn what_key_event_open_and_paste_return_is_not_read() {
    let mut isolate = single(
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: () => new Map(), event: () => () => 1, open: async () => new Set(), paste: () => [1] });\n",
    )
    .start("index.ts")
    .expect("the plugin starts");
    for member in ["key", "event", "open", "paste"] {
        assert_eq!(
            isolate.call(Offer::Screen, member, &[json!({})]),
            Ok(Reply::Value(serde_json::Value::Null)),
            "{member}"
        );
    }
    let mut rejecting = single(
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }), key: async () => { throw new Error(\"key broke\"); } });\n",
    )
    .start("index.ts")
    .expect("the plugin starts");
    let failure = rejecting
        .call(Offer::Screen, "key", &[json!({})])
        .expect_err("a rejected key handler fails");
    assert_eq!(failure.message, "Error: key broke");
}

#[test]
fn a_failed_plugin_stays_failed_until_it_is_started_afresh() {
    let marketplace = single(
        "let calls = 0;\ntx.command(() => { calls += 1; if (calls === 2) { throw new Error(\"second call\"); } return calls; });\n",
    );
    let mut first = marketplace.start("index.ts").expect("the plugin starts");
    assert_eq!(value(&mut first), json!(1));
    let failure = run(&mut first).expect_err("the second call throws");
    assert_eq!(run(&mut first), Err(failure));
    let mut reloaded = marketplace
        .start("index.ts")
        .expect("the plugin starts again");
    assert_eq!(value(&mut reloaded), json!(1));
}

#[test]
fn isolates_share_nothing() {
    let marketplace = single(
        "const shared = globalThis as unknown as { count?: number };\nshared.count = (shared.count ?? 0) + 1;\ntx.command(() => shared.count);\n",
    );
    let mut first = marketplace.start("index.ts").expect("the plugin starts");
    let mut second = marketplace.start("index.ts").expect("the plugin starts");
    assert_eq!(value(&mut first), json!(1));
    assert_eq!(value(&mut second), json!(1));
}

#[test]
fn a_plugin_cannot_block_waiting_on_shared_memory() {
    let failure = start_in_time(
        single(
            "const cell = new Int32Array(new SharedArrayBuffer(4));\nconst woken = Atomics.wait(cell, 0, 0);\ntx.command(() => woken);\n",
        ),
        Limits::default(),
    );
    assert_eq!(failure.message, "TypeError: cannot block in this thread");
}

#[test]
fn a_memory_bound_too_small_to_start_the_engine_is_a_memory_failure() {
    let failure = single("tx.command(() => 1);")
        .start_with(
            "index.ts",
            Limits {
                time: Duration::from_secs(1),
                memory: 1024,
            },
        )
        .err()
        .expect("the engine cannot start");
    assert_eq!(failure.cause, Cause::Memory);
    assert_eq!(
        failure.message,
        "the plugin exceeded the memory bound of 1024 bytes"
    );
}

#[test]
fn a_memory_bound_too_small_for_the_tx_object_fails_the_start_and_the_host_survives() {
    let marketplace = single("tx.command(() => 1);");
    let starved = marketplace.start_with(
        "index.ts",
        Limits {
            time: Duration::from_secs(1),
            memory: 128 * 1024,
        },
    );
    assert!(starved.is_err());
    let mut isolate = marketplace.start("index.ts").expect("the plugin starts");
    assert_eq!(run(&mut isolate), Ok(Reply::Value(json!(1))));
}

const LOOPING: &str = "const looping = (property: string): Error => {\n  const error = new Error(\"hidden\");\n  Object.defineProperty(error, property, { get: (): never => { for (;;) {} } });\n  return error;\n};\n";

fn within_bound(entry: String, member: Option<&'static str>) -> Failure {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let limits = Limits {
            time: Duration::from_millis(50),
            ..Limits::default()
        };
        let outcome = single(&entry)
            .start_with("index.ts", limits)
            .and_then(|mut isolate| match member {
                Some(member) => run_member(&mut isolate, member),
                None => Ok(Reply::Waiting),
            });
        sender.send(outcome).expect("the outcome is sent");
    });
    let outcome = receiver
        .recv_timeout(Duration::from_secs(60))
        .expect("the host stays responsive");
    outcome.expect_err("the plugin is stopped")
}

fn run_member(isolate: &mut DesktopIsolate, member: &str) -> Result<Reply, Failure> {
    if member.is_empty() {
        isolate.call(Offer::Command, "", &[])
    } else {
        isolate.call(Offer::Screen, member, &[])
    }
}

#[test]
fn reading_what_a_plugin_threw_is_bounded_in_time() {
    let cases = [
        ("throw looping(\"message\");\n", None),
        ("throw looping(\"name\");\n", None),
        ("throw looping(\"stack\");\n", None),
        (
            "tx.command(() => { throw looping(\"message\"); });\n",
            Some(""),
        ),
        (
            "tx.command(() => { throw looping(\"stack\"); });\n",
            Some(""),
        ),
        (
            "tx.command(() => { const failed = Promise.reject(looping(\"message\")); failed.catch(() => undefined); return failed; });\n",
            Some(""),
        ),
        (
            "tx.command(() => { void Promise.reject(looping(\"name\")); return 1; });\n",
            Some(""),
        ),
        (
            "tx.command(() => ({ get endless(): never { for (;;) {} } }));\n",
            Some(""),
        ),
        (
            "tx.mount({ view: () => { throw looping(\"message\"); } });\n",
            Some("view"),
        ),
    ];
    for (body, member) in cases {
        let failure = within_bound(format!("{LOOPING}{body}"), member);
        assert_eq!(failure.cause, Cause::Time, "{body}: {failure}");
        assert_eq!(
            failure.message, "the plugin ran longer than the time bound of 50 ms",
            "{body}"
        );
    }
}

fn fifo(marketplace: &Marketplace, name: &str) {
    let status = std::process::Command::new("mkfifo")
        .arg(marketplace.root().join(name))
        .status()
        .expect("mkfifo runs");
    assert!(status.success());
}

fn start_in_time(marketplace: Marketplace, limits: Limits) -> Failure {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = marketplace.start_with("index.ts", limits).err();
        sender.send(outcome).expect("the outcome is sent");
    });
    receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the host stays responsive")
        .expect("the plugin fails to load")
}

#[test]
fn a_module_that_is_not_a_regular_file_is_refused_without_opening_it() {
    let imported = single("import \"./pipe.ts\";\ntx.command(() => 1);\n");
    fifo(&imported, "pipe.ts");
    let failure = start_in_time(imported, Limits::default());
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        "cannot load the import \"./pipe.ts\": it is not a regular file"
    );
    let entry = Marketplace::new();
    fifo(&entry, "index.ts");
    let failure = start_in_time(entry, Limits::default());
    assert_eq!(
        failure.message,
        "cannot load the entry \"index.ts\": it is not a regular file"
    );
}

#[test]
fn module_sources_are_bounded_by_the_memory_bound() {
    let limits = Limits {
        memory: 1024 * 1024,
        ..Limits::default()
    };
    let oversized = format!("export type Text = \"{}\";\n", "a".repeat(64 * 1024));
    let failure = start_in_time(
        single("import { text } from \"./lib.ts\";\ntx.command(() => text);\n")
            .with("lib.ts", &oversized.replace("type Text", "const text")),
        limits,
    );
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        "cannot read lib.ts: a module is at most 65536 bytes, a sixteenth of the memory bound"
    );
    let entry = start_in_time(single(&oversized), limits);
    assert_eq!(
        entry.message,
        "cannot read index.ts: a module is at most 65536 bytes, a sixteenth of the memory bound"
    );
    let part = format!("export type Text = \"{}\";\n", "a".repeat(60 * 1024));
    let imports = (0..20)
        .map(|index| format!("import \"./part{index}.ts\";\n"))
        .collect::<Vec<_>>()
        .concat();
    let mut marketplace = single(&format!("{imports}tx.command(() => 1);\n"));
    for index in 0..20 {
        marketplace = marketplace.with(&format!("part{index}.ts"), &part);
    }
    let failure = start_in_time(marketplace, limits);
    assert_eq!(failure.cause, Cause::Load);
    assert!(
        failure.message.ends_with(
            ": the modules of one plugin are at most 1048576 bytes together, the memory bound"
        ),
        "{failure}"
    );
    let within = (0..16)
        .map(|index| format!("import \"./part{index}.ts\";\n"))
        .collect::<Vec<_>>()
        .concat();
    let mut marketplace = single(&format!("{within}tx.command(() => 1);\n"));
    for index in 0..16 {
        marketplace = marketplace.with(&format!("part{index}.ts"), &part);
    }
    assert!(marketplace.start_with("index.ts", limits).is_ok());
}

#[test]
fn a_module_that_is_not_text_is_refused() {
    let marketplace = single("import \"./lib.ts\";\ntx.command(() => 1);\n");
    fs::write(marketplace.root().join("lib.ts"), [0xff, 0xfe]).expect("the file is written");
    let failure = marketplace.failure("index.ts");
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        "cannot read lib.ts: stream did not contain valid UTF-8"
    );
}

const REENTRANT: &str = "const reentrant = (): Error => {\n  const error = new Error(\"outer\");\n  Object.defineProperty(error, \"message\", {\n    get: (): string => {\n      void Promise.reject(new Error(\"inner\"));\n      return \"outer\";\n    },\n  });\n  return error;\n};\n";

#[test]
fn a_rejection_raised_while_the_host_describes_a_rejection_fails_only_the_plugin() {
    let failure = single(&format!(
        "{REENTRANT}void Promise.reject(reentrant());\ntx.command(() => 1);\n"
    ))
    .failure("index.ts");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, "Error: outer");
    let mut isolate = single(&format!(
        "{REENTRANT}tx.command(() => {{ void Promise.reject(reentrant()); return 1; }});\n"
    ))
    .start("index.ts")
    .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("the rejection is not handled");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, "Error: outer");
    let mut handled = single(&format!(
        "{REENTRANT}tx.command(() => {{ const failed = Promise.reject(reentrant()); failed.catch(() => undefined); return 1; }});\n"
    ))
    .start("index.ts")
    .expect("the plugin starts");
    assert_eq!(run(&mut handled), Ok(Reply::Value(json!(1))));
}

#[test]
fn a_refusal_whose_error_runs_plugin_code_fails_only_the_plugin() {
    let failure = single(
        "Object.defineProperty(Error.prototype, \"message\", { set: (): void => { void Promise.reject(new Error(\"inner\")); void import(\"./other.ts\"); }, configurable: true });\nconst loaded = await import(\"lodash\").then(() => \"loaded\", (error: unknown) => String(error));\ntx.command(() => loaded);\n",
    )
    .with("other.ts", "export const other = 1;\n")
    .failure("index.ts");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, "Error: inner");
}

#[test]
fn what_the_host_keeps_of_plugin_text_is_bounded() {
    let limit = 16 * 1024;
    let thrown = single("throw \"y\".repeat(1 << 20);\n").failure("index.ts");
    assert_eq!(thrown.message, format!("{} [truncated]", "y".repeat(limit)));
    let error = single("throw new Error(\"z\".repeat(1 << 20));\n").failure("index.ts");
    assert_eq!(
        error.message,
        format!("Error: {} [truncated]", "z".repeat(limit))
    );
    let split = single("throw \"a\" + \"é\".repeat(1 << 16);\n").failure("index.ts");
    assert!(
        split.message.ends_with("\u{fffd} [truncated]"),
        "{}",
        &split.message[split.message.len() - 32..]
    );
    let exact = single("throw \"b\".repeat(16 * 1024);\n").failure("index.ts");
    assert_eq!(exact.message, "b".repeat(limit));
}

#[test]
fn results_are_bounded_by_the_memory_bound() {
    let limits = Limits {
        memory: 1024 * 1024,
        ..Limits::default()
    };
    let source = "tx.command((invocation: { text: string; size: number }) => invocation.text.repeat(invocation.size));\n";
    let mut isolate = single(source)
        .start_with("index.ts", limits)
        .expect("the plugin starts");
    let limit =
        "the plugin returned more than 65536 bytes of data, a sixteenth of the memory bound";
    assert_eq!(
        isolate.call(Offer::Command, "", &[json!({"text": "r", "size": 65_534})]),
        Ok(Reply::Value(json!("r".repeat(65_534))))
    );
    let failure = isolate
        .call(Offer::Command, "", &[json!({"text": "r", "size": 65_535})])
        .expect_err("the result is too large");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, limit);
    let mut isolate = single(source)
        .start_with("index.ts", limits)
        .expect("the plugin starts");
    let failure = isolate
        .call(Offer::Command, "", &[json!({"text": "é", "size": 32_768})])
        .expect_err("the result is too large in bytes");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, limit);
}

#[test]
fn a_result_is_measured_inside_the_engine_before_it_is_copied() {
    let limits = Limits {
        memory: 1024 * 1024,
        ..Limits::default()
    };
    let mut isolate = single(
        "tx.command((invocation: { size: number }) => new Array<string>(invocation.size).fill(\"é\".repeat(1_000)));\n",
    )
    .start_with("index.ts", limits)
    .expect("the plugin starts");
    let failure = isolate
        .call(Offer::Command, "", &[json!({"size": 300})])
        .expect_err("the result is too large");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(
        failure.message,
        "the plugin returned more than 65536 bytes of data, a sixteenth of the memory bound"
    );
}

#[test]
fn copying_a_checked_result_is_bounded_by_the_memory_bound() {
    let limits = Limits {
        memory: 1024 * 1024,
        ..Limits::default()
    };
    let mut isolate =
        single("tx.command(() => new Array<string>(4_000).fill(\"é\".repeat(1_000)));\n")
            .start_with("index.ts", limits)
            .expect("the plugin starts");
    let failure = run(&mut isolate).expect_err("the copy does not fit");
    assert_eq!(failure.cause, Cause::Memory);
}

#[test]
fn plugin_text_is_cut_inside_the_engine_before_it_is_copied() {
    let limits = Limits {
        memory: 8 * 1024 * 1024,
        ..Limits::default()
    };
    let failure = single("throw new Error(\"é\".repeat(3_000_000));\n")
        .start_with("index.ts", limits)
        .err()
        .expect("the plugin throws");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(
        failure.message,
        format!("Error: {} [truncated]", "é".repeat(8 * 1024))
    );
}

#[test]
fn a_long_specifier_or_entry_is_shortened_in_its_diagnostic_but_resolved_in_full() {
    let limit = 16 * 1024;
    let detour = "./".repeat(9_000);
    let marketplace = single(&format!(
        "import {{ value }} from \"{detour}lib.ts\";\ntx.command(() => value);\n"
    ))
    .with("lib.ts", "export const value = \"resolved\";\n");
    let mut isolate = marketplace.start("index.ts").expect("the plugin starts");
    assert_eq!(value(&mut isolate), json!("resolved"));
    let shortened = format!("{} [truncated]", &detour[..limit]);
    let missing = single(&format!(
        "import {{ value }} from \"{detour}missing.ts\";\ntx.command(() => value);\n"
    ))
    .failure("index.ts");
    assert_eq!(missing.cause, Cause::Load);
    assert!(
        missing.message.starts_with(&format!(
            "cannot load the import \"{shortened}\": no such file in the marketplace"
        )),
        "{}",
        &missing.message[..64]
    );
    let bare = "b".repeat(limit + 1);
    let refused = single(&format!(
        "import {{ value }} from \"{bare}\";\ntx.command(() => value);\n"
    ))
    .failure("index.ts");
    assert_eq!(
        refused.message,
        format!(
            "cannot load the import \"{} [truncated]\": a plugin imports only files of its own marketplace, by a relative path",
            &bare[..limit]
        )
    );
    let entry = single("tx.command(() => 1);\n").failure(&format!("{detour}missing.ts"));
    assert!(
        entry.message.starts_with(&format!(
            "cannot load the entry \"{shortened}\": no such file in the marketplace"
        )),
        "{}",
        &entry.message[..64]
    );
}

#[test]
fn a_transformer_diagnostic_is_shortened() {
    let name = "m".repeat(20_000);
    let failure = single(&format!(
        "abstract class A {{\n  abstract {name}(): void {{}}\n}}\ntx.command(() => 1);\n"
    ))
    .failure("index.ts");
    assert_eq!(failure.cause, Cause::Load);
    assert_eq!(
        failure.message,
        format!(
            "Method '{} [truncated]",
            &name[..16 * 1024 - "Method '".len()]
        )
    );
    assert_eq!(failure.position, Some(position("index.ts", 2, 12)));
}
