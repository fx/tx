use std::{
    fs::{self, OpenOptions},
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use rustix::fs::OFlags;
use serde_json::{Map, Value, json};

use crate::{
    approval::Standing,
    catalog::{Catalog, Marketplace},
    checkout::Checkout,
    git::{Environment, Git},
    launch::Found,
    manifest::{MANIFEST, is_commit},
    name::is_name,
    objects::Lookup,
    provided::Graph,
    store::{Kind, Store},
};

pub const BOUND: usize = 8 * 1024 * 1024;

const UNREADABLE: &str = "the installed marketplaces cannot be read";
const UNREAD: &str = "cannot be read";
const BREAKS: [char; 7] = [
    '\n', '\u{b}', '\u{c}', '\r', '\u{85}', '\u{2028}', '\u{2029}',
];

pub struct Library<'a> {
    pub store: Store,
    pub git: &'a dyn Git,
    pub environment: &'a Environment,
    pub running: &'a str,
}

fn is_path(path: &str) -> bool {
    !path.starts_with(".git/")
        && path != ".git"
        && !path.contains('\0')
        && !path.contains(BREAKS)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn opened(path: &Path) -> io::Result<Lookup> {
    let nonblocking = OFlags::NONBLOCK.bits().cast_signed();
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nonblocking)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Ok(Lookup::Other);
    }
    let mut bytes = Vec::new();
    file.take(BOUND as u64 + 1).read_to_end(&mut bytes)?;
    Ok(if bytes.len() > BOUND {
        Lookup::Large
    } else {
        Lookup::File(bytes)
    })
}

fn live(root: &Path, path: &str) -> Result<Lookup, String> {
    let read = || {
        let root = fs::canonicalize(root)?;
        let Ok(resolved) = fs::canonicalize(root.join(path)) else {
            return Ok(Lookup::Absent);
        };
        if !resolved.starts_with(&root) {
            return Ok(Lookup::Outside);
        }
        let repository = root.join(".git");
        let within = |repository: &Path| resolved.starts_with(repository);
        if within(&repository) || fs::canonicalize(&repository).is_ok_and(|path| within(&path)) {
            return Ok(Lookup::Absent);
        }
        opened(&resolved)
    };
    read().map_err(|_: io::Error| UNREAD.to_owned())
}

fn contents(found: Result<Lookup, String>) -> Result<Vec<u8>, &'static str> {
    found.map_err(|_| UNREAD)?.contents()
}

fn parsed(found: Result<Lookup, String>) -> Result<Value, String> {
    let bytes = contents(found).map_err(|problem| format!("{MANIFEST} {problem}"))?;
    serde_json::from_slice(&bytes).map_err(|_| format!("{MANIFEST} is not valid JSON"))
}

fn told(marketplace: &Marketplace) -> Option<String> {
    let told = marketplace.told.clone()?;
    Some(match contents(live(&marketplace.path, MANIFEST)) {
        Ok(_) => told,
        Err(problem) => format!("{MANIFEST} {problem}"),
    })
}

#[derive(Default)]
struct Held {
    withheld: Vec<Value>,
    blocked: Vec<Value>,
    web: Vec<Value>,
}

fn held<'a>(catalog: &'a Catalog, graph: &Graph<'_, 'a>, index: usize) -> Held {
    let marketplace = &catalog.marketplaces[index];
    let mut held = Held::default();
    let plugins = marketplace
        .manifest()
        .map_or(&[][..], |manifest| &manifest.plugins);
    for plugin in plugins {
        if catalog.hidden(marketplace, &plugin.name).is_some() {
            continue;
        }
        let found = Found {
            marketplace: index,
            plugin,
        };
        let standing = graph.standing(found);
        if standing != Standing::Granted {
            held.withheld.push(Value::from(plugin.name.clone()));
            if let Standing::Blocked(problem) = standing {
                held.blocked
                    .push(json!({ "plugin": plugin.name, "problem": problem }));
            }
            continue;
        }
        let owner = catalog.owner(&plugin.name);
        if owner.is_none_or(|(owner, _)| owner.name != marketplace.name) {
            continue;
        }
        match graph.web_standing(found) {
            Standing::Granted => {}
            Standing::Withheld => held.web.push(json!({ "plugin": plugin.name })),
            Standing::Blocked(problem) => {
                held.web
                    .push(json!({ "plugin": plugin.name, "problem": problem }));
            }
        }
    }
    held
}

