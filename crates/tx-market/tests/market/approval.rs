use std::{fs, os::unix::fs::PermissionsExt};

use serde_json::json;
use tx_market::{
    approval::{
        Admission, Record, Request, Standing, admit, approve_with, beyond, canonical, covers,
        origin, union, within,
    },
    launch::{Found, Offering},
    manifest::{Capabilities, MANIFEST, Manifest, Origins},
    provided::Graph,
};

use crate::support::{Sandbox, manifest};

fn listed(origins: &[&str]) -> Origins {
    Origins::Listed(origins.iter().map(|origin| (*origin).to_owned()).collect())
}

const STATEMENT: &str =
    "    exec: run these programs from PATH; each runs with your permissions and environment";

fn declaring(capabilities: &str) -> String {
    manifest(&format!(
        r#"{{"name": "fetcher", "entry": "index.ts", "capabilities": {capabilities}}},{{"name": "plain", "entry": "index.ts"}}"#
    ))
}

fn tools() -> String {
    declaring(
        r#"{"fetch": ["https://API.example.com:443", "http://[0:0::1]:8080"], "exec": ["git"]}"#,
    )
}

fn local(sandbox: &Sandbox, name: &str, manifest: &str) {
    sandbox.directory(
        &format!("work/{name}"),
        &[(MANIFEST, manifest), ("index.ts", "export {};")],
    );
}

fn parsed(text: &str) -> Manifest {
    Manifest::parse(text.as_bytes()).expect("a valid manifest")
}

fn shown(name: &str) -> Vec<String> {
    vec![
        format!("Marketplace {name} declares access that needs your approval:"),
        String::from("  fetcher"),
        String::from("    fetch: send HTTP requests to these origins"),
        String::from("      http://[::1]:8080"),
        String::from("      https://api.example.com"),
        STATEMENT.to_owned(),
        String::from("      git"),
    ]
}

fn request(name: &str, manifest: &Manifest, record: &Record) -> Request {
    let offerings = [Offering {
        name,
        manifest: Some(manifest),
        refusal: None,
    }];
    let records = |_: &str| Ok(record.clone());
    Graph::new(&offerings, &records).request(name)
}

fn standing(manifest: &Manifest, index: usize, record: &Record) -> Standing {
    let offerings = [Offering {
        name: "tools",
        manifest: Some(manifest),
        refusal: None,
    }];
    let records = |_: &str| Ok(record.clone());
    Graph::new(&offerings, &records).standing(Found {
        marketplace: 0,
        plugin: &manifest.plugins[index],
    })
}

fn approved_record(sandbox: &Sandbox, name: &str) -> Record {
    sandbox.store().approved(name).expect("a readable record")
}

#[test]
fn declared_origins_are_compared_in_canonical_form() {
    assert_eq!(origin("HTTPS://Example.COM:443"), "https://example.com");
    assert_eq!(origin("http://example.com:80"), "http://example.com");
    assert_eq!(origin("http://example.com:8080"), "http://example.com:8080");
    assert_eq!(origin("https://[0:0::1]"), "https://[::1]");
    assert_eq!(origin("ftp://Example.com:21"), "ftp://example.com:21");
    assert_eq!(
        origin("https://[FE80::Zone]:444"),
        "https://[fe80::zone]:444"
    );
    let declared = Capabilities {
        fetch: Origins::Listed(vec![
            "https://B.example".to_owned(),
            "https://a.example:443".to_owned(),
            "https://b.example".to_owned(),
        ]),
        exec: vec!["git".to_owned(), "Git".to_owned(), "git".to_owned()],
        ..Capabilities::default()
    };
    let canonical = canonical(&declared);
    assert_eq!(
        canonical.fetch,
        listed(&["https://a.example", "https://b.example"])
    );
    assert_eq!(canonical.exec, ["Git", "git"]);
    let approved = Capabilities {
        fetch: listed(&["https://a.example"]),
        exec: vec!["git".to_owned()],
        ..Capabilities::default()
    };
    assert!(!covers(&approved, &canonical));
    let wider = beyond(&canonical, &approved);
    assert_eq!(wider.fetch, listed(&["https://b.example"]));
    assert_eq!(wider.exec, ["Git"]);
    assert!(covers(&canonical, &approved));
    let flags = Capabilities {
        clipboard: true,
        browse: true,
        storage: true,
        audio: true,
        plugins: true,
        marketplaces: true,
        ..Capabilities::default()
    };
    assert_eq!(beyond(&flags, &Capabilities::default()), flags);
    assert!(beyond(&flags, &flags).is_empty());
}

const ANYWHERE: &str =
    "    fetch: send HTTP requests to any address, including ones on your own machine and network";

#[test]
fn any_origin_covers_every_list_and_no_list_covers_it() {
    let any = Capabilities {
        fetch: Origins::Any,
        ..Capabilities::default()
    };
    let list = Capabilities {
        fetch: listed(&["https://API.example.com:443"]),
        ..Capabilities::default()
    };
    let canonical_list = listed(&["https://api.example.com"]);
    assert_eq!(canonical(&any), any);
    assert!(covers(&any, &list));
    assert!(covers(&any, &any));
    assert!(!covers(&list, &any));
    assert!(beyond(&list, &any).is_empty());
    assert_eq!(beyond(&any, &list).fetch, Origins::Any);
    assert_eq!(within(&any, &list).fetch, canonical_list);
    assert_eq!(within(&list, &any).fetch, canonical_list);
    assert_eq!(within(&any, &any).fetch, Origins::Any);
    assert_eq!(union(&list, &any).fetch, Origins::Any);
    assert_eq!(union(&any, &list).fetch, Origins::Any);
    assert_eq!(union(&list, &list).fetch, canonical_list);
}

