use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    mem,
    rc::Rc,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::Duration,
};

use serde_json::{Value, json};

use crate::{
    Cause, Engine, Failure, Halted, HostRequest, Identity, Isolate, Kind, Offer, Offered, Plugin,
    Reply, Request, Settlement, Stopping,
    capability::{Effect, undeclared, unentered},
    stop::{
        failed_while_stopping, refused_while_stopping, stopped, unfinished, unnotified, unstarted,
    },
};

pub const CALL_BOUND: usize = 1024 * 1024;
const ROUNDS: usize = 1024;
const STALE: &str =
    "the plugin was started afresh for a plugin that uses it; reload to show it again";
const DIALOGS: [&str; 3] = ["select", "input", "grid.select"];

#[derive(Default)]
pub struct Signal {
    raised: Mutex<bool>,
    changed: Condvar,
}

impl Signal {
    pub fn raise(&self) {
        let mut raised = self.raised.lock().unwrap_or_else(PoisonError::into_inner);
        *raised = true;
        self.changed.notify_all();
    }

    pub fn wait(&self) {
        self.wait_for(None);
    }

    pub fn wait_for(&self, timeout: Option<Duration>) {
        let raised = self.raised.lock().unwrap_or_else(PoisonError::into_inner);
        let mut raised = match timeout {
            None => self
                .changed
                .wait_while(raised, |raised| !*raised)
                .unwrap_or_else(PoisonError::into_inner),
            Some(timeout) => {
                self.changed
                    .wait_timeout_while(raised, timeout, |raised| !*raised)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
        };
        *raised = false;
    }
}

type Caller = (Identity, u64);

struct Waiter {
    caller: Caller,
    request: u64,
    label: String,
}

struct Call {
    caller: Caller,
    request: u64,
    provider: Arc<Plugin>,
    function: String,
    args: Value,
}

struct Entry<I> {
    generation: u64,
    isolate: Option<I>,
    failure: Option<Failure>,
    waiting: BTreeMap<u64, Waiter>,
    next: u64,
    stashed: Vec<HostRequest>,
    plugin: Arc<Plugin>,
    dirty: bool,
    touched: bool,
    offered: Offered,
    notice: Notice,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Unnotified,
    Pending,
    Settled,
    Missed,
}

#[derive(Default)]
struct Halting {
    serial: u64,
    reload: Option<Identity>,
    queue: VecDeque<Caller>,
}

struct Pool<E: Engine> {
    engine: E,
    entries: BTreeMap<Identity, Entry<E::Isolate>>,
    generations: u64,
    calls: VecDeque<Call>,
    outbox: VecDeque<(Caller, u64, Settlement)>,
    latest: BTreeMap<Identity, Arc<Plugin>>,
    wake: Option<Rc<dyn Fn()>>,
    signal: Option<Arc<Signal>>,
    stopping: Option<Arc<Stopping>>,
    halting: Halting,
}

type Shared<E> = Rc<RefCell<Pool<E>>>;

enum Claim<I> {
    Ready(I),
    Taken,
    Gone,
}

fn stale() -> Failure {
    Failure::new(Cause::Exception, STALE)
}

fn failed(name: &str, failure: &Failure) -> String {
    format!("the provider {name} failed: {}", failure.message)
}

fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn oversized(what: &str, label: &str) -> String {
    format!("the {what} {label} exceeds the bound of {CALL_BOUND} bytes")
}

fn bounded(value: &Value) -> bool {
    value.to_string().len() <= CALL_BOUND
}

impl<E: Engine> Pool<E> {
    fn entry(&mut self, caller: &Caller) -> Option<&mut Entry<E::Isolate>> {
        self.entries
            .get_mut(&caller.0)
            .filter(|entry| entry.generation == caller.1)
    }

    fn claim(&mut self, caller: &Caller) -> Claim<E::Isolate> {
        match self.entry(caller) {
            Some(entry) if entry.failure.is_none() => {
                entry.isolate.take().map_or(Claim::Taken, Claim::Ready)
            }
            _ => Claim::Gone,
        }
    }

    fn usable(&mut self, caller: &Caller) -> Result<&mut Entry<E::Isolate>, Failure> {
        let entry = self.entry(caller).ok_or_else(stale)?;
        entry.failure.clone().map_or(Ok(entry), Err)
    }

    fn take(&mut self, caller: &Caller) -> Result<E::Isolate, Failure> {
        self.usable(caller)?.isolate.take().ok_or_else(stale)
    }

    fn live_isolates(&mut self, dirty: bool) -> Vec<(Caller, E::Isolate)> {
        self.entries
            .iter_mut()
            .filter(|(_, entry)| entry.failure.is_none() && (entry.dirty || !dirty))
            .filter_map(|(identity, entry)| {
                let isolate = entry.isolate.take()?;
                entry.dirty &= !dirty;
                Some(((identity.clone(), entry.generation), isolate))
            })
            .collect()
    }

    fn restore<T>(
        &mut self,
        caller: &Caller,
        isolate: E::Isolate,
        outcome: Result<T, Failure>,
    ) -> Result<T, Failure> {
        match outcome {
            Ok(value) => {
                if let Some(entry) = self.entry(caller) {
                    entry.isolate = Some(isolate);
                }
                Ok(value)
            }
            Err(failure) => {
                self.fail(caller, &failure);
                Err(failure)
            }
        }
    }

    fn halted(&self) -> bool {
        self.stopping
            .as_ref()
            .is_some_and(|stopping| stopping.asked())
    }

    fn ending(&self, identity: &Identity) -> bool {
        self.stopping
            .as_ref()
            .is_some_and(|stopping| stopping.ends(identity))
    }

    fn starting_failed(&self, plugin: &Plugin, failure: &Failure) {
        let identity = &plugin.identity;
        let reported = self
            .stopping
            .as_ref()
            .filter(|stopping| failure.cause != Cause::Stopped && stopping.ends(identity));
        if let Some(stopping) = reported {
            stopping.report(&failed_while_stopping(&identity.plugin, failure));
        }
    }

    fn fail(&mut self, caller: &Caller, failure: &Failure) {
        let live = self
            .entry(caller)
            .is_some_and(|entry| entry.failure.is_none());
        let reported = self
            .stopping
            .as_ref()
            .filter(|stopping| live && failure.cause != Cause::Stopped && stopping.ends(&caller.0));
        if let Some(stopping) = reported {
            stopping.report(&failed_while_stopping(&caller.0.plugin, failure));
        }
        self.discard(caller, failure);
    }

