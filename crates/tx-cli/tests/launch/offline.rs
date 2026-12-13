use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::SystemTime,
};

use crate::support::{Ran, Sandbox, window_failed};

const MANIFEST: &str = r#"{"plugins": [{"name": "tool", "entry": "index.ts"}]}"#;

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "tx test")
        .env("GIT_AUTHOR_EMAIL", "tx-test@example.invalid")
        .env("GIT_COMMITTER_NAME", "tx test")
        .env("GIT_COMMITTER_EMAIL", "tx-test@example.invalid")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

struct Host {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn host() -> Host {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let url = format!(
        "http://{}/releases/latest",
        listener.local_addr().expect("an address")
    );
    let requests: Arc<Mutex<Vec<String>>> = Arc::default();
    let recorded = Arc::clone(&requests);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            drop(BufReader::new(&stream).read_line(&mut line));
            recorded.lock().expect("the log").push(line);
            let body = br#"{"tag_name": "v99.0.0", "assets": []}"#;
            let mut reply = format!(
                "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {}\r\n\r\n",
                body.len()
            )
            .into_bytes();
            reply.extend_from_slice(body);
            drop((&stream).write_all(&reply));
        }
    });
    Host { url, requests }
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, (u64, Option<SystemTime>)> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).expect("a directory").flatten() {
            let metadata = entry.metadata().expect("metadata");
            if metadata.is_dir() {
                pending.push(entry.path());
            }
            found.insert(entry.path(), (metadata.len(), metadata.modified().ok()));
        }
    }
    found
}

struct Installed {
    sandbox: Sandbox,
    host: Host,
    checkout: PathBuf,
    newer: String,
}

fn installed() -> Installed {
    let sandbox = Sandbox::new();
    let bare = sandbox.path("remote.git");
    let author = sandbox.path("author");
    fs::create_dir_all(&bare).expect("a remote");
    fs::create_dir_all(author.join(".tx")).expect("an author directory");
    git(
        &bare,
        &["init", "--quiet", "--bare", "--initial-branch=main"],
    );
    git(&author, &["init", "--quiet", "--initial-branch=main"]);
    fs::write(author.join(".tx/config.json"), MANIFEST).expect("a manifest");
    fs::write(author.join("index.ts"), "tx.command(() => 0);\n").expect("an entry");
    git(&author, &["add", "--all"]);
    git(&author, &["commit", "--quiet", "-m", "first"]);
    git(
        &author,
        &["push", "--quiet", &bare.display().to_string(), "HEAD:main"],
    );
    let marketplaces = sandbox.data().join("tx/marketplaces");
    fs::create_dir_all(&marketplaces).expect("a store");
    git(
        &marketplaces,
        &[
            "clone",
            "--quiet",
            &format!("file://{}", bare.display()),
            "tools",
        ],
    );
    git(
        &author,
        &["commit", "--quiet", "--allow-empty", "-m", "second"],
    );
    git(
        &author,
        &["push", "--quiet", &bare.display().to_string(), "HEAD:main"],
    );
    let newer = git(&author, &["rev-parse", "HEAD"]);
    Installed {
        checkout: marketplaces.join("tools"),
        sandbox,
        host: host(),
        newer,
    }
}

impl Installed {
    fn run(&self, args: &[&str]) -> Ran {
        self.sandbox
            .command(args)
            .env("TX_UPDATE_RELEASES", &self.host.url)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .expect("tx runs")
            .into()
    }
}

#[test]
fn a_normal_invocation_stays_offline() {
    let installed = installed();
    let before = snapshot(&installed.sandbox.data());
    let runs: [&[&str]; 6] = [
        &["--version"],
        &["--help"],
        &["marketplace", "list"],
        &["tool"],
        &["nosuch"],
        &[],
    ];
    for args in runs {
        let ran = installed.run(args);
        if args.is_empty() {
            window_failed(&ran);
        }
        for text in [&ran.out, &ran.err] {
            for word in ["published", "available", "99.0.0"] {
                assert!(!text.contains(word), "{args:?}: {ran:?}");
            }
        }
        assert_eq!(
            installed.host.requests.lock().expect("the log").len(),
            0,
            "{args:?}"
        );
        assert!(
            !installed.checkout.join(".git/FETCH_HEAD").exists(),
            "{args:?}"
        );
    }
    assert_eq!(snapshot(&installed.sandbox.data()), before);
    let gathered = installed.run(&["update", "--dry-run"]);
    assert_eq!(gathered.code, Some(0), "{gathered:?}");
    assert!(
        gathered
            .out
            .contains("  tx 99.0.0 is published; this development build is never replaced\n"),
        "{gathered:?}"
    );
    assert_eq!(installed.host.requests.lock().expect("the log").len(), 1);
    assert!(installed.checkout.join(".git/FETCH_HEAD").exists());
    let updated = installed.run(&["update"]);
    assert_eq!(updated.code, Some(0), "{updated:?}");
    assert_eq!(
        git(&installed.checkout, &["rev-parse", "HEAD"]),
        installed.newer
    );
}
