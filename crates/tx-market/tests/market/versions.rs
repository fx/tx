use std::{fs, path::Path};

use serde_json::json;
use tx_market::manifest::MANIFEST;

use crate::support::{Response, Sandbox, Scripted, VERSION, manifest, plugin};

const ENTRY: &str = "plugins/notes/index.ts";

fn declaring(version: Option<&str>, tx: &str, history: &[(&str, &str, &str)]) -> String {
    let versions: Vec<String> = history
        .iter()
        .map(|(version, commit, tx)| {
            format!(r#"{{"version": "{version}", "ref": "{commit}", "tx": "{tx}"}}"#)
        })
        .collect();
    let version = version.map_or_else(String::new, |version| {
        format!(r#""version": "{version}", "#)
    });
    format!(
        r#"{{{version}"tx": "{tx}", "versions": [{}], "plugins": [{}]}}"#,
        versions.join(", "),
        plugin("notes", ENTRY)
    )
}

fn telepathic(manifest: &str) -> String {
    let entry = format!(r#""entry": "{ENTRY}""#);
    manifest.replace(
        &entry,
        &format!(r#"{entry}, "capabilities": {{"telepathy": true}}"#),
    )
}

fn remote(sandbox: &Sandbox, name: &str, manifest: &str) -> (String, std::path::PathBuf) {
    let bare = sandbox.repository(name, &[(MANIFEST, manifest), (ENTRY, "export {};")]);
    (
        Sandbox::url(&bare),
        sandbox.path(&format!("authors/{name}")),
    )
}

fn publish(sandbox: &Sandbox, work: &Path, manifest: &str) -> String {
    sandbox.commit(work, &[(MANIFEST, manifest)]);
    head(sandbox, work)
}

fn head(sandbox: &Sandbox, directory: &Path) -> String {
    sandbox
        .git(directory, &["rev-parse", "HEAD"])
        .trim()
        .to_owned()
}

fn tag(sandbox: &Sandbox, work: &Path, name: &str) {
    sandbox.git(work, &["tag", "--force", name]);
    sandbox.git(
        work,
        &[
            "push",
            "--quiet",
            "--force",
            "origin",
            &format!("refs/tags/{name}"),
        ],
    );
}

fn pin_of(sandbox: &Sandbox, name: &str) -> String {
    let output = std::process::Command::new("git")
        .args(["config", "--get", "tx.pin"])
        .current_dir(sandbox.store().path(name))
        .env_clear()
        .envs(sandbox.environment().iter())
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn compatible() -> String {
    declaring(None, ">=3.0.0", &[])
}

#[test]
fn adding_a_pinned_version_installs_that_tag_and_records_the_pin() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "cc", &compatible());
    tag(&sandbox, &work, "v1.4.0");
    let pinned = head(&sandbox, &work);
    publish(&sandbox, &work, &declaring(Some("1.5.0"), ">=3.0.0", &[]));
    let source = format!("{url}@1.4.0");
    let outcome = sandbox.run(&["add", "--approve", &source]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome
            .out
            .starts_with(&format!("Installed marketplace cc from {source}.\n")),
        "{outcome:?}"
    );
    assert_eq!(head(&sandbox, &sandbox.store().path("cc")), pinned);
    assert_eq!(pin_of(&sandbox, "cc"), "1.4.0");
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [{"source": source, "name": "cc"}]})
    );
    let listing = sandbox.run(&["list"]);
    assert!(
        listing
            .out
            .starts_with(&format!("cc v1.4.0 {url} <none>\n")),
        "{listing:?}"
    );
    fs::remove_dir_all(sandbox.store().path("cc")).expect("a fresh machine");
    let reinstalled = sandbox.run(&["install", "--approve"]);
    assert_eq!(reinstalled.code, 0, "{reinstalled:?}");
    assert_eq!(head(&sandbox, &sandbox.store().path("cc")), pinned);
    assert_eq!(pin_of(&sandbox, "cc"), "1.4.0");
}

