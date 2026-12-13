use std::fs;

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
fn removing_a_reference_keeps_the_author_tree() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(
        (outcome.code, outcome.out.as_str()),
        (0, "Removed marketplace tools.\n")
    );
    assert!(!sandbox.store().contains("tools"));
    assert!(sandbox.path("work/tools/notes.ts").is_file());
    assert_eq!(sandbox.document(), json!({"marketplace": []}));
}

#[test]
fn removing_a_checkout_deletes_it_and_forgets_derived_entries() {
    let sandbox = Sandbox::new();
    let bare = sandbox.repository(
        "tools",
        &[
            (MANIFEST, &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", &Sandbox::url(&bare)]).code, 0);
    sandbox.write(
        "data/tx/config.json",
        &format!(
            r#"{{"theme": "dark", "marketplace": [{{"source": "{}"}}, {{"source": "elsewhere", "name": "other"}}]}}"#,
            Sandbox::url(&bare)
        ),
    );
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(!sandbox.store().path("tools").exists());
    assert_eq!(
        sandbox.document(),
        json!({"theme": "dark", "marketplace": [{"source": "elsewhere", "name": "other"}]})
    );
}

#[test]
fn removal_needs_an_installed_name() {
    let sandbox = Sandbox::new();
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(
        (outcome.code, outcome.err.as_str()),
        (1, "tx: marketplace tools is not installed\n")
    );
    let outside = sandbox.directory("data/tx/kept", &[("file", "")]);
    fs::create_dir_all(sandbox.store().marketplaces()).expect("the store");
    for name in ["../kept", ".", ".."] {
        let refused = sandbox.run(&["remove", name]);
        assert_eq!(
            refused.err,
            format!("tx: marketplace {name} is not installed\n")
        );
    }
    assert!(outside.join("file").is_file());
    assert!(sandbox.store().marketplaces().is_dir());
    for arguments in [vec!["remove"], vec!["remove", "a", "b"]] {
        assert!(sandbox.run(&arguments).err.starts_with("usage:"));
    }
}

#[test]
fn a_removal_failure_is_reported() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.path("data/tx/marketplaces/tools")).expect("an entry");
    sandbox.write("data/tx/marketplaces/tools/file", "");
    let marketplaces = sandbox.path("data/tx/marketplaces/tools");
    let mut permissions = fs::metadata(&marketplaces).expect("metadata").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o500);
    fs::set_permissions(&marketplaces, permissions.clone()).expect("read-only");
    let outcome = sandbox.run(&["remove", "tools"]);
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o700);
    fs::set_permissions(&marketplaces, permissions).expect("writable");
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .starts_with("tx: cannot remove marketplace tools: "),
        "{outcome:?}"
    );
}

#[test]
fn a_forgetting_failure_is_a_warning() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    sandbox.write("data/tx/config.json", r#"{"marketplace": {}}"#);
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(outcome.code, 0);
    assert!(outcome.err.starts_with("tx: warning: marketplace tools is removed, but the configured list was not updated: the `marketplace` property"), "{outcome:?}");
}
