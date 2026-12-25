use std::{
    fs,
    io::{ErrorKind, Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use tempfile::TempDir;
use tx_control::{
    Bound, Bounds, Command, Driver, Event, LINE_BOUND, Replies, accept, drive, forward, run, send,
    user,
};
use tx_plugin::Stopping;
use tx_ui::{Message, Node, Press, Reach, Recorded, Size, Steady, Theme, Update, layout};

const SHORT: Duration = Duration::from_millis(300);
const BOUND: Duration = Duration::from_secs(3);
const PATIENCE: Duration = Duration::from_secs(10);
const AMPLE: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_millis(5);
const COPIED: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Runtime {
    Still,
    Spinning,
    Full,
}

#[derive(Clone, Copy, Debug, Default)]
struct Tally {
    waits: usize,
    left: usize,
}

#[derive(Default)]
struct Relayed {
    tally: Mutex<Tally>,
    changed: Condvar,
}

struct Served {
    _directory: TempDir,
    path: PathBuf,
    keys: Arc<Mutex<Vec<String>>>,
    stopping: Arc<Stopping>,
    events: mpsc::Sender<Event>,
    relayed: Arc<Relayed>,
    replies: Replies,
    _bound: Bound,
}

impl Drop for Served {
    fn drop(&mut self) {
        drop(self.events.send(Event::Closed));
    }
}

fn screen(runtime: Runtime, size: Size, keys: &[String]) -> Node {
    if runtime == Runtime::Full {
        let row = "x".repeat(usize::from(size.columns));
        return Node::col((0..size.rows).map(|_| Node::text(row.clone())).collect());
    }
    Node::text(format!("keys {}", keys.join(",")))
}

fn shows(node: &Node, size: Size) -> Update {
    Update {
        frame: layout(node, size, &Theme::DEFAULT),
        answered: false,
        plugin: None,
        run: None,
        clipboard: None,
        open: Vec::new(),
        recorded: Vec::new(),
        reach: Reach::default(),
        paced: None,
        stop: 0,
        quit: false,
    }
}

fn runtime(
    kind: Runtime,
    messages: &mpsc::Receiver<Message>,
    frames: &async_channel::Sender<Update>,
    keys: &Mutex<Vec<String>>,
) {
    let mut size = Size {
        columns: 1,
        rows: 1,
    };
    let mut started = false;
    loop {
        let message = if kind == Runtime::Spinning && started {
            match messages.recv_timeout(Duration::from_millis(40)) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            let Ok(message) = messages.recv() else {
                return;
            };
            Some(message)
        };
        started = true;
        let answered = match message {
            Some(Message::Resize(resized)) => {
                size = resized;
                false
            }
            Some(Message::Press(Press::Key(key))) => {
                keys.lock().expect("the keys").push(key.key);
                true
            }
            Some(Message::Press(_)) => true,
            _ => false,
        };
        let shown = keys.lock().expect("the keys").clone();
        let update = Update {
            answered,
            ..shows(&screen(kind, size, &shown), size)
        };
        if frames.send_blocking(update).is_err() {
            return;
        }
    }
}

fn relay(accepted: &mpsc::Receiver<Event>, driver: &mpsc::Sender<Event>, relayed: &Relayed) {
    loop {
        let event = accepted.recv().expect("the listener accepts");
        let (waits, left) = match &event {
            Event::Command {
                command: Command::Wait { .. },
                ..
            } => (1, 0),
            Event::Left(_) => (0, 1),
            _ => (0, 0),
        };
        drop(driver.send(event));
        let mut tally = relayed.tally.lock().expect("the tally");
        tally.waits += waits;
        tally.left += left;
        relayed.changed.notify_all();
    }
}

fn served(kind: Runtime, bounds: Bounds, admitting: u32) -> Served {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))
        .expect("the directory is the user's alone");
    let path = directory.path().join("tx.sock");
    let (bound, listener) = Bound::bind(&path, user()).expect("the socket is bound");
    let (events, received) = mpsc::channel();
    let (accepting, accepted) = mpsc::channel();
    let replies = accept(listener, admitting, bounds, accepting);
    let relayed = Arc::new(Relayed::default());
    let relaying = Arc::clone(&relayed);
    let driving = events.clone();
    thread::spawn(move || relay(&accepted, &driving, &relaying));
    let (frames, updates) = async_channel::unbounded();
    forward(updates, events.clone());
    let keys = Arc::new(Mutex::new(Vec::new()));
    let (to_runtime, messages) = mpsc::channel();
    let recorded = Arc::clone(&keys);
    thread::spawn(move || runtime(kind, &messages, &frames, &recorded));
    let stopping = Arc::new(Stopping::new(Arc::new(Steady::started()), Box::new(|_| {})));
    let stopped = Arc::clone(&stopping);
    thread::spawn(move || {
        let driver = Driver::new(
            Rc::new(Steady::started()),
            Box::new(move |message| drop(to_runtime.send(message))),
            stopped,
        );
        run(driver, &received);
    });
    Served {
        _directory: directory,
        path,
        keys,
        stopping,
        events,
        relayed,
        replies,
        _bound: bound,
    }
}

