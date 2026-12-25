use std::{
    cell::RefCell, collections::VecDeque, future, path::PathBuf, rc::Rc, sync::Arc, time::Duration,
};

use serde_json::{Value, json};
use tx_plugin::{
    Cause, Clock, Effect, Engine, Failure, Halted, HostRequest, Identity, Isolate, Offer, Offered,
    Plugin, Reply, Settlement, Stopping, block_on,
};
use tx_ui::{
    Approval, Directory, First, Home, Inbox, Launch, Message, Modifiers, Opening, Session,
    Sessions, Size, Start, Steady, Update, Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 40,
    rows: 4,
};

#[derive(Default)]
struct Stream {
    arrived: VecDeque<String>,
    text: String,
    holding: bool,
    chunked: bool,
    views: usize,
    keys: Vec<String>,
    trouble: Trouble,
    holds: Option<Box<dyn FnOnce()>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Trouble {
    #[default]
    None,
    View,
    Resume,
}

type Shared = Rc<RefCell<Stream>>;

#[derive(Clone, Default)]
struct Streaming(Shared);

struct Streamed(Shared);

impl Engine for Streaming {
    type Isolate = Streamed;

    fn start(&self, _: &Plugin) -> impl Future<Output = Result<Streamed, Failure>> {
        future::ready(Ok(Streamed(Rc::clone(&self.0))))
    }
}

fn failed(message: &str) -> Failure {
    Failure {
        cause: Cause::Exception,
        message: message.to_owned(),
        position: None,
    }
}

impl Isolate for Streamed {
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
        let mut stream = self.0.borrow_mut();
        let reply = if member == "view" {
            stream.views += 1;
            if stream.trouble == Trouble::View {
                json!("not a node")
            } else {
                json!({ "type": "text", "text": stream.text })
            }
        } else {
            stream.keys.push(arguments[0]["key"].to_string());
            Value::Null
        };
        future::ready(Ok(Reply::Value(reply)))
    }

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
        future::ready(Ok(Vec::new()))
    }

    fn settle(&mut self, _: u64, _: Settlement) -> impl Future<Output = Result<(), Failure>> {
        future::ready(Ok(()))
    }

    fn show(&mut self, _: bool) -> impl Future<Output = Result<(), Failure>> {
        future::ready(Ok(()))
    }

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
        let mut stream = self.0.borrow_mut();
        if stream.trouble == Trouble::Resume {
            return future::ready(Err(failed("the stream failed the plugin")));
        }
        if stream.holding || stream.arrived.is_empty() {
            return future::ready(Ok(false));
        }
        while let Some(chunk) = stream.arrived.pop_front() {
            stream.text.push_str(&chunk);
        }
        stream.chunked = true;
        future::ready(Ok(true))
    }

    fn effects(&mut self) -> Vec<Effect> {
        Vec::new()
    }

    fn hold(&mut self, held: bool) {
        self.0.borrow_mut().holding = held;
        let asking = self.0.borrow_mut().holds.take_if(|_| held);
        if let Some(ask) = asking {
            ask();
        }
    }

    fn chunked(&mut self) -> bool {
        std::mem::take(&mut self.0.borrow_mut().chunked)
    }
}

fn launch() -> Launch {
    Launch {
        plugin: Plugin {
            marketplace: PathBuf::new(),
            entry: Some(String::from("index.ts")),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        },
        name: String::from("streamed"),
        args: Vec::new(),
    }
}

impl Streaming {
    fn session(&self) -> Session<Self> {
        block_on(Session::open(
            self.clone(),
            launch(),
            Rc::new(Steady::started()),
            SIZE,
        ))
    }

    fn arrive(&self, chunks: usize) {
        let mut stream = self.0.borrow_mut();
        for index in 0..chunks {
            stream.arrived.push_back(format!("{}", index % 10));
        }
    }

    fn views(&self) -> usize {
        self.0.borrow().views
    }

    fn held(&self) -> usize {
        self.0.borrow().arrived.len()
    }
}

fn first<E: Engine>(session: &Session<E>) -> String {
    session
        .frame()
        .text()
        .into_iter()
        .next()
        .unwrap_or_default()
}

#[test]
fn a_fast_stream_asks_for_one_description_per_frame_drawn() {
    let engine = Streaming::default();
    let mut session = engine.session();
    assert_eq!(session.paced(), None);
    let viewed = engine.views();
    engine.arrive(1);
    assert!(block_on(session.resume()));
    block_on(session.describe());
    assert_eq!(engine.views(), viewed + 1);
    let drawing = session.paced().expect("the stream is paced");
    engine.arrive(50);
    assert!(!block_on(session.resume()));
    assert_eq!(engine.held(), 50);
    assert_eq!(engine.views(), viewed + 1);
    assert_eq!(first(&session), "0");
    assert!(!block_on(session.drawn(drawing + 1000)));
    assert_eq!(engine.held(), 50);
    assert!(block_on(session.drawn(drawing)));
    block_on(session.describe());
    assert_eq!(engine.held(), 0);
    assert_eq!(engine.views(), viewed + 2);
    assert_eq!(first(&session).len(), 40);
    let next = session.paced().expect("the stream is paced again");
    assert_ne!(next, drawing);
    assert!(!block_on(session.drawn(drawing)));
    assert!(!block_on(session.drawn(next)));
    assert_eq!(session.paced(), None);
    assert_eq!(engine.views(), viewed + 2);
}

