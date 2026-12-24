use std::{
    cell::Cell,
    collections::VecDeque,
    fs,
    future::ready,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{
    Context, Desktop, DesktopIsolate, Effect, Engine, Failure, Gate, Grant, HostRequest, Identity,
    Isolate, Limits, Offer, Offered, Plugin, Reply, Settlement, Target, Value, block_on,
};
use tx_ui::{
    Approval, Clock, Directory, First, Home, Inbox, Launch, Message, Modifiers, Opening, Press,
    Sessions, Size, Start, Update, Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 160,
    rows: 6,
};

const HOME: &str = "https://example.com/";

const SOURCE: &str = r#"const log: string[] = [];
const home = "https://example.com/";
const tries = (label: string, urls: readonly string[]): void => {
  const results = urls.map((url) => {
    try {
      tx.browse(url);
      return "opened";
    } catch (error) {
      return (error as Error).message.replace("tx.browse is refused: ", "");
    }
  });
  log.push(`${label}: ${results.join(" / ")}`);
};
tx.mount({
  view: () => ({ type: "col", children: log.slice(-3).map((text) => ({ type: "text", text })) }),
  key: async (key: Key) => {
    if (key.key === "k") {
      tries("key", [home, home]);
      await tx.sleep(10);
      tries("slept", [home]);
    }
    if (key.key === "r") {
      tries("refused", ["file:///etc/passwd", home]);
    }
    if (key.key === "escape") {
      tries("escape", [home]);
    }
  },
});
"#;

#[derive(Clone, Default)]
struct Manual(Arc<AtomicU64>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

fn desktop(clock: &Manual) -> Desktop {
    Desktop::new("3.0.0-test", Limits::default()).timing(Arc::new(clock.clone()))
}

struct Market(TempDir);

impl Market {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), SOURCE).expect("the entry is written");
        Self(directory)
    }

    fn launch(&self, browse: bool) -> Launch {
        Launch {
            plugin: Plugin {
                identity: Identity {
                    marketplace: String::from("tools"),
                    plugin: String::from("browsing"),
                },
                marketplace: self.0.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant: Grant {
                    browse,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("browsing"),
            args: Vec::new(),
        }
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

struct Scripted {
    waited: VecDeque<Waited>,
    clock: Manual,
}

impl Inbox for Scripted {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        let next = self.waited.pop_front().unwrap_or(Waited::Closed);
        if matches!(next, Waited::Timeout) {
            self.clock.0.fetch_add(1000, Ordering::SeqCst);
        }
        Box::pin(std::future::ready(next))
    }
}

fn key(name: &str) -> Waited {
    let pressed: Press = press(name, None, Modifiers::default()).expect("a key the table knows");
    Waited::Message(Message::Press(pressed))
}

fn served<E: Engine + Clone>(
    engine: E,
    clock: Manual,
    launch: &Launch,
    waited: Vec<Waited>,
) -> Vec<Update> {
    let sessions = block_on(Sessions::start(
        engine,
        Start {
            driven: false,
            home: Home::Unclaimed,
            first: First::Plugin(launch.clone()),
        },
        Rc::new(clock.clone()),
        Box::new(Served(launch.clone())),
        SIZE,
    ));
    let mut inbox = Scripted {
        waited: VecDeque::from(waited),
        clock,
    };
    let mut updates = Vec::new();
    block_on(serve(sessions, &mut inbox, &mut |update: Update| {
        updates.push(update);
        true
    }));
    updates
}

fn opened(updates: &[Update]) -> Vec<String> {
    updates
        .iter()
        .flat_map(|update| update.open.iter().cloned())
        .collect()
}

fn shown(updates: &[Update]) -> Vec<String> {
    updates.last().expect("an update").frame.text()[..3]
        .iter()
        .map(|line| line.trim_end().to_owned())
        .collect()
}

const NO_KEY: &str = "it is honoured only while the plugin's screen answers a key the user pressed";

#[test]
fn a_key_opens_one_address_and_a_second_call_or_one_after_a_sleep_is_refused() {
    let market = Market::new();
    let launch = market.launch(true);
    let clock = Manual::default();
    let updates = served(
        desktop(&clock),
        clock,
        &launch,
        vec![key("k"), Waited::Timeout],
    );
    assert_eq!(opened(&updates), [HOME]);
    let first = updates
        .iter()
        .position(|update| !update.open.is_empty())
        .expect("an update opens the address");
    assert!(updates[first].answered);
    assert_eq!(
        shown(&updates),
        [
            String::from(
                "key: opened / one address is opened for each key the user presses, and this key has opened one"
            ),
            format!("slept: {NO_KEY}"),
            String::new(),
        ]
    );
}

#[test]
fn an_address_the_check_refuses_throws_and_does_not_use_up_the_key() {
    let market = Market::new();
    let launch = market.launch(true);
    let clock = Manual::default();
    let updates = served(desktop(&clock), clock, &launch, vec![key("r")]);
    assert_eq!(opened(&updates), [HOME]);
    assert_eq!(
        shown(&updates)[0],
        "refused: the address cannot be opened because its scheme file is not http, https or mailto / opened"
    );
}

#[test]
fn escape_opens_an_address_on_the_desktop() {
    let market = Market::new();
    let launch = market.launch(true);
    let clock = Manual::default();
    let updates = served(
        desktop(&clock),
        clock,
        &launch,
        vec![key("escape"), key("r")],
    );
    assert_eq!(opened(&updates), [HOME, HOME]);
    assert_eq!(shown(&updates)[0], "escape: opened");
}

#[test]
fn an_unapproved_plugin_opens_nothing() {
    let market = Market::new();
    let launch = market.launch(false);
    let clock = Manual::default();
    let updates = served(
        desktop(&clock),
        clock,
        &launch,
        vec![key("k"), Waited::Timeout, key("r")],
    );
    assert_eq!(opened(&updates), Vec::<String>::new());
    assert_eq!(
        shown(&updates),
        [
            "key: the plugin has not declared the browse capability, or it was not approved / the plugin has not declared the browse capability, or it was not approved",
            "slept: the plugin has not declared the browse capability, or it was not approved",
            "refused: the plugin has not declared the browse capability, or it was not approved / the plugin has not declared the browse capability, or it was not approved",
        ]
    );
}

#[derive(Clone)]
struct Browsing(Desktop, Rc<Cell<bool>>);

struct Opener(DesktopIsolate, Vec<Effect>, Rc<Cell<bool>>);

impl Engine for Browsing {
    type Isolate = Opener;

    async fn start(&self, plugin: &Plugin) -> Result<Opener, Failure> {
        Engine::start(&self.0, plugin)
            .await
            .map(|isolate| Opener(isolate, Vec::new(), Rc::clone(&self.1)))
    }
}

impl Isolate for Opener {
    fn offered(&self) -> Offered {
        Isolate::offered(&self.0)
    }

    async fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> Result<Reply, Failure> {
        if member == "key" {
            self.1
                .push(Effect::Browse(String::from("mailto:someone@example.com")));
            self.1.push(Effect::Clipboard(String::from("copied")));
            if !self.2.replace(true) {
                self.1.push(Effect::Open(String::from("browsing")));
            }
        }
        Isolate::call(&mut self.0, offer, member, arguments).await
    }

    async fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        Isolate::requests(&mut self.0).await
    }

    async fn settle(&mut self, id: u64, settlement: Settlement) -> Result<(), Failure> {
        Isolate::settle(&mut self.0, id, settlement).await
    }

    async fn show(&mut self, shown: bool) -> Result<(), Failure> {
        Isolate::show(&mut self.0, shown).await
    }

    async fn resume(&mut self) -> Result<bool, Failure> {
        Isolate::resume(&mut self.0).await
    }

    fn effects(&mut self) -> Vec<Effect> {
        let mut effects = std::mem::take(&mut self.1);
        effects.extend(Isolate::effects(&mut self.0));
        effects
    }
}

#[test]
fn an_engine_s_addresses_reach_the_renderer_with_the_update_that_answers_beside_other_effects() {
    let market = Market::new();
    let launch = market.launch(true);
    let clock = Manual::default();
    let updates = served(
        Browsing(desktop(&clock), Rc::default()),
        clock,
        &launch,
        vec![key("r"), key("escape")],
    );
    let answered: Vec<(bool, Vec<String>, Option<String>)> = updates
        .iter()
        .map(|update| {
            (
                update.answered,
                update.open.clone(),
                update.clipboard.clone(),
            )
        })
        .collect();
    let mail = String::from("mailto:someone@example.com");
    let copied = Some(String::from("copied"));
    assert_eq!(
        answered,
        [
            (false, vec![], None),
            (true, vec![mail.clone(), HOME.to_owned()], copied.clone()),
            (true, vec![mail, HOME.to_owned()], copied),
        ]
    );
    assert_eq!(
        shown(&updates)[..2],
        [
            "refused: the address cannot be opened because its scheme file is not http, https or mailto / opened",
            "escape: opened",
        ]
    );
}

#[derive(Clone)]
struct Gating;

struct Gated {
    gate: Gate,
    log: Vec<String>,
    effects: Vec<Effect>,
    browsed: bool,
    sleeping: bool,
}

impl Gated {
    fn tries(&mut self, context: Context, label: &str, urls: &[&str]) {
        let mut results = Vec::new();
        for url in urls {
            let moment = Context {
                browsed: self.browsed,
                ..context
            };
            results.push(match self.gate.browse(moment, url) {
                Ok(address) => {
                    self.browsed = true;
                    self.effects.push(Effect::Browse(address));
                    String::from("opened")
                }
                Err(message) => message.replacen("tx.browse is refused: ", "", 1),
            });
        }
        self.log.push(format!("{label}: {}", results.join(" / ")));
    }
}

impl Engine for Gating {
    type Isolate = Gated;

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Gated, Failure>> {
        ready(Ok(Gated {
            gate: Gate::new(plugin.grant.clone(), Target::Desktop),
            log: Vec::new(),
            effects: Vec::new(),
            browsed: false,
            sleeping: false,
        }))
    }
}

impl Isolate for Gated {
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
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> impl Future<Output = Result<Reply, Failure>> {
        let context = Context::answering(offer, member, arguments);
        self.browsed = false;
        if member == "view" {
            let lines: Vec<Value> = self.log[self.log.len().saturating_sub(3)..]
                .iter()
                .map(|text| serde_json::json!({ "type": "text", "text": text }))
                .collect();
            return ready(Ok(Reply::Value(
                serde_json::json!({ "type": "col", "children": lines }),
            )));
        }
        let pressed = arguments
            .first()
            .and_then(|key| key.get("key"))
            .and_then(Value::as_str);
        match pressed {
            Some("k") => {
                self.tries(context, "key", &[HOME, HOME]);
                self.sleeping = true;
            }
            Some("r") => self.tries(context, "refused", &["file:///etc/passwd", HOME]),
            Some("escape") => self.tries(context, "escape", &[HOME]),
            _ => {}
        }
        ready(Ok(Reply::Value(Value::Null)))
    }

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
        ready(Ok(Vec::new()))
    }

    fn settle(&mut self, _: u64, _: Settlement) -> impl Future<Output = Result<(), Failure>> {
        ready(Ok(()))
    }

    fn show(&mut self, _: bool) -> impl Future<Output = Result<(), Failure>> {
        ready(Ok(()))
    }

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
        let slept = self.sleeping;
        if slept {
            self.sleeping = false;
            self.browsed = false;
            self.tries(Context::default(), "slept", &[HOME]);
        }
        ready(Ok(slept))
    }

    fn effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    fn until(&self) -> Option<Duration> {
        self.sleeping.then_some(Duration::ZERO)
    }
}

