use serde_json::json;
use tx_market::manifest::MANIFEST;

use crate::support::{Sandbox, manifest, plugin};

fn tree(sandbox: &Sandbox, name: &str) {
    sandbox.directory(
        &format!("work/{name}"),
        &[
            (MANIFEST, &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
}

#[test]
fn every_configured_marketplace_is_installed() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "local");
    tree(&sandbox, "present");
    let bare = sandbox.repository(
        "cloned",
        &[
            (MANIFEST, &manifest(&plugin("todo", "todo.ts"))),
            ("todo.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", "present"]).code, 0);
    let document = json!({"marketplace": [
        {"source": "local"},
        {"source": Sandbox::url(&bare), "name": "renamed"},
        {"source": "present"},
        {"source": "missing"},
    ]});
    sandbox.write("data/tx/config.json", &document.to_string());
    let outcome = sandbox.run(&["install"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(outcome.out.contains("Installed marketplace local from"));
    assert!(outcome.out.contains(&format!(
        "Installed marketplace renamed from {}.",
        Sandbox::url(&bare)
    )));
    assert!(
        outcome
            .out
            .contains("Marketplace present is already installed.")
    );
    assert!(
        outcome
            .err
            .starts_with("tx: cannot install marketplace missing: "),
        "{outcome:?}"
    );
    let store = sandbox.store();
    assert!(store.contains("local") && store.contains("renamed") && !store.contains("missing"));
    assert_eq!(sandbox.document(), document);
    let again = sandbox.run(&["install"]);
    assert!(
        again
            .out
            .contains("Marketplace local is already installed.")
    );
}

#[test]
fn an_unusable_configured_list_installs_nothing() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    for (document, expected) in [
        (
            r#"{"marketplace": [{"source": "tools"}, {"source": "./tools"}]}"#,
            "more than one entry resolves to the name tools",
        ),
        (
            r#"{"marketplace": [{"source": "tools"}, {"source": "https://example.invalid/"}]}"#,
            "cannot derive a marketplace name from https://example.invalid/",
        ),
        (
            r#"{"marketplace": [{"source": ""}]}"#,
            "the marketplace source must not be empty",
        ),
        (
            r#"{"marketplace": [{"source": "tools", "name": "../escape"}]}"#,
            "\"../escape\" is not a marketplace name",
        ),
        ("[]", "must hold a JSON object"),
        ("{", "is not valid JSON"),
        (
            r#"{"marketplace": [{"source": "tools", "name": 1}]}"#,
            "must be an array of objects",
        ),
        (
            r#"{"marketplace": [{"name": "tools"}]}"#,
            "must be an array of objects",
        ),
    ] {
        sandbox.write("data/tx/config.json", document);
        let outcome = sandbox.run(&["install"]);
        assert_eq!(outcome.code, 1, "{document}");
        assert!(outcome.err.contains(expected), "{document}: {outcome:?}");
        assert!(!sandbox.store().contains("tools"), "{document}");
    }
    assert!(sandbox.run(&["install", "extra"]).err.starts_with("usage:"));
}

#[test]
fn nothing_configured_installs_nothing() {
    let sandbox = Sandbox::new();
    let outcome = sandbox.run(&["install"]);
    assert_eq!(
        (outcome.code, outcome.out.as_str(), outcome.err.as_str()),
        (0, "", "")
    );
    sandbox.write("data/tx/config.json", "{}");
    assert_eq!(sandbox.run(&["install"]).code, 0);
}

#[test]
fn an_unreadable_configured_list_is_reported() {
    let sandbox = Sandbox::new();
    std::fs::create_dir_all(sandbox.path("data/tx/config.json"))
        .expect("a directory in the document's place");
    let outcome = sandbox.run(&["install"]);
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.starts_with("tx: cannot read "), "{outcome:?}");
}
