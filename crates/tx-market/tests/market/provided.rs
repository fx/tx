use serde_json::json;
use tx_market::{
    approval::{Admission, Approved, Record, Request, Standing, Used, admit},
    launch::{Found, Offering},
    manifest::{Capabilities, MANIFEST, Manifest, Origins},
    provided::{Graph, dependents},
};

use crate::support::{Sandbox, manifest};

fn parsed(plugins: &str) -> Manifest {
    Manifest::parse(manifest(plugins).as_bytes()).expect("a valid manifest")
}

fn offering<'a>(name: &'a str, manifest: &'a Manifest) -> Offering<'a> {
    Offering {
        name,
        manifest: Some(manifest),
        refusal: None,
    }
}

fn blocked(admission: Admission<'_>) -> String {
    match admission {
        Admission::Blocked { diagnostic, .. } => diagnostic,
        other => panic!("expected a blocked plugin, got {other:?}"),
    }
}

fn exec(program: &str) -> Capabilities {
    Capabilities {
        exec: vec![program.to_owned()],
        ..Capabilities::default()
    }
}

fn approved(capabilities: Capabilities, uses: &[(&str, &str, Capabilities)]) -> Approved {
    Approved {
        capabilities,
        uses: uses
            .iter()
            .map(|(name, marketplace, reach)| {
                (
                    (*name).to_owned(),
                    Used {
                        marketplace: (*marketplace).to_owned(),
                        reach: reach.clone(),
                    },
                )
            })
            .collect(),
        ..Approved::default()
    }
}

fn record(entries: &[(&str, Approved)]) -> Record {
    Record {
        plugins: entries
            .iter()
            .map(|(name, approved)| ((*name).to_owned(), approved.clone()))
            .collect(),
    }
}

const USER: &str = r#"{"name": "issues", "entry": "i.ts", "uses": {"github": "^2.0.0"}}"#;