    fn discard(&mut self, caller: &Caller, failure: &Failure) {
        let Some(entry) = self.entry(caller) else {
            return;
        };
        entry.failure = Some(failure.clone());
        entry.isolate = None;
        entry.stashed.clear();
        let waiting = mem::take(&mut entry.waiting);
        self.calls.retain(|call| call.caller != *caller);
        let reason = failed(&caller.0.plugin, failure);
        for waiter in waiting.into_values() {
            self.outbox.push_back((
                waiter.caller,
                waiter.request,
                Settlement::Reject(reason.clone()),
            ));
        }
    }

    fn pending(&mut self) -> Option<Call> {
        let entries = &self.entries;
        self.calls.retain(|call| {
            entries
                .get(&call.caller.0)
                .is_some_and(|entry| entry.generation == call.caller.1 && entry.failure.is_none())
        });
        self.calls.pop_front()
    }

    fn absorb(
        &mut self,
        caller: &Caller,
        isolate: E::Isolate,
        outcome: Result<Option<Vec<HostRequest>>, Failure>,
        touched: bool,
    ) {
        let Ok(Some(requests)) = self.restore(caller, isolate, outcome) else {
            return;
        };
        self.mark(caller, false, touched);
        for request in requests {
            self.sort(caller, request);
        }
    }

    fn definition(&self, provider: &Arc<Plugin>) -> Arc<Plugin> {
        Arc::clone(self.latest.get(&provider.identity).unwrap_or(provider))
    }

    fn learn(&mut self, plugin: &Plugin) {
        let mut seen = BTreeSet::new();
        let mut read = vec![Arc::new(plugin.clone())];
        while let Some(plugin) = read.pop() {
            if !seen.insert(plugin.identity.clone()) {
                continue;
            }
            read.extend(plugin.uses.values().cloned());
            let loaded = self
                .entries
                .get(&plugin.identity)
                .zip(self.latest.get(&plugin.identity))
                .is_some_and(|(entry, kept)| Arc::ptr_eq(&entry.plugin, kept));
            if !loaded {
                self.latest.insert(plugin.identity.clone(), plugin);
            }
        }
    }

    fn judged(&self, plugin: &Plugin) -> Plugin {
        let uses = plugin
            .uses
            .iter()
            .map(|(name, provider)| (name.clone(), self.definition(provider)))
            .collect();
        Plugin {
            uses,
            ..plugin.clone()
        }
    }

    fn mark(&mut self, caller: &Caller, dirty: bool, touched: bool) {
        if let Some(entry) = self.entry(caller) {
            entry.dirty |= dirty;
            entry.touched |= touched;
        }
    }

    fn insert(&mut self, plugin: &Plugin, isolate: E::Isolate) -> Caller {
        let offered = isolate.offered();
        self.generations += 1;
        let identity = plugin.identity.clone();
        let caller = (identity.clone(), self.generations);
        let plugin = Arc::new(plugin.clone());
        self.latest.insert(identity.clone(), Arc::clone(&plugin));
        if self.entries.contains_key(&identity) {
            self.fail(
                &(identity.clone(), self.entries[&identity].generation),
                &Failure::new(Cause::Exception, "it was started afresh"),
            );
        }
        self.entries.insert(
            identity,
            Entry {
                generation: self.generations,
                isolate: Some(isolate),
                failure: None,
                waiting: BTreeMap::new(),
                next: 1,
                stashed: Vec::new(),
                plugin,
                dirty: true,
                touched: false,
                offered,
                notice: Notice::Unnotified,
            },
        );
        caller
    }

    fn live(&self, identity: &Identity) -> Option<Caller> {
        self.entries
            .get(identity)
            .filter(|entry| entry.failure.is_none())
            .map(|entry| (identity.clone(), entry.generation))
    }

    fn sort(&mut self, caller: &Caller, request: HostRequest) {
        match request.member.as_str() {
            "call" => self.called(caller, &request),
            "answer" => self.answered(caller, &request.argument),
            "stopped" => {
                self.noted(caller, Notice::Settled);
            }
            member if DIALOGS.contains(&member) && self.ending(&caller.0) => {
                self.outbox.push_back((
                    caller.clone(),
                    request.id,
                    Settlement::Reject(refused_while_stopping(&format!("tx.{member}"))),
                ));
            }
            _ => {
                self.stash(caller, request);
            }
        }
    }

    fn stash(&mut self, caller: &Caller, request: HostRequest) -> Option<()> {
        self.entry(caller)?.stashed.push(request);
        Some(())
    }

    fn called(&mut self, caller: &Caller, request: &HostRequest) {
        let provider = text(&request.argument["provider"]);
        let function = text(&request.argument["function"]);
        let args = request.argument["args"].clone();
        let used = self
            .entry(caller)
            .and_then(|entry| entry.plugin.uses.get(&provider).cloned());
        let refusal = match &used {
            None => Some(undeclared(&provider)),
            Some(used) if self.definition(used).entry.is_none() => Some(unentered(&provider)),
            Some(_) if args.is_null() => {
                self.outbox
                    .push_back((caller.clone(), request.id, Settlement::Fulfil(None)));
                return;
            }
            Some(_) if !bounded(&args) => {
                Some(oversized("call to", &format!("{provider}.{function}")))
            }
            Some(_) => None,
        };
        match (used, refusal) {
            (Some(provider), None) => self.calls.push_back(Call {
                caller: caller.clone(),
                request: request.id,
                provider,
                function,
                args,
            }),
            (_, refusal) => self.outbox.push_back((
                caller.clone(),
                request.id,
                Settlement::Reject(refusal.unwrap_or_default()),
            )),
        }
    }

    fn answered(&mut self, provider: &Caller, answer: &Value) {
        let Some(waiter) = answer["call"].as_u64().and_then(|call| {
            self.entry(provider)
                .and_then(|entry| entry.waiting.remove(&call))
        }) else {
            return;
        };
        let settlement = match (answer["ok"].as_bool(), answer.get("value")) {
            (Some(true), Some(value)) if !bounded(value) => {
                Settlement::Reject(oversized("result of", &waiter.label))
            }
            (Some(true), value) => Settlement::Fulfil(value.cloned()),
            (_, value) => Settlement::Reject(value.map_or_else(String::new, text)),
        };
        self.outbox
            .push_back((waiter.caller, waiter.request, settlement));
    }

