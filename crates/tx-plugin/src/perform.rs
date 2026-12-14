use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt,
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use reqwest::{
    Method, Url,
    blocking::{Client, Response},
    header::LOCATION,
    redirect::Policy,
};
use rustix::{
    io::Errno,
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};
use serde_json::json;

use crate::capability::{
    Completion, Context, Delivery, Effect, ExecRequest, FetchRequest, Fetched, Gate, HOPS,
    OUTPUT_BOUND, Outcome, PluginInfo, RESPONSE_BOUND, UNKNOWN, is_redirect, joined, listing,
    origin, too_large, unowned,
};
use crate::{
    block::block_on,
    sleep::{Clock, Sleeps},
    storage::{Shelf, stored},
};

pub type Notify = Arc<dyn Fn() + Send + Sync>;
pub type Clocked = Arc<dyn Clock + Send + Sync>;
pub type Listing = Arc<dyn Fn() -> Vec<PluginInfo> + Send + Sync>;
pub type Shelved = Arc<dyn Shelf + Send + Sync>;

fn reason<T, E: fmt::Display>(result: Result<T, E>, context: &str) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}

fn desktop_origin(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    origin(parsed.scheme(), parsed.host_str()?, parsed.port())
}

fn client() -> Result<Client, String> {
    reason(
        Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .build(),
        "tx.fetch failed: no HTTP client could be made",
    )
}

fn too_many(url: &str) -> String {
    format!("tx.fetch failed: the request to {url} was redirected more than {HOPS} times")
}

fn ran(status: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Delivery {
    Delivery::value(json!({
        "status": status,
        "stdout": String::from_utf8_lossy(stdout),
        "stderr": String::from_utf8_lossy(stderr),
    }))
}

const STRIPPED: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];

struct Hop {
    url: Url,
    method: Method,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
}

fn send(client: &Client, hop: &Hop) -> reqwest::Result<Response> {
    let mut builder = client.request(hop.method.clone(), hop.url.clone());
    for (name, value) in &hop.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = &hop.body {
        builder = builder.body(body.clone());
    }
    builder.send()
}

fn next(
    gate: &Gate,
    mut hop: Hop,
    status: u16,
    location: &str,
    first: &str,
) -> Result<Hop, String> {
    let url = reason(
        hop.url.join(location),
        &format!(
            "tx.fetch failed: the request to {first} redirected to a location that is not a URL"
        ),
    )?;
    let to = desktop_origin(url.as_str());
    gate.fetch(url.as_str(), to.as_deref())?;
    if to != desktop_origin(hop.url.as_str()) {
        hop.headers
            .retain(|(name, _)| !STRIPPED.contains(&name.to_ascii_lowercase().as_str()));
    }
    if status == 303 || (matches!(status, 301 | 302) && hop.method == Method::POST) {
        hop.method = Method::GET;
        hop.body = None;
    }
    hop.url = url;
    Ok(hop)
}

fn received(response: Response, first: &str) -> Outcome {
    let status = response.status().as_u16();
    if response
        .content_length()
        .is_some_and(|length| length > RESPONSE_BOUND)
    {
        return Err(too_large(first));
    }
    let headers = joined(
        response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect(),
    );
    let mut bytes = Vec::new();
    reason(
        response.take(RESPONSE_BOUND + 1).read_to_end(&mut bytes),
        &format!("tx.fetch failed: the response to {first} could not be read"),
    )?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > RESPONSE_BOUND {
        return Err(too_large(first));
    }
    Ok(Fetched {
        status,
        headers,
        bytes,
    }
    .delivery())
}

fn fetch(client: &Client, gate: &Gate, request: FetchRequest) -> Outcome {
    let first = request.url;
    let parsed = Url::parse(&first);
    let unparsed = format!("tx.fetch failed: {first:?} is not a URL");
    let url = reason(parsed, &unparsed)?;
    let mut hop = Hop {
        url,
        method: reason(
            Method::from_bytes(request.method.as_bytes()),
            &format!(
                "tx.fetch failed: {:?} is not an HTTP method",
                request.method
            ),
        )?,
        headers: request.headers,
        body: request.body,
    };
    for _ in 0..=HOPS {
        let response = reason(
            send(client, &hop),
            &format!("tx.fetch failed: the request to {first} failed"),
        )?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get(LOCATION)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
        match location.filter(|_| is_redirect(status, true)) {
            Some(location) => hop = next(gate, hop, status, &location, &first)?,
            None => return received(response, &first),
        }
    }
    Err(too_many(&first))
}

fn empty() -> Box<dyn Read + Send> {
    Box::new(io::empty())
}

fn boxed(stream: impl Read + Send + 'static) -> Box<dyn Read + Send> {
    Box::new(stream)
}

fn stop(group: Pid) {
    let _ = kill_process_group(group, Signal::KILL);
}

