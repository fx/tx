use std::{
    cell::RefCell,
    collections::BTreeMap,
    net::SocketAddr,
    sync::{Arc, PoisonError, atomic::Ordering},
};

use hyper::{Method, StatusCode};

use crate::{
    Failure,
    capability::{MALFORMED, Outcome},
    chunk::CHUNK_BOUND,
    exchange::{Accepted, Form, Opening, Said, answered},
    gzip::encoded,
    network::{Door, Guests, Network},
    perform::{Post, Tap},
    stop::{Stop, refused_while_stopping},
};

const ENDED: &str = "tx.listen failed: what opened the listener has ended";

pub type Reporter = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    Opening,
    Open,
    Shut,
    Told,
}

struct Entrance {
    door: Door,
    phase: Phase,
}

type Began = (u32, u16, Vec<(String, String)>, String, Option<u64>, bool);

pub(crate) struct Doors {
    network: Arc<Network>,
    reporter: Reporter,
    plugin: String,
    guests: Arc<Guests>,
    entrances: RefCell<BTreeMap<u32, Entrance>>,
    talks: RefCell<BTreeMap<u32, Accepted>>,
}

fn malformed(_: serde_json::Error) -> String {
    MALFORMED.to_owned()
}

fn bodiless(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::NO_CONTENT | StatusCode::RESET_CONTENT | StatusCode::NOT_MODIFIED
    )
}

fn bodied(method: &str, status: StatusCode, form: &Form) -> bool {
    match form {
        Form::Empty(length) => {
            method == Method::HEAD.as_str() && !bodiless(status) && *length != Some(0)
        }
        Form::Whole(_) | Form::Streamed => true,
    }
}

fn formed(method: &str, status: StatusCode, form: &str, length: Option<u64>) -> Option<Form> {
    let head = method == Method::HEAD.as_str();
    let bare = head || bodiless(status);
    match (form, length) {
        ("empty", None | Some(0)) => Some(Form::Empty(length)),
        ("empty", Some(_)) if head => Some(Form::Empty(length)),
        ("whole", Some(length)) if !bare && length > 0 => Some(Form::Whole(length)),
        ("streamed", None) if !bare => Some(Form::Streamed),
        _ => None,
    }
}

fn escaped(text: &str) -> String {
    let mut line = String::new();
    for letter in text.chars() {
        if letter.is_control() {
            line.extend(letter.escape_default());
        } else {
            line.push(letter);
        }
    }
    line
}

impl Doors {
    pub(crate) fn new(network: Arc<Network>, reporter: Reporter, plugin: &str) -> Self {
        Self {
            network,
            reporter,
            plugin: plugin.to_owned(),
            guests: Arc::default(),
            entrances: RefCell::default(),
            talks: RefCell::default(),
        }
    }

    pub(crate) fn serving(&self) -> bool {
        let open = |entrance: &Entrance| entrance.phase <= Phase::Open;
        !self.talks.borrow().is_empty() || self.entrances.borrow().values().any(open)
    }

    pub(crate) fn open(
        &self,
        id: u32,
        address: SocketAddr,
        post: Post,
        stop: Option<&Stop>,
    ) -> Result<(), String> {
        let mut entrances = self.entrances.borrow_mut();
        entrances.retain(|_, entrance| entrance.phase != Phase::Told || !entrance.door.finished());
        let most = self.network.reception().listeners;
        let open = entrances
            .values()
            .filter(|entrance| entrance.phase <= Phase::Open)
            .count();
        if open >= most {
            return Err(format!(
                "tx.listen failed: a plugin has at most {most} listeners at a time"
            ));
        }
        let guests = Arc::clone(&self.guests);
        let door = Door::open(&self.network, id, address, guests, post, stop)?;
        entrances.insert(
            id,
            Entrance {
                door,
                phase: Phase::Opening,
            },
        );
        Ok(())
    }

