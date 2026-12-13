use std::{cell::Cell, io, path::PathBuf, rc::Rc};

use crate::support::{Answer, Fake, Outcome, Sandbox, Server, Setup, printed};

const TOOL: &str = "github:fx/tx";

fn mise_listing(location: &str, versions: &[&str]) -> String {
    let entries: Vec<String> = versions
        .iter()
        .map(|version| {
            format!(r#"{{"version": "{version}", "install_path": "{location}/{version}"}}"#)
        })
        .collect();
    format!(
        r#"{{"node": [{{"version": "24.0.0", "install_path": "/elsewhere/node/24.0.0"}}, {{"broken": true}}], "{TOOL}": [{}], "odd": "not a list"}}"#,
        entries.join(", ")
    )
}

struct Rig {
    sandbox: Sandbox,
    server: Server,
    installs: PathBuf,
}

impl Rig {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let server = Server::start();
        server.release("v3.3.0", &["SHA256SUMS", "tx-linux-x64"]);
        let installs = sandbox.path("data/mise/installs/github-fx-tx");
        std::fs::create_dir_all(installs.join("3.2.0")).expect("an installed version");
        Self {
            sandbox,
            server,
            installs,
        }
    }

    fn run(&self, fake: &Fake, location: PathBuf) -> Outcome {
        let mut setup = Setup::new(&self.sandbox, &self.server);
        setup.build.release = true;
        setup.programs = fake;
        setup.location = Ok(location);
        setup.run(&["tx"])
    }

    fn location(&self) -> PathBuf {
        self.installs.join("3.2.0/tx")
    }

    fn mise(
        &self,
        before: &[&str],
        after: Option<&[&str]>,
        upgrade: io::Result<(i32, &str)>,
    ) -> Fake {
        let installs = self.installs.display().to_string();
        let before = mise_listing(&installs, before);
        let after = after.map(|after| mise_listing(&installs, after));
        let upgrade = upgrade.map(|(code, text)| (code, text.to_owned()));
        let listed = Rc::new(Cell::new(0));
        let answer: Answer = Box::new(move |program, arguments, _| {
            assert_eq!(program, "mise");
            match arguments[0].as_str() {
                "ls" => {
                    listed.set(listed.get() + 1);
                    match (listed.get(), &after) {
                        (1, _) => Ok(printed(0, &before, "")),
                        (_, Some(after)) => Ok(printed(0, after, "")),
                        (_, None) => Ok(printed(1, "", "cannot list")),
                    }
                }
                _ => match &upgrade {
                    Ok((code, text)) => Ok(printed(*code, text, "warning: noise")),
                    Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
                },
            }
        });
        Fake::new(answer)
    }
}

#[test]
fn a_mise_installation_delegates_to_its_upgrade_for_the_owning_tool() {
    let rig = Rig::new();
    let fake = rig.mise(
        &["3.2.0"],
        Some(&["3.2.0", "3.3.0", "ref:main"]),
        Ok((0, "upgraded")),
    );
    let outcome = rig.run(&fake, rig.location());
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome.out.ends_with(&format!(
            "tx: updated to 3.3.0 by `mise upgrade {TOOL}`\n  `mise upgrade {TOOL}` printed:\n    upgraded\n    warning: noise\n"
        )),
        "{outcome:?}"
    );
    assert_eq!(
        fake.commands(),
        vec![
            "mise ls --json".to_owned(),
            format!("mise upgrade {TOOL}"),
            "mise ls --json".to_owned()
        ]
    );
    let calls = fake.calls.borrow();
    let unhurried = |index: usize| {
        calls[index]
            .2
            .get("MISE_MINIMUM_RELEASE_AGE")
            .map(|value| value.to_string_lossy().into_owned())
    };
    assert_eq!(unhurried(0), None);
    assert_eq!(unhurried(1).as_deref(), Some("0"));
    assert_eq!(unhurried(2), None);
    assert!(
        rig.server
            .requests()
            .iter()
            .all(|request| !request.contains("/download/"))
    );
}

