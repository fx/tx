use std::net::SocketAddr;

use serde_json::{Map, Value, json};
use url::Url;

use crate::{ADDRESS_BOUND, Offer, Plugin, address, stop::refused_while_stopping};

pub const CLIPBOARD_BOUND: usize = 1024 * 1024;
pub const RESPONSE_BOUND: u64 = 4 * 1024 * 1024;
pub const OUTPUT_BOUND: usize = 1024 * 1024;
pub const QUEUED_BOUND: usize = 4 * 1024 * 1024;
pub const HOPS: usize = 10;
pub const MARKETPLACES: &str = "marketplaces.";
pub const UNKNOWN: &str = "the plugin asked for a capability in a form tx does not know";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origins {
    Listed(Vec<String>),
    Any,
}

impl Default for Origins {
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

impl Origins {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Listed(listed) if listed.is_empty())
    }

    #[must_use]
    pub fn allows(&self, origin: &str) -> bool {
        match self {
            Self::Listed(listed) => listed.iter().any(|listed| listed == origin),
            Self::Any => true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one capability the plugin declared as true and the user approved"
)]
pub struct Grant {
    pub clipboard: bool,
    pub browse: bool,
    pub storage: Option<String>,
    pub storage_bounds: crate::StorageBounds,
    pub fetch: Origins,
    pub listen: Origins,
    pub images: Origins,
    pub exec: Vec<String>,
    pub audio: bool,
    pub plugins: bool,
    pub marketplaces: bool,
    pub uses: Vec<String>,
    pub memory: Option<usize>,
    pub response: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one independent fact about the moment a plugin asks for a capability"
)]
pub struct Context {
    pub headless: bool,
    pub key: bool,
    pub browsed: bool,
    pub stopping: bool,
}

