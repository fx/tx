use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

use serde_json::{Value, json};
use tx_json::{Name, Object, minified};
use tx_market::{
    document::{change_entry, entry, forget_plugins, read, update},
    manifest::MANIFEST,
};

use crate::support::{Sandbox, manifest, plugin};

fn located(sandbox: &Sandbox) -> PathBuf {
    sandbox.store().document()
}

fn put(path: &Path, scope: &str, key: &str, value: &Value) -> Result<(), String> {
    change_entry(path, scope, &mut |entry| {
        entry.set(Name::of(key), value.to_string());
        true
    })
}

fn held(path: &Path, scope: &str) -> Result<Value, String> {
    entry(path, scope).map(|entry| serde_json::from_str(&entry.compact()).expect("JSON"))
}

#[test]
fn the_document_is_config_json_in_the_data_directory() {
    let sandbox = Sandbox::new();
    assert_eq!(located(&sandbox), sandbox.path("data/tx/config.json"));
}

#[test]
fn reading_an_absent_document_creates_nothing_and_a_first_write_creates_it() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    assert_eq!(entry(&path, "tools/notes"), Ok(Object::default()));
    assert_eq!(
        read(&path).and_then(|document| document.property("plugins")),
        Ok(None)
    );
    assert!(!sandbox.path("data").exists());
    change_entry(&path, "tools/notes", &mut |entry| {
        entry.remove(&Name::of("absent"))
    })
    .expect("nothing to remove");
    assert!(!sandbox.path("data").exists());
    put(&path, "tools/notes", "settings", &json!({"pageSize": 40})).expect("a first write");
    assert_eq!(
        sandbox.document(),
        json!({"plugins": {"tools/notes": {"settings": {"pageSize": 40}}}})
    );
    assert_eq!(
        held(&path, "tools/notes"),
        Ok(json!({"settings": {"pageSize": 40}}))
    );
    let leftovers: Vec<_> = fs::read_dir(sandbox.path("data/tx"))
        .expect("the data directory")
        .map(|found| found.expect("an entry").file_name())
        .collect();
    assert_eq!(leftovers, ["config.json"]);
}

#[test]
fn a_corrupt_or_non_object_document_is_rejected_and_left_exactly_as_it_was() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    for (text, expected) in [
        ("{\"plugins\": ", "is not valid JSON"),
        ("[]", "must hold a JSON object"),
        ("\"text\"", "must hold a JSON object"),
        ("1", "must hold a JSON object"),
        ("true", "must hold a JSON object"),
        ("null", "must hold a JSON object"),
    ] {
        sandbox.write("data/tx/config.json", text);
        let read = entry(&path, "tools/notes").expect_err(text);
        assert!(read.contains(expected), "{read}");
        assert!(read.contains(&path.display().to_string()), "{read}");
        let written = put(&path, "tools/notes", "k", &json!(1)).expect_err(text);
        assert!(written.contains(expected), "{written}");
        assert!(forget_plugins(&path, "tools").is_err());
        assert_eq!(fs::read_to_string(&path).expect("the document"), text);
    }
}

#[test]
fn a_document_that_is_not_utf_8_is_rejected_and_left_as_it_was() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    fs::create_dir_all(sandbox.path("data/tx")).expect("the data directory");
    fs::write(&path, b"{\"k\": \"\xff\"}").expect("the document is written");
    let read = entry(&path, "tools/notes").expect_err("not UTF-8");
    assert!(read.contains("is not valid JSON: invalid utf-8"), "{read}");
    assert_eq!(fs::read(&path).expect("the document"), b"{\"k\": \"\xff\"}");
}

const UNPAIRED: &str = r#"{
  "\ud800odd": {"\udc00": [1, "\udfff"]},
  "plugins": {
    "tools/\ud800": {"k\ud800": "v\udfff", "n": 1.50e2},
    "other/notes": {"\udc00": "\ud800"}
  }
}
"#;

