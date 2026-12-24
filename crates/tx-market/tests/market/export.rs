use std::{
    fs,
    os::unix::{fs::PermissionsExt, fs::symlink, net::UnixListener},
    path::Path,
};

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
        serde_json::from_str(&read(&site.join("_index.json"))).expect("an index");
    assert_eq!(
        index,
        json!({"exporter": "tx marketplace export", "marketplaces": ["tools"]})
    );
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
        (
            "work/indexed/_index.json",
            r#"{"exporter": "tx marketplace export"}"#,
        ),
        ("work/listed/_index.json", r#"{"marketplaces": ["tools"]}"#),
    ] {
        sandbox.write(path, contents);
    }
    sandbox.write("work/listed/other.txt", "mine");
    sandbox.write(
        "work/shapeless/_index.json",
        r#"{"exporter": "tx marketplace export", "marketplaces": 1}"#,
    );
    sandbox.write(
        "work/escaping/_index.json",
        r#"{"exporter": "tx marketplace export", "marketplaces": [".."]}"#,
    );
    sandbox.write(
        "work/unmarked/_index.json",
        r#"{"marketplaces": ["tools"]}"#,
    );
    sandbox.write("work/unmarked/tools/.tx/config.json", "theirs");
    sandbox.write(
        "work/hollow/_index.json",
        r#"{"exporter": "tx marketplace export", "marketplaces": ["tools"]}"#,
    );
    sandbox.write("work/hollow/tools/data.txt", "theirs");
    sandbox.write(
        "work/linked/_index.json",
        r#"{"exporter": "tx marketplace export", "marketplaces": ["tools"]}"#,
    );
    sandbox.write("work/elsewhere/.tx/config.json", "theirs");
    symlink("../elsewhere", sandbox.path("work/linked/tools")).expect("a linked directory");
    for destination in [
        "foreign",
        "indexed",
        "listed",
        "shapeless",
        "escaping",
        "unmarked",
        "hollow",
        "linked",
    ] {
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
    assert_eq!(
        read(&sandbox.path("work/unmarked/tools/.tx/config.json")),
        "theirs"
    );
    assert_eq!(read(&sandbox.path("work/hollow/tools/data.txt")), "theirs");
    assert_eq!(
        read(&sandbox.path("work/elsewhere/.tx/config.json")),
        "theirs"
    );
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
    assert_eq!(folder.code, 0, "{folder:?}");
    assert_eq!(
        read(&sandbox.path("work/site/tools/plugins/notes/folder/index.ts")),
        "todo"
    );
    symlink("../..", root.join("plugins/notes/loop")).expect("a cyclic link");
    let cyclic = export(&sandbox, &["site", "--full"]);
    assert_eq!(cyclic.code, 1);
    assert!(
        cyclic
            .err
            .contains("it leads back into a directory that contains it"),
        "{cyclic:?}"
    );
    fs::remove_file(root.join("plugins/notes/loop")).expect("the link is removed");
    let listener = UnixListener::bind(root.join("plugins/notes/socket")).expect("a socket");
    let special = export(&sandbox, &["site"]);
    drop(listener);
    assert_eq!(special.code, 1);
    assert!(
        special
            .err
            .contains("is neither a regular file nor a directory inside the marketplace"),
        "{special:?}"
    );
    fs::remove_file(root.join("plugins/notes/socket")).expect("the socket is removed");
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
        "work/site/_index.json",
        r#"{"exporter": "tx marketplace export", "marketplaces": ["tools", "ghost"]}"#,
    );
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.path("work/site/tools/.tx/config.json").is_file());
}

#[test]
fn a_destination_overlapping_a_marketplace_is_refused() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    symlink("tools/plugins", sandbox.path("work/into")).expect("a link into the marketplace");
    for destination in ["tools/site", "into/site", "missing/../tools/site"] {
        let outcome = export(&sandbox, &[destination, "--full"]);
        assert_eq!(outcome.code, 1, "{destination}");
        assert!(
            outcome.err.contains("it overlaps marketplace tools at"),
            "{outcome:?}"
        );
    }
    assert!(!sandbox.path("work/tools/site").exists());
    assert!(!sandbox.path("work/tools/plugins/site").exists());
    assert!(!sandbox.path("work/missing").exists());
    assert_eq!(export(&sandbox, &["site"]).code, 0);
    let added = sandbox.run(&["add", "site/tools", "--name", "copy"]);
    assert_eq!(added.code, 0, "{added:?}");
    let containing = export(&sandbox, &["site"]);
    assert_eq!(containing.code, 1);
    assert!(
        containing.err.contains("it overlaps marketplace copy at"),
        "{containing:?}"
    );
    assert!(sandbox.path("work/site/tools/.tx/config.json").is_file());
}

