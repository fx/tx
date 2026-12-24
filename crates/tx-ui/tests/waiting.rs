use std::{
    cell::RefCell, collections::VecDeque, future, path::PathBuf, rc::Rc, sync::Arc, time::Duration,
};

use serde_json::{Value, json};
use tx_plugin::{
    Cause, Clock, Effect, Engine, Failure, HostRequest, Isolate, Offer, Offered, Plugin, Reply,
    Settlement, Stopping, block_on,
};
use tx_ui::{
    Approval, Dimensions, Directory, First, Home, Inbox, Launch, Message, Modifiers, Opening,
    Pointed, Recorded, Sessions, Size, Start, Update, Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 12,
};

const WIDER: Size = Size {
    columns: 70,
    rows: 12,
};

const FIRST: &str = "first";
const SECOND: &str = "second";

struct Zero;

impl Clock for Zero {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trouble {
    None,
    View,
    Resume,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Viewed {
    Afresh,
    Unchanged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanting {
    Nothing,
    Dialog,
    Plugin,
}

type Act = Box<dyn FnOnce(&mut World)>;

enum Step {
    Result,
    Say(Message),
    Do(Act),
    Idle,
    Pass(Duration),
    Drawn,
    Close,
}

struct World {
    now: Duration,
    steps: VecDeque<Step>,
    log: Vec<String>,
    ready: usize,
    delivered: usize,
    keys: String,
    root: Value,
    chunks: bool,
    held: bool,
    chunked: bool,
    delivering: Duration,
    viewing: Duration,
    chain: usize,
    nap: Option<Duration>,
    again: Option<Duration>,
    wanting: Wanting,
    effects: Vec<Effect>,
    trouble: Trouble,
    accepts: usize,
    flood: usize,
    stopping: Arc<Stopping>,
    courier: &'static str,
    passed: Option<usize>,
    viewed: Viewed,
    updates: Vec<Update>,
}

impl World {
    fn reports(&mut self) -> bool {
        self.passed
            .as_mut()
            .is_some_and(|passed| std::mem::take(passed) > 0)
    }

    fn napped(&self) -> bool {
        self.nap.is_some_and(|nap| nap <= self.now)
    }

    fn flooded(&mut self) -> bool {
        let flooded = self.flood > 0;
        if flooded {
            self.flood -= 1;
            self.now += milliseconds(1);
        }
        flooded
    }

    fn wants(&mut self, wanting: Wanting) -> bool {
        let wants = self.wanting == wanting;
        if wants {
            self.wanting = Wanting::Nothing;
        }
        wants
    }
}

type Shared = Rc<RefCell<World>>;

#[derive(Clone)]
struct Scene(Shared);

struct Acting {
    shared: Shared,
    name: String,
}

struct Ticking(Shared);

impl Clock for Ticking {
    fn now(&self) -> Duration {
        self.0.borrow().now
    }
}

impl Engine for Scene {
    type Isolate = Acting;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        Some(Arc::clone(&self.0.borrow().stopping))
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Acting, Failure>> {
        future::ready(Ok(Acting {
            shared: Rc::clone(&self.0),
            name: plugin.entry.clone().unwrap_or_default(),
        }))
    }
}

fn failed(message: &str) -> Failure {
    Failure {
        cause: Cause::Exception,
        message: message.to_owned(),
        position: None,
    }
}

impl Isolate for Acting {
    fn offered(&self) -> Offered {
        Offered {
            screen: true,
            command: false,
            provider: false,
            stopping: false,
        }
    }

    fn call(
        &mut self,
        _: Offer,
        member: &str,
        arguments: &[Value],
    ) -> impl Future<Output = Result<Reply, Failure>> {
        let mut world = self.shared.borrow_mut();
        let reply = match member {
            "view" => {
                world.log.push(format!("{} view", self.name));
                let viewing = world.viewing;
                world.now += viewing;
                if world.viewed == Viewed::Unchanged {
                    return future::ready(Ok(Reply::Unchanged));
                }
                if world.trouble == Trouble::View {
                    json!("not a node")
                } else {
                    let line = format!("{} {}{}", self.name, world.delivered, world.keys);
                    json!({ "type": "col", "children": [{ "type": "text", "text": line }, world.root] })
                }
            }
            "key" => {
                let key = arguments[0]["key"].as_str().unwrap_or_default().to_owned();
                world.keys.push_str(&key);
                world.log.push(format!("key {key}"));
                if key == "q" {
                    let viewing = world.viewing;
                    world.now += viewing;
                    world.stopping.quit(None);
                }
                Value::Null
            }
            _ => {
                let line = format!(
                    "event {}",
                    arguments[0]["type"].as_str().unwrap_or_default()
                );
                world.log.push(line);
                Value::Null
            }
        };
        future::ready(Ok(Reply::Value(reply)))
    }

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
        let asks = self.shared.borrow_mut().wants(Wanting::Dialog);
        let request = asks.then(|| HostRequest {
            id: 1,
            member: String::from("input"),
            argument: json!({ "message": "Name" }),
        });
        future::ready(Ok(request.into_iter().collect()))
    }

    fn settle(&mut self, _: u64, _: Settlement) -> impl Future<Output = Result<(), Failure>> {
        future::ready(Ok(()))
    }

    fn show(&mut self, _: bool) -> impl Future<Output = Result<(), Failure>> {
        future::ready(Ok(()))
    }

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
        let mut world = self.shared.borrow_mut();
        if self.name == world.courier && world.napped() {
            world.nap = world.again.map(|again| world.now + again);
            world.ready += 1;
        } else if world.chunks && world.held {
            return future::ready(Ok(false));
        }
        if self.name != world.courier {
            return future::ready(Ok(world.reports()));
        }
        if world.ready == 0 {
            return future::ready(Ok(false));
        }
        if world.trouble == Trouble::Resume {
            return future::ready(Err(failed("broken by a result")));
        }
        let ready = std::mem::take(&mut world.ready);
        world.delivered += ready;
        world.passed = world.passed.map(|passed| passed + ready);
        let delivering = world.delivering;
        world.now += delivering;
        world.log.push(format!("deliver {ready}"));
        world.chunked = world.chunks;
        if world.chain > 0 {
            world.chain -= 1;
            world.steps.push_front(Step::Result);
        }
        if world.wants(Wanting::Plugin) {
            world.effects.push(Effect::Open(String::from(SECOND)));
        }
        future::ready(Ok(true))
    }