#[test]
fn a_delegated_upgrade_that_installs_nothing_newer_applies_nothing() {
    let rig = Rig::new();
    for (before, after) in [
        (vec!["3.2.0"], vec!["3.2.0"]),
        (vec!["3.2.0", "3.3.0"], vec!["3.2.0", "3.3.0"]),
        (vec!["3.2.0"], vec![]),
    ] {
        let fake = rig.mise(&before, Some(&after), Ok((0, "nothing to do")));
        let outcome = rig.run(&fake, rig.location());
        assert_eq!(outcome.code, 0, "{outcome:?}");
        let reported = if after.is_empty() {
            "no installed version".to_owned()
        } else {
            after.join(", ")
        };
        assert!(
            outcome.out.ends_with(&format!(
                "tx: nothing applied\n  `mise upgrade {TOOL}` printed:\n    nothing to do\n    warning: noise\n  `mise upgrade {TOOL}` installed nothing newer; mise reports {reported}\n"
            )),
            "{outcome:?}"
        );
    }
    let unread = rig.mise(&["3.2.0"], None, Ok((0, "done")));
    let outcome = rig.run(&unread, rig.location());
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome.out.ends_with(
            "  the versions mise installed could not be read afterwards, so nothing newer was observed\n"
        ),
        "{outcome:?}"
    );
}

#[test]
fn a_delegated_upgrade_that_fails_is_a_failure() {
    let rig = Rig::new();
    let failing = rig.mise(&["3.2.0"], Some(&["3.2.0"]), Ok((2, "no network")));
    let outcome = rig.run(&failing, rig.location());
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        format!(
            "tx: tx: `mise upgrade {TOOL}` failed with exit status: 2: no network\nwarning: noise\n"
        )
    );
    let unstartable = rig.mise(&["3.2.0"], None, Err(io::Error::other("gone")));
    let outcome = rig.run(&unstartable, rig.location());
    assert_eq!(
        outcome.err,
        format!("tx: tx: `mise upgrade {TOOL}` could not be started: gone\n")
    );
}

#[test]
fn a_manager_that_cannot_be_interrogated_is_never_bypassed() {
    let rig = Rig::new();
    let location = rig.location();
    let refusal = format!(
        "tx: tx: mise could not be asked which tool owns {}: ",
        location.display()
    );
    let cases: Vec<(Answer, &str)> = vec![
        (
            Box::new(|_, _, _| Err(io::Error::other("not found"))),
            "`mise ls --json` could not be started: not found",
        ),
        (
            Box::new(|_, _, _| Ok(printed(1, "", "broken config"))),
            "`mise ls --json` failed: broken config",
        ),
        (
            Box::new(|_, _, _| Ok(printed(0, "nonsense", ""))),
            "`mise ls --json` printed no JSON listing: ",
        ),
    ];
    for (answer, cause) in cases {
        let outcome = rig.run(&Fake::new(answer), location.clone());
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert!(
            outcome.err.starts_with(&format!("{refusal}{cause}")),
            "{outcome:?}"
        );
        assert!(
            outcome
                .err
                .ends_with("; tx does not replace a file that mise manages\n"),
            "{outcome:?}"
        );
    }
    let unowned = rig.mise(&["3.2.0"], None, Ok((0, "")));
    let elsewhere = rig.sandbox.path("data/mise/installs/other/tx");
    let outcome = rig.run(&unowned, elsewhere.clone());
    assert_eq!(
        outcome.err,
        format!(
            "tx: tx: mise reports no tool that owns {}; tx does not replace a file that mise manages\n",
            elsewhere.display()
        )
    );
    assert!(
        rig.server
            .requests()
            .iter()
            .all(|request| !request.contains("/download/"))
    );
}