#[test]
fn chunks_ready_before_the_stream_is_paced_are_delivered_together_before_one_description() {
    let engine = Streaming::default();
    let mut session = engine.session();
    let viewed = engine.views();
    engine.arrive(5);
    assert!(block_on(session.resume()));
    block_on(session.describe());
    assert_eq!(engine.held(), 0);
    assert_eq!(engine.views(), viewed + 1);
    assert_eq!(first(&session), "01234");
    assert!(session.paced().is_some());
    engine.arrive(3);
    assert!(!block_on(session.resume()));
    assert_eq!(engine.held(), 3);
    assert_eq!(engine.views(), viewed + 1);
}

#[test]
fn a_key_is_never_held_behind_chunks() {
    let engine = Streaming::default();
    let mut session = engine.session();
    engine.arrive(1);
    block_on(session.resume());
    block_on(session.describe());
    let drawing = session.paced().expect("the stream is paced");
    engine.arrive(3);
    let viewed = engine.views();
    block_on(session.press(&press("a", None, Modifiers::default()).expect("a key")));
    assert_eq!(engine.0.borrow().keys, ["\"a\""]);
    assert_eq!(engine.views(), viewed + 1);
    assert_eq!(engine.held(), 3);
    assert_eq!(session.paced(), Some(drawing));
}

#[test]
fn a_hidden_screen_takes_its_chunks_as_they_arrive() {
    let engine = Streaming::default();
    let mut session = engine.session();
    engine.arrive(1);
    block_on(session.resume());
    block_on(session.describe());
    engine.arrive(2);
    block_on(session.shown(false));
    assert_eq!(session.paced(), None);
    assert!(block_on(session.resume()));
    assert_eq!(engine.held(), 0);
    assert_eq!(session.paced(), None);
    engine.arrive(2);
    assert!(block_on(session.resume()));
    assert_eq!(session.paced(), None);
    block_on(session.shown(true));
    assert_eq!(first(&session), "00101");
    assert_eq!(session.paced(), None);
}

#[test]
fn a_stream_that_fails_its_plugin_or_its_view_stops_pacing() {
    let engine = Streaming::default();
    let mut session = engine.session();
    engine.arrive(1);
    block_on(session.resume());
    block_on(session.describe());
    let drawing = session.paced().expect("the stream is paced");
    engine.0.borrow_mut().trouble = Trouble::Resume;
    assert!(block_on(session.drawn(drawing)));
    assert_eq!(session.paced(), None);
    assert!(session.failure().is_some());
    block_on(session.shown(false));

    let engine = Streaming::default();
    let mut session = engine.session();
    engine.0.borrow_mut().trouble = Trouble::View;
    engine.arrive(1);
    assert!(block_on(session.resume()));
    block_on(session.describe());
    assert_eq!(session.paced(), None);
    assert!(session.failure().is_some());
}

struct Zero;

impl Clock for Zero {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

fn stopping() -> Arc<Stopping> {
    Arc::new(Stopping::new(Arc::new(Zero), Box::new(|_| {})))
}

#[derive(Clone)]
struct Stopped {
    inner: Streaming,
    stopping: Arc<Stopping>,
}

impl Engine for Stopped {
    type Isolate = Streamed;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        Some(Arc::clone(&self.stopping))
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Streamed, Failure>> {
        self.inner.start(plugin)
    }
}

#[test]
fn a_plugin_being_stopped_takes_its_chunks_as_they_arrive_and_is_asked_for_no_description() {
    let engine = Streaming::default();
    let stopping = stopping();
    let stopped = Stopped {
        inner: engine.clone(),
        stopping: Arc::clone(&stopping),
    };
    assert_eq!(block_on(stopped.halt(None)), Halted::Quit);
    let mut session = block_on(Session::open(
        stopped,
        launch(),
        Rc::new(Steady::started()),
        SIZE,
    ));
    engine.arrive(1);
    assert!(block_on(session.resume()));
    block_on(session.describe());
    assert!(session.paced().is_some());
    engine.arrive(2);
    stopping.quit(None);
    session.halted();
    assert_eq!(session.paced(), None);
    let viewed = engine.views();
    assert!(block_on(session.resume()));
    assert_eq!(engine.held(), 0);
    assert_eq!(session.paced(), None);
    assert_eq!(engine.views(), viewed);
    assert_eq!(first(&session), "0");
    engine.0.borrow_mut().trouble = Trouble::Resume;
    engine.arrive(1);
    let before = session.frame().clone();
    assert!(block_on(session.resume()));
    assert!(session.failure().is_some());
    assert_eq!(session.frame(), &before);
}

struct Only;

impl Directory for Only {
    fn open(&self, _: &str) -> Opening {
        Opening::Launch(launch())
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        Ok(())
    }
}

enum Step {
    Arrive(usize),
    Drawn,
    Stale,
}

struct Drawing {
    engine: Streaming,
    steps: VecDeque<Step>,
    paced: Rc<RefCell<Option<u64>>>,
}

impl Inbox for Drawing {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let waited = match self.steps.pop_front() {
            None => Waited::Closed,
            Some(Step::Arrive(chunks)) => {
                self.engine.arrive(chunks);
                Waited::Message(Message::Wake)
            }
            Some(Step::Drawn) => {
                let mark = self.paced.borrow().expect("a paced update");
                Waited::Message(Message::Drawn(mark))
            }
            Some(Step::Stale) => Waited::Message(Message::Drawn(0)),
        };
        Box::pin(future::ready(waited))
    }
}

