use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink},
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};
use tx_market::{
    git::{Git, SystemGit},
    library::{BOUND, Library},
    manifest::MANIFEST,
};

use crate::support::{Response, Sandbox, Scripted, VERSION, manifest, plugin};

const SOURCE: &str = "export const a = 1;";

fn list(sandbox: &Sandbox, git: &dyn Git) -> Result<Value, String> {
    let environment = sandbox.environment();
    Library {
        store: sandbox.store(),
        git,
        environment: &environment,
        running: VERSION,
    }
    .list()
}

fn listed(sandbox: &Sandbox, name: &str) -> Value {
    let all = list(sandbox, &SystemGit).expect("a list");
    let mut found = all.as_array().expect("an array").iter();
    found
        .find(|marketplace| marketplace["name"] == name)
        .cloned()
        .expect("the marketplace is listed")
}

fn asked(
    sandbox: &Sandbox,
    git: &dyn Git,
    name: &str,
    path: &str,
    commit: Option<&str>,
) -> Result<String, String> {
    let environment = sandbox.environment();
    let read = Library {
        store: sandbox.store(),
        git,
        environment: &environment,
        running: VERSION,
    }
    .read(name, path, commit);
    read.map(|bytes| String::from_utf8(bytes).expect("UTF-8"))
}

fn read(sandbox: &Sandbox, name: &str, path: &str) -> Result<String, String> {
    asked(sandbox, &SystemGit, name, path, None)
}

fn notes() -> String {
    manifest(&plugin("notes", "plugins/notes/index.ts"))
}

fn files(manifest: &str) -> Vec<(&str, &str)> {
    vec![
        (MANIFEST, manifest),
        ("plugins/notes/index.ts", SOURCE),
        ("docs/guide.md", "guide"),
    ]
}