#[test]
fn the_mise_data_directory_is_found_as_mise_finds_it() {
    let rig = Rig::new();
    let custom = rig.sandbox.path("custom");
    std::fs::create_dir_all(custom.join("installs")).expect("a store");
    std::fs::create_dir_all(rig.sandbox.path("home/.local/share/mise/installs")).expect("a store");
    let fake = Fake::new(Box::new(|_, _, _| Ok(printed(1, "", ""))));
    let mut setup = Setup::new(&rig.sandbox, &rig.server);
    setup.build.release = true;
    setup.programs = &fake;
    setup.environment = setup.environment.clone().with("MISE_DATA_DIR", &custom);
    setup.location = Ok(custom.join("installs/github-fx-tx/3.2.0/tx"));
    let outcome = setup.run(&["tx"]);
    assert!(
        outcome.err.contains("mise could not be asked"),
        "{outcome:?}"
    );
    let mut home = Setup::new(&rig.sandbox, &rig.server);
    home.build.release = true;
    home.programs = &fake;
    home.environment =
        tx_market::git::Environment::default().with("HOME", rig.sandbox.path("home"));
    home.location = Ok(rig
        .sandbox
        .path("home/.local/share/mise/installs/github-fx-tx/3.2.0/tx"));
    let outcome = home.run(&["tx"]);
    assert!(
        outcome.err.contains("mise could not be asked"),
        "{outcome:?}"
    );
}

#[test]
fn an_npm_installation_delegates_to_npm() {
    let rig = Rig::new();
    let prefix = rig.sandbox.path("npm/lib/node_modules");
    let package = prefix.join("@fx/tx");
    std::fs::create_dir_all(&package).expect("an installed package");
    let location = package.join("node_modules/@fx/tx-linux-x64/tx");
    let listing = |version: &str| {
        format!(
            r#"{{"dependencies": {{"corepack": {{"version": "0.37.0", "path": "{0}/corepack"}}, "@fx/tx": {{"version": "{version}", "path": "{1}"}}, "odd": {{}}}}}}"#,
            prefix.display(),
            package.display()
        )
    };
    let (before, after) = (listing("3.2.0"), listing("3.3.0"));
    let listed = Rc::new(Cell::new(0));
    let fake = Fake::new(Box::new(move |program, arguments, _| {
        assert_eq!(program, "npm");
        if arguments[0] == "ls" {
            listed.set(listed.get() + 1);
            return Ok(printed(
                0,
                if listed.get() == 1 { &before } else { &after },
                "",
            ));
        }
        Ok(printed(0, "added 1 package", ""))
    }));
    let outcome = rig.run(&fake, location);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome
            .out
            .contains("tx: updated to 3.3.0 by `npm install --global @fx/tx@latest`\n"),
        "{outcome:?}"
    );
    assert_eq!(
        fake.commands()[0],
        "npm ls --global --json --long --depth=0"
    );
    let calls = fake.calls.borrow();
    assert_eq!(
        calls[1]
            .2
            .get("npm_config_min_release_age")
            .map(|value| value.to_string_lossy().into_owned())
            .as_deref(),
        Some("0")
    );
    let unlisted = Fake::new(Box::new(|_, _, _| Ok(printed(0, "[]", ""))));
    let outcome = rig.run(&unlisted, rig.sandbox.path("x/node_modules/tx"));
    assert!(
        outcome.err.contains("npm reports no tool that owns"),
        "{outcome:?}"
    );
}

type Case<'a> = (Vec<(&'a str, String)>, PathBuf, bool);

