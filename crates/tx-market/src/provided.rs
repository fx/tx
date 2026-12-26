use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use crate::{
    approval::{
        Approved, Asked, Reached, Record, Records, Request, Shown, Standing, Used, User,
        approve_with, beyond, canonical, covers, union, within,
    },
    launch::{self, Found, Offering, Resolution, resolve},
    manifest::{Capabilities, Plugin, Use},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsatisfied {
    Missing,
    Refused(String),
    NotProviding(String),
    Outside {
        marketplace: String,
        version: String,
    },
    Cycle(Vec<String>),
}

impl Unsatisfied {
    #[must_use]
    pub fn describe(&self, used: &Use) -> String {
        let name = &used.name;
        let range = &used.requirement.text;
        let remedy = format!("install a marketplace whose {name} provides a version in {range}");
        match self {
            Self::Missing => format!("no installed plugin is named {name}; {remedy}"),
            Self::Refused(reason) => format!("plugin {name} is refused: {reason}"),
            Self::NotProviding(marketplace) => format!(
                "plugin {name} of marketplace {marketplace} provides nothing to other plugins; {remedy}"
            ),
            Self::Outside {
                marketplace,
                version,
            } => format!(
                "plugin {name} of marketplace {marketplace} provides {version}; update marketplace {marketplace}, or {remedy}"
            ),
            Self::Cycle(path) => format!(
                "{name} is part of a cycle of plugins that use each other ({}); remove the cycle from the manifests",
                path.join(" -> ")
            ),
        }
    }
}

pub type Identity<'a> = (usize, &'a str);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Run,
    Web,
}

impl Side {
    fn uses(self, plugin: &Plugin) -> impl Iterator<Item = &Use> {
        let web: &[Use] = match self {
            Self::Run => &[],
            Self::Web => &plugin.web_uses,
        };
        plugin.uses.iter().chain(web)
    }
}

fn recorded(used: Option<&Used>, marketplace: &str) -> Option<Capabilities> {
    used.filter(|used| used.marketplace == marketplace)
        .map(|used| used.reach.clone())
}

