use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    process::ExitCode,
};

use tx_market::{
    command::{self, Context},
    git::{Environment, SystemGit},
};

fn marketplace(arguments: &[OsString]) -> ExitCode {
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let directory = env::current_dir().unwrap_or_default();
    let mut context = Context {
        directory,
        environment: env::vars_os().collect::<Environment>(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        git: &SystemGit,
        out: &mut out,
        err: &mut err,
    };
    let code = command::run(arguments, &mut context);
    let _ = out.flush();
    ExitCode::from(code)
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    match arguments.split_first() {
        Some((first, rest)) if first == "marketplace" => marketplace(rest),
        _ => tx_render::run(),
    }
}