#[test]
fn unpaired_surrogates_anywhere_in_the_document_survive_a_write_and_a_removal() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    sandbox.write("data/tx/config.json", UNPAIRED);
    assert_eq!(
        entry(&path, "other/notes").map(|entry| entry
            .get(&Name::literal(r#""\udc00""#).expect("a name"))
            .map(str::to_owned)),
        Ok(Some(String::from(r#""\ud800""#)))
    );
    change_entry(&path, "other/notes", &mut |entry| {
        entry.set(
            Name::literal(r#""k\udbff""#).expect("a name"),
            String::from(r#"["\ude00"]"#),
        );
        true
    })
    .expect("a write");
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        r#"{
  "\ud800odd": {"\udc00": [1, "\udfff"]},
  "plugins": {
    "tools/\ud800": {"k\ud800": "v\udfff", "n": 1.50e2},
    "other/notes": {
      "\udc00": "\ud800",
      "k\udbff": ["\ude00"]
    }
  }
}
"#
    );
    forget_plugins(&path, "other").expect("other forgotten");
    forget_plugins(&path, "tools").expect("tools forgotten");
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        "{\n  \"\\ud800odd\": {\"\\udc00\": [1, \"\\udfff\"]},\n  \"plugins\": {}\n}\n"
    );
}

#[test]
fn a_deeply_nested_value_is_written_at_about_its_compact_size() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    let deep = format!("{}{}", "[".repeat(2000), "]".repeat(2000));
    change_entry(&path, "tools/notes", &mut |entry| {
        entry.set(Name::of("deep"), deep.clone());
        true
    })
    .expect("a write");
    let written = fs::read_to_string(&path).expect("the document");
    assert!(written.len() < deep.len() + 200, "{} bytes", written.len());
    assert_eq!(
        entry(&path, "tools/notes").map(|entry| entry.get(&Name::of("deep")).map(str::to_owned)),
        Ok(Some(deep))
    );
}

#[test]
fn a_plugins_property_or_entry_that_is_not_an_object_is_rejected_and_kept() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    for text in [
        r#"{"plugins": []}"#,
        r#"{"plugins": {"tools/notes": [1]}}"#,
        r#"{"plugins": {"tools/notes": "x"}}"#,
    ] {
        sandbox.write("data/tx/config.json", text);
        let read = entry(&path, "tools/notes").expect_err(text);
        assert!(read.contains("is not a JSON object"), "{read}");
        let written = put(&path, "tools/notes", "k", &json!(1)).expect_err(text);
        assert!(written.contains("is not a JSON object"), "{written}");
        assert_eq!(fs::read_to_string(&path).expect("the document"), text);
    }
    sandbox.write(
        "data/tx/config.json",
        r#"{"plugins": {"tools/notes": [1]}}"#,
    );
    put(&path, "tools/board", "k", &json!(1)).expect("another entry is writable");
    assert_eq!(
        sandbox.document(),
        json!({"plugins": {"tools/notes": [1], "tools/board": {"k": 1}}})
    );
}

#[test]
fn every_write_preserves_what_it_does_not_own_exactly() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    let seeded = "{\n  \"theme\": {\"id\": 123456789012345678901234567890, \"ratio\": 1.50e2},\n  \"marketplace\": [{\"source\": \"/srv/tools\"}],\n  \"plugins\": {\n    \"other/x\": {\"big\": 98765432109876543210987654321}\n  },\n  \"zzz\": \"\\u00e9\"\n}\n";
    sandbox.write("data/tx/config.json", seeded);
    put(&path, "tools/notes", "lastOpened", &json!("inbox")).expect("a write");
    let text = fs::read_to_string(&path).expect("the document");
    for kept in [
        "\"theme\": {\"id\": 123456789012345678901234567890, \"ratio\": 1.50e2}",
        "\"marketplace\": [{\"source\": \"/srv/tools\"}]",
        "\"other/x\": {\"big\": 98765432109876543210987654321}",
        "\"zzz\": \"\\u00e9\"",
    ] {
        assert!(text.contains(kept), "{kept} in\n{text}");
    }
    let order: Vec<String> = match serde_json::from_str::<Value>(&text).expect("JSON") {
        Value::Object(members) => members.keys().cloned().collect(),
        other => panic!("{other}"),
    };
    assert_eq!(order, ["theme", "marketplace", "plugins", "zzz"]);
    assert_eq!(
        held(&path, "tools/notes"),
        Ok(json!({"lastOpened": "inbox"}))
    );
}