#[test]
fn a_branch_or_commit_suffix_is_resolved_in_order() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    let first = head(&sandbox, &work);
    sandbox.git(&work, &["push", "--quiet", "origin", "HEAD:release/1.4"]);
    publish(&sandbox, &work, &declaring(Some("2.0.0"), ">=3.0.0", &[]));
    let branch = sandbox.run(&["add", "--approve", &format!("{url}@release/1.4")]);
    assert_eq!(branch.code, 0, "{branch:?}");
    assert_eq!(head(&sandbox, &sandbox.store().path("tools")), first);
    assert_eq!(pin_of(&sandbox, "tools"), "release/1.4");
    let commit = sandbox.run(&[
        "add",
        "--approve",
        "--name",
        "other",
        &format!("{url}@{}", &first[..12]),
    ]);
    assert_eq!(commit.code, 0, "{commit:?}");
    assert_eq!(head(&sandbox, &sandbox.store().path("other")), first);
}

#[test]
fn an_unknown_ref_publishes_nothing() {
    let sandbox = Sandbox::new();
    let (url, _) = remote(&sandbox, "tools", &compatible());
    let outcome = sandbox.run(&["add", "--approve", &format!("{url}@9.9.9")]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome
            .err
            .contains("the remote publishes no tag, branch or commit named 9.9.9"),
        "{outcome:?}"
    );
    assert!(!sandbox.store().contains("tools"));
}

#[test]
fn a_ref_containing_an_at_fails_against_the_source_it_tried() {
    let sandbox = Sandbox::new();
    let (url, _) = remote(&sandbox, "tools", &compatible());
    let outcome = sandbox.run(&["add", "--approve", &format!("{url}@we@ird")]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(outcome.err.contains(&format!("{url}@we")), "{outcome:?}");
    assert!(!sandbox.store().contains("tools"));
}

#[test]
fn a_directory_beats_a_version_suffix() {
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/tools@2",
        &[(MANIFEST, &manifest(&plugin("notes", ENTRY))), (ENTRY, "")],
    );
    let underived = sandbox.run(&["add", "--approve", "./tools@2"]);
    assert_eq!(underived.code, 1, "{underived:?}");
    assert_eq!(
        underived.err,
        "tx: cannot derive a safe marketplace name from ./tools@2; pass --name <name>\n"
    );
    let outcome = sandbox.run(&["add", "--approve", "--name", "tools-2", "./tools@2"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let real = fs::canonicalize(sandbox.path("work/tools@2")).expect("a real path");
    assert_eq!(
        fs::read_link(sandbox.store().path("tools-2")).expect("a reference"),
        real
    );
    let listing = sandbox.run(&["list"]);
    assert!(
        listing
            .out
            .starts_with(&format!("tools-2 live {} <none>\n", real.display())),
        "{listing:?}"
    );
}

#[test]
fn a_local_source_with_a_suffix_or_an_empty_suffix_is_rejected() {
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/tools",
        &[(MANIFEST, &manifest(&plugin("notes", ENTRY))), (ENTRY, "")],
    );
    let local = sandbox.run(&["add", "tools@2"]);
    assert_eq!(local.code, 1, "{local:?}");
    assert!(local.err.contains("cannot carry a version"), "{local:?}");
    let empty = sandbox.run(&["add", "fx/cc@"]);
    assert_eq!(empty.code, 1, "{empty:?}");
    assert!(empty.err.contains("the version suffix"), "{empty:?}");
}

#[test]
fn adding_installs_the_newest_compatible_version() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(
        &sandbox,
        "tools",
        &declaring(Some("1.4.0"), ">=3.0.0 <4.0.0", &[]),
    );
    let older = head(&sandbox, &work);
    let candidate = publish(
        &sandbox,
        &work,
        &declaring(Some("1.5.0"), ">=3.1.0 <4.0.0", &[]),
    );
    publish(
        &sandbox,
        &work,
        &declaring(
            Some("2.0.0"),
            "^4.0.0",
            &[
                ("1.5.0", &candidate, ">=3.1.0 <4.0.0"),
                ("1.4.0", &older, ">=3.0.0 <4.0.0"),
            ],
        ),
    );
    let outcome = sandbox.run(&["add", "--approve", &url]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome.out.starts_with(&format!(
            "Installed marketplace tools from {url}.\nInstalled version 1.5.0: 2.0.0 requires tx ^4.0.0, which tx {VERSION} does not satisfy.\n"
        )),
        "{outcome:?}"
    );
    assert_eq!(head(&sandbox, &sandbox.store().path("tools")), candidate);
    assert_eq!(pin_of(&sandbox, "tools"), "");
}

