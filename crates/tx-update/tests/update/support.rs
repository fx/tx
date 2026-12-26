use std::{
    cell::RefCell,
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Output},
    sync::{Arc, Mutex},
    thread,
};

use tempfile::TempDir;
use tx_market::git::{Environment, Git, SystemGit};
use tx_update::{Build, Context, Programs, Releases, SystemPrograms};

pub const RUNNING: &str = "3.2.0";
pub const MANIFEST: &str = ".tx/config.json";

pub struct Sandbox {
    root: TempDir,
}

#[derive(Debug)]
pub struct Outcome {
    pub code: u8,
    pub out: String,
    pub err: String,
}

pub fn notes(extra: &str) -> String {
    format!(r#"{{{extra}"plugins": [{{"name": "notes", "entry": "plugins/notes/index.ts"}}]}}"#)
}

pub fn telepathic(manifest: &str) -> String {
    let entry = r#""entry": "plugins/notes/index.ts""#;
    manifest.replace(
        entry,
        &format!(r#"{entry}, "capabilities": {{"telepathy": true}}"#),
    )
}

pub fn status(code: i32) -> ExitStatus {
    ExitStatus::from_raw(code << 8)
}

impl Sandbox {
    pub fn new() -> Self {
        let sandbox = Self {
            root: tempfile::tempdir().expect("a temporary directory"),
        };
        for directory in ["home", "work", "data/tx/marketplaces"] {
            fs::create_dir_all(sandbox.path(directory)).expect("a directory");
        }
        fs::write(sandbox.path("gitconfig"), "").expect("an empty Git configuration");
        sandbox
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    pub fn environment(&self) -> Environment {
        Environment::default()
            .with("PATH", env::var_os("PATH").unwrap_or_default())
            .with("HOME", self.path("home"))
            .with("XDG_DATA_HOME", self.path("data"))
            .with("GIT_CONFIG_NOSYSTEM", "1")
            .with("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .with("GIT_AUTHOR_NAME", "tx test")
            .with("GIT_AUTHOR_EMAIL", "tx-test@example.invalid")
            .with("GIT_COMMITTER_NAME", "tx test")
            .with("GIT_COMMITTER_EMAIL", "tx-test@example.invalid")
            .with("LC_ALL", "C")
    }

    pub fn git(&self, directory: &Path, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env_clear()
            .envs(self.environment().iter())
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub fn author(&self, name: &str) -> PathBuf {
        self.path(&format!("authors/{name}"))
    }

    pub fn checkout(&self, name: &str) -> PathBuf {
        self.path(&format!("data/tx/marketplaces/{name}"))
    }

    pub fn commit(&self, name: &str, files: &[(&str, &str)]) -> String {
        let work = self.author(name);
        for (relative, contents) in files {
            let path = work.join(relative);
            fs::create_dir_all(path.parent().expect("a parent")).expect("parent directories");
            fs::write(path, contents).expect("a file");
        }
        self.git(&work, &["add", "--all"]);
        self.git(
            &work,
            &["commit", "--quiet", "--allow-empty", "-m", "change"],
        );
        self.git(
            &work,
            &["push", "--quiet", "--force", "origin", "HEAD:main"],
        );
        self.git(&work, &["rev-parse", "HEAD"])
    }

    pub fn tag(&self, name: &str, tag: &str) {
        let work = self.author(name);
        self.git(&work, &["tag", "--force", tag]);
        self.git(
            &work,
            &[
                "push",
                "--quiet",
                "--force",
                "origin",
                &format!("refs/tags/{tag}"),
            ],
        );
    }

    pub fn remote(&self, name: &str, files: &[(&str, &str)]) -> String {
        let bare = self.path(&format!("remotes/{name}.git"));
        fs::create_dir_all(&bare).expect("a remote directory");
        self.git(
            &bare,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        self.git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        self.git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let work = self.author(name);
        fs::create_dir_all(&work).expect("an author directory");
        self.git(&work, &["init", "--quiet", "--initial-branch=main"]);
        self.git(
            &work,
            &["remote", "add", "origin", &bare.display().to_string()],
        );
        self.commit(name, files);
        format!("file://{}", bare.display())
    }

    pub fn install(&self, name: &str, files: &[(&str, &str)]) -> String {
        let url = self.remote(name, files);
        self.market(&["add", "--approve", &url]);
        url
    }

    pub fn market(&self, arguments: &[&str]) -> Outcome {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = &b""[..];
        let mut context = tx_market::command::Context {
            directory: self.path("work"),
            environment: self.environment(),
            version: RUNNING.to_owned(),
            git: &SystemGit,
            terminal: false,
            input: &mut input,
            out: &mut out,
            err: &mut err,
        };
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let code = tx_market::command::run(&arguments, &mut context);
        Outcome {
            code,
            out: String::from_utf8(out).expect("UTF-8 output"),
            err: String::from_utf8(err).expect("UTF-8 errors"),
        }
    }

    pub fn head_of_author(&self, name: &str) -> String {
        self.git(&self.author(name), &["rev-parse", "HEAD"])
    }

    pub fn head(&self, name: &str) -> String {
        self.git(&self.checkout(name), &["rev-parse", "HEAD"])
    }

    pub fn label(&self, name: &str, commit: &str) -> String {
        self.git(
            &self.checkout(name),
            &["describe", "--tags", "--always", commit],
        )
    }

    pub fn update(&self, server: &Server, arguments: &[&str]) -> Outcome {
        Setup::new(self, server).run(arguments)
    }
}

impl Setup<'_> {
    pub fn run(&self, arguments: &[&str]) -> Outcome {
        let setup = self;
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut context = Context {
            environment: setup.environment.clone(),
            git: setup.git,
            programs: setup.programs,
            build: setup.build.clone(),
            releases: setup.releases.clone(),
            location: setup.location.clone(),
            out: &mut out,
            err: &mut err,
        };
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let code = tx_update::run(&arguments, &mut context);
        Outcome {
            code,
            out: String::from_utf8(out).expect("UTF-8 output"),
            err: String::from_utf8(err).expect("UTF-8 errors"),
        }
    }
}

pub struct Setup<'a> {
    pub environment: Environment,
    pub git: &'a dyn Git,
    pub programs: &'a dyn Programs,
    pub build: Build,
    pub releases: Releases,
    pub location: Result<PathBuf, String>,
}

impl Setup<'_> {
    pub fn new(sandbox: &Sandbox, server: &Server) -> Self {
        Self {
            environment: sandbox.environment(),
            releases: Releases {
                url: server.url("/releases/latest"),
                authenticated: false,
                loopback: true,
            },
            git: &SystemGit,
            programs: &SystemPrograms,
            build: Build {
                version: RUNNING.to_owned(),
                release: false,
                platform: "linux-x64".to_owned(),
            },
            location: Ok(sandbox.path("bin/tx")),
        }
    }
}

type Routes = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

pub struct Server {
    origin: String,
    routes: Routes,
    pub requests: Arc<Mutex<Vec<String>>>,
}

pub fn response(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut text = format!(
        "HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for header in headers {
        text.push_str(header);
        text.push_str("\r\n");
    }
    text.push_str("\r\n");
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let origin = format!("http://{}", listener.local_addr().expect("an address"));
        let routes: Routes = Arc::default();
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();
        let (served, recorded) = (Arc::clone(&routes), Arc::clone(&requests));
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let mut reader = BufReader::new(&stream);
                let mut head = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push(line.trim_end().to_owned());
                }
                let path = head
                    .first()
                    .and_then(|line| line.split(' ').nth(1))
                    .unwrap_or_default()
                    .to_owned();
                recorded.lock().expect("the log").push(head.join("\n"));
                let reply = served
                    .lock()
                    .expect("the routes")
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| response("404 Not Found", &[], b"missing"));
                drop((&stream).write_all(&reply));
            }
        });
        Self {
            origin,
            routes,
            requests,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    pub fn route(&self, path: &str, reply: Vec<u8>) {
        self.routes
            .lock()
            .expect("the routes")
            .insert(path.to_owned(), reply);
    }

    pub fn ok(&self, path: &str, body: &[u8]) {
        self.route(path, response("200 OK", &[], body));
    }

    pub fn release(&self, tag: &str, assets: &[&str]) {
        let assets: Vec<String> = assets
            .iter()
            .map(|name| {
                format!(
                    r#"{{"name": "{name}", "browser_download_url": "{}"}}"#,
                    self.url(&format!("/download/{name}"))
                )
            })
            .collect();
        self.ok(
            "/releases/latest",
            format!(
                r#"{{"tag_name": "{tag}", "assets": [{}]}}"#,
                assets.join(", ")
            )
            .as_bytes(),
        );
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("the log").clone()
    }
}

