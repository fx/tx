use tx_market::{
    Version, approval,
    catalog::Catalog,
    checkout::{Checkout, Kind as Resolution, is_repository},
    compatibility::{OVERRIDE, unsatisfied},
    git::{Environment, Git},
    manifest::Manifest,
    provided::Graph,
    retrieve::materialize,
    select::{Selection, compatible, describe, select},
    store::{Installed, Kind, Store},
};

use crate::{Item, Outcome, Report};

const LIVE: &str = "live";

enum Plan {
    Current,
    Held,
    Move { target: String, backward: bool },
}

struct Planned {
    head: String,
    plan: Plan,
    detail: Vec<String>,
}

struct Marketplace<'a> {
    git: &'a dyn Git,
    environment: &'a Environment,
    running: &'a str,
    store: Store,
    installed: Installed,
    report: Report,
}

pub fn gather<'a>(
    git: &'a dyn Git,
    environment: &'a Environment,
    running: &'a str,
) -> Result<Vec<Box<dyn Item + 'a>>, String> {
    let store = Store::locate(environment)?;
    let installed = store
        .installed()
        .map_err(|error| format!("cannot read {}: {error}", store.marketplaces().display()))?;
    Ok(installed
        .into_iter()
        .map(|installed| {
            let mut marketplace = Marketplace {
                git,
                environment,
                running,
                store: store.clone(),
                report: Report::failed(&installed.name, String::new()),
                installed,
            };
            marketplace.report = marketplace.gather();
            Box::new(marketplace) as Box<dyn Item + 'a>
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

    fn gather(&self) -> Report {
        let name = self.name();
        match &self.installed.kind {
            Kind::Reference(_) => Report {
                name: name.to_owned(),
                current: LIVE.to_owned(),
                available: None,
                detail: None,
                failure: None,
            },
            Kind::Checkout if is_repository(&self.installed.path) => match self.reported() {
                Ok(report) => report,
                Err(message) => Report::failed(name, message),
            },
            Kind::Checkout | Kind::Unrecognised => Report::failed(
                name,
                "it is neither a Git checkout nor a reference to a directory".to_owned(),
            ),
        }
    }

    fn reported(&self) -> Result<Report, String> {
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
            detail: (!planned.detail.is_empty()).then(|| planned.detail.join("; ")),
            failure: None,
        })
    }

    fn withheld(&self, manifest: &Manifest) -> Option<String> {
        let name = self.name();
        if let Err(message) = self.store.approved(name) {
            return Some(format!("its approvals cannot be read: {message}"));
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
            format!(
                "withheld until approved: {}; approve with `{}`",
                request.names(),
                approval::approve_with(name)
            )
        })
    }

    fn plan(&self, checkout: &Checkout<'_>, fetch: bool) -> Result<Planned, String> {
        let head = checkout.head()?;
        let pin = checkout.pin()?;
        if fetch {
            checkout
                .fetch()
                .map_err(|message| format!("cannot fetch its remote: {message}"))?;
        }
        match pin {
            Some(pin) => self.pinned(checkout, head, &pin),
            None => self.unpinned(checkout, head),
        }
    }

    fn pinned(&self, checkout: &Checkout<'_>, head: String, pin: &str) -> Result<Planned, String> {
        let resolved = checkout.resolve(pin).ok_or(format!(
            "its pin {pin} names no tag, branch or commit its remote publishes; pin another ref with `tx marketplace pin {} <ref>`",
            self.name()
        ))?;
        let mut detail = vec![format!("pinned to {pin}")];
        if resolved.kind == Resolution::Tag
            && let Some(tag) = higher_tag(&checkout.tags()?, &resolved.name)
        {
            detail.push(format!("{tag} is published"));
        }
        if let Ok(manifest) = checkout.manifest_at(&resolved.commit)
            && let Some(range) = unsatisfied(&manifest, self.running)
        {
            detail.push(format!(
                "{pin} requires tx {range}, but this is tx {}",
                self.running
            ));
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

    fn unpinned(&self, checkout: &Checkout<'_>, head: String) -> Result<Planned, String> {
        let tip = checkout
            .tip()
            .ok_or("its remote's default branch has not been fetched".to_owned())?;
        let holding = |tip: &str, range: &str| {
            let installed = describe(checkout, &head, checkout.manifest_at(&head).ok().as_ref());
            format!("held at {installed}: {tip} requires tx {range}")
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
                        vec![format!(
                            "{tip} requires tx {range}; {version} is the newest version supporting tx {}",
                            self.running
                        )],
                    )
                } else {
                    (Plan::Held, vec![holding(&tip, &range)])
                }
            }
            Selection::Nothing { tip, range, reason } => {
                if !compatible(checkout, &head, self.running) {
                    let name = self.name();
                    let reason = reason.map_or(String::new(), |reason| format!("; {reason}"));
                    return Err(format!(
                        "no version of it supports tx {}: {tip} requires tx {range}{reason}; install a newer tx, pin a version with `tx marketplace pin {name} <ref>`, or set {OVERRIDE}=1 to load it anyway",
                        self.running
                    ));
                }
                let mut detail = vec![holding(&tip, &range)];
                detail.extend(reason);
                (Plan::Held, detail)
            }
        };
        Ok(Planned { head, plan, detail })
    }

    fn blocked(
        &self,
        checkout: &Checkout<'_>,
        head: &str,
        target: &str,
        backward: bool,
    ) -> Result<(), String> {
        let name = self.name();
        if !backward && !checkout.is_ancestor(head, target) {
            return Err(format!(
                "blocked: its remote's default branch was rewritten, so the installed {} is not an ancestor of {}; remove the marketplace and add it again, or pin a ref with `tx marketplace pin {name} <ref>`",
                checkout.label(head)?,
                checkout.label(target)?
            ));
        }
        let modified = checkout.modified()?;
        if !modified.is_empty() {
            return Err(format!(
                "blocked: tracked files carry local modifications ({}); commit, stash or discard them in {}",
                modified.join(", "),
                self.installed.path.display()
            ));
        }
        let in_the_way = checkout.in_the_way(target)?;
        if !in_the_way.is_empty() {
            return Err(format!(
                "blocked: the untracked {} in the way of {}; move or remove {} in {}",
                in_the_way.join(", "),
                checkout.label(target)?,
                if in_the_way.len() == 1 { "it" } else { "them" },
                self.installed.path.display()
            ));
        }
        Ok(())
    }

    fn update(&self) -> Result<Outcome, String> {
        let checkout = self.checkout();
        let Planned { head, plan, detail } = self.plan(&checkout, false)?;
        let joined = |detail: Vec<String>| -> Vec<String> {
            if detail.is_empty() {
                detail
            } else {
                vec![detail.join("; ")]
            }
        };
        let (target, backward) = match plan {
            Plan::Current | Plan::Held => return Ok(Outcome::Nothing(joined(detail))),
            Plan::Move { target, backward } => (target, backward),
        };
        self.blocked(&checkout, &head, &target, backward)?;
        checkout.move_to(&target)?;
        match materialize(self.git, &self.installed.path, checkout.remote()) {
            Ok(manifest) => {
                let mut lines = detail;
                lines.extend(self.withheld(&manifest));
                Ok(Outcome::Applied(
                    format!("updated to {}", checkout.label(&checkout.head()?)?),
                    joined(lines),
                ))
            }
            Err(error) => {
                let restored = checkout.move_to(&head).map(|()| {
                    drop(materialize(
                        self.git,
                        &self.installed.path,
                        checkout.remote(),
                    ));
                });
                Err(match restored {
                    Ok(()) => format!(
                        "{} failed validation: {error}; restored {}",
                        checkout.label(&target)?,
                        checkout.label(&head)?
                    ),
                    Err(message) => format!(
                        "{} failed validation: {error}; restoring {head} failed too: {message}",
                        checkout.label(&target)?
                    ),
                })
            }
        }
    }
}

impl Item for Marketplace<'_> {
    fn report(&self) -> &Report {
        &self.report
    }

    fn apply(&mut self) -> Outcome {
        match &self.installed.kind {
            Kind::Checkout => self.update().unwrap_or_else(Outcome::Failed),
            Kind::Reference(_) | Kind::Unrecognised => Outcome::Nothing(vec![
                "a live reference is never fetched or moved".to_owned(),
            ]),
        }
    }
}
