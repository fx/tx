use std::time::Duration;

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

enum Waited {
    Message(Message),
    Timeout,
    Closed,
}

fn update<E: Engine + Clone>(sessions: &Sessions<E>, answered: bool) -> Update {
    Update {
        frame: sessions.frame().clone(),
        answered,
        plugin: sessions.plugin().cloned(),
    }
}

async fn handle<E: Engine + Clone>(sessions: &mut Sessions<E>, waited: Waited) -> Option<bool> {
    let answered = matches!(waited, Waited::Message(Message::Press(_)));
    match waited {
        Waited::Message(Message::Press(press)) => sessions.press(&press).await,
        Waited::Message(Message::Resize(size)) => sessions.resize(size).await,
        Waited::Message(Message::ImageArrived) => sessions.image_arrived().await,
        Waited::Timeout => sessions.tick().await,
        Waited::Closed => return None,
    }
    Some(answered)
}

fn until(due: Duration, now: Duration) -> Duration {
    due.saturating_sub(now)
}

pub struct Window {
    pub(crate) link: Link,
    pub(crate) updates: async_channel::Receiver<Update>,
}

#[cfg(not(target_family = "wasm"))]
mod target {
    use std::{
        rc::Rc,
        sync::mpsc::{self, RecvTimeoutError},
    };

    use tx_plugin::{Engine, block_on};
    use tx_ui::{Clock, Sessions, Start, Steady};

    use super::{Message, Update, Waited, Window, handle, until, update};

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
        let clock = Rc::new(Steady::started());
        let shared: Rc<dyn Clock> = clock.clone();
        let mut sessions = block_on(Sessions::start(engine, start, shared, size));
        if frames.send_blocking(update(&sessions, false)).is_err() {
            return;
        }
        loop {
            let received = match sessions.due() {
                Some(due) => messages.recv_timeout(until(due, clock.now())),
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let waited = match received {
                Ok(message) => Waited::Message(message),
                Err(RecvTimeoutError::Timeout) => Waited::Timeout,
                Err(RecvTimeoutError::Disconnected) => Waited::Closed,
            };
            let Some(answered) = block_on(handle(&mut sessions, waited)) else {
                return;
            };
            if frames.send_blocking(update(&sessions, answered)).is_err() {
                return;
            }
        }
    }
}

#[cfg(target_family = "wasm")]
mod target {
    use std::{
        future::{Future, poll_fn},
        pin::pin,
        rc::Rc,
        task::Poll,
        time::Duration,
    };

    use tx_plugin::Engine;
    use tx_ui::{Clock, Sessions, Start};
    use wasm_bindgen_futures::JsFuture;

    use super::{Message, Update, Waited, Window, handle, until, update};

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

    struct Performance(Option<web_sys::Performance>);

    impl Clock for Performance {
        fn now(&self) -> Duration {
            let milliseconds = self.0.as_ref().map_or(0.0, web_sys::Performance::now);
            Duration::from_secs_f64(milliseconds.max(0.0) / 1000.0)
        }
    }

    async fn sleep(duration: Duration) {
        let milliseconds = i32::try_from(duration.as_millis()).unwrap_or(i32::MAX);
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            if let Some(window) = web_sys::window() {
                drop(
                    window.set_timeout_with_callback_and_timeout_and_arguments_0(
                        &resolve,
                        milliseconds,
                    ),
                );
            }
        });
        drop(JsFuture::from(promise).await);
    }

    async fn wait(
        messages: &async_channel::Receiver<Message>,
        timeout: Option<Duration>,
    ) -> Waited {
        let Some(timeout) = timeout else {
            return messages
                .recv()
                .await
                .map_or(Waited::Closed, Waited::Message);
        };
        let mut received = pin!(messages.recv());
        let mut timer = pin!(sleep(timeout));
        poll_fn(|context| {
            if let Poll::Ready(received) = received.as_mut().poll(context) {
                return Poll::Ready(received.map_or(Waited::Closed, Waited::Message));
            }
            timer.as_mut().poll(context).map(|()| Waited::Timeout)
        })
        .await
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
        let performance = web_sys::window().and_then(|window| window.performance());
        let clock = Rc::new(Performance(performance));
        let shared: Rc<dyn Clock> = clock.clone();
        let mut sessions = Sessions::start(engine, start, shared, size).await;
        if frames.send(update(&sessions, false)).await.is_err() {
            return;
        }
        loop {
            let timeout = sessions.due().map(|due| until(due, clock.now()));
            let waited = wait(&messages, timeout).await;
            let Some(answered) = handle(&mut sessions, waited).await else {
                return;
            };
            if frames.send(update(&sessions, answered)).await.is_err() {
                return;
            }
        }
    }
}

pub use target::{Link, Server, channels, serve};
