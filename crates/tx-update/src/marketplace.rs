use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError, Weak},
};

use tx_market::{
    Version, approval,
    catalog::Catalog,
    checkout::{Checkout, Kind as Resolution, is_repository},
    claim::{Claim, Refused},
    compatibility::{OVERRIDE, unsatisfied},
    git::{Environment, Git},
    manifest::Manifest,
    provided::Graph,
    retrieve::Target,
    select::{Selection, compatible, describe, select},
    store::{Installed, Kind, Store},
};

use crate::{Item, Outcome, Report};

const LIVE: &str = "live";
const UNSUITABLE: &str = "it is neither a Git checkout nor a reference to a directory";
const ABSENT: &str = "no marketplace of that name is installed";
const SHORT: usize = 7;
const ELSEWHERE: &str = "`tx update` in a terminal shows why";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub terminal: String,
    pub plugin: String,
}

impl Told {
    fn both(text: String) -> Self {
        Self {
            plugin: text.clone(),
            terminal: text,
        }
    }

    fn hiding(terminal: String, plugin: &str) -> Self {
        Self {
            terminal,
            plugin: format!("{plugin}; {ELSEWHERE}"),
        }
    }

    fn each(text: impl Fn(fn(&Self) -> &str) -> String) -> Self {
        Self {
            terminal: text(|told| &told.terminal),
            plugin: text(|told| &told.plugin),
        }
    }

    fn joined(told: &[Self]) -> Option<Self> {
        (!told.is_empty())
            .then(|| Self::each(|part| told.iter().map(part).collect::<Vec<_>>().join("; ")))
    }
}

fn ended() -> Told {
    Told::both("what asked for the update has ended".to_owned())
}

impl From<String> for Told {
    fn from(message: String) -> Self {
        Self::hiding(message, "Git could not work on its checkout")
    }
}

impl From<Refused> for Told {
    fn from(refused: Refused) -> Self {
        let terminal = refused.to_string();
        let plugin = match refused {
            Refused::Replaced => ABSENT.to_owned(),
            Refused::Lock(_) => terminal.clone(),
        };
        Self { terminal, plugin }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Updated {
    pub commit: String,
    pub moved_to: Option<String>,
    pub detail: Option<Told>,
}

enum Plan {
    Current,
    Held,
    Move { target: String, backward: bool },
}

struct Planned {
    head: String,
    plan: Plan,
    detail: Vec<Told>,
}

struct Marketplace<'a> {
    git: &'a dyn Git,
    environment: &'a Environment,
    running: &'a str,
    store: Store,
    installed: Installed,
}

struct Entry<'a> {
    marketplace: Marketplace<'a>,
    claim: Option<Claim>,
    report: Report,
}

pub struct Named {
    store: Store,
    installed: Installed,
    claim: Arc<Claim>,
}

impl Named {
    pub fn find(environment: &Environment, name: &str) -> Result<Self, Told> {
        let (store, installed) = installed(environment)
            .map_err(|message| Told::hiding(message, "the marketplaces cannot be read"))?;
        let installed = installed
            .into_iter()
            .find(|marketplace| marketplace.name == name)
            .ok_or_else(|| Told::both(ABSENT.to_owned()))?;
        if matches!(installed.kind, Kind::Reference(_)) {
            return Err(Told::both(
                "it is a live reference, which is never fetched or moved".to_owned(),
            ));
        }
        if !is_clone(&installed) {
            return Err(Told::both(UNSUITABLE.to_owned()));
        }
        Ok(Self {
            claim: Arc::new(Claim::of(&installed.path)?),
            store,
            installed,
        })
    }
}

#[derive(Default)]
pub struct Shared(Mutex<BTreeMap<String, Weak<Claim>>>);

impl Shared {
    #[must_use]
    pub fn share(&self, named: Named) -> Named {
        let mut shared = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let held = shared
            .get(&named.installed.name)
            .and_then(Weak::upgrade)
            .filter(|held| held.same(&named.claim));
        let claim = held.unwrap_or_else(|| Arc::clone(&named.claim));
        shared.insert(named.installed.name.clone(), Arc::downgrade(&claim));
        Named { claim, ..named }
    }
}

pub fn update_one(
    git: &dyn Git,
    environment: &Environment,
    running: &str,
    named: Named,
    begin: &dyn Fn() -> bool,
) -> Result<Updated, Told> {
    let Named {
        store,
        installed,
        claim,
    } = named;
    let marketplace = Marketplace {
        git,
        environment,
        running,
        store,
        installed,
    };
    let own = claim.again()?;
    let planned = marketplace.plan(&marketplace.checkout(), true);
    marketplace.apply(&own, planned.map(drop), begin)
}

