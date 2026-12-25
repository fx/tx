use std::{
    mem,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use tx_plugin::{Plugin, Stopping};
use tx_ui::{
    Clock, Frame, Input, Keyed, Message, Pacer, Pointer, Press, Recorded, Report, Reserved, Size,
    Timings, Update,
};

use crate::protocol::{Command, Reply, escape};

pub const START: Size = Size {
    columns: 80,
    rows: 24,
};

pub enum Event {
    Update(Box<Update>),
    Closed,
    Command {
        command: Command,
        line: String,
        reply: mpsc::Sender<Reply>,
        client: u64,
    },
    Left(u64),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Exit,
}

struct Wait {
    quiet: Duration,
    until: Duration,
    reply: mpsc::Sender<Reply>,
    client: u64,
}

pub struct Driver {
    clock: Rc<dyn Clock>,
    send: Box<dyn FnMut(Message)>,
    stopping: Arc<Stopping>,
    pacer: Pacer,
    pointer: Pointer,
    frame: Option<Frame>,
    on_screen: Option<Plugin>,
    size: Size,
    timings: Timings,
    effects: Vec<String>,
    waits: Vec<Wait>,
    stop: u64,
}

fn millis(duration: Duration) -> String {
    format!("{:.1}", duration.as_secs_f64() * 1000.0)
}

fn stated(report: &Report) -> Vec<String> {
    let mut lines = vec![format!(
        "updates {} gap {} pending {}",
        report.updates,
        millis(report.gap),
        report.pending
    )];
    lines.extend(report.answers.iter().map(|answer| {
        format!(
            "key {} queued {} answered {} total {}",
            answer.label,
            millis(answer.queued),
            millis(answer.answered),
            millis(answer.total())
        )
    }));
    if let (Some(median), Some(worst)) = (report.median(), report.worst()) {
        lines.push(format!(
            "keys {} median {} worst {}",
            report.answers.len(),
            millis(median),
            millis(worst)
        ));
    }
    lines
}

fn effect(recorded: Recorded) -> String {
    match recorded {
        Recorded::Clipboard(text) => format!("clipboard {}", escape(&text)),
        Recorded::Open(address) => format!("open {}", escape(&address)),
    }
}

impl Driver {
    #[must_use]
    pub fn new(
        clock: Rc<dyn Clock>,
        send: Box<dyn FnMut(Message)>,
        stopping: Arc<Stopping>,
    ) -> Self {
        Self {
            timings: Timings::new(Rc::clone(&clock)),
            clock,
            send,
            stopping,
            pacer: Pacer::default(),
            pointer: Pointer::default(),
            frame: None,
            on_screen: None,
            size: START,
            effects: Vec::new(),
            waits: Vec::new(),
            stop: 0,
        }
    }

    pub fn start(&mut self) {
        (self.send)(Message::Resize(self.size));
    }

    pub fn handle(&mut self, event: Event) -> Flow {
        match event {
            Event::Update(update) => return self.receive(*update),
            Event::Closed => return Flow::Exit,
            Event::Command {
                command,
                line,
                reply,
                client,
            } => self.command(command, line, reply, client),
            Event::Left(client) => self.waits.retain(|wait| wait.client != client),
            Event::Quit => {
                self.stopping.quit(None);
            }
        }
        Flow::Continue
    }

    fn receive(&mut self, update: Update) -> Flow {
        self.stop = update.stop;
        self.effects.extend(update.recorded.into_iter().map(effect));
        if update.quit {
            return Flow::Exit;
        }
        self.on_screen = update.plugin;
        let _ = self.pointer.receive(update.reach);
        self.pointer.show(&update.frame);
        self.frame = Some(update.frame);
        self.timings.updated(update.answered);
        if update.answered {
            let next = self.pacer.presented();
            self.deliver(next);
        }
        if let Some(mark) = update.paced {
            (self.send)(Message::Drawn(mark));
        }
        Flow::Continue
    }

    fn deliver(&mut self, input: Option<Input>) {
        let message = self
            .pointer
            .dispatch(self.frame.as_ref(), &mut self.pacer, input);
        if let Some(message) = message {
            self.timings.sent();
            (self.send)(message);
        }
    }

    fn reloading(&mut self) -> bool {
        let asked = self.on_screen.as_ref().map_or_else(
            || self.stopping.asked(),
            |plugin| self.stopping.reload(plugin) || self.stopping.asked(),
        );
        if asked {
            self.pacer.clear();
            self.timings.cleared();
        }
        asked
    }

    fn press(&mut self, pressed: Press, label: &Rc<str>) {
        if self.stopping.asked() {
            match pressed {
                Press::Reserved(Reserved::Quit) => {
                    self.stopping.quit(None);
                }
                Press::Reserved(Reserved::Reload) => {
                    self.reloading();
                }
                _ => {}
            }
            return;
        }
        let pressed = self.pointer.noticed(pressed);
        if let Keyed::Copied(_) = self.pointer.key(self.frame.as_ref(), Some(&pressed)) {
            return;
        }
        let reload = pressed == Press::Reserved(Reserved::Reload);
        if pressed == Press::Reserved(Reserved::Quit) {
            self.stopping.quit(None);
            return;
        }
        if reload && self.reloading() {
            return;
        }
        if reload {
            self.timings.cleared();
        }
        self.timings.queued(Rc::clone(label));
        let now = self.pacer.input(Input::Press(pressed));
        self.deliver(now);
    }

    fn screen(&self) -> Option<Vec<String>> {
        self.frame.as_ref().map(Frame::text)
    }

    fn command(&mut self, command: Command, line: String, reply: mpsc::Sender<Reply>, client: u64) {
        let answer = match command {
            Command::Press(presses) => {
                let label: Rc<str> = Rc::from(line);
                for pressed in presses {
                    self.press(pressed, &label);
                }
                Reply::ok(Vec::new())
            }
            Command::Size(size) => {
                if size != self.size {
                    self.size = size;
                    (self.send)(Message::Resize(size));
                }
                Reply::ok(Vec::new())
            }
            Command::Screen => self
                .screen()
                .map_or_else(|| Reply::busy(Vec::new()), Reply::ok),
            Command::Wait { quiet, most } => {
                let until = self.clock.now() + most;
                self.waits.push(Wait {
                    quiet,
                    until,
                    reply,
                    client,
                });
                return;
            }
            Command::Stats => Reply::ok(stated(&self.timings.read())),
            Command::Effects => Reply::ok(mem::take(&mut self.effects)),
            Command::Quit => Reply::ok(Vec::new()),
        };
        drop(reply.send(answer));
    }

    fn settled(&self) -> bool {
        self.frame.is_some() && self.timings.pending() == 0 && self.stop == self.stopping.begun()
    }

    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        let now = self.clock.now();
        let quiet = self.timings.since_update().unwrap_or_default();
        let settled = self.settled();
        self.waits
            .iter()
            .map(|wait| {
                let calm = now + wait.quiet.saturating_sub(quiet);
                if settled {
                    calm.min(wait.until)
                } else {
                    wait.until
                }
            })
            .min()
    }

    pub fn settle(&mut self) {
        let now = self.clock.now();
        let quiet = self.timings.since_update().unwrap_or_default();
        let settled = self.settled();
        let screen = self.screen();
        for wait in mem::take(&mut self.waits) {
            if settled && quiet >= wait.quiet {
                drop(
                    wait.reply
                        .send(Reply::ok(screen.clone().unwrap_or_default())),
                );
            } else if now >= wait.until {
                drop(
                    wait.reply
                        .send(Reply::busy(screen.clone().unwrap_or_default())),
                );
            } else {
                self.waits.push(wait);
            }
        }
    }

    #[must_use]
    pub fn now(&self) -> Duration {
        self.clock.now()
    }
}

pub fn run(mut driver: Driver, events: &mpsc::Receiver<Event>) {
    driver.start();
    loop {
        let received = match driver.deadline() {
            Some(deadline) => events.recv_timeout(deadline.saturating_sub(driver.now())),
            None => events.recv().map_err(RecvTimeoutError::from),
        };
        match received {
            Ok(event) => {
                if driver.handle(event) == Flow::Exit {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        driver.settle();
    }
}

pub fn forward(updates: async_channel::Receiver<Update>, events: mpsc::Sender<Event>) {
    thread::spawn(move || {
        while let Ok(update) = updates.recv_blocking()
            && events.send(Event::Update(Box::new(update))).is_ok()
        {}
        drop(events.send(Event::Closed));
    });
}