    fn retire(&mut self, plugin: &Plugin, reloaded: &str) {
        self.latest
            .insert(plugin.identity.clone(), Arc::new(plugin.clone()));
        let mut seen = BTreeSet::new();
        let mut used: Vec<Arc<Plugin>> = plugin.uses.values().rev().cloned().collect();
        while let Some(provider) = used.pop() {
            if !seen.insert(provider.identity.clone()) {
                continue;
            }
            if let Some(caller) = self.live(&provider.identity) {
                self.fail(
                    &caller,
                    &Failure::new(
                        Cause::Exception,
                        format!("it was started afresh because {reloaded} was reloaded"),
                    ),
                );
            }
            used.extend(provider.uses.values().rev().cloned());
            self.latest.insert(provider.identity.clone(), provider);
        }
    }
}

async fn begun<E: Engine + Clone>(
    pool: &Shared<E>,
    plugin: &Plugin,
) -> Result<E::Isolate, Failure> {
    let (engine, judged) = {
        let pool = pool.borrow();
        (pool.engine.clone(), pool.judged(plugin))
    };
    let started = engine.start(&judged).await;
    started.inspect_err(|failure| pool.borrow().starting_failed(plugin, failure))
}

async fn started<E: Engine + Clone>(pool: &Shared<E>, plugin: &Plugin) -> Result<Caller, Failure> {
    let isolate = begun(pool, plugin).await?;
    Ok(pool.borrow_mut().insert(plugin, isolate))
}

async fn gathered<I: Isolate>(
    isolate: &mut I,
    ran: Result<bool, Failure>,
) -> Result<Option<Vec<HostRequest>>, Failure> {
    if !ran? {
        return Ok(None);
    }
    isolate.requests().await.map(Some)
}

async fn flush<E: Engine>(pool: &Shared<E>) -> bool {
    let items: Vec<_> = pool.borrow_mut().outbox.drain(..).collect();
    let mut progressed = false;
    for (caller, request, settlement) in items {
        let claim = pool.borrow_mut().claim(&caller);
        match claim {
            Claim::Ready(mut isolate) => {
                progressed = true;
                let settled = isolate.settle(request, settlement).await.map(|()| true);
                let outcome = gathered(&mut isolate, settled).await;
                pool.borrow_mut().absorb(&caller, isolate, outcome, true);
            }
            Claim::Taken => pool
                .borrow_mut()
                .outbox
                .push_back((caller, request, settlement)),
            Claim::Gone => {}
        }
    }
    progressed
}

async fn deliver<E: Engine + Clone>(pool: &Shared<E>) -> bool {
    let mut progressed = false;
    loop {
        let Some(call) = pool.borrow_mut().pending() else {
            return progressed;
        };
        progressed = true;
        let name = call.provider.identity.plugin.clone();
        let label = format!("{name}.{}", call.function);
        let live = pool.borrow().live(&call.provider.identity);
        let provider = if let Some(provider) = live {
            Ok(provider)
        } else {
            let definition = pool.borrow().definition(&call.provider);
            let begun = if pool.borrow().halted() {
                None
            } else {
                Some(begun(pool, &definition).await)
            };
            let Some(begun) = begun.filter(|_| !pool.borrow().halted()) else {
                pool.borrow_mut().outbox.push_back((
                    call.caller,
                    call.request,
                    Settlement::Reject(unstarted(&name)),
                ));
                continue;
            };
            begun.map(|isolate| pool.borrow_mut().insert(&definition, isolate))
        };
        let taken = provider.and_then(|provider| {
            let mut shared = pool.borrow_mut();
            let entry = shared.usable(&provider)?;
            let isolate = entry.isolate.take().ok_or_else(stale)?;
            let id = entry.next;
            entry.next += 1;
            entry.waiting.insert(
                id,
                Waiter {
                    caller: call.caller.clone(),
                    request: call.request,
                    label,
                },
            );
            Ok((provider, isolate, id))
        });
        let (provider, mut isolate, id) = match taken {
            Ok(taken) => taken,
            Err(failure) => {
                pool.borrow_mut().outbox.push_back((
                    call.caller,
                    call.request,
                    Settlement::Reject(failed(&name, &failure)),
                ));
                continue;
            }
        };
        let identity = json!({
            "marketplace": call.caller.0.marketplace,
            "plugin": call.caller.0.plugin,
        });
        let answered = isolate
            .call(
                Offer::Provider,
                "",
                &[
                    Value::from(id),
                    identity,
                    Value::from(call.function),
                    call.args,
                ],
            )
            .await
            .map(|_| true);
        let outcome = gathered(&mut isolate, answered).await;
        pool.borrow_mut().absorb(&provider, isolate, outcome, false);
    }
}

async fn collect<E: Engine>(pool: &Shared<E>) -> bool {
    let dirty = pool.borrow_mut().live_isolates(true);
    let progressed = !dirty.is_empty();
    for (caller, mut isolate) in dirty {
        let outcome = isolate.requests().await;
        let mut shared = pool.borrow_mut();
        if let Ok(requests) = shared.restore(&caller, isolate, outcome) {
            for request in requests {
                shared.sort(&caller, request);
            }
        }
    }
    progressed
}

async fn resumed<E: Engine>(pool: &Shared<E>) {
    let live = pool.borrow_mut().live_isolates(false);
    for (caller, mut isolate) in live {
        let resumed = isolate.resume().await;
        let outcome = gathered(&mut isolate, resumed).await;
        pool.borrow_mut().absorb(&caller, isolate, outcome, true);
    }
}

async fn pump<E: Engine + Clone>(pool: &Shared<E>) -> bool {
    for _ in 0..ROUNDS {
        let collected = collect(pool).await;
        let flushed = flush(pool).await;
        let delivered = deliver(pool).await;
        if !(flushed || delivered || collected) {
            return true;
        }
    }
    let wake = pool.borrow().wake.clone();
    if let Some(wake) = wake {
        wake();
    }
    false
}

impl<E: Engine> Pool<E> {
    fn notifiable(stopping: &Stopping, identity: &Identity, entry: &Entry<E::Isolate>) -> bool {
        entry.offered.stopping
            && entry.notice == Notice::Unnotified
            && entry
                .failure
                .as_ref()
                .is_none_or(|failure| failure.cause == Cause::Stopped)
            && stopping.ends(identity)
    }

    fn noted(&mut self, caller: &Caller, notice: Notice) -> Option<()> {
        self.entry(caller)?.notice = notice;
        Some(())
    }

    fn missed(&mut self, stopping: &Stopping, cut: impl Fn(&Identity) -> bool) {
        let mut missed = Vec::new();
        for (identity, entry) in &mut self.entries {
            let line = match entry.notice {
                Notice::Unnotified => unnotified(&identity.plugin),
                Notice::Pending => unfinished(&identity.plugin),
                Notice::Settled | Notice::Missed => continue,
            };
            let stopped = entry
                .failure
                .as_ref()
                .is_none_or(|failure| failure.cause == Cause::Stopped);
            if entry.offered.stopping && stopped && cut(identity) {
                entry.notice = Notice::Missed;
                missed.push((entry.generation, line));
            }
        }
        missed.sort();
        for (_, line) in missed {
            stopping.report(&line);
        }
    }

