use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    path::Path,
    time::Duration,
};

use serde_json::{Map, Value, json};

use crate::{
    Body, HostRequest, Limits, Offer, Offered, Reply, Settlement,
    capability::Completion,
    failure::{
        Cause, Failure, Position, RESULT_SHARE, TEXT_LIMIT, frames, oversized, overtime, shortened,
    },
    module::{self, Budget, refused},
    strip::{Language, Stripped, line_ends, number, strip_for_runner},
};

const HOSTS: [(&str, &str); 23] = [
    ("./plain.ts", include_str!("plain.ts")),
    ("./requests.ts", include_str!("requests.ts")),
    ("./prelude.ts", include_str!("prelude.ts")),
    ("./provided.ts", include_str!("provided.ts")),
    ("./invocation.ts", include_str!("invocation.ts")),
    ("./fetch.ts", include_str!("fetch.ts")),
    ("./programs.ts", include_str!("programs.ts")),
    ("./sending.ts", include_str!("sending.ts")),
    ("./reply.ts", include_str!("reply.ts")),
    ("./talk.ts", include_str!("talk.ts")),
    ("./listen.ts", include_str!("listen.ts")),
    ("./marketplaces.ts", include_str!("marketplaces.ts")),
    ("./audio.ts", include_str!("audio.ts")),
    ("./makers.ts", include_str!("makers.ts")),
    ("./capabilities.ts", include_str!("capabilities.ts")),
    ("./intrinsic.ts", include_str!("intrinsic.ts")),
    ("./describe.ts", include_str!("describe.ts")),
    ("./lockdown.ts", include_str!("lockdown.ts")),
    ("./runner.ts", include_str!("runner.ts")),
    ("./queue.ts", include_str!("queue.ts")),
    ("./channel.ts", include_str!("channel.ts")),
    ("./verdicts.ts", include_str!("verdicts.ts")),
    ("./worker.ts", include_str!("worker.ts")),
];
const LINKER: &str = "const post = globalThis.postMessage.bind(globalThis);\nconst hosts = new Map();\nconst host = (name, body) => () => {\n  const exports = Object.create(null);\n  hosts.set(name, exports);\n  return body((specifier) => Promise.resolve(hosts.get(specifier)), undefined, exports, undefined, undefined);\n};\n[\n";
const BOOT: &str = "].reduce((done, next) => done.then(next), Promise.resolve()).then(() => hosts.get(\"./worker.ts\").boot(units, settings)).catch((error) => post(JSON.stringify({ failure: { cause: \"load\", message: `the plugin's worker could not start: ${error instanceof Error ? error.message : String(error)}`, stack: null } })));\n})([\n";
const PARAMETERS: &str = "__vite_ssr_import__, __vite_ssr_dynamic_import__, __vite_ssr_exports__, __vite_ssr_exportAll__, __vite_ssr_import_meta__";
const REPLY_FRAME: usize = r#"{"reply":}"#.len();
const NOT_UNDERSTOOD: &str = "the plugin's worker sent a message the host does not understand";

pub trait Fetch {
    fn fetch(&self, name: &str, limit: u64) -> impl Future<Output = Result<Body, String>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub id: u32,
    pub kind: String,
    pub json: String,
    pub bytes: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Ready,
    Started(Offered),
    Reply(Reply),
    Asked(Asked),
    Settled,
    Loading,
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Posted {
    Text(String),
    Request {
        header: String,
        bytes: Option<Vec<u8>>,
    },
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Member<B> {
    Text(String),
    Bytes(B),
    Other,
}

impl Posted {
    pub fn shaped<B>(
        members: impl IntoIterator<Item = (String, Member<B>)>,
    ) -> Option<(String, Option<B>)> {
        let mut header = None;
        let mut bytes = None;
        for (name, member) in members {
            match (name.as_str(), member) {
                ("request", Member::Text(text)) if header.is_none() => header = Some(text),
                ("bytes", Member::Bytes(view)) if bytes.is_none() => bytes = Some(view),
                _ => return None,
            }
        }
        Some((header?, bytes))
    }
}

fn asked(mut header: String, bytes: Option<Vec<u8>>) -> Option<Asked> {
    if let Some(rest) = header.strip_prefix("storage\n") {
        let (id, body) = rest.split_once('\n')?;
        if bytes.is_some() || body.is_empty() {
            return None;
        }
        let id = serde_json::from_str::<u32>(id).ok()?;
        header.replace_range(..header.len() - body.len(), "");
        return Some(Asked {
            id,
            kind: String::from("storage"),
            json: header,
            bytes: None,
        });
    }
    let header = serde_json::from_str::<Value>(&header).ok()?;
    let [id, kind, json] = header.as_array()?.as_slice() else {
        return None;
    };
    Some(Asked {
        id: u32::try_from(id.as_u64()?).ok()?,
        kind: kind.as_str()?.to_owned(),
        json: json.as_str()?.to_owned(),
        bytes,
    })
}

struct Unit {
    name: String,
    stripped: Stripped,
    start: u32,
    lines: u32,
}

pub struct Script {
    text: String,
    units: Vec<Unit>,
    refusals: Vec<Failure>,
    limits: Limits,
    provides: bool,
}

struct Gathering<'a, F> {
    fetch: &'a F,
    budget: Budget,
    units: Vec<(String, Stripped)>,
    index: HashMap<String, usize>,
    unreadable: HashMap<String, Failure>,
    missing: HashMap<String, String>,
    resolutions: BTreeMap<String, Map<String, Value>>,
    refusals: Vec<Failure>,
}

impl<F: Fetch> Gathering<'_, F> {
    fn resolve(&self, base: usize, specifier: &str) -> Result<String, Failure> {
        let (from, stripped) = &self.units[base];
        let subject = module::import_subject(specifier);
        module::relative_import(from, specifier)
            .and_then(|(directory, relative)| module::lexical(&directory, relative, &subject))
            .map(|lexical| module::name_of(&lexical))
            .and_then(|name| module::loadable(&name, &subject).map(|()| name))
            .map_err(|failure| failure.at(stripped.request(specifier)))
    }

