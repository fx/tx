use std::collections::{BTreeMap, VecDeque};

use serde_json::{Map, Value, json};

use crate::capability::{Completion, Delivery, Outcome, UNKNOWN};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    Once,
    #[cfg(not(target_family = "wasm"))]
    Bound,
    #[cfg(not(target_family = "wasm"))]
    Request,
    #[cfg(not(target_family = "wasm"))]
    Next,
    #[cfg(not(target_family = "wasm"))]
    Take,
    #[cfg(not(target_family = "wasm"))]
    Over,
    #[cfg(not(target_family = "wasm"))]
    Door,
    Opened,
    Shut,
    Part,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Arrival {
    pub(crate) completion: Completion,
    pub(crate) flow: Flow,
}

impl Arrival {
    pub(crate) fn new(id: u32, flow: Flow, outcome: Outcome) -> Self {
        Self {
            completion: Completion { id, outcome },
            flow,
        }
    }
}

pub(crate) fn opened(status: u16, headers: Vec<(String, String)>) -> Delivery {
    let headers: Map<String, Value> = headers
        .into_iter()
        .map(|(name, value)| (name, Value::from(value)))
        .collect();
    Delivery::value(json!({ "status": status, "headers": headers }))
}

pub(crate) fn ended() -> Delivery {
    Delivery::value(json!({ "end": true }))
}

pub(crate) trait Tapped {
    fn failed(&self) -> bool;
}

struct Running<T> {
    tap: T,
    given: u64,
    parts: u64,
}

pub(crate) struct Arrivals<T> {
    holding: bool,
    chunked: bool,
    held: VecDeque<Arrival>,
    gathered: VecDeque<Arrival>,
    open: BTreeMap<u32, Running<T>>,
}

impl<T> Default for Arrivals<T> {
    fn default() -> Self {
        Self {
            holding: false,
            chunked: false,
            held: VecDeque::new(),
            gathered: VecDeque::new(),
            open: BTreeMap::new(),
        }
    }
}

impl<T: Tapped> Arrivals<T> {
    pub(crate) fn open(&mut self, id: u32, tap: T) {
        self.open.insert(
            id,
            Running {
                tap,
                given: 0,
                parts: 0,
            },
        );
    }

