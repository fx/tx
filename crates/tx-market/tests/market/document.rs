use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

use serde_json::{Value, json};
use tx_market::{
    document::{read, update},
    manifest::MANIFEST,
};

use crate::support::{Sandbox, manifest, plugin};

fn located(sandbox: &Sandbox) -> PathBuf {
    sandbox.store().document()
}

fn put(path: &Path, name: &str, value: &Value) -> Result<(), String> {
    update(path, &mut |document| {
        document.set(name, value);
        Ok(true)
    })
}

fn property(path: &Path, name: &str) -> Result<Option<Value>, String> {
    read(path).and_then(|document| document.property(name))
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
    assert_eq!(property(&path, "marketplace"), Ok(None));
    assert!(!sandbox.path("data").exists());
    update(&path, &mut |_| Ok(false)).expect("nothing to write");
    assert!(!sandbox.path("data").exists());
    put(&path, "marketplace", &json!([{"source": "/srv/tools"}])).expect("a first write");
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [{"source": "/srv/tools"}]})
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
        let read = property(&path, "marketplace").expect_err(text);
        assert!(read.contains(expected), "{read}");
        assert!(read.contains(&path.display().to_string()), "{read}");
        let written = put(&path, "marketplace", &json!([])).expect_err(text);
        assert!(written.contains(expected), "{written}");
        assert_eq!(fs::read_to_string(&path).expect("the document"), text);
    }
}

#[test]
fn a_document_that_is_not_utf_8_is_rejected_and_left_as_it_was() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    fs::create_dir_all(sandbox.path("data/tx")).expect("the data directory");
    fs::write(&path, b"{\"k\": \"\xff\"}").expect("the document is written");
    let read = property(&path, "k").expect_err("not UTF-8");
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
fn unpaired_surrogates_anywhere_in_the_document_survive_a_host_write() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    sandbox.write("data/tx/config.json", UNPAIRED);
    put(&path, "marketplace", &json!([])).expect("a write");
    assert_eq!(
        fs::read_to_string(&path).expect("the document"),
        r#"{
  "\ud800odd": {"\udc00": [1, "\udfff"]},
  "plugins": {
    "tools/\ud800": {"k\ud800": "v\udfff", "n": 1.50e2},
    "other/notes": {"\udc00": "\ud800"}
  },
  "marketplace": []
}
"#
    );
}

#[test]
fn a_plugins_property_is_an_undefined_property_kept_through_a_host_write() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    for text in [
        r#"{"plugins": []}"#,
        r#"{"plugins": {"tools/notes": {"settings": {"pageSize": 40}}}}"#,
        r#"{"plugins": "not an object"}"#,
    ] {
        sandbox.write("data/tx/config.json", text);
        put(&path, "marketplace", &json!([{"source": "/srv/tools"}])).expect("a host write");
        let document = sandbox.document();
        assert_eq!(
            document["plugins"],
            serde_json::from_str::<Value>(text).expect("JSON")["plugins"]
        );
        assert_eq!(document["marketplace"], json!([{"source": "/srv/tools"}]));
    }
}

#[test]
fn every_write_preserves_what_it_does_not_own_exactly() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    let seeded = "{\n  \"theme\": {\"id\": 123456789012345678901234567890, \"ratio\": 1.50e2},\n  \"marketplace\": [{\"source\": \"/srv/tools\"}],\n  \"plugins\": {\n    \"other/x\": {\"big\": 98765432109876543210987654321}\n  },\n  \"zzz\": \"\\u00e9\"\n}\n";
    sandbox.write("data/tx/config.json", seeded);
    put(&path, "marketplace", &json!([{"source": "/srv/other"}])).expect("a write");
    let text = fs::read_to_string(&path).expect("the document");
    for kept in [
        "\"theme\": {\"id\": 123456789012345678901234567890, \"ratio\": 1.50e2}",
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
        property(&path, "marketplace"),
        Ok(Some(json!([{"source": "/srv/other"}])))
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
                    put(&path, &format!("p{index}-{round}"), &json!(round)).expect("a write");
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().expect("the writer finishes");
    }
    let document = sandbox.document();
    assert_eq!(document["marketplace"], json!([{"source": "/srv/tools"}]));
    assert_eq!(document.as_object().map(serde_json::Map::len), Some(81));
}

#[test]
fn a_failed_write_leaves_the_document_and_does_not_stop_later_writes() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    put(&path, "k", &json!(1)).expect("a write");
    let failed = update(&path, &mut |_| Err(String::from("refused")));
    assert_eq!(failed, Err(String::from("refused")));
    assert_eq!(sandbox.document(), json!({"k": 1}));
    put(&path, "k", &json!(2)).expect("a later write");
    assert_eq!(sandbox.document(), json!({"k": 2}));
}

#[test]
fn a_document_that_cannot_be_replaced_reports_the_path() {
    let sandbox = Sandbox::new();
    let path = located(&sandbox);
    fs::create_dir_all(path.join("inside")).expect("a directory where the document belongs");
    let read = property(&path, "k").expect_err("a directory");
    assert!(read.starts_with("cannot read"), "{read}");
    let unwritable = sandbox.path("data/elsewhere/config.json");
    fs::create_dir_all(sandbox.path("data/elsewhere")).expect("a directory");
    let mut permissions = fs::metadata(sandbox.path("data/elsewhere"))
        .expect("metadata")
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o500);
    fs::set_permissions(sandbox.path("data/elsewhere"), permissions.clone()).expect("read-only");
    let written = put(&unwritable, "k", &json!(1));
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
