use std::{
    cell::Cell,
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::support::{Failing, MANIFEST, RUNNING, Sandbox, Server, Setup, notes};

pub const DAY: u64 = 24 * 60 * 60;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a time after 1970")
        .as_secs()
}

pub fn server() -> Server {
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    server
}

pub fn installed(sandbox: &Sandbox) -> String {
    sandbox.install(
        "tools",
        &[
            (MANIFEST, &notes("")),
            ("plugins/notes/index.ts", "export {};"),
        ],
    );
    sandbox.head("tools")
}

pub fn change(sandbox: &Sandbox, text: &str) -> String {
    sandbox.commit("tools", &[("plugins/notes/index.ts", text)])
}

pub fn held(sandbox: &Sandbox) -> Vec<(u64, String)> {
    sandbox
        .git(
            &sandbox.checkout("tools"),
            &[
                "for-each-ref",
                "--format=%(refname:lstrip=3) %(objectname)",
                "refs/tx/held/",
            ],
        )
        .lines()
        .map(|line| {
            let (name, object) = line.split_once(' ').expect("a name and an object");
            let (time, commit) = name.split_once('-').expect("a time and a commit");
            assert_eq!(commit, object);
            (time.parse().expect("a time"), commit.to_owned())
        })
        .collect()
}

pub fn hold(sandbox: &Sandbox, age: u64) -> String {
    let commit = sandbox.head("tools");
    let name = format!("refs/tx/held/{}-{commit}", now() - age);
    sandbox.git(&sandbox.checkout("tools"), &["update-ref", &name, &commit]);
    commit
}

#[test]
fn an_update_keeps_the_commit_it_left() {
    let sandbox = Sandbox::new();
    let server = server();
    let first = installed(&sandbox);
    let second = change(&sandbox, "export const a = 1;");
    let before = now();
    assert_eq!(sandbox.update(&server, &["tools"]).code, 0);
    let after = now();
    let kept = held(&sandbox);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!((before..=after).contains(&kept[0].0), "{kept:?}");
    assert_eq!(kept[0].1, first);
    assert_eq!(sandbox.head("tools"), second);
}

#[test]
fn a_commit_left_by_a_rewritten_branch_survives_a_collection() {
    let sandbox = Sandbox::new();
    let server = server();
    let url = sandbox.remote(
        "tools",
        &[
            (MANIFEST, &notes("")),
            ("plugins/notes/index.ts", "export {};"),
        ],
    );
    let left = change(&sandbox, "export const a = 1;");
    assert_eq!(
        sandbox
            .market(&["add", "--approve", "--full", &format!("{url}@main")])
            .code,
        0
    );
    let author = sandbox.author("tools");
    sandbox.git(&author, &["reset", "--quiet", "--hard", "HEAD~1"]);
    let rewritten = change(&sandbox, "export const b = 1;");
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("tools"), rewritten);
    let checkout = sandbox.checkout("tools");
    sandbox.git(&checkout, &["reflog", "expire", "--expire=now", "--all"]);
    sandbox.git(&checkout, &["gc", "--quiet", "--prune=now"]);
    assert_eq!(
        sandbox.git(
            &checkout,
            &["show", &format!("{left}:plugins/notes/index.ts")]
        ),
        "export const a = 1;"
    );
    assert_eq!(held(&sandbox)[0].1, left);
}

#[test]
fn a_commit_is_let_go_by_the_first_update_after_its_time() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    let checkout = sandbox.checkout("tools");
    hold(&sandbox, 8 * DAY);
    hold(&sandbox, 6 * DAY);
    sandbox.git(&checkout, &["update-ref", "refs/tx/held/other", "HEAD"]);
    let dry = sandbox.update(&server, &["--dry-run", "tools"]);
    assert_eq!(dry.code, 0, "{dry:?}");
    let refs = || sandbox.git(&checkout, &["for-each-ref", "refs/tx/held/"]);
    assert_eq!(refs().lines().count(), 3);
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.ends_with("tools: nothing applied\n"));
    assert_eq!(refs().lines().count(), 2);
    sandbox.git(&checkout, &["update-ref", "-d", "refs/tx/held/other"]);
    let kept = held(&sandbox);
    assert_eq!(kept.len(), 1);
    assert!(kept[0].0 > now() - 7 * DAY);
}

