use crate::support::{MANIFEST, RUNNING, Sandbox, Server, Setup, notes, telepathic};

fn server() -> Server {
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    server
}

fn declaring(version: &str, tx: &str, history: &[(&str, &str, &str)]) -> String {
    let versions: Vec<String> = history
        .iter()
        .map(|(version, commit, tx)| {
            format!(r#"{{"version": "{version}", "ref": "{commit}", "tx": "{tx}"}}"#)
        })
        .collect();
    notes(&format!(
        r#""version": "{version}", "tx": "{tx}", "versions": [{}], "#,
        versions.join(", ")
    ))
}

fn initial(sandbox: &Sandbox, manifest: &str) -> String {
    sandbox.remote(
        "tools",
        &[
            (MANIFEST, manifest),
            ("plugins/notes/index.ts", "export {};"),
        ],
    )
}

#[test]
fn a_compatible_installation_is_held() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let installed = sandbox.head("tools");
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[("1.5.0", &installed, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        format!(
            "tools {} (nothing available)\n  held at 1.5.0: 2.0.0 requires tx ^4.0.0\ntools: nothing applied\n  held at 1.5.0: 2.0.0 requires tx ^4.0.0\n",
            sandbox.label("tools", &installed)
        )
    );
    assert_eq!(sandbox.head("tools"), installed);
}

#[test]
fn a_compatible_descendant_of_the_candidate_is_held() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]));
    let candidate = sandbox.head_of_author("tools");
    sandbox.commit(
        "tools",
        &[(MANIFEST, &declaring("1.5.1", ">=3.1.0 <4.0.0", &[]))],
    );
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let installed = sandbox.head("tools");
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[("1.5.0", &candidate, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    let outcome = sandbox.update(&server, &["tools", "--dry-run"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome
            .out
            .contains("  held at 1.5.1: 2.0.0 requires tx ^4.0.0\n"),
        "{outcome:?}"
    );
    assert_eq!(sandbox.head("tools"), installed);
}

#[test]
fn a_refused_installation_moves_back_and_a_newer_tx_returns_to_the_tip() {
    let sandbox = Sandbox::new();
    let server = server();
    initial(&sandbox, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]));
    let candidate = sandbox.head_of_author("tools");
    let tip = sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[("1.5.0", &candidate, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    let url = format!("file://{}", sandbox.path("remotes/tools.git").display());
    assert_eq!(sandbox.market(&["add", &format!("{url}@{tip}")]).code, 0);
    assert_eq!(sandbox.market(&["unpin", "tools"]).code, 0);
    let detail = "  2.0.0 requires tx ^4.0.0; 1.5.0 is the newest version supporting tx 3.2.0\n";
    let dry = sandbox.update(&server, &["tools", "--dry-run"]);
    assert_eq!(dry.code, 0, "{dry:?}");
    assert_eq!(
        dry.out,
        format!(
            "tools {} -> {}\n{detail}",
            sandbox.label("tools", &tip),
            sandbox.label("tools", &candidate)
        )
    );
    assert_eq!(sandbox.head("tools"), tip);
    let status = sandbox.git(&sandbox.checkout("tools"), &["status", "--porcelain"]);
    assert_eq!(status, "");
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.ends_with(&format!(
        "tools: updated to {}\n{detail}",
        sandbox.label("tools", &candidate)
    )));
    assert_eq!(sandbox.head("tools"), candidate);
    let newer = Server::start();
    newer.release("v4.0.0", &[]);
    let mut setup = Setup::new(&sandbox, &newer);
    setup.build.version = "4.0.0".to_owned();
    let returned = setup.run(&["tools"]);
    assert_eq!(returned.code, 0, "{returned:?}");
    assert_eq!(sandbox.head("tools"), tip);
}

const UNKNOWN: &str = "failed validation: invalid manifest .tx/config.json: plugins[0].capabilities.telepathy: is not a capability this tx knows\n";

#[test]
fn a_tip_outside_its_range_is_judged_on_nothing_else() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.4.0", ">=3.0.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let installed = sandbox.head("tools");
    let supported = declaring("1.5.0", ">=3.1.0 <4.0.0", &[]);
    let candidate = sandbox.commit("tools", &[(MANIFEST, &supported)]);
    let history = [("1.5.0", candidate.as_str(), ">=3.1.0 <4.0.0")];
    let tip = telepathic(&declaring("2.0.0", "^4.0.0", &history));
    sandbox.commit("tools", &[(MANIFEST, &tip)]);
    let detail = "  2.0.0 requires tx ^4.0.0; 1.5.0 is the newest version supporting tx 3.2.0\n";
    let dry = sandbox.update(&server, &["tools", "--dry-run"]);
    assert_eq!(dry.code, 0, "{dry:?}");
    let label = sandbox.label("tools", &candidate);
    assert!(
        dry.out.ends_with(&format!("-> {label}\n{detail}")),
        "{dry:?}"
    );
    assert_eq!(sandbox.head("tools"), installed);
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome
            .out
            .ends_with(&format!("tools: updated to {label}\n{detail}")),
        "{outcome:?}"
    );
    assert_eq!(sandbox.head("tools"), candidate);
    let held = sandbox.update(&server, &["tools"]);
    assert_eq!(held.code, 0, "{held:?}");
    assert!(
        held.out
            .ends_with("tools: nothing applied\n  held at 1.5.0: 2.0.0 requires tx ^4.0.0\n"),
        "{held:?}"
    );
    let newer = Server::start();
    newer.release("v4.0.0", &[]);
    let mut setup = Setup::new(&sandbox, &newer);
    setup.build.version = "4.0.0".to_owned();
    let refused = setup.run(&["tools"]);
    assert_eq!(refused.code, 1, "{refused:?}");
    assert!(refused.err.ends_with(UNKNOWN), "{refused:?}");
    assert_eq!(sandbox.head("tools"), candidate);
}

