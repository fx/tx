use crate::support::{Sandbox, plugin};

const ECHO: &str = "tx.command((invocation: Invocation) => {\n  invocation.out(JSON.stringify(invocation.args) + \"\\n\");\n  return 3;\n});\n";

#[test]
fn version_prints_the_version_without_reading_any_marketplace() {
    let sandbox = Sandbox::new();
    sandbox.raw_marketplace("broken", "not json", &[]);
    for args in [&["--version"][..], &["-V"], &["--version", "extra"]] {
        let ran = sandbox
            .command(args)
            .env_remove("XDG_DATA_HOME")
            .env("HOME", "relative")
            .output()
            .expect("tx runs");
        assert_eq!(ran.status.code(), Some(0));
        assert_eq!(
            String::from_utf8_lossy(&ran.stdout),
            format!("tx {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(ran.stderr, b"");
    }
}

#[test]
fn help_lists_the_host_commands_and_every_plugin_that_owns_its_name() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "alpha",
        &format!(
            r#"{{"name": "notes", "entry": "notes.ts", "description": "Notes kept beside the code"}}, {}"#,
            plugin("b", "b.ts")
        ),
        &[("notes.ts", ""), ("b.ts", "")],
    );
    sandbox.marketplace(
        "beta",
        &format!(
            r#"{}, {{"name": "launcher", "entry": "l.ts", "description": "Pick a plugin"}}"#,
            plugin("notes", "n.ts")
        ),
        &[("n.ts", ""), ("l.ts", "")],
    );
    sandbox.raw_marketplace(
        "aaa",
        r#"{"tx": ">=99.0.0", "plugins": [{"name": "ancient", "entry": "a.ts"}]}"#,
        &[],
    );
    sandbox.raw_marketplace("broken", "[]", &[]);
    for flag in ["--help", "-h"] {
        let ran = sandbox.run(&[flag, "ignored"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        assert_eq!(ran.err, "");
        assert!(ran.out.starts_with("usage: tx [<plugin> [arguments...]]\n"));
        let plugins = ran
            .out
            .split("plugins:\n")
            .nth(1)
            .expect("a plugins section");
        assert_eq!(
            plugins,
            "  notes     Notes kept beside the code\n  b\n  launcher  Pick a plugin\n\nkeys in the application: F8 reload   F9 home   F10 quit\n"
        );
        for command in [
            "  marketplace  ",
            "  update  ",
            "  drive  ",
            "tx drive serve <socket>",
        ] {
            assert!(ran.out.contains(command), "{ran:?}");
        }
    }
}

#[test]
fn help_with_nothing_installed_lists_no_plugin_and_creates_nothing() {
    let sandbox = Sandbox::new();
    let ran = sandbox.run(&["--help"]);
    assert_eq!(ran.code, Some(0));
    assert!(
        ran.out.contains(
            "plugins:\n  none installed; add a marketplace with tx marketplace add <source>\n"
        ),
        "{ran:?}"
    );
    assert!(!sandbox.data().exists());
    assert!(!sandbox.path("home").exists());
}

#[test]
fn help_still_prints_usage_when_the_plugins_cannot_be_listed() {
    let sandbox = Sandbox::new();
    let ran = sandbox
        .command(&["--help"])
        .env_remove("XDG_DATA_HOME")
        .env("HOME", "relative")
        .output()
        .expect("tx runs");
    assert_eq!(ran.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ran.stdout).contains("none installed"));
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr),
        "tx: cannot list the installed plugins: cannot locate the data directory: neither XDG_DATA_HOME nor HOME is an absolute path\n"
    );
}

#[test]
fn an_unknown_command_is_reported_with_tx_help() {
    let sandbox = Sandbox::new();
    sandbox.raw_marketplace(
        "aaa",
        r#"{"plugins": [{"name": "notes", "entry": "n.ts"}]}"#,
        &[("n.ts", "throw new Error(\"loaded\");\n")],
    );
    for name in ["nosuch", "-x", "--HELP", "help"] {
        let ran = sandbox.run(&[name, "--help"]);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        assert_eq!(ran.out, "");
        assert_eq!(
            ran.err,
            format!(
                "tx: unknown command {name:?}; run tx --help to list the host commands and the installed plugins\n"
            )
        );
    }
}

