use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

use serde_json::{Value, json};

use crate::{
    catalog::{Catalog, State},
    describe,
    git::{self, Environment, Git},
    manifest::MANIFEST,
    name::is_name,
    store::Store,
};

pub const INDEX: &str = "index.json";

pub const EXPORTER: &str = "tx marketplace export";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    name: String,
    root: PathBuf,
    directories: BTreeSet<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    destination: PathBuf,
    previous: Vec<String>,
    items: Vec<Item>,
    pub warnings: Vec<String>,
}

pub struct Request<'a> {
    pub store: &'a Store,
    pub git: &'a dyn Git,
    pub environment: &'a Environment,
    pub directory: &'a Path,
    pub destination: &'a Path,
    pub names: &'a [String],
    pub full: bool,
}

fn refusal(destination: &Path) -> String {
    format!(
        "refusing to export into {}: it is not empty and was not written by `tx marketplace export`",
        destination.display()
    )
}

fn is_real_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

fn resolve(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            resolved.pop();
        } else {
            resolved.push(component);
        }
        if let Ok(real) = fs::canonicalize(&resolved) {
            resolved = real;
        }
    }
    resolved
}

fn previous_export(destination: &Path) -> Result<Vec<String>, String> {
    let entries = match fs::read_dir(destination) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return describe(
                Err(error),
                format_args!("cannot read {}", destination.display()),
            );
        }
    };
    let present: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    if present.is_empty() {
        return Ok(Vec::new());
    }
    let index = fs::read(destination.join(INDEX)).unwrap_or_default();
    let listed: Vec<String> = serde_json::from_slice::<Value>(&index)
        .ok()
        .filter(|index| index.get("exporter").and_then(Value::as_str) == Some(EXPORTER))
        .and_then(|index| {
            index
                .get("marketplaces")?
                .as_array()?
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(|| refusal(destination))?;
    let produced = present.iter().all(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name == INDEX
                    || (is_real_directory(path)
                        && listed.iter().any(|listed| listed == name)
                        && path.join(MANIFEST).is_file())
            })
    });
    if produced && listed.iter().all(|name| is_name(name)) {
        Ok(listed)
    } else {
        Err(refusal(destination))
    }
}

fn complete(request: &Request<'_>, name: &str, root: &Path) -> Result<(), String> {
    let sparse = git::run(
        request.git,
        root,
        &git::args(&["config", "--get", "core.sparseCheckout"]),
        request.environment,
    )
    .is_ok_and(|value| value.trim() == "true");
    if !sparse {
        return Ok(());
    }
    let remote = git::remote_environment(request.git, request.directory, request.environment);
    git::run(
        request.git,
        root,
        &git::args(&["sparse-checkout", "disable"]),
        &remote,
    )
    .map(|_| ())
    .map_err(|message| {
        format!("cannot retrieve the complete tree of marketplace {name}: {message}")
    })
}

