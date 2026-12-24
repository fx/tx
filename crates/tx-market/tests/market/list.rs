use std::{fs, os::unix::fs::symlink};

use tx_market::{catalog::Catalog, git::SystemGit, manifest::MANIFEST};

use crate::support::{Response, Sandbox, Scripted, VERSION, manifest, plugin};

fn local(sandbox: &Sandbox, name: &str, contents: &str) {
    sandbox.directory(
        &format!("work/{name}"),
        &[
            (MANIFEST, contents),
            ("plugins/notes/index.ts", ""),
            ("plugins/todo/index.ts", ""),
        ],
    );
    let outcome = sandbox.run(&["add", name]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

#[test]
fn an_empty_store_lists_nothing() {
    let sandbox = Sandbox::new();
    let outcome = sandbox.run(&["list"]);
    assert_eq!(
        (outcome.code, outcome.out.as_str()),
        (0, "No marketplaces are installed.\n")
    );
    let extra = sandbox.run(&["list", "extra"]);
    assert_eq!(extra.code, 1);
    assert!(extra.err.starts_with("usage:"));
}

#[test]
fn conflicting_plugins_belong_to_the_first_marketplace_by_name() {
    let sandbox = Sandbox::new();
    let notes = manifest(&plugin("notes", "plugins/notes/index.ts"));
    local(&sandbox, "beta", &notes);
    local(
        &sandbox,
        "alpha",
        &manifest(&format!(
            r#"{{"name": "notes", "entry": "plugins/notes/index.ts", "description": "Alpha notes"}},{}"#,
            plugin("todo", "plugins/todo/index.ts")
        )),
    );
    let outcome = sandbox.run(&["list"]);
    let alpha = fs::canonicalize(sandbox.path("work/alpha")).expect("alpha");
    let beta = fs::canonicalize(sandbox.path("work/beta")).expect("beta");
    assert_eq!(
        outcome.out,
        format!(
            "alpha live {} <none>\n  notes - Alpha notes\n  todo\nbeta live {} <none>\n  notes (hidden by marketplace alpha's)\n",
            alpha.display(),
            beta.display()
        )
    );
    let catalog = Catalog::load(
        &sandbox.store(),
        &SystemGit,
        &sandbox.environment(),
        VERSION,
    )
    .expect("a catalog");
    assert_eq!(catalog.conflicts().len(), 1);
    symlink(
        sandbox.path("work/absent"),
        sandbox.store().path("aardvark"),
    )
    .expect("a broken reference");
    let catalog = Catalog::load(
        &sandbox.store(),
        &SystemGit,
        &sandbox.environment(),
        VERSION,
    )
    .expect("a catalog");
    assert!(
        catalog
            .get("aardvark")
            .is_some_and(|broken| broken.manifest().is_none())
    );
    assert_eq!(catalog.conflicts().len(), 1);
    assert!(catalog.get("gamma").is_none());
}

#[test]
fn stale_and_foreign_entries_are_listed_as_broken() {
    let sandbox = Sandbox::new();
    let notes = manifest(&plugin("notes", "plugins/notes/index.ts"));
    local(&sandbox, "gone", &notes);
    local(&sandbox, "replaced", &notes);
    local(&sandbox, "invalid", &notes);
    fs::remove_dir_all(sandbox.path("work/gone")).expect("the tree is removed");
    fs::remove_dir_all(sandbox.path("work/replaced")).expect("the tree is removed");
    sandbox.write("work/replaced", "now a file");
    sandbox.write("work/invalid/.tx/config.json", "[]");
    let marketplaces = sandbox.store().marketplaces();
    symlink("looping", marketplaces.join("looping")).expect("a looping reference");
    fs::write(marketplaces.join("stray"), "a file").expect("an unrecognised entry");
    fs::create_dir(marketplaces.join("plain")).expect("a directory that is no checkout");
    fs::write(marketplaces.join("not a name"), "ignored").expect("an entry that is not a name");
    let outcome = sandbox.run(&["list"]);
    assert_eq!(outcome.code, 0);
    let work = fs::canonicalize(sandbox.path("work")).expect("the working directory");
    let expected = [
        format!("gone live {}/gone <none>", work.display()),
        format!(
            "  broken: the referenced directory {}/gone no longer exists",
            marketplaces.display()
        ),
        format!("invalid live {}/invalid <none>", work.display()),
        "  broken: invalid manifest .tx/config.json: must be a JSON object".to_owned(),
        "looping live looping <none>".to_owned(),
    ];
    let lines: Vec<_> = outcome.out.lines().collect();
    assert_eq!(
        &lines[..5],
        &expected.each_ref().map(String::as_str)[..],
        "{outcome:?}"
    );
    assert!(lines[5].starts_with(&format!(
        "  broken: the referenced directory {}/looping cannot be inspected: ",
        marketplaces.display()
    )));
    assert_eq!(lines[6], "plain <unknown> <unknown source> <none>");
    assert!(
        lines[7].starts_with("  broken: no manifest at"),
        "{outcome:?}"
    );
    assert_eq!(
        lines[8],
        format!("replaced live {}/replaced <none>", work.display())
    );
    assert_eq!(
        lines[9],
        format!(
            "  broken: the referenced path {}/replaced is no longer a directory",
            marketplaces.display()
        )
    );
    assert_eq!(lines[10], "stray <unknown> <unknown source> <none>");
    assert_eq!(
        lines[11],
        "  broken: it is neither a checkout nor a reference to a directory"
    );
    assert_eq!(lines.len(), 12);
}

#[test]
fn compatibility_is_reported_per_marketplace() {
    let sandbox = Sandbox::new();
    let requiring = format!(
        r#"{{"tx": ">=4", "plugins": [{}]}}"#,
        plugin("notes", "plugins/notes/index.ts")
    );
    let satisfied = format!(
        r#"{{"tx": "^3.1.0", "plugins": [{}]}}"#,
        plugin("todo", "plugins/todo/index.ts")
    );
    local(&sandbox, "future", &requiring);
    local(&sandbox, "current", &satisfied);
    let bare = sandbox.repository(
        "cloned",
        &[
            (MANIFEST, requiring.as_str()),
            ("plugins/notes/index.ts", ""),
        ],
    );
    let outcome = sandbox.run(&["add", &format!("{}@main", Sandbox::url(&bare))]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let refused = sandbox.run(&["list"]);
    let lines: Vec<_> = refused.out.lines().collect();
    assert_eq!(
        lines[1],
        "  refused: marketplace cloned requires tx >=4, but this is tx 3.2.0; run `tx update` for a tx it supports, pin a compatible version with `tx marketplace pin cloned <ref>`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway"
    );
    assert_eq!(lines[4], "  todo");
    assert_eq!(
        lines[6],
        "  refused: marketplace future requires tx >=4, but this is tx 3.2.0; set TX_IGNORE_COMPATIBILITY=1 to load it anyway"
    );
    let overridden = sandbox.run_with(
        &SystemGit,
        sandbox.environment().with("TX_IGNORE_COMPATIBILITY", "1"),
        &["list"],
    );
    assert!(
        overridden.out.contains("  loading marketplace future, which requires tx >=4, under tx 3.2.0 because TX_IGNORE_COMPATIBILITY=1\n  notes"),
        "{overridden:?}"
    );
    let other = sandbox.run_with(
        &SystemGit,
        sandbox.environment().with("TX_IGNORE_COMPATIBILITY", "yes"),
        &["list"],
    );
    assert!(other.out.contains("  refused: marketplace future"));
}

#[test]
fn withheld_and_blocked_plugins_are_marked() {
    let sandbox = Sandbox::new();
    local(
        &sandbox,
        "tools",
        &manifest(
            r#"{"name": "notes", "entry": "plugins/notes/index.ts", "provides": {"version": "1.0.0"}},{"name": "todo", "entry": "plugins/todo/index.ts", "uses": {"notes": "^1.0.0"}},{"name": "orphan", "entry": "plugins/todo/index.ts", "uses": {"gone": "^2.0.0"}}"#,
        ),
    );
    let outcome = sandbox.run(&["list"]);
    assert!(outcome.out.contains("  notes\n"), "{outcome:?}");
    assert!(
        outcome
            .out
            .contains("  todo (withheld until approved: tx marketplace approve tools)\n"),
        "{outcome:?}"
    );
    assert!(
        outcome.out.contains(
            "  orphan (cannot run: it uses gone ^2.0.0, but no installed plugin is named gone; install a marketplace whose gone provides a version in ^2.0.0)\n"
        ),
        "{outcome:?}"
    );
}

#[test]
fn a_checkout_without_a_readable_origin_has_an_unknown_source() {
    let sandbox = Sandbox::new();
    let bare = sandbox.repository(
        "tools",
        &[
            (MANIFEST, &manifest(&plugin("notes", "notes.ts"))),
            ("notes.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", &Sandbox::url(&bare)]).code, 0);
    let git = Scripted::new(vec![(vec!["config", "--get"], Response::Fail("no origin"))]);
    let outcome = sandbox.run_with(&git, sandbox.environment(), &["list"]);
    assert_eq!(
        outcome.out,
        format!(
            "tools {} <unknown source> <none>\n  notes\n",
            sandbox.label("tools")
        )
    );
}

#[test]
fn an_unreadable_store_fails_the_listing() {
    let sandbox = Sandbox::new();
    sandbox.write("data/tx/marketplaces", "a file");
    let outcome = sandbox.run(&["list"]);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.err.starts_with(&format!(
            "tx: cannot read {}: ",
            sandbox.store().marketplaces().display()
        )),
        "{outcome:?}"
    );
}

#[test]
fn a_refused_marketplace_owns_no_name() {
    let sandbox = Sandbox::new();
    let refused = format!(
        r#"{{"tx": ">=4", "plugins": [{}]}}"#,
        plugin("notes", "plugins/notes/index.ts")
    );
    local(&sandbox, "aaa", &refused);
    sandbox.directory(
        "work/beta",
        &[
            (
                MANIFEST,
                manifest(&plugin("notes", "plugins/notes/index.ts")).as_str(),
            ),
            ("plugins/notes/index.ts", ""),
        ],
    );
    let added = sandbox.run(&["add", "beta"]);
    assert_eq!(added.code, 0, "{added:?}");
    assert!(!added.out.contains("hidden"), "{added:?}");
    let listing = sandbox.run(&["list"]);
    let lines: Vec<_> = listing.out.lines().collect();
    assert!(lines[1].starts_with("  refused: marketplace aaa requires tx >=4"));
    assert_eq!(lines[2], "  notes");
    assert_eq!(lines[4], "  notes");
    assert_eq!(lines.len(), 5, "{listing:?}");
    let catalog = Catalog::load(
        &sandbox.store(),
        &SystemGit,
        &sandbox.environment(),
        VERSION,
    )
    .expect("a catalog");
    assert_eq!(catalog.conflicts(), Vec::new());
    assert_eq!(
        catalog.owner("notes").map(|(owner, _)| owner.name.as_str()),
        Some("beta")
    );
    let ignoring = sandbox.environment().with("TX_IGNORE_COMPATIBILITY", "1");
    let catalog =
        Catalog::load(&sandbox.store(), &SystemGit, &ignoring, VERSION).expect("a catalog");
    assert_eq!(catalog.conflicts().len(), 1);
    assert_eq!(
        catalog.owner("notes").map(|(owner, _)| owner.name.as_str()),
        Some("aaa")
    );
    let overridden = sandbox.run_with(&SystemGit, ignoring, &["list"]);
    assert!(
        overridden.out.contains("beta ")
            && overridden
                .out
                .ends_with("  notes (hidden by marketplace aaa's)\n"),
        "{overridden:?}"
    );
}

#[test]
fn a_plugin_with_only_a_browser_module_is_listed_and_owns_its_name() {
    let sandbox = Sandbox::new();
    local(
        &sandbox,
        "alpha",
        &manifest(r#"{"name": "notes", "web": "plugins/notes/index.ts"}"#),
    );
    local(
        &sandbox,
        "beta",
        &manifest(&plugin("notes", "plugins/notes/index.ts")),
    );
    let outcome = sandbox.run(&["list"]);
    let lines: Vec<_> = outcome.out.lines().collect();
    assert_eq!(
        (lines[1], lines[3]),
        ("  notes", "  notes (hidden by marketplace alpha's)")
    );
}