    fn begin(&mut self, stopping: &Stopping, request: &Request, about: Option<&Identity>) {
        if self.halting.serial == request.serial {
            return;
        }
        let cut = stopping.cut_short();
        self.missed(stopping, |identity| cut.contains(identity));
        let gone: Vec<Caller> = cut
            .iter()
            .filter_map(|identity| self.live(identity))
            .collect();
        for caller in gone {
            self.discard(&caller, &stopped());
        }
        let about = request.about.as_ref().or(about);
        let mut queue: Vec<(bool, u64, Caller)> = self
            .entries
            .iter()
            .filter(|(identity, entry)| {
                !cut.contains(*identity) && Self::notifiable(stopping, identity, entry)
            })
            .map(|(identity, entry)| {
                (
                    about != Some(identity),
                    entry.generation,
                    (identity.clone(), entry.generation),
                )
            })
            .collect();
        queue.sort();
        self.halting = Halting {
            serial: request.serial,
            reload: (request.kind == Kind::Reload)
                .then(|| request.about.clone())
                .flatten(),
            queue: queue.into_iter().map(|(_, _, caller)| caller).collect(),
        };
    }

    fn renewed(&mut self, stopping: &Stopping, about: Option<&Identity>) -> bool {
        stopping.current().is_some_and(|request| {
            let changed = request.serial != self.halting.serial;
            self.begin(stopping, &request, about);
            changed
        })
    }

    fn next_notified(&mut self, stopping: &Stopping) -> Option<(Caller, E::Isolate)> {
        loop {
            let caller = self.halting.queue.front()?.clone();
            if stopping.cut(&caller.0) {
                return None;
            }
            self.halting.queue.pop_front();
            if let Claim::Ready(isolate) = self.claim(&caller) {
                self.noted(&caller, Notice::Pending);
                return Some((caller, isolate));
            }
        }
    }

    fn halting_state(&self) -> (bool, bool) {
        let settled = self
            .entries
            .values()
            .all(|entry| entry.notice != Notice::Pending || entry.failure.is_some());
        (!self.halting.queue.is_empty(), settled)
    }

    fn ended(&mut self, stopping: &Stopping) {
        let serial = self.halting.serial;
        self.missed(stopping, |identity| stopping.ended_by(serial, identity));
        let ended: Vec<Caller> = self
            .entries
            .iter()
            .filter(|(identity, entry)| {
                entry.failure.is_none() && stopping.ended_by(serial, identity)
            })
            .map(|(identity, entry)| (identity.clone(), entry.generation))
            .collect();
        for caller in ended {
            let failure = match &self.halting.reload {
                Some(about) if *about != caller.0 => Failure::new(
                    Cause::Exception,
                    format!(
                        "it was started afresh because {} was reloaded",
                        about.plugin
                    ),
                ),
                _ => stopped(),
            };
            self.discard(&caller, &failure);
        }
        if self.halting.reload.is_some() {
            let kept = self.latest.iter_mut();
            for (_, kept) in kept.filter(|(identity, _)| stopping.ended_by(serial, identity)) {
                *kept = Arc::new(Plugin::clone(kept));
            }
        }
    }

    fn finished(&mut self, stopping: &Stopping) -> Option<Halted> {
        stopping.end(self.halting.serial);
        self.ended(stopping);
        if self.engine.writing() || !stopping.finish(self.halting.serial) {
            return None;
        }
        let halting = mem::take(&mut self.halting);
        Some(halting.reload.map_or(Halted::Quit, Halted::Reload))
    }
}

async fn notify<E: Engine + Clone>(pool: &Shared<E>, caller: Caller, mut isolate: E::Isolate) {
    let answered = isolate.call(Offer::Stop, "", &[]).await.map(|_| true);
    let outcome = gathered(&mut isolate, answered).await;
    pool.borrow_mut().absorb(&caller, isolate, outcome, false);
}

async fn halt<E: Engine + Clone>(pool: &Shared<E>, about: Option<Identity>) -> Halted {
    let asked = pool.borrow().stopping.as_ref().and_then(|stopping| {
        let request = stopping.current()?;
        Some((Arc::clone(stopping), request))
    });
    let Some((stopping, request)) = asked else {
        return Halted::Quit;
    };
    pool.borrow_mut().begin(&stopping, &request, about.as_ref());
    loop {
        let next = pool.borrow_mut().next_notified(&stopping);
        if let Some((caller, isolate)) = next {
            notify(pool, caller, isolate).await;
            if pool.borrow_mut().renewed(&stopping, about.as_ref()) {
                continue;
            }
        }
        if !stopping.over() {
            resumed(pool).await;
            pump(pool).await;
            if pool.borrow_mut().renewed(&stopping, about.as_ref()) {
                continue;
            }
            let (queued, settled) = pool.borrow().halting_state();
            if queued {
                continue;
            }
            if !settled {
                let until = pool
                    .borrow()
                    .until()
                    .into_iter()
                    .chain(stopping.remaining(None))
                    .min();
                return Halted::Waiting(until);
            }
        }
        let halted = pool.borrow_mut().finished(&stopping);
        if halted.is_some() || !pool.borrow_mut().renewed(&stopping, about.as_ref()) {
            return halted.unwrap_or(Halted::Waiting(None));
        }
    }
}

pub struct Routed<E: Engine> {
    pool: Shared<E>,
}

impl<E: Engine> Clone for Routed<E> {
    fn clone(&self) -> Self {
        Self {
            pool: Rc::clone(&self.pool),
        }
    }
}

impl<E: Engine + Clone> Routed<E> {
    #[must_use]
    pub fn new(engine: E) -> Self {
        Self {
            pool: Rc::new(RefCell::new(Pool {
                engine,
                entries: BTreeMap::new(),
                generations: 0,
                calls: VecDeque::new(),
                outbox: VecDeque::new(),
                latest: BTreeMap::new(),
                wake: None,
                signal: None,
                stopping: None,
                halting: Halting::default(),
            })),
        }
    }

    #[must_use]
    pub fn halting(self, stopping: Arc<Stopping>) -> Self {
        self.pool.borrow_mut().stopping = Some(stopping);
        self
    }

    #[must_use]
    pub fn waking(self, wake: Rc<dyn Fn()>, signal: Option<Arc<Signal>>) -> Self {
        {
            let mut pool = self.pool.borrow_mut();
            pool.wake = Some(wake);
            pool.signal = signal;
        }
        self
    }

    #[must_use]
    pub fn engine(&self) -> E {
        self.pool.borrow().engine.clone()
    }

    fn handle(&self, caller: Caller) -> Handle<E> {
        let offered = self
            .pool
            .borrow()
            .entry_offered(&caller)
            .unwrap_or_default();
        Handle {
            pool: Rc::clone(&self.pool),
            identity: caller.0,
            generation: caller.1,
            offered,
        }
    }
}

impl<E: Engine> Pool<E> {
    fn until(&self) -> Option<Duration> {
        self.entries
            .values()
            .filter_map(|entry| entry.isolate.as_ref()?.until())
            .min()
    }

