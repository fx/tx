use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use tx_market::{
    storage::{
        Measured, escaped, file_name, finish, key_of, keys, measure, read, remove, set_aside,
        sweep, undo, values, write,
    },
    store::Store,
};

use crate::support::Sandbox;

fn notes(sandbox: &Sandbox) -> PathBuf {
    sandbox.store().storage().join("tools/notes")
}

fn locked<T>(path: &Path, work: impl FnOnce() -> T) -> T {
    fs::set_permissions(path, fs::Permissions::from_mode(0o500)).expect("read-only");
    let done = work();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("writable");
    done
}

fn listed(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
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
fn a_key_is_escaped_byte_by_byte_and_only_the_canonical_name_is_a_key() {
    for (key, name) in [
        ("settings", "settings.json"),
        ("Page_Size-2", "Page_Size-2.json"),
        ("chat/2026-12-14", "chat%2F2026-12-14.json"),
        ("/", "%2F.json"),
        (".", "%2E.json"),
        ("..", "%2E%2E.json"),
        ("%", "%25.json"),
        ("", ".json"),
        ("é", "%C3%A9.json"),
        ("a b", "a%20b.json"),
    ] {
        assert_eq!(file_name(key), name, "{key:?}");
        assert_eq!(key_of(name), Some(key.to_owned()), "{name}");
    }
    assert_eq!(escaped("x/y"), "x%2Fy");
    for name in [
        "chat%2f1.json",
        "%41.json",
        "%FF.json",
        "%C3.json",
        "a.b.json",
        "settings",
        "settings.txt",
        "%2.json",
        "%.json",
        "%G1.json",
        "%+1.json",
        "a b.json",
        ".tx-abc.tmp",
        "é.json",
    ] {
        assert_eq!(key_of(name), None, "{name}");
    }
}

#[test]
fn values_are_read_written_listed_and_removed_one_file_per_key() {
    let sandbox = Sandbox::new();
    let directory = notes(&sandbox);
    assert_eq!(read(&directory, "settings"), Ok(None));
    assert_eq!(keys(&directory), Ok(Vec::new()));
    assert_eq!(measure(&directory, "settings"), Ok(Measured::default()));
    assert_eq!(remove(&directory, "settings"), Ok(()));
    assert!(!sandbox.path("data").exists());
    write(&directory, "chat/1", r#"{"pageSize":40}"#).expect("a first write");
    write(&directory, "settings", "1").expect("a write");
    assert_eq!(
        fs::read_to_string(directory.join("chat%2F1.json")).expect("the file"),
        r#"{"pageSize":40}"#
    );
    assert_eq!(
        read(&directory, "chat/1"),
        Ok(Some(String::from(r#"{"pageSize":40}"#)))
    );
    assert_eq!(
        keys(&directory),
        Ok(vec![String::from("chat/1"), String::from("settings")])
    );
    assert_eq!(
        measure(&directory, "settings"),
        Ok(Measured {
            keys: 2,
            total: 6 + 15 + 8 + 1,
            replaced: Some(9),
        })
    );
    assert_eq!(
        measure(&directory, "other"),
        Ok(Measured {
            keys: 2,
            total: 30,
            replaced: None,
        })
    );
    write(&directory, "settings", "[2]").expect("a replacement");
    assert_eq!(read(&directory, "settings"), Ok(Some(String::from("[2]"))));
    remove(&directory, "settings").expect("a removal");
    assert_eq!(read(&directory, "settings"), Ok(None));
    assert_eq!(listed(&directory), ["chat%2F1.json"]);
}

#[test]
fn a_hand_edited_file_is_read_and_listed_and_other_files_are_not_values() {
    let sandbox = Sandbox::new();
    let directory = sandbox.directory(
        "data/tx/storage/tools/notes",
        &[
            ("lastOpened.json", "\"inbox\"\n"),
            ("notes.txt", "not a value"),
            ("a.b.json", "1"),
            ("chat%2f1.json", "1"),
            (".tx-left.tmp", "1"),
        ],
    );
    fs::create_dir(directory.join("folder.json")).expect("a directory with a value's name");
    std::os::unix::fs::symlink(directory.join("absent"), directory.join("dangling.json"))
        .expect("a dangling link");
    assert_eq!(
        read(&directory, "lastOpened"),
        Ok(Some(String::from("\"inbox\"\n")))
    );
    assert_eq!(keys(&directory), Ok(vec![String::from("lastOpened")]));
    assert_eq!(
        values(&directory),
        Ok(vec![(String::from("lastOpened"), 8)])
    );
    assert_eq!(
        measure(&directory, "x"),
        Ok(Measured {
            keys: 1,
            total: 18,
            replaced: None,
        })
    );
    assert_eq!(read(&directory, "dangling"), Ok(None));
    assert!(read(&directory, "folder").is_err());
    assert_eq!(
        listed(&directory),
        [
            ".tx-left.tmp",
            "a.b.json",
            "chat%2f1.json",
            "dangling.json",
            "folder.json",
            "lastOpened.json",
            "notes.txt",
        ]
    );
}

#[test]
fn a_value_file_that_does_not_parse_rejects_a_read_and_a_write_replaces_it() {
    let sandbox = Sandbox::new();
    let directory = sandbox.directory(
        "data/tx/storage/tools/notes",
        &[("broken.json", "{\"open\": ")],
    );
    fs::write(directory.join("binary.json"), b"\"\xff\"").expect("a file that is not UTF-8");
    let broken = read(&directory, "broken").expect_err("not JSON");
    assert!(
        broken.starts_with(&format!(
            "{} is not valid JSON: ",
            directory.join("broken.json").display()
        )),
        "{broken}"
    );
    let binary = read(&directory, "binary").expect_err("not UTF-8");
    assert!(
        binary.contains("is not valid JSON: invalid utf-8"),
        "{binary}"
    );
    assert_eq!(
        keys(&directory),
        Ok(vec![String::from("binary"), String::from("broken")])
    );
    assert_eq!(
        fs::read_to_string(directory.join("broken.json")).expect("left as it is"),
        "{\"open\": "
    );
    write(&directory, "broken", "true").expect("a write replaces it");
    assert_eq!(read(&directory, "broken"), Ok(Some(String::from("true"))));
}

#[test]
fn a_path_in_the_way_that_is_not_a_directory_rejects_and_is_left_as_it_is() {
    for blocked in [
        "data/tx/storage",
        "data/tx/storage/tools",
        "data/tx/storage/tools/notes",
    ] {
        let sandbox = Sandbox::new();
        sandbox.write(blocked, "in the way");
        let directory = notes(&sandbox);
        assert!(read(&directory, "k").is_err(), "{blocked}");
        assert!(keys(&directory).is_err(), "{blocked}");
        assert!(measure(&directory, "k").is_err(), "{blocked}");
        assert!(write(&directory, "k", "1").is_err(), "{blocked}");
        assert!(remove(&directory, "k").is_err(), "{blocked}");
        assert_eq!(
            fs::read_to_string(sandbox.path(blocked)).expect("left as it is"),
            "in the way"
        );
    }
}

#[test]
fn a_write_that_cannot_be_made_names_the_file_and_leaves_no_temporary_file() {
    let sandbox = Sandbox::new();
    let directory = notes(&sandbox);
    write(&directory, "k", "1").expect("a write");
    let failed = locked(&directory, || write(&directory, "k", "2")).expect_err("read-only");
    assert!(
        failed.starts_with(&format!(
            "cannot write {}",
            directory.join("k.json").display()
        )),
        "{failed}"
    );
    let removal = locked(&directory, || remove(&directory, "k")).expect_err("read-only");
    assert!(
        removal.starts_with(&format!(
            "cannot remove {}",
            directory.join("k.json").display()
        )),
        "{removal}"
    );
    assert_eq!(listed(&directory), ["k.json"]);
    assert_eq!(read(&directory, "k"), Ok(Some(String::from("1"))));
}

#[test]
fn a_directory_under_a_key_s_file_name_rejects_the_write_and_is_left_as_it_is() {
    let sandbox = Sandbox::new();
    let directory = notes(&sandbox);
    fs::create_dir_all(directory.join("k.json")).expect("a directory in the way");
    fs::write(directory.join("k.json").join("inside"), "kept").expect("a file inside");
    let failed = write(&directory, "k", "1").expect_err("a directory in the way");
    assert!(
        failed.starts_with(&format!(
            "cannot write {}",
            directory.join("k.json").display()
        )),
        "{failed}"
    );
    assert_eq!(listed(&directory), ["k.json"]);
    assert_eq!(
        fs::read_to_string(directory.join("k.json").join("inside")).expect("the file inside"),
        "kept"
    );
}

#[test]
fn a_key_too_long_for_a_file_name_has_no_value() {
    let sandbox = Sandbox::new();
    let directory = notes(&sandbox);
    write(&directory, "k", "1").expect("a write");
    let long = "/".repeat(100);
    assert_eq!(read(&directory, &long), Ok(None));
    assert_eq!(remove(&directory, &long), Ok(()));
}

#[test]
fn removed_values_are_moved_aside_into_a_new_directory_and_moved_back_on_request() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    assert_eq!(set_aside(&store, "tools"), Ok(None));
    assert!(!sandbox.path("data").exists());
    assert_eq!(undo(None), "");
    write(&notes(&sandbox), "k", "1").expect("a write");
    fs::create_dir_all(store.removed().join("tools.1")).expect("an earlier leftover");
    let aside = set_aside(&store, "tools")
        .expect("moved aside")
        .expect("there was something to move");
    assert_eq!(aside.holder(), store.removed().join("tools.2"));
    assert!(!store.storage().join("tools").exists());
    assert_eq!(
        read(&store.removed().join("tools.2/tools/notes"), "k"),
        Ok(Some(String::from("1")))
    );
    assert_eq!(undo(Some(aside)), "");
    assert_eq!(read(&notes(&sandbox), "k"), Ok(Some(String::from("1"))));
    assert_eq!(listed(&store.removed()), ["tools.1"]);
}

#[test]
fn values_that_cannot_be_moved_back_are_named_where_they_are() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    write(&notes(&sandbox), "k", "1").expect("a write");
    let aside = set_aside(&store, "tools")
        .expect("moved aside")
        .expect("there was something to move");
    sandbox.write("data/tx/storage/tools", "in the way");
    let moved = store.removed().join("tools.1/tools");
    let note = undo(Some(aside));
    assert!(
        note.starts_with(&format!(
            "; the values its plugins stored could not be moved back to {} and are kept in {}: ",
            store.storage().join("tools").display(),
            moved.display()
        )),
        "{note}"
    );
    assert_eq!(read(&moved.join("notes"), "k"), Ok(Some(String::from("1"))));
}

#[test]
fn a_move_aside_that_fails_names_the_directory_and_moves_nothing() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let from = store.storage().join("tools");
    write(&notes(&sandbox), "k", "1").expect("a write");
    let named = format!(
        "cannot move the values stored by the plugins of marketplace tools out of {}: ",
        from.display()
    );
    let unmovable = locked(&store.storage(), || set_aside(&store, "tools"))
        .expect_err("the storage directory is read-only");
    assert!(unmovable.starts_with(&named), "{unmovable}");
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
    fs::create_dir_all(store.removed()).expect("the removed directory");
    let full = locked(&store.removed(), || set_aside(&store, "tools"))
        .expect_err("the removed directory is read-only");
    assert!(full.starts_with(&named), "{full}");
    fs::remove_dir(store.removed()).expect("removed");
    sandbox.write("data/tx/removed", "in the way");
    let blocked = set_aside(&store, "tools").expect_err("removed is a file");
    assert!(blocked.starts_with(&named), "{blocked}");
    assert_eq!(read(&notes(&sandbox), "k"), Ok(Some(String::from("1"))));
    let other = Sandbox::new();
    other.write("data/tx/storage", "in the way");
    let refused = set_aside(&other.store(), "tools").expect_err("storage is a file");
    assert!(refused.contains("out of"), "{refused}");
}

fn finished(sandbox: &Sandbox, holder: &str) {
    sandbox.write(&format!("data/tx/removed/{holder}/.removed"), "");
}

#[test]
fn a_sweep_deletes_every_completed_leftover_and_reports_what_it_cannot() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    assert_eq!(sweep(&store), Vec::<String>::new());
    write(&store.removed().join("tools.1/tools/notes"), "k", "1").expect("a leftover");
    finished(&sandbox, "tools.1");
    sandbox.write("data/tx/removed/other.1/other", "a file moved as it was");
    finished(&sandbox, "other.1");
    let stuck = store.removed().join("tools.1/tools/notes");
    let left = locked(&stuck, || sweep(&store));
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(
        left[0].starts_with(&format!(
            "the values stored by a removed marketplace are left in {}, which could not be deleted: ",
            store.removed().join("tools.1").display()
        )),
        "{left:?}"
    );
    assert_eq!(listed(&store.removed()), ["tools.1"]);
    assert_eq!(
        listed(&store.removed().join("tools.1")),
        [".removed", "tools"]
    );
    assert_eq!(sweep(&store), Vec::<String>::new());
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
    let blocked = Sandbox::new();
    blocked.write("data/tx/removed", "in the way");
    let unreadable = sweep(&Store::new(blocked.path("data/tx")));
    assert_eq!(unreadable.len(), 1);
    assert!(
        unreadable[0].starts_with(&format!(
            "cannot read {} to delete the values of removed marketplaces: ",
            blocked.path("data/tx/removed").display()
        )),
        "{unreadable:?}"
    );
}

#[test]
fn only_a_removal_that_completed_is_swept() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    write(&notes(&sandbox), "k", "\"unmoved\"").expect("a write");
    let failed = set_aside(&store, "tools")
        .expect("moved aside")
        .expect("there was something to move");
    sandbox.write("data/tx/storage/tools", "in the way");
    let note = undo(Some(failed));
    assert!(note.contains("could not be moved back"), "{note}");
    write(&store.storage().join("board/plans"), "k", "\"interrupted\"").expect("a write");
    let interrupted = set_aside(&store, "board")
        .expect("moved aside")
        .expect("there was something to move");
    drop(interrupted);
    sandbox.write("data/tx/removed/stray", "a file");
    sandbox.write("data/elsewhere/.removed", "");
    sandbox.write("data/elsewhere/kept", "kept");
    std::os::unix::fs::symlink(
        sandbox.path("data/elsewhere"),
        store.removed().join("linked"),
    )
    .expect("a link");
    write(&store.storage().join("other/notes"), "k", "\"done\"").expect("a write");
    let done = set_aside(&store, "other")
        .expect("moved aside")
        .expect("there was something to move");
    assert_eq!(finish(&store, Some(done)), Vec::<String>::new());
    assert_eq!(finish(&store, None), Vec::<String>::new());
    assert_eq!(
        listed(&store.removed()),
        ["board.1", "linked", "stray", "tools.1"]
    );
    assert_eq!(
        listed(&sandbox.path("data/elsewhere")),
        [".removed", "kept"]
    );
    assert_eq!(
        read(&store.removed().join("tools.1/tools/notes"), "k"),
        Ok(Some(String::from("\"unmoved\"")))
    );
    assert_eq!(
        read(&store.removed().join("board.1/board/plans"), "k"),
        Ok(Some(String::from("\"interrupted\"")))
    );
}

