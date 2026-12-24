use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use serde_json::json;
use tx_market::{
    claim::Claim,
    manifest::MANIFEST,
    storage::{read, write},
};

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

fn stored(sandbox: &Sandbox, marketplace: &str, key: &str, value: &str) {
    write(
        &sandbox.store().storage().join(marketplace).join("notes"),
        key,
        value,
    )
    .expect("a value");
}

fn kept(sandbox: &Sandbox, marketplace: &str, key: &str) -> Option<String> {
    read(
        &sandbox.store().storage().join(marketplace).join("notes"),
        key,
    )
    .expect("readable")
}

fn locked<T>(path: &std::path::Path, work: impl FnOnce() -> T) -> T {
    fs::set_permissions(path, fs::Permissions::from_mode(0o500)).expect("read-only");
    let done = work();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("writable");
    done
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

fn checkout(sandbox: &Sandbox) {
    let bare = sandbox.repository(
        "tools",
        &[
            (MANIFEST, &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", &Sandbox::url(&bare)]).code, 0);
}

fn entries(sandbox: &Sandbox, relative: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(sandbox.path(relative)).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .map(|entry| {
                    entry
                        .expect("an entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        },
    );
    names.sort();
    names
}

#[test]
fn a_marketplace_that_stored_nothing_is_removed_without_creating_anything() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{outcome:?}");
    assert!(!sandbox.store().contains("tools"));
    assert!(!sandbox.store().storage().exists());
    assert!(!sandbox.store().removed().exists());
}

#[test]
fn removing_a_marketplace_deletes_its_values_and_leaves_others() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    stored(&sandbox, "tools", "settings", "1");
    stored(&sandbox, "other", "settings", "2");
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{outcome:?}");
    assert_eq!(entries(&sandbox, "data/tx/storage"), ["other"]);
    assert_eq!(entries(&sandbox, "data/tx/removed"), Vec::<String>::new());
    assert_eq!(kept(&sandbox, "other", "settings"), Some(String::from("2")));
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    assert_eq!(kept(&sandbox, "tools", "settings"), None);
}

#[test]
fn values_that_cannot_be_moved_aside_keep_the_marketplace_installed() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    stored(&sandbox, "tools", "settings", "1");
    let storage = sandbox.store().storage();
    let outcome = locked(&storage, || sandbox.run(&["remove", "tools"]));
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.starts_with(&format!(
            "tx: cannot move the values stored by the plugins of marketplace tools out of {}: ",
            storage.join("tools").display()
        )),
        "{outcome:?}"
    );
    assert!(
        outcome
            .err
            .ends_with("; marketplace tools was not removed\n"),
        "{outcome:?}"
    );
    assert!(sandbox.store().contains("tools"));
    assert_eq!(kept(&sandbox, "tools", "settings"), Some(String::from("1")));
}

#[test]
fn values_are_moved_back_when_the_approvals_cannot_be_deleted() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    stored(&sandbox, "tools", "settings", "1");
    sandbox.write("data/tx/approvals/tools.json/inside", "");
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome
            .err
            .starts_with("tx: cannot delete the approvals of marketplace tools in "),
        "{outcome:?}"
    );
    assert!(
        outcome
            .err
            .ends_with("; marketplace tools was not removed\n"),
        "{outcome:?}"
    );
    assert!(sandbox.store().contains("tools"));
    assert_eq!(kept(&sandbox, "tools", "settings"), Some(String::from("1")));
    assert_eq!(entries(&sandbox, "data/tx/removed"), Vec::<String>::new());
}

#[test]
fn values_are_moved_back_when_the_checkout_cannot_be_deleted() {
    let sandbox = Sandbox::new();
    checkout(&sandbox);
    stored(&sandbox, "tools", "settings", "1");
    stored(&sandbox, "tools", "chat/1", "[]");
    let path = sandbox.store().path("tools");
    let outcome = sealed(&path, || sandbox.run(&["remove", "tools"]));
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(path.join(MANIFEST).is_file());
    assert!(path.join("notes.ts").is_file());
    assert!(
        outcome
            .err
            .starts_with("tx: cannot remove marketplace tools: "),
        "{outcome:?}"
    );
    assert!(sandbox.store().contains("tools"));
    assert_eq!(kept(&sandbox, "tools", "settings"), Some(String::from("1")));
    assert_eq!(kept(&sandbox, "tools", "chat/1"), Some(String::from("[]")));
    assert_eq!(entries(&sandbox, "data/tx/removed"), Vec::<String>::new());
}

#[test]
fn a_leftover_is_reported_and_a_later_removal_deletes_it_beside_its_own() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "tools");
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    stored(&sandbox, "tools", "settings", "1");
    let notes = sandbox.store().storage().join("tools/notes");
    fs::set_permissions(&notes, fs::Permissions::from_mode(0o500)).expect("read-only");
    let first = sandbox.run(&["remove", "tools"]);
    let leftover = sandbox.store().removed().join("tools.1");
    fs::set_permissions(
        leftover.join("tools/notes"),
        fs::Permissions::from_mode(0o700),
    )
    .expect("writable");
    assert_eq!(first.code, 0, "{first:?}");
    assert_eq!(first.out, "Removed marketplace tools.\n");
    assert!(
        first.err.starts_with(&format!(
            "tx: warning: the values stored by a removed marketplace are left in {}, which could not be deleted: ",
            leftover.display()
        )),
        "{first:?}"
    );
    assert!(!sandbox.store().contains("tools"));
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    assert_eq!(kept(&sandbox, "tools", "settings"), None);
    stored(&sandbox, "tools", "settings", "2");
    let checked = sandbox.store().removed().join("tools.2");
    let second = sandbox.run(&["remove", "tools"]);
    assert_eq!((second.code, second.err.as_str()), (0, ""), "{second:?}");
    assert!(!checked.exists());
    assert_eq!(entries(&sandbox, "data/tx/removed"), Vec::<String>::new());
}