#[test]
fn a_broken_marketplace_owns_nothing_and_is_named_when_a_name_is_unknown() {
    let sandbox = Sandbox::new();
    sandbox.raw_marketplace("aaa", "[]", &[]);
    sandbox.marketplace(
        "bbb",
        r#"{"name": "launcher", "entry": "l.ts", "home": true}, {"name": "tool", "entry": "t.ts"}"#,
        &[
            ("l.ts", ""),
            (
                "t.ts",
                "tx.command((invocation: Invocation) => { invocation.out(\"healthy\"); });\n",
            ),
        ],
    );
    let ran = sandbox.run(&["tool"]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(0), "healthy", "")
    );
    let listing = sandbox.run(&["marketplace", "list"]);
    assert!(
        listing.out.contains("  launcher (has the home screen)\n"),
        "{listing:?}"
    );
    let ran = sandbox.run(&["nosuch"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert_eq!(
        ran.err,
        "tx: unknown command \"nosuch\"; run tx --help to list the host commands and the installed plugins; marketplace aaa is broken and may offer it: invalid manifest .tx/config.json: must be a JSON object\n"
    );
}

#[test]
fn update_is_reserved_for_the_host() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "update",
        &plugin("update", "n.ts"),
        &[("n.ts", "tx.command(() => 0);\n")],
    );
    let ran = sandbox.run(&["update", "--bogus"]);
    assert_eq!(ran.code, Some(1));
    assert!(ran.err.starts_with("usage: tx update"), "{ran:?}");
}

#[test]
fn drive_is_reserved_for_the_host() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "drive",
        &plugin("drive", "n.ts"),
        &[("n.ts", "tx.command(() => 0);\n")],
    );
    let ran = sandbox.run(&["drive", "--bogus"]);
    assert_eq!(ran.code, Some(1));
    assert!(ran.err.starts_with("usage: tx drive serve"), "{ran:?}");
}

#[test]
fn a_store_that_cannot_be_located_is_a_host_failure() {
    let sandbox = Sandbox::new();
    let ran: crate::support::Ran = sandbox
        .command(&["notes"])
        .env_remove("XDG_DATA_HOME")
        .env("HOME", "relative")
        .output()
        .expect("tx runs")
        .into();
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        "tx: cannot locate the data directory: neither XDG_DATA_HOME nor HOME is an absolute path\n"
    );
}

#[test]
fn every_argument_after_the_name_belongs_to_the_plugin() {
    let sandbox = Sandbox::new();
    sandbox.marketplace("alpha", &plugin("notes", "n.ts"), &[("n.ts", ECHO)]);
    let ran = sandbox.run(&["notes", "--help", "list", "-V", ""]);
    assert_eq!(ran.code, Some(3), "{ran:?}");
    assert_eq!(ran.out, "[\"--help\",\"list\",\"-V\",\"\"]\n");
    assert_eq!(ran.err, "");
}

#[test]
fn only_the_named_plugin_runs() {
    let sandbox = Sandbox::new();
    let crash = "throw new Error(\"loaded although nobody asked\");\n";
    sandbox.marketplace(
        "alpha",
        &format!(
            r#"{}, {{"name": "launcher", "entry": "crash.ts", "home": true}}, {}"#,
            plugin("crash", "crash.ts"),
            plugin("notes", "notes.ts")
        ),
        &[("crash.ts", crash), ("notes.ts", ECHO)],
    );
    let ran = sandbox.run(&["notes"]);
    assert_eq!(ran.code, Some(3), "{ran:?}");
    assert_eq!(ran.err, "");
}

#[test]
fn the_marketplace_whose_name_sorts_first_owns_a_name() {
    let sandbox = Sandbox::new();
    let says = |word: &str| {
        format!("tx.command((invocation: Invocation) => {{ invocation.out(\"{word}\"); }});\n")
    };
    sandbox.marketplace("beta", &plugin("notes", "n.ts"), &[("n.ts", &says("beta"))]);
    sandbox.marketplace(
        "alpha",
        &plugin("notes", "n.ts"),
        &[("n.ts", &says("alpha"))],
    );
    sandbox.raw_marketplace(
        "aaa",
        r#"{"tx": ">=99.0.0", "plugins": [{"name": "notes", "entry": "n.ts"}]}"#,
        &[("n.ts", &says("refused"))],
    );
    let ran = sandbox.run(&["notes"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), "alpha"), "{ran:?}");
}