#[test]
fn a_removal_that_cannot_be_marked_complete_is_kept_and_named() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    write(&notes(&sandbox), "k", "1").expect("a write");
    let aside = set_aside(&store, "tools")
        .expect("moved aside")
        .expect("there was something to move");
    let holder = store.removed().join("tools.1");
    let kept = locked(&holder, || finish(&store, Some(aside)));
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(
        kept[0].starts_with(&format!(
            "the values stored by the removed marketplace are left in {}, which could not be marked for deletion and is kept until you delete it: ",
            holder.display()
        )),
        "{kept:?}"
    );
    assert_eq!(sweep(&store), Vec::<String>::new());
    assert_eq!(
        read(&holder.join("tools/notes"), "k"),
        Ok(Some(String::from("1")))
    );
}

#[test]
fn a_marker_already_in_place_is_swept_without_a_warning() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    write(&notes(&sandbox), "k", "1").expect("a write");
    let aside = set_aside(&store, "tools")
        .expect("moved aside")
        .expect("there was something to move");
    finished(&sandbox, "tools.1");
    assert_eq!(finish(&store, Some(aside)), Vec::<String>::new());
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
}

fn leftover(sandbox: &Sandbox, holder: &str) -> PathBuf {
    let store = sandbox.store();
    write(&store.removed().join(holder).join("tools/notes"), "k", "1").expect("a leftover");
    finished(sandbox, holder);
    store.removed().join(holder)
}

