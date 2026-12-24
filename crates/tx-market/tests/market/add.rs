use std::{
    cell::RefCell,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    rc::Rc,
};

use serde_json::json;
use tx_market::{git::SystemGit, manifest::MANIFEST, retrieve::Retrieval};

use crate::support::{Response, Sandbox, Scripted, manifest, plugin};

fn notes() -> String {
    manifest(&plugin("notes", "plugins/notes/index.ts"))
}

fn marketplace_files(manifest: &str) -> Vec<(&'static str, String)> {
    vec![
        (MANIFEST, manifest.to_owned()),
        ("plugins/notes/index.ts", "export {};".to_owned()),
        ("plugins/notes/helper.ts", "export {};".to_owned()),
        ("assets/big.bin", "large".to_owned()),
        ("README.md", "readme".to_owned()),
    ]
}

fn files<'a>(owned: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    owned
        .iter()
        .map(|(path, contents)| (*path, contents.as_str()))
        .collect()
}

fn remote(sandbox: &Sandbox, name: &str) -> String {
    let owned = marketplace_files(&notes());
    Sandbox::url(&sandbox.repository(name, &files(&owned)))
}

fn staging_left(sandbox: &Sandbox) -> Vec<String> {
    fs::read_dir(sandbox.store().marketplaces()).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect()
    })
}

#[test]
fn a_local_source_is_referenced_by_its_real_path() {
    let sandbox = Sandbox::new();
    let owned = marketplace_files(&notes());
    let author = sandbox.directory("authors/tools.git", &files(&owned));
    symlink(&author, sandbox.path("work/link")).expect("a link to the author's tree");
    let outcome = sandbox.run(&["add", "link/"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let real = fs::canonicalize(&author).expect("a real path");
    assert_eq!(
        outcome.out,
        format!("Installed marketplace tools.git from {}.\n", real.display())
    );
    let store = sandbox.store();
    assert_eq!(
        fs::read_link(store.path("tools.git")).expect("a reference"),
        real
    );
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [{"source": real.display().to_string(), "name": "tools.git"}]})
    );
    fs::write(
        author.join(MANIFEST),
        manifest(
            r#"{"name": "notes", "entry": "plugins/notes/index.ts", "description": "Edited"}"#,
        ),
    )
    .expect("an uncommitted edit");
    let listing = sandbox.run(&["list"]);
    assert!(listing.out.contains("  notes - Edited"), "{listing:?}");
}

#[test]
fn a_rejected_local_source_publishes_nothing_and_keeps_the_tree() {
    let sandbox = Sandbox::new();
    let author = sandbox.directory("work/tools", &[(MANIFEST, "{")]);
    let outcome = sandbox.run(&["add", "tools"]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .starts_with("tx: invalid manifest .tx/config.json: not valid JSON"),
        "{outcome:?}"
    );
    assert!(!sandbox.store().contains("tools"));
    assert_eq!(
        fs::read_to_string(author.join(MANIFEST)).expect("the manifest"),
        "{"
    );
    assert!(!sandbox.path("data/tx/config.json").exists());
}