fn gated(browse: bool, waited: Vec<Waited>) -> Vec<Update> {
    let market = Market::new();
    let launch = market.launch(browse);
    served(Gating, Manual::default(), &launch, waited)
}

#[test]
fn a_fake_engine_s_key_opens_one_address_and_a_second_call_or_one_after_a_sleep_is_refused() {
    let updates = gated(true, vec![key("k"), Waited::Timeout]);
    assert_eq!(opened(&updates), [HOME]);
    let first = updates
        .iter()
        .position(|update| !update.open.is_empty())
        .expect("an update opens the address");
    assert!(updates[first].answered);
    assert_eq!(
        shown(&updates),
        [
            String::from(
                "key: opened / one address is opened for each key the user presses, and this key has opened one"
            ),
            format!("slept: {NO_KEY}"),
            String::new(),
        ]
    );
}

#[test]
fn a_fake_engine_s_refused_address_opens_nothing_and_leaves_the_key_its_call() {
    let updates = gated(true, vec![key("r")]);
    assert_eq!(opened(&updates), [HOME]);
    assert_eq!(
        shown(&updates)[0],
        "refused: the address cannot be opened because its scheme file is not http, https or mailto / opened"
    );
}

#[test]
fn a_fake_engine_s_escape_opens_an_address_on_the_desktop() {
    let updates = gated(true, vec![key("escape")]);
    assert_eq!(opened(&updates), [HOME]);
    assert_eq!(shown(&updates)[0], "escape: opened");
}

#[test]
fn a_fake_engine_whose_plugin_was_not_granted_browse_opens_nothing() {
    let updates = gated(false, vec![key("k"), Waited::Timeout, key("r")]);
    assert_eq!(opened(&updates), Vec::<String>::new());
    let refused = "the plugin has not declared the browse capability, or it was not approved";
    assert_eq!(
        shown(&updates),
        [
            format!("key: {refused} / {refused}"),
            format!("slept: {refused}"),
            format!("refused: {refused} / {refused}"),
        ]
    );
}
