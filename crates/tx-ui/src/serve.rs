use std::{future::Future, pin::Pin, time::Duration};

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

pub type Waiting<'a> = Pin<Box<dyn Future<Output = Waited> + 'a>>;

pub trait Inbox {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_>;

    fn take(&mut self) -> Waited {
        Waited::Timeout
    }
}

struct Held<'a> {
    inbox: &'a mut dyn Inbox,
    kept: Option<Waited>,
}

impl Held<'_> {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
        match self.kept.take() {
            Some(waited) => Box::pin(std::future::ready(waited)),
            None => self.inbox.wait(timeout),
        }
    }

    fn combine(&mut self) {
        loop {
            match self.inbox.take() {
                Waited::Message(Message::Wake) => {}
                Waited::Timeout => return,
                waited => {
                    self.kept = Some(waited);
                    return;
                }
            }
        }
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
        quit: false,
    }
}

fn quietly<E: Engine + Clone>(sessions: &mut Sessions<E>, waited: &Waited) -> bool {
    match waited {
        Waited::Message(Message::Resize(size)) => sessions.resized(*size),
        Waited::Message(Message::Cell(cell)) => sessions.measure(*cell),
        _ => {}
    }
    matches!(
        waited,
        Waited::Message(Message::Press(_) | Message::Pointer(..))
    )
}

struct Progress {
    answered: bool,
    delivery: Delivery,
    changed: bool,
}

async fn stopped<E: Engine + Clone>(
    sessions: &mut Sessions<E>,
    inbox: &mut Held<'_>,
    send: &mut dyn FnMut(Update) -> bool,
    progress: &mut Progress,
) -> bool {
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
                return true;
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
    loop {
        (!sessions.asked() || stopped(sessions, inbox, send, progress).await).then_some(())?;
        let shown =
            !progress.changed || send(update(sessions, progress.answered, progress.delivery));
        shown.then_some(())?;
        let waited = inbox.wait(sessions.until()).await;
        if !sessions.asked() {
            return Some(waited);
        }
        progress.answered |= quietly(sessions, &waited);
        progress.changed = false;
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
    };
    let mut inbox = Held { inbox, kept: None };
    sessions.wake().await;
    while let Some(waited) = next(&mut sessions, &mut inbox, send, &mut progress).await {
        if let Waited::Message(message) = &waited
            && sessions.follow(message)
            && !send(update(&mut sessions, false, Delivery::Delivered))
        {
            return;
        }
        progress.answered = matches!(
            waited,
            Waited::Message(Message::Press(_) | Message::Pointer(..))
        );
        progress.delivery = Delivery::Delivered;
        progress.changed = true;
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
            }
            Waited::Message(Message::Drawn(mark)) => {
                progress.changed = sessions.drawn(mark).await;
            }
            Waited::Message(Message::Stopping(_)) | Waited::Timeout => {}
            Waited::Closed => return,
        }
        if sessions.woken() {
            progress.changed = true;
            sessions.wake().await;
        }
        if sessions.overdue() {
            progress.changed = true;
            sessions.tick().await;
        }
    }
}