#[test]
fn local_names_follow_the_resolved_directory() {
    let sandbox = Sandbox::new();
    let owned = marketplace_files(&notes());
    let tree = files(&owned);
    sandbox.directory("work/current", &tree);
    let outcome = sandbox.run_in(
        &SystemGit,
        sandbox.environment(),
        "work/current",
        &["add", "."],
    );
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.store().contains("current"));
    sandbox.directory("work/bad name", &tree);
    let outcome = sandbox.run(&["add", "bad name"]);
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.contains("pass --name <name>"), "{outcome:?}");
    let outcome = sandbox.run(&["add", "bad name", "--name", "good"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let outcome = sandbox.run(&["add", "bad name", "--name", "bad/name"]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.err.contains("is not a marketplace name"),
        "{outcome:?}"
    );
    let outcome = sandbox.run(&["add", "current", "--name", "good"]);
    assert_eq!(outcome.err, "tx: marketplace good is already installed\n");
}

#[test]
fn a_git_source_installs_with_a_reduced_retrieval() {
    let sandbox = Sandbox::new();
    let source = remote(&sandbox, "tools");
    let outcome = sandbox.run(&["add", &source]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        format!("Installed marketplace tools from {source}.\n")
    );
    let checkout = sandbox.store().path("tools");
    assert!(checkout.join(MANIFEST).is_file());
    assert!(checkout.join("plugins/notes/helper.ts").is_file());
    assert!(checkout.join("README.md").is_file());
    assert!(!checkout.join("assets").exists());
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [{"source": source, "name": "tools"}]})
    );
    let listing = sandbox.run(&["list"]);
    assert_eq!(
        listing.out,
        format!(
            "tools {} {source} <none>\n  notes\n",
            sandbox.label("tools")
        )
    );
    assert_eq!(staging_left(&sandbox), Vec::<String>::new());
    let again = sandbox.run(&["add", &source]);
    assert_eq!(again.err, "tx: marketplace tools is already installed\n");
}

#[test]
fn full_retrieval_is_available_on_request() {
    let sandbox = Sandbox::new();
    let source = remote(&sandbox, "tools");
    let outcome = sandbox.run(&["add", "--full", &source]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.store().path("tools/assets/big.bin").is_file());
}

#[test]
fn a_remote_without_filtering_still_installs() {
    let sandbox = Sandbox::new();
    let owned = marketplace_files(&notes());
    let bare = sandbox.repository("plain", &files(&owned));
    sandbox.git(&bare, &["config", "uploadpack.allowFilter", "false"]);
    let outcome = sandbox.run(&["add", &Sandbox::url(&bare)]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        sandbox
            .store()
            .path("plain/plugins/notes/index.ts")
            .is_file()
    );
}

#[test]
fn an_old_git_clones_the_complete_tree() {
    let sandbox = Sandbox::new();
    let source = remote(&sandbox, "tools");
    let git = Scripted::new(vec![(
        vec!["version"],
        Response::Print("git version 2.20.0\n"),
    )]);
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &source]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.store().path("tools/assets/big.bin").is_file());
    let clones = git.calls_to(&["clone"]);
    assert_eq!(clones.len(), 1);
    assert!(
        !clones[0]
            .0
            .iter()
            .any(|argument| argument.starts_with("--filter"))
    );
}

#[test]
fn a_failing_reduction_falls_back_to_a_complete_clone() {
    for failing in [
        vec!["sparse-checkout", "set"],
        vec!["sparse-checkout", "add"],
    ] {
        let sandbox = Sandbox::new();
        let source = remote(&sandbox, "tools");
        let git = Scripted::new(vec![(failing.clone(), Response::Fail("unsupported"))]);
        let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &source]);
        assert_eq!(outcome.code, 0, "{failing:?}: {outcome:?}");
        assert!(sandbox.store().path("tools/assets/big.bin").is_file());
        assert_eq!(git.calls_to(&["clone"]).len(), 2);
    }
}

#[test]
fn an_ambiguous_absence_retries_against_the_complete_tree() {
    let sandbox = Sandbox::new();
    let bare = sandbox.repository(
        "linked",
        &[
            (MANIFEST, &notes()),
            ("library/notes.ts", "export {};"),
            ("plugins/.keep", ""),
        ],
    );
    let author = sandbox.path("authors/linked");
    fs::create_dir_all(author.join("plugins/notes")).expect("a plugin directory");
    symlink(
        "../../library/notes.ts",
        author.join("plugins/notes/index.ts"),
    )
    .expect("a linked entry");
    sandbox.commit(&author, &[]);
    let git = Scripted::new(Vec::new());
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &Sandbox::url(&bare)]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(sandbox.store().path("linked/library/notes.ts").is_file());
    assert_eq!(git.calls_to(&["sparse-checkout", "disable"]).len(), 1);
}

