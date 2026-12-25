use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    fs, future,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{
    Admit, Clock, Desktop, Engine, Failure, Grant, Halted, Handle, Identity, Limits, Plugin,
    PluginInfo, Routed, Shelf, Shelving, Sizes, Stopping, block_on,
};
use tx_ui::{
    Approval, Dimensions, Directory, First, Home, Inbox, Launch, Message, Modifiers, Opening,
    Press, Reserved, Sessions, Size, Start, Steady, Update, Waited, Waiting, press, serve,
};

const VERSION: &str = "3.0.0-test";
const SIZE: Size = Size {
    columns: 40,
    rows: 4,
};

#[derive(Clone, Default)]
struct Manual(Arc<AtomicU64>);

impl Manual {
    fn at(&self, milliseconds: u64) {
        self.0.store(milliseconds, Ordering::SeqCst);
    }

    fn advance(&self, by: Duration) {
        self.0.fetch_add(
            by.as_millis().try_into().unwrap_or(u64::MAX),
            Ordering::SeqCst,
        );
    }
}

impl Clock for Manual {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

type Hook = Box<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Default)]
struct Log {
    values: Arc<Mutex<BTreeMap<(String, String), String>>>,
    order: Arc<Mutex<Vec<String>>>,
    hook: Arc<Mutex<Option<Hook>>>,
}

fn answered<T: 'static>(value: Result<T, String>) -> Shelving<T> {
    Box::pin(future::ready(value))
}

impl Shelf for Log {
    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        answered(Ok(self
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(scope.to_owned(), key.to_owned()))
            .cloned()))
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        if let Some(hook) = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            hook(key);
        }
        let admitted = admit(Sizes::default());
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((scope.to_owned(), key.to_owned()), value.to_owned());
        self.order
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{scope} {key}={value}"));
        answered(admitted)
    }

    fn remove(&self, _: &str, _: &str) -> Shelving<()> {
        answered(Ok(()))
    }

    fn keys(&self, _: &str) -> Shelving<Vec<String>> {
        answered(Ok(Vec::new()))
    }
}

type Asking = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

struct Named(BTreeMap<String, Launch>, Asking);

impl Directory for Named {
    fn open(&self, name: &str) -> Opening {
        if let Some(ask) = self.1.take() {
            ask();
        }
        Opening::Launch(self.0[name].clone())
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        Ok(())
    }
}

struct World {
    directory: TempDir,
    clock: Manual,
    log: Log,
    lines: Arc<Mutex<Vec<String>>>,
    stopping: Arc<Stopping>,
    opening: Asking,
    routed: Routed<Desktop>,
}

fn world(limits: Limits) -> World {
    let clock = Manual::default();
    let log = Log::default();
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = Arc::clone(&lines);
    let stopping = Arc::new(Stopping::new(
        Arc::new(clock.clone()),
        Box::new(move |line| {
            heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line.to_owned());
        }),
    ));
    let desktop = Desktop::new(VERSION, limits)
        .serving(
            None,
            Arc::new(|| {
                vec![PluginInfo {
                    name: String::from("other"),
                    marketplace: String::from("tools"),
                    description: None,
                    entry: true,
                }]
            }),
        )
        .timing(Arc::new(clock.clone()))
        .storing(Arc::new(log.clone()))
        .stopping(Arc::clone(&stopping));
    World {
        directory: tempfile::tempdir().expect("a temporary directory"),
        clock,
        log,
        lines,
        routed: Routed::new(desktop).halting(Arc::clone(&stopping)),
        opening: Rc::default(),
        stopping,
    }
}