pub fn plan(catalog: &Catalog, request: &Request<'_>) -> Result<Plan, String> {
    let selected: Vec<_> = if request.names.is_empty() {
        catalog.marketplaces.iter().collect()
    } else {
        let mut selected = Vec::new();
        for name in request.names {
            match catalog.get(name) {
                Some(marketplace) => selected.push(marketplace),
                None => return Err(format!("marketplace {name} is not installed")),
            }
        }
        selected
    };
    let previous = previous_export(request.destination)?;
    let destination = resolve(request.destination);
    let mut items = Vec::new();
    for marketplace in &selected {
        let manifest = match &marketplace.state {
            State::Ready { manifest, .. } => manifest,
            State::Broken(problem) => {
                return Err(format!(
                    "marketplace {} cannot be exported: {problem}",
                    marketplace.name
                ));
            }
        };
        let root = describe(
            fs::canonicalize(request.store.path(&marketplace.name)),
            format_args!("cannot resolve marketplace {}", marketplace.name),
        )?;
        if destination.starts_with(&root) || root.starts_with(&destination) {
            return Err(format!(
                "refusing to export into {}: it overlaps marketplace {} at {}",
                request.destination.display(),
                marketplace.name,
                root.display()
            ));
        }
        if request.full && marketplace.cloned {
            complete(request, &marketplace.name, &root)?;
        }
        let directories = if request.full {
            BTreeSet::from([PathBuf::new()])
        } else {
            manifest
                .plugins
                .iter()
                .map(crate::manifest::Plugin::directory)
                .collect()
        };
        items.push(Item {
            name: marketplace.name.clone(),
            root,
            directories,
        });
    }
    let exported: Vec<_> = selected
        .iter()
        .filter_map(|marketplace| marketplace.manifest())
        .flat_map(|manifest| manifest.plugins.iter())
        .collect();
    let mut warnings = Vec::new();
    for marketplace in &selected {
        for plugin in marketplace
            .manifest()
            .iter()
            .flat_map(|manifest| manifest.plugins.iter())
        {
            for used in plugin.uses.iter().flatten() {
                if !exported.iter().any(|candidate| &candidate.name == used) {
                    warnings.push(format!(
                        "plugin {} of marketplace {} uses {used}, which is not being exported",
                        plugin.name, marketplace.name
                    ));
                }
            }
        }
    }
    Ok(Plan {
        destination: request.destination.to_owned(),
        previous,
        items,
        warnings,
    })
}

fn copy_entry(
    root: &Path,
    relative: &Path,
    destination: &Path,
    ancestors: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let path = root.join(relative);
    let target = destination.join(relative);
    let resolved = describe(
        fs::canonicalize(&path),
        format_args!("cannot export {}", path.display()),
    )?;
    if !resolved.starts_with(root) {
        return Err(format!(
            "cannot export {}: it leads outside the marketplace",
            path.display()
        ));
    }
    if resolved.starts_with(root.join(".git")) {
        return Ok(());
    }
    if resolved.is_dir() {
        if ancestors.contains(&resolved) {
            return Err(format!(
                "cannot export {}: it leads back into a directory that contains it",
                path.display()
            ));
        }
        describe(
            fs::create_dir_all(&target),
            format_args!("cannot create {}", target.display()),
        )?;
        let entries = describe(
            fs::read_dir(&resolved),
            format_args!("cannot read {}", path.display()),
        )?;
        ancestors.push(resolved);
        for entry in entries.filter_map(Result::ok) {
            if entry.file_name() != ".git" {
                copy_entry(
                    root,
                    &relative.join(entry.file_name()),
                    destination,
                    ancestors,
                )?;
            }
        }
        ancestors.pop();
        Ok(())
    } else if resolved.is_file() {
        let parent = target.parent().unwrap_or(destination);
        describe(
            fs::create_dir_all(parent),
            format_args!("cannot create {}", parent.display()),
        )?;
        describe(
            fs::copy(&resolved, &target).map(|_| ()),
            format_args!("cannot write {}", target.display()),
        )
    } else {
        Err(format!(
            "cannot export {}: it is neither a regular file nor a directory inside the marketplace",
            path.display()
        ))
    }
}

impl Plan {
    pub fn write(&self) -> Result<Vec<String>, String> {
        for name in &self.previous {
            let path = self.destination.join(name);
            if is_real_directory(&path) {
                describe(
                    fs::remove_dir_all(&path),
                    format_args!("cannot remove {}", path.display()),
                )?;
            }
        }
        describe(
            fs::create_dir_all(&self.destination),
            format_args!("cannot create {}", self.destination.display()),
        )?;
        let mut names = Vec::new();
        for item in &self.items {
            let target = self.destination.join(&item.name);
            copy_entry(&item.root, Path::new(MANIFEST), &target, &mut Vec::new())?;
            for directory in &item.directories {
                copy_entry(&item.root, directory, &target, &mut Vec::new())?;
            }
            names.push(item.name.clone());
        }
        let index = json!({ "exporter": EXPORTER, "marketplaces": names });
        let text = format!("{index:#}\n");
        describe(
            fs::write(self.destination.join(INDEX), text),
            format_args!("cannot write {}", self.destination.join(INDEX).display()),
        )?;
        Ok(names)
    }
}
