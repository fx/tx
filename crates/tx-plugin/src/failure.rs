use std::fmt;

pub(crate) const TEXT_LIMIT: usize = 16 * 1024;
pub(crate) const TRUNCATED: &str = " [truncated]";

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