    pub(crate) fn credit(&mut self, id: u32, bytes: u64) -> Result<Option<&T>, String> {
        let Some(running) = self.open.get_mut(&id) else {
            return Ok(None);
        };
        let parts = running.parts.checked_sub(1).ok_or(UNKNOWN)?;
        running.given = running.given.checked_sub(bytes).ok_or(UNKNOWN)?;
        running.parts = parts;
        Ok(Some(&running.tap))
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn streaming(&self) -> bool {
        !self.open.is_empty()
    }

    pub(crate) fn close(&mut self, id: u32) -> Option<T> {
        self.held.retain(|arrival| arrival.completion.id != id);
        self.open.remove(&id).map(|running| running.tap)
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn whole(&self, id: u32) -> bool {
        self.held
            .iter()
            .find(|arrival| arrival.completion.id == id)
            .is_some_and(|arrival| {
                arrival.flow == Flow::Ended && arrival.completion.outcome.is_ok()
            })
    }

    pub(crate) fn clear(&mut self) -> Vec<T> {
        self.held.clear();
        self.gathered.clear();
        std::mem::take(&mut self.open)
            .into_values()
            .map(|running| running.tap)
            .collect()
    }

    pub(crate) fn gather(&mut self, queued: impl IntoIterator<Item = Arrival>) {
        self.gathered.extend(queued);
    }

    pub(crate) fn hold(&mut self, holding: bool) {
        self.holding = holding;
    }

    pub(crate) fn chunked(&mut self) -> bool {
        std::mem::take(&mut self.chunked)
    }

    fn admitted(&mut self, arrival: Arrival) -> Option<Arrival> {
        let id = arrival.completion.id;
        match arrival.flow {
            Flow::Once => return Some(arrival),
            #[cfg(not(target_family = "wasm"))]
            Flow::Bound | Flow::Request | Flow::Next | Flow::Take | Flow::Over | Flow::Door => {
                return Some(arrival);
            }
            Flow::Opened => {
                self.open.get(&id)?;
            }
            Flow::Part => {
                let running = self.open.get_mut(&id);
                let running = running.filter(|running| !running.tap.failed())?;
                let delivery = arrival.completion.outcome.as_ref().ok();
                let bytes = delivery.and_then(|delivery| delivery.bytes.as_deref());
                let length = bytes.map_or(0, <[u8]>::len);
                running.given += u64::try_from(length).unwrap_or(0);
                running.parts += 1;
            }
            Flow::Shut | Flow::Ended => {
                self.open.remove(&id)?;
            }
        }
        self.chunked |= arrival.flow == Flow::Part;
        Some(arrival)
    }

    pub(crate) fn next(&mut self, fresh: &mut dyn FnMut() -> Option<Arrival>) -> Option<Arrival> {
        if !self.holding {
            while let Some(arrival) = self.held.pop_front() {
                if let Some(admitted) = self.admitted(arrival) {
                    return Some(admitted);
                }
            }
        }
        while let Some(arrival) = self.gathered.pop_front().or_else(&mut *fresh) {
            let later = matches!(arrival.flow, Flow::Part | Flow::Ended);
            if later && !self.open.contains_key(&arrival.completion.id) {
                continue;
            }
            if later && (self.holding || !self.held.is_empty()) {
                self.held.push_back(arrival);
                continue;
            }
            if let Some(admitted) = self.admitted(arrival) {
                return Some(admitted);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, collections::VecDeque, rc::Rc};

    use serde_json::json;

    use super::{Arrival, Arrivals, Flow, Tapped, ended, opened};
    use crate::capability::{Delivery, UNKNOWN};

    impl Tapped for () {
        fn failed(&self) -> bool {
            false
        }
    }

    impl Tapped for &str {
        fn failed(&self) -> bool {
            false
        }
    }

    impl Tapped for Rc<Cell<bool>> {
        fn failed(&self) -> bool {
            self.get()
        }
    }

    fn arrival(id: u32, flow: Flow) -> Arrival {
        Arrival::new(id, flow, Ok(Delivery::value(json!(id))))
    }

    fn drained<T: Tapped>(arrivals: &mut Arrivals<T>, fresh: Vec<Arrival>) -> Vec<(u32, Flow)> {
        let mut fresh: VecDeque<Arrival> = fresh.into();
        let mut taken = Vec::new();
        while let Some(arrival) = arrivals.next(&mut || fresh.pop_front()) {
            taken.push((arrival.completion.id, arrival.flow));
        }
        taken
    }

    #[test]
    fn chunks_are_held_while_holding_and_delivered_in_order_after() {
        let mut arrivals = Arrivals::default();
        arrivals.open(1, ());
        arrivals.hold(true);
        let taken = drained(
            &mut arrivals,
            vec![
                arrival(1, Flow::Opened),
                arrival(1, Flow::Part),
                arrival(2, Flow::Once),
                arrival(1, Flow::Ended),
            ],
        );
        assert_eq!(taken, [(1, Flow::Opened), (2, Flow::Once)]);
        assert!(!arrivals.chunked());
        assert!(arrivals.streaming());
        arrivals.hold(false);
        let taken = drained(&mut arrivals, vec![arrival(3, Flow::Once)]);
        assert_eq!(taken, [(1, Flow::Part), (1, Flow::Ended), (3, Flow::Once)]);
        assert!(arrivals.chunked());
        assert!(!arrivals.chunked());
        assert!(!arrivals.streaming());
    }

    #[test]
    fn a_chunk_that_arrives_behind_held_ones_waits_its_turn() {
        let mut arrivals = Arrivals::default();
        arrivals.open(1, ());
        arrivals.hold(true);
        assert_eq!(
            drained(&mut arrivals, vec![arrival(1, Flow::Part)]),
            [] as [(u32, Flow); 0]
        );
        arrivals.hold(false);
        let mut fresh: VecDeque<Arrival> = vec![arrival(1, Flow::Ended)].into();
        let first = arrivals.next(&mut || None);
        assert_eq!(first.map(|arrival| arrival.flow), Some(Flow::Part));
        arrivals.hold(true);
        assert_eq!(arrivals.next(&mut || fresh.pop_front()), None);
        arrivals.hold(false);
        let last = arrivals.next(&mut || None).map(|arrival| arrival.flow);
        assert_eq!(last, Some(Flow::Ended));
    }

    #[test]
    fn what_was_gathered_comes_first_and_alone_when_nothing_fresh_is_taken() {
        let mut arrivals = Arrivals::default();
        arrivals.open(1, "tap");
        let mut queued: VecDeque<Arrival> =
            vec![arrival(1, Flow::Part), arrival(2, Flow::Once)].into();
        arrivals.gather(queued.drain(..));
        queued.push_back(arrival(3, Flow::Once));
        assert_eq!(
            drained(&mut arrivals, Vec::new()),
            [(1, Flow::Part), (2, Flow::Once)]
        );
        arrivals.gather(queued.drain(..));
        assert_eq!(
            drained(&mut arrivals, vec![arrival(4, Flow::Once)]),
            [(3, Flow::Once), (4, Flow::Once)]
        );
        queued.push_back(arrival(1, Flow::Part));
        arrivals.gather(queued.drain(..));
        assert_eq!(arrivals.clear(), ["tap"]);
        assert_eq!(drained(&mut arrivals, Vec::new()), [] as [(u32, Flow); 0]);
    }

    #[test]
    fn chunks_a_failure_overtook_are_dropped_wherever_they_wait_and_no_others() {
        let mut arrivals = Arrivals::default();
        let failed = Rc::new(Cell::new(false));
        arrivals.open(1, Rc::clone(&failed));
        arrivals.open(2, Rc::default());
        arrivals.hold(true);
        let held = vec![arrival(1, Flow::Part), arrival(2, Flow::Part)];
        assert_eq!(drained(&mut arrivals, held), [] as [(u32, Flow); 0]);
        arrivals.hold(false);
        arrivals.gather([arrival(1, Flow::Part), arrival(2, Flow::Part)]);
        failed.set(true);
        let fresh = vec![
            arrival(1, Flow::Part),
            arrival(2, Flow::Part),
            arrival(1, Flow::Ended),
            arrival(2, Flow::Ended),
        ];
        assert_eq!(
            drained(&mut arrivals, fresh),
            [
                (2, Flow::Part),
                (2, Flow::Part),
                (2, Flow::Part),
                (1, Flow::Ended),
                (2, Flow::Ended),
            ]
        );
    }

    #[test]
    fn a_held_chunk_behind_the_end_of_its_stream_is_dropped() {
        let mut arrivals = Arrivals::default();
        arrivals.open(1, ());
        arrivals.hold(true);
        let held = vec![
            arrival(1, Flow::Part),
            arrival(1, Flow::Ended),
            arrival(1, Flow::Part),
        ];
        assert_eq!(drained(&mut arrivals, held), [] as [(u32, Flow); 0]);
        arrivals.hold(false);
        let fresh = vec![
            arrival(1, Flow::Part),
            arrival(1, Flow::Opened),
            arrival(2, Flow::Once),
        ];
        let taken = drained(&mut arrivals, fresh);
        assert_eq!(taken, [(1, Flow::Part), (1, Flow::Ended), (2, Flow::Once)]);
    }

    #[test]
    fn no_more_is_taken_than_was_given() {
        let mut arrivals = Arrivals::default();
        arrivals.open(1, "tap");
        let part = |length| {
            let delivery = Delivery {
                bytes: Some(vec![0; length]),
                ..Delivery::value(json!({}))
            };
            Arrival::new(1, Flow::Part, Ok(delivery))
        };
        arrivals.hold(true);
        assert_eq!(arrivals.next(&mut || None), None);
        arrivals.gather([part(3), part(4)]);
        assert_eq!(arrivals.next(&mut || None), None);
        assert_eq!(arrivals.credit(1, 1), Err(UNKNOWN.to_owned()));
        arrivals.hold(false);
        assert!(arrivals.next(&mut || None).is_some());
        assert_eq!(arrivals.credit(1, 4), Err(UNKNOWN.to_owned()));
        assert_eq!(arrivals.credit(1, 2), Ok(Some(&"tap")));
        assert_eq!(arrivals.credit(1, 2), Err(UNKNOWN.to_owned()));
        assert!(arrivals.next(&mut || None).is_some());
        assert_eq!(arrivals.credit(1, 5), Ok(Some(&"tap")));
        assert_eq!(arrivals.credit(1, 0), Err(UNKNOWN.to_owned()));
        assert_eq!(arrivals.credit(2, 1), Ok(None));
    }

    #[test]
    fn a_stream_is_whole_when_only_its_end_is_held() {
        let mut arrivals = Arrivals::default();
        for id in 1..=4 {
            arrivals.open(id, ());
        }
        arrivals.hold(true);
        let held = vec![
            arrival(1, Flow::Ended),
            arrival(2, Flow::Part),
            arrival(2, Flow::Ended),
            Arrival::new(3, Flow::Ended, Err(String::from("cut short"))),
        ];
        assert_eq!(drained(&mut arrivals, held), [] as [(u32, Flow); 0]);
        let whole: Vec<bool> = (1..=4).map(|id| arrivals.whole(id)).collect();
        assert_eq!(whole, [true, false, false, false]);
    }

    #[test]
    fn a_closed_stream_delivers_nothing_more() {
        let mut arrivals = Arrivals::default();
        arrivals.open(1, "tap");
        arrivals.open(2, "other");
        assert_eq!(arrivals.credit(1, 0), Err(UNKNOWN.to_owned()));
        arrivals.hold(true);
        assert_eq!(
            drained(&mut arrivals, vec![arrival(1, Flow::Part)]),
            [] as [(u32, Flow); 0]
        );
        assert_eq!(arrivals.close(1), Some("tap"));
        assert_eq!(arrivals.close(1), None);
        assert_eq!(arrivals.credit(1, 0), Ok(None));
        arrivals.hold(false);
        let taken = drained(
            &mut arrivals,
            vec![
                arrival(1, Flow::Part),
                arrival(1, Flow::Ended),
                arrival(1, Flow::Opened),
                arrival(2, Flow::Shut),
                arrival(2, Flow::Shut),
            ],
        );
        assert_eq!(taken, [(2, Flow::Shut)]);
        arrivals.open(3, "third");
        arrivals.hold(true);
        assert_eq!(
            drained(&mut arrivals, vec![arrival(3, Flow::Part)]),
            [] as [(u32, Flow); 0]
        );
        assert_eq!(arrivals.clear(), ["third"]);
        arrivals.hold(false);
        assert_eq!(drained(&mut arrivals, Vec::new()), [] as [(u32, Flow); 0]);
    }

    #[test]
    fn the_headers_and_the_end_are_plain_values() {
        assert_eq!(
            opened(200, vec![(String::from("a"), String::from("b"))]),
            Delivery::value(json!({ "status": 200, "headers": { "a": "b" } }))
        );
        assert_eq!(ended(), Delivery::value(json!({ "end": true })));
    }
}