pub type Answer = Box<dyn Fn(&str, &[String], &Environment) -> io::Result<Output>>;

pub struct Fake {
    answer: Answer,
    pub calls: RefCell<Vec<(String, Vec<String>, Environment)>>,
}

pub fn printed(code: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status: status(code),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

impl Fake {
    pub fn new(answer: Answer) -> Self {
        Self {
            answer,
            calls: RefCell::new(Vec::new()),
        }
    }

    pub fn commands(&self) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .map(|(program, arguments, _)| format!("{program} {}", arguments.join(" ")))
            .collect()
    }
}

impl Programs for Fake {
    fn run(
        &self,
        program: &OsStr,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        let program = program.to_string_lossy().into_owned();
        let arguments: Vec<String> = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        self.calls
            .borrow_mut()
            .push((program.clone(), arguments.clone(), environment.clone()));
        (self.answer)(&program, &arguments, environment)
    }
}

pub type Hook = Box<dyn Fn(&[String]) -> Option<String>>;

pub struct Failing {
    pub hook: Hook,
}

impl Failing {
    fn answer(&self, arguments: &[&OsStr]) -> Option<Output> {
        let texts: Vec<String> = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        (self.hook)(&texts).map(|message| printed(1, "", &message))
    }
}

impl Git for Failing {
    fn run(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        match self.answer(arguments) {
            Some(output) => Ok(output),
            None => SystemGit.run(directory, arguments, environment),
        }
    }

