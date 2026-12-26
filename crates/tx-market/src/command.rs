mod pin;

use std::{
    ffi::OsString,
    fs,
    io::{BufRead, ErrorKind, Write},
    path::PathBuf,
};

use crate::{
    approval::{self, Record, Request as Asking, Standing},
    catalog::{Catalog, Marketplace, State},
    claim::Entry,
    compatibility::{self, Compatibility, OVERRIDE},
    configured,
    export::{self, Request},
    git::{self, Environment, Git},
    launch::{Claims, Found},
    manifest::Manifest,
    name::{derive_git_name, derive_local_name, is_name},
    provided::{Graph, dependents},
    retrieve::Retrieval,
    source::{Source, classify_requested, credential_free},
    storage,
    store::{Store, discard},
};

pub const USAGE: &str = "usage: tx marketplace <command>

commands:
  add <source>[@<ref>] [--name <name>] [--full] [--approve]
                                          install a marketplace from a Git source or a local directory
  list                                    list installed marketplaces and their plugins
  remove <name>                           remove an installed marketplace
  pin <name> <ref>                        update a marketplace to a tag, branch or commit from now on
  unpin <name>                            update a marketplace to its remote's default branch again
  install [--approve]                     install every configured marketplace that is not installed
  approve <name> [--approve]              approve what a marketplace's plugins declare
  export <directory> [<name>...] [--full] write installed marketplaces for a web deployment

--approve approves what the marketplace's plugins declare without asking; off a terminal nothing
is approved without it.";

pub const LIVE: &str = "live";
pub const UNLABELLED: &str = "<unknown>";
pub const UNDECLARED: &str = "<none>";

pub struct Context<'a> {
    pub directory: PathBuf,
    pub environment: Environment,
    pub version: String,
    pub git: &'a dyn Git,
    pub terminal: bool,
    pub input: &'a mut dyn BufRead,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Consent {
    Given,
    Ask,
}

struct Added {
    name: String,
    recorded: String,
}

fn unread(message: &str) -> String {
    format!("{message}; nothing was approved, and the record was left as it is")
}

