use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::json;
use tx_control::{Command, Driver, Event, Flow, Reply, START, forward, parse, run};
use tx_plugin::{Listener, Plugin, Stopping};
use tx_ui::{
    Clock, Frame, Key, Message, Modifiers, Node, Press, Reach, Recorded, Reserved, Size, Steady,
    Theme, Update, Wheeling, layout, validate,
};

#[derive(Clone, Default)]
struct Set(Arc<AtomicU64>);

impl Set {
    fn at(&self, millis: u64) {
        self.0.store(millis, Ordering::SeqCst);
    }
}

impl Clock for Set {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

type Sent = Rc<RefCell<Vec<Message>>>;

struct Rig {
    clock: Set,
    sent: Sent,
    stopping: Arc<Stopping>,
    driver: Driver,
}

fn rig() -> Rig {
    let clock = Set::default();
    let sent: Sent = Rc::default();
    let stopping = Arc::new(Stopping::new(Arc::new(clock.clone()), Box::new(|_| {})));
    let into = Rc::clone(&sent);
    let mut driver = Driver::new(
        Rc::new(clock.clone()),
        Box::new(move |message| into.borrow_mut().push(message)),
        Arc::clone(&stopping),
    );
    driver.start();
    Rig {
        clock,
        sent,
        stopping,
        driver,
    }
}

fn frame(text: &str, size: Size) -> Frame {
    layout(&Node::text(text), size, &Theme::DEFAULT)
}

fn update(frame: Frame, answered: bool) -> Update {
    Update {
        frame,
        answered,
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

impl Rig {
    fn ask(&mut self, line: &str) -> mpsc::Receiver<Reply> {
        self.asked_by(line, 0)
    }

    fn asked_by(&mut self, line: &str, client: u64) -> mpsc::Receiver<Reply> {
        let command = parse(line).expect("a command the protocol takes");
        let (reply, answer) = mpsc::channel();
        let flow = self.driver.handle(Event::Command {
            command,
            line: line.to_owned(),
            reply,
            client,
        });
        assert_eq!(flow, Flow::Continue);
        self.driver.settle();
        answer
    }

    fn answered(&mut self, line: &str) -> Reply {
        self.ask(line)
            .try_recv()
            .expect("the command is answered at once")
    }

    fn receive(&mut self, update: Update) -> Flow {
        let flow = self.driver.handle(Event::Update(Box::new(update)));
        self.driver.settle();
        flow
    }

    fn shows(&mut self, text: &str, answered: bool) {
        assert_eq!(
            self.receive(update(frame(text, START), answered)),
            Flow::Continue
        );
    }

    fn shows_after(&mut self, stop: u64, text: &str) {
        let shown = Update {
            stop,
            ..update(frame(text, START), false)
        };
        assert_eq!(self.receive(shown), Flow::Continue);
    }

    fn shows_a_plugin(&mut self, text: &str) {
        let shown = Update {
            plugin: Some(Plugin::default()),
            ..update(frame(text, START), false)
        };
        assert_eq!(self.receive(shown), Flow::Continue);
    }

    fn sent(&self) -> Vec<Message> {
        self.sent.borrow_mut().drain(..).collect()
    }
}

fn presses(messages: &[Message]) -> Vec<Press> {
    messages
        .iter()
        .filter_map(|message| match message {
            Message::Press(press) => Some(press.clone()),
            _ => None,
        })
        .collect()
}

fn plain(name: &str) -> Press {
    Press::Key(Key {
        key: name.to_owned(),
        char: Some(name.to_owned()),
        modifiers: Modifiers::default(),
        seen: None,
    })
}

#[test]
fn the_driver_starts_at_80_by_24_and_reads_the_screen_once_a_frame_arrives() {
    let mut rig = rig();
    assert_eq!(rig.sent(), [Message::Resize(START)]);
    assert_eq!(rig.answered("screen"), Reply::busy(Vec::new()));
    rig.shows("hello", false);
    let screen = rig.answered("screen");
    assert_eq!(screen.lines.len(), 24);
    assert_eq!(screen.lines[0], "hello");
    assert_eq!(screen, Reply::ok(frame("hello", START).text()));
}

#[test]
fn presses_are_paced_one_at_a_time_and_each_is_timed_to_the_frame_that_answers_it() {
    let mut rig = rig();
    rig.sent();
    rig.shows("ready", false);
    rig.clock.at(100);
    assert_eq!(rig.answered("type ab"), Reply::ok(Vec::new()));
    assert_eq!(presses(&rig.sent()), [plain("a")]);
    rig.clock.at(130);
    rig.shows("a", true);
    assert_eq!(presses(&rig.sent()), [plain("b")]);
    rig.clock.at(150);
    rig.shows("ab", true);
    assert_eq!(rig.sent(), Vec::<Message>::new());
    let stats = rig.answered("stats");
    assert_eq!(
        stats.lines,
        [
            "updates 3 gap 130.0 pending 0",
            "key type ab queued 0.0 answered 30.0 total 30.0",
            "key type ab queued 30.0 answered 20.0 total 50.0",
            "keys 2 median 40.0 worst 50.0",
        ]
    );
    assert_eq!(rig.answered("stats").lines, ["updates 0 gap 0.0 pending 0"]);
}

#[test]
fn a_paced_description_is_acknowledged_as_soon_as_its_update_arrives() {
    let mut rig = rig();
    rig.sent();
    let paced = Update {
        paced: Some(7),
        ..update(frame("streaming", START), false)
    };
    assert_eq!(rig.receive(paced), Flow::Continue);
    assert_eq!(rig.sent(), [Message::Drawn(7)]);
}

#[test]
fn a_wait_settles_once_nothing_is_pending_and_no_frame_arrived_for_the_quiet_time() {
    let mut rig = rig();
    let early = rig.ask("wait 250 1000");
    assert!(early.try_recv().is_err());
    assert_eq!(rig.driver.deadline(), Some(Duration::from_millis(1000)));
    rig.clock.at(100);
    rig.shows("first", false);
    assert_eq!(rig.driver.deadline(), Some(Duration::from_millis(350)));
    rig.clock.at(349);
    rig.driver.settle();
    assert!(early.try_recv().is_err());
    rig.clock.at(350);
    rig.driver.settle();
    let settled = early.try_recv().expect("the wait is answered");
    assert_eq!(settled.lines[0], "first");
    assert_eq!(settled.status, tx_control::Status::Ok);
    assert_eq!(rig.driver.deadline(), None);
    let at_once = rig.ask("wait 0");
    assert_eq!(at_once.try_recv().expect("already quiet").lines[0], "first");
}

#[test]
fn a_wait_behind_an_unanswered_press_times_out_busy_with_the_screen() {
    let mut rig = rig();
    rig.shows("first", false);
    rig.answered("key x");
    let waiting = rig.ask("wait 0 500");
    assert_eq!(rig.driver.deadline(), Some(Duration::from_millis(500)));
    rig.clock.at(499);
    rig.driver.settle();
    assert!(waiting.try_recv().is_err());
    rig.clock.at(500);
    rig.driver.settle();
    let busy = waiting.try_recv().expect("the wait gives up");
    assert_eq!(busy, Reply::busy(frame("first", START).text()));
    let blank = rig.ask("wait 0 0");
    assert_eq!(
        blank.try_recv().expect("at once").status,
        tx_control::Status::Busy
    );
}

#[test]
fn a_wait_before_any_frame_gives_up_with_no_lines_and_many_waits_are_answered_apart() {
    let mut rig = rig();
    let short = rig.ask("wait 0 100");
    let long = rig.ask("wait 0 300");
    rig.clock.at(100);
    rig.driver.settle();
    assert_eq!(
        short.try_recv().expect("the shorter gives up"),
        Reply::busy(Vec::new())
    );
    assert!(long.try_recv().is_err());
    assert_eq!(rig.answered("screen"), Reply::busy(Vec::new()));
    rig.clock.at(300);
    rig.driver.settle();
    assert_eq!(
        long.try_recv().expect("the longer gives up"),
        Reply::busy(Vec::new())
    );
}

#[test]
fn effects_are_read_in_order_escaped_and_then_forgotten() {
    let mut rig = rig();
    let recorded = Update {
        recorded: vec![
            Recorded::Clipboard(String::from("two\nlines")),
            Recorded::Open(String::from("https://example.com/")),
        ],
        ..update(frame("x", START), false)
    };
    rig.receive(recorded);
    assert_eq!(
        rig.answered("effects").lines,
        ["clipboard two\\nlines", "open https://example.com/"]
    );
    assert_eq!(rig.answered("effects"), Reply::ok(Vec::new()));
}

#[test]
fn quit_is_answered_then_asks_for_a_stop_and_the_application_s_quit_ends_the_driver() {
    let mut rig = rig();
    assert_eq!(rig.answered("quit"), Reply::ok(Vec::new()));
    assert!(!rig.stopping.asked());
    assert_eq!(rig.driver.handle(Event::Quit), Flow::Continue);
    assert!(rig.stopping.asked());
    let quit = Update {
        quit: true,
        recorded: vec![Recorded::Clipboard(String::from("last"))],
        ..update(frame("x", START), false)
    };
    assert_eq!(rig.receive(quit), Flow::Exit);
    assert_eq!(rig.driver.handle(Event::Closed), Flow::Exit);
}

#[test]
fn f10_asks_for_a_stop_and_keys_wait_while_it_runs_except_those_that_end_or_widen_it() {
    let mut rig = rig();
    rig.shows("x", false);
    rig.sent();
    rig.answered("key f10");
    assert!(rig.stopping.asked());
    rig.answered("type a");
    rig.answered("key f8");
    rig.answered("key f10");
    rig.answered("paste text");
    assert_eq!(rig.sent(), Vec::<Message>::new());
    assert_eq!(rig.answered("stats").lines, ["updates 1 gap 0.0 pending 0"]);
}

#[test]
fn f8_reloads_a_plugin_on_screen_through_the_stop_and_otherwise_is_paced_dropping_what_waits() {
    let mut rig = rig();
    rig.shows("approval", false);
    rig.sent();
    rig.answered("type ab");
    rig.answered("key f8");
    assert_eq!(presses(&rig.sent()), [plain("a")]);
    rig.shows("a", true);
    assert_eq!(presses(&rig.sent()), [Press::Reserved(Reserved::Reload)]);
    let shown = Update {
        plugin: Some(Plugin::default()),
        ..update(frame("plugin", START), true)
    };
    rig.receive(shown);
    rig.sent();
    rig.answered("key f8");
    assert!(rig.stopping.asked());
    assert_eq!(rig.sent(), Vec::<Message>::new());
    let reloading = rig.ask("wait 0 1000");
    rig.clock.at(500);
    rig.shows("still stopping", false);
    assert_eq!(rig.driver.deadline(), Some(Duration::from_millis(1000)));
    assert!(reloading.try_recv().is_err());
    rig.stopping.finish(rig.stopping.begun());
    rig.driver.settle();
    assert!(reloading.try_recv().is_err());
    rig.shows_after(1, "reloaded");
    let settled = reloading
        .try_recv()
        .expect("the wait settles once the reload is shown");
    assert_eq!(settled.status, tx_control::Status::Ok);
    assert_eq!(settled.lines[0], "reloaded");
}

#[test]
fn f8_drops_the_keys_waiting_behind_the_one_being_answered_and_a_key_after_the_reload_is_sent() {
    let mut rig = rig();
    rig.shows_a_plugin("before");
    rig.sent();
    rig.answered("type ab");
    rig.answered("key f8");
    assert_eq!(presses(&rig.sent()), [plain("a")]);
    assert_eq!(rig.answered("stats").lines, ["updates 1 gap 0.0 pending 1"]);
    rig.stopping.finish(rig.stopping.begun());
    rig.answered("type c");
    assert_eq!(rig.sent(), Vec::<Message>::new());
    let reloaded = Update {
        stop: 1,
        ..update(frame("reloaded", START), true)
    };
    rig.receive(reloaded);
    assert_eq!(presses(&rig.sent()), [plain("c")]);
}

#[test]
fn a_wait_after_f8_answers_with_the_reloaded_screen_however_soon_the_stop_finishes() {
    let mut rig = rig();
    rig.shows_a_plugin("before");
    let stopping = Arc::clone(&rig.stopping);
    let finishing: Listener = Arc::new(move |_| {
        stopping.finish(stopping.begun());
    });
    rig.stopping.listen(&finishing);
    assert_eq!(rig.answered("key f8"), Reply::ok(Vec::new()));
    assert!(!rig.stopping.asked());
    let reloading = rig.ask("wait 0 1000");
    assert!(reloading.try_recv().is_err());
    assert_eq!(rig.driver.deadline(), Some(Duration::from_millis(1000)));
    rig.shows_after(1, "reloaded");
    assert_eq!(
        reloading.try_recv().expect("the reload is shown"),
        Reply::ok(frame("reloaded", START).text())
    );
}

#[test]
fn a_frame_made_before_the_stop_finished_and_received_after_it_settles_no_wait() {
    let mut rig = rig();
    rig.shows_a_plugin("before");
    rig.answered("key f8");
    let reloading = rig.ask("wait 0 1000");
    rig.stopping.finish(rig.stopping.begun());
    rig.shows_after(0, "still before");
    assert!(reloading.try_recv().is_err());
    rig.shows_after(1, "reloaded");
    assert_eq!(
        reloading.try_recv().expect("the reload is shown"),
        Reply::ok(frame("reloaded", START).text())
    );
}

#[test]
fn copying_and_the_paste_shortcut_read_nothing_from_outside() {
    let mut rig = rig();
    rig.shows("x", false);
    rig.sent();
    rig.answered("key c ctrl shift");
    assert_eq!(rig.sent(), Vec::<Message>::new());
    rig.answered("key v ctrl");
    assert_eq!(presses(&rig.sent()), [Press::Pasting]);
}

#[test]
fn enter_carries_the_address_the_focus_line_showed_as_it_was_pressed() {
    let mut rig = rig();
    let link = validate(
        &json!({ "type": "text", "text": "link", "href": "https://example.com/", "focus": true }),
        &[],
    )
    .expect("a focused link");
    let linked = Update {
        reach: Reach {
            screen: None,
            held: false,
            withheld: false,
            behind: false,
            wheeling: Wheeling::default(),
        },
        ..update(layout(&link.root, START, &Theme::DEFAULT), false)
    };
    rig.receive(linked);
    rig.sent();
    rig.answered("key enter");
    assert_eq!(
        presses(&rig.sent()),
        [Press::Key(Key {
            key: String::from("enter"),
            char: None,
            modifiers: Modifiers::default(),
            seen: Some(String::from("https://example.com/")),
        })]
    );
}

#[test]
fn a_new_size_is_sent_and_the_same_size_is_not() {
    let mut rig = rig();
    rig.sent();
    rig.answered("size 80 24");
    assert_eq!(rig.sent(), Vec::<Message>::new());
    rig.answered("size 120 40");
    assert_eq!(
        rig.sent(),
        [Message::Resize(Size {
            columns: 120,
            rows: 40
        })]
    );
}

#[test]
fn the_loop_answers_commands_gives_up_waits_on_time_and_ends_with_the_application() {
    let (events, received) = mpsc::channel();
    let (sent, messages) = mpsc::channel();
    let stopping = Arc::new(Stopping::new(Arc::new(Set::default()), Box::new(|_| {})));
    let looping = thread::spawn(move || {
        let driver = Driver::new(
            Rc::new(Steady::started()),
            Box::new(move |message| drop(sent.send(message))),
            stopping,
        );
        run(driver, &received);
    });
    assert_eq!(messages.recv().expect("the size"), Message::Resize(START));
    let (reply, answer) = mpsc::channel();
    events
        .send(Event::Command {
            command: Command::Wait {
                quiet: Duration::ZERO,
                most: Duration::from_millis(30),
            },
            line: String::from("wait 0 30"),
            reply,
            client: 0,
        })
        .expect("the loop runs");
    assert_eq!(
        answer.recv().expect("the wait gives up"),
        Reply::busy(Vec::new())
    );
    events.send(Event::Closed).expect("the loop runs");
    looping.join().expect("the loop ends");
    let (events, received) = mpsc::channel::<Event>();
    drop(events);
    let stopping = Arc::new(Stopping::new(Arc::new(Set::default()), Box::new(|_| {})));
    run(
        Driver::new(Rc::new(Steady::started()), Box::new(drop), stopping),
        &received,
    );
}

#[test]
fn updates_are_forwarded_in_order_and_their_end_is_reported() {
    let (frames, updates) = async_channel::unbounded();
    let (events, received) = mpsc::channel();
    forward(updates, events);
    frames
        .send_blocking(update(frame("one", START), false))
        .expect("the forwarder listens");
    drop(frames);
    assert!(
        matches!(received.recv(), Ok(Event::Update(update)) if update.frame.text()[0] == "one")
    );
    assert!(matches!(received.recv(), Ok(Event::Closed)));
    let (frames, updates) = async_channel::unbounded();
    let (events, received) = mpsc::channel();
    drop(received);
    forward(updates, events);
    frames
        .send_blocking(update(frame("unread", START), false))
        .expect("the forwarder takes it");
}

#[test]
fn the_wait_of_a_client_that_left_is_dropped_at_once_and_a_live_wait_still_settles() {
    let mut rig = rig();
    rig.shows("first", false);
    rig.answered("key x");
    let left: Vec<mpsc::Receiver<Reply>> = (1..=100)
        .map(|client| rig.asked_by("wait 250 60000", client))
        .collect();
    assert_eq!(rig.driver.deadline(), Some(Duration::from_secs(60)));
    for client in 1..=100 {
        assert_eq!(rig.driver.handle(Event::Left(client)), Flow::Continue);
    }
    assert_eq!(rig.driver.deadline(), None);
    for dropped in &left {
        assert_eq!(dropped.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
    let live = rig.asked_by("wait 0 1000", 101);
    assert_eq!(rig.driver.handle(Event::Left(7)), Flow::Continue);
    assert_eq!(rig.driver.deadline(), Some(Duration::from_secs(1)));
    rig.shows("answered", true);
    let settled = live.try_recv().expect("the live wait settles");
    assert_eq!(settled.status, tx_control::Status::Ok);
    assert_eq!(settled.lines[0], "answered");
}