#[test]
fn the_loop_sends_one_update_per_drawn_frame_and_none_for_a_frame_that_delivered_nothing() {
    let engine = Streaming::default();
    let sessions = block_on(Sessions::start(
        engine.clone(),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(launch()),
        },
        Rc::new(Steady::started()),
        Box::new(Only),
        SIZE,
    ));
    let paced = Rc::new(RefCell::new(None));
    let mut inbox = Drawing {
        engine: engine.clone(),
        steps: VecDeque::from([
            Step::Arrive(1),
            Step::Arrive(5),
            Step::Arrive(5),
            Step::Stale,
            Step::Drawn,
            Step::Drawn,
            Step::Arrive(1),
        ]),
        paced: Rc::clone(&paced),
    };
    let mut seen: Vec<(String, bool)> = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        *paced.borrow_mut() = update.paced;
        let line = update.frame.text().into_iter().next().unwrap_or_default();
        seen.push((line, update.paced.is_some()));
        true
    }));
    let line = |text: &str, paced: bool| (text.to_owned(), paced);
    assert_eq!(
        seen,
        [
            line("", false),
            line("0", true),
            line("0", true),
            line("0", true),
            line("00123401234", true),
            line("001234012340", true),
        ]
    );
}

#[test]
fn a_frame_drawn_while_no_plugin_is_shown_delivers_nothing_and_asks_for_no_description() {
    let mut sessions = block_on(Sessions::start(
        Streaming::default(),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Home,
        },
        Rc::new(Steady::started()),
        Box::new(Only),
        SIZE,
    ));
    assert_eq!(sessions.paced(), None);
    assert!(!block_on(sessions.drawn(1)));
    let before = sessions.frame().clone();
    block_on(sessions.describe());
    assert!(!sessions.outdated());
    assert_eq!(sessions.frame(), &before);
}

#[derive(Clone)]
struct Saving {
    inner: Streaming,
    stopping: Arc<Stopping>,
    saved: Rc<RefCell<Vec<String>>>,
}

impl Engine for Saving {
    type Isolate = Streamed;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        Some(Arc::clone(&self.stopping))
    }

    async fn halt(&self, _: Option<Identity>) -> Halted {
        let mut isolate = self.inner.start(&Plugin::default()).await.expect("started");
        isolate.resume().await.expect("the chunks are read");
        let read = self.inner.0.borrow().text.clone();
        self.saved.borrow_mut().push(read);
        let request = self.stopping.current().expect("a stop");
        self.stopping.finish(request.serial);
        request.about.map_or(Halted::Quit, Halted::Reload)
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Streamed, Failure>> {
        self.inner.start(plugin)
    }
}

#[test]
fn a_quit_as_a_reloaded_stream_is_first_paced_is_driven_with_its_chunks_released() {
    let engine = Streaming::default();
    let saving = Saving {
        inner: engine.clone(),
        stopping: stopping(),
        saved: Rc::default(),
    };
    let mut sessions = block_on(Sessions::start(
        saving.clone(),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(launch()),
        },
        Rc::new(Steady::started()),
        Box::new(Only),
        SIZE,
    ));
    let arriving = engine.clone();
    let quitting = Arc::clone(&saving.stopping);
    engine.0.borrow_mut().holds = Some(Box::new(move || {
        arriving.arrive(1);
        quitting.quit(None);
    }));
    engine.arrive(1);
    assert!(saving.stopping.reload(&launch().plugin));
    assert_eq!(
        block_on(sessions.halt()),
        Halted::Reload(launch().plugin.identity)
    );
    assert_eq!(block_on(sessions.halt()), Halted::Quit);
    assert_eq!(*saving.saved.borrow(), ["0", "00"]);
    assert_eq!(sessions.paced(), None);
}