fn labelled(checkout: &Checkout<'_>, commit: &str) -> Result<Told, String> {
    Ok(Told {
        terminal: checkout.label(commit)?,
        plugin: commit.chars().take(SHORT).collect(),
    })
}

fn described(checkout: &Checkout<'_>, commit: &str) -> Told {
    let declaration = checkout.declaration_at(commit).ok();
    let version = declaration.and_then(|declaration| declaration.version);
    Told {
        terminal: describe(checkout, commit, version.as_ref()),
        plugin: version.map_or_else(
            || commit.chars().take(SHORT).collect(),
            |version| version.to_string(),
        ),
    }
}

fn is_clone(installed: &Installed) -> bool {
    installed.kind == Kind::Checkout && is_repository(&installed.path)
}

fn installed(environment: &Environment) -> Result<(Store, Vec<Installed>), String> {
    let store = Store::locate(environment)?;
    let installed = store
        .installed()
        .map_err(|error| format!("cannot read {}: {error}", store.marketplaces().display()))?;
    Ok((store, installed))
}

pub fn gather<'a>(
    git: &'a dyn Git,
    environment: &'a Environment,
    running: &'a str,
    names: &[String],
) -> Result<Vec<Box<dyn Item + 'a>>, String> {
    let (store, installed) = installed(environment)?;
    let claimed: Vec<_> = installed
        .into_iter()
        .filter(|installed| names.is_empty() || names.contains(&installed.name))
        .map(|installed| {
            let claim = is_clone(&installed).then(|| Claim::of(&installed.path));
            (installed, claim)
        })
        .collect();
    Ok(claimed
        .into_iter()
        .map(|(installed, claim)| {
            let marketplace = Marketplace {
                git,
                environment,
                running,
                store: store.clone(),
                installed,
            };
            let (claim, report) = marketplace.gather(claim);
            Box::new(Entry {
                marketplace,
                claim,
                report,
            }) as Box<dyn Item + 'a>
        })
        .collect())
}

fn higher_tag(tags: &[String], pin: &str) -> Option<String> {
    let parse = |text: &str| Version::parse(text.strip_prefix('v').unwrap_or(text));
    let pinned = parse(pin)?;
    tags.iter()
        .filter_map(|tag| Some((tag, parse(tag)?)))
        .filter(|(_, version)| !version.has_prerelease() && version.precedence(&pinned).is_gt())
        .max_by(|(_, left), (_, right)| left.precedence(right))
        .map(|(tag, _)| tag.clone())
}

