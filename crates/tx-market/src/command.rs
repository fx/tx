use std::{ffi::OsString, io::Write, path::PathBuf};

use crate::{
    catalog::{Catalog, State},
    compatibility::{self, Compatibility, OVERRIDE},
    configured,
    export::{self, Request},
    git::{Environment, Git},
    launch::{Claims, Found},
    manifest::Manifest,
    name::{derive_git_name, derive_local_name, is_name},
    retrieve::Retrieval,
    source::{Source, classify, credential_free},
    store::{Store, discard},
};

pub const USAGE: &str = "usage: tx marketplace <command>

commands:
  add <source> [--name <name>] [--full]   install a marketplace from a Git source or a local directory
  list                                    list installed marketplaces and their plugins
  remove <name>                           remove an installed marketplace
  install                                 install every configured marketplace that is not installed
  export <directory> [<name>...] [--full] write installed marketplaces for a web deployment";

pub struct Context<'a> {
    pub directory: PathBuf,
    pub environment: Environment,
    pub version: String,
    pub git: &'a dyn Git,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

struct Added {
    name: String,
    recorded: String,
}

impl Context<'_> {
    fn say(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
    }

    fn warn(&mut self, text: &str) {
        let _ = writeln!(self.err, "tx: {text}");
    }

    fn fail(&mut self, text: &str) -> u8 {
        self.warn(text);
        1
    }

    fn catalog(&self, store: &Store) -> Result<Catalog, String> {
        Catalog::load(store, self.git, &self.environment, &self.version)
    }

    fn add(
        &mut self,
        store: &Store,
        source: &str,
        name: Option<&str>,
        full: bool,
    ) -> Result<Added, String> {
        let classified = classify(source, &self.directory)?;
        let derived = match &classified {
            Source::Local(path) => derive_local_name(path),
            Source::Git(source) => derive_git_name(source),
        };
        let name = match name {
            Some(name) if is_name(name) => name.to_owned(),
            Some(name) => {
                return Err(format!(
                    "{name:?} is not a marketplace name; a name begins with an ASCII letter or digit and continues with ASCII letters, digits, '.', '_' or '-'"
                ));
            }
            None => derived.ok_or_else(|| {
                format!(
                    "cannot derive a safe marketplace name from {}; pass --name <name>",
                    credential_free(source)
                )
            })?,
        };
        if store.contains(&name) {
            return Err(format!("marketplace {name} is already installed"));
        }
        let cloned = matches!(classified, Source::Git(_));
        let (manifest, recorded, published) = match classified {
            Source::Local(path) => {
                let manifest = Manifest::load(&path).map_err(|error| error.to_string())?;
                let published = store.reference(&path, &name);
                (manifest, path.display().to_string(), published)
            }
            Source::Git(source) => {
                let retrieval = Retrieval {
                    git: self.git,
                    store,
                    directory: &self.directory,
                    environment: &self.environment,
                    full,
                };
                let retrieved = match retrieval.retrieve(&source) {
                    Ok(retrieved) => retrieved,
                    Err(failure) => {
                        self.report_leftovers(&failure.leftovers);
                        return Err(failure.message);
                    }
                };
                self.report_leftovers(&retrieved.leftovers);
                let published = match store.publish(retrieved.staging, &name) {
                    Ok(()) => Ok(()),
                    Err((failure, staging)) => {
                        self.report_leftovers(discard(staging).as_slice());
                        Err(failure)
                    }
                };
                (retrieved.manifest, credential_free(&source), published)
            }
        };
        published.map_err(String::from)?;
        self.say(&format!("Installed marketplace {name} from {recorded}."));
        self.report_added(store, &name, &manifest, cloned);
        Ok(Added { name, recorded })
    }

    fn report_leftovers(&mut self, leftovers: &[String]) {
        for leftover in leftovers {
            self.warn(&format!("warning: {leftover}"));
        }
    }

    fn report_added(&mut self, store: &Store, name: &str, manifest: &Manifest, cloned: bool) {
        for plugin in manifest
            .plugins
            .iter()
            .filter(|plugin| plugin.is_withheld())
        {
            self.say(&format!(
                "Plugin {} is withheld: it declares access this tx cannot approve yet. Remove the marketplace with `tx marketplace remove {name}`.",
                plugin.name
            ));
        }
        if let Compatibility::Refused(diagnostic) = compatibility::check(
            name,
            manifest,
            cloned,
            &self.version,
            self.environment.get(OVERRIDE),
        ) {
            self.warn(&format!(
                "warning: its plugins will be refused: {diagnostic}"
            ));
        }
        let conflicts = self
            .catalog(store)
            .as_ref()
            .map_or_default(Catalog::conflicts);
        for conflict in conflicts {
            if conflict.hidden == name || conflict.owner == name {
                self.say(&format!(
                    "Plugin {} of marketplace {} is hidden by marketplace {}'s.",
                    conflict.plugin, conflict.hidden, conflict.owner
                ));
            }
        }
    }

    fn command_add(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let mut source = None;
        let mut name = None;
        let mut full = false;
        let mut remaining = arguments.iter();
        while let Some(argument) = remaining.next() {
            match argument.as_str() {
                "--full" => full = true,
                "--name" => match remaining.next() {
                    Some(value) => name = Some(value.as_str()),
                    None => return self.usage(),
                },
                option if option.starts_with("--") => return self.usage(),
                value if source.is_none() => source = Some(value),
                _ => return self.usage(),
            }
        }
        let Some(source) = source else {
            return self.usage();
        };
        match self.add(store, source, name, full) {
            Ok(added) => {
                if let Err(message) = configured::record(
                    &store.document(),
                    &self.directory,
                    &added.recorded,
                    &added.name,
                ) {
                    self.warn(&format!(
                        "warning: marketplace {} is installed, but the configured list was not updated: {message}",
                        added.name
                    ));
                }
                0
            }
            Err(message) => self.fail(&message),
        }
    }

    fn command_list(&mut self, store: &Store) -> u8 {
        let catalog = match self.catalog(store) {
            Ok(catalog) => catalog,
            Err(message) => return self.fail(&message),
        };
        if catalog.marketplaces.is_empty() {
            self.say("No marketplaces are installed.");
            return 0;
        }
        let claims = catalog.claims();
        for (index, marketplace) in catalog.marketplaces.iter().enumerate() {
            self.say(&format!(
                "{} {}",
                marketplace.name,
                marketplace.source_or_placeholder()
            ));
            let (manifest, compatibility) = match &marketplace.state {
                State::Ready {
                    manifest,
                    compatibility,
                } => (manifest, compatibility),
                State::Broken(problem) => {
                    self.say(&format!("  broken: {problem}"));
                    continue;
                }
            };
            match compatibility {
                Compatibility::Compatible => {}
                Compatibility::Refused(diagnostic) => self.say(&format!("  refused: {diagnostic}")),
                Compatibility::Overridden(warning) => self.say(&format!("  {warning}")),
            }
            for plugin in &manifest.plugins {
                let description = plugin
                    .description
                    .as_ref()
                    .map_or(String::new(), |description| format!(" - {description}"));
                let owner = marketplace
                    .owning_manifest()
                    .and_then(|_| catalog.owner(&plugin.name));
                let status = match owner {
                    Some((owner, _)) if owner.name != marketplace.name => {
                        format!(" (hidden by marketplace {}'s)", owner.name)
                    }
                    _ if plugin.is_withheld() => {
                        " (withheld: it declares access this tx cannot approve yet)".to_owned()
                    }
                    _ => String::new(),
                };
                let home = home_status(&catalog, &claims, index, &plugin.name);
                self.say(&format!("  {}{description}{status}{home}", plugin.name));
            }
        }
        0
    }

    fn command_remove(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let [name] = arguments else {
            return self.usage();
        };
        if let Err(message) = store.remove(name) {
            return self.fail(&message);
        }
        self.say(&format!("Removed marketplace {name}."));
        if let Err(message) = configured::forget(&store.document(), &self.directory, name) {
            self.warn(&format!(
                "warning: marketplace {name} is removed, but the configured list was not updated: {message}"
            ));
        }
        0
    }

    fn command_install(&mut self, store: &Store, arguments: &[String]) -> u8 {
        if !arguments.is_empty() {
            return self.usage();
        }
        let entries = match configured::read(&store.document()) {
            Ok(entries) => entries,
            Err(message) => return self.fail(&message),
        };
        let mut resolved: Vec<(String, configured::Entry)> = Vec::new();
        for entry in entries {
            let name = match entry.resolve_name(&self.directory) {
                Ok(name) => name,
                Err(message) => {
                    return self.fail(&format!(
                        "cannot install the configured marketplaces: {message}"
                    ));
                }
            };
            if resolved.iter().any(|(existing, _)| existing == &name) {
                return self.fail(&format!(
                    "cannot install the configured marketplaces: more than one entry resolves to the name {name}"
                ));
            }
            resolved.push((name, entry));
        }
        let mut failed = false;
        for (name, entry) in resolved {
            if store.contains(&name) {
                self.say(&format!("Marketplace {name} is already installed."));
                continue;
            }
            if let Err(message) = self.add(store, &entry.source, Some(&name), false) {
                failed = true;
                self.warn(&format!("cannot install marketplace {name}: {message}"));
            }
        }
        u8::from(failed)
    }

    fn command_export(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let full = arguments.iter().any(|argument| argument == "--full");
        let positional: Vec<_> = arguments
            .iter()
            .filter(|argument| *argument != "--full")
            .cloned()
            .collect();
        let Some((destination, names)) = positional.split_first() else {
            return self.usage();
        };
        if positional.iter().any(|argument| argument.starts_with("--")) {
            return self.usage();
        }
        let destination = self.directory.join(destination);
        let catalog = match self.catalog(store) {
            Ok(catalog) => catalog,
            Err(message) => return self.fail(&message),
        };
        let request = Request {
            store,
            git: self.git,
            environment: &self.environment,
            directory: &self.directory,
            destination: &destination,
            names,
            full,
        };
        let plan = match export::plan(&catalog, &request) {
            Ok(plan) => plan,
            Err(message) => return self.fail(&message),
        };
        self.warn(&format!(
            "everything exported to {} will be readable by anyone who can reach the deployment",
            destination.display()
        ));
        for warning in &plan.warnings {
            self.warn(&format!("warning: {warning}"));
        }
        match plan.write() {
            Ok(names) => {
                self.say(&format!(
                    "Exported {} to {}.",
                    if names.is_empty() {
                        "no marketplaces".to_owned()
                    } else {
                        names.join(", ")
                    },
                    destination.display()
                ));
                0
            }
            Err(message) => self.fail(&message),
        }
    }

    fn usage(&mut self) -> u8 {
        let _ = writeln!(self.err, "{USAGE}");
        1
    }
}

