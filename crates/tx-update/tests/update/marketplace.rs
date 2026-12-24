use std::{fs, os::unix::fs::symlink};

use tx_market::{launch::Offering, manifest::Manifest, provided::Graph, store::Store};

use crate::support::{Failing, MANIFEST, RUNNING, Sandbox, Server, Setup, notes};

fn files(manifest: &str) -> Vec<(&'static str, String)> {
    vec![
        (MANIFEST, manifest.to_owned()),
        ("plugins/notes/index.ts", "export {};".to_owned()),
        ("assets/big.bin", "large".to_owned()),
    ]
}

fn borrowed<'a>(owned: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    owned
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect()
}

fn server() -> Server {
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    server
}

#[test]
fn a_marketplace_moves_forward_and_rederives_its_footprint() {
    let sandbox = Sandbox::new();
    let server = server();
    sandbox.install("tools", &borrowed(&files(&notes(""))));
    let checkout = sandbox.checkout("tools");
    assert!(!checkout.join("assets").exists());
    let two = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts"}, {"name": "todo", "entry": "plugins/todo/index.ts"}]}"#;
    let next = sandbox.commit(
        "tools",
        &[(MANIFEST, two), ("plugins/todo/index.ts", "export {};")],
    );
    sandbox.tag("tools", "v1.1.0");
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("tools"), next);
    assert!(
        outcome.out.ends_with("tools: updated to v1.1.0\n"),
        "{outcome:?}"
    );
    assert!(checkout.join("plugins/todo/index.ts").is_file());
    assert!(!checkout.join("assets").exists());
}

#[test]
fn a_live_reference_is_never_touched() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = sandbox.remote("tools", &borrowed(&files(&notes(""))));
    let referenced = sandbox.path("work/tools");
    sandbox.git(&sandbox.path("work"), &["clone", "--quiet", &url, "tools"]);
    let head = sandbox.git(&referenced, &["rev-parse", "HEAD"]);
    sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    assert_eq!(sandbox.market(&["add", "tools"]).code, 0);
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.starts_with("tools live (nothing available)\n"));
    assert!(
        outcome
            .out
            .contains("tools: nothing applied\n  a live reference is never fetched or moved\n")
    );
    assert_eq!(sandbox.git(&referenced, &["rev-parse", "HEAD"]), head);
    assert!(!referenced.join(".git/FETCH_HEAD").exists());
}

#[test]
fn local_modifications_block_the_update() {
    let sandbox = Sandbox::new();
    let server = server();
    sandbox.install("tools", &borrowed(&files(&notes(""))));
    let head = sandbox.head("tools");
    sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    let edited = sandbox.checkout("tools").join("plugins/notes/index.ts");
    fs::write(&edited, "edited").expect("an edit");
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        format!(
            "tx: tools: blocked: tracked files carry local modifications (plugins/notes/index.ts); commit, stash or discard them in {}\n",
            sandbox.checkout("tools").display()
        )
    );
    assert_eq!(fs::read_to_string(&edited).expect("the edit"), "edited");
    assert_eq!(sandbox.head("tools"), head);
}

