use std::{
    cell::RefCell,
    collections::VecDeque,
    fs, future,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError, mpsc},
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{Desktop, Grant, Limits, Notify, Plugin, block_on};
use tx_ui::{
    Approval, Arrival, Directory, Fingerprint, First, Home, Inbox, Launch, Message, Modifiers,
    Opening, Press, Sessions, Size, Source, Start, Steady, Update, Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 40,
    rows: 4,
};

const WIDER: Size = Size {
    columns: 50,
    rows: 4,
};

const RECORDER: &str = "let log = \"\";\nlet views = 0;\ntx.mount({\n  view: (size: Size) => { views += 1; return { type: \"text\", text: `${log}|${size.columns}|${views}` }; },\n  key: (key: Key) => { log += key.key; },\n  paste: (text: string) => { log += text; },\n});\n";

const STREAMER: &str = "let keys = \"\";\nlet results = 0;\ntx.mount({\n  view: () => ({ type: \"text\", text: `${keys}|${results}` }),\n  key: (key: Key) => {\n    keys += key.key;\n    if (key.key === \"a\") {\n      for (let at = 0; at < 40; at += 1) {\n        void tx.plugins.list().then(() => { results += 1; });\n      }\n    }\n  },\n});\n";

struct Market {
    directory: TempDir,
}

impl Market {
    fn new(source: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
        Self { directory }
    }

