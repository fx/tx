use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    task::Waker,
    time::Duration,
};

use crate::{Cause, Failure, Identity, Plugin, sleep::Clock};

pub const STOP_BOUND: Duration = Duration::from_secs(2);
const STOPPED: &str = "tx stopped the plugin";

pub type Listener = Arc<dyn Fn(Duration) + Send + Sync>;
type Heard = Weak<dyn Fn(Duration) + Send + Sync>;

pub type Report = Box<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halted {
    Waiting(Option<Duration>),
    Quit,
    Reload(Identity),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Quit,
    Reload,
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub serial: u64,
    pub kind: Kind,
    pub about: Option<Identity>,
    pub at: Duration,
}

struct Current {
    request: Request,
    plugins: Option<BTreeSet<Identity>>,
    ended: bool,
}

impl Current {
    fn ends(&self, identity: &Identity) -> bool {
        self.plugins
            .as_ref()
            .is_none_or(|plugins| plugins.contains(identity))
    }
}

#[derive(Default)]
struct State {
    current: Option<Current>,
    cut: BTreeSet<Identity>,
    serial: u64,
    finished: u64,
    status: Option<u8>,
}

pub struct Stopping {
    clock: Arc<dyn Clock + Send + Sync>,
    report: Report,
    state: Mutex<State>,
    listeners: Mutex<Vec<Heard>>,
    wakers: Mutex<Vec<Waker>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn used(plugin: &Plugin) -> BTreeSet<Identity> {
    let mut plugins = BTreeSet::new();
    let mut reached = vec![plugin];
    while let Some(next) = reached.pop() {
        if plugins.insert(next.identity.clone()) {
            reached.extend(next.uses.values().map(Arc::as_ref));
        }
    }
    plugins
}

#[must_use]
pub fn failed_while_stopping(plugin: &str, failure: &Failure) -> String {
    format!("tx: {plugin} failed while stopping: {failure}")
}

#[must_use]
pub fn unfinished(plugin: &str) -> String {
    format!("tx: {plugin} did not finish stopping")
}

#[must_use]
pub fn unnotified(plugin: &str) -> String {
    format!("tx: {plugin} was stopped before it was notified")
}

#[must_use]
pub fn refused_while_stopping(member: &str) -> String {
    format!("{member} is refused: tx is stopping the plugin")
}

#[must_use]
pub fn unstarted(provider: &str) -> String {
    format!("tx.use is refused: tx is stopping, so the provider {provider} is not started")
}

#[derive(Clone)]
pub(crate) struct Stop {
    pub(crate) stopping: Arc<Stopping>,
    pub(crate) identity: Identity,
}

impl Stop {
    pub(crate) fn ends(&self) -> bool {
        self.stopping.ends(&self.identity)
    }

    pub(crate) fn cut(&self) -> bool {
        self.stopping.cut(&self.identity)
    }
}

pub(crate) fn stopped() -> Failure {
    Failure::new(Cause::Stopped, STOPPED)
}

impl Stopping {
    #[must_use]
    pub fn new(clock: Arc<dyn Clock + Send + Sync>, report: Report) -> Self {
        Self {
            clock,
            report,
            state: Mutex::default(),
            listeners: Mutex::default(),
            wakers: Mutex::default(),
        }
    }

    #[must_use]
    pub fn now(&self) -> Duration {
        self.clock.now()
    }

    pub fn listen(&self, listener: &Listener) {
        let mut listeners = locked(&self.listeners);
        listeners.retain(|kept| kept.strong_count() > 0);
        listeners.push(Arc::downgrade(listener));
    }

    pub fn wake_on(&self, waker: &Waker) {
        let mut wakers = locked(&self.wakers);
        wakers.retain(|kept| !kept.will_wake(waker));
        wakers.push(waker.clone());
    }

    fn told(&self, at: Duration) {
        let listeners: Vec<Listener> = locked(&self.listeners)
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for listener in listeners {
            listener(at);
        }
        for waker in std::mem::take(&mut *locked(&self.wakers)) {
            waker.wake();
        }
    }

