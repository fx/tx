use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    fs::{Mode, OFlags, open},
    process::Pid,
};
use tempfile::TempDir;

pub const WINDOW_FAILED: &str = "tx: failed to open a window";
const READY: Duration = Duration::from_secs(30);
const PROBE: Duration = Duration::from_secs(5);
pub const PATIENCE: Duration = Duration::from_secs(60);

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
        Self::rooted(tempfile::tempdir().expect("a temporary directory"))
    }

    pub fn in_memory() -> Self {
        Self::rooted(
            tempfile::tempdir_in("/dev/shm").expect("a temporary directory in memory, in /dev/shm"),
        )
    }

    fn rooted(root: TempDir) -> Self {
        let sandbox = Self { root };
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
            .env("TERM", "xterm-256color")
            .env_remove("NO_COLOR")
            .env_remove("FORCE_COLOR")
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

pub struct Served {
    pub sandbox: Sandbox,
    pub socket: PathBuf,
    child: Running,
}

pub struct Running(pub Option<Child>);

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

pub fn bounded(socket: &Path, patience: Duration) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(patience))?;
    stream.set_write_timeout(Some(patience))?;
    Ok(stream)
}

pub fn connected(socket: &Path) -> UnixStream {
    bounded(socket, PATIENCE).expect("the socket answers")
}

fn answers(socket: &Path) -> bool {
    let mut reply = String::new();
    bounded(socket, PROBE)
        .and_then(|mut stream| {
            stream.write_all(b"screen\n")?;
            stream.read_to_string(&mut reply)
        })
        .is_ok_and(|read| read > 0)
}

pub fn finished(mut child: Child) -> Ran {
    let started = Instant::now();
    while child.try_wait().expect("tx is checked").is_none() {
        if started.elapsed() > PATIENCE {
            drop(child.kill());
            let output = child.wait_with_output().expect("tx is stopped");
            panic!("tx did not exit: {:?}", Ran::from(output));
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().expect("tx exits").into()
}

pub fn demo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo")
}

pub fn standard() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

impl Sandbox {
    pub fn runtime(&self) -> PathBuf {
        let runtime = self.path("runtime");
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700))
            .expect("the runtime directory is the user's alone");
        runtime
    }

    pub fn approved(&self, marketplace: &str) {
        let ran = self.run(&["marketplace", "approve", marketplace, "--approve"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }

    fn added(&self, marketplace: &Path, options: &[&str]) {
        let path = marketplace.display().to_string();
        let mut adding = vec!["marketplace", "add", "--approve", path.as_str()];
        adding.extend_from_slice(options);
        let ran = self.run(&adding);
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }

    pub fn with_demo(&self) {
        self.added(&demo(), &[]);
    }

    pub fn with_standard(&self) {
        self.added(&standard(), &["--name", "standard"]);
    }

    pub fn serve(self, args: &[&str]) -> Served {
        let socket = self.runtime().join("tx.sock");
        Served::at(self, socket, args)
    }
}

impl Served {
    pub fn at(sandbox: Sandbox, socket: PathBuf, args: &[&str]) -> Self {
        Self::with(sandbox, socket, args, &[])
    }

    pub fn with(sandbox: Sandbox, socket: PathBuf, args: &[&str], vars: &[(&str, &str)]) -> Self {
        let path = socket.display().to_string();
        let mut serving = vec!["drive", "serve", path.as_str()];
        serving.extend_from_slice(args);
        let mut command = sandbox.command(&serving);
        command.envs(vars.iter().copied()).stdin(Stdio::piped());
        let mut child = command.spawn().expect("tx starts");
        let started = Instant::now();
        while !answers(&socket) {
            if let Some(status) = child.try_wait().expect("the server is checked") {
                let output = child.wait_with_output().expect("the server's output");
                panic!("tx drive serve exited {status}: {:?}", Ran::from(output));
            }
            assert!(started.elapsed() < READY, "the socket did not appear");
            thread::sleep(Duration::from_millis(10));
        }
        Self {
            sandbox,
            socket,
            child: Running(Some(child)),
        }
    }

    pub fn send(&self, args: &[&str]) -> Ran {
        let path = self.socket.display().to_string();
        let mut sending = vec!["drive", "send", path.as_str()];
        sending.extend_from_slice(args);
        self.sandbox.run(&sending)
    }

    pub fn ok(&self, args: &[&str]) -> String {
        let ran = self.send(args);
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{args:?}: {ran:?}"
        );
        ran.out
    }

    pub fn screen(&self) -> String {
        self.ok(&["wait"])
    }

    pub fn pid(&self) -> Pid {
        Pid::from_child(self.child.0.as_ref().expect("the server runs"))
    }

    pub fn exited(&mut self) -> Ran {
        finished(self.child.0.take().expect("the server runs"))
    }
}

pub fn exited(sandbox: &Sandbox, socket: &Path, args: &[&str]) -> Ran {
    let path = socket.display().to_string();
    let mut serving = vec!["drive", "serve", path.as_str()];
    serving.extend_from_slice(args);
    finished(sandbox.command(&serving).spawn().expect("tx starts"))
}

pub fn until(mut reached: impl FnMut() -> bool) {
    let started = Instant::now();
    while !reached() {
        assert!(started.elapsed() < PATIENCE, "it did not happen in time");
        thread::sleep(Duration::from_millis(10));
    }
}

pub struct Stalled {
    path: PathBuf,
    aside: PathBuf,
}

impl Stalled {
    pub fn new(sandbox: &Sandbox, path: PathBuf) -> Self {
        let aside = sandbox.path("aside");
        fs::write(&aside, fs::read(&path).unwrap_or_default()).expect("a copy");
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        let pipe = sandbox.path("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo runs").success());
        fs::rename(pipe, &path).expect("the pipe is in place");
        Self { path, aside }
    }

    pub fn reader(&self) -> File {
        let mut reader = None;
        until(|| {
            reader = open(&self.path, OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty()).ok();
            reader.is_some()
        });
        reader.expect("a reader").into()
    }

    pub fn release(self, mut reader: File) {
        let contents = fs::read(&self.aside).expect("the copy");
        fs::rename(&self.aside, &self.path).expect("the file is back");
        reader.write_all(&contents).expect("the reader goes on");
    }
}

pub fn fetching(sandbox: &Sandbox, author: &Path) -> Stalled {
    Stalled::new(sandbox, author.join(".git/refs/heads/main"))
}
