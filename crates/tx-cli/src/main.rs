mod directory;
mod headless;
mod host;
mod usage;

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, IsTerminal, Write},
    os::unix::net::UnixListener,
    path::PathBuf,
    process::ExitCode,
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
};

use async_signal::{Signal, Signals};
use futures_lite::StreamExt;
use tx_control::{BOUNDS, Bound, Invocation, PATIENCE, USAGE, invocation, user};
use tx_market::{
    catalog::{Catalog, State},
    command::{self, Context},
    compatibility::Compatibility,
    git::{Environment, SystemGit},
    launch,
};
use tx_plugin::{Cause, Clocked, Failure, Stopping};
use tx_ui::{First, Home, Launch, Opening, Start, Steady};

use crate::{
    directory::{Catalogued, admission, catalog, plugins, withheld},
    headless::Outcome,
    host::{Installed, Storage, Wiring},
    usage::{Listed, usage},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASE: bool = matches!(env!("TX_BUILD").as_bytes(), b"release");
const STACK: usize = 64 * 1024 * 1024;
const HOST: &str = "tx";

fn fail(message: &str) -> ExitCode {
    eprintln!("tx: {message}");
    ExitCode::FAILURE
}

fn marketplace(arguments: &[OsString], environment: Environment) -> ExitCode {
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let stdin = io::stdin();
    let terminal = stdin.is_terminal();
    let mut input = stdin.lock();
    let mut context = Context {
        directory: env::current_dir().unwrap_or_default(),
        environment,
        version: VERSION.to_owned(),
        git: &SystemGit,
        terminal,
        input: &mut input,
        out: &mut out,
        err: &mut err,
    };
    let code = command::run(arguments, &mut context);
    let _ = out.flush();
    ExitCode::from(code)
}

fn update(arguments: &[OsString], environment: Environment) -> ExitCode {
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let build = tx_update::Build {
        version: VERSION.to_owned(),
        release: RELEASE,
        platform: tx_update::platform(env::consts::OS, env::consts::ARCH),
    };
    let mut context = tx_update::Context {
        releases: tx_update::releases(&build, &environment),
        environment,
        git: &SystemGit,
        programs: &tx_update::SystemPrograms,
        build,
        location: tx_update::locate(env::current_exe().and_then(fs::canonicalize)),
        out: &mut out,
        err: &mut err,
    };
    let code = tx_update::run(arguments, &mut context);
    let _ = out.flush();
    ExitCode::from(code)
}

fn help(environment: &Environment) -> ExitCode {
    let plugins = match catalog(environment) {
        Ok(catalog) => listed(&catalog),
        Err(message) => {
            eprintln!("tx: cannot list the installed plugins: {message}");
            Vec::new()
        }
    };
    print!("{}", usage(&plugins));
    ExitCode::SUCCESS
}

fn listed(catalog: &Catalog) -> Vec<Listed> {
    launch::owners(&catalog.offerings())
        .into_iter()
        .map(|found| Listed {
            name: found.plugin.name.clone(),
            description: found.plugin.description.clone(),
        })
        .collect()
}

fn refused(name: &str, message: String) -> Home {
    Home::Refused {
        name: name.to_owned(),
        failure: Failure {
            cause: Cause::Load,
            message,
            position: None,
        },
    }
}

fn home(environment: &Environment, catalog: &Result<Catalog, String>) -> Home {
    let catalog = match catalog {
        Ok(catalog) => catalog,
        Err(message) => return refused(HOST, message.clone()),
    };
    let Some(found) = catalog.claims().home else {
        return Home::Unclaimed;
    };
    match admission(environment, catalog, &found.plugin.name) {
        Opening::Launch(launch) => Home::Claimed(launch),
        Opening::Approval(approval) => Home::Approval(approval),
        Opening::Refused { name, failure } => Home::Refused { name, failure },
    }
}

fn overridden(catalog: &Result<Catalog, String>) -> Vec<(PathBuf, String)> {
    let Ok(catalog) = catalog else {
        return Vec::new();
    };
    catalog
        .marketplaces
        .iter()
        .filter_map(|marketplace| match &marketplace.state {
            State::Ready {
                compatibility: Compatibility::Overridden(warning),
                ..
            } => Some((marketplace.path.clone(), warning.clone())),
            _ => None,
        })
        .collect()
}

enum Decision {
    Exit(u8),
    Open,
}

enum Front {
    Window,
    Driven(UnixListener),
}

fn status(signal: Signal) -> u8 {
    if signal == Signal::Int { 130 } else { 143 }
}

fn signals(stopping: &Arc<Stopping>) {
    let mut signals = Signals::new([Signal::Int, Signal::Term]).ok();
    let stopping = Arc::clone(stopping);
    thread::spawn(move || {
        while let Some(Ok(signal)) = signals
            .as_mut()
            .and_then(|signals| async_io::block_on(signals.next()))
        {
            stopping.quit(Some(status(signal)));
        }
    });
}

fn start(
    environment: &Environment,
    catalog: &Result<Catalog, String>,
    target: Option<Launch>,
    front: Front,
) -> ExitCode {
    let home = home(environment, catalog);
    let warnings = overridden(catalog);
    let clock: Clocked = Arc::new(Steady::started());
    let stopping = Arc::new(Stopping::new(
        Arc::clone(&clock),
        Box::new(|line| eprintln!("{line}")),
    ));
    signals(&stopping);
    let (window, server) = tx_render::channels(Arc::clone(&stopping));
    let (decided, decision) = mpsc::channel();
    let waker = server.waker();
    let listed = environment.clone();
    let directory = Catalogued(environment.clone());
    let shelf = Arc::new(Storage::locate(environment));
    let library = Arc::new(Installed::new(environment.clone()));
    let stopped = Arc::clone(&stopping);
    let driven = matches!(front, Front::Driven(_));
    let spawned = thread::Builder::new()
        .name(String::from("tx-plugin"))
        .stack_size(STACK)
        .spawn(move || {
            let engine = host::routed(Wiring {
                warnings,
                waker,
                listing: Arc::new(move || plugins(&listed)),
                shelf,
                library,
                stopping: Arc::clone(&stopped),
                clock,
            });
            let first = match target.map(|launch| headless::run(&engine, launch, &stopped)) {
                None => First::Home,
                Some(Outcome::Open(first)) => *first,
                Some(Outcome::Exit(code)) => {
                    let _ = decided.send(Decision::Exit(code));
                    return;
                }
            };
            let _ = decided.send(Decision::Open);
            let start = Start {
                home,
                first,
                driven,
            };
            tx_render::serve(engine, start, Box::new(directory), server);
        });
    drop(spawned);
    match decision.recv().unwrap_or(Decision::Exit(1)) {
        Decision::Exit(code) => ExitCode::from(code),
        Decision::Open => {
            let code = match front {
                Front::Window => tx_render::run(window),
                Front::Driven(listener) => {
                    let clock = Rc::new(Steady::started());
                    let channels = window.into_channels();
                    tx_control::drive(listener, channels, Arc::clone(&stopping), clock, BOUNDS);
                    ExitCode::SUCCESS
                }
            };
            stopping.status().map_or(code, ExitCode::from)
        }
    }
}

fn plugin(environment: &Environment, name: &OsStr, args: &[OsString], front: Front) -> ExitCode {
    let catalog = catalog(environment);
    let found = match &catalog {
        Ok(catalog) => {
            let name = name.to_string_lossy();
            match admission(environment, catalog, &name) {
                Opening::Launch(launch) => {
                    if let Err(failure) = launch.plugin.entry() {
                        return fail(&failure.message);
                    }
                    Launch {
                        args: args
                            .iter()
                            .map(|arg| arg.to_string_lossy().into_owned())
                            .collect(),
                        ..launch
                    }
                }
                Opening::Approval(approval) => {
                    return fail(&withheld(&name, &approval.marketplace));
                }
                Opening::Refused { failure, .. } => return fail(&failure.message),
            }
        }
        Err(message) => return fail(message),
    };
    start(environment, &catalog, Some(found), front)
}

fn open(environment: &Environment, arguments: &[OsString], front: Front) -> ExitCode {
    match arguments.split_first() {
        None => start(environment, &catalog(environment), None, front),
        Some((name, args)) => plugin(environment, name, args, front),
    }
}

fn drive(arguments: &[OsString], environment: &Environment) -> ExitCode {
    match invocation(arguments) {
        Invocation::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Invocation::Usage => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
        Invocation::Unreadable => fail("the command to send is not valid UTF-8"),
        Invocation::Send { socket, command } => {
            let mut out = io::stdout().lock();
            let sent = tx_control::send(&socket, &command, user(), PATIENCE, &mut out);
            let _ = out.flush();
            sent.map_or_else(|message| fail(&message), |()| ExitCode::SUCCESS)
        }
        Invocation::Serve { socket, rest } => match Bound::bind(&socket, user()) {
            Ok((bound, listener)) => {
                let code = open(environment, &rest, Front::Driven(listener));
                drop(bound);
                code
            }
            Err(message) => fail(&message),
        },
    }
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let environment: Environment = env::vars_os().collect();
    let Some((first, rest)) = arguments.split_first() else {
        return open(&environment, &arguments, Front::Window);
    };
    match first.to_str() {
        Some("--help" | "-h") => help(&environment),
        Some("--version" | "-V") => {
            println!("tx {VERSION}");
            ExitCode::SUCCESS
        }
        Some("marketplace") => marketplace(rest, environment),
        Some("update") => update(rest, environment),
        Some("drive") => drive(rest, &environment),
        _ => open(&environment, &arguments, Front::Window),
    }
}
