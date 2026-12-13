mod entry;
mod nodes;
pub(crate) mod request;
mod select;
mod text;

#[cfg(test)]
mod tests;

use std::{rc::Rc, time::Duration};

use serde_json::Value;

pub use nodes::{Answer, Dialogs, NodeEvent};

use crate::{Drawing, Key, Modifier, grid};
use entry::Input;
use select::Select;

pub const KINDS: [&str; 3] = ["select", "input", "grid-select"];
pub const UNBOUNDED: u32 = 1 << 16;
const BLINK: Duration = Duration::from_millis(500);
const FLASH: Duration = Duration::from_millis(120);

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Submit(Value),
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Enter,
    Escape,
    Backspace,
    Tab,
    Space,
    Type(String),
    Paste(String),
    Other,
}

impl Act {
    pub fn of(key: &Key, pasted: Option<&str>) -> Self {
        let held = |modifier| key.modifiers.holds(modifier);
        if key.pastes() {
            return Self::Paste(pasted.unwrap_or_default().to_owned());
        }
        if held(Modifier::Ctrl) || held(Modifier::Alt) || held(Modifier::Meta) {
            return Self::Other;
        }
        match key.key.as_str() {
            "up" => Self::Up,
            "down" => Self::Down,
            "home" => Self::Home,
            "end" => Self::End,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            "left" => Self::Left,
            "right" => Self::Right,
            "enter" => Self::Enter,
            "escape" => Self::Escape,
            "backspace" => Self::Backspace,
            "tab" => Self::Tab,
            "space" if !held(Modifier::Shift) => Self::Space,
            _ => key
                .char
                .as_ref()
                .map_or(Self::Other, |typed| Self::Type(typed.clone())),
        }
    }

    fn typed(&self) -> Option<&str> {
        match self {
            Self::Space => Some(" "),
            Self::Type(text) | Self::Paste(text) => Some(text),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Space {
    pub width: u32,
    pub height: u32,
}

impl Space {
    pub const NATURAL: Self = Self {
        width: UNBOUNDED,
        height: UNBOUNDED,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub hints: bool,
    pub focused: bool,
    pub now: Duration,
}

fn on(now: Duration, epoch: Duration) -> bool {
    (now.saturating_sub(epoch).as_millis() / BLINK.as_millis()).is_multiple_of(2)
}

fn next_blink(now: Duration, epoch: Duration) -> Duration {
    let elapsed = now.saturating_sub(epoch).as_millis() / BLINK.as_millis();
    epoch + BLINK * u32::try_from(elapsed + 1).unwrap_or(u32::MAX)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Select(Box<Select>),
    Input(Input),
    Grid(Box<Select>, Rc<[Value]>),
}

impl Dialog {
    pub fn open(member: &str, request: &Value, now: Duration) -> Result<Self, String> {
        match member {
            "select" => {
                let (request, expand) = request::select(request)?;
                Ok(Self::Select(Box::new(Select::new(request, expand, now))))
            }
            "input" => Ok(Self::Input(Input::new(&request::input(request)?, now))),
            "grid-select" | "grid.select" => {
                let (request, table) = grid::request(request)?;
                let select = Select::new(request, request::Expand::Enter, now);
                Ok(Self::Grid(Box::new(select), table.into()))
            }
            other => Err(format!("{other} is not a dialog")),
        }
    }

    pub fn consumes(&self, act: &Act) -> bool {
        match self {
            Self::Select(select) | Self::Grid(select, _) => select.consumes(act),
            Self::Input(_) => Input::consumes(act),
        }
    }

    pub fn act(&mut self, act: &Act, now: Duration) -> Option<Outcome> {
        match self {
            Self::Select(select) => select.act(act, now),
            Self::Input(input) => input.act(act, now),
            Self::Grid(select, table) => select
                .act(act, now)
                .map(|outcome| grid::picked(outcome, table)),
        }
    }

    pub fn tick(&mut self, now: Duration) -> Option<Outcome> {
        match self {
            Self::Select(select) => select.tick(now),
            Self::Input(_) => None,
            Self::Grid(select, table) => {
                select.tick(now).map(|outcome| grid::picked(outcome, table))
            }
        }
    }

    pub fn settles(&self) -> Option<Duration> {
        match self {
            Self::Select(select) | Self::Grid(select, _) => select.settles(),
            Self::Input(_) => None,
        }
    }

    pub fn due(&self, look: Look) -> Option<Duration> {
        match self {
            Self::Select(select) | Self::Grid(select, _) => select.due(look),
            Self::Input(input) => input.due(look),
        }
    }

    pub fn draw(&self, space: Space, look: Look) -> Drawing {
        match self {
            Self::Select(select) | Self::Grid(select, _) => select.draw(space, look, true),
            Self::Input(input) => input.draw(space, look),
        }
    }

    pub fn measure(&self, look: Look) -> (u32, u32) {
        let drawing = match self {
            Self::Select(select) | Self::Grid(select, _) => {
                select.draw(Space::NATURAL, look, false)
            }
            Self::Input(input) => input.draw(Space::NATURAL, look),
        };
        (drawing.width(), drawing.height())
    }
}