#[test]
fn a_linked_manifest_directory_is_retrieved_before_it_is_judged() {
    let sandbox = Sandbox::new();
    let bare = sandbox.repository(
        "meta",
        &[
            ("meta/config.json", &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    let author = sandbox.path("authors/meta");
    symlink("meta", author.join(".tx")).expect("a linked manifest directory");
    sandbox.commit(&author, &[]);
    let outcome = sandbox.run(&["add", &Sandbox::url(&bare)]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let failing = Scripted::new(vec![(vec!["ls-tree"], Response::Fail("broken"))]);
    let fallback = sandbox.run_with(
        &failing,
        sandbox.environment(),
        &["add", &Sandbox::url(&bare), "--name", "again"],
    );
    assert_eq!(fallback.code, 0, "{fallback:?}");
    assert_eq!(failing.calls_to(&["clone"]).len(), 2);
}

#[test]
fn a_failing_completion_falls_back_to_a_complete_clone() {
    let sandbox = Sandbox::new();
    let owned = marketplace_files(&manifest(&plugin("notes", "assets/missing.ts")));
    let bare = sandbox.repository("broken", &files(&owned));
    let git = Scripted::new(vec![(
        vec!["sparse-checkout", "disable"],
        Response::Fail("offline"),
    )]);
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &Sandbox::url(&bare)]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .contains("plugins[0].entry \"assets/missing.ts\": does not resolve to a file"),
        "{outcome:?}"
    );
    assert_eq!(git.calls_to(&["clone"]).len(), 2);
    assert_eq!(staging_left(&sandbox), Vec::<String>::new());
}

#[test]
fn a_genuine_manifest_error_is_reported_without_retrieving_more() {
    for (contents, expected) in [
        (Some("{"), "not valid JSON"),
        (None, "no manifest at .tx/config.json"),
    ] {
        let sandbox = Sandbox::new();
        let mut tree = vec![("plugins/notes/index.ts", "")];
        if let Some(contents) = contents {
            tree.push((MANIFEST, contents));
        }
        let bare = sandbox.repository("broken", &tree);
        let git = Scripted::new(Vec::new());
        let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &Sandbox::url(&bare)]);
        assert_eq!(outcome.code, 1);
        assert!(outcome.err.contains(expected), "{outcome:?}");
        assert_eq!(git.calls_to(&["sparse-checkout", "disable"]).len(), 0);
        assert_eq!(git.calls_to(&["clone"]).len(), 1);
        assert!(!sandbox.store().contains("broken"));
        assert_eq!(staging_left(&sandbox), Vec::<String>::new());
    }
}

#[test]
fn a_source_that_is_not_http_is_attempted_once() {
    let sandbox = Sandbox::new();
    let git = Scripted::new(Vec::new());
    let source = Sandbox::url(&sandbox.path("remotes/missing.git"));
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &source]);
    assert_eq!(outcome.code, 1);
    let clones = git.calls_to(&["clone"]);
    assert_eq!(clones.len(), 2);
    assert!(clones[0].0.iter().any(|argument| argument == "--sparse"));
    assert!(!clones[1].0.iter().any(|argument| argument == "--sparse"));
    assert!(
        clones
            .iter()
            .all(|(arguments, _)| arguments.contains(&source))
    );
    assert!(outcome.err.starts_with("tx: fatal: "), "{outcome:?}");
    assert!(!outcome.err.contains("SSH retry"));
}

fn rewrite(sandbox: &Sandbox, rules: &[(&str, String)]) -> tx_market::git::Environment {
    let mut environment = sandbox
        .environment()
        .with("GIT_CONFIG_COUNT", rules.len().to_string());
    for (index, (prefix, base)) in rules.iter().enumerate() {
        environment = environment
            .with(
                format!("GIT_CONFIG_KEY_{index}"),
                format!("url.{base}.insteadOf"),
            )
            .with(format!("GIT_CONFIG_VALUE_{index}"), *prefix);
    }
    environment
}