fn bounds(open: usize) -> Bounds {
    Bounds {
        line: AMPLE,
        reply: AMPLE,
        open,
    }
}

impl Served {
    fn raw(&self, line: &[u8]) -> Vec<u8> {
        let mut stream = self.connected();
        stream.write_all(line).expect("the line is sent");
        let mut reply = Vec::new();
        stream
            .read_to_end(&mut reply)
            .expect("the reply is read to its end");
        reply
    }

    fn says(&self, line: &str) -> String {
        String::from_utf8(self.raw(format!("{line}\n").as_bytes())).expect("a UTF-8 reply")
    }

    fn connected(&self) -> UnixStream {
        bounded(&self.path)
    }

    fn keys(&self) -> Vec<String> {
        self.keys.lock().expect("the keys").clone()
    }

    fn settled(&self) {
        assert!(self.says("wait 50 10000").starts_with("ok\n"));
    }

    fn shown(&self) {
        assert!(self.says("wait 0 10000").starts_with("ok\n"));
    }

    fn until(&self, line: &str, done: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + AMPLE;
        loop {
            let reply = self.says(line);
            if done(&reply) {
                return reply;
            }
            assert!(
                Instant::now() < deadline,
                "{line:?} was not answered as awaited within {AMPLE:?}: {reply}"
            );
            thread::sleep(PAUSE);
        }
    }

    fn attempt(&self, line: &str) -> Option<String> {
        let mut stream = self.connected();
        let mut reply = Vec::new();
        stream
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| stream.read_to_end(&mut reply))
            .ok()?;
        (!reply.is_empty()).then(|| String::from_utf8(reply).expect("a UTF-8 reply"))
    }

    fn counted(&self) -> Tally {
        *self.relayed.tally.lock().expect("the tally")
    }

    fn reached(&self, wanted: Tally) {
        let tally = self.relayed.tally.lock().expect("the tally");
        let (tally, timeout) = self
            .relayed
            .changed
            .wait_timeout_while(tally, PATIENCE, |tally| {
                tally.waits < wanted.waits || tally.left < wanted.left
            })
            .expect("the tally");
        assert!(
            !timeout.timed_out(),
            "the driver received {tally:?}, not {wanted:?}, within {PATIENCE:?}"
        );
    }

    fn admitted(&self, line: &str) -> (String, Duration) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let (reply, took) = timed(|| self.attempt(line));
            if let Some(reply) = reply {
                return (reply, took);
            }
            assert!(
                Instant::now() < deadline,
                "no connection for {line:?} was admitted within {PATIENCE:?}"
            );
            thread::sleep(PAUSE);
        }
    }
}