impl World {
    fn launch(&self, name: &str, source: &str) -> Launch {
        fs::write(self.directory.path().join(format!("{name}.ts")), source)
            .expect("the module is written");
        Launch {
            plugin: Plugin {
                identity: Identity {
                    marketplace: String::from("tools"),
                    plugin: name.to_owned(),
                },
                marketplace: self.directory.path().to_path_buf(),
                entry: Some(format!("{name}.ts")),
                grant: Grant {
                    storage: Some(format!("tools/{name}")),
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: name.to_owned(),
            args: Vec::new(),
        }
    }

    fn sessions(&self, first: &Launch, launches: &[&Launch]) -> Sessions<Routed<Desktop>> {
        let named = launches
            .iter()
            .map(|launch| (launch.name.clone(), (*launch).clone()))
            .collect();
        block_on(Sessions::start(
            self.routed.clone(),
            Start {
                driven: false,
                home: Home::Unclaimed,
                first: First::Plugin(first.clone()),
            },
            Rc::new(Steady::started()),
            Box::new(Named(named, Rc::clone(&self.opening))),
            SIZE,
        ))
    }

    fn stored(&self, plugin: &str, key: &str) -> Option<String> {
        self.log
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(format!("tools/{plugin}"), key.to_owned()))
            .cloned()
    }

    fn order(&self) -> Vec<String> {
        self.log
            .order
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

type Step = Box<dyn FnOnce() -> Waited>;

struct Scripted {
    steps: VecDeque<Step>,
    clock: Manual,
    stopping: Arc<Stopping>,
}

impl Inbox for Scripted {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
        let waited = match (self.steps.pop_front(), timeout) {
            (Some(step), _) => step(),
            (None, Some(timeout)) if self.stopping.asked() => {
                self.clock.advance(timeout);
                Waited::Timeout
            }
            (None, _) => Waited::Closed,
        };
        Box::pin(future::ready(waited))
    }
}

fn key(name: &str) -> Step {
    let pressed = press(name, Some(name), Modifiers::default()).expect("a key");
    Box::new(move || Waited::Message(Message::Press(pressed)))
}

fn text(update: &Update) -> String {
    update.frame.text().into_iter().next().unwrap_or_default()
}

const NOTES: &str = "let draft = \"\";\nlet views = 0;\ntx.mount({\n  view: () => { views += 1; return { type: \"text\", text: `${draft} ${views}` }; },\n  key: (key: Key) => { draft += key.key; },\n});\ntx.stopping(async () => {\n  void tx.storage.write(\"draft\", draft);\n  void tx.storage.write(\"views\", views);\n  await tx.sleep(100);\n  void tx.storage.write(\"slept\", true);\n});\n";

#[test]
fn a_quit_saves_withholds_input_asks_for_no_description_and_then_quits() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = world.sessions(&notes, &[]);
    let stopping = Arc::clone(&world.stopping);
    let mut inbox = Scripted {
        steps: VecDeque::from([
            key("a"),
            Box::new(move || Waited::Message(Message::Stopping(stopping.quit(None)))) as Step,
            key("b"),
            Box::new(|| {
                Waited::Message(Message::Resize(Size {
                    columns: 60,
                    rows: 5,
                }))
            }),
            Box::new(|| {
                Waited::Message(Message::Cell(Dimensions::new(9.0, 18.0).expect("a cell")))
            }),
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    let last = updates.last().expect("an update");
    assert!(last.quit);
    assert!(
        updates[..updates.len() - 1]
            .iter()
            .all(|update| !update.quit)
    );
    let before = &updates[updates.len() - 2];
    assert_eq!(text(before), "a 2");
    assert_eq!(text(last), "a 2");
    assert_eq!(world.stored("notes", "draft"), Some(String::from("\"a\"")));
    assert_eq!(world.stored("notes", "views"), Some(String::from("2")));
    assert_eq!(world.stored("notes", "slept"), Some(String::from("true")));
    assert!(!world.stopping.asked());
    assert_eq!(world.lines(), Vec::<String>::new());
}

struct Queued {
    batches: VecDeque<Vec<Step>>,
    queue: VecDeque<Step>,
    clock: Manual,
    stopping: Arc<Stopping>,
}

impl Inbox for Queued {
    fn wait(&mut self, timeout: Option<Duration>) -> Waiting<'_> {
        if self.queue.is_empty() {
            self.queue = self.batches.pop_front().unwrap_or_default().into();
        }
        let waited = match (self.queue.pop_front(), timeout) {
            (Some(step), _) => step(),
            (None, Some(timeout)) if self.stopping.asked() => {
                self.clock.advance(timeout);
                Waited::Timeout
            }
            (None, _) => Waited::Closed,
        };
        Box::pin(future::ready(waited))
    }

    fn take(&mut self) -> Waited {
        self.queue
            .pop_front()
            .map_or(Waited::Timeout, |step| step())
    }
}

#[test]
fn a_quit_behind_a_run_of_wake_ups_is_handled_in_its_place() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = world.sessions(&notes, &[]);
    let stopping = Arc::clone(&world.stopping);
    let mut run: Vec<Step> = (0..40)
        .map(|_| Box::new(|| Waited::Message(Message::Wake)) as Step)
        .collect();
    run.push(key("b"));
    run.push(Box::new(move || {
        Waited::Message(Message::Stopping(stopping.quit(None)))
    }));
    run.push(key("c"));
    let mut inbox = Queued {
        batches: VecDeque::from([vec![key("a")], run]),
        queue: VecDeque::new(),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push((text(&update), update.answered, update.quit));
        true
    }));
    assert_eq!(
        updates,
        [
            (String::from(" 1"), false, false),
            (String::from("a 2"), true, false),
            (String::from("ab 3"), true, false),
            (String::from("ab 3"), false, true),
        ]
    );
    assert_eq!(world.stored("notes", "draft"), Some(String::from("\"ab\"")));
    assert_eq!(world.stored("notes", "views"), Some(String::from("3")));
    assert!(inbox.queue.is_empty() && inbox.batches.is_empty());
}