    fn carry(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
        lock: &File,
    ) -> io::Result<Output> {
        match self.answer(arguments) {
            Some(output) => Ok(output),
            None => SystemGit.carry(directory, arguments, environment, lock),
        }
    }
}

pub struct Recording<'a> {
    server: &'a Server,
    directories: RefCell<Vec<PathBuf>>,
    lookups: RefCell<Vec<usize>>,
}

impl<'a> Recording<'a> {
    pub fn new(server: &'a Server) -> Self {
        Self {
            server,
            directories: RefCell::default(),
            lookups: RefCell::default(),
        }
    }

    pub fn directories(&self) -> Vec<PathBuf> {
        self.directories.borrow().clone()
    }

    pub fn lookups_at_each_fetch(&self) -> Vec<usize> {
        self.lookups.borrow().clone()
    }

    fn record(&self, directory: &Path, arguments: &[&OsStr]) {
        let mut directories = self.directories.borrow_mut();
        directories.push(directory.to_owned());
        directories.dedup();
        if arguments[0] == "fetch" {
            let lookups = self.server.requests().len();
            self.lookups.borrow_mut().push(lookups);
        }
    }
}

impl Git for Recording<'_> {
    fn run(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        self.record(directory, arguments);
        SystemGit.run(directory, arguments, environment)
    }

    fn carry(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
        lock: &File,
    ) -> io::Result<Output> {
        self.record(directory, arguments);
        SystemGit.carry(directory, arguments, environment, lock)
    }
}
