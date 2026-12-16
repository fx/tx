use std::fmt;

use crate::Limits;

pub(crate) const TEXT_LIMIT: usize = 16 * 1024;
pub(crate) const TRUNCATED: &str = " [truncated]";
pub(crate) const RESULT_SHARE: usize = 16;
pub(crate) const NOTHING: &str =
    "the plugin offers nothing: its entry module must call tx.mount, tx.command or tx.provide";
pub(crate) const UNOFFERED: &str =
    "the plugin's manifest declares provides, but its entry module did not call tx.provide";
pub(crate) const UNDECLARED: &str =
    "the plugin called tx.provide, but its manifest does not declare provides";

pub(crate) fn overtime(limits: Limits) -> Failure {
    Failure::new(
        Cause::Time,
        format!(
            "the plugin ran longer than the time bound of {} ms",
            limits.time.as_millis()
        ),
    )
}

pub(crate) fn oversized(limit: usize) -> Failure {
    Failure::new(
        Cause::Exception,
        format!(
            "the plugin returned more than {limit} bytes of data, a sixteenth of the memory bound"
        ),
    )
}

pub(crate) fn frames(stack: &str) -> impl Iterator<Item = (&str, u32, u32)> {
    stack.lines().filter_map(|frame| {
        let location = frame.trim().strip_prefix("at ")?;
        let location = location
            .rsplit_once(" (")
            .map_or(location, |(_, inside)| inside.trim_end_matches(')'));
        let (rest, column) = location.rsplit_once(':')?;
        let (file, line) = rest.rsplit_once(':')?;
        Some((file, line.parse().ok()?, column.parse().ok()?))
    })
}

pub(crate) fn shortened(text: &str) -> String {
    let end = text.floor_char_boundary(TEXT_LIMIT);
    let marker = if end < text.len() { TRUNCATED } else { "" };
    format!("{}{marker}", text.get(..end).unwrap_or(text))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Load,
    Exception,
    Time,
    Memory,
    Registration,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub file: String,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub cause: Cause,
    pub message: String,
    pub position: Option<Position>,
}

impl Failure {
    pub(crate) fn new(cause: Cause, message: impl Into<String>) -> Self {
        Self {
            cause,
            message: message.into(),
            position: None,
        }
    }

    pub(crate) fn at(self, position: Option<Position>) -> Self {
        Self { position, ..self }
    }
}

impl fmt::Display for Position {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}:{}", self.file, self.line, self.column)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.position {
            Some(position) => write!(formatter, "{position}: {}", self.message),
            None => formatter.write_str(&self.message),
        }
    }
}

impl std::error::Error for Failure {}
