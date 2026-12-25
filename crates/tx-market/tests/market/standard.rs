use std::path::{Path, PathBuf};

use tx_market::{
    compatibility::unsatisfied,
    manifest::{Capabilities, Manifest, Origins},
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

#[test]
fn the_repository_s_web_server_declares_what_serving_and_relaying_need_and_nothing_else() {
    let web = standard()
        .plugins
        .into_iter()
        .find(|plugin| plugin.name == "web")
        .expect("the repository offers web");
    assert_eq!(
        web.capabilities,
        Capabilities {
            listen: Origins::Any,
            marketplaces: true,
            fetch: Origins::Any,
            storage: true,
            memory: Some(256),
            ..Capabilities::default()
        }
    );
    assert!(!web.home && web.web.is_none() && web.uses.is_empty() && web.provides.is_none());
}

#[test]
fn the_repository_s_example_declares_its_own_address_and_nothing_else() {
    let notes = standard()
        .plugins
        .into_iter()
        .find(|plugin| plugin.name == "notes")
        .expect("the repository offers notes");
    assert_eq!(
        notes.capabilities,
        Capabilities {
            listen: Origins::Listed(vec![String::from("127.0.0.1:7359")]),
            fetch: Origins::Listed(vec![String::from("http://127.0.0.1:7359")]),
            ..Capabilities::default()
        }
    );
    assert!(notes.entry.is_some() && notes.web.is_some_and(|web| !web.sandbox));
    assert!(!notes.home && notes.uses.is_empty() && notes.provides.is_none());
}

#[test]
fn the_repository_s_versions_name_the_last_commits_before_each_addition() {
    let manifest = standard();
    assert!(unsatisfied(&manifest, "3.4.0").is_some());
    assert_eq!(unsatisfied(&manifest, "3.5.0"), None);
    let offered: Vec<_> = manifest
        .versions
        .iter()
        .map(|release| {
            let earlier = Manifest {
                tx: Some(release.tx.clone()),
                ..manifest.clone()
            };
            (
                release.version.to_string(),
                release.commit.as_str(),
                unsatisfied(&earlier, "3.4.0").is_none(),
            )
        })
        .collect();
    assert_eq!(
        offered,
        [
            (
                String::from("1.3.0"),
                "d047374ceb1c8e8d7e6cf64683e610aa9e164557",
                false
            ),
            (
                String::from("1.2.0"),
                "4c0816c8ab308158f040933e1a7225757479f415",
                false
            ),
            (
                String::from("1.1.0"),
                "bd4a829159f75fe6844d1606786a6e782070651c",
                false
            ),
            (
                String::from("1.0.0"),
                "5b05baa5bc511760984d5e9f32ecf2c1767e565a",
                true
            )
        ]
    );
}
