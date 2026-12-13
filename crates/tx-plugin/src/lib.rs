mod desktop;
mod failure;
mod marketplace;
mod strip;

use std::{path::PathBuf, time::Duration};

pub use desktop::{Desktop, DesktopIsolate};
pub use failure::{Cause, Failure, Position};
pub use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub marketplace: PathBuf,
    pub entry: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub time: Duration,
    pub memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(1),
            memory: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Screen,
    Command,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    pub screen: bool,
    pub command: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Value(Value),
    Waiting,
}

pub trait Engine {
    type Isolate: Isolate;

    fn start(&self, plugin: &Plugin) -> Result<Self::Isolate, Failure>;
}

pub trait Isolate {
    fn offered(&self) -> Offered;

    fn call(&mut self, offer: Offer, member: &str, arguments: &[Value]) -> Result<Reply, Failure>;
}
