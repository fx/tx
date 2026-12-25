use std::{collections::VecDeque, future::Future, pin::Pin, time::Duration};

use tx_plugin::{Engine, Halted, Plugin};

use crate::{
    Arrival, Delivery, Dimensions, Frame, Pointed, Press, Reach, Screen, Sessions, Size, Wheeling,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Press(Press),
    Pointer(Option<Screen>, Pointed),
    Resize(Size),
    Cell(Dimensions),
    ImageArrived(Arrival),
    Wake,
    Drawn(u64),
    Stopping(Duration),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waited {
    Message(Message),
    Timeout,
    Closed,
}

impl Waited {
    fn input(&self) -> bool {
        matches!(
            self,
            Self::Message(Message::Press(_) | Message::Pointer(..))
        )
    }
}

pub type Waiting<'a> = Pin<Box<dyn Future<Output = Waited> + 'a>>;

pub trait Inbox {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_>;

    fn take(&mut self) -> Waited {
        Waited::Timeout
    }
}

struct Held<'a> {
    inbox: &'a mut dyn Inbox,
    kept: VecDeque<Waited>,
}

impl Held<'_> {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
        match self.kept.pop_front() {
            Some(waited) => Box::pin(std::future::ready(waited)),
            None => self.inbox.wait(timeout),
        }
    }

    fn combine(&mut self) {
        loop {
            let waited = self.kept.pop_front().unwrap_or_else(|| self.inbox.take());
            match waited {
                Waited::Message(Message::Wake) => {}
                Waited::Timeout => return,
                waited => {
                    self.kept.push_front(waited);
                    return;
                }
            }
        }
    }

    fn input(&self) -> bool {
        self.kept.back().is_some_and(Waited::input)
    }

    fn withhold(&mut self) -> bool {
        while self.kept.back() != Some(&Waited::Closed) {
            match self.inbox.take() {
                Waited::Timeout => break,
                waited => self.kept.push_back(waited),
            }
        }
        let queued = self.kept.len();
        self.kept.retain(|waited| !waited.input());
        self.kept.len() < queued
    }

    fn look<E: Engine + Clone>(&mut self, sessions: &Sessions<E>) {
        let began = sessions.now();
        while !self.input() && self.kept.back() != Some(&Waited::Closed) && !sessions.passed(began)
        {
            match self.inbox.take() {
                Waited::Timeout => return,
                waited => self.kept.push_back(waited),
            }
        }
    }

    fn postpones<E: Engine + Clone>(&mut self, sessions: &Sessions<E>) -> bool {
        self.look(sessions);
        self.input() || (!self.kept.is_empty() && !sessions.late())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    Clipboard(String),
    Open(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub frame: Frame,
    pub answered: bool,
    pub plugin: Option<Plugin>,
    pub run: Option<u64>,
    pub clipboard: Option<String>,
    pub open: Vec<String>,
    pub recorded: Vec<Recorded>,
    pub reach: Reach,
    pub paced: Option<u64>,
    pub stop: u64,
    pub quit: bool,
}

impl Update {
    #[must_use]
    pub fn merged(self, newer: Self) -> Self {
        Self {
            answered: self.answered || newer.answered,
            clipboard: newer.clipboard.or(self.clipboard),
            open: [self.open, newer.open].concat(),
            recorded: [self.recorded, newer.recorded].concat(),
            reach: self.reach.merged(newer.reach),
            quit: self.quit || newer.quit,
            ..newer
        }
    }
}

fn update<E: Engine + Clone>(
    sessions: &mut Sessions<E>,
    answered: bool,
    delivery: Delivery,
) -> Update {
    Update {
        frame: sessions.frame().clone(),
        answered,
        plugin: sessions.plugin().cloned(),
        run: sessions.run(),
        clipboard: sessions.clipboard(),
        open: sessions.opens(),
        recorded: sessions.recorded(),
        reach: Reach {
            screen: sessions.screen(),
            held: sessions.holds_pointer(),
            withheld: delivery == Delivery::Withheld,
            behind: delivery == Delivery::Behind,
            wheeling: Wheeling::default(),
        },
        paced: sessions.paced(),
        stop: sessions.finished(),
        quit: false,
    }
}

fn quietly<E: Engine + Clone>(sessions: &mut Sessions<E>, waited: &Waited) -> bool {
    match waited {
        Waited::Message(Message::Resize(size)) => sessions.resized(*size),
        Waited::Message(Message::Cell(cell)) => sessions.measure(*cell),
        _ => {}
    }
    waited.input()
}

struct Progress {
    answered: bool,
    delivery: Delivery,
    changed: bool,
    sent: Option<u64>,
    framed: Option<u64>,
}

impl Progress {
    fn due<E: Engine + Clone>(&self, sessions: &Sessions<E>) -> bool {
        self.answered || self.sent != sessions.described()
    }

    fn shown<E: Engine + Clone>(&self, sessions: &Sessions<E>) -> bool {
        self.framed == Some(sessions.framed()) && !sessions.carries()
    }

    fn differs<E: Engine + Clone>(&self, sessions: &Sessions<E>) -> bool {
        !sessions.outdated() && !self.shown(sessions)
    }

    fn send<E: Engine + Clone>(
        &mut self,
        sessions: &mut Sessions<E>,
        send: &mut dyn FnMut(Update) -> bool,
    ) -> bool {
        if !self.changed && !self.due(sessions) {
            return true;
        }
        let shown = send(update(sessions, self.answered, self.delivery));
        *self = Self {
            answered: false,
            delivery: Delivery::Delivered,
            changed: false,
            sent: sessions.described(),
            framed: Some(sessions.framed()),
        };
        shown
    }
}

async fn stopped<E: Engine + Clone>(
    sessions: &mut Sessions<E>,
    inbox: &mut Held<'_>,
    send: &mut dyn FnMut(Update) -> bool,
    progress: &mut Progress,
) -> bool {
    progress.answered |= inbox.withhold();
    loop {
        match sessions.halt().await {
            Halted::Waiting(until) => {
                let waited = inbox.wait(until).await;
                if waited == Waited::Closed {
                    return false;
                }
                progress.answered |= quietly(sessions, &waited);
            }
            Halted::Quit => {
                let quit = Update {
                    quit: true,
                    ..update(sessions, false, Delivery::Delivered)
                };
                send(quit);
                return false;
            }
            Halted::Reload(_) => {
                progress.delivery = Delivery::Delivered;
                progress.changed = true;
                if !sessions.asked() {
                    return true;
                }
                progress.answered |= inbox.withhold();
            }
        }
    }
}

async fn next<E: Engine + Clone>(
    sessions: &mut Sessions<E>,
    inbox: &mut Held<'_>,
    send: &mut dyn FnMut(Update) -> bool,
    progress: &mut Progress,
) -> Option<Waited> {
    let (mut ticked, mut woke) = (false, false);
    loop {
        (!sessions.asked() || stopped(sessions, inbox, send, progress).await).then_some(())?;
        if progress.due(sessions) {
            progress.send(sessions, send).then_some(())?;
        }
        if !ticked && !sessions.outdated() && sessions.overdue() {
            ticked = true;
            progress.changed = true;
            sessions.tick().await;
            continue;
        }
        if !woke && sessions.woken() && !sessions.late() {
            woke = true;
            sessions.wake().await;
            progress.changed |= progress.differs(sessions);
            continue;
        }
        if sessions.outdated() {
            if !inbox.postpones(sessions) {
                sessions.describe().await;
                progress.changed |= !progress.shown(sessions);
                continue;
            }
        } else {
            progress.send(sessions, send).then_some(())?;
        }
        let waited = inbox.wait(sessions.until()).await;
        if !sessions.asked() {
            return Some(waited);
        }
        progress.answered |= quietly(sessions, &waited);
    }
}

pub async fn serve<E: Engine + Clone>(
    mut sessions: Sessions<E>,
    inbox: &mut dyn Inbox,
    send: &mut dyn FnMut(Update) -> bool,
) {
    let mut progress = Progress {
        answered: false,
        delivery: Delivery::Delivered,
        changed: true,
        sent: None,
        framed: None,
    };
    let mut inbox = Held {
        inbox,
        kept: VecDeque::new(),
    };
    sessions.wake().await;
    while let Some(waited) = next(&mut sessions, &mut inbox, send, &mut progress).await {
        if let Waited::Message(message) = &waited
            && sessions.follow(message)
            && !send(update(&mut sessions, false, Delivery::Delivered))
        {
            return;
        }
        progress.answered = waited.input();
        progress.changed |= !matches!(
            waited,
            Waited::Message(Message::Drawn(_) | Message::Wake) | Waited::Timeout
        );
        match waited {
            Waited::Message(Message::Press(press)) => sessions.press(&press).await,
            Waited::Message(Message::Pointer(screen, pointed)) => {
                progress.delivery = sessions.point(screen, &pointed).await;
            }
            Waited::Message(Message::Resize(size)) => sessions.resize(size).await,
            Waited::Message(Message::Cell(cell)) => sessions.measure(cell),
            Waited::Message(Message::ImageArrived(image)) => sessions.image_arrived(&image).await,
            Waited::Message(Message::Wake) => {
                inbox.combine();
                sessions.wake().await;
                progress.changed |= progress.differs(&sessions);
            }
            Waited::Message(Message::Drawn(mark)) => {
                progress.changed |= sessions.drawn(mark).await && progress.differs(&sessions);
            }
            Waited::Message(Message::Stopping(_)) | Waited::Timeout => {}
            Waited::Closed => return,
        }
        if progress.answered && sessions.outdated() {
            sessions.describe().await;
        }
    }
}