#[test]
fn every_mise_install_directory_is_recognized_in_mise_precedence() {
    let rig = Rig::new();
    let path = |relative: &str| rig.sandbox.path(relative);
    let installs = path("relocated");
    let data = path("data-dir");
    let system = path("system");
    let system_data = path("system-data");
    let shared = format!(
        "relative:{}:{}",
        path("shared-a").display(),
        path("shared-b").display()
    );
    let tool = "github-fx-tx/3.2.0/tx";
    for store in [
        installs.clone(),
        data.join("installs"),
        system.clone(),
        system_data.join("installs"),
        path("shared-a"),
        path("shared-b"),
    ] {
        std::fs::create_dir_all(store).expect("a store");
    }
    let cases: [Case; 8] = [
        (
            vec![("MISE_INSTALLS_DIR", installs.display().to_string())],
            installs.join(tool),
            true,
        ),
        (
            vec![
                ("MISE_INSTALLS_DIR", installs.display().to_string()),
                ("MISE_DATA_DIR", data.display().to_string()),
            ],
            data.join("installs").join(tool),
            false,
        ),
        (
            vec![
                ("MISE_INSTALLS_DIR", String::new()),
                ("MISE_DATA_DIR", data.display().to_string()),
            ],
            data.join("installs").join(tool),
            true,
        ),
        (
            vec![("MISE_SYSTEM_INSTALLS_DIR", system.display().to_string())],
            system.join(tool),
            true,
        ),
        (
            vec![
                ("MISE_SYSTEM_INSTALLS_DIR", system.display().to_string()),
                ("MISE_SYSTEM_DATA_DIR", system_data.display().to_string()),
            ],
            system_data.join("installs").join(tool),
            false,
        ),
        (
            vec![("MISE_SYSTEM_DATA_DIR", system_data.display().to_string())],
            system_data.join("installs").join(tool),
            true,
        ),
        (
            vec![("MISE_SHARED_INSTALL_DIRS", shared.clone())],
            path("shared-b").join(tool),
            true,
        ),
        (
            vec![("MISE_SHARED_INSTALL_DIRS", shared)],
            path("relative").join(tool),
            false,
        ),
    ];
    for (variables, location, managed) in cases {
        let fake = Fake::new(Box::new(|_, _, _| Ok(printed(1, "", ""))));
        let mut setup = Setup::new(&rig.sandbox, &rig.server);
        setup.build.release = true;
        setup.programs = &fake;
        for (key, value) in &variables {
            setup.environment = setup.environment.clone().with(key, value);
        }
        setup.location = Ok(location.clone());
        let outcome = setup.run(&["tx"]);
        let asked = fake
            .commands()
            .iter()
            .any(|command| command.starts_with("mise "));
        assert_eq!(asked, managed, "{variables:?} {location:?} {outcome:?}");
    }
}

#[test]
fn symlinked_ancestors_of_a_store_are_resolved_before_comparing() {
    let rig = Rig::new();
    let path = |relative: &str| rig.sandbox.path(relative);
    let tool = "github-fx-tx/3.2.0";
    for store in [
        "real/mise/installs",
        "real/shared",
        "real/opt",
        "real/opt-other",
    ] {
        std::fs::create_dir_all(path(store).join(tool)).expect("a store");
    }
    std::os::unix::fs::symlink(path("real"), path("link")).expect("a link");
    let link = |relative: &str| path("link").join(relative).display().to_string();
    let cases: [Case; 3] = [
        (
            vec![("MISE_DATA_DIR", link("mise"))],
            path("real/mise/installs").join(tool).join("tx"),
            true,
        ),
        (
            vec![("MISE_SHARED_INSTALL_DIRS", link("shared"))],
            path("real/shared").join(tool).join("tx"),
            true,
        ),
        (
            vec![("MISE_INSTALLS_DIR", link("opt"))],
            path("real/opt-other").join(tool).join("tx"),
            false,
        ),
    ];
    for (variables, location, managed) in cases {
        let fake = Fake::new(Box::new(|_, _, _| Ok(printed(1, "", ""))));
        let mut setup = Setup::new(&rig.sandbox, &rig.server);
        setup.build.release = true;
        setup.programs = &fake;
        for (key, value) in &variables {
            setup.environment = setup.environment.clone().with(key, value);
        }
        setup.location = Ok(location.clone());
        let outcome = setup.run(&["tx"]);
        let asked = fake
            .commands()
            .iter()
            .any(|command| command.starts_with("mise "));
        assert_eq!(asked, managed, "{variables:?} {location:?} {outcome:?}");
    }
    let reported = mise_listing(&link("mise/installs/github-fx-tx"), &["3.2.0"]);
    let fake = Fake::new(Box::new(move |_, arguments, _| {
        Ok(match arguments[0].as_str() {
            "ls" => printed(0, &reported, ""),
            _ => printed(0, "upgraded", ""),
        })
    }));
    let mut setup = Setup::new(&rig.sandbox, &rig.server);
    setup.build.release = true;
    setup.programs = &fake;
    setup.environment = setup
        .environment
        .clone()
        .with("MISE_DATA_DIR", path("real/mise"));
    setup.location = Ok(path("real/mise/installs").join(tool).join("tx"));
    let outcome = setup.run(&["tx"]);
    assert!(
        fake.commands().contains(&format!("mise upgrade {TOOL}")),
        "{outcome:?}"
    );
}

