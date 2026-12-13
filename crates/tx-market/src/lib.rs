mod grammar;
mod range;
mod version;

pub mod catalog;
pub mod command;
pub mod compatibility;
pub mod configured;
pub mod export;
pub mod git;
pub mod manifest;
pub mod name;
pub mod retrieve;
pub mod source;
pub mod store;

use std::{fmt, io};

pub use range::{InvalidRange, Range};
pub use version::Version;

pub(crate) fn describe<T>(result: io::Result<T>, context: fmt::Arguments<'_>) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}