    fn effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.shared.borrow_mut().effects)
    }

    fn until(&self) -> Option<Duration> {
        let world = self.shared.borrow();
        world.nap.map(|nap| nap.saturating_sub(world.now))
    }

    fn hold(&mut self, held: bool) {
        self.shared.borrow_mut().held = held;
    }

    fn chunked(&mut self) -> bool {
        std::mem::take(&mut self.shared.borrow_mut().chunked)
    }
}

fn launch(name: &str) -> Launch {
    Launch {
        plugin: Plugin {
            marketplace: PathBuf::new(),
            entry: Some(name.to_owned()),
            ..Plugin::default()
        },
        name: name.to_owned(),
        args: Vec::new(),
    }
}

struct Named;

impl Directory for Named {
    fn open(&self, name: &str) -> Opening {
        Opening::Launch(launch(name))
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        Ok(())
    }
}

struct Script(Shared);

impl Script {
    fn step(&mut self) -> Option<Waited> {
        let step = self.0.borrow_mut().steps.pop_front()?;
        Some(match step {
            Step::Result => {
                self.0.borrow_mut().ready += 1;
                Waited::Message(Message::Wake)
            }
            Step::Say(message) => Waited::Message(message),
            Step::Do(act) => {
                act(&mut self.0.borrow_mut());
                Waited::Message(Message::Drawn(0))
            }
            Step::Idle => Waited::Timeout,
            Step::Pass(passed) => {
                self.0.borrow_mut().now += passed;
                Waited::Timeout
            }
            Step::Drawn => {
                let paced = self.0.borrow().updates.last().and_then(|last| last.paced);
                Waited::Message(Message::Drawn(paced.expect("a paced update")))
            }
            Step::Close => Waited::Closed,
        })
    }
}

impl Inbox for Script {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        while matches!(self.0.borrow().steps.front(), Some(Step::Idle)) {
            self.0.borrow_mut().steps.pop_front();
        }
        let waited = self.step().unwrap_or(Waited::Closed);
        Box::pin(future::ready(waited))
    }

    fn take(&mut self) -> Waited {
        if self.0.borrow_mut().flooded() {
            return Waited::Message(Message::Drawn(0));
        }
        self.step().unwrap_or(Waited::Timeout)
    }
}

fn key(name: &str) -> Step {
    Step::Say(Message::Press(
        press(name, Some(name), Modifiers::default()).expect("a key"),
    ))
}

fn cell() -> Step {
    Step::Say(Message::Cell(Dimensions::new(9.0, 18.0).expect("a cell")))
}

fn act(act: impl FnOnce(&mut World) + 'static) -> Step {
    Step::Do(Box::new(act))
}