    pub(crate) fn opened(&self, id: u32, outcome: Outcome, ending: bool) -> Outcome {
        let mut entrances = self.entrances.borrow_mut();
        let entrance = entrances.get_mut(&id).ok_or(ENDED)?;
        let refused = match &outcome {
            Err(_) => None,
            Ok(_) if ending => Some(refused_while_stopping("tx.listen")),
            Ok(_) if entrance.phase != Phase::Opening => Some(ENDED.to_owned()),
            Ok(_) => {
                entrance.phase = Phase::Open;
                return outcome;
            }
        };
        entrance.phase = Phase::Told;
        entrance.door.close();
        refused.map_or(outcome, Err)
    }

    pub(crate) fn shut(&self, id: u32) -> bool {
        self.entrances
            .borrow_mut()
            .get_mut(&id)
            .is_some_and(|entrance| {
                let untold = entrance.phase != Phase::Told;
                entrance.phase = Phase::Told;
                untold
            })
    }

    pub(crate) fn close(&self, json: &str) -> Result<(), String> {
        let id: u32 = serde_json::from_str(json).map_err(malformed)?;
        let mut entrances = self.entrances.borrow_mut();
        entrances.get_mut(&id).into_iter().for_each(|entrance| {
            entrance.phase = Phase::Told;
            entrance.door.close();
        });
        Ok(())
    }

    pub(crate) fn admit(&self, id: u32, ending: bool, open: impl FnMut(Arc<Tap>)) -> bool {
        let accepted = self
            .guests
            .accepting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        let Some(mut accepted) = accepted else {
            return false;
        };
        let admitting = self
            .entrances
            .borrow()
            .get(&accepted.door)
            .is_some_and(|entrance| entrance.phase == Phase::Open);
        if ending || !admitting {
            return false;
        }
        accepted.place = None;
        accepted.tap.clone().into_iter().for_each(open);
        self.talks.borrow_mut().insert(id, accepted);
        true
    }

    pub(crate) fn talking(&self, id: u32) -> bool {
        self.talks.borrow().contains_key(&id)
    }

    pub(crate) fn over(&self, id: u32) -> bool {
        self.talks.borrow_mut().remove(&id).is_some()
    }

    fn say(&self, id: u32, said: Said) {
        let talks = self.talks.borrow();
        let _ = talks.get(&id).map(|talk| talk.said.send(said));
    }

    pub(crate) fn begin(&self, json: &str) -> Result<(), String> {
        let (id, status, headers, form, length, gzip): Began =
            serde_json::from_str(json).map_err(malformed)?;
        let talks = self.talks.borrow();
        let Some(talk) = talks.get(&id) else {
            return Ok(());
        };
        let status = StatusCode::from_u16(status)
            .ok()
            .filter(|status| (200..600).contains(&status.as_u16()))
            .ok_or(MALFORMED)?;
        let form = formed(&talk.method, status, &form, length).ok_or(MALFORMED)?;
        let (mut headers, mut size) = answered(&headers)?;
        let fitting = talk.gzip && bodied(&talk.method, status, &form);
        let gzip = gzip && encoded(&mut headers, &mut size, fitting);
        let _ = talk.said.send(Said::Began(Opening {
            status,
            headers,
            size,
            form,
            gzip,
        }));
        Ok(())
    }

    pub(crate) fn part(&self, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        let (id, more, text): (u32, bool, Option<String>) =
            serde_json::from_str(json).map_err(malformed)?;
        let bytes = match (text, bytes) {
            (Some(text), None) => text.into_bytes(),
            (None, Some(bytes)) => bytes,
            _ => return Err(MALFORMED.to_owned()),
        };
        if bytes.len() > CHUNK_BOUND {
            return Err(MALFORMED.to_owned());
        }
        self.say(id, Said::Part { bytes, more });
        Ok(())
    }

    pub(crate) fn finish(&self, json: &str) -> Result<(), String> {
        self.say(serde_json::from_str(json).map_err(malformed)?, Said::Ended);
        Ok(())
    }