enum Approval {
    Nothing,
    Approved(Asking),
    Declined(Asking),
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
        consent: Consent,
    ) -> Result<Added, String> {
        let (classified, reference) = classify_requested(source, &self.directory)?;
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
        store.forget_approvals(&name)?;
        let cloned = matches!(classified, Source::Git(_));
        let mut selected = None;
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
                    reference: reference.as_deref(),
                    running: &self.version,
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
                selected = retrieved.selected;
                let recorded = match &reference {
                    Some(reference) => format!("{}@{reference}", credential_free(&source)),
                    None => credential_free(&source),
                };
                (retrieved.manifest, recorded, published)
            }
        };
        published.map_err(String::from)?;
        let catalog = Catalog::read(store, &self.environment, &self.version)?;
        let approval = self.ask(store, &catalog, &name, consent)?;
        self.say(&format!("Installed marketplace {name} from {recorded}."));
        if let Some(selected) = selected {
            self.say(&selected);
        }
        self.report_approval(&name, &approval);
        self.report_added(store, &catalog, &name, &manifest, cloned);
        Ok(Added { name, recorded })
    }

    fn confirm(&mut self) -> bool {
        let _ = write!(self.out, "Approve? [y/N] ");
        let _ = self.out.flush();
        let mut answer = String::new();
        drop(self.input.read_line(&mut answer));
        matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    }

    fn request(store: &Store, catalog: &Catalog, name: &str) -> Result<Asking, String> {
        store.approved(name).map_err(|message| unread(&message))?;
        let offerings = catalog.offerings();
        let records = |marketplace: &str| store.approved(marketplace);
        Ok(Graph::new(&offerings, &records).request(name))
    }

    fn ask(
        &mut self,
        store: &Store,
        catalog: &Catalog,
        name: &str,
        consent: Consent,
    ) -> Result<Approval, String> {
        let request = Self::request(store, catalog, name)?;
        if request.is_empty() {
            return Ok(Approval::Nothing);
        }
        for line in request.text() {
            self.say(&line);
        }
        let approved = match consent {
            Consent::Given => true,
            Consent::Ask => self.terminal && self.confirm(),
        };
        if !approved {
            return Ok(Approval::Declined(request));
        }
        let read = |marketplace: &str| store.approved(marketplace);
        let mut write = |marketplace: &str, record: &Record| store.approve(marketplace, record);
        match request.apply(&read, &mut write) {
            Ok(()) => Ok(Approval::Approved(request)),
            Err(message) => {
                self.warn(&message);
                Ok(Approval::Declined(request))
            }
        }
    }

    fn report_approval(&mut self, name: &str, approval: &Approval) {
        match approval {
            Approval::Nothing => {}
            Approval::Approved(request) => self.say(&format!("Approved {}.", request.names())),
            Approval::Declined(request) => self.withheld(name, request),
        }
    }

    fn withheld(&mut self, name: &str, request: &Asking) {
        self.say(&format!(
            "Withheld until approved: {}. Approve with `{}`, or remove the marketplace with `tx marketplace remove {name}`.",
            request.names(),
            approval::approve_with(name)
        ));
    }

    fn report_leftovers(&mut self, leftovers: &[String]) {
        for leftover in leftovers {
            self.warn(&format!("warning: {leftover}"));
        }
    }

    fn report_added(
        &mut self,
        store: &Store,
        catalog: &Catalog,
        name: &str,
        manifest: &Manifest,
        cloned: bool,
    ) {
        let offerings = catalog.offerings();
        let records = |marketplace: &str| store.approved(marketplace);
        let graph = Graph::new(&offerings, &records);
        for (plugin, problem) in graph.blocked(name) {
            self.say(&format!("Plugin {plugin} cannot run yet: {problem}."));
        }
        for (plugin, problem) in graph.web_blocked(name) {
            self.say(&format!(
                "The browser module of plugin {plugin} cannot be served yet: {problem}."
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
        let mut consent = Consent::Ask;
        let mut remaining = arguments.iter();
        while let Some(argument) = remaining.next() {
            match argument.as_str() {
                "--full" => full = true,
                "--approve" => consent = Consent::Given,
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
        match self.add(store, source, name, full, consent) {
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
        let offerings = catalog.offerings();
        let records = |marketplace: &str| Ok(store.approved(marketplace).unwrap_or_default());
        let graph = Graph::new(&offerings, &records);
        for (index, marketplace) in catalog.marketplaces.iter().enumerate() {
            let declared = marketplace
                .manifest()
                .and_then(|manifest| manifest.version.as_ref())
                .map_or_else(|| UNDECLARED.to_owned(), ToString::to_string);
            self.say(&format!(
                "{} {} {} {declared}",
                marketplace.name,
                self.label(marketplace),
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
            if let Err(message) = store.approved(&marketplace.name) {
                self.say(&format!("  approvals unreadable: {message}"));
            }
            for plugin in &manifest.plugins {
                let description = plugin
                    .description
                    .as_ref()
                    .map_or(String::new(), |description| format!(" - {description}"));
                let status = match catalog.hidden(marketplace, &plugin.name) {
                    Some(owner) => format!(" (hidden by marketplace {owner}'s)"),
                    None => plugin_status(
                        &graph,
                        Found {
                            marketplace: index,
                            plugin,
                        },
                        &marketplace.name,
                    ),
                };
                let home = home_status(&catalog, &claims, index, &plugin.name);
                self.say(&format!("  {}{description}{status}{home}", plugin.name));
            }
        }
        0
    }

    fn label(&self, marketplace: &Marketplace) -> String {
        if marketplace.cloned {
            return git::run(
                self.git,
                &marketplace.path,
                &git::args(&["describe", "--tags", "--always", "HEAD"]),
                &self.environment,
            )
            .map_or_else(|_| UNLABELLED.to_owned(), |label| label.trim().to_owned());
        }
        if fs::read_link(&marketplace.path).is_ok() {
            LIVE.to_owned()
        } else {
            UNLABELLED.to_owned()
        }
    }

    fn command_remove(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let [name] = arguments else {
            return self.usage();
        };
        if !is_name(name) {
            return self.fail(&format!("marketplace {name} is not installed"));
        }
        let path = store.path(name);
        let found = match Entry::look(path.clone()) {
            Ok(found) => found,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return self.fail(&format!("marketplace {name} is not installed"));
            }
            Err(error) => {
                return self.fail(&format!(
                    "cannot read {}: {error}; marketplace {name} was not removed",
                    path.display()
                ));
            }
        };
        let _claim = match found.secure() {
            Ok(claim) => claim,
            Err(refused) => {
                return self.fail(&format!("marketplace {name} was not removed: {refused}"));
            }
        };
        let aside = match storage::set_aside(store, name) {
            Ok(aside) => aside,
            Err(message) => {
                return self.fail(&format!("{message}; marketplace {name} was not removed"));
            }
        };
        if let Err(message) = store.forget_approvals(name) {
            return self.fail(&format!(
                "{message}; marketplace {name} was not removed{}",
                storage::undo(aside)
            ));
        }
        let dependents = Catalog::read(store, &self.environment, &self.version)
            .ok()
            .and_then(|catalog| {
                let index = catalog
                    .marketplaces
                    .iter()
                    .position(|marketplace| marketplace.name == *name);
                index.map(|index| dependents(&catalog.offerings(), index))
            })
            .unwrap_or_default();
        if let Err(message) = store.remove(name) {
            return self.fail(&format!("{message}{}", storage::undo(aside)));
        }
        self.say(&format!("Removed marketplace {name}."));
        for left in storage::finish(store, aside) {
            self.warn(&format!("warning: {left}"));
        }
        for dependent in dependents {
            let (subject, held) = if dependent.web {
                ("The browser module of plugin", "be served")
            } else {
                ("Plugin", "run")
            };
            self.say(&format!(
                "{subject} {} of marketplace {} uses {}, which marketplace {name} provided; it cannot {held} until another marketplace provides it.",
                dependent.plugin, dependent.marketplace, dependent.uses
            ));
        }
        if let Err(message) = configured::forget(&store.document(), &self.directory, name) {
            self.warn(&format!(
                "warning: marketplace {name} is removed, but the configured list was not updated: {message}"
            ));
        }
        0
    }

    fn command_install(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let consent = match arguments {
            [] => Consent::Ask,
            [flag] if flag == "--approve" => Consent::Given,
            _ => return self.usage(),
        };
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
            if let Err(message) = self.add(store, &entry.source, Some(&name), false, consent) {
                failed = true;
                self.warn(&format!("cannot install marketplace {name}: {message}"));
            }
        }
        u8::from(failed)
    }

    fn command_approve(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let (name, consent) = match arguments {
            [name] if !name.starts_with("--") => (name, Consent::Ask),
            [name, flag] | [flag, name] if flag == "--approve" && !name.starts_with("--") => {
                (name, Consent::Given)
            }
            _ => return self.usage(),
        };
        let catalog = match self.catalog(store) {
            Ok(catalog) => catalog,
            Err(message) => return self.fail(&message),
        };
        let Some(marketplace) = catalog.get(name) else {
            return self.fail(&format!("marketplace {name} is not installed"));
        };
        if let State::Broken(problem) = &marketplace.state {
            return self.fail(&format!("marketplace {name} is broken: {problem}"));
        }
        if consent == Consent::Ask && !self.terminal {
            let request = match Self::request(store, &catalog, name) {
                Ok(request) => request,
                Err(message) => return self.fail(&message),
            };
            if !request.is_empty() {
                return self.fail(&format!(
                    "{} needs --approve when it is not run on a terminal",
                    approval::approve_with(name)
                ));
            }
        }
        let approval = match self.ask(store, &catalog, name, consent) {
            Ok(approval) => approval,
            Err(message) => return self.fail(&message),
        };
        match approval {
            Approval::Nothing => {
                self.say(&format!(
                    "Marketplace {name} declares nothing beyond what is approved."
                ));
                0
            }
            Approval::Approved(request) => {
                self.say(&format!("Approved {}.", request.names()));
                0
            }
            Approval::Declined(_) => self.fail("nothing was approved"),
        }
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

fn plugin_status<'a>(graph: &Graph<'_, 'a>, found: Found<'a>, marketplace: &str) -> String {
    let approve = approval::approve_with(marketplace);
    match graph.standing(found) {
        Standing::Withheld => return format!(" (withheld until approved: {approve})"),
        Standing::Blocked(problem) => return format!(" (cannot run: {problem})"),
        Standing::Granted => {}
    }
    match graph.web_standing(found) {
        Standing::Withheld => {
            format!(" (its browser module is withheld until approved: {approve})")
        }
        Standing::Blocked(problem) => {
            format!(" (its browser module cannot be served: {problem})")
        }
        Standing::Granted => String::new(),
    }
}

fn home_status(catalog: &Catalog, claims: &Claims<'_>, index: usize, plugin: &str) -> String {
    let is = |found: &Found<'_>| found.marketplace == index && found.plugin.name == plugin;
    if claims.home.as_ref().is_some_and(is) {
        return String::from(" (has the home screen)");
    }
    if claims.screenless.iter().any(is) {
        return String::from(" (its home screen claim has no effect: it declares no entry)");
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
        "pin" => context.command_pin(&store, rest),
        "unpin" => context.command_unpin(&store, rest),
        "install" => context.command_install(&store, rest),
        "approve" => context.command_approve(&store, rest),
        "export" => context.command_export(&store, rest),
        _ => context.usage(),
    }
}