#[test]
fn nothing_compatible_publishes_nothing() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    let old = head(&sandbox, &work);
    publish(
        &sandbox,
        &work,
        &declaring(Some("2.0.0"), "^4.0.0", &[("1.0.0", &old, "^5.0.0")]),
    );
    let outcome = sandbox.run(&["add", "--approve", &url]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.contains(&format!(
            "no version of this marketplace supports tx {VERSION}: 2.0.0 requires tx ^4.0.0; add a specific version with <source>@<ref>"
        )),
        "{outcome:?}"
    );
    assert!(!sandbox.store().contains("tools"));
}

#[test]
fn a_tip_outside_its_range_is_judged_on_nothing_else() {
    let sandbox = Sandbox::new();
    let supported = declaring(Some("1.5.0"), ">=3.1.0 <4.0.0", &[]);
    let (url, work) = remote(&sandbox, "tools", &supported);
    let candidate = head(&sandbox, &work);
    let history = [("1.5.0", candidate.as_str(), ">=3.1.0 <4.0.0")];
    let tip = telepathic(&declaring(Some("2.0.0"), "^4.0.0", &history));
    publish(&sandbox, &work, &tip);
    for (name, arguments) in [
        ("reduced", &["add", "--approve"][..]),
        ("whole", &["add", "--approve", "--full"][..]),
    ] {
        let outcome = sandbox.run(&[arguments, &["--name", name, &url]].concat());
        assert_eq!(outcome.code, 0, "{outcome:?}");
        assert!(
            outcome.out.contains(&format!(
                "Installed version 1.5.0: 2.0.0 requires tx ^4.0.0, which tx {VERSION} does not satisfy.\n"
            )),
            "{outcome:?}"
        );
        assert_eq!(head(&sandbox, &sandbox.store().path(name)), candidate);
    }
    let tip = telepathic(&declaring(Some("2.1.0"), "^4.0.0", &[]));
    publish(&sandbox, &work, &tip);
    let outcome = sandbox.run(&["add", "--approve", &url]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.contains(&format!(
            "no version of this marketplace supports tx {VERSION}: 2.1.0 requires tx ^4.0.0; add a specific version with <source>@<ref>"
        )),
        "{outcome:?}"
    );
    assert!(!sandbox.store().contains("tools"));
}

