use tx_market::{
    Version, approval,
    catalog::Catalog,
    checkout::{Checkout, Kind as Resolution, is_repository},
    claim::{Claim, Refused},
    compatibility::{OVERRIDE, unsatisfied},
    git::{Environment, Git},
    manifest::{Manifest, ManifestError},
    provided::Graph,
    retrieve::Target,
    select::{Selection, compatible, describe, select},
    store::{Installed, Kind, Store},
};

use crate::{Item, Outcome, Report};

const LIVE: &str = "live";
const UNSUITABLE: &str = "it is neither a Git checkout nor a reference to a directory";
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

    fn joined(told: &[Self]) -> Option<Self> {
        let join = |part: fn(&Self) -> &str| told.iter().map(part).collect::<Vec<_>>().join("; ");
        (!told.is_empty()).then(|| Self {
            terminal: join(|told| &told.terminal),
            plugin: join(|told| &told.plugin),
        })
    }
}

impl From<String> for Told {
    fn from(message: String) -> Self {
        Self::hiding(message, "Git could not work on its checkout")
    }
}

impl From<Refused> for Told {
    fn from(refused: Refused) -> Self {
        Self::both(refused.to_string())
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
    claim: Claim,
}

impl Named {
    pub fn find(environment: &Environment, name: &str) -> Result<Self, Told> {
        let (store, installed) = installed(environment)
            .map_err(|message| Told::hiding(message, "the marketplaces cannot be read"))?;
        let installed = installed
            .into_iter()
            .find(|marketplace| marketplace.name == name)
            .ok_or_else(|| Told::both("no marketplace of that name is installed".to_owned()))?;
        if matches!(installed.kind, Kind::Reference(_)) {
            return Err(Told::both(
                "it is a live reference, which is never fetched or moved".to_owned(),
            ));
        }
        if !is_clone(&installed) {
            return Err(Told::both(UNSUITABLE.to_owned()));
        }
        Ok(Self {
            claim: Claim::of(&installed.path)?,
            store,
            installed,
        })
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
    claim.check()?;
    let planned = marketplace.plan(&marketplace.checkout(), true);
    marketplace.apply(&claim, planned.map(drop), begin)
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
) -> Result<Vec<Box<dyn Item + 'a>>, String> {
    let (store, installed) = installed(environment)?;
    let claimed: Vec<_> = installed
        .into_iter()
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

    fn pinned(&self, checkout: &Checkout<'_>, head: String, pin: &str) -> Result<Planned, Told> {
        let resolved = checkout.resolve(pin).ok_or_else(|| Told::both(format!(
            "its pin {pin} names no tag, branch or commit its remote publishes; pin another ref with `tx marketplace pin {} <ref>`",
            self.name()
        )))?;
        let mut detail = vec![Told::both(format!("pinned to {pin}"))];
        if resolved.kind == Resolution::Tag
            && let Some(tag) = higher_tag(&checkout.tags()?, &resolved.name)
        {
            detail.push(Told::both(format!("{tag} is published")));
        }
        if let Ok(manifest) = checkout.manifest_at(&resolved.commit)
            && let Some(range) = unsatisfied(&manifest, self.running)
        {
            detail.push(Told::both(format!(
                "{pin} requires tx {range}, but this is tx {}",
                self.running
            )));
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
        let holding = |tip: &str, range: &str| {
            let installed = describe(checkout, &head, checkout.manifest_at(&head).ok().as_ref());
            Told::both(format!("held at {installed}: {tip} requires tx {range}"))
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
                tip,
                range,
            } => {
                if commit == head {
                    (Plan::Held, vec![holding(&tip, &range)])
                } else if checkout.is_ancestor(&head, &commit)
                    || !compatible(checkout, &head, self.running)
                {
                    (
                        Plan::Move {
                            target: commit,
                            backward: true,
                        },
                        vec![Told::both(format!(
                            "{tip} requires tx {range}; {version} is the newest version supporting tx {}",
                            self.running
                        ))],
                    )
                } else {
                    (Plan::Held, vec![holding(&tip, &range)])
                }
            }
            Selection::Nothing { tip, range, reason } => {
                let reason = reason.map(|reason| {
                    let unusable = "a version it names for this tx cannot be used";
                    Told::hiding(reason, unusable)
                });
                if !compatible(checkout, &head, self.running) {
                    let name = self.name();
                    let failed = |reason: Option<String>| {
                        let reason = reason.map_or(String::new(), |reason| format!("; {reason}"));
                        format!(
                            "no version of it supports tx {}: {tip} requires tx {range}{reason}; install a newer tx, pin a version with `tx marketplace pin {name} <ref>`, or set {OVERRIDE}=1 to load it anyway",
                            self.running
                        )
                    };
                    let (terminal, plugin) = reason
                        .map(|reason| (reason.terminal, reason.plugin))
                        .unzip();
                    return Err(Told {
                        terminal: failed(terminal),
                        plugin: failed(plugin),
                    });
                }
                let mut detail = vec![holding(&tip, &range)];
                detail.extend(reason);
                (Plan::Held, detail)
            }
        };
        Ok(Planned { head, plan, detail })
    }

