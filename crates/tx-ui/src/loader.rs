use std::collections::HashMap;

use tx_plugin::{Origins, Pictures, Received, Transfer};

use crate::{
    Dimensions, Picture, Request,
    picture::shrunk,
    remote::{Command, Decode, Remote, Shown},
};

#[derive(Debug)]
enum Event {
    Received(u64, String, Received),
    Decoded(u64, u64, Result<Picture, String>),
}

#[cfg(not(target_family = "wasm"))]
mod mail {
    use std::{
        sync::{
            Arc,
            mpsc::{self, Receiver, Sender},
        },
        thread,
    };

    use super::{Decode, Event, shrunk};

    pub type Wake = Arc<dyn Fn() + Send + Sync>;

    pub struct Mail {
        sender: Sender<Event>,
        receiver: Receiver<Event>,
        decoder: Sender<(u64, Decode)>,
        wake: Wake,
    }

    impl Mail {
        pub fn new(wake: Wake) -> Self {
            let (sender, receiver) = mpsc::channel();
            let (decoder, jobs) = mpsc::channel::<(u64, Decode)>();
            let finished = sender.clone();
            let woken = Arc::clone(&wake);
            thread::spawn(move || {
                for (epoch, job) in jobs {
                    let request = &job.request;
                    let picture = shrunk(&job.bytes, job.stated, request.width, request.height);
                    drop(finished.send(Event::Decoded(epoch, job.ticket, picture)));
                    woken();
                }
            });
            Self {
                sender,
                receiver,
                decoder,
                wake,
            }
        }

        pub fn poster(&self) -> impl Fn(Event) + Send + 'static {
            let sender = self.sender.clone();
            let wake = Arc::clone(&self.wake);
            move |event| {
                drop(sender.send(event));
                wake();
            }
        }

        pub fn decode(&self, epoch: u64, decode: Decode) {
            drop(self.decoder.send((epoch, decode)));
        }

        pub fn next(&self) -> Option<Event> {
            self.receiver.try_recv().ok()
        }
    }
}

#[cfg(target_family = "wasm")]
mod mail {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

    use super::{Decode, Event, shrunk};

    pub type Wake = Arc<dyn Fn()>;

    pub struct Mail {
        events: Rc<RefCell<VecDeque<Event>>>,
        wake: Wake,
    }

    impl Mail {
        pub fn new(wake: Wake) -> Self {
            Self {
                events: Rc::default(),
                wake,
            }
        }

        pub fn poster(&self) -> impl Fn(Event) + 'static {
            let events = Rc::clone(&self.events);
            let wake = Arc::clone(&self.wake);
            move |event| {
                events.borrow_mut().push_back(event);
                wake();
            }
        }

        pub fn decode(&self, epoch: u64, decode: Decode) {
            let post = self.poster();
            wasm_bindgen_futures::spawn_local(async move {
                let request = &decode.request;
                let picture = shrunk(&decode.bytes, decode.stated, request.width, request.height);
                post(Event::Decoded(epoch, decode.ticket, picture));
            });
        }

        pub fn next(&self) -> Option<Event> {
            self.events.borrow_mut().pop_front()
        }
    }
}

pub use mail::Wake;

pub struct Loader {
    remote: Remote,
    pictures: Result<Pictures, String>,
    images: Origins,
    transfers: HashMap<String, Transfer>,
    mail: mail::Mail,
    epoch: u64,
    arrivals: Vec<(String, Option<Dimensions>)>,
}

impl Loader {
    #[must_use]
    pub fn new(pictures: Result<Pictures, String>, images: Origins, wake: Wake) -> Self {
        Self {
            remote: Remote::default(),
            pictures,
            images,
            transfers: HashMap::new(),
            mail: mail::Mail::new(wake),
            epoch: 0,
            arrivals: Vec::new(),
        }
    }

    pub fn want(&mut self, wanted: &[Request]) {
        let commands = self.remote.want(wanted);
        self.run(commands);
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Some(event) = self.mail.next() {
            let commands = match event {
                Event::Received(epoch, url, received) if epoch == self.epoch => {
                    self.transfers.remove(&url);
                    self.remote.received(&url, received)
                }
                Event::Decoded(epoch, ticket, picture) if epoch == self.epoch => {
                    self.remote.decoded(ticket, picture)
                }
                Event::Received(..) | Event::Decoded(..) => continue,
            };
            changed = true;
            self.run(commands);
        }
        changed
    }

    pub fn arrivals(&mut self) -> Vec<(String, Option<Dimensions>)> {
        std::mem::take(&mut self.arrivals)
    }

    #[must_use]
    pub fn state(&self, request: &Request) -> Shown<'_> {
        self.remote.state(request)
    }

    #[must_use]
    pub fn remote(&self) -> &Remote {
        &self.remote
    }

    #[must_use]
    pub fn transfers(&self) -> usize {
        self.transfers.len()
    }

    pub fn reset(&mut self) {
        self.epoch += 1;
        let commands = self.remote.reset();
        self.run(commands);
        self.arrivals.clear();
    }

    fn run(&mut self, commands: Vec<Command>) {
        for command in commands {
            match command {
                Command::Start(url) => self.start(url),
                Command::Cancel(url) => drop(self.transfers.remove(&url)),
                Command::Decode(decode) => self.mail.decode(self.epoch, decode),
                Command::Arrived(url, size) => self.arrivals.push((url, size)),
            }
        }
    }

    fn start(&mut self, url: String) {
        let post = self.mail.poster();
        let epoch = self.epoch;
        match &self.pictures {
            Ok(pictures) => {
                let named = url.clone();
                let transfer = pictures.transfer(&url, &self.images, move |received| {
                    post(Event::Received(epoch, named, received));
                });
                self.transfers.insert(url, transfer);
            }
            Err(reason) => post(Event::Received(epoch, url, Err(reason.clone()))),
        }
    }
}
