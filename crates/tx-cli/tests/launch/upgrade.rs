use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::support::{Ran, Sandbox, git};

const TX_2_PLUGIN: &str = "import type { Plugin } from \"@fx/tx/plugin\";\n\nconst plugin: Plugin = ({ command, context }) => {\n  command((namespace) => {\n    namespace.description(\"Greet people\");\n    namespace.action(() => context.stdout.write(\"hello\\n\"));\n  });\n};\n\nexport default plugin;\n";
const TX_2_CONTRACT_IMPORT: &str =
    "import { select } from \"@fx/tx/dialogs\";\n\nexport default select;\n";

fn says(text: &str) -> String {
    format!("tx.command((invocation: Invocation) => {{\n  invocation.out(\"{text}\\n\");\n}});\n")
}

fn manifest(plugin: &str) -> String {
    json!({ "plugins": [{ "name": plugin, "entry": "index.ts" }] }).to_string()
}

struct Remote {
    bare: PathBuf,
    author: PathBuf,
}

impl Remote {
    fn new(sandbox: &Sandbox, name: &str, files: &[(&str, &str)]) -> Self {
        let bare = sandbox.path(&format!("remotes/{name}.git"));
        let author = sandbox.path(&format!("authors/{name}"));
        fs::create_dir_all(&bare).expect("a remote");
        fs::create_dir_all(&author).expect("an author directory");
        git(
            &bare,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        let remote = Self { bare, author };
        remote.publish(files);
        remote
    }

    fn url(&self) -> String {
        format!("file://{}", self.bare.display())
    }

    fn publish(&self, files: &[(&str, &str)]) -> String {
        Sandbox::files(&self.author, files);
        git(&self.author, &["add", "--all"]);
        git(
            &self.author,
            &["commit", "--quiet", "--allow-empty", "-m", "release"],
        );
        git(&self.author, &["push", "--quiet", &self.url(), "HEAD:main"]);
        git(&self.author, &["rev-parse", "HEAD"])
    }

    fn tag(&self, name: &str) {
        git(&self.author, &["tag", name]);
        git(&self.author, &["push", "--quiet", &self.url(), name]);
    }
}

struct Left {
    sandbox: Sandbox,
}

impl Left {
    fn new() -> Self {
        Self {
            sandbox: Sandbox::new(),
        }
    }

    fn marketplaces(&self) -> PathBuf {
        self.sandbox.data().join("tx/marketplaces")
    }

    fn checkout(&self, name: &str) -> PathBuf {
        self.marketplaces().join(name)
    }

    fn cloned(&self, remote: &Remote, name: &str) -> PathBuf {
        fs::create_dir_all(self.marketplaces()).expect("the marketplace directory");
        git(
            &self.marketplaces(),
            &[
                "clone",
                "--quiet",
                "--filter=blob:none",
                "--sparse",
                "--",
                &remote.url(),
                name,
            ],
        );
        let checkout = self.checkout(name);
        git(
            &checkout,
            &[
                "sparse-checkout",
                "set",
                "--cone",
                "--skip-checks",
                "--",
                ".tx",
            ],
        );
        checkout
    }

    fn pinned(&self, remote: &Remote, name: &str, pin: &str) -> PathBuf {
        let checkout = self.cloned(remote, name);
        git(&checkout, &["checkout", "--quiet", "--detach", pin]);
        git(
            &checkout,
            &["config", "--local", "--end-of-options", "tx.pin", pin],
        );
        checkout
    }

    fn linked(&self, source: &Path, name: &str) {
        fs::create_dir_all(self.marketplaces()).expect("the marketplace directory");
        symlink(source, self.checkout(name)).expect("a local source reference");
    }

    fn configured(&self, document: &Value) {
        Sandbox::files(
            &self.sandbox.data().join("tx"),
            &[("config.json", &format!("{document:#}\n"))],
        );
    }

