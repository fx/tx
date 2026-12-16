use std::{fs, path::Path};

use tx_release::{Driven, OPENING, PATIENCE, SOCKET, VERSION, desktop, driven, invoke, verify};

use crate::support::{Sandbox, demo};

fn tx() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_tx"))
}

#[test]
fn the_release_check_passes_a_built_tx_and_leaves_nothing_at_its_socket() {
    let sandbox = Sandbox::new();
    let home = sandbox.path("checked");
    fs::create_dir(&home).expect("a home of its own");
    assert_eq!(
        verify(VERSION, &mut |argument| invoke(
            tx(),
            argument,
            &home,
            PATIENCE
        )),
        Ok(())
    );
    let mut drive = Driven::new(tx(), &home, PATIENCE);
    assert_eq!(driven(&mut drive, &demo()), Ok(()));
    assert!(fs::symlink_metadata(home.join(SOCKET)).is_err());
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
