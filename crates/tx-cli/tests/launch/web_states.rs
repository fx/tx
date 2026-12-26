use std::fs;

use crate::{
    support::{Sandbox, git},
    web::{Web, committed},
};

const FACE: &[(&str, &str)] = &[("face.ts", "export default 1;\n")];

#[test]
fn a_face_that_is_not_served_says_why() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.raw_marketplace(
        "ahead",
        r#"{"tx": "^99.0.0", "plugins": [{"name": "early", "web": "face.ts"}, {"name": "plain", "web": "face.ts"}, {"name": "tool", "entry": "face.ts"}]}"#,
        FACE,
    );
    committed(&sandbox.data().join("tx/marketplaces/ahead"));
    sandbox.raw_marketplace("broken", "{", FACE);
    committed(&sandbox.data().join("tx/marketplaces/broken"));
    sandbox.cloned(
        "tools",
        r#"{"name": "plain", "web": {"module": "face.ts", "sandbox": false}, "provides": {"version": "1.0.0"}},
           {"name": "tool", "entry": "face.ts"},
           {"name": "needy", "web": "face.ts", "uses": {"absent": "^1.0.0"}},
           {"name": "alone", "web": {"module": "face.ts", "sandbox": true}, "provides": {"version": "1.0.0"}},
           {"name": "near", "web": "face.ts", "uses": {"plain": "^1.0.0", "alone": "^1.0.0"}, "provides": {"version": "1.0.0"}},
           {"name": "far", "web": "face.ts", "uses": {"near": "^1.0.0"}}"#,
        FACE,
    );
    sandbox.approved("tools");
    sandbox.cloned(
        "vault",
        r#"{"name": "secret", "web": "face.ts", "capabilities": {"fetch": true}}"#,
        FACE,
    );
    sandbox.cloned("twin", r#"{"name": "tool", "web": "face.ts"}"#, FACE);
    let web = Web::local(sandbox);
    for (name, status, said) in [
        ("nothing", 404, "No plugin named nothing has a face."),
        ("%3Cb%3E", 404, "No plugin named &#60;b&#62; has a face."),
        ("nothing", 404, "Marketplace broken may offer it: "),
        ("tool", 404, "No plugin named tool has a face."),
        ("web", 404, "No plugin named web has a face."),
        (
            "early",
            503,
            "Marketplace ahead, which offers early, has a problem: ",
        ),
        ("secret", 403, "tx marketplace approve vault"),
        (
            "needy",
            403,
            "<p>needy cannot run: it uses absent ^1.0.0, but no installed plugin is named absent; install a marketplace whose absent provides a version in ^1.0.0.</p>",
        ),
        ("alone", 501, "alone asks to be kept apart"),
        ("near", 501, "alone asks to be kept apart"),
        ("far", 501, "alone asks to be kept apart"),
    ] {
        let reply = web.get(&format!("/{name}"));
        assert_eq!(reply.status, status, "{name}: {reply:?}");
        assert!(reply.text().contains(said), "{name}: {reply:?}");
        assert!(!reply.text().contains("<script"), "{name}: {reply:?}");
        assert_eq!(reply.header("cache-control"), Some("no-store"), "{name}");
    }
    assert_eq!(web.page("/plain").status, 200);
    let listed = web.get("/").text();
    assert!(listed.contains("href=\"/secret\""), "{listed}");
    assert!(!listed.contains("href=\"/early\""), "{listed}");
    for (marketplace, status) in [
        ("tools", 200),
        ("twin", 404),
        ("vault", 404),
        ("ahead", 404),
    ] {
        let root = web.sandbox.data().join("tx/marketplaces").join(marketplace);
        let commit = git(&root, &["rev-parse", "HEAD"]);
        let target = format!("/-/m/{marketplace}/{commit}/face.ts");
        assert_eq!(web.get(&target).status, status, "{target}");
    }
}

struct Notes {
    web: Web,
}

impl Notes {
    fn new(sandbox: Sandbox) -> Self {
        sandbox.cloned(
            "tools",
            r#"{"name": "notes", "web": "face.ts", "uses": {"widgets": "^2.0.0"}}"#,
            FACE,
        );
        sandbox.approved("tools");
        Self {
            web: Web::local(sandbox),
        }
    }

    fn library(sandbox: &Sandbox, range: &str, version: &str, capabilities: &str) {
        let manifest = format!(
            r#"{{"tx": "{range}", "plugins": [{{"name": "widgets", "web": "face.ts", "provides": {{"version": "{version}"}}, "capabilities": {capabilities}}}]}}"#
        );
        committed(&sandbox.raw_marketplace("library", &manifest, FACE));
    }