#[test]
fn a_reload_notifies_the_plugin_and_starts_it_afresh_once_the_stop_has_finished() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = world.sessions(&notes, &[&notes]);
    let stopping = Arc::clone(&world.stopping);
    let plugin = notes.plugin.clone();
    let mut inbox = Scripted {
        steps: VecDeque::from([
            key("a"),
            Box::new(move || {
                assert!(stopping.reload(&plugin));
                Waited::Message(Message::Stopping(Duration::ZERO))
            }) as Step,
            key("b"),
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    assert!(updates.iter().all(|update| !update.quit));
    assert_eq!(
        updates.last().map(text),
        Some(String::from(" 1")),
        "{:?}",
        updates.iter().map(text).collect::<Vec<_>>()
    );
    let (before, after) = updates.split_at(updates.partition_point(|update| update.stop == 0));
    assert_eq!(before.last().map(text), Some(String::from("a 2")));
    assert_eq!(after.first().map(text), Some(String::from(" 1")));
    assert!(
        after
            .iter()
            .all(|update| update.stop == 1 && text(update) == " 1")
    );
    assert_eq!(world.stored("notes", "draft"), Some(String::from("\"a\"")));
    assert_eq!(world.stored("notes", "slept"), Some(String::from("true")));
    assert!(!world.stopping.asked());
}

#[derive(Clone, Default)]
struct Typed(Arc<Mutex<VecDeque<Waited>>>);

impl Typed {
    fn push(&self, waited: Waited) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(waited);
    }

    fn press(&self, name: &str) {
        self.push(key(name)());
    }

    fn pop(&self) -> Option<Waited> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }

    fn reloads(&self, stopping: &Stopping, plugin: &Plugin) {
        assert!(stopping.reload(plugin));
        self.push(Waited::Message(Message::Stopping(Duration::ZERO)));
    }
}

impl Inbox for Typed {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        Box::pin(future::ready(self.pop().unwrap_or(Waited::Closed)))
    }

    fn take(&mut self) -> Waited {
        self.pop().unwrap_or(Waited::Timeout)
    }
}

const TYPED: &str = "let draft = \"\";\nvoid tx.storage.write(\"started\", true);\ntx.mount({\n  view: (size: Size) => ({ type: \"text\", text: `${size.columns} ${draft}` }),\n  key: (key: Key) => { draft += key.key; void tx.storage.write(key.key, true); },\n  paste: (text: string) => { draft += text; void tx.storage.write(\"pasted\", text); },\n});\n";

fn reloaded_while_a_key_is_answered(world: &World, closed: bool) -> Vec<Update> {
    let notes = world.launch("notes", TYPED);
    let sessions = world.sessions(&notes, &[&notes]);
    let typed = Typed::default();
    typed.press("a");
    let queue = typed.clone();
    let stopping = Arc::clone(&world.stopping);
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |key| {
        if key == "a" {
            queue.press("b");
            queue.push(Waited::Message(Message::Press(Press::Paste(String::from(
                "text",
            )))));
            queue.push(Waited::Message(Message::Resize(RESIZED)));
            queue.reloads(&stopping, &notes.plugin);
            if closed {
                queue.push(Waited::Closed);
            }
        }
    }));
    let mut updates: Vec<Update> = Vec::new();
    block_on(serve(
        sessions,
        &mut typed.clone(),
        &mut |update: Update| {
            let first = update.stop == 1 && updates.iter().all(|update| update.stop == 0);
            if first {
                typed.press("c");
            }
            updates.push(update);
            true
        },
    ));
    updates
}

#[test]
fn input_waiting_when_a_reload_is_asked_for_never_reaches_the_fresh_plugin_and_a_later_key_does() {
    let world = world(Limits::default());
    let updates = reloaded_while_a_key_is_answered(&world, false);
    assert_eq!(
        world.order(),
        [
            "tools/notes started=true",
            "tools/notes a=true",
            "tools/notes started=true",
            "tools/notes c=true"
        ]
    );
    let after = updates.iter().find(|update| update.stop == 1);
    assert!(after.is_some_and(|update| update.answered));
    assert_eq!(updates.last().map(text), Some(String::from("60 c")));
    assert!(updates.iter().all(|update| !update.quit));
}

#[test]
fn a_window_that_closes_behind_a_reload_ends_the_loop_once_the_reload_is_done() {
    let world = world(Limits::default());
    let updates = reloaded_while_a_key_is_answered(&world, true);
    assert_eq!(
        world.order(),
        [
            "tools/notes started=true",
            "tools/notes a=true",
            "tools/notes started=true"
        ]
    );
    assert!(updates.last().is_some_and(|update| update.stop == 1));
    assert!(updates.iter().all(|update| !update.quit));
}

#[test]
fn a_key_typed_before_a_second_reload_never_reaches_the_fresh_plugin() {
    let world = world(Limits::default());
    let notes = world.launch("notes", TYPED);
    let sessions = world.sessions(&notes, &[&notes]);
    let typed = Typed::default();
    typed.reloads(&world.stopping, &notes.plugin);
    let queue = typed.clone();
    let stopping = Arc::clone(&world.stopping);
    world.opening.replace(Some(Box::new(move || {
        queue.press("b");
        queue.reloads(&stopping, &notes.plugin);
    })));
    let mut updates = Vec::new();
    block_on(serve(
        sessions,
        &mut typed.clone(),
        &mut |update: Update| {
            updates.push((text(&update), update.stop, update.answered));
            true
        },
    ));
    assert_eq!(
        world.order(),
        ["tools/notes started=true", "tools/notes started=true"]
    );
    assert_eq!(updates.first(), Some(&(String::from("40"), 2, true)));
    assert!(!world.stopping.asked());
}