impl Marketplace<'_> {
    fn name(&self) -> &str {
        &self.installed.name
    }

    fn checkout(&self) -> Checkout<'_> {
        Checkout::new(self.git, &self.installed.path, self.environment)
    }

    fn gather(&self, claim: Option<Result<Claim, Refused>>) -> (Option<Claim>, Report) {
        let name = self.name();
        if matches!(self.installed.kind, Kind::Reference(_)) {
            let report = Report {
                name: name.to_owned(),
                current: LIVE.to_owned(),
                available: None,
                detail: None,
                failure: None,
            };
            return (None, report);
        }
        let Some(claim) = claim else {
            return (None, Report::failed(name, UNSUITABLE.to_owned()));
        };
        match claim.and_then(|claim| claim.check().map(|()| claim)) {
            Ok(claim) => {
                let report = self.reported();
                let report = report.unwrap_or_else(|told| Report::failed(name, told.terminal));
                (Some(claim), report)
            }
            Err(refused) => (None, Report::failed(name, refused.to_string())),
        }
    }

    fn reported(&self) -> Result<Report, Told> {
        let checkout = self.checkout();
        let mut planned = self.plan(&checkout, true)?;
        let available = match &planned.plan {
            Plan::Move { target, .. } => {
                if let Ok(manifest) = checkout.manifest_at(target) {
                    planned.detail.extend(self.withheld(&manifest));
                }
                Some(checkout.label(target)?)
            }
            Plan::Current | Plan::Held => None,
        };
        Ok(Report {
            name: self.name().to_owned(),
            current: checkout.label(&planned.head)?,
            available,
            detail: Told::joined(&planned.detail).map(|told| told.terminal),
            failure: None,
        })
    }

    fn withheld(&self, manifest: &Manifest) -> Option<Told> {
        let name = self.name();
        if let Err(message) = self.store.approved(name) {
            return Some(Told::hiding(
                format!("its approvals cannot be read: {message}"),
                "the approvals cannot be read, so no plugin of it would run",
            ));
        }
        let catalog = Catalog::read(&self.store, self.environment, self.running).ok();
        let mut offerings = catalog.as_ref().map_or_else(Vec::new, Catalog::offerings);
        for offering in offerings
            .iter_mut()
            .filter(|offering| offering.name == name)
        {
            offering.manifest = Some(manifest);
            offering.refusal = None;
        }
        let records = |marketplace: &str| self.store.approved(marketplace);
        let request = Graph::new(&offerings, &records).request(name);
        (!request.is_empty()).then(|| {
            Told::both(format!(
                "withheld until approved: {}; approve with `{}`",
                request.names(),
                approval::approve_with(name)
            ))
        })
    }

    fn plan(&self, checkout: &Checkout<'_>, fetch: bool) -> Result<Planned, Told> {
        let head = checkout.head()?;
        let pin = checkout.pin()?;
        if fetch {
            checkout.fetch().map_err(|message| {
                Told::hiding(
                    format!("cannot fetch its remote: {message}"),
                    "its remote could not be read",
                )
            })?;
        }
        match pin {
            Some(pin) => self.pinned(checkout, head, &pin),
            None => self.unpinned(checkout, head),
        }
    }

    fn pinning(subject: &str, text: impl Fn(&str) -> String) -> Told {
        Told {
            terminal: text(subject),
            plugin: text("its pin"),
        }
    }

    fn pinned(&self, checkout: &Checkout<'_>, head: String, pin: &str) -> Result<Planned, Told> {
        let resolved = checkout.resolve(pin).ok_or_else(|| Self::pinning(&format!("its pin {pin}"), |subject| format!(
            "{subject} names no tag, branch or commit its remote publishes; pin another ref with `tx marketplace pin {} <ref>`",
            self.name()
        )))?;
        let mut detail = vec![Told {
            terminal: format!("pinned to {pin}"),
            plugin: "pinned".to_owned(),
        }];
        if resolved.kind == Resolution::Tag
            && let Some(tag) = higher_tag(&checkout.tags()?, &resolved.name)
        {
            detail.push(Told::both(format!("{tag} is published")));
        }
        if let Ok(manifest) = checkout.manifest_at(&resolved.commit)
            && let Some(range) = unsatisfied(&manifest, self.running)
        {
            detail.push(Self::pinning(pin, |subject| {
                format!(
                    "{subject} requires tx {range}, but this is tx {}",
                    self.running
                )
            }));
        }
        let plan = if resolved.commit == head {
            Plan::Current
        } else {
            Plan::Move {
                target: resolved.commit,
                backward: true,
            }
        };
        Ok(Planned { head, plan, detail })
    }

    fn unpinned(&self, checkout: &Checkout<'_>, head: String) -> Result<Planned, Told> {
        let unfetched = "its remote's default branch has not been fetched".to_owned();
        let tip = checkout.tip().ok_or(Told::both(unfetched))?;
        let newest = described(checkout, &tip);
        let holding = |range: &str| {
            let installed = described(checkout, &head);
            Told::each(|part| {
                format!(
                    "held at {}: {} requires tx {range}",
                    part(&installed),
                    part(&newest)
                )
            })
        };
        let (plan, detail) = match select(checkout, &tip, self.running) {
            Selection::Tip if tip == head => (Plan::Current, Vec::new()),
            Selection::Tip => (
                Plan::Move {
                    target: tip,
                    backward: false,
                },
                Vec::new(),
            ),
            Selection::History {
                commit,
                version,
                range,
                ..
            } => {
                if commit == head {
                    (Plan::Held, vec![holding(&range)])
                } else if checkout.is_ancestor(&head, &commit)
                    || !compatible(checkout, &head, self.running)
                {
                    (
                        Plan::Move {
                            target: commit,
                            backward: true,
                        },
                        vec![Told::each(|part| {
                            format!(
                                "{} requires tx {range}; {version} is the newest version supporting tx {}",
                                part(&newest),
                                self.running
                            )
                        })],
                    )
                } else {
                    (Plan::Held, vec![holding(&range)])
                }
            }
            Selection::Nothing { range, reason, .. } => {
                let reason = reason.map(|reason| {
                    let unusable = "a version it names for this tx cannot be used";
                    Told::hiding(reason, unusable)
                });
                if !compatible(checkout, &head, self.running) {
                    let name = self.name();
                    return Err(Told::each(|part| {
                        let tip = part(&newest);
                        let reason = reason
                            .as_ref()
                            .map_or(String::new(), |reason| format!("; {}", part(reason)));
                        format!(
                            "no version of it supports tx {}: {tip} requires tx {range}{reason}; install a newer tx, pin a version with `tx marketplace pin {name} <ref>`, or set {OVERRIDE}=1 to load it anyway",
                            self.running
                        )
                    }));
                }
                let mut detail = vec![holding(&range)];
                detail.extend(reason);
                (Plan::Held, detail)
            }
        };
        Ok(Planned { head, plan, detail })
    }

    fn place(&self) -> Told {
        Told {
            terminal: self.installed.path.display().to_string(),
            plugin: "its directory".to_owned(),
        }
    }

    fn placed(&self, text: impl Fn(&str) -> String) -> Told {
        let place = self.place();
        Told::each(|part| text(part(&place)))
    }

    fn blocked(
        &self,
        checkout: &Checkout<'_>,
        head: &str,
        target: &str,
        backward: bool,
    ) -> Result<(), Told> {
        let name = self.name();
        if checkout.index_is_locked() {
            return Err(self.placed(|place| {
                format!(
                    "blocked: another Git is at work in it, or was killed there; if none is running, delete .git/index.lock in {place}"
                )
            }));
        }
        if !backward && !checkout.is_ancestor(head, target) {
            let installed = labelled(checkout, head)?;
            let target = labelled(checkout, target)?;
            return Err(Told::each(|part| {
                format!(
                    "blocked: its remote's default branch was rewritten, so the installed {} is not an ancestor of {}; remove the marketplace and add it again, or pin a ref with `tx marketplace pin {name} <ref>`",
                    part(&installed),
                    part(&target)
                )
            }));
        }
        let modified = checkout.modified()?;
        if !modified.is_empty() {
            let modified = modified.join(", ");
            return Err(self.placed(|place| {
                format!(
                    "blocked: tracked files carry local modifications ({modified}); commit, stash or discard them in {place}"
                )
            }));
        }
        let in_the_way = checkout.in_the_way(target)?;
        if !in_the_way.is_empty() {
            let label = labelled(checkout, target)?;
            let place = self.place();
            let them = if in_the_way.len() == 1 { "it" } else { "them" };
            let in_the_way = in_the_way.join(", ");
            return Err(Told::each(|part| {
                format!(
                    "blocked: the untracked {in_the_way} in the way of {}; move or remove {them} in {}",
                    part(&label),
                    part(&place)
                )
            }));
        }
        Ok(())
    }

    fn apply(
        &self,
        claim: &Claim,
        gathered: Result<(), Told>,
        begin: &dyn Fn() -> bool,
    ) -> Result<Updated, Told> {
        claim.take()?;
        let outcome = gathered.and_then(|()| self.move_on(claim, begin));
        if !begin() {
            return Err(ended());
        }
        drop(self.checkout().expire());
        outcome
    }

    fn move_on(&self, claim: &Claim, begin: &dyn Fn() -> bool) -> Result<Updated, Told> {
        let checkout = self.checkout();
        let Planned {
            head,
            plan,
            mut detail,
        } = self.plan(&checkout, false)?;
        let (target, backward) = match plan {
            Plan::Current | Plan::Held => {
                return Ok(Updated {
                    commit: head,
                    moved_to: None,
                    detail: Told::joined(&detail),
                });
            }
            Plan::Move { target, backward } => (target, backward),
        };
        self.blocked(&checkout, &head, &target, backward)?;
        let label = labelled(&checkout, &target)?;
        let validated = Target::validate(&checkout, &target).map_err(|error| {
            Told::hiding(
                format!("{} failed validation: {error}", label.terminal),
                &format!("{} failed validation", label.plugin),
            )
        })?;
        validated
            .bring(self.git, &self.store, &self.installed.path)
            .map_err(|message| {
                let failed = |label: &str| format!("cannot retrieve the files of {label}");
                Told::hiding(
                    format!("{}: {message}", failed(&label.terminal)),
                    &failed(&label.plugin),
                )
            })?;
        detail.extend(self.withheld(&validated.manifest));
        if !begin() {
            return Err(ended());
        }
        checkout.hold(&head)?;
        if let Err(message) = checkout.carry_to(&target, claim.lock())
            && checkout.head().as_ref() != Ok(&target)
        {
            return Err(message.into());
        }
        Ok(Updated {
            commit: target,
            moved_to: Some(label.terminal),
            detail: Told::joined(&detail),
        })
    }
}

impl Item for Entry<'_> {
    fn report(&self) -> &Report {
        &self.report
    }

    fn apply(&mut self) -> Outcome {
        let Some(claim) = self.claim.take() else {
            return Outcome::Nothing(vec![
                "a live reference is never fetched or moved".to_owned(),
            ]);
        };
        match self.marketplace.apply(&claim, Ok(()), &|| true) {
            Err(told) => Outcome::Failed(told.terminal),
            Ok(updated) => {
                let detail = updated.detail.map(|told| told.terminal);
                let detail = detail.into_iter().collect();
                match updated.moved_to {
                    Some(label) => Outcome::Applied(format!("updated to {label}"), detail),
                    None => Outcome::Nothing(detail),
                }
            }
        }
    }

    fn finish(&mut self) {
        if let Some(claim) = self.claim.take()
            && claim.take().is_ok()
        {
            drop(self.marketplace.checkout().expire());
        }
    }
}
