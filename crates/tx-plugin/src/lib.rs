mod address;
#[cfg(not(target_family = "wasm"))]
mod audio;
#[cfg(not(target_family = "wasm"))]
mod block;
mod body;
#[cfg(target_family = "wasm")]
mod browser;
mod capability;
mod chunk;
#[cfg(not(target_family = "wasm"))]
mod coding;
mod command;
#[cfg(not(target_family = "wasm"))]
mod desktop;
#[cfg(not(target_family = "wasm"))]
mod doors;
#[cfg(not(target_family = "wasm"))]
mod exchange;
mod failure;
mod flow;
#[cfg(not(target_family = "wasm"))]
mod gzip;
#[cfg(not(target_family = "wasm"))]
mod marketplace;
mod module;
#[cfg(not(target_family = "wasm"))]
mod network;
#[cfg(target_family = "wasm")]
mod output;
#[cfg(not(target_family = "wasm"))]
mod perform;
#[cfg(not(target_family = "wasm"))]
mod picture;
mod router;
#[cfg(not(target_family = "wasm"))]
mod served;
mod sleep;
mod sound;
#[cfg(not(target_family = "wasm"))]
mod spawn;
#[cfg(not(target_family = "wasm"))]
mod speaker;
mod stop;
mod storage;
mod strip;
#[cfg(not(target_family = "wasm"))]
mod text;
mod track;
mod worker;

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

pub use address::{ADDRESS_BOUND, PICTURE_BOUND, Received, Remote, address, remote};
#[cfg(not(target_family = "wasm"))]
pub use audio::{Closer, Lost, Opened, Speaker, Speakers, Task};
#[cfg(not(target_family = "wasm"))]
pub use block::block_on;
pub use body::{Body, Chunks, bounded};
#[cfg(target_family = "wasm")]
pub use browser::{
    Deployment, Listing, Notify, PageClock, Pictures, Shelved, Transfer, Web, WebIsolate,
};
pub use capability::{
    CLIPBOARD_BOUND, Completion, Context, Delivery, Effect, ExecRequest, FetchRequest, Fetched,
    Gate, Grant, HOPS, OUTPUT_BOUND, Origins, Outcome, PluginInfo, QUEUED_BOUND, RESPONSE_BOUND,
    SpawnRequest, Target, browsed_again, is_redirect, joined, listing, origin, oversized_clipboard,
    undeclared, unentered, unopenable, unowned, unprovided,
};
pub use chunk::{CHUNK_BOUND, HELD_BOUND, HELD_CHUNKS, Piece, Splitter};
pub use command::{Ending, Invocation, Streams, Terminal};
#[cfg(not(target_family = "wasm"))]
pub use desktop::{Desktop, DesktopIsolate};
#[cfg(not(target_family = "wasm"))]
pub use doors::Reporter;
pub use failure::{Cause, Failure, Position};
#[cfg(not(target_family = "wasm"))]
pub use network::Reception;
#[cfg(not(target_family = "wasm"))]
pub use perform::{
    Clocked, Library, Listing, MarketplaceFile, Notify, Shelved, Stocked, Ticket, Updating,
};
#[cfg(not(target_family = "wasm"))]
pub use picture::{Pictures, Transfer};
pub use router::{CALL_BOUND, Handle, Routed, Signal};
pub use serde_json::Value;
#[cfg(not(target_family = "wasm"))]
pub use served::{Dialect, MODULE_STACK, ModuleImport, ModuleProblem, Served, module};
pub use sleep::{Clock, SHORTEST_SLEEP};
pub use sound::{
    AUDIO_BOUND, AudioRequest, CHANNELS, Decoded, Decoder, Format, Layout, RATES, Sample,
};
pub use stop::{
    Halted, Kind, Listener, Report, Request, STOP_BOUND, Stopping, failed_while_stopping,
    refused_while_stopping, unfinished, unnotified, unstarted,
};
pub use storage::{
    Admit, KEY_BOUND, KEYS_BOUND, Shelf, Shelving, Sizes, StorageBounds, TOTAL_BOUND, VALUE_BOUND,
    admit, alters, large_total, large_value, long_key, many_keys, stored,
};
pub use track::{Segment, Track, Whole, resumed};
pub use tx_json::Name;
pub use worker::{Answer, Asked, Fetch, Member, Posted, Script};

pub const UNDEFINED: &str = "tx:undefined";

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity {
    pub marketplace: String,
    pub plugin: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plugin {
    pub identity: Identity,
    pub marketplace: PathBuf,
    pub entry: Option<String>,
    pub grant: Grant,
    pub provides: bool,
    pub uses: BTreeMap<String, Arc<Plugin>>,
}

impl Plugin {
    pub fn entry(&self) -> Result<&str, Failure> {
        self.entry.as_deref().ok_or_else(|| {
            Failure::new(
                Cause::Load,
                format!(
                    "{} has no screen or command: it declares only a browser module",
                    self.identity.plugin
                ),
            )
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub time: Duration,
    pub memory: usize,
}

impl Limits {
    #[must_use]
    pub fn of(self, grant: &Grant) -> Self {
        Self {
            memory: grant.memory.unwrap_or(self.memory),
            ..self
        }
    }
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
    Provider,
    Stop,
}

impl Offer {
    #[must_use]
    pub fn target(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Command => "command",
            Self::Provider => "provider",
            Self::Stop => "stop",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one registration the plugin's entry module made, recorded on its own"
)]
pub struct Offered {
    pub screen: bool,
    pub command: bool,
    pub provider: bool,
    pub stopping: bool,
}

impl Offered {
    pub(crate) fn registered(self, provides: bool) -> Result<Self, Failure> {
        if !(self.screen || self.command || self.provider) {
            return Err(Failure::new(Cause::Registration, failure::NOTHING));
        }
        if provides && !self.provider {
            return Err(Failure::new(Cause::Registration, failure::UNOFFERED));
        }
        if self.provider && !provides {
            return Err(Failure::new(Cause::Registration, failure::UNDECLARED));
        }
        Ok(self)
    }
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
    Unchanged,
    Waiting,
}

pub trait Engine {
    type Isolate: Isolate;

    fn stopping(&self) -> Option<Arc<Stopping>> {
        None
    }

    fn writing(&self) -> bool {
        false
    }

    fn halt(&self, _about: Option<Identity>) -> impl Future<Output = Halted> {
        std::future::ready(Halted::Quit)
    }

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<Self::Isolate, Failure>>;

    fn reload(&self, plugin: &Plugin) -> impl Future<Output = Result<Self::Isolate, Failure>> {
        self.start(plugin)
    }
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

    fn until(&self) -> Option<Duration> {
        None
    }

    fn hold(&mut self, _held: bool) {}

    fn fail(&mut self, _failure: &Failure) {}

    fn chunked(&mut self) -> bool {
        false
    }
}