fn together(one: Option<Capabilities>, other: Option<Capabilities>) -> Option<Capabilities> {
    one.into_iter()
        .chain(other)
        .reduce(|one, other| union(&one, &other))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need<'a> {
    pub used: &'a Use,
    pub provider: Result<Rc<Assessment<'a>>, Unsatisfied>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment<'a> {
    pub found: Found<'a>,
    pub marketplace: &'a str,
    pub declared: Capabilities,
    pub approved: Result<Option<Approved>, String>,
    pub needs: Vec<Need<'a>>,
    pub web_needs: Vec<Need<'a>>,
    pending: OnceCell<bool>,
    problem: OnceCell<Option<String>>,
    web_pending: OnceCell<bool>,
    web_problem: OnceCell<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Granted<'a> {
    pub found: Found<'a>,
    pub capabilities: Capabilities,
    pub uses: Vec<(String, Rc<Granted<'a>>)>,
}

impl<'a> Assessment<'a> {
    fn identity(&self) -> Identity<'a> {
        (self.found.marketplace, &self.found.plugin.name)
    }

    fn approval(&self) -> Option<&Approved> {
        self.approved.as_ref().ok().and_then(Option::as_ref)
    }

    fn effective(&self, overrides: &[Identity<'_>]) -> Capabilities {
        let effective = if overrides.contains(&self.identity()) {
            self.declared.clone()
        } else {
            self.approval()
                .map_or_else(Capabilities::default, |approved| {
                    within(&self.declared, &approved.capabilities)
                })
        };
        Capabilities {
            memory: None,
            response: None,
            ..effective
        }
    }

    fn followed(&self, side: Side) -> &[Need<'a>] {
        match side {
            Side::Run => &self.needs,
            Side::Web => &self.web_needs,
        }
    }

    fn web_followed(&self) -> impl Iterator<Item = (&Need<'a>, Option<&Need<'a>>)> {
        let running = self.needs.iter().map(Some).chain(std::iter::repeat(None));
        self.web_needs.iter().zip(running)
    }

    fn reach(&self, side: Side, overrides: &[Identity<'_>]) -> Capabilities {
        self.reached(side, overrides, &mut BTreeMap::new())
    }

    fn reached(
        &self,
        side: Side,
        overrides: &[Identity<'_>],
        known: &mut BTreeMap<Identity<'a>, Capabilities>,
    ) -> Capabilities {
        if let Some(reach) = known.get(&self.identity()) {
            return reach.clone();
        }
        let reach = self
            .followed(side)
            .iter()
            .filter_map(|need| need.provider.as_ref().ok())
            .fold(self.effective(overrides), |reach, provider| {
                union(&reach, &provider.reached(side, overrides, known))
            });
        known.insert(self.identity(), reach.clone());
        reach
    }

    fn widened(
        &self,
        overrides: &[Identity<'_>],
        covered: Option<&Capabilities>,
    ) -> Option<Capabilities> {
        let covered = covered?;
        let reach = self.reach(Side::Run, overrides);
        (self.involves(overrides) && !covers(covered, &reach)).then_some(reach)
    }

    fn web_widened(
        &self,
        overrides: &[Identity<'_>],
        covered: &Capabilities,
    ) -> Option<Capabilities> {
        let shown = self.shown(overrides, &mut BTreeSet::new());
        (!covers(covered, &shown)).then(|| union(covered, &shown))
    }

    fn shown(&self, overrides: &[Identity<'_>], seen: &mut BTreeSet<Identity<'a>>) -> Capabilities {
        if !seen.insert(self.identity()) {
            return Capabilities::default();
        }
        let asked = overrides.contains(&self.identity());
        if asked && self.found.plugin.web.is_some() {
            return self.reach(Side::Web, overrides);
        }
        let own = if asked {
            self.reach(Side::Run, overrides)
        } else {
            Capabilities::default()
        };
        self.web_needs
            .iter()
            .filter_map(|need| need.provider.as_ref().ok())
            .fold(own, |shown, provider| {
                union(&shown, &provider.shown(overrides, seen))
            })
    }

    fn web_reach_beyond(&self, overrides: &[Identity<'_>]) -> bool {
        !covers(
            &self.reach(Side::Run, overrides),
            &self.reach(Side::Web, overrides),
        )
    }

    fn involves(&self, overrides: &[Identity<'_>]) -> bool {
        self.touches(overrides, &mut BTreeSet::new())
    }

    fn touches(&self, overrides: &[Identity<'_>], seen: &mut BTreeSet<Identity<'a>>) -> bool {
        seen.insert(self.identity())
            && (overrides.contains(&self.identity())
                || self.needs.iter().any(|need| {
                    need.provider
                        .as_ref()
                        .is_ok_and(|provider| provider.touches(overrides, seen))
                }))
    }

    fn covered(&self, need: &Need<'_>, provider: &Self) -> bool {
        self.approval()
            .and_then(|approved| approved.uses.get(&need.used.name))
            .is_some_and(|used| {
                used.marketplace == provider.marketplace
                    && covers(&used.reach, &provider.reach(Side::Run, &[]))
            })
    }

    fn web_covered(&self, need: &Need<'_>, provider: &Self) -> bool {
        let name = &need.used.name;
        self.approval()
            .and_then(|approved| {
                together(
                    recorded(approved.uses.get(name), provider.marketplace),
                    recorded(approved.web_uses.get(name), provider.marketplace),
                )
            })
            .is_some_and(|reach| covers(&reach, &provider.reach(Side::Web, &[])))
    }

    #[must_use]
    pub fn pending(&self) -> bool {
        *self.pending.get_or_init(|| self.withheld())
    }

    fn withheld(&self) -> bool {
        let Ok(approved) = &self.approved else {
            return false;
        };
        let approved = approved.clone().unwrap_or_default();
        !beyond(&self.declared, &approved.capabilities).is_empty()
            || self.needs.iter().any(|need| {
                need.provider
                    .as_ref()
                    .is_ok_and(|provider| !self.covered(need, provider))
            })
    }

    #[must_use]
    pub fn web_pending(&self) -> bool {
        *self
            .web_pending
            .get_or_init(|| self.pending() || self.web_withheld())
    }

    fn web_withheld(&self) -> bool {
        self.approved.is_ok()
            && self.found.plugin.web.is_some()
            && self.web_needs.iter().any(|need| {
                need.provider
                    .as_ref()
                    .is_ok_and(|provider| !self.web_covered(need, provider))
            })
    }

    #[must_use]
    pub fn problem(&self) -> Option<String> {
        self.problem.get_or_init(|| self.diagnosed()).clone()
    }

    fn diagnosed(&self) -> Option<String> {
        if let Err(message) = &self.approved {
            return Some(message.clone());
        }
        self.needs.iter().find_map(|need| {
            let used = need.used;
            let asked = format!("it uses {} {}", used.name, used.requirement.text);
            match &need.provider {
                Err(unsatisfied) => Some(format!("{asked}, but {}", unsatisfied.describe(used))),
                Ok(provider) if provider.pending() => Some(format!(
                    "{asked}, but plugin {} of marketplace {} is withheld until approved; open {} to approve it",
                    used.name, provider.marketplace, used.name
                )),
                Ok(provider) => provider.problem().map(|problem| {
                    format!(
                        "{asked}, but plugin {} of marketplace {} cannot run: {problem}",
                        used.name, provider.marketplace
                    )
                }),
            }
        })
    }

    #[must_use]
    pub fn web_problem(&self) -> Option<String> {
        self.web_problem
            .get_or_init(|| self.problem().or_else(|| self.web_diagnosed()))
            .clone()
    }

    fn web_diagnosed(&self) -> Option<String> {
        self.web_needs.iter().find_map(|need| {
            let used = need.used;
            let reason = match &need.provider {
                Err(unsatisfied) => unsatisfied.describe(used),
                Ok(provider) => provider.web_obstacle()?,
            };
            Some(format!(
                "it uses {} {}, but {reason}",
                used.name, used.requirement.text
            ))
        })
    }

    fn web_obstacle(&self) -> Option<String> {
        let plugin = format!(
            "plugin {} of marketplace {}",
            self.found.plugin.name, self.marketplace
        );
        let withheld = format!(
            "is withheld until approved; approve it with `{}`",
            approve_with(self.marketplace)
        );
        if self.pending() {
            return Some(format!("{plugin} {withheld}"));
        }
        if self.web_pending() {
            return Some(format!("the browser module of {plugin} {withheld}"));
        }
        let problem = self.web_problem()?;
        Some(if self.found.plugin.web.is_some() {
            format!("the browser module of {plugin} cannot be served: {problem}")
        } else {
            format!("{plugin} cannot be used by a page: {problem}")
        })
    }

    #[must_use]
    pub fn standing(&self) -> Standing {
        if self.pending() {
            return Standing::Withheld;
        }
        self.problem().map_or(Standing::Granted, Standing::Blocked)
    }

    #[must_use]
    pub fn web_standing(&self) -> Standing {
        if self.web_pending() {
            return Standing::Withheld;
        }
        self.web_problem()
            .map_or(Standing::Granted, Standing::Blocked)
    }

    #[must_use]
    pub fn granted(&self) -> Granted<'a> {
        Rc::unwrap_or_clone(self.granting(&mut BTreeMap::new()))
    }

    fn granting(&self, known: &mut BTreeMap<Identity<'a>, Rc<Granted<'a>>>) -> Rc<Granted<'a>> {
        if let Some(granted) = known.get(&self.identity()) {
            return Rc::clone(granted);
        }
        let granted = Rc::new(Granted {
            found: self.found,
            capabilities: self.declared.clone(),
            uses: self
                .needs
                .iter()
                .filter_map(|need| {
                    let provider = need.provider.as_ref().ok()?;
                    Some((need.used.name.clone(), provider.granting(known)))
                })
                .collect(),
        });
        known.insert(self.identity(), Rc::clone(&granted));
        granted
    }
}

pub struct Graph<'o, 'a> {
    offerings: &'o [Offering<'a>],
    records: Records<'o>,
    read: RefCell<BTreeMap<usize, Result<Record, String>>>,
    assessed: RefCell<BTreeMap<Identity<'a>, Rc<Assessment<'a>>>>,
}

impl<'o, 'a> Graph<'o, 'a> {
    #[must_use]
    pub fn new(offerings: &'o [Offering<'a>], records: Records<'o>) -> Self {
        Self {
            offerings,
            records,
            read: RefCell::default(),
            assessed: RefCell::default(),
        }
    }

    fn record(&self, marketplace: usize) -> Result<Record, String> {
        if let Some(read) = self.read.borrow().get(&marketplace) {
            return read.clone();
        }
        let read = (self.records)(self.offerings[marketplace].name);
        self.read.borrow_mut().insert(marketplace, read.clone());
        read
    }

    fn provider(&self, used: &Use) -> Result<Found<'a>, Unsatisfied> {
        let found = match resolve(self.offerings, &used.name) {
            Resolution::Owned(found) => found,
            Resolution::Incompatible { reason, .. } => {
                return Err(Unsatisfied::Refused(reason.to_owned()));
            }
            Resolution::Unknown => return Err(Unsatisfied::Missing),
        };
        let marketplace = self.offerings[found.marketplace].name.to_owned();
        let Some(version) = &found.plugin.provides else {
            return Err(Unsatisfied::NotProviding(marketplace));
        };
        if !used.requirement.range.matches(version) {
            return Err(Unsatisfied::Outside {
                marketplace,
                version: version.to_string(),
            });
        }
        Ok(found)
    }

    fn search(
        &self,
        side: Side,
        at: Found<'a>,
        path: &mut Vec<Found<'a>>,
        visited: &mut Vec<Found<'a>>,
    ) -> bool {
        for used in side.uses(at.plugin) {
            let Ok(next) = self.provider(used) else {
                continue;
            };
            if Some(&next) == path.first() {
                return true;
            }
            if visited.contains(&next) {
                continue;
            }
            visited.push(next);
            path.push(next);
            if self.search(side, next, path, visited) {
                return true;
            }
            path.pop();
        }
        false
    }

    fn cycle(&self, side: Side, start: Found<'a>) -> Option<Vec<String>> {
        let mut path = vec![start];
        let mut visited = Vec::new();
        self.search(side, start, &mut path, &mut visited).then(|| {
            path.iter()
                .chain(std::iter::once(&start))
                .map(|found| found.plugin.name.clone())
                .collect()
        })
    }

    fn provided(&self, side: Side, used: &Use) -> Result<Rc<Assessment<'a>>, Unsatisfied> {
        let provider = self.provider(used)?;
        match self.cycle(side, provider) {
            Some(path) => Err(Unsatisfied::Cycle(path)),
            None => Ok(self.assess(provider)),
        }
    }

    fn needs(&self, side: Side, plugin: &'a Plugin) -> Vec<Need<'a>> {
        side.uses(plugin)
            .map(|used| Need {
                used,
                provider: self.provided(side, used),
            })
            .collect()
    }

    #[must_use]
    pub fn assess(&self, found: Found<'a>) -> Rc<Assessment<'a>> {
        let identity = (found.marketplace, found.plugin.name.as_str());
        if let Some(assessment) = self.assessed.borrow().get(&identity) {
            return Rc::clone(assessment);
        }
        let approved = self
            .record(found.marketplace)
            .map(|record| record.plugins.get(&found.plugin.name).cloned());
        let assessment = Rc::new(Assessment {
            found,
            marketplace: self.offerings[found.marketplace].name,
            declared: canonical(&found.plugin.capabilities),
            approved,
            needs: self.needs(Side::Run, found.plugin),
            web_needs: self.needs(Side::Web, found.plugin),
            pending: OnceCell::new(),
            problem: OnceCell::new(),
            web_pending: OnceCell::new(),
            web_problem: OnceCell::new(),
        });
        self.assessed
            .borrow_mut()
            .insert(identity, Rc::clone(&assessment));
        assessment
    }

    #[must_use]
    pub fn cannot_run(&self, found: Found<'a>, problem: &str) -> String {
        format!(
            "plugin {} of marketplace {} cannot run: {problem}",
            found.plugin.name, self.offerings[found.marketplace].name
        )
    }

    fn asked(assessment: &Assessment<'a>, overrides: &[Identity<'a>]) -> Asked {
        let approval = assessment.approval();
        let web = assessment.found.plugin.web.is_some();
        let shown = |need: &Need<'a>, side: Side| Shown {
            name: need.used.name.clone(),
            range: need.used.requirement.text.clone(),
            provider: match &need.provider {
                Ok(provider) => Ok(Reached {
                    marketplace: provider.marketplace.to_owned(),
                    reach: provider.reach(side, overrides),
                    new: approval.is_some()
                        && !match side {
                            Side::Run => assessment.covered(need, provider),
                            Side::Web => assessment.web_covered(need, provider),
                        },
                }),
                Err(unsatisfied) => Err(unsatisfied.describe(need.used)),
            },
        };
        let web_shown = |need: &Need<'a>, running: Option<&Need<'a>>| {
            web && running.is_none_or(|running| match &need.provider {
                Ok(provider) => provider.web_reach_beyond(overrides),
                Err(_) => running.provider.is_ok(),
            })
        };
        Asked {
            plugin: assessment.found.plugin.name.clone(),
            declared: assessment.declared.clone(),
            new: approval.map(|approved| beyond(&assessment.declared, &approved.capabilities)),
            uses: assessment
                .needs
                .iter()
                .map(|need| shown(need, Side::Run))
                .collect(),
            web,
            web_uses: assessment
                .web_followed()
                .filter(|(need, running)| web_shown(need, *running))
                .map(|(need, _)| shown(need, Side::Web))
                .collect(),
            web_only: !assessment.pending(),
        }
    }

    fn users(&self, run: &[Identity<'a>], web: &[Identity<'a>]) -> Vec<User> {
        let mut users = Vec::new();
        for owner in launch::owners(self.offerings) {
            let assessment = self.assess(owner);
            let runs = !run.contains(&assessment.identity());
            let serves = owner.plugin.web.is_some() && !web.contains(&assessment.identity());
            let Some(approved) = assessment.approval() else {
                continue;
            };
            for (need, running) in assessment.web_followed() {
                let run_provider = running.and_then(|need| need.provider.as_ref().ok());
                let web_provider = need.provider.as_ref().ok();
                let Some(provider) = run_provider.or(web_provider) else {
                    continue;
                };
                let name = &need.used.name;
                let run_entry = recorded(approved.uses.get(name), provider.marketplace);
                let web_entry = recorded(approved.web_uses.get(name), provider.marketplace);
                let run_reach = run_provider
                    .filter(|_| runs)
                    .and_then(|provider| provider.widened(run, run_entry.as_ref()));
                let covered = together(run_reach.clone().or(run_entry), web_entry);
                let web_reach = web_provider
                    .filter(|_| serves)
                    .zip(covered)
                    .and_then(|(provider, covered)| provider.web_widened(web, &covered));
                let widened = [(run_reach, false), (web_reach, true)];
                users.extend(widened.into_iter().filter_map(|(reach, web)| {
                    Some(User {
                        marketplace: assessment.marketplace.to_owned(),
                        plugin: owner.plugin.name.clone(),
                        uses: name.clone(),
                        provider: provider.marketplace.to_owned(),
                        reach: reach?,
                        web,
                    })
                }));
            }
        }
        users
    }

    fn found(&self, marketplace: &str) -> Vec<Found<'a>> {
        self.offerings
            .iter()
            .enumerate()
            .filter(|(_, offering)| offering.name == marketplace)
            .flat_map(|(index, offering)| {
                offering
                    .manifest
                    .map_or(&[][..], |manifest| manifest.plugins.as_slice())
                    .iter()
                    .map(move |plugin| Found {
                        marketplace: index,
                        plugin,
                    })
            })
            .collect()
    }

    #[must_use]
    pub fn request(&self, marketplace: &str) -> Request {
        let asked: Vec<Rc<Assessment<'a>>> = self
            .found(marketplace)
            .into_iter()
            .map(|found| self.assess(found))
            .filter(|assessment| assessment.web_pending())
            .collect();
        let web: Vec<Identity<'a>> = asked
            .iter()
            .map(|assessment| assessment.identity())
            .collect();
        let run: Vec<Identity<'a>> = asked
            .iter()
            .filter(|assessment| assessment.pending())
            .map(|assessment| assessment.identity())
            .collect();
        Request {
            marketplace: marketplace.to_owned(),
            plugins: asked
                .iter()
                .map(|assessment| Self::asked(assessment, &web))
                .collect(),
            users: self.users(&run, &web),
        }
    }

    #[must_use]
    pub fn standing(&self, found: Found<'a>) -> Standing {
        self.assess(found).standing()
    }

    #[must_use]
    pub fn web_standing(&self, found: Found<'a>) -> Standing {
        if found.plugin.web.is_none() {
            return Standing::Granted;
        }
        self.assess(found).web_standing()
    }

    #[must_use]
    pub fn web_blocked(&self, marketplace: &str) -> Vec<(String, String)> {
        self.found(marketplace)
            .into_iter()
            .filter(|found| self.standing(*found) == Standing::Granted)
            .filter_map(|found| match self.web_standing(found) {
                Standing::Blocked(problem) => Some((found.plugin.name.clone(), problem)),
                Standing::Granted | Standing::Withheld => None,
            })
            .collect()
    }

    #[must_use]
    pub fn blocked(&self, marketplace: &str) -> Vec<(String, String)> {
        self.found(marketplace)
            .into_iter()
            .filter_map(|found| match self.standing(found) {
                Standing::Blocked(problem) => Some((found.plugin.name.clone(), problem)),
                Standing::Granted | Standing::Withheld => None,
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependent {
    pub plugin: String,
    pub marketplace: String,
    pub uses: String,
    pub web: bool,
}

#[must_use]
pub fn dependents(offerings: &[Offering<'_>], marketplace: usize) -> Vec<Dependent> {
    let mut dependents = Vec::new();
    for owner in launch::owners(offerings) {
        if owner.marketplace == marketplace {
            continue;
        }
        let run = owner.plugin.uses.iter().map(|used| (used, false));
        let web = owner.plugin.web_uses.iter().map(|used| (used, true));
        for (used, web) in run.chain(web) {
            if launch::owner(offerings, &used.name)
                .is_some_and(|provider| provider.marketplace == marketplace)
            {
                dependents.push(Dependent {
                    plugin: owner.plugin.name.clone(),
                    marketplace: offerings[owner.marketplace].name.to_owned(),
                    uses: used.name.clone(),
                    web,
                });
            }
        }
    }
    dependents
}
