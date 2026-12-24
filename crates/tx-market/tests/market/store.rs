use std::{fs, os::unix::fs::symlink, path::PathBuf};

use tx_market::{
    git::Environment,
    store::{Installed, Kind, Published, Store, discard},
};

use crate::support::Sandbox;

#[test]
fn the_store_lives_in_the_data_directory() {
    let data = Environment::default()
        .with("XDG_DATA_HOME", "/data")
        .with("HOME", "/home/me");
    assert_eq!(
        Store::locate(&data).expect("a store").root(),
        PathBuf::from("/data/tx")
    );
    let home = Environment::default()
        .with("XDG_DATA_HOME", "relative")
        .with("HOME", "/home/me");
    assert_eq!(
        Store::locate(&home).expect("a store").root(),
        PathBuf::from("/home/me/.local/share/tx")
    );
    let error = Store::locate(&Environment::default()).expect_err("no data directory");
    assert!(
        error.contains("cannot locate the data directory"),
        "{error}"
    );
}

#[test]
fn discovery_lists_every_entry_by_name() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    assert_eq!(store.installed().expect("an empty listing"), Vec::new());
    let marketplaces = store.marketplaces();
    fs::create_dir_all(marketplaces.join("beta")).expect("a checkout");
    fs::create_dir_all(marketplaces.join(".staging-x")).expect("a staging directory");
    fs::write(marketplaces.join("gamma"), "").expect("an unrecognised entry");
    symlink(sandbox.path("gone"), marketplaces.join("alpha")).expect("a stale reference");
    let installed = store.installed().expect("a listing");
    assert_eq!(
        installed,
        [
            Installed {
                name: "alpha".to_owned(),
                path: marketplaces.join("alpha"),
                kind: Kind::Reference(sandbox.path("gone")),
            },
            Installed {
                name: "beta".to_owned(),
                path: marketplaces.join("beta"),
                kind: Kind::Checkout,
            },
            Installed {
                name: "gamma".to_owned(),
                path: marketplaces.join("gamma"),
                kind: Kind::Unrecognised,
            },
        ]
    );
    assert!(store.contains("alpha"));
    assert!(!store.contains("delta"));
}

#[test]
fn an_unreadable_store_is_an_error() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    fs::create_dir_all(store.root()).expect("the store root");
    fs::write(store.marketplaces(), "").expect("a file where the directory belongs");
    assert!(store.installed().is_err());
    assert!(store.stage().is_err());
    assert!(
        store
            .remove("x")
            .expect_err("unreadable")
            .contains("cannot remove marketplace x")
    );
    assert!(matches!(
        store.reference(&sandbox.path("work"), "x"),
        Err(Published::Failed(_))
    ));
}

#[test]
fn publication_never_replaces_an_entry() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let first = store.stage().expect("a staging directory");
    fs::write(first.path().join("marker"), "first").expect("a marker");
    store
        .publish(first, "tools")
        .expect("the first publication");
    let second = store.stage().expect("a staging directory");
    let staged = second.path().to_owned();
    let (failure, unpublished) = store
        .publish(second, "tools")
        .expect_err("the name is taken");
    assert_eq!(failure, Published::Exists("tools".to_owned()));
    assert!(staged.exists());
    assert_eq!(discard(unpublished), None);
    assert!(!staged.exists());
    assert_eq!(
        fs::read_to_string(store.path("tools").join("marker")).expect("the marker"),
        "first"
    );
    assert_eq!(
        store.reference(&sandbox.path("work"), "tools"),
        Err(Published::Exists("tools".to_owned()))
    );
    let vanished = store.stage().expect("a staging directory");
    fs::remove_dir(vanished.path()).expect("the staging directory is removed");
    let vanished_path = vanished.path().display().to_string();
    let (failure, unpublished) = store
        .publish(vanished, "other")
        .expect_err("nothing to publish");
    assert!(String::from(failure).starts_with("cannot publish marketplace other"));
    let leftover = discard(unpublished).expect("a refused removal");
    assert!(
        leftover.starts_with(&format!(
            "the staging directory {vanished_path} could not be removed: "
        )),
        "{leftover}"
    );
    assert_eq!(
        String::from(Published::Exists("tools".to_owned())),
        "marketplace tools is already installed"
    );
}

#[test]
fn removal_deletes_only_the_entry() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let author = sandbox.directory("author", &[("file", "kept")]);
    store.reference(&author, "linked").expect("a reference");
    store.remove("linked").expect("the reference is removed");
    assert_eq!(
        fs::read_to_string(author.join("file")).expect("the file"),
        "kept"
    );
    let staging = store.stage().expect("a staging directory");
    fs::write(staging.path().join("file"), "").expect("a file");
    store.publish(staging, "cloned").expect("a checkout");
    store.remove("cloned").expect("the checkout is removed");
    assert!(!store.contains("cloned"));
    for absent in ["cloned", ".."] {
        assert_eq!(
            store.remove(absent),
            Err(format!("marketplace {absent} is not installed"))
        );
    }
}
