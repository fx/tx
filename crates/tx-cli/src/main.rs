use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use tx_market::{
    command::{self, Context},
    git::{Environment, SystemGit},
};
use tx_plugin::Plugin;
use tx_ui::{Launch, Opening};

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

fn launch(entry: &OsString, args: &[OsString]) -> Launch {
    let given = PathBuf::from(entry);
    let entry = std::path::absolute(&given).unwrap_or(given);
    let marketplace = entry.parent().unwrap_or(Path::new("/")).to_path_buf();
    let name = marketplace
        .file_name()
        .unwrap_or(marketplace.as_os_str())
        .to_string_lossy()
        .into_owned();
    Launch {
        plugin: Plugin {
            entry: entry
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            marketplace,
        },
        name,
        args: args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect(),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    match arguments.split_first() {
        Some((first, rest)) if first == "marketplace" => marketplace(rest),
        Some((entry, rest)) => tx_render::run(Opening::Plugin(launch(entry, rest))),
        None => tx_render::run(Opening::Home),
    }
}