    fn document(&self) -> Value {
        let text =
            fs::read_to_string(self.sandbox.data().join("tx/config.json")).expect("the document");
        serde_json::from_str(&text).expect("a JSON document")
    }

    fn run(&self, args: &[&str]) -> Ran {
        self.sandbox
            .command(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .expect("tx runs")
            .into()
    }
}

fn head(checkout: &Path) -> String {
    git(checkout, &["rev-parse", "HEAD"])
}

fn lists_what_tx_2_installed(left: &Left) {
    let listed = left.run(&["marketplace", "list"]);
    assert_eq!(listed.code, Some(0), "{listed:?}");
    for (name, plugin) in [("alpha", "greet"), ("local", "draft"), ("pinned", "stamp")] {
        assert!(
            listed
                .out
                .lines()
                .any(|line| line.starts_with(&format!("{name} "))),
            "{name}: {listed:?}"
        );
        assert!(
            listed.out.lines().any(|line| line == format!("  {plugin}")),
            "{plugin}: {listed:?}"
        );
    }
    assert!(
        listed
            .out
            .lines()
            .any(|line| line.starts_with("pinned v1.0.0 ")),
        "{listed:?}"
    );
    assert!(!listed.out.contains("wanted"), "{listed:?}");
}

fn installs_only_what_is_missing(left: &Left) {
    let installed = left.run(&["marketplace", "install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    for name in ["alpha", "pinned", "local"] {
        assert!(
            installed
                .out
                .contains(&format!("Marketplace {name} is already installed.")),
            "{name}: {installed:?}"
        );
    }
    assert!(
        left.checkout("wanted").join(".tx/config.json").is_file(),
        "{installed:?}"
    );
    let wished = left.run(&["wish"]);
    assert_eq!(wished.out, "wanted\n", "{wished:?}");
}

#[test]
fn tx_3_reads_the_data_directory_tx_2_left() {
    let left = Left::new();
    let alpha = Remote::new(
        &left.sandbox,
        "alpha",
        &[
            (".tx/config.json", &manifest("greet")),
            ("index.ts", &says("alpha")),
        ],
    );
    let pinned = Remote::new(
        &left.sandbox,
        "pinned",
        &[
            (".tx/config.json", &manifest("stamp")),
            ("index.ts", &says("pinned 1.0.0")),
        ],
    );
    pinned.tag("v1.0.0");
    let wanted = Remote::new(
        &left.sandbox,
        "wanted",
        &[
            (".tx/config.json", &manifest("wish")),
            ("index.ts", &says("wanted")),
        ],
    );
    let local = left.sandbox.path("authors/local");
    Sandbox::files(
        &local,
        &[
            (".tx/config.json", &manifest("draft")),
            ("index.ts", &says("local")),
        ],
    );
    let alpha_checkout = left.cloned(&alpha, "alpha");
    let pinned_checkout = left.pinned(&pinned, "pinned", "v1.0.0");
    let pinned_release = head(&pinned_checkout);
    left.linked(&local, "local");
    left.configured(&json!({
        "marketplace": [
            { "source": alpha.url() },
            { "source": format!("{}@v1.0.0", pinned.url()), "name": "pinned" },
            { "source": local.display().to_string() },
            { "source": wanted.url() }
        ],
        "notes": { "recent": ["shopping"] }
    }));
    let newer_alpha = alpha.publish(&[("index.ts", &says("alpha 2"))]);
    pinned.publish(&[("index.ts", &says("pinned main"))]);
    pinned.tag("v1.1.0");

    lists_what_tx_2_installed(&left);

    for (plugin, said) in [
        ("greet", "alpha\n"),
        ("stamp", "pinned 1.0.0\n"),
        ("draft", "local\n"),
    ] {
        let ran = left.run(&[plugin]);
        assert_eq!(
            (ran.code, ran.out.as_str(), ran.err.as_str()),
            (Some(0), said, ""),
            "{plugin}: {ran:?}"
        );
    }

    installs_only_what_is_missing(&left);

    let gathered = left.run(&["update", "--dry-run"]);
    assert!(gathered.out.contains("pinned to v1.0.0"), "{gathered:?}");
    left.run(&["update"]);
    assert_eq!(head(&alpha_checkout), newer_alpha);
    assert_eq!(head(&pinned_checkout), pinned_release);
    assert_eq!(left.run(&["stamp"]).out, "pinned 1.0.0\n");
    assert_eq!(left.run(&["greet"]).out, "alpha 2\n");
    assert_eq!(
        fs::read_link(left.checkout("local")).expect("the reference"),
        local
    );

    let document = left.document();
    assert_eq!(document["notes"], json!({ "recent": ["shopping"] }));
    assert_eq!(
        document["marketplace"].as_array().map(Vec::len),
        Some(4),
        "{document:#}"
    );
}

#[test]
fn a_plugin_written_for_tx_2_ends_in_a_diagnostic_by_each_route() {
    let left = Left::new();
    let ranged = Remote::new(
        &left.sandbox,
        "ranged",
        &[
            (
                ".tx/config.json",
                &json!({ "tx": "^2.0.0", "plugins": [{ "name": "ranged", "entry": "index.ts" }] })
                    .to_string(),
            ),
            ("index.ts", TX_2_PLUGIN),
        ],
    );
    let packaged = Remote::new(
        &left.sandbox,
        "packaged",
        &[
            (".tx/config.json", &json!({ "plugins": [{ "name": "packaged", "entry": "index.ts", "package": "package.json" }] }).to_string()),
            ("index.ts", TX_2_PLUGIN),
            ("package.json", r#"{"dependencies": {"commander": "15.0.0"}}"#),
        ],
    );
    let imported = Remote::new(
        &left.sandbox,
        "imported",
        &[
            (".tx/config.json", &manifest("imported")),
            ("index.ts", TX_2_CONTRACT_IMPORT),
        ],
    );
    let silent = Remote::new(
        &left.sandbox,
        "silent",
        &[
            (".tx/config.json", &manifest("silent")),
            ("index.ts", TX_2_PLUGIN),
        ],
    );
    for (remote, name) in [
        (&ranged, "ranged"),
        (&packaged, "packaged"),
        (&imported, "imported"),
        (&silent, "silent"),
    ] {
        left.cloned(remote, name);
    }
    left.configured(&json!({ "marketplace": [
        { "source": ranged.url() },
        { "source": packaged.url() },
        { "source": imported.url() },
        { "source": silent.url() }
    ] }));
    let before =
        fs::read_to_string(left.sandbox.data().join("tx/config.json")).expect("the document");
    let version = env!("CARGO_PKG_VERSION");

    let expected = [
        ("ranged", format!("marketplace ranged requires tx ^2.0.0, but this is tx {version}")),
        ("packaged", "targets an earlier major version of tx; tx 3 installs no packages".to_owned()),
        ("imported", "@fx/tx held the plugin contracts of an earlier major version of tx, so this plugin targets an earlier major version".to_owned()),
        ("silent", "the plugin offers nothing: its entry module must call tx.mount, tx.command or tx.provide".to_owned()),
    ];
    for (plugin, diagnostic) in &expected {
        let ran = left.run(&[plugin]);
        assert_eq!(ran.code, Some(1), "{plugin}: {ran:?}");
        assert_eq!(ran.out, "", "{plugin}: {ran:?}");
        assert!(ran.err.contains(diagnostic.as_str()), "{plugin}: {ran:?}");
    }

    let listed = left.run(&["marketplace", "list"]);
    assert_eq!(listed.code, Some(0), "{listed:?}");
    assert!(listed.out.contains(&expected[0].1), "{listed:?}");
    assert!(listed.out.contains(&expected[1].1), "{listed:?}");
    assert_eq!(
        fs::read_to_string(left.sandbox.data().join("tx/config.json")).expect("the document"),
        before
    );
    assert!(!left.sandbox.data().join("tx/plugins").exists());
}