    fn entry_offered(&self, caller: &Caller) -> Option<Offered> {
        self.entries
            .get(&caller.0)
            .and_then(|entry| entry.isolate.as_ref())
            .map(Isolate::offered)
    }
}

impl<E: Engine + Clone> Engine for Routed<E> {
    type Isolate = Handle<E>;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        self.pool.borrow().stopping.clone()
    }

    fn writing(&self) -> bool {
        self.pool.borrow().engine.writing()
    }

    fn halt(&self, about: Option<Identity>) -> impl Future<Output = Halted> {
        let pool = Rc::clone(&self.pool);
        async move { halt(&pool, about).await }
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Handle<E>, Failure>> {
        let routed = self.clone();
        let plugin = plugin.clone();
        async move {
            plugin.entry()?;
            let live = routed.pool.borrow().live(&plugin.identity);
            if let Some(caller) = live {
                return Ok(routed.handle(caller));
            }
            routed.pool.borrow_mut().learn(&plugin);
            let caller = started(&routed.pool, &plugin).await?;
            Ok(routed.handle(caller))
        }
    }

    fn reload(&self, plugin: &Plugin) -> impl Future<Output = Result<Handle<E>, Failure>> {
        let routed = self.clone();
        let plugin = plugin.clone();
        async move {
            let (engine, judged) = {
                let mut pool = routed.pool.borrow_mut();
                if pool.halted() {
                    return Err(stopped());
                }
                pool.retire(&plugin, &plugin.identity.plugin);
                (pool.engine.clone(), pool.judged(&plugin))
            };
            match engine.start(&judged).await {
                Ok(isolate) => {
                    let caller = routed.pool.borrow_mut().insert(&plugin, isolate);
                    Ok(routed.handle(caller))
                }
                Err(failure) => {
                    let mut pool = routed.pool.borrow_mut();
                    if let Some(caller) = pool.live(&plugin.identity) {
                        pool.fail(&caller, &failure);
                    }
                    Err(failure)
                }
            }
        }
    }
}

pub struct Handle<E: Engine> {
    pool: Shared<E>,
    identity: Identity,
    generation: u64,
    offered: Offered,
}

impl<E: Engine + Clone> Handle<E> {
    fn me(&self) -> Caller {
        (self.identity.clone(), self.generation)
    }

    async fn own<T>(
        &self,
        touch: bool,
        work: impl AsyncFnOnce(&mut E::Isolate) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let me = self.me();
        let mut isolate = self.pool.borrow_mut().take(&me)?;
        let outcome = work(&mut isolate).await;
        let mut pool = self.pool.borrow_mut();
        let value = pool.restore(&me, isolate, outcome)?;
        pool.mark(&me, touch, false);
        Ok(value)
    }

    fn standing(&self) -> Result<(), Failure> {
        let me = self.me();
        self.pool.borrow_mut().usable(&me).map(|_| ())
    }
}

impl<E: Engine + Clone> Isolate for Handle<E> {
    fn offered(&self) -> Offered {
        self.offered
    }

    async fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> Result<Reply, Failure> {
        self.own(true, async |isolate| {
            isolate.call(offer, member, arguments).await
        })
        .await
    }

    async fn requests(&mut self) -> Result<Vec<HostRequest>, Failure> {
        let me = self.me();
        self.pool.borrow_mut().mark(&me, true, false);
        pump(&self.pool).await;
        self.standing()?;
        let mut pool = self.pool.borrow_mut();
        Ok(pool
            .entry(&me)
            .map_or_else(Vec::new, |entry| mem::take(&mut entry.stashed)))
    }

    async fn settle(&mut self, id: u64, settlement: Settlement) -> Result<(), Failure> {
        self.own(true, async |isolate| isolate.settle(id, settlement).await)
            .await
    }

    async fn show(&mut self, shown: bool) -> Result<(), Failure> {
        self.own(false, async |isolate| isolate.show(shown).await)
            .await
    }

    async fn resume(&mut self) -> Result<bool, Failure> {
        resumed(&self.pool).await;
        pump(&self.pool).await;
        self.standing()?;
        let me = self.me();
        let mut pool = self.pool.borrow_mut();
        Ok(pool
            .entry(&me)
            .is_some_and(|entry| mem::take(&mut entry.touched) || !entry.stashed.is_empty()))
    }

    fn effects(&mut self) -> Vec<Effect> {
        let me = self.me();
        self.pool
            .borrow_mut()
            .entry(&me)
            .and_then(|entry| entry.isolate.as_mut())
            .map_or_else(Vec::new, Isolate::effects)
    }

    fn until(&self) -> Option<Duration> {
        self.pool.borrow().until()
    }

    fn fail(&mut self, failure: &Failure) {
        let me = self.me();
        let mut pool = self.pool.borrow_mut();
        if pool.live(&me.0).as_ref() == Some(&me) {
            pool.fail(&me, failure);
        }
    }

    fn hold(&mut self, held: bool) {
        let me = self.me();
        if let Some(isolate) = self
            .pool
            .borrow_mut()
            .entry(&me)
            .and_then(|entry| entry.isolate.as_mut())
        {
            isolate.hold(held);
        }
    }

    fn chunked(&mut self) -> bool {
        let me = self.me();
        self.pool
            .borrow_mut()
            .entry(&me)
            .and_then(|entry| entry.isolate.as_mut())
            .is_some_and(Isolate::chunked)
    }
}

#[cfg(not(target_family = "wasm"))]
mod desktop {
    use std::{rc::Rc, sync::Arc, time::Duration};

    use super::{Caller, Handle, Pool, Routed, Shared, Signal, halt, pump, resumed};
    use crate::{
        DesktopIsolate, Ending, Engine, Failure, Halted, Identity, Invocation, Notify, Streams,
        block_on, desktop::Router,
    };

    pub(super) fn waiting_on<E: Engine>(pool: &Pool<E>, caller: &Caller) -> bool {
        pool.entries
            .values()
            .flat_map(|entry| entry.waiting.values())
            .any(|waiter| waiter.caller == *caller)
    }

    fn serving<E: Engine<Isolate = DesktopIsolate>>(pool: &Pool<E>) -> bool {
        pool.entries
            .values()
            .filter_map(|entry| entry.isolate.as_ref())
            .any(DesktopIsolate::serving)
    }

    impl<E: Engine + Clone> Routed<E> {
        #[must_use]
        pub fn notifying(self, notify: Notify, signal: Arc<Signal>) -> Self {
            self.waking(Rc::new(move || notify()), Some(signal))
        }

        pub fn stop(&self, about: Option<&Identity>) {
            let signal = self.pool.borrow().signal.clone().unwrap_or_default();
            while let Halted::Waiting(until) = block_on(halt(&self.pool, about.cloned())) {
                signal.wait_for(until);
            }
        }
    }