#[test]
fn an_installation_at_a_tip_outside_its_range_moves_back_or_fails_with_the_remedies() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let candidate = sandbox.head("tools");
    let history = [("1.5.0", candidate.as_str(), ">=3.1.0 <4.0.0")];
    let checkout = sandbox.checkout("tools");
    let install = |manifest: &str| {
        let tip = sandbox.commit("tools", &[(MANIFEST, &telepathic(manifest))]);
        sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
        sandbox.git(&checkout, &["checkout", "--quiet", "--detach", &tip]);
        tip
    };
    install(&declaring("2.0.0", "^4.0.0", &history));
    let moved = sandbox.update(&server, &["tools"]);
    assert_eq!(moved.code, 0, "{moved:?}");
    assert!(
        moved.out.ends_with(
            "  2.0.0 requires tx ^4.0.0; 1.5.0 is the newest version supporting tx 3.2.0\n"
        ),
        "{moved:?}"
    );
    assert_eq!(sandbox.head("tools"), candidate);
    let tip = install(&declaring("2.1.0", "^4.0.0", &[]));
    let failed = sandbox.update(&server, &["tools"]);
    assert_eq!(
        (failed.code, failed.err.as_str()),
        (
            1,
            "tx: tools: no version of it supports tx 3.2.0: 2.1.0 requires tx ^4.0.0; install a newer tx, pin a version with `tx marketplace pin tools <ref>`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway\n"
        )
    );
    assert_eq!(sandbox.head("tools"), tip);
}

#[test]
fn a_tip_that_does_not_exclude_this_tx_is_validated_in_full() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let installed = sandbox.head("tools");
    let history = [("1.5.0", installed.as_str(), ">=3.1.0 <4.0.0")];
    for (tip, expected) in [
        (declaring("2.0.0", ">=3.2.0", &history), UNKNOWN),
        (
            notes(r#""version": "2.0.0", "tx": "^4.0.0", "versions": {}, "#),
            "failed validation: invalid manifest .tx/config.json: versions: must be an array\n",
        ),
    ] {
        sandbox.commit("tools", &[(MANIFEST, &telepathic(&tip))]);
        let outcome = sandbox.update(&server, &["tools"]);
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert!(outcome.err.ends_with(expected), "{outcome:?}");
        assert_eq!(sandbox.head("tools"), installed);
    }
}

