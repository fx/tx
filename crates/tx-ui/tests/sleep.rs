use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    path::Path,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{Admit, Desktop, Limits, Plugin, SHORTEST_SLEEP, Shelf, Shelving, Sizes, block_on};
use tx_ui::{
    Approval, Clock, Directory, First, Home, Inbox, Launch, Message, Modifiers, Opening, Press,
    Session, Sessions, Size, Start, Update, Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 40,
    rows: 4,
};

#[derive(Clone, Default)]
struct Shared(Arc<AtomicU64>);

impl Shared {
    fn advance(&self, by: Duration) {
        let by = u64::try_from(by.as_millis()).unwrap_or(u64::MAX);
        self.0.fetch_add(by, Ordering::SeqCst);
    }
}

impl Clock for Shared {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

#[derive(Clone, Default)]
struct Kept(Arc<Mutex<HashMap<String, BTreeMap<String, String>>>>);

impl Kept {
    fn written(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter(|values| !values.is_empty())
            .count()
    }
}

fn answered<T: 'static>(value: T) -> Shelving<T> {
    Box::pin(std::future::ready(Ok(value)))
}

impl Shelf for Kept {
    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        answered(held.get(scope).and_then(|values| values.get(key)).cloned())
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        let admitted = admit(Sizes::default());
        if admitted.is_ok() {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(scope.to_owned())
                .or_default()
                .insert(key.to_owned(), value.to_owned());
        }
        Box::pin(std::future::ready(admitted))
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        if let Some(values) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(scope)
        {
            values.remove(key);
        }
        answered(())
    }

    fn keys(&self, scope: &str) -> Shelving<Vec<String>> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        answered(
            held.get(scope)
                .map_or_else(Vec::new, |values| values.keys().cloned().collect()),
        )
    }
}

struct Market(TempDir);