#[test]
fn something_a_plugin_uses_that_is_missing_names_the_need_what_was_found_and_the_remedy() {
    let none = |_: &str| Ok(Record::default());
    let alone = parsed(USER);
    assert_eq!(
        blocked(admit(&[offering("notes", &alone)], "issues", &none)),
        "plugin issues of marketplace notes cannot run: it uses github ^2.0.0, but no installed plugin is named github; install a marketplace whose github provides a version in ^2.0.0"
    );
    let older = parsed(&format!(
        r#"{USER},{{"name": "github", "entry": "g.ts", "provides": {{"version": "1.2.0"}}}}"#
    ));
    assert_eq!(
        blocked(admit(&[offering("notes", &older)], "issues", &none)),
        "plugin issues of marketplace notes cannot run: it uses github ^2.0.0, but plugin github of marketplace notes provides 1.2.0; update marketplace notes, or install a marketplace whose github provides a version in ^2.0.0"
    );
    let silent = parsed(&format!(r#"{USER},{{"name": "github", "entry": "g.ts"}}"#));
    assert_eq!(
        blocked(admit(&[offering("notes", &silent)], "issues", &none)),
        "plugin issues of marketplace notes cannot run: it uses github ^2.0.0, but plugin github of marketplace notes provides nothing to other plugins; install a marketplace whose github provides a version in ^2.0.0"
    );
    let ancient =
        parsed(r#"{"name": "github", "entry": "g.ts", "provides": {"version": "2.0.0"}}"#);
    let refused = [
        Offering {
            name: "ancient",
            manifest: Some(&ancient),
            refusal: Some("it needs tx >=99"),
        },
        offering("notes", &alone),
    ];
    assert_eq!(
        blocked(admit(&refused, "issues", &none)),
        "plugin issues of marketplace notes cannot run: it uses github ^2.0.0, but plugin github is refused: it needs tx >=99"
    );
}

#[test]
fn declarations_that_form_a_cycle_keep_every_plugin_on_it_from_running() {
    let none = |_: &str| Ok(Record::default());
    let cyclic = parsed(
        r#"{"name": "a", "entry": "a.ts", "provides": {"version": "1.0.0"}, "uses": {"b": "^1.0.0"}},{"name": "b", "entry": "b.ts", "provides": {"version": "1.0.0"}, "uses": {"a": "^1.0.0"}},{"name": "c", "entry": "c.ts", "uses": {"a": "^1.0.0"}}"#,
    );
    let offerings = [offering("loop", &cyclic)];
    assert_eq!(
        blocked(admit(&offerings, "a", &none)),
        "plugin a of marketplace loop cannot run: it uses b ^1.0.0, but b is part of a cycle of plugins that use each other (b -> a -> b); remove the cycle from the manifests"
    );
    assert_eq!(
        blocked(admit(&offerings, "c", &none)),
        "plugin c of marketplace loop cannot run: it uses a ^1.0.0, but a is part of a cycle of plugins that use each other (a -> b -> a); remove the cycle from the manifests"
    );
    let request = Graph::new(&offerings, &none).request("loop");
    assert!(request.is_empty(), "{request:?}");
    let diamond = parsed(
        r#"{"name": "top", "entry": "t.ts", "uses": {"left": "^1.0.0", "right": "^1.0.0"}},{"name": "left", "entry": "l.ts", "provides": {"version": "1.0.0"}, "uses": {"base": "^1.0.0"}},{"name": "right", "entry": "r.ts", "provides": {"version": "1.0.0"}, "uses": {"base": "^1.0.0", "gone": "^1.0.0"}},{"name": "base", "entry": "b.ts", "provides": {"version": "1.0.0"}}"#,
    );
    let shared = [offering("shared", &diamond)];
    let graph = Graph::new(&shared, &none);
    let found = Found {
        marketplace: 0,
        plugin: &diamond.plugins[0],
    };
    assert_eq!(graph.standing(found), Standing::Withheld);
}

#[test]
fn approval_shows_each_used_plugin_its_marketplace_and_what_it_can_reach_through_others() {
    let tools = parsed(
        r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.2.0"}, "capabilities": {"fetch": ["https://api.github.com"]}, "uses": {"auth": "^1.0.0"}},{"name": "auth", "entry": "a.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["security"]}},{"name": "plain", "entry": "p.ts", "provides": {"version": "1.0.0"}}"#,
    );
    let notes = parsed(
        r#"{"name": "issues", "entry": "i.ts", "uses": {"github": "^1.0.0", "plain": "^1.0.0", "missing": "^3.0.0"}}"#,
    );
    let offerings = [offering("notes", &notes), offering("tools", &tools)];
    let records = |marketplace: &str| {
        Ok(if marketplace == "tools" {
            record(&[
                (
                    "github",
                    approved(
                        Capabilities {
                            fetch: Origins::Listed(vec![String::from("https://api.github.com")]),
                            ..Capabilities::default()
                        },
                        &[("auth", "tools", exec("security"))],
                    ),
                ),
                ("auth", approved(exec("security"), &[])),
            ])
        } else {
            Record::default()
        })
    };
    let request = Graph::new(&offerings, &records).request("notes");
    assert_eq!(
        request.text(),
        [
            "Marketplace notes declares access that needs your approval:",
            "  issues",
            "    uses github ^1.0.0 of marketplace tools, which can reach:",
            "      fetch: send HTTP requests to these origins",
            "        https://api.github.com",
            "      exec: run these programs from PATH; each runs with your permissions and environment",
            "        security",
            "    uses plain ^1.0.0 of marketplace tools, which reaches nothing outside itself",
            "    uses missing ^3.0.0: unsatisfied, so it cannot be approved: no installed plugin is named missing; install a marketplace whose missing provides a version in ^3.0.0",
        ]
    );
    let shown = Request::from_value(&request.to_value()).expect("the request reads back");
    let mut granted = Record::default();
    shown.grant(&mut granted);
    let recorded = &granted.plugins["issues"];
    assert_eq!(
        recorded.uses.keys().collect::<Vec<_>>(),
        ["github", "plain"]
    );
    assert_eq!(recorded.uses["github"].reach.exec, ["security"]);
    let kept = granted.clone();
    let now = move |marketplace: &str| {
        if marketplace == "notes" {
            Ok(kept.clone())
        } else {
            records(marketplace)
        }
    };
    assert_eq!(
        blocked(admit(&offerings, "issues", &now)),
        "plugin issues of marketplace notes cannot run: it uses missing ^3.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^3.0.0"
    );
    let text = granted.to_text();
    assert_eq!(Record::parse(text.as_bytes()), Ok(granted));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).expect("JSON")["plugins"]["issues"],
        json!({ "capabilities": {}, "uses": {
            "github": { "marketplace": "tools", "reach": { "fetch": ["https://api.github.com"], "exec": ["security"] } },
            "plain": { "marketplace": "tools", "reach": {} }
        } })
    );
}

#[test]
fn a_request_of_the_wrong_shape_is_refused_and_a_record_entry_of_it_approves_nothing() {
    for broken in [
        r#"{"plugins": {"a": {"capabilities": {}, "uses": []}}}"#,
        r#"{"plugins": {"a": {"capabilities": {}, "uses": {"b": {}}}}}"#,
        r#"{"plugins": {"a": {"capabilities": {}, "uses": {"b": {"marketplace": "-x"}}}}}"#,
        r#"{"plugins": {"a": {"capabilities": {}, "uses": {"b": {"marketplace": "m", "reach": {"exec": 1}}}}}}"#,
    ] {
        let parsed = Record::parse(broken.as_bytes()).expect("the record is read");
        assert_eq!(parsed, Record::default(), "{broken}");
    }
    let user = json!({ "marketplace": "notes", "plugin": "issues", "uses": "github", "provider": "tools", "reach": {} });
    for broken in [
        json!({ "marketplace": "m", "plugins": {}, "users": {} }),
        json!({ "marketplace": "m", "plugins": {}, "users": [{}] }),
        json!({ "marketplace": "m", "plugins": {}, "users": [{ "marketplace": "notes", "plugin": "issues", "uses": "github", "provider": "tools", "reach": 1 }] }),
    ] {
        assert!(Request::from_value(&broken).is_err(), "{broken}");
    }
    let read = Request::from_value(&json!({ "marketplace": "m", "plugins": {}, "users": [user] }))
        .expect("a request with a user");
    assert_eq!(read.users.len(), 1);
}

fn takeover() -> (Manifest, Manifest, Manifest) {
    (
        parsed(r#"{"name": "issues", "entry": "i.ts", "uses": {"github": "^1.0.0"}}"#),
        parsed(r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}}"#),
        parsed(r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.5.0"}}"#),
    )
}

#[test]
fn a_different_marketplace_taking_over_a_used_name_withholds_the_user() {
    let (notes, tools, earlier) = takeover();
    let recorded = record(&[(
        "issues",
        approved(
            Capabilities::default(),
            &[("github", "tools", Capabilities::default())],
        ),
    )]);
    let records = move |marketplace: &str| {
        Ok(if marketplace == "notes" {
            recorded.clone()
        } else {
            Record::default()
        })
    };
    let before = [offering("notes", &notes), offering("tools", &tools)];
    assert!(matches!(
        admit(&before, "issues", &records),
        Admission::Granted(_)
    ));
    let after = [
        offering("aaa", &earlier),
        offering("notes", &notes),
        offering("tools", &tools),
    ];
    let Admission::Withheld { request, .. } = admit(&after, "issues", &records) else {
        panic!("the user is withheld");
    };
    assert_eq!(
        request.text()[2],
        "    uses github ^1.0.0 of marketplace aaa, which reaches nothing outside itself (new)"
    );
}

#[test]
fn a_provider_that_widens_stops_its_users_until_one_approval_covers_both() {
    let tools = parsed(
        r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}, "capabilities": {"fetch": ["https://api.github.com"], "exec": ["gh"]}}"#,
    );
    let notes = parsed(
        r#"{"name": "notes", "entry": "n.ts", "uses": {"github": "^1.0.0"}},{"name": "other", "entry": "o.ts", "uses": {"github": "^1.0.0"}}"#,
    );
    let fetch = Capabilities {
        fetch: Origins::Listed(vec![String::from("https://api.github.com")]),
        ..Capabilities::default()
    };
    let stored = std::cell::RefCell::new(std::collections::BTreeMap::from([
        (
            String::from("tools"),
            record(&[("github", approved(fetch.clone(), &[]))]),
        ),
        (
            String::from("notes"),
            record(&[
                (
                    "notes",
                    approved(
                        Capabilities::default(),
                        &[("github", "tools", fetch.clone())],
                    ),
                ),
                (
                    "other",
                    approved(Capabilities::default(), &[("github", "elsewhere", fetch)]),
                ),
            ]),
        ),
    ]));
    let read = |marketplace: &str| {
        Ok(stored
            .borrow()
            .get(marketplace)
            .cloned()
            .unwrap_or_default())
    };
    let offerings = [offering("notes", &notes), offering("tools", &tools)];
    assert!(matches!(
        admit(&offerings, "github", &read),
        Admission::Withheld { .. }
    ));
    assert_eq!(
        blocked(admit(&offerings, "notes", &read)),
        "plugin notes of marketplace notes cannot run: it uses github ^1.0.0, but plugin github of marketplace tools is withheld until approved; open github or run `tx marketplace approve tools` to approve it"
    );
    let request = Graph::new(&offerings, &read).request("tools");
    let text = request.text();
    assert_eq!(
        text[text.len() - 2..],
        [
            "These installed plugins use it, and can cause more once this is approved:",
            "  notes of marketplace notes, through github",
        ]
    );
    let shown = Request::from_value(&request.to_value()).expect("the request reads back");
    let mut written = Vec::new();
    shown
        .apply(&read, &mut |marketplace: &str, record: &Record| {
            written.push(marketplace.to_owned());
            stored
                .borrow_mut()
                .insert(marketplace.to_owned(), record.clone());
            Ok(())
        })
        .expect("the approval is recorded");
    assert_eq!(written, ["tools", "notes"]);
    assert!(matches!(
        admit(&offerings, "github", &read),
        Admission::Granted(_)
    ));
    let Admission::Granted(granted) = admit(&offerings, "notes", &read) else {
        panic!("notes runs once the request is approved");
    };
    assert_eq!(granted.uses[0].0, "github");
    assert_eq!(granted.uses[0].1.capabilities.exec, ["gh"]);
    assert!(matches!(
        admit(&offerings, "other", &read),
        Admission::Withheld { .. }
    ));
    let failing = |marketplace: &str| {
        if marketplace == "notes" {
            Err(String::from("unreadable"))
        } else {
            read(marketplace)
        }
    };
    assert_eq!(
        shown.apply(&failing, &mut |_: &str, _: &Record| Ok(())),
        Err(String::from("unreadable"))
    );
}