    fn begin(
        state: &mut State,
        kind: Kind,
        about: Option<Identity>,
        plugins: Option<BTreeSet<Identity>>,
        at: Duration,
    ) {
        state.serial += 1;
        state.current = Some(Current {
            request: Request {
                serial: state.serial,
                kind,
                about,
                at,
            },
            plugins,
            ended: false,
        });
    }

    fn overtaken(state: &mut State, at: Duration) {
        let ended = state
            .current
            .as_mut()
            .and_then(|current| current.plugins.take());
        state.cut.extend(ended.into_iter().flatten());
        Self::begin(state, Kind::Quit, None, None, at);
    }

    pub fn quit(&self, status: Option<u8>) -> Duration {
        let at = self.now();
        {
            let mut state = locked(&self.state);
            state.status = state.status.or(status);
            match state.current.as_mut() {
                None => Self::begin(&mut state, Kind::Quit, None, None, at),
                Some(current) if current.request.kind != Kind::Reload => current.ended = true,
                Some(_) => Self::overtaken(&mut state, at),
            }
        }
        self.told(at);
        at
    }

    pub fn reload(&self, plugin: &Plugin) -> bool {
        let at = self.now();
        {
            let mut state = locked(&self.state);
            match state.current.as_mut() {
                None => {
                    let plugins = used(plugin);
                    Self::begin(
                        &mut state,
                        Kind::Reload,
                        Some(plugin.identity.clone()),
                        Some(plugins),
                        at,
                    );
                }
                Some(current) if current.request.kind == Kind::Reload => current.ended = true,
                Some(_) => return false,
            }
        }
        self.told(at);
        true
    }

    pub fn command(&self, about: &Identity) {
        let at = self.now();
        {
            let mut state = locked(&self.state);
            if state.current.is_some() {
                return;
            }
            Self::begin(&mut state, Kind::Command, Some(about.clone()), None, at);
        }
        self.told(at);
    }

    #[must_use]
    pub fn current(&self) -> Option<Request> {
        locked(&self.state)
            .current
            .as_ref()
            .map(|current| current.request.clone())
    }

    #[must_use]
    pub fn asked(&self) -> bool {
        locked(&self.state).current.is_some()
    }

    #[must_use]
    pub fn begun(&self) -> u64 {
        locked(&self.state).serial
    }

    #[must_use]
    pub fn finished(&self) -> u64 {
        locked(&self.state).finished
    }

    #[must_use]
    pub fn ends(&self, identity: &Identity) -> bool {
        let state = locked(&self.state);
        state.cut.contains(identity)
            || state
                .current
                .as_ref()
                .is_some_and(|current| current.ends(identity))
    }

    fn passed(&self, current: &Current) -> bool {
        current.ended || self.now() >= current.request.at.saturating_add(STOP_BOUND)
    }

    #[must_use]
    pub fn cut(&self, identity: &Identity) -> bool {
        let state = locked(&self.state);
        state.cut.contains(identity)
            || state
                .current
                .as_ref()
                .is_some_and(|current| current.ends(identity) && self.passed(current))
    }

    #[must_use]
    pub fn over(&self) -> bool {
        locked(&self.state)
            .current
            .as_ref()
            .is_none_or(|current| self.passed(current))
    }

    #[must_use]
    pub fn remaining(&self, identity: Option<&Identity>) -> Option<Duration> {
        let state = locked(&self.state);
        let current = state.current.as_ref()?;
        if current.ended || identity.is_some_and(|identity| !current.ends(identity)) {
            return None;
        }
        Some(
            current
                .request
                .at
                .saturating_add(STOP_BOUND)
                .saturating_sub(self.now()),
        )
    }

    #[must_use]
    pub fn cut_short(&self) -> BTreeSet<Identity> {
        locked(&self.state).cut.clone()
    }

    pub fn discard(&self) {
        let at = self.now();
        {
            let mut state = locked(&self.state);
            match state.current.as_mut() {
                None => Self::begin(&mut state, Kind::Quit, None, None, at),
                Some(current) if current.request.kind == Kind::Reload => {
                    Self::overtaken(&mut state, at);
                }
                Some(_) => {}
            }
        }
        self.told(at);
    }

