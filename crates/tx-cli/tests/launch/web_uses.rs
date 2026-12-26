use std::fs;

use serde_json::{Value, json};

use crate::{
    support::{Sandbox, finished, plugin},
    web::{IMPORT_MAP, Reply, Web, vendored},
    web_events::Events,
    web_origin::Origin,
    web_page::PAGE,
};

const COUNTER: &str = "tx.command(({ out }: Invocation) => {\n  out(\"3 notes\\n\");\n});\n";
const UNAFFECTED: &str = "<p>This does not affect tx notes.</p>";

fn offered(reply: &Reply) -> Vec<String> {
    let map: Value = serde_json::from_str(&reply.script(IMPORT_MAP)).expect("JSON");
    map["imports"]
        .as_object()
        .expect("the names the page offers")
        .keys()
        .filter(|name| name.starts_with("tx:") && *name != "tx:web")
        .cloned()
        .collect()
}

fn data(reply: &Reply) -> Value {
    serde_json::from_str(&reply.script(PAGE)).expect("JSON")
}

struct Notes {
    web: Web,
    file: String,
    own: Origin,
    lent: Origin,
}

impl Notes {
    fn new() -> Self {
        let (sandbox, _) = Sandbox::with_web();
        let [own, lent] = [(); 2].map(|()| Origin::plain());
        let declared = json!({
            "name": "notes",
            "entry": "notes.ts",
            "web": "face.ts",
            "webUses": {"widgets": "^1.0.0"},
            "capabilities": {"fetch": [own.origin()]},
        });
        let commit = sandbox.cloned(
            "tools",
            &declared.to_string(),
            &[("notes.ts", COUNTER), ("face.ts", "")],
        );
        sandbox.approved("tools");
        Self {
            web: Web::local(sandbox),
            file: format!("/-/m/tools/{commit}/face.ts"),
            own,
            lent,
        }
    }

    fn runs(&self) {
        let ran = self.web.sandbox.run(&["notes"]);
        assert_eq!(
            (ran.code, ran.out.as_str(), ran.err.as_str()),
            (Some(0), "3 notes\n", "")
        );
    }

    fn faced(&self) -> bool {
        let catalog = Events::open(&self.web).catalog();
        let entry = catalog
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["name"] == "notes"))
            .expect("the plugin is listed");
        assert_eq!(entry["entry"], true, "{entry}");
        entry.get("face").is_some()
    }

    fn held(&self, said: &str, remedy: &str) {
        let first = format!("<p>{said}");
        let reply = self
            .web
            .until("/notes", |reply| reply.text().contains(&first));
        assert_eq!(reply.status, 403, "{reply:?}");
        let text = reply.text();
        assert!(text.contains(UNAFFECTED) && text.contains(remedy), "{text}");
        assert!(!text.contains("<script"), "{text}");
        let check = self.web.get("/-/check/notes");
        assert_eq!(check.status, 403, "{check:?}");
        assert!(check.text().contains(said), "{check:?}");
        for origin in [&self.own, &self.lent] {
            let request = json!({"url": origin.origin()});
            self.web.refused("notes", &request, 403, said);
            assert!(origin.taken().is_empty());
        }
        assert_eq!(self.web.get(&self.file).status, 404);
        assert!(!self.faced());
        self.runs();
    }
}

