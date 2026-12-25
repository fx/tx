use std::path::{Path, PathBuf};

use tx_market::{
    compatibility::unsatisfied,
    manifest::{Capabilities, Manifest},
};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository is a directory")
}

fn standard() -> Manifest {
    Manifest::load(&repository()).expect("the repository is a marketplace")
}

#[test]
fn the_repository_s_manifest_has_a_version_and_a_range_that_admits_the_workspace_s_version() {
    let manifest = standard();
    assert!(manifest.version.is_some());
    assert!(manifest.tx.is_some());
    assert_eq!(unsatisfied(&manifest, env!("CARGO_PKG_VERSION")), None);
}

#[test]
fn each_plugin_of_the_repository_s_manifest_keeps_its_files_in_its_own_directory() {
    for plugin in standard().plugins {
        assert_ne!(plugin.name, "demo");
        let own = repository().join("plugins").join(&plugin.name);
        for (field, path) in plugin.files() {
            let file = repository().join(path).canonicalize().expect("a file");
            assert!(file.starts_with(&own), "{field}: {}", file.display());
        }
    }
}

#[test]
fn the_repository_s_launcher_claims_the_home_screen_and_declares_plugins_alone() {
    let claims: Vec<(String, Capabilities)> = standard()
        .plugins
        .into_iter()
        .filter(|plugin| plugin.home)
        .map(|plugin| (plugin.name, plugin.capabilities))
        .collect();
    assert_eq!(
        claims,
        [(
            String::from("launcher"),
            Capabilities {
                plugins: true,
                ..Capabilities::default()
            }
        )]
    );
}