#[test]
fn a_provider_whose_own_provider_cannot_run_blocks_its_users_too() {
    let tools = parsed(
        r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}, "uses": {"auth": "^1.0.0"}},{"name": "auth", "entry": "a.ts", "provides": {"version": "1.0.0"}, "uses": {"missing": "^1.0.0"}},{"name": "notes", "entry": "n.ts", "uses": {"github": "^1.0.0"}}"#,
    );
    let everything = record(&[
        (
            "github",
            approved(
                Capabilities::default(),
                &[("auth", "tools", Capabilities::default())],
            ),
        ),
        ("auth", approved(Capabilities::default(), &[])),
        (
            "notes",
            approved(
                Capabilities::default(),
                &[("github", "tools", Capabilities::default())],
            ),
        ),
    ]);
    let read = move |_: &str| Ok(everything.clone());
    assert_eq!(
        blocked(admit(&[offering("tools", &tools)], "notes", &read)),
        "plugin notes of marketplace tools cannot run: it uses github ^1.0.0, but plugin github of marketplace tools cannot run: it uses auth ^1.0.0, but plugin auth of marketplace tools cannot run: it uses missing ^1.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^1.0.0"
    );
}

#[test]
fn removing_a_marketplace_names_the_plugins_of_others_that_use_it() {
    let (notes, tools, _) = takeover();
    let offerings = [offering("notes", &notes), offering("tools", &tools)];
    let found = dependents(&offerings, 1);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (
            found[0].plugin.as_str(),
            found[0].marketplace.as_str(),
            found[0].uses.as_str()
        ),
        ("issues", "notes", "github")
    );
    assert_eq!(dependents(&offerings, 0), Vec::new());
    let sandbox = Sandbox::new();
    sandbox.directory(
        "work/tools",
        &[
            (
                MANIFEST,
                &manifest(
                    r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}}"#,
                ),
            ),
            ("g.ts", ""),
        ],
    );
    sandbox.directory(
        "work/notes",
        &[
            (
                MANIFEST,
                &manifest(r#"{"name": "issues", "entry": "i.ts", "uses": {"github": "^1.0.0"}}"#),
            ),
            ("i.ts", ""),
        ],
    );
    assert_eq!(sandbox.run(&["add", "tools"]).code, 0);
    let added = sandbox.run(&["add", "--approve", "notes"]);
    assert!(added.out.contains("Approved issues.\n"), "{added:?}");
    let removed = sandbox.run(&["remove", "tools"]);
    assert_eq!(
        (removed.code, removed.out.as_str()),
        (
            0,
            "Removed marketplace tools.\nPlugin issues of marketplace notes uses github, which marketplace tools provided; it cannot run until another marketplace provides it.\n"
        )
    );
    let listed = sandbox.run(&["list"]);
    assert!(
        listed.out.contains("  issues (cannot run: it uses github ^1.0.0, but no installed plugin is named github; install a marketplace whose github provides a version in ^1.0.0)\n"),
        "{listed:?}"
    );
}

