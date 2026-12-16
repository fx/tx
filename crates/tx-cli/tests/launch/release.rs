use std::{fs, path::Path};

use tx_release::{DRIVEN_PATIENCE, Driven, OPENING, VERSION, desktop, driven};

use crate::support::{Sandbox, demo};

fn tx() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_tx"))
}

#[test]
fn the_release_check_drives_a_built_tx_to_the_demonstration_and_places_it() {
    let sandbox = Sandbox::new();
    let dist = sandbox.path("dist");
    let lines = desktop(tx(), &dist, VERSION, &demo()).expect("the built tx passes");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains(", driven, shows the demonstration's opening screen and quits"),
        "{lines:?}"
    );
    let placed: Vec<_> = fs::read_dir(&dist)
        .expect("the dist directory")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(placed.len(), 1, "{placed:?}");
}

#[test]
fn a_driven_run_leaves_nothing_at_its_socket() {
    let sandbox = Sandbox::new();
    let home = sandbox.path("driven");
    fs::create_dir(&home).expect("a home of its own");
    let mut drive = Driven::new(tx(), &home, DRIVEN_PATIENCE);
    assert_eq!(driven(&mut drive, &demo()), Ok(()));
    assert!(fs::symlink_metadata(home.join("tx.sock")).is_err());
}

#[test]
fn a_built_tx_whose_driven_run_fails_is_not_placed() {
    let sandbox = Sandbox::new();
    let broken = sandbox.path("broken");
    Sandbox::files(
        &broken,
        &[
            (
                ".tx/config.json",
                r#"{"tx": "^3.0.0", "plugins": [{"name": "demo", "entry": "demo/index.ts"}]}"#,
            ),
            (
                "demo/index.ts",
                "tx.mount({ view: (): Node => { throw new Error(\"the demo is broken\"); } });\n",
            ),
        ],
    );
    let dist = sandbox.path("dist");
    let failed = desktop(tx(), &dist, VERSION, &broken).expect_err("a broken demonstration");
    assert!(
        failed.contains(&format!("did not show {OPENING:?}")),
        "{failed}"
    );
    assert!(failed.contains("the demo is broken"), "{failed}");
    assert!(!dist.exists());
}