#[test]
fn a_value_read_back_is_the_value_written() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    let value = json!({
        "sum": 0.1 + 0.2,
        "tiny": 5e-324,
        "large": 1.797_693_134_862_315_7e308,
        "integer": 9_007_199_254_740_993_u64,
        "negative": -42,
        "text": "line\nbreak \u{1F600}",
        "list": [null, true, false, [], {}],
    });
    put(&path, "tools/notes", "kept", &value).expect("a write");
    put(&path, "tools/notes", "other", &json!(1)).expect("another write");
    assert_eq!(
        entry(&path, "tools/notes").map(|entry| entry.get(&Name::of("kept")).map(minified)),
        Ok(Some(value.to_string()))
    );
}

#[test]
fn writes_from_several_threads_in_one_run_lose_nothing() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    sandbox.write(
        "data/tx/config.json",
        r#"{"marketplace": [{"source": "/srv/tools"}]}"#,
    );
    let writers: Vec<_> = (0..8)
        .map(|index| {
            let path = path.clone();
            thread::spawn(move || {
                for round in 0..10 {
                    put(
                        &path,
                        &format!("tools/p{index}"),
                        &format!("k{round}"),
                        &json!(round),
                    )
                    .expect("a write");
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().expect("the writer finishes");
    }
    let document = sandbox.document();
    assert_eq!(document["marketplace"], json!([{"source": "/srv/tools"}]));
    for index in 0..8 {
        assert_eq!(
            document["plugins"][format!("tools/p{index}")]
                .as_object()
                .map(serde_json::Map::len),
            Some(10)
        );
    }
}

#[test]
fn a_failed_write_leaves_the_document_and_does_not_stop_later_writes() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    put(&path, "tools/notes", "k", &json!(1)).expect("a write");
    let failed = update(&path, &mut |_| Err(String::from("refused")));
    assert_eq!(failed, Err(String::from("refused")));
    assert_eq!(
        sandbox.document(),
        json!({"plugins": {"tools/notes": {"k": 1}}})
    );
    put(&path, "tools/notes", "k", &json!(2)).expect("a later write");
    assert_eq!(
        sandbox.document(),
        json!({"plugins": {"tools/notes": {"k": 2}}})
    );
}

#[test]
fn a_document_that_cannot_be_replaced_reports_the_path() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    fs::create_dir_all(path.join("inside")).expect("a directory where the document belongs");
    let read = entry(&path, "tools/notes").expect_err("a directory");
    assert!(read.starts_with("cannot read"), "{read}");
    let unwritable = sandbox.path("data/elsewhere/config.json");
    fs::create_dir_all(sandbox.path("data/elsewhere")).expect("a directory");
    let mut permissions = fs::metadata(sandbox.path("data/elsewhere"))
        .expect("metadata")
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o500);
    fs::set_permissions(sandbox.path("data/elsewhere"), permissions.clone()).expect("read-only");
    let written = put(&unwritable, "tools/notes", "k", &json!(1));
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o700);
    fs::set_permissions(sandbox.path("data/elsewhere"), permissions).expect("writable");
    let written = written.expect_err("a read-only directory");
    assert!(
        written.starts_with(&format!("cannot write {}", unwritable.display())),
        "{written}"
    );
}

#[test]
fn a_document_replaced_by_a_directory_cannot_be_persisted() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    let replaced = update(&path, &mut |document| {
        fs::create_dir_all(path.join("inside")).expect("a directory appears");
        document.set("theme", &json!("dark"));
        Ok(true)
    });
    let replaced = replaced.expect_err("a directory in the document's place");
    assert!(replaced.starts_with("cannot write"), "{replaced}");
}