#[test]
fn a_failed_removal_beside_a_leftover_merges_nothing_into_it() {
    let sandbox = Sandbox::new();
    checkout(&sandbox);
    write(
        &sandbox.store().removed().join("tools.1/tools/notes"),
        "settings",
        "\"old\"",
    )
    .expect("a leftover");
    stored(&sandbox, "tools", "settings", "\"new\"");
    let path = sandbox.store().path("tools");
    let outcome = sealed(&path, || sandbox.run(&["remove", "tools"]));
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(path.join(MANIFEST).is_file());
    assert!(path.join("notes.ts").is_file());
    assert!(sandbox.store().contains("tools"));
    assert_eq!(
        kept(&sandbox, "tools", "settings"),
        Some(String::from("\"new\""))
    );
    assert_eq!(entries(&sandbox, "data/tx/removed"), ["tools.1"]);
    assert_eq!(
        entries(&sandbox, "data/tx/removed/tools.1/tools/notes"),
        ["settings.json"]
    );
    assert_eq!(
        read(
            &sandbox.store().removed().join("tools.1/tools/notes"),
            "settings"
        ),
        Ok(Some(String::from("\"old\"")))
    );
}

#[test]
fn removing_another_marketplace_deletes_a_completed_leftover_and_keeps_values_a_move_back_left() {
    let sandbox = Sandbox::new();
    tree(&sandbox, "other");
    assert_eq!(sandbox.run(&["add", "other"]).code, 0);
    tree(&sandbox, "third");
    assert_eq!(sandbox.run(&["add", "third"]).code, 0);
    let unrestored = sandbox.store().removed().join("tools.1/tools/notes");
    write(&unrestored, "settings", "1").expect("values a move back left");
    let first = sandbox.run(&["remove", "other"]);
    assert_eq!((first.code, first.err.as_str()), (0, ""), "{first:?}");
    assert_eq!(entries(&sandbox, "data/tx/removed"), ["tools.1"]);
    write(
        &sandbox.store().removed().join("old.1/old/notes"),
        "settings",
        "2",
    )
    .expect("a completed leftover");
    sandbox.write("data/tx/removed/old.1/.removed", "");
    let second = sandbox.run(&["remove", "third"]);
    assert_eq!((second.code, second.err.as_str()), (0, ""), "{second:?}");
    assert_eq!(entries(&sandbox, "data/tx/removed"), ["tools.1"]);
    assert_eq!(read(&unrestored, "settings"), Ok(Some(String::from("1"))));
}

#[test]
fn a_removal_is_turned_away_before_it_changes_anything() {
    let sandbox = Sandbox::new();
    checkout(&sandbox);
    stored(&sandbox, "tools", "settings", "1");
    let approvals = sandbox.write("data/tx/approvals/tools.json", "{}");
    let path = sandbox.store().path("tools");
    let other = Claim::of(&path).expect("a claim");
    other.take().expect("the lock");
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(
        (outcome.code, outcome.out.as_str(), outcome.err.as_str()),
        (
            1,
            "",
            "tx: marketplace tools was not removed: it is being updated or removed by another tx; run it again\n"
        )
    );
    assert!(path.join(MANIFEST).is_file());
    assert_eq!(fs::read_to_string(&approvals).expect("approvals"), "{}");
    assert_eq!(kept(&sandbox, "tools", "settings"), Some(String::from("1")));
    drop(other);
    assert_eq!(sandbox.run(&["remove", "tools"]).code, 0);
    assert!(!path.exists());
    assert!(!approvals.exists());
}

#[test]
fn a_checkout_that_cannot_be_looked_into_is_not_removed() {
    let sandbox = Sandbox::new();
    checkout(&sandbox);
    stored(&sandbox, "tools", "settings", "1");
    let approvals = sandbox.write("data/tx/approvals/tools.json", "{}");
    let path = sandbox.store().path("tools");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("sealed");
    let outcome = sandbox.run(&["remove", "tools"]);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("open");
    assert_eq!(fs::read_to_string(&approvals).expect("approvals"), "{}");
    assert_eq!(kept(&sandbox, "tools", "settings"), Some(String::from("1")));
    assert!(path.join(MANIFEST).is_file());
    assert_eq!(
        (outcome.code, outcome.err.as_str()),
        (
            1,
            "tx: marketplace tools was not removed: its .git directory cannot be locked: Permission denied (os error 13)\n"
        )
    );
}

#[test]
fn marketplaces_that_cannot_be_read_are_not_removed() {
    let sandbox = Sandbox::new();
    let path = sandbox.write("data/tx/marketplaces", "");
    let outcome = sandbox.run(&["remove", "tools"]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .starts_with(&format!("tx: cannot read {}/tools: ", path.display()))
            && outcome
                .err
                .ends_with("; marketplace tools was not removed\n"),
        "{outcome:?}"
    );
}
