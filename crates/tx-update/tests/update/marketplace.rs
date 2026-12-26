use std::{
    cell::{Cell, RefCell},
    fs,
    os::unix::fs::symlink,
    path::Path,
    rc::Rc,
};

use tx_market::{
    git::{Environment, SystemGit},
    launch::Offering,
    library::Library,
    manifest::Manifest,
    provided::Graph,
    store::Store,
};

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

struct Watched {
    git: Failing,
    calls: Rc<RefCell<Vec<Vec<String>>>>,
}

fn watched(hook: impl Fn(&[String]) -> Option<String> + 'static) -> Watched {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    Watched {
        git: Failing {
            hook: Box::new(move |arguments| {
                recorded.borrow_mut().push(arguments.to_vec());
                hook(arguments)
            }),
        },
        calls,
    }
}

impl Watched {
    fn called(&self, command: &str) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|arguments| arguments[0] == command)
            .count()
    }

    fn update(&self, sandbox: &Sandbox, server: &Server) -> crate::support::Outcome {
        let mut setup = Setup::new(sandbox, server);
        setup.git = &self.git;
        setup.run(&["tools"])
    }
}

fn retrieved(full: bool, files: &[(&str, &str)]) -> Sandbox {
    let sandbox = Sandbox::new();
    let url = sandbox.remote("tools", files);
    let mut arguments = vec!["add", "--approve"];
    if full {
        arguments.push("--full");
    }
    arguments.push(&url);
    assert_eq!(sandbox.market(&arguments).code, 0);
    sandbox
}

fn link(sandbox: &Sandbox, target: &str, path: &str) {
    let path = sandbox.author("tools").join(path);
    fs::create_dir_all(path.parent().expect("a parent")).expect("parent directories");
    drop(fs::remove_file(&path));
    symlink(target, path).expect("a link");
}

#[test]
fn a_target_that_fails_validation_is_never_checked_out() {
    let entry = "plugins[0].entry \"plugins/notes/index.ts\"";
    for (kind, cause) in [
        ("json", "must be a JSON object".to_owned()),
        ("absent", format!("{entry}: does not resolve to a file")),
        ("nowhere", format!("{entry}: does not resolve to a file")),
        ("repository", format!("{entry}: does not resolve to a file")),
        ("cycle", format!("{entry}: does not resolve to a file")),
        (
            "outside",
            format!("{entry}: resolves outside the marketplace"),
        ),
        (
            "climbing",
            format!("{entry}: resolves outside the marketplace"),
        ),
        ("within", format!("{entry}: does not resolve to a file")),
        ("directory", format!("{entry}: is not a regular file")),
        (
            "slash",
            "plugins[0].entry \"assets/big.bin/\": does not resolve to a file".to_owned(),
        ),
        (
            "manifest",
            ".tx/config.json: resolves outside the marketplace".to_owned(),
        ),
    ] {
        for full in [false, true] {
            let sandbox = retrieved(full, &borrowed(&files(&notes(""))));
            let server = server();
            let head = sandbox.head("tools");
            let index = "plugins/notes/index.ts";
            let mut changed = Vec::new();
            match kind {
                "json" => changed.push((MANIFEST, "[]")),
                "absent" => {
                    fs::remove_file(sandbox.author("tools").join(index)).expect("removed");
                }
                "nowhere" => link(&sandbox, "gone.ts", index),
                "repository" => link(&sandbox, "../../.git/config", index),
                "cycle" => link(&sandbox, "index.ts", index),
                "outside" => link(&sandbox, "/etc/passwd", index),
                "climbing" => link(&sandbox, "../../../tools/assets/big.bin", index),
                "within" => link(&sandbox, "../../assets/big.bin/../big.bin", index),
                "directory" => link(&sandbox, "../../assets", index),
                "slash" => changed.push((
                    MANIFEST,
                    r#"{"plugins": [{"name": "notes", "entry": "assets/big.bin/"}]}"#,
                )),
                _ => link(&sandbox, "/etc/passwd", MANIFEST),
            }
            let target = sandbox.commit("tools", &changed);
            let watched = watched(|_| None);
            let outcome = watched.update(&sandbox, &server);
            assert_eq!(outcome.code, 1, "{kind}: {outcome:?}");
            assert_eq!(
                outcome.err,
                format!(
                    "tx: tools: {} failed validation: invalid manifest .tx/config.json: {cause}\n",
                    sandbox.label("tools", &target)
                ),
                "{kind}"
            );
            for command in ["checkout", "sparse-checkout", "read-tree", "update-ref"] {
                assert_eq!(watched.called(command), 0, "{kind}: {command}");
            }
            assert_eq!(sandbox.head("tools"), head);
        }
    }
}