    pub(crate) fn failed(&self, id: u32, failure: &Failure) {
        let talks = self.talks.borrow();
        let Some(talk) = talks
            .get(&id)
            .filter(|talk| !talk.over.load(Ordering::SeqCst))
        else {
            return;
        };
        (self.reporter)(&escaped(&format!(
            "tx: {} could not answer a {} request: {failure}",
            self.plugin, talk.method
        )));
        let _ = talk.said.send(Said::Failed);
    }

    pub(crate) fn end(&self) {
        for entrance in self.entrances.borrow_mut().values_mut() {
            entrance.phase = entrance.phase.max(Phase::Shut);
            entrance.door.end();
        }
        self.guests.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, atomic::AtomicBool};

    use serde_json::json;
    use tokio::sync::{Semaphore, mpsc};

    use super::{Doors, ENDED};
    use crate::{
        Cause, Failure,
        capability::{Delivery, MALFORMED},
        chunk::CHUNK_BOUND,
        exchange::{Accepted, Form, Opening, Said},
        network::{Network, Reception},
        perform::Post,
    };

    fn doors(lines: &Arc<Mutex<Vec<String>>>) -> Doors {
        let heard = Arc::clone(lines);
        Doors::new(
            Arc::new(Network::new(Reception::default())),
            Arc::new(move |line| heard.lock().expect("the lines").push(line.to_owned())),
            "hooks",
        )
    }

    fn accept(doors: &Doors, id: u32, door: u32, over: bool) -> mpsc::UnboundedReceiver<Said> {
        let (said, heard) = mpsc::unbounded_channel();
        doors.guests.accepting.lock().expect("the guests").insert(
            id,
            Accepted {
                door,
                method: String::from("G\u{1b}T"),
                tap: None,
                said,
                over: Arc::new(AtomicBool::new(over)),
                place: None,
                gzip: false,
            },
        );
        heard
    }

    #[test]
    fn what_a_plugin_may_not_ask_is_refused() {
        let doors = doors(&Arc::default());
        assert_eq!(doors.close("null"), Err(MALFORMED.to_owned()));
        assert_eq!(doors.close("4"), Ok(()));
        assert_eq!(doors.begin("[]"), Err(MALFORMED.to_owned()));
        assert_eq!(
            doors.begin("[1, 200, [], \"streamed\", null, true]"),
            Ok(())
        );
        assert_eq!(doors.part("{}", None), Err(MALFORMED.to_owned()));
        assert_eq!(doors.part("[1, false, \"\"]", None), Ok(()));
        assert_eq!(doors.finish("[]"), Err(MALFORMED.to_owned()));
        assert_eq!(doors.finish("1"), Ok(()));
    }

    #[test]
    fn a_request_is_taken_only_while_its_listener_is_open() {
        let doors = doors(&Arc::default());
        let bound = || Ok(Delivery::value(json!([3, "127.0.0.1:1"])));
        assert_eq!(doors.opened(3, bound(), false), Err(ENDED.to_owned()));
        assert!(!doors.shut(3));
        assert!(!doors.admit(9, false, drop));
        drop(accept(&doors, 9, 3, false));
        assert!(!doors.admit(9, false, drop));
        let (post, _arrivals) = Post::detached();
        let address = "127.0.0.1:0".parse().expect("an address");
        doors.open(3, address, post, None).expect("a listener");
        assert!(doors.serving());
        drop(accept(&doors, 9, 3, false));
        assert!(!doors.admit(9, false, drop));
        assert_eq!(doors.opened(3, bound(), false), bound());
        drop(accept(&doors, 9, 3, false));
        assert!(!doors.admit(9, true, drop));
        drop(accept(&doors, 9, 3, false));
        assert!(doors.admit(9, false, drop));
        assert!(doors.talking(9));
        assert!(doors.over(9));
        assert!(!doors.over(9));
        assert!(doors.shut(3));
        assert!(!doors.shut(3));
        assert!(!doors.serving());
    }

    fn opened(doors: &Doors, id: u32) {
        let (post, _arrivals) = Post::detached();
        let address = "127.0.0.1:0".parse().expect("an address");
        doors.open(id, address, post, None).expect("a listener");
        let bound = Ok(Delivery::value(json!([id, "127.0.0.1:1"])));
        assert!(doors.opened(id, bound, false).is_ok());
    }