#[test]
fn a_failed_https_clone_is_retried_over_ssh() {
    let sandbox = Sandbox::new();
    remote(&sandbox, "owner/tools");
    let environment = rewrite(
        &sandbox,
        &[
            (
                "https://example.invalid/",
                Sandbox::url(&sandbox.path("nowhere")) + "/",
            ),
            (
                "git@example.invalid:",
                Sandbox::url(&sandbox.path("remotes")) + "/",
            ),
        ],
    );
    let git = Scripted::new(Vec::new());
    let outcome = sandbox.run_with(
        &git,
        environment,
        &["add", "https://example.invalid/owner/tools.git"],
    );
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let clones = git.calls_to(&["clone"]);
    assert_eq!(clones.len(), 3);
    assert!(
        clones[1]
            .0
            .iter()
            .any(|argument| argument.starts_with("https://"))
    );
    assert!(!clones[1].0.iter().any(|argument| argument == "--sparse"));
    for (_, environment) in &clones {
        assert_eq!(
            environment
                .get("GIT_TERMINAL_PROMPT")
                .and_then(|value| value.to_str()),
            Some("0")
        );
        assert_eq!(
            environment
                .get("GIT_SSH_COMMAND")
                .and_then(|value| value.to_str()),
            Some("ssh -o BatchMode=yes")
        );
    }
    let listing = sandbox.run(&["list"]);
    assert_eq!(
        listing.out,
        format!(
            "tools {} git@example.invalid:owner/tools.git <none>\n  notes\n",
            sandbox.label("tools")
        )
    );
    assert!(
        git.calls_to(&["config", "--get"])
            .iter()
            .all(|(_, environment)| environment.get("GIT_TERMINAL_PROMPT").is_none())
    );
}

#[test]
fn both_failed_attempts_are_reported_without_credentials() {
    let sandbox = Sandbox::new();
    let secret = "https://placeholder-user:placeholder-secret@example.invalid/";
    let environment = rewrite(
        &sandbox,
        &[
            (
                secret,
                Sandbox::url(&sandbox.path("nowhere/placeholder-user:placeholder-secret@first"))
                    + "/",
            ),
            (
                "git@example.invalid:",
                Sandbox::url(&sandbox.path("nowhere/placeholder-user@second")) + "/",
            ),
        ],
    );
    let source = format!("{secret}owner/tools.git");
    let outcome = sandbox.run_with(&SystemGit, environment.clone(), &["add", &source]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .starts_with("tx: cloning https://example.invalid/owner/tools.git failed: "),
        "{outcome:?}"
    );
    assert!(
        outcome
            .err
            .contains("; the SSH retry git@example.invalid:owner/tools.git failed too: ")
    );
    assert!(outcome.err.contains("first"), "{outcome:?}");
    assert!(outcome.err.contains("second"), "{outcome:?}");
    assert!(!outcome.err.contains("placeholder-secret"));
    assert!(!outcome.err.contains("placeholder-user"));
    assert_eq!(staging_left(&sandbox), Vec::<String>::new());
    assert!(!sandbox.store().contains("tools"));
    let store = sandbox.store();
    let retrieval = Retrieval {
        git: &SystemGit,
        store: &store,
        directory: &sandbox.path("work"),
        environment: &environment,
        full: true,
        reference: None,
        running: crate::support::VERSION,
    };
    let failure = retrieval.retrieve(&source).expect_err("both attempts fail");
    assert_eq!(failure.causes.len(), 2);
    assert!(
        failure
            .causes
            .iter()
            .all(|cause| !cause.contains("placeholder"))
    );
}

#[test]
fn a_recorded_source_never_carries_a_credential() {
    let sandbox = Sandbox::new();
    remote(&sandbox, "owner/tools");
    let secret = "https://placeholder-user:placeholder-secret@example.invalid/";
    let environment = rewrite(
        &sandbox,
        &[(secret, Sandbox::url(&sandbox.path("remotes")) + "/")],
    );
    let outcome = sandbox.run_with(
        &SystemGit,
        environment,
        &["add", &format!("{secret}owner/tools.git")],
    );
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(!outcome.out.contains("placeholder"));
    assert_eq!(
        sandbox.document(),
        json!({"marketplace": [{"source": "https://example.invalid/owner/tools.git", "name": "tools"}]})
    );
    let listing = sandbox.run(&["list"]);
    assert_eq!(
        listing.out,
        format!(
            "tools {} https://example.invalid/owner/tools.git <none>\n  notes\n",
            sandbox.label("tools")
        )
    );
}

