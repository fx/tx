use std::{
    cell::RefCell,
    env,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Output},
};

use tempfile::TempDir;
use tx_market::{
    command::{self, Context},
    git::{Environment, Git, SystemGit},
    store::Store,
};

pub const VERSION: &str = "3.2.0";

pub struct Sandbox {
    root: TempDir,
}

#[derive(Debug)]
pub struct Outcome {
    pub code: u8,
    pub out: String,
    pub err: String,
}

pub fn manifest(plugins: &str) -> String {
    format!(r#"{{"plugins": [{plugins}]}}"#)
}

pub fn plugin(name: &str, entry: &str) -> String {
    format!(r#"{{"name": "{name}", "entry": "{entry}"}}"#)
}

impl Sandbox {
    pub fn new() -> Self {
        let sandbox = Self {
            root: tempfile::tempdir().expect("a temporary directory"),
        };
        fs::create_dir_all(sandbox.path("home")).expect("a home directory");
        fs::create_dir_all(sandbox.path("work")).expect("a working directory");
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
            .with("XDG_CONFIG_HOME", self.path("home/.config"))
            .with("GIT_CONFIG_NOSYSTEM", "1")
            .with("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .with("GIT_AUTHOR_NAME", "tx test")
            .with("GIT_AUTHOR_EMAIL", "tx-test@example.invalid")
            .with("GIT_COMMITTER_NAME", "tx test")
            .with("GIT_COMMITTER_EMAIL", "tx-test@example.invalid")
            .with("LC_ALL", "C")
    }

    pub fn store(&self) -> Store {
        Store::new(self.path("data/tx"))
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
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    pub fn label(&self, name: &str) -> String {
        self.git(
            &self.store().path(name),
            &["describe", "--tags", "--always", "HEAD"],
        )
        .trim()
        .to_owned()
    }

    pub fn write(&self, relative: &str, contents: &str) -> PathBuf {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("parent directories");
        fs::write(&path, contents).expect("a file");
        path
    }

    pub fn directory(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let directory = self.path(name);
        fs::create_dir_all(&directory).expect("a directory");
        for (relative, contents) in files {
            self.write(&format!("{name}/{relative}"), contents);
        }
        directory
    }

    pub fn commit(&self, work: &Path, files: &[(&str, &str)]) {
        for (relative, contents) in files {
            let path = work.join(relative);
            fs::create_dir_all(path.parent().expect("a parent")).expect("parent directories");
            fs::write(path, contents).expect("a file");
        }
        self.git(work, &["add", "--all"]);
        self.git(
            work,
            &["commit", "--quiet", "--allow-empty", "-m", "change"],
        );
        self.git(work, &["push", "--quiet", "origin", "HEAD:main"]);
    }

    pub fn repository(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let bare = self.path(&format!("remotes/{name}.git"));
        fs::create_dir_all(&bare).expect("a remote directory");
        self.git(
            &bare,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        self.git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        let work = self.path(&format!("authors/{name}"));
        fs::create_dir_all(&work).expect("an author directory");
        self.git(&work, &["init", "--quiet", "--initial-branch=main"]);
        self.git(
            &work,
            &["remote", "add", "origin", &bare.display().to_string()],
        );
        self.commit(&work, files);
        bare
    }

    pub fn url(path: &Path) -> String {
        format!("file://{}", path.display())
    }

    pub fn run(&self, arguments: &[&str]) -> Outcome {
        self.run_with(&SystemGit, self.environment(), arguments)
    }

    pub fn run_with(&self, git: &dyn Git, environment: Environment, arguments: &[&str]) -> Outcome {
        self.run_in(git, environment, "work", arguments)
    }

    pub fn run_in(
        &self,
        git: &dyn Git,
        environment: Environment,
        directory: &str,
        arguments: &[&str],
    ) -> Outcome {
        self.converse(git, environment, directory, arguments, None)
    }

    pub fn answering(&self, answer: &str, arguments: &[&str]) -> Outcome {
        self.converse(
            &SystemGit,
            self.environment(),
            "work",
            arguments,
            Some(answer),
        )
    }

    fn converse(
        &self,
        git: &dyn Git,
        environment: Environment,
        directory: &str,
        arguments: &[&str],
        answer: Option<&str>,
    ) -> Outcome {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = answer.unwrap_or_default().as_bytes();
        let mut context = Context {
            directory: self.path(directory),
            environment,
            version: VERSION.to_owned(),
            git,
            terminal: answer.is_some(),
            input: &mut input,
            out: &mut out,
            err: &mut err,
        };
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let code = command::run(&arguments, &mut context);
        Outcome {
            code,
            out: String::from_utf8(out).expect("UTF-8 output"),
            err: String::from_utf8(err).expect("UTF-8 errors"),
        }
    }

    pub fn document(&self) -> serde_json::Value {
        let text = fs::read(self.path("data/tx/config.json")).expect("the persisted document");
        serde_json::from_slice(&text).expect("a JSON document")
    }
}

pub type Hook = Box<dyn Fn(&Path, &[String]) -> Option<&'static str>>;

pub enum Response {
    Fail(&'static str),
    Print(&'static str),
    Unstartable,
    Hook(Hook),
}

pub struct Scripted {
    rules: Vec<(Vec<&'static str>, Response)>,
    pub calls: RefCell<Vec<(Vec<String>, Environment)>>,
}

impl Scripted {
    pub fn new(rules: Vec<(Vec<&'static str>, Response)>) -> Self {
        Self {
            rules,
            calls: RefCell::new(Vec::new()),
        }
    }

    fn answer(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> Option<io::Result<Output>> {
        let texts: Vec<String> = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        self.calls
            .borrow_mut()
            .push((texts.clone(), environment.clone()));
        let printed = |code: i32, stdout: &str, stderr: &str| {
            Ok(Output {
                status: status(code),
                stdout: stdout.as_bytes().to_vec(),
                stderr: stderr.as_bytes().to_vec(),
            })
        };
        let (_, response) = self.rules.iter().find(|(prefix, _)| {
            texts
                .iter()
                .map(String::as_str)
                .take(prefix.len())
                .eq(prefix.iter().copied())
        })?;
        match response {
            Response::Fail(message) => Some(printed(1, "", message)),
            Response::Print(text) => Some(printed(0, text, "")),
            Response::Unstartable => Some(Err(io::Error::other("not startable"))),
            Response::Hook(hook) => hook(directory, &texts).map(|message| printed(1, "", message)),
        }
    }

    pub fn calls_to(&self, prefix: &[&str]) -> Vec<(Vec<String>, Environment)> {
        self.calls
            .borrow()
            .iter()
            .filter(|(arguments, _)| {
                arguments.starts_with(
                    &prefix
                        .iter()
                        .map(|part| (*part).to_owned())
                        .collect::<Vec<_>>(),
                )
            })
            .cloned()
            .collect()
    }
}

fn status(code: i32) -> ExitStatus {
    ExitStatus::from_raw(code << 8)
}

impl Git for Scripted {
    fn run(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        self.answer(directory, arguments, environment)
            .unwrap_or_else(|| SystemGit.run(directory, arguments, environment))
    }

    fn carry(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
        lock: &File,
    ) -> io::Result<Output> {
        self.answer(directory, arguments, environment)
            .unwrap_or_else(|| SystemGit.carry(directory, arguments, environment, lock))
    }
}