    pub(crate) fn ended_by(&self, serial: u64, identity: &Identity) -> bool {
        let state = locked(&self.state);
        state.cut.contains(identity)
            || state
                .current
                .as_ref()
                .is_some_and(|current| current.request.serial == serial && current.ends(identity))
    }

    pub fn end(&self, serial: u64) {
        let mut state = locked(&self.state);
        let current = state.current.as_mut();
        if let Some(current) = current.filter(|current| current.request.serial == serial) {
            current.ended = true;
        }
    }

    pub fn finish(&self, serial: u64) -> bool {
        let mut state = locked(&self.state);
        if state
            .current
            .as_ref()
            .is_some_and(|current| current.request.serial != serial)
        {
            return false;
        }
        state.current = None;
        state.finished = state.serial;
        state.cut.clear();
        true
    }

    #[must_use]
    pub fn status(&self) -> Option<u8> {
        locked(&self.state).status
    }

    pub fn report(&self, line: &str) {
        (self.report)(line);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::{
            Arc, Mutex,
            atomic::{AtomicU64, AtomicUsize, Ordering},
        },
        task::{Wake, Waker},
        time::Duration,
    };

    use super::{
        Kind, Listener, STOP_BOUND, Stopping, failed_while_stopping, refused_while_stopping,
        stopped, unfinished, unnotified, unstarted,
    };
    use crate::{Cause, Failure, Identity, Plugin, sleep::Clock};

    struct Set(AtomicU64);

    impl Clock for Set {
        fn now(&self) -> Duration {
            Duration::from_millis(self.0.load(Ordering::SeqCst))
        }
    }

    struct Counted(AtomicUsize);

    impl Wake for Counted {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn identity(name: &str) -> Identity {
        Identity {
            marketplace: String::from("tools"),
            plugin: name.to_owned(),
        }
    }

    fn plugin(name: &str, uses: &[Plugin]) -> Plugin {
        Plugin {
            identity: identity(name),
            uses: uses
                .iter()
                .map(|used| (used.identity.plugin.clone(), Arc::new(used.clone())))
                .collect::<BTreeMap<_, _>>(),
            ..Plugin::default()
        }
    }

    fn stopping() -> (Arc<Set>, Stopping, Arc<Mutex<Vec<String>>>) {
        let clock = Arc::new(Set(AtomicU64::new(1000)));
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        let stopping = Stopping::new(
            Arc::clone(&clock) as Arc<dyn Clock + Send + Sync>,
            Box::new(move |line: &str| kept.lock().expect("lines").push(line.to_owned())),
        );
        (clock, stopping, lines)
    }

    #[test]
    fn a_quit_ends_every_plugin_at_the_bound_or_when_asked_again() {
        let (clock, stopping, _) = stopping();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&heard);
        let listener: Listener = Arc::new(move |at| kept.lock().expect("heard").push(at));
        stopping.listen(&listener);
        let counted = Arc::new(Counted(AtomicUsize::new(0)));
        let waker = Waker::from(Arc::clone(&counted));
        stopping.wake_on(&waker);
        stopping.wake_on(&waker);
        assert!(!stopping.asked());
        assert!(stopping.over());
        assert_eq!(stopping.remaining(None), None);
        assert_eq!(stopping.quit(Some(130)), Duration::from_secs(1));
        assert_eq!(counted.0.load(Ordering::SeqCst), 1);
        let request = stopping.current().expect("a stop");
        assert_eq!(request.kind, Kind::Quit);
        assert_eq!(request.about, None);
        assert!(stopping.ends(&identity("a")));
        assert!(!stopping.cut(&identity("a")));
        assert_eq!(stopping.remaining(Some(&identity("a"))), Some(STOP_BOUND));
        clock.0.store(3000, Ordering::SeqCst);
        assert!(stopping.cut(&identity("a")));
        assert!(stopping.over());
        clock.0.store(1500, Ordering::SeqCst);
        assert!(!stopping.over());
        stopping.quit(None);
        assert!(stopping.over());
        assert_eq!(stopping.remaining(None), None);
        assert_eq!(stopping.status(), Some(130));
        stopping.command(&identity("a"));
        assert_eq!(stopping.current().map(|request| request.serial), Some(1));
        stopping.finish(stopping.begun());
        assert!(!stopping.asked());
        assert_eq!(stopping.status(), Some(130));
        assert_eq!(heard.lock().expect("heard").len(), 2);
        drop(listener);
        stopping.quit(None);
        assert_eq!(heard.lock().expect("heard").len(), 2);
    }