#[test]
fn version_control_metadata_is_never_exported() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let root = sandbox.path("work/tools");
    sandbox.write("work/tools/.git/config", "secret");
    sandbox.write("work/tools/nested/.git", "gitdir: elsewhere");
    symlink(".git", root.join("metadata")).expect("a link to version control metadata");
    let outcome = export(&sandbox, &["site", "--full"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let site = sandbox.path("work/site/tools");
    assert!(site.join("assets/big.bin").is_file());
    assert!(!site.join(".git").exists());
    assert!(!site.join("nested/.git").exists());
    assert!(!site.join("metadata").exists());
}

#[test]
fn version_control_metadata_is_skipped_wherever_it_sits() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let root = sandbox.path("work/tools");
    sandbox.write("work/tools/sub/.git/config", "secret");
    sandbox.write("work/tools/sub/kept.txt", "kept");
    sandbox.write("work/tools/deep/er/.git/HEAD", "secret");
    symlink("sub/.git", root.join("metadata")).expect("a link into nested metadata");
    symlink("../sub/.git/config", root.join("assets/config")).expect("a link to a metadata file");
    let outcome = export(&sandbox, &["site", "--full"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let site = sandbox.path("work/site/tools");
    assert_eq!(read(&site.join("sub/kept.txt")), "kept");
    assert!(!site.join("sub/.git").exists());
    assert!(!site.join("deep/er/.git").exists());
    assert!(!site.join("metadata").exists());
    assert!(!site.join("assets/config").exists());
}

#[test]
fn a_previous_export_must_be_made_of_real_files() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let marker = r#"{"exporter": "tx marketplace export", "marketplaces": ["tools"]}"#;
    sandbox.write("work/outside/.tx/config.json", "theirs");
    sandbox.write("work/linked-manifest/_index.json", marker);
    fs::create_dir_all(sandbox.path("work/linked-manifest/tools/.tx")).expect("a directory");
    symlink(
        "../../../outside/.tx/config.json",
        sandbox.path("work/linked-manifest/tools/.tx/config.json"),
    )
    .expect("a linked manifest");
    sandbox.write("work/linked-directory/_index.json", marker);
    fs::create_dir_all(sandbox.path("work/linked-directory/tools")).expect("a directory");
    symlink(
        "../../outside/.tx",
        sandbox.path("work/linked-directory/tools/.tx"),
    )
    .expect("a linked manifest directory");
    for destination in ["linked-manifest", "linked-directory"] {
        let outcome = export(&sandbox, &[destination]);
        assert_eq!(outcome.code, 1, "{destination}");
        assert!(
            outcome
                .err
                .contains("is not empty and was not written by `tx marketplace export`"),
            "{outcome:?}"
        );
        assert!(
            sandbox
                .path(&format!("work/{destination}/tools/.tx"))
                .exists()
        );
    }
    assert_eq!(
        read(&sandbox.path("work/outside/.tx/config.json")),
        "theirs"
    );
}

#[test]
fn an_undeterminable_checkout_state_fails_a_full_export() {
    let sandbox = Sandbox::new();
    let contents = notes();
    let bare = sandbox.repository(
        "cloned",
        &[
            (MANIFEST, contents.as_str()),
            ("plugins/notes/index.ts", "notes"),
            ("plugins/todo/index.ts", "todo"),
        ],
    );
    assert_eq!(sandbox.run(&["add", &Sandbox::url(&bare)]).code, 0);
    let git = Scripted::new(vec![(
        vec!["config", "--type=bool"],
        Response::Fail("broken"),
    )]);
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["export", "site", "--full"]);
    assert_eq!(outcome.code, 1);
    assert_eq!(
        outcome.err,
        "tx: cannot tell whether marketplace cloned holds its complete tree: broken\n"
    );
    assert!(!sandbox.path("work/site").exists());
}