#[test]
fn fetch_declared_as_true_is_shown_plainly_recorded_and_wider_than_its_list() {
    let list = parsed(&declaring(r#"{"fetch": ["https://api.example.com"]}"#));
    let open = parsed(&declaring(r#"{"fetch": true}"#));
    let header = "Marketplace tools declares access that needs your approval:";
    assert_eq!(standing(&open, 0, &Record::default()), Standing::Withheld);
    assert_eq!(
        request("tools", &open, &Record::default()).text(),
        [header, "  fetcher", ANYWHERE]
    );
    let mut record = Record::default();
    request("tools", &list, &record).grant(&mut record);
    assert_eq!(standing(&list, 0, &record), Standing::Granted);
    assert_eq!(standing(&open, 0, &record), Standing::Withheld);
    let widened = request("tools", &open, &record);
    assert_eq!(
        widened.text(),
        [header, "  fetcher", &format!("{ANYWHERE} (new)")]
    );
    let shown = Request::from_value(&widened.to_value()).expect("the request reads back");
    assert_eq!(shown.plugins[0].declared.fetch, Origins::Any);
    widened.grant(&mut record);
    let text = record.to_text();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).expect("JSON"),
        json!({ "plugins": { "fetcher": { "capabilities": { "fetch": true } } } })
    );
    assert_eq!(Record::parse(text.as_bytes()), Ok(record.clone()));
    assert_eq!(standing(&open, 0, &record), Standing::Granted);
    assert_eq!(standing(&list, 0, &record), Standing::Granted);
    assert!(request("tools", &list, &record).is_empty());
    let earlier = Record::parse(
        br#"{"plugins": {"fetcher": {"capabilities": {"fetch": ["https://api.example.com"]}}}}"#,
    )
    .expect("a record written before any origin");
    assert_eq!(
        earlier.approved("fetcher").fetch,
        listed(&["https://api.example.com"])
    );
    assert_eq!(standing(&list, 0, &earlier), Standing::Granted);
    assert_eq!(standing(&open, 0, &earlier), Standing::Withheld);
}

const PICTURES: &str = "    images: load and show pictures from these origins";
const PICTURES_ANYWHERE: &str = "    images: load and show pictures from any https address, including ones on your own machine and network";

#[test]
fn images_are_shown_recorded_compared_and_widened_like_fetch() {
    let header = "Marketplace tools declares access that needs your approval:";
    let list = parsed(&declaring(
        r#"{"images": ["https://IMG.example.com:443"], "fetch": true}"#,
    ));
    assert_eq!(
        request("tools", &list, &Record::default()).text(),
        [
            header,
            "  fetcher",
            ANYWHERE,
            PICTURES,
            "      https://img.example.com"
        ]
    );
    let open = parsed(&declaring(
        r#"{"fetch": ["https://api.example.com"], "images": true}"#,
    ));
    assert_eq!(
        request("tools", &open, &Record::default()).text(),
        [
            header,
            "  fetcher",
            "    fetch: send HTTP requests to these origins",
            "      https://api.example.com",
            PICTURES_ANYWHERE
        ]
    );
    let mut record = Record::default();
    request("tools", &list, &record).grant(&mut record);
    assert_eq!(
        record.approved("fetcher").images,
        listed(&["https://img.example.com"])
    );
    assert_eq!(standing(&list, 0, &record), Standing::Granted);
    let more = parsed(&declaring(
        r#"{"images": ["https://img.example.com", "https://img.example.org"], "fetch": true}"#,
    ));
    assert_eq!(standing(&more, 0, &record), Standing::Withheld);
    assert_eq!(
        request("tools", &more, &record).text(),
        [
            header,
            "  fetcher",
            ANYWHERE,
            PICTURES,
            "      https://img.example.com",
            "      https://img.example.org (new)"
        ]
    );
    let any = parsed(&declaring(r#"{"images": true}"#));
    assert_eq!(standing(&any, 0, &record), Standing::Withheld);
    let widened = request("tools", &any, &record);
    assert_eq!(
        widened.text(),
        [header, "  fetcher", &format!("{PICTURES_ANYWHERE} (new)")]
    );
    let shown = Request::from_value(&widened.to_value()).expect("the request reads back");
    assert_eq!(shown.plugins[0].declared.images, Origins::Any);
    widened.grant(&mut record);
    let text = record.to_text();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).expect("JSON"),
        json!({ "plugins": { "fetcher": { "capabilities": { "images": true } } } })
    );
    assert_eq!(Record::parse(text.as_bytes()), Ok(record.clone()));
    assert_eq!(standing(&any, 0, &record), Standing::Granted);
    let narrowed = parsed(&declaring(r#"{"images": ["https://img.example.org"]}"#));
    assert_eq!(standing(&narrowed, 0, &record), Standing::Granted);
    assert!(request("tools", &narrowed, &record).is_empty());
    let pictures = |origins: Origins| Capabilities {
        images: origins,
        ..Capabilities::default()
    };
    let one = pictures(listed(&["https://img.example.com"]));
    assert!(covers(&pictures(Origins::Any), &one));
    assert!(!covers(&one, &pictures(Origins::Any)));
    assert_eq!(
        union(&one, &pictures(listed(&["https://img.example.org"]))).images,
        listed(&["https://img.example.com", "https://img.example.org"])
    );
    assert_eq!(union(&one, &pictures(Origins::Any)).images, Origins::Any);
    assert_eq!(within(&pictures(Origins::Any), &one).images, one.images);
    assert!(
        Record::parse(br#"{"plugins": {"fetcher": {"capabilities": {"images": ["http://img.example.com"]}}}}"#)
            .is_ok_and(|record| record.approved("fetcher").images.is_empty())
    );
}

const ADDRESSES: &str = "    listen: accept HTTP requests on these addresses";
const ANY_ADDRESS: &str = "    listen: accept HTTP requests on any address and port, including from other machines that can reach this one";

#[test]
fn listening_addresses_are_shown_with_who_reaches_them_and_widened_exactly() {
    let header = "Marketplace tools declares access that needs your approval:";
    let list = parsed(&declaring(
        r#"{"listen": ["[0:0::1]:8080", "127.0.0.2:8080", "0.0.0.0:80"], "images": true, "fetch": true}"#,
    ));
    assert_eq!(
        request("tools", &list, &Record::default()).text(),
        [
            header,
            "  fetcher",
            ANYWHERE,
            ADDRESSES,
            "      0.0.0.0:80 (any machine that can reach this one)",
            "      127.0.0.2:8080 (this machine only, including web pages open in a browser on it)",
            "      [::1]:8080 (this machine only, including web pages open in a browser on it)",
            PICTURES_ANYWHERE,
        ]
    );
    let mut record = Record::default();
    request("tools", &list, &record).grant(&mut record);
    assert_eq!(
        record.approved("fetcher").listen,
        listed(&["0.0.0.0:80", "127.0.0.2:8080", "[::1]:8080"])
    );
    let written = record.to_text();
    assert_eq!(Record::parse(written.as_bytes()), Ok(record.clone()));
    assert_eq!(standing(&list, 0, &record), Standing::Granted);
    let more = parsed(&declaring(
        r#"{"listen": ["127.0.0.2:8080", "127.0.0.1:80"]}"#,
    ));
    assert_eq!(standing(&more, 0, &record), Standing::Withheld);
    assert_eq!(
        request("tools", &more, &record).text(),
        [
            header,
            "  fetcher",
            ADDRESSES,
            "      127.0.0.1:80 (this machine only, including web pages open in a browser on it) (new)",
            "      127.0.0.2:8080 (this machine only, including web pages open in a browser on it)",
        ]
    );
    let any = parsed(&declaring(r#"{"listen": true}"#));
    assert_eq!(
        request("tools", &any, &Record::default()).text(),
        [header, "  fetcher", ANY_ADDRESS]
    );
    let widened = request("tools", &any, &record);
    assert_eq!(
        widened.text(),
        [header, "  fetcher", &format!("{ANY_ADDRESS} (new)")]
    );
    widened.grant(&mut record);
    assert_eq!(record.approved("fetcher").listen, Origins::Any);
    assert_eq!(standing(&more, 0, &record), Standing::Granted);
    assert!(request("tools", &more, &record).is_empty());
}

#[test]
fn listening_addresses_combine_like_origins() {
    let on = |addresses: Origins| Capabilities {
        listen: addresses,
        ..Capabilities::default()
    };
    let one = on(listed(&["127.0.0.1:80"]));
    let two = on(listed(&["0.0.0.0:80"]));
    assert!(!covers(&two, &one));
    assert!(!covers(&one, &two));
    assert!(covers(&on(Origins::Any), &one));
    assert_eq!(
        union(&one, &two).listen,
        listed(&["0.0.0.0:80", "127.0.0.1:80"])
    );
    assert_eq!(union(&one, &on(Origins::Any)).listen, Origins::Any);
    assert_eq!(within(&on(Origins::Any), &one).listen, one.listen);
    let unread = on(listed(&["nowhere"]));
    assert_eq!(canonical(&unread), unread);
}

#[test]
fn a_record_holds_the_approved_capabilities_per_plugin() {
    let mut record = Record::default();
    let manifest = parsed(&tools());
    let request = request("tools", &manifest, &record);
    request.grant(&mut record);
    let text = record.to_text();
    assert_eq!(Record::parse(text.as_bytes()), Ok(record.clone()));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).expect("JSON"),
        json!({ "plugins": { "fetcher": { "capabilities": {
            "fetch": ["http://[::1]:8080", "https://api.example.com"],
            "exec": ["git"]
        } } } })
    );
    assert_eq!(standing(&manifest, 0, &record), Standing::Granted);
    assert_eq!(record.approved("plain"), Capabilities::default());
    for broken in ["not json", "[]", r#"{"plugins": []}"#] {
        assert!(Record::parse(broken.as_bytes()).is_err(), "{broken}");
    }
    for unread in [
        r#"{"plugins": {"a": []}}"#,
        r#"{"plugins": {"a": {"capabilities": {"fetch": "x"}}}}"#,
    ] {
        assert_eq!(
            Record::parse(unread.as_bytes()),
            Ok(Record::default()),
            "{unread}"
        );
    }
}

#[test]
fn browse_is_shown_recorded_and_withheld_until_approved() {
    let manifest = parsed(&declaring(r#"{"browse": true}"#));
    let mut record = Record::default();
    let asked = request("tools", &manifest, &record);
    assert_eq!(
        asked.text(),
        [
            "Marketplace tools declares access that needs your approval:",
            "  fetcher",
            "    browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it",
        ]
    );
    assert_ne!(standing(&manifest, 0, &record), Standing::Granted);
    asked.grant(&mut record);
    assert_eq!(standing(&manifest, 0, &record), Standing::Granted);
    let text = record.to_text();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).expect("JSON"),
        json!({ "plugins": { "fetcher": { "capabilities": { "browse": true } } } })
    );
    let read = Record::parse(text.as_bytes()).expect("the record reads back");
    assert!(read.approved("fetcher").browse);
    let narrower = parsed(&declaring(r#"{"clipboard": true}"#));
    let mut clipped = Record::default();
    request("tools", &narrower, &clipped).grant(&mut clipped);
    let widened = parsed(&declaring(r#"{"clipboard": true, "browse": true}"#));
    assert_eq!(
        request("tools", &widened, &clipped).text()[3],
        "    browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it (new)"
    );
    assert_ne!(standing(&widened, 0, &clipped), Standing::Granted);
}

#[test]
fn reading_marketplaces_through_a_provider_is_part_of_what_its_user_reaches() {
    let manifest = parsed(
        r#"{"plugins": [{"name": "shelf", "entry": "s.ts", "provides": {"version": "1.0.0"}, "capabilities": {"marketplaces": true}}, {"name": "viewer", "entry": "v.ts", "uses": {"shelf": "^1.0.0"}}]}"#,
    );
    let text = request("tools", &manifest, &Record::default()).text();
    let reach = text
        .iter()
        .position(|line| line == "    uses shelf ^1.0.0 of marketplace tools, which can reach:")
        .expect("the reach is shown");
    assert_eq!(
        text[reach + 1],
        "      marketplaces: read every file of your installed marketplaces, private ones and local directories included, and update them from their remotes"
    );
}

#[test]
fn the_request_marks_only_what_is_new_since_the_last_approval() {
    let everything = declaring(
        r#"{"clipboard": true, "browse": true, "storage": true, "fetch": ["https://a.example", "https://b.example"], "exec": ["git", "jq"], "audio": true, "plugins": true, "marketplaces": true}"#,
    );
    let manifest = parsed(&everything);
    let fresh = request("tools", &manifest, &Record::default());
    let lines = fresh.text();
    assert!(
        lines.iter().all(|line| !line.ends_with("(new)")),
        "{lines:?}"
    );
    let mut record = Record::default();
    let narrow = parsed(&declaring(
        r#"{"fetch": ["https://a.example"], "exec": ["git"]}"#,
    ));
    request("tools", &narrow, &record).grant(&mut record);
    let widened = request("tools", &manifest, &record);
    assert_eq!(widened.names(), "fetcher");
    assert_eq!(
        widened.text(),
        [
            "Marketplace tools declares access that needs your approval:",
            "  fetcher",
            "    clipboard: write text to the clipboard while you press a key in it (new)",
            "    browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it (new)",
            "    storage: keep values between runs (new)",
            "    fetch: send HTTP requests to these origins",
            "      https://a.example",
            "      https://b.example (new)",
            STATEMENT,
            "      git",
            "      jq (new)",
            "    audio: play sound (new)",
            "    plugins: see which plugins are installed and open any of them; a plugin it opens acts with its own approved access (new)",
            "    marketplaces: read every file of your installed marketplaces, private ones and local directories included, and update them from their remotes (new)",
        ]
    );
    let shown = Request::from_value(&widened.to_value()).expect("the request reads back");
    assert_eq!(shown.marketplace, "tools");
    assert_eq!(shown.names(), "fetcher");
    shown.grant(&mut record);
    assert!(request("tools", &manifest, &record).is_empty());
    let kept = Record::parse(record.to_text().as_bytes()).expect("the record reads back");
    assert!(kept.approved("fetcher").audio);
    for broken in [
        json!({}),
        json!({ "marketplace": "tools" }),
        json!({ "marketplace": "tools", "plugins": { "a": { "fetch": 1 } } }),
    ] {
        assert!(Request::from_value(&broken).is_err(), "{broken}");
    }
}

#[test]
fn a_name_is_admitted_granted_withheld_blocked_refused_or_unknown() {
    let tools = parsed(&manifest(
        r#"{"name": "clip", "entry": "c.ts", "capabilities": {"clipboard": true}},{"name": "notes", "entry": "n.ts"},{"name": "provider", "entry": "p.ts", "provides": {"version": "1.0.0"}},{"name": "user", "entry": "u.ts", "uses": {"missing": "^1.0.0"}}"#,
    ));
    let ancient = parsed(&manifest(r#"{"name": "old", "entry": "o.ts"}"#));
    let offerings = [
        Offering {
            name: "ancient",
            manifest: Some(&ancient),
            refusal: Some("too new"),
        },
        Offering {
            name: "tools",
            manifest: Some(&tools),
            refusal: None,
        },
    ];
    let none = |_: &str| Ok(Record::default());
    let found = |index: usize| Found {
        marketplace: 1,
        plugin: &tools.plugins[index],
    };
    let Admission::Granted(notes) = admit(&offerings, "notes", &none) else {
        panic!("notes is granted");
    };
    assert_eq!(
        (notes.found, notes.capabilities, notes.uses),
        (found(1), Capabilities::default(), Vec::new())
    );
    let Admission::Withheld {
        found: clip,
        request,
    } = admit(&offerings, "clip", &none)
    else {
        panic!("clip is withheld");
    };
    assert_eq!(clip, found(0));
    assert_eq!(request.names(), "clip");
    assert!(matches!(
        admit(&offerings, "provider", &none),
        Admission::Granted(_)
    ));
    assert_eq!(
        admit(&offerings, "user", &none),
        Admission::Blocked {
            found: found(3),
            diagnostic: String::from(
                "plugin user of marketplace tools cannot run: it uses missing ^1.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^1.0.0"
            ),
        }
    );
    assert_eq!(
        admit(&offerings, "old", &none),
        Admission::Refused(String::from("too new"))
    );
    assert_eq!(admit(&offerings, "nosuch", &none), Admission::Unknown);
    let unreadable = |_: &str| Err(String::from("unreadable"));
    assert_eq!(
        admit(&offerings, "notes", &unreadable),
        Admission::Refused(String::from("unreadable"))
    );
    let mut record = Record::default();
    request.grant(&mut record);
    let kept = move |_: &str| Ok(record.clone());
    assert!(matches!(
        admit(&offerings, "clip", &kept),
        Admission::Granted(_)
    ));
}

#[test]
fn adding_on_a_terminal_asks_and_records_the_approval() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools", &tools());
    let outcome = sandbox.answering("y\n", &["add", "tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let mut expected = shown("tools");
    expected.push(String::from(
        "Approve? [y/N] Installed marketplace tools from",
    ));
    let printed: Vec<&str> = outcome.out.lines().collect();
    assert_eq!(printed[..6], expected[..6]);
    assert!(printed[6].starts_with(&expected[6]), "{outcome:?}");
    assert!(outcome.out.contains("Approved fetcher.\n"), "{outcome:?}");
    let record = approved_record(&sandbox, "tools");
    assert_eq!(record.approved("fetcher").exec, ["git"]);
    let path = sandbox.store().approvals().join("tools.json");
    assert!(path.is_file());
    let left: Vec<_> = fs::read_dir(sandbox.store().approvals())
        .expect("the approvals directory")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(left, ["tools.json"]);
    let listed = sandbox.run(&["list"]);
    assert!(listed.out.contains("  fetcher\n"), "{listed:?}");
}

#[test]
fn declining_or_running_without_a_terminal_installs_and_withholds() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools", &tools());
    let declined = sandbox.answering("n\n", &["add", "tools"]);
    assert_eq!(declined.code, 0, "{declined:?}");
    let withheld = "Withheld until approved: fetcher. Approve with `tx marketplace approve tools`, or remove the marketplace with `tx marketplace remove tools`.\n";
    assert!(declined.out.ends_with(withheld), "{declined:?}");
    assert_eq!(approved_record(&sandbox, "tools"), Record::default());
    let listed = sandbox.run(&["list"]);
    assert!(
        listed
            .out
            .contains("  fetcher (withheld until approved: tx marketplace approve tools)\n"),
        "{listed:?}"
    );
    assert!(listed.out.contains("  plain\n"), "{listed:?}");
    local(&sandbox, "other", &tools());
    let scripted = sandbox.run(&["add", "other"]);
    assert_eq!(scripted.code, 0, "{scripted:?}");
    assert!(!scripted.out.contains("Approve?"), "{scripted:?}");
    assert!(
        scripted.out.contains("tx marketplace approve other"),
        "{scripted:?}"
    );
    assert_eq!(approved_record(&sandbox, "other"), Record::default());
}

#[test]
fn approve_on_the_command_approves_without_asking() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools", &tools());
    let outcome = sandbox.run(&["add", "--approve", "tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(!outcome.out.contains("Approve?"), "{outcome:?}");
    assert!(outcome.out.contains("Approved fetcher.\n"), "{outcome:?}");
    assert_eq!(
        approved_record(&sandbox, "tools").approved("fetcher").fetch,
        listed(&["http://[::1]:8080", "https://api.example.com"])
    );
    local(
        &sandbox,
        "quiet",
        &manifest(r#"{"name": "q", "entry": "index.ts"}"#),
    );
    let quiet = sandbox.run(&["add", "quiet"]);
    assert!(!quiet.out.contains("approval"), "{quiet:?}");
    assert!(!sandbox.store().approvals().join("quiet.json").exists());
}

#[test]
fn adding_discards_a_record_left_under_the_same_name() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    let mut stale = Record::default();
    request("tools", &parsed(&tools()), &stale).grant(&mut stale);
    fs::create_dir_all(store.root()).expect("the store");
    store.approve("tools", &stale).expect("a stale record");
    local(&sandbox, "tools", &tools());
    let outcome = sandbox.run(&["add", "tools"]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(
        outcome.out.contains("Withheld until approved: fetcher."),
        "{outcome:?}"
    );
    assert_eq!(approved_record(&sandbox, "tools"), Record::default());
}

#[test]
fn approve_shows_what_is_new_and_needs_a_terminal_or_the_option() {
    let sandbox = Sandbox::new();
    local(
        &sandbox,
        "tools",
        &declaring(r#"{"fetch": ["https://api.example.com"]}"#),
    );
    assert_eq!(sandbox.run(&["add", "--approve", "tools"]).code, 0);
    let unchanged = sandbox.run(&["approve", "tools"]);
    assert_eq!(
        (unchanged.code, unchanged.out.as_str()),
        (
            0,
            "Marketplace tools declares nothing beyond what is approved.\n"
        )
    );
    sandbox.write(
        &format!("work/tools/{MANIFEST}"),
        &declaring(r#"{"fetch": ["https://api.example.com", "https://other.example"]}"#),
    );
    let scripted = sandbox.run(&["approve", "tools"]);
    assert_eq!(
        (scripted.code, scripted.err.as_str()),
        (
            1,
            "tx: tx marketplace approve tools needs --approve when it is not run on a terminal\n"
        )
    );
    let declined = sandbox.answering("no\n", &["approve", "tools"]);
    assert_eq!(declined.code, 1, "{declined:?}");
    assert!(
        declined.out.contains("      https://other.example (new)\n"),
        "{declined:?}"
    );
    assert_eq!(declined.err, "tx: nothing was approved\n");
    let confirmed = sandbox.answering("yes\n", &["approve", "tools"]);
    assert_eq!(confirmed.code, 0, "{confirmed:?}");
    assert!(
        confirmed.out.ends_with("Approved fetcher.\n"),
        "{confirmed:?}"
    );
    sandbox.write(
        &format!("work/tools/{MANIFEST}"),
        &declaring(r#"{"fetch": ["https://third.example"]}"#),
    );
    let flagged = sandbox.run(&["approve", "--approve", "tools"]);
    assert_eq!(flagged.code, 0, "{flagged:?}");
    assert_eq!(
        approved_record(&sandbox, "tools").approved("fetcher").fetch,
        listed(&["https://third.example"])
    );
    assert_eq!(approve_with("tools"), "tx marketplace approve tools");
}

#[test]
fn approve_refuses_what_it_cannot_approve() {
    let sandbox = Sandbox::new();
    for arguments in [
        vec!["approve"],
        vec!["approve", "--approve"],
        vec!["approve", "a", "b"],
        vec!["approve", "--approve", "--approve"],
    ] {
        assert_eq!(sandbox.run(&arguments).code, 1, "{arguments:?}");
    }
    let missing = sandbox.run(&["approve", "nosuch"]);
    assert_eq!(missing.err, "tx: marketplace nosuch is not installed\n");
    local(&sandbox, "tools", &tools());
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    sandbox.write(&format!("work/tools/{MANIFEST}"), "{");
    let broken = sandbox.run(&["approve", "--approve", "tools"]);
    assert_eq!(broken.code, 1);
    assert!(
        broken.err.starts_with("tx: marketplace tools is broken: "),
        "{broken:?}"
    );
}

#[test]
fn removing_deletes_the_approvals_first_and_stops_when_it_cannot() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools", &tools());
    assert_eq!(sandbox.run(&["add", "--approve", "tools"]).code, 0);
    let record = sandbox.store().approvals().join("tools.json");
    assert!(record.is_file());
    fs::remove_file(&record).expect("the record is removed");
    fs::create_dir(&record).expect("a directory in the record's place");
    let stuck = sandbox.run(&["remove", "tools"]);
    assert_eq!(stuck.code, 1, "{stuck:?}");
    assert!(
        stuck.err.ends_with("; marketplace tools was not removed\n"),
        "{stuck:?}"
    );
    assert!(sandbox.store().contains("tools"));
    fs::remove_dir(&record).expect("the directory is removed");
    let removed = sandbox.run(&["remove", "tools"]);
    assert_eq!(removed.code, 0, "{removed:?}");
    assert!(!record.exists());
    assert!(!sandbox.store().contains("tools"));
}

#[test]
fn a_record_that_cannot_be_read_is_reported() {
    let sandbox = Sandbox::new();
    let store = sandbox.store();
    assert_eq!(store.approved("tools"), Ok(Record::default()));
    fs::create_dir_all(store.approvals()).expect("the approvals directory");
    fs::write(store.approvals().join("tools.json"), "{").expect("a broken record");
    assert!(store.approved("tools").is_err());
    fs::remove_file(store.approvals().join("tools.json")).expect("removed");
    fs::create_dir(store.approvals().join("tools.json")).expect("a directory");
    assert!(store.approved("tools").is_err());
    assert!(store.approve("tools", &Record::default()).is_err());
    fs::remove_dir(store.approvals().join("tools.json")).expect("removed");
    fs::write(store.root().join("blocked"), "").expect("a file");
    let blocked = tx_market::store::Store::new(store.root().join("blocked"));
    assert!(blocked.approve("tools", &Record::default()).is_err());
    assert_eq!(store.forget_approvals("tools"), Ok(()));
}

#[test]
fn an_approval_that_cannot_be_recorded_leaves_the_plugin_withheld() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools", &tools());
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    let locked = sandbox.store().approvals();
    fs::create_dir_all(&locked).expect("the approvals directory");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("read-only");
    let approved = sandbox.run(&["approve", "--approve", "tools"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("writable");
    assert_eq!(approved.code, 1, "{approved:?}");
    assert!(
        approved
            .err
            .starts_with("tx: cannot record the approval in "),
        "{approved:?}"
    );
    assert!(
        approved.err.ends_with("tx: nothing was approved\n"),
        "{approved:?}"
    );
    assert!(!locked.join("tools.json").exists());
    let unreadable = Sandbox::new();
    unreadable.write("data/tx/marketplaces", "a file");
    let refused = unreadable.run(&["approve", "tools"]);
    assert_eq!(refused.code, 1, "{refused:?}");
    assert!(refused.err.starts_with("tx: cannot read "), "{refused:?}");
}

#[test]
fn a_record_that_cannot_be_read_is_reported_and_never_overwritten() {
    let sandbox = Sandbox::new();
    local(&sandbox, "tools", &tools());
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    let record = sandbox.store().approvals().join("tools.json");
    fs::create_dir_all(sandbox.store().approvals()).expect("the approvals directory");
    fs::write(&record, "{").expect("a broken record");
    let unreadable = format!("tx: {} is not an approval record: ", record.display());
    for arguments in [
        vec!["approve", "--approve", "tools"],
        vec!["approve", "tools"],
    ] {
        let refused = sandbox.answering("yes\n", &arguments);
        assert_eq!(refused.code, 1, "{arguments:?} {refused:?}");
        assert!(refused.err.starts_with(&unreadable), "{refused:?}");
        assert!(!refused.out.contains("Approve?"), "{refused:?}");
        assert_eq!(fs::read_to_string(&record).expect("the record"), "{");
    }
    let scripted = sandbox.run(&["approve", "tools"]);
    assert_eq!(scripted.code, 1, "{scripted:?}");
    assert!(scripted.err.starts_with(&unreadable), "{scripted:?}");
    let listed = sandbox.run(&["list"]);
    assert!(
        listed.out.contains(&format!(
            "  approvals unreadable: {} is not an approval record: ",
            record.display()
        )),
        "{listed:?}"
    );
    assert_eq!(fs::read_to_string(&record).expect("the record"), "{");
}

fn bounded(memory: Option<u64>, response: Option<u64>) -> Capabilities {
    Capabilities {
        memory,
        response,
        ..Capabilities::default()
    }
}

#[test]
fn a_bound_needs_approval_only_above_its_default_and_what_was_approved() {
    let none = Capabilities::default();
    assert!(beyond(&bounded(Some(64), Some(4)), &none).is_empty());
    assert!(beyond(&bounded(Some(8), Some(1)), &none).is_empty());
    assert_eq!(
        beyond(&bounded(Some(65), Some(5)), &none),
        bounded(Some(65), Some(5))
    );
    let approved = bounded(Some(256), Some(16));
    assert!(covers(&approved, &bounded(Some(256), Some(16))));
    assert!(covers(&approved, &bounded(Some(128), None)));
    assert_eq!(
        beyond(&bounded(Some(512), Some(16)), &approved),
        bounded(Some(512), None)
    );
    assert_eq!(
        beyond(&bounded(Some(128), Some(32)), &approved),
        bounded(None, Some(32))
    );
    let lowered = bounded(Some(32), Some(2));
    assert!(covers(&bounded(Some(16), Some(1)), &lowered));
    assert_eq!(within(&bounded(None, None), &approved), none);
    assert_eq!(within(&bounded(Some(512), Some(64)), &approved), approved);
    assert_eq!(
        within(&bounded(Some(512), Some(64)), &none),
        bounded(Some(64), Some(4))
    );
    assert_eq!(within(&lowered, &approved), lowered);
    assert_eq!(within(&lowered, &bounded(Some(16), Some(1))), lowered);
    assert_eq!(union(&approved, &lowered), approved);
    assert_eq!(union(&none, &lowered), lowered);
    assert_eq!(
        union(&bounded(Some(512), None), &bounded(None, Some(8))),
        bounded(Some(512), Some(8))
    );
    assert_eq!(canonical(&approved), approved);
}

#[test]
fn a_raised_bound_is_shown_marked_recorded_and_read_back() {
    let header = "Marketplace tools declares access that needs your approval:";
    let memory = "    memory: up to 256 MiB";
    let response = "    response: fetch responses up to 16 MiB";
    let raised = parsed(&declaring(r#"{"memory": 256, "response": 16}"#));
    assert_eq!(standing(&raised, 0, &Record::default()), Standing::Withheld);
    let asked = request("tools", &raised, &Record::default());
    assert_eq!(asked.text(), [header, "  fetcher", memory, response]);
    let mut record = Record::default();
    asked.grant(&mut record);
    assert_eq!(standing(&raised, 0, &record), Standing::Granted);
    let text = record.to_text();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).expect("JSON"),
        json!({ "plugins": { "fetcher": { "capabilities": { "memory": 256, "response": 16 } } } })
    );
    assert_eq!(Record::parse(text.as_bytes()), Ok(record.clone()));
    assert_eq!(record.approved("fetcher"), bounded(Some(256), Some(16)));
    let shown = Request::from_value(&asked.to_value()).expect("the request reads back");
    assert_eq!(shown.plugins[0].declared, bounded(Some(256), Some(16)));
    let higher = parsed(&declaring(r#"{"memory": 512, "response": 16}"#));
    assert_eq!(standing(&higher, 0, &record), Standing::Withheld);
    assert_eq!(
        request("tools", &higher, &record).text(),
        [
            header,
            "  fetcher",
            "    memory: up to 512 MiB (new)",
            response,
        ]
    );
    let lower = parsed(&declaring(r#"{"memory": 128, "response": 8}"#));
    assert_eq!(standing(&lower, 0, &record), Standing::Granted);
    assert!(request("tools", &lower, &record).is_empty());
}

#[test]
fn a_bound_at_or_below_its_default_is_applied_without_approval() {
    let lowered = parsed(&declaring(r#"{"memory": 16, "response": 2}"#));
    assert_eq!(standing(&lowered, 0, &Record::default()), Standing::Granted);
    assert!(request("tools", &lowered, &Record::default()).is_empty());
    let defaults = parsed(&declaring(r#"{"memory": 64, "response": 4}"#));
    assert_eq!(
        standing(&defaults, 0, &Record::default()),
        Standing::Granted
    );
    let beside = parsed(&declaring(
        r#"{"memory": 64, "response": 4, "audio": true}"#,
    ));
    assert_eq!(
        request("tools", &beside, &Record::default()).text(),
        [
            "Marketplace tools declares access that needs your approval:",
            "  fetcher",
            "    audio: play sound",
        ]
    );
}

#[test]
fn a_recorded_bound_over_its_ceiling_approves_nothing() {
    let record = Record::parse(
        br#"{"plugins": {"fetcher": {"capabilities": {"memory": 2048}}, "plain": {"capabilities": {"response": 8}}}}"#,
    )
    .expect("a record");
    assert_eq!(record.approved("fetcher"), Capabilities::default());
    assert_eq!(record.approved("plain"), bounded(None, Some(8)));
    let raised = parsed(&declaring(r#"{"memory": 128}"#));
    assert_eq!(standing(&raised, 0, &record), Standing::Withheld);
}

const SHARED: &str = "    web: its browser module may share a page with other plugins' modules; a page does not keep them apart, so whatever it lets one reach, over the network included, all can";

#[test]
fn a_browser_module_is_shown_beside_what_needs_approval_and_never_recorded() {
    let plain = parsed(&manifest(r#"{"name": "clock", "web": "clock.ts"}"#));
    assert_eq!(
        standing(&plain, 0, &Record::default()),
        Standing::Granted,
        "a browser module needs no approval of its own"
    );
    assert_eq!(
        request("tools", &plain, &Record::default()).plugins.len(),
        0
    );
    let declared = |web: &str| {
        parsed(&manifest(&format!(
            r#"{{"name": "clock", "entry": "index.ts", "capabilities": {{"exec": ["git"]}}{web}}}"#
        )))
    };
    let request_of = |web: &str, record: &Record| request("tools", &declared(web), record);
    let asked = request_of(r#", "web": "clock.ts""#, &Record::default());
    let without = request_of("", &Record::default());
    let mut expected = without.text();
    expected.push(SHARED.to_owned());
    assert_eq!(asked.text(), expected);
    assert_eq!(asked.to_value(), without.to_value());
    let restored = Request::from_value(&asked.to_value()).expect("a request");
    assert_eq!(restored.to_value(), asked.to_value());
    let entryless = parsed(&manifest(
        r#"{"name": "clock", "web": "clock.ts", "capabilities": {"exec": ["git"]}}"#,
    ));
    assert_eq!(
        standing(&entryless, 0, &Record::default()),
        Standing::Withheld
    );
    assert_eq!(
        request("tools", &entryless, &Record::default()).text(),
        expected
    );
}

#[test]
fn storage_bounds_keep_legacy_approval_and_mark_each_increase() {
    let legacy = parsed(&declaring(r#"{"storage": true}"#));
    let mut record = Record::default();
    request("tools", &legacy, &Record::default()).grant(&mut record);
    let text = record.to_text();
    assert_eq!(Record::parse(text.as_bytes()), Ok(record.clone()));
    assert_eq!(standing(&legacy, 0, &record), Standing::Granted);
    for storage in ["{}", r#"{"value": 1, "total": 2}"#] {
        let manifest = parsed(&declaring(&format!(r#"{{"storage": {storage}}}"#)));
        assert_eq!(standing(&manifest, 0, &record), Standing::Granted);
        assert!(request("tools", &manifest, &record).is_empty());
    }
    let raised = parsed(&declaring(r#"{"storage": {"value": 128, "total": 256}}"#));
    assert_eq!(standing(&raised, 0, &record), Standing::Withheld);
    let asked = request("tools", &raised, &record);
    assert!(
        asked
            .text()
            .contains(&"    storage value: up to 128 MiB (new)".to_owned())
    );
    assert!(
        asked
            .text()
            .contains(&"    storage total: up to 256 MiB (new)".to_owned())
    );
    asked.grant(&mut record);
    assert_eq!(
        Record::parse(record.to_text().as_bytes()),
        Ok(record.clone())
    );
    assert_eq!(standing(&raised, 0, &record), Standing::Granted);
    let higher = parsed(&declaring(r#"{"storage": {"value": 128, "total": 512}}"#));
    assert_eq!(standing(&higher, 0, &record), Standing::Withheld);
    let text = request("tools", &higher, &record).text();
    assert!(text.contains(&"    storage value: up to 128 MiB".to_owned()));
    assert!(text.contains(&"    storage total: up to 512 MiB (new)".to_owned()));
}

#[test]
fn storage_bounds_validate_the_effective_pair_and_each_member() {
    for (storage, field) in [
        ("false", "capabilities.storage:"),
        ("1", "capabilities.storage:"),
        (r#"{"other": 1}"#, "capabilities.storage.other:"),
        (r#"{"value": 0}"#, "capabilities.storage.value:"),
        (
            r#"{"value": 129, "total": 512}"#,
            "capabilities.storage.value:",
        ),
        (r#"{"total": 513}"#, "capabilities.storage.total:"),
        (r#"{"value": 1.5}"#, "capabilities.storage.value:"),
        (r#"{"value": 64}"#, "capabilities.storage.value:"),
        (r#"{"total": 4}"#, "capabilities.storage.value:"),
    ] {
        let input = declaring(&format!(r#"{{"storage": {storage}}}"#));
        let error = Manifest::parse(input.as_bytes()).expect_err("invalid storage bounds");
        assert!(error.to_string().contains(field), "{storage}: {error}");
    }
}
