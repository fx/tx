pub use tx_ui::{Message, Update};

pub struct Window {
    pub(crate) link: Link,
    pub(crate) updates: async_channel::Receiver<Update>,
}

#[cfg(not(target_family = "wasm"))]
mod target {
    use std::{
        future::ready,
        rc::Rc,
        sync::mpsc::{self, RecvTimeoutError},
        time::Duration,
    };

    use tx_plugin::{Engine, block_on};
    use tx_ui::{Inbox, Message, Sessions, Start, Steady, Update, Waited, Waiting};

    use super::Window;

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

    struct Queue(mpsc::Receiver<Message>);

    impl Inbox for Queue {
        fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
            let received = match timeout {
                Some(timeout) => self.0.recv_timeout(timeout),
                None => self.0.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let waited = match received {
                Ok(message) => Waited::Message(message),
                Err(RecvTimeoutError::Timeout) => Waited::Timeout,
                Err(RecvTimeoutError::Disconnected) => Waited::Closed,
            };
            Box::pin(ready(waited))
        }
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
        block_on(async {
            let clock = Rc::new(Steady::started());
            let sessions = Sessions::start(engine, start, clock, size).await;
            tx_ui::serve(sessions, &mut Queue(messages), &mut |update| {
                frames.send_blocking(update).is_ok()
            })
            .await;
        });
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
    use tx_ui::{Clock, Inbox, Message, Sessions, Start, Update, Waited, Waiting};
    use wasm_bindgen_futures::JsFuture;

    use super::Window;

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

    async fn waited(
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

    struct Queue(async_channel::Receiver<Message>);

    impl Inbox for Queue {
        fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
            Box::pin(waited(&self.0, timeout))
        }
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
        let performance = web_sys::window().and_then(|window| window.performance());
        let clock = Rc::new(Performance(performance));
        let sessions = Sessions::start(engine, start, clock, size).await;
        tx_ui::serve(sessions, &mut Queue(messages), &mut |update| {
            frames.try_send(update).is_ok()
        })
        .await;
    }
}

pub use target::{Link, Server, channels, serve};