impl Context {
    #[must_use]
    pub fn answering(offer: Offer, member: &str, arguments: &[Value]) -> Self {
        let keyed = match member {
            "key" => true,
            "event" => arguments
                .first()
                .and_then(|event| event.get("type"))
                .and_then(Value::as_str)
                .is_some_and(|kind| matches!(kind, "submit" | "cancel")),
            _ => false,
        };
        Self {
            headless: false,
            key: offer == Offer::Screen && keyed,
            browsed: false,
            stopping: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Desktop,
    Web,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Clipboard(String),
    Open(String),
    Browse(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub name: String,
    pub marketplace: String,
    pub description: Option<String>,
    pub entry: bool,
}

impl PluginInfo {
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut info = Map::new();
        info.insert("name".to_owned(), Value::from(self.name.clone()));
        info.insert(
            "marketplace".to_owned(),
            Value::from(self.marketplace.clone()),
        );
        if let Some(description) = &self.description {
            info.insert("description".to_owned(), Value::from(description.clone()));
        }
        info.insert("entry".to_owned(), Value::from(self.entry));
        Value::Object(info)
    }
}

#[must_use]
pub fn listing(plugins: &[PluginInfo]) -> Value {
    Value::Array(plugins.iter().map(PluginInfo::to_value).collect())
}

#[must_use]
pub fn origin(scheme: &str, host: &str, port: Option<u16>) -> Option<String> {
    let scheme = scheme.trim_end_matches(':').to_ascii_lowercase();
    let default = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    if host.is_empty() {
        return None;
    }
    let host = host.to_ascii_lowercase();
    Some(match port.filter(|port| *port != default) {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    })
}

fn refused(capability: &str) -> String {
    format!(
        "tx.{capability} is refused: the plugin has not declared the {capability} capability, or it was not approved"
    )
}

#[must_use]
pub fn unprovided(capability: &str, reason: &str) -> String {
    format!(
        "tx.{capability} is refused: this target does not provide the {capability} capability{reason}"
    )
}

#[must_use]
pub fn undeclared(provider: &str) -> String {
    format!(
        "tx.use is refused: the plugin's manifest does not declare that it uses {}",
        Value::from(provider)
    )
}

#[must_use]
pub fn unentered(provider: &str) -> String {
    format!("tx.use is refused: {provider} declares no entry, so it offers no functions here")
}

fn unanswered(member: &str) -> String {
    format!(
        "tx.{member} is refused: it is honoured only while the plugin's screen answers a key the user pressed"
    )
}

const UNOPENABLE: &str = "tx.browse is refused: the address cannot be opened because ";

#[must_use]
pub fn unopenable(reason: &str) -> String {
    format!("{UNOPENABLE}{reason}")
}

#[must_use]
pub fn browsed_again() -> String {
    String::from(
        "tx.browse is refused: one address is opened for each key the user presses, and this key has opened one",
    )
}

fn headless(member: &str) -> String {
    format!("tx.{member} is refused in a headless command")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub origins: Origins,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub stdin: Option<Vec<u8>>,
    pub attach: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
}

pub(crate) const MALFORMED: &str = "the plugin's request is malformed";

pub(crate) fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

pub(crate) fn optional(value: &Value, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(MALFORMED.to_owned()),
    }
}

fn narrowed(value: &Value) -> Result<Origins, String> {
    let Some(given) = value.get("origins") else {
        return Ok(Origins::Any);
    };
    let mut origins = Vec::new();
    for element in given.as_array().ok_or(MALFORMED)? {
        if let Ok(url) = Url::parse(element.as_str().ok_or(MALFORMED)?) {
            origins.push(url.origin().ascii_serialization());
        }
    }
    Ok(Origins::Listed(origins))
}

impl FetchRequest {
    pub fn parse(json: &str, bytes: Option<Vec<u8>>) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|_| MALFORMED.to_owned())?;
        let url = text(&value, "url").ok_or(MALFORMED)?;
        let method = optional(&value, "method")?.unwrap_or_else(|| "GET".to_owned());
        let mut headers = Vec::new();
        if let Some(listed) = value.get("headers").and_then(Value::as_object) {
            for (name, field) in listed {
                headers.push((name.clone(), field.as_str().ok_or(MALFORMED)?.to_owned()));
            }
        }
        let body = match optional(&value, "body")? {
            Some(body) => Some(body.into_bytes()),
            None => bytes,
        };
        Ok(Self {
            url,
            method,
            headers,
            body,
            origins: narrowed(&value)?,
        })
    }
}

fn running(json: &str) -> Result<(Value, SpawnRequest), String> {
    let value: Value = serde_json::from_str(json).map_err(|_| MALFORMED.to_owned())?;
    let program = text(&value, "program").ok_or(MALFORMED)?;
    let mut args = Vec::new();
    if let Some(listed) = value.get("args").and_then(Value::as_array) {
        for arg in listed {
            args.push(arg.as_str().ok_or(MALFORMED)?.to_owned());
        }
    }
    let cwd = optional(&value, "cwd")?;
    Ok((value, SpawnRequest { program, args, cwd }))
}

impl SpawnRequest {
    pub fn parse(json: &str) -> Result<Self, String> {
        running(json).map(|(_, request)| request)
    }
}

