use std::{
    fs::{self, File},
    io::Write,
    mem,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    fs::{Mode, OFlags, open},
    process::{Pid, Signal, kill_process},
};
use serde_json::{Value, json};

use crate::support::{PATIENCE, Sandbox, finished, git, plugin};

const READER: &str = "tx.command(async (invocation: Invocation) => {\n  const [marketplace, path, commit, compile] = invocation.args;\n  try {\n    if (path === undefined) {\n      invocation.out(JSON.stringify(await tx.marketplaces.list()));\n    } else if (compile !== undefined) {\n      invocation.out(JSON.stringify(await tx.marketplaces.module({ marketplace, path, commit })));\n    } else {\n      const file = commit === undefined ? { marketplace, path } : { marketplace, path, commit };\n      const bytes = await tx.marketplaces.read(file);\n      invocation.out(String.fromCharCode(...bytes));\n    }\n  } catch (error) {\n    invocation.out(`error: ${(error as Error).message}`);\n  }\n});\n";

const DECLARED: &str =
    r#"{"name": "reader", "entry": "r.ts", "capabilities": {"marketplaces": true}}"#;

#[test]
fn an_approved_command_lists_and_reads_what_is_installed() {
    let sandbox = Sandbox::new();
    let deep = format!(
        "export default {}1{};\n",
        "(".repeat(9000),
        ")".repeat(9000)
    );
    let root = sandbox.marketplace(
        "tools",
        DECLARED,
        &[
            ("r.ts", READER),
            (
                "part.ts",
                "type Hidden = string;\nexport { value } from \"./value.ts\";\n",
            ),
            ("deep.ts", &deep),
        ],
    );
    sandbox.marketplace("other", &plugin("notes", "n.ts"), &[("n.ts", "")]);
    git(&root, &["init", "--quiet"]);
    git(&root, &["add", "--all"]);
    git(&root, &["commit", "--quiet", "-m", "first"]);
    let commit = git(&root, &["rev-parse", "HEAD"]);
    for args in [
        ["reader"].as_slice(),
        &["reader", "tools", "part.ts", &commit, "compile"],
    ] {
        let withheld = sandbox.run(args);
        assert_eq!(withheld.code, Some(1), "{withheld:?}");
        assert_eq!(withheld.out, "");
        assert!(
            withheld.err.contains("is withheld until approved"),
            "{withheld:?}"
        );
    }
    sandbox.approved("tools");
    let ran = sandbox.run(&["reader"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let listed: Value = ran.out.trim_end().parse().expect("JSON");
    assert_eq!(listed[0]["name"], "other");
    assert_eq!(listed[1]["name"], "tools");
    assert_eq!(listed[1]["commit"], commit.as_str());
    assert_eq!(listed[1]["withheld"], Value::Array(Vec::new()));
    let read = sandbox.run(&["reader", "tools", "r.ts", &commit]);
    assert_eq!(read.out, READER, "{read:?}");
    let compiled = sandbox.run(&["reader", "tools", "part.ts", &commit, "compile"]);
    assert_eq!(
        compiled.out.trim_end().parse::<Value>().expect("JSON"),
        json!({
            "code": "export { value } from \"./value.ts\";\n",
            "imports": [{ "specifier": "./value.ts", "dynamic": false, "line": 2, "column": 23 }]
        })
    );
    let deep = sandbox.run(&["reader", "tools", "deep.ts", &commit, "compile"]);
    assert_eq!(deep.code, Some(0), "{:?}", deep.err);
    assert!(deep.out.starts_with("{\"code\":"), "{:?}", deep.err);
    let refused = sandbox.run(&["reader", "tools", "../r.ts"]);
    assert!(
        refused.out.starts_with(
            "error: tx.marketplaces.read failed: the path must be parts joined by `/`"
        ),
        "{refused:?}"
    );
}

const UPDATER: &str = "tx.command(async (invocation: Invocation) => {\n  try {\n    invocation.out(JSON.stringify(await tx.marketplaces.update(invocation.args[0] ?? \"\")));\n  } catch (error) {\n    invocation.out(`error: ${(error as Error).message}`);\n  }\n});\n";

const VIEWER: &str = "let said = \"idle\";\ntx.mount({\n  view: () => ({ type: \"text\", text: said }),\n  key: (pressed: Key) => {\n    if (pressed.key === \"u\") {\n      said = \"updating\";\n      tx.marketplaces.update(\"notes\").then(\n        ({ moved }) => {\n          said = `moved ${moved}`;\n        },\n        (error: unknown) => {\n          said = String(error);\n        },\n      );\n    }\n  },\n});\n";

struct Shop {
    sandbox: Sandbox,
    author: PathBuf,
    clone: PathBuf,
}

impl Shop {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let author = sandbox.path("notes");
        let clone = sandbox.data().join("tx/marketplaces/notes");
        fs::create_dir_all(&author).expect("a directory");
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        let shop = Self {
            sandbox,
            author,
            clone,
        };
        shop.commit(&plugin("notes", "n.ts"), &[("n.ts", "")]);
        shop.sandbox.marketplace(
            "tools",
            r#"{"name": "updater", "entry": "u.ts", "capabilities": {"marketplaces": true}}, {"name": "viewer", "entry": "v.ts", "capabilities": {"marketplaces": true}}"#,
            &[("u.ts", UPDATER), ("v.ts", VIEWER)],
        );
        shop.sandbox.approved("tools");
        git(&shop.author, &["config", "uploadpack.allowFilter", "true"]);
        let url = format!("file://{}", shop.author.display());
        let added = shop.sandbox.run(&["marketplace", "add", "--approve", &url]);
        assert_eq!(added.code, Some(0), "{added:?}");
        let sparse = ["config", "--get", "core.sparseCheckout"];
        assert_eq!(git(&shop.clone, &sparse), "true");
        shop
    }

    fn commit(&self, plugins: &str, files: &[(&str, &str)]) -> String {
        let manifest = format!(r#"{{"plugins": [{plugins}]}}"#);
        Sandbox::files(&self.author, &[(".tx/config.json", &manifest)]);
        Sandbox::files(&self.author, files);
        git(&self.author, &["add", "--all"]);
        git(&self.author, &["commit", "--quiet", "-m", "change"]);
        git(&self.author, &["rev-parse", "HEAD"])
    }

    fn update(&self, name: &str) -> String {
        let ran = self.sandbox.run(&["updater", name]);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
        ran.out.trim_end().to_owned()
    }
}

fn head(clone: &Path) -> String {
    git(clone, &["rev-parse", "HEAD"])
}

fn moving(clone: &Path) -> bool {
    !git(clone, &["for-each-ref", "refs/tx/held/"]).is_empty()
        && clone.join(".git/index.lock").exists()
}

#[test]
fn an_approved_command_updates_a_marketplace_and_is_told_what_is_withheld() {
    let shop = Shop::new();
    let approvals = shop.sandbox.data().join("tx/approvals/notes.json");
    let approved = fs::read_to_string(&approvals).ok();
    let next = shop.commit(
        r#"{"name": "notes", "entry": "n.ts", "capabilities": {"clipboard": true}}"#,
        &[],
    );
    assert_eq!(
        shop.update("notes").parse::<Value>().expect("JSON"),
        json!({
            "commit": next,
            "moved": true,
            "detail": "withheld until approved: notes; approve with `tx marketplace approve notes`"
        })
    );
    assert_eq!(head(&shop.clone), next);
    assert_eq!(fs::read_to_string(&approvals).ok(), approved);
}

#[test]
fn an_update_that_is_blocked_live_unknown_or_unapproved_is_refused() {
    let shop = Shop::new();
    let first = head(&shop.clone);
    shop.commit(&plugin("notes", "n.ts"), &[("n.ts", "export {};")]);
    fs::write(shop.clone.join("n.ts"), "mine").expect("an edit");
    let live = shop.sandbox.data().join("tx/marketplaces/live");
    symlink(&shop.author, live).expect("a reference");
    for (name, reason) in [
        (
            "notes",
            "blocked: tracked files carry local modifications (n.ts); commit, stash or discard them in its directory",
        ),
        (
            "live",
            "it is a live reference, which is never fetched or moved",
        ),
        ("gone", "no marketplace of that name is installed"),
    ] {
        assert_eq!(
            shop.update(name),
            format!("error: tx.marketplaces.update failed: {reason}")
        );
    }
    assert_eq!(head(&shop.clone), first);
    assert_eq!(
        fs::read_to_string(shop.clone.join("n.ts")).expect("the edit"),
        "mine"
    );
    fs::write(shop.clone.join("n.ts"), "").expect("the edit undone");
    fs::remove_file(shop.sandbox.data().join("tx/approvals/tools.json")).expect("an approval");
    let ran = shop.sandbox.run(&["updater", "notes"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
    assert!(ran.err.contains("tx marketplace approve tools"), "{ran:?}");
    assert_eq!(head(&shop.clone), first);
}

fn until(mut reached: impl FnMut() -> bool) {
    let started = Instant::now();
    while !reached() {
        assert!(started.elapsed() < PATIENCE, "it did not happen in time");
        thread::sleep(Duration::from_millis(10));
    }
}

struct Stalled {
    path: PathBuf,
    aside: PathBuf,
}

impl Stalled {
    fn new(sandbox: &Sandbox, path: PathBuf) -> Self {
        let aside = sandbox.path("aside");
        fs::write(&aside, fs::read(&path).unwrap_or_default()).expect("a copy");
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        let pipe = sandbox.path("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo runs").success());
        fs::rename(pipe, &path).expect("the pipe is in place");
        Self { path, aside }
    }

    fn reader(&self) -> File {
        let mut reader = None;
        until(|| {
            reader = open(&self.path, OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty()).ok();
            reader.is_some()
        });
        reader.expect("a reader").into()
    }

    fn release(self, mut reader: File) {
        let contents = fs::read(&self.aside).expect("the copy");
        fs::rename(&self.aside, &self.path).expect("the file is back");
        reader.write_all(&contents).expect("the reader goes on");
    }
}

fn fetching(sandbox: &Sandbox, author: &Path) -> Stalled {
    Stalled::new(sandbox, author.join(".git/refs/heads/main"))
}

const ENTRY: &str = "todo/t.ts";

fn todo(shop: &Shop) -> String {
    let plugins = [plugin("notes", "n.ts"), plugin("todo", ENTRY)].join(", ");
    shop.commit(&plugins, &[(ENTRY, "export {};")])
}

fn checking_out(sandbox: &Sandbox, clone: &Path) -> Stalled {
    Stalled::new(sandbox, clone.join("todo/.gitattributes"))
}

#[test]
fn an_exit_abandons_an_update_before_its_move_and_leaves_a_move_to_finish() {
    let shop = Shop::new();
    let first = head(&shop.clone);
    let next = todo(&shop);
    let started = || shop.sandbox.spawn(&["updater", "notes"]);
    let stopped = |child: Child| {
        kill_process(Pid::from_child(&child), Signal::TERM).expect("the signal is sent");
        let ran = finished(child);
        assert_eq!((ran.code, ran.out.as_str()), (Some(143), ""), "{ran:?}");
    };

    let stalled = fetching(&shop.sandbox, &shop.author);
    let updating = started();
    let reader = stalled.reader();
    stopped(updating);
    stalled.release(reader);
    until(|| {
        git(
            &shop.clone,
            &["for-each-ref", "--format=%(objectname)", "refs/tx/tip"],
        ) == next
    });
    assert_eq!(head(&shop.clone), first);
    assert!(!moving(&shop.clone));
    assert!(!shop.clone.join(ENTRY).exists());

    let stalled = checking_out(&shop.sandbox, &shop.clone);
    let updating = started();
    until(|| moving(&shop.clone));
    let reader = stalled.reader();
    stopped(updating);
    assert_eq!(head(&shop.clone), first);
    assert_eq!(
        shop.update("notes"),
        "error: tx.marketplaces.update failed: it is being updated or removed by another tx; run it again"
    );
    stalled.release(reader);
    until(|| head(&shop.clone) == next);
    assert_eq!(
        fs::read_to_string(shop.clone.join(ENTRY)).expect("the entry"),
        "export {};"
    );
    let mut last = String::new();
    until(|| {
        last = shop.update("notes");
        !last.starts_with("error: ")
    });
    assert_eq!(
        last.parse::<Value>().expect("JSON"),
        json!({ "commit": next, "moved": false })
    );
}

#[test]
fn a_reload_abandons_an_update_before_its_move_and_leaves_a_move_to_finish() {
    let mut shop = Shop::new();
    let sandbox = mem::replace(&mut shop.sandbox, Sandbox::new());
    shop.commit(&plugin("notes", "n.ts"), &[("n.ts", "export {};")]);
    let stalled = fetching(&sandbox, &shop.author);
    let served = sandbox.serve(&["viewer"]);
    let shows = |expected: &str| until(|| served.screen().starts_with(expected));
    let press = |key: &str| assert_eq!(served.ok(&["key", key]), "");
    shows("idle");
    press("u");
    let reader = stalled.reader();
    press("f8");
    shows("idle");
    stalled.release(reader);
    press("u");
    shows("moved true");

    let first = head(&shop.clone);
    let next = todo(&shop);
    let stalled = checking_out(&served.sandbox, &shop.clone);
    press("u");
    until(|| moving(&shop.clone));
    let reader = stalled.reader();
    press("f8");
    shows("idle");
    assert_eq!(head(&shop.clone), first);
    stalled.release(reader);
    press("u");
    shows("moved false");
    assert_eq!(head(&shop.clone), next);
    assert!(shop.clone.join(ENTRY).is_file());
}