#[test]
fn a_completed_leftover_in_a_read_only_removed_directory_is_emptied_and_deleted_later() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let holder = leftover(&sandbox, "tools.1");
    let first = locked(&store.removed(), || sweep(&store));
    assert_eq!(first, Vec::<String>::new());
    assert_eq!(listed(&store.removed()), ["tools.1"]);
    assert_eq!(listed(&holder), Vec::<String>::new());
    let again = locked(&store.removed(), || sweep(&store));
    assert_eq!(again, Vec::<String>::new());
    assert_eq!(listed(&store.removed()), ["tools.1"]);
    assert_eq!(sweep(&store), Vec::<String>::new());
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
}

#[test]
fn a_marker_that_cannot_be_deleted_keeps_its_directory_marked_until_a_later_sweep() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    finished(&sandbox, "tools.1");
    let holder = store.removed().join("tools.1");
    let first = locked(&holder, || sweep(&store));
    assert_eq!(first, Vec::<String>::new());
    assert_eq!(listed(&holder), [".removed"]);
    assert_eq!(sweep(&store), Vec::<String>::new());
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
}

#[test]
fn an_unreadable_completed_leftover_is_reported_and_deleted_later() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let holder = leftover(&sandbox, "tools.1");
    fs::set_permissions(&holder, fs::Permissions::from_mode(0o300)).expect("unreadable");
    let left = sweep(&store);
    fs::set_permissions(&holder, fs::Permissions::from_mode(0o700)).expect("readable");
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(
        left[0].starts_with(&format!(
            "the values stored by a removed marketplace are left in {}, which could not be deleted: ",
            holder.display()
        )),
        "{left:?}"
    );
    assert_eq!(listed(&holder), [".removed", "tools"]);
    assert_eq!(sweep(&store), Vec::<String>::new());
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
}

#[test]
fn values_moved_back_past_a_read_only_removed_directory_leave_an_empty_directory_a_sweep_deletes() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    write(&notes(&sandbox), "k", "1").expect("a write");
    let aside = set_aside(&store, "tools")
        .expect("moved aside")
        .expect("there was something to move");
    assert_eq!(locked(&store.removed(), || undo(Some(aside))), "");
    assert_eq!(read(&notes(&sandbox), "k"), Ok(Some(String::from("1"))));
    assert_eq!(listed(&store.removed()), ["tools.1"]);
    assert_eq!(
        listed(&store.removed().join("tools.1")),
        Vec::<String>::new()
    );
    assert_eq!(sweep(&store), Vec::<String>::new());
    assert_eq!(listed(&store.removed()), Vec::<String>::new());
    assert_eq!(read(&notes(&sandbox), "k"), Ok(Some(String::from("1"))));
}