impl Market {
    fn new(source: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
        Self(directory)
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn launch(&self) -> Launch {
        Launch {
            plugin: Plugin {
                marketplace: self.root().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant: tx_plugin::Grant {
                    storage: Some(String::from("market/sleeper")),
                    ..tx_plugin::Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("sleeper"),
            args: Vec::new(),
        }
    }
}

fn engine(clock: &Shared, kept: &Kept) -> Desktop {
    Desktop::new("3.0.0-test", Limits::default())
        .timing(Arc::new(clock.clone()))
        .storing(Arc::new(kept.clone()))
}

fn key(name: &str) -> Press {
    press(name, None, Modifiers::default()).expect("a key the table knows")
}

fn first(session: &Session<Desktop>) -> String {
    session
        .frame()
        .text()
        .into_iter()
        .next()
        .unwrap_or_default()
}

const SLEEPER: &str = r#"let views = 0;
let woke = 0;
tx.mount({
  view: () => {
    views += 1;
    return { type: "text", text: `views ${views} woke ${woke}` };
  },
  key: async (key: Key) => {
    if (key.key === "s") {
      await tx.sleep(100);
      woke += 1;
    }
    if (key.key === "w") {
      await tx.sleep(10000);
      await tx.storage.write("woke", true);
    }
    if (key.key === "f") {
      void tx.sleep(10000);
      throw new Error("broken on purpose");
    }
  },
});
"#;

#[test]
fn a_resolved_sleep_is_followed_by_a_description_only_while_the_screen_is_shown() {
    let clock = Shared::default();
    let market = Market::new(SLEEPER);
    let mut session = block_on(Session::open(
        engine(&clock, &Kept::default()),
        market.launch(),
        Rc::new(clock.clone()),
        SIZE,
    ));
    assert_eq!(first(&session), "views 1 woke 0");
    assert_eq!(session.slept(), None);
    block_on(session.press(&key("s")));
    assert_eq!(first(&session), "views 2 woke 0");
    assert_eq!(session.slept(), Some(Duration::from_millis(100)));
    clock.advance(Duration::from_millis(100));
    assert_eq!(session.slept(), Some(Duration::ZERO));
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(first(&session), "views 3 woke 1");
    block_on(session.press(&key("s")));
    block_on(session.shown(false));
    clock.advance(Duration::from_millis(100));
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(session.slept(), None);
    block_on(session.shown(true));
    assert_eq!(first(&session), "views 5 woke 2");
}

#[test]
fn a_sleep_pending_when_its_plugin_is_reloaded_runs_nothing() {
    let clock = Shared::default();
    let kept = Kept::default();
    let market = Market::new(SLEEPER);
    let mut session = block_on(Session::open(
        engine(&clock, &kept),
        market.launch(),
        Rc::new(clock.clone()),
        SIZE,
    ));
    block_on(session.press(&key("w")));
    clock.advance(Duration::from_secs(1));
    assert_eq!(session.slept(), Some(Duration::from_secs(9)));
    block_on(session.press(&key("f8")));
    assert_eq!(first(&session), "views 1 woke 0");
    assert_eq!(session.slept(), None);
    clock.advance(Duration::from_secs(20));
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(kept.written(), 0);

    block_on(session.press(&key("w")));
    clock.advance(Duration::from_secs(10));
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(kept.written(), 1);
}

#[test]
fn a_plugin_that_failed_has_no_sleep_to_wake_for() {
    let clock = Shared::default();
    let market = Market::new(SLEEPER);
    let mut session = block_on(Session::open(
        engine(&clock, &Kept::default()),
        market.launch(),
        Rc::new(clock.clone()),
        SIZE,
    ));
    block_on(session.press(&key("f")));
    assert!(
        session
            .frame()
            .text()
            .iter()
            .any(|line| line.contains("broken on purpose"))
    );
    assert_eq!(session.slept(), None);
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

struct Paced {
    clock: Shared,
    script: VecDeque<Waited>,
    timeouts: Vec<Option<Duration>>,
}

impl Inbox for Paced {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
        self.timeouts.push(timeout);
        let waited = self.script.pop_front().unwrap_or(Waited::Closed);
        if waited == Waited::Timeout {
            self.clock.advance(timeout.unwrap_or_default());
        }
        Box::pin(std::future::ready(waited))
    }
}

fn served(source: &str, script: Vec<Waited>) -> (Vec<String>, Paced) {
    let clock = Shared::default();
    let market = Market::new(source);
    let sessions = block_on(Sessions::start(
        engine(&clock, &Kept::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(market.launch()),
        },
        Rc::new(clock.clone()),
        Box::new(Served(market.launch())),
        SIZE,
    ));
    let mut inbox = Paced {
        clock,
        script: script.into(),
        timeouts: Vec::new(),
    };
    let mut lines = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        lines.push(update.frame.text().into_iter().next().unwrap_or_default());
        true
    }));
    (lines, inbox)
}

const TICKER: &str = r#"let count = 0;
const tick = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(1000);
    count += 1;
  }
};
void tick();
tx.mount({ view: () => ({ type: "text", text: `count ${count}` }) });
"#;

#[test]
fn a_screen_that_ticks_is_drawn_without_asking_for_a_redraw() {
    let (lines, inbox) = served(TICKER, vec![Waited::Timeout; 3]);
    assert_eq!(lines, ["count 0", "count 1", "count 2", "count 3"]);
    assert_eq!(inbox.timeouts, [Some(Duration::from_secs(1)); 4]);
}

const SPINNER: &str = r#"let turns = 0;
let keys = 0;
let looping = false;
const spin = async (): Promise<void> => {
  while (looping) {
    await tx.sleep(0);
    turns += 1;
  }
};
tx.mount({
  view: () => ({ type: "text", text: `turns ${turns} keys ${keys}` }),
  key: (key: Key) => {
    keys += 1;
    if (key.key === "s" && !looping) {
      looping = true;
      void spin();
    }
  },
});
"#;