    fn becomes(&self, range: &str, version: &str, capabilities: &str) {
        Self::library(&self.web.sandbox, range, version, capabilities);
    }

    fn says(&self, line: &str, approve: Option<&str>) -> String {
        let reply = self
            .web
            .until("/notes", |reply| reply.text().contains(line));
        assert_eq!(reply.status, 403, "{reply:?}");
        let text = reply.text();
        let named: Vec<&str> = text
            .split("tx marketplace approve ")
            .skip(1)
            .filter_map(|rest| rest.split(['<', '`']).next())
            .collect();
        assert_eq!(named, Vec::from_iter(approve), "{text}");
        text
    }

    fn waits(&self) {
        let text = self.says(
            "<p>notes is withheld. tx marketplace list says why.</p>",
            Some("tools"),
        );
        let remedy = "<p>To approve it, run tx marketplace approve tools</p>";
        assert!(text.contains(remedy), "{text}");
    }

    fn waits_for_library(&self) {
        self.says(
            "<p>notes cannot run: it uses widgets ^2.0.0, but plugin widgets of marketplace library is withheld until approved; open widgets or run `tx marketplace approve library` to approve it.</p>",
            Some("library"),
        );
    }

    fn served(&self) {
        self.web.until("/notes", |reply| reply.status == 200);
    }
}

#[test]
fn a_face_whose_provider_is_not_to_be_had_names_what_leads_to_it_being_served() {
    let (sandbox, _) = Sandbox::with_web();
    let notes = Notes::new(sandbox);
    notes.says(
        "<p>notes cannot run: it uses widgets ^2.0.0, but no installed plugin is named widgets; install a marketplace whose widgets provides a version in ^2.0.0.</p>",
        None,
    );
    notes.becomes("*", "2.0.0", "{}");
    notes.waits();
    notes.web.sandbox.approved("tools");
    notes.served();

    notes.becomes("^99.0.0", "2.0.0", "{}");
    notes.says(
        &format!(
            "<p>notes cannot run: it uses widgets ^2.0.0, but plugin widgets is refused: marketplace library requires tx ^99.0.0, but this is tx {}; run `tx update` for a tx it supports, pin a compatible version with `tx marketplace pin library &#60;ref&#62;`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway.</p>",
            env!("CARGO_PKG_VERSION")
        ),
        None,
    );
    notes.becomes("*", "2.0.0", "{}");
    notes.served();

    notes.becomes("*", "1.0.0", "{}");
    notes.says(
        "<p>notes cannot run: it uses widgets ^2.0.0, but plugin widgets of marketplace library provides 1.0.0; update marketplace library, or install a marketplace whose widgets provides a version in ^2.0.0.</p>",
        None,
    );
    notes.becomes("*", "2.0.0", "{}");
    notes.served();
    assert_eq!(notes.web.stopped(), "");
}

#[test]
fn a_face_whose_provider_asks_for_more_names_each_approval_until_it_is_served() {
    let (sandbox, _) = Sandbox::with_web();
    let notes = Notes::new(sandbox);
    notes.becomes("*", "2.0.0", r#"{"fetch": true}"#);
    notes.waits();
    notes.web.sandbox.approved("tools");
    notes.waits_for_library();
    notes.web.sandbox.approved("library");
    notes.served();

    notes.becomes("*", "2.0.0", r#"{"fetch": true, "storage": true}"#);
    notes.waits_for_library();
    notes.web.sandbox.approved("library");
    notes.served();
    assert_eq!(notes.web.stopped(), "");
}

#[test]
fn an_approval_given_or_withdrawn_counts_without_a_restart() {
    let (sandbox, _) = Sandbox::with_web();
    let commit = sandbox.cloned(
        "tools",
        r#"{"name": "secret", "web": "face.ts", "capabilities": {"fetch": true}}"#,
        FACE,
    );
    let file = format!("/-/m/tools/{commit}/face.ts");
    let web = Web::local(sandbox);
    assert_eq!(web.get("/secret").status, 403);
    assert_eq!(web.get(&file).status, 404);
    web.sandbox.approved("tools");
    web.until("/secret", |reply| reply.status == 200);
    assert_eq!(web.get(&file).status, 200);
    let approval = web.sandbox.data().join("tx/approvals/tools.json");
    fs::remove_file(approval).expect("the approval is withdrawn");
    web.until("/secret", |reply| reply.status == 403);
    assert_eq!(web.get(&file).status, 404);
}
