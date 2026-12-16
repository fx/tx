use std::{cell::Cell, ffi::OsStr, rc::Rc, time::Duration};

use tx_ui::{Clock, TRACE, TRACE_PERIOD, Trace, traced};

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

fn trace() -> (Rc<Set>, Trace) {
    let clock = Rc::new(Set::default());
    let trace = Trace::new(Rc::clone(&clock) as Rc<dyn Clock>);
    (clock, trace)
}

fn frame(clock: &Set, trace: &mut Trace, from: u64, to: u64) {
    clock.at(from);
    trace.preparing();
    clock.at(to);
    trace.prepared();
}

#[test]
fn tracing_is_on_only_when_the_variable_is_exactly_one() {
    assert_eq!(TRACE, "TX_TRACE");
    assert_eq!(TRACE_PERIOD, Duration::from_secs(1));
    assert!(traced(Some(OsStr::new("1"))));
    for value in ["0", "", "true", "yes", " 1", "1 ", "01", "2"] {
        assert!(!traced(Some(OsStr::new(value))), "{value:?}");
    }
    assert!(!traced(None));
}

#[test]
fn a_second_with_frames_and_keys_is_one_line() {
    let (clock, mut trace) = trace();
    clock.at(100);
    trace.queued();
    trace.sent();
    clock.at(110);
    trace.updated(false);
    clock.at(120);
    trace.updated(true);
    assert_eq!(trace.waiting(), 1);
    frame(&clock, &mut trace, 124, 130);
    assert_eq!(trace.waiting(), 0);
    clock.at(400);
    trace.queued();
    trace.queued();
    trace.sent();
    clock.at(410);
    trace.updated(true);
    trace.sent();
    frame(&clock, &mut trace, 412, 416);
    clock.at(430);
    trace.updated(true);
    frame(&clock, &mut trace, 440, 450);
    assert_eq!(trace.line(), None);
    clock.at(1000);
    assert_eq!(
        trace.line().as_deref(),
        Some(
            "tx: trace: frames 3 (prepare avg 6.7 ms, max 10.0 ms), updates 4, keys 3 (to frame avg 32.0 ms, max 50.0 ms), waiting 0"
        )
    );
    assert_eq!(trace.line(), None);
}

#[test]
fn a_second_with_no_frame_writes_nothing_and_starts_afresh() {
    let (clock, mut trace) = trace();
    clock.at(200);
    trace.updated(false);
    trace.queued();
    trace.sent();
    clock.at(1000);
    assert_eq!(trace.line(), None);
    clock.at(1500);
    frame(&clock, &mut trace, 1500, 1502);
    assert_eq!(trace.line(), None);
    clock.at(2000);
    assert_eq!(
        trace.line().as_deref(),
        Some("tx: trace: frames 1 (prepare avg 2.0 ms, max 2.0 ms), updates 0, keys 0, waiting 1")
    );
    clock.at(3000);
    assert_eq!(trace.line(), None);
}

#[test]
fn keys_still_waiting_are_counted_until_a_frame_shows_their_answer() {
    let (clock, mut trace) = trace();
    for _ in 0..3 {
        trace.queued();
    }
    trace.sent();
    clock.at(50);
    trace.updated(true);
    trace.sent();
    assert_eq!(trace.waiting(), 3);
    frame(&clock, &mut trace, 60, 60);
    assert_eq!(trace.waiting(), 2);
    clock.at(1000);
    assert_eq!(
        trace.line().as_deref(),
        Some(
            "tx: trace: frames 1 (prepare avg 0.0 ms, max 0.0 ms), updates 1, keys 1 (to frame avg 60.0 ms, max 60.0 ms), waiting 2"
        )
    );
    trace.cleared();
    assert_eq!(trace.waiting(), 1);
}

#[test]
fn a_frame_prepared_without_being_begun_takes_no_time() {
    let (clock, mut trace) = trace();
    clock.at(500);
    trace.prepared();
    clock.at(1000);
    assert_eq!(
        trace.line().as_deref(),
        Some("tx: trace: frames 1 (prepare avg 0.0 ms, max 0.0 ms), updates 0, keys 0, waiting 0")
    );
}
