mod client;
mod connection;
mod driver;
mod protocol;
mod socket;

use std::{
    ffi::OsString,
    os::unix::net::UnixListener,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, mpsc},
};

pub use client::{PATIENCE, send};
pub use connection::{BOUNDS, Bounds, Replies, accept};
pub use driver::{Driver, Event, Flow, START, forward, run};
pub use protocol::{
    Command, LINE_BOUND, MOST, QUIET, Reply, SIDE_BOUND, Status, WAIT_BOUND, escape, line, most,
    parse, unescape,
};
pub use socket::{Bound, Kind, MODE, Step, acceptable, admitted, replaceable, temporary};
use tx_plugin::Stopping;
use tx_ui::{Clock, Message, Update};

pub const USAGE: &str = "usage: tx drive serve <socket> [<plugin> [arguments...]]
       tx drive send <socket> <command> [arguments...]

serve runs tx [<plugin> [arguments...]] without a window and takes commands on a Unix socket at
<socket>, in a directory only you can write; send sends one command to it and prints the reply.

commands: key <name> [ctrl] [alt] [shift] [meta], type <text>, paste <text>, size <columns> <rows>,
screen, wait [<quiet> [<most>]], stats, effects, quit";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    Help,
    Usage,
    Unreadable,
    Serve {
        socket: PathBuf,
        rest: Vec<OsString>,
    },
    Send {
        socket: PathBuf,
        command: Vec<String>,
    },
}

#[must_use]
pub fn invocation(arguments: &[OsString]) -> Invocation {
    let (Some(verb), socket, rest) = (
        arguments.first().and_then(|verb| verb.to_str()),
        arguments.get(1),
        arguments.get(2..).unwrap_or_default(),
    ) else {
        return Invocation::Usage;
    };
    match (verb, socket) {
        ("--help" | "-h" | "help", None) => Invocation::Help,
        ("serve", Some(socket)) => Invocation::Serve {
            socket: PathBuf::from(socket),
            rest: rest.to_vec(),
        },
        ("send", Some(socket)) if !rest.is_empty() => rest
            .iter()
            .map(|argument| argument.to_str().map(str::to_owned))
            .collect::<Option<Vec<String>>>()
            .map_or(Invocation::Unreadable, |command| Invocation::Send {
                socket: PathBuf::from(socket),
                command,
            }),
        _ => Invocation::Usage,
    }
}

#[must_use]
pub fn user() -> u32 {
    rustix::process::geteuid().as_raw()
}

pub fn drive(
    listener: UnixListener,
    channels: (mpsc::Sender<Message>, async_channel::Receiver<Update>),
    stopping: Arc<Stopping>,
    clock: Rc<dyn Clock>,
    bounds: Bounds,
) {
    let (sender, updates) = channels;
    let (events, received) = mpsc::channel();
    let replies = accept(listener, user(), bounds, events.clone());
    forward(updates, events);
    let driver = Driver::new(
        clock,
        Box::new(move |message| drop(sender.send(message))),
        stopping,
    );
    run(driver, &received);
    drop(received);
    replies.finish(bounds.reply);
}
