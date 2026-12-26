mod executable;
mod manager;
mod marketplace;
mod programs;
mod release;
mod replace;

use std::{ffi::OsString, io, io::Write, path::PathBuf};

use tx_market::git::{Environment, Git};

pub use executable::{Build, PUBLISHED, RELEASES, RELEASES_OVERRIDE, platform, releases};
pub use marketplace::{Named, Shared, Told, Updated, update_one};
pub use programs::{Programs, SystemPrograms};
pub use release::Releases;

pub const USAGE: &str = "usage: tx update [--dry-run] [<name>...]

Gather every installed marketplace and the tx executable, report what each could move to, and
apply it. Name items to update only those; --dry-run reports and applies nothing.";

pub fn locate(location: io::Result<PathBuf>) -> Result<PathBuf, String> {
    match location {
        Ok(path) => Ok(path),
        Err(error) => Err(error.to_string()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub name: String,
    pub current: String,
    pub available: Option<String>,
    pub detail: Option<String>,
    pub failure: Option<String>,
}

impl Report {
    fn failed(name: &str, failure: String) -> Self {
        Self {
            name: name.to_owned(),
            current: String::new(),
            available: None,
            detail: None,
            failure: Some(failure),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied(String, Vec<String>),
    Nothing(Vec<String>),
    Failed(String),
}

pub trait Item {
    fn report(&self) -> &Report;
    fn apply(&mut self) -> Outcome;
    fn finish(&mut self) {}
}

pub struct Context<'a> {
    pub environment: Environment,
    pub git: &'a dyn Git,
    pub programs: &'a dyn Programs,
    pub build: Build,
    pub releases: Releases,
    pub location: Result<PathBuf, String>,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

struct Request {
    dry: bool,
    names: Vec<String>,
}

enum Parsed {
    Run(Request),
    Help,
    Usage,
}

fn parse(arguments: &[OsString]) -> Parsed {
    let mut request = Request {
        dry: false,
        names: Vec::new(),
    };
    for argument in arguments {
        match argument.to_str() {
            Some("--help" | "-h") if arguments.len() == 1 => return Parsed::Help,
            Some("--dry-run") => request.dry = true,
            Some(name) if !name.starts_with('-') && !name.is_empty() => {
                request.names.push(name.to_owned());
            }
            _ => return Parsed::Usage,
        }
    }
    Parsed::Run(request)
}

fn line(out: &mut dyn Write, text: &str) {
    let _ = writeln!(out, "{text}");
}

fn details(out: &mut dyn Write, details: &[String]) {
    for detail in details {
        line(out, &format!("  {detail}"));
    }
}

pub fn run(arguments: &[OsString], context: &mut Context<'_>) -> u8 {
    let request = match parse(arguments) {
        Parsed::Run(request) => request,
        Parsed::Help => {
            line(context.out, USAGE);
            return 0;
        }
        Parsed::Usage => {
            line(context.err, USAGE);
            return 1;
        }
    };
    let Context {
        environment,
        git,
        programs,
        build,
        releases,
        location,
        out,
        err,
    } = context;
    let mut failed = false;
    let mut items: Vec<Box<dyn Item + '_>> = Vec::new();
    match marketplace::gather(*git, environment, &build.version, &request.names) {
        Ok(found) => {
            for name in &request.names {
                if name != executable::NAME && !found.iter().any(|item| &item.report().name == name)
                {
                    failed = true;
                    line(*err, &format!("tx: no update item is named {name}"));
                }
            }
            items.extend(found);
        }
        Err(message) => {
            failed = true;
            line(
                *err,
                &format!("tx: cannot gather the marketplaces: {message}"),
            );
        }
    }
    if request.names.is_empty() || request.names.iter().any(|name| name == executable::NAME) {
        match executable::gather(build, releases, environment, *programs, location) {
            Ok(item) => items.push(item),
            Err(message) => {
                failed = true;
                line(
                    *err,
                    &format!("tx: cannot gather the tx executable: {message}"),
                );
            }
        }
    }
    for item in &items {
        let report = item.report();
        if let Some(failure) = &report.failure {
            failed = true;
            line(*err, &format!("tx: {}: {failure}", report.name));
            continue;
        }
        match &report.available {
            Some(available) => line(
                *out,
                &format!("{} {} -> {available}", report.name, report.current),
            ),
            None => line(
                *out,
                &format!("{} {} (nothing available)", report.name, report.current),
            ),
        }
        details(*out, report.detail.as_slice());
    }
    if request.dry {
        return u8::from(failed);
    }
    for item in &mut items {
        let name = item.report().name.clone();
        let outcome = item.report().failure.is_none().then(|| item.apply());
        item.finish();
        match outcome {
            None => {}
            Some(Outcome::Applied(summary, lines)) => {
                line(*out, &format!("{name}: {summary}"));
                details(*out, &lines);
            }
            Some(Outcome::Nothing(lines)) => {
                line(*out, &format!("{name}: nothing applied"));
                details(*out, &lines);
            }
            Some(Outcome::Failed(message)) => {
                failed = true;
                line(*err, &format!("tx: {name}: {message}"));
            }
        }
    }
    u8::from(failed)
}