#[test]
fn a_tip_that_does_not_exclude_this_tx_is_validated_in_full() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    let older = head(&sandbox, &work);
    let history = format!(r#""versions": [{{"version": "1.0.0", "ref": "{older}", "tx": "*"}}]"#);
    let unknown = "plugins[0].capabilities.telepathy: is not a capability this tx knows";
    let cases = [
        (format!(r#""tx": ">=3.0.0", {history}"#), unknown),
        (history.clone(), unknown),
        (
            format!(r#""tx": "^4.0.0 garbage", {history}"#),
            "tx: must be a version range",
        ),
        (
            r#""tx": "^4.0.0", "versions": {}"#.to_owned(),
            "versions: must be an array",
        ),
        (
            format!(r#""version": "v2.0.0", "tx": "^4.0.0", {history}"#),
            "version: must be a semantic version without a `v` prefix",
        ),
    ];
    for (fields, expected) in cases {
        let plugins = plugin("notes", ENTRY);
        let tip = telepathic(&format!(r#"{{{fields}, "plugins": [{plugins}]}}"#));
        publish(&sandbox, &work, &tip);
        let outcome = sandbox.run(&["add", "--approve", &url]);
        assert_eq!(
            (outcome.code, outcome.err),
            (1, format!("tx: invalid manifest {MANIFEST}: {expected}\n")),
            "{fields}"
        );
        assert!(!sandbox.store().contains("tools"), "{fields}");
    }
}

#[test]
fn a_candidate_is_validated_in_full_before_it_is_installed() {
    let sandbox = Sandbox::new();
    let supported = declaring(Some("1.5.0"), ">=3.1.0 <4.0.0", &[]);
    let (url, work) = remote(&sandbox, "tools", &telepathic(&supported));
    let unknown = head(&sandbox, &work);
    fs::remove_file(work.join(ENTRY)).expect("an entry to remove");
    let incomplete = publish(&sandbox, &work, &supported);
    for (candidate, expected) in [
        (
            &unknown,
            "versions names 1.5.0 as supporting tx >=3.1.0 <4.0.0, but the manifest of its commit is invalid: invalid manifest .tx/config.json: plugins[0].capabilities.telepathy: is not a capability this tx knows",
        ),
        (
            &incomplete,
            "plugins[0].entry \"plugins/notes/index.ts\": does not resolve to a file",
        ),
    ] {
        let history = [("1.5.0", candidate.as_str(), ">=3.1.0 <4.0.0")];
        let tip = declaring(Some("2.0.0"), "^4.0.0", &history);
        sandbox.commit(&work, &[(MANIFEST, &telepathic(&tip)), (ENTRY, "")]);
        let outcome = sandbox.run(&["add", "--approve", &url]);
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert!(outcome.err.contains(expected), "{outcome:?}");
        assert!(!sandbox.store().contains("tools"));
    }
}

#[test]
fn an_unversioned_tip_is_named_by_its_label() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    let tip = publish(&sandbox, &work, &declaring(None, "^4.0.0", &[]));
    let outcome = sandbox.run(&["add", "--approve", &url]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.contains(&format!(
            "no version of this marketplace supports tx {VERSION}: {} requires tx ^4.0.0;",
            &tip[..7]
        )),
        "{outcome:?}"
    );
}

#[test]
fn a_history_claim_the_commit_contradicts_is_not_installed() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(
        &sandbox,
        "tools",
        &declaring(Some("1.4.0"), ">=3.0.0 <4.0.0", &[]),
    );
    let fallback = head(&sandbox, &work);
    let claimed = publish(&sandbox, &work, &declaring(Some("1.5.0"), "^4.0.0", &[]));
    publish(
        &sandbox,
        &work,
        &declaring(
            Some("2.0.0"),
            "^4.0.0",
            &[
                ("1.5.0", &claimed, ">=3.1.0 <4.0.0"),
                ("1.4.0", &fallback, ">=3.0.0 <4.0.0"),
            ],
        ),
    );
    let outcome = sandbox.run(&["add", "--approve", &url]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.contains(
            "versions names 1.5.0 as supporting tx >=3.1.0 <4.0.0, but its commit declares tx ^4.0.0"
        ),
        "{outcome:?}"
    );
    assert!(!sandbox.store().contains("tools"));
}

#[test]
fn pinning_records_a_published_ref_and_rejects_others() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    tag(&sandbox, &work, "v1.4.0");
    let tagged = head(&sandbox, &work);
    assert_eq!(sandbox.run(&["add", "--approve", &url]).code, 0);
    publish(&sandbox, &work, &declaring(Some("2.0.0"), "^4.0.0", &[]));
    tag(&sandbox, &work, "v2.0.0");
    let label = &tagged[..7];
    let pinned = sandbox.run(&["pin", "tools", "1.4.0"]);
    assert_eq!(pinned.code, 0, "{pinned:?}");
    assert!(
        pinned
            .out
            .starts_with("Pinned marketplace tools to 1.4.0 (v1.4.0)"),
        "{pinned:?} {label}"
    );
    assert_eq!(pinned.err, "");
    assert_eq!(head(&sandbox, &sandbox.store().path("tools")), tagged);
    assert_eq!(pin_of(&sandbox, "tools"), "1.4.0");
    let rejected = sandbox.run(&["pin", "tools", "nosuch"]);
    assert_eq!(rejected.code, 1, "{rejected:?}");
    assert_eq!(
        rejected.err,
        "tx: the remote of marketplace tools publishes no tag, branch or commit named nosuch; its pin was left as it is\n"
    );
    assert_eq!(pin_of(&sandbox, "tools"), "1.4.0");
    let warned = sandbox.run(&["pin", "tools", "v2.0.0"]);
    assert_eq!(warned.code, 0, "{warned:?}");
    assert_eq!(
        warned.err,
        format!(
            "tx: warning: marketplace tools at v2.0.0 requires tx ^4.0.0, but this is tx {VERSION}; its plugins will be refused under this tx\n"
        )
    );
    assert_eq!(pin_of(&sandbox, "tools"), "v2.0.0");
    let unpinned = sandbox.run(&["unpin", "tools"]);
    assert_eq!(
        unpinned.out,
        "Unpinned marketplace tools; `tx update` tracks its remote's default branch again.\n"
    );
    assert_eq!(pin_of(&sandbox, "tools"), "");
    let again = sandbox.run(&["unpin", "tools"]);
    assert_eq!(
        (again.code, again.out.as_str()),
        (0, "Marketplace tools is not pinned.\n")
    );
}

#[test]
fn pinning_without_a_readable_manifest_does_not_warn() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    assert_eq!(sandbox.run(&["add", "--approve", &url]).code, 0);
    sandbox.git(&work, &["rm", "--quiet", MANIFEST]);
    sandbox.commit(&work, &[]);
    let pinned = sandbox.run(&["pin", "tools", "main"]);
    assert_eq!((pinned.code, pinned.err.as_str()), (0, ""), "{pinned:?}");
}

#[test]
fn pinning_refuses_what_has_no_version() {
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/local",
        &[(MANIFEST, &manifest(&plugin("notes", ENTRY))), (ENTRY, "")],
    );
    assert_eq!(sandbox.run(&["add", "--approve", "local"]).code, 0);
    fs::create_dir_all(sandbox.store().path("plain")).expect("a plain directory");
    let cases: [(&[&str], &str); 6] = [
        (
            &["pin", "local", "v1"],
            "tx: marketplace local references a local directory, which is live; there is no version to pin it to\n",
        ),
        (
            &["unpin", "local"],
            "tx: marketplace local references a local directory, which is live; there is no version to pin it to\n",
        ),
        (
            &["pin", "plain", "v1"],
            "tx: marketplace plain is neither a Git checkout nor a reference to a directory\n",
        ),
        (
            &["pin", "missing", "v1"],
            "tx: marketplace missing is not installed\n",
        ),
        (
            &["pin", "local", ""],
            "tx: the ref to pin to must not be empty\n",
        ),
        (
            &["unpin", "missing"],
            "tx: marketplace missing is not installed\n",
        ),
    ];
    for (arguments, expected) in cases {
        let outcome = sandbox.run(arguments);
        assert_eq!(
            (outcome.code, outcome.err.as_str()),
            (1, expected),
            "{arguments:?}"
        );
    }
    for arguments in [&["pin", "local"][..], &["unpin"][..]] {
        let outcome = sandbox.run(arguments);
        assert_eq!(outcome.code, 1, "{arguments:?}");
        assert!(outcome.err.starts_with("usage:"), "{outcome:?}");
    }
}

#[test]
fn pinning_reports_a_failed_fetch_and_keeps_the_pin() {
    let sandbox = Sandbox::new();
    let (url, _) = remote(&sandbox, "tools", &compatible());
    assert_eq!(
        sandbox
            .run(&["add", "--approve", &format!("{url}@main")])
            .code,
        0
    );
    let git = Scripted::new(vec![(vec!["fetch"], Response::Fail("unreachable"))]);
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["pin", "tools", "v1"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome
            .err
            .starts_with("tx: cannot fetch the remote of marketplace tools: "),
        "{outcome:?}"
    );
    assert!(
        outcome.err.ends_with("; its pin was left as it is\n"),
        "{outcome:?}"
    );
    assert_eq!(pin_of(&sandbox, "tools"), "main");
}

#[test]
fn pinning_reports_an_unreadable_store() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.path("data/tx")).expect("a data directory");
    fs::write(sandbox.store().marketplaces(), "not a directory").expect("a file in the way");
    for arguments in [&["pin", "tools", "v1"][..], &["unpin", "tools"][..]] {
        let outcome = sandbox.run(arguments);
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert!(outcome.err.starts_with("tx: cannot read "), "{outcome:?}");
    }
}

