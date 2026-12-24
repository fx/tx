use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use crate::{
    approval::{
        Approved, Asked, Reached, Record, Records, Request, Shown, Standing, User, beyond,
        canonical, covers, union, within,
    },
    launch::{self, Found, Offering, Resolution, resolve},
    manifest::{Capabilities, Use},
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
    pending: OnceCell<bool>,
    problem: OnceCell<Option<String>>,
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

    #[must_use]
    pub fn reach(&self, overrides: &[Identity<'_>]) -> Capabilities {
        self.reached(overrides, &mut BTreeMap::new())
    }

    fn reached(
        &self,
        overrides: &[Identity<'_>],
        known: &mut BTreeMap<Identity<'a>, Capabilities>,
    ) -> Capabilities {
        if let Some(reach) = known.get(&self.identity()) {
            return reach.clone();
        }
        let reach = self
            .needs
            .iter()
            .filter_map(|need| need.provider.as_ref().ok())
            .fold(self.effective(overrides), |reach, provider| {
                union(&reach, &provider.reached(overrides, known))
            });
        known.insert(self.identity(), reach.clone());
        reach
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
                    && covers(&used.reach, &provider.reach(&[]))
            })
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
    pub fn standing(&self) -> Standing {
        if self.pending() {
            return Standing::Withheld;
        }
        self.problem().map_or(Standing::Granted, Standing::Blocked)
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
        at: Found<'a>,
        path: &mut Vec<Found<'a>>,
        visited: &mut Vec<Found<'a>>,
    ) -> bool {
        for used in &at.plugin.uses {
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
            if self.search(next, path, visited) {
                return true;
            }
            path.pop();
        }
        false
    }

    fn cycle(&self, start: Found<'a>) -> Option<Vec<String>> {
        let mut path = vec![start];
        let mut visited = Vec::new();
        self.search(start, &mut path, &mut visited).then(|| {
            path.iter()
                .chain(std::iter::once(&start))
                .map(|found| found.plugin.name.clone())
                .collect()
        })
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
        let needs = found
            .plugin
            .uses
            .iter()
            .map(|used| Need {
                used,
                provider: self
                    .provider(used)
                    .and_then(|provider| match self.cycle(provider) {
                        Some(path) => Err(Unsatisfied::Cycle(path)),
                        None => Ok(self.assess(provider)),
                    }),
            })
            .collect();
        let assessment = Rc::new(Assessment {
            found,
            marketplace: self.offerings[found.marketplace].name,
            declared: canonical(&found.plugin.capabilities),
            approved,
            needs,
            pending: OnceCell::new(),
            problem: OnceCell::new(),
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
        Asked {
            plugin: assessment.found.plugin.name.clone(),
            declared: assessment.declared.clone(),
            new: assessment
                .approval()
                .map(|approved| beyond(&assessment.declared, &approved.capabilities)),
            uses: assessment
                .needs
                .iter()
                .map(|need| Shown {
                    name: need.used.name.clone(),
                    range: need.used.requirement.text.clone(),
                    provider: match &need.provider {
                        Ok(provider) => Ok(Reached {
                            marketplace: provider.marketplace.to_owned(),
                            reach: provider.reach(overrides),
                            new: assessment.approval().is_some()
                                && !assessment.covered(need, provider),
                        }),
                        Err(unsatisfied) => Err(unsatisfied.describe(need.used)),
                    },
                })
                .collect(),
            web: assessment.found.plugin.web.is_some(),
        }
    }

    fn users(&self, overrides: &[Identity<'a>]) -> Vec<User> {
        let mut users = Vec::new();
        for owner in launch::owners(self.offerings) {
            if overrides.contains(&(owner.marketplace, owner.plugin.name.as_str())) {
                continue;
            }
            let Ok(record) = self.record(owner.marketplace) else {
                continue;
            };
            let Some(approved) = record.plugins.get(&owner.plugin.name) else {
                continue;
            };
            for used in &owner.plugin.uses {
                let Some(entry) = approved.uses.get(&used.name) else {
                    continue;
                };
                let Ok(provider) = self.provider(used) else {
                    continue;
                };
                if self.offerings[provider.marketplace].name != entry.marketplace
                    || self.cycle(provider).is_some()
                {
                    continue;
                }
                let assessment = self.assess(provider);
                let reach = assessment.reach(overrides);
                if !assessment.involves(overrides) || covers(&entry.reach, &reach) {
                    continue;
                }
                users.push(User {
                    marketplace: self.offerings[owner.marketplace].name.to_owned(),
                    plugin: owner.plugin.name.clone(),
                    uses: used.name.clone(),
                    provider: entry.marketplace.clone(),
                    reach,
                });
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
        let pending: Vec<Rc<Assessment<'a>>> = self
            .found(marketplace)
            .into_iter()
            .map(|found| self.assess(found))
            .filter(|assessment| assessment.pending())
            .collect();
        let overrides: Vec<Identity<'a>> = pending
            .iter()
            .map(|assessment| assessment.identity())
            .collect();
        Request {
            marketplace: marketplace.to_owned(),
            plugins: pending
                .iter()
                .map(|assessment| Self::asked(assessment, &overrides))
                .collect(),
            users: self.users(&overrides),
        }
    }

    #[must_use]
    pub fn standing(&self, found: Found<'a>) -> Standing {
        self.assess(found).standing()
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
}

#[must_use]
pub fn dependents(offerings: &[Offering<'_>], marketplace: usize) -> Vec<Dependent> {
    let mut dependents = Vec::new();
    for owner in launch::owners(offerings) {
        if owner.marketplace == marketplace {
            continue;
        }
        for used in &owner.plugin.uses {
            if launch::owner(offerings, &used.name)
                .is_some_and(|provider| provider.marketplace == marketplace)
            {
                dependents.push(Dependent {
                    plugin: owner.plugin.name.clone(),
                    marketplace: offerings[owner.marketplace].name.to_owned(),
                    uses: used.name.clone(),
                });
            }
        }
    }
    dependents
}
