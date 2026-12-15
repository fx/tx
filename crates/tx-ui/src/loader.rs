use std::collections::HashMap;

use tx_plugin::{Origins, Pictures, Received, Transfer};

use crate::{
    Dimensions, Picture, Request,
    picture::{UNDRAWABLE, shrunk},
    remote::{Command, Decode, Remote, Shown},
};

type Shrunk<T> = Result<(T, u64), String>;

pub type Convert<T> = fn(Picture) -> Option<T>;

#[derive(Debug)]
enum Event<T> {
    Received(u64, String, Received),
    Decoded(u64, u64, Shrunk<T>),
}

fn converted<T>(decode: &Decode, convert: Convert<T>) -> Shrunk<T> {
    let request = &decode.request;
    let picture = shrunk(&decode.bytes, decode.stated, request.width, request.height)?;
    let cost = u64::from(picture.width) * u64::from(picture.height) * 4;
    let picture = convert(picture).ok_or_else(|| String::from(UNDRAWABLE))?;
    Ok((picture, cost))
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

    use super::{Convert, Decode, Event, converted};

    pub type Wake = Arc<dyn Fn() + Send + Sync>;

    pub struct Mail<T> {
        sender: Sender<Event<T>>,
        receiver: Receiver<Event<T>>,
        decoder: Sender<(u64, Decode)>,
        wake: Wake,
    }

    impl<T: Send + 'static> Mail<T> {
        pub fn new(wake: Wake, convert: Convert<T>) -> Self {
            let (sender, receiver) = mpsc::channel();
            let (decoder, jobs) = mpsc::channel::<(u64, Decode)>();
            let finished = sender.clone();
            let woken = Arc::clone(&wake);
            thread::spawn(move || {
                for (epoch, job) in jobs {
                    let picture = converted(&job, convert);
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

        pub fn poster(&self) -> impl Fn(Event<T>) + Send + 'static {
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

        pub fn next(&self) -> Option<Event<T>> {
            self.receiver.try_recv().ok()
        }
    }
}

#[cfg(target_family = "wasm")]
mod mail {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

    use super::{Convert, Decode, Event, converted};

    pub type Wake = Arc<dyn Fn()>;

    pub struct Mail<T> {
        events: Rc<RefCell<VecDeque<Event<T>>>>,
        wake: Wake,
        convert: Convert<T>,
    }

    impl<T: 'static> Mail<T> {
        pub fn new(wake: Wake, convert: Convert<T>) -> Self {
            Self {
                events: Rc::default(),
                wake,
                convert,
            }
        }

        pub fn poster(&self) -> impl Fn(Event<T>) + 'static {
            let events = Rc::clone(&self.events);
            let wake = Arc::clone(&self.wake);
            move |event| {
                events.borrow_mut().push_back(event);
                wake();
            }
        }

        pub fn decode(&self, epoch: u64, decode: Decode) {
            let post = self.poster();
            let convert = self.convert;
            wasm_bindgen_futures::spawn_local(async move {
                post(Event::Decoded(
                    epoch,
                    decode.ticket,
                    converted(&decode, convert),
                ));
            });
        }

        pub fn next(&self) -> Option<Event<T>> {
            self.events.borrow_mut().pop_front()
        }
    }
}

pub use mail::Wake;

#[cfg(not(target_family = "wasm"))]
pub trait Drawable: Send + 'static {}
#[cfg(not(target_family = "wasm"))]
impl<T: Send + 'static> Drawable for T {}
#[cfg(target_family = "wasm")]
pub trait Drawable: 'static {}
#[cfg(target_family = "wasm")]
impl<T: 'static> Drawable for T {}

pub struct Loader<T> {
    remote: Remote<T>,
    pictures: Result<Pictures, String>,
    images: Origins,
    transfers: HashMap<String, (u64, Option<Transfer>)>,
    serial: u64,
    mail: mail::Mail<T>,
    epoch: u64,
    arrivals: Vec<(String, Option<Dimensions>)>,
}

impl<T: Drawable> Loader<T> {
    #[must_use]
    pub fn new(
        pictures: Result<Pictures, String>,
        images: Origins,
        wake: Wake,
        convert: Convert<T>,
    ) -> Self {
        Self {
            remote: Remote::default(),
            pictures,
            images,
            transfers: HashMap::new(),
            serial: 0,
            mail: mail::Mail::new(wake, convert),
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
                Event::Received(serial, url, received)
                    if self
                        .transfers
                        .get(&url)
                        .is_some_and(|(current, _)| *current == serial) =>
                {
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
    pub fn state(&self, request: &Request) -> Shown<'_, T> {
        self.remote.state(request)
    }

    #[must_use]
    pub fn remote(&self) -> &Remote<T> {
        &self.remote
    }

    #[must_use]
    pub fn transfers(&self) -> usize {
        self.transfers
            .values()
            .filter(|(_, transfer)| transfer.is_some())
            .count()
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
        self.serial += 1;
        let serial = self.serial;
        let transfer = match &self.pictures {
            Ok(pictures) => {
                let named = url.clone();
                Some(pictures.transfer(&url, &self.images, move |received| {
                    post(Event::Received(serial, named, received));
                }))
            }
            Err(reason) => {
                post(Event::Received(serial, url.clone(), Err(reason.clone())));
                None
            }
        };
        self.transfers.insert(url, (serial, transfer));
    }
}