#[test]
fn a_write_back_failure_does_not_undo_the_installation() {
    let sandbox = Sandbox::new();
    let owned = marketplace_files(&notes());
    sandbox.directory("work/tools", &files(&owned));
    sandbox.write("data/tx/config.json", "corrupt");
    let outcome = sandbox.run(&["add", "tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.starts_with("Installed marketplace tools"));
    assert!(outcome.err.contains(
        "warning: marketplace tools is installed, but the configured list was not updated"
    ));
    assert!(sandbox.store().contains("tools"));
}

#[test]
fn an_unusable_store_fails_the_addition() {
    let sandbox = Sandbox::new();
    let owned = marketplace_files(&notes());
    sandbox.directory("work/tools", &files(&owned));
    sandbox.write("data/tx/marketplaces", "a file where the directory belongs");
    let local = sandbox.run(&["add", "tools"]);
    assert_eq!(local.code, 1);
    assert!(local.err.contains("cannot create"), "{local:?}");
    let cloned = sandbox.run(&["add", &remote(&sandbox, "other")]);
    assert_eq!(cloned.code, 1);
    assert!(
        cloned.err.contains("cannot create a staging directory"),
        "{cloned:?}"
    );
}

#[test]
fn withheld_plugins_and_conflicts_are_reported_on_addition() {
    let sandbox = Sandbox::new();
    let declaring = manifest(&format!(
        r#"{},{{"name": "github", "entry": "plugins/notes/index.ts", "capabilities": {{"storage": true}}}}"#,
        plugin("notes", "plugins/notes/index.ts")
    ));
    let owned = marketplace_files(&declaring);
    sandbox.directory("work/beta", &files(&owned));
    let first = sandbox.run(&["add", "beta"]);
    assert!(
        first.out.contains("Withheld until approved: github."),
        "{first:?}"
    );
    assert!(
        first.out.contains("tx marketplace remove beta"),
        "{first:?}"
    );
    let owned = marketplace_files(&notes());
    sandbox.directory("work/alpha", &files(&owned));
    sandbox.directory("work/gamma", &files(&owned));
    let second = sandbox.run(&["add", "alpha"]);
    assert!(
        second
            .out
            .contains("Plugin notes of marketplace beta is hidden by marketplace alpha's."),
        "{second:?}"
    );
    let third = sandbox.run(&["add", "gamma"]);
    assert!(
        third
            .out
            .contains("Plugin notes of marketplace gamma is hidden by marketplace alpha's."),
        "{third:?}"
    );
    assert!(!third.out.contains("beta"), "{third:?}");
}

#[test]
fn an_incompatible_marketplace_is_installed_with_a_warning() {
    let sandbox = Sandbox::new();
    let incompatible = format!(
        r#"{{"tx": "^4.0.0", "plugins": [{}]}}"#,
        plugin("notes", "plugins/notes/index.ts")
    );
    let owned = marketplace_files(&incompatible);
    sandbox.directory("work/tools", &files(&owned));
    let outcome = sandbox.run(&["add", "tools"]);
    assert_eq!(outcome.code, 0);
    assert_eq!(
        outcome.err,
        "tx: warning: its plugins will be refused: marketplace tools requires tx ^4.0.0, but this is tx 3.2.0; set TX_IGNORE_COMPATIBILITY=1 to load it anyway\n"
    );
    let bare = sandbox.repository("cloned", &files(&owned));
    let cloned = sandbox.run(&["add", &format!("{}@main", Sandbox::url(&bare))]);
    assert_eq!(cloned.code, 0, "{cloned:?}");
    assert!(cloned.err.contains("`tx update`"), "{cloned:?}");
    assert!(
        cloned.err.contains("`tx marketplace pin cloned <ref>`"),
        "{cloned:?}"
    );
}

#[test]
fn addition_needs_one_source() {
    let sandbox = Sandbox::new();
    for arguments in [
        vec!["add"],
        vec!["add", "a", "b"],
        vec!["add", "a", "--name"],
        vec!["add", "a", "--unknown"],
    ] {
        let outcome = sandbox.run(&arguments);
        assert_eq!(outcome.code, 1, "{arguments:?}");
        assert!(
            outcome.err.starts_with("usage: tx marketplace"),
            "{arguments:?}"
        );
    }
    let outcome = sandbox.run(&["add", ""]);
    assert_eq!(
        outcome.err,
        "tx: the marketplace source must not be empty\n"
    );
    let outcome = sandbox.run(&["add", "https://example.invalid/"]);
    assert!(
        outcome
            .err
            .contains("cannot derive a safe marketplace name from https://example.invalid/"),
        "{outcome:?}"
    );
}

#[test]
fn a_linked_manifest_outside_the_reduced_tree_is_retrieved_completely() {
    let sandbox = Sandbox::new();
    let bare = sandbox.repository(
        "linked",
        &[
            ("meta/config.json", &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    let author = sandbox.path("authors/linked");
    fs::create_dir_all(author.join(".tx")).expect("a manifest directory");
    symlink("../meta/config.json", author.join(MANIFEST)).expect("a linked manifest");
    sandbox.commit(&author, &[]);
    let git = Scripted::new(Vec::new());
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &Sandbox::url(&bare)]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(git.calls_to(&["sparse-checkout", "disable"]).len(), 1);
    assert_eq!(git.calls_to(&["clone"]).len(), 1);
}

#[test]
fn a_linked_manifest_directory_found_in_the_tree_is_retrieved_completely() {
    let sandbox = Sandbox::new();
    let bare = sandbox.repository(
        "meta",
        &[
            ("meta/config.json", &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    let author = sandbox.path("authors/meta");
    symlink("meta", author.join(".tx")).expect("a linked manifest directory");
    sandbox.commit(&author, &[]);
    let lenient = Scripted::new(vec![(vec!["sparse-checkout", "set"], Response::Print(""))]);
    let outcome = sandbox.run_with(
        &lenient,
        sandbox.environment(),
        &["add", &Sandbox::url(&bare)],
    );
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(lenient.calls_to(&["sparse-checkout", "disable"]).len(), 1);
    assert_eq!(lenient.calls_to(&["clone"]).len(), 1);
    let unlisted = Scripted::new(vec![
        (vec!["sparse-checkout", "set"], Response::Print("")),
        (vec!["ls-tree"], Response::Fail("broken")),
    ]);
    let fallback = sandbox.run_with(
        &unlisted,
        sandbox.environment(),
        &["add", &Sandbox::url(&bare), "--name", "again"],
    );
    assert_eq!(fallback.code, 0, "{fallback:?}");
    assert_eq!(unlisted.calls_to(&["clone"]).len(), 2);
}

#[test]
fn a_rejected_reduced_clone_falls_back_to_a_complete_clone() {
    let sandbox = Sandbox::new();
    let source = remote(&sandbox, "tools");
    let git = Scripted::new(vec![(
        vec!["clone", "--quiet", "--filter=blob:none"],
        Response::Fail("fatal: filtering not recognized by server"),
    )]);
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["add", &source]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(git.calls_to(&["clone"]).len(), 2);
    assert!(sandbox.store().path("tools/assets/big.bin").is_file());
    assert_eq!(staging_left(&sandbox), Vec::<String>::new());
}

const HTTPS: &str = "https://example.invalid/owner/tools.git";

fn clone_targets(git: &Scripted) -> Vec<String> {
    git.calls_to(&["clone"])
        .into_iter()
        .filter_map(|(arguments, _)| arguments.last().cloned())
        .collect()
}

fn retried(sandbox: &Sandbox, ssh_succeeds: bool) -> tx_market::git::Environment {
    let ssh = if ssh_succeeds {
        "remotes"
    } else {
        "nowhere-either"
    };
    rewrite(
        sandbox,
        &[
            (
                "https://example.invalid/",
                Sandbox::url(&sandbox.path("nowhere")) + "/",
            ),
            (
                "git@example.invalid:",
                Sandbox::url(&sandbox.path(ssh)) + "/",
            ),
        ],
    )
}

fn litter(directory: &Path) {
    let locked = directory.join("locked");
    fs::create_dir_all(&locked).expect("a partial checkout");
    fs::write(locked.join("file"), "").expect("a file in it");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("read-only");
}

fn unlock(sandbox: &Sandbox) -> usize {
    let left = staging_left(sandbox);
    for name in &left {
        let locked = sandbox.store().marketplaces().join(name).join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("writable");
    }
    left.len()
}

#[test]
fn each_attempt_stages_into_its_own_fresh_directory() {
    let sandbox = Sandbox::new();
    remote(&sandbox, "owner/tools");
    let fresh = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&fresh);
    let git = Scripted::new(vec![(
        vec!["clone"],
        Response::Hook(Box::new(move |_, arguments| {
            let target = Path::new(arguments.last().expect("a target"));
            let empty = fs::read_dir(target).is_ok_and(|mut entries| entries.next().is_none());
            seen.borrow_mut().push(empty);
            None
        })),
    )]);
    let outcome = sandbox.run_with(
        &git,
        retried(&sandbox, true),
        &["add", HTTPS, "--name", "requested"],
    );
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let targets = clone_targets(&git);
    assert_eq!(targets.len(), 3);
    let mut distinct = targets.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 3, "{targets:?}");
    let staging = sandbox.store().marketplaces().join(".staging-");
    assert!(
        targets
            .iter()
            .all(|target| target.starts_with(&staging.display().to_string())),
        "{targets:?}"
    );
    assert_eq!(*fresh.borrow(), vec![true, true, true]);
    assert!(sandbox.store().path("requested/.git").is_dir());
    assert_eq!(
        sandbox.run(&["list"]).out,
        format!(
            "requested {} git@example.invalid:owner/tools.git <none>\n  notes\n",
            sandbox.label("requested")
        )
    );
    assert_eq!(staging_left(&sandbox), Vec::<String>::new());
}

#[test]
fn a_refused_removal_does_not_stop_the_retry() {
    let sandbox = Sandbox::new();
    remote(&sandbox, "owner/tools");
    let git = Scripted::new(vec![(
        vec!["clone", "--quiet", "--", HTTPS],
        Response::Hook(Box::new(|_, arguments| {
            litter(Path::new(arguments.last().expect("a target")));
            Some("fatal: the HTTPS clone failed")
        })),
    )]);
    let outcome = sandbox.run_with(&git, retried(&sandbox, true), &["add", "--full", HTTPS]);
    let left = unlock(&sandbox);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(git.calls_to(&["clone"]).len(), 2);
    assert!(sandbox.store().path("tools/.git").is_dir());
    assert!(
        outcome
            .err
            .starts_with("tx: warning: the staging directory ")
            && outcome.err.contains(" could not be removed: "),
        "{outcome:?}"
    );
    assert_eq!(left, 1);
}

#[test]
fn a_refused_removal_does_not_replace_the_clone_failure() {
    let sandbox = Sandbox::new();
    let git = Scripted::new(vec![(
        vec!["clone", "--quiet", "--", HTTPS],
        Response::Hook(Box::new(|_, arguments| {
            litter(Path::new(arguments.last().expect("a target")));
            Some("fatal: the HTTPS clone failed")
        })),
    )]);
    let outcome = sandbox.run_with(&git, retried(&sandbox, false), &["add", "--full", HTTPS]);
    let left = unlock(&sandbox);
    assert_eq!(outcome.code, 1);
    assert_eq!(git.calls_to(&["clone"]).len(), 2);
    let lines: Vec<_> = outcome.err.lines().collect();
    assert!(lines.len() >= 2, "{outcome:?}");
    assert!(lines[0].starts_with("tx: warning: the staging directory "));
    assert!(
        lines[1].starts_with(&format!(
            "tx: cloning {HTTPS} failed: fatal: the HTTPS clone failed; the SSH retry git@example.invalid:owner/tools.git failed too: "
        )),
        "{outcome:?}"
    );
    assert_eq!(left, 1);
}

#[test]
fn a_refused_removal_does_not_replace_a_failure_at_publication() {
    let invalid = Sandbox::new();
    let bare = invalid.repository("tools", &[(MANIFEST, "{")]);
    let git = Scripted::new(vec![(
        vec!["sparse-checkout", "set"],
        Response::Hook(Box::new(|directory, _| {
            litter(directory);
            None
        })),
    )]);
    let outcome = invalid.run_with(&git, invalid.environment(), &["add", &Sandbox::url(&bare)]);
    let left = unlock(&invalid);
    assert_eq!(outcome.code, 1);
    let lines: Vec<_> = outcome.err.lines().collect();
    assert_eq!(lines.len(), 2, "{outcome:?}");
    assert!(lines[0].starts_with("tx: warning: the staging directory "));
    assert!(lines[1].starts_with("tx: invalid manifest .tx/config.json: not valid JSON"));
    assert_eq!(left, 1);

    let taken = Sandbox::new();
    let source = remote(&taken, "tools");
    let occupied = taken.store().path("tools");
    let occupy = occupied.clone();
    let git = Scripted::new(vec![(
        vec!["sparse-checkout", "set"],
        Response::Hook(Box::new(move |directory, _| {
            fs::create_dir_all(&occupy).expect("the name is taken meanwhile");
            litter(directory);
            None
        })),
    )]);
    let outcome = taken.run_with(&git, taken.environment(), &["add", &source]);
    let left = unlock(&taken);
    assert_eq!(outcome.code, 1);
    let lines: Vec<_> = outcome.err.lines().collect();
    assert_eq!(lines.len(), 2, "{outcome:?}");
    assert!(lines[0].starts_with("tx: warning: the staging directory "));
    assert_eq!(lines[1], "tx: marketplace tools is already installed");
    assert_eq!(left, 1);
    assert_eq!(fs::read_dir(&occupied).expect("the occupant").count(), 0);

    let plain = Sandbox::new();
    let source = remote(&plain, "tools");
    let occupy = plain.store().path("tools");
    let git = Scripted::new(vec![(
        vec!["sparse-checkout", "set"],
        Response::Hook(Box::new(move |_, _| {
            fs::create_dir_all(&occupy).expect("the name is taken meanwhile");
            None
        })),
    )]);
    let outcome = plain.run_with(&git, plain.environment(), &["add", &source]);
    assert_eq!(outcome.err, "tx: marketplace tools is already installed\n");
    assert_eq!(staging_left(&plain), Vec::<String>::new());
}

#[test]
fn a_reduced_retrieval_brings_every_directory_a_browser_module_names() {
    let sandbox = Sandbox::new();
    let contents = manifest(
        r#"{"name": "clock", "web": {"module": "clock/page.ts", "styles": ["styles/one/a.css", "styles/two/b.css"], "types": "types/clock.d.ts"}}"#,
    );
    let bare = sandbox.repository(
        "pages",
        &[
            (MANIFEST, contents.as_str()),
            ("clock/page.ts", ""),
            ("clock/part.ts", ""),
            ("styles/one/a.css", ""),
            ("styles/two/b.css", ""),
            ("types/clock.d.ts", ""),
            ("assets/big.bin", ""),
        ],
    );
    let outcome = sandbox.run(&["add", &Sandbox::url(&bare)]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let checkout = sandbox.store().path("pages");
    for file in [
        "clock/part.ts",
        "styles/one/a.css",
        "styles/two/b.css",
        "types/clock.d.ts",
    ] {
        assert!(checkout.join(file).is_file(), "{file}");
    }
    assert!(!checkout.join("assets").exists());
}