#[test]
fn listing_shows_the_declared_version() {
    let sandbox = Sandbox::new();
    let (declared, _) = remote(
        &sandbox,
        "declared",
        &declaring(Some("1.5.0"), ">=3.0.0", &[]),
    );
    let (plain, _) = remote(&sandbox, "plain", &manifest(&plugin("other", ENTRY)));
    assert_eq!(sandbox.run(&["add", "--approve", &declared]).code, 0);
    assert_eq!(sandbox.run(&["add", "--approve", &plain]).code, 0);
    let git = Scripted::new(vec![]);
    let listing = sandbox.run_with(&git, sandbox.environment(), &["list"]);
    assert_eq!(listing.code, 0, "{listing:?}");
    let lines: Vec<&str> = listing
        .out
        .lines()
        .filter(|line| !line.starts_with(' '))
        .collect();
    assert_eq!(
        lines,
        vec![
            format!("declared {} {declared} 1.5.0", sandbox.label("declared")),
            format!("plain {} {plain} <none>", sandbox.label("plain")),
        ]
    );
    let remote: Vec<Vec<String>> = ["fetch", "ls-remote", "clone"]
        .iter()
        .flat_map(|command| git.calls_to(&[command]))
        .map(|(arguments, _)| arguments)
        .collect();
    assert_eq!(remote, Vec::<Vec<String>>::new());
}

