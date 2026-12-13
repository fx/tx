use crate::support::{MANIFEST, RUNNING, Sandbox, Server, notes};

fn server() -> Server {
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    server
}

fn tagged(sandbox: &Sandbox) -> String {
    let url = sandbox.remote(
        "cc",
        &[
            (MANIFEST, &notes("")),
            ("plugins/notes/index.ts", "export {};"),
        ],
    );
    sandbox.tag("cc", "v1.4.0");
    url
}

#[test]
fn a_pin_survives_an_update_and_notes_a_higher_release() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    assert_eq!(sandbox.market(&["add", &format!("{url}@1.4.0")]).code, 0);
    let pinned = sandbox.head("cc");
    sandbox.commit("cc", &[("plugins/notes/index.ts", "export const a = 1;")]);
    sandbox.tag("cc", "v1.5.0");
    sandbox.commit("cc", &[("plugins/notes/index.ts", "export const b = 1;")]);
    sandbox.tag("cc", "v1.6.0-beta.1");
    sandbox.tag("cc", "latest");
    sandbox.tag("cc", "v1.3.0");
    sandbox.tag("cc", "v1.4.1");
    let outcome = sandbox.update(&server, &["cc"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        "cc v1.4.0 (nothing available)\n  pinned to 1.4.0; v1.5.0 is published\ncc: nothing applied\n  pinned to 1.4.0; v1.5.0 is published\n"
    );
    assert_eq!(sandbox.head("cc"), pinned);
}

#[test]
fn a_prerelease_pin_hears_of_the_release_and_a_non_version_pin_compares_nothing() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    sandbox.commit("cc", &[("plugins/notes/index.ts", "export const a = 1;")]);
    sandbox.tag("cc", "v1.5.0-beta.1");
    sandbox.tag("cc", "nightly");
    sandbox.commit("cc", &[("plugins/notes/index.ts", "export const b = 1;")]);
    sandbox.tag("cc", "v1.5.0");
    assert_eq!(
        sandbox
            .market(&["add", &format!("{url}@v1.5.0-beta.1")])
            .code,
        0
    );
    let beta = sandbox.update(&server, &["cc", "--dry-run"]);
    assert!(
        beta.out
            .contains("  pinned to v1.5.0-beta.1; v1.5.0 is published\n"),
        "{beta:?}"
    );
    assert_eq!(sandbox.market(&["pin", "cc", "nightly"]).code, 0);
    let nightly = sandbox.update(&server, &["cc", "--dry-run"]);
    assert!(nightly.out.contains("  pinned to nightly\n"), "{nightly:?}");
}

#[test]
fn a_branch_pin_moves_with_the_branch_and_a_moved_tag_is_followed() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    assert_eq!(sandbox.market(&["add", &format!("{url}@main")]).code, 0);
    let next = sandbox.commit("cc", &[("plugins/notes/index.ts", "export const a = 1;")]);
    assert_eq!(sandbox.update(&server, &["cc"]).code, 0);
    assert_eq!(sandbox.head("cc"), next);
    assert_eq!(sandbox.market(&["pin", "cc", "v1.4.0"]).code, 0);
    assert_eq!(sandbox.update(&server, &["cc"]).code, 0);
    assert_ne!(sandbox.head("cc"), next);
    sandbox.tag("cc", "v1.4.0");
    let outcome = sandbox.update(&server, &["cc"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("cc"), next);
}

#[test]
fn a_commit_pin_never_moves_and_a_vanished_pin_fails() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    let first = sandbox.head_of_author("cc");
    sandbox.commit("cc", &[("plugins/notes/index.ts", "export const a = 1;")]);
    assert_eq!(
        sandbox
            .market(&["add", &format!("{url}@{}", &first[..12])])
            .code,
        0
    );
    assert_eq!(sandbox.head("cc"), first);
    let outcome = sandbox.update(&server, &["cc"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("cc"), first);
    assert_eq!(sandbox.market(&["pin", "cc", "v1.4.0"]).code, 0);
    sandbox.git(
        &sandbox.author("cc"),
        &["push", "--quiet", "origin", "--delete", "v1.4.0"],
    );
    let vanished = sandbox.update(&server, &["cc"]);
    assert_eq!(vanished.code, 1, "{vanished:?}");
    assert_eq!(
        vanished.err,
        "tx: cc: its pin v1.4.0 names no tag, branch or commit its remote publishes; pin another ref with `tx marketplace pin cc <ref>`\n"
    );
}

#[test]
fn unpinning_resumes_tracking_the_default_branch() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    assert_eq!(sandbox.market(&["add", &format!("{url}@v1.4.0")]).code, 0);
    sandbox.commit("cc", &[("plugins/notes/index.ts", "export const a = 1;")]);
    let tip = sandbox.commit("cc", &[("plugins/notes/index.ts", "export const b = 1;")]);
    assert_eq!(sandbox.market(&["unpin", "cc"]).code, 0);
    let outcome = sandbox.update(&server, &["cc"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("cc"), tip);
}

#[test]
fn a_renamed_default_branch_is_still_tracked() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    assert_eq!(sandbox.market(&["add", &url]).code, 0);
    let author = sandbox.author("cc");
    let bare = sandbox.path("remotes/cc.git");
    sandbox.git(
        &author,
        &["commit", "--quiet", "--allow-empty", "-m", "trunk"],
    );
    let tip = sandbox.head_of_author("cc");
    sandbox.git(&author, &["push", "--quiet", "origin", "HEAD:trunk"]);
    sandbox.git(&bare, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    sandbox.git(&bare, &["branch", "--quiet", "-D", "main"]);
    let outcome = sandbox.update(&server, &["cc"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("cc"), tip);
}

#[test]
fn a_pin_to_a_commit_served_only_by_its_id_is_fetched_and_applied() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = tagged(&sandbox);
    assert_eq!(
        sandbox.market(&["add", "--approve", "--full", &url]).code,
        0
    );
    let author = sandbox.author("cc");
    sandbox.git(&author, &["checkout", "--quiet", "-b", "hidden"]);
    std::fs::write(author.join("plugins/notes/index.ts"), "export const h = 1;").expect("an edit");
    sandbox.git(&author, &["commit", "--quiet", "-am", "hidden"]);
    let hidden = sandbox
        .git(&author, &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    sandbox.git(&author, &["push", "--quiet", "origin", "HEAD:hidden"]);
    sandbox.git(
        &author,
        &["push", "--quiet", "origin", "--delete", "hidden"],
    );
    sandbox.git(&author, &["checkout", "--quiet", "main"]);
    let checkout = sandbox.checkout("cc");
    sandbox.git(&checkout, &["config", "tx.pin", &hidden]);
    let outcome = sandbox.update(&server, &["cc"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("cc"), hidden);
}