#[test]
fn every_outcome_of_an_update_lets_commits_go() {
    for (outcome, code, said) in [
        ("moved", 0, "tools: updated to "),
        ("blocked", 1, "tools: blocked: "),
        ("invalid", 1, " failed validation: "),
        ("unfetched", 1, "tools: cannot fetch its remote: "),
    ] {
        let sandbox = Sandbox::new();
        let server = server();
        installed(&sandbox);
        hold(&sandbox, 8 * DAY);
        change(&sandbox, "export const a = 1;");
        match outcome {
            "blocked" => fs::write(
                sandbox.checkout("tools").join("plugins/notes/index.ts"),
                "edited",
            )
            .expect("an edit"),
            "invalid" => {
                sandbox.commit("tools", &[(MANIFEST, "{")]);
            }
            "unfetched" => {
                fs::remove_dir_all(sandbox.path("remotes/tools.git")).expect("no remote");
            }
            _ => {}
        }
        let ran = sandbox.update(&server, &["tools"]);
        assert_eq!(ran.code, code, "{outcome}: {ran:?}");
        assert!(
            format!("{}{}", ran.out, ran.err).contains(said),
            "{outcome}: {ran:?}"
        );
        let kept = held(&sandbox);
        assert_eq!(kept.len(), usize::from(outcome == "moved"), "{outcome}");
        assert!(kept.iter().all(|(time, _)| *time > now() - DAY));
    }
}

#[test]
fn letting_go_that_fails_does_not_fail_the_update() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    hold(&sandbox, 8 * DAY);
    let next = change(&sandbox, "export const a = 1;");
    let failing = Failing {
        hook: Box::new(|arguments| {
            arguments
                .starts_with(&["update-ref".to_owned(), "-d".to_owned()])
                .then(|| "locked".to_owned())
        }),
    };
    let mut setup = Setup::new(&sandbox, &server);
    setup.git = &failing;
    let outcome = setup.run(&["tools"]);
    assert_eq!((outcome.code, outcome.err.as_str()), (0, ""));
    assert_eq!(sandbox.head("tools"), next);
    assert_eq!(held(&sandbox).len(), 2);
    assert_eq!(sandbox.update(&server, &["tools"]).code, 0);
    assert_eq!(held(&sandbox).len(), 1);
}

#[test]
fn one_commit_that_cannot_be_let_go_does_not_keep_the_others() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    for age in [10, 9, 8] {
        hold(&sandbox, age * DAY);
    }
    let failures = Cell::new(1);
    let failing = Failing {
        hook: Box::new(move |arguments| {
            (arguments.starts_with(&["update-ref".to_owned(), "-d".to_owned()])
                && failures.replace(0) > 0)
                .then(|| "locked".to_owned())
        }),
    };
    let mut setup = Setup::new(&sandbox, &server);
    setup.git = &failing;
    assert_eq!(setup.run(&["tools"]).code, 0);
    let kept = held(&sandbox);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].0 < now() - 9 * DAY, "{kept:?}");
}

#[test]
fn a_commit_that_cannot_be_kept_is_not_left() {
    let sandbox = Sandbox::new();
    let server = server();
    let head = installed(&sandbox);
    change(&sandbox, "export const a = 1;");
    let failing = Failing {
        hook: Box::new(|arguments| (arguments[0] == "update-ref").then(|| "read-only".to_owned())),
    };
    let mut setup = Setup::new(&sandbox, &server);
    setup.git = &failing;
    let outcome = setup.run(&["tools"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(outcome.err, "tx: tools: read-only\n");
    assert_eq!(sandbox.head("tools"), head);
}

#[test]
fn removal_ends_the_keeping() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    change(&sandbox, "export const a = 1;");
    assert_eq!(sandbox.update(&server, &["tools"]).code, 0);
    assert_eq!(held(&sandbox).len(), 1);
    assert_eq!(sandbox.market(&["remove", "tools"]).code, 0);
    let url = format!("file://{}", sandbox.path("remotes/tools.git").display());
    assert_eq!(sandbox.market(&["add", "--approve", &url]).code, 0);
    assert_eq!(held(&sandbox), Vec::new());
}

#[test]
fn an_installed_commit_that_would_not_validate_is_not_revalidated() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    fs::remove_file(sandbox.author("tools").join("plugins/notes/index.ts")).expect("removed");
    let broken = sandbox.commit("tools", &[]);
    let checkout = sandbox.checkout("tools");
    sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
    sandbox.git(&checkout, &["checkout", "--quiet", "--detach", &broken]);
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.out.ends_with("tools: nothing applied\n"));
}
