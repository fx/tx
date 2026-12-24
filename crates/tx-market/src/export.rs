use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions, Permissions},
    io::{self, ErrorKind, Write},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

use serde_json::{Value, json};

use crate::{
    catalog::{Catalog, State},
    describe,
    git::{self, Environment, Git},
    manifest::MANIFEST,
    name::is_name,
    store::{Kind, Store},
};

pub const INDEX: &str = "_index.json";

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

fn is_real_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

fn is_version_control(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == ".git")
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
    let listing = format!("cannot read {}", destination.display());
    let present: io::Result<Vec<_>> = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect();
    let present = describe(present, format_args!("{listing}"))?;
    if present.is_empty() {
        return Ok(Vec::new());
    }
    let index_path = destination.join(INDEX);
    let index = if is_real_file(&index_path) {
        fs::read(&index_path).unwrap_or_default()
    } else {
        Vec::new()
    };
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
                    || (listed.iter().any(|listed| listed == name)
                        && is_real_directory(path)
                        && is_real_directory(&path.join(".tx"))
                        && is_real_file(&path.join(MANIFEST)))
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
        &git::args(&[
            "config",
            "--type=bool",
            "--default=false",
            "--get",
            "core.sparseCheckout",
        ]),
        request.environment,
    )
    .map_err(|message| {
        format!("cannot tell whether marketplace {name} holds its complete tree: {message}")
    })?;
    if sparse.trim() != "true" {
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

fn overlaps(destination: &Path, protected: &Path) -> bool {
    destination.starts_with(protected) || protected.starts_with(destination)
}

fn guard(request: &Request<'_>) -> Result<(), String> {
    let destination = resolve(request.destination);
    let refusal = |what: String| {
        format!(
            "refusing to export into {}: it overlaps {what}",
            request.destination.display()
        )
    };
    let store = resolve(request.store.root());
    if overlaps(&destination, &store) {
        return Err(refusal(format!(
            "the marketplace store at {}",
            store.display()
        )));
    }
    let installed = describe(
        request.store.installed(),
        format_args!("cannot read {}", request.store.marketplaces().display()),
    )?;
    for marketplace in installed {
        if let Kind::Reference(target) = &marketplace.kind {
            let target = resolve(&request.store.marketplaces().join(target));
            if overlaps(&destination, &target) {
                return Err(refusal(format!(
                    "marketplace {} at {}",
                    marketplace.name,
                    target.display()
                )));
            }
        }
    }
    Ok(())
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
    guard(request)?;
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
        if request.full && marketplace.cloned {
            complete(request, &marketplace.name, &root)?;
        }
        let directories = if request.full {
            BTreeSet::from([PathBuf::new()])
        } else {
            manifest
                .plugins
                .iter()
                .filter_map(crate::manifest::Plugin::entry_directory)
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
            for used in &plugin.uses {
                if !exported.iter().any(|candidate| candidate.name == used.name) {
                    warnings.push(format!(
                        "plugin {} of marketplace {} uses {}, which is not being exported",
                        plugin.name, marketplace.name, used.name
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

fn make_directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists && is_real_directory(path) => Ok(()),
        result => describe(result, format_args!("cannot create {}", path.display())),
    }
}

fn make_path(base: &Path, relative: &Path) -> Result<(), String> {
    let mut current = base.to_path_buf();
    for component in relative.components() {
        current.push(component);
        make_directory(&current)?;
    }
    Ok(())
}

fn copy_file(source: &Path, target: &Path) -> Result<(), String> {
    if is_real_file(target) {
        return Ok(());
    }
    let mut input = describe(
        File::open(source),
        format_args!("cannot read {}", source.display()),
    )?;
    let mut output = describe(
        OpenOptions::new().write(true).create_new(true).open(target),
        format_args!("cannot write {}", target.display()),
    )?;
    describe(
        io::copy(&mut input, &mut output).map(|_| ()),
        format_args!("cannot write {}", target.display()),
    )
}

fn copy_entry(
    root: &Path,
    relative: &Path,
    destination: &Path,
    ancestors: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if is_version_control(relative) {
        return Ok(());
    }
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
    if is_version_control(resolved.strip_prefix(root).unwrap_or(&resolved)) {
        return Ok(());
    }
    if resolved.is_dir() {
        if ancestors.contains(&resolved) {
            return Err(format!(
                "cannot export {}: it leads back into a directory that contains it",
                path.display()
            ));
        }
        make_path(destination, relative)?;
        let entries = describe(
            fs::read_dir(&resolved),
            format_args!("cannot read {}", path.display()),
        )?;
        ancestors.push(resolved);
        for entry in entries {
            let entry = describe(entry, format_args!("cannot read {}", path.display()))?;
            copy_entry(
                root,
                &relative.join(entry.file_name()),
                destination,
                ancestors,
            )?;
        }
        ancestors.pop();
        Ok(())
    } else if resolved.is_file() {
        make_path(destination, relative.parent().unwrap_or(relative))?;
        copy_file(&resolved, &target)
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
            make_directory(&target)?;
            copy_entry(&item.root, Path::new(MANIFEST), &target, &mut Vec::new())?;
            for directory in &item.directories {
                copy_entry(&item.root, directory, &target, &mut Vec::new())?;
            }
            names.push(item.name.clone());
        }
        let index = json!({ "exporter": EXPORTER, "marketplaces": names });
        let text = format!("{index:#}\n");
        let index = self.destination.join(INDEX);
        let mut file = describe(
            tempfile::Builder::new()
                .permissions(Permissions::from_mode(0o666))
                .tempfile_in(&self.destination),
            format_args!("cannot write {}", index.display()),
        )?;
        describe(
            file.write_all(text.as_bytes()),
            format_args!("cannot write {}", index.display()),
        )?;
        describe(
            fs::rename(file.into_temp_path(), &index),
            format_args!("cannot write {}", index.display()),
        )?;
        Ok(names)
    }
}
