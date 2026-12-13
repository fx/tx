#[cfg(not(target_family = "wasm"))]
mod block;
mod body;
#[cfg(target_family = "wasm")]
mod browser;
mod capability;
mod command;
#[cfg(not(target_family = "wasm"))]
mod desktop;
mod failure;
#[cfg(not(target_family = "wasm"))]
mod marketplace;
mod module;
#[cfg(not(target_family = "wasm"))]
mod perform;
mod storage;
mod strip;
#[cfg(not(target_family = "wasm"))]
mod text;
mod worker;

use std::{path::PathBuf, time::Duration};

#[cfg(not(target_family = "wasm"))]
pub use block::block_on;
pub use body::{Body, Chunks, bounded};
#[cfg(target_family = "wasm")]
pub use browser::{Deployment, Listing, Notify, Shelved, Web, WebIsolate};
pub use capability::{
    CLIPBOARD_BOUND, Completion, Context, Delivery, Effect, ExecRequest, FetchRequest, Fetched,
    Gate, Grant, HOPS, OUTPUT_BOUND, Outcome, PluginInfo, RESPONSE_BOUND, Target, is_redirect,
    joined, listing, origin, oversized_clipboard, unowned, unprovided,
};
pub use command::{Ending, Invocation, Streams, Terminal};
#[cfg(not(target_family = "wasm"))]
pub use desktop::{Desktop, DesktopIsolate};
pub use failure::{Cause, Failure, Position};
#[cfg(not(target_family = "wasm"))]
pub use perform::{Listing, Notify, Shelved};
pub use serde_json::Value;
pub use storage::{
    Change, Entry, STORAGE_BOUND, Shelf, kept, oversized_storage, rewritten, stored, stored_size,
};
pub use tx_json::Name;
pub use worker::{Answer, Asked, Fetch, Script};

pub const UNDEFINED: &str = "tx:undefined";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub marketplace: PathBuf,
    pub entry: String,
    pub grant: Grant,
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
pub struct HostRequest {
    pub id: u64,
    pub member: String,
    pub argument: Value,
}

impl HostRequest {
    pub(crate) fn listed(list: &Value) -> Vec<Self> {
        list.as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|asked| Self {
                id: asked["id"].as_u64().unwrap_or_default(),
                member: asked["member"].as_str().unwrap_or_default().to_owned(),
                argument: asked["argument"].clone(),
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Settlement {
    Fulfil(Option<Value>),
    Reject(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Value(Value),
    Waiting,
}

pub trait Engine {
    type Isolate: Isolate;

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Self::Isolate, Failure>>;
}

pub trait Isolate {
    fn offered(&self) -> Offered;

    fn call(
        &mut self,
        offer: Offer,
        member: &str,
        arguments: &[Value],
    ) -> impl Future<Output = Result<Reply, Failure>>;

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>>;

    fn settle(
        &mut self,
        id: u64,
        settlement: Settlement,
    ) -> impl Future<Output = Result<(), Failure>>;

    fn show(&mut self, shown: bool) -> impl Future<Output = Result<(), Failure>>;

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>>;

    fn effects(&mut self) -> Vec<Effect>;
}
