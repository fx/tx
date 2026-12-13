use std::{cmp::Reverse, path::Path};

use serde_json::{Value, json};
use tx_plugin::{Cause, Engine, Failure, Isolate, Offer, Plugin, Reply};

use crate::{
    Description, Frame, Interactive, Key, Node, Press, Reserved, Size, Style, Theme, Variable,
    clusters, layout, validate,
};

#[cfg(not(target_family = "wasm"))]
pub const KEYS: &str = "F8 reload   F9 home   F10 quit";
#[cfg(target_family = "wasm")]
pub const KEYS: &str = "F8 reload   F9 home";
const MARKETPLACE: &str = "<marketplace>";
const NOT_STARTED: &str = "the plugin has not started";

#[derive(Clone, Debug, PartialEq)]
pub enum NodeEvent {
    Submit { id: String, result: Value },
    Cancel { id: String },
}

impl NodeEvent {
    #[must_use]
    pub fn to_value(&self) -> Value {
        match self {
            Self::Submit { id, result } => json!({ "id": id, "type": "submit", "result": result }),
            Self::Cancel { id } => json!({ "id": id, "type": "cancel" }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Passed,
    Consumed,
    Settled(NodeEvent),
}

pub trait Interaction {
    fn kinds(&self) -> &[&'static str];

    fn offer(&mut self, node: &Interactive, key: &Key) -> Answer;
}

pub struct Inert;

impl Interaction for Inert {
    fn kinds(&self) -> &[&'static str] {
        &[]
    }

    fn offer(&mut self, _: &Interactive, _: &Key) -> Answer {
        Answer::Passed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub plugin: Plugin,
    pub name: String,
    pub args: Vec<String>,
}

fn emphasis(text: String) -> Node {
    Node::text(text).styled(Style::from(Variable::Strong))
}

fn hint() -> Node {
    Node::text(KEYS).styled(Style::from(Variable::Chrome))
}

fn redact(message: &str, marketplace: &Path) -> String {
    let mut forms: Vec<String> = [
        Some(marketplace.to_path_buf()),
        marketplace.canonicalize().ok(),
    ]
    .into_iter()
    .flatten()
    .map(|path| path.display().to_string())
    .filter(|form| form.len() > 1)
    .collect();
    forms.sort_by_key(|form| Reverse(form.len()));
    forms.into_iter().fold(message.to_owned(), |message, form| {
        message.replace(&form, MARKETPLACE)
    })
}

fn wrapped(text: &str, columns: u16) -> Vec<String> {
    let columns = u32::from(columns).max(1);
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let mut current = String::new();
        let mut used = 0;
        for (cluster, cells) in clusters(line) {
            if used + cells > columns && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            current.push_str(cluster);
            used += cells;
        }
        lines.push(current);
    }
    lines
}

#[must_use]
pub fn diagnostic(name: &str, failure: &Failure, marketplace: &Path, size: Size) -> Node {
    let rows = usize::from(size.rows);
    if rows < 2 {
        return Node::col(vec![hint()]);
    }
    let mut message = wrapped(&redact(&failure.message, marketplace), size.columns);
    let mut position = failure
        .position
        .as_ref()
        .map(|position| Node::text(format!("at {position}")));
    let mut spacer = Some(Node::text(""));
    let used = |message: &[String], position: &Option<Node>, spacer: &Option<Node>| {
        2 + message.len() + usize::from(position.is_some()) + usize::from(spacer.is_some())
    };
    if used(&message, &position, &spacer) > rows {
        spacer = None;
    }
    if used(&message, &position, &spacer) > rows {
        position = None;
    }
    message.truncate(rows - 2);
    let mut lines = vec![emphasis(format!("{name} failed"))];
    lines.extend(message.into_iter().map(Node::text));
    lines.extend(position);
    lines.extend(spacer);
    lines.push(hint());
    Node::col(lines)
}

const UNCLAIMED: &str = "tx: no plugin claims the home screen";

#[must_use]
pub fn unclaimed() -> Node {
    Node::col(vec![
        emphasis(String::from(UNCLAIMED)),
        Node::text("Run tx <plugin> [arguments] to open a plugin by name."),
        Node::text(""),
        hint(),
    ])
}

#[must_use]
pub fn unclaimed_on_the_web() -> Node {
    Node::col(vec![
        emphasis(String::from(UNCLAIMED)),
        Node::text("Add ?plugin=<name> to the address to open a plugin by name."),
        Node::text(""),
        hint(),
    ])
}

fn failure(message: impl Into<String>) -> Failure {
    Failure {
        cause: Cause::Exception,
        message: message.into(),
        position: None,
    }
}

enum Shown<I> {
    Running {
        isolate: I,
        focused: Option<Interactive>,
    },
    Failed(Failure),
}

pub struct Session<E: Engine> {
    engine: E,
    launch: Launch,
    interaction: Box<dyn Interaction>,
    size: Size,
    shown: Shown<E::Isolate>,
    frame: Frame,
}

impl<E: Engine> Session<E> {
    fn unstarted(engine: E, launch: Launch, interaction: Box<dyn Interaction>, size: Size) -> Self {
        Self {
            engine,
            launch,
            interaction,
            size,
            shown: Shown::Failed(failure(NOT_STARTED)),
            frame: layout(&Node::col(Vec::new()), size, &Theme::DEFAULT),
        }
    }

    pub async fn open(
        engine: E,
        launch: Launch,
        interaction: Box<dyn Interaction>,
        size: Size,
    ) -> Self {
        let mut session = Self::unstarted(engine, launch, interaction, size);
        session.start().await;
        session
    }

    pub async fn adopt(
        engine: E,
        launch: Launch,
        isolate: E::Isolate,
        interaction: Box<dyn Interaction>,
        size: Size,
    ) -> Self {
        let mut session = Self::unstarted(engine, launch, interaction, size);
        session.begin(Ok(isolate)).await;
        session
    }

    #[must_use]
    pub fn launch(&self) -> &Launch {
        &self.launch
    }

    #[must_use]
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    #[must_use]
    pub fn failure(&self) -> Option<&Failure> {
        match &self.shown {
            Shown::Running { .. } => None,
            Shown::Failed(failure) => Some(failure),
        }
    }

    pub async fn press(&mut self, press: &Press) {
        match press {
            Press::Key(key) => self.key(key).await,
            Press::Reserved(Reserved::Reload) => self.start().await,
            Press::Reserved(Reserved::Home | Reserved::Quit) => {}
        }
    }

    pub async fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.view().await;
        }
    }

    pub async fn delivered(&mut self) {
        self.view().await;
    }

    pub async fn image_arrived(&mut self) {
        self.view().await;
    }

    async fn start(&mut self) {
        self.shown = Shown::Failed(failure(NOT_STARTED));
        let started = self.engine.start(&self.launch.plugin).await;
        self.begin(started).await;
    }

    async fn begin(&mut self, mut started: Result<E::Isolate, Failure>) {
        if let Ok(isolate) = &mut started
            && !self.launch.args.is_empty()
        {
            let args = Value::from(self.launch.args.clone());
            if let Err(failure) = isolate.call(Offer::Screen, "open", &[args]).await {
                started = Err(failure);
            }
        }
        match started {
            Ok(isolate) => {
                self.shown = Shown::Running {
                    isolate,
                    focused: None,
                };
                self.view().await;
            }
            Err(failure) => self.fail(failure),
        }
    }

    async fn key(&mut self, key: &Key) {
        let Shown::Running { isolate, focused } = &mut self.shown else {
            return;
        };
        let answer = focused
            .as_ref()
            .map_or(Answer::Passed, |node| self.interaction.offer(node, key));
        let outcome = match answer {
            Answer::Passed => isolate.call(Offer::Screen, "key", &[key.to_value()]).await,
            Answer::Consumed => Ok(Reply::Waiting),
            Answer::Settled(event) => {
                isolate
                    .call(Offer::Screen, "event", &[event.to_value()])
                    .await
            }
        };
        match outcome {
            Ok(_) => self.view().await,
            Err(failure) => self.fail(failure),
        }
    }

    async fn view(&mut self) {
        let (isolate, focused) = match &mut self.shown {
            Shown::Running { isolate, focused } => (isolate, focused),
            Shown::Failed(failure) => {
                let marketplace = &self.launch.plugin.marketplace;
                let shown = diagnostic(&self.launch.name, failure, marketplace, self.size);
                self.frame = layout(&shown, self.size, &Theme::DEFAULT);
                return;
            }
        };
        let kinds = self.interaction.kinds();
        let described = isolate
            .call(Offer::Screen, "view", &[self.size.to_value()])
            .await
            .and_then(|reply| match reply {
                Reply::Value(value) => {
                    validate(&value, kinds).map_err(|invalid| failure(invalid.to_string()))
                }
                Reply::Waiting => Err(failure(
                    "the screen's view returned a promise that has not settled, not a description",
                )),
            });
        match described {
            Ok(Description { root, focused: now }) => {
                *focused = now;
                self.frame = layout(&root, self.size, &Theme::DEFAULT);
            }
            Err(failure) => self.fail(failure),
        }
    }

    fn fail(&mut self, failure: Failure) {
        let marketplace = &self.launch.plugin.marketplace;
        let shown = diagnostic(&self.launch.name, &failure, marketplace, self.size);
        self.shown = Shown::Failed(failure);
        self.frame = layout(&shown, self.size, &Theme::DEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Answer, Inert, Interaction, MARKETPLACE, redact, wrapped};
    use crate::{Interactive, Key, Modifiers};

    #[test]
    fn without_interactive_nodes_every_key_passes() {
        let node = Interactive {
            kind: String::from("probe"),
            id: String::from("p"),
            focus: true,
            path: String::from("root"),
            members: serde_json::Map::new(),
        };
        let key = Key {
            key: String::from("a"),
            char: None,
            modifiers: Modifiers::default(),
        };
        assert_eq!(Inert.kinds(), &[] as &[&str]);
        assert_eq!(Inert.offer(&node, &key), Answer::Passed);
    }

    #[test]
    fn the_failure_message_is_wrapped_to_the_screen() {
        assert_eq!(wrapped("abcdef\ngh", 4), ["abcd", "ef", "gh"]);
        assert_eq!(wrapped("a中b", 2), ["a", "中", "b"]);
        assert_eq!(wrapped("中", 1), ["中"]);
        assert_eq!(wrapped("ab", 0), ["a", "b"]);
        assert_eq!(wrapped("", 4), [""]);
    }

    #[test]
    fn a_marketplace_path_is_never_shown() {
        let marketplace = Path::new("/home/someone/market");
        assert_eq!(
            redact(
                "cannot open the marketplace /home/someone/market: gone",
                marketplace
            ),
            format!("cannot open the marketplace {MARKETPLACE}: gone")
        );
        assert_eq!(redact("a/b", Path::new("/")), "a/b");
        assert_eq!(redact("a.b", Path::new(".")), "a.b");
    }
}