#[test]
fn a_loop_of_empty_sleeps_turns_no_faster_than_the_shortest_sleep() {
    let mut script = vec![Waited::Message(Message::Press(key("s")))];
    for turn in 0..60 {
        if turn == 30 {
            script.push(Waited::Message(Message::Press(key("k"))));
        }
        script.push(Waited::Timeout);
    }
    let (lines, inbox) = served(SPINNER, script);
    assert_eq!(lines.last().map(String::as_str), Some("turns 60 keys 2"));
    assert!(lines.contains(&String::from("turns 30 keys 2")));
    assert_eq!(inbox.clock.now(), SHORTEST_SLEEP * 60);
    assert_eq!(inbox.timeouts[0], None);
    assert!(
        inbox.timeouts[1..]
            .iter()
            .all(|timeout| *timeout == Some(SHORTEST_SLEEP))
    );
}

const INSISTING: &str = r#"tx.mount({
  view: () => ({ type: "text", text: "insisting" }),
  key: async () => {
    await tx.sleep(100);
    for (;;) {
      await tx.select({ message: "Pick", options: [] }).catch(() => undefined);
    }
  },
});
"#;

#[test]
fn a_plugin_that_asks_again_after_every_refusal_once_a_sleep_ends_fails() {
    let clock = Shared::default();
    let market = Market::new(INSISTING);
    let mut session = block_on(Session::open(
        engine(&clock, &Kept::default()),
        market.launch(),
        Rc::new(clock.clone()),
        SIZE,
    ));
    block_on(session.press(&key("a")));
    assert_eq!(session.failure(), None);
    clock.advance(Duration::from_millis(100));
    assert!(block_on(session.resume()));
    assert_eq!(session.outdated(), None);
    assert!(!block_on(session.resume()));
    assert_eq!(
        session.failure().map(|failure| failure.message.as_str()),
        Some("the plugin asked for a dialog again each time it was refused, 100 times")
    );
}

struct Hurried {
    clock: Shared,
    script: VecDeque<(Duration, Waited)>,
}

impl Hurried {
    fn next(&mut self) -> Option<Waited> {
        let (after, waited) = self.script.pop_front()?;
        self.clock.advance(after);
        Some(waited)
    }
}

impl Inbox for Hurried {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let waited = self.next().unwrap_or(Waited::Closed);
        Box::pin(std::future::ready(waited))
    }

    fn take(&mut self) -> Waited {
        self.next().unwrap_or(Waited::Timeout)
    }
}

const TYPING: &str = r#"let count = 0;
const tick = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(1000);
    count += 1;
  }
};
void tick();
tx.mount({
  view: () => ({
    type: "col",
    children: [
      { type: "text", text: `count ${count}` },
      { type: "input", id: "name", focus: true, request: { message: "Name" } },
    ],
  }),
});
"#;

#[test]
fn a_key_an_input_takes_shows_the_sleep_that_ended_before_it_and_not_the_one_that_ends_after_it() {
    let clock = Shared::default();
    let market = Market::new(TYPING);
    let sessions = block_on(Sessions::start(
        engine(&clock, &Kept::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(market.launch()),
        },
        Rc::new(clock.clone()),
        Box::new(Served(market.launch())),
        SIZE,
    ));
    let second = Duration::from_secs(1);
    let mut inbox = Hurried {
        clock,
        script: VecDeque::from([
            (second, Waited::Message(Message::Wake)),
            (Duration::ZERO, Waited::Message(Message::Press(key("a")))),
            (second, Waited::Message(Message::Press(key("b")))),
        ]),
    };
    let mut seen = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        let line = update.frame.text().into_iter().next().unwrap_or_default();
        seen.push((line.trim_end().to_owned(), update.answered));
        true
    }));
    let line = |text: &str, answered: bool| (text.to_owned(), answered);
    assert_eq!(
        seen,
        [
            line("count 0", false),
            line("count 1", true),
            line("count 1", true),
            line("count 2", false),
        ]
    );
}
