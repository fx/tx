use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use tx_plugin::Received;

use crate::{
    Dimensions, Placement, Request, Source,
    layout::whole,
    picture::{Stated, stated},
};

pub const KEPT_BOUND: u64 = 64 * 1024 * 1024;
pub const IN_FLIGHT: usize = 6;
pub const DRAWN_BOUND: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Decode {
    pub ticket: u64,
    pub request: Request,
    pub bytes: Arc<[u8]>,
    pub stated: Stated,
}

#[derive(Clone, Debug)]
pub enum Command {
    Start(String),
    Cancel(String),
    Decode(Decode),
    Arrived(String, Option<Dimensions>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown<'a, T> {
    Loading,
    Drawn(&'a T),
    Placeholder,
}

#[derive(Debug)]
struct Kept {
    bytes: Option<Arc<[u8]>>,
    stated: Stated,
    shown: u64,
    held: bool,
}

#[derive(Debug)]
struct Drawn<T> {
    picture: T,
    cost: u64,
}

#[derive(Debug)]
pub struct Remote<T> {
    wanted: Vec<Request>,
    kept: HashMap<String, Kept>,
    failed: HashSet<String>,
    flight: Vec<String>,
    waiting: Vec<String>,
    granted: Vec<Request>,
    over: HashSet<Request>,
    broken: HashSet<Request>,
    drawn: HashMap<Request, Drawn<T>>,
    pending: Vec<Request>,
    decoding: Option<(u64, Request)>,
    tickets: u64,
    clock: u64,
}

fn address(request: &Request) -> Option<&str> {
    match &request.source {
        Source::Remote(url) => Some(url),
        Source::Svg(_) | Source::Asset(_) | Source::Refused(_) => None,
    }
}

fn drawable(request: &Request) -> bool {
    request.width > 0 && request.height > 0
}

fn device(cells: u32, length: f32, scale: f32) -> u32 {
    let cells = f32::from(u16::try_from(cells).unwrap_or(u16::MAX));
    whole(f64::from((cells * length * scale).round()))
}

#[must_use]
pub fn requested(placement: &Placement, width: f32, height: f32, scale: f32) -> Request {
    if !placement.sized {
        return Request::new(placement.source.clone(), 0, 0);
    }
    Request::new(
        placement.source.clone(),
        device(placement.area.width, width, scale),
        device(placement.area.height, height, scale),
    )
}

impl<T> Default for Remote<T> {
    fn default() -> Self {
        Self {
            wanted: Vec::new(),
            kept: HashMap::new(),
            failed: HashSet::new(),
            flight: Vec::new(),
            waiting: Vec::new(),
            granted: Vec::new(),
            over: HashSet::new(),
            broken: HashSet::new(),
            drawn: HashMap::new(),
            pending: Vec::new(),
            decoding: None,
            tickets: 0,
            clock: 0,
        }
    }
}

impl<T> Remote<T> {
    pub fn want(&mut self, wanted: &[Request]) -> Vec<Command> {
        let wanted: Vec<Request> = wanted
            .iter()
            .filter(|request| address(request).is_some())
            .cloned()
            .collect();
        if wanted == self.wanted {
            return Vec::new();
        }
        self.clock += 1;
        let addresses: HashSet<&str> = wanted.iter().filter_map(address).collect();
        self.kept
            .retain(|url, kept| kept.bytes.is_some() || addresses.contains(url.as_str()));
        for (url, kept) in &mut self.kept {
            if addresses.contains(url.as_str()) {
                kept.shown = self.clock;
            }
        }
        self.failed.retain(|url| addresses.contains(url.as_str()));
        self.broken.retain(|request| wanted.contains(request));
        self.wanted = wanted;
        let mut commands = self.allot();
        commands.extend(self.requests());
        commands
    }

    pub fn received(&mut self, url: &str, received: Received) -> Vec<Command> {
        let Some(at) = self.flight.iter().position(|flying| flying == url) else {
            return Vec::new();
        };
        self.flight.remove(at);
        let kept = received.and_then(|bytes| stated(&bytes).map(|stated| (bytes, stated)));
        let size = if let Ok((bytes, stated)) = kept {
            self.keep(url, bytes, stated);
            stated.size()
        } else {
            self.failed.insert(url.to_owned());
            None
        };
        let mut commands = vec![Command::Arrived(url.to_owned(), size)];
        commands.extend(self.allot());
        commands.extend(self.requests());
        commands
    }

    pub fn decoded(&mut self, ticket: u64, picture: Result<(T, u64), String>) -> Vec<Command> {
        let Some((_, request)) = self.decoding.take_if(|(current, _)| *current == ticket) else {
            return Vec::new();
        };
        if self.granted.contains(&request) {
            match picture {
                Ok((picture, cost)) => {
                    self.drawn.insert(request, Drawn { picture, cost });
                }
                Err(_) => {
                    self.broken.insert(request);
                }
            }
        }
        let mut commands: Vec<Command> = self.decode().into_iter().collect();
        commands.extend(self.requests());
        commands
    }

    pub fn reset(&mut self) -> Vec<Command> {
        let commands = self.flight.drain(..).map(Command::Cancel).collect();
        let tickets = self.tickets;
        *self = Self {
            tickets,
            ..Self::default()
        };
        commands
    }

    #[must_use]
    pub fn state(&self, request: &Request) -> Shown<'_, T> {
        let failed = address(request).is_some_and(|url| self.failed.contains(url));
        if failed || self.broken.contains(request) || self.over.contains(request) {
            return Shown::Placeholder;
        }
        self.drawn
            .get(request)
            .map_or(Shown::Loading, |drawn| Shown::Drawn(&drawn.picture))
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        !self.flight.is_empty() || !self.waiting.is_empty() || self.decoding.is_some()
    }

    #[must_use]
    pub fn kept(&self) -> u64 {
        self.kept
            .values()
            .filter_map(|kept| kept.bytes.as_ref())
            .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX))
            .sum()
    }

    #[must_use]
    pub fn drawn(&self) -> u64 {
        self.drawn.values().map(|drawn| drawn.cost).sum()
    }

    fn keep(&mut self, url: &str, bytes: Vec<u8>, stated: Stated) {
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let awaited: HashSet<String> = self
            .pending
            .iter()
            .filter_map(address)
            .map(str::to_owned)
            .collect();
        while self.kept() + length > KEPT_BOUND
            && let Some(dropped) = self
                .kept
                .iter_mut()
                .filter(|(_, kept)| kept.bytes.is_some() && !kept.held)
                .min_by_key(|(url, kept)| (awaited.contains(*url), kept.shown, url.as_str()))
                .map(|(_, kept)| kept)
        {
            dropped.bytes = None;
        }
        self.kept.insert(
            url.to_owned(),
            Kept {
                bytes: Some(Arc::from(bytes)),
                stated,
                shown: self.clock,
                held: true,
            },
        );
    }

    fn allot(&mut self) -> Vec<Command> {
        let mut left = DRAWN_BOUND;
        let mut granted: Vec<Request> = Vec::new();
        let mut over = HashSet::new();
        let remote = self
            .wanted
            .iter()
            .filter(|request| drawable(request))
            .filter_map(|request| address(request).map(|url| (request, url)));
        for (request, url) in remote {
            if granted.contains(request) || over.contains(request) {
                continue;
            }
            let cost = match (self.drawn.get(request), self.kept.get(url)) {
                (Some(drawn), _) => drawn.cost,
                (None, Some(kept)) => kept.stated.cost(request.width, request.height),
                (None, None) => continue,
            };
            if cost <= left {
                left -= cost;
                granted.push(request.clone());
            } else {
                over.insert(request.clone());
            }
        }
        self.drawn.retain(|request, _| granted.contains(request));
        self.over = over;
        self.pending = granted
            .iter()
            .filter(|request| {
                !self.drawn.contains_key(*request)
                    && !self.broken.contains(*request)
                    && self
                        .decoding
                        .as_ref()
                        .is_none_or(|(_, decoding)| decoding != *request)
            })
            .cloned()
            .collect();
        self.granted = granted;
        self.decode().into_iter().collect()
    }

    fn decode(&mut self) -> Option<Command> {
        if self.decoding.is_some() {
            return None;
        }
        let (request, bytes, stated) = self.pending.iter().find_map(|request| {
            let kept = self.kept.get(address(request)?)?;
            Some((
                request.clone(),
                Arc::clone(kept.bytes.as_ref()?),
                kept.stated,
            ))
        })?;
        self.tickets += 1;
        let decode = Decode {
            ticket: self.tickets,
            request: request.clone(),
            bytes,
            stated,
        };
        self.pending.retain(|pending| *pending != request);
        self.decoding = Some((self.tickets, request));
        Some(Command::Decode(decode))
    }

    fn requests(&mut self) -> Vec<Command> {
        let awaited: HashSet<&str> = self.pending.iter().filter_map(address).collect();
        let decoding = self
            .decoding
            .as_ref()
            .filter(|(_, decoding)| self.granted.contains(decoding))
            .and_then(|(_, decoding)| address(decoding));
        for (url, kept) in &mut self.kept {
            kept.held &= awaited.contains(url.as_str()) || decoding == Some(url.as_str());
        }
        let mut needed: Vec<String> = Vec::new();
        for url in self.wanted.iter().filter_map(address) {
            let wanting = self
                .kept
                .get(url)
                .is_none_or(|kept| kept.bytes.is_none() && awaited.contains(url));
            if wanting && !self.failed.contains(url) && !needed.iter().any(|known| known == url) {
                needed.push(url.to_owned());
            }
        }
        let mut commands: Vec<Command> = Vec::new();
        self.flight.retain(|url| {
            let keep = needed.contains(url);
            if !keep {
                commands.push(Command::Cancel(url.clone()));
            }
            keep
        });
        self.waiting = needed
            .into_iter()
            .filter(|url| !self.flight.contains(url))
            .collect();
        commands.extend(self.started());
        commands
    }

    fn started(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        let held = self.kept.values().filter(|kept| kept.held).count();
        while self.flight.len() + held < IN_FLIGHT && !self.waiting.is_empty() {
            let url = self.waiting.remove(0);
            self.flight.push(url.clone());
            commands.push(Command::Start(url));
        }
        commands
    }
}