#[test]
fn adding_a_marketplace_whose_plugin_cannot_run_says_why() {
    let sandbox = Sandbox::new();
    sandbox.directory("work/notes", &[(MANIFEST, &manifest(USER)), ("i.ts", "")]);
    let added = sandbox.run(&["add", "--approve", "notes"]);
    assert_eq!(added.code, 0, "{added:?}");
    assert!(
        added.out.contains("Plugin issues cannot run yet: it uses github ^2.0.0, but no installed plugin is named github; install a marketplace whose github provides a version in ^2.0.0.\n"),
        "{added:?}"
    );
    let approve = sandbox.run(&["approve", "notes"]);
    assert_eq!(
        (approve.code, approve.out.as_str()),
        (
            0,
            "Marketplace notes declares nothing beyond what is approved.\n"
        )
    );
}

fn chain() -> [Manifest; 4] {
    let base = parsed(
        r#"{"name": "auth", "entry": "a.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["security"]}}"#,
    );
    let middle = parsed(
        r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}, "uses": {"auth": "^1.0.0"}}"#,
    );
    let notes = parsed(
        r#"{"name": "issues", "entry": "i.ts", "uses": {"github": "^1.0.0"}},{"name": "wiki", "entry": "w.ts", "uses": {"github": "^1.0.0"}},{"name": "loose", "entry": "l.ts", "uses": {"github": "^1.0.0"}},{"name": "gone", "entry": "o.ts", "uses": {"missing": "^1.0.0"}},{"name": "stale", "entry": "s.ts", "uses": {"github": "^1.0.0"}}"#,
    );
    let broken = parsed(r#"{"name": "lost", "entry": "x.ts", "uses": {"github": "^1.0.0"}}"#);
    [base, middle, notes, broken]
}

fn chained() -> std::collections::BTreeMap<String, Record> {
    let nothing = Capabilities::default;
    std::collections::BTreeMap::from([
        (
            String::from("base"),
            record(&[("auth", approved(nothing(), &[]))]),
        ),
        (
            String::from("middle"),
            record(&[(
                "github",
                approved(nothing(), &[("auth", "base", nothing())]),
            )]),
        ),
        (
            String::from("notes"),
            record(&[
                (
                    "issues",
                    approved(nothing(), &[("github", "middle", nothing())]),
                ),
                (
                    "wiki",
                    approved(nothing(), &[("github", "middle", nothing())]),
                ),
                ("loose", approved(nothing(), &[])),
                (
                    "gone",
                    approved(nothing(), &[("missing", "middle", nothing())]),
                ),
            ]),
        ),
    ])
}