#[test]
fn a_history_claim_the_commit_contradicts_holds_with_the_reason() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.4.0", ">=3.0.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let installed = sandbox.head("tools");
    let contradicting = sandbox.commit("tools", &[(MANIFEST, &declaring("1.5.0", "^4.0.0", &[]))]);
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[
                    ("1.5.0", &contradicting, ">=3.1.0 <4.0.0"),
                    ("1.4.0", &installed, ">=3.0.0 <4.0.0"),
                ],
            ),
        )],
    );
    let outcome = sandbox.update(&server, &["tools", "--dry-run"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome.out.contains("  held at 1.4.0: 2.0.0 requires tx ^4.0.0; versions names 1.5.0 as supporting tx >=3.1.0 <4.0.0, but its commit declares tx ^4.0.0\n"),
        "{outcome:?}"
    );
}

#[test]
fn an_unserved_or_unreadable_candidate_is_unusable() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.4.0", ">=3.0.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let missing = "a".repeat(40);
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring("2.0.0", "^4.0.0", &[("1.5.0", &missing, ">=3.1.0 <4.0.0")]),
        )],
    );
    let unserved = sandbox.update(&server, &["tools", "--dry-run"]);
    assert!(
        unserved.out.contains(&format!(
            "versions names 1.5.0 as supporting tx >=3.1.0 <4.0.0, but the remote does not serve its commit {missing}"
        )),
        "{unserved:?}"
    );
    let unreadable = sandbox.commit("tools", &[(MANIFEST, "{")]);
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[("1.5.0", &unreadable, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    let invalid = sandbox.update(&server, &["tools", "--dry-run"]);
    assert!(
        invalid.out.contains("versions names 1.5.0 as supporting tx >=3.1.0 <4.0.0, but the manifest of its commit is invalid: invalid manifest .tx/config.json: not valid JSON"),
        "{invalid:?}"
    );
    sandbox.git(&sandbox.author("tools"), &["rm", "--quiet", "-r", ".tx"]);
    let absent = sandbox.commit("tools", &[]);
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring("2.0.0", "^4.0.0", &[("1.5.0", &absent, ">=3.1.0 <4.0.0")]),
        )],
    );
    let unread = sandbox.update(&server, &["tools", "--dry-run"]);
    assert!(
        unread
            .out
            .contains("but the manifest of its commit cannot be read: "),
        "{unread:?}"
    );
}

#[test]
fn a_candidate_missing_from_the_checkout_is_fetched_by_name() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.4.0", ">=3.0.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let author = sandbox.author("tools");
    sandbox.git(&author, &["checkout", "--quiet", "-b", "release"]);
    std::fs::write(
        author.join(MANIFEST),
        declaring("1.5.0", ">=3.1.0 <4.0.0", &[]),
    )
    .expect("a manifest");
    sandbox.git(&author, &["commit", "--quiet", "-am", "release"]);
    let candidate = sandbox.head_of_author("tools");
    sandbox.git(&author, &["push", "--quiet", "origin", "release"]);
    sandbox.git(
        &author,
        &["push", "--quiet", "origin", "--delete", "release"],
    );
    sandbox.git(&author, &["checkout", "--quiet", "main"]);
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[("1.5.0", &candidate, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("tools"), candidate);
}

