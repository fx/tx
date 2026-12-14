use std::{collections::BTreeMap, time::Duration};

use serde_json::Value;

use super::{Act, Dialog, Look, Outcome, Space};
use crate::{Drawing, Interactive, Invalid, Nodes, description::kind};

#[derive(Clone, Debug, PartialEq)]
pub enum NodeEvent {
    Submit { id: String, result: Value },
    Cancel { id: String },
}

impl NodeEvent {
    #[must_use]
    pub fn to_value(&self) -> Value {
        match self {
            Self::Submit { id, result } => {
                serde_json::json!({ "id": id, "result": result, "type": "submit" })
            }
            Self::Cancel { id } => serde_json::json!({ "id": id, "type": "cancel" }),
        }
    }

    fn of(id: &str, outcome: Outcome) -> Self {
        match outcome {
            Outcome::Submit(result) => Self::Submit {
                id: id.to_owned(),
                result,
            },
            Outcome::Cancel => Self::Cancel { id: id.to_owned() },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Passed,
    Consumed,
    Settled(NodeEvent),
}

#[derive(Debug)]
struct Held {
    kind: String,
    request: Value,
    dialog: Dialog,
    focus: bool,
    hints: bool,
    done: bool,
}

impl Held {
    fn look(&self, now: Duration) -> Look {
        Look {
            hints: self.hints,
            focused: self.focus && !self.done,
            now,
        }
    }
}

#[derive(Debug, Default)]
pub struct Dialogs {
    held: BTreeMap<String, Held>,
}

fn invalid(node: &Interactive, reason: String) -> Invalid {
    Invalid {
        path: node.path.clone(),
        reason,
    }
}

impl Dialogs {
    pub fn describe(&mut self, nodes: &[&Interactive], now: Duration) -> Result<(), Invalid> {
        let mut held = BTreeMap::new();
        for node in nodes {
            let request =
                node.members.get("request").cloned().ok_or_else(|| {
                    invalid(node, format!("is a {} node without request", node.kind))
                })?;
            let hints = match node.members.get("keyHints") {
                None => true,
                Some(Value::Bool(hints)) => *hints,
                Some(other) => {
                    return Err(invalid(
                        node,
                        format!("has keyHints {}, not a boolean", kind(other)),
                    ));
                }
            };
            let kept = self
                .held
                .remove(&node.id)
                .filter(|old| old.kind == node.kind && old.request == request);
            let (dialog, done) = if let Some(old) = kept {
                (old.dialog, old.done)
            } else {
                let dialog = Dialog::open(&node.kind, &request, now)
                    .map_err(|reason| invalid(node, format!("has an invalid request: {reason}")))?;
                (dialog, false)
            };
            held.insert(
                node.id.clone(),
                Held {
                    kind: node.kind.clone(),
                    request,
                    dialog,
                    focus: node.focus,
                    hints,
                    done,
                },
            );
        }
        self.held = held;
        Ok(())
    }

    pub fn offer(&mut self, node: &Interactive, act: &Act, now: Duration) -> Answer {
        if let Some(held) = self
            .held
            .get_mut(&node.id)
            .filter(|held| !held.done && held.dialog.consumes(act))
        {
            return match held.dialog.act(act, now) {
                Some(outcome) => {
                    held.done = true;
                    Answer::Settled(NodeEvent::of(&node.id, outcome))
                }
                None => Answer::Consumed,
            };
        }
        Answer::Passed
    }

    pub fn tick(&mut self, now: Duration) -> Vec<NodeEvent> {
        let mut events = Vec::new();
        for (id, held) in &mut self.held {
            if let Some(outcome) = held.dialog.tick(now) {
                held.done = true;
                events.push(NodeEvent::of(id, outcome));
            }
        }
        events
    }

    pub fn settles(&self) -> Option<Duration> {
        self.held
            .values()
            .filter_map(|held| held.dialog.settles())
            .min()
    }

    pub fn due(&self, now: Duration) -> Vec<Duration> {
        self.held
            .values()
            .filter(|held| !held.done)
            .filter_map(|held| held.dialog.due(held.look(now)))
            .collect()
    }

    pub fn at(&self, now: Duration) -> Drawn<'_> {
        Drawn { dialogs: self, now }
    }
}

pub struct Drawn<'a> {
    dialogs: &'a Dialogs,
    now: Duration,
}

impl Nodes for Drawn<'_> {
    fn measure(&self, node: &Interactive) -> (u32, u32) {
        self.dialogs
            .held
            .get(&node.id)
            .map_or((0, 0), |held| held.dialog.measure(held.look(self.now)))
    }

    fn draw(&self, node: &Interactive, width: u32, height: u32) -> Drawing {
        self.dialogs
            .held
            .get(&node.id)
            .map_or_else(Drawing::default, |held| {
                held.dialog
                    .draw(Space { width, height }, held.look(self.now))
            })
    }

    fn now(&self) -> Duration {
        self.now
    }
}
