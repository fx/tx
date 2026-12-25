use std::{
    fs,
    io::{BufRead, BufReader, Read},
    iter,
    net::TcpStream,
    os::unix::fs::symlink,
    path::Path,
};

use serde_json::{Value, json};

use crate::{
    support::{Sandbox, git},
    web::{CLOSED, Web, vendored},
};

const COMMENT: &str = ": open\n\n";
const FACE: &[(&str, &str)] = &[("face.ts", "")];

pub struct Events {
    stream: BufReader<TcpStream>,
    pub head: String,
    unread: String,
}

impl Events {
    pub fn open(web: &Web) -> Self {
        let head = format!("GET /-/events HTTP/1.1\r\nHost: {}", web.address);
        let mut events = Self {
            stream: BufReader::new(web.opened(&head, b"")),
            head: String::new(),
            unread: String::new(),
        };
        while !events.head.ends_with("\r\n\r\n") {
            let line = events.line();
            events.head.push_str(&line);
        }
        events
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        let read = self.stream.read_line(&mut line).expect("a line");
        assert_ne!(read, 0, "the stream ended after {:?}", self.unread);
        line
    }

    fn next(&mut self) -> String {
        loop {
            if let Some((event, rest)) = self.unread.split_once("\n\n") {
                let event = format!("{event}\n\n");
                self.unread = rest.to_owned();
                return event;
            }
            let size = self.line();
            let size = usize::from_str_radix(size.trim_end(), 16).expect("a size");
            let mut chunk = vec![0; size + 2];
            self.stream.read_exact(&mut chunk).expect("a chunk");
            chunk.truncate(size);
            self.unread
                .push_str(&String::from_utf8(chunk).expect("events of text"));
        }
    }

    pub fn catalog(&mut self) -> Value {
        let event = iter::repeat_with(|| self.next())
            .find(|event| event != COMMENT)
            .expect("an event");
        let data = event.strip_prefix("data: ").expect("data");
        serde_json::from_str(data).expect("JSON")
    }
}

fn faced(catalog: &Value, name: &str) -> Value {
    catalog
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["name"] == name))
        .map(|entry| entry["face"].clone())
        .expect("the plugin is listed")
}

fn edited(root: &Path) -> String {
    fs::write(root.join("face.ts"), "export default 1;\n").expect("an edit");
    git(root, &["commit", "--quiet", "--all", "-m", "edit"]);
    git(root, &["rev-parse", "HEAD"])
}

