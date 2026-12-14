use std::{future::Future, pin::Pin, time::Duration};

use tx_plugin::{Engine, Plugin};

use crate::{Frame, Input, Pointed, Press, Sessions, Size};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Press(Press),
    Pointer(Pointed),
    Resize(Size),
    ImageArrived,
    Wake,
}

impl From<Input> for Message {
    fn from(input: Input) -> Self {
        match input {
            Input::Press(press) => Self::Press(press),
            Input::Pointer(pointed) => Self::Pointer(pointed),
        }
    }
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
    pub clipboard: Option<String>,
    pub held: bool,
    pub withheld: bool,
}

impl Update {
    #[must_use]
    pub fn merged(self, newer: Self) -> Self {
        Self {
            answered: self.answered || newer.answered,
            clipboard: newer.clipboard.or(self.clipboard),
            withheld: self.withheld || newer.withheld,
            ..newer
        }
    }
}

pub async fn serve<E: Engine + Clone>(
    mut sessions: Sessions<E>,
    inbox: &mut dyn Inbox,
    send: &mut dyn FnMut(Update) -> bool,
) {
    let mut answered = false;
    let mut withheld = false;
    sessions.wake().await;
    loop {
        let update = Update {
            frame: sessions.frame().clone(),
            answered,
            plugin: sessions.plugin().cloned(),
            clipboard: sessions.clipboard(),
            held: sessions.holds_pointer(),
            withheld,
        };
        if !send(update) {
            return;
        }
        let waited = inbox.wait(sessions.until()).await;
        answered = matches!(
            waited,
            Waited::Message(Message::Press(_) | Message::Pointer(_))
        );
        withheld = false;
        match waited {
            Waited::Message(Message::Press(press)) => sessions.press(&press).await,
            Waited::Message(Message::Pointer(pointed)) => {
                withheld = !sessions.point(&pointed).await;
            }
            Waited::Message(Message::Resize(size)) => sessions.resize(size).await,
            Waited::Message(Message::ImageArrived) => sessions.image_arrived().await,
            Waited::Message(Message::Wake) => sessions.wake().await,
            Waited::Timeout => {}
            Waited::Closed => return,
        }
        if sessions.overdue() {
            sessions.tick().await;
        }
    }
}