fn bounded(path: &Path) -> UnixStream {
    let stream = UnixStream::connect(path).expect("the socket answers");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("a read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .expect("a write timeout");
    stream
}

fn closed_without_reply(mut stream: UnixStream) {
    stream
        .set_read_timeout(Some(PATIENCE))
        .expect("a read timeout");
    let mut reply = Vec::new();
    let read = stream.read_to_end(&mut reply);
    assert!(
        read.as_ref()
            .map_or_else(|error| error.kind() == ErrorKind::ConnectionReset, |_| true),
        "{read:?}"
    );
    assert_eq!(reply, b"");
}

fn seen(stream: &UnixStream, wanted: PollFlags, within: Duration) -> bool {
    let mut watched = [PollFd::new(stream, wanted)];
    let within = Timespec::try_from(within).expect("the time fits a timespec");
    poll(&mut watched, Some(&within)).expect("the connection is watched");
    watched[0].revents().contains(wanted)
}

fn polled(stream: &UnixStream, wanted: PollFlags) {
    assert!(seen(stream, wanted, AMPLE), "{wanted:?} within {AMPLE:?}");
}

fn timed<T>(act: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let result = act();
    (result, started.elapsed())
}

#[test]
fn commands_sent_one_at_a_time_take_effect_in_the_order_sent() {
    let served = served(Runtime::Still, bounds(64), user());
    served.settled();
    assert_eq!(served.says("type a"), "ok\n");
    assert_eq!(served.says("key b"), "ok\n");
    assert_eq!(served.says("type cd"), "ok\n");
    served.settled();
    assert_eq!(served.keys(), ["a", "b", "c", "d"]);
    let screen = served.says("screen");
    assert!(screen.starts_with("ok\nkeys a,b,c,d\n"), "{screen}");
    assert_eq!(screen.lines().count(), 25);
}

#[test]
fn a_refused_command_a_long_line_and_one_that_is_not_utf8_are_answered_with_an_error() {
    let served = served(Runtime::Still, bounds(64), user());
    served.settled();
    assert_eq!(
        served.says("key enter hyper"),
        "error unknown modifier \"hyper\"\n"
    );
    assert_eq!(served.says("size 0 24"), "error 0 is outside 1 to 1000\n");
    assert_eq!(
        served.says("paste a\\qb"),
        "error \\q is not an escape: write \\\\, \\n, \\r or \\t\n"
    );
    let mut long = vec![b'a'; LINE_BOUND + 1];
    long.push(b'\n');
    let mut stream = served.connected();
    drop(stream.write_all(&long));
    let mut reply = Vec::new();
    drop(stream.read_to_end(&mut reply));
    assert_eq!(reply, b"error the line is longer than 4 MiB\n");
    assert_eq!(served.raw(b"type \xff\n"), b"error the line is not UTF-8\n");
    assert_eq!(served.keys(), Vec::<String>::new());
    let screen = served.says("screen");
    assert!(screen.starts_with("ok\nkeys\n"), "{screen}");
}

#[test]
fn a_client_that_never_finishes_its_line_is_closed_and_stalls_no_one() {
    let lasting = served(Runtime::Still, bounds(64), user());
    lasting.settled();
    let mut stalled = lasting.connected();
    stalled.write_all(b"key a").expect("part of a line");
    assert_eq!(lasting.says("key enter"), "ok\n");
    assert!(
        !seen(&stalled, PollFlags::HUP, Duration::ZERO),
        "the stalled client was closed before key enter was answered"
    );
    drop(stalled);
    lasting.settled();
    assert_eq!(lasting.keys(), ["enter"]);
    let strict = served(
        Runtime::Still,
        Bounds {
            line: BOUND,
            ..bounds(64)
        },
        user(),
    );
    let connecting = Instant::now();
    let mut stalled = strict.connected();
    stalled.write_all(b"key a").expect("part of a line");
    closed_without_reply(stalled);
    let waited = connecting.elapsed();
    assert!(waited >= BOUND, "closed after {waited:?}, before the bound");
    strict.settled();
    assert_eq!(strict.keys(), Vec::<String>::new());
}

fn large(bounds: Bounds) -> Served {
    let served = served(Runtime::Full, bounds, user());
    assert_eq!(served.says("size 1000 1000"), "ok\n");
    assert_eq!(served.says("key a"), "ok\n");
    served.until("wait 50 10000", |settled| {
        settled.starts_with("ok\n") && settled.lines().count() == 1001
    });
    served
}

#[test]
fn a_client_that_never_reads_a_large_screen_is_abandoned_and_stalls_no_one() {
    let lasting = large(bounds(64));
    let mut unread = lasting.connected();
    unread.write_all(b"screen\n").expect("the line is sent");
    polled(&unread, PollFlags::IN);
    assert_eq!(lasting.says("key enter"), "ok\n");
    assert!(
        !seen(&unread, PollFlags::HUP, Duration::ZERO),
        "the unread reply was abandoned before key enter was answered"
    );
    drop(unread);
    let strict = large(Bounds {
        reply: BOUND,
        ..bounds(64)
    });
    let mut unread = strict.connected();
    let asking = Instant::now();
    unread.write_all(b"screen\n").expect("the line is sent");
    polled(&unread, PollFlags::IN);
    polled(&unread, PollFlags::HUP);
    let waited = asking.elapsed();
    assert!(
        waited >= BOUND,
        "abandoned after {waited:?}, before the bound"
    );
    let mut partial = Vec::new();
    unread
        .read_to_end(&mut partial)
        .expect("what was written before it was abandoned");
    assert!(partial.starts_with(b"ok\n"));
    assert!(partial.len() < 1000 * 1001, "{}", partial.len());
}

#[test]
fn a_client_that_leaves_during_a_wait_frees_its_connection_and_changes_nothing() {
    let served = served(Runtime::Spinning, bounds(1), user());
    served.shown();
    let before = served.counted();
    let mut leaving = served.connected();
    leaving
        .write_all(b"wait 60000 60000\n")
        .expect("the wait is sent");
    served.reached(Tally {
        waits: before.waits + 1,
        ..before
    });
    closed_without_reply(served.connected());
    drop(leaving);
    served.reached(Tally {
        waits: before.waits + 1,
        left: before.left + 1,
    });
    let (screen, took) = served.admitted("screen");
    assert!(screen.starts_with("ok\nkeys\n"), "{screen}");
    assert!(took < PATIENCE, "{took:?}");
}

#[test]
fn a_wait_holds_no_other_command_and_many_waits_are_answered_each_on_its_own() {
    let served = served(Runtime::Spinning, bounds(64), user());
    served.shown();
    let before = served.counted();
    let mut first = served.connected();
    first
        .write_all(b"wait 60000 60000\n")
        .expect("the first wait");
    served.reached(Tally {
        waits: before.waits + 1,
        ..before
    });
    for line in ["screen", "key enter", "effects"] {
        let answer = served.says(line);
        assert!(answer.starts_with("ok\n"), "{line}: {answer}");
        assert!(
            !seen(&first, PollFlags::IN, Duration::ZERO),
            "the first wait was answered before {line} was"
        );
    }
    served.until("screen", |screen| screen.starts_with("ok\nkeys enter\n"));
    let waiting: Vec<_> = (0..8)
        .map(|_| {
            let mut stream = served.connected();
            stream.write_all(b"wait 60000 400\n").expect("a wait");
            stream
        })
        .collect();
    for mut stream in waiting {
        let mut reply = String::new();
        stream
            .read_to_string(&mut reply)
            .expect("the wait is answered");
        assert!(reply.starts_with("busy\nkeys enter\n"), "{reply}");
    }
    assert!(
        !seen(&first, PollFlags::IN, Duration::ZERO),
        "the first wait was answered before the later waits were"
    );
    assert_eq!(served.keys(), ["enter"]);
}

#[test]
fn a_connection_past_the_bound_is_closed_at_once_and_the_open_ones_are_unaffected() {
    let served = served(Runtime::Still, bounds(2), user());
    served.settled();
    let mut first = served.connected();
    let second = served.connected();
    let ((), took) = timed(|| closed_without_reply(served.connected()));
    assert!(took < PATIENCE, "{took:?}");
    first
        .write_all(b"screen\n")
        .expect("the first finishes its line");
    let mut reply = String::new();
    first
        .read_to_string(&mut reply)
        .expect("the first is answered");
    assert!(reply.starts_with("ok\n"), "{reply}");
    drop(second);
    let (screen, _) = served.admitted("screen");
    assert!(screen.starts_with("ok\n"), "{screen}");
}

#[test]
fn a_connection_from_another_user_is_closed_unread() {
    let served = served(Runtime::Still, bounds(64), user() + 1);
    let mut stream = served.connected();
    drop(stream.write_all(b"key a\n"));
    closed_without_reply(stream);
    assert_eq!(served.keys(), Vec::<String>::new());
}

#[test]
fn quit_is_answered_before_the_stop_is_asked_for() {
    let served = served(Runtime::Still, bounds(64), user());
    served.settled();
    assert_eq!(served.says("quit"), "ok\n");
    let started = Instant::now();
    while !served.stopping.asked() {
        assert!(started.elapsed() < PATIENCE);
        thread::sleep(PAUSE);
    }
}

#[test]
fn a_wait_left_pending_when_the_driver_ends_is_closed_without_a_reply() {
    let served = served(Runtime::Spinning, bounds(64), user());
    let before = served.counted();
    let mut waiting = served.connected();
    waiting.write_all(b"wait 60000 60000\n").expect("the wait");
    served.reached(Tally {
        waits: before.waits + 1,
        ..before
    });
    served.events.send(Event::Closed).expect("the driver runs");
    let ((), held) = timed(|| served.replies.finish(AMPLE));
    assert!(
        held < PATIENCE,
        "the pending wait held the exit for {held:?}"
    );
    closed_without_reply(waiting);
}

fn words(line: &[&str]) -> Vec<String> {
    line.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn the_client_prints_what_follows_the_status_and_reports_busy_and_errors() {
    let served = served(Runtime::Still, bounds(64), user());
    let mut out = Vec::new();
    send(
        &served.path,
        &words(&["wait", "50", "10000"]),
        user(),
        PATIENCE,
        &mut out,
    )
    .expect("the wait settles");
    assert!(out.starts_with(b"keys\n"));
    let mut out = Vec::new();
    send(
        &served.path,
        &words(&["paste", "a\nb"]),
        user(),
        PATIENCE,
        &mut out,
    )
    .expect("ok");
    assert_eq!(out, b"");
    let refused = send(
        &served.path,
        &words(&["key", "enter", "hyper"]),
        user(),
        PATIENCE,
        &mut out,
    );
    assert_eq!(refused, Err(String::from("unknown modifier \"hyper\"")));
    let (_busy, path) = fake(b"busy\nkeys\n", Duration::ZERO);
    let mut out = Vec::new();
    let busy = send(
        &path,
        &words(&["wait", "0", "0"]),
        user(),
        PATIENCE,
        &mut out,
    );
    assert_eq!(busy, Err(String::from("the screen did not settle in time")));
    assert_eq!(out, b"keys\n");
}

#[test]
fn the_client_refuses_a_socket_of_another_user_and_reports_one_that_does_not_answer() {
    let served = served(Runtime::Still, bounds(64), user());
    let mut out = Vec::new();
    let foreign = send(
        &served.path,
        &words(&["key", "a"]),
        user() + 1,
        PATIENCE,
        &mut out,
    );
    assert_eq!(
        foreign,
        Err(format!(
            "the socket at {} is served by another user; nothing was sent",
            served.path.display()
        ))
    );
    served.settled();
    assert_eq!(served.keys(), Vec::<String>::new());
    let missing = served.path.with_file_name("missing.sock");
    let nothing = send(&missing, &words(&["screen"]), user(), PATIENCE, &mut out)
        .expect_err("nothing answers");
    assert!(
        nothing.starts_with(&format!("nothing answers at {}: ", missing.display())),
        "{nothing}"
    );
}

fn fake(reply: &'static [u8], hold: Duration) -> (TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("fake.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).expect("a fake server");
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut byte = [0; 1];
            while stream
                .read(&mut byte)
                .is_ok_and(|count| count == 1 && byte[0] != b'\n')
            {}
            drop(stream.write_all(reply));
            thread::sleep(hold);
        }
    });
    (directory, path)
}

