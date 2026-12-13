use std::{future::Future, pin::Pin, time::Duration};

use tx_plugin::{Engine, Plugin};

use crate::{Frame, Press, Sessions, Size};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Press(Press),
    Resize(Size),
    ImageArrived,
    Wake,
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
}

pub async fn serve<E: Engine + Clone>(
    mut sessions: Sessions<E>,
    inbox: &mut dyn Inbox,
    send: &mut dyn FnMut(Update) -> bool,
) {
    let mut answered = false;
    sessions.wake().await;
    loop {
        let update = Update {
            frame: sessions.frame().clone(),
            answered,
            plugin: sessions.plugin().cloned(),
            clipboard: sessions.clipboard(),
        };
        if !send(update) {
            return;
        }
        let waited = inbox.wait(sessions.until()).await;
        answered = matches!(waited, Waited::Message(Message::Press(_)));
        match waited {
            Waited::Message(Message::Press(press)) => sessions.press(&press).await,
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