#[test]
fn a_destination_overlapping_any_installed_reference_or_the_store_is_refused() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    local(&sandbox, "other");
    local(&sandbox, "gone");
    fs::remove_dir_all(sandbox.path("work/gone")).expect("the tree is removed");
    for (destination, owner) in [
        ("other/site", "marketplace other at"),
        ("gone/site", "marketplace gone at"),
        ("../data/tx/site", "the marketplace store at"),
    ] {
        let outcome = export(&sandbox, &[destination, "tools"]);
        assert_eq!(outcome.code, 1, "{destination}");
        assert!(
            outcome.err.contains(&format!("it overlaps {owner}")),
            "{outcome:?}"
        );
    }
    assert!(!sandbox.path("work/other/site").exists());
    assert!(!sandbox.path("work/gone").exists());
    assert!(!sandbox.path("data/tx/site").exists());
    assert_eq!(export(&sandbox, &["site", "tools"]).code, 0);
}

#[test]
fn a_linked_index_is_not_a_previous_export() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let marker = r#"{"exporter": "tx marketplace export", "marketplaces": []}"#;
    sandbox.write("work/victim.json", marker);
    fs::create_dir_all(sandbox.path("work/site")).expect("a destination");
    symlink("../victim.json", sandbox.path("work/site/_index.json")).expect("a linked index");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .contains("is not empty and was not written by `tx marketplace export`"),
        "{outcome:?}"
    );
    assert_eq!(read(&sandbox.path("work/victim.json")), marker);
}

#[test]
fn the_index_is_as_readable_as_the_exported_files() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let mode = |path: &Path| {
        fs::metadata(path)
            .expect("an exported file")
            .permissions()
            .mode()
            & 0o777
    };
    let ordinary = sandbox.write("work/ordinary.txt", "");
    let index = mode(&sandbox.path("work/site/_index.json"));
    assert_eq!(index, mode(&ordinary));
    assert_eq!(
        index,
        mode(&sandbox.path("work/site/tools/.tx/config.json"))
    );
}

#[test]
fn a_marketplace_may_share_the_name_of_an_ordinary_file() {
    let sandbox = Sandbox::new();
    local(&sandbox, "index.json");
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let site = sandbox.path("work/site");
    assert!(site.join("index.json/.tx/config.json").is_file());
    let index: serde_json::Value =
        serde_json::from_str(&read(&site.join("_index.json"))).expect("an index");
    assert_eq!(
        index,
        json!({"exporter": "tx marketplace export", "marketplaces": ["index.json"]})
    );
    let again = export(&sandbox, &["site"]);
    assert_eq!(again.code, 0, "{again:?}");
}

#[test]
fn a_linked_metadata_entry_is_skipped_before_it_is_resolved() {
    for (name, target) in [("dangling", "nowhere"), ("escaping", "/")] {
        let sandbox = Sandbox::new();
        local(&sandbox, name);
        let root = sandbox.path(&format!("work/{name}"));
        symlink(target, root.join(".git")).expect("a linked metadata entry");
        symlink(target, root.join("plugins/notes/.git")).expect("a nested linked metadata entry");
        for arguments in [vec!["site"], vec!["site", "--full"]] {
            let outcome = export(&sandbox, &arguments);
            assert_eq!(outcome.code, 0, "{name} {arguments:?}: {outcome:?}");
            let site = sandbox.path(&format!("work/site/{name}"));
            assert_eq!(read(&site.join("plugins/notes/index.ts")), "notes");
            assert!(fs::symlink_metadata(site.join(".git")).is_err());
            assert!(fs::symlink_metadata(site.join("plugins/notes/.git")).is_err());
        }
        assert_eq!(
            read(&sandbox.path(&format!("work/site/{name}/assets/big.bin"))),
            "large"
        );
    }
}

#[test]
fn an_export_writes_nothing_but_the_manifest_for_a_plugin_without_an_entry() {
    let sandbox = Sandbox::new();
    let contents = manifest(r#"{"name": "clock", "web": "clock/page.ts"}"#);
    sandbox.directory(
        "work/pages",
        &[(MANIFEST, contents.as_str()), ("clock/page.ts", "")],
    );
    assert_eq!(sandbox.run(&["add", "pages"]).code, 0);
    let outcome = export(&sandbox, &["site"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let site = sandbox.path("work/site/pages");
    assert_eq!(read(&site.join(MANIFEST)), contents);
    let written: Vec<_> = fs::read_dir(&site)
        .expect("the exported marketplace")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(written, [".tx"]);
}
