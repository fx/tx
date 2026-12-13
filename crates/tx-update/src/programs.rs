use std::{
    ffi::OsStr,
    io,
    process::{Command, Output, Stdio},
};

use tx_market::git::Environment;

pub trait Programs {
    fn run(
        &self,
        program: &OsStr,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemPrograms;

impl Programs for SystemPrograms {
    fn run(
        &self,
        program: &OsStr,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        Command::new(program)
            .args(arguments)
            .env_clear()
            .envs(environment.iter())
            .stdin(Stdio::null())
            .output()
    }
}

pub fn text(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    let errors = errors.trim();
    if !errors.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(errors);
    }
    text
}
