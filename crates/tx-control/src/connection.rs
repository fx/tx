use std::{
    io::{Read as _, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::sockopt::socket_peercred,
};

use crate::{
    driver::Event,
    protocol::{Command, LINE_BOUND, Reply, parse},
    socket::admitted,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub line: Duration,
    pub reply: Duration,
    pub open: usize,
}

pub const BOUNDS: Bounds = Bounds {
    line: Duration::from_secs(10),
    reply: Duration::from_secs(10),
    open: 64,
};

const LOOK: Duration = Duration::from_millis(20);
const CHUNK: usize = 64 * 1024;

enum Read {
    Line(String),
    Refused(&'static str),
    Unfinished,
}

struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Unsent {
    count: Mutex<usize>,
    changed: Condvar,
}

impl Unsent {
    fn change(&self, change: impl FnOnce(&mut usize)) {
        change(&mut self.count.lock().unwrap_or_else(PoisonError::into_inner));
        self.changed.notify_all();
    }
}

struct Owed(Arc<Unsent>);

impl Drop for Owed {
    fn drop(&mut self) {
        self.0.change(|count| *count -= 1);
    }
}

#[derive(Clone, Default)]
#[must_use]
pub struct Replies(Arc<Unsent>);

impl Replies {
    fn owe(&self) -> Owed {
        self.0.change(|count| *count += 1);
        Owed(Arc::clone(&self.0))
    }

    pub fn finish(&self, within: Duration) {
        let count = self.0.count.lock().unwrap_or_else(PoisonError::into_inner);
        drop(
            self.0
                .changed
                .wait_timeout_while(count, within, |count| *count > 0),
        );
    }
}

fn left(deadline: Instant) -> Duration {
    deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_micros(1))
}

fn read(mut stream: &UnixStream, deadline: Instant) -> Read {
    let mut line = Vec::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        drop(stream.set_read_timeout(Some(left(deadline))));
        let count = match stream.read(&mut chunk) {
            Ok(count) if count > 0 && Instant::now() <= deadline => count,
            _ => return Read::Unfinished,
        };
        let end = chunk[..count].iter().position(|byte| *byte == b'\n');
        line.extend_from_slice(&chunk[..end.unwrap_or(count)]);
        if line.len() > LINE_BOUND {
            return Read::Refused("the line is longer than 4 MiB");
        }
        if end.is_some() {
            return String::from_utf8(line)
                .map_or(Read::Refused("the line is not UTF-8"), Read::Line);
        }
    }
}

fn write(mut stream: &UnixStream, mut bytes: &[u8], deadline: Instant) {
    while !bytes.is_empty() {
        drop(stream.set_write_timeout(Some(left(deadline))));
        match stream.write(bytes) {
            Ok(count) if count > 0 && Instant::now() <= deadline => bytes = &bytes[count..],
            _ => return,
        }
    }
}

fn hung_up(stream: &UnixStream) -> bool {
    let mut watched = [PollFd::new(stream, PollFlags::empty())];
    let now = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let _ = poll(&mut watched, Some(&now));
    watched[0].revents().contains(PollFlags::HUP)
}

fn answer(stream: &UnixStream, receiver: &mpsc::Receiver<Reply>) -> Option<Reply> {
    loop {
        match receiver.recv_timeout(LOOK) {
            Ok(reply) => return Some(reply),
            Err(RecvTimeoutError::Timeout) if !hung_up(stream) => {}
            Err(_) => return None,
        }
    }
}

fn connection(
    stream: &UnixStream,
    user: u32,
    bounds: Bounds,
    events: &mpsc::Sender<Event>,
    client: u64,
    replies: &Replies,
) {
    let deadline = Instant::now() + bounds.line;
    let peer = socket_peercred(stream).map(|credentials| credentials.uid.as_raw());
    if !peer.is_ok_and(|peer| admitted(peer, user)) {
        return;
    }
    let sent = match read(stream, deadline) {
        Read::Line(line) => Ok(line),
        Read::Refused(message) => Err(message.to_owned()),
        Read::Unfinished => return,
    };
    let _owed = replies.owe();
    let parsed = sent.and_then(|line| parse(&line).map(|command| (command, line)));
    let (command, line) = match parsed {
        Ok(parsed) => parsed,
        Err(message) => {
            write(
                stream,
                &Reply::error(&message).encode(),
                Instant::now() + bounds.reply,
            );
            return;
        }
    };
    let quit = command == Command::Quit;
    let (reply, receiver) = mpsc::channel();
    drop(events.send(Event::Command {
        command,
        line,
        reply,
        client,
    }));
    let Some(reply) = answer(stream, &receiver) else {
        drop(events.send(Event::Left(client)));
        return;
    };
    write(stream, &reply.encode(), Instant::now() + bounds.reply);
    if quit {
        drop(events.send(Event::Quit));
    }
}

pub fn accept(
    listener: UnixListener,
    user: u32,
    bounds: Bounds,
    events: mpsc::Sender<Event>,
) -> Replies {
    let replies = Replies::default();
    let owing = replies.clone();
    thread::spawn(move || {
        let open = Arc::new(AtomicUsize::new(0));
        for (client, stream) in (0..).zip(listener.incoming().flatten()) {
            let counted = Open(Arc::clone(&open));
            if open.fetch_add(1, Ordering::SeqCst) >= bounds.open {
                continue;
            }
            let events = events.clone();
            let replies = owing.clone();
            let _ = thread::Builder::new().spawn(move || {
                let _counted = counted;
                connection(&stream, user, bounds, &events, client, &replies);
            });
        }
    });
    replies
}