fn home_status(catalog: &Catalog, claims: &Claims<'_>, index: usize, plugin: &str) -> String {
    let is = |found: &Found<'_>| found.marketplace == index && found.plugin.name == plugin;
    if claims.home.as_ref().is_some_and(is) {
        return String::from(" (has the home screen)");
    }
    if !claims.lost.iter().any(is) {
        return String::new();
    }
    match claims.home.and_then(|home| {
        let winner = catalog.marketplaces.get(home.marketplace)?;
        Some((winner, home.plugin))
    }) {
        Some((winner, home)) => format!(
            " (its home screen claim lost to marketplace {}'s {})",
            winner.name, home.name
        ),
        None => String::from(" (its home screen claim has no effect: it does not own its name)"),
    }
}

fn texts(arguments: &[OsString]) -> Option<Vec<String>> {
    arguments
        .iter()
        .map(|argument| argument.to_str().map(str::to_owned))
        .collect()
}

pub fn run(arguments: &[OsString], context: &mut Context<'_>) -> u8 {
    let Some(arguments) = texts(arguments) else {
        return context.fail("arguments must be valid UTF-8");
    };
    let Some((command, rest)) = arguments.split_first() else {
        return context.usage();
    };
    if matches!(command.as_str(), "--help" | "-h" | "help") && rest.is_empty() {
        context.say(USAGE);
        return 0;
    }
    let store = match Store::locate(&context.environment) {
        Ok(store) => store,
        Err(message) => return context.fail(&message),
    };
    match command.as_str() {
        "add" => context.command_add(&store, rest),
        "list" if rest.is_empty() => context.command_list(&store),
        "remove" => context.command_remove(&store, rest),
        "install" => context.command_install(&store, rest),
        "export" => context.command_export(&store, rest),
        _ => context.usage(),
    }
}
