use std::{cell::Cell, rc::Rc, time::Duration};

use tx_ui::{Answer, Clock, Report, Timings};

#[derive(Default)]
struct Set(Cell<u64>);

impl Set {
    fn at(&self, millis: u64) {
        self.0.set(millis);
    }
}

impl Clock for Set {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.get())
    }
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn timings() -> (Rc<Set>, Timings) {
    let clock = Rc::new(Set::default());
    let timings = Timings::new(Rc::clone(&clock) as Rc<dyn Clock>);
    (clock, timings)
}

#[test]
fn a_press_is_matched_to_the_answered_update_after_it_is_sent() {
    let (clock, mut timings) = timings();
    let label: Rc<str> = Rc::from("key enter");
    clock.at(10);
    timings.queued(Rc::clone(&label));
    timings.sent();
    assert_eq!(timings.pending(), 1);
    clock.at(15);
    timings.updated(false);
    assert_eq!(timings.pending(), 1);
    clock.at(25);
    timings.updated(true);
    assert_eq!(timings.pending(), 0);
    let report = timings.read();
    assert_eq!(
        report,
        Report {
            updates: 2,
            gap: ms(10),
            pending: 0,
            answers: vec![Answer {
                label,
                queued: Duration::ZERO,
                answered: ms(15),
            }],
        }
    );
    assert_eq!(report.median(), Some(ms(15)));
    assert_eq!(report.worst(), Some(ms(15)));
}

#[test]
fn presses_queued_behind_one_another_wait_for_the_ones_before() {
    let (clock, mut timings) = timings();
    let label: Rc<str> = Rc::from("type abc");
    for _ in 0..3 {
        timings.queued(Rc::clone(&label));
    }
    timings.sent();
    assert_eq!(timings.pending(), 3);
    for step in 1..=3 {
        clock.at(step * 10);
        timings.updated(true);
        timings.sent();
    }
    let report = timings.read();
    let totals: Vec<(Duration, Duration)> = report
        .answers
        .iter()
        .map(|answer| (answer.queued, answer.answered))
        .collect();
    assert_eq!(
        totals,
        [(ms(0), ms(10)), (ms(10), ms(10)), (ms(20), ms(10))]
    );
    assert_eq!(report.answers[2].total(), ms(30));
    assert_eq!(report.median(), Some(ms(20)));
    assert_eq!(report.worst(), Some(ms(30)));
    assert_eq!(report.pending, 0);
}

#[test]
fn the_median_of_an_even_count_is_the_mean_of_the_middle_two_and_none_without_answers() {
    let report = Report {
        updates: 0,
        gap: Duration::ZERO,
        pending: 0,
        answers: [1, 7, 3, 5]
            .into_iter()
            .map(|millis| Answer {
                label: Rc::from("k"),
                queued: Duration::ZERO,
                answered: ms(millis),
            })
            .collect(),
    };
    assert_eq!(report.median(), Some(ms(4)));
    assert_eq!(report.worst(), Some(ms(7)));
    let empty = Report {
        answers: Vec::new(),
        ..report
    };
    assert_eq!(empty.median(), None);
    assert_eq!(empty.worst(), None);
}

#[test]
fn reading_starts_counting_afresh_and_keeps_what_is_still_pending() {
    let (clock, mut timings) = timings();
    clock.at(0);
    timings.updated(false);
    clock.at(40);
    timings.updated(false);
    timings.queued(Rc::from("key a"));
    timings.queued(Rc::from("key b"));
    timings.sent();
    let first = timings.read();
    assert_eq!((first.updates, first.gap, first.pending), (2, ms(40), 2));
    clock.at(45);
    timings.updated(false);
    let second = timings.read();
    assert_eq!((second.updates, second.gap, second.pending), (1, ms(0), 2));
    assert_eq!(timings.since_update(), Some(ms(0)));
    clock.at(60);
    assert_eq!(timings.since_update(), Some(ms(15)));
}

#[test]
fn clearing_drops_the_presses_waiting_but_not_the_one_being_answered() {
    let (clock, mut timings) = timings();
    assert_eq!(timings.since_update(), None);
    timings.queued(Rc::from("key a"));
    timings.sent();
    timings.queued(Rc::from("key b"));
    timings.cleared();
    assert_eq!(timings.pending(), 1);
    timings.sent();
    clock.at(5);
    timings.updated(true);
    timings.updated(true);
    let report = timings.read();
    assert_eq!(report.answers.len(), 1);
    assert_eq!(&*report.answers[0].label, "key a");
}