#[test]
fn the_client_gives_up_on_a_reply_that_is_not_whole_or_not_a_reply_or_too_late() {
    let mut out = Vec::new();
    let screen = words(&["screen"]);
    let (_cut, path) = fake(b"ok\npartial", Duration::ZERO);
    let ended = send(&path, &screen, user(), PATIENCE, &mut out);
    assert_eq!(
        ended,
        Err(format!(
            "the connection to {} ended without a whole reply",
            path.display()
        ))
    );
    let (_empty, path) = fake(b"", Duration::ZERO);
    assert!(send(&path, &screen, user(), PATIENCE, &mut out).is_err());
    let (_strange, path) = fake(b"maybe\n", Duration::ZERO);
    assert_eq!(
        send(&path, &screen, user(), PATIENCE, &mut out),
        Err(format!(
            "{} answered with something that is not a reply",
            path.display()
        ))
    );
    let (_busy, path) = fake(b"busy\n", Duration::ZERO);
    assert_eq!(
        send(&path, &screen, user(), PATIENCE, &mut out),
        Err(String::from("the application has not shown a frame yet"))
    );
    let (_slow, path) = fake(b"", AMPLE);
    let (late, took) = timed(|| send(&path, &screen, user(), SHORT, &mut out));
    assert!(late.is_err());
    assert!(took < PATIENCE, "{took:?}");
    let (_none, path) = fake(b"ok\n", Duration::ZERO);
    assert!(send(&path, &screen, user(), Duration::ZERO, &mut out).is_err());
}

