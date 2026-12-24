use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Seek},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Output, Stdio},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    variables: BTreeMap<OsString, OsString>,
}

impl Environment {
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&OsStr> {
        self.variables.get(OsStr::new(key)).map(OsString::as_os_str)
    }

    #[must_use]
    pub fn with(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.variables.insert(key.into(), value.into());
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.variables
            .iter()
            .map(|(key, value)| (key.as_os_str(), value.as_os_str()))
    }

    fn is_set(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| !value.is_empty())
    }
}

impl<K: Into<OsString>, V: Into<OsString>> FromIterator<(K, V)> for Environment {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iterator: I) -> Self {
        Self {
            variables: iterator
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
    }
}

pub trait Git {
    fn run(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output>;

    fn carry(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
        lock: &File,
    ) -> io::Result<Output>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemGit;

fn command(directory: &Path, arguments: &[&OsStr], environment: &Environment) -> Command {
    let mut command = Command::new("git");
    command
        .args(arguments)
        .current_dir(directory)
        .env_clear()
        .envs(environment.iter())
        .env("GIT_NO_REPLACE_OBJECTS", "1");
    command
}

impl Git for SystemGit {
    fn run(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        command(directory, arguments, environment)
            .stdin(Stdio::null())
            .output()
    }

    fn carry(
        &self,
        directory: &Path,
        arguments: &[&OsStr],
        environment: &Environment,
        lock: &File,
    ) -> io::Result<Output> {
        let mut printed = tempfile::tempfile()?;
        let ran = command(directory, arguments, environment)
            .stdin(lock.try_clone()?)
            .stdout(printed.try_clone()?)
            .stderr(printed.try_clone()?)
            .process_group(0)
            .status();
        let mut stderr = Vec::new();
        drop(printed.rewind());
        drop(printed.read_to_end(&mut stderr));
        Ok(Output {
            status: ran?,
            stdout: Vec::new(),
            stderr,
        })
    }
}

pub fn ask(
    git: &dyn Git,
    directory: &Path,
    arguments: &[&OsStr],
    environment: &Environment,
) -> Result<Vec<u8>, String> {
    printed(git.run(directory, arguments, environment))
}

pub fn printed(ran: io::Result<Output>) -> Result<Vec<u8>, String> {
    let output = match ran {
        Ok(output) => output,
        Err(error) => return Err(format!("git could not be started: {error}")),
    };
    if output.status.success() {
        return Ok(output.stdout);
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if message.is_empty() {
        Err(format!("git failed with {}", output.status))
    } else {
        Err(message)
    }
}

pub fn run(
    git: &dyn Git,
    directory: &Path,
    arguments: &[&OsStr],
    environment: &Environment,
) -> Result<String, String> {
    ask(git, directory, arguments, environment)
        .map(|printed| String::from_utf8_lossy(&printed).into_owned())
}

pub fn args<'a>(arguments: &'a [&'a str]) -> Vec<&'a OsStr> {
    arguments.iter().map(OsStr::new).collect()
}

const BATCH_MODE: &str = "ssh -o BatchMode=yes";

fn configures_ssh_command(environment: &Environment) -> bool {
    let Some(count) = environment
        .get("GIT_CONFIG_COUNT")
        .and_then(OsStr::to_str)
        .and_then(|count| count.parse::<usize>().ok())
    else {
        return false;
    };
    (0..count).any(|index| {
        environment
            .get(&format!("GIT_CONFIG_KEY_{index}"))
            .and_then(OsStr::to_str)
            .is_some_and(|key| key.eq_ignore_ascii_case("core.sshCommand"))
    })
}

fn configured_in_files(git: &dyn Git, directory: &Path, environment: &Environment) -> bool {
    ["--global", "--system"].into_iter().any(|scope| {
        run(
            git,
            directory,
            &args(&["config", scope, "--get", "core.sshCommand"]),
            environment,
        )
        .is_ok()
    })
}

#[must_use]
pub fn remote_environment(
    git: &dyn Git,
    directory: &Path,
    environment: &Environment,
) -> Environment {
    let remote = environment.clone().with("GIT_TERMINAL_PROMPT", "0");
    if environment.is_set("GIT_SSH_COMMAND")
        || environment.is_set("GIT_SSH")
        || configures_ssh_command(environment)
        || configured_in_files(git, directory, environment)
    {
        remote
    } else {
        remote.with("GIT_SSH_COMMAND", BATCH_MODE)
    }
}

#[must_use]
pub fn supports_reduced_retrieval(
    git: &dyn Git,
    directory: &Path,
    environment: &Environment,
) -> bool {
    let Ok(output) = run(git, directory, &args(&["version"]), environment) else {
        return false;
    };
    let mut numbers = output
        .trim()
        .strip_prefix("git version ")
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or_default());
    let major = numbers.next().unwrap_or_default();
    let minor = numbers.next().unwrap_or_default();
    (major, minor) >= (2, 27)
}
