use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
};

use tempfile::TempDir;

pub const WINDOW_FAILED: &str = "tx: failed to open a window";

pub struct Sandbox {
    root: TempDir,
}

#[derive(Debug)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl From<Output> for Ran {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code(),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

impl Sandbox {
    pub fn new() -> Self {
        let sandbox = Self {
            root: tempfile::tempdir().expect("a temporary directory"),
        };
        fs::create_dir_all(sandbox.path("runtime")).expect("an empty runtime directory");
        fs::create_dir_all(sandbox.path("work")).expect("a working directory");
        sandbox
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    pub fn data(&self) -> PathBuf {
        self.path("data")
    }

    pub fn marketplace(&self, name: &str, manifest: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = self.data().join("tx/marketplaces").join(name);
        let manifest = format!(r#"{{"plugins": [{manifest}]}}"#);
        Self::files(&root, &[(".tx/config.json", manifest.as_str())]);
        Self::files(&root, files);
        root
    }

    pub fn raw_marketplace(&self, name: &str, manifest: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = self.data().join("tx/marketplaces").join(name);
        Self::files(&root, &[(".tx/config.json", manifest)]);
        Self::files(&root, files);
        root
    }

    pub fn files(root: &Path, files: &[(&str, &str)]) {
        for (name, contents) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().expect("a parent directory"))
                .expect("the directory is created");
            fs::write(path, contents).expect("the file is written");
        }
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tx"));
        command
            .args(args)
            .current_dir(self.path("work"))
            .env("XDG_DATA_HOME", self.data())
            .env("HOME", self.path("home"))
            .env("XDG_RUNTIME_DIR", self.path("runtime"))
            .env("WAYLAND_DISPLAY", "tx-test-no-compositor")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .env_remove("TX_IGNORE_COMPATIBILITY")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env("TX_UPDATE_RELEASES", "http://127.0.0.1:9/no-release-host")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    pub fn run(&self, args: &[&str]) -> Ran {
        self.command(args).output().expect("tx runs").into()
    }

    pub fn spawn(&self, args: &[&str]) -> Child {
        self.command(args)
            .stdin(Stdio::piped())
            .spawn()
            .expect("tx starts")
    }
}

pub fn plugin(name: &str, entry: &str) -> String {
    format!(r#"{{"name": "{name}", "entry": "{entry}"}}"#)
}

pub fn window_failed(ran: &Ran) {
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(ran.err.lines().any(|line| line == WINDOW_FAILED), "{ran:?}");
}

pub fn git(directory: &Path, arguments: &[&str]) -> String {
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