#[test]
fn the_client_reports_a_line_it_could_not_send() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("closing.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).expect("a server that hangs up");
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            drop(stream);
        }
    });
    let mut out = Vec::new();
    let huge = vec![String::from("paste"), "x".repeat(8 * 1024 * 1024)];
    let failed = send(&path, &huge, user(), PATIENCE, &mut out).expect_err("the line is not sent");
    assert!(
        failed.starts_with(&format!("cannot send to {}: ", path.display())),
        "{failed}"
    );
}

#[test]
fn a_client_that_leaves_during_a_wait_is_reported_as_gone_long_before_its_wait_would_end() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("tx.sock");
    let (_bound, listener) = Bound::bind(&path, user()).expect("the socket is bound");
    let (events, received) = mpsc::channel();
    let _replies = accept(listener, user(), bounds(64), events);
    for _ in 0..100 {
        let mut leaving = bounded(&path);
        leaving
            .write_all(b"wait 250 60000\n")
            .expect("the wait is sent");
        let Ok(Event::Command { client, reply, .. }) = received.recv_timeout(PATIENCE) else {
            panic!("the wait reaches the driver");
        };
        drop(leaving);
        let Ok(Event::Left(gone)) = received.recv_timeout(PATIENCE) else {
            panic!("the departure is reported");
        };
        assert_eq!(gone, client);
        drop(reply);
    }
}

