use std::{
    cell::Cell,
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::{Command, Stdio},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use tx_market::{
    claim::Claim,
    git::{Environment, SystemGit},
};
use tx_update::{Named, Told, Updated, update_one};

use crate::{
    held::{DAY, change, held, hold, installed, server},
    support::{Failing, Hook, MANIFEST, RUNNING, Sandbox, Setup, notes, telepathic},
};

const BUSY: &str = "it is being updated or removed by another tx; run it again";
const REPLACED: &str = "it was removed or installed again meanwhile; run it again";
const ABSENT: &str = "no marketplace of that name is installed";
const ENTRY: &str = "plugins/notes/index.ts";
const MODULE: &str = "plugins/notes/module";

fn asked(sandbox: &Sandbox, hook: Hook, begin: &dyn Fn() -> bool) -> Result<Updated, Told> {
    let environment = sandbox.environment();
    let named = Named::find(&environment, "tools")?;
    update_one(&Failing { hook }, &environment, RUNNING, named, begin)
}

fn one(sandbox: &Sandbox, name: &str) -> Result<Updated, Told> {
    let environment = sandbox.environment();
    let named = Named::find(&environment, name)?;
    update_one(&SystemGit, &environment, RUNNING, named, &|| true)
}

fn answer(updated: Result<Updated, Told>) -> Result<(bool, Option<String>), String> {
    updated
        .map(|updated| {
            (
                updated.moved_to.is_some(),
                updated.detail.map(|told| told.plugin),
            )
        })
        .map_err(|told| told.plugin)
}

fn refs(sandbox: &Sandbox, name: &str) -> String {
    sandbox.git(&sandbox.checkout(name), &["for-each-ref"])
}

#[test]
fn an_update_of_one_reports_each_outcome() {
    let needing = |range: &str| notes(&format!(r#""tx": "{range}", "#));
    for kind in ["moved", "current", "edited", "invalid", "pinned", "newer"] {
        let sandbox = Sandbox::new();
        let first = installed(&sandbox);
        let next = match kind {
            "current" => first.clone(),
            "invalid" => sandbox.commit("tools", &[(MANIFEST, "{}")]),
            "newer" => sandbox.commit("tools", &[(MANIFEST, &needing("^9.0.0"))]),
            _ => change(&sandbox, "export const a = 1;"),
        };
        if kind == "edited" {
            fs::write(sandbox.checkout("tools").join(ENTRY), "mine").expect("an edit");
        }
        if kind == "pinned" {
            sandbox.tag("tools", "v1.0.0");
            sandbox.commit("tools", &[("more.ts", "")]);
            sandbox.tag("tools", "v1.1.0");
            sandbox.git(
                &sandbox.checkout("tools"),
                &[
                    "fetch",
                    "--quiet",
                    "origin",
                    "refs/tags/v1.0.0:refs/tags/v1.0.0",
                ],
            );
            assert_eq!(sandbox.market(&["pin", "tools", "v1.0.0"]).code, 0);
        }
        let updated = one(&sandbox, "tools");
        let commit = updated.as_ref().ok().map(|updated| updated.commit.clone());
        let label = |commit: &str| sandbox.label("tools", commit);
        let (expected, at) = match kind {
            "moved" => (Ok((true, None)), &next),
            "current" => (Ok((false, None)), &next),
            "edited" => (
                Err(format!(
                    "blocked: tracked files carry local modifications ({ENTRY}); commit, stash or discard them in its directory"
                )),
                &first,
            ),
            "invalid" => (
                Err(format!(
                    "{} failed validation; `tx update` in a terminal shows why",
                    label(&next)
                )),
                &first,
            ),
            "pinned" => (
                Ok((true, Some("pinned; v1.1.0 is published".to_owned()))),
                &next,
            ),
            _ => (
                Ok((
                    false,
                    Some(format!(
                        "held at {}: {} requires tx ^9.0.0",
                        label(&first),
                        label(&next)
                    )),
                )),
                &first,
            ),
        };
        let moved = answer(updated);
        assert_eq!(moved, expected, "{kind}");
        assert_eq!(&sandbox.head("tools"), at, "{kind}");
        assert_eq!(commit.as_ref(), moved.is_ok().then_some(at), "{kind}");
    }
}

#[test]
fn an_update_of_one_passes_over_a_tip_outside_its_range() {
    let sandbox = Sandbox::new();
    installed(&sandbox);
    let supported = notes(r#""version": "1.5.0", "tx": ">=3.1.0 <4.0.0", "#);
    let candidate = sandbox.commit("tools", &[(MANIFEST, &supported)]);
    let tip = notes(&format!(
        r#""version": "2.0.0", "tx": "^4.0.0", "versions": [{{"version": "1.5.0", "ref": "{candidate}", "tx": ">=3.1.0 <4.0.0"}}], "#
    ));
    sandbox.commit("tools", &[(MANIFEST, &telepathic(&tip))]);
    let detail = "2.0.0 requires tx ^4.0.0; 1.5.0 is the newest version supporting tx 3.2.0";
    assert_eq!(
        answer(one(&sandbox, "tools")),
        Ok((true, Some(detail.to_owned())))
    );
    assert_eq!(sandbox.head("tools"), candidate);
}

#[test]
fn only_an_installed_clone_can_be_asked_for() {
    let sandbox = Sandbox::new();
    installed(&sandbox);
    symlink(sandbox.author("tools"), sandbox.checkout("live")).expect("a reference");
    fs::create_dir(sandbox.checkout("bare")).expect("a directory");
    for (name, expected) in [
        ("other", ABSENT),
        (
            "live",
            "it is a live reference, which is never fetched or moved",
        ),
        (
            "bare",
            "it is neither a Git checkout nor a reference to a directory",
        ),
    ] {
        assert_eq!(answer(one(&sandbox, name)), Err(expected.to_owned()));
    }
    let nowhere = Named::find(&tx_market::git::Environment::default(), "tools");
    assert_eq!(
        nowhere.err().map(|told| told.plugin),
        Some("the marketplaces cannot be read; `tx update` in a terminal shows why".to_owned())
    );
}

#[test]
fn a_marketplace_named_tx_is_the_only_thing_updated() {
    let sandbox = Sandbox::new();
    let files = [(MANIFEST, &*notes("")), (ENTRY, "export {};")];
    for name in ["tx", "tools"] {
        sandbox.install(name, &files);
    }
    let left = (sandbox.head("tools"), refs(&sandbox, "tools"));
    change(&sandbox, "export const a = 1;");
    let next = sandbox.commit("tx", &[(ENTRY, "export const a = 1;")]);
    assert_eq!(answer(one(&sandbox, "tx")), Ok((true, None)));
    assert_eq!(sandbox.head("tx"), next);
    assert_eq!((sandbox.head("tools"), refs(&sandbox, "tools")), left);
}

#[test]
fn what_a_plugin_is_told_names_no_place() {
    let said = "fatal: https://someone@example.invalid/tools is gone";
    for refused in [
        "fetch",
        "describe",
        "status",
        "cat-file",
        "read-tree",
        "update-ref",
        "checkout",
        "approvals",
        "edited",
        "untracked",
        "index",
        "history",
        "nothing",
        "manifest",
        "pin",
    ] {
        let sandbox = Sandbox::new();
        installed(&sandbox);
        let checkout = sandbox.checkout("tools");
        let absent = "0".repeat(40);
        let needing = format!(
            r#""version": "2.0.0", "tx": "^9.0.0", "versions": [{{"version": "1.0.0", "tx": "^3.0.0", "ref": "{absent}"}}], "#
        );
        let history = matches!(refused, "history" | "nothing");
        if refused == "nothing" {
            let broken = sandbox.commit("tools", &[(MANIFEST, &notes(r#""tx": "^8.0.0", "#))]);
            sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
            sandbox.git(&checkout, &["checkout", "--quiet", "--detach", &broken]);
        }
        let manifest = notes(if history { &needing } else { "" });
        sandbox.commit("tools", &[(MANIFEST, &manifest), ("more.ts", "")]);
        change(&sandbox, "export const a = 1;");
        match refused {
            "approvals" => {
                let approvals = sandbox.path("data/tx/approvals");
                fs::create_dir_all(&approvals).expect("a directory");
                fs::write(approvals.join("tools.json"), "{").expect("a record");
            }
            "edited" => fs::write(checkout.join(ENTRY), "mine").expect("an edit"),
            "untracked" => fs::write(checkout.join("more.ts"), "mine").expect("a file"),
            "manifest" => {
                let declared = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts", "capabilities": {"fatal: https://someone@example.invalid/tools is gone": true}}]}"#;
                sandbox.commit("tools", &[(MANIFEST, declared)]);
            }
            "pin" => {
                sandbox.git(&checkout, &["config", "tx.pin", said]);
            }
            "index" => fs::write(checkout.join(".git/index.lock"), "").expect("a lock"),
            _ => {}
        }
        let command = refused.to_owned();
        let updated = asked(
            &sandbox,
            Box::new(move |arguments| (arguments[0] == command).then(|| said.to_owned())),
            &|| true,
        );
        let told = match updated {
            Ok(updated) => {
                assert!(matches!(refused, "approvals" | "history"), "{refused}");
                updated.detail.expect("a detail")
            }
            Err(told) => told,
        };
        let root = sandbox.path("");
        let root = root.to_str().expect("a path");
        for place in ["example.invalid", "fatal", root] {
            assert!(!told.plugin.contains(place), "{refused}: {told:?}");
        }
        assert!(!told.plugin.is_empty(), "{refused}");
        if history {
            let hidden = "a version it names for this tx cannot be used; `tx update` in a terminal";
            assert!(told.plugin.contains(hidden), "{told:?}");
            assert!(told.terminal.contains(&absent), "{told:?}");
        } else {
            assert!(
                [said, root]
                    .iter()
                    .any(|place| told.terminal.contains(place)),
                "{refused}: {told:?}"
            );
        }
    }
}

#[test]
fn a_tag_is_named_in_the_terminal_and_never_to_a_plugin() {
    let tag = "home/user/x";
    let needing = notes(r#""tx": "^9.0.0", "#);
    for (kind, terminal) in [
        ("invalid", format!("{tag} failed validation")),
        ("unread", format!("cannot retrieve the files of {tag}")),
        ("untracked", format!("in the way of {tag};")),
        ("rewritten", format!("is not an ancestor of {tag};")),
        ("newer", format!(": {tag} requires tx ^9.0.0")),
    ] {
        let sandbox = Sandbox::new();
        installed(&sandbox);
        let checkout = sandbox.checkout("tools");
        let author = sandbox.author("tools");
        if kind == "rewritten" {
            sandbox.git(&author, &["commit", "--quiet", "--amend", "-m", "again"]);
            sandbox.git(&author, &["push", "--quiet", "--force", "origin", "main"]);
        }
        let next = match kind {
            "rewritten" => sandbox.head_of_author("tools"),
            "invalid" => sandbox.commit("tools", &[(MANIFEST, "{}")]),
            "newer" => sandbox.commit("tools", &[(MANIFEST, &needing)]),
            _ => sandbox.commit("tools", &[("more.ts", "")]),
        };
        sandbox.tag("tools", tag);
        sandbox.git(
            &checkout,
            &[
                "fetch",
                "--quiet",
                "origin",
                &format!("refs/tags/{tag}:refs/tags/{tag}"),
            ],
        );
        if !matches!(kind, "rewritten" | "newer") {
            assert_eq!(sandbox.market(&["pin", "tools", tag]).code, 0);
        }
        if kind == "untracked" {
            fs::write(checkout.join("more.ts"), "mine").expect("a file");
        }
        let hook: Hook = Box::new(move |arguments| {
            (kind == "unread" && matches!(arguments[0].as_str(), "sparse-checkout" | "read-tree"))
                .then(|| "it is gone".to_owned())
        });
        let told = match asked(&sandbox, hook, &|| true) {
            Ok(updated) => updated.detail.expect("a detail"),
            Err(told) => told,
        };
        assert!(told.terminal.contains(&terminal), "{kind}: {told:?}");
        assert!(!told.plugin.contains(tag), "{kind}: {told:?}");
        assert!(told.plugin.contains(&next[..7]), "{kind}: {told:?}");
    }
}

#[test]
fn a_staged_rename_is_told_as_the_two_paths_it_touches() {
    let sandbox = Sandbox::new();
    let first = installed(&sandbox);
    change(&sandbox, "export const a = 1;");
    let checkout = sandbox.checkout("tools");
    sandbox.git(&checkout, &["mv", ENTRY, "plugins/notes/moved.ts"]);
    let told = one(&sandbox, "tools").expect_err("a refusal");
    let blocked = |place: &str| {
        format!(
            "blocked: tracked files carry local modifications ({ENTRY}, plugins/notes/moved.ts); commit, stash or discard them in {place}"
        )
    };
    assert_eq!(told.plugin, blocked("its directory"));
    assert_eq!(told.terminal, blocked(&checkout.display().to_string()));
    assert_eq!(sandbox.head("tools"), first);
}

#[test]
fn a_move_whose_hook_fails_afterwards_is_done() {
    let sandbox = Sandbox::new();
    installed(&sandbox);
    let next = change(&sandbox, "export const a = 1;");
    let path = env::var_os("PATH").expect("a path");
    let program = env::split_paths(&path)
        .map(|directory| directory.join("false"))
        .find(|program| program.is_file())
        .expect("the program");
    let checkout = sandbox.checkout("tools");
    let hooks = checkout.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("a directory");
    symlink(program, hooks.join("post-checkout")).expect("a hook");
    let updated = one(&sandbox, "tools").expect("an answer");
    assert_eq!(updated.commit, next);
    assert!(updated.moved_to.is_some());
    assert_eq!(sandbox.head("tools"), next);
    assert_eq!(
        fs::read_to_string(checkout.join(ENTRY)).expect("the entry"),
        "export const a = 1;"
    );
}

#[test]
fn an_update_is_turned_away_while_another_runs() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    hold(&sandbox, 8 * DAY);
    let files = [(MANIFEST, &*notes("")), (ENTRY, "export {};")];
    for name in ["early", "zeal"] {
        sandbox.install(name, &files);
        sandbox.commit(name, &[(ENTRY, "export const a = 1;")]);
    }
    change(&sandbox, "export const a = 1;");
    let other = Claim::of(&sandbox.checkout("tools")).expect("a claim");
    other.take().expect("the lock");
    assert_eq!(sandbox.update(&server, &["--dry-run"]).code, 0);
    let left = (sandbox.head("tools"), refs(&sandbox, "tools"));
    assert_eq!(answer(one(&sandbox, "tools")), Err(BUSY.to_owned()));
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 1);
    assert_eq!(outcome.err, format!("tx: tools: {BUSY}\n"));
    for name in ["early", "zeal"] {
        assert_eq!(sandbox.head(name), sandbox.head_of_author(name));
    }
    assert_eq!((sandbox.head("tools"), refs(&sandbox, "tools")), left);
    drop(other);
    assert_eq!(answer(one(&sandbox, "tools")), Ok((true, None)));
    assert_eq!(held(&sandbox).len(), 1);
}

#[test]
fn an_update_that_could_not_be_gathered_lets_go_only_under_the_lock() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    hold(&sandbox, 8 * DAY);
    fs::remove_dir_all(sandbox.path("remotes/tools.git")).expect("no remote");
    let other = Claim::of(&sandbox.checkout("tools")).expect("a claim");
    other.take().expect("the lock");
    assert_eq!(sandbox.update(&server, &["tools"]).code, 1);
    assert_eq!(held(&sandbox).len(), 1);
    drop(other);
    assert_eq!(
        answer(one(&sandbox, "tools")),
        Err("its remote could not be read; `tx update` in a terminal shows why".to_owned())
    );
    assert_eq!(held(&sandbox).len(), 0);
}

#[test]
fn a_clone_that_cannot_be_locked_is_not_updated() {
    let sandbox = Sandbox::new();
    let server = server();
    installed(&sandbox);
    let git = sandbox.checkout("tools").join(".git");
    fs::set_permissions(&git, fs::Permissions::from_mode(0o000)).expect("sealed");
    let outcome = sandbox.update(&server, &["tools"]);
    let refused = answer(one(&sandbox, "tools"));
    fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).expect("open");
    let expected = "its .git directory cannot be locked: ";
    assert!(
        outcome.err.starts_with(&format!("tx: tools: {expected}")),
        "{outcome:?}"
    );
    assert!(refused.is_err_and(|told| told.starts_with(expected)));
}

#[test]
fn an_abandoned_update_leaves_the_marketplace_as_it_was() {
    for kind in ["moved", "current", "edited"] {
        let sandbox = Sandbox::new();
        let first = installed(&sandbox);
        hold(&sandbox, 8 * DAY);
        if kind != "current" {
            change(&sandbox, "export const a = 1;");
        }
        if kind == "edited" {
            fs::write(sandbox.checkout("tools").join(ENTRY), "mine").expect("an edit");
        }
        let updated = asked(&sandbox, Box::new(|_| None), &|| false);
        assert_eq!(
            answer(updated),
            Err("what asked for the update has ended".to_owned()),
            "{kind}"
        );
        assert_eq!(sandbox.head("tools"), first);
        assert_eq!(held(&sandbox).len(), 1, "{kind}");
    }
}

fn at_the_fetch(act: impl Fn() + 'static) -> Hook {
    Box::new(move |arguments| {
        if arguments[0] == "fetch" {
            act();
        }
        None
    })
}

#[test]
fn an_update_starts_from_the_commit_it_finds_under_the_lock() {
    let sandbox = Rc::new(Sandbox::new());
    installed(&sandbox);
    let next = change(&sandbox, "export const a = 1;");
    let other = Rc::clone(&sandbox);
    let hook = at_the_fetch(move || {
        let checkout = other.checkout("tools");
        other.git(&checkout, &["fetch", "--quiet", "origin"]);
        let next = other.head_of_author("tools");
        other.git(&checkout, &["checkout", "--quiet", "--detach", &next]);
    });
    let updated = asked(&sandbox, hook, &|| true).expect("an answer");
    assert_eq!((updated.commit, updated.moved_to), (next, None));
    assert_eq!(held(&sandbox), Vec::new());
}

#[test]
fn a_marketplace_removed_or_installed_again_meanwhile_is_left_alone() {
    let server = server();
    for again in [false, true] {
        for alone in [false, true] {
            let sandbox = Rc::new(Sandbox::new());
            let first = installed(&sandbox);
            change(&sandbox, "export const a = 1;");
            let other = Rc::clone(&sandbox);
            let hook = at_the_fetch(move || {
                let checkout = other.checkout("tools");
                let away = other.path("away");
                fs::rename(&checkout, &away).expect("the marketplace goes");
                if again {
                    let [from, to] = [&away, &checkout].map(|path| path.display().to_string());
                    other.git(&away, &["clone", "--quiet", &from, &to]);
                    hold(&other, 8 * DAY);
                } else {
                    fs::create_dir(&checkout).expect("a directory to run in");
                }
            });
            if alone {
                let updated = asked(&sandbox, hook, &|| true);
                assert_eq!(answer(updated), Err(ABSENT.to_owned()), "{again}");
            } else {
                let failing = Failing { hook };
                let mut setup = Setup::new(&sandbox, &server);
                setup.git = &failing;
                assert_eq!(setup.run(&["tools"]).code, 1, "{again}");
            }
            if again {
                assert_eq!(sandbox.head("tools"), first);
                assert_eq!(held(&sandbox).len(), 1);
            }
        }
    }
}

#[test]
fn a_marketplace_replaced_while_an_earlier_one_is_fetched_is_not_fetched() {
    let server = server();
    for kind in ["cloned", "referenced", "removed"] {
        let sandbox = Rc::new(Sandbox::new());
        sandbox.install("alpha", &[(MANIFEST, &notes("")), (ENTRY, "export {};")]);
        let alpha = sandbox.commit("alpha", &[(ENTRY, "export const a = 1;")]);
        let first = installed(&sandbox);
        change(&sandbox, "export const a = 1;");
        let fetches = Rc::new(Cell::new(0));
        let (other, counted) = (Rc::clone(&sandbox), Rc::clone(&fetches));
        let after = Rc::new(Cell::new(String::new()));
        let kept = Rc::clone(&after);
        let hook = at_the_fetch(move || {
            counted.set(counted.get() + 1);
            if counted.get() > 1 {
                return;
            }
            let checkout = other.checkout("tools");
            let away = other.path("work/tools");
            let url = other.git(&checkout, &["remote", "get-url", "origin"]);
            fs::rename(&checkout, &away).expect("the marketplace goes");
            match kind {
                "cloned" => {
                    let [from, to] = [&away, &checkout].map(|path| path.display().to_string());
                    other.git(&away, &["clone", "--quiet", &from, &to]);
                    other.git(&checkout, &["remote", "set-url", "origin", &url]);
                }
                "referenced" => symlink(&away, &checkout).expect("a live reference"),
                _ => return,
            }
            hold(&other, 8 * DAY);
            kept.set(refs(&other, "tools"));
        });
        let failing = Failing { hook };
        let mut setup = Setup::new(&sandbox, &server);
        setup.git = &failing;
        let outcome = setup.run(&[]);
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert_eq!(outcome.err, format!("tx: tools: {REPLACED}\n"), "{kind}");
        assert!(!outcome.out.contains("tools"), "{outcome:?}");
        assert_eq!(sandbox.head("alpha"), alpha, "{kind}");
        assert_eq!(fetches.get(), 1, "{kind}");
        if kind == "removed" {
            assert!(!sandbox.checkout("tools").exists());
        } else {
            assert_eq!(sandbox.head("tools"), first, "{kind}");
            assert_eq!(refs(&sandbox, "tools"), after.take(), "{kind}");
        }
    }
}

#[test]
fn an_index_lock_left_behind_blocks_with_its_remedy() {
    let sandbox = Sandbox::new();
    let server = server();
    let first = installed(&sandbox);
    change(&sandbox, "export const a = 1;");
    let checkout = sandbox.checkout("tools");
    let lock = checkout.join(".git/index.lock");
    fs::write(&lock, "").expect("a lock");
    let blocked = |place: &str| {
        format!(
            "blocked: another Git is at work in it, or was killed there; if none is running, delete .git/index.lock in {place}"
        )
    };
    let place = checkout.display().to_string();
    assert_eq!(
        sandbox.update(&server, &["tools"]).err,
        format!("tx: tools: {}\n", blocked(&place))
    );
    assert_eq!(
        answer(one(&sandbox, "tools")),
        Err(blocked("its directory"))
    );
    assert_eq!(sandbox.head("tools"), first);
    fs::remove_file(&lock).expect("the lock is still there");
    assert_eq!(answer(one(&sandbox, "tools")), Ok((true, None)));
}

#[test]
fn a_submodule_is_left_alone() {
    for pinned in [false, true] {
        let sandbox = Sandbox::new();
        let part = sandbox.remote("part", &[("a.ts", "")]);
        let first = sandbox.head_of_author("part");
        let second = sandbox.commit("part", &[("b.ts", "")]);
        fs::write(
            sandbox.path("gitconfig"),
            "[protocol \"file\"]\n\tallow = always\n",
        )
        .expect("a Git configuration");
        let url = sandbox.remote("tools", &[(MANIFEST, &notes("")), (ENTRY, "")]);
        let author = sandbox.author("tools");
        sandbox.git(&author, &["submodule", "--quiet", "add", &part, MODULE]);
        sandbox.git(&author.join(MODULE), &["checkout", "--quiet", &first]);
        let start = sandbox.commit("tools", &[]);
        let mut arguments = vec!["add", "--approve", &url];
        if pinned {
            arguments.push("--full");
        }
        assert_eq!(sandbox.market(&arguments).code, 0);
        let checkout = sandbox.checkout("tools");
        sandbox.git(&checkout, &["submodule", "--quiet", "update", "--init"]);
        sandbox.git(&checkout, &["config", "submodule.recurse", "true"]);
        sandbox.git(&author.join(MODULE), &["checkout", "--quiet", &second]);
        sandbox.commit("tools", &[]);
        fs::rename(sandbox.path("remotes/part.git"), sandbox.path("gone")).expect("no remote");
        let move_to = |target: &str| {
            if pinned {
                let back = format!("{start}:main");
                sandbox.git(&author, &["push", "--quiet", "--force", "origin", &back]);
                sandbox.git(&checkout, &["config", "tx.pin", target]);
            }
            let fetched = Rc::new(Cell::new(false));
            let (noted, commit) = (Rc::clone(&fetched), target.to_owned());
            let hook: Hook = Box::new(move |arguments| {
                noted.set(noted.get() || arguments[0] == "fetch" && arguments.contains(&commit));
                None
            });
            let updated = answer(asked(&sandbox, hook, &|| true));
            assert_eq!(fetched.get(), pinned);
            updated.map(|(moved, _)| {
                assert!(moved);
                assert_eq!(sandbox.head("tools"), target);
            })
        };
        let module = checkout.join(MODULE);
        let left = || sandbox.git(&module, &["rev-parse", "HEAD"]);
        assert_eq!(move_to(&sandbox.head_of_author("tools")), Ok(()));
        assert_eq!(left(), first);
        let staged = format!("160000,{second},{MODULE}");
        sandbox.git(
            &checkout,
            &[
                "update-index",
                "--cacheinfo",
                &format!("160000,{first},{MODULE}"),
            ],
        );
        assert_eq!(
            move_to(&change(&sandbox, "export const b = 1;")),
            Err(format!(
                "blocked: tracked files carry local modifications ({MODULE}); commit, stash or discard them in its directory"
            ))
        );
        sandbox.git(&checkout, &["update-index", "--cacheinfo", &staged]);
        assert_eq!(move_to(&change(&sandbox, "export const a = 1;")), Ok(()));
        assert_eq!(left(), first);
        sandbox.git(&author, &["rm", "--quiet", "--force", MODULE]);
        assert_eq!(move_to(&sandbox.commit("tools", &[])), Ok(()));
        assert!(module.join("a.ts").is_file());
        let head = sandbox.head("tools");
        for path in [MODULE.to_owned(), format!("{MODULE}/within.ts")] {
            let target = sandbox.commit("tools", &[(&path, "")]);
            let label = |commit: &str| sandbox.label("tools", commit);
            let refused = move_to(&target);
            assert_eq!(
                refused,
                Err(format!(
                    "blocked: the untracked {MODULE}/ in the way of {}; move or remove it in its directory",
                    label(&target)
                ))
            );
            sandbox.git(&author, &["rm", "--quiet", "-r", MODULE]);
        }
        sandbox.git(&author, &["reset", "--quiet", "--hard", &head]);
        sandbox.git(&author, &["checkout", "--quiet", "HEAD~1", "--", "."]);
        assert_eq!(move_to(&sandbox.commit("tools", &[])), Ok(()));
        assert_eq!(left(), first);
    }
}

const PIPED: &str = "export const todo = 1;";

fn until(mut reached: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    while !reached() {
        assert!(Instant::now() < end, "it did not happen in time");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_move_outlives_the_process_that_began_it() {
    if env::var_os("TX_TEST_UPDATES").is_some() {
        let environment: Environment = env::vars_os().collect();
        let named = Named::find(&environment, "tools").expect("installed");
        drop(update_one(
            &SystemGit,
            &environment,
            RUNNING,
            named,
            &|| true,
        ));
        return;
    }
    let sandbox = Sandbox::new();
    let first = installed(&sandbox);
    let checkout = sandbox.checkout("tools");
    let entry = "plugins/todo/index.ts";
    let two = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts"}, {"name": "todo", "entry": "plugins/todo/index.ts"}]}"#;
    let next = sandbox.commit("tools", &[(MANIFEST, two), (entry, PIPED)]);
    let pipe = checkout.join("plugins/todo/.gitattributes");
    fs::create_dir(checkout.join("plugins/todo")).expect("a directory");
    let made = Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo runs").success());
    let mut updating = Command::new(env::current_exe().expect("this program"))
        .args(["--exact", "one::a_move_outlives_the_process_that_began_it"])
        .env_clear()
        .envs(sandbox.environment().iter())
        .env("TX_TEST_UPDATES", "1")
        .current_dir(sandbox.path("work"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("another process");
    let mut runs = || updating.try_wait().expect("its state").is_none();
    until(|| {
        assert!(runs(), "it ended before the move");
        !held(&sandbox).is_empty() && checkout.join(".git/index.lock").exists()
    });
    updating.kill().expect("it ends");
    updating.wait().expect("it has ended");
    assert_eq!(answer(one(&sandbox, "tools")), Err(BUSY.to_owned()));
    assert_eq!(sandbox.head("tools"), first);
    let written = pipe.clone();
    let writing = thread::spawn(move || fs::write(written, "\n"));
    until(|| sandbox.head("tools") == next);
    let written = writing.join().expect("no panic");
    written.expect("the move goes on");
    fs::remove_file(&pipe).expect("the pipe goes");
    assert_eq!(
        fs::read_to_string(checkout.join(entry)).expect("the entry"),
        PIPED
    );
    let again = Claim::of(&checkout).expect("a claim");
    until(|| again.take().is_ok());
    drop(again);
    assert_eq!(answer(one(&sandbox, "tools")), Ok((false, None)));
}