#[test]
fn an_untracked_file_in_the_way_blocks_and_one_elsewhere_does_not() {
    let sandbox = Sandbox::new();
    let server = server();
    sandbox.install("tools", &borrowed(&files(&notes(""))));
    let head = sandbox.head("tools");
    let next = sandbox.commit("tools", &[("plugins/notes/extra.ts", "export {};")]);
    let checkout = sandbox.checkout("tools");
    fs::write(checkout.join("plugins/notes/extra.ts"), "mine").expect("an untracked file");
    fs::write(checkout.join("scratch.txt"), "notes").expect("an untracked file elsewhere");
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        format!(
            "tx: tools: blocked: the untracked plugins/notes/extra.ts in the way of {}; move or remove it in {}\n",
            sandbox.label("tools", &next),
            checkout.display()
        )
    );
    assert_eq!(sandbox.head("tools"), head);
    assert_eq!(
        fs::read_to_string(checkout.join("plugins/notes/extra.ts")).expect("the file"),
        "mine"
    );
    fs::create_dir(checkout.join("plugins/todo")).expect("a directory");
    fs::write(checkout.join("plugins/todo/a"), "a").expect("untracked");
    fs::write(checkout.join("plugins/todo/b"), "b").expect("untracked");
    fs::write(checkout.join("docs"), "a file where a directory is").expect("untracked");
    sandbox.commit(
        "tools",
        &[
            ("plugins/todo", "a file where a directory is"),
            ("docs/guide.md", "guide"),
        ],
    );
    let both = sandbox.update(&server, &[]);
    assert!(
        both.err.contains(
            ": the untracked docs, plugins/notes/extra.ts, plugins/todo/a, plugins/todo/b in the way of "
        ) && both.err.contains("move or remove them in"),
        "{both:?}"
    );
    fs::remove_file(checkout.join("docs")).expect("removed");
    fs::remove_file(checkout.join("plugins/notes/extra.ts")).expect("removed");
    fs::remove_dir_all(checkout.join("plugins/todo")).expect("removed");
    let applied = sandbox.update(&server, &[]);
    assert_eq!(applied.code, 0, "{applied:?}");
    assert_eq!(
        fs::read_to_string(checkout.join("scratch.txt")).expect("kept"),
        "notes"
    );
}

#[test]
fn a_rewritten_upstream_blocks_and_other_marketplaces_still_update() {
    let sandbox = Sandbox::new();
    let server = server();
    sandbox.install("alpha", &borrowed(&files(&notes(""))));
    sandbox.install("tools", &borrowed(&files(&notes(""))));
    sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    assert_eq!(sandbox.update(&server, &["tools"]).code, 0);
    let head = sandbox.head("tools");
    let author = sandbox.author("tools");
    sandbox.git(&author, &["reset", "--quiet", "--hard", "HEAD~1"]);
    let rewritten = sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const b = 1;")],
    );
    let alpha = sandbox.commit(
        "alpha",
        &[("plugins/notes/index.ts", "export const c = 1;")],
    );
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        format!(
            "tx: tools: blocked: its remote's default branch was rewritten, so the installed {} is not an ancestor of {}; remove the marketplace and add it again, or pin a ref with `tx marketplace pin tools <ref>`\n",
            sandbox.label("tools", &head),
            sandbox.label("tools", &rewritten)
        )
    );
    assert_eq!(sandbox.head("tools"), head);
    assert_eq!(sandbox.head("alpha"), alpha);
}

#[test]
fn a_failed_validation_restores_the_commit() {
    let sandbox = Sandbox::new();
    let server = server();
    sandbox.install("tools", &borrowed(&files(&notes(""))));
    let head = sandbox.head("tools");
    let broken = sandbox.commit("tools", &[(MANIFEST, "[]")]);
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        format!(
            "tx: tools: {} failed validation: invalid manifest .tx/config.json: must be a JSON object; restored {}\n",
            sandbox.label("tools", &broken),
            sandbox.label("tools", &head)
        )
    );
    assert_eq!(sandbox.head("tools"), head);
    assert!(
        sandbox
            .checkout("tools")
            .join("plugins/notes/index.ts")
            .is_file()
    );
    let missing = sandbox.commit(
        "tools",
        &[(MANIFEST, &notes("")), ("plugins/notes/index.ts", "")],
    );
    fs::remove_file(sandbox.author("tools").join("plugins/notes/index.ts")).expect("removed");
    let gone = sandbox.commit("tools", &[]);
    drop(missing);
    let failing = Failing {
        hook: Box::new(move |arguments| {
            (arguments.first().map(String::as_str) == Some("checkout")
                && arguments.last().map(String::as_str) != Some(gone.as_str()))
            .then(|| "cannot check out".to_owned())
        }),
    };
    let mut setup = Setup::new(&sandbox, &server);
    setup.git = &failing;
    let restoring = setup.run(&[]);
    assert!(
        restoring
            .err
            .contains("failed validation: invalid manifest .tx/config.json: plugins[0].entry")
            && restoring
                .err
                .contains(&format!("; restoring {head} failed too: cannot check out")),
        "{restoring:?}"
    );
}