#[test]
fn many_clients_that_leave_during_long_waits_leave_the_driver_answering() {
    let served = served(Runtime::Spinning, bounds(128), user());
    let before = served.counted();
    let leaving: Vec<_> = (0..100)
        .map(|_| {
            let mut leaving = served.connected();
            leaving
                .write_all(b"wait 60000 60000\n")
                .expect("the wait is sent");
            leaving
        })
        .collect();
    served.reached(Tally {
        waits: before.waits + 100,
        ..before
    });
    drop(leaving);
    served.reached(Tally {
        waits: before.waits + 100,
        left: before.left + 100,
    });
    let settled = served.says("wait 0 10000");
    assert!(settled.starts_with("ok\nkeys\n"), "{settled}");
    assert!(served.says("screen").starts_with("ok\nkeys\n"));
}

struct Application {
    _directory: TempDir,
    path: PathBuf,
    updates: async_channel::Sender<Update>,
    messages: mpsc::Receiver<Message>,
    returned: mpsc::Receiver<Instant>,
    _bound: Bound,
}

impl Application {
    fn driven(bounds: Bounds) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))
            .expect("the directory is the user's alone");
        let path = directory.path().join("tx.sock");
        let (bound, listener) = Bound::bind(&path, user()).expect("the socket is bound");
        let (to_application, messages) = mpsc::channel();
        let (updates, from_application) = async_channel::unbounded();
        let (returning, returned) = mpsc::channel();
        thread::spawn(move || {
            drive(
                listener,
                (to_application, from_application),
                Arc::new(Stopping::new(Arc::new(Steady::started()), Box::new(|_| {}))),
                Rc::new(Steady::started()),
                bounds,
            );
            let _ = returning.send(Instant::now());
        });
        Self {
            _directory: directory,
            path,
            updates,
            messages,
            returned,
            _bound: bound,
        }
    }

    fn update(&self, change: impl FnOnce(Update) -> Update) {
        let size = Size {
            columns: 1,
            rows: 1,
        };
        self.updates
            .send_blocking(change(shows(&Node::text("a"), size)))
            .expect("the driver takes updates");
    }

    fn sent(&self, line: &str) -> UnixStream {
        let mut stream = bounded(&self.path);
        stream
            .write_all(format!("{line}\n").as_bytes())
            .expect("the line is sent");
        stream
    }

    fn copies(&self) {
        self.update(|update| Update {
            recorded: vec![Recorded::Clipboard("x".repeat(COPIED))],
            ..update
        });
        assert_eq!(whole(self.sent("wait 0 60000")), "ok\na\n");
    }

    fn unread_reply(&self) -> UnixStream {
        let unread = self.sent("effects");
        polled(&unread, PollFlags::IN);
        unread
    }

    fn quits(&self) {
        self.update(|update| Update {
            quit: true,
            ..update
        });
        let deadline = Instant::now() + AMPLE;
        while self
            .messages
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_or_else(
                |ended| {
                    assert_eq!(
                        ended,
                        RecvTimeoutError::Disconnected,
                        "the driver did not end"
                    );
                    false
                },
                |_| true,
            )
        {}
    }
}