    #[test]
    fn discarding_the_page_is_a_quit_that_takes_over_a_reload_and_tells_the_listeners() {
        let (_, stopping, _) = stopping();
        let heard = Arc::new(AtomicUsize::new(0));
        let kept = Arc::clone(&heard);
        let listener: Listener = Arc::new(move |_| {
            kept.fetch_add(1, Ordering::SeqCst);
        });
        stopping.listen(&listener);
        stopping.discard();
        let request = stopping.current().expect("the discard is a stop");
        assert_eq!((request.kind, request.serial), (Kind::Quit, 1));
        assert!(stopping.ends(&identity("c")));
        assert!(!stopping.over());
        assert_eq!(heard.load(Ordering::SeqCst), 1);
        stopping.finish(stopping.begun());
        let used = plugin("b", &[]);
        assert!(stopping.reload(&plugin("a", &[used])));
        stopping.discard();
        let request = stopping.current().expect("the discard takes over");
        assert_eq!((request.kind, request.serial), (Kind::Quit, 3));
        assert!(!stopping.over());
        assert!(stopping.cut(&identity("b")));
        assert!(!stopping.cut(&identity("c")));
        assert!(stopping.ends(&identity("c")));
        assert!(!stopping.reload(&plugin("a", &[])));
        assert_eq!(
            stopping.cut_short().into_iter().collect::<Vec<_>>(),
            [identity("a"), identity("b")]
        );
        assert_eq!(heard.load(Ordering::SeqCst), 3);
        stopping.finish(stopping.begun());
        assert_eq!(stopping.cut_short().len(), 0);
        stopping.command(&identity("c"));
        stopping.discard();
        let request = stopping.current().expect("the command's stop goes on");
        assert_eq!((request.kind, request.serial), (Kind::Command, 4));
        assert!(!stopping.over());
    }

    #[test]
    fn a_reload_ends_the_plugin_and_what_it_uses_and_a_quit_during_it_cuts_them() {
        let (_, stopping, _) = stopping();
        let bottom = plugin("d", &[]);
        let middle = plugin("b", std::slice::from_ref(&bottom));
        let top = plugin("a", &[middle, bottom]);
        assert!(stopping.reload(&top));
        let request = stopping.current().expect("a stop");
        assert_eq!(request.kind, Kind::Reload);
        assert_eq!(request.about, Some(identity("a")));
        for name in ["a", "b", "d"] {
            assert!(stopping.ends(&identity(name)), "{name}");
        }
        assert!(!stopping.ends(&identity("c")));
        assert_eq!(stopping.remaining(Some(&identity("c"))), None);
        assert!(stopping.reload(&top));
        assert!(stopping.over());
        assert!(stopping.cut(&identity("b")));
        assert!(!stopping.cut(&identity("c")));
        stopping.quit(None);
        let request = stopping.current().expect("a quit");
        assert_eq!((request.kind, request.serial), (Kind::Quit, 2));
        assert!(stopping.cut(&identity("b")));
        assert!(!stopping.cut(&identity("c")));
        assert!(stopping.ends(&identity("c")));
        assert_eq!(stopping.cut_short().len(), 3);
        assert!(!stopping.reload(&top));
        stopping.end(stopping.begun());
        assert!(stopping.cut(&identity("c")));
        stopping.finish(stopping.begun());
        assert!(stopping.cut_short().is_empty());
        stopping.end(stopping.begun());
        assert_eq!(stopping.status(), None);
    }

