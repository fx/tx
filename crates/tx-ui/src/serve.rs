use std::{future::Future, pin::Pin, time::Duration};

use tx_plugin::{Engine, Halted, Plugin};

use crate::{Arrival, Delivery, Dimensions, Frame, Pointed, Press, Reach, Screen, Sessions, Size};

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub frame: Frame,
    pub answered: bool,
    pub plugin: Option<Plugin>,
    pub run: Option<u64>,
    pub clipboard: Option<String>,
    pub open: Vec<String>,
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
        reach: Reach {
            screen: sessions.screen(),
            held: sessions.holds_pointer(),
            withheld: delivery == Delivery::Withheld,
            behind: delivery == Delivery::Behind,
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

async fn stopped<E: Engine + Clone>(
    sessions: &mut Sessions<E>,
    inbox: &mut dyn Inbox,
    send: &mut dyn FnMut(Update) -> bool,
    answered: &mut bool,
) -> bool {
    loop {
        match sessions.halt().await {
            Halted::Waiting(until) => {
                let waited = inbox.wait(until).await;
                if waited == Waited::Closed {
                    return false;
                }
                *answered |= quietly(sessions, &waited);
            }
            Halted::Quit => {
                let quit = Update {
                    quit: true,
                    ..update(sessions, false, Delivery::Delivered)
                };
                send(quit);
                return false;
            }
            Halted::Reload(_) => return true,
        }
    }
}

pub async fn serve<E: Engine + Clone>(
    mut sessions: Sessions<E>,
    inbox: &mut dyn Inbox,
    send: &mut dyn FnMut(Update) -> bool,
) {
    let mut answered = false;
    let mut delivery = Delivery::Delivered;
    let mut changed = true;
    sessions.wake().await;
    loop {
        if sessions.asked() {
            if !stopped(&mut sessions, inbox, send, &mut answered).await {
                return;
            }
            delivery = Delivery::Delivered;
            changed = true;
        }
        if changed && !send(update(&mut sessions, answered, delivery)) {
            return;
        }
        let waited = inbox.wait(sessions.until()).await;
        if sessions.asked() {
            answered |= quietly(&mut sessions, &waited);
            changed = false;
            continue;
        }
        if let Waited::Message(message) = &waited
            && sessions.follow(message)
            && !send(update(&mut sessions, false, Delivery::Delivered))
        {
            return;
        }
        answered = matches!(
            waited,
            Waited::Message(Message::Press(_) | Message::Pointer(..))
        );
        delivery = Delivery::Delivered;
        changed = true;
        match waited {
            Waited::Message(Message::Press(press)) => sessions.press(&press).await,
            Waited::Message(Message::Pointer(screen, pointed)) => {
                delivery = sessions.point(screen, &pointed).await;
            }
            Waited::Message(Message::Resize(size)) => sessions.resize(size).await,
            Waited::Message(Message::Cell(cell)) => sessions.measure(cell),
            Waited::Message(Message::ImageArrived(image)) => sessions.image_arrived(&image).await,
            Waited::Message(Message::Wake) => sessions.wake().await,
            Waited::Message(Message::Drawn(mark)) => changed = sessions.drawn(mark).await,
            Waited::Message(Message::Stopping(_)) | Waited::Timeout => {}
            Waited::Closed => return,
        }
        if sessions.woken() {
            changed = true;
            sessions.wake().await;
        }
        if sessions.overdue() {
            changed = true;
            sessions.tick().await;
        }
    }
}
