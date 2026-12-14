use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use tx_plugin::Value;

use crate::support::{Ran, Sandbox};

const STORING: &str = "tx.command(async (invocation: Invocation) => {\n  const [op, given, value] = invocation.args;\n  const key = given === undefined ? undefined : given.startsWith(\"\\\"\") ? JSON.parse(given) : given;\n  try {\n    const result = op === \"read\" ? await tx.storage.read(key) : op === \"write\" ? await tx.storage.write(key, JSON.parse(value)) : op === \"list\" ? await tx.storage.list(key) : await tx.storage.remove(key);\n    invocation.out(JSON.stringify(result === undefined ? { absent: true } : { value: result }) + \"\\n\");\n  } catch (error) {\n    invocation.out(`error: ${(error as Error).message}\\n`);\n  }\n});\n";

const APPROVED: &str = r#"{"plugins": {"notes": {"capabilities": {"storage": true}}, "board": {"capabilities": {"storage": true}}}}"#;

fn installed(declared: bool) -> Sandbox {
    let sandbox = Sandbox::new();
    let capabilities = if declared {
        r#", "capabilities": {"storage": true}"#
    } else {
        ""
    };
    sandbox.marketplace(
        "tools",
        &format!(
            r#"{{"name": "notes", "entry": "index.ts"{capabilities}}}, {{"name": "board", "entry": "index.ts"{capabilities}}}"#
        ),
        &[("index.ts", STORING)],
    );
    if declared {
        Sandbox::files(
            &sandbox.data().join("tx/approvals"),
            &[("tools.json", APPROVED)],
        );
    }
    sandbox
}

fn said(ran: &Ran) -> &str {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out.trim_end()
}

fn notes(sandbox: &Sandbox) -> PathBuf {
    sandbox.data().join("tx/storage/tools/notes")
}

fn listed(sandbox: &Sandbox, relative: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(sandbox.data().join(relative))
        .expect("a directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_value_written_by_one_run_is_read_by_the_next_from_a_file_of_its_own() {
    let sandbox = installed(true);
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"absent":true}"#
    );
    assert_eq!(said(&sandbox.run(&["notes", "list"])), r#"{"value":[]}"#);
    assert!(!sandbox.data().join("tx/storage").exists());
    let seeded = r#"{"theme": "dark", "marketplace": [{"source": "/srv/tools", "name": "tools"}]}"#;
    Sandbox::files(&sandbox.data().join("tx"), &[("config.json", seeded)]);
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "settings", r#"{"pageSize": 40}"#])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"value":{"pageSize":40}}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "chat/1", "1"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "marketplace", "1"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        listed(&sandbox, "tx/storage/tools/notes"),
        ["chat%2F1.json", "marketplace.json", "settings.json"]
    );
    assert_eq!(
        fs::read_to_string(notes(&sandbox).join("settings.json")).expect("the value"),
        r#"{"pageSize":40}"#
    );
    assert_eq!(
        fs::read_to_string(sandbox.data().join("tx/config.json")).expect("the document"),
        seeded
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "list"])),
        r#"{"value":["chat/1","marketplace","settings"]}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "list", "chat/"])),
        r#"{"value":["chat/1"]}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "remove", "settings"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        listed(&sandbox, "tx/storage/tools/notes"),
        ["chat%2F1.json", "marketplace.json"]
    );
}

#[test]
fn two_plugins_with_one_key_stay_apart() {
    let sandbox = installed(true);
    said(&sandbox.run(&["notes", "write", "settings", "\"notes\""]));
    said(&sandbox.run(&["board", "write", "settings", "\"board\""]));
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "settings"])),
        r#"{"value":"notes"}"#
    );
    assert_eq!(
        said(&sandbox.run(&["board", "read", "settings"])),
        r#"{"value":"board"}"#
    );
    assert_eq!(listed(&sandbox, "tx/storage/tools"), ["board", "notes"]);
}

#[test]
fn a_file_written_by_hand_is_read_and_listed_and_a_broken_one_is_reported() {
    let sandbox = installed(true);
    let directory = notes(&sandbox);
    Sandbox::files(
        &directory,
        &[
            ("lastOpened.json", "\"inbox\"\n"),
            ("chat%2F1.json", "{ \"pageSize\": 40 }"),
            ("broken.json", "{\"open\": "),
            ("notes.txt", "not a value"),
        ],
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "lastOpened"])),
        r#"{"value":"inbox"}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "list"])),
        r#"{"value":["broken","chat/1","lastOpened"]}"#
    );
    let broken = said(&sandbox.run(&["notes", "read", "broken"])).to_owned();
    assert!(
        broken.starts_with(&format!(
            "error: tx.storage failed: {} is not valid JSON: ",
            directory.join("broken.json").display()
        )),
        "{broken}"
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "broken", "true"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "broken"])),
        r#"{"value":true}"#
    );
    assert_eq!(
        fs::read_to_string(directory.join("notes.txt")).expect("left as it is"),
        "not a value"
    );
}

#[test]
fn a_corrupt_document_leaves_storage_working_and_is_left_as_it_was() {
    let sandbox = installed(true);
    let path = sandbox.data().join("tx/config.json");
    Sandbox::files(
        &sandbox.data().join("tx"),
        &[("config.json", "{\"plugins\"")],
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "write", "k", "1"])),
        r#"{"absent":true}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "k"])),
        r#"{"value":1}"#
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        "{\"plugins\""
    );
}