    #[test]
    fn a_stop_is_counted_as_it_begins_and_again_once_it_finishes() {
        let (_, stopping, _) = stopping();
        let counted = || (stopping.begun(), stopping.finished());
        assert_eq!(counted(), (0, 0));
        stopping.finish(stopping.begun());
        assert_eq!(counted(), (0, 0));
        assert!(stopping.reload(&plugin("a", &[])));
        assert_eq!(counted(), (1, 0));
        assert!(stopping.reload(&plugin("a", &[])));
        stopping.end(stopping.begun());
        assert_eq!(counted(), (1, 0));
        stopping.finish(stopping.begun());
        assert_eq!(counted(), (1, 1));
        assert!(stopping.reload(&plugin("a", &[])));
        stopping.quit(None);
        assert_eq!(counted(), (3, 1));
        stopping.finish(stopping.begun());
        assert_eq!(counted(), (3, 3));
        assert!(stopping.reload(&plugin("a", &[])));
        stopping.discard();
        assert_eq!(counted(), (5, 3));
        stopping.finish(stopping.begun());
        stopping.finish(stopping.begun());
        assert_eq!(counted(), (5, 5));
    }

    #[test]
    fn a_reload_that_ends_and_finishes_leaves_the_quit_that_took_it_over_as_it_was() {
        let (_, stopping, _) = stopping();
        assert!(stopping.reload(&plugin("a", &[])));
        let reload = stopping.begun();
        assert!(stopping.ended_by(reload, &identity("a")));
        assert!(!stopping.ended_by(reload, &identity("c")));
        stopping.quit(None);
        let quit = stopping.current().expect("the quit takes over");
        stopping.end(reload);
        assert!(!stopping.over());
        assert_eq!(stopping.remaining(None), Some(STOP_BOUND));
        assert!(stopping.ended_by(reload, &identity("a")));
        assert!(!stopping.ended_by(reload, &identity("c")));
        assert!(!stopping.finish(reload));
        assert_eq!(stopping.current(), Some(quit.clone()));
        assert_eq!(stopping.cut_short().len(), 1);
        assert_eq!(stopping.finished(), 0);
        assert!(stopping.ended_by(quit.serial, &identity("c")));
        stopping.end(quit.serial);
        assert!(stopping.over());
        assert!(stopping.finish(quit.serial));
        assert!(!stopping.asked());
        assert_eq!(stopping.finished(), quit.serial);
    }

    #[test]
    fn the_first_signal_sets_the_status_whichever_stop_it_ends() {
        let (_, quitting, _) = stopping();
        quitting.quit(None);
        quitting.quit(Some(130));
        quitting.quit(Some(143));
        assert_eq!(quitting.status(), Some(130));
        let (_, commanding, _) = stopping();
        commanding.command(&identity("a"));
        commanding.quit(Some(143));
        assert!(commanding.over());
        assert_eq!(commanding.status(), Some(143));
        let (_, reloading, _) = stopping();
        assert!(reloading.reload(&plugin("a", &[])));
        reloading.quit(Some(130));
        reloading.quit(Some(143));
        assert_eq!(reloading.status(), Some(130));
    }

    #[test]
    fn a_command_stop_is_about_its_plugin() {
        let (_, stopping, lines) = stopping();
        stopping.command(&identity("a"));
        let request = stopping.current().expect("a stop");
        assert_eq!(request.kind, Kind::Command);
        assert_eq!(request.about, Some(identity("a")));
        stopping.report("one");
        assert_eq!(*lines.lock().expect("lines"), ["one"]);
    }

    #[test]
    fn the_lines_and_refusals_name_what_happened() {
        let failure = Failure::new(Cause::Exception, "disk full");
        assert_eq!(
            failed_while_stopping("notes", &failure),
            "tx: notes failed while stopping: disk full"
        );
        assert_eq!(unfinished("notes"), "tx: notes did not finish stopping");
        assert_eq!(
            unnotified("notes"),
            "tx: notes was stopped before it was notified"
        );
        assert_eq!(
            refused_while_stopping("tx.input"),
            "tx.input is refused: tx is stopping the plugin"
        );
        assert_eq!(
            unstarted("vault"),
            "tx.use is refused: tx is stopping, so the provider vault is not started"
        );
        assert_eq!(stopped().cause, Cause::Stopped);
    }
}
