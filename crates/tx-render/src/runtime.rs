use tx_plugin::{Engine, Plugin};
use tx_ui::{Frame, Press, Sessions, Size};

pub enum Message {
    Press(Press),
    Resize(Size),
    ImageArrived,
}

pub struct Update {
    pub frame: Frame,
    pub answered: bool,
    pub plugin: Option<Plugin>,
}

fn update<E: Engine + Clone>(sessions: &Sessions<E>, answered: bool) -> Update {
    Update {
        frame: sessions.frame().clone(),
        answered,
        plugin: sessions.plugin().cloned(),
    }
}

async fn handle<E: Engine + Clone>(sessions: &mut Sessions<E>, message: Message) -> bool {
    let answered = matches!(message, Message::Press(_));
    match message {
        Message::Press(press) => sessions.press(&press).await,
        Message::Resize(size) => sessions.resize(size).await,
        Message::ImageArrived => sessions.image_arrived().await,
    }
    answered
}

pub struct Window {
    pub(crate) link: Link,
    pub(crate) updates: async_channel::Receiver<Update>,
}

#[cfg(not(target_family = "wasm"))]
mod target {
    use std::sync::mpsc;

    use tx_plugin::{Engine, block_on};
    use tx_ui::{Sessions, Start};

    use super::{Message, Update, Window, handle, update};

    pub struct Link(mpsc::Sender<Message>);

    impl Link {
        pub fn send(&self, message: Message) {
            drop(self.0.send(message));
        }
    }

    pub struct Server {
        messages: mpsc::Receiver<Message>,
        frames: async_channel::Sender<Update>,
    }

    #[must_use]
    pub fn channels() -> (Window, Server) {
        let (sender, messages) = mpsc::channel();
        let (frames, updates) = async_channel::unbounded();
        (
            Window {
                link: Link(sender),
                updates,
            },
            Server { messages, frames },
        )
    }

    pub fn serve<E: Engine + Clone>(engine: E, start: Start<E::Isolate>, server: Server) {
        let Server { messages, frames } = server;
        let size = loop {
            match messages.recv() {
                Ok(Message::Resize(size)) => break size,
                Ok(_) => {}
                Err(_) => return,
            }
        };
        let mut sessions = block_on(Sessions::start(engine, start, size));
        if frames.send_blocking(update(&sessions, false)).is_err() {
            return;
        }
        for message in messages {
            let answered = block_on(handle(&mut sessions, message));
            if frames.send_blocking(update(&sessions, answered)).is_err() {
                return;
            }
        }
    }
}

#[cfg(target_family = "wasm")]
mod target {
    use tx_plugin::Engine;
    use tx_ui::{Sessions, Start};

    use super::{Message, Update, Window, handle, update};

    pub struct Link(async_channel::Sender<Message>);

    impl Link {
        pub fn send(&self, message: Message) {
            drop(self.0.try_send(message));
        }
    }

    pub struct Server {
        messages: async_channel::Receiver<Message>,
        frames: async_channel::Sender<Update>,
    }

    #[must_use]
    pub fn channels() -> (Window, Server) {
        let (sender, messages) = async_channel::unbounded();
        let (frames, updates) = async_channel::unbounded();
        (
            Window {
                link: Link(sender),
                updates,
            },
            Server { messages, frames },
        )
    }

    pub async fn serve<E: Engine + Clone>(engine: E, start: Start<E::Isolate>, server: Server) {
        let Server { messages, frames } = server;
        let size = loop {
            match messages.recv().await {
                Ok(Message::Resize(size)) => break size,
                Ok(_) => {}
                Err(_) => return,
            }
        };
        let mut sessions = Sessions::start(engine, start, size).await;
        if frames.send(update(&sessions, false)).await.is_err() {
            return;
        }
        while let Ok(message) = messages.recv().await {
            let answered = handle(&mut sessions, message).await;
            if frames.send(update(&sessions, answered)).await.is_err() {
                return;
            }
        }
    }
}

pub use target::{Link, Server, channels, serve};