#[test]
fn a_broken_marketplace_is_updated_like_any_other() {
    let sandbox = Sandbox::new();
    let server = server();
    sandbox.install("tools", &borrowed(&files(&notes(""))));
    let broken = sandbox.commit("tools", &[(MANIFEST, "{")]);
    let checkout = sandbox.checkout("tools");
    sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
    sandbox.git(&checkout, &["checkout", "--quiet", "--detach", &broken]);
    let fixed = sandbox.commit("tools", &[(MANIFEST, &notes(""))]);
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("tools"), fixed);
    assert!(Manifest::load(&checkout).is_ok());
}

#[test]
fn an_update_that_widens_access_is_applied_and_reported_but_not_approved() {
    let sandbox = Sandbox::new();
    let server = server();
    let one = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts", "capabilities": {"fetch": ["https://one.example"]}}]}"#;
    let two = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts", "capabilities": {"fetch": ["https://one.example", "https://two.example"]}}]}"#;
    sandbox.install("tools", &borrowed(&files(one)));
    let approvals = sandbox.path("data/tx/approvals/tools.json");
    let approved = fs::read(&approvals).expect("an approval record");
    let head = sandbox.head("tools");
    let next = sandbox.commit("tools", &[(MANIFEST, two)]);
    let detail = "  withheld until approved: notes; approve with `tx marketplace approve tools`\n";
    let dry = sandbox.update(&server, &["--dry-run", "tools"]);
    assert_eq!(dry.code, 0, "{dry:?}");
    assert_eq!(
        dry.out,
        format!(
            "tools {} -> {}\n{detail}",
            sandbox.label("tools", &head),
            sandbox.label("tools", &next)
        )
    );
    assert_eq!(sandbox.head("tools"), head);
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.ends_with(&format!(
        "tools: updated to {}\n{detail}",
        sandbox.label("tools", &next)
    )));
    assert_eq!(sandbox.head("tools"), next);
    assert_eq!(fs::read(&approvals).expect("the record"), approved);
    let store = Store::new(sandbox.path("data/tx"));
    let manifest = Manifest::load(&sandbox.checkout("tools")).expect("a manifest");
    let offerings = [Offering {
        name: "tools",
        manifest: Some(&manifest),
        refusal: None,
    }];
    let records = |marketplace: &str| store.approved(marketplace);
    assert_eq!(
        Graph::new(&offerings, &records).request("tools").names(),
        "notes"
    );
    fs::write(&approvals, "[]").expect("a corrupt record");
    sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    let unreadable = sandbox.update(&server, &["tools"]);
    assert!(
        unreadable.out.contains("  its approvals cannot be read: "),
        "{unreadable:?}"
    );
}

#[test]
fn a_dangling_reference_is_still_live() {
    let sandbox = Sandbox::new();
    let server = server();
    symlink("nowhere", sandbox.checkout("dangling")).expect("a dangling link");
    let outcome = sandbox.update(&server, &["--dry-run"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome
            .out
            .starts_with("dangling live (nothing available)\n")
    );
}

#[test]
fn an_update_that_loses_a_file_of_a_browser_module_stays_at_the_earlier_commit() {
    let manifest = r#"{"plugins": [{"name": "clock", "web": {"module": "clock/page.ts", "styles": ["styles/clock.css"], "types": "types/clock.d.ts"}}]}"#;
    for (lost, field) in [
        ("clock/page.ts", "web.module"),
        ("styles/clock.css", "web.styles[0]"),
        ("types/clock.d.ts", "web.types"),
    ] {
        let sandbox = Sandbox::new();
        let server = server();
        sandbox.install(
            "tools",
            &[
                (MANIFEST, manifest),
                ("clock/page.ts", ""),
                ("styles/clock.css", ""),
                ("types/clock.d.ts", ""),
            ],
        );
        let head = sandbox.head("tools");
        fs::remove_file(sandbox.author("tools").join(lost)).expect("removed");
        sandbox.commit("tools", &[]);
        let outcome = sandbox.update(&server, &[]);
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert!(
            outcome
                .err
                .contains(&format!("plugins[0].{field} {lost:?}: does not resolve")),
            "{outcome:?}"
        );
        assert_eq!(sandbox.head("tools"), head);
        assert!(sandbox.checkout("tools").join(lost).is_file());
    }
}