#[test]
fn a_plugin_that_did_not_declare_storage_stores_and_lists_nothing() {
    let sandbox = installed(false);
    for args in [
        vec!["notes", "write", "k", "1"],
        vec!["notes", "read", "k"],
        vec!["notes", "remove", "k"],
        vec!["notes", "list"],
        vec!["notes", "list", "k"],
    ] {
        assert_eq!(
            said(&sandbox.run(&args)),
            "error: tx.storage is refused: the plugin has not declared the storage capability, or it was not approved"
        );
    }
    assert!(!sandbox.data().join("tx/storage").exists());
    assert!(!sandbox.data().join("tx/config.json").exists());
}

#[test]
fn a_key_or_prefix_with_an_unpaired_surrogate_is_refused_and_nothing_is_created() {
    let sandbox = installed(true);
    let unpaired = r#""a\ud800""#;
    for (args, member, what) in [
        (vec!["notes", "write", unpaired, "1"], "write", "key"),
        (vec!["notes", "read", unpaired], "read", "key"),
        (vec!["notes", "remove", unpaired], "remove", "key"),
        (vec!["notes", "list", unpaired], "list", "prefix"),
    ] {
        assert_eq!(
            said(&sandbox.run(&args)),
            format!(
                "error: tx.storage.{member} is refused: the {what} contains an unpaired UTF-16 surrogate"
            )
        );
    }
    assert!(!sandbox.data().join("tx/storage").exists());
}

#[test]
fn a_key_past_its_bound_is_refused_and_nothing_is_created() {
    let sandbox = installed(true);
    let long = "k".repeat(81);
    assert_eq!(
        said(&sandbox.run(&["notes", "write", &long, "1"])),
        "error: tx.storage.write is refused: a key is at most 80 bytes of UTF-8, and this one is 81"
    );
    assert!(!sandbox.data().join("tx/storage").exists());
    let parsed: Value = said(&sandbox.run(&["notes", "write", &"k".repeat(80), "1"]))
        .parse()
        .expect("JSON");
    assert_eq!(parsed, serde_json::json!({"absent": true}));
}

fn directories(path: &Path) -> Vec<PathBuf> {
    let mut found = vec![path.to_path_buf()];
    for entry in fs::read_dir(path).expect("a directory") {
        let entry = entry.expect("an entry");
        if entry.file_type().expect("a file type").is_dir() {
            found.extend(directories(&entry.path()));
        }
    }
    found
}

fn sealed<T>(path: &Path, work: impl FnOnce() -> T) -> T {
    let all = directories(path);
    for directory in all.iter().rev() {
        fs::set_permissions(directory, fs::Permissions::from_mode(0o500)).expect("read-only");
    }
    let done = work();
    for directory in &all {
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).expect("writable");
    }
    done
}

fn locked(path: &std::path::Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("permissions");
}

#[test]
fn stored_values_go_with_the_marketplace_and_a_failed_removal_loses_none() {
    let sandbox = installed(true);
    said(&sandbox.run(&["notes", "write", "settings", "1"]));
    said(&sandbox.run(&["notes", "write", "chat/1", "2"]));
    let checkout = sandbox.data().join("tx/marketplaces/tools");
    let failed = sealed(&checkout, || {
        sandbox.run(&["marketplace", "remove", "tools"])
    });
    assert_eq!(failed.code, Some(1), "{failed:?}");
    assert!(checkout.join(".tx/config.json").is_file());
    assert!(checkout.join("index.ts").is_file());
    Sandbox::files(
        &sandbox.data().join("tx/approvals"),
        &[("tools.json", APPROVED)],
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "list"])),
        r#"{"value":["chat/1","settings"]}"#
    );
    assert_eq!(
        said(&sandbox.run(&["notes", "read", "chat/1"])),
        r#"{"value":2}"#
    );
    let removed = sandbox.run(&["marketplace", "remove", "tools"]);
    assert_eq!(
        (removed.code, removed.err.as_str()),
        (Some(0), ""),
        "{removed:?}"
    );
    let again = installed_into(&sandbox);
    assert_eq!(said(&again.run(&["notes", "list"])), r#"{"value":[]}"#);
    assert_eq!(
        said(&again.run(&["notes", "read", "settings"])),
        r#"{"absent":true}"#
    );
}

fn installed_into(sandbox: &Sandbox) -> &Sandbox {
    sandbox.marketplace(
        "tools",
        r#"{"name": "notes", "entry": "index.ts", "capabilities": {"storage": true}}"#,
        &[("index.ts", STORING)],
    );
    Sandbox::files(
        &sandbox.data().join("tx/approvals"),
        &[("tools.json", APPROVED)],
    );
    sandbox
}

#[test]
fn a_leftover_after_removal_is_harmless_and_a_later_removal_deletes_it() {
    let sandbox = installed(true);
    said(&sandbox.run(&["notes", "write", "settings", "1"]));
    locked(&notes(&sandbox), 0o500);
    let first = sandbox.run(&["marketplace", "remove", "tools"]);
    let leftover = sandbox.data().join("tx/removed/tools.1");
    locked(&leftover.join("tools/notes"), 0o500);
    assert_eq!(first.code, Some(0), "{first:?}");
    assert!(
        first.err.contains(&format!(
            "warning: the values stored by a removed marketplace are left in {}",
            leftover.display()
        )),
        "{first:?}"
    );
    installed_into(&sandbox);
    assert_eq!(said(&sandbox.run(&["notes", "list"])), r#"{"value":[]}"#);
    said(&sandbox.run(&["notes", "write", "settings", "2"]));
    locked(&leftover.join("tools/notes"), 0o700);
    let second = sandbox.run(&["marketplace", "remove", "tools"]);
    assert_eq!(
        (second.code, second.err.as_str()),
        (Some(0), ""),
        "{second:?}"
    );
    assert_eq!(listed(&sandbox, "tx/removed"), Vec::<String>::new());
}