#[test]
fn nothing_usable_fails_a_refused_installation() {
    let sandbox = Sandbox::new();
    let server = server();
    initial(&sandbox, &declaring("2.0.0", "^4.0.0", &[]));
    let tip = sandbox.head_of_author("tools");
    let url = format!("file://{}", sandbox.path("remotes/tools.git").display());
    assert_eq!(sandbox.market(&["add", &format!("{url}@main")]).code, 0);
    assert_eq!(sandbox.market(&["unpin", "tools"]).code, 0);
    let expected = "tx: tools: no version of it supports tx 3.2.0: 2.0.0 requires tx ^4.0.0; install a newer tx, pin a version with `tx marketplace pin tools <ref>`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway\n";
    let dry = sandbox.update(&server, &["tools", "--dry-run"]);
    assert_eq!((dry.code, dry.err.as_str()), (1, expected));
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!((outcome.code, outcome.err.as_str()), (1, expected));
    assert_eq!(sandbox.head("tools"), tip);
    sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring("2.1.0", "^4.0.0", &[("1.5.0", &tip, ">=3.1.0 <4.0.0")]),
        )],
    );
    let contradicted = sandbox.update(&server, &["tools"]);
    assert_eq!(
        (contradicted.code, contradicted.err.as_str()),
        (
            1,
            "tx: tools: no version of it supports tx 3.2.0: 2.1.0 requires tx ^4.0.0; versions names 1.5.0 as supporting tx >=3.1.0 <4.0.0, but its commit declares tx ^4.0.0; install a newer tx, pin a version with `tx marketplace pin tools <ref>`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway\n"
        )
    );
    assert_eq!(sandbox.head("tools"), tip);
}

#[test]
fn a_pin_is_never_reselected() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]));
    let compatible = sandbox.head_of_author("tools");
    let pinned = sandbox.commit(
        "tools",
        &[(
            MANIFEST,
            &declaring(
                "1.6.0",
                "^4.0.0",
                &[("1.5.0", &compatible, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    sandbox.tag("tools", "v1.6.0");
    assert_eq!(
        sandbox
            .market(&["add", &format!("{url}@{compatible}")])
            .code,
        0
    );
    assert_eq!(sandbox.market(&["pin", "tools", "v1.6.0"]).code, 0);
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome.out.starts_with(&format!(
            "tools {} -> v1.6.0\n  pinned to v1.6.0; v1.6.0 requires tx ^4.0.0, but this is tx 3.2.0\n",
            sandbox.label("tools", &compatible)
        )),
        "{outcome:?}"
    );
    assert_eq!(sandbox.head("tools"), pinned);
}

#[test]
fn a_linked_manifest_that_needs_a_later_tx_leads_to_a_compatible_version() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = initial(&sandbox, &declaring("1.4.0", ">=3.0.0 <4.0.0", &[]));
    assert_eq!(sandbox.market(&["add", "--approve", &url]).code, 0);
    let supported = sandbox.commit(
        "tools",
        &[(MANIFEST, &declaring("1.5.0", ">=3.1.0 <4.0.0", &[]))],
    );
    let author = sandbox.author("tools");
    std::fs::remove_file(author.join(MANIFEST)).expect("the manifest is replaced");
    std::os::unix::fs::symlink("../meta/config.json", author.join(MANIFEST)).expect("a link");
    sandbox.commit(
        "tools",
        &[(
            "meta/config.json",
            &declaring(
                "2.0.0",
                "^4.0.0",
                &[("1.5.0", &supported, ">=3.1.0 <4.0.0")],
            ),
        )],
    );
    let detail = "2.0.0 requires tx ^4.0.0; 1.5.0 is the newest version supporting tx 3.2.0\n";
    let dry = sandbox.update(&server, &["tools", "--dry-run"]);
    assert_eq!(dry.code, 0, "{dry:?}");
    assert!(dry.out.ends_with(detail), "{dry:?}");
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.ends_with(detail), "{outcome:?}");
    assert_eq!(sandbox.head("tools"), supported);
    let added = sandbox.market(&["add", "--approve", "--name", "again", &url]);
    assert_eq!(added.code, 0, "{added:?}");
    assert_eq!(sandbox.head("again"), supported);
}
