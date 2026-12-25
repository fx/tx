use std::{
    fs,
    io::{BufRead, BufReader, Read},
    iter,
    net::TcpStream,
    os::unix::fs::symlink,
    path::Path,
    time::Instant,
};

use serde_json::{Value, json};

use crate::{
    support::{PATIENCE, Sandbox, finished, git, plugin},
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
        self.within(Instant::now())
    }

    fn within(&mut self, started: Instant) -> String {
        loop {
            assert!(started.elapsed() < PATIENCE, "no event came in time");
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
        let started = Instant::now();
        let event = iter::repeat_with(|| self.within(started))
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
fn a_listing_that_fails_is_told_and_keeps_the_stream() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned("tools", r#"{"name": "notes", "web": "face.ts"}"#, FACE);
    let installed = sandbox.data().join("tx/marketplaces");
    let [kept, linked, blocked] = ["kept", "linked", "blocked"].map(|name| sandbox.path(name));
    fs::rename(&installed, &kept).expect("the marketplaces are put aside");
    symlink(&kept, &installed).expect("a link in their place");
    symlink(&kept, &linked).expect("another");
    fs::write(&blocked, "").expect("a file");
    let mut web = Web::local(sandbox);
    let mut events = Events::open(&web);
    let before = faced(&events.catalog(), "notes");
    fs::rename(&blocked, &installed).expect("the marketplaces cannot be read");
    let said = web.complaint();
    assert!(said.starts_with("tx web: tx.marketplaces.list"), "{said}");
    let commit = edited(&kept.join("tools"));
    fs::rename(&linked, &installed).expect("the marketplaces are back");
    let after = faced(&events.catalog(), "notes");
    assert_ne!(after, before);
    assert_eq!(after["module"], format!("/-/m/tools/{commit}/face.ts"));
    assert_eq!(web.stopped(), "");
}

const CLOCK: &str = r"
const sleeping = [];
let now = 0;
export const lists = [];
export const settled = () => globalThis.tx.sleep(0);
export const advance = async (ms) => {
  now += ms;
  for (const sleeper of sleeping) {
    if (sleeper.until <= now) {
      sleeper.resolve();
    }
  }
  await settled();
};
export const tx = {
  sleep: (ms) => {
    const sleeper = { until: now + ms, ...Promise.withResolvers() };
    sleeping.push(sleeper);
    return sleeper.promise;
  },
  marketplaces: {
    list: () => {
      lists.push(Promise.withResolvers());
      return lists.at(-1).promise;
    },
  },
};
";

const TURNS: &str = r#"import { advance, lists, settled } from "./clock.js";
import { listing } from "./installed.ts";
const { latest, next } = listing();
const said = [];
const count = (what) => said.push(`${what} ${lists.length}`);
const same = (what, one, other) => said.push(`${what} ${one === other}`);
const answer = async (index, error) => {
  if (error === undefined) {
    lists[index].resolve([]);
  } else {
    lists[index].reject(new Error(error));
  }
  await settled();
};
const asked = async (ask) => {
  const told = { by: undefined };
  ask().then((installed) => { told.by = installed; }, ({ message }) => { told.by = message; });
  await settled();
  return told;
};
tx.command(async ({ out }) => {
  const first = await asked(latest);
  await advance(1500);
  await answer(0);
  const [one, other] = [await asked(next), await asked(next)];
  await advance(499);
  count("before 2 s");
  await advance(1);
  count("2 s after the first began");
  await advance(1000);
  const page = await asked(latest);
  await advance(4000);
  const [late, later] = [await asked(latest), await asked(latest)];
  count("pages while the slow second runs");
  same("they wait for its end", late.by, undefined);
  await answer(1);
  count("once it ended");
  same("the streams share it", one.by, other.by);
  same("with the page that came in time", one.by, page.by);
  same("and have the first again", one.by, first.by);
  await answer(2);
  same("the late pages share the third", late.by, later.by);
  same("and have the second again", late.by, page.by);
  const failed = await asked(next);
  await advance(2000);
  await answer(3, "lost");
  said.push(failed.by);
  await asked(next);
  await advance(1999);
  count("after a failure");
  await advance(1);
  count("2 s after the failed one began");
  out(said.join("\n"));
});
"#;

const DRIVE: &str = r#"import { advance, lists, settled } from "./clock.js";
import { events } from "./events.ts";
import { listing } from "./installed.ts";
const installed = listing();
const said = [];
const told = (what, { got }) => said.push(`${what}: ${got.join(" ")}`);
const fail = async (index) => {
  lists[index].reject(new Error(`lost ${index + 1}`));
  await settled();
};
const answer = async (index) => {
  const manifest = { plugins: [{ name: "notes", description: `v${index + 1}` }] };
  lists[index].resolve([{ name: "tools", commit: "", live: false, withheld: [], manifest }]);
  await settled();
};
const client = async (err) => {
  const { promise, resolve } = Promise.withResolvers();
  const got = [];
  const read = async (stream) => {
    const { done, value } = await stream.next();
    if (done) {
      got.push("end");
      return;
    }
    got.push(value.startsWith("data: ") ? JSON.parse(value.slice(6))[0].description : value.trim());
    read(stream);
  };
  events({ wait: () => promise }, installed, err).then(({ body }) => {
    read(body[Symbol.asyncIterator]());
  });
  await settled();
  return { got, leave: async () => { resolve("left"); await settled(); } };
};
"#;

const CLIENTS: &str = r#"
tx.command(async ({ out, err }) => {
  const [leaving, staying] = [await client(err), await client(err)];
  await answer(0);
  await advance(2000);
  await advance(2000);
  const late = await client(err);
  await advance(15_999);
  told("before 20 s", staying);
  await advance(1);
  told("after 20 s", staying);
  await advance(20_000);
  told("after 40 s", staying);
  await leaving.leave();
  told("left", leaving);
  said.push(`listings ${lists.length}`);
  await answer(1);
  await answer(2);
  await advance(2000);
  await answer(3);
  told("staying", staying);
  told("late", late);
  await staying.leave();
  await late.leave();
  await advance(2000);
  await answer(4);
  await advance(40_000);
  told("staying", staying);
  said.push(`listings ${lists.length}`);
  out(said.join("\n"));
});
"#;

const FAILURES: &str = r#"
tx.command(async ({ out }) => {
  const only = await client((text) => said.push(text.trim()));
  await answer(0);
  await advance(2000);
  await fail(1);
  await advance(2000);
  await fail(2);
  told("failing twice", only);
  await advance(2000);
  await answer(3);
  told("back", only);
  await advance(2000);
  await fail(4);
  await advance(2000);
  await answer(5);
  await advance(2000);
  await only.leave();
  await fail(6);
  await advance(2000);
  told("left", only);
  said.push(`listings ${lists.length}`);
  out(said.join("\n"));
});
"#;

fn simulated(code: &str) -> Vec<String> {
    let sandbox = Sandbox::new();
    let own = |name: &str| fs::read_to_string(vendored().join(name)).expect("the source");
    let timed = |name: &str| format!("import {{ tx }} from \"./clock.js\";\n{}", own(name));
    sandbox.marketplace(
        "tools",
        &plugin("timed", "timed.js"),
        &[
            ("timed.js", code),
            ("clock.js", CLOCK),
            ("installed.ts", &timed("installed.ts")),
            ("events.ts", &timed("events.ts")),
            ("catalog.ts", &own("catalog.ts")),
            ("answers.ts", &own("answers.ts")),
            ("policy.ts", &own("policy.ts")),
        ],
    );
    let ran = finished(sandbox.spawn(&["timed"]));
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    ran.out.lines().map(str::to_owned).collect()
}

#[test]
fn listings_begin_2_seconds_apart_and_never_beside_one_that_runs() {
    assert_eq!(
        simulated(TURNS),
        [
            "before 2 s 1",
            "2 s after the first began 2",
            "pages while the slow second runs 2",
            "they wait for its end true",
            "once it ended 3",
            "the streams share it true",
            "with the page that came in time true",
            "and have the first again false",
            "the late pages share the third true",
            "and have the second again false",
            "lost",
            "after a failure 4",
            "2 s after the failed one began 5",
        ]
    );
}

#[test]
fn a_stuck_listing_delays_no_comment_or_end_and_no_stream_goes_back() {
    assert_eq!(
        simulated(&format!("{DRIVE}{CLIENTS}")),
        [
            "before 20 s: v1",
            "after 20 s: v1 : open",
            "after 40 s: v1 : open : open",
            "left: v1 : open : open end",
            "listings 2",
            "staying: v1 : open : open v2 v4",
            "late: v3 v4",
            "staying: v1 : open : open v2 v4 end",
            "listings 5",
        ]
    );
}

#[test]
fn listings_that_fail_are_told_once_until_one_succeeds_and_never_for_a_client_that_left() {
    assert_eq!(
        simulated(&format!("{DRIVE}{FAILURES}")),
        [
            "tx web: lost 2",
            "failing twice: v1",
            "back: v1 v4",
            "tx web: lost 5",
            "left: v1 v4 v6 end",
            "listings 7",
        ]
    );
}