fn whole(mut stream: UnixStream) -> String {
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .expect("the reply is read to its end");
    reply
}

#[test]
fn a_command_that_took_effect_gets_its_whole_reply_though_the_application_quits() {
    let application = Application::driven(bounds(64));
    application.copies();
    let unread = application.unread_reply();
    application.quits();
    assert_eq!(
        application.returned.recv_timeout(SHORT),
        Err(RecvTimeoutError::Timeout),
        "drive returned before the reply was read"
    );
    let reply = whole(unread);
    assert_eq!(reply.len(), "ok\nclipboard \n".len() + COPIED);
    assert!(reply.starts_with("ok\nclipboard x") && reply.ends_with("x\n"));
    application
        .returned
        .recv_timeout(PATIENCE)
        .expect("drive returns once the reply is read");
}

#[test]
fn a_client_that_never_reads_holds_the_exit_no_longer_than_the_reply_bound() {
    let application = Application::driven(Bounds {
        reply: BOUND,
        ..bounds(64)
    });
    application.copies();
    let asking = Instant::now();
    let _unread = application.unread_reply();
    application.quits();
    let returned = application
        .returned
        .recv_timeout(BOUND + PATIENCE)
        .expect("drive returns though the reply is never read");
    let held = returned.duration_since(asking);
    assert!(held >= BOUND, "returned after {held:?}, before the bound");
}

#[test]
fn an_unfinished_line_does_not_hold_the_exit() {
    let application = Application::driven(bounds(64));
    let mut unfinished = bounded(&application.path);
    unfinished.write_all(b"key a").expect("part of a line");
    assert_eq!(whole(application.sent("effects")), "ok\n");
    application.quits();
    application
        .returned
        .recv_timeout(PATIENCE)
        .expect("drive returns while a line is unfinished");
    assert!(
        !seen(&unfinished, PollFlags::HUP, Duration::ZERO),
        "the unfinished line was closed before drive returned"
    );
}

#[test]
fn a_command_sent_while_the_exit_is_held_is_closed_without_a_reply() {
    let application = Application::driven(bounds(64));
    application.copies();
    let unread = application.unread_reply();
    application.quits();
    closed_without_reply(application.sent("screen"));
    assert_eq!(
        application.returned.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "drive returned before the reply was read"
    );
    drop(unread);
    application
        .returned
        .recv_timeout(PATIENCE)
        .expect("drive returns once the client has left");
}
