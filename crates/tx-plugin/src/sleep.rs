use std::{collections::BTreeMap, time::Duration};

use serde_json::Value;

use crate::capability::{Completion, Delivery, UNKNOWN};

pub const SHORTEST_SLEEP: Duration = Duration::from_millis(16);

pub trait Clock {
    fn now(&self) -> Duration;
}

#[derive(Debug, Default)]
pub(crate) struct Sleeps {
    pending: BTreeMap<(Duration, u64), u32>,
    made: u64,
}

fn asked(json: &str) -> Result<Duration, String> {
    let milliseconds = serde_json::from_str::<f64>(json)
        .ok()
        .filter(|milliseconds| milliseconds.is_finite())
        .ok_or_else(|| UNKNOWN.to_owned())?;
    if milliseconds <= 0.0 {
        return Ok(SHORTEST_SLEEP);
    }
    let wanted = Duration::try_from_secs_f64(milliseconds / 1000.0).unwrap_or(Duration::MAX);
    Ok(wanted.max(SHORTEST_SLEEP))
}

impl Sleeps {
    pub(crate) fn sleep(&mut self, id: u32, json: &str, now: Duration) -> Result<(), String> {
        let deadline = now.saturating_add(asked(json)?);
        self.made += 1;
        self.pending.insert((deadline, self.made), id);
        Ok(())
    }

    pub(crate) fn due(&mut self, now: Duration) -> Option<Completion> {
        let entry = self.pending.first_entry()?;
        if entry.key().0 > now {
            return None;
        }
        Some(Completion {
            id: entry.remove(),
            outcome: Ok(Delivery::value(Value::Null)),
        })
    }

    pub(crate) fn until(&self, now: Duration) -> Option<Duration> {
        self.pending
            .keys()
            .next()
            .map(|(deadline, _)| deadline.saturating_sub(now))
    }

    pub(crate) fn clear(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{SHORTEST_SLEEP, Sleeps};
    use crate::capability::{Delivery, UNKNOWN};

    fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn resolved(sleeps: &mut Sleeps, now: Duration) -> Vec<u32> {
        std::iter::from_fn(|| sleeps.due(now))
            .map(|completion| {
                assert_eq!(
                    completion.outcome,
                    Ok(Delivery::value(serde_json::Value::Null))
                );
                completion.id
            })
            .collect()
    }

    #[test]
    fn a_sleep_resolves_no_sooner_than_asked() {
        let mut sleeps = Sleeps::default();
        assert_eq!(sleeps.sleep(1, "1000", ms(500)), Ok(()));
        assert!(sleeps.until(Duration::ZERO).is_some());
        assert_eq!(sleeps.until(ms(500)), Some(ms(1000)));
        assert_eq!(resolved(&mut sleeps, ms(1499)), Vec::<u32>::new());
        assert_eq!(sleeps.until(ms(1499)), Some(ms(1)));
        assert_eq!(sleeps.until(ms(2000)), Some(Duration::ZERO));
        assert_eq!(resolved(&mut sleeps, ms(1500)), [1]);
        assert_eq!(sleeps.until(Duration::ZERO), None);
        assert_eq!(sleeps.until(ms(1500)), None);
    }

    #[test]
    fn a_sleep_shorter_than_the_floor_sleeps_the_floor() {
        let mut sleeps = Sleeps::default();
        for (id, json) in [(1, "0"), (2, "-5"), (3, "-0"), (4, "15.9"), (5, "16")] {
            assert_eq!(sleeps.sleep(id, json, Duration::ZERO), Ok(()));
        }
        assert_eq!(sleeps.until(Duration::ZERO), Some(SHORTEST_SLEEP));
        assert_eq!(
            resolved(
                &mut sleeps,
                SHORTEST_SLEEP.saturating_sub(Duration::from_nanos(1))
            ),
            Vec::<u32>::new()
        );
        assert_eq!(resolved(&mut sleeps, SHORTEST_SLEEP), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_sleep_that_is_not_a_finite_number_of_milliseconds_is_refused() {
        let mut sleeps = Sleeps::default();
        for json in ["null", "\"10\"", "1e400", "not json", "[1]"] {
            assert_eq!(
                sleeps.sleep(1, json, Duration::ZERO),
                Err(UNKNOWN.to_owned()),
                "{json}"
            );
        }
        assert_eq!(sleeps.until(Duration::ZERO), None);
    }

    #[test]
    fn sleeps_resolve_by_deadline_and_then_in_the_order_they_were_made() {
        let mut sleeps = Sleeps::default();
        assert_eq!(sleeps.sleep(1, "300", Duration::ZERO), Ok(()));
        assert_eq!(sleeps.sleep(2, "100", Duration::ZERO), Ok(()));
        assert_eq!(sleeps.sleep(3, "200", ms(100)), Ok(()));
        assert_eq!(sleeps.sleep(4, "100", Duration::ZERO), Ok(()));
        assert_eq!(resolved(&mut sleeps, ms(100)), [2, 4]);
        assert_eq!(resolved(&mut sleeps, ms(1000)), [1, 3]);
    }

    #[test]
    fn a_sleep_too_long_to_measure_never_comes_due() {
        let mut sleeps = Sleeps::default();
        assert_eq!(sleeps.sleep(1, "1e300", ms(5)), Ok(()));
        assert_eq!(
            sleeps.until(ms(5)),
            Some(Duration::MAX.saturating_sub(ms(5)))
        );
        assert_eq!(resolved(&mut sleeps, ms(1_000_000)), Vec::<u32>::new());
    }

    #[test]
    fn clearing_drops_every_pending_sleep() {
        let mut sleeps = Sleeps::default();
        assert_eq!(sleeps.sleep(1, "20", Duration::ZERO), Ok(()));
        assert_eq!(sleeps.sleep(2, "40", Duration::ZERO), Ok(()));
        sleeps.clear();
        assert_eq!(sleeps.until(Duration::ZERO), None);
        assert_eq!(resolved(&mut sleeps, ms(1000)), Vec::<u32>::new());
    }
}