    async fn load(
        &mut self,
        name: &str,
        subject: &str,
        request: Option<Position>,
    ) -> Result<(usize, bool), Failure> {
        if let Some(index) = self.index.get(name) {
            return Ok((*index, false));
        }
        if let Some(failure) = self.unreadable.get(name) {
            return Err(failure.clone());
        }
        let fetched = match self.missing.get(name) {
            Some(reason) => Err(reason.clone()),
            None => self.fetch.fetch(name, self.budget.readable()).await,
        };
        let body = fetched.map_err(|reason| {
            self.missing.insert(name.to_owned(), reason.clone());
            refused(subject, &reason).at(request)
        })?;
        let language = Language::of(name).unwrap_or(Language::JavaScript);
        let stripped = self
            .admitted(name, body)
            .and_then(|source| strip_for_runner(name, &source, language))
            .inspect_err(|failure| {
                self.unreadable.insert(name.to_owned(), failure.clone());
            })?;
        let index = self.units.len();
        self.units.push((name.to_owned(), stripped));
        self.index.insert(name.to_owned(), index);
        Ok((index, true))
    }

    fn admitted(&mut self, name: &str, body: Body) -> Result<String, Failure> {
        let Body::Within(bytes) = body else {
            return Err(self.budget.over(name));
        };
        self.budget
            .admit(name, u64::try_from(bytes.len()).unwrap_or(u64::MAX))?;
        String::from_utf8(bytes).map_err(|_| {
            Failure::new(
                Cause::Load,
                format!("cannot read {name}: stream did not contain valid UTF-8"),
            )
        })
    }

    async fn follow(&mut self, base: usize, specifier: &str) -> Result<(usize, bool), Failure> {
        let name = self.resolve(base, specifier)?;
        let request = self.units[base].1.request(specifier);
        self.load(&name, &module::import_subject(specifier), request)
            .await
    }

    fn record(&mut self, base: usize, specifier: &str, outcome: Result<usize, Failure>) {
        let resolution = match outcome {
            Ok(index) => json!({ "module": self.units[index].0 }),
            Err(failure) => {
                let resolution =
                    json!({ "refused": self.refusals.len(), "message": failure.message });
                self.refusals.push(failure);
                resolution
            }
        };
        let from = self.units[base].0.clone();
        self.resolutions
            .entry(from)
            .or_default()
            .insert(specifier.to_owned(), resolution);
    }

    async fn closure(&mut self, root: usize, fatal: bool) -> Result<(), Failure> {
        let mut pending = vec![root];
        while let Some(base) = pending.pop() {
            for specifier in self.units[base].1.imports.clone() {
                let outcome = self.follow(base, &specifier).await;
                if let Ok((index, true)) = outcome {
                    pending.push(index);
                }
                match (fatal, outcome.map(|(index, _)| index)) {
                    (true, Err(failure)) => return Err(failure),
                    (_, outcome) => self.record(base, &specifier, outcome),
                }
            }
        }
        Ok(())
    }

    async fn dynamic(&mut self) {
        let mut base = 0;
        while base < self.units.len() {
            for specifier in self.units[base].1.dynamic.clone() {
                let outcome = self.follow(base, &specifier).await;
                if let Ok((index, true)) = outcome {
                    let _ = self.closure(index, false).await;
                }
                self.record(base, &specifier, outcome.map(|(index, _)| index));
            }
            base += 1;
        }
    }
}