#[test]
fn an_incompatible_marketplace_is_refused_in_isolation() {
    let sandbox = Sandbox::new();
    sandbox.raw_marketplace(
        "tools",
        r#"{"tx": "^99.0.0", "plugins": [{"name": "ancient", "entry": "a.ts"}]}"#,
        &[("a.ts", "throw new Error(\"loaded\");\n")],
    );
    sandbox.marketplace("other", &plugin("notes", "n.ts"), &[("n.ts", ECHO)]);
    let fine = sandbox.run(&["notes"]);
    assert_eq!((fine.code, fine.err.as_str()), (Some(3), ""));
    let refused = sandbox.run(&["ancient"]);
    assert_eq!(refused.code, Some(1));
    assert_eq!(refused.out, "");
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        refused.err,
        format!(
            "tx: marketplace tools requires tx ^99.0.0, but this is tx {version}; run `tx update` for a tx it supports, pin a compatible version with `tx marketplace pin tools <ref>`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway\n"
        )
    );
    for value in ["true", "0", ""] {
        let ran: crate::support::Ran = sandbox
            .command(&["ancient"])
            .env("TX_IGNORE_COMPATIBILITY", value)
            .output()
            .expect("tx runs")
            .into();
        assert_eq!(ran.err, refused.err, "{value:?}");
    }
}

#[test]
fn the_override_loads_an_incompatible_marketplace_with_one_warning() {
    let sandbox = Sandbox::new();
    sandbox.raw_marketplace(
        "tools",
        r#"{"tx": "^99.0.0", "plugins": [{"name": "ancient", "entry": "a.ts"}]}"#,
        &[("a.ts", ECHO)],
    );
    sandbox.raw_marketplace(
        "zzz",
        r#"{"tx": "^99.0.0", "plugins": [{"name": "other", "entry": "a.ts"}]}"#,
        &[("a.ts", ECHO)],
    );
    let ran: crate::support::Ran = sandbox
        .command(&["ancient", "x"])
        .env("TX_IGNORE_COMPATIBILITY", "1")
        .output()
        .expect("tx runs")
        .into();
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(ran.code, Some(3), "{ran:?}");
    assert_eq!(ran.out, "[\"x\"]\n");
    assert_eq!(
        ran.err,
        format!(
            "tx: loading marketplace tools, which requires tx ^99.0.0, under tx {version} because TX_IGNORE_COMPATIBILITY=1\n"
        )
    );
}

#[test]
fn a_withheld_plugin_is_reported_with_its_remedy_and_runs_once_approved() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "clip", "entry": "c.ts", "capabilities": {"exec": ["printf"]}},{"name": "orphan", "entry": "c.ts", "uses": {"missing": "^1.0.0"}},{"name": "lister", "entry": "l.ts", "capabilities": {"plugins": true}}"#,
        &[
            (
                "c.ts",
                "tx.command(async (invocation) => { const ran = await tx.exec({ program: \"printf\", args: invocation.args }); invocation.out(ran.stdout); return ran.status; });\n",
            ),
            (
                "l.ts",
                "tx.command(async (invocation) => { const listed = await tx.plugins.list(); invocation.out(listed.map((plugin) => plugin.name).join(\",\")); return 0; });\n",
            ),
        ],
    );
    let ran = sandbox.run(&["clip", "%s-%s", "a b", "c"]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        "tx: plugin clip of marketplace tools is withheld until approved: approve it with `tx marketplace approve tools`, or remove the marketplace with `tx marketplace remove tools`\n"
    );
    let blocked = sandbox.run(&["orphan"]);
    assert_eq!(
        blocked.err,
        "tx: plugin orphan of marketplace tools cannot run: it uses missing ^1.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^1.0.0\n"
    );
    let scripted = sandbox.run(&["marketplace", "approve", "tools"]);
    assert_eq!(scripted.code, Some(1), "{scripted:?}");
    let approved = sandbox.run(&["marketplace", "approve", "tools", "--approve"]);
    assert_eq!(approved.code, Some(0), "{approved:?}");
    assert!(
        approved.out.ends_with("Approved clip, lister.\n"),
        "{approved:?}"
    );
    let ran = sandbox.run(&["clip", "%s-%s", "a b", "c"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), "a b-c"), "{ran:?}");
    let listed = sandbox.run(&["lister"]);
    assert_eq!(
        (listed.code, listed.out.as_str()),
        (Some(0), "clip,orphan,lister"),
        "{listed:?}"
    );
}

#[test]
fn a_plugin_with_only_a_browser_module_exits_1_and_loads_nothing_once_nothing_withholds_it() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "clock", "web": "clock.ts", "capabilities": {"storage": true}}"#,
        &[("clock.ts", "this is not TypeScript")],
    );
    let withheld = sandbox.run(&["clock"]);
    assert_eq!(withheld.code, Some(1), "{withheld:?}");
    assert!(
        withheld
            .err
            .starts_with("tx: plugin clock of marketplace tools is withheld"),
        "{withheld:?}"
    );
    sandbox.approved("tools");
    let ran = sandbox.run(&["clock", "argument"]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (
            Some(1),
            "",
            "tx: clock has no screen or command: it declares only a browser module\n"
        )
    );
}
