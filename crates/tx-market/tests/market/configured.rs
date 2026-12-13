use std::fs;

use serde_json::json;
use tx_market::configured::{Entry, forget, read, record};

use crate::support::Sandbox;

#[test]
fn an_absent_document_is_an_empty_list_and_is_not_created() {
    let sandbox = Sandbox::new();
    let document = sandbox.path("data/tx/config.json");
    assert_eq!(read(&document), Ok(Vec::new()));
    assert!(!document.exists());
    sandbox.write("data/tx/config.json", r#"{"plugins": {}}"#);
    assert_eq!(read(&document), Ok(Vec::new()));
}

#[test]
fn a_corrupt_document_is_reported_and_left_alone() {
    let sandbox = Sandbox::new();
    let document = sandbox.path("data/tx/config.json");
    let cases = [
        ("not json", "is not valid JSON"),
        ("[]", "must hold a JSON object"),
        (r#"{"marketplace": {}}"#, "must be an array of objects"),
        (
            r#"{"marketplace": [{"name": "x"}]}"#,
            "must be an array of objects",
        ),
        (
            r#"{"marketplace": [{"source": "x", "name": 1}]}"#,
            "must be an array of objects",
        ),
    ];
    for (text, expected) in cases {
        sandbox.write("data/tx/config.json", text);
        assert!(
            read(&document).expect_err(text).contains(expected),
            "{text}"
        );
        assert!(record(&document, &sandbox.path("work"), "s", "n").is_err());
        assert_eq!(fs::read_to_string(&document).expect("the document"), text);
    }
    fs::remove_file(&document).expect("the document is removed");
    fs::create_dir_all(&document).expect("a directory where the document belongs");
    assert!(
        read(&document)
            .expect_err("a directory")
            .starts_with("cannot read")
    );
}

#[test]
fn recording_replaces_the_entry_of_the_same_name() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    sandbox.write(
        "data/tx/config.json",
        &json!({
            "plugins": {"a/b": {"kept": true}},
            "marketplace": [
                {"source": "https://example.com/tools.git"},
                {"source": "https://example.com/other.git", "extra": 1},
                {"source": "https://example.com/x.git", "name": "tools"},
                {"source": "https://example.com/"}
            ]
        })
        .to_string(),
    );
    let document = sandbox.path("data/tx/config.json");
    record(
        &document,
        &work,
        "https://example.com/new-tools.git",
        "tools",
    )
    .expect("a write-back");
    assert_eq!(
        sandbox.document(),
        json!({
            "plugins": {"a/b": {"kept": true}},
            "marketplace": [
                {"source": "https://example.com/new-tools.git", "name": "tools"},
                {"source": "https://example.com/other.git", "extra": 1},
                {"source": "https://example.com/"}
            ]
        })
    );
    record(&document, &work, "https://example.com/more.git", "more").expect("a write-back");
    forget(&document, &work, "other").expect("a removal");
    forget(&document, &work, "tools").expect("a removal");
    assert_eq!(
        read(&document).expect("a list"),
        [
            Entry {
                source: "https://example.com/".to_owned(),
                name: None
            },
            Entry {
                source: "https://example.com/more.git".to_owned(),
                name: Some("more".to_owned())
            },
        ]
    );
}

#[test]
fn a_first_write_creates_the_document() {
    let sandbox = Sandbox::new();
    let document = sandbox.path("data/tx/config.json");
    record(&document, &sandbox.path("work"), "/srv/tools", "tools").expect("a write-back");
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [{"source": "/srv/tools", "name": "tools"}]})
    );
}

#[test]
fn a_write_that_cannot_complete_is_reported() {
    let sandbox = Sandbox::new();
    sandbox.write("data/tx", "a file where the directory belongs");
    let document = sandbox.path("data/tx/config.json");
    let error = record(&document, &sandbox.path("work"), "s", "n").expect_err("unwritable");
    assert!(
        error.starts_with("cannot read") || error.starts_with("cannot create"),
        "{error}"
    );
}

#[test]
fn entry_names_are_explicit_or_derived() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    fs::create_dir_all(work.join("local.git")).expect("a local directory");
    let entry = |source: &str, name: Option<&str>| Entry {
        source: source.to_owned(),
        name: name.map(str::to_owned),
    };
    assert_eq!(
        entry("x", Some("named")).resolve_name(&work),
        Ok("named".to_owned())
    );
    assert_eq!(
        entry("owner/tools", None).resolve_name(&work),
        Ok("tools".to_owned())
    );
    assert_eq!(
        entry("local.git", None).resolve_name(&work),
        Ok("local.git".to_owned())
    );
    assert!(
        entry("https://example.com/", None)
            .resolve_name(&work)
            .is_err()
    );
    assert!(entry("", None).resolve_name(&work).is_err());
}
