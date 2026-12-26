use std::{fs, path::PathBuf};

use crate::support::{
    Failing, MANIFEST, Outcome, RUNNING, Recording, Sandbox, Server, Setup, notes, response,
};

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

const BOTH: [&[&str]; 2] = [&["--dry-run"], &[]];

fn named<'a>(name: &'a str, mode: &[&'a str]) -> Vec<&'a str> {
    [&[name], mode].concat()
}

fn unreachable(server: &Server) -> String {
    server.route(
        "/releases/latest",
        response("500 Internal Server Error", &[], b"down"),
    );
    format!(
        "tx: cannot gather the tx executable: {} answered 500 Internal Server Error\n",
        server.url("/releases/latest")
    )
}

fn unreadable(sandbox: &Sandbox) -> String {
    let store = sandbox.path("data/tx/marketplaces");
    fs::remove_dir_all(&store).expect("no marketplaces");
    fs::write(&store, "a file").expect("an unreadable store");
    let error = fs::read_dir(&store).expect_err("an unreadable store");
    format!(
        "tx: cannot gather the marketplaces: cannot read {}: {error}\n",
        store.display()
    )
}

fn advance(sandbox: &Sandbox, name: &str) -> String {
    sandbox.commit(name, &[("plugins/notes/index.ts", "export const a = 1;")])
}

fn recorded<'a>(
    sandbox: &Sandbox,
    server: &'a Server,
    arguments: &[&str],
) -> (Outcome, Recording<'a>) {
    let git = Recording::new(server);
    let mut setup = Setup::new(sandbox, server);
    setup.git = &git;
    let outcome = setup.run(arguments);
    (outcome, git)
}

#[test]
fn a_named_marketplace_updates_without_a_release_lookup() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    unreachable(&server);
    sandbox.install("tools", &borrowed(&files()));
    let head = sandbox.head("tools");
    let next = advance(&sandbox, "tools");
    let dry = sandbox.update(&server, &["tools", "--dry-run"]);
    let label = sandbox.label("tools", &next);
    let moves = format!("tools {} -> {label}\n", sandbox.label("tools", &head));
    assert_eq!((dry.code, dry.err.as_str()), (0, ""), "{dry:?}");
    assert_eq!(dry.out, moves);
    assert_eq!(sandbox.head("tools"), head);
    let real = sandbox.update(&server, &["tools"]);
    assert_eq!((real.code, real.err.as_str()), (0, ""), "{real:?}");
    assert_eq!(real.out, format!("{moves}tools: updated to {label}\n"));
    assert_eq!(sandbox.head("tools"), next);
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn a_named_current_marketplace_needs_no_release_lookup() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    unreachable(&server);
    sandbox.install("tools", &borrowed(&files()));
    let label = sandbox.label("tools", &sandbox.head("tools"));
    let reported = format!("tools {label} (nothing available)\n");
    let applied = format!("{reported}tools: nothing applied\n");
    for (mode, out) in BOTH.into_iter().zip([reported, applied]) {
        let outcome = sandbox.update(&server, &named("tools", mode));
        assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{outcome:?}");
        assert_eq!(outcome.out, out);
    }
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn unnamed_marketplaces_are_neither_fetched_nor_reported() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    unreachable(&server);
    for name in ["alpha", "beta", "gamma"] {
        sandbox.install(name, &borrowed(&files()));
    }
    advance(&sandbox, "gamma");
    fs::remove_dir_all(sandbox.path("remotes/alpha.git")).expect("a vanished remote");
    let label = sandbox.label("beta", &sandbox.head("beta"));
    let reported = format!("beta {label} (nothing available)\n");
    let applied = format!("{reported}beta: nothing applied\n");
    for (mode, out) in BOTH.into_iter().zip([reported, applied]) {
        let (outcome, git) = recorded(&sandbox, &server, &named("beta", mode));
        assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{outcome:?}");
        assert_eq!(outcome.out, out);
        assert_eq!(git.directories(), [sandbox.checkout("beta")]);
    }
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn several_names_keep_the_fixed_order() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    for name in ["alpha", "beta", "gamma"] {
        sandbox.install(name, &borrowed(&files()));
    }
    let alpha = sandbox.label("alpha", &sandbox.head("alpha"));
    let beta = sandbox.label("beta", &sandbox.head("beta"));
    let reported = format!(
        "alpha {alpha} (nothing available)\nbeta {beta} (nothing available)\ntx {RUNNING} (nothing available)\n"
    );
    let applied = format!(
        "{reported}alpha: nothing applied\nbeta: nothing applied\ntx: nothing applied\n  tx {RUNNING} is not newer than this tx\n"
    );
    let once = [sandbox.checkout("alpha"), sandbox.checkout("beta")];
    let twice = [&once[..], &once].concat();
    let expected = [(reported, once.to_vec()), (applied, twice)];
    for (earlier, (mode, (out, directories))) in BOTH.into_iter().zip(expected).enumerate() {
        let arguments = [&["tx", "beta", "alpha"], mode].concat();
        let (outcome, git) = recorded(&sandbox, &server, &arguments);
        assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{outcome:?}");
        assert_eq!(outcome.out, out);
        assert_eq!(git.directories(), directories);
        assert_eq!(git.lookups_at_each_fetch(), [earlier; 2]);
        assert_eq!(server.requests().len(), earlier + 1);
    }
}