    #[test]
    fn an_answer_the_host_could_not_frame_is_refused_whatever_the_runtime_says() {
        let doors = doors(&Arc::default());
        opened(&doors, 3);
        let mut heard = accept(&doors, 9, 3, false);
        assert!(doors.admit(9, false, drop));
        let begin = |rest: &str| doors.begin(&format!("[9, {rest}, false]"));
        for refused in [
            r#"99, [], "streamed", null"#,
            r#"199, [], "streamed", null"#,
            r#"600, [], "streamed", null"#,
            r#"200, [], "streamed", 1"#,
            r#"200, [], "whole", null"#,
            r#"200, [], "whole", 0"#,
            r#"200, [], "empty", 1"#,
            r#"200, [], "hooked", null"#,
            r#"204, [], "whole", 1"#,
            r#"205, [], "streamed", null"#,
            r#"304, [], "whole", 1"#,
        ] {
            assert_eq!(begin(refused), Err(MALFORMED.to_owned()), "{refused}");
        }
        for refused in [
            doors.part("[9, false, null]", None),
            doors.part("[9, false, \"a\"]", Some(vec![1])),
            doors.part("[9, false, null]", Some(vec![0; CHUNK_BOUND + 1])),
        ] {
            assert_eq!(refused, Err(MALFORMED.to_owned()));
        }
        assert!(heard.try_recv().is_err());
        assert_eq!(begin(r#"200, [], "empty", null"#), Ok(()));
        assert!(heard.try_recv().is_ok());
        assert_eq!(begin(r#"200, [], "whole", 1"#), Ok(()));
        let answer = heard.try_recv().expect("the answer begins");
        assert!(matches!(
            answer,
            Said::Began(Opening {
                form: Form::Whole(1),
                ..
            })
        ));
        let most = Some(vec![0; CHUNK_BOUND]);
        assert_eq!(doors.part("[9, false, null]", most), Ok(()));
    }

    #[test]
    fn a_request_keeps_its_place_until_the_plugin_has_it_or_never_will() {
        let doors = doors(&Arc::default());
        opened(&doors, 3);
        let places = Arc::new(Semaphore::new(1));
        let queued = |id| {
            drop(accept(&doors, id, 3, true));
            let place = Arc::clone(&places).try_acquire_owned().expect("a place");
            let mut accepting = doors.guests.accepting.lock().expect("the guests");
            accepting.get_mut(&id).expect("the request").place = Some(Arc::new(place));
        };
        queued(9);
        assert_eq!(places.available_permits(), 0);
        assert!(doors.admit(9, false, drop));
        assert!(doors.talking(9));
        assert_eq!(places.available_permits(), 1);
        queued(10);
        assert!(!doors.admit(10, true, drop));
        assert_eq!(places.available_permits(), 1);
        queued(11);
        doors.end();
        assert_eq!(places.available_permits(), 1);
    }

    #[test]
    fn a_failure_is_one_line_unless_the_client_has_left() {
        let lines = Arc::default();
        let doors = doors(&lines);
        opened(&doors, 3);
        let failure = Failure::new(Cause::Exception, "one\ntwo\u{9b}");
        doors.failed(9, &failure);
        drop(accept(&doors, 9, 3, true));
        assert!(doors.admit(9, false, drop));
        doors.failed(9, &failure);
        assert_eq!(*lines.lock().expect("the lines"), Vec::<String>::new());
        drop(accept(&doors, 8, 3, false));
        assert!(doors.admit(8, false, drop));
        doors.failed(8, &failure);
        assert_eq!(
            *lines.lock().expect("the lines"),
            [format!(
                "tx: hooks could not answer a G\\u{{1b}}T request: {}",
                failure
                    .to_string()
                    .replace('\n', "\\n")
                    .replace('\u{9b}', "\\u{9b}")
            )]
        );
    }
}