fn npm_listing(package: &std::path::Path, version: &str) -> String {
    format!(
        r#"{{"dependencies": {{"@fx/tx": {{"version": "{version}", "path": "{}"}}}}}}"#,
        package.display()
    )
}

#[test]
fn npm_under_a_mise_managed_node_is_delegated_to_npm() {
    let rig = Rig::new();
    let node = rig.sandbox.path("data/mise/installs/node/22.0.0");
    let package = node.join("lib/node_modules/@fx/tx");
    std::fs::create_dir_all(package.join("bin")).expect("an installed package");
    let location = package.join("bin/tx");
    let mise = format!(
        r#"{{"node": [{{"version": "22.0.0", "install_path": "{}"}}]}}"#,
        node.display()
    );
    let answer = |npm: Option<String>, mise: String| -> Answer {
        let listed = Rc::new(Cell::new(0));
        let upgraded = npm_listing(&package, "3.3.0");
        Box::new(move |program, arguments, _| {
            Ok(match (program, arguments[0].as_str(), &npm) {
                ("npm", "ls", Some(_)) if listed.get() > 0 => printed(0, &upgraded, ""),
                ("npm", "ls", Some(npm)) => {
                    listed.set(1);
                    printed(0, npm, "")
                }
                ("npm", "ls", None) => printed(1, "", "npm is broken"),
                ("mise", "ls", _) => printed(0, &mise, ""),
                _ => printed(0, "done", ""),
            })
        })
    };
    let owned = Fake::new(answer(Some(npm_listing(&package, "3.2.0")), mise.clone()));
    let outcome = rig.run(&owned, location.clone());
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome
            .out
            .contains("tx: updated to 3.3.0 by `npm install --global @fx/tx@latest`\n"),
        "{outcome:?}"
    );
    assert!(
        owned
            .commands()
            .iter()
            .all(|command| command.starts_with("npm ")),
        "{:?}",
        owned.commands()
    );
    let unclaimed = Fake::new(answer(
        Some(r#"{"dependencies": {}}"#.to_owned()),
        mise.clone(),
    ));
    let outcome = rig.run(&unclaimed, location.clone());
    assert_eq!(
        (outcome.code, outcome.err),
        (
            1,
            format!(
                "tx: tx: npm reports no tool that owns {}; tx does not replace a file that npm manages\n",
                location.display()
            )
        )
    );
    assert_eq!(
        unclaimed.commands(),
        vec!["npm ls --global --json --long --depth=0".to_owned()]
    );
    assert!(!location.exists());
    assert!(
        rig.server
            .requests()
            .iter()
            .all(|request| !request.contains("/download/"))
    );
    let broken = Fake::new(answer(None, mise));
    let outcome = rig.run(&broken, location.clone());
    assert_eq!(
        outcome.err,
        format!(
            "tx: tx: npm could not be asked which tool owns {}: `npm ls --global --json --long --depth=0` failed: npm is broken; tx does not replace a file that npm manages\n",
            location.display()
        )
    );
    assert_eq!(
        broken.commands(),
        vec!["npm ls --global --json --long --depth=0".to_owned()]
    );
}