    struct Hook<'a, E: Engine> {
        pool: &'a Shared<E>,
        me: Caller,
        signal: Option<Arc<Signal>>,
    }

    impl<E: Engine<Isolate = DesktopIsolate> + Clone> Router for Hook<'_, E> {
        fn route(&mut self, isolate: &mut DesktopIsolate) -> Result<bool, Failure> {
            let requests = isolate.requests()?;
            for request in requests {
                self.pool.borrow_mut().sort(&self.me, request);
            }
            let quiet = block_on(async {
                resumed(self.pool).await;
                pump(self.pool).await
            });
            let mine: Vec<_> = {
                let mut pool = self.pool.borrow_mut();
                let (mine, others): (Vec<_>, Vec<_>) = pool
                    .outbox
                    .drain(..)
                    .partition(|(caller, _, _)| *caller == self.me);
                pool.outbox = others.into();
                mine
            };
            let settled = !mine.is_empty();
            for (_, request, settlement) in mine {
                isolate.settle(request, settlement)?;
            }
            let until = self
                .pool
                .borrow()
                .until()
                .into_iter()
                .chain(isolate.until())
                .min();
            let shared = {
                let pool = self.pool.borrow();
                waiting_on(&pool, &self.me) || (isolate.outstanding() && serving(&pool))
            };
            Ok(settled || !quiet || (shared && self.wait(until)))
        }
    }

    impl<E: Engine> Hook<'_, E> {
        fn wait(&self, until: Option<Duration>) -> bool {
            self.signal.as_ref().is_some_and(|signal| {
                signal.wait_for(until);
                true
            })
        }
    }

    impl<E: Engine<Isolate = DesktopIsolate> + Clone> Handle<E> {
        pub fn command(
            &mut self,
            invocation: &Invocation,
            streams: Box<dyn Streams>,
        ) -> Result<Ending, Failure> {
            let me = self.me();
            let mut isolate = self.pool.borrow_mut().take(&me)?;
            let signal = self.pool.borrow().signal.clone();
            let mut hook = Hook {
                pool: &self.pool,
                me: me.clone(),
                signal,
            };
            let outcome = isolate.routed(invocation, streams, &mut hook);
            self.pool.borrow_mut().restore(&me, isolate, outcome)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        collections::BTreeMap,
        future,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use serde_json::{Value, json};

    use super::{
        Claim, Notice, Routed, STALE, Signal, Waiter, collect, deliver, desktop::waiting_on, flush,
        pump, stale, text,
    };
    use crate::{
        Cause, Clock, Engine, Failure, Halted, HostRequest, Identity, Isolate, Offer, Offered,
        Plugin, Reply, Settlement, Stopping, block_on, capability::Effect,
    };

    struct Still;

    impl Clock for Still {
        fn now(&self) -> std::time::Duration {
            std::time::Duration::ZERO
        }
    }

    #[derive(Clone)]
    struct Writing(Rc<Cell<bool>>);

    impl Engine for Writing {
        type Isolate = Scripted;

        fn writing(&self) -> bool {
            self.0.get()
        }

        fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Scripted, Failure>> {
            Fake.start(plugin)
        }
    }

    fn stopping() -> (Arc<Stopping>, Arc<std::sync::Mutex<Vec<String>>>) {
        let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
        let heard = Arc::clone(&lines);
        let stopping = Arc::new(Stopping::new(
            Arc::new(Still),
            Box::new(move |line: &str| heard.lock().expect("lines").push(line.to_owned())),
        ));
        (stopping, lines)
    }

    #[test]
    fn a_stop_finishes_only_once_the_storage_work_is_done() {
        let writing = Rc::new(Cell::new(true));
        let (stopping, lines) = stopping();
        let routed = Routed::new(Writing(Rc::clone(&writing))).halting(Arc::clone(&stopping));
        let _a = block_on(routed.start(&plugin("a", "a.ts", &[]))).expect("a starts");
        stopping.quit(None);
        assert!(routed.writing());
        assert_eq!(block_on(routed.halt(None)), Halted::Waiting(None));
        assert!(stopping.over());
        assert!(stopping.asked());
        assert_eq!(block_on(routed.halt(None)), Halted::Waiting(None));
        writing.set(false);
        assert_eq!(block_on(routed.halt(None)), Halted::Quit);
        assert!(!stopping.asked());
        let me = (Identity::default(), 7);
        assert_eq!(routed.pool.borrow_mut().noted(&me, Notice::Settled), None);
        stopping.report("tx: a line");
        assert_eq!(*lines.lock().expect("lines"), ["tx: a line"]);
    }

    #[derive(Clone)]
    struct Fake;

    struct Scripted {
        entry: String,
    }

    fn broken() -> Failure {
        Failure::new(Cause::Exception, "broken")
    }

    impl Scripted {
        fn working(&self) -> Result<(), Failure> {
            if self.entry == "broken" {
                Err(broken())
            } else {
                Ok(())
            }
        }
    }

    impl Engine for Fake {
        type Isolate = Scripted;

        fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Scripted, Failure>> {
            future::ready(if plugin.entry.as_deref() == Some("absent") {
                Err(Failure::new(Cause::Exception, "absent"))
            } else {
                Ok(scripted(plugin.entry.as_deref().unwrap_or_default()))
            })
        }
    }

    impl Isolate for Scripted {
        fn offered(&self) -> Offered {
            Offered {
                provider: true,
                ..Offered::default()
            }
        }

        fn call(
            &mut self,
            _: Offer,
            _: &str,
            _: &[Value],
        ) -> impl Future<Output = Result<Reply, Failure>> {
            future::ready(Ok(Reply::Waiting))
        }

        fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
            let looping = HostRequest {
                id: 1,
                member: String::from("call"),
                argument: json!({ "provider": "none", "function": "f", "args": [] }),
            };
            let asked = if self.entry == "loop" {
                vec![looping]
            } else {
                Vec::new()
            };
            future::ready(self.working().map(|()| asked))
        }

        fn settle(&mut self, _: u64, _: Settlement) -> impl Future<Output = Result<(), Failure>> {
            future::ready(self.working())
        }

        fn show(&mut self, _: bool) -> impl Future<Output = Result<(), Failure>> {
            future::ready(Ok(()))
        }

        fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
            future::ready(Ok(false))
        }

        fn effects(&mut self) -> Vec<Effect> {
            Vec::new()
        }
    }

    fn plugin(name: &str, entry: &str, uses: &[Plugin]) -> Plugin {
        Plugin {
            identity: Identity {
                marketplace: String::from("tools"),
                plugin: name.to_owned(),
            },
            entry: Some(entry.to_owned()),
            provides: true,
            uses: uses
                .iter()
                .map(|used| (used.identity.plugin.clone(), Arc::new(used.clone())))
                .collect::<BTreeMap<_, _>>(),
            ..Plugin::default()
        }
    }

    fn scripted(entry: &str) -> Scripted {
        Scripted {
            entry: entry.to_owned(),
        }
    }

    #[test]
    fn a_handle_passes_holding_to_its_isolate_and_reports_whether_it_was_fed_in_chunks() {
        let routed = Routed::new(Fake);
        let mut handle = block_on(routed.start(&plugin("a", "a.ts", &[]))).expect("a starts");
        handle.hold(true);
        assert!(!handle.chunked());
        let me = handle.me();
        let taken = routed
            .pool
            .borrow_mut()
            .take(&me)
            .expect("the isolate is there");
        handle.hold(false);
        assert!(!handle.chunked());
        assert_eq!(routed.pool.borrow_mut().restore(&me, taken, Ok(())), Ok(()));
    }

    #[test]
    fn an_entry_that_was_replaced_or_taken_is_never_used() {
        let routed = Routed::new(Fake);
        let handle = block_on(routed.start(&plugin("a", "a.ts", &[]))).expect("a starts");
        assert_eq!(handle.until(), None);
        let me = handle.me();
        let old = (me.0.clone(), 0);
        let mut pool = routed.pool.borrow_mut();
        let isolate = pool.take(&me).expect("the isolate is there");
        assert_eq!(pool.take(&me).err(), Some(stale()));
        assert!(matches!(pool.claim(&me), Claim::Taken));
        assert!(matches!(pool.claim(&old), Claim::Gone));
        assert_eq!(pool.restore(&old, scripted("x"), Ok(())), Ok(()));
        assert_eq!(
            pool.restore(&old, scripted("x"), Err::<(), _>(broken())),
            Err(broken())
        );
        pool.sort(
            &old,
            HostRequest {
                id: 1,
                member: String::from("other"),
                argument: Value::Null,
            },
        );
        pool.sort(
            &me,
            HostRequest {
                id: 2,
                member: String::from("other"),
                argument: Value::Null,
            },
        );
        pool.answered(&me, &json!({ "call": 42 }));
        assert!(pool.outbox.is_empty());
        assert_eq!(pool.restore(&me, isolate, Ok(())), Ok(()));
        assert_eq!(stale().message, STALE);
    }

    #[test]
    fn a_settlement_for_a_gone_or_failing_plugin_and_a_failing_collection_fail_quietly() {
        let routed = Routed::new(Fake);
        let handle = block_on(routed.start(&plugin("b", "broken", &[]))).expect("b starts");
        let me = handle.me();
        {
            let mut pool = routed.pool.borrow_mut();
            pool.outbox
                .push_back(((me.0.clone(), 0), 1, Settlement::Fulfil(None)));
            pool.outbox
                .push_back((me.clone(), 1, Settlement::Fulfil(None)));
        }
        assert!(block_on(flush(&routed.pool)));
        assert_eq!(handle.standing(), Err(broken()));
        let again = block_on(routed.reload(&plugin("b", "broken", &[]))).expect("b restarts");
        assert!(block_on(collect(&routed.pool)));
        assert_eq!(again.standing(), Err(broken()));
    }

    #[test]
    fn a_call_to_a_provider_that_is_busy_is_refused() {
        let provider = plugin("p", "p.ts", &[]);
        let routed = Routed::new(Fake);
        let user = block_on(routed.start(&plugin("u", "u.ts", std::slice::from_ref(&provider))))
            .expect("u starts");
        let busy = block_on(routed.start(&provider)).expect("p starts");
        let mut pool = routed.pool.borrow_mut();
        let taken = pool.take(&busy.me()).expect("p is there");
        pool.called(
            &user.me(),
            &HostRequest {
                id: 7,
                member: String::from("call"),
                argument: json!({ "provider": "p", "function": "f", "args": [] }),
            },
        );
        drop(pool);
        assert!(block_on(deliver(&routed.pool)));
        let pool = routed.pool.borrow();
        assert_eq!(
            pool.outbox
                .front()
                .map(|(_, id, settlement)| (*id, settlement.clone())),
            Some((
                7,
                Settlement::Reject(format!("the provider p failed: {STALE}"))
            ))
        );
        drop(taken);
    }

    #[test]
    fn a_call_whose_caller_stopped_is_neither_delivered_nor_answered() {
        let provider = plugin("p", "p.ts", &[]);
        let routed = Routed::new(Fake);
        let user = block_on(routed.start(&plugin("u", "u.ts", std::slice::from_ref(&provider))))
            .expect("u starts");
        let call = |id| HostRequest {
            id,
            member: String::from("call"),
            argument: json!({ "provider": "p", "function": "f", "args": [] }),
        };
        let mut pool = routed.pool.borrow_mut();
        pool.called(&user.me(), &call(1));
        pool.fail(&user.me(), &broken());
        assert!(pool.calls.is_empty());
        let again = pool.insert(
            &plugin("u", "u.ts", std::slice::from_ref(&provider)),
            scripted("u"),
        );
        pool.called(&again, &call(2));
        pool.entry(&again).expect("u is live").failure = Some(broken());
        drop(pool);
        assert!(!block_on(deliver(&routed.pool)));
        let pool = routed.pool.borrow();
        assert!(pool.calls.is_empty());
        assert!(pool.outbox.is_empty());
        assert!(!pool.entries.contains_key(&provider.identity));
    }

    #[test]
    fn a_handle_hands_each_operation_to_its_isolate() {
        let routed = Routed::new(Fake);
        let mut handle = block_on(routed.start(&plugin("h", "h.ts", &[]))).expect("h starts");
        assert!(handle.offered().provider);
        assert_eq!(
            block_on(handle.call(Offer::Screen, "view", &[])),
            Ok(Reply::Waiting)
        );
        assert_eq!(block_on(handle.show(true)), Ok(()));
        assert_eq!(block_on(handle.resume()), Ok(false));
        assert_eq!(handle.effects(), Vec::new());
    }

    #[test]
    fn a_reload_that_cannot_start_fails_the_running_instance_if_there_is_one() {
        let routed = Routed::new(Fake);
        assert_eq!(
            block_on(routed.reload(&plugin("z", "absent", &[]))).err(),
            Some(Failure::new(Cause::Exception, "absent"))
        );
        let running = block_on(routed.start(&plugin("z", "z.ts", &[]))).expect("z starts");
        assert_eq!(
            block_on(routed.reload(&plugin("z", "absent", &[]))).err(),
            Some(Failure::new(Cause::Exception, "absent"))
        );
        assert_eq!(
            running.standing(),
            Err(Failure::new(Cause::Exception, "absent"))
        );
    }

    #[test]
    fn a_reload_is_refused_while_a_stop_is_asked_for() {
        let (stopping, _) = stopping();
        let routed = Routed::new(Fake).halting(Arc::clone(&stopping));
        let running = block_on(routed.start(&plugin("z", "z.ts", &[]))).expect("z starts");
        stopping.quit(None);
        assert_eq!(
            block_on(routed.reload(&plugin("z", "z.ts", &[])))
                .err()
                .map(|failure| failure.cause),
            Some(Cause::Stopped)
        );
        assert_eq!(running.standing(), Ok(()));
        assert_eq!(block_on(routed.halt(None)), Halted::Quit);
    }

    #[test]
    fn routing_that_never_settles_stops_after_its_rounds_and_wakes_when_it_can() {
        let routed = Routed::new(Fake);
        let _looping = block_on(routed.start(&plugin("l", "loop", &[]))).expect("l starts");
        assert!(!block_on(pump(&routed.pool)));
        let woken = Rc::new(Cell::new(0));
        let counted = Rc::clone(&woken);
        let routed = routed.waking(Rc::new(move || counted.set(counted.get() + 1)), None);
        assert!(!block_on(pump(&routed.pool)));
        assert_eq!(woken.get(), 1);
        let shared = Arc::new(AtomicUsize::new(0));
        let tally = Arc::clone(&shared);
        let routed = routed.notifying(
            Arc::new(move || {
                tally.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::new(Signal::default()),
        );
        assert!(!block_on(pump(&routed.pool)));
        assert_eq!(shared.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_plugin_waits_only_on_calls_a_provider_has_not_answered() {
        let routed = Routed::new(Fake);
        let user = block_on(routed.start(&plugin("u", "u.ts", &[]))).expect("u starts");
        let provider = block_on(routed.start(&plugin("p", "p.ts", &[]))).expect("p starts");
        let mut pool = routed.pool.borrow_mut();
        assert!(!waiting_on(&pool, &user.me()));
        pool.entry(&provider.me())
            .expect("p is there")
            .waiting
            .insert(
                1,
                Waiter {
                    caller: user.me(),
                    request: 1,
                    label: String::from("p.f"),
                },
            );
        assert!(waiting_on(&pool, &user.me()));
        assert!(!waiting_on(&pool, &provider.me()));
    }

    fn waiter(caller: &super::Caller, request: u64) -> Waiter {
        Waiter {
            caller: caller.clone(),
            request,
            label: String::from("p.f"),
        }
    }

    #[test]
    fn calls_and_answers_are_sorted_bounded_and_settled_in_order() {
        let provider = plugin("p", "p.ts", &[]);
        let routed = Routed::new(Fake);
        let user = block_on(routed.start(&plugin("u", "u.ts", std::slice::from_ref(&provider))))
            .expect("u starts");
        let mut answering = block_on(routed.start(&provider)).expect("p starts");
        let (me, them) = (user.me(), answering.me());
        let call = |id: u64, provider: &str, args: Value| HostRequest {
            id,
            member: String::from("call"),
            argument: json!({ "provider": provider, "function": "f", "args": args }),
        };
        let mut pool = routed.pool.borrow_mut();
        pool.sort(&me, call(1, "p", json!([1])));
        pool.sort(&me, call(2, "q", json!([])));
        pool.sort(&me, call(3, "p", json!(["x".repeat(super::CALL_BOUND)])));
        assert_eq!(pool.calls.len(), 1);
        let entry = pool.entry(&them).expect("p is there");
        for id in 1..=4 {
            entry.waiting.insert(id, waiter(&me, id));
        }
        let answer = |call: u64, ok: bool, value: Value| HostRequest {
            id: call,
            member: String::from("answer"),
            argument: json!({ "call": call, "ok": ok, "value": value }),
        };
        pool.sort(&them, answer(1, true, json!(2)));
        pool.sort(&them, answer(2, true, json!("x".repeat(super::CALL_BOUND))));
        pool.sort(&them, answer(3, false, json!("broke")));
        let settled: Vec<(u64, Settlement)> = pool
            .outbox
            .drain(..)
            .map(|(_, id, settlement)| (id, settlement))
            .collect();
        assert_eq!(
            settled,
            [
                (
                    2,
                    Settlement::Reject(String::from(
                        "tx.use is refused: the plugin's manifest does not declare that it uses \"q\""
                    ))
                ),
                (
                    3,
                    Settlement::Reject(format!(
                        "the call to p.f exceeds the bound of {} bytes",
                        super::CALL_BOUND
                    ))
                ),
                (1, Settlement::Fulfil(Some(json!(2)))),
                (
                    2,
                    Settlement::Reject(format!(
                        "the result of p.f exceeds the bound of {} bytes",
                        super::CALL_BOUND
                    ))
                ),
                (3, Settlement::Reject(String::from("broke"))),
            ]
        );
        pool.fail(&them, &broken());
        assert_eq!(
            pool.outbox
                .pop_front()
                .map(|(_, id, settlement)| (id, settlement)),
            Some((
                4,
                Settlement::Reject(String::from("the provider p failed: broken"))
            ))
        );
        let taken = pool.take(&me).expect("u is there");
        pool.outbox
            .push_back((me.clone(), 9, Settlement::Fulfil(None)));
        drop(pool);
        assert!(!block_on(flush(&routed.pool)));
        assert_eq!(routed.pool.borrow().outbox.len(), 1);
        assert_eq!(routed.pool.borrow_mut().restore(&me, taken, Ok(())), Ok(()));
        assert_eq!(
            block_on(answering.settle(1, Settlement::Fulfil(None))),
            Err(broken())
        );
        let mut again = block_on(routed.reload(&provider)).expect("p starts afresh");
        assert_eq!(block_on(again.settle(1, Settlement::Fulfil(None))), Ok(()));
    }

    #[test]
    fn a_reload_starts_afresh_each_provider_it_uses_once_however_often_it_is_reached() {
        let bottom = plugin("d", "d.ts", &[]);
        let left = plugin("b", "b.ts", std::slice::from_ref(&bottom));
        let right = plugin("c", "c.ts", std::slice::from_ref(&bottom));
        let top = plugin("a", "a.ts", &[left.clone(), right.clone()]);
        let routed = Routed::new(Fake);
        let providers: Vec<_> = [&bottom, &left]
            .into_iter()
            .map(|provider| block_on(routed.start(provider)).expect("the provider starts"))
            .collect();
        block_on(routed.reload(&top)).expect("a starts afresh");
        for (provider, name) in providers.iter().zip(["d", "b"]) {
            assert_eq!(
                provider.standing(),
                Err(Failure::new(
                    Cause::Exception,
                    "it was started afresh because a was reloaded"
                )),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_that_is_not_text_is_named_as_json() {
        assert_eq!(text(&json!(1)), "1");
        assert_eq!(text(&json!("p")), "p");
    }
}
