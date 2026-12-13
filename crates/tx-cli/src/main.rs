mod headless;
mod host;
mod usage;

use std::{
    env,
    ffi::{OsStr, OsString},
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
    sync::mpsc,
    thread,
};

use tx_market::{
    catalog::{Catalog, Marketplace, State},
    command::{self, Context},
    compatibility::Compatibility,
    git::{Environment, SystemGit},
    launch::{self, Found, Resolution},
    manifest::Plugin as Declared,
    store::Store,
};
use tx_plugin::{Cause, Failure, Plugin};
use tx_ui::{First, Home, Launch, Start};

use crate::{
    headless::Outcome,
    host::Host,
    usage::{Listed, usage},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const STACK: usize = 64 * 1024 * 1024;
const HOST: &str = "tx";

fn fail(message: &str) -> ExitCode {
    eprintln!("tx: {message}");
    ExitCode::FAILURE
}

fn catalog(environment: &Environment) -> Result<Catalog, String> {
    let store = Store::locate(environment)?;
    Catalog::read(&store, environment, VERSION)
}

fn marketplace(arguments: &[OsString], environment: Environment) -> ExitCode {
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let mut context = Context {
        directory: env::current_dir().unwrap_or_default(),
        environment,
        version: VERSION.to_owned(),
        git: &SystemGit,
        out: &mut out,
        err: &mut err,
    };
    let code = command::run(arguments, &mut context);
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

fn owner<'a>(catalog: &'a Catalog, found: Found<'_>) -> &'a Marketplace {
    &catalog.marketplaces[found.marketplace]
}

fn launch_of(marketplace: &Marketplace, plugin: &Declared, args: Vec<String>) -> Launch {
    Launch {
        plugin: Plugin {
            marketplace: marketplace.path.clone(),
            entry: plugin.entry.clone(),
        },
        name: plugin.name.clone(),
        args,
    }
}

fn withheld(marketplace: &Marketplace, plugin: &Declared) -> String {
    format!(
        "plugin {} of marketplace {} is withheld: it declares access this tx cannot approve yet; remove the marketplace with `tx marketplace remove {}`",
        plugin.name, marketplace.name, marketplace.name
    )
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

fn home(catalog: &Result<Catalog, String>) -> Home {
    let catalog = match catalog {
        Ok(catalog) => catalog,
        Err(message) => return refused(HOST, message.clone()),
    };
    let Some(found) = catalog.claims().home else {
        return Home::Unclaimed;
    };
    let marketplace = owner(catalog, found);
    if found.plugin.is_withheld() {
        return refused(&found.plugin.name, withheld(marketplace, found.plugin));
    }
    Home::Claimed(launch_of(marketplace, found.plugin, Vec::new()))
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

fn start(catalog: &Result<Catalog, String>, target: Option<Launch>) -> ExitCode {
    let home = home(catalog);
    let warnings = overridden(catalog);
    let (window, server) = tx_render::channels();
    let (decided, decision) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name(String::from("tx-plugin"))
        .stack_size(STACK)
        .spawn(move || {
            let engine = Host::new(warnings);
            let first = match target.map(|launch| headless::run(&engine, launch)) {
                None => First::Home,
                Some(Outcome::Open(first)) => *first,
                Some(Outcome::Exit(code)) => {
                    let _ = decided.send(Decision::Exit(code));
                    return;
                }
            };
            let _ = decided.send(Decision::Open);
            tx_render::serve(engine, Start { home, first }, server);
        });
    drop(spawned);
    match decision.recv().unwrap_or(Decision::Exit(1)) {
        Decision::Exit(code) => ExitCode::from(code),
        Decision::Open => tx_render::run(window),
    }
}

fn plugin(environment: &Environment, name: &OsStr, args: &[OsString]) -> ExitCode {
    let catalog = catalog(environment);
    let found = match &catalog {
        Ok(catalog) => {
            let name = name.to_string_lossy();
            let offerings = catalog.offerings();
            match launch::resolve(&offerings, &name) {
                Resolution::Owned(found) => launch_of(
                    owner(catalog, found),
                    found.plugin,
                    args.iter()
                        .map(|arg| arg.to_string_lossy().into_owned())
                        .collect(),
                ),
                Resolution::Withheld(found) => {
                    return fail(&withheld(owner(catalog, found), found.plugin));
                }
                Resolution::Incompatible { reason, .. } => return fail(reason),
                Resolution::Unknown => {
                    return fail(&launch::unknown(
                        &offerings,
                        &format!(
                            "unknown command {name:?}; run tx --help to list the host commands and the installed plugins"
                        ),
                    ));
                }
            }
        }
        Err(message) => return fail(message),
    };
    start(&catalog, Some(found))
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let environment: Environment = env::vars_os().collect();
    let Some((first, rest)) = arguments.split_first() else {
        return start(&catalog(&environment), None);
    };
    match first.to_str() {
        Some("--help" | "-h") => help(&environment),
        Some("--version" | "-V") => {
            println!("tx {VERSION}");
            ExitCode::SUCCESS
        }
        Some("marketplace") => marketplace(rest, environment),
        Some("update") => fail("tx update is not available in this build yet"),
        _ => plugin(&environment, first, rest),
    }
}
