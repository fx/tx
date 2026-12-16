use std::sync::Arc;

use tx_plugin::Stopping;
pub use tx_ui::{Message, Update};

pub struct Window {
    pub(crate) link: Link,
    pub(crate) updates: async_channel::Receiver<Update>,
    pub(crate) stopping: Arc<Stopping>,
}

#[cfg(any(target_family = "wasm", test))]
fn taken(messages: &async_channel::Receiver<Message>) -> tx_ui::Waited {
    match messages.try_recv() {
        Ok(message) => tx_ui::Waited::Message(message),
        Err(async_channel::TryRecvError::Empty) => tx_ui::Waited::Timeout,
        Err(async_channel::TryRecvError::Closed) => tx_ui::Waited::Closed,
    }
}

#[cfg(test)]
mod tests {
    use tx_ui::{Message, Waited};

    use super::taken;

    #[test]
    fn the_web_take_hands_over_what_is_queued_without_waiting_and_then_reports_the_close() {
        let (sender, messages) = async_channel::unbounded();
        assert_eq!(taken(&messages), Waited::Timeout);
        sender.try_send(Message::Wake).expect("a wake-up is queued");
        sender
            .try_send(Message::Drawn(1))
            .expect("a mark is queued");
        assert_eq!(taken(&messages), Waited::Message(Message::Wake));
        assert_eq!(taken(&messages), Waited::Message(Message::Drawn(1)));
        assert_eq!(taken(&messages), Waited::Timeout);
        drop(sender);
        assert_eq!(taken(&messages), Waited::Closed);
    }
}

#[cfg(not(target_family = "wasm"))]
mod target {
    use std::{
        future::ready,
        rc::Rc,
        sync::{
            Arc,
            mpsc::{self, RecvTimeoutError, TryRecvError},
        },
        time::Duration,
    };

    use tx_plugin::{Engine, Listener, Notify, Stopping, block_on};
    use tx_ui::{Directory, Inbox, Message, Sessions, Start, Steady, Update, Waited, Waiting};

    use super::Window;

    pub struct Link(mpsc::Sender<Message>);

    impl Link {
        pub fn send(&self, message: Message) {
            drop(self.0.send(message));
        }
    }

    impl Window {
        #[must_use]
        pub fn into_channels(self) -> (mpsc::Sender<Message>, async_channel::Receiver<Update>) {
            (self.link.0, self.updates)
        }
    }

    pub struct Server {
        messages: mpsc::Receiver<Message>,
        frames: async_channel::Sender<Update>,
        wake: mpsc::Sender<Message>,
        _stopped: Listener,
    }

    impl Server {
        #[must_use]
        pub fn waker(&self) -> Notify {
            let wake = self.wake.clone();
            Arc::new(move || drop(wake.send(Message::Wake)))
        }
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

        fn take(&mut self) -> Waited {
            match self.0.try_recv() {
                Ok(message) => Waited::Message(message),
                Err(TryRecvError::Empty) => Waited::Timeout,
                Err(TryRecvError::Disconnected) => Waited::Closed,
            }
        }
    }

    #[must_use]
    pub fn channels(stopping: Arc<Stopping>) -> (Window, Server) {
        let (sender, messages) = mpsc::channel();
        let (frames, updates) = async_channel::unbounded();
        let told = sender.clone();
        let stopped: Listener = Arc::new(move |at| drop(told.send(Message::Stopping(at))));
        stopping.listen(&stopped);
        (
            Window {
                link: Link(sender.clone()),
                updates,
                stopping,
            },
            Server {
                messages,
                frames,
                wake: sender,
                _stopped: stopped,
            },
        )
    }

    pub fn serve<E: Engine + Clone>(
        engine: E,
        start: Start<E::Isolate>,
        directory: Box<dyn Directory>,
        server: Server,
    ) {
        let Server {
            messages, frames, ..
        } = server;
        let size = loop {
            match messages.recv() {
                Ok(Message::Resize(size)) => break size,
                Ok(_) => {}
                Err(_) => return,
            }
        };
        block_on(async {
            let clock = Rc::new(Steady::started());
            let sessions = Sessions::start(engine, start, clock, directory, size).await;
            tx_ui::serve(sessions, &mut Queue(messages), &mut |update| {
                frames.send_blocking(update).is_ok()
            })
            .await;
        });
    }

    #[cfg(test)]
    mod tests {
        use std::sync::mpsc;

        use tx_ui::{Inbox, Message, Waited};

        use super::Queue;

        #[test]
        fn a_take_hands_over_what_is_queued_without_waiting_and_then_reports_the_close() {
            let (sender, messages) = mpsc::channel();
            let mut queue = Queue(messages);
            assert_eq!(queue.take(), Waited::Timeout);
            sender.send(Message::Wake).expect("a wake-up is queued");
            sender.send(Message::Drawn(1)).expect("a mark is queued");
            assert_eq!(queue.take(), Waited::Message(Message::Wake));
            assert_eq!(queue.take(), Waited::Message(Message::Drawn(1)));
            assert_eq!(queue.take(), Waited::Timeout);
            drop(sender);
            assert_eq!(queue.take(), Waited::Closed);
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

    use std::sync::Arc;

    use tx_plugin::{Engine, Listener, Notify, Stopping};
    use tx_ui::{Clock, Directory, Inbox, Message, Sessions, Start, Update, Waited, Waiting};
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
        wake: async_channel::Sender<Message>,
        _stopped: Listener,
    }

    impl Server {
        #[must_use]
        pub fn waker(&self) -> Notify {
            let wake = self.wake.clone();
            Rc::new(move || drop(wake.try_send(Message::Wake)))
        }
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

        fn take(&mut self) -> Waited {
            super::taken(&self.0)
        }
    }

    #[must_use]
    pub fn channels(stopping: Arc<Stopping>) -> (Window, Server) {
        let (sender, messages) = async_channel::unbounded();
        let (frames, updates) = async_channel::unbounded();
        let told = sender.clone();
        let stopped: Listener = Arc::new(move |at| drop(told.try_send(Message::Stopping(at))));
        stopping.listen(&stopped);
        (
            Window {
                link: Link(sender.clone()),
                updates,
                stopping,
            },
            Server {
                messages,
                frames,
                wake: sender,
                _stopped: stopped,
            },
        )
    }

    pub async fn serve<E: Engine + Clone>(
        engine: E,
        start: Start<E::Isolate>,
        directory: Box<dyn Directory>,
        server: Server,
    ) {
        let Server {
            messages, frames, ..
        } = server;
        let size = loop {
            match messages.recv().await {
                Ok(Message::Resize(size)) => break size,
                Ok(_) => {}
                Err(_) => return,
            }
        };
        let performance = web_sys::window().and_then(|window| window.performance());
        let clock = Rc::new(Performance(performance));
        let sessions = Sessions::start(engine, start, clock, directory, size).await;
        tx_ui::serve(sessions, &mut Queue(messages), &mut |update| {
            frames.try_send(update).is_ok()
        })
        .await;
    }
}

pub use target::{Link, Server, channels, serve};
