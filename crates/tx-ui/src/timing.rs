use std::{collections::VecDeque, rc::Rc, time::Duration};

use crate::Clock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub label: Rc<str>,
    pub queued: Duration,
    pub answered: Duration,
}

impl Answer {
    #[must_use]
    pub fn total(&self) -> Duration {
        self.queued + self.answered
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub updates: u64,
    pub gap: Duration,
    pub pending: usize,
    pub answers: Vec<Answer>,
}

impl Report {
    #[must_use]
    pub fn median(&self) -> Option<Duration> {
        let mut totals: Vec<Duration> = self.answers.iter().map(Answer::total).collect();
        totals.sort_unstable();
        let middle = totals.len() / 2;
        match totals.len() {
            0 => None,
            even if even % 2 == 0 => Some((totals[middle - 1] + totals[middle]) / 2),
            _ => Some(totals[middle]),
        }
    }

    #[must_use]
    pub fn worst(&self) -> Option<Duration> {
        self.answers.iter().map(Answer::total).max()
    }
}

struct Flight {
    label: Rc<str>,
    queued: Duration,
    sent: Duration,
}

pub struct Timings {
    clock: Rc<dyn Clock>,
    updates: u64,
    gap: Duration,
    previous: Option<Duration>,
    last: Option<Duration>,
    waiting: VecDeque<(Rc<str>, Duration)>,
    flight: Option<Flight>,
    answers: Vec<Answer>,
}

impl Timings {
    #[must_use]
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        Self {
            clock,
            updates: 0,
            gap: Duration::ZERO,
            previous: None,
            last: None,
            waiting: VecDeque::new(),
            flight: None,
            answers: Vec::new(),
        }
    }

    pub fn queued(&mut self, label: Rc<str>) {
        self.waiting.push_back((label, self.clock.now()));
    }

    pub fn cleared(&mut self) {
        self.waiting.clear();
    }

    pub fn sent(&mut self) {
        if let Some((label, queued)) = self.waiting.pop_front() {
            self.flight = Some(Flight {
                label,
                queued,
                sent: self.clock.now(),
            });
        }
    }

    pub fn updated(&mut self, answered: bool) {
        let now = self.clock.now();
        self.updates += 1;
        if let Some(previous) = self.previous {
            self.gap = self.gap.max(now.saturating_sub(previous));
        }
        self.previous = Some(now);
        self.last = Some(now);
        if !answered {
            return;
        }
        if let Some(flight) = self.flight.take() {
            self.answers.push(Answer {
                label: flight.label,
                queued: flight.sent.saturating_sub(flight.queued),
                answered: now.saturating_sub(flight.sent),
            });
        }
    }

    #[must_use]
    pub fn pending(&self) -> usize {
        self.waiting.len() + usize::from(self.flight.is_some())
    }

    #[must_use]
    pub fn since_update(&self) -> Option<Duration> {
        self.last.map(|last| self.clock.now().saturating_sub(last))
    }

    pub fn read(&mut self) -> Report {
        let report = Report {
            updates: self.updates,
            gap: self.gap,
            pending: self.pending(),
            answers: std::mem::take(&mut self.answers),
        };
        self.updates = 0;
        self.gap = Duration::ZERO;
        self.previous = None;
        report
    }
}