#[test]
fn a_target_whose_manifest_cannot_be_read_fails() {
    let sandbox = retrieved(false, &borrowed(&files(&notes(""))));
    let server = server();
    sandbox.commit("tools", &[("plugins/notes/index.ts", "")]);
    let unread = watched(|arguments| (arguments[0] == "cat-file").then(|| "broken".to_owned()));
    let outcome = unread.update(&sandbox, &server);
    assert!(
        outcome.err.ends_with(
            "failed validation: invalid manifest .tx/config.json: .tx/config.json: cannot be read: broken\n"
        ),
        "{outcome:?}"
    );
    link(&sandbox, "../moved.json", MANIFEST);
    sandbox.commit("tools", &[("moved.json", &notes(""))]);
    let linked = unread.update(&sandbox, &server);
    assert!(
        linked.err.ends_with("cannot be read: broken\n"),
        "{linked:?}"
    );
    fs::remove_file(sandbox.author("tools").join(MANIFEST)).expect("removed");
    sandbox.commit("tools", &[]);
    let absent = sandbox.update(&server, &["tools"]);
    assert!(
        absent
            .err
            .ends_with("failed validation: no manifest at .tx/config.json\n"),
        "{absent:?}"
    );
}

#[test]
fn every_file_a_target_needs_is_there_before_the_move() {
    for linked in [false, true] {
        let sandbox = retrieved(false, &borrowed(&files(&notes(""))));
        let server = server();
        let two = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts"}, {"name": "todo", "entry": "plugins/todo/index.ts"}]}"#;
        if linked {
            link(&sandbox, "../../assets/todo.ts", "plugins/todo/index.ts");
        } else {
            sandbox.commit("tools", &[("plugins/todo/index.ts", "export {};")]);
        }
        let next = sandbox.commit(
            "tools",
            &[
                (MANIFEST, two),
                ("plugins/notes/index.ts", "export const a = 1;"),
                ("plugins/todo/more.ts", "export const b = 1;"),
                ("plugins/shared.ts", "export const c = 1;"),
                ("assets/todo.ts", "export {};"),
            ],
        );
        let (remote, away) = (sandbox.path("remotes/tools.git"), sandbox.path("away.git"));
        let watched = watched(move |arguments| {
            if arguments[0] == "checkout" {
                fs::rename(&remote, &away).expect("the remote goes away");
            }
            None
        });
        let outcome = watched.update(&sandbox, &server);
        assert_eq!(outcome.code, 0, "{outcome:?}");
        assert_eq!(watched.called("checkout"), 1);
        assert_eq!(sandbox.head("tools"), next);
        let checkout = sandbox.checkout("tools");
        assert!(Manifest::load(&checkout).is_ok());
        for path in ["plugins/todo/more.ts", "plugins/shared.ts"] {
            assert!(checkout.join(path).is_file(), "{path}");
        }
        assert_eq!(checkout.join("assets/big.bin").exists(), linked);
        assert_eq!(
            sandbox.git(&checkout, &["status", "--porcelain"]),
            "",
            "{linked}"
        );
        let staged = fs::read_dir(sandbox.path("data/tx/marketplaces"))
            .expect("the marketplaces")
            .count();
        assert_eq!(staged, 1);
    }
}