pub(crate) fn misunderstood() -> Failure {
    Failure::new(Cause::Exception, NOT_UNDERSTOOD)
}

fn bounded(text: &str) -> String {
    if text.len() <= TEXT_LIMIT * 4 {
        text.to_owned()
    } else {
        shortened(text)
    }
}

fn hosts<'a>(sources: &[(&'a str, &str)]) -> Result<Vec<(&'a str, Stripped)>, Failure> {
    sources
        .iter()
        .map(|(name, source)| {
            strip_for_runner(name, source, Language::TypeScript).map(|stripped| (*name, stripped))
        })
        .collect()
}

fn line_count(text: &str) -> u32 {
    number(line_ends(text).count())
}

fn literal(text: &str) -> String {
    Value::from(text).to_string()
}

impl Script {
    pub async fn prepare<F: Fetch>(
        fetch: &F,
        entry: &str,
        version: &str,
        limits: Limits,
        verdicts: &Value,
    ) -> Result<Self, Failure> {
        let subject = module::entry_subject(entry);
        let name = module::lexical(Path::new(""), entry, &subject)
            .map(|lexical| module::name_of(&lexical))?;
        module::loadable(&name, &subject)?;
        let mut gathering = Gathering {
            fetch,
            budget: Budget::new(limits.memory),
            units: Vec::new(),
            index: HashMap::new(),
            unreadable: HashMap::new(),
            missing: HashMap::new(),
            resolutions: BTreeMap::new(),
            refusals: Vec::new(),
        };
        gathering.load(&name, &subject, None).await?;
        gathering.closure(0, true).await?;
        gathering.dynamic().await;
        let settings = json!({
            "entry": name,
            "version": version,
            "limit": limits.memory / RESULT_SHARE,
            "verdicts": verdicts,
            "resolutions": gathering.resolutions,
        });
        let hosts = hosts(&HOSTS)?;
        Ok(Self::compose(
            &hosts,
            gathering.units,
            &settings.to_string(),
            gathering.refusals,
            limits,
        ))
    }

    fn compose(
        hosts: &[(&str, Stripped)],
        units: Vec<(String, Stripped)>,
        settings: &str,
        refusals: Vec<Failure>,
        limits: Limits,
    ) -> Self {
        let mut text = String::from("\"use strict\";\n(function (units, settings) {\n");
        text.push_str(LINKER);
        for (name, stripped) in hosts {
            let _ = write!(
                text,
                "host({}, async function ({PARAMETERS}) {{\n{}\n}}),\n",
                literal(name),
                stripped.code
            );
        }
        text.push_str(BOOT);
        let mut placed = Vec::with_capacity(units.len());
        for (name, stripped) in units {
            let _ = writeln!(
                text,
                "[{}, function () {{ return async ({PARAMETERS}) => {{",
                literal(&name)
            );
            let start = line_count(&text) + 1;
            let lines = line_count(&stripped.code) + 1;
            text.push_str(&stripped.code);
            text.push_str("\n}; }.call(undefined)],\n");
            placed.push(Unit {
                name,
                stripped,
                start,
                lines,
            });
        }
        let _ = writeln!(text, "], {});", literal(settings));
        Self {
            text,
            units: placed,
            refusals,
            limits,
            provides: false,
        }
    }

