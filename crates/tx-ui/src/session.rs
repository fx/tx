use std::{
    cmp::Reverse,
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

#[cfg(not(target_family = "wasm"))]
use std::time::Instant;

use serde_json::{Value, json};
use tx_plugin::{
    Cause, Effect, Engine, Failure, HostRequest, Isolate, Offer, Plugin, Reply, Settlement,
};

use crate::{
    Arrival, Content, Delivery, Description, Dimensions, Drawing, Frame, Interactive, Key, Message,
    Modifiers, Node, Pointed, Press, Proportions, Reserved, Screen, Size, Style, Theme, Variable,
    clusters, compose,
    dialog::{Act, Answer, Dialog, Dialogs, KINDS, Look, NodeEvent, Outcome, Space},
    layout,
    layout::next_step,
    normalised, validate,
};

#[cfg(not(target_family = "wasm"))]
pub const KEYS: &str = "F8 reload   F9 home   F10 quit";
#[cfg(target_family = "wasm")]
pub const KEYS: &str = "F8 reload   F9 home";
const MARKETPLACE: &str = "<marketplace>";
const NOT_STARTED: &str = "the plugin has not started";
const REFUSALS: usize = 100;

pub use tx_plugin::Clock;

#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug)]
pub struct Steady(Instant);

#[cfg(not(target_family = "wasm"))]
impl Steady {
    #[must_use]
    pub fn started() -> Self {
        Self(Instant::now())
    }
}

#[cfg(not(target_family = "wasm"))]
impl Clock for Steady {
    fn now(&self) -> Duration {
        self.0.elapsed()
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

pub(crate) fn hint() -> Node {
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

pub(crate) fn wrapped(text: &str, columns: u16) -> Vec<String> {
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
        Node::text("Run tx marketplace add fx/tx to install a launcher."),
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

struct Asked {
    id: u64,
    dialog: Dialog,
}

struct Running<I> {
    isolate: I,
    root: Node,
    still: bool,
    focused: Option<Interactive>,
    asked: Option<Asked>,
    hovered: Option<String>,
    screen: Screen,
}

enum Shown<I> {
    Running(Box<Running<I>>),
    Failed(Failure),
}

impl<I: Isolate> Shown<I> {
    fn fail(&mut self, failure: &Failure) {
        if let Self::Running(running) = self {
            running.isolate.fail(failure);
        }
    }
}

pub struct Session<E: Engine> {
    engine: E,
    launch: Launch,
    clock: Rc<dyn Clock>,
    size: Size,
    shown: Shown<E::Isolate>,
    dialogs: Dialogs,
    frame: Frame,
    framed: u64,
    standing: bool,
    composed: Duration,
    hidden: bool,
    pacing: Option<u64>,
    outdated: Option<Duration>,
    described: u64,
    opens: Vec<String>,
    proportions: Proportions,
    run: u64,
}

pub(crate) fn mark() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn opened(busy: bool, request: &HostRequest, now: Duration) -> Result<Dialog, String> {
    if busy {
        return Err(String::from("a dialog is already open"));
    }
    Dialog::open(&request.member, &request.argument, now)
}

fn look(now: Duration) -> Look {
    Look {
        hints: true,
        focused: true,
        now,
    }
}

fn interactive(node: &Node) -> Vec<&Interactive> {
    match &node.content {
        Content::Row { children, .. }
        | Content::Col { children, .. }
        | Content::Box { children, .. }
        | Content::Layer { children } => children.iter().flat_map(interactive).collect(),
        Content::Interactive(found) => vec![found],
        Content::Text(_)
        | Content::Rule { .. }
        | Content::Spinner
        | Content::Image(_)
        | Content::Grid(_) => Vec::new(),
    }
}

fn still(node: &Node) -> bool {
    match &node.content {
        Content::Row { children, .. }
        | Content::Col { children, .. }
        | Content::Box { children, .. }
        | Content::Layer { children } => children.iter().all(still),
        Content::Interactive(_) | Content::Spinner => false,
        Content::Text(_) | Content::Rule { .. } | Content::Image(_) | Content::Grid(_) => true,
    }
}

impl<E: Engine> Session<E> {
    fn unstarted(engine: E, launch: Launch, clock: Rc<dyn Clock>, size: Size) -> Self {
        Self {
            engine,
            launch,
            clock,
            size,
            shown: Shown::Failed(failure(NOT_STARTED)),
            dialogs: Dialogs::default(),
            frame: layout(&Node::col(Vec::new()), size, &Theme::DEFAULT),
            framed: mark(),
            standing: false,
            composed: Duration::ZERO,
            hidden: false,
            pacing: None,
            outdated: None,
            described: mark(),
            opens: Vec::new(),
            proportions: Proportions::default(),
            run: mark(),
        }
    }

    pub async fn open(engine: E, launch: Launch, clock: Rc<dyn Clock>, size: Size) -> Self {
        let mut session = Self::unstarted(engine, launch, clock, size);
        session.start(false).await;
        session
    }

    pub async fn adopt(
        engine: E,
        launch: Launch,
        isolate: E::Isolate,
        clock: Rc<dyn Clock>,
        size: Size,
    ) -> Self {
        let mut session = Self::unstarted(engine, launch, clock, size);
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
    pub fn framed(&self) -> u64 {
        self.framed
    }

    #[must_use]
    pub fn failure(&self) -> Option<&Failure> {
        match &self.shown {
            Shown::Running(_) => None,
            Shown::Failed(failure) => Some(failure),
        }
    }

    pub fn opens(&mut self) -> Vec<String> {
        std::mem::take(&mut self.opens)
    }

    fn stopping(&self) -> bool {
        self.engine
            .stopping()
            .is_some_and(|stopping| stopping.ends(&self.launch.plugin.identity))
    }

    pub fn halted(&mut self) {
        self.unpaced();
    }

    fn takes(&self, key: &Key) -> Option<&str> {
        let answering = matches!(&self.shown, Shown::Running(running) if running.asked.is_none());
        let enter = key.key == "enter" && key.modifiers == Modifiers::default();
        self.frame.focus().filter(|_| answering && enter)
    }

    fn listens(&self, screen: Option<Screen>) -> bool {
        screen.is_some() && screen == self.screen() && !self.holds_pointer()
    }

    pub fn follow(&mut self, message: &Message) -> bool {
        let open = match message {
            Message::Press(Press::Key(key)) => self
                .takes(key)
                .filter(|link| key.seen.as_deref() == Some(*link)),
            Message::Pointer(screen, Pointed::Click { open, .. }) if self.listens(*screen) => {
                open.as_deref()
            }
            _ => None,
        }
        .map(str::to_owned);
        let followed = open.is_some();
        self.opens.extend(open);
        followed
    }

    pub async fn press(&mut self, press: &Press) {
        match press {
            Press::Key(key) if self.takes(key).is_none() => {
                self.offer(Act::of(key), Some(("key", key.to_value())))
                    .await;
            }
            Press::Paste(text) => {
                let passed = normalised(text).map(|text| ("paste", Value::from(text)));
                self.offer(Act::Paste(text.clone()), passed).await;
            }
            Press::Reserved(Reserved::Reload) => self.start(true).await,
            Press::Key(_)
            | Press::Pasting
            | Press::Reserved(Reserved::Home | Reserved::Quit | Reserved::Copy) => {}
        }
    }

    #[must_use]
    pub fn holds_pointer(&self) -> bool {
        !matches!(&self.shown, Shown::Running(running) if !self.hidden && running.asked.is_none())
    }

    fn listening(shown: &mut Shown<E::Isolate>, hidden: bool) -> Option<&mut Running<E::Isolate>> {
        match shown {
            Shown::Running(running) if !hidden && running.asked.is_none() => Some(running),
            _ => None,
        }
    }

    #[must_use]
    pub fn screen(&self) -> Option<Screen> {
        match &self.shown {
            Shown::Running(running) if !self.hidden => Some(running.screen),
            _ => None,
        }
    }

    pub async fn point(&mut self, screen: Option<Screen>, pointed: &Pointed) -> Delivery {
        let now = self.clock.now();
        let Some(running) = Self::listening(&mut self.shown, self.hidden)
            .filter(|running| screen == Some(running.screen))
        else {
            return Delivery::Withheld;
        };
        let (event, delivery) = match pointed {
            Pointed::Click { id, count, .. } => {
                let Some(id) = id else {
                    return Delivery::Delivered;
                };
                (
                    json!({ "id": id, "type": "click", "count": count }),
                    Delivery::Delivered,
                )
            }
            Pointed::Wheel { id, rows } => (
                json!({ "id": id, "type": "wheel", "rows": rows }),
                Delivery::Delivered,
            ),
            Pointed::Hover(region) if running.hovered == *region => return Delivery::Delivered,
            Pointed::Hover(region) => match (running.hovered.take(), region) {
                (Some(left), next) => (
                    json!({ "id": left, "type": "leave" }),
                    if next.is_some() {
                        Delivery::Behind
                    } else {
                        Delivery::Delivered
                    },
                ),
                (None, entered) => {
                    running.hovered.clone_from(entered);
                    (
                        json!({ "id": entered, "type": "enter" }),
                        Delivery::Delivered,
                    )
                }
            },
        };
        let outcome = running.isolate.call(Offer::Screen, "event", &[event]).await;
        let outcome = Self::replied(running, outcome, now).await;
        self.after(outcome).await;
        delivery
    }

    pub async fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.standing = false;
            self.view().await;
        }
    }

    pub async fn delivered(&mut self) {
        self.view().await;
    }

    pub fn effects(&mut self) -> Vec<Effect> {
        match &mut self.shown {
            Shown::Running(running) => running.isolate.effects(),
            Shown::Failed(_) => Vec::new(),
        }
    }

    pub async fn resume(&mut self) -> bool {
        self.resume_since(self.clock.now()).await
    }

    pub async fn resume_since(&mut self, since: Duration) -> bool {
        let now = self.clock.now();
        let Shown::Running(running) = &mut self.shown else {
            return false;
        };
        let resumed = match running.isolate.resume().await {
            Ok(true) => Self::asked(running, now).await.map(|()| true),
            resumed => resumed,
        };
        match resumed {
            Ok(true) => {
                self.outdate(since).await;
                true
            }
            Ok(false) => false,
            Err(failure) => {
                self.fail(failure);
                true
            }
        }
    }

    async fn outdate(&mut self, since: Duration) {
        self.outdated.get_or_insert(since);
        if self.hidden || self.stopping() {
            self.view().await;
        }
    }

    #[must_use]
    pub fn outdated(&self) -> Option<Duration> {
        self.outdated
    }

    #[must_use]
    pub fn described(&self) -> u64 {
        self.described
    }

    pub async fn describe(&mut self) {
        if self.outdated.is_some() {
            self.view().await;
        }
    }

    fn pace(&mut self) {
        let stopping = self.stopping();
        let Shown::Running(running) = &mut self.shown else {
            return;
        };
        if running.isolate.chunked() && !self.hidden && !stopping {
            self.pacing = Some(mark());
            running.isolate.hold(true);
        }
    }

    fn unpaced(&mut self) {
        self.pacing = None;
        if let Shown::Running(running) = &mut self.shown {
            running.isolate.hold(false);
        }
    }

    #[must_use]
    pub fn paced(&self) -> Option<u64> {
        self.pacing
    }

    pub async fn drawn(&mut self, mark: u64) -> bool {
        if self.pacing != Some(mark) {
            return false;
        }
        self.unpaced();
        self.resume().await
    }

    pub fn fit(&mut self, size: Size) {
        self.size = size;
    }

    pub async fn reload(&mut self, launch: Launch) {
        self.launch = launch;
        self.start(true).await;
    }

    pub async fn reopen(&mut self, launch: Launch) {
        self.launch = launch;
        self.hidden = false;
        self.start(false).await;
    }

    pub async fn image_arrived(&mut self, arrival: &Arrival) {
        if arrival.run != self.run {
            return;
        }
        self.proportions.arrived(arrival);
        self.standing = false;
        self.view().await;
    }

    #[must_use]
    pub fn run(&self) -> u64 {
        self.run
    }

    pub fn measure(&mut self, cell: Dimensions) {
        if !self.proportions.measure(cell) {
            return;
        }
        self.standing = false;
        if !self.hidden {
            let before = self.frame.clone();
            self.recompose(self.clock.now());
            if self.frame != before {
                self.described = mark();
            }
        }
    }

    #[must_use]
    pub fn proportions(&self) -> &Proportions {
        &self.proportions
    }

    pub async fn shown(&mut self, shown: bool) {
        if self.hidden != shown {
            return;
        }
        self.hidden = !shown;
        self.unpaced();
        if let Shown::Running(running) = &mut self.shown
            && let Err(failure) = running.isolate.show(shown).await
        {
            self.fail(failure);
            return;
        }
        if shown {
            self.view().await;
        }
    }

    #[must_use]
    pub fn due(&self) -> Option<Duration> {
        let Shown::Running(running) = &self.shown else {
            return None;
        };
        let drawn = self.composed;
        let asked = running.asked.as_ref().map(|asked| &asked.dialog);
        let settles = asked
            .and_then(Dialog::settles)
            .into_iter()
            .chain(self.dialogs.settles())
            .min();
        let turns = (!self.hidden && self.frame.spins()).then(|| next_step(drawn));
        let mut changes: Vec<Duration> = asked
            .and_then(|dialog| dialog.due(look(drawn)))
            .into_iter()
            .chain(self.dialogs.due(drawn))
            .chain(turns)
            .collect();
        changes.sort_unstable();
        changes.dedup();
        let shown = changes.into_iter().find(|due| {
            Self::composed(running, self.size, &self.dialogs, &self.proportions, *due)
                .judged(&self.launch.plugin.grant.images)
                != self.frame
        });
        settles.into_iter().chain(shown).min()
    }

    #[must_use]
    pub fn slept(&self) -> Option<Duration> {
        match &self.shown {
            Shown::Running(running) => running.isolate.until(),
            Shown::Failed(_) => None,
        }
    }

    #[must_use]
    pub fn until(&self) -> Option<Duration> {
        let now = self.clock.now();
        self.due().map(|due| due.saturating_sub(now))
    }

    #[must_use]
    pub fn overdue(&self) -> bool {
        self.until().is_some_and(|until| until.is_zero())
    }

    pub async fn tick(&mut self) {
        let now = self.clock.now();
        let Shown::Running(running) = &mut self.shown else {
            return;
        };
        let settled = running
            .asked
            .as_mut()
            .and_then(|asked| asked.dialog.tick(now).map(|outcome| (asked.id, outcome)));
        let events = self.dialogs.tick(now);
        if settled.is_none() && events.is_empty() {
            self.recompose(now);
            return;
        }
        let outcome = Self::reacted(running, settled, events, now).await;
        self.after(outcome).await;
    }

    async fn reacted(
        running: &mut Running<E::Isolate>,
        settled: Option<(u64, Outcome)>,
        events: Vec<NodeEvent>,
        now: Duration,
    ) -> Result<(), Failure> {
        if let Some((id, outcome)) = settled {
            Self::answer(running, id, outcome).await?;
        }
        for event in events {
            running
                .isolate
                .call(Offer::Screen, "event", &[event.to_value()])
                .await?;
        }
        Self::asked(running, now).await
    }

    async fn opened(
        launch: &Launch,
        started: Result<E::Isolate, Failure>,
        shown: bool,
    ) -> Result<E::Isolate, Failure> {
        let mut isolate = started?;
        isolate.show(shown).await?;
        if !launch.args.is_empty() {
            let args = Value::from(launch.args.clone());
            isolate.call(Offer::Screen, "open", &[args]).await?;
        }
        Ok(isolate)
    }

    async fn start(&mut self, fresh: bool) {
        self.shown = Shown::Failed(failure(NOT_STARTED));
        let started = if fresh {
            self.engine.reload(&self.launch.plugin).await
        } else {
            self.engine.start(&self.launch.plugin).await
        };
        self.begin(started).await;
    }

    async fn begin(&mut self, started: Result<E::Isolate, Failure>) {
        self.dialogs = Dialogs::default();
        self.proportions.forget();
        self.standing = false;
        self.run = mark();
        self.pacing = None;
        match Self::opened(&self.launch, started, !self.hidden).await {
            Ok(isolate) => {
                let mut running = Box::new(Running {
                    isolate,
                    root: Node::col(Vec::new()),
                    still: true,
                    focused: None,
                    asked: None,
                    hovered: None,
                    screen: Screen::next(),
                });
                let outcome = Self::asked(&mut running, self.clock.now()).await;
                self.shown = Shown::Running(running);
                self.after(outcome).await;
            }
            Err(failure) => self.fail(failure),
        }
    }

    async fn answer(
        running: &mut Running<E::Isolate>,
        id: u64,
        outcome: Outcome,
    ) -> Result<(), Failure> {
        running.asked = None;
        let settlement = match outcome {
            Outcome::Submit(result) => Settlement::Fulfil(Some(result)),
            Outcome::Cancel => Settlement::Fulfil(None),
        };
        running.isolate.settle(id, settlement).await
    }

    async fn answered(
        running: &mut Running<E::Isolate>,
        id: u64,
        outcome: Outcome,
        now: Duration,
    ) -> Result<(), Failure> {
        Self::answer(running, id, outcome).await?;
        Self::asked(running, now).await
    }

    async fn replied(
        running: &mut Running<E::Isolate>,
        replied: Result<Reply, Failure>,
        now: Duration,
    ) -> Result<(), Failure> {
        replied?;
        Self::asked(running, now).await
    }

    async fn offer(&mut self, act: Act, passed: Option<(&str, Value)>) {
        let now = self.clock.now();
        let Shown::Running(running) = &mut self.shown else {
            return;
        };
        if let Some(asked) = &mut running.asked {
            if let Some(outcome) = asked.dialog.act(&act, now) {
                let id = asked.id;
                let answered = Self::answered(running, id, outcome, now).await;
                self.after(answered).await;
            } else {
                self.recompose(now);
            }
            return;
        }
        let answer = running
            .focused
            .as_ref()
            .map_or(Answer::Passed, |node| self.dialogs.offer(node, &act, now));
        let outcome = match answer {
            Answer::Consumed => {
                self.recompose(now);
                return;
            }
            Answer::Passed => {
                let Some((member, argument)) = passed else {
                    return;
                };
                running
                    .isolate
                    .call(Offer::Screen, member, &[argument])
                    .await
            }
            Answer::Settled(event) => {
                running
                    .isolate
                    .call(Offer::Screen, "event", &[event.to_value()])
                    .await
            }
        };
        let outcome = Self::replied(running, outcome, now).await;
        self.after(outcome).await;
    }

    async fn after(&mut self, outcome: Result<(), Failure>) {
        match outcome {
            Ok(()) => self.view().await,
            Err(failure) => self.fail(failure),
        }
    }

    async fn asked(running: &mut Running<E::Isolate>, now: Duration) -> Result<(), Failure> {
        for _ in 0..REFUSALS {
            let requests = running.isolate.requests().await?;
            if requests.is_empty() {
                return Ok(());
            }
            for request in requests {
                match opened(running.asked.is_some(), &request, now) {
                    Ok(dialog) => {
                        running.asked = Some(Asked {
                            id: request.id,
                            dialog,
                        });
                    }
                    Err(reason) => {
                        let refusal = format!("tx.{} was refused: {reason}", request.member);
                        running
                            .isolate
                            .settle(request.id, Settlement::Reject(refusal))
                            .await?;
                    }
                }
            }
        }
        Err(failure(format!(
            "the plugin asked for a dialog again each time it was refused, {REFUSALS} times"
        )))
    }

    async fn view(&mut self) {
        self.outdated = None;
        self.redescribe().await;
        self.pace();
    }

    async fn redescribe(&mut self) {
        if self.hidden || self.stopping() {
            return;
        }
        let now = self.clock.now();
        let running = match &mut self.shown {
            Shown::Running(running) => running,
            Shown::Failed(failure) => {
                let marketplace = &self.launch.plugin.marketplace;
                let shown = diagnostic(&self.launch.name, failure, marketplace, self.size);
                self.described = mark();
                self.draw(layout(&shown, self.size, &Theme::DEFAULT));
                return;
            }
        };
        let dialogs = &mut self.dialogs;
        let described = running
            .isolate
            .call(Offer::Screen, "view", &[self.size.to_value()])
            .await
            .and_then(|reply| match reply {
                Reply::Value(value) => validate(&value, &KINDS)
                    .and_then(|description| {
                        dialogs
                            .describe(&interactive(&description.root), now)
                            .map(|()| Some(description))
                    })
                    .map_err(|invalid| failure(invalid.to_string())),
                Reply::Unchanged => Ok(None),
                Reply::Waiting => Err(failure(
                    "the screen's view returned a promise that has not settled, not a description",
                )),
            });
        match described {
            Ok(Some(Description { root, focused })) => {
                running.still = still(&root);
                running.root = root;
                running.focused = focused;
            }
            Ok(None) if self.standing && running.asked.is_none() => return,
            Ok(None) => {}
            Err(failure) => {
                self.described = mark();
                self.fail(failure);
                return;
            }
        }
        self.described = mark();
        self.recompose(now);
    }

    fn draw(&mut self, frame: Frame) {
        self.frame = frame;
        self.framed = mark();
    }

    fn recompose(&mut self, now: Duration) {
        if let Shown::Running(running) = &self.shown {
            let frame = Self::composed(running, self.size, &self.dialogs, &self.proportions, now)
                .judged(&self.launch.plugin.grant.images);
            self.standing = running.still && running.asked.is_none();
            self.draw(frame);
            self.composed = now;
            let shown = self
                .frame
                .images()
                .iter()
                .map(|placement| &placement.source);
            self.proportions.shown(shown);
        }
    }

    fn composed(
        running: &Running<E::Isolate>,
        size: Size,
        dialogs: &Dialogs,
        proportions: &Proportions,
        now: Duration,
    ) -> Frame {
        let space = Space {
            width: u32::from(size.columns),
            height: u32::from(size.rows),
        };
        let cover: Option<Drawing> = running
            .asked
            .as_ref()
            .map(|asked| asked.dialog.draw(space, look(now)));
        compose(
            &running.root,
            size,
            &Theme::DEFAULT,
            &dialogs.at(now),
            proportions,
            cover.as_ref(),
        )
    }

    fn fail(&mut self, failure: Failure) {
        self.shown.fail(&failure);
        let stopping = self.stopping();
        let marketplace = &self.launch.plugin.marketplace;
        let shown = diagnostic(&self.launch.name, &failure, marketplace, self.size);
        self.shown = Shown::Failed(failure);
        self.pacing = None;
        self.outdated = None;
        if !stopping {
            self.described = mark();
            self.draw(layout(&shown, self.size, &Theme::DEFAULT));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{MARKETPLACE, redact, wrapped};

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
