use std::{collections::BTreeSet, path::Path, rc::Rc, time::Duration};

use tx_plugin::{Effect, Engine, Failure, Halted, Plugin};

use crate::{
    Approval, Arrival, CELL, Clock, Delivery, Dimensions, Directory, Frame, Launch, Message,
    Modifiers, Node, Opening, Pointed, Press, Recorded, Reserved, Screen, Session, Size, Theme,
    approval, diagnostic, layout, session::mark,
};

const LONGEST_OUTDATED: Duration = Duration::from_millis(16);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    Claimed(Launch),
    Approval(Approval),
    Refused { name: String, failure: Failure },
    Unclaimed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum First<I> {
    Home,
    Plugin(Launch),
    Approval(Approval),
    Refused { name: String, failure: Failure },
    Running { launch: Launch, isolate: I },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start<I> {
    pub home: Home,
    pub first: First<I>,
    pub driven: bool,
}

enum Showing {
    Session(usize),
    Approval(Approval),
    Refused { name: String, failure: Failure },
    Unclaimed,
}

#[cfg(not(target_family = "wasm"))]
fn unclaimed() -> Node {
    crate::unclaimed()
}

#[cfg(target_family = "wasm")]
fn unclaimed() -> Node {
    crate::unclaimed_on_the_web()
}

pub struct Sessions<E: Engine> {
    engine: E,
    clock: Rc<dyn Clock>,
    directory: Box<dyn Directory>,
    home: Home,
    opened: Vec<Session<E>>,
    stopped: BTreeSet<String>,
    showing: Showing,
    size: Size,
    cell: Dimensions,
    notice: Frame,
    noticed: u64,
    clipboard: Option<String>,
    addresses: Vec<String>,
    driven: bool,
    recorded: Vec<Recorded>,
}

impl<E: Engine + Clone> Sessions<E> {
    pub async fn start(
        engine: E,
        start: Start<E::Isolate>,
        clock: Rc<dyn Clock>,
        directory: Box<dyn Directory>,
        size: Size,
    ) -> Self {
        let mut sessions = Self {
            engine,
            clock,
            directory,
            home: start.home,
            opened: Vec::new(),
            stopped: BTreeSet::new(),
            showing: Showing::Unclaimed,
            size,
            cell: CELL,
            notice: layout(&Node::col(Vec::new()), size, &Theme::DEFAULT),
            noticed: mark(),
            clipboard: None,
            addresses: Vec::new(),
            driven: start.driven,
            recorded: Vec::new(),
        };
        match start.first {
            First::Home => sessions.home().await,
            First::Plugin(launch) => sessions.open(launch).await,
            First::Approval(approval) => sessions.show(Showing::Approval(approval)).await,
            First::Refused { name, failure } => {
                sessions.show(Showing::Refused { name, failure }).await;
            }
            First::Running { launch, isolate } => {
                let session = Session::adopt(
                    sessions.engine.clone(),
                    launch,
                    isolate,
                    Rc::clone(&sessions.clock),
                    size,
                )
                .await;
                sessions.opened.push(session);
                sessions.show(Showing::Session(0)).await;
            }
        }
        sessions
    }

    #[must_use]
    pub fn frame(&self) -> &Frame {
        self.current()
            .map_or(&self.notice, |session| session.frame())
    }

    #[must_use]
    pub fn framed(&self) -> u64 {
        self.current().map_or(self.noticed, Session::framed)
    }

    #[must_use]
    pub fn carries(&self) -> bool {
        self.clipboard.is_some()
            || !self.addresses.is_empty()
            || !self.recorded.is_empty()
            || self.paced().is_some()
    }

    #[must_use]
    pub fn plugin(&self) -> Option<&Plugin> {
        self.current().map(|session| &session.launch().plugin)
    }

    #[must_use]
    pub fn run(&self) -> Option<u64> {
        self.current()
            .filter(|session| session.failure().is_none())
            .map(Session::run)
    }

    pub fn clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    pub fn opens(&mut self) -> Vec<String> {
        std::mem::take(&mut self.addresses)
    }

    pub fn recorded(&mut self) -> Vec<Recorded> {
        std::mem::take(&mut self.recorded)
    }

    fn copy(&mut self, text: String) {
        if self.driven {
            self.recorded.push(Recorded::Clipboard(text));
        } else {
            self.clipboard = Some(text);
        }
    }

    fn address(&mut self, addresses: Vec<String>) {
        if self.driven {
            self.recorded
                .extend(addresses.into_iter().map(Recorded::Open));
        } else {
            self.addresses.extend(addresses);
        }
    }

    #[must_use]
    pub fn asked(&self) -> bool {
        self.engine
            .stopping()
            .is_some_and(|stopping| stopping.asked())
    }

    #[must_use]
    pub fn finished(&self) -> u64 {
        self.engine
            .stopping()
            .map_or(0, |stopping| stopping.finished())
    }

    pub async fn halt(&mut self) -> Halted {
        loop {
            for session in &mut self.opened {
                session.halted();
            }
            let about = self
                .current()
                .map(|session| session.launch().plugin.identity.clone());
            let halted = self.engine.halt(about).await;
            if !matches!(halted, Halted::Reload(_)) {
                return halted;
            }
            self.reload().await;
            if !self.asked() {
                return halted;
            }
        }
    }

    pub fn resized(&mut self, size: Size) {
        self.size = size;
    }

    pub fn follow(&mut self, message: &Message) -> bool {
        let Some(session) = self.current_mut() else {
            return false;
        };
        let followed = session.follow(message);
        let opens = session.opens();
        self.address(opens);
        followed
    }

    pub async fn press(&mut self, press: &Press) {
        match press {
            Press::Reserved(Reserved::Home) => self.home().await,
            Press::Reserved(Reserved::Quit | Reserved::Copy) => {}
            Press::Reserved(Reserved::Reload) => self.reload().await,
            Press::Key(_) | Press::Pasting | Press::Paste(_) => {
                if let Showing::Approval(approval) = &self.showing {
                    if let Press::Key(key) = press
                        && key.key == "y"
                        && key.modifiers == Modifiers::default()
                        && approval::fits(approval, self.size)
                    {
                        let approval = approval.clone();
                        self.approve(&approval).await;
                    }
                    return;
                }
                if let Some(session) = self.current_mut() {
                    session.press(press).await;
                }
                self.effects().await;
            }
        }
    }

    #[must_use]
    pub fn holds_pointer(&self) -> bool {
        self.current().is_none_or(Session::holds_pointer)
    }

    #[must_use]
    pub fn screen(&self) -> Option<Screen> {
        self.current().and_then(Session::screen)
    }

    pub async fn point(&mut self, screen: Option<Screen>, pointed: &Pointed) -> Delivery {
        let Some(session) = self.current_mut() else {
            return Delivery::Withheld;
        };
        let delivery = session.point(screen, pointed).await;
        self.effects().await;
        delivery
    }

    pub async fn wake(&mut self) {
        let since = self.now();
        let current = self.index();
        for (index, session) in self.opened.iter_mut().enumerate() {
            if Some(index) != current {
                session.resume_since(since).await;
            }
        }
        if let Some(session) = self.current_mut() {
            session.resume_since(since).await;
        }
        self.effects().await;
    }

    #[must_use]
    pub fn outdated(&self) -> bool {
        self.current().and_then(Session::outdated).is_some()
    }

    #[must_use]
    pub fn described(&self) -> Option<u64> {
        self.current().map(Session::described)
    }

    #[must_use]
    pub fn now(&self) -> Duration {
        self.clock.now()
    }

    #[must_use]
    pub fn passed(&self, since: Duration) -> bool {
        self.now().saturating_sub(since) >= LONGEST_OUTDATED
    }

    #[must_use]
    pub fn late(&self) -> bool {
        self.current()
            .and_then(Session::outdated)
            .is_some_and(|since| self.passed(since))
    }

    pub async fn describe(&mut self) {
        if let Some(session) = self.current_mut() {
            session.describe().await;
        }
        self.effects().await;
    }

    #[must_use]
    pub fn paced(&self) -> Option<u64> {
        self.current().and_then(Session::paced)
    }

    pub async fn drawn(&mut self, mark: u64) -> bool {
        let Some(session) = self.current_mut() else {
            return false;
        };
        if !session.drawn(mark).await {
            return false;
        }
        self.effects().await;
        true
    }

    async fn effects(&mut self) {
        let opens = self.current_mut().map_or_else(Vec::new, Session::opens);
        self.address(opens);
        let effects = self.current_mut().map_or_else(Vec::new, Session::effects);
        let mut opened = None;
        let asked = self.asked();
        for effect in effects {
            match effect {
                Effect::Clipboard(text) => self.copy(text),
                Effect::Open(name) => opened = (!asked).then_some(name).or(opened),
                Effect::Browse(address) => self.address(vec![address]),
            }
        }
        if let Some(name) = opened {
            let opening = self.directory.open(&name);
            self.go(opening).await;
        }
    }

    async fn approve(&mut self, approval: &Approval) {
        let opening = match self.directory.approve(approval) {
            Ok(()) => self
                .directory
                .open(&approval.name)
                .with(approval.args.clone()),
            Err(message) => approval::refusal(&approval.name, message),
        };
        self.go(opening).await;
    }

    async fn reload(&mut self) {
        let opening = match &self.showing {
            Showing::Session(index) => {
                let session = &mut self.opened[*index];
                let Launch { name, args, .. } = session.launch().clone();
                let opening = self.directory.open(&name).with(args);
                if let Opening::Launch(launch) = opening {
                    session.fit(self.size);
                    session.reload(launch).await;
                    return;
                }
                self.stopped.insert(name);
                opening
            }
            Showing::Approval(approval) => self
                .directory
                .open(&approval.name)
                .with(approval.args.clone()),
            Showing::Refused { .. } | Showing::Unclaimed => return,
        };
        self.go(opening).await;
    }

    async fn go(&mut self, opening: Opening) {
        match opening {
            Opening::Launch(launch) => self.open(launch).await,
            Opening::Approval(approval) => self.show(Showing::Approval(approval)).await,
            Opening::Refused { name, failure } => {
                self.show(Showing::Refused { name, failure }).await;
            }
        }
    }

    fn kept(&self, name: &str) -> Option<usize> {
        self.opened
            .iter()
            .position(|session| session.launch().name == name)
    }

    pub async fn resize(&mut self, size: Size) {
        self.size = size;
        if let Some(session) = self.current_mut() {
            session.resize(size).await;
        }
        self.render();
    }

    pub async fn image_arrived(&mut self, arrival: &Arrival) {
        if let Some(session) = self.current_mut() {
            session.image_arrived(arrival).await;
        }
    }

    pub fn measure(&mut self, cell: Dimensions) {
        self.cell = cell;
        for session in &mut self.opened {
            session.measure(cell);
        }
    }

    #[must_use]
    pub fn until(&self) -> Option<Duration> {
        self.current()
            .and_then(Session::until)
            .into_iter()
            .chain(self.opened.iter().filter_map(Session::slept))
            .min()
    }

    #[must_use]
    pub fn woken(&self) -> bool {
        self.opened
            .iter()
            .filter_map(Session::slept)
            .any(|until| until.is_zero())
    }

    #[must_use]
    pub fn overdue(&self) -> bool {
        self.current().is_some_and(Session::overdue)
    }

    pub async fn tick(&mut self) {
        if let Some(session) = self.current_mut() {
            session.tick().await;
        }
    }

    pub async fn open(&mut self, launch: Launch) {
        let size = self.size;
        let index = if let Some(index) = self.kept(&launch.name) {
            let session = &mut self.opened[index];
            session.resize(size).await;
            if self.stopped.remove(&launch.name) {
                session.reopen(launch).await;
            }
            index
        } else {
            let clock = Rc::clone(&self.clock);
            let mut session = Session::open(self.engine.clone(), launch, clock, size).await;
            session.measure(self.cell);
            self.opened.push(session);
            self.opened.len() - 1
        };
        self.show(Showing::Session(index)).await;
    }

    pub async fn home(&mut self) {
        match &self.home {
            Home::Claimed(launch) if !self.stopped.contains(&launch.name) => {
                self.open(launch.clone()).await;
            }
            Home::Claimed(Launch { name, .. }) | Home::Approval(Approval { name, .. }) => {
                let opening = self.directory.open(name);
                self.go(opening).await;
            }
            Home::Refused { name, failure } => {
                let showing = Showing::Refused {
                    name: name.clone(),
                    failure: failure.clone(),
                };
                self.show(showing).await;
            }
            Home::Unclaimed => self.show(Showing::Unclaimed).await,
        }
    }

    fn index(&self) -> Option<usize> {
        match self.showing {
            Showing::Session(index) => Some(index),
            _ => None,
        }
    }

    fn current(&self) -> Option<&Session<E>> {
        self.index().and_then(|index| self.opened.get(index))
    }

    fn current_mut(&mut self) -> Option<&mut Session<E>> {
        self.index().and_then(|index| self.opened.get_mut(index))
    }

    async fn show(&mut self, showing: Showing) {
        let entered = match showing {
            Showing::Session(index) => Some(index),
            _ => None,
        };
        if let Some(left) = self.index().filter(|left| Some(*left) != entered)
            && let Some(session) = self.opened.get_mut(left)
        {
            session.shown(false).await;
        }
        if let Some(session) = entered.and_then(|index| self.opened.get_mut(index)) {
            session.shown(true).await;
        }
        self.showing = showing;
        self.render();
    }

    fn render(&mut self) {
        let shown = match &self.showing {
            Showing::Session(_) => return,
            Showing::Approval(approval) => approval::screen(approval, self.size),
            Showing::Refused { name, failure } => {
                diagnostic(name, failure, Path::new(""), self.size)
            }
            Showing::Unclaimed => unclaimed(),
        };
        self.notice = layout(&shown, self.size, &Theme::DEFAULT);
        self.noticed = mark();
    }
}