#[test]
fn a_target_with_linked_files_is_accepted() {
    for full in [false, true] {
        for kind in [
            "manifest",
            "entry",
            "directory",
            "dotted",
            "climbing",
            "inner",
            "chained",
            "newline",
            "spaced",
        ] {
            let sandbox = retrieved(full, &borrowed(&files(&notes(""))));
            let server = server();
            let entry =
                |path: &str| format!(r#"{{"plugins": [{{"name": "notes", "entry": "{path}"}}]}}"#);
            let source = ("library/notes.ts", "export const a = 1;");
            let next = match kind {
                "manifest" => {
                    link(&sandbox, "../meta/config.json", MANIFEST);
                    sandbox.commit("tools", &[("meta/config.json", &entry(source.0)), source])
                }
                "entry" => {
                    link(&sandbox, "../../library/notes.ts", "plugins/notes/index.ts");
                    sandbox.commit("tools", &[source])
                }
                "directory" => {
                    link(&sandbox, "library", "linked");
                    sandbox.commit("tools", &[(MANIFEST, &entry("linked/notes.ts")), source])
                }
                "dotted" => sandbox.commit(
                    "tools",
                    &[(MANIFEST, &entry("./library//notes.ts")), source],
                ),
                "climbing" => sandbox.commit(
                    "tools",
                    &[(MANIFEST, &entry("plugins/../library/notes.ts")), source],
                ),
                "inner" => {
                    link(&sandbox, "./library/./notes.ts", "linked.ts");
                    sandbox.commit("tools", &[(MANIFEST, &entry("./linked.ts")), source])
                }
                "chained" => {
                    link(&sandbox, "../deep/folder", "plugins/linked");
                    link(&sandbox, "../../library", "deep/folder/further");
                    link(
                        &sandbox,
                        "further/../library/notes.ts",
                        "deep/folder/index.ts",
                    );
                    sandbox.commit(
                        "tools",
                        &[(MANIFEST, &entry("plugins/linked/index.ts")), source],
                    )
                }
                "newline" => sandbox.commit(
                    "tools",
                    &[
                        (MANIFEST, &entry("some\\nlibrary/the\\nnotes.ts")),
                        ("some\nlibrary/the\nnotes.ts", source.1),
                    ],
                ),
                _ => sandbox.commit(
                    "tools",
                    &[
                        (MANIFEST, &entry("library /notes.ts")),
                        ("library /notes.ts", source.1),
                    ],
                ),
            };
            let outcome = sandbox.update(&server, &["tools"]);
            assert_eq!(outcome.code, 0, "{kind}, full {full}: {outcome:?}");
            assert_eq!(sandbox.head("tools"), next);
            let checkout = sandbox.checkout("tools");
            assert!(Manifest::load(&checkout).is_ok(), "{kind}, full {full}");
            if kind == "dotted" {
                assert_eq!(checkout.join("assets").exists(), full);
            }
        }
    }
}

#[test]
fn a_reduced_target_that_cannot_be_brought_falls_back_to_the_complete_tree() {
    let two = r#"{"plugins": [{"name": "notes", "entry": "plugins/todo/index.ts"}]}"#;
    for refused in [vec!["sparse-checkout", "add"], vec!["read-tree"]] {
        let sandbox = retrieved(false, &borrowed(&files(&notes(""))));
        let server = server();
        let head = sandbox.head("tools");
        let next = sandbox.commit(
            "tools",
            &[(MANIFEST, two), ("plugins/todo/index.ts", "export {};")],
        );
        let hopeless = watched(|arguments| {
            matches!(arguments[0].as_str(), "sparse-checkout" | "read-tree")
                .then(|| "no such blob".to_owned())
        });
        let failed = hopeless.update(&sandbox, &server);
        assert_eq!(
            failed.err,
            format!(
                "tx: tools: cannot retrieve the files of {}: no such blob\n",
                sandbox.label("tools", &next)
            )
        );
        assert_eq!(sandbox.head("tools"), head);
        assert_eq!(hopeless.called("checkout"), 0);
        let failures = Cell::new(1);
        let once = watched(move |arguments| {
            let fails = arguments
                .iter()
                .take(refused.len())
                .eq(refused.iter().copied())
                && failures.replace(0) > 0;
            fails.then(|| "unsupported".to_owned())
        });
        let outcome = once.update(&sandbox, &server);
        assert_eq!(outcome.code, 0, "{outcome:?}");
        assert_eq!(sandbox.head("tools"), next);
        let checkout = sandbox.checkout("tools");
        assert!(checkout.join("assets/big.bin").is_file());
        let later = sandbox.commit("tools", &[("assets/more.bin", "more")]);
        assert_eq!(sandbox.update(&server, &["tools"]).code, 0);
        assert_eq!(sandbox.head("tools"), later);
        assert!(checkout.join("assets/more.bin").is_file());
    }
}

#[test]
fn an_untracked_file_in_a_directory_new_to_the_target_is_kept() {
    let sandbox = retrieved(false, &borrowed(&files(&notes(""))));
    let server = server();
    let head = sandbox.head("tools");
    let two = r#"{"plugins": [{"name": "notes", "entry": "plugins/todo/index.ts"}]}"#;
    sandbox.commit(
        "tools",
        &[(MANIFEST, two), ("plugins/todo/index.ts", "export {};")],
    );
    let mine = sandbox.checkout("tools").join("plugins/todo/index.ts");
    fs::create_dir_all(mine.parent().expect("a parent")).expect("a directory");
    fs::write(&mine, "mine").expect("an untracked file");
    let outcome = sandbox.update(&server, &["tools"]);
    assert!(
        outcome
            .err
            .contains("blocked: the untracked plugins/todo/index.ts in the way of "),
        "{outcome:?}"
    );
    assert_eq!(fs::read_to_string(&mine).expect("the file"), "mine");
    assert_eq!(sandbox.head("tools"), head);
}

fn library<'a>(data: &Path, environment: &'a Environment) -> Library<'a> {
    Library {
        store: Store::new(data.to_path_buf()),
        git: &SystemGit,
        environment,
        running: RUNNING,
    }
}