#[test]
fn a_widening_deep_in_a_chain_reaches_every_plugin_whose_approval_covered_less() {
    let [base, middle, notes, broken] = chain();
    let stored = std::cell::RefCell::new(chained());
    let read = |marketplace: &str| {
        if marketplace == "broken" {
            return Err(String::from("unreadable"));
        }
        Ok(stored
            .borrow()
            .get(marketplace)
            .cloned()
            .unwrap_or_default())
    };
    let offerings = [
        offering("base", &base),
        offering("middle", &middle),
        offering("notes", &notes),
        offering("broken", &broken),
    ];
    let graph = Graph::new(&offerings, &read);
    assert_eq!(
        graph.standing(Found {
            marketplace: 3,
            plugin: &broken.plugins[0],
        }),
        Standing::Blocked(String::from("unreadable"))
    );
    assert!(graph.request("broken").is_empty());
    let request = graph.request("base");
    let users: Vec<(&str, &str, &str, &str)> = request
        .users
        .iter()
        .map(|user| {
            (
                user.marketplace.as_str(),
                user.plugin.as_str(),
                user.uses.as_str(),
                user.provider.as_str(),
            )
        })
        .collect();
    assert_eq!(
        users,
        [
            ("middle", "github", "auth", "base"),
            ("notes", "issues", "github", "middle"),
            ("notes", "wiki", "github", "middle"),
        ]
    );
    assert!(
        request
            .users
            .iter()
            .all(|user| user.reach == exec("security"))
    );
    let mut written = Vec::new();
    request
        .apply(&read, &mut |marketplace: &str, record: &Record| {
            written.push(marketplace.to_owned());
            stored
                .borrow_mut()
                .insert(marketplace.to_owned(), record.clone());
            Ok(())
        })
        .expect("the approval is recorded");
    assert_eq!(written, ["base", "middle", "notes"]);
    for plugin in ["issues", "wiki"] {
        assert!(matches!(
            admit(&offerings, plugin, &read),
            Admission::Granted(_)
        ));
    }
    assert!(matches!(
        admit(&offerings, "loose", &read),
        Admission::Withheld { .. }
    ));
}

#[test]
fn a_request_read_back_without_users_or_with_a_nameless_user() {
    let read = Request::from_value(&json!({ "marketplace": "m", "plugins": {} }))
        .expect("a request without users");
    assert_eq!(read.users, Vec::new());
    let user = json!({ "marketplace": "notes", "plugin": "issues", "uses": "github", "provider": "tools", "reach": {} });
    let removed =
        Request::from_value(&json!({ "marketplace": "m", "plugins": {}, "users": [user] }))
            .expect("a request with a user");
    let mut written = Vec::new();
    removed
        .apply(
            &|_: &str| Ok(Record::default()),
            &mut |marketplace: &str, _: &Record| {
                written.push(marketplace.to_owned());
                Ok(())
            },
        )
        .expect("the approval is recorded");
    assert_eq!(written, ["m"]);
    assert_eq!(
        Request::from_value(
            &json!({ "marketplace": "m", "plugins": {}, "users": [{ "marketplace": "notes", "reach": {} }] })
        ),
        Err(String::from(
            "the approval names no plugin for a plugin that uses it"
        ))
    );
}

#[test]
fn providers_that_share_a_provider_are_not_a_cycle() {
    let shared = parsed(
        r#"{"name": "top", "entry": "t.ts", "provides": {"version": "1.0.0"}, "uses": {"left": "^1.0.0", "right": "^1.0.0"}},{"name": "left", "entry": "l.ts", "provides": {"version": "1.0.0"}, "uses": {"bottom": "^1.0.0"}},{"name": "right", "entry": "r.ts", "provides": {"version": "1.0.0"}, "uses": {"bottom": "^1.0.0"}},{"name": "bottom", "entry": "b.ts", "provides": {"version": "1.0.0"}},{"name": "user", "entry": "u.ts", "uses": {"top": "^1.0.0"}}"#,
    );
    let none = |_: &str| Ok(Record::default());
    let offerings = [offering("shared", &shared)];
    assert!(matches!(
        admit(&offerings, "user", &none),
        Admission::Withheld { .. }
    ));
}