#[test]
fn a_reload_of_a_plugin_whose_view_is_kept_sends_one_update_made_after_the_stop() {
    let world = world(Limits::default());
    let still = world.launch(
        "still",
        "const shown = Object.freeze({ type: \"text\", text: \"still\" });\ntx.mount({ view: () => shown });\ntx.stopping(async () => { await tx.storage.write(\"draft\", \"saved\"); await tx.sleep(100); });\n",
    );
    let sessions = world.sessions(&still, &[&still]);
    let stopping = Arc::clone(&world.stopping);
    let plugin = still.plugin.clone();
    let mut inbox = Scripted {
        steps: VecDeque::from([
            Box::new(move || {
                assert!(stopping.reload(&plugin));
                Waited::Message(Message::Stopping(Duration::ZERO))
            }) as Step,
            Box::new(|| Waited::Message(Message::Wake)),
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push((text(&update), update.stop));
        true
    }));
    assert_eq!(
        updates,
        [(String::from("still"), 0), (String::from("still"), 1)]
    );
    assert_eq!(
        world.stored("still", "draft"),
        Some(String::from("\"saved\""))
    );
}

#[test]
fn a_closed_inbox_during_a_stop_ends_the_loop_without_quitting() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = world.sessions(&notes, &[]);
    world.stopping.quit(None);
    let mut inbox = Scripted {
        steps: VecDeque::from([Box::new(|| Waited::Closed) as Step]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    assert!(updates.iter().all(|update| !update.quit));
    assert!(world.stopping.asked());
}

#[test]
fn leaving_a_screen_is_not_a_stop_and_the_plugin_on_screen_is_notified_first() {
    let world = world(Limits::default());
    let counting = |name: &str| {
        format!(
            "let calls = 0;\ntx.mount({{ view: () => ({{ type: \"text\", text: \"{name}\" }}) }});\ntx.stopping(() => {{ calls += 1; void tx.storage.write(\"calls\", calls); }});\n"
        )
    };
    let clock = world.launch("clock", &counting("clock"));
    let notes = world.launch("notes", &counting("notes"));
    let mut sessions = world.sessions(&clock, &[&clock, &notes]);
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    block_on(sessions.open(notes.clone()));
    block_on(sessions.press(&Press::Reserved(Reserved::Home)));
    block_on(sessions.open(clock.clone()));
    block_on(sessions.open(notes.clone()));
    assert_eq!(world.order(), Vec::<String>::new());
    world.stopping.quit(None);
    assert!(sessions.asked());
    assert_eq!(block_on(sessions.halt()), Halted::Quit);
    assert_eq!(
        world.order(),
        ["tools/notes calls=1", "tools/clock calls=1"]
    );
}

#[test]
fn a_run_stopped_with_the_stop_keeps_the_last_frame_and_shows_no_diagnostic() {
    let world = world(Limits::default());
    let busy = world.launch(
        "busy",
        "tx.mount({ view: () => ({ type: \"text\", text: \"working\" }), key: () => { void tx.storage.write(\"pressed\", true); for (;;) {} } });\ntx.stopping(() => undefined);\n",
    );
    let mut sessions = world.sessions(&busy, &[]);
    let stopping = Arc::clone(&world.stopping);
    let clock = world.clock.clone();
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |_| {
        stopping.quit(None);
        clock.at(2_000);
    }));
    let before = sessions.frame().clone();
    block_on(sessions.press(&press("x", Some("x"), Modifiers::default()).expect("a key")));
    assert_eq!(sessions.frame(), &before);
    assert_eq!(block_on(sessions.halt()), Halted::Quit);
    assert_eq!(sessions.frame(), &before);
    assert_eq!(
        world.lines(),
        ["tx: busy was stopped before it was notified"]
    );
}

#[test]
fn a_plugin_a_reload_leaves_running_fails_as_usual_and_shows_its_diagnostic() {
    let world = world(Limits::default());
    let clock = world.launch(
        "clock",
        "tx.mount({ view: () => ({ type: \"text\", text: \"ticking\" }), key: () => { void (async () => { await tx.sleep(50); for (;;) {} })(); } });\n",
    );
    let notes = world.launch(
        "notes",
        "tx.mount({ view: () => ({ type: \"text\", text: \"notes\" }) });\ntx.stopping(() => new Promise<void>(() => undefined));\n",
    );
    let mut sessions = world.sessions(&clock, &[&clock, &notes]);
    block_on(sessions.press(&press("x", Some("x"), Modifiers::default()).expect("a key")));
    block_on(sessions.open(notes.clone()));
    assert!(world.stopping.reload(&notes.plugin));
    assert_eq!(
        block_on(sessions.halt()),
        Halted::Waiting(Some(Duration::from_millis(50)))
    );
    world.clock.at(50);
    assert_eq!(
        block_on(sessions.halt()),
        Halted::Waiting(Some(Duration::from_millis(1_950)))
    );
    world.clock.at(2_000);
    assert_eq!(
        block_on(sessions.halt()),
        Halted::Reload(notes.plugin.identity.clone())
    );
    assert_eq!(world.lines(), ["tx: notes did not finish stopping"]);
    assert_eq!(
        sessions.frame().text().into_iter().next(),
        Some(String::from("notes"))
    );
    block_on(sessions.open(clock.clone()));
    let shown = sessions.frame().text().join("\n");
    assert!(shown.contains("clock"), "{shown}");
    assert_ne!(
        sessions.frame().text().into_iter().next(),
        Some(String::from("ticking"))
    );
}