#[test]
fn a_face_waits_for_what_only_it_uses_while_its_command_runs() {
    let notes = Notes::new();
    notes.held(
        "The face of notes cannot be served: it uses widgets ^1.0.0, but no installed plugin is named widgets; ",
        "install a marketplace whose widgets provides a version in ^1.0.0.",
    );

    let widgets = json!({
        "name": "widgets",
        "web": "widgets.ts",
        "provides": {"version": "1.0.0"},
        "capabilities": {"fetch": [notes.lent.origin()]},
    });
    let sandbox = &notes.web.sandbox;
    let library = sandbox.cloned("library", &widgets.to_string(), &[("widgets.ts", "")]);
    let withheld = "The face of notes is withheld. tx marketplace list says why.";
    let remedy = "To approve the face, run tx marketplace approve tools";
    notes.held(withheld, remedy);
    let provider = format!("/-/m/library/{library}/widgets.ts");
    assert_eq!(notes.web.get(&provider).status, 404);

    sandbox.approved("tools");
    let unapproved = "The face of notes cannot be served: it uses widgets ^1.0.0, but plugin widgets of marketplace library is withheld until approved; ";
    let remedy = "approve it with `tx marketplace approve library`.";
    notes.held(unapproved, remedy);
    assert_eq!(notes.web.get(&provider).status, 404);

    sandbox.approved("library");
    let reply = notes.web.until("/notes", |reply| reply.status == 200);
    assert_eq!(offered(&reply), ["tx:widgets"]);
    for origin in [&notes.own, &notes.lent] {
        let request = json!({"url": origin.origin()});
        assert_eq!(notes.web.relayed("notes", &request).body, "/");
        assert_eq!(origin.one().line, "GET / HTTP/1.1");
    }
    for file in [&notes.file, &provider] {
        assert_eq!(notes.web.get(file).status, 200, "{file}");
    }
    assert!(notes.faced());
    notes.runs();

    fs::remove_file(sandbox.data().join("tx/approvals/library.json"))
        .expect("the approval is withdrawn");
    notes.held(unapproved, remedy);
    assert_eq!(notes.web.get(&provider).status, 404);
    assert_eq!(notes.web.stopped(), "");
}

#[test]
fn a_page_has_what_providers_use_in_turn_whether_running_needs_them_or_not() {
    let (sandbox, _) = Sandbox::with_web();
    let origin = Origin::plain();
    let provides = json!({"version": "1.0.0"});
    let styled = |name: &str| json!({"module": "face.ts", "styles": [format!("{name}.css")]});
    let base = json!({
        "name": "base",
        "web": styled("base"),
        "provides": provides,
        "capabilities": {"fetch": [origin.origin()], "images": ["https://pictures.example.com"]},
    });
    let used = json!({"widgets": "^1.0.0"});
    let tools = [
        json!({"name": "widgets", "web": styled("widgets"), "provides": provides, "webUses": {"base": "^1.0.0"}}),
        json!({"name": "icons", "web": styled("icons"), "provides": provides}),
        json!({"name": "notes", "web": styled("notes"), "uses": {"icons": "^1.0.0"}, "webUses": used}),
        json!({"name": "board", "web": styled("board"), "uses": used}),
        json!({"name": "plain", "web": styled("plain"), "uses": {"icons": "^1.0.0"}}),
    ]
    .map(|plugin| plugin.to_string());
    let sheets =
        ["base", "widgets", "icons", "notes", "board", "plain"].map(|name| format!("{name}.css"));
    let mut files = vec![("face.ts", "")];
    files.extend(sheets.iter().map(|sheet| (sheet.as_str(), "")));
    sandbox.cloned("library", &base.to_string(), &files);
    sandbox.cloned("tools", &tools.join(", "), &files);
    sandbox.approved("library");
    sandbox.approved("tools");
    let web = Web::local(sandbox);
    let request = json!({"url": origin.origin()});
    for (name, shown) in [
        ("notes", &["icons", "base", "widgets", "notes"][..]),
        ("board", &["base", "widgets", "board"]),
        ("widgets", &["base", "widgets"]),
        ("plain", &["icons", "plain"]),
    ] {
        let reply = web.page(&format!("/{name}"));
        assert_eq!(reply.status, 200, "{name}: {reply:?}");
        let mut wanted: Vec<_> = shown
            .iter()
            .filter(|used| **used != name)
            .map(|used| format!("tx:{used}"))
            .collect();
        wanted.sort();
        let mut offers = offered(&reply);
        offers.sort();
        assert_eq!(offers, wanted, "{name}");
        let page = data(&reply);
        assert_eq!(page["shown"], json!(shown), "{name}");
        let linked: Vec<_> = page["styles"]
            .as_array()
            .expect("the style sheets")
            .iter()
            .skip(1)
            .map(|address| {
                let (_, file) = address.as_str()?.rsplit_once('/')?;
                file.strip_suffix(".css")
            })
            .collect();
        assert_eq!(json!(linked), json!(shown), "{name}");
        let reaches = shown.contains(&"base");
        let policy = reply.header("content-security-policy").expect("a policy");
        let pictured = policy.contains("https://pictures.example.com");
        assert_eq!(pictured, reaches, "{name}: {policy}");
        if reaches {
            assert_eq!(web.relayed(name, &request).body, "/");
            origin.one();
        } else {
            web.refused(name, &request, 403, "has not declared");
        }
    }

    let approval = web.sandbox.data().join("tx/approvals/library.json");
    fs::remove_file(approval).expect("the approval is withdrawn");
    for name in ["notes", "board", "widgets"] {
        let reply = web.until(&format!("/{name}"), |reply| reply.status == 403);
        let text = reply.text();
        assert!(
            text.contains(&format!("The face of {name} cannot be served: ")),
            "{text}"
        );
        assert!(text.contains("tx marketplace approve library"), "{text}");
        assert!(!text.contains("does not affect"), "{text}");
        web.refused(name, &request, 403, "cannot be served");
    }
    assert!(origin.taken().is_empty());
    assert_eq!(web.page("/plain").status, 200);
}

