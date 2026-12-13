use std::{fs, os::unix::fs::symlink, path::Path};

use serde_json::json;
use tx_market::manifest::MANIFEST;

use crate::support::{Outcome, Response, Sandbox, Scripted, manifest, plugin};

fn notes() -> String {
    manifest(&format!(
        r#"{},{{"name": "todo", "entry": "plugins/todo/index.ts", "uses": {{"notes": "^1.0.0", "missing": "^1.0.0"}}}}"#,
        plugin("notes", "plugins/notes/index.ts")
    ))
}

fn local(sandbox: &Sandbox, name: &str) {
    let contents = notes();
    sandbox.directory(
        &format!("work/{name}"),
        &[
            (MANIFEST, contents.as_str()),
            ("plugins/notes/index.ts", "notes"),
            ("plugins/todo/index.ts", "todo"),
            ("assets/big.bin", "large"),
        ],
    );
    assert_eq!(sandbox.run(&["add", name]).code, 0);
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn export(sandbox: &Sandbox, arguments: &[&str]) -> Outcome {
    let mut all = vec!["export"];
    all.extend_from_slice(arguments);
    sandbox.run(&all)
}

#[test]
fn an_export_copies_the_plugin_directories() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let site = sandbox.path("work/site");
    assert_eq!(
        outcome.out,
        format!("Exported tools to {}.\n", site.display())
    );
    assert_eq!(
        outcome.err,
        format!(
            "tx: everything exported to {} will be readable by anyone who can reach the deployment\ntx: warning: plugin todo of marketplace tools uses missing, which is not being exported\n",
            site.display()
        )
    );
    assert_eq!(read(&site.join("tools/.tx/config.json")), notes());
    assert_eq!(read(&site.join("tools/plugins/notes/index.ts")), "notes");
    assert!(!site.join("tools/assets").exists());
    let index: serde_json::Value =
        serde_json::from_str(&read(&site.join("index.json"))).expect("an index");
    assert_eq!(index, json!({"marketplaces": ["tools"]}));
    let full = export(&sandbox, &["site", "--full"]);
    assert_eq!(full.code, 0, "{full:?}");
    assert_eq!(read(&site.join("tools/assets/big.bin")), "large");
    let again = export(&sandbox, &["site"]);
    assert_eq!(again.code, 0, "{again:?}");
    assert!(!site.join("tools/assets").exists());
}