fn clone(sandbox: &Sandbox, full: bool, files: &[(&str, &str)]) {
    let url = Sandbox::url(&sandbox.repository("tools", files));
    let mut arguments = vec!["add", "--approve"];
    if full {
        arguments.push("--full");
    }
    arguments.push(&url);
    let outcome = sandbox.run(&arguments);
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

fn refer(sandbox: &Sandbox, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = sandbox.directory(&format!("work/{name}"), files);
    let outcome = sandbox.run(&["add", "--approve", name]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    root
}

fn head(sandbox: &Sandbox, directory: &Path) -> String {
    let printed = sandbox.git(directory, &["rev-parse", "HEAD"]);
    printed.trim().to_owned()
}

fn moved(sandbox: &Sandbox, files: &[(&str, &str)]) -> String {
    let author = sandbox.path("authors/tools");
    sandbox.commit(&author, files);
    let checkout = sandbox.store().path("tools");
    sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
    let commit = head(sandbox, &author);
    sandbox.git(&checkout, &["checkout", "--quiet", "--detach", &commit]);
    commit
}

#[test]
fn a_clone_is_listed_as_committed_and_withheld_as_checked_out() {
    let sandbox = Sandbox::new();
    let committed = r#"{"title": "Tools", "plugins": [{"name": "notes", "entry": "plugins/notes/index.ts", "icon": {"path": "x"}}]}"#;
    clone(&sandbox, false, &files(committed));
    let checkout = sandbox.store().path("tools");
    let commit = head(&sandbox, &checkout);
    let expected = |withheld: Value| {
        json!({
            "name": "tools",
            "live": false,
            "commit": commit,
            "manifest": serde_json::from_str::<Value>(committed).expect("JSON"),
            "withheld": withheld,
            "blocked": [],
            "withheldWeb": [],
        })
    };
    assert_eq!(listed(&sandbox, "tools"), expected(json!([])));
    let edited = manifest(
        r#"{"name": "notes", "entry": "plugins/notes/index.ts", "capabilities": {"exec": ["git"]}}"#,
    );
    fs::write(checkout.join(MANIFEST), edited).expect("an edit");
    assert_eq!(listed(&sandbox, "tools"), expected(json!(["notes"])));
    let invalid = manifest(r#"{"name": "notes", "entry": "a.ts", "capabilities": {"secret": 1}}"#);
    fs::write(checkout.join(MANIFEST), &invalid).expect("an invalid edit");
    let told = |words: &str| {
        let problem = listed(&sandbox, "tools")["problem"].to_string();
        assert!(problem.contains(words), "{problem}");
    };
    told("secret");
    fs::write(checkout.join(".git/secret.json"), invalid).expect("a file");
    fs::remove_file(checkout.join(MANIFEST)).expect("removed");
    symlink("../.git/secret.json", checkout.join(MANIFEST)).expect("a link");
    told(".tx/config.json does not resolve to a file");
}

#[test]
fn every_marketplace_is_listed_whatever_its_state() {
    let sandbox = Sandbox::new();
    assert_eq!(list(&sandbox, &SystemGit), Ok(json!([])));
    let notes = notes();
    for name in [
        "file", "gone", "hidden", "invalid", "linked", "live", "outside",
    ] {
        refer(&sandbox, name, &files(&notes));
    }
    let later = format!(r#"{{"tx": ">=99", {}"#, &notes[1..]);
    sandbox.directory("work/later", &files(&later));
    symlink(sandbox.path("work/later"), sandbox.store().path("later")).expect("a reference");
    let work = |path: &str| sandbox.path(&format!("work/{path}"));
    fs::remove_dir_all(work("gone")).expect("removed");
    fs::remove_dir_all(work("file")).expect("removed");
    fs::write(work("file"), "a file").expect("a file");
    fs::write(work(&format!("invalid/{MANIFEST}")), "{").expect("an invalid manifest");
    fs::create_dir(work("linked/.git")).expect("a repository");
    fs::rename(
        work(&format!("linked/{MANIFEST}")),
        work("linked/.git/moved.json"),
    )
    .expect("moved");
    symlink("../.git/moved.json", work(&format!("linked/{MANIFEST}"))).expect("a link");
    let secret =
        r#"{"plugins": [{"name": "a", "entry": "a.ts", "capabilities": {"secret": true}}]}"#;
    sandbox.write("work/hidden/.git/secret.json", secret);
    fs::remove_file(work(&format!("hidden/{MANIFEST}"))).expect("removed");
    symlink("../.git/secret.json", work(&format!("hidden/{MANIFEST}"))).expect("a link");
    fs::rename(
        work(&format!("outside/{MANIFEST}")),
        sandbox.path("outside.json"),
    )
    .expect("moved");
    symlink(
        sandbox.path("outside.json"),
        work(&format!("outside/{MANIFEST}")),
    )
    .expect("a link");
    let marketplaces = sandbox.store().marketplaces();
    symlink("looping", marketplaces.join("looping")).expect("a looping reference");
    fs::write(marketplaces.join("stray"), "a file").expect("a stray file");
    fs::create_dir(marketplaces.join("plain")).expect("a directory that is no checkout");
    let parsed: Value = serde_json::from_str(&notes).expect("JSON");
    let broken = |name: &str, live: bool, problem: &str| json!({ "name": name, "live": live, "withheld": [], "blocked": [], "withheldWeb": [], "problem": problem });
    let all = list(&sandbox, &SystemGit).expect("a list");
    assert_eq!(
        all,
        json!([
            broken("file", true, "the path it refers to is no longer a directory"),
            broken("gone", true, "the directory it refers to no longer exists"),
            broken("hidden", true, ".tx/config.json does not resolve to a file"),
            broken("invalid", true, ".tx/config.json is not valid JSON"),
            { "name": "later", "live": true, "manifest": serde_json::from_str::<Value>(&later).expect("JSON"), "withheld": [], "blocked": [], "withheldWeb": [], "problem": all[4]["problem"] },
            { "name": "linked", "live": true, "withheld": [], "blocked": [], "withheldWeb": [], "problem": ".tx/config.json does not resolve to a file" },
            { "name": "live", "live": true, "manifest": parsed, "withheld": [], "blocked": [], "withheldWeb": [] },
            broken("looping", true, "the directory it refers to cannot be inspected"),
            broken("outside", true, ".tx/config.json resolves outside the marketplace"),
            broken("plain", false, "Git finds no commit installed"),
            broken("stray", false, "it is neither a checkout nor a reference to a directory"),
        ])
    );
    let refused = all[4]["problem"].as_str().expect("a problem");
    assert!(refused.contains("requires tx >=99"), "{refused}");
}

#[test]
fn a_plugin_is_withheld_for_each_reason_it_would_not_run_and_a_hidden_one_is_not() {
    let sandbox = Sandbox::new();
    let plugins = manifest(
        r#"{"name": "asks", "entry": "plugins/notes/index.ts", "capabilities": {"exec": ["git"]}},
        {"name": "lacks", "entry": "plugins/notes/index.ts", "uses": {"nobody": "^1.0.0"}},
        {"name": "notes", "entry": "plugins/notes/index.ts"},
        {"name": "rests", "entry": "plugins/notes/index.ts", "uses": {"asks": "^1.0.0"}}"#,
    );
    refer(&sandbox, "alpha", &files(&notes()));
    sandbox.directory("work/beta", &files(&plugins));
    let outcome = sandbox.run(&["add", "beta"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let beta = listed(&sandbox, "beta");
    assert_eq!(beta["withheld"], json!(["asks", "lacks", "rests"]));
    assert_eq!(
        beta["blocked"],
        json!([
            { "plugin": "lacks", "problem": "it uses nobody ^1.0.0, but no installed plugin is named nobody; install a marketplace whose nobody provides a version in ^1.0.0" },
            { "plugin": "rests", "problem": "it uses asks ^1.0.0, but plugin asks of marketplace beta provides nothing to other plugins; install a marketplace whose asks provides a version in ^1.0.0" },
        ])
    );
    let record = sandbox.path("data/tx/approvals/alpha.json");
    fs::create_dir_all(record.parent().expect("a parent")).expect("a directory");
    fs::write(&record, "secret").expect("a record nobody can read");
    let alpha = listed(&sandbox, "alpha");
    assert_eq!(alpha["withheld"], json!(["notes"]));
    assert_eq!(
        alpha["blocked"],
        json!([{ "plugin": "notes", "problem": "the approvals of marketplace alpha cannot be read" }])
    );
    assert!(alpha.get("problem").is_none(), "{alpha}");
    let all = list(&sandbox, &SystemGit).expect("a list").to_string();
    let root = sandbox.path("data").display().to_string();
    assert!(!all.contains("secret") && !all.contains(&root), "{all}");
}

#[test]
fn a_plugin_is_blocked_with_its_reason_only_once_its_own_approval_is_given() {
    let sandbox = Sandbox::new();
    let entry = "plugins/notes/index.ts";
    let declared =
        |name: &str, fields: &str| format!(r#"{{"name": "{name}", "entry": "{entry}"{fields}}}"#);
    let uses = |name: &str, range: &str| format!(r#", "uses": {{"{name}": "{range}"}}"#);
    let exec = r#", "capabilities": {"exec": ["git"]}"#;
    let provides = r#", "provides": {"version": "1.0.0"}"#;
    let hidden = declared("hidden", "");
    let widgets = declared("widgets", &format!("{provides}{exec}"));
    refer(&sandbox, "alpha", &files(&manifest(&hidden)));
    refer(&sandbox, "kit", &files(&manifest(&widgets)));
    let record = sandbox.path("data/tx/approvals/kit.json");
    fs::remove_file(&record).expect("the approval is withdrawn");
    let later = manifest(&declared("late", provides)).replacen('{', r#"{"tx": ">=99", "#, 1);
    refer(&sandbox, "later", &files(&later));
    let plugins = [
        declared("both", &format!("{}{exec}", uses("nobody", "^1.0.0"))),
        declared("early", &uses("late", "^1.0.0")),
        declared("hidden", &uses("nobody", "^1.0.0")),
        declared("loop", &format!("{}{provides}", uses("ring", "^1.0.0"))),
        declared("old", &uses("widgets", "^2.0.0")),
        declared("ring", &format!("{}{provides}", uses("loop", "^1.0.0"))),
        declared("waits", &uses("widgets", "^1.0.0")),
    ]
    .join(",");
    sandbox.directory("work/beta", &files(&manifest(&plugins)));
    let outcome = sandbox.run(&["add", "beta"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let beta = |member: &str| listed(&sandbox, "beta")[member].clone();
    let withheld = json!(["both", "early", "loop", "old", "ring", "waits"]);
    let refused = listed(&sandbox, "later")["problem"].clone();
    let refused = refused.as_str().expect("a problem");
    let early = json!({ "plugin": "early", "problem": format!("it uses late ^1.0.0, but plugin late is refused: {refused}") });
    let looping = json!({ "plugin": "loop", "problem": "it uses ring ^1.0.0, but ring is part of a cycle of plugins that use each other (ring -> loop -> ring); remove the cycle from the manifests" });
    let old = json!({ "plugin": "old", "problem": "it uses widgets ^2.0.0, but plugin widgets of marketplace kit provides 1.0.0; update marketplace kit, or install a marketplace whose widgets provides a version in ^2.0.0" });
    let ring = json!({ "plugin": "ring", "problem": "it uses loop ^1.0.0, but loop is part of a cycle of plugins that use each other (loop -> ring -> loop); remove the cycle from the manifests" });
    assert_eq!(beta("withheld"), withheld);
    assert_eq!(beta("blocked"), json!([early, looping, old, ring]));

    let approved = sandbox.run(&["approve", "beta", "--approve"]);
    assert_eq!(approved.code, 0, "{approved:?}");
    let both = json!({ "plugin": "both", "problem": "it uses nobody ^1.0.0, but no installed plugin is named nobody; install a marketplace whose nobody provides a version in ^1.0.0" });
    let waits = json!({ "plugin": "waits", "problem": "it uses widgets ^1.0.0, but plugin widgets of marketplace kit is withheld until approved; open widgets or run `tx marketplace approve kit` to approve it" });
    assert_eq!(beta("withheld"), withheld);
    assert_eq!(
        beta("blocked"),
        json!([both, early, looping, old, ring, waits])
    );

    fs::write(&record, "secret").expect("a record nobody can read");
    assert_eq!(
        beta("blocked")[5],
        json!({ "plugin": "waits", "problem": "it uses widgets ^1.0.0, but plugin widgets of marketplace kit cannot run: the approvals of marketplace kit cannot be read" })
    );
    let all = list(&sandbox, &SystemGit).expect("a list").to_string();
    for place in ["data", "work"] {
        let root = sandbox.path(place).display().to_string();
        assert!(!all.contains(&root), "{all}");
    }
    assert!(!all.contains("secret"), "{all}");
}

#[test]
fn a_browser_module_that_should_not_be_served_is_told_apart_from_a_plugin_that_would_not_run() {
    let sandbox = Sandbox::new();
    let entry = "plugins/notes/index.ts";
    let face = |name: &str, fields: &str| {
        format!(r#"{{"name": "{name}", "entry": "{entry}", "web": "{entry}"{fields}}}"#)
    };
    let provided = r#", "provides": {"version": "1.0.0"}"#;
    refer(
        &sandbox,
        "alpha",
        &files(&manifest(&face("hidden", provided))),
    );
    refer(
        &sandbox,
        "kit",
        &files(&manifest(&face("widgets", provided))),
    );
    let uses = |name: &str| format!(r#", "webUses": {{"{name}": "^1.0.0"}}"#);
    let later = [face("late", provided), face("loose", &uses("nobody"))].join(",");
    let later = manifest(&later).replacen('{', r#"{"tx": ">=99", "#, 1);
    refer(&sandbox, "later", &files(&later));
    let refused = listed(&sandbox, "later");
    assert_eq!(
        (&refused["withheld"], &refused["withheldWeb"]),
        (&json!([]), &json!([]))
    );
    let plugins = [
        face("asks", r#", "capabilities": {"exec": ["git"]}"#),
        face("early", &uses("late")),
        face("hidden", &uses("nobody")),
        face("lacks", &uses("nobody")),
        face("plain", ""),
        face("waits", &uses("widgets")),
    ]
    .join(",");
    sandbox.directory("work/beta", &files(&manifest(&plugins)));
    let outcome = sandbox.run(&["add", "beta"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let beta = listed(&sandbox, "beta");
    assert_eq!(beta["withheld"], json!(["asks"]));
    let held = beta["withheldWeb"].as_array().expect("a list");
    assert_eq!(held.len(), 3, "{beta}");
    assert_eq!(held[0]["plugin"], "early");
    assert_eq!(
        held[1..],
        [
            json!({ "plugin": "lacks", "problem": "it uses nobody ^1.0.0, but no installed plugin is named nobody; install a marketplace whose nobody provides a version in ^1.0.0" }),
            json!({ "plugin": "waits" }),
        ]
    );
    let refused = held[0]["problem"].as_str().expect("a problem");
    assert!(
        refused.starts_with("it uses late ^1.0.0, but plugin late is refused: marketplace later requires tx >=99, but this is tx "),
        "{refused}"
    );
    assert_eq!(
        sandbox.run(&["approve", "beta", "--approve"]).code,
        0,
        "approved"
    );
    assert_eq!(
        listed(&sandbox, "beta")["withheldWeb"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let record = sandbox.path("data/tx/approvals/kit.json");
    fs::create_dir_all(record.parent().expect("a parent")).expect("a directory");
    fs::write(&record, "secret").expect("a record nobody can read");
    assert_eq!(
        listed(&sandbox, "beta")["withheldWeb"][2],
        json!({ "plugin": "waits", "problem": "it uses widgets ^1.0.0, but the browser module of plugin widgets of marketplace kit cannot be served: the approvals of marketplace kit cannot be read" })
    );
    let all = list(&sandbox, &SystemGit).expect("a list").to_string();
    for place in ["data", "work"] {
        let root = sandbox.path(place).display().to_string();
        assert!(!all.contains(&root), "{all}");
    }
    assert!(!all.contains("secret"), "{all}");
}

#[test]
fn a_clone_whose_manifest_cannot_be_told_says_why() {
    let sandbox = Sandbox::new();
    clone(&sandbox, true, &files(&notes()));
    let author = sandbox.path("authors/tools");
    let checkout = sandbox.store().path("tools");
    fs::write(checkout.join(".git/moved.json"), notes()).expect("a file");
    fs::remove_file(author.join(MANIFEST)).expect("removed");
    symlink("../.git/moved.json", author.join(MANIFEST)).expect("a link");
    let commit = moved(&sandbox, &[]);
    assert_eq!(
        listed(&sandbox, "tools"),
        json!({ "name": "tools", "live": false, "commit": commit, "withheld": [], "blocked": [], "withheldWeb": [], "problem": ".tx/config.json does not resolve to a file" })
    );
    fs::remove_file(author.join(MANIFEST)).expect("removed");
    moved(&sandbox, &[(MANIFEST, "{")]);
    fs::write(checkout.join(MANIFEST), notes()).expect("an edit");
    assert_eq!(
        listed(&sandbox, "tools")["problem"],
        ".tx/config.json is not valid JSON"
    );
    fs::write(checkout.join(".git/HEAD"), "ref: refs/heads/none\n").expect("no commit");
    let headless = listed(&sandbox, "tools");
    assert_eq!(headless["problem"], "Git finds no commit installed");
    assert!(headless.get("commit").is_none());
    assert_eq!(
        read(&sandbox, "tools", "docs/guide.md"),
        Err("Git finds no commit installed of marketplace tools".to_owned())
    );
}

#[test]
fn a_store_that_cannot_be_read_is_told_without_its_path() {
    let sandbox = Sandbox::new();
    sandbox.write("data/tx/marketplaces", "a file");
    let problem = "the installed marketplaces cannot be read".to_owned();
    assert_eq!(list(&sandbox, &SystemGit), Err(problem.clone()));
    assert_eq!(read(&sandbox, "tools", "a.ts"), Err(problem));
}

#[test]
fn only_a_well_formed_argument_is_accepted_or_repeated() {
    let sandbox = Sandbox::new();
    clone(&sandbox, false, &files(&notes()));
    refer(&sandbox, "live", &files(&notes()));
    for name in ["tools", "live"] {
        for path in [
            "",
            "/etc/passwd",
            "plugins//notes",
            "plugins/",
            "./plugins/notes/index.ts",
            "plugins/../docs/guide.md",
            "..",
            ".git",
            ".git/config",
            "a\0b",
            "a\nb",
            "a\rb",
            "a\u{2028}b",
        ] {
            assert_eq!(
                read(&sandbox, name, path),
                Err("the path must be parts joined by `/`, none of them empty, `.` or `..`, the first not `.git`, with no NUL and no line break".to_owned()),
                "{path:?}"
            );
        }
        for (path, problem) in [
            ("docs", "is not a regular file"),
            ("docs/absent.md", "does not resolve to a file"),
            ("docs/guide.md/more", "does not resolve to a file"),
        ] {
            assert_eq!(
                read(&sandbox, name, path),
                Err(format!("{path} of marketplace {name} {problem}"))
            );
        }
        assert_eq!(
            read(&sandbox, name, "plugins/notes/index.ts"),
            Ok(SOURCE.to_owned())
        );
    }
    for name in ["", "/etc", "https://user:secret@example.com/x", ".tools"] {
        assert_eq!(
            read(&sandbox, name, "a.ts"),
            Err("the marketplace's name is not one a marketplace can have".to_owned())
        );
    }
    assert_eq!(
        read(&sandbox, "absent", "a.ts"),
        Err("marketplace absent is not installed".to_owned())
    );
    let head = head(&sandbox, &sandbox.store().path("tools"));
    for commit in ["HEAD", "main", &head[..7], &head.to_uppercase()] {
        assert_eq!(
            asked(&sandbox, &SystemGit, "tools", "docs/guide.md", Some(commit)),
            Err("the commit must be a full hash in lower case".to_owned())
        );
    }
    assert_eq!(
        asked(&sandbox, &SystemGit, "live", "docs/guide.md", Some(&head)),
        Err(
            "marketplace live is a local directory, which is read as it is and has no commits"
                .to_owned()
        )
    );
}

#[test]
fn links_are_followed_to_files_inside_and_outside_the_repository() {
    let sandbox = Sandbox::new();
    let secret = sandbox.write("secret", "secret");
    let author = sandbox.path("authors/tools");
    let root = sandbox.path("work/live");
    for root in [&author, &root] {
        fs::create_dir_all(root.join("links")).expect("a directory");
        for (name, target) in [
            ("file", "../docs/./guide.md"),
            ("folder", "../docs"),
            ("chained", "folder/../docs/guide.md"),
            ("loop", "loop"),
            ("gone", "nowhere"),
            ("repository", "../.git/config"),
            ("climbing", "../../../secret"),
        ] {
            symlink(target, root.join("links").join(name)).expect("a link");
        }
        symlink(&secret, root.join("links/absolute")).expect("a link");
        let unreadable = OsStr::from_bytes(b"\xff.ts");
        symlink(unreadable, root.join("links/undecodable")).expect("a link");
        fs::write(root.join("links/\u{fffd}.ts"), "another file").expect("a file");
    }
    clone(&sandbox, true, &files(&notes()));
    sandbox.write("work/live/.git/config", "secret");
    refer(&sandbox, "live", &files(&notes()));
    for name in ["tools", "live"] {
        for path in ["links/file", "links/folder/guide.md", "links/chained"] {
            assert_eq!(read(&sandbox, name, path), Ok("guide".to_owned()), "{path}");
        }
        for (path, problem) in [
            ("links/folder", "is not a regular file"),
            ("links/loop", "does not resolve to a file"),
            ("links/gone", "does not resolve to a file"),
            ("links/undecodable", "does not resolve to a file"),
            ("links/repository", "does not resolve to a file"),
            ("links/climbing", "resolves outside the marketplace"),
            ("links/absolute", "resolves outside the marketplace"),
        ] {
            assert_eq!(
                read(&sandbox, name, path),
                Err(format!("{path} of marketplace {name} {problem}"))
            );
        }
    }
    fs::rename(root.join(".git"), root.join("moved")).expect("moved");
    symlink("moved", root.join(".git")).expect("a linked repository");
    assert_eq!(
        read(&sandbox, "live", "moved/config"),
        Err("moved/config of marketplace live does not resolve to a file".to_owned())
    );
}

#[test]
fn a_link_is_followed_only_when_a_file_system_could_hold_its_target() {
    let sandbox = Sandbox::new();
    clone(&sandbox, true, &files(&notes()));
    let checkout = sandbox.store().path("tools");
    for (parts, expected) in [
        (2041, Ok("guide".to_owned())),
        (
            2042,
            Err("long of marketplace tools does not resolve to a file".to_owned()),
        ),
    ] {
        let target = format!("{}docs/guide.md", "./".repeat(parts));
        let target = sandbox.write("target", &target).display().to_string();
        let blob = sandbox.git(&checkout, &["hash-object", "-w", &target]);
        let entry = format!("120000,{},long", blob.trim());
        sandbox.git(&checkout, &["update-index", "--add", "--cacheinfo", &entry]);
        let tree = sandbox.git(&checkout, &["write-tree"]);
        let commit = sandbox.git(&checkout, &["commit-tree", "-m", "long", tree.trim()]);
        let commit = commit.trim();
        let name = format!("refs/tx/held/1-{commit}");
        sandbox.git(&checkout, &["update-ref", &name, commit]);
        assert_eq!(
            asked(&sandbox, &SystemGit, "tools", "long", Some(commit)),
            expected
        );
    }
}

#[test]
fn a_live_file_is_read_as_it_is_and_nothing_else_is_opened() {
    let sandbox = Sandbox::new();
    let root = refer(&sandbox, "live", &files(&notes()));
    fs::write(root.join("docs/guide.md"), "edited").expect("an edit");
    assert_eq!(
        read(&sandbox, "live", "docs/guide.md"),
        Ok("edited".to_owned())
    );
    let made = Command::new("mkfifo")
        .arg(root.join("docs/pipe"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    assert_eq!(
        read(&sandbox, "live", "docs/pipe"),
        Err("docs/pipe of marketplace live is not a regular file".to_owned())
    );
    fs::remove_dir_all(&root).expect("removed");
    assert_eq!(
        read(&sandbox, "live", "docs/guide.md"),
        Err("docs/guide.md of marketplace live cannot be read".to_owned())
    );
}

#[test]
fn a_commit_gives_the_same_bytes_whatever_the_checkout_holds() {
    let sandbox = Sandbox::new();
    clone(&sandbox, false, &files(&notes()));
    let checkout = sandbox.store().path("tools");
    let first = head(&sandbox, &checkout);
    let path = "plugins/notes/index.ts";
    let at = |commit: &str| asked(&sandbox, &SystemGit, "tools", path, Some(commit));
    let hold = |time: u64, commit: &str| {
        let name = format!("refs/tx/held/{time}-{commit}");
        sandbox.git(&checkout, &["update-ref", &name, commit]);
    };
    let second = moved(&sandbox, &[(path, "second")]);
    let unkept = Err(format!(
        "commit {first} of marketplace tools was not installed or is no longer kept"
    ));
    assert_eq!(at(&first), unkept);
    hold(1, &first);
    fs::write(checkout.join(path), "edited").expect("an edit");
    let other = sandbox.write("other", "replaced");
    let other = sandbox.git(
        &checkout,
        &["hash-object", "-w", &other.display().to_string()],
    );
    for commit in [&first, &second] {
        let blob = sandbox.git(&checkout, &["rev-parse", &format!("{commit}:{path}")]);
        sandbox.git(&checkout, &["replace", blob.trim(), other.trim()]);
    }
    assert_eq!(at(&first), Ok(SOURCE.to_owned()));
    assert_eq!(at(&second), Ok("second".to_owned()));
    assert_eq!(read(&sandbox, "tools", path), Ok("second".to_owned()));
    let author = sandbox.path("authors/tools");
    sandbox.commit(&author, &[(path, "third")]);
    sandbox.git(&checkout, &["fetch", "--quiet", "origin"]);
    let third = head(&sandbox, &author);
    sandbox.git(&checkout, &["replace", &third, &second]);
    assert_eq!(
        at(&third),
        Err(format!(
            "commit {third} of marketplace tools was not installed or is no longer kept"
        ))
    );
}

#[test]
fn a_file_that_was_not_brought_is_refused_with_nothing_sent() {
    let sandbox = Sandbox::new();
    let author = sandbox.path("authors/tools");
    fs::create_dir_all(&author).expect("a directory");
    symlink("docs/guide.md", author.join("guide")).expect("a link");
    fs::create_dir_all(author.join("docs")).expect("a directory");
    symlink("../plugins/notes/index.ts", author.join("docs/link")).expect("a link");
    fs::create_dir_all(author.join("plugins/notes")).expect("a directory");
    symlink("../../docs/guide.md", author.join("plugins/notes/guide")).expect("a link");
    clone(&sandbox, false, &files(&notes()));
    sandbox.write("work/marker", "");
    let checkout = sandbox.store().path("tools");
    let missing = || {
        let objects = ["rev-list", "--objects", "--missing=print", "HEAD"];
        let printed = sandbox.git(&checkout, &objects);
        printed.lines().filter(|line| line.starts_with('?')).count()
    };
    let before = missing();
    assert!(before > 0);
    for path in ["docs/guide.md", "plugins/notes/guide", "docs/link"] {
        assert_eq!(
            read(&sandbox, "tools", path),
            Err(format!(
                "{path} of marketplace tools was not brought when the marketplace was added; remove it and add it again with `tx marketplace add --full`"
            ))
        );
    }
    assert_eq!(
        read(&sandbox, "tools", "docs/absent.md"),
        Err("docs/absent.md of marketplace tools does not resolve to a file".to_owned())
    );
    assert_eq!(missing(), before);
    let watched = Scripted::new(Vec::new());
    assert!(list(&sandbox, &watched).is_ok());
    for (arguments, environment) in watched.calls.borrow().iter() {
        let set = |key: &str| environment.get(key).and_then(OsStr::to_str);
        assert_eq!(set("GIT_NO_LAZY_FETCH"), Some("1"), "{arguments:?}");
        assert_eq!(set("GIT_ALLOW_PROTOCOL"), Some(""), "{arguments:?}");
    }
    sandbox.git(&checkout, &["cat-file", "blob", "HEAD:docs/guide.md"]);
    assert_eq!(
        read(&sandbox, "tools", "plugins/notes/guide"),
        Ok("guide".to_owned())
    );
}

#[test]
fn a_file_is_read_up_to_the_bound() {
    let sandbox = Sandbox::new();
    let (most, more) = ("a".repeat(BOUND), "a".repeat(BOUND + 1));
    let notes = notes();
    let mut large = files(&notes);
    large.extend([("most", most.as_str()), ("more", more.as_str())]);
    clone(&sandbox, true, &large);
    refer(&sandbox, "live", &large);
    for name in ["tools", "live"] {
        let read = |path: &str| read(&sandbox, name, path);
        assert_eq!(read("most").map(|text| text.len()), Ok(BOUND));
        assert_eq!(
            read("more"),
            Err(format!("more of marketplace {name} is larger than 8 MiB"))
        );
    }
}

#[test]
fn what_git_prints_is_never_told() {
    let sandbox = Sandbox::new();
    clone(&sandbox, true, &files(&notes()));
    let failing = |command: &'static str| {
        let hook = Box::new(|_: &Path, _: &[String]| Some("https://user:secret@example.com"));
        Scripted::new(vec![(vec![command], Response::Hook(hook))])
    };
    let read = |git: &Scripted| asked(&sandbox, git, "tools", "docs/guide.md", None);
    let named = |problem: &str| Err(format!("docs/guide.md of marketplace tools {problem}"));
    assert_eq!(read(&failing("ls-tree")), named("cannot be read"));
    let list = list(&sandbox, &failing("ls-tree")).expect("a list");
    assert_eq!(list[0]["problem"], ".tx/config.json cannot be read");
    let unprinted = Scripted::new(vec![(
        vec!["cat-file", "blob"],
        Response::Fail("https://user:secret@example.com"),
    )]);
    assert_eq!(read(&unprinted), named("cannot be read"));
    let head = "0".repeat(40);
    let kept = asked(
        &sandbox,
        &failing("for-each-ref"),
        "tools",
        "docs/guide.md",
        Some(&head),
    );
    assert_eq!(
        kept,
        Err(format!(
            "commit {head} of marketplace tools was not installed or is no longer kept"
        ))
    );
}
