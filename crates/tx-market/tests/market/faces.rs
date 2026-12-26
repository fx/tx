use std::{cell::RefCell, collections::BTreeMap};

use serde_json::{Value, json};
use tx_market::{
    approval::{Admission, Record, Request, Standing, admit},
    launch::{Found, Offering, owner},
    manifest::Manifest,
    provided::{Graph, dependents},
};

use crate::support::{Sandbox, manifest};

const NOTES: &str =
    r#"{"name": "notes", "entry": "n.ts", "web": "f.ts", "webUses": {"widgets": "^1.0.0"}}"#;
const WIDGETS: &str = r#"{"name": "widgets", "web": "w.ts", "provides": {"version": "1.0.0"}}"#;
const LISTING: &str = r#"{"name": "widgets", "web": "w.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["ls"]}}"#;
const CHARTS: &str = r#"{"name": "charts", "web": "c.ts", "provides": {"version": "1.0.0"}, "webUses": {"icons": "^1.0.0"}}"#;
const ICONS: &str = r#"{"name": "icons", "web": "i.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["ls"]}}"#;

const ASKS: &str = "declares access that needs your approval:";
const EXEC: &str =
    "exec: run these programs from PATH; each runs with your permissions and environment";
const SHARED: &str = "    web: its browser module may share a page with other plugins' modules; a page does not keep them apart, so whatever it lets one reach, over the network included, all can";
const USERS: &str = "These installed plugins use it, and can cause more once this is approved:";
const NO_WIDGETS: &str = "it uses widgets ^1.0.0, but no installed plugin is named widgets; install a marketplace whose widgets provides a version in ^1.0.0";
const NO_ICONS: &str = "it uses icons ^1.0.0, but no installed plugin is named icons; install a marketplace whose icons provides a version in ^1.0.0";

fn parsed(plugins: &[&str]) -> Manifest {
    Manifest::parse(manifest(&plugins.join(",")).as_bytes()).expect("a valid manifest")
}

fn offering<'a>(name: &'a str, manifest: &'a Manifest) -> Offering<'a> {
    Offering {
        name,
        manifest: Some(manifest),
        refusal: None,
    }
}

fn found<'a>(offerings: &[Offering<'a>], name: &str) -> Found<'a> {
    owner(offerings, name).expect("an owner")
}

fn blocked(problem: &str) -> Standing {
    Standing::Blocked(problem.to_owned())
}

#[derive(Default)]
struct Ledger(RefCell<BTreeMap<String, String>>);

impl Ledger {
    fn read(&self, marketplace: &str) -> Result<Record, String> {
        self.0.borrow().get(marketplace).map_or_else(
            || Ok(Record::default()),
            |text| Record::parse(text.as_bytes()),
        )
    }

    fn kept(&self, marketplace: &str) -> Value {
        serde_json::from_str(&self.0.borrow()[marketplace]).expect("a record")
    }

    fn keep(&self, marketplace: &str, plugins: &Value) {
        self.0.borrow_mut().insert(
            marketplace.to_owned(),
            json!({ "plugins": plugins }).to_string(),
        );
    }

    fn forget(&self, marketplace: &str, plugin: &str) {
        let mut record = self.read(marketplace).expect("a record");
        record.plugins.remove(plugin);
        self.0
            .borrow_mut()
            .insert(marketplace.to_owned(), record.to_text());
    }

