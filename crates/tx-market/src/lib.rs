mod grammar;
mod range;
mod version;

pub mod approval;
#[cfg(not(target_family = "wasm"))]
pub mod catalog;
#[cfg(not(target_family = "wasm"))]
pub mod checkout;
#[cfg(not(target_family = "wasm"))]
pub mod claim;
#[cfg(not(target_family = "wasm"))]
pub mod command;
pub mod compatibility;
#[cfg(not(target_family = "wasm"))]
pub mod configured;
#[cfg(not(target_family = "wasm"))]
pub mod document;
#[cfg(not(target_family = "wasm"))]
pub mod export;
#[cfg(not(target_family = "wasm"))]
pub mod git;
pub mod launch;
#[cfg(not(target_family = "wasm"))]
pub mod library;
pub mod manifest;
pub mod name;
#[cfg(not(target_family = "wasm"))]
mod objects;
pub mod provided;
#[cfg(not(target_family = "wasm"))]
pub mod retrieve;
#[cfg(not(target_family = "wasm"))]
pub mod select;
pub mod source;
#[cfg(not(target_family = "wasm"))]
pub mod storage;
#[cfg(not(target_family = "wasm"))]
pub mod store;

#[cfg(not(target_family = "wasm"))]
use std::{fmt, io};

pub use range::{InvalidRange, Range};
pub use version::Version;

#[cfg(not(target_family = "wasm"))]
pub(crate) fn describe<T>(result: io::Result<T>, context: fmt::Arguments<'_>) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}