#[test]
fn removing_a_marketplace_nothing_uses_names_no_one() {
    let (notes, tools, _) = takeover();
    let extra = parsed(r#"{"name": "extra", "entry": "e.ts"}"#);
    let offerings = [
        offering("notes", &notes),
        offering("tools", &tools),
        offering("extra", &extra),
    ];
    assert_eq!(dependents(&offerings, 2), Vec::new());
}

#[test]
fn an_approval_entry_this_tx_cannot_read_counts_as_not_approved_and_the_next_approval_replaces_it()
{
    let tools = parsed(
        r#"{"name": "old", "entry": "o.ts", "capabilities": {"exec": ["git"]}},{"name": "fresh", "entry": "f.ts", "capabilities": {"exec": ["gh"]}}"#,
    );
    let stored = std::cell::RefCell::new(String::from(
        r#"{"plugins": {"old": {"exec": ["git"]}, "gone": {"exec": ["ls"]}, "fresh": {"capabilities": {"exec": ["gh"]}}}}"#,
    ));
    let read = |_: &str| Record::parse(stored.borrow().as_bytes());
    let offerings = [offering("tools", &tools)];
    assert!(matches!(
        admit(&offerings, "fresh", &read),
        Admission::Granted(_)
    ));
    let Admission::Withheld { request, .. } = admit(&offerings, "old", &read) else {
        panic!("an entry this tx cannot read approves nothing");
    };
    request
        .apply(&read, &mut |_: &str, record: &Record| {
            *stored.borrow_mut() = record.to_text();
            Ok(())
        })
        .expect("the approval is recorded");
    assert!(matches!(
        admit(&offerings, "old", &read),
        Admission::Granted(_)
    ));
    assert!(matches!(
        admit(&offerings, "fresh", &read),
        Admission::Granted(_)
    ));
    let written: serde_json::Value =
        serde_json::from_str(&stored.borrow()).expect("the record is JSON");
    assert_eq!(
        written["plugins"],
        json!({
            "fresh": { "capabilities": { "exec": ["gh"] } },
            "old": { "capabilities": { "exec": ["git"] } },
        })
    );
}

#[test]
fn a_plugin_that_declares_nothing_runs_alike_with_an_unreadable_entry_and_with_none() {
    let tools = parsed(r#"{"name": "plain", "entry": "p.ts"}"#);
    let offerings = [offering("tools", &tools)];
    let unreadable = |_: &str| Record::parse(br#"{"plugins": {"plain": {"exec": ["git"]}}}"#);
    let none = |_: &str| Ok(Record::default());
    let with_entry = admit(&offerings, "plain", &unreadable);
    let without = admit(&offerings, "plain", &none);
    assert!(matches!(without, Admission::Granted(_)));
    assert_eq!(format!("{with_entry:?}"), format!("{without:?}"));
}

#[test]
fn approving_a_user_of_a_withheld_or_blocked_provider_records_only_what_was_shown_and_runs_nothing_until_the_provider_can()
 {
    let tools = parsed(
        r#"{"name": "github", "entry": "g.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["gh"]}},{"name": "gitlab", "entry": "l.ts", "provides": {"version": "1.0.0"}, "uses": {"missing": "^1.0.0"}}"#,
    );
    let notes = parsed(
        r#"{"name": "notes", "entry": "n.ts", "uses": {"github": "^1.0.0"}},{"name": "other", "entry": "o.ts", "uses": {"gitlab": "^1.0.0"}}"#,
    );
    let stored = std::cell::RefCell::new(std::collections::BTreeMap::<String, Record>::new());
    let read = |marketplace: &str| {
        Ok(stored
            .borrow()
            .get(marketplace)
            .cloned()
            .unwrap_or_default())
    };
    let mut write = |marketplace: &str, record: &Record| {
        stored
            .borrow_mut()
            .insert(marketplace.to_owned(), record.clone());
        Ok(())
    };
    let offerings = [offering("notes", &notes), offering("tools", &tools)];
    let request = Graph::new(&offerings, &read).request("notes");
    let shown: Vec<_> = request
        .plugins
        .iter()
        .map(|asked| (asked.plugin.as_str(), asked.uses[0].provider.clone()))
        .collect();
    let nothing = |new| {
        Ok(tx_market::approval::Reached {
            marketplace: String::from("tools"),
            reach: Capabilities::default(),
            new,
        })
    };
    assert_eq!(
        shown,
        [("notes", nothing(false)), ("other", nothing(false))]
    );
    request
        .apply(&read, &mut write)
        .expect("the approval is recorded");
    let recorded = read("notes").expect("the record");
    assert_eq!(
        recorded.plugins["notes"].uses["github"].reach,
        Capabilities::default()
    );
    assert_eq!(
        blocked(admit(&offerings, "notes", &read)),
        "plugin notes of marketplace notes cannot run: it uses github ^1.0.0, but plugin github of marketplace tools is withheld until approved; open github or run `tx marketplace approve tools` to approve it"
    );
    assert_eq!(
        blocked(admit(&offerings, "other", &read)),
        "plugin other of marketplace notes cannot run: it uses gitlab ^1.0.0, but plugin gitlab of marketplace tools cannot run: it uses missing ^1.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^1.0.0"
    );
    let widened = Graph::new(&offerings, &read).request("tools");
    assert_eq!(
        widened
            .users
            .iter()
            .map(|user| (user.plugin.as_str(), user.reach.exec.clone()))
            .collect::<Vec<_>>(),
        [("notes", vec![String::from("gh")])]
    );
    widened
        .apply(&read, &mut write)
        .expect("the provider's approval is recorded");
    let Admission::Granted(granted) = admit(&offerings, "notes", &read) else {
        panic!("notes runs once the request that showed it the wider reach is approved");
    };
    assert_eq!(granted.uses[0].1.capabilities.exec, ["gh"]);
}

#[test]
fn a_used_plugin_that_can_reach_any_address_is_shown_plainly_and_widens_past_a_list() {
    let tools = parsed(
        r#"{"name": "feeds", "entry": "f.ts", "provides": {"version": "1.0.0"}, "capabilities": {"fetch": true}},{"name": "reader", "entry": "r.ts", "uses": {"feeds": "^1.0.0"}}"#,
    );
    let offerings = [offering("tools", &tools)];
    let any = Capabilities {
        fetch: Origins::Any,
        ..Capabilities::default()
    };
    let listed = Capabilities {
        fetch: Origins::Listed(vec![String::from("https://feeds.example.com")]),
        ..Capabilities::default()
    };
    let first = |_: &str| Ok(record(&[("feeds", approved(any.clone(), &[]))]));
    assert_eq!(
        Graph::new(&offerings, &first).request("tools").text(),
        [
            "Marketplace tools declares access that needs your approval:",
            "  reader",
            "    uses feeds ^1.0.0 of marketplace tools, which can reach:",
            "      fetch: send HTTP requests to any address, including ones on your own machine and network",
        ]
    );
    let reader = Found {
        marketplace: 0,
        plugin: &tools.plugins[1],
    };
    let narrower = |_: &str| {
        Ok(record(&[
            ("feeds", approved(any.clone(), &[])),
            (
                "reader",
                approved(
                    Capabilities::default(),
                    &[("feeds", "tools", listed.clone())],
                ),
            ),
        ]))
    };
    assert_eq!(
        Graph::new(&offerings, &narrower).standing(reader),
        Standing::Withheld
    );
    let recorded = |_: &str| {
        Ok(record(&[
            ("feeds", approved(any.clone(), &[])),
            (
                "reader",
                approved(Capabilities::default(), &[("feeds", "tools", any.clone())]),
            ),
        ]))
    };
    assert_eq!(
        Graph::new(&offerings, &recorded).standing(reader),
        Standing::Granted
    );
}

#[test]
fn a_used_plugin_s_pictures_are_shown_beside_its_requests_each_in_its_own_form() {
    let tools = parsed(
        r#"{"name": "avatars", "entry": "a.ts", "provides": {"version": "1.0.0"}, "capabilities": {"fetch": true, "images": ["https://img.example.com"]}},{"name": "chat", "entry": "c.ts", "uses": {"avatars": "^1.0.0"}}"#,
    );
    let offerings = [offering("tools", &tools)];
    let reach = Capabilities {
        fetch: Origins::Any,
        images: Origins::Listed(vec![String::from("https://img.example.com")]),
        ..Capabilities::default()
    };
    let first = |_: &str| Ok(record(&[("avatars", approved(reach.clone(), &[]))]));
    assert_eq!(
        Graph::new(&offerings, &first).request("tools").text(),
        [
            "Marketplace tools declares access that needs your approval:",
            "  chat",
            "    uses avatars ^1.0.0 of marketplace tools, which can reach:",
            "      fetch: send HTTP requests to any address, including ones on your own machine and network",
            "      images: load and show pictures from these origins",
            "        https://img.example.com",
        ]
    );
    let chat = Found {
        marketplace: 0,
        plugin: &tools.plugins[1],
    };
    let without = Capabilities {
        fetch: Origins::Any,
        ..Capabilities::default()
    };
    let narrower = |_: &str| {
        Ok(record(&[
            ("avatars", approved(reach.clone(), &[])),
            (
                "chat",
                approved(
                    Capabilities::default(),
                    &[("avatars", "tools", without.clone())],
                ),
            ),
        ]))
    };
    assert_eq!(
        Graph::new(&offerings, &narrower).standing(chat),
        Standing::Withheld
    );
    let recorded = |_: &str| {
        Ok(record(&[
            ("avatars", approved(reach.clone(), &[])),
            (
                "chat",
                approved(
                    Capabilities::default(),
                    &[("avatars", "tools", reach.clone())],
                ),
            ),
        ]))
    };
    assert_eq!(
        Graph::new(&offerings, &recorded).standing(chat),
        Standing::Granted
    );
}

#[test]
fn an_address_a_used_plugin_listens_on_counts_toward_what_its_user_reaches() {
    let tools = parsed(
        r#"{"name": "hooks", "entry": "h.ts", "provides": {"version": "1.0.0"}, "capabilities": {"listen": ["127.0.0.1:8080"]}},{"name": "chat", "entry": "c.ts", "uses": {"hooks": "^1.0.0"}}"#,
    );
    let offerings = [offering("tools", &tools)];
    let reach = Capabilities {
        listen: Origins::Listed(vec![String::from("127.0.0.1:8080")]),
        ..Capabilities::default()
    };
    let first = |_: &str| Ok(record(&[("hooks", approved(reach.clone(), &[]))]));
    assert_eq!(
        Graph::new(&offerings, &first).request("tools").text(),
        [
            "Marketplace tools declares access that needs your approval:",
            "  chat",
            "    uses hooks ^1.0.0 of marketplace tools, which can reach:",
            "      listen: accept HTTP requests on these addresses",
            "        127.0.0.1:8080 (this machine only, including web pages open in a browser on it)",
        ]
    );
    let chat = Found {
        marketplace: 0,
        plugin: &tools.plugins[1],
    };
    let standing = |reached: Capabilities| {
        let chat_record = approved(Capabilities::default(), &[("hooks", "tools", reached)]);
        let records = record(&[
            ("hooks", approved(reach.clone(), &[])),
            ("chat", chat_record),
        ]);
        let read = |_: &str| Ok(records.clone());
        Graph::new(&offerings, &read).standing(chat)
    };
    assert_eq!(standing(Capabilities::default()), Standing::Withheld);
    assert_eq!(standing(reach.clone()), Standing::Granted);
}

#[test]
fn a_provider_that_raises_its_bounds_does_not_widen_what_its_users_reach() {
    let user = parsed(r#"{"name": "user", "entry": "u.ts", "uses": {"provider": "^1.0.0"}}"#);
    let narrow = parsed(
        r#"{"name": "provider", "entry": "p.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["git"], "storage": true}}"#,
    );
    let raised = parsed(
        r#"{"name": "provider", "entry": "p.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["git"], "storage": {"value": 128, "total": 512}, "memory": 512, "response": 64}}"#,
    );
    let reach = Capabilities {
        storage: true,
        ..exec("git")
    };
    let records = std::collections::BTreeMap::from([
        (
            String::from("apps"),
            record(&[(
                "user",
                approved(
                    Capabilities::default(),
                    &[("provider", "base", reach.clone())],
                ),
            )]),
        ),
        (
            String::from("base"),
            record(&[("provider", approved(reach, &[]))]),
        ),
    ]);
    let read = |name: &str| Ok(records.get(name).cloned().unwrap_or_default());
    let before = [offering("apps", &user), offering("base", &narrow)];
    assert!(matches!(
        admit(&before, "user", &read),
        Admission::Granted(_)
    ));
    let after = [offering("apps", &user), offering("base", &raised)];
    let Admission::Withheld { request, .. } = admit(&after, "provider", &read) else {
        panic!("a raised provider is withheld until approved");
    };
    assert!(request.users.is_empty(), "{:?}", request.users);
    assert_eq!(
        request.text(),
        [
            "Marketplace base declares access that needs your approval:",
            "  provider",
            "    storage: keep values between runs",
            "    exec: run these programs from PATH; each runs with your permissions and environment",
            "      git",
            "    memory: up to 512 MiB (new)",
            "    storage value: up to 128 MiB (new)",
            "    storage total: up to 512 MiB (new)",
            "    response: fetch responses up to 64 MiB (new)",
        ]
    );
    let Admission::Blocked { diagnostic, .. } = admit(&after, "user", &read) else {
        panic!("the user waits for its provider's approval");
    };
    assert!(
        diagnostic.contains("is withheld until approved"),
        "{diagnostic}"
    );
    let mut approved_records = records.clone();
    let mut base = approved_records["base"].clone();
    request.grant(&mut base);
    approved_records.insert(String::from("base"), base);
    let read = |name: &str| Ok(approved_records.get(name).cloned().unwrap_or_default());
    let Admission::Granted(granted) = admit(&after, "user", &read) else {
        panic!("the user runs once its provider's bounds are approved");
    };
    assert_eq!(granted.uses[0].1.capabilities.memory, Some(512));
    assert_eq!(granted.uses[0].1.capabilities.response, Some(64));
    assert_eq!(granted.uses[0].1.capabilities.storage_value, Some(128));
    assert_eq!(granted.uses[0].1.capabilities.storage_total, Some(512));
}

#[test]
fn a_provider_without_an_entry_satisfies_a_uses_within_its_range_only() {
    let none = |_: &str| Ok(Record::default());
    let offered = |version: &str| {
        parsed(&format!(
            r#"{USER},{{"name": "github", "web": "g.ts", "provides": {{"version": "{version}"}}}}"#
        ))
    };
    let within = offered("2.1.0");
    let admission = admit(&[offering("notes", &within)], "issues", &none);
    assert!(
        matches!(admission, Admission::Withheld { .. }),
        "{admission:?}"
    );
    let approved = |_: &str| {
        Ok(record(&[(
            "issues",
            approved(
                Capabilities::default(),
                &[("github", "notes", Capabilities::default())],
            ),
        )]))
    };
    let admission = admit(&[offering("notes", &within)], "issues", &approved);
    assert!(matches!(admission, Admission::Granted(_)), "{admission:?}");
    let outside = offered("1.2.0");
    assert_eq!(
        blocked(admit(&[offering("notes", &outside)], "issues", &approved)),
        "plugin issues of marketplace notes cannot run: it uses github ^2.0.0, but plugin github of marketplace notes provides 1.2.0; update marketplace notes, or install a marketplace whose github provides a version in ^2.0.0"
    );
}
