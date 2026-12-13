use gpui::App;
use tx_plugin::Engine;
use tx_ui::{Frame, Launch, Press, Session, Size};

pub enum Message {
    Press(Press),
    Resize(Size),
    ImageArrived,
}

pub struct Update {
    pub frame: Frame,
    pub answered: bool,
}

fn update<E: Engine>(session: &Session<E>, answered: bool) -> Update {
    Update {
        frame: session.frame().clone(),
        answered,
    }
}

#[cfg(not(target_family = "wasm"))]
mod target {
    use std::{sync::mpsc, thread};

    use gpui::App;
    use tx_plugin::{Desktop, Limits, block_on};
    use tx_ui::{Inert, Launch, Session, Size};

    use super::{Message, Update, update};

    const STACK: usize = 64 * 1024 * 1024;

    pub struct Link(mpsc::Sender<Message>);

    impl Link {
        pub fn send(&self, message: Message) {
            drop(self.0.send(message));
        }
    }

    pub fn spawn(launch: Launch, size: Size, _: &App) -> (Link, async_channel::Receiver<Update>) {
        let (sender, messages) = mpsc::channel();
        let (frames, updates) = async_channel::unbounded();
        let started = thread::Builder::new()
            .name(String::from("tx-plugin"))
            .stack_size(STACK)
            .spawn(move || {
                let engine = Desktop::new(env!("CARGO_PKG_VERSION"), Limits::default());
                let mut session = block_on(Session::open(engine, launch, Box::new(Inert), size));
                if frames.send_blocking(update(&session, false)).is_err() {
                    return;
                }
                for message in messages {
                    let answered = matches!(message, Message::Press(_));
                    match message {
                        Message::Press(press) => block_on(session.press(&press)),
                        Message::Resize(size) => block_on(session.resize(size)),
                        Message::ImageArrived => block_on(session.image_arrived()),
                    }
                    if frames.send_blocking(update(&session, answered)).is_err() {
                        return;
                    }
                }
            });
        if let Err(error) = started {
            eprintln!("tx: cannot start the plugin: {error}");
        }
        (Link(sender), updates)
    }
}

#[cfg(target_family = "wasm")]
mod target {
    use gpui::App;
    use tx_plugin::{Limits, Web};
    use tx_ui::{Inert, Launch, Session, Size};

    use super::{Message, Update, update};

    pub struct Link(async_channel::Sender<Message>);

    impl Link {
        pub fn send(&self, message: Message) {
            drop(self.0.try_send(message));
        }
    }

    pub fn spawn(launch: Launch, size: Size, cx: &App) -> (Link, async_channel::Receiver<Update>) {
        let (sender, messages) = async_channel::unbounded();
        let (frames, updates) = async_channel::unbounded();
        cx.foreground_executor()
            .spawn(async move {
                let engine = Web::new(env!("CARGO_PKG_VERSION"), Limits::default());
                let mut session = Session::open(engine, launch, Box::new(Inert), size).await;
                if frames.send(update(&session, false)).await.is_err() {
                    return;
                }
                while let Ok(message) = messages.recv().await {
                    let answered = matches!(message, Message::Press(_));
                    match message {
                        Message::Press(press) => session.press(&press).await,
                        Message::Resize(size) => session.resize(size).await,
                        Message::ImageArrived => session.image_arrived().await,
                    }
                    if frames.send(update(&session, answered)).await.is_err() {
                        return;
                    }
                }
            })
            .detach();
        (Link(sender), updates)
    }
}

pub use target::Link;

pub fn spawn(launch: Launch, size: Size, cx: &App) -> (Link, async_channel::Receiver<Update>) {
    target::spawn(launch, size, cx)
}