fn collect(stream: Box<dyn Read + Send>, group: Pid) -> thread::JoinHandle<Option<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let most = u64::try_from(OUTPUT_BOUND).unwrap_or(u64::MAX) + 1;
        drop(stream.take(most).read_to_end(&mut bytes));
        if bytes.len() > OUTPUT_BOUND {
            stop(group);
            return None;
        }
        Some(bytes)
    })
}

fn feed(stdin: Option<ChildStdin>, text: Option<String>) {
    if let (Some(mut stdin), Some(text)) = (stdin, text) {
        drop(stdin.write_all(text.as_bytes()));
    }
}

fn finish(mut child: Child, program: &str, stdin: Option<String>) -> Outcome {
    let group = Pid::from_child(&child);
    let input = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let feeding = thread::spawn(move || feed(input, stdin));
    let stdout = collect(stdout.map_or(empty(), boxed), group);
    let stderr = collect(stderr.map_or(empty(), boxed), group);
    let exited = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
    while waitid(WaitId::Pid(group), exited).err() == Some(Errno::INTR) {}
    stop(group);
    let stdout = stdout.join().ok().flatten();
    let stderr = stderr.join().ok().flatten();
    drop(feeding.join());
    let waited = child.wait();
    let failed = format!("tx.exec failed while running {program:?}");
    let status = reason(waited, &failed)?;
    match (stdout, stderr) {
        (Some(stdout), Some(stderr)) => Ok(ran(status.code(), &stdout, &stderr)),
        _ => Err(format!(
            "tx.exec failed: {program:?} wrote more than {OUTPUT_BOUND} bytes to one stream, and was stopped"
        )),
    }
}

fn exec(request: ExecRequest) -> Outcome {
    let mut command = Command::new(&request.program);
    command.args(&request.args);
    if let Some(cwd) = &request.cwd {
        command.current_dir(cwd);
    }
    let (stdin, output) = if request.attach {
        (Stdio::inherit(), [Stdio::inherit(), Stdio::inherit()])
    } else if request.stdin.is_some() {
        (Stdio::piped(), [Stdio::piped(), Stdio::piped()])
    } else {
        (Stdio::null(), [Stdio::piped(), Stdio::piped()])
    };
    let [stdout, stderr] = output;
    command.stdin(stdin).stdout(stdout).stderr(stderr);
    if !request.attach {
        command.process_group(0);
    }
    let program = &request.program;
    let mut child = reason(
        command.spawn(),
        &format!("tx.exec could not start {program:?}"),
    )?;
    if request.attach {
        let waited = child.wait();
        let failed = format!("tx.exec failed while running {program:?}");
        let status = reason(waited, &failed)?;
        return Ok(ran(status.code(), &[], &[]));
    }
    finish(child, program, request.stdin)
}

pub(crate) struct Host {
    gate: Gate,
    context: Cell<Context>,
    outstanding: Cell<usize>,
    sender: mpsc::Sender<Completion>,
    receiver: mpsc::Receiver<Completion>,
    effects: RefCell<Vec<Effect>>,
    notify: Option<Notify>,
    listing: Listing,
    shelf: Option<Shelved>,
    client: OnceCell<Result<Client, String>>,
    sleeps: RefCell<Sleeps>,
    clock: Clocked,
}

pub(crate) struct During<'a>(&'a Host, Context);

impl Drop for During<'_> {
    fn drop(&mut self) {
        self.0.context.set(self.1);
    }
}