#[test]
fn a_reduced_checkout_is_completed_for_a_full_export() {
    let sandbox = Sandbox::new();
    let contents = notes();
    let bare = sandbox.repository(
        "cloned",
        &[
            (MANIFEST, contents.as_str()),
            ("plugins/notes/index.ts", "notes"),
            ("plugins/todo/index.ts", "todo"),
            ("assets/big.bin", "large"),
        ],
    );
    assert_eq!(sandbox.run(&["add", &Sandbox::url(&bare)]).code, 0);
    let git = Scripted::new(vec![(
        vec!["sparse-checkout", "disable"],
        Response::Fail("offline"),
    )]);
    let failed = sandbox.run_with(&git, sandbox.environment(), &["export", "site", "--full"]);
    assert_eq!(failed.code, 1);
    assert_eq!(
        failed.err,
        "tx: cannot retrieve the complete tree of marketplace cloned: offline\n"
    );
    assert!(!sandbox.path("work/site").exists());
    let outcome = export(&sandbox, &["site", "--full"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        read(&sandbox.path("work/site/cloned/assets/big.bin")),
        "large"
    );
    assert!(!sandbox.path("work/site/cloned/.git").exists());
    let twice = export(&sandbox, &["site", "--full"]);
    assert_eq!(twice.code, 0, "{twice:?}");
}

#[test]
fn a_subset_is_exported_by_name() {
    let sandbox = Sandbox::new();
    local(&sandbox, "alpha");
    local(&sandbox, "beta");
    let outcome = export(&sandbox, &["site", "beta"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.path("work/site/beta").is_dir());
    assert!(!sandbox.path("work/site/alpha").exists());
    let unknown = export(&sandbox, &["site", "gamma"]);
    assert_eq!(unknown.err, "tx: marketplace gamma is not installed\n");
    let empty = Sandbox::new();
    let nothing = export(&empty, &["site"]);
    assert_eq!(
        nothing.out,
        format!(
            "Exported no marketplaces to {}.\n",
            empty.path("work/site").display()
        )
    );
}

#[test]
fn a_foreign_destination_is_refused() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    for (path, contents) in [
        ("work/foreign/notes.txt", "mine"),
        ("work/indexed/index.json", "{}"),
        ("work/listed/index.json", r#"{"marketplaces": ["tools"]}"#),
    ] {
        sandbox.write(path, contents);
    }
    sandbox.write("work/listed/other.txt", "mine");
    sandbox.write("work/shapeless/index.json", r#"{"marketplaces": 1}"#);
    sandbox.write("work/escaping/index.json", r#"{"marketplaces": [".."]}"#);
    for destination in ["foreign", "indexed", "listed", "shapeless", "escaping"] {
        let outcome = export(&sandbox, &[destination]);
        assert_eq!(outcome.code, 1, "{destination}");
        assert!(
            outcome
                .err
                .contains("is not empty and was not written by `tx marketplace export`"),
            "{outcome:?}"
        );
    }
    assert_eq!(read(&sandbox.path("work/foreign/notes.txt")), "mine");
    fs::create_dir_all(sandbox.path("work/empty")).expect("an empty destination");
    assert_eq!(export(&sandbox, &["empty"]).code, 0);
    let file = export(&sandbox, &["foreign/notes.txt"]);
    assert_eq!(file.code, 1);
    assert!(file.err.starts_with("tx: cannot read "), "{file:?}");
}

#[test]
fn a_broken_marketplace_cannot_be_exported() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    fs::remove_dir_all(sandbox.path("work/tools")).expect("the tree is removed");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .starts_with("tx: marketplace tools cannot be exported: the referenced directory"),
        "{outcome:?}"
    );
}

#[test]
fn links_are_followed_only_inside_the_marketplace() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let root = sandbox.path("work/tools");
    symlink("../todo/index.ts", root.join("plugins/notes/linked.ts")).expect("an inner link");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        read(&sandbox.path("work/site/tools/plugins/notes/linked.ts")),
        "todo"
    );
    symlink("../todo", root.join("plugins/notes/folder")).expect("a directory link");
    let folder = export(&sandbox, &["site"]);
    assert_eq!(folder.code, 1);
    assert!(
        folder
            .err
            .contains("is neither a regular file nor a directory inside the marketplace"),
        "{folder:?}"
    );
    fs::remove_file(root.join("plugins/notes/folder")).expect("the link is removed");
    sandbox.write("work/outside.ts", "outside");
    symlink("../../../outside.ts", root.join("plugins/notes/outside.ts")).expect("an outer link");
    let outside = export(&sandbox, &["site"]);
    assert_eq!(outside.code, 1);
    assert!(
        outside.err.contains("it leads outside the marketplace"),
        "{outside:?}"
    );
    fs::remove_file(root.join("plugins/notes/outside.ts")).expect("the link is removed");
    symlink("nowhere.ts", root.join("plugins/notes/dangling.ts")).expect("a dangling link");
    let dangling = export(&sandbox, &["site"]);
    assert_eq!(dangling.code, 1);
    assert!(dangling.err.contains("cannot export"), "{dangling:?}");
}

#[test]
fn unwritable_destinations_are_reported() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    sandbox.write("work/blocked", "a file");
    let outcome = export(&sandbox, &["blocked/site"]);
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.contains("cannot "), "{outcome:?}");
}

#[test]
fn an_export_needs_a_destination() {
    let sandbox = Sandbox::new();
    for arguments in [vec![], vec!["--full"], vec!["site", "--other"]] {
        assert!(
            export(&sandbox, &arguments).err.starts_with("usage:"),
            "{arguments:?}"
        );
    }
    sandbox.write("data/tx/marketplaces", "a file");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.starts_with("tx: cannot read "));
}

#[test]
fn a_previous_export_may_list_missing_directories() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    sandbox.write(
        "work/site/index.json",
        r#"{"marketplaces": ["tools", "ghost"]}"#,
    );
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.path("work/site/tools/.tx/config.json").is_file());
}