fn world() -> World {
    World {
        now: Duration::ZERO,
        steps: VecDeque::new(),
        log: Vec::new(),
        ready: 0,
        delivered: 0,
        keys: String::new(),
        root: json!({ "type": "text", "text": "" }),
        chunks: false,
        held: false,
        chunked: false,
        delivering: Duration::ZERO,
        viewing: Duration::ZERO,
        chain: 0,
        nap: None,
        again: None,
        wanting: Wanting::Nothing,
        effects: Vec::new(),
        trouble: Trouble::None,
        accepts: usize::MAX,
        flood: 0,
        stopping: Arc::new(Stopping::new(Arc::new(Zero), Box::new(|_| {}))),
        courier: FIRST,
        passed: None,
        viewed: Viewed::Afresh,
        updates: Vec::new(),
    }
}

fn milliseconds(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn sent(update: &Update) -> String {
    let line = update.frame.text().into_iter().next().unwrap_or_default();
    [
        Some(format!("send {}", line.trim_end())),
        update.answered.then(|| String::from("answered")),
        update.paced.map(|_| String::from("paced")),
        update.quit.then(|| String::from("quit")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn served(world: World, script: impl FnOnce(&Sessions<Scene>) -> Vec<Step>) -> World {
    served_when(false, world, script)
}

fn served_when(
    driven: bool,
    world: World,
    script: impl FnOnce(&Sessions<Scene>) -> Vec<Step>,
) -> World {
    let shared: Shared = Rc::new(RefCell::new(world));
    let sessions = block_on(Sessions::start(
        Scene(Rc::clone(&shared)),
        Start {
            driven,
            home: Home::Unclaimed,
            first: First::Plugin(launch(FIRST)),
        },
        Rc::new(Ticking(Rc::clone(&shared))),
        Box::new(Named),
        SIZE,
    ));
    let steps = script(&sessions);
    let mut started = false;
    shared.borrow_mut().steps = steps.into();
    block_on(serve(
        sessions,
        &mut Script(Rc::clone(&shared)),
        &mut |update: Update| {
            let mut world = shared.borrow_mut();
            world.updates.push(update.clone());
            if std::mem::replace(&mut started, true) {
                let line = sent(&update);
                world.log.push(line);
            } else {
                world.log.clear();
            }
            world.accepts -= 1;
            world.accepts > 0
        },
    ));
    Rc::into_inner(shared)
        .expect("the loop has ended")
        .into_inner()
}

fn logged(world: World, steps: Vec<Step>) -> Vec<String> {
    served(world, |_| steps).log
}

#[test]
fn results_waiting_behind_other_messages_are_delivered_before_one_description() {
    let log = logged(
        world(),
        vec![
            Step::Result,
            cell(),
            Step::Result,
            Step::Say(Message::Drawn(0)),
            Step::Result,
            Step::Result,
        ],
    );
    assert_eq!(
        log,
        ["deliver 1", "deliver 3", "first view", "send first 4"]
    );
}

fn kept(world: World, steps: Vec<Step>) -> Vec<String> {
    let mut script = vec![act(|world| world.viewed = Viewed::Unchanged)];
    script.extend(steps);
    logged(world, script)
}

#[test]
fn results_that_leave_the_description_unchanged_send_no_update_and_input_is_answered() {
    let log = kept(
        world(),
        vec![
            Step::Result,
            Step::Idle,
            Step::Idle,
            Step::Result,
            Step::Idle,
            Step::Idle,
            key("a"),
            act(|world| world.viewed = Viewed::Afresh),
            Step::Result,
        ],
    );
    assert_eq!(
        log,
        [
            "deliver 1",
            "first view",
            "deliver 1",
            "first view",
            "key a",
            "first view",
            "send first 0, answered",
            "deliver 1",
            "first view",
            "send first 3a",
        ]
    );
}

#[test]
fn a_wait_that_ends_before_a_sleep_is_due_sends_nothing_and_the_sleep_is_delivered_when_it_is() {
    let script = || {
        vec![
            act(|world| world.nap = Some(world.now + milliseconds(5))),
            Step::Pass(milliseconds(4)),
            act(|world| world.log.push(String::from("early"))),
            Step::Pass(milliseconds(1)),
        ]
    };
    assert_eq!(
        kept(world(), script()),
        ["early", "deliver 1", "first view"]
    );
    assert_eq!(
        logged(world(), script()),
        ["early", "deliver 1", "first view", "send first 1"]
    );
}

#[test]
fn a_wake_up_that_brings_nothing_sends_nothing_and_one_that_brings_text_to_copy_is_sent() {
    let wake = || Step::Say(Message::Wake);
    for viewed in [Viewed::Unchanged, Viewed::Afresh] {
        let served = served(world(), |_| {
            vec![
                act(move |world| world.viewed = viewed),
                wake(),
                Step::Idle,
                act(|world| {
                    world.log.push(String::from("nothing"));
                    let copied = Effect::Clipboard(String::from("copied"));
                    world.effects.push(copied);
                }),
                wake(),
            ]
        });
        assert_eq!(served.log, ["nothing", "send first 0"]);
        assert_eq!(served.updates[1].clipboard.as_deref(), Some("copied"));
    }
}

#[test]
fn a_pointer_event_and_a_key_that_change_nothing_are_answered_with_the_same_frame() {
    let clicked = Pointed::Click {
        id: Some(String::from("row")),
        count: 1,
        open: None,
    };
    let served = served(world(), |sessions| {
        vec![
            act(|world| world.viewed = Viewed::Unchanged),
            Step::Say(Message::Pointer(sessions.screen(), clicked)),
            key("a"),
        ]
    });
    assert_eq!(
        served.log,
        [
            "event click",
            "first view",
            "send first 0, answered",
            "key a",
            "first view",
            "send first 0, answered",
        ]
    );
    assert_eq!(served.updates.len(), 3);
    assert!(
        served
            .updates
            .iter()
            .all(|update| update.frame == served.updates[0].frame)
    );
}

#[test]
fn a_key_answered_with_the_kept_frame_is_answered_before_a_sleep_that_ends_meanwhile() {
    let nap = act(|world| {
        world.nap = Some(world.now + milliseconds(5));
        world.viewing = milliseconds(5);
    });
    assert_eq!(
        kept(world(), vec![nap, key("a")]),
        [
            "key a",
            "first view",
            "send first 0, answered",
            "deliver 1",
            "first view",
        ]
    );
}

#[test]
fn a_reloaded_plugin_never_shows_the_frame_it_had_before() {
    let mut script = vec![act(|world| world.viewed = Viewed::Unchanged)];
    script.push(Step::Say(Message::Press(
        press("f8", None, Modifiers::default()).expect("a key"),
    )));
    let served = served(world(), |_| script);
    let last = &served.updates.last().expect("an update").frame;
    assert_ne!(last, &served.updates[0].frame);
    assert_eq!(last.text().concat(), "");
}

#[test]
fn a_view_unchanged_before_anything_was_described_draws_an_empty_screen() {
    let mut empty = world();
    empty.viewed = Viewed::Unchanged;
    let log = logged(
        empty,
        vec![
            key("a"),
            Step::Result,
            Step::Idle,
            Step::Idle,
            act(|world| world.viewed = Viewed::Afresh),
            key("b"),
        ],
    );
    assert_eq!(
        log,
        [
            "key a",
            "first view",
            "send , answered",
            "deliver 1",
            "first view",
            "key b",
            "first view",
            "send first 1ab, answered",
        ]
    );
}

#[test]
fn what_waits_to_be_handed_over_is_sent_with_an_unchanged_description() {
    let text = || String::from("copied");
    let address = || String::from("https://example.com/");
    for (effect, driven, clipboard, open, recorded) in [
        (
            Effect::Clipboard(text()),
            false,
            Some(text()),
            vec![],
            vec![],
        ),
        (
            Effect::Browse(address()),
            false,
            None,
            vec![address()],
            vec![],
        ),
        (
            Effect::Clipboard(text()),
            true,
            None,
            vec![],
            vec![Recorded::Clipboard(text())],
        ),
        (
            Effect::Browse(address()),
            true,
            None,
            vec![],
            vec![Recorded::Open(address())],
        ),
    ] {
        let served = served_when(driven, world(), |_| {
            vec![
                act(|world| world.viewed = Viewed::Unchanged),
                act(|world| world.effects.push(effect)),
                Step::Result,
            ]
        });
        assert_eq!(served.log, ["deliver 1", "first view", "send first 0"]);
        assert_eq!(served.updates.len(), 2);
        let handed = &served.updates[1];
        assert_eq!(handed.clipboard, clipboard);
        assert_eq!(handed.open, open);
        assert_eq!(handed.recorded, recorded);
    }
}

#[test]
fn an_unchanged_description_still_paces_a_stream() {
    let mut streaming = world();
    streaming.chunks = true;
    assert_eq!(
        kept(streaming, vec![Step::Result]),
        ["deliver 1", "first view", "send first 0, paced"]
    );
}

#[test]
fn a_result_that_waited_for_a_paced_frame_and_changes_nothing_sends_no_update() {
    let mut streaming = world();
    streaming.chunks = true;
    let waiting = act(|world| {
        world.chunks = false;
        world.ready = 1;
    });
    assert_eq!(
        kept(
            streaming,
            vec![Step::Result, Step::Idle, Step::Idle, waiting, Step::Drawn]
        ),
        [
            "deliver 1",
            "first view",
            "send first 0, paced",
            "deliver 1",
            "first view",
        ]
    );
}

#[test]
fn an_update_already_due_is_sent_after_an_unchanged_description() {
    assert_eq!(
        kept(world(), vec![cell(), Step::Result, cell()]),
        ["send first 0", "deliver 1", "first view", "send first 0"]
    );
}

#[test]
fn an_unchanged_description_is_drawn_again_with_what_the_host_draws_over_or_in_it() {
    for root in [
        json!({ "type": "spinner" }),
        json!({ "type": "input", "id": "name", "request": { "message": "Name" } }),
    ] {
        let mut world = world();
        world.root = root;
        assert_eq!(
            kept(world, vec![Step::Result]),
            ["deliver 1", "first view", "send first 0"]
        );
    }
    let mut asking = world();
    asking.wanting = Wanting::Dialog;
    let log = kept(asking, vec![Step::Result]);
    assert_eq!(log[..2], ["deliver 1", "first view"]);
    assert_eq!(log.len(), 3);
}

fn described(delivering: u64) -> Vec<String> {
    let mut world = world();
    world.delivering = milliseconds(delivering);
    world.chain = 7;
    logged(world, vec![Step::Result])
        .into_iter()
        .filter(|line| line.starts_with("send"))
        .collect()
}

#[test]
fn a_steady_stream_is_described_again_sixteen_milliseconds_after_the_first_result() {
    let every = ["send first 1", "send first 2", "send first 3"];
    assert_eq!(described(17)[..3], every);
    assert_eq!(described(16)[..3], every);
    assert_eq!(
        described(15),
        [
            "send first 2",
            "send first 4",
            "send first 6",
            "send first 8"
        ]
    );
    assert_eq!(described(4), ["send first 4", "send first 8"]);
    assert_eq!(described(0), ["send first 8"]);
}

#[test]
fn a_bound_that_passes_while_the_loop_looks_at_what_is_waiting_is_kept() {
    let late = act(|world| world.now += milliseconds(16));
    let log = logged(world(), vec![Step::Result, Step::Idle, Step::Result, late]);
    assert_eq!(
        log,
        [
            "deliver 1",
            "first view",
            "send first 1",
            "deliver 1",
            "first view",
            "send first 2",
        ]
    );
}

#[test]
fn messages_that_keep_arriving_while_the_loop_looks_do_not_hold_back_the_description() {
    let mut flooding = world();
    flooding.flood = 1000;
    let served = served(flooding, |_| vec![Step::Result, key("a")]);
    assert_eq!(
        served.log,
        [
            "deliver 1",
            "first view",
            "send first 1",
            "key a",
            "first view",
            "send first 1a, answered",
        ]
    );
    assert_eq!(1000 - served.flood, 17);
}

#[test]
fn a_key_waiting_behind_results_is_answered_before_a_description_they_ask_for() {
    for delivering in [0, 100] {
        let mut world = world();
        world.delivering = milliseconds(delivering);
        let log = logged(world, vec![Step::Result, cell(), Step::Result, key("a")]);
        assert_eq!(
            log,
            [
                "deliver 1",
                "deliver 1",
                "key a",
                "first view",
                "send first 2a, answered",
            ]
        );
    }
}

#[test]
fn messages_behind_a_waiting_key_keep_their_place() {
    let log = logged(
        world(),
        vec![Step::Result, key("a"), Step::Result, key("b"), cell()],
    );
    assert_eq!(
        log,
        [
            "deliver 1",
            "key a",
            "first view",
            "send first 1a, answered",
            "deliver 1",
            "key b",
            "first view",
            "send first 2ab, answered",
            "send first 2ab",
        ]
    );
}

#[test]
fn a_pointer_event_waiting_behind_results_is_answered_before_a_description_they_ask_for() {
    for delivering in [0, 100] {
        let mut world = world();
        world.delivering = milliseconds(delivering);
        let clicked = Pointed::Click {
            id: Some(String::from("row")),
            count: 1,
            open: None,
        };
        let served = served(world, |sessions| {
            vec![
                Step::Result,
                cell(),
                Step::Say(Message::Pointer(sessions.screen(), clicked)),
            ]
        });
        assert_eq!(
            served.log,
            [
                "deliver 1",
                "event click",
                "first view",
                "send first 1, answered",
            ]
        );
    }
}

#[test]
fn an_input_that_asks_for_no_description_is_answered_with_the_results_before_it() {
    let expected = ["deliver 1", "first view", "send first 1, answered"];

    let served = served(world(), |sessions| {
        vec![
            Step::Result,
            Step::Say(Message::Pointer(sessions.screen(), Pointed::Hover(None))),
        ]
    });
    assert_eq!(served.log, expected);

    let mut focused = world();
    focused.root =
        json!({ "type": "input", "id": "name", "focus": true, "request": { "message": "Name" } });
    assert_eq!(logged(focused, vec![Step::Result, key("a")]), expected);

    let mut linked = world();
    linked.root =
        json!({ "type": "text", "text": "docs", "focus": true, "href": "https://example.com/" });
    assert_eq!(logged(linked, vec![Step::Result, key("enter")]), expected);

    let mut asking = world();
    asking.wanting = Wanting::Dialog;
    let log = logged(asking, vec![Step::Result, key("a")]);
    assert_eq!(log[..2], ["deliver 1", "first view"]);
    assert_eq!(log.len(), 3);
    assert!(log[2].ends_with(", answered"), "{log:?}");
}

fn slept_through(world: World, name: &str) -> Vec<String> {
    let nap = act(|world| {
        world.nap = Some(world.now + milliseconds(5));
        world.viewing = milliseconds(5);
    });
    logged(world, vec![nap, key(name)])
}

#[test]
fn a_sleep_that_ends_while_a_key_is_answered_is_delivered_after_the_answer() {
    let answered = ["key a", "first view", "send first 0a, answered"];

    let log = slept_through(world(), "a");
    assert_eq!(log[..3], answered);
    assert_eq!(log[3..], ["deliver 1", "first view", "send first 1a"]);

    let mut failing = world();
    failing.trouble = Trouble::Resume;
    let log = slept_through(failing, "a");
    assert_eq!(log[..3], answered);
    assert_eq!(log[3..], ["send first failed"]);

    let mut opening = world();
    opening.wanting = Wanting::Plugin;
    let log = slept_through(opening, "a");
    assert_eq!(log[..3], answered);
    assert_eq!(log[3..], ["deliver 1", "second view", "send second 1a"]);
}

#[test]
fn an_answer_refused_while_a_sleep_is_due_ends_the_loop() {
    let mut refusing = world();
    refusing.accepts = 2;
    assert_eq!(
        slept_through(refusing, "a"),
        ["key a", "first view", "send first 0a, answered"]
    );
}

fn resized_through_a_sleep(world: World) -> Vec<String> {
    let nap = act(|world| {
        world.nap = Some(world.now + milliseconds(5));
        world.viewing = milliseconds(5);
    });
    logged(
        world,
        vec![nap, Step::Say(Message::Resize(WIDER)), key("a")],
    )
}

#[test]
fn a_description_a_resize_asked_for_is_sent_before_a_sleep_that_ends_meanwhile_and_a_key() {
    assert_eq!(
        resized_through_a_sleep(world()),
        [
            "first view",
            "send first 0",
            "deliver 1",
            "key a",
            "first view",
            "send first 1a, answered",
        ]
    );

    let mut refusing = world();
    refusing.accepts = 2;
    assert_eq!(
        resized_through_a_sleep(refusing),
        ["first view", "send first 0"]
    );
}

fn choosing() -> World {
    let mut choosing = world();
    choosing.root = json!({
        "type": "select",
        "id": "pick",
        "focus": true,
        "request": { "message": "Pick", "options": [{ "label": "one", "value": 1 }] },
    });
    choosing
}

#[test]
fn a_selection_settles_after_the_next_frame_while_results_and_sleeps_never_pause() {
    let busy = act(|world| {
        world.delivering = milliseconds(130);
        world.nap = Some(world.now + milliseconds(5));
        world.again = Some(milliseconds(5));
        world.chain = 3;
    });
    let log = logged(choosing(), vec![key("enter"), busy, Step::Result]);
    assert_eq!(
        log[..8],
        [
            "send first 0, answered",
            "deliver 1",
            "first view",
            "send first 1",
            "event submit",
            "first view",
            "send first 1",
            "deliver 2",
        ]
    );
}

#[test]
fn a_selection_that_settles_while_a_resize_is_described_is_handled_after_that_frame() {
    let slowly = act(|world| world.viewing = milliseconds(120));
    assert_eq!(
        logged(
            choosing(),
            vec![key("enter"), slowly, Step::Say(Message::Resize(WIDER))]
        ),
        [
            "send first 0, answered",
            "first view",
            "send first 0",
            "event submit",
            "first view",
            "send first 0",
        ]
    );
}

#[test]
fn sleeps_that_end_during_every_view_let_each_message_through() {
    let sleeping = act(|world| {
        world.nap = Some(world.now);
        world.again = Some(milliseconds(16));
        world.viewing = milliseconds(20);
    });
    assert_eq!(
        logged(
            world(),
            vec![sleeping, Step::Idle, cell(), Step::Idle, key("a")]
        ),
        [
            "deliver 1",
            "first view",
            "send first 1",
            "deliver 1",
            "first view",
            "send first 2",
            "key a",
            "first view",
            "send first 2a, answered",
            "deliver 1",
            "first view",
            "send first 3a",
        ]
    );
}

#[test]
fn a_sleep_that_ends_when_nothing_new_is_described_adds_no_frame() {
    let nap = act(|world| world.nap = Some(world.now));
    assert_eq!(
        logged(world(), vec![nap]),
        ["deliver 1", "first view", "send first 1"]
    );
}

#[test]
fn the_first_frame_is_sent_before_a_key_when_a_result_is_already_delivered() {
    let mut early = world();
    early.ready = 1;
    assert_eq!(
        logged(early, vec![key("a")]),
        ["key a", "first view", "send first 1a, answered"]
    );
}

#[test]
fn a_key_that_asks_for_a_stop_is_not_answered_before_the_stop() {
    assert_eq!(slept_through(world(), "q"), ["key q", "send first 0, quit"]);
}

#[test]
fn a_chunk_described_by_a_key_is_paced() {
    let mut world = world();
    world.chunks = true;
    let log = logged(
        world,
        vec![Step::Result, key("a"), Step::Result, Step::Result],
    );
    assert_eq!(
        log,
        [
            "deliver 1",
            "key a",
            "first view",
            "send first 1a, answered, paced",
            "send first 1a, paced",
        ]
    );
}

#[test]
fn a_paced_frame_and_the_one_a_later_result_asks_for_are_each_sent_with_a_mark() {
    let mut world = world();
    world.chunks = true;
    let log = logged(
        world,
        vec![
            Step::Result,
            act(|world| {
                world.nap = Some(world.now + milliseconds(5));
                world.viewing = milliseconds(5);
            }),
            Step::Say(Message::Resize(WIDER)),
            Step::Say(Message::Drawn(0)),
            cell(),
        ],
    );
    assert_eq!(
        log,
        [
            "deliver 1",
            "first view",
            "send first 1, paced",
            "deliver 1",
            "first view",
            "send first 2, paced",
        ]
    );
}

#[test]
fn a_failure_with_a_key_waiting_is_shown_once() {
    let mut resumed = world();
    resumed.trouble = Trouble::Resume;
    assert_eq!(
        logged(resumed, vec![Step::Result, key("a")]),
        ["send first failed", "send first failed, answered"]
    );

    let failing = act(|world| world.trouble = Trouble::View);
    assert_eq!(
        logged(world(), vec![Step::Result, failing, key("a")]),
        [
            "deliver 1",
            "key a",
            "first view",
            "send first failed, answered",
        ]
    );
}

fn stop() -> Step {
    act(|world| {
        world.stopping.quit(None);
    })
}

#[test]
fn a_stop_asked_while_a_key_waits_withholds_the_key_and_the_description() {
    assert_eq!(
        logged(world(), vec![Step::Result, stop(), key("a")]),
        ["deliver 1", "send first 0, quit"]
    );
}

#[test]
fn a_stop_asked_while_nothing_else_happens_withholds_the_key_behind_it() {
    assert_eq!(
        logged(world(), vec![stop(), key("a")]),
        ["send first 0, quit"]
    );
}

#[test]
fn a_reload_waiting_behind_a_result_is_described_once() {
    assert_eq!(
        logged(world(), vec![Step::Result, key("f8")]),
        ["deliver 1", "first view", "send first 1, answered"]
    );
}

#[test]
fn a_closed_inbox_behind_a_result_ends_the_loop() {
    assert_eq!(
        logged(world(), vec![Step::Result, Step::Close, key("a")]),
        ["deliver 1"]
    );
}

#[test]
fn a_result_that_opens_another_plugin_shows_that_plugin() {
    let mut world = world();
    world.wanting = Wanting::Plugin;
    assert_eq!(
        logged(world, vec![Step::Result, cell(), key("a")]),
        [
            "deliver 1",
            "second view",
            "send second 1",
            "send second 1",
            "key a",
            "second view",
            "send second 1a, answered",
        ]
    );
}

fn passes_from(courier: &'static str) -> Step {
    act(move |world| {
        world.courier = courier;
        world.passed = Some(0);
        world.delivering = milliseconds(16);
    })
}

#[test]
fn a_result_a_hidden_plugin_s_round_delivers_is_outdated_from_before_that_round() {
    let mut opening = world();
    opening.wanting = Wanting::Plugin;
    let log = logged(
        opening,
        vec![
            Step::Result,
            Step::Idle,
            passes_from(FIRST),
            Step::Result,
            cell(),
        ],
    );
    assert_eq!(log[..3], ["deliver 1", "second view", "send second 1"]);
    assert_eq!(
        log[3..],
        ["deliver 1", "second view", "send second 2", "send second 2"]
    );
}

fn asleep_through_a_late_round(waiting: Step) -> Vec<String> {
    let mut opening = world();
    opening.wanting = Wanting::Plugin;
    let mut log = logged(
        opening,
        vec![
            Step::Result,
            Step::Idle,
            passes_from(FIRST),
            act(|world| world.nap = Some(world.now + milliseconds(5))),
            Step::Result,
            waiting,
        ],
    );
    let later = log.split_off(3);
    assert_eq!(log, ["deliver 1", "second view", "send second 1"]);
    later
}

#[test]
fn a_hidden_plugin_s_sleep_that_ends_during_a_late_round_waits_for_the_description_or_the_input() {
    assert_eq!(
        asleep_through_a_late_round(cell()),
        [
            "deliver 1",
            "second view",
            "send second 2",
            "deliver 1",
            "second view",
            "send second 3",
            "send second 3",
        ]
    );
    assert_eq!(
        asleep_through_a_late_round(key("a")),
        [
            "deliver 1",
            "key a",
            "second view",
            "send second 2a, answered",
            "deliver 1",
            "second view",
            "send second 3a",
        ]
    );
}

#[test]
fn a_result_delivered_by_a_plugin_opened_later_is_shown_after_the_same_round() {
    let mut opening = world();
    opening.wanting = Wanting::Plugin;
    let log = logged(
        opening,
        vec![
            Step::Result,
            Step::Idle,
            act(|world| world.effects.push(Effect::Open(String::from(FIRST)))),
            Step::Say(Message::Wake),
            Step::Idle,
            passes_from(SECOND),
            Step::Result,
            cell(),
        ],
    );
    assert_eq!(log[..3], ["deliver 1", "second view", "send second 1"]);
    assert_eq!(log[3..5], ["first view", "send first 1"]);
    assert_eq!(
        log[5..],
        ["deliver 1", "first view", "send first 2", "send first 2"]
    );
}

#[test]
fn a_result_of_a_hidden_plugin_asks_for_no_description() {
    assert_eq!(
        logged(
            world(),
            vec![key("f9"), Step::Idle, Step::Result, cell(), Step::Idle]
        ),
        [
            "send tx: no plugin claims the home screen, answered",
            "deliver 1",
            "send tx: no plugin claims the home screen",
        ]
    );
}

fn slept_while_hidden(prepare: impl FnOnce(&mut World) + 'static) -> World {
    let mut opening = world();
    opening.wanting = Wanting::Plugin;
    let mut slept = served(opening, |_| {
        vec![
            Step::Result,
            Step::Idle,
            act(|world| {
                world.nap = Some(world.now + milliseconds(5));
                prepare(world);
            }),
            Step::Pass(milliseconds(5)),
            Step::Pass(milliseconds(5)),
        ]
    });
    let later = slept.log.split_off(3);
    assert_eq!(slept.log, ["deliver 1", "second view", "send second 1"]);
    slept.log = later;
    slept
}

#[test]
fn a_hidden_plugin_s_sleep_that_ends_sends_nothing_even_when_the_plugin_fails() {
    let polling = slept_while_hidden(|world| world.again = Some(milliseconds(5)));
    assert_eq!(polling.log, ["deliver 1", "deliver 1"]);
    assert_eq!(polling.updates.len(), 2);

    let failing = slept_while_hidden(|world| world.trouble = Trouble::Resume);
    assert_eq!(failing.log, Vec::<String>::new());
    assert_eq!(failing.updates.len(), 2);
}

#[test]
fn what_waits_to_be_handed_over_when_a_hidden_plugin_s_sleep_ends_is_sent() {
    let copying = slept_while_hidden(|world| {
        world
            .effects
            .push(Effect::Clipboard(String::from("copied")));
    });
    assert_eq!(copying.log, ["deliver 1", "send second 1"]);
    assert_eq!(copying.updates[2].clipboard.as_deref(), Some("copied"));

    let address = "https://example.com/";
    let browsing =
        slept_while_hidden(move |world| world.effects.push(Effect::Browse(address.to_owned())));
    assert_eq!(browsing.log, ["deliver 1", "send second 1"]);
    assert_eq!(browsing.updates[2].open, [address]);

    let opening = slept_while_hidden(|world| world.effects.push(Effect::Open(String::from(FIRST))));
    assert_eq!(opening.log, ["deliver 1", "first view", "send first 2"]);
}