#[test]
fn a_name_that_matches_nothing_is_the_only_error() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    unreachable(&server);
    sandbox.install("tools", &borrowed(&files()));
    for mode in BOTH {
        let (outcome, git) = recorded(&sandbox, &server, &named("nope", mode));
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert_eq!(outcome.err, "tx: no update item is named nope\n");
        assert_eq!(outcome.out, "");
        assert_eq!(git.directories(), Vec::<PathBuf>::new());
    }
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn a_named_executable_that_cannot_be_looked_up_is_the_only_error() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    let failure = unreachable(&server);
    sandbox.install("tools", &borrowed(&files()));
    for mode in BOTH {
        let (outcome, git) = recorded(&sandbox, &server, &named("tx", mode));
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert_eq!(outcome.err, failure);
        assert_eq!(outcome.out, "");
        assert_eq!(git.directories(), Vec::<PathBuf>::new());
    }
}

#[test]
fn the_name_tx_selects_the_executable_and_a_marketplace_of_that_name() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    sandbox.install("tx", &borrowed(&files()));
    sandbox.install("tools", &borrowed(&files()));
    let head = sandbox.head("tx");
    let label = sandbox.label("tx", &head);
    let reported = format!("tx {label} (nothing available)\ntx {RUNNING} (nothing available)\n");
    let applied = format!(
        "{reported}tx: nothing applied\ntx: nothing applied\n  tx {RUNNING} is not newer than this tx\n"
    );
    for (mode, out) in BOTH.into_iter().zip([reported, applied]) {
        let (outcome, git) = recorded(&sandbox, &server, &named("tx", mode));
        assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{outcome:?}");
        assert_eq!(outcome.out, out);
        assert_eq!(git.directories(), [sandbox.checkout("tx")]);
    }
    let failure = unreachable(&server);
    let next = advance(&sandbox, "tx");
    let (dry, git) = recorded(&sandbox, &server, &["tx", "--dry-run"]);
    let target = sandbox.label("tx", &next);
    let moves = format!("tx {label} -> {target}\n");
    assert_eq!((dry.code, &dry.err), (1, &failure));
    assert_eq!(dry.out, moves);
    assert_eq!(git.directories(), [sandbox.checkout("tx")]);
    assert_eq!(sandbox.head("tx"), head);
    let (real, git) = recorded(&sandbox, &server, &["tx"]);
    assert_eq!((real.code, &real.err), (1, &failure));
    assert_eq!(real.out, format!("{moves}tx: updated to {target}\n"));
    assert_eq!(git.directories(), [sandbox.checkout("tx")]);
    assert_eq!(sandbox.head("tx"), next);
}

#[test]
fn a_named_marketplace_that_fails_exits_non_zero() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    unreachable(&server);
    sandbox.install("tools", &borrowed(&files()));
    let failing = Failing {
        hook: Box::new(|arguments| (arguments[0] == "fetch").then(|| "no route".to_owned())),
    };
    let mut setup = Setup::new(&sandbox, &server);
    setup.git = &failing;
    for mode in BOTH {
        let outcome = setup.run(&named("tools", mode));
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert_eq!(
            outcome.err,
            "tx: tools: cannot fetch its remote: no route\n"
        );
        assert_eq!(outcome.out, "");
    }
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn unreadable_marketplaces_are_the_only_error_whatever_is_named() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    current(&server);
    let failure = unreadable(&sandbox);
    for mode in BOTH {
        let outcome = sandbox.update(&server, &named("tools", mode));
        assert_eq!((outcome.code, &outcome.err), (1, &failure));
        assert_eq!(outcome.out, "");
    }
    assert_eq!(server.requests(), Vec::<String>::new());
    let reported = format!("tx {RUNNING} (nothing available)\n");
    let applied =
        format!("{reported}tx: nothing applied\n  tx {RUNNING} is not newer than this tx\n");
    for (mode, out) in BOTH.into_iter().zip([reported, applied]) {
        let outcome = sandbox.update(&server, &named("tx", mode));
        assert_eq!((outcome.code, &outcome.err), (1, &failure));
        assert_eq!(outcome.out, out);
    }
}