    fn launch(&self) -> Launch {
        Launch {
            plugin: Plugin {
                marketplace: self.directory.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant: Grant {
                    plugins: true,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("sample"),
            args: Vec::new(),
        }
    }

    fn sessions(&self, notify: Option<Notify>) -> Sessions<Desktop> {
        block_on(Sessions::start(
            Desktop::new("3.0.0-test", Limits::default()).serving(notify, Arc::new(Vec::new)),
            Start {
                driven: false,
                home: Home::Unclaimed,
                first: First::Plugin(self.launch()),
            },
            Rc::new(Steady::started()),
            Box::new(Served(self.launch())),
            SIZE,
        ))
    }
}

struct Served(Launch);

impl Directory for Served {
    fn open(&self, _: &str) -> Opening {
        Opening::Launch(self.0.clone())
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    Wait(Waited),
    Take(Waited),
    Update(String, bool),
}

type Trace = Rc<RefCell<Vec<Seen>>>;

struct Queued {
    batches: VecDeque<Vec<Waited>>,
    queue: VecDeque<Waited>,
    trace: Trace,
}

impl Inbox for Queued {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        if self.queue.is_empty() {
            self.queue = self.batches.pop_front().unwrap_or_default().into();
        }
        let waited = self.queue.pop_front().unwrap_or(Waited::Closed);
        self.trace.borrow_mut().push(Seen::Wait(waited.clone()));
        Box::pin(future::ready(waited))
    }

    fn take(&mut self) -> Waited {
        let waited = self.queue.pop_front().unwrap_or(Waited::Timeout);
        self.trace.borrow_mut().push(Seen::Take(waited.clone()));
        waited
    }
}

fn key(name: &str) -> Message {
    Message::Press(press(name, Some(name), Modifiers::default()).expect("a key"))
}

fn wakes(count: usize) -> Vec<Waited> {
    vec![Waited::Message(Message::Wake); count]
}

fn message(message: Message) -> Waited {
    Waited::Message(message)
}

fn served(batches: Vec<Vec<Waited>>) -> Vec<Seen> {
    let market = Market::new(RECORDER);
    let trace: Trace = Rc::default();
    let mut inbox = Queued {
        batches: batches.into(),
        queue: VecDeque::new(),
        trace: Rc::clone(&trace),
    };
    block_on(serve(
        market.sessions(None),
        &mut inbox,
        &mut |update: Update| {
            let line = update.frame.text().into_iter().next().unwrap_or_default();
            trace
                .borrow_mut()
                .push(Seen::Update(line.trim_end().to_owned(), update.answered));
            true
        },
    ));
    trace.take()
}

fn shown(line: &str, answered: bool) -> Seen {
    Seen::Update(line.to_owned(), answered)
}

fn taken(count: usize) -> Vec<Seen> {
    vec![Seen::Take(message(Message::Wake)); count]
}

#[test]
fn forty_queued_wake_ups_and_a_key_give_two_updates() {
    let mut batch = wakes(40);
    batch.push(message(key("a")));
    let trace = served(vec![batch]);
    let expected = [
        vec![shown("|40|1", false), Seen::Wait(message(Message::Wake))],
        taken(39),
        vec![
            Seen::Take(message(key("a"))),
            shown("|40|1", false),
            shown("a|40|2", true),
            Seen::Wait(Waited::Closed),
        ],
    ]
    .concat();
    assert_eq!(trace, expected);
}

#[test]
fn a_wake_up_after_a_key_is_not_combined_with_one_before_it() {
    let trace = served(vec![vec![
        message(Message::Wake),
        message(key("a")),
        message(Message::Wake),
        message(Message::Wake),
    ]]);
    assert_eq!(
        trace,
        [
            shown("|40|1", false),
            Seen::Wait(message(Message::Wake)),
            Seen::Take(message(key("a"))),
            shown("|40|1", false),
            shown("a|40|2", true),
            Seen::Wait(message(Message::Wake)),
            Seen::Take(message(Message::Wake)),
            Seen::Take(Waited::Timeout),
            shown("a|40|2", false),
            Seen::Wait(Waited::Closed),
        ]
    );
}

#[test]
fn input_marks_and_pictures_behind_a_run_keep_their_order() {
    let picture = Arrival {
        run: 0,
        source: Fingerprint::of(&Source::Asset(String::from("a.png"))),
        size: None,
    };
    let behind = [
        key("a"),
        Message::Press(Press::Paste(String::from("p"))),
        Message::Resize(WIDER),
        Message::Drawn(7),
        Message::ImageArrived(picture),
    ];
    let mut batch = wakes(3);
    batch.extend(behind.iter().cloned().map(message));
    let trace = served(vec![batch]);
    let [typed, pasted, resized, drawn, arrived] = behind.map(message);
    assert_eq!(
        trace,
        [
            shown("|40|1", false),
            Seen::Wait(message(Message::Wake)),
            Seen::Take(message(Message::Wake)),
            Seen::Take(message(Message::Wake)),
            Seen::Take(typed),
            shown("|40|1", false),
            shown("a|40|2", true),
            Seen::Wait(pasted),
            shown("ap|40|3", true),
            Seen::Wait(resized),
            shown("ap|50|4", false),
            Seen::Wait(drawn),
            Seen::Wait(arrived),
            shown("ap|50|4", false),
            Seen::Wait(Waited::Closed),
        ]
    );
}

#[test]
fn a_closed_inbox_behind_a_run_ends_the_loop() {
    let mut batch = wakes(3);
    batch.push(Waited::Closed);
    batch.push(message(key("a")));
    let trace = served(vec![batch]);
    assert_eq!(
        trace,
        [
            shown("|40|1", false),
            Seen::Wait(message(Message::Wake)),
            Seen::Take(message(Message::Wake)),
            Seen::Take(message(Message::Wake)),
            Seen::Take(Waited::Closed),
            shown("|40|1", false),
        ]
    );
}

enum Step {
    Key(&'static str),
    Ready(usize, &'static str),
}

struct Streamed {
    script: VecDeque<Step>,
    wakes: mpsc::Receiver<Message>,
    queue: VecDeque<Message>,
}

impl Inbox for Streamed {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        if self.queue.is_empty() {
            match self.script.pop_front() {
                Some(Step::Key(name)) => self.queue.push_back(key(name)),
                Some(Step::Ready(count, name)) => {
                    for _ in 0..count {
                        let woken = self
                            .wakes
                            .recv_timeout(Duration::from_secs(10))
                            .expect("a wake-up for each result");
                        self.queue.push_back(woken);
                    }
                    self.queue.push_back(key(name));
                }
                None => {}
            }
        }
        let waited = self
            .queue
            .pop_front()
            .map_or(Waited::Closed, Waited::Message);
        Box::pin(future::ready(waited))
    }

    fn take(&mut self) -> Waited {
        self.queue
            .pop_front()
            .map_or(Waited::Timeout, Waited::Message)
    }
}

#[test]
fn forty_results_ready_while_a_key_is_answered_are_delivered_with_one_frame_before_the_next_key() {
    let market = Market::new(STREAMER);
    let (sender, wakes) = mpsc::channel();
    let sender = Mutex::new(sender);
    let notify: Notify = Arc::new(move || {
        drop(
            sender
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .send(Message::Wake),
        );
    });
    let mut inbox = Streamed {
        script: VecDeque::from([Step::Key("a"), Step::Ready(40, "b")]),
        wakes,
        queue: VecDeque::new(),
    };
    let mut seen: Vec<(String, bool)> = Vec::new();
    block_on(serve(
        market.sessions(Some(notify)),
        &mut inbox,
        &mut |update: Update| {
            let line = update.frame.text().into_iter().next().unwrap_or_default();
            seen.push((line.trim_end().to_owned(), update.answered));
            true
        },
    ));
    assert!(inbox.wakes.try_recv().is_err());
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(seen[0], (String::from("|0"), false));
    assert!(seen[1].0.starts_with("a|") && seen[1].1, "{seen:?}");
    assert_eq!(seen[2], (String::from("a|40"), false));
    assert_eq!(seen[3], (String::from("ab|40"), true));
}