    #[must_use]
    pub fn providing(self, provides: bool) -> Self {
        Self { provides, ..self }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn modules(&self) -> Vec<&str> {
        self.units.iter().map(|unit| unit.name.as_str()).collect()
    }

    #[must_use]
    pub fn request(offer: Offer, member: &str, arguments: &[Value], verdicts: &Value) -> String {
        json!([offer.target(), member, arguments, verdicts]).to_string()
    }

    #[must_use]
    pub fn settlement(completion: Completion) -> (String, Option<Vec<u8>>) {
        let (ok, text, bytes) = match completion.outcome {
            Ok(delivery) => (true, delivery.value.to_string(), delivery.bytes),
            Err(message) => (false, message, None),
        };
        (json!([completion.id, ok, text]).to_string(), bytes)
    }

    pub const START_UP: Duration = Duration::from_secs(30);

    #[must_use]
    pub fn beginning() -> String {
        json!(["begin"]).to_string()
    }

    #[must_use]
    pub fn stalled() -> Failure {
        Failure::new(
            Cause::Load,
            format!(
                "the plugin's worker did not start within {} ms",
                Self::START_UP.as_millis()
            ),
        )
    }

    #[must_use]
    pub fn asking() -> String {
        json!(["requests"]).to_string()
    }

    #[must_use]
    pub fn settling(id: u64, settlement: &Settlement) -> String {
        match settlement {
            Settlement::Fulfil(None) => json!(["settle", id, true]),
            Settlement::Fulfil(Some(value)) => json!(["settle", id, true, value]),
            Settlement::Reject(reason) => json!(["settle", id, false, reason]),
        }
        .to_string()
    }

    #[must_use]
    pub fn showing(shown: bool) -> String {
        json!(["show", shown]).to_string()
    }

    pub fn requested(reply: Reply) -> Result<Vec<HostRequest>, Failure> {
        match reply {
            Reply::Value(list) => Ok(HostRequest::listed(&list)),
            Reply::Unchanged | Reply::Waiting => Err(misunderstood()),
        }
    }

    #[must_use]
    pub fn overdue(&self) -> Failure {
        overtime(self.limits)
    }

    #[must_use]
    pub fn crashed(message: &str) -> Failure {
        Failure::new(
            Cause::Load,
            format!("the plugin's worker stopped: {}", shortened(message)),
        )
    }

    fn locate(&self, stack: &str, source: &str) -> Option<Position> {
        frames(stack)
            .filter(|(file, _, _)| *file == source)
            .find_map(|(_, line, column)| {
                let unit = self
                    .units
                    .iter()
                    .find(|unit| line >= unit.start && line - unit.start < unit.lines)?;
                unit.stripped.original(line - unit.start + 1, column)
            })
    }

    #[must_use]
    pub fn answer(&self, message: &str, source: &str) -> Answer {
        let limit = self.limits.memory / RESULT_SHARE;
        if message.starts_with(r#"{"reply":"#) && message.len().saturating_sub(REPLY_FRAME) > limit
        {
            return Answer::Failed(oversized(limit));
        }
        let understood = serde_json::from_str::<Map<String, Value>>(message)
            .ok()
            .filter(|fields| fields.len() == 1)
            .and_then(|fields| fields.into_iter().next())
            .and_then(|(kind, payload)| self.interpret(&kind, payload, source));
        understood.unwrap_or_else(|| Answer::Failed(misunderstood()))
    }

    #[must_use]
    pub fn asked(header: impl Into<String>, bytes: Option<Vec<u8>>) -> Answer {
        asked(header.into(), bytes).map_or_else(|| Answer::Failed(misunderstood()), Answer::Asked)
    }

    #[must_use]
    pub fn received(&self, posted: Posted, source: &str) -> Answer {
        match posted {
            Posted::Text(text) => self.answer(&text, source),
            Posted::Request { header, bytes } => Self::asked(header, bytes),
            Posted::Unreadable => Answer::Failed(misunderstood()),
        }
    }

    fn interpret(&self, kind: &str, payload: Value, source: &str) -> Option<Answer> {
        match kind {
            "started" => {
                let offered = Offered {
                    screen: payload.get("screen")?.as_bool()?,
                    command: payload.get("command")?.as_bool()?,
                    provider: payload.get("provider")?.as_bool()?,
                    stopping: payload.get("stopping")?.as_bool()?,
                };
                Some(
                    offered
                        .registered(self.provides)
                        .map_or_else(Answer::Failed, Answer::Started),
                )
            }
            "reply" => Some(Answer::Reply(Reply::Value(payload))),
            "waiting" => (payload == Value::Bool(true)).then_some(Answer::Reply(Reply::Waiting)),
            "unchanged" => {
                (payload == Value::Bool(true)).then_some(Answer::Reply(Reply::Unchanged))
            }
            "settled" => (payload == Value::Bool(true)).then_some(Answer::Settled),
            "loading" => (payload == Value::Bool(true)).then_some(Answer::Loading),
            "ready" => (payload == Value::Bool(true)).then_some(Answer::Ready),
            "failure" => self.failure(&payload, source).map(Answer::Failed),
            _ => None,
        }
    }

    fn failure(&self, payload: &Value, source: &str) -> Option<Failure> {
        if let Some(refused) = payload.get("refused") {
            let index = usize::try_from(refused.as_u64()?).ok()?;
            return self.refusals.get(index).cloned();
        }
        let cause = match payload.get("cause")?.as_str()? {
            "load" => Cause::Load,
            "exception" => Cause::Exception,
            "registration" => Cause::Registration,
            _ => return None,
        };
        let message = bounded(payload.get("message")?.as_str()?);
        let stack = match payload.get("stack")? {
            Value::Null => None,
            Value::String(stack) => Some(stack.as_str()),
            _ => return None,
        };
        let position = stack.and_then(|stack| self.locate(stack, source));
        Some(Failure::new(cause, message).at(position))
    }
}

#[cfg(test)]
mod tests {
    use super::hosts;
    use crate::failure::Cause;

    #[test]
    fn a_host_module_that_does_not_strip_fails_the_start() {
        let failure = hosts(&[("./broken.ts", "const = ;\n")])
            .err()
            .map(|failure| failure.cause);
        assert_eq!(failure, Some(Cause::Load));
    }
}
