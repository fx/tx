use std::{ffi::OsStr, mem, rc::Rc, time::Duration};

use crate::{Clock, Timings};

pub const TRACE: &str = "TX_TRACE";
pub const TRACE_PERIOD: Duration = Duration::from_secs(1);

#[must_use]
pub fn traced(value: Option<&OsStr>) -> bool {
    value == Some(OsStr::new("1"))
}

struct Unshown {
    total: Duration,
    at: Duration,
}

pub struct Trace {
    clock: Rc<dyn Clock>,
    timings: Timings,
    label: Rc<str>,
    began: Duration,
    preparing: Option<Duration>,
    frames: u32,
    spent: Duration,
    longest: Duration,
    updates: u64,
    unshown: Vec<Unshown>,
    keys: Vec<Duration>,
}

fn millis(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1000.0)
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

impl Trace {
    #[must_use]
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        Self {
            timings: Timings::new(Rc::clone(&clock)),
            began: clock.now(),
            clock,
            label: Rc::from(""),
            preparing: None,
            frames: 0,
            spent: Duration::ZERO,
            longest: Duration::ZERO,
            updates: 0,
            unshown: Vec::new(),
            keys: Vec::new(),
        }
    }

    pub fn queued(&mut self) {
        self.timings.queued(Rc::clone(&self.label));
    }

    pub fn cleared(&mut self) {
        self.timings.cleared();
    }

    pub fn sent(&mut self) {
        self.timings.sent();
    }

    pub fn updated(&mut self, answered: bool) {
        self.timings.updated(answered);
        let at = self.clock.now();
        let report = self.timings.read();
        self.updates += report.updates;
        self.unshown
            .extend(report.answers.iter().map(|answer| Unshown {
                total: answer.total(),
                at,
            }));
    }

    pub fn preparing(&mut self) {
        self.preparing = Some(self.clock.now());
    }

    pub fn prepared(&mut self) {
        let now = self.clock.now();
        let spent = now.saturating_sub(self.preparing.take().unwrap_or(now));
        self.frames = self.frames.saturating_add(1);
        self.spent += spent;
        self.longest = self.longest.max(spent);
        self.keys.extend(
            self.unshown
                .drain(..)
                .map(|unshown| unshown.total + now.saturating_sub(unshown.at)),
        );
    }

    #[must_use]
    pub fn waiting(&self) -> usize {
        self.timings.pending() + self.unshown.len()
    }

    pub fn line(&mut self) -> Option<String> {
        let now = self.clock.now();
        if now.saturating_sub(self.began) < TRACE_PERIOD {
            return None;
        }
        self.began = now;
        let frames = mem::take(&mut self.frames);
        let spent = mem::take(&mut self.spent);
        let longest = mem::take(&mut self.longest);
        let updates = mem::take(&mut self.updates);
        let keys = mem::take(&mut self.keys);
        if frames == 0 {
            return None;
        }
        let answered = keys.iter().max().map_or_else(String::new, |worst| {
            let total: Duration = keys.iter().sum();
            format!(
                " (to frame avg {}, max {})",
                millis(total / count(keys.len())),
                millis(*worst)
            )
        });
        Some(format!(
            "tx: trace: frames {frames} (prepare avg {}, max {}), updates {updates}, keys {}{answered}, waiting {}",
            millis(spent / frames),
            millis(longest),
            keys.len(),
            self.waiting()
        ))
    }
}
