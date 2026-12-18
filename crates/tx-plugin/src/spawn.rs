use std::{
    collections::BTreeMap,
    io::{self, Write},
    mem,
    os::unix::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
};

use serde_json::Value;

use crate::{
    capability::{Delivery, Outcome, QUEUED_BOUND, SpawnRequest, UNKNOWN},
    flow::{Arrival, Flow},
    perform::{Collected, Post, reason, stop},
};

struct Feed {
    id: u32,
    bytes: Vec<u8>,
}

enum Exit {
    Running,
    Awaited(u32),
    Ended(Outcome),
    Taken,
}

struct State {
    feed: Option<mpsc::Sender<Feed>>,
    closed: bool,
    exit: Exit,
}

impl State {
    fn reaped(&self) -> bool {
        matches!(self.exit, Exit::Ended(_) | Exit::Taken)
    }
}

struct Process {
    program: String,
    group: rustix::process::Pid,
    queued: AtomicUsize,
    post: Post,
    state: Mutex<State>,
}

impl Process {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(&self, id: u32, outcome: Outcome) {
        self.post.post(Arrival::new(id, Flow::Once, outcome));
    }

    fn unread(&self) -> String {
        format!(
            "tx.spawn failed: {:?} no longer reads its standard input",
            self.program
        )
    }

    fn halt(&self) {
        let mut state = self.state();
        if !state.reaped() {
            state.feed = None;
            stop(self.group);
        }
    }

    fn written(&self, stdin: &mut dyn Write, feed: &Feed) {
        let outcome = match stdin.write_all(&feed.bytes) {
            Ok(()) => Ok(Delivery::value(Value::Null)),
            Err(_) => Err(self.unread()),
        };
        self.queued
            .fetch_sub(charged(&feed.bytes), Ordering::SeqCst);
        self.answer(feed.id, outcome);
    }

    fn supervise(&self, mut child: Child, collected: Collected) {
        let exited = collected.exited();
        let mut state = self.state();
        let outcome = exited.outcome("tx.spawn", &self.program, child.wait());
        state.feed = None;
        match mem::replace(&mut state.exit, Exit::Taken) {
            Exit::Awaited(id) => self.answer(id, outcome),
            _ => state.exit = Exit::Ended(outcome),
        }
    }
}

fn charged(bytes: &[u8]) -> usize {
    bytes.len().max(1)
}

fn sunk() -> Box<dyn Write + Send> {
    Box::new(io::sink())
}

fn piped(stdin: ChildStdin) -> Box<dyn Write + Send> {
    Box::new(stdin)
}

fn writing(process: &Process, mut stdin: Box<dyn Write + Send>, feeds: &mpsc::Receiver<Feed>) {
    for feed in feeds {
        process.written(&mut stdin, &feed);
    }
}

fn identified(json: &str) -> Result<u32, String> {
    serde_json::from_str::<u32>(json)
        .ok()
        .ok_or(UNKNOWN.to_owned())
}

fn input(json: &str, bytes: Option<Vec<u8>>) -> Option<(u32, Vec<u8>)> {
    let value: Value = serde_json::from_str(json).ok()?;
    let id = u32::try_from(value.get("process")?.as_u64()?).ok()?;
    match value.get("text") {
        None => Some((id, bytes?)),
        Some(Value::String(text)) => Some((id, text.clone().into_bytes())),
        Some(_) => None,
    }
}

#[derive(Default)]
pub(crate) struct Running(BTreeMap<u32, Arc<Process>>);

impl Running {
    fn process(&self, id: u32) -> Result<&Process, String> {
        self.0.get(&id).map(Arc::as_ref).ok_or(UNKNOWN.to_owned())
    }

    pub(crate) fn spawn(
        &mut self,
        id: u32,
        request: SpawnRequest,
        post: Post,
    ) -> Result<(), String> {
        let mut command = Command::new(&request.program);
        command.args(&request.args);
        if let Some(cwd) = &request.cwd {
            command.current_dir(cwd);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        let mut child = reason(
            command.spawn(),
            &format!("tx.spawn could not start {:?}", request.program),
        )?;
        let stdin = child.stdin.take().map_or(sunk(), piped);
        let collected = Collected::of(&mut child);
        let (feed, feeds) = mpsc::channel();
        let process = Arc::new(Process {
            program: request.program,
            group: collected.group,
            queued: AtomicUsize::new(0),
            post,
            state: Mutex::new(State {
                feed: Some(feed),
                closed: false,
                exit: Exit::Running,
            }),
        });
        let writer = Arc::clone(&process);
        thread::spawn(move || writing(&writer, stdin, &feeds));
        let supervisor = Arc::clone(&process);
        thread::spawn(move || supervisor.supervise(child, collected));
        self.0.insert(id, process);
        Ok(())
    }

    pub(crate) fn write(&self, id: u32, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        let (process, bytes) = input(json, bytes).ok_or(UNKNOWN.to_owned())?;
        let process = self.process(process)?;
        let state = process.state();
        if state.closed {
            return Err(format!(
                "tx.spawn failed: the standard input of {:?} is closed",
                process.program
            ));
        }
        let Some(feed) = &state.feed else {
            return Err(process.unread());
        };
        let charge = charged(&bytes);
        let queued = process.queued.load(Ordering::SeqCst);
        if queued.saturating_add(charge) > QUEUED_BOUND {
            return Err(format!(
                "tx.spawn failed: more than {QUEUED_BOUND} bytes written to {:?} are waiting to be taken",
                process.program
            ));
        }
        process.queued.fetch_add(charge, Ordering::SeqCst);
        drop(feed.send(Feed { id, bytes }));
        Ok(())
    }

    pub(crate) fn end(&self, json: &str) -> Result<(), String> {
        if let Some(process) = self.0.get(&identified(json)?) {
            let mut state = process.state();
            if state.feed.take().is_some() {
                state.closed = true;
            }
        }
        Ok(())
    }

    pub(crate) fn kill(&self, json: &str) -> Result<(), String> {
        if let Some(process) = self.0.get(&identified(json)?) {
            process.halt();
        }
        Ok(())
    }

    pub(crate) fn wait(&self, id: u32, json: &str) -> Result<(), String> {
        let process = self.process(identified(json)?)?;
        let mut state = process.state();
        match mem::replace(&mut state.exit, Exit::Taken) {
            Exit::Running => state.exit = Exit::Awaited(id),
            Exit::Ended(outcome) => process.answer(id, outcome),
            awaited => {
                state.exit = awaited;
                return Err(UNKNOWN.to_owned());
            }
        }
        Ok(())
    }

    pub(crate) fn clear(&mut self) {
        for process in mem::take(&mut self.0).into_values() {
            process.halt();
        }
    }
}