#[test]
fn a_plugin_opened_by_a_key_run_the_stop_overtook_is_not_opened() {
    let world = world(Limits::default());
    let mut opener = world.launch(
        "opener",
        "tx.mount({ view: () => ({ type: \"text\", text: \"opener\" }), key: () => { tx.plugins.open(\"other\"); void tx.storage.write(\"pressed\", true); } });\n",
    );
    opener.plugin.grant.plugins = true;
    let other = world.launch(
        "other",
        "tx.mount({ view: () => ({ type: \"text\", text: \"other\" }) });\n",
    );
    let mut sessions = world.sessions(&opener, &[&opener, &other]);
    let stopping = Arc::clone(&world.stopping);
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |_| {
        stopping.quit(None);
    }));
    block_on(sessions.press(&press("x", Some("x"), Modifiers::default()).expect("a key")));
    assert_eq!(
        world.stored("opener", "pressed"),
        Some(String::from("true"))
    );
    assert_eq!(
        sessions.frame().text().into_iter().next(),
        Some(String::from("opener"))
    );
    assert_eq!(block_on(sessions.halt()), Halted::Quit);
}

#[test]
fn a_key_the_stop_ignores_is_still_answered_so_the_window_takes_the_next_one() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = world.sessions(&notes, &[&notes]);
    let stopping = Arc::clone(&world.stopping);
    let plugin = notes.plugin.clone();
    let mut inbox = Scripted {
        steps: VecDeque::from([
            Box::new(move || {
                assert!(stopping.reload(&plugin));
                Waited::Message(Message::Stopping(Duration::ZERO))
            }) as Step,
            key("b"),
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    let last = updates.last().expect("an update");
    assert_eq!(text(last), " 1");
    assert!(last.answered);
    assert_eq!(world.stored("notes", "draft"), Some(String::from("\"\"")));
}

#[test]
fn an_engine_that_stops_its_plugins_itself_quits_at_once() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let desktop = Desktop::new(VERSION, Limits::default()).stopping(Arc::clone(&world.stopping));
    let sessions = block_on(Sessions::start(
        desktop,
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(notes),
        },
        Rc::new(Steady::started()),
        Box::new(Named(BTreeMap::new(), Rc::default())),
        SIZE,
    ));
    let stopping = Arc::clone(&world.stopping);
    let mut inbox = Scripted {
        steps: VecDeque::from([
            key("a"),
            Box::new(move || Waited::Message(Message::Stopping(stopping.quit(None)))) as Step,
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    let last = updates.last().expect("an update");
    assert!(last.quit);
    assert_eq!(text(last), "a 2");
    assert_eq!(world.stored("notes", "draft"), None);
}

#[test]
fn the_updates_of_an_engine_that_cannot_be_stopped_carry_no_stop() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = block_on(Sessions::start(
        Desktop::new(VERSION, Limits::default()),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(notes),
        },
        Rc::new(Steady::started()),
        Box::new(Named(BTreeMap::new(), Rc::default())),
        SIZE,
    ));
    let mut inbox = Scripted {
        steps: VecDeque::from([key("a")]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    assert_eq!(updates.last().map(text), Some(String::from("a 2")));
    assert!(updates.iter().all(|update| update.stop == 0));
}

#[test]
fn a_write_still_being_performed_when_the_stop_ends_lands_before_the_quit_is_sent() {
    let world = world(Limits::default());
    let notes = world.launch(
        "notes",
        "tx.mount({ view: () => ({ type: \"text\", text: \"notes\" }) });\ntx.stopping(() => { void tx.storage.write(\"draft\", \"saved\"); for (;;) {} });\n",
    );
    let sessions = world.sessions(&notes, &[]);
    let quitting = Arc::new(AtomicBool::new(false));
    let clock = world.clock.clone();
    let seen = Arc::clone(&quitting);
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |_| {
        clock.at(3_000);
        assert!(!seen.load(Ordering::SeqCst));
    }));
    let stopping = Arc::clone(&world.stopping);
    let mut inbox = Scripted {
        steps: VecDeque::from([Box::new(move || {
            Waited::Message(Message::Stopping(stopping.quit(None)))
        }) as Step]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        quitting.store(update.quit, Ordering::SeqCst);
        updates.push(update);
        true
    }));
    assert!(updates.last().is_some_and(|update| update.quit));
    assert_eq!(
        world.stored("notes", "draft"),
        Some(String::from("\"saved\""))
    );
    assert_eq!(world.lines(), ["tx: notes did not finish stopping"]);
}