#[test]
fn forgetting_a_marketplace_deletes_only_its_entries() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    forget_plugins(&path, "tools").expect("nothing to forget");
    assert!(!path.exists());
    sandbox.write(
        "data/tx/config.json",
        &json!({
            "marketplace": [{"source": "/srv/tools"}],
            "plugins": {
                "tools/notes": {"k": 1},
                "tools/board": "not an object",
                "toolsx/notes": {"k": 2},
                "other/tools": {"k": 3}
            }
        })
        .to_string(),
    );
    forget_plugins(&path, "tools").expect("the entries are deleted");
    assert_eq!(
        sandbox.document(),
        json!({
            "marketplace": [{"source": "/srv/tools"}],
            "plugins": {"toolsx/notes": {"k": 2}, "other/tools": {"k": 3}}
        })
    );
    let unchanged = fs::read_to_string(&path).expect("the document");
    forget_plugins(&path, "tools").expect("nothing left to forget");
    assert_eq!(fs::read_to_string(&path).expect("the document"), unchanged);
    sandbox.write("data/tx/config.json", r#"{"plugins": {"tools/a": {}}}"#);
    forget_plugins(&path, "tools").expect("the last entry is deleted");
    assert_eq!(sandbox.document(), json!({"plugins": {}}));
}

#[test]
fn forgetting_names_the_document_when_it_fails() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    sandbox.write("data/tx/config.json", r#"{"plugins": []}"#);
    let failed = forget_plugins(&path, "tools").expect_err("plugins is not an object");
    assert!(
        failed.starts_with(&format!(
            "cannot delete the values stored by the plugins of marketplace tools in {}: ",
            path.display()
        )),
        "{failed}"
    );
}

fn installed(sandbox: &Sandbox) {
    sandbox.directory(
        "work/tools",
        &[
            (MANIFEST, &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
}

#[test]
fn removing_a_marketplace_deletes_its_stored_values_first() {
    let sandbox = Sandbox::new();
    installed(&sandbox);
    let path = located(&sandbox);
    put(&path, "tools/notes", "settings", &json!(1)).expect("a write");
    put(&path, "other/notes", "settings", &json!(2)).expect("a write");
    let removed = sandbox.run(&["remove", "tools"]);
    assert_eq!(removed.code, 0, "{removed:?}");
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [], "plugins": {"other/notes": {"settings": 2}}})
    );
    installed(&sandbox);
    assert_eq!(entry(&path, "tools/notes"), Ok(Object::default()));
}

#[test]
fn removal_fails_and_keeps_the_marketplace_when_its_values_cannot_be_deleted() {
    let sandbox = Sandbox::new();
    installed(&sandbox);
    let path = located(&sandbox);
    sandbox.write("data/tx/config.json", "{\"plugins\": {\"tools/notes\": ");
    let stuck = sandbox.run(&["remove", "tools"]);
    assert_eq!(stuck.code, 1, "{stuck:?}");
    assert!(
        stuck.err.starts_with(&format!(
            "tx: cannot delete the values stored by the plugins of marketplace tools in {}: ",
            path.display()
        )),
        "{stuck:?}"
    );
    assert!(
        stuck.err.ends_with("; marketplace tools was not removed\n"),
        "{stuck:?}"
    );
    assert!(sandbox.store().contains("tools"));
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        "{\"plugins\": {\"tools/notes\": "
    );
}

#[test]
fn a_configured_list_that_cannot_be_decoded_is_reported_and_never_overwritten() {
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/tools",
        &[
            (MANIFEST, &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    let text = "{\n  \"marketplace\": [{\"source\": \"/srv/\\ud800\", \"name\": \"kept\"}]\n}\n";
    let path = sandbox.write("data/tx/config.json", text);
    let expected = format!(
        "the `marketplace` property of {} cannot be read: unexpected end of hex escape",
        path.display()
    );
    let installed = sandbox.run(&["install"]);
    assert_eq!(installed.code, 1, "{installed:?}");
    assert!(installed.err.contains(&expected), "{installed:?}");
    let added = sandbox.run(&["add", "tools"]);
    assert_eq!(added.code, 0, "{added:?}");
    assert!(
        added.err.contains(&format!(
            "warning: marketplace tools is installed, but the configured list was not updated: {expected}"
        )),
        "{added:?}"
    );
    assert_eq!(fs::read_to_string(&path).expect("the document"), text);
}
