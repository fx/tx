use std::fs;

use tx_plugin::Value;

use crate::support::{Ran, Sandbox};

const STORING: &str = "tx.command(async (invocation: Invocation) => {\n  const [op, given, value] = invocation.args;\n  const key = given.startsWith(\"\\\"\") ? JSON.parse(given) : given;\n  try {\n    const result = op === \"read\" ? await tx.storage.read(key) : op === \"write\" ? await tx.storage.write(key, JSON.parse(value)) : await tx.storage.remove(key);\n    invocation.out(JSON.stringify(result === undefined ? { absent: true } : { value: result }) + \"\\n\");\n  } catch (error) {\n    invocation.out(`error: ${(error as Error).message}\\n`);\n  }\n});\n";

fn installed(declared: bool, approved: bool) -> Sandbox {
    let sandbox = Sandbox::new();
    let capabilities = if declared {
        r#", "capabilities": {"storage": true}"#
    } else {
        ""
    };
    sandbox.marketplace(
        "tools",
        &format!(r#"{{"name": "notes", "entry": "index.ts"{capabilities}}}"#),
        &[("index.ts", STORING)],
    );
    if approved {
        Sandbox::files(
            &sandbox.data().join("tx/approvals"),
            &[(
                "tools.json",
                r#"{"plugins": {"notes": {"capabilities": {"storage": true}}}}"#,
            )],
        );
    }
    sandbox
}

fn said(ran: &Ran) -> &str {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out.trim_end()
}

fn parsed(text: &str) -> Value {
    text.parse().expect("JSON")
}

fn document(sandbox: &Sandbox) -> Value {
    parsed(&fs::read_to_string(sandbox.data().join("tx/config.json")).expect("the document"))
}

#[test]
fn a_value_written_by_one_run_is_read_by_the_next_and_kept_in_the_document() {
    let sandbox = installed(true, true);
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"absent":true}"#
    );
    assert!(!sandbox.data().join("tx/config.json").exists());
    Sandbox::files(
        &sandbox.data().join("tx"),
        &[(
            "config.json",
            r#"{"theme": "dark", "marketplace": [{"source": "/srv/tools", "name": "tools"}]}"#,
        )],
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "settings", r#"{"pageSize": 40}"#])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"value":{"pageSize":40}}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "marketplace", "1"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        document(&sandbox),
        parsed(
            r#"{
                "theme": "dark",
                "marketplace": [{"source": "/srv/tools", "name": "tools"}],
                "plugins": {"tools/notes": {"settings": {"pageSize": 40}, "marketplace": 1}}
            }"#
        )
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "remove", "settings"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"absent":true}"#
    );
}

#[test]
fn an_entry_seeded_by_hand_is_what_the_plugin_reads() {
    let sandbox = installed(true, true);
    Sandbox::files(
        &sandbox.data().join("tx"),
        &[(
            "config.json",
            r#"{"plugins": {"tools/notes": {"lastOpened": "inbox"}}}"#,
        )],
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "lastOpened"])),
        r#"{"value":"inbox"}"#
    );
}

#[test]
fn a_corrupt_document_rejects_the_call_and_is_left_as_it_was() {
    let sandbox = installed(true, true);
    let path = sandbox.data().join("tx/config.json");
    Sandbox::files(
        &sandbox.data().join("tx"),
        &[("config.json", "{\"plugins\"")],
    );
    for args in [vec!["notes", "read", "k"], vec!["notes", "write", "k", "1"]] {
        let ran = sandbox.run(&args);
        let message = said(&ran);
        assert!(
            message.starts_with(&format!(
                "error: tx.storage failed: {} is not valid JSON",
                path.display()
            )),
            "{ran:?}"
        );
    }
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        "{\"plugins\""
    );
}

#[test]
fn a_plugin_that_did_not_declare_storage_stores_nothing() {
    let sandbox = installed(false, false);
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "k", "1"])),
        "error: tx.storage is refused: the plugin has not declared the storage capability, or it was not approved"
    );
    assert!(!sandbox.data().join("tx/config.json").exists());
}

const UNPAIRED: &str = r#"{
  "theme": "\udead dark",
  "\ud800odd": [1, "\udc00"],
  "plugins": {
    "other/board": {"k\ud800": "v\udfff", "n": 1.50e2},
    "tools/notes": {"seed": "\ud800"}
  }
}
"#;

#[test]
fn an_unpaired_surrogate_round_trips_and_the_rest_of_the_document_is_kept() {
    let sandbox = installed(true, true);
    let path = sandbox.data().join("tx/config.json");
    Sandbox::files(&sandbox.data().join("tx"), &[("config.json", UNPAIRED)]);
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "seed"])),
        r#"{"value":"\ud800"}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", r#""k\ud800""#, r#"{"list": ["\udc00x"]}"#])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", r#""k\ud800""#])),
        r#"{"value":{"list":["\udc00x"]}}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", r#""k\ud801""#])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        r#"{
  "theme": "\udead dark",
  "\ud800odd": [1, "\udc00"],
  "plugins": {
    "other/board": {"k\ud800": "v\udfff", "n": 1.50e2},
    "tools/notes": {
      "seed": "\ud800",
      "k\ud800": {
        "list": [
          "\udc00x"
        ]
      }
    }
  }
}
"#
    );
}