#[test]
fn a_quit_while_the_reloaded_plugins_handler_runs_quits_instead_of_starting_it_afresh() {
    let world = world(Limits::default());
    let notes = world.launch("notes", NOTES);
    let sessions = world.sessions(&notes, &[&notes]);
    let quitting = Arc::clone(&world.stopping);
    *world
        .log
        .hook
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |key| {
        if key == "draft" {
            quitting.quit(Some(130));
        }
    }));
    let stopping = Arc::clone(&world.stopping);
    let plugin = notes.plugin.clone();
    let mut inbox = Scripted {
        steps: VecDeque::from([
            key("a"),
            Box::new(move || {
                assert!(stopping.reload(&plugin));
                Waited::Message(Message::Stopping(Duration::ZERO))
            }) as Step,
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    let last = updates.last().expect("an update");
    assert!(last.quit);
    assert_eq!(text(last), "a 2");
    assert_eq!(world.stored("notes", "draft"), Some(String::from("\"a\"")));
    assert_eq!(world.stopping.status(), Some(130));
}

type Shown = Vec<(String, u64, bool)>;

fn asked_for_as_the_reload_opens(world: &World, ask: impl FnOnce(&Launch) + 'static) -> Shown {
    let clock = world.launch(
        "clock",
        "tx.mount({ view: () => ({ type: \"text\", text: \"clock\" }) });\ntx.stopping(() => { void tx.storage.write(\"stopped\", true); });\n",
    );
    let notes = world.launch(
        "notes",
        "void tx.storage.write(\"started\", true);\ntx.mount({ view: () => ({ type: \"text\", text: \"notes\" }) });\ntx.stopping(() => { void tx.storage.write(\"stopped\", true); });\n",
    );
    let mut sessions = world.sessions(&clock, &[&clock, &notes]);
    block_on(sessions.open(notes.clone()));
    let reloaded = notes.clone();
    world
        .opening
        .replace(Some(Box::new(move || ask(&reloaded))));
    let stopping = Arc::clone(&world.stopping);
    let mut inbox = Scripted {
        steps: VecDeque::from([Box::new(move || {
            assert!(stopping.reload(&notes.plugin));
            Waited::Message(Message::Stopping(Duration::ZERO))
        }) as Step]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push((
            update.frame.text().join("\n").trim_end().to_owned(),
            update.stop,
            update.quit,
        ));
        true
    }));
    updates.dedup();
    updates
}

#[test]
fn a_quit_before_the_reloaded_plugin_starts_afresh_starts_nothing_and_quits() {
    let world = world(Limits::default());
    let stopping = Arc::clone(&world.stopping);
    let updates = asked_for_as_the_reload_opens(&world, move |_| {
        stopping.quit(None);
    });
    assert_eq!(
        world.order(),
        [
            "tools/notes started=true",
            "tools/notes stopped=true",
            "tools/clock stopped=true"
        ]
    );
    assert_eq!(
        updates,
        [
            (String::from("notes"), 0, false),
            (String::from("notes"), 2, true)
        ]
    );
    assert_eq!(world.lines(), Vec::<String>::new());
    assert!(!world.stopping.asked());
}

#[test]
fn a_reload_asked_for_again_before_the_plugin_starts_afresh_starts_it_once() {
    let world = world(Limits::default());
    let stopping = Arc::clone(&world.stopping);
    let updates = asked_for_as_the_reload_opens(&world, move |notes| {
        assert!(stopping.reload(&notes.plugin));
    });
    assert_eq!(
        world.order(),
        [
            "tools/notes started=true",
            "tools/notes stopped=true",
            "tools/notes started=true"
        ]
    );
    assert_eq!(
        updates,
        [
            (String::from("notes"), 0, false),
            (String::from("notes"), 2, false)
        ]
    );
    assert!(!world.stopping.asked());
}

#[derive(Clone)]
struct Reloaded {
    routed: Routed<Desktop>,
    reloading: Asking,
}

impl Engine for Reloaded {
    type Isolate = Handle<Desktop>;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        self.routed.stopping()
    }

    fn halt(&self, about: Option<Identity>) -> impl Future<Output = Halted> {
        self.routed.halt(about)
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Self::Isolate, Failure>> {
        self.routed.start(plugin)
    }

    fn reload(&self, plugin: &Plugin) -> impl Future<Output = Result<Self::Isolate, Failure>> {
        if let Some(ask) = self.reloading.take() {
            ask();
        }
        self.routed.reload(plugin)
    }
}

const RESIZED: Size = Size {
    columns: 60,
    rows: 5,
};

fn resized_while_the_reload_stops(world: &World, reloading: Asking) -> Vec<Update> {
    let notes = world.launch(
        "notes",
        "let views = 0;\ntx.mount({ view: (size: Size) => { views += 1; return { type: \"text\", text: `${size.columns}x${size.rows} ${views}` }; } });\ntx.stopping(async () => { await tx.sleep(100); await tx.storage.write(\"views\", views); });\n",
    );
    let sessions = block_on(Sessions::start(
        Reloaded {
            routed: world.routed.clone(),
            reloading,
        },
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(notes.clone()),
        },
        Rc::new(Steady::started()),
        Box::new(Named(
            BTreeMap::from([(notes.name.clone(), notes.clone())]),
            Rc::default(),
        )),
        SIZE,
    ));
    let stopping = Arc::clone(&world.stopping);
    let mut inbox = Scripted {
        steps: VecDeque::from([
            Box::new(move || {
                assert!(stopping.reload(&notes.plugin));
                Waited::Message(Message::Stopping(Duration::ZERO))
            }) as Step,
            Box::new(|| Waited::Message(Message::Resize(RESIZED))),
        ]),
        clock: world.clock.clone(),
        stopping: Arc::clone(&world.stopping),
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    updates
}

#[test]
fn a_window_resized_while_a_reload_stops_the_plugin_shows_it_afresh_at_the_new_size() {
    let world = world(Limits::default());
    let updates = resized_while_the_reload_stops(&world, Rc::default());
    let shown: Vec<_> = updates
        .iter()
        .map(|update| (text(update), update.frame.size(), update.quit))
        .collect();
    assert_eq!(
        shown,
        [
            (String::from("40x4 1"), SIZE, false),
            (String::from("60x5 1"), RESIZED, false)
        ]
    );
    assert_eq!(world.order(), ["tools/notes views=1"]);
}

#[test]
fn a_quit_after_a_resize_during_a_reload_keeps_the_last_frame_and_shows_no_diagnostic() {
    let world = world(Limits::default());
    let stopping = Arc::clone(&world.stopping);
    let quitting: Asking = Rc::new(RefCell::new(Some(Box::new(move || {
        stopping.quit(None);
    }))));
    let updates = resized_while_the_reload_stops(&world, quitting);
    let quits: Vec<bool> = updates.iter().map(|update| update.quit).collect();
    assert_eq!(quits, [false, true]);
    assert_eq!(text(&updates[0]), "40x4 1");
    assert_eq!(updates[1].frame, updates[0].frame);
    assert_eq!(world.order(), ["tools/notes views=1"]);
}

#[test]
fn a_screen_started_after_a_stop_was_asked_for_is_given_its_arguments_and_asked_for_no_description()
{
    let world = world(Limits::default());
    let opener = Launch {
        args: vec![String::from("draft")],
        ..world.launch(
            "opener",
            "tx.mount({\n  view: () => { void tx.storage.write(\"viewed\", true); return { type: \"text\", text: \"opener\" }; },\n  open: (args: readonly string[]) => { void tx.storage.write(\"opened\", args); },\n});\n",
        )
    };
    world.stopping.quit(None);
    let _sessions = world.sessions(&opener, &[]);
    assert_eq!(
        world.stored("opener", "opened"),
        Some(String::from("[\"draft\"]"))
    );
    assert_eq!(world.stored("opener", "viewed"), None);
    assert_eq!(world.lines(), Vec::<String>::new());
}

#[test]
fn a_reload_that_finds_a_provider_without_its_entry_lets_it_answer_until_the_stop_has_ended() {
    let world = world(Limits::default());
    let mut vault = world.launch(
        "vault",
        "tx.provide({ seal: (_call: Call, value: string) => `sealed ${value}` });\n",
    );
    vault.plugin.provides = true;
    let using = |launch: &Launch, provider: Plugin| {
        let mut launch = launch.clone();
        launch.plugin.grant.uses = vec![String::from("vault")];
        launch
            .plugin
            .uses
            .insert(String::from("vault"), Arc::new(provider));
        launch
    };
    let notes = world.launch(
        "notes",
        "type Vault = { seal: (value: string) => Promise<string> };\nconst vault = tx.use<Vault>(\"vault\");\nlet shown = \"none\";\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: () => { vault.seal(\"key\").then((value) => { shown = value; }, (error: unknown) => { shown = String(error); }); },\n});\ntx.stopping(async () => { void tx.storage.write(\"draft\", await vault.seal(\"draft\")); });\n",
    );
    let before = using(&notes, vault.plugin.clone());
    let after = using(
        &notes,
        Plugin {
            entry: None,
            ..vault.plugin
        },
    );
    let mut sessions = world.sessions(&before, &[&after]);
    let pressed = press("a", None, Modifiers::default()).expect("a key");
    block_on(sessions.press(&pressed));
    assert_eq!(sessions.frame().text()[0].trim_end(), "sealed key");
    assert!(world.stopping.reload(&before.plugin));
    assert_eq!(
        block_on(sessions.halt()),
        Halted::Reload(before.plugin.identity.clone())
    );
    assert_eq!(
        world.stored("notes", "draft"),
        Some(String::from("\"sealed draft\""))
    );
    block_on(sessions.press(&pressed));
    let screen = sessions.frame().text().join(" ");
    assert!(
        screen.starts_with("Error: tx.use is refused: vault declares"),
        "{screen}"
    );
}

struct Gated {
    launch: Launch,
    approved: Rc<Cell<bool>>,
}

impl Directory for Gated {
    fn open(&self, name: &str) -> Opening {
        if self.approved.get() {
            return Opening::Launch(self.launch.clone());
        }
        Opening::Approval(Approval {
            name: name.to_owned(),
            marketplace: String::from("tools"),
            text: Vec::new(),
            request: serde_json::Value::Null,
            args: Vec::new(),
        })
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        self.approved.set(true);
        Ok(())
    }
}

const TIMER: &str = "const timer = tx.use<{ readonly now: () => Promise<string>; readonly later: () => Promise<string> }>(\"timer\");\n";
const USER: &str = "let shown = \"\";\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  open: (args: readonly string[]) => { shown = `given ${args.join(\",\")}`; },\n  key: async () => { shown = `${shown} ${await timer.now()}`; },\n});\n";
const CALLER: &str = "let shown = \"\";\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: async (key: Key) => {\n    shown = await timer.now();\n    if (key.key === \"c\") {\n      await tx.sleep(50);\n      shown = await timer.later().catch(String);\n    }\n  },\n});\n";

fn using(world: &World, name: &str, source: &str, provider: &Launch) -> Launch {
    let mut launch = world.launch(name, &format!("{TIMER}{source}"));
    launch.plugin.grant.uses = vec![String::from("timer")];
    launch
        .plugin
        .uses
        .insert(String::from("timer"), Arc::new(provider.plugin.clone()));
    launch
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    Approved,
    ApprovedElsewhere,
    Launched,
}

fn reopened(route: Route, meanwhile: bool) {
    let label = format!("{route:?}, called meanwhile: {meanwhile}");
    let world = world(Limits::default());
    let timer = |source: &str, now: &str| {
        let mut launch = world.launch(
            source,
            &format!(
                "tx.provide({{ now: () => \"{now}\", later: async () => {{ await tx.sleep(50); return \"answered\"; }} }});\n"
            ),
        );
        launch.plugin.identity.plugin = String::from("timer");
        launch.plugin.provides = true;
        launch
    };
    let old = timer("old", "old");
    let caller = using(&world, "caller", CALLER, &old);
    let mut user = using(&world, "user", USER, &old);
    user.args = vec![String::from("draft")];
    let mut widened = using(&world, "user", USER, &timer("new", "new"));
    let approved = Rc::new(Cell::new(false));
    let mut sessions = block_on(Sessions::start(
        world.routed.clone(),
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(caller.clone()),
        },
        Rc::new(Steady::started()),
        Box::new(Gated {
            launch: widened.clone(),
            approved: Rc::clone(&approved),
        }),
        Size {
            columns: 80,
            rows: 12,
        },
    ));
    let line = |sessions: &Sessions<Routed<Desktop>>| {
        let shown = sessions.frame().text();
        shown.join("\n").trim_end().to_owned()
    };
    let pressed = |name: &str| press(name, Some(name), Modifiers::default()).expect("a key");
    block_on(sessions.press(&pressed(if meanwhile { "c" } else { "n" })));
    assert_eq!(line(&sessions), "old", "{label}");
    block_on(sessions.open(user.clone()));
    assert!(world.stopping.reload(&user.plugin));
    assert_eq!(
        block_on(sessions.halt()),
        Halted::Reload(user.plugin.identity.clone())
    );
    assert!(line(&sessions).starts_with("user needs your approval"));
    world.clock.at(50);
    block_on(sessions.wake());
    match route {
        Route::Approved => block_on(sessions.press(&pressed("y"))),
        Route::ApprovedElsewhere => {
            approved.set(true);
            block_on(sessions.press(&Press::Reserved(Reserved::Reload)));
        }
        Route::Launched => {
            widened.args = vec![String::from("draft")];
            block_on(sessions.open(widened));
        }
    }
    assert_eq!(line(&sessions), "given draft", "{label}");
    block_on(sessions.press(&pressed("x")));
    let provider = if meanwhile { "old" } else { "new" };
    assert_eq!(
        line(&sessions),
        format!("given draft {provider}"),
        "{label}"
    );
    world.clock.at(100);
    block_on(sessions.wake());
    block_on(sessions.open(caller));
    let answer = if meanwhile { "answered" } else { "old" };
    assert_eq!(line(&sessions), answer, "{label}");
}

#[test]
fn a_plugin_withheld_on_a_reload_starts_afresh_beside_a_provider_called_meanwhile() {
    for route in [Route::Approved, Route::ApprovedElsewhere, Route::Launched] {
        reopened(route, true);
        reopened(route, false);
    }
}