fn unreachable_commit(sandbox: &Sandbox, name: &str, work: &Path) -> String {
    let bare = sandbox.path(&format!("remotes/{name}.git"));
    sandbox.git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    sandbox.git(work, &["checkout", "--quiet", "-b", "hidden"]);
    let hidden = publish_on(sandbox, work, &declaring(Some("1.9.0"), ">=3.0.0", &[]));
    sandbox.git(work, &["push", "--quiet", "origin", "--delete", "hidden"]);
    sandbox.git(work, &["checkout", "--quiet", "main"]);
    hidden
}

fn publish_on(sandbox: &Sandbox, work: &Path, manifest: &str) -> String {
    fs::write(work.join(MANIFEST), manifest).expect("a manifest");
    sandbox.git(work, &["commit", "--quiet", "-am", "hidden"]);
    sandbox.git(work, &["push", "--quiet", "origin", "HEAD:hidden"]);
    head(sandbox, work)
}

#[test]
fn a_commit_served_only_by_its_id_is_fetched_before_it_is_rejected() {
    let sandbox = Sandbox::new();
    let (url, work) = remote(&sandbox, "tools", &compatible());
    let hidden = unreachable_commit(&sandbox, "tools", &work);
    let added = sandbox.run(&["add", "--approve", "--full", &format!("{url}@{hidden}")]);
    assert_eq!(added.code, 0, "{added:?}");
    assert_eq!(head(&sandbox, &sandbox.store().path("tools")), hidden);
    assert_eq!(pin_of(&sandbox, "tools"), hidden);
    let (other_url, other_work) = remote(&sandbox, "other", &compatible());
    let other_hidden = unreachable_commit(&sandbox, "other", &other_work);
    assert_eq!(
        sandbox
            .run(&["add", "--approve", "--full", &other_url])
            .code,
        0
    );
    let pinned = sandbox.run(&["pin", "other", &other_hidden]);
    assert_eq!(pinned.code, 0, "{pinned:?}");
    assert_eq!(pin_of(&sandbox, "other"), other_hidden);
    for unserved in [
        "0".repeat(40),
        "deadbeef".to_owned(),
        "-deadbeef".to_owned(),
    ] {
        let rejected = sandbox.run(&["pin", "other", &unserved]);
        assert_eq!(
            (rejected.code, rejected.err),
            (
                1,
                format!(
                    "tx: the remote of marketplace other publishes no tag, branch or commit named {unserved}; its pin was left as it is\n"
                )
            )
        );
    }
    assert_eq!(pin_of(&sandbox, "other"), other_hidden);
}