    fn standings(&self, offerings: &[Offering<'_>], name: &str) -> (Standing, Standing) {
        let read = |marketplace: &str| self.read(marketplace);
        let graph = Graph::new(offerings, &read);
        let found = found(offerings, name);
        (graph.standing(found), graph.web_standing(found))
    }

    fn request(&self, offerings: &[Offering<'_>], marketplace: &str) -> Request {
        let read = |marketplace: &str| self.read(marketplace);
        Graph::new(offerings, &read).request(marketplace)
    }

    fn approve(&self, offerings: &[Offering<'_>], marketplace: &str) -> Vec<String> {
        let request = self.request(offerings, marketplace);
        self.confirm(&read_back(&request));
        request.text()
    }

    fn confirm(&self, request: &Request) {
        request
            .apply(
                &|marketplace: &str| self.read(marketplace),
                &mut |marketplace: &str, record: &Record| {
                    self.0
                        .borrow_mut()
                        .insert(marketplace.to_owned(), record.to_text());
                    Ok(())
                },
            )
            .expect("the approval is recorded");
    }
}

fn read_back(request: &Request) -> Request {
    Request::from_value(&request.to_value()).expect("the request reads back")
}

fn header(marketplace: &str) -> String {
    format!("Marketplace {marketplace} {ASKS}")
}

#[test]
fn a_provider_only_the_browser_module_uses_that_is_not_satisfied_holds_back_that_module_alone() {
    let ledger = Ledger::default();
    let notes = parsed(&[NOTES]);
    let older = parsed(&[&WIDGETS.replace("1.0.0", "2.0.0")]);
    let silent = parsed(&[r#"{"name": "widgets", "web": "w.ts"}"#]);
    let remedy = "install a marketplace whose widgets provides a version in ^1.0.0";
    let main = offering("main", &notes);
    for (offerings, problem) in [
        (vec![main], NO_WIDGETS.to_owned()),
        (
            vec![main, offering("ui", &older)],
            format!(
                "it uses widgets ^1.0.0, but plugin widgets of marketplace ui provides 2.0.0; update marketplace ui, or {remedy}"
            ),
        ),
        (
            vec![main, offering("ui", &silent)],
            format!(
                "it uses widgets ^1.0.0, but plugin widgets of marketplace ui provides nothing to other plugins; {remedy}"
            ),
        ),
        (
            vec![
                main,
                Offering {
                    refusal: Some("it needs tx >=99"),
                    ..offering("ui", &older)
                },
            ],
            "it uses widgets ^1.0.0, but plugin widgets is refused: it needs tx >=99".to_owned(),
        ),
    ] {
        assert_eq!(
            ledger.standings(&offerings, "notes"),
            (Standing::Granted, blocked(&problem))
        );
        let read = |marketplace: &str| ledger.read(marketplace);
        assert!(matches!(
            admit(&offerings, "notes", &read),
            Admission::Granted(granted) if granted.uses.is_empty()
        ));
        let graph = Graph::new(&offerings, &read);
        assert!(graph.request("main").is_empty());
        assert_eq!(graph.blocked("main"), Vec::new());
        assert_eq!(graph.web_blocked("main"), [("notes".to_owned(), problem)]);
    }
}

#[test]
fn a_new_provider_of_the_browser_module_is_asked_for_and_recorded_apart_from_what_the_code_uses() {
    let ledger = Ledger::default();
    let notes = parsed(&[NOTES]);
    let listing = parsed(&[LISTING]);
    let offerings = [offering("main", &notes), offering("ui", &listing)];
    assert_eq!(
        ledger.standings(&offerings, "notes"),
        (Standing::Granted, Standing::Withheld)
    );
    assert_eq!(
        ledger.request(&offerings, "main").names(),
        "the browser module of notes"
    );
    assert_eq!(
        ledger.approve(&offerings, "main"),
        [
            header("main").as_str(),
            "  notes",
            "    its browser module uses widgets ^1.0.0 of marketplace ui, which reaches nothing outside itself",
            SHARED,
        ]
    );
    assert_eq!(
        ledger.standings(&offerings, "notes"),
        (
            Standing::Granted,
            blocked(
                "it uses widgets ^1.0.0, but plugin widgets of marketplace ui is withheld until approved; approve it with `tx marketplace approve ui`"
            )
        )
    );
    assert_eq!(
        ledger.approve(&offerings, "ui"),
        [
            header("ui").as_str(),
            "  widgets",
            &format!("    {EXEC}"),
            "      ls",
            SHARED,
            USERS,
            "  the browser module of notes of marketplace main, through widgets",
        ]
    );
    assert_eq!(
        ledger.standings(&offerings, "notes"),
        (Standing::Granted, Standing::Granted)
    );
    assert_eq!(
        ledger.kept("main"),
        json!({ "plugins": { "notes": { "capabilities": {}, "webUses": {
            "widgets": { "marketplace": "ui", "reach": { "exec": ["ls"] } }
        } } } })
    );
    let other = parsed(&[WIDGETS]);
    let taken = [
        offering("aaa", &other),
        offering("main", &notes),
        offering("ui", &listing),
    ];
    assert_eq!(
        ledger.standings(&taken, "notes"),
        (Standing::Granted, Standing::Withheld)
    );
    assert_eq!(
        ledger.approve(&taken, "main")[2],
        "    its browser module uses widgets ^1.0.0 of marketplace aaa, which reaches nothing outside itself (new)"
    );
    assert_eq!(
        ledger.standings(&taken, "notes"),
        (Standing::Granted, Standing::Granted)
    );
}

#[test]
fn an_unsatisfied_provider_of_the_browser_module_is_shown_and_not_recorded() {
    let ledger = Ledger::default();
    let asks = parsed(&[&NOTES.replace(
        r#""web": "f.ts""#,
        r#""web": "f.ts", "capabilities": {"storage": true}"#,
    )]);
    let offerings = [offering("main", &asks)];
    let reason = NO_WIDGETS.replace("it uses widgets ^1.0.0, but ", "");
    assert_eq!(
        ledger.approve(&offerings, "main"),
        [
            header("main").as_str(),
            "  notes",
            "    storage: keep values between runs",
            &format!(
                "    its browser module uses widgets ^1.0.0: unsatisfied, so it cannot be approved: {reason}"
            ),
            SHARED,
        ]
    );
    assert_eq!(
        ledger.kept("main"),
        json!({ "plugins": { "notes": { "capabilities": { "storage": true } } } })
    );
}

fn using(kind: &str) -> String {
    format!(
        r#"{{"name": "notes", "entry": "n.ts", "web": "f.ts", "{kind}": {{"charts": "^1.0.0"}}}}"#
    )
}

#[test]
fn what_a_provider_s_browser_module_uses_counts_for_the_browser_modules_that_use_it() {
    let exec = format!("      {EXEC}");
    let further = [
        "    its browser module uses charts ^1.0.0 of marketplace m, which can reach:",
        &exec,
        "        ls",
        SHARED,
    ];
    let rest = [
        "  charts",
        "    its browser module uses icons ^1.0.0 of marketplace m, which can reach:",
        &exec,
        "        ls",
        SHARED,
        "  icons",
        &exec[2..],
        "      ls",
        SHARED,
    ];
    let reached = json!({ "charts": { "marketplace": "m", "reach": { "exec": ["ls"] } } });
    for (kind, label, own, recorded) in [
        (
            "webUses",
            "the browser module of notes",
            [].as_slice(),
            json!({ "capabilities": {}, "webUses": reached }),
        ),
        (
            "uses",
            "notes",
            ["    uses charts ^1.0.0 of marketplace m, which reaches nothing outside itself"]
                .as_slice(),
            json!({
                "capabilities": {},
                "uses": { "charts": { "marketplace": "m", "reach": {} } },
                "webUses": reached
            }),
        ),
    ] {
        let ledger = Ledger::default();
        let notes = using(kind);
        let whole = parsed(&[&notes, CHARTS, ICONS]);
        let offerings = [offering("m", &whole)];
        assert_eq!(
            ledger.request(&offerings, "m").names(),
            format!("{label}, the browser module of charts, icons")
        );
        let title = header("m");
        let expected: Vec<&str> = [title.as_str(), "  notes"]
            .iter()
            .chain(own)
            .chain(&further)
            .chain(&rest)
            .copied()
            .collect();
        assert_eq!(ledger.approve(&offerings, "m"), expected);
        assert_eq!(ledger.kept("m")["plugins"]["notes"], recorded);
        for name in ["notes", "charts", "icons"] {
            assert_eq!(
                ledger.standings(&offerings, name),
                (Standing::Granted, Standing::Granted),
                "{name}"
            );
        }
        let partial = parsed(&[&notes, CHARTS]);
        assert_eq!(
            ledger.standings(&[offering("m", &partial)], "notes"),
            (
                Standing::Granted,
                blocked(&format!(
                    "it uses charts ^1.0.0, but the browser module of plugin charts of marketplace m cannot be served: {NO_ICONS}"
                ))
            )
        );
        ledger.forget("m", "charts");
        assert_eq!(
            ledger.standings(&offerings, "notes"),
            (
                Standing::Granted,
                blocked(
                    "it uses charts ^1.0.0, but the browser module of plugin charts of marketplace m is withheld until approved; approve it with `tx marketplace approve m`"
                )
            )
        );
    }
}

fn users(request: &Request) -> Vec<(&str, &str, bool)> {
    request
        .users
        .iter()
        .map(|user| (user.plugin.as_str(), user.uses.as_str(), user.web))
        .collect()
}

#[test]
fn a_widening_only_browser_modules_reach_widens_the_approvals_of_browser_modules_alone() {
    let ledger = Ledger::default();
    let main = parsed(&[
        &using("uses"),
        r#"{"name": "print", "entry": "p.ts", "uses": {"charts": "^1.0.0"}}"#,
    ]);
    let middle = parsed(&[CHARTS]);
    let base = parsed(&[ICONS]);
    let before = [
        offering("base", &base),
        offering("main", &main),
        offering("middle", &middle),
    ];
    for marketplace in ["base", "middle", "main"] {
        ledger.approve(&before, marketplace);
    }
    let wider = parsed(&[&ICONS.replace(r#"["ls"]"#, r#"["gh", "ls"]"#)]);
    let after = [
        offering("base", &wider),
        offering("main", &main),
        offering("middle", &middle),
    ];
    for name in ["notes", "print", "charts"] {
        assert_eq!(ledger.standings(&after, name).0, Standing::Granted);
    }
    let request = ledger.request(&after, "base");
    assert_eq!(
        users(&request),
        [("notes", "charts", true), ("charts", "icons", true)]
    );
    let text = ledger.approve(&after, "base");
    assert_eq!(
        text[text.len() - 3..],
        [
            USERS,
            "  the browser module of notes of marketplace main, through charts",
            "  the browser module of charts of marketplace middle, through icons",
        ]
    );
    for name in ["notes", "print", "charts", "icons"] {
        assert_eq!(
            ledger.standings(&after, name),
            (Standing::Granted, Standing::Granted),
            "{name}"
        );
    }
    let kept = ledger.kept("main");
    assert_eq!(
        kept["plugins"]["notes"]["uses"]["charts"]["reach"],
        json!({})
    );
    assert_eq!(
        kept["plugins"]["notes"]["webUses"]["charts"]["reach"],
        json!({ "exec": ["gh", "ls"] })
    );
    assert!(kept["plugins"]["print"].get("webUses").is_none(), "{kept}");
}

#[test]
fn a_user_is_shown_for_its_browser_module_too_only_when_that_reaches_more_than_its_code() {
    let kit = |programs: &str| {
        CHARTS.replace(
            r#""webUses""#,
            &format!(r#""capabilities": {{"exec": [{programs}]}}, "webUses""#),
        )
    };
    let main = parsed(&[&using("uses")]);
    for (charts, icons, expected) in [
        (
            r#""cat", "git""#,
            r#""ls""#,
            vec![("notes", "charts", false)],
        ),
        (
            r#""cat", "git""#,
            r#""gh", "ls""#,
            vec![("notes", "charts", false), ("notes", "charts", true)],
        ),
        (
            r#""cat""#,
            r#""gh", "ls""#,
            vec![("charts", "icons", true), ("notes", "charts", true)],
        ),
    ] {
        let ledger = Ledger::default();
        let base = parsed(&[&kit(r#""cat""#), ICONS]);
        let before = [offering("base", &base), offering("main", &main)];
        ledger.approve(&before, "base");
        ledger.approve(&before, "main");
        let wider = parsed(&[&kit(charts), &ICONS.replace(r#""ls""#, icons)]);
        let after = [offering("base", &wider), offering("main", &main)];
        let request = ledger.request(&after, "base");
        assert_eq!(users(&request), expected);
        ledger.approve(&after, "base");
        assert_eq!(
            ledger.standings(&after, "notes"),
            (Standing::Granted, Standing::Granted)
        );
    }
}

#[test]
fn a_browser_module_is_carried_by_an_approval_only_as_far_as_the_request_showed() {
    let ledger = Ledger::default();
    let table = |programs: &str| ICONS.replace("icons", "table").replace(r#""ls""#, programs);
    let notes = parsed(&[&using("webUses")]);
    let icons = parsed(&[ICONS]);
    let charts = CHARTS.replace("icons", "table");
    let more = CHARTS.replace(
        r#""icons": "^1.0.0""#,
        r#""icons": "^1.0.0", "table": "^1.0.0""#,
    );
    let (charts, more) = (parsed(&[&charts]), parsed(&[&more]));
    let (narrow, wide) = (
        parsed(&[&table(r#""cat""#)]),
        parsed(&[&table(r#""cat", "git""#)]),
    );
    let placed = |charts, table| {
        [
            offering("base", &icons),
            offering("main", &notes),
            offering("middle", charts),
            offering("other", table),
        ]
    };
    let before = placed(&charts, &narrow);
    for marketplace in ["base", "other", "middle", "main"] {
        ledger.approve(&before, marketplace);
    }
    assert_eq!(ledger.standings(&before, "notes").1, Standing::Granted);
    let after = placed(&more, &wide);
    let reach = || ledger.kept("main")["plugins"]["notes"]["webUses"]["charts"]["reach"].clone();
    assert_eq!(
        users(&ledger.request(&after, "other")),
        [("notes", "charts", true), ("charts", "table", true)]
    );
    ledger.approve(&after, "other");
    assert_eq!(reach(), json!({ "exec": ["cat", "git"] }));
    assert_eq!(
        ledger.standings(&after, "notes"),
        (Standing::Granted, Standing::Withheld)
    );
    ledger.approve(&after, "middle");
    assert_eq!(reach(), json!({ "exec": ["cat", "git", "ls"] }));
    assert_eq!(
        ledger.standings(&after, "notes"),
        (Standing::Granted, Standing::Granted)
    );
}

fn provider(name: &str, programs: &str, fields: &str) -> Manifest {
    parsed(&[&format!(
        r#"{{"name": "{name}", "entry": "p.ts", "provides": {{"version": "1.0.0"}}, "capabilities": {{"exec": [{programs}]}}{fields}}}"#
    )])
}

fn app(fields: &str) -> Manifest {
    parsed(&[&format!(
        r#"{{"name": "app", "entry": "a.ts", "uses": {{"middle": "^1.0.0"}}{fields}}}"#
    )])
}

const AUTH: &str = r#", "uses": {"auth": "^1.0.0"}"#;
const AUTH_AND_CACHE: &str = r#", "uses": {"auth": "^1.0.0", "cache": "^1.0.0"}"#;

#[test]
fn an_approval_records_for_a_user_only_the_reach_the_request_showed() {
    let cache = provider("cache", r#""ls""#, "");
    let (narrow, wide) = (
        provider("auth", r#""cat""#, ""),
        provider("auth", r#""cat", "gh""#, ""),
    );
    let (fewer, more) = (
        provider("middle", r#""make""#, AUTH),
        provider("middle", r#""make""#, AUTH_AND_CACHE),
    );
    for fields in ["", r#", "web": "f.ts""#] {
        let app = app(fields);
        let placed = |middle, auth| {
            [
                offering("base", &cache),
                offering("main", &app),
                offering("middle", middle),
                offering("other", auth),
            ]
        };
        let (before, after) = (placed(&fewer, &narrow), placed(&more, &wide));
        for (first, carried, second) in [
            ("other", ["cat", "gh", "make"], "middle"),
            ("middle", ["cat", "ls", "make"], "other"),
        ] {
            let ledger = Ledger::default();
            for marketplace in ["base", "other", "middle", "main"] {
                ledger.approve(&before, marketplace);
            }
            assert_eq!(ledger.standings(&before, "app").0, Standing::Granted);
            let reach = || ledger.kept("main")["plugins"]["app"]["uses"]["middle"]["reach"].clone();
            assert_eq!(reach(), json!({ "exec": ["cat", "make"] }));
            ledger.approve(&after, first);
            assert_eq!(reach(), json!({ "exec": carried }), "{first} first");
            if first == "other" {
                assert_eq!(ledger.standings(&after, "app").0, Standing::Withheld);
            }
            assert!(users(&ledger.request(&after, second)).contains(&("app", "middle", false)));
            ledger.approve(&after, second);
            assert_eq!(reach(), json!({ "exec": ["cat", "gh", "ls", "make"] }));
            assert_eq!(ledger.standings(&after, "app").0, Standing::Granted);
            assert_eq!(ledger.standings(&after, "app").1, Standing::Granted);
        }
    }
}

#[test]
fn reach_that_came_back_unshown_is_asked_for_by_the_plugin_that_uses_it() {
    let ledger = Ledger::default();
    let app = app("");
    let middle = provider("middle", r#""make""#, AUTH_AND_CACHE);
    let empty = parsed(&[WIDGETS]);
    let cache = parsed(&[
        r#"{"name": "cache", "entry": "c.ts", "provides": {"version": "1.0.0"}, "capabilities": {"fetch": true}}"#,
    ]);
    let narrow = provider("auth", r#""cat""#, "");
    let wide = parsed(&[
        r#"{"name": "auth", "entry": "p.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["cat"], "fetch": ["https://auth.example"]}}"#,
    ]);
    let placed = |cache, auth| {
        [
            offering("base", cache),
            offering("main", &app),
            offering("middle", &middle),
            offering("other", auth),
        ]
    };
    for marketplace in ["base", "other", "middle"] {
        ledger.approve(&placed(&cache, &narrow), marketplace);
    }
    ledger.approve(&placed(&empty, &narrow), "main");
    let after = placed(&cache, &wide);
    let reach = || ledger.kept("main")["plugins"]["app"]["uses"]["middle"]["reach"].clone();
    assert_eq!(reach(), json!({ "exec": ["cat", "make"] }));
    ledger.approve(&after, "other");
    assert_eq!(
        reach(),
        json!({ "exec": ["cat", "make"], "fetch": ["https://auth.example"] })
    );
    assert_eq!(ledger.standings(&after, "middle").0, Standing::Granted);
    assert_eq!(ledger.standings(&after, "app").0, Standing::Withheld);
    let request = ledger.request(&after, "middle");
    assert!(request.plugins.is_empty() && request.users.is_empty());
    let text = ledger.approve(&after, "main").join("\n");
    assert!(
        text.contains("fetch: send HTTP requests to any address"),
        "{text}"
    );
    assert_eq!(reach(), json!({ "exec": ["cat", "make"], "fetch": true }));
    assert_eq!(ledger.standings(&after, "app").0, Standing::Granted);
}

#[test]
fn a_widening_a_user_s_approval_already_covers_carries_nothing_else() {
    let ledger = Ledger::default();
    let app = app("");
    let cache = provider("cache", r#""ls""#, "");
    let (narrow, wide) = (
        provider("auth", r#""cat""#, ""),
        provider("auth", r#""cat", "make""#, ""),
    );
    let (fewer, more) = (
        provider("middle", r#""make""#, AUTH),
        provider("middle", r#""make""#, AUTH_AND_CACHE),
    );
    let placed = |middle, auth| {
        [
            offering("base", &cache),
            offering("main", &app),
            offering("middle", middle),
            offering("other", auth),
        ]
    };
    for marketplace in ["base", "other", "middle", "main"] {
        ledger.approve(&placed(&fewer, &narrow), marketplace);
    }
    let approved = ledger.kept("main");
    let after = placed(&more, &wide);
    assert_eq!(
        users(&ledger.request(&after, "other")),
        [("middle", "auth", false)]
    );
    ledger.approve(&after, "other");
    assert_eq!(ledger.kept("main"), approved);
}

#[test]
fn an_approval_records_what_it_showed_of_a_provider_only_whose_browser_module_waits() {
    let app = app("");
    let cache = provider("cache", r#""ls""#, "");
    let widgets = parsed(&[WIDGETS]);
    let empty = parsed(&[NOTES]);
    let kit = |auth: &str, fields: &str| {
        parsed(&[
            &format!(
                r#"{{"name": "auth", "entry": "p.ts", "provides": {{"version": "1.0.0"}}, "capabilities": {{"exec": [{auth}]}}}}"#
            ),
            &format!(
                r#"{{"name": "middle", "entry": "p.ts", "web": "f.ts", "provides": {{"version": "1.0.0"}}, "capabilities": {{"exec": ["make"]}}{AUTH_AND_CACHE}{fields}}}"#
            ),
        ])
    };
    let web_uses = r#", "webUses": {"widgets": "^1.0.0"}"#;
    let (narrow, wide) = (r#""cat""#, r#""cat", "gh""#);
    let (first, reinstalled) = (kit(wide, ""), kit(narrow, ""));
    let (widened, unchanged) = (kit(wide, web_uses), kit(narrow, web_uses));
    let placed = |cache, kit| {
        [
            offering("base", cache),
            offering("kit", kit),
            offering("main", &app),
            offering("ui", &widgets),
        ]
    };
    for (asking, listed, carried, standing) in [
        (
            &widened,
            [("app", "middle", false)].as_slice(),
            json!({ "exec": ["cat", "gh", "ls", "make"] }),
            Standing::Granted,
        ),
        (
            &unchanged,
            [].as_slice(),
            json!({ "exec": ["cat", "make"] }),
            Standing::Withheld,
        ),
    ] {
        let ledger = Ledger::default();
        ledger.approve(&placed(&cache, &first), "base");
        ledger.approve(&placed(&cache, &first), "kit");
        ledger.forget("kit", "auth");
        ledger.approve(&placed(&empty, &reinstalled), "kit");
        ledger.approve(&placed(&empty, &reinstalled), "main");
        let approved = ledger.kept("main");
        let reach = || ledger.kept("main")["plugins"]["app"]["uses"]["middle"]["reach"].clone();
        assert_eq!(reach(), json!({ "exec": ["cat", "make"] }));
        let after = placed(&cache, asking);
        assert_eq!(ledger.standings(&after, "app").0, Standing::Withheld);
        let request = ledger.request(&after, "kit");
        let middle = request
            .plugins
            .iter()
            .find(|asked| asked.plugin == "middle")
            .expect("middle is asked for");
        assert!(middle.web_only);
        assert_eq!(users(&request), listed);
        let text = ledger.approve(&after, "kit").join("\n");
        assert!(
            text.contains("uses cache ^1.0.0 of marketplace base"),
            "{text}"
        );
        assert_eq!(reach(), carried);
        assert_eq!(ledger.standings(&after, "app").0, standing);
        assert_eq!(ledger.kept("main") == approved, listed.is_empty());
    }
}

#[test]
fn an_approval_carries_a_browser_module_past_a_provider_that_has_none() {
    let ledger = Ledger::default();
    let main = parsed(&[&using("webUses").replace("charts", "helper")]);
    let middle = parsed(&[CHARTS]);
    let helper = r#"{"name": "helper", "entry": "h.ts", "provides": {"version": "1.0.0"}, "uses": {"charts": "^1.0.0", "icons": "^1.0.0"}, "capabilities": {"exec": ["cat"]}}"#;
    let narrow = parsed(&[helper, ICONS]);
    let wide = parsed(&[
        &helper.replace(r#""cat""#, r#""cat", "git""#),
        &ICONS.replace(r#""ls""#, r#""gh", "ls""#),
    ]);
    let placed = |base| {
        [
            offering("base", base),
            offering("main", &main),
            offering("middle", &middle),
        ]
    };
    for marketplace in ["base", "middle", "main"] {
        ledger.approve(&placed(&narrow), marketplace);
    }
    let after = placed(&wide);
    ledger.approve(&after, "base");
    assert_eq!(
        ledger.kept("main")["plugins"]["notes"]["webUses"]["helper"]["reach"],
        json!({ "exec": ["cat", "gh", "git", "ls"] })
    );
    assert_eq!(
        ledger.standings(&after, "notes"),
        (Standing::Granted, Standing::Granted)
    );
}

#[test]
fn approving_a_browser_module_leaves_what_was_approved_for_running_as_it_was() {
    let ledger = Ledger::default();
    let notes = |fields: &str| {
        parsed(&[&format!(
            r#"{{"name": "notes", "entry": "n.ts", "web": "f.ts", "uses": {{"github": "^1.0.0"}}{fields}}}"#
        )])
    };
    let github = |fields: &str| {
        parsed(&[&format!(
            r#"{{"name": "github", "entry": "g.ts", "provides": {{"version": "1.0.0"}}{fields}}}"#
        )])
    };
    let widgets = parsed(&[WIDGETS]);
    let placed = |main, tools| {
        [
            offering("main", main),
            offering("tools", tools),
            offering("ui", &widgets),
        ]
    };
    let storing = r#", "capabilities": {"storage": true}"#;
    let web_uses = r#", "webUses": {"widgets": "^1.0.0"}"#;
    let wide = github(r#", "capabilities": {"exec": ["gh"]}"#);
    let earlier = notes(storing);
    ledger.approve(&placed(&earlier, &wide), "tools");
    ledger.approve(&placed(&earlier, &wide), "main");
    let approved = ledger.kept("main")["plugins"]["notes"].clone();

    let (narrowed, narrow) = (notes(web_uses), github(""));
    let between = placed(&narrowed, &narrow);
    assert_eq!(
        ledger.standings(&between, "notes"),
        (Standing::Granted, Standing::Withheld)
    );
    ledger.approve(&between, "main");
    let kept = ledger.kept("main")["plugins"]["notes"].clone();
    assert_eq!(kept["capabilities"], approved["capabilities"]);
    assert_eq!(kept["uses"], approved["uses"]);
    assert_eq!(
        kept["webUses"],
        json!({ "widgets": { "marketplace": "ui", "reach": {} } })
    );

    let again = notes(&format!("{storing}{web_uses}"));
    assert_eq!(
        ledger.standings(&placed(&again, &wide), "notes"),
        (Standing::Granted, Standing::Granted)
    );
}

#[test]
fn a_request_for_a_browser_module_changes_only_that_part_of_the_record_it_finds() {
    let ledger = Ledger::default();
    let notes = parsed(&[NOTES]);
    let widgets = parsed(&[WIDGETS]);
    let offerings = [offering("main", &notes), offering("ui", &widgets)];
    ledger.keep(
        "main",
        &json!({ "notes": { "capabilities": { "exec": ["ls"] } } }),
    );
    let request = ledger.request(&offerings, "main");
    let approved = json!({ "widgets": { "marketplace": "ui", "reach": {} } });
    assert_eq!(
        request.to_value()["plugins"],
        json!({ "notes": { "webUses": approved, "web": true } })
    );
    let read = read_back(&request);
    assert_eq!(read.names(), "the browser module of notes");
    assert_eq!(read.to_value(), request.to_value());
    let github = json!({ "github": { "marketplace": "tools", "reach": { "exec": ["gh"] } } });
    for open in [&request, &read] {
        ledger.keep(
            "main",
            &json!({ "notes": { "capabilities": { "exec": ["git"], "storage": true }, "uses": github } }),
        );
        ledger.confirm(open);
        assert_eq!(
            ledger.kept("main")["plugins"]["notes"],
            json!({
                "capabilities": { "exec": ["git"], "storage": true },
                "uses": github,
                "webUses": approved
            })
        );
    }

    let marked = |web: Value| {
        json!({ "marketplace": "main", "plugins": { "notes": {
            "capabilities": { "storage": true }, "uses": github, "webUses": approved, "web": web
        } } })
    };
    ledger.keep("main", &json!({}));
    ledger.confirm(&Request::from_value(&marked(json!(true))).expect("a request"));
    assert_eq!(
        ledger.kept("main")["plugins"]["notes"],
        json!({ "capabilities": {}, "webUses": approved })
    );
    assert_eq!(
        Request::from_value(&marked(json!(1))),
        Err("plugins.notes.web: must be a boolean".to_owned())
    );
}

const HELPER: &str = r#"{"name": "helper", "entry": "h.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["ls"]}}"#;
const CALLER: &str = r#"{"name": "notes", "entry": "n.ts", "web": "f.ts", "uses": {"helper": "^1.0.0"}, "webUses": {"widgets": "^1.0.0"}}"#;

fn caller_before() -> String {
    CALLER.replace(r#", "webUses": {"widgets": "^1.0.0"}"#, "")
}

fn helper_after() -> String {
    HELPER.replace(r#""ls""#, r#""gh", "ls""#)
}

#[test]
fn a_plugin_asked_for_its_browser_module_is_still_carried_as_a_user_of_a_widened_provider() {
    let both = (Standing::Granted, Standing::Granted);
    let icons = ICONS.replace(r#""ls""#, r#""cat""#);
    let serving = helper_after().replace(
        r#""entry": "h.ts""#,
        r#""entry": "h.ts", "web": "h.tsx", "webUses": {"icons": "^1.0.0"}"#,
    );
    let before = parsed(&[&caller_before(), HELPER, WIDGETS, &icons]);
    let before = [offering("m", &before)];
    let exec = format!("      {EXEC}");
    for (helper, further, reach) in [
        (helper_after(), None, json!({})),
        (
            serving,
            Some(
                "    its browser module uses helper ^1.0.0 of marketplace m, which can reach: (new)",
            ),
            json!({ "exec": ["cat", "gh", "ls"] }),
        ),
    ] {
        let after = parsed(&[CALLER, &helper, WIDGETS, &icons]);
        let after = [offering("m", &after)];
        for through_value in [false, true] {
            let ledger = Ledger::default();
            ledger.approve(&before, "m");
            assert_eq!(ledger.standings(&before, "notes"), both);
            let request = ledger.request(&after, "m");
            assert_eq!(request.names(), "the browser module of notes, helper");
            assert_eq!(users(&request), [("notes", "helper", false)]);
            let text = request.text();
            assert_eq!(
                text[..6],
                [
                    header("m").as_str(),
                    "  notes",
                    "    uses helper ^1.0.0 of marketplace m, which can reach:",
                    &exec,
                    "        gh",
                    "        ls",
                ]
            );
            assert!(
                further.is_none_or(|line| text.iter().any(|shown| shown == line)),
                "{text:?}"
            );
            assert!(text.iter().any(|line| line == "    its browser module uses widgets ^1.0.0 of marketplace m, which reaches nothing outside itself (new)"), "{text:?}");
            assert_eq!(
                text[text.len() - 2..],
                [USERS, "  notes of marketplace m, through helper"]
            );
            ledger.confirm(&if through_value {
                read_back(&request)
            } else {
                request
            });
            for name in ["notes", "helper"] {
                assert_eq!(ledger.standings(&after, name), both, "{name}");
            }
            assert!(ledger.request(&after, "m").is_empty());
            let kept = ledger.kept("m")["plugins"]["notes"].clone();
            assert_eq!(
                kept["uses"]["helper"]["reach"],
                json!({ "exec": ["gh", "ls"] })
            );
            let web_reach = kept["webUses"]
                .get("helper")
                .map_or_else(|| json!({}), |entry| entry["reach"].clone());
            assert_eq!(web_reach, reach);
        }
    }
}

#[test]
fn a_provider_and_a_browser_module_of_other_marketplaces_are_approved_in_either_order() {
    let widgets = parsed(&[WIDGETS]);
    let (earlier, narrow) = (parsed(&[&caller_before()]), parsed(&[HELPER]));
    let (asking, wide) = (parsed(&[CALLER]), parsed(&[&helper_after()]));
    let placed = |main, tools| {
        [
            offering("main", main),
            offering("tools", tools),
            offering("ui", &widgets),
        ]
    };
    let before = placed(&earlier, &narrow);
    let after = placed(&asking, &wide);
    for order in [["tools", "main"], ["main", "tools"]] {
        let ledger = Ledger::default();
        ledger.approve(&before, "tools");
        ledger.approve(&before, "main");
        assert_eq!(
            users(&ledger.request(&after, "tools")),
            [("notes", "helper", false)]
        );
        for marketplace in order {
            ledger.approve(&after, marketplace);
        }
        assert_eq!(
            ledger.standings(&after, "notes"),
            (Standing::Granted, Standing::Granted),
            "{order:?}"
        );
        for marketplace in order {
            assert!(ledger.request(&after, marketplace).is_empty());
        }
    }
}

#[test]
fn a_browser_module_awaiting_approval_asks_nothing_of_those_whose_code_uses_its_plugin() {
    let ledger = Ledger::default();
    let print = parsed(&[r#"{"name": "print", "entry": "p.ts", "uses": {"charts": "^1.0.0"}}"#]);
    let charts = CHARTS.replace(
        r#""webUses""#,
        r#""capabilities": {"exec": ["cat"]}, "webUses""#,
    );
    let base = parsed(&[&charts, ICONS]);
    let offerings = [offering("base", &base), offering("main", &print)];
    ledger.keep(
        "base",
        &json!({ "charts": { "capabilities": { "exec": ["cat"] } } }),
    );
    ledger.keep(
        "main",
        &json!({ "print": { "capabilities": {}, "uses": { "charts": { "marketplace": "base", "reach": {} } } } }),
    );
    assert_eq!(ledger.standings(&offerings, "print").0, Standing::Withheld);
    let request = ledger.request(&offerings, "base");
    assert_eq!(request.names(), "the browser module of charts, icons");
    assert!(request.users.is_empty(), "{request:?}");
}

#[test]
fn a_cycle_only_browser_modules_close_holds_back_browser_modules_and_a_cycle_of_uses_both() {
    let ledger = Ledger::default();
    let member = |name: &str, kind: &str, used: &str| {
        format!(
            r#"{{"name": "{name}", "entry": "{name}.ts", "web": "{name}.tsx", "provides": {{"version": "1.0.0"}}, "{kind}": {{"{used}": "^1.0.0"}}}}"#
        )
    };
    let cycle = "it uses a ^1.0.0, but a is part of a cycle of plugins that use each other (a -> b -> a); remove the cycle from the manifests";
    let other = cycle
        .replace("uses a", "uses b")
        .replace("but a is", "but b is")
        .replace("a -> b -> a", "b -> a -> b");
    let b = member("b", "webUses", "a").replace(
        r#"{"a": "^1.0.0"}"#,
        r#"{"a": "^1.0.0", "icons": "^1.0.0"}"#,
    );
    let mixed = parsed(&[&member("a", "uses", "b"), &b, ICONS]);
    let offerings = [offering("m", &mixed)];
    assert_eq!(
        ledger.approve(&offerings, "m")[1..4],
        [
            "  a",
            "    uses b ^1.0.0 of marketplace m, which reaches nothing outside itself",
            &format!(
                "    its browser module uses b ^1.0.0: unsatisfied, so it cannot be approved: {}",
                other.replace("it uses b ^1.0.0, but ", "")
            ),
        ]
    );
    assert_eq!(
        ledger.kept("m")["plugins"]["a"],
        json!({ "capabilities": {}, "uses": { "b": { "marketplace": "m", "reach": {} } } })
    );
    assert_eq!(
        ledger.standings(&offerings, "a"),
        (Standing::Granted, blocked(&other))
    );
    assert_eq!(
        ledger.standings(&offerings, "b"),
        (Standing::Granted, blocked(cycle))
    );
    assert!(ledger.request(&offerings, "m").is_empty());
    let running = parsed(&[
        &member("a", "uses", "b"),
        &member("b", "uses", "a"),
        &member("c", "webUses", "a"),
    ]);
    let offerings = [offering("m", &running)];
    assert_eq!(
        ledger.standings(&offerings, "c"),
        (Standing::Granted, blocked(cycle))
    );
    assert_eq!(
        ledger.standings(&offerings, "b"),
        (blocked(cycle), blocked(cycle))
    );
}

#[test]
fn a_provider_without_a_browser_module_is_asked_nothing_for_what_others_reach_through_it() {
    let ledger = Ledger::default();
    let main = parsed(&[&using("webUses").replace("charts", "helper")]);
    let middle = parsed(&[
        r#"{"name": "helper", "entry": "h.ts", "provides": {"version": "1.0.0"}, "uses": {"charts": "^1.0.0"}}"#,
    ]);
    let base = parsed(&[CHARTS, ICONS]);
    let offerings = [
        offering("base", &base),
        offering("main", &main),
        offering("middle", &middle),
    ];
    assert_eq!(
        ledger.approve(&offerings, "middle"),
        [
            header("middle").as_str(),
            "  helper",
            "    uses charts ^1.0.0 of marketplace base, which reaches nothing outside itself",
        ]
    );
    ledger.approve(&offerings, "base");
    assert!(ledger.request(&offerings, "middle").is_empty());
    let asked = ledger.approve(&offerings, "main");
    assert_eq!(
        asked[2..5],
        [
            "    its browser module uses helper ^1.0.0 of marketplace middle, which can reach:",
            &format!("      {EXEC}"),
            "        ls",
        ]
    );
    for name in ["notes", "helper"] {
        assert_eq!(
            ledger.standings(&offerings, name),
            (Standing::Granted, Standing::Granted)
        );
    }
    let partial = parsed(&[CHARTS]);
    let without = [
        offering("base", &partial),
        offering("main", &main),
        offering("middle", &middle),
    ];
    assert_eq!(
        ledger.standings(&without, "helper"),
        (Standing::Granted, Standing::Granted)
    );
    assert_eq!(
        ledger.standings(&without, "notes"),
        (
            Standing::Granted,
            blocked(&format!(
                "it uses helper ^1.0.0, but plugin helper of marketplace middle cannot be used by a page: it uses charts ^1.0.0, but the browser module of plugin charts of marketplace base cannot be served: {NO_ICONS}"
            ))
        )
    );
}

#[test]
fn a_name_that_moves_to_the_browser_module_needs_no_approval_and_one_that_moves_back_does() {
    let ledger = Ledger::default();
    let web = parsed(&[NOTES]);
    let code = parsed(&[&NOTES.replace("webUses", "uses")]);
    let ui = parsed(&[LISTING]);
    let code = [offering("main", &code), offering("ui", &ui)];
    let web = [offering("main", &web), offering("ui", &ui)];
    ledger.approve(&code, "ui");
    ledger.approve(&code, "main");
    let both = (Standing::Granted, Standing::Granted);
    assert_eq!(ledger.standings(&code, "notes"), both);
    let recorded = ledger.kept("main");
    assert!(
        recorded["plugins"]["notes"].get("webUses").is_none(),
        "{recorded}"
    );
    assert_eq!(ledger.standings(&web, "notes"), both);
    assert!(ledger.request(&web, "main").is_empty());
    let wider = parsed(&[&LISTING.replace(r#"["ls"]"#, r#"["gh", "ls"]"#)]);
    let widened = [web[0], offering("ui", &wider)];
    assert_eq!(
        users(&ledger.request(&widened, "ui")),
        [("notes", "widgets", true)]
    );
    ledger.keep(
        "main",
        &json!({ "notes": {
            "capabilities": {},
            "webUses": { "widgets": { "marketplace": "ui", "reach": { "exec": ["ls"] } } }
        } }),
    );
    assert_eq!(ledger.standings(&web, "notes"), both);
    assert_eq!(
        ledger.standings(&code, "notes"),
        (Standing::Withheld, Standing::Withheld)
    );
    assert_eq!(
        ledger.approve(&code, "main")[2],
        "    uses widgets ^1.0.0 of marketplace ui, which can reach: (new)"
    );
    assert_eq!(ledger.standings(&code, "notes"), both);
}

#[test]
fn approving_a_browser_module_keeps_what_was_approved_for_a_provider_missing_meanwhile() {
    let ledger = Ledger::default();
    let used = json!({ "github": { "marketplace": "tools", "reach": { "exec": ["gh"] } } });
    ledger.keep(
        "main",
        &json!({ "notes": { "capabilities": {}, "uses": used } }),
    );
    let declared = |fields: &str| {
        parsed(&[
            &NOTES.replace(
                r#""webUses""#,
                &format!(r#""uses": {{"github": "^1.0.0"}}, {fields}"webUses""#),
            ),
            WIDGETS,
        ])
    };
    let main = declared("");
    let offerings = [offering("main", &main)];
    let missing = blocked(
        "it uses github ^1.0.0, but no installed plugin is named github; install a marketplace whose github provides a version in ^1.0.0",
    );
    assert_eq!(
        ledger.standings(&offerings, "notes"),
        (missing.clone(), Standing::Withheld)
    );
    assert_eq!(
        ledger.request(&offerings, "main").names(),
        "the browser module of notes"
    );
    ledger.approve(&offerings, "main");
    assert_eq!(ledger.kept("main")["plugins"]["notes"]["uses"], used);
    assert_eq!(
        ledger.standings(&offerings, "notes"),
        (missing.clone(), missing)
    );
    let tools = parsed(&[
        r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["gh"]}}"#,
    ]);
    ledger.approve(&[offering("tools", &tools)], "tools");
    assert_eq!(
        ledger.standings(&[offerings[0], offering("tools", &tools)], "notes"),
        (Standing::Granted, Standing::Granted)
    );
    let more = declared(r#""capabilities": {"storage": true}, "#);
    ledger.approve(&[offering("main", &more)], "main");
    let kept = ledger.kept("main");
    assert!(kept["plugins"]["notes"].get("uses").is_none(), "{kept}");
}

#[test]
fn approvals_that_cannot_be_read_hold_back_a_browser_module_without_asking() {
    let notes = parsed(&[NOTES]);
    let widgets = parsed(&[WIDGETS]);
    let offerings = [offering("main", &notes), offering("ui", &widgets)];
    let covering = json!({ "plugins": { "notes": { "capabilities": {}, "webUses": {
        "widgets": { "marketplace": "ui", "reach": {} }
    } } } })
    .to_string();
    let standing = |unreadable: &str| {
        let read = |marketplace: &str| {
            if marketplace == unreadable {
                Err("unreadable".to_owned())
            } else {
                Record::parse(covering.as_bytes())
            }
        };
        let graph = Graph::new(&offerings, &read);
        assert!(graph.request("main").is_empty());
        let found = found(&offerings, "notes");
        (graph.standing(found), graph.web_standing(found))
    };
    assert_eq!(
        standing("main"),
        (blocked("unreadable"), blocked("unreadable"))
    );
    assert_eq!(
        standing("ui"),
        (
            Standing::Granted,
            blocked(
                "it uses widgets ^1.0.0, but the browser module of plugin widgets of marketplace ui cannot be served: unreadable"
            )
        )
    );
    assert_eq!(standing("none"), (Standing::Granted, Standing::Granted));
}

#[test]
fn an_unreadable_browser_part_of_a_record_counts_as_absent_and_one_of_a_request_is_refused() {
    let github = json!({ "github": { "marketplace": "tools", "reach": {} } });
    let icons = json!({ "marketplace": "ui", "reach": { "exec": ["ls"] } });
    for (web_uses, names) in [
        (json!([]), [].as_slice()),
        (
            json!({ "widgets": 1, "icons": icons }),
            ["icons"].as_slice(),
        ),
        (
            json!({ "widgets": { "marketplace": "ui", "reach": { "exec": 1 } }, "icons": icons }),
            ["icons"].as_slice(),
        ),
    ] {
        let value = json!({ "marketplace": "main", "plugins": { "notes": {
            "capabilities": { "storage": true }, "uses": github, "webUses": web_uses
        } } });
        let record = Record::parse(value.to_string().as_bytes()).expect("a record");
        let notes = &record.plugins["notes"];
        assert!(notes.capabilities.storage);
        assert_eq!(notes.uses.keys().collect::<Vec<_>>(), ["github"]);
        assert_eq!(notes.web_uses.keys().collect::<Vec<_>>(), names);
        assert_eq!(Record::parse(record.to_text().as_bytes()), Ok(record));
        assert!(Request::from_value(&value).is_err(), "{value}");
    }
    let widened = |web: Value| {
        json!({ "marketplace": "ui", "plugins": {}, "users": [{
            "marketplace": "main", "plugin": "notes", "uses": "widgets", "provider": "ui", "reach": {}, "web": web
        }] })
    };
    assert_eq!(
        Request::from_value(&widened(json!(1))),
        Err("users.web: must be a boolean".to_owned())
    );
    let read = Request::from_value(&widened(json!(true))).expect("a request");
    assert_eq!(users(&read), [("notes", "widgets", true)]);
    assert_eq!(Request::from_value(&read.to_value()), Ok(read));
}

#[test]
fn removing_a_marketplace_names_the_browser_modules_of_others_that_use_it() {
    let notes = parsed(&[NOTES]);
    let widgets = parsed(&[WIDGETS]);
    let offerings = [offering("main", &notes), offering("ui", &widgets)];
    let found = dependents(&offerings, 1);
    let [dependent] = found.as_slice() else {
        panic!("one browser module uses it");
    };
    assert_eq!(
        (
            dependent.plugin.as_str(),
            dependent.uses.as_str(),
            dependent.web
        ),
        ("notes", "widgets", true)
    );
}

#[test]
fn the_commands_say_what_holds_back_a_browser_module_while_its_plugin_runs() {
    let sandbox = Sandbox::new();
    let place = |name: &str, plugins: &str| {
        sandbox.directory(
            &format!("work/{name}"),
            &[
                (tx_market::manifest::MANIFEST, &manifest(plugins)),
                ("n.ts", ""),
                ("f.ts", ""),
                ("w.ts", ""),
            ],
        );
    };
    let listed = |expected: &str| {
        let list = sandbox.run(&["list"]);
        assert!(
            list.out.contains(&format!("  notes{expected}\n")),
            "{list:?}"
        );
    };
    place("main", NOTES);
    place("ui", LISTING);
    let added = sandbox.run(&["add", "--approve", "main"]);
    assert_eq!(added.code, 0, "{added:?}");
    assert!(
        added.out.ends_with(&format!(
            "The browser module of plugin notes cannot be served yet: {NO_WIDGETS}.\n"
        )),
        "{added:?}"
    );
    assert!(!added.out.contains("cannot run"), "{added:?}");
    listed(&format!(
        " (its browser module cannot be served: {NO_WIDGETS})"
    ));
    assert_eq!(sandbox.run(&["add", "--approve", "ui"]).code, 0);
    listed(" (its browser module is withheld until approved: tx marketplace approve main)");
    let declined = sandbox.run(&["approve", "main"]);
    assert_eq!(declined.code, 1, "{declined:?}");
    let approved = sandbox.run(&["approve", "main", "--approve"]);
    assert!(
        approved
            .out
            .ends_with("Approved the browser module of notes.\n"),
        "{approved:?}"
    );
    listed("");
    let removed = sandbox.run(&["remove", "ui"]);
    assert_eq!(
        removed.out,
        "Removed marketplace ui.\nThe browser module of plugin notes of marketplace main uses widgets, which marketplace ui provided; it cannot be served until another marketplace provides it.\n"
    );
    assert_eq!(sandbox.run(&["add", "--approve", "ui"]).code, 0);
    assert_eq!(sandbox.run(&["remove", "main"]).code, 0);
    let withheld = sandbox.run(&["add", "main"]);
    assert!(
        withheld.out.contains(
            "Withheld until approved: the browser module of notes. Approve with `tx marketplace approve main`"
        ),
        "{withheld:?}"
    );
}

#[test]
fn installing_a_marketplace_says_which_browser_module_cannot_be_served_yet() {
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/main",
        &[
            (tx_market::manifest::MANIFEST, &manifest(NOTES)),
            ("n.ts", ""),
            ("f.ts", ""),
        ],
    );
    sandbox.write(
        "data/tx/config.json",
        r#"{"marketplace": [{"source": "main"}]}"#,
    );
    let installed = sandbox.run(&["install"]);
    assert_eq!(installed.code, 0, "{installed:?}");
    assert!(
        installed.out.ends_with(&format!(
            "The browser module of plugin notes cannot be served yet: {NO_WIDGETS}.\n"
        )),
        "{installed:?}"
    );
    assert!(
        !installed.out.contains("Withheld until approved"),
        "{installed:?}"
    );
}

#[test]
fn an_export_warns_of_no_provider_only_a_browser_module_uses() {
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/main",
        &[
            (tx_market::manifest::MANIFEST, &manifest(NOTES)),
            ("n.ts", ""),
            ("f.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", "main"]).code, 0);
    let exported = sandbox.run(&["export", "site"]);
    assert_eq!(exported.code, 0, "{exported:?}");
    assert_eq!(
        exported.err,
        format!(
            "tx: everything exported to {} will be readable by anyone who can reach the deployment\n",
            sandbox.path("work/site").display()
        )
    );
}

#[test]
fn a_refused_marketplace_reports_held_browser_modules_where_it_reports_plugins_that_cannot_run() {
    let sandbox = Sandbox::new();
    let lacking = r#"{"name": "lacking", "entry": "n.ts", "uses": {"widgets": "^1.0.0"}}"#;
    let refused = manifest(&format!("{NOTES},{lacking}")).replacen('{', r#"{"tx": ">=99", "#, 1);
    sandbox.directory(
        "work/main",
        &[
            (tx_market::manifest::MANIFEST, &refused),
            ("n.ts", ""),
            ("f.ts", ""),
        ],
    );
    let added = sandbox.run(&["add", "--approve", "main"]);
    let listed = sandbox.run(&["list"]);
    for (told, plugin, face) in [
        (
            &added,
            format!("Plugin lacking cannot run yet: {NO_WIDGETS}.\n"),
            format!("The browser module of plugin notes cannot be served yet: {NO_WIDGETS}.\n"),
        ),
        (
            &listed,
            format!("  lacking (cannot run: {NO_WIDGETS})\n"),
            format!("  notes (its browser module cannot be served: {NO_WIDGETS})\n"),
        ),
    ] {
        assert_eq!(told.code, 0, "{told:?}");
        assert!(
            told.out.contains(&plugin) && told.out.contains(&face),
            "{told:?}"
        );
    }
}