impl ExecRequest {
    pub fn parse(json: &str, bytes: Option<Vec<u8>>) -> Result<Self, String> {
        let (value, SpawnRequest { program, args, cwd }) = running(json)?;
        Ok(Self {
            program,
            args,
            cwd,
            stdin: match optional(&value, "stdin")? {
                Some(stdin) => Some(stdin.into_bytes()),
                None => bytes,
            },
            attach: value
                .get("attach")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate {
    grant: Grant,
    target: Target,
    unentered: Vec<String>,
}

impl Gate {
    #[must_use]
    pub fn new(grant: Grant, target: Target) -> Self {
        Self {
            grant,
            target,
            unentered: Vec::new(),
        }
    }

    #[must_use]
    pub fn of(plugin: &Plugin, target: Target) -> Self {
        Self {
            unentered: plugin
                .uses
                .iter()
                .filter(|(_, provider)| provider.entry.is_none())
                .map(|(name, _)| name.clone())
                .collect(),
            ..Self::new(plugin.grant.clone(), target)
        }
    }

    pub fn clipboard(&self, context: Context, text: &str) -> Result<(), String> {
        if !self.grant.clipboard {
            return Err(refused("clipboard"));
        }
        if context.headless {
            return Err(headless("clipboard.write"));
        }
        if context.stopping {
            return Err(refused_while_stopping("tx.clipboard.write"));
        }
        if !context.key {
            return Err(unanswered("clipboard.write"));
        }
        if text.len() > CLIPBOARD_BOUND {
            return Err(oversized_clipboard());
        }
        Ok(())
    }

    pub fn open(&self, context: Context) -> Result<(), String> {
        if !self.grant.plugins {
            return Err(refused("plugins"));
        }
        if context.headless {
            return Err(headless("plugins.open"));
        }
        if context.stopping {
            return Err(refused_while_stopping("tx.plugins.open"));
        }
        if !context.key {
            return Err(unanswered("plugins.open"));
        }
        Ok(())
    }

    fn browsing(&self, context: Context) -> Result<(), String> {
        if !self.grant.browse {
            return Err(refused("browse"));
        }
        if context.headless {
            return Err(unprovided(
                "browse",
                ", because a command has no window to open an address from",
            ));
        }
        if context.stopping {
            return Err(refused_while_stopping("tx.browse"));
        }
        if !context.key {
            return Err(unanswered("browse"));
        }
        Ok(())
    }

    pub fn browse(&self, context: Context, text: &str) -> Result<String, String> {
        self.browsing(context)?;
        let serialised = address(text).map_err(|reason| unopenable(&reason))?;
        if context.browsed {
            return Err(browsed_again());
        }
        Ok(serialised)
    }

    pub(crate) fn stored_value(&self, text: String) -> Delivery {
        match self.target {
            Target::Desktop => Delivery::value(json!({ "text": text })),
            Target::Web => Delivery {
                value: Value::Null,
                bytes: Some(text.into_bytes()),
            },
        }
    }

    pub(crate) fn storage_bounds(&self) -> crate::StorageBounds {
        self.grant.storage_bounds
    }

    pub fn storage(&self) -> Result<&str, String> {
        self.grant
            .storage
            .as_deref()
            .ok_or_else(|| refused("storage"))
    }

    pub fn uses(&self, provider: &str) -> Result<(), String> {
        if self.grant.uses.iter().any(|used| used == provider) {
            Ok(())
        } else {
            Err(undeclared(provider))
        }
    }

    pub fn reaches(&self, provider: &str) -> Result<(), String> {
        if self.unentered.iter().any(|name| name == provider) {
            Err(unentered(provider))
        } else {
            Ok(())
        }
    }

    pub fn list(&self) -> Result<(), String> {
        if self.grant.plugins {
            Ok(())
        } else {
            Err(refused("plugins"))
        }
    }

    #[must_use]
    pub fn response(&self) -> u64 {
        self.grant.response.unwrap_or(RESPONSE_BOUND)
    }

    pub fn fetch(&self, url: &str, origin: Option<&str>, within: &Origins) -> Result<(), String> {
        if self.grant.fetch.is_empty() {
            return Err(refused("fetch"));
        }
        let Some(origin) = origin else {
            return Err(format!(
                "tx.fetch is refused: {url:?} is not an absolute http or https URL without credentials"
            ));
        };
        if !self.grant.fetch.allows(origin) {
            return Err(format!(
                "tx.fetch is refused: {origin} is not an origin the plugin declared"
            ));
        }
        if !within.allows(origin) {
            return Err(format!(
                "tx.fetch is refused: {origin} is not one of the origins given for this request"
            ));
        }
        Ok(())
    }

    pub fn listen(&self, json: &str) -> Result<Option<SocketAddr>, String> {
        let asked = serde_json::from_str::<String>(json).ok();
        let address = asked
            .filter(|text| !text.contains('%'))
            .and_then(|text| text.parse().ok());
        address
            .map(|address| self.covered(address).map(|()| address))
            .transpose()
    }

    fn covered(&self, address: SocketAddr) -> Result<(), String> {
        if self.target == Target::Web {
            return Err(unprovided(
                "listen",
                ", because a browser cannot accept connections",
            ));
        }
        let allowed = match &self.grant.listen {
            Origins::Any => true,
            Origins::Listed(listed) if listed.is_empty() => return Err(refused("listen")),
            Origins::Listed(listed) => listed.iter().any(|listed| listed.parse() == Ok(address)),
        };
        if allowed {
            Ok(())
        } else {
            Err(format!(
                "tx.listen is refused: {address} is not an address the plugin declared"
            ))
        }
    }

    fn running(&self, member: &str, program: &str) -> Result<(), String> {
        if self.target == Target::Web {
            return Err(format!(
                "{member} is refused: this target does not provide the exec capability, because a browser cannot run a local program"
            ));
        }
        if self.grant.exec.is_empty() {
            return Err(format!(
                "{member} is refused: the plugin has not declared the exec capability, or it was not approved"
            ));
        }
        if !self.grant.exec.iter().any(|declared| declared == program) {
            return Err(format!(
                "{member} is refused: {program:?} is not a program the plugin declared"
            ));
        }
        Ok(())
    }

    pub fn spawn(&self, program: &str) -> Result<(), String> {
        self.running("tx.spawn", program)
    }

    pub fn audio(&self) -> Result<(), String> {
        if self.grant.audio {
            Ok(())
        } else {
            Err(refused("audio"))
        }
    }

    pub fn marketplaces(&self) -> Result<(), String> {
        if self.target == Target::Web {
            return Err(unprovided(
                "marketplaces",
                ", because a deployment has no installed marketplaces to read or update",
            ));
        }
        if self.grant.marketplaces {
            Ok(())
        } else {
            Err(refused("marketplaces"))
        }
    }

    pub fn exec(&self, context: Context, request: &ExecRequest) -> Result<(), String> {
        self.running("tx.exec", &request.program)?;
        if request.attach && !context.headless {
            return Err(
                "tx.exec is refused: attach is offered only in a headless command".to_owned(),
            );
        }
        if request.attach && request.stdin.is_some() {
            return Err("tx.exec is refused: attach cannot be combined with stdin".to_owned());
        }
        Ok(())
    }

    #[must_use]
    pub fn verdicts(&self, context: Context, names: &[String]) -> Value {
        let verdict = |outcome: Result<(), String>| outcome.err().map_or(Value::Null, Value::from);
        json!({
            "clipboard": verdict(self.clipboard(context, "")),
            "open": verdict(self.open(context)),
            "browse": verdict(self.browsing(context)),
            "browsed": context.browsed,
            "unopenable": UNOPENABLE,
            "again": browsed_again(),
            "addressBound": ADDRESS_BOUND,
            "names": if self.grant.plugins { names } else { &[] },
            "uses": self.grant.uses,
            "unentered": self.unentered,
            "bound": CLIPBOARD_BOUND,
            "oversized": oversized_clipboard(),
        })
    }
}

#[must_use]
pub fn oversized_clipboard() -> String {
    format!("tx.clipboard.write is refused: the text is larger than {CLIPBOARD_BOUND} bytes")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub bytes: Vec<u8>,
}

#[must_use]
pub fn decoded(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

#[must_use]
pub fn joined(headers: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut joined: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        match joined.iter_mut().find(|(known, _)| *known == name) {
            Some((_, values)) => {
                values.push_str(", ");
                values.push_str(&value);
            }
            None => joined.push((name, value)),
        }
    }
    joined
}

impl Fetched {
    #[must_use]
    pub fn delivery(self) -> Delivery {
        let headers: Map<String, Value> = self
            .headers
            .into_iter()
            .map(|(name, value)| (name, Value::from(value)))
            .collect();
        Delivery {
            value: json!({ "status": self.status, "headers": headers, "text": decoded(&self.bytes) }),
            bytes: Some(self.bytes),
        }
    }
}

#[must_use]
pub fn too_large(url: &str, bound: u64) -> String {
    format!("tx.fetch failed: the response to {url} is larger than {bound} bytes")
}

#[must_use]
pub fn unowned(name: &str) -> String {
    format!(
        "tx.plugins.open is refused: no plugin is named {}",
        Value::from(name)
    )
}

#[must_use]
pub fn is_redirect(status: u16, location: bool) -> bool {
    location && matches!(status, 301 | 302 | 303 | 307 | 308)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub value: Value,
    pub bytes: Option<Vec<u8>>,
}

impl Delivery {
    #[must_use]
    pub fn value(value: Value) -> Self {
        Self { value, bytes: None }
    }
}

pub type Outcome = Result<Delivery, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub id: u32,
    pub outcome: Outcome,
}

#[cfg(test)]
mod tests {
    use super::{
        Context, ExecRequest, FetchRequest, Gate, Grant, MALFORMED, Origins, SpawnRequest, Target,
        origin, refused,
    };

    #[test]
    fn spawn_is_refused_as_exec_is_under_its_own_name() {
        let granted = Grant {
            exec: vec![String::from("cat")],
            ..Grant::default()
        };
        let request = |program: &str| ExecRequest {
            program: program.to_owned(),
            args: Vec::new(),
            cwd: None,
            stdin: None,
            attach: false,
        };
        for (gate, program, refusal) in [
            (
                Gate::new(granted.clone(), Target::Web),
                "cat",
                "is refused: this target does not provide the exec capability, because a browser cannot run a local program",
            ),
            (
                Gate::new(Grant::default(), Target::Desktop),
                "cat",
                "is refused: the plugin has not declared the exec capability, or it was not approved",
            ),
            (
                Gate::new(granted.clone(), Target::Desktop),
                "sh",
                "is refused: \"sh\" is not a program the plugin declared",
            ),
        ] {
            assert_eq!(gate.spawn(program), Err(format!("tx.spawn {refusal}")));
            assert_eq!(
                gate.exec(Context::default(), &request(program)),
                Err(format!("tx.exec {refusal}"))
            );
        }
        assert_eq!(Gate::new(granted, Target::Desktop).spawn("cat"), Ok(()));
    }

    #[test]
    fn listening_is_refused_outside_what_was_declared_and_always_on_the_web() {
        let quoted = |text: &str| format!("{text:?}");
        let any = Grant {
            listen: Origins::Any,
            ..Grant::default()
        };
        let listed = Grant {
            listen: Origins::Listed(vec![String::from("0.0.0.0:80"), String::from("[::1]:80")]),
            ..Grant::default()
        };
        let gate = |grant: &Grant| Gate::new(grant.clone(), Target::Desktop);
        assert_eq!(
            gate(&any).listen(&quoted("127.0.0.1:0")),
            Ok("127.0.0.1:0".parse().ok())
        );
        assert_eq!(
            gate(&listed).listen(&quoted("[0:0::1]:80")),
            Ok("[::1]:80".parse().ok())
        );
        for other in ["127.0.0.1:80", "0.0.0.0:81", "[::]:80"] {
            assert_eq!(
                gate(&listed).listen(&quoted(other)),
                Err(format!(
                    "tx.listen is refused: {other} is not an address the plugin declared"
                ))
            );
        }
        assert_eq!(
            gate(&Grant::default()).listen(&quoted("127.0.0.1:80")),
            Err(refused("listen"))
        );
        assert_eq!(
            Gate::new(any.clone(), Target::Web).listen(&quoted("127.0.0.1:80")),
            Err(String::from(
                "tx.listen is refused: this target does not provide the listen capability, because a browser cannot accept connections"
            ))
        );
        for json in [
            "4",
            "{",
            r#""localhost:80""#,
            r#""[fe80::1%1]:80""#,
            r#""127.0.0.1""#,
        ] {
            for target in [Target::Desktop, Target::Web] {
                assert_eq!(Gate::new(any.clone(), target).listen(json), Ok(None));
            }
        }
    }

    #[test]
    fn audio_is_refused_unless_approved_on_every_target() {
        let granted = Grant {
            audio: true,
            ..Grant::default()
        };
        for target in [Target::Desktop, Target::Web] {
            assert_eq!(
                Gate::new(Grant::default(), target).audio(),
                Err(String::from(
                    "tx.audio is refused: the plugin has not declared the audio capability, or it was not approved"
                ))
            );
            assert_eq!(Gate::new(granted.clone(), target).audio(), Ok(()));
        }
    }

    #[test]
    fn marketplaces_are_refused_unless_approved_and_always_on_the_web() {
        let granted = Grant {
            marketplaces: true,
            ..Grant::default()
        };
        for grant in [Grant::default(), granted.clone()] {
            assert_eq!(
                Gate::new(grant, Target::Web).marketplaces(),
                Err(String::from(
                    "tx.marketplaces is refused: this target does not provide the marketplaces capability, because a deployment has no installed marketplaces to read or update"
                ))
            );
        }
        assert_eq!(
            Gate::new(Grant::default(), Target::Desktop).marketplaces(),
            Err(String::from(
                "tx.marketplaces is refused: the plugin has not declared the marketplaces capability, or it was not approved"
            ))
        );
        assert_eq!(Gate::new(granted, Target::Desktop).marketplaces(), Ok(()));
    }

    #[test]
    fn a_spawn_request_names_its_program_arguments_and_directory() {
        for json in [
            "not json",
            "{}",
            r#"{"program": 1}"#,
            r#"{"program": "p", "args": [1]}"#,
            r#"{"program": "p", "cwd": 1}"#,
        ] {
            assert_eq!(
                SpawnRequest::parse(json).err(),
                Some(MALFORMED.to_owned()),
                "{json}"
            );
        }
        assert_eq!(
            SpawnRequest::parse(r#"{"program": "p", "args": ["a", "b"], "cwd": "/"}"#),
            Ok(SpawnRequest {
                program: String::from("p"),
                args: vec![String::from("a"), String::from("b")],
                cwd: Some(String::from("/")),
            })
        );
    }

    #[test]
    fn an_origin_needs_a_host_and_an_http_scheme() {
        assert_eq!(origin("https:", "", None), None);
        assert_eq!(origin("ftp:", "example.com", None), None);
        assert_eq!(
            origin("HTTP:", "Example.com", Some(80)),
            Some(String::from("http://example.com"))
        );
    }

    #[test]
    fn a_request_tx_did_not_form_is_malformed() {
        let malformed = Some(MALFORMED.to_owned());
        for json in [
            "not json",
            "{}",
            r#"{"url": "u", "method": 1}"#,
            r#"{"url": "u", "headers": {"a": 1}}"#,
            r#"{"url": "u", "origins": null}"#,
            r#"{"url": "u", "origins": "https://example.com"}"#,
            r#"{"url": "u", "origins": {"0": "https://example.com"}}"#,
            r#"{"url": "u", "origins": ["https://example.com", null]}"#,
            r#"{"url": "u", "origins": [1]}"#,
        ] {
            assert_eq!(FetchRequest::parse(json, None).err(), malformed, "{json}");
        }
        for json in [
            "not json",
            "{}",
            r#"{"program": "p", "args": [1]}"#,
            r#"{"program": "p", "stdin": 1}"#,
        ] {
            assert_eq!(ExecRequest::parse(json, None).err(), malformed, "{json}");
        }
        assert_eq!(
            FetchRequest::parse(r#"{"url": "u", "body": "text"}"#, Some(vec![1]))
                .map(|request| request.body),
            Ok(Some(b"text".to_vec()))
        );
        assert_eq!(
            ExecRequest::parse(r#"{"program": "p", "stdin": "text"}"#, Some(vec![1]))
                .map(|request| request.stdin),
            Ok(Some(b"text".to_vec()))
        );
        assert_eq!(
            ExecRequest::parse(r#"{"program": "p"}"#, Some(vec![0, 255]))
                .map(|request| request.stdin),
            Ok(Some(vec![0, 255]))
        );
        assert_eq!(
            FetchRequest::parse(r#"{"url": "u", "headers": {"a": "b"}}"#, None)
                .map(|request| request.headers),
            Ok(vec![(String::from("a"), String::from("b"))])
        );
    }

    #[test]
    fn a_request_without_origins_is_unlimited_and_an_empty_list_allows_nothing() {
        let origins = |rest: &str| {
            FetchRequest::parse(&format!(r#"{{"url": "u"{rest}}}"#), None)
                .map(|request| request.origins)
        };
        assert_eq!(origins(""), Ok(Origins::Any));
        assert_eq!(
            origins(r#", "origins": []"#),
            Ok(Origins::Listed(Vec::new()))
        );
        assert_eq!(
            origins(
                r#", "origins": ["https://API.Example.com:443", "http://example.com:80", "http://[0:0::1]:8080", "https://example.com:80", "https://1.2.3.400"]"#
            ),
            Ok(Origins::Listed(
                [
                    "https://api.example.com",
                    "http://example.com",
                    "http://[::1]:8080",
                    "https://example.com:80",
                ]
                .map(String::from)
                .to_vec()
            ))
        );
    }

    #[test]
    fn given_origins_are_checked_after_the_grant_and_only_narrow_it() {
        let declared = "https://api.example.com";
        let other = "https://other.example.net";
        let listed = |origin: &str| Origins::Listed(vec![origin.to_owned()]);
        let gate = |fetch: Origins, target: Target| {
            Gate::new(
                Grant {
                    fetch,
                    ..Grant::default()
                },
                target,
            )
        };
        let narrow = |origin: &str| {
            Err(format!(
                "tx.fetch is refused: {origin} is not one of the origins given for this request"
            ))
        };
        for target in [Target::Desktop, Target::Web] {
            let ungranted = gate(Origins::default(), target);
            let one = gate(listed(declared), target);
            let any = gate(Origins::Any, target);
            for within in [Origins::Any, listed(other), Origins::default()] {
                assert_eq!(
                    ungranted.fetch(other, Some(other), &within),
                    Err(refused("fetch"))
                );
                assert_eq!(
                    any.fetch("/relative", None, &within),
                    Err(String::from(
                        "tx.fetch is refused: \"/relative\" is not an absolute http or https URL without credentials"
                    ))
                );
                assert_eq!(
                    one.fetch(other, Some(other), &within),
                    Err(format!(
                        "tx.fetch is refused: {other} is not an origin the plugin declared"
                    ))
                );
            }
            for gate in [one, any] {
                assert_eq!(gate.fetch(declared, Some(declared), &Origins::Any), Ok(()));
                assert_eq!(
                    gate.fetch(declared, Some(declared), &listed(declared)),
                    Ok(())
                );
                for within in [listed(other), Origins::default()] {
                    assert_eq!(
                        gate.fetch(declared, Some(declared), &within),
                        narrow(declared)
                    );
                }
            }
        }
    }
}
