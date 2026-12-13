use std::fs;

use crate::support::{MANIFEST, RUNNING, Sandbox, Server, Setup, notes, response};

fn files() -> Vec<(&'static str, String)> {
    vec![
        (MANIFEST, notes("")),
        ("plugins/notes/index.ts", "export {};".to_owned()),
    ]
}

fn borrowed<'a>(owned: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    owned
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect()
}

fn current(server: &Server) {
    server.release(&format!("v{RUNNING}"), &[]);
}

#[test]
fn usage_and_help() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    for arguments in [vec!["--bogus"], vec!["tools", "--help"], vec![""]] {
        let outcome = sandbox.update(&server, &arguments);
        assert_eq!(outcome.code, 1, "{arguments:?}");
        assert!(outcome.err.starts_with("usage: tx update"), "{outcome:?}");
    }
    let help = sandbox.update(&server, &["--help"]);
    assert_eq!(help.code, 0);
    assert!(help.out.starts_with("usage: tx update [--dry-run]"));
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn nothing_to_do_reports_every_item_as_current() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    sandbox.install("tools", &borrowed(&files()));
    let head = sandbox.head("tools");
    let label = sandbox.label("tools", &head);
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        format!(
            "tools {label} (nothing available)\ntx {RUNNING} (nothing available)\ntools: nothing applied\ntx: nothing applied\n  tx {RUNNING} is not newer than this tx\n"
        )
    );
    assert_eq!(outcome.err, "");
    assert_eq!(sandbox.head("tools"), head);
}

#[test]
fn a_dry_run_applies_nothing_and_exits_zero() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release("v3.3.0", &[]);
    sandbox.install("tools", &borrowed(&files()));
    let head = sandbox.head("tools");
    let next = sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    fs::create_dir_all(sandbox.path("bin")).expect("a bin directory");
    fs::write(sandbox.path("bin/tx"), "installed").expect("an installed executable");
    let mut setup = Setup::new(&sandbox, &server);
    setup.build.release = true;
    let outcome = setup.run(&["--dry-run"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        format!(
            "tools {} -> {}\ntx {RUNNING} -> 3.3.0\n",
            sandbox.label("tools", &head),
            sandbox.label("tools", &next)
        )
    );
    assert_eq!(sandbox.head("tools"), head);
    let status = sandbox.git(&sandbox.checkout("tools"), &["status", "--porcelain"]);
    assert_eq!(status, "");
    assert_eq!(
        fs::read(sandbox.path("bin/tx")).expect("the executable"),
        b"installed"
    );
}

#[test]
fn names_select_items_and_an_unknown_name_is_an_error() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    sandbox.install("alpha", &borrowed(&files()));
    sandbox.install("beta", &borrowed(&files()));
    let alpha = sandbox.head("alpha");
    sandbox.commit(
        "alpha",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    let beta = sandbox.commit("beta", &[("plugins/notes/index.ts", "export const b = 1;")]);
    let outcome = sandbox.update(&server, &["beta", "nope"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(outcome.err, "tx: no update item is named nope\n");
    assert!(outcome.out.starts_with("beta "), "{outcome:?}");
    assert!(!outcome.out.contains("alpha"), "{outcome:?}");
    assert!(!outcome.out.contains("tx "), "{outcome:?}");
    assert_eq!(sandbox.head("alpha"), alpha);
    assert_eq!(sandbox.head("beta"), beta);
    let only = sandbox.update(&server, &["tx", "--dry-run"]);
    assert_eq!(only.out, format!("tx {RUNNING} (nothing available)\n"));
}

#[test]
fn a_failed_executable_gather_leaves_the_marketplaces_to_update() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.route(
        "/releases/latest",
        response("500 Internal Server Error", &[], b"down"),
    );
    sandbox.install("tools", &borrowed(&files()));
    let next = sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        format!(
            "tx: cannot gather the tx executable: {} answered 500 Internal Server Error\n",
            server.url("/releases/latest")
        )
    );
    assert_eq!(sandbox.head("tools"), next);
    let dry = sandbox.update(&server, &["--dry-run"]);
    assert_eq!(dry.code, 1, "{dry:?}");
}

#[test]
fn a_failed_marketplace_gather_leaves_the_executable_reported() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    fs::remove_dir(sandbox.path("data/tx/marketplaces")).expect("no marketplaces");
    fs::write(sandbox.path("data/tx/marketplaces"), "a file").expect("an unreadable store");
    let outcome = sandbox.update(&server, &["--dry-run"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.starts_with(&format!(
            "tx: cannot gather the marketplaces: cannot read {}: ",
            sandbox.path("data/tx/marketplaces").display()
        )),
        "{outcome:?}"
    );
    assert_eq!(outcome.out, format!("tx {RUNNING} (nothing available)\n"));
    let mut setup = Setup::new(&sandbox, &server);
    setup.environment = tx_market::git::Environment::default();
    let unlocated = setup.run(&["--dry-run"]);
    assert!(
        unlocated
            .err
            .starts_with("tx: cannot gather the marketplaces: cannot locate the data directory"),
        "{unlocated:?}"
    );
}

#[test]
fn one_failure_does_not_stop_the_run() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    for name in ["alpha", "beta", "gamma"] {
        sandbox.install(name, &borrowed(&files()));
    }
    let alpha = sandbox.head("alpha");
    sandbox.commit(
        "alpha",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    let beta = sandbox.commit("beta", &[("plugins/notes/index.ts", "export const b = 1;")]);
    let gamma = sandbox.commit(
        "gamma",
        &[("plugins/notes/index.ts", "export const c = 1;")],
    );
    fs::write(
        sandbox.checkout("alpha").join("plugins/notes/index.ts"),
        "edited",
    )
    .expect("an edit");
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome.err.starts_with("tx: alpha: blocked: "),
        "{outcome:?}"
    );
    assert_eq!(sandbox.head("alpha"), alpha);
    assert_eq!(sandbox.head("beta"), beta);
    assert_eq!(sandbox.head("gamma"), gamma);
    assert!(outcome.out.contains("beta: updated to "), "{outcome:?}");
    assert!(outcome.out.contains("gamma: updated to "), "{outcome:?}");
}

#[test]
fn an_item_gathered_with_a_failure_is_reported_and_not_applied() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    sandbox.install("alpha", &borrowed(&files()));
    sandbox.install("beta", &borrowed(&files()));
    let beta = sandbox.commit("beta", &[("plugins/notes/index.ts", "export const b = 1;")]);
    fs::remove_dir_all(sandbox.path("remotes/alpha.git")).expect("a vanished remote");
    fs::create_dir_all(sandbox.checkout("plain")).expect("a directory that is no checkout");
    fs::create_dir_all(sandbox.checkout("empty")).expect("an empty repository");
    sandbox.git(&sandbox.checkout("empty"), &["init", "--quiet"]);
    let dry = sandbox.update(&server, &["--dry-run"]);
    assert_eq!(dry.code, 1, "{dry:?}");
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert!(
        outcome
            .err
            .starts_with("tx: alpha: cannot fetch its remote: "),
        "{outcome:?}"
    );
    assert!(
        outcome.err.ends_with(&format!(
            "\ntx: empty: {} holds no commit\ntx: plain: it is neither a Git checkout nor a reference to a directory\n",
            sandbox.checkout("empty").display()
        )),
        "{outcome:?}"
    );
    assert_eq!(sandbox.head("beta"), beta);
}