#[test]
fn a_reader_is_told_of_the_commit_installed_while_an_update_runs_and_keeps_it_after() {
    let entry = "plugins/notes/index.ts";
    let old = notes(r#""title": "Old", "#);
    for valid in [false, true] {
        let sandbox = retrieved(false, &borrowed(&files(&old)));
        let server = server();
        let first = sandbox.head("tools");
        let changed = notes(if valid { r#""title": "Tools", "# } else { "{" });
        let next = sandbox.commit("tools", &[(MANIFEST, &changed), (entry, "changed")]);
        let (data, environment) = (sandbox.path("data/tx"), sandbox.environment());
        let listed = {
            let (data, environment) = (data.clone(), environment.clone());
            move || {
                let listed = library(&data, &environment).list().expect("a list");
                let text = |value: &str| (value != "null").then(|| value.to_owned());
                (
                    text(&listed[0]["commit"].to_string()),
                    text(&listed[0]["manifest"]["title"].to_string()),
                )
            }
        };
        let read =
            move |commit: Option<&str>| library(&data, &environment).read("tools", entry, commit);
        let reader = Rc::new((listed, read));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let (asked, saw) = (Rc::clone(&reader), Rc::clone(&seen));
        let watched = watched(move |arguments| {
            if matches!(arguments[0].as_str(), "cat-file" | "read-tree" | "checkout") {
                saw.borrow_mut().push((asked.0(), asked.1(None)));
            }
            None
        });
        assert_eq!(watched.update(&sandbox, &server).code, u8::from(!valid));
        assert!(!seen.borrow().is_empty());
        let quoted = |text: &str| Some(format!("{text:?}"));
        let old = Ok(b"export {};".to_vec());
        let before = ((quoted(&first), quoted("Old")), old.clone());
        assert!(seen.borrow().iter().all(|seen| *seen == before));
        let after = if valid {
            let changed = Ok(b"changed".to_vec());
            ((quoted(&next), quoted("Tools")), changed)
        } else {
            before
        };
        assert_eq!((reader.0(), reader.1(None)), after);
        assert_eq!(reader.1(Some(&first)), old);
        if valid {
            let checkout = sandbox.checkout("tools");
            let git = |arguments: &[&str]| sandbox.git(&checkout, arguments);
            let held = git(&["for-each-ref", "--format=%(refname)", "refs/tx/held/"]);
            git(&["update-ref", &format!("refs/tx/held/1-{first}"), &first]);
            git(&["update-ref", "-d", &held]);
            assert_eq!(reader.1(Some(&first)), old);
            fs::write(checkout.join("plugins/notes/index.ts"), "edited").expect("an edit");
            git(&["replace", &first, &next]);
            assert_eq!(reader.1(Some(&first)), old);
            assert_eq!(sandbox.update(&server, &["tools"]).code, 0);
            let refused = format!(
                "commit {first} of marketplace tools was not installed or is no longer kept"
            );
            assert_eq!(reader.1(Some(&first)), Err(refused));
        }
    }
}

#[test]
fn bringing_a_target_leaves_a_submodule_where_it_is() {
    let sandbox = Sandbox::new();
    let server = server();
    let module = "plugins/notes/module";
    let part = sandbox.remote("part", &[("a.ts", "export {};")]);
    let first = sandbox.head_of_author("part");
    let second = sandbox.commit("part", &[("b.ts", "export {};")]);
    let allowed = "[protocol \"file\"]\n\tallow = always\n";
    fs::write(sandbox.path("gitconfig"), allowed).expect("a Git configuration");
    let url = sandbox.remote("tools", &borrowed(&files(&notes(""))));
    let author = sandbox.author("tools");
    sandbox.git(&author, &["submodule", "--quiet", "add", &part, module]);
    sandbox.git(&author.join(module), &["checkout", "--quiet", &first]);
    sandbox.commit("tools", &[]);
    assert_eq!(sandbox.market(&["add", "--approve", &url]).code, 0);
    let checkout = sandbox.checkout("tools");
    sandbox.git(&checkout, &["submodule", "--quiet", "update", "--init"]);
    sandbox.git(&author.join(module), &["checkout", "--quiet", &second]);
    sandbox.commit("tools", &[]);
    sandbox.git(&checkout, &["config", "submodule.recurse", "true"]);
    let watched = watched(|arguments| (arguments[0] == "checkout").then(|| "refused".to_owned()));
    let outcome = watched.update(&sandbox, &server);
    assert_eq!(outcome.err, "tx: tools: refused\n");
    assert_eq!(watched.called("read-tree"), 1);
    assert_eq!(
        sandbox.git(&checkout.join(module), &["rev-parse", "HEAD"]),
        first
    );
    assert!(!checkout.join(module).join("b.ts").exists());
}

#[test]
fn a_replacement_ref_is_ignored() {
    let sandbox = retrieved(false, &borrowed(&files(&notes(""))));
    let server = server();
    let next = sandbox.commit(
        "tools",
        &[("plugins/notes/index.ts", "export const a = 1;")],
    );
    let checkout = sandbox.checkout("tools");
    sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
    let other = sandbox.path("other");
    fs::write(&other, "{").expect("a file");
    let other = other.display().to_string();
    let other = sandbox.git(&checkout, &["hash-object", "-w", &other]);
    for path in [MANIFEST, "plugins/notes/index.ts"] {
        let replaced = sandbox.git(&checkout, &["rev-parse", &format!("{next}:{path}")]);
        sandbox.git(&checkout, &["replace", &replaced, &other]);
    }
    let outcome = sandbox.update(&server, &["tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(sandbox.head("tools"), next);
    assert_eq!(
        fs::read_to_string(checkout.join("plugins/notes/index.ts")).expect("the entry"),
        "export const a = 1;"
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
fn an_update_whose_browser_module_alone_needs_approval_says_so() {
    let sandbox = Sandbox::new();
    let server = server();
    let one = r#"{"plugins": [{"name": "notes", "entry": "plugins/notes/index.ts", "web": "plugins/notes/index.ts"}, {"name": "widgets", "web": "plugins/notes/index.ts", "provides": {"version": "1.0.0"}}]}"#;
    let two = one.replacen(r#""web""#, r#""webUses": {"widgets": "^1.0.0"}, "web""#, 1);
    sandbox.install("tools", &borrowed(&files(one)));
    sandbox.commit("tools", &[(MANIFEST, &two)]);
    let detail = "  withheld until approved: the browser module of notes; approve with `tx marketplace approve tools`\n";
    for arguments in [["--dry-run", "tools"].as_slice(), &["tools"]] {
        let outcome = sandbox.update(&server, arguments);
        assert_eq!(outcome.code, 0, "{outcome:?}");
        assert!(outcome.out.ends_with(detail), "{outcome:?}");
    }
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
