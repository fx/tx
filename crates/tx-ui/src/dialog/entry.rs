use std::time::Duration;

use serde_json::Value;

use super::{
    Act, Look, Outcome, Space, next_blink, on,
    request::InputRequest,
    text::{Line, end, fitted, run, runs_width},
};
use crate::{Drawing, Run, Variable, width};

pub const NARROWEST: u32 = 20;
pub const CARET: &str = "█";
const SUBMIT_CANCEL: &str = "Enter submit · Esc cancel";
const SUBMIT_BACK: &str = "Enter submit · Esc back";

pub struct Glyphs {
    pub open: &'static str,
    pub close: &'static str,
    pub base: &'static str,
    pub end: &'static str,
    pub fill: &'static str,
    pub side: &'static str,
}

pub const DOUBLE: Glyphs = Glyphs {
    open: "╔",
    close: "╗",
    base: "╚",
    end: "╝",
    fill: "═",
    side: "║",
};

pub const SINGLE: Glyphs = Glyphs {
    open: "┌",
    close: "┐",
    base: "└",
    end: "┘",
    fill: "─",
    side: "│",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    Cancel,
    Back,
}

pub fn columns(space: Space) -> u32 {
    space.width.max(NARROWEST)
}

pub fn inner(width: u32) -> u32 {
    width.saturating_sub(4).max(1)
}

pub fn edge_room(width: u32, held: u32) -> u32 {
    width.saturating_sub(3 + held)
}

pub fn panel_width(title: &str, content: u32, edges: u32, columns: u32) -> u32 {
    let for_content = (width(title) + 2).max(content) + 4;
    (for_content.max(edges + 3)).min(columns)
}

pub fn caret(shown: bool) -> &'static str {
    if shown { CARET } else { " " }
}

pub struct Edge<'a> {
    pub open: &'a str,
    pub close: &'a str,
    pub fill: &'a str,
    pub left: Vec<Run>,
    pub right: Vec<Run>,
    pub reserve: u32,
    pub tail: bool,
}

pub fn edge(width: u32, edge: Edge<'_>) -> Vec<Run> {
    let middle = width.saturating_sub(2);
    let right = runs_width(&edge.right);
    let held = edge.reserve.max(right);
    let cut = fitted(edge.left, edge_room(width, held), edge.tail);
    let gap = middle.saturating_sub(1 + runs_width(&cut) + held);
    let mut runs = vec![run(
        format!("{}{}", edge.open, edge.fill.repeat(middle.min(1) as usize)),
        Variable::Chrome,
    )];
    runs.extend(cut);
    runs.push(run(edge.fill.repeat(gap as usize), Variable::Chrome));
    runs.push(run(
        edge.fill.repeat((held - right) as usize),
        Variable::Chrome,
    ));
    runs.extend(edge.right);
    runs.push(run(edge.close, Variable::Chrome));
    runs
}

pub fn title(text: &str, width: u32, held: u32) -> Vec<Run> {
    vec![
        run(" ", Variable::Chrome),
        run(
            end(text, edge_room(width, held).saturating_sub(2)),
            Variable::Chrome,
        ),
        run(" ", Variable::Chrome),
    ]
}

pub fn framed(glyphs: &Glyphs, width: u32, content: Vec<Run>, tail: bool) -> Vec<Run> {
    let inner = inner(width);
    let fitted = fitted(content, inner, tail);
    let padding = inner.saturating_sub(runs_width(&fitted));
    let mut runs = vec![
        run(glyphs.side, Variable::Chrome),
        run(" ", Variable::Content),
    ];
    runs.extend(fitted);
    runs.push(run(" ".repeat(padding as usize), Variable::Content));
    runs.push(run(" ", Variable::Content));
    runs.push(run(glyphs.side, Variable::Chrome));
    runs
}

pub fn hint(text: &str, width: u32, columns: u32) -> Vec<Run> {
    let laid = width.max(crate::width(text) + 1).min(columns);
    vec![
        run(" ", Variable::Content),
        run(end(text, laid.saturating_sub(1)), Variable::Chrome),
    ]
}

pub fn panel(
    message: &str,
    line: &Line,
    caret_shown: bool,
    escape: Escape,
    space: Space,
    hints: bool,
) -> Drawing {
    let columns = columns(space);
    let entered = format!("{}{}", line.text, caret(caret_shown));
    let width = panel_width(message, crate::width(&entered), 0, columns);
    let mut rows = vec![
        edge(
            width,
            Edge {
                open: SINGLE.open,
                close: SINGLE.close,
                fill: SINGLE.fill,
                left: title(message, width, 0),
                right: Vec::new(),
                reserve: 0,
                tail: false,
            },
        ),
        framed(&SINGLE, width, vec![run(entered, Variable::Content)], true),
        edge(
            width,
            Edge {
                open: SINGLE.base,
                close: SINGLE.end,
                fill: SINGLE.fill,
                left: Vec::new(),
                right: Vec::new(),
                reserve: 0,
                tail: false,
            },
        ),
    ];
    if hints {
        let wording = match escape {
            Escape::Cancel => SUBMIT_CANCEL,
            Escape::Back => SUBMIT_BACK,
        };
        rows.push(hint(wording, width, columns));
    }
    Drawing { rows }
}

pub fn edit(line: &mut Line, act: &Act) -> bool {
    match act {
        Act::Backspace => line.backspace(),
        other => other.typed().is_some_and(|typed| line.typed(typed)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    message: String,
    line: Line,
    epoch: Duration,
    pub settled: bool,
}

impl Input {
    pub fn new(request: &InputRequest, now: Duration) -> Self {
        Self {
            message: request.message.clone(),
            line: Line::new(&request.initial),
            epoch: now,
            settled: false,
        }
    }

    pub fn consumes(act: &Act) -> bool {
        matches!(
            act,
            Act::Enter | Act::Escape | Act::Backspace | Act::Space | Act::Type(_) | Act::Paste(_)
        )
    }

    pub fn act(&mut self, act: &Act, now: Duration) -> Option<Outcome> {
        if self.settled {
            return None;
        }
        self.epoch = now;
        match act {
            Act::Enter => {
                self.settled = true;
                Some(Outcome::Submit(Value::from(self.line.text.clone())))
            }
            Act::Escape => {
                self.settled = true;
                Some(Outcome::Cancel)
            }
            other => {
                edit(&mut self.line, other);
                None
            }
        }
    }

    fn animated(&self, look: Look) -> bool {
        look.focused && !self.settled
    }

    pub fn due(&self, look: Look) -> Option<Duration> {
        self.animated(look)
            .then(|| next_blink(look.now, self.epoch))
    }

    pub fn draw(&self, space: Space, look: Look) -> Drawing {
        let shown = self.animated(look) && on(look.now, self.epoch);
        panel(
            &self.message,
            &self.line,
            shown,
            Escape::Cancel,
            space,
            look.hints,
        )
    }
}