const LISTED: &str = r#"
const web = "face.ts";
const provides = { version: "1.0.0" };
const uses = (...names) => Object.fromEntries(names.map((name) => [name, "^1.0.0"]));
const plugins = [
  { name: "widgets", web, provides },
  { name: "icons", web, provides, webUses: uses("widgets") },
  { name: "plain", web, uses: uses("widgets") },
  { name: "notes", web, webUses: uses("widgets") },
  { name: "board", web, uses: uses("icons") },
  { name: "hidden", web, webUses: uses("widgets") },
];
export const listed = { name: "tools", live: true, withheld: ["hidden"], manifest: { plugins } };
export const tx = {
  version: "3.5.0",
  sleep: () => new Promise(() => {}),
  marketplaces: { list: async () => [listed] },
};
"#;

const STATES: &str = r#"import { listing, state } from "./installed.ts";
import { listed } from "./listed.js";
tx.command(async ({ args, out }) => {
  Object.assign(listed, JSON.parse(args[0] ?? "{}"));
  const installed = await listing().latest();
  const states = ["plain", "notes", "board", "hidden"].map((name) => {
    const { status, lines = [] } = state(installed, name);
    return [status, ...lines];
  });
  out(JSON.stringify(states));
});
"#;

#[test]
fn a_page_says_no_more_than_the_running_tx_tells() {
    let sandbox = Sandbox::new();
    let own = |name: &str| fs::read_to_string(vendored().join(name)).expect("the source");
    let installed = format!(
        "import {{ tx }} from \"./listed.js\";\n{}",
        own("installed.ts")
    );
    sandbox.marketplace(
        "tools",
        &plugin("states", "states.js"),
        &[
            ("states.js", STATES),
            ("listed.js", LISTED),
            ("installed.ts", &installed),
            ("answers.ts", &own("answers.ts")),
            ("policy.ts", &own("policy.ts")),
        ],
    );
    let states = |args: &[&str]| -> Value {
        let ran = finished(sandbox.spawn(&[&["states"], args].concat()));
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
        serde_json::from_str(&ran.out).expect("JSON")
    };
    let hidden = json!([
        403,
        "hidden is withheld. tx marketplace list says why and what to do."
    ]);
    assert_eq!(
        states(&[]),
        json!([
            [200],
            [
                501,
                "The face of notes needs a tx later than 3.5.0: notes declares webUses, which this one does not know."
            ],
            [
                501,
                "The face of board needs a tx later than 3.5.0: icons declares webUses, which this one does not know."
            ],
            hidden
        ])
    );
    for (members, said) in [
        (json!({ "withheldWeb": [] }), hidden),
        (
            json!({ "withheldWeb": [], "blocked": [] }),
            json!([
                403,
                "hidden is withheld. tx marketplace list says why.",
                "To approve it, run tx marketplace approve tools"
            ]),
        ),
        (
            json!({ "withheldWeb": [], "blocked": [{ "plugin": "hidden", "problem": "it uses this, but not that" }] }),
            json!([403, "hidden cannot run: it uses this, but not that."]),
        ),
    ] {
        assert_eq!(
            states(&[&members.to_string()]),
            json!([[200], [200], [200], said])
        );
    }
}