    fn placed(&self, text: impl Fn(&str) -> String) -> Told {
        Told {
            terminal: text(&self.installed.path.display().to_string()),
            plugin: text("its directory"),
        }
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
            return Err(Told::both(format!(
                "blocked: its remote's default branch was rewritten, so the installed {} is not an ancestor of {}; remove the marketplace and add it again, or pin a ref with `tx marketplace pin {name} <ref>`",
                checkout.label(head)?,
                checkout.label(target)?
            )));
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
            let label = checkout.label(target)?;
            let them = if in_the_way.len() == 1 { "it" } else { "them" };
            let in_the_way = in_the_way.join(", ");
            return Err(self.placed(|place| {
                format!(
                    "blocked: the untracked {in_the_way} in the way of {label}; move or remove {them} in {place}"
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
        let Some(outcome) = outcome.transpose() else {
            return Err(Told::both("what asked for the update has ended".to_owned()));
        };
        drop(self.checkout().expire());
        outcome
    }

    fn move_on(&self, claim: &Claim, begin: &dyn Fn() -> bool) -> Result<Option<Updated>, Told> {
        let checkout = self.checkout();
        let Planned {
            head,
            plan,
            mut detail,
        } = self.plan(&checkout, false)?;
        let (target, backward) = match plan {
            Plan::Current | Plan::Held => {
                return Ok(Some(Updated {
                    commit: head,
                    moved_to: None,
                    detail: Told::joined(&detail),
                }));
            }
            Plan::Move { target, backward } => (target, backward),
        };
        self.blocked(&checkout, &head, &target, backward)?;
        let label = checkout.label(&target)?;
        let validated = Target::validate(&checkout, &target).map_err(|error| {
            let failed = format!("{label} failed validation: ");
            let plugin = match &error {
                ManifestError::Unread { problem, .. } => format!("{problem}; {ELSEWHERE}"),
                _ => error.to_string(),
            };
            Told {
                terminal: format!("{failed}{error}"),
                plugin: failed + &plugin,
            }
        })?;
        validated
            .bring(self.git, &self.store, &self.installed.path)
            .map_err(|message| {
                let failed = format!("cannot retrieve the files of {label}");
                Told::hiding(format!("{failed}: {message}"), &failed)
            })?;
        detail.extend(self.withheld(&validated.manifest));
        if !begin() {
            return Ok(None);
        }
        checkout.hold(&head)?;
        checkout.carry_to(&target, claim.lock())?;
        Ok(Some(Updated {
            commit: target,
            moved_to: Some(label),
            detail: Told::joined(&detail),
        }))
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