#[test]
fn a_page_is_told_what_is_installed_as_the_host_lists_it_and_which_faces_are_served() {
    let (sandbox, _) = Sandbox::with_web();
    let manifest = r#"{"name": "lister", "entry": "lister.ts", "capabilities": {"plugins": true}}"#;
    let command = "tx.command(async ({ out }) => out(JSON.stringify(await tx.plugins.list())));\n";
    sandbox.cloned("lists", manifest, &[("lister.ts", command)]);
    sandbox.approved("lists");
    let tools = sandbox.cloned(
        "tools",
        r#"{"name": "notes", "web": {"module": "face.ts", "styles": ["a b.css", "./c#.css"]}, "description": "", "home": true},
           {"name": "lister", "web": "face.ts"},
           {"name": "clock", "web": "face.ts", "entry": "face.ts", "description": "Tells <time> caf\u00e9"},
           {"name": "apart", "web": {"module": "face.ts", "sandbox": true}},
           {"name": "withheld", "web": "face.ts", "capabilities": {"browse": true}}"#,
        &[("face.ts", ""), ("a b.css", ""), ("c#.css", "")],
    );
    sandbox.raw_marketplace(
        "ahead",
        r#"{"tx": "^99.0.0", "plugins": [{"name": "early", "web": "face.ts"}, {"name": "notes", "web": "face.ts"}]}"#,
        FACE,
    );
    let web = Web::local(sandbox);
    let mut events = Events::open(&web);
    assert!(
        events.head.starts_with("HTTP/1.1 200 OK\r\n"),
        "{}",
        events.head
    );
    for header in [
        "content-type: text/event-stream",
        "cache-control: no-store",
        "cross-origin-resource-policy: same-origin",
        "x-content-type-options: nosniff",
        "referrer-policy: no-referrer",
        &format!("content-security-policy: {CLOSED}"),
    ] {
        assert!(
            events.head.contains(&format!("\r\n{header}\r\n")),
            "{header}: {}",
            events.head
        );
    }
    let mut catalog = events.catalog();
    let at = |path: &str| format!("/-/m/tools/{tools}/{path}");
    assert_eq!(
        catalog,
        json!([
            { "name": "lister", "marketplace": "lists", "entry": true, "home": false },
            { "name": "web", "marketplace": "standard", "entry": true, "home": false },
            { "name": "notes", "marketplace": "tools", "description": "", "entry": false, "home": true,
              "face": { "module": at("face.ts"), "styles": [at("a b.css"), at("c%23.css")] } },
            { "name": "clock", "marketplace": "tools", "description": "Tells <time> caf\u{e9}", "entry": true, "home": false,
              "face": { "module": at("face.ts"), "styles": [] } },
            { "name": "apart", "marketplace": "tools", "entry": false, "home": false },
            { "name": "withheld", "marketplace": "tools", "entry": false, "home": false },
        ])
    );
    let ran = web.sandbox.run(&["lister"]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    for entry in catalog.as_array_mut().expect("a list") {
        let entry = entry.as_object_mut().expect("an entry");
        entry.remove("home");
        entry.remove("face");
    }
    assert_eq!(
        catalog,
        serde_json::from_str::<Value>(&ran.out).expect("JSON")
    );
    for target in ["/-/plugins", "/-/events/notes"] {
        assert_eq!(web.get(target).status, 404, "{target}");
    }
}

#[test]
fn the_stream_is_asked_for_with_get_or_head_under_a_given_name() {
    let (sandbox, _) = Sandbox::with_web();
    let web = Web::local(sandbox);
    let asked =
        |method: &str, host: &str| web.raw(&format!("{method} /-/events HTTP/1.1\r\nHost: {host}"));
    let headed = asked("HEAD", "localhost");
    assert_eq!(headed.status, 200, "{headed:?}");
    assert_eq!(headed.header("content-type"), Some("text/event-stream"));
    assert!(headed.body.is_empty(), "{headed:?}");
    let posted = asked("POST", "localhost");
    assert_eq!(posted.status, 405, "{posted:?}");
    assert_eq!(posted.header("allow"), Some("GET, HEAD"));
    assert_eq!(asked("GET", "attacker.example").status, 421);
}

#[test]
fn a_quiet_stream_gets_comments_and_a_change_gets_the_whole_catalog_again() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned("tools", r#"{"name": "notes", "web": "face.ts"}"#, FACE);
    let root = sandbox.data().join("tx/marketplaces/tools");
    let web = Web::local(sandbox);
    let mut events = Events::open(&web);
    let before = events.catalog();
    assert_eq!(events.next(), COMMENT);
    let commit = edited(&root);
    let mut after = events.catalog();
    assert_eq!(
        faced(&after, "notes"),
        json!({ "module": format!("/-/m/tools/{commit}/face.ts"), "styles": [] })
    );
    let last = after.as_array().expect("a list").len() - 1;
    after[last]["face"] = faced(&before, "notes");
    assert_eq!(after, before);
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_listing_that_fails_keeps_the_stream_and_is_told_once() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned("tools", r#"{"name": "notes", "web": "face.ts"}"#, FACE);
    let installed = sandbox.data().join("tx/marketplaces");
    let [kept, linked, blocked] = ["kept", "linked", "blocked"].map(|name| sandbox.path(name));
    fs::rename(&installed, &kept).expect("the marketplaces are put aside");
    symlink(&kept, &installed).expect("a link in their place");
    symlink(&kept, &linked).expect("another");
    fs::write(&blocked, "").expect("a file");
    let web = Web::local(sandbox);
    let mut events = Events::open(&web);
    let before = faced(&events.catalog(), "notes");
    fs::rename(&blocked, &installed).expect("the marketplaces cannot be read");
    assert_eq!(events.next(), COMMENT);
    let commit = edited(&kept.join("tools"));
    fs::rename(&linked, &installed).expect("the marketplaces are back");
    let after = faced(&events.catalog(), "notes");
    assert_ne!(after, before);
    assert_eq!(after["module"], format!("/-/m/tools/{commit}/face.ts"));
    let said = web.stopped();
    assert!(said.starts_with("tx web: tx.marketplaces.list"), "{said}");
    assert_eq!(said.lines().count(), 1, "{said}");
}

const LISTER: &str = "import { listing } from \"./installed.ts\";\n\ntx.command(async ({ out }) => {\n  const { latest, next } = listing();\n  const before = await latest();\n  const [one, other] = [next(), next()];\n  const after = await one;\n  out(JSON.stringify([one === other, after === before, next() === one]));\n});\n";

#[test]
fn streams_share_the_next_listing_which_is_taken_anew() {
    let sandbox = Sandbox::new();
    let own = |name: &str| fs::read_to_string(vendored().join(name)).expect("the source");
    sandbox.marketplace(
        "tools",
        r#"{"name": "turns", "entry": "said.ts", "capabilities": {"marketplaces": true}}"#,
        &[
            ("said.ts", LISTER),
            ("installed.ts", &own("installed.ts")),
            ("answers.ts", &own("answers.ts")),
            ("policy.ts", &own("policy.ts")),
        ],
    );
    sandbox.approved("tools");
    let ran = sandbox.run(&["turns"]);
    assert_eq!(ran.out, "[true,false,false]", "{ran:?}");
}