impl Host {
    pub(crate) fn new(
        gate: Gate,
        notify: Option<Notify>,
        listing: Listing,
        shelf: Option<Shelved>,
        clock: Clocked,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            gate,
            context: Cell::new(Context::default()),
            outstanding: Cell::new(0),
            sender,
            receiver,
            effects: RefCell::default(),
            notify,
            listing,
            shelf,
            client: OnceCell::new(),
            sleeps: RefCell::default(),
            clock,
        }
    }

    pub(crate) fn during(&self, context: Context) -> During<'_> {
        let before = self.context.replace(context);
        During(self, before)
    }

    pub(crate) fn effects(&self) -> Vec<Effect> {
        self.effects.take()
    }

    pub(crate) fn outstanding(&self) -> bool {
        self.outstanding.get() > 0 || self.until().is_some()
    }

    fn received(&self, completion: Option<Completion>) -> Option<Completion> {
        if completion.is_some() {
            self.outstanding
                .set(self.outstanding.get().saturating_sub(1));
        }
        completion
    }

    pub(crate) fn ready(&self) -> Option<Completion> {
        self.received(self.receiver.try_recv().ok())
            .or_else(|| self.slept())
    }

    pub(crate) fn wait(&self) -> Option<Completion> {
        loop {
            if let Some(slept) = self.slept() {
                return Some(slept);
            }
            let Some(until) = self.until() else {
                return self.received(self.receiver.recv().ok());
            };
            if let Ok(completion) = self.receiver.recv_timeout(until) {
                return self.received(Some(completion));
            }
        }
    }

    fn slept(&self) -> Option<Completion> {
        self.sleeps.borrow_mut().due(self.clock.now())
    }

    pub(crate) fn until(&self) -> Option<Duration> {
        self.sleeps.borrow().until(self.clock.now())
    }

    pub(crate) fn forget(&self) {
        self.sleeps.borrow_mut().clear();
    }

    fn complete(&self, id: u32, work: impl FnOnce() -> Outcome + Send + 'static) {
        self.outstanding.set(self.outstanding.get() + 1);
        let sender = self.sender.clone();
        let notify = self.notify.clone();
        thread::spawn(move || {
            drop(sender.send(Completion {
                id,
                outcome: work(),
            }));
            if let Some(notify) = notify {
                notify();
            }
        });
    }

    pub(crate) fn request(
        &self,
        id: u32,
        kind: &str,
        json: &str,
        bytes: Option<Vec<u8>>,
    ) -> Option<String> {
        let context = self.context.get();
        let outcome = match kind {
            "clipboard" | "open" => self.effect(context, kind, json),
            "list" => self.gate.list().map(|()| {
                let value = listing(&(self.listing)());
                self.complete(id, move || Ok(Delivery::value(value)));
            }),
            "fetch" => self.fetch(id, json, bytes),
            "exec" => self.exec(id, context, json),
            "storage" => block_on(stored(
                &self.gate,
                self.shelf.as_deref().map(|shelf| shelf as &dyn Shelf),
                json,
            ))
            .map(|delivery| self.complete(id, move || Ok(delivery))),
            "sleep" => self.sleeps.borrow_mut().sleep(id, json, self.clock.now()),
            "use" => serde_json::from_str::<String>(json)
                .map_err(|_| UNKNOWN.to_owned())
                .and_then(|provider| self.gate.uses(&provider)),
            _ => Err(UNKNOWN.to_owned()),
        };
        outcome.err()
    }

    fn effect(&self, context: Context, kind: &str, json: &str) -> Result<(), String> {
        let Ok(text) = serde_json::from_str::<String>(json) else {
            return Err(UNKNOWN.to_owned());
        };
        let effect = if kind == "open" {
            self.gate.open(context)?;
            if !(self.listing)().iter().any(|plugin| plugin.name == text) {
                return Err(unowned(&text));
            }
            Effect::Open(text)
        } else {
            self.gate.clipboard(context, &text)?;
            Effect::Clipboard(text)
        };
        self.effects.borrow_mut().push(effect);
        Ok(())
    }

    fn exec(&self, id: u32, context: Context, json: &str) -> Result<(), String> {
        let request = ExecRequest::parse(json)?;
        self.gate.exec(context, &request)?;
        self.complete(id, move || exec(request));
        Ok(())
    }

    fn fetch(&self, id: u32, json: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        let request = FetchRequest::parse(json, bytes)?;
        self.gate
            .fetch(&request.url, desktop_origin(&request.url).as_deref())?;
        let client = self.client.get_or_init(client).clone()?;
        let gate = self.gate.clone();
        self.complete(id, move || fetch(&client, &gate, request));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
            mpsc,
        },
        time::Duration,
    };

    use super::{Clocked, Host, desktop_origin, reason};
    use crate::{
        capability::{Context, Effect, Gate, Grant, PluginInfo, Target, UNKNOWN, unprovided},
        sleep::Clock,
    };

    #[derive(Default)]
    struct Ticking {
        millis: AtomicU64,
        step: u64,
    }

    impl Clock for Ticking {
        fn now(&self) -> Duration {
            Duration::from_millis(self.millis.fetch_add(self.step, Ordering::SeqCst))
        }
    }

    fn still() -> Clocked {
        Arc::new(Ticking::default())
    }

    fn timed(grant: Grant, clock: Clocked) -> Host {
        Host::new(
            Gate::new(grant, Target::Desktop),
            None,
            Arc::new(Vec::new),
            None,
            clock,
        )
    }

    fn host(grant: Grant) -> Host {
        timed(grant, still())
    }

    #[test]
    fn a_sleep_needs_no_capability_and_comes_due_by_the_clock() {
        let host = timed(
            Grant::default(),
            Arc::new(Ticking {
                millis: AtomicU64::new(0),
                step: 10,
            }),
        );
        assert!(!host.outstanding());
        assert_eq!(host.until(), None);
        assert_eq!(host.request(1, "sleep", "100", None), None);
        assert_eq!(
            host.request(2, "sleep", "\"0\"", None),
            Some(UNKNOWN.to_owned())
        );
        assert!(host.outstanding());
        assert_eq!(host.wait().map(|completion| completion.id), Some(1));
        assert!(!host.outstanding());
        assert_eq!(host.request(3, "sleep", "100", None), None);
        assert_eq!(host.ready(), None);
        host.forget();
        assert!(!host.outstanding());
        assert_eq!(host.until(), None);
    }

    #[test]
    fn a_completion_that_arrives_while_a_sleep_is_pending_is_delivered_first() {
        let host = host(Grant {
            plugins: true,
            ..Grant::default()
        });
        assert_eq!(host.request(1, "sleep", "60000", None), None);
        assert_eq!(host.until(), Some(Duration::from_secs(60)));
        assert_eq!(host.request(2, "list", "null", None), None);
        assert_eq!(host.wait().map(|completion| completion.id), Some(2));
        assert!(host.outstanding());
    }

    #[test]
    fn a_request_in_a_form_tx_does_not_know_is_refused() {
        let host = host(Grant {
            clipboard: true,
            plugins: true,
            ..Grant::default()
        });
        let _key = host.during(Context {
            headless: false,
            key: true,
        });
        for kind in ["clipboard", "open", "use"] {
            assert_eq!(
                host.request(1, kind, "not json", None),
                Some(UNKNOWN.to_owned())
            );
        }
        assert_eq!(
            host.request(1, "store", "{}", None),
            Some(UNKNOWN.to_owned())
        );
        assert_eq!(host.effects(), Vec::new());
        assert!(!host.outstanding());
        assert!(host.ready().is_none());
    }

    #[test]
    fn an_approved_storage_declaration_without_a_shelf_is_refused_as_not_provided() {
        let host = host(Grant {
            storage: Some(String::from("tools/notes")),
            ..Grant::default()
        });
        assert_eq!(
            host.request(1, "storage", r#"{"op": "read", "key": "k"}"#, None),
            Some(unprovided("storage", ""))
        );
        assert!(!host.outstanding());
    }

    fn board() -> Vec<PluginInfo> {
        vec![PluginInfo {
            name: String::from("board"),
            marketplace: String::from("tools"),
            description: None,
        }]
    }

    #[test]
    fn every_kind_of_request_is_answered_and_a_completion_wakes_the_host() {
        let (wake, woken) = mpsc::channel();
        let host = Host::new(
            Gate::new(
                Grant {
                    clipboard: true,
                    plugins: true,
                    fetch: vec![String::from("https://api.example.com")],
                    exec: vec![String::from("printf")],
                    ..Grant::default()
                },
                Target::Desktop,
            ),
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(board),
            None,
            still(),
        );
        let _key = host.during(Context {
            headless: false,
            key: true,
        });
        assert_eq!(host.request(1, "clipboard", "\"copied\"", None), None);
        assert_eq!(host.request(2, "open", "\"board\"", None), None);
        assert!(host.request(3, "open", "\"nosuch\"", None).is_some());
        assert!(host.request(4, "fetch", "not json", None).is_some());
        assert!(host.request(5, "exec", "not json", None).is_some());
        assert_eq!(
            host.effects(),
            [
                Effect::Clipboard(String::from("copied")),
                Effect::Open(String::from("board")),
            ]
        );
        assert_eq!(host.request(6, "list", "null", None), None);
        woken.recv().expect("the listing wakes the host");
        assert_eq!(host.wait().map(|completion| completion.id), Some(6));
    }

    #[test]
    fn only_an_http_url_without_credentials_has_an_origin() {
        assert_eq!(
            desktop_origin("HTTPS://Api.Example.com:443/a?b"),
            Some("https://api.example.com".to_owned())
        );
        assert_eq!(
            desktop_origin("http://[::1]:8080/"),
            Some("http://[::1]:8080".to_owned())
        );
        for url in [
            "not a url",
            "ftp://example.com/",
            "https://user@example.com/",
            "https://:secret@example.com/",
            "data:text/plain,hi",
        ] {
            assert_eq!(desktop_origin(url), None, "{url}");
        }
    }

    #[test]
    fn a_completion_without_anyone_to_notify_is_still_delivered() {
        let host = host(Grant {
            plugins: true,
            ..Grant::default()
        });
        assert_eq!(host.request(3, "list", "null", None), None);
        assert!(host.outstanding());
        let completion = host.wait().map(|completion| completion.id);
        assert_eq!(completion, Some(3));
        assert!(!host.outstanding());
    }

    #[test]
    fn a_failure_is_described_with_its_context() {
        let failed: Result<(), &str> = Err("gone");
        assert_eq!(reason(failed, "cannot"), Err("cannot: gone".to_owned()));
        let kept: Result<(), &str> = Ok(());
        assert_eq!(reason(kept, "cannot"), Ok(()));
    }
}