impl Library<'_> {
    fn checkout<'a>(&'a self, path: &'a Path) -> Checkout<'a> {
        Checkout::offline(self.git, path, self.environment)
    }

    fn described(&self, marketplace: &Marketplace) -> (Option<String>, Result<Value, String>) {
        if !marketplace.cloned {
            return (None, parsed(live(&marketplace.path, MANIFEST)));
        }
        let checkout = self.checkout(&marketplace.path);
        match checkout.head() {
            Ok(commit) => {
                let manifest = parsed(checkout.read(&commit, MANIFEST));
                (Some(commit), manifest)
            }
            Err(_) => (None, Err("Git finds no commit installed".to_owned())),
        }
    }

    pub fn list(&self) -> Result<Value, String> {
        let catalog = Catalog::read(&self.store, self.environment, self.running)
            .map_err(|_| UNREADABLE.to_owned())?;
        let offerings = catalog.offerings();
        let records = |marketplace: &str| {
            self.store
                .approved(marketplace)
                .map_err(|_| format!("the approvals of marketplace {marketplace} cannot be read"))
        };
        let graph = Graph::new(&offerings, &records);
        let listed = catalog.marketplaces.iter().enumerate();
        Ok(listed
            .map(|(index, marketplace)| {
                let (commit, manifest) = self.described(marketplace);
                let held = held(&catalog, &graph, index);
                let refusal = offerings[index].refusal.map(str::to_owned);
                let problem = if marketplace.reachable {
                    let unread = manifest.as_ref().err().cloned();
                    unread.or_else(|| told(marketplace)).or(refusal)
                } else {
                    marketplace.told.clone()
                };
                let live = !marketplace.cloned && marketplace.source.is_some();
                let mut members = Map::new();
                members.insert("name".to_owned(), Value::from(marketplace.name.clone()));
                members.insert("live".to_owned(), Value::from(live));
                let optional = [
                    ("commit", commit.map(Value::from)),
                    ("manifest", manifest.ok()),
                    ("withheld", Some(Value::from(held.withheld))),
                    ("blocked", Some(Value::from(held.blocked))),
                    ("withheldWeb", Some(Value::from(held.web))),
                    ("problem", problem.map(Value::from)),
                ];
                for (name, value) in optional {
                    if let Some(value) = value {
                        members.insert(name.to_owned(), value);
                    }
                }
                Value::Object(members)
            })
            .collect())
    }

    pub fn read(&self, name: &str, path: &str, commit: Option<&str>) -> Result<Vec<u8>, String> {
        if !is_name(name) {
            return Err("the marketplace's name is not one a marketplace can have".to_owned());
        }
        if !is_path(path) {
            return Err(
                "the path must be parts joined by `/`, none of them empty, `.` or `..`, the first not `.git`, with no NUL and no line break"
                    .to_owned(),
            );
        }
        if commit.is_some_and(|commit| !is_commit(commit)) {
            return Err("the commit must be a full hash in lower case".to_owned());
        }
        let installed = self
            .store
            .installed()
            .map_err(|_| UNREADABLE.to_owned())?
            .into_iter()
            .find(|installed| installed.name == name)
            .ok_or_else(|| format!("marketplace {name} is not installed"))?;
        let found = match installed.kind {
            Kind::Reference(_) if commit.is_some() => {
                return Err(format!(
                    "marketplace {name} is a local directory, which is read as it is and has no commits"
                ));
            }
            Kind::Checkout => {
                let checkout = self.checkout(&installed.path);
                let head = checkout
                    .head()
                    .map_err(|_| format!("Git finds no commit installed of marketplace {name}"))?;
                let commit = commit.unwrap_or(&head);
                if commit != head && !checkout.keeps(commit) {
                    return Err(format!(
                        "commit {commit} of marketplace {name} was not installed or is no longer kept"
                    ));
                }
                checkout.read(commit, path)
            }
            Kind::Reference(_) | Kind::Unrecognised => live(&installed.path, path),
        };
        contents(found).map_err(|problem| format!("{path} of marketplace {name} {problem}"))
    }
}
