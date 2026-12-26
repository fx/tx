use std::{cell::RefCell, collections::HashMap, future, path::PathBuf, rc::Rc};

use serde_json::{Value, json};
use tx_market::approval::Record;
use tx_market::manifest::Manifest;
use tx_plugin::{Body, Cause, Failure, Fetch, Plugin, PluginInfo, block_on};
use tx_ui::{Directory, First, Home, Launch, Opening, Start};
use tx_web::{
    DEPLOYMENT, Deployed, FILE_BOUND, Ledger, Requested, approvals_key, opening, requested,
    storage_database,
};

struct Site(HashMap<String, Vec<u8>>);

impl Fetch for Site {
    fn fetch(&self, name: &str, limit: u64) -> impl Future<Output = Result<Body, String>> {
        future::ready(
            self.0
                .get(name)
                .map(|bytes| {
                    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
                        Body::Over
                    } else {
                        Body::Within(bytes.clone())
                    }
                })
                .ok_or_else(|| String::from("no such file in the deployment (HTTP 404)")),
        )
    }
}

fn site(files: &[(&str, String)]) -> Site {
    Site(
        files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), text.clone().into_bytes()))
            .collect(),
    )
}

fn deployment() -> Site {
    site(&[
        (
            "_index.json",
            json!({ "marketplaces": ["tools", "games"], "exporter": "tx marketplace export" })
                .to_string(),
        ),
        (
            "tools/.tx/config.json",
            json!({ "plugins": [{ "name": "notes", "entry": "plugins/notes/index.ts" }] })
                .to_string(),
        ),
        (
            "games/.tx/config.json",
            json!({ "plugins": [
                { "name": "board", "entry": "board/index.ts" },
                { "name": "notes", "entry": "elsewhere.ts" }
            ] })
            .to_string(),
        ),
    ])
}

#[derive(Clone, Default)]
struct Kept(Rc<RefCell<HashMap<String, String>>>);

impl Ledger for Kept {
    fn read(&self, marketplace: &str) -> Result<Record, String> {
        self.0.borrow().get(marketplace).map_or_else(
            || Ok(Record::default()),
            |text| Record::parse(text.as_bytes()),
        )
    }

    fn write(&self, marketplace: &str, record: &Record) -> Result<(), String> {
        self.0
            .borrow_mut()
            .insert(marketplace.to_owned(), record.to_text());
        Ok(())
    }
}

fn read(fetch: &Site, query: &str, ledger: &Kept) -> (Start<()>, Deployed) {
    block_on(opening(fetch, query, Box::new(ledger.clone())))
}

fn started(fetch: &Site, query: &str) -> Start<()> {
    read(fetch, query, &Kept::default()).0
}

fn first(fetch: &Site, query: &str) -> First<()> {
    started(fetch, query).first
}

fn refused(name: &str, message: &str) -> First<()> {
    First::Refused {
        name: name.to_owned(),
        failure: Failure {
            cause: Cause::Load,
            message: message.to_owned(),
            position: None,
        },
    }
}

fn asked(name: &str, args: &[&str]) -> Requested {
    Requested {
        name: name.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

#[test]
fn the_plugin_parameter_is_read_from_the_query() {
    for query in ["", "?", "?theme=dark", "?arg=x", "arg=x&arg=y"] {
        assert_eq!(requested(query), None, "{query}");
    }
    for (query, name) in [
        ("?plugin=board", "board"),
        ("plugin=board", "board"),
        ("?a=1&plugin=board&plugin=notes&args=x", "board"),
        ("?plugin", ""),
        ("?pl%75gin=b%6Fard", "board"),
        ("?plugin=a+b%2", "a b%2"),
        ("?plugin=%zz%4", "%zz%4"),
        ("?plugin=%ff", "\u{fffd}"),
    ] {
        assert_eq!(requested(query), Some(asked(name, &[])), "{query}");
    }
}

#[test]
fn each_arg_parameter_is_one_argument_in_order() {
    for (query, args) in [
        ("arg=open", vec!["open"]),
        ("arg=open&arg=42&arg=open", vec!["open", "42", "open"]),
        ("arg=a&args=b&&ARG=c&arg=d", vec!["a", "d"]),
        ("arg=&arg&arg=last", vec!["", "", "last"]),
        ("arg=a%20b&arg=a+b&arg=a%2Bb", vec!["a b", "a b", "a+b"]),
        ("arg=a%26b%3Dc&arg=a=b", vec!["a&b=c", "a=b"]),
        ("%61rg=x", vec!["x"]),
        ("arg=%2&arg=%zz&arg=%ff", vec!["%2", "%zz", "\u{fffd}"]),
        (
            "arg=gr%C3%BC%C3%9Fe&arg=日本",
            vec!["gr\u{fc}\u{df}e", "日本"],
        ),
        (
            "arg=--help&arg=-x&arg=plugin%3Dother&arg=F8",
            vec!["--help", "-x", "plugin=other", "F8"],
        ),
    ] {
        for query in [
            format!("?plugin=notes&{query}"),
            format!("?{query}&plugin=notes"),
        ] {
            assert_eq!(requested(&query), Some(asked("notes", &args)), "{query}");
        }
    }
    assert_eq!(
        requested("?arg=before&plugin=notes&arg=after&plugin=board"),
        Some(asked("notes", &["before", "after"]))
    );
}

#[test]
fn an_address_without_a_plugin_opens_the_home_screen() {
    assert_eq!(first(&deployment(), ""), First::Home);
    assert_eq!(first(&site(&[]), "?other=1"), First::Home);
    assert_eq!(first(&deployment(), "?arg=board&arg=x"), First::Home);
}

#[test]
fn an_address_naming_a_plugin_opens_it_from_the_marketplace_whose_name_sorts_first() {
    let launch = |marketplace: &str, entry: &str, name: &str| {
        First::Plugin(Launch {
            plugin: Plugin {
                identity: tx_plugin::Identity {
                    marketplace: marketplace.to_owned(),
                    plugin: name.to_owned(),
                },
                marketplace: PathBuf::from(DEPLOYMENT).join(marketplace),
                entry: Some(entry.to_owned()),
                grant: tx_plugin::Grant::default(),
                ..Plugin::default()
            },
            name: name.to_owned(),
            args: Vec::new(),
        })
    };
    assert_eq!(
        first(&deployment(), "?plugin=board"),
        launch("games", "board/index.ts", "board")
    );
    assert_eq!(
        first(&deployment(), "?plugin=notes&args=--force"),
        launch("games", "elsewhere.ts", "notes")
    );
    let notes =
        |entry: &str| json!({ "plugins": [{ "name": "notes", "entry": entry }] }).to_string();
    let unordered = site(&[
        (
            "_index.json",
            json!({ "marketplaces": ["zeta", "Zeta", "alpha", "zeta"] }).to_string(),
        ),
        ("zeta/.tx/config.json", notes("zeta.ts")),
        ("Zeta/.tx/config.json", notes("upper.ts")),
        ("alpha/.tx/config.json", notes("alpha.ts")),
    ]);
    assert_eq!(
        first(&unordered, "?plugin=notes"),
        launch("Zeta", "upper.ts", "notes")
    );
    let lower = site(&[
        (
            "_index.json",
            json!({ "marketplaces": ["zeta", "alpha", "zeta"] }).to_string(),
        ),
        ("zeta/.tx/config.json", notes("zeta.ts")),
        ("alpha/.tx/config.json", notes("alpha.ts")),
    ]);
    assert_eq!(
        first(&lower, "?plugin=notes"),
        launch("alpha", "alpha.ts", "notes")
    );
}

#[test]
fn a_name_no_marketplace_offers_is_an_unknown_plugin_and_locates_no_file() {
    for query in ["?plugin=chess", "?plugin=chess&arg=board"] {
        assert_eq!(
            first(&deployment(), query),
            refused(
                "chess",
                "unknown plugin \"chess\": no marketplace of this deployment offers a plugin by that name"
            ),
            "{query}"
        );
    }
    for query in [
        "?plugin=",
        "?plugin=../tools/.tx/config.json",
        "?plugin=https://example.com/a.ts",
        "?plugin=.hidden",
        "?plugin=a%2Fb",
        "?arg=board&plugin=&arg=x",
    ] {
        assert_eq!(
            first(&deployment(), query),
            refused(
                "tx",
                "unknown plugin: the address names no plugin by a valid plugin name"
            ),
            "{query}"
        );
    }
}

#[test]
fn a_deployment_that_cannot_be_read_is_reported() {
    let index = "the marketplace index marketplaces/_index.json of this deployment";
    for (files, message) in [
        (
            vec![],
            format!("cannot read {index}: no such file in the deployment (HTTP 404)"),
        ),
        (
            vec![("_index.json", String::from("{"))],
            format!("{index} is not valid JSON: EOF while parsing an object at line 1 column 1"),
        ),
        (
            vec![(
                "_index.json",
                json!({ "marketplaces": "tools" }).to_string(),
            )],
            format!("{index} carries no marketplaces array"),
        ),
        (
            vec![(
                "_index.json",
                json!({ "marketplaces": ["../up"] }).to_string(),
            )],
            format!("{index} lists \"../up\", which is not a marketplace name"),
        ),
        (
            vec![(
                "_index.json",
                json!({ "marketplaces": ["tools"] }).to_string(),
            )],
            String::from(
                "unknown plugin \"board\": no marketplace of this deployment offers a plugin by that name; marketplace tools is broken and may offer it: cannot read .tx/config.json: no such file in the deployment (HTTP 404)",
            ),
        ),
    ] {
        assert_eq!(
            first(&site(&files), "?plugin=board"),
            refused("board", &message)
        );
    }
}

fn padded(length: usize) -> String {
    let bare = json!({ "marketplaces": ["tools"], "pad": "" }).to_string();
    json!({ "marketplaces": ["tools"], "pad": "p".repeat(length - bare.len()) }).to_string()
}

#[test]
fn a_file_of_the_deployment_is_read_only_up_to_its_bound() {
    let bound = usize::try_from(FILE_BOUND).unwrap_or(usize::MAX);
    let manifest = json!({ "plugins": [{ "name": "board", "entry": "index.ts" }] }).to_string();
    let exact = site(&[
        ("_index.json", padded(bound)),
        ("tools/.tx/config.json", manifest.clone()),
    ]);
    assert_eq!(exact.0["_index.json"].len(), bound);
    assert!(matches!(first(&exact, "?plugin=board"), First::Plugin(_)));
    let index = "the marketplace index marketplaces/_index.json of this deployment";
    let over = site(&[
        ("_index.json", padded(bound + 1)),
        ("tools/.tx/config.json", manifest),
    ]);
    assert_eq!(
        first(&over, "?plugin=board"),
        refused(
            "board",
            &format!("cannot read {index}: it is larger than 1048576 bytes")
        )
    );
    let mut garbled = site(&[(
        "_index.json",
        json!({ "marketplaces": ["tools"] }).to_string(),
    )]);
    garbled
        .0
        .insert(String::from("tools/.tx/config.json"), vec![b'{', 0xff]);
    assert_eq!(
        first(&garbled, "?plugin=board"),
        refused("board", &desktop(&[b'{', 0xff]))
    );
}

fn desktop(manifest: &[u8]) -> String {
    let error = Manifest::parse(manifest).expect_err("the desktop refuses the manifest");
    format!(
        "unknown plugin \"board\": no marketplace of this deployment offers a plugin by that name; marketplace tools is broken and may offer it: {error}"
    )
}

#[test]
fn a_reserved_name_in_the_address_is_refused() {
    for name in ["update", "marketplace"] {
        assert_eq!(
            first(&deployment(), &format!("?plugin={name}&arg=x")),
            refused(
                "tx",
                &format!("unknown plugin: {name:?} is reserved for a command of tx")
            )
        );
    }
}

#[test]
fn a_manifest_the_desktop_refuses_is_refused_with_the_desktop_s_message() {
    let board = json!({ "name": "board", "entry": "board/index.ts" });
    let manifests: Vec<Value> = vec![
        json!({ "plugins": [board, { "name": "update", "entry": "update.ts" }] }),
        json!({ "plugins": [board, { "name": "marketplace", "entry": "m.ts" }] }),
        json!({ "plugins": [board, { "name": ".hidden", "entry": "h.ts" }] }),
        json!({ "plugins": [board, { "name": "board", "entry": "again.ts" }] }),
        json!({ "plugins": [{ "name": "board", "entry": "../escape.ts" }] }),
        json!({ "plugins": [{ "name": "board", "entry": "/absolute.ts" }] }),
        json!({ "plugins": [{ "name": "board", "entry": "" }] }),
        json!({ "plugins": [{ "name": "board" }] }),
        json!({ "plugins": [{ "entry": "board/index.ts" }] }),
        json!({ "plugins": [] }),
        json!({ "plugin": [board] }),
        json!([board]),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "package": "old" }] }),
        json!({ "plugins": [board, "board"] }),
        json!({ "version": "v1.0.0", "plugins": [board] }),
        json!({ "tx": "not a range", "plugins": [board] }),
        json!({ "versions": [{ "version": "1.0.0", "ref": "main", "tx": "^3" }], "plugins": [board] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "home": "yes" }] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "description": 1 }] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "capabilities": { "teleport": true } }] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "capabilities": { "fetch": ["ftp://x"] } }] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "capabilities": { "memory": 2048 } }] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "capabilities": { "response": 512, "memory": 1024 } }] }),
        json!({ "plugins": [{ "name": "board", "entry": "b.ts", "capabilities": { "response": 32 } }] }),
    ];
    for manifest in manifests {
        let text = manifest.to_string();
        let files = [
            (
                "_index.json",
                json!({ "marketplaces": ["tools"] }).to_string(),
            ),
            ("tools/.tx/config.json", text.clone()),
        ];
        assert_eq!(
            first(&site(&files), "?plugin=board"),
            refused("board", &desktop(text.as_bytes())),
            "{text}"
        );
    }
    let invalid = "{";
    let files = [
        (
            "_index.json",
            json!({ "marketplaces": ["tools"] }).to_string(),
        ),
        ("tools/.tx/config.json", String::from(invalid)),
    ];
    assert_eq!(
        first(&site(&files), "?plugin=board"),
        refused("board", &desktop(invalid.as_bytes()))
    );
}

fn launched(marketplace: &str, entry: &str, name: &str) -> Launch {
    Launch {
        plugin: Plugin {
            identity: tx_plugin::Identity {
                marketplace: marketplace.to_owned(),
                plugin: name.to_owned(),
            },
            marketplace: PathBuf::from(DEPLOYMENT).join(marketplace),
            entry: Some(entry.to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        },
        name: name.to_owned(),
        args: Vec::new(),
    }
}

fn failure(message: &str) -> Failure {
    Failure {
        cause: Cause::Load,
        message: message.to_owned(),
        position: None,
    }
}

fn offering(marketplaces: &[(&str, Value)]) -> Site {
    let names: Vec<&str> = marketplaces.iter().map(|(name, _)| *name).collect();
    let mut files = vec![(
        String::from("_index.json"),
        json!({ "marketplaces": names }).to_string(),
    )];
    for (name, manifest) in marketplaces {
        files.push((format!("{name}/.tx/config.json"), manifest.to_string()));
    }
    Site(
        files
            .into_iter()
            .map(|(name, text)| (name, text.into_bytes()))
            .collect(),
    )
}

#[test]
fn the_home_screen_belongs_to_the_first_claim_that_owns_its_name() {
    let claimed = offering(&[
        (
            "beta",
            json!({ "plugins": [{ "name": "second", "entry": "s.ts", "home": true }] }),
        ),
        (
            "alpha",
            json!({ "plugins": [
                { "name": "board", "entry": "b.ts" },
                { "name": "launcher", "entry": "l.ts", "home": true },
                { "name": "other", "entry": "o.ts", "home": true }
            ] }),
        ),
    ]);
    let start = started(&claimed, "?plugin=second");
    assert_eq!(
        start.home,
        Home::Claimed(launched("alpha", "l.ts", "launcher"))
    );
    assert_eq!(
        start.first,
        First::Plugin(launched("beta", "s.ts", "second"))
    );
    let shadowed = offering(&[
        (
            "alpha",
            json!({ "plugins": [{ "name": "launcher", "entry": "a.ts" }] }),
        ),
        (
            "beta",
            json!({ "plugins": [
                { "name": "launcher", "entry": "l.ts", "home": true },
                { "name": "picker", "entry": "p.ts", "home": true }
            ] }),
        ),
    ]);
    assert_eq!(
        started(&shadowed, "").home,
        Home::Claimed(launched("beta", "p.ts", "picker"))
    );
    assert_eq!(started(&deployment(), "").home, Home::Unclaimed);
}

#[test]
fn the_home_claim_and_the_named_plugin_come_from_their_owners_and_a_broken_marketplace_owns_nothing()
 {
    let mut claimed = offering(&[(
        "alpha",
        json!({ "plugins": [{ "name": "launcher", "entry": "l.ts", "home": true }] }),
    )]);
    claimed.0.insert(
        String::from("_index.json"),
        json!({ "marketplaces": ["alpha", "zeta"] })
            .to_string()
            .into_bytes(),
    );
    let start = started(&claimed, "?plugin=launcher");
    assert_eq!(
        start.home,
        Home::Claimed(launched("alpha", "l.ts", "launcher"))
    );
    assert_eq!(
        start.first,
        First::Plugin(launched("alpha", "l.ts", "launcher"))
    );
    let unreadable = "unknown plugin \"board\": no marketplace of this deployment offers a plugin by that name; marketplace zeta is broken and may offer it: cannot read .tx/config.json: no such file in the deployment (HTTP 404)";
    let start = started(&claimed, "?plugin=board");
    assert_eq!(start.first, refused("board", unreadable));
    assert_eq!(
        start.home,
        Home::Claimed(launched("alpha", "l.ts", "launcher"))
    );
    let mut unclaimed = deployment();
    unclaimed.0.insert(
        String::from("_index.json"),
        json!({ "marketplaces": ["games", "tools", "zeta"] })
            .to_string()
            .into_bytes(),
    );
    let start = started(&unclaimed, "?plugin=board");
    assert_eq!(
        start.first,
        First::Plugin(launched("games", "board/index.ts", "board"))
    );
    assert_eq!(start.home, Home::Unclaimed);
    let start = started(&site(&[]), "");
    assert_eq!(start.first, First::Home);
    assert_eq!(
        start.home,
        Home::Refused {
            name: String::from("tx"),
            failure: failure(
                "cannot read the marketplace index marketplaces/_index.json of this deployment: no such file in the deployment (HTTP 404)"
            )
        }
    );
}

#[test]
fn a_deployment_validates_and_asks_for_the_addresses_a_plugin_listens_on() {
    let declaring = |listen: Value| {
        offering(&[(
            "alpha",
            json!({ "plugins": [
                { "name": "hooks", "entry": "h.ts", "home": true, "capabilities": { "listen": listen } }
            ] }),
        )])
    };
    let Home::Approval(approval) =
        started(&declaring(json!(["127.0.0.1:8080", "0.0.0.0:81"])), "").home
    else {
        panic!("the plugin is withheld");
    };
    assert_eq!(
        approval.text,
        [
            "Marketplace alpha declares access that needs your approval:",
            "  hooks",
            "    listen: accept HTTP requests on these addresses",
            "      0.0.0.0:81 (any machine that can reach this one)",
            "      127.0.0.1:8080 (this machine only, including web pages open in a browser on it)",
        ]
    );
    let start = started(&declaring(json!(["localhost:8080"])), "?plugin=hooks");
    assert_eq!(
        start.first,
        refused(
            "hooks",
            "unknown plugin \"hooks\": no marketplace of this deployment offers a plugin by that name; marketplace alpha is broken and may offer it: invalid manifest .tx/config.json: plugins[0].capabilities.listen[0]: must be addresses, each an IP address and a port from 1 to 65535"
        )
    );
}

#[test]
fn a_withheld_plugin_asks_for_approval_and_is_recorded_for_this_deployment() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [
            { "name": "launcher", "entry": "l.ts", "home": true, "description": "Starts things", "capabilities": { "plugins": true } },
            { "name": "provider", "entry": "p.ts", "uses": { "missing": "^1.0.0" } }
        ] }),
    )]);
    let ledger = Kept::default();
    let (start, deployed) = read(&site, "?plugin=provider", &ledger);
    assert_eq!(
        start.first,
        refused(
            "provider",
            "plugin provider of marketplace alpha cannot run: it uses missing ^1.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^1.0.0"
        )
    );
    let Home::Approval(approval) = start.home else {
        panic!("the launcher is withheld");
    };
    assert_eq!(
        approval.text,
        [
            "Marketplace alpha declares access that needs your approval:",
            "  launcher",
            "    plugins: see which plugins are installed and open any of them; a plugin it opens acts with its own approved access",
        ]
    );
    let (first, _) = deployed_first(&site, "?plugin=launcher", &ledger);
    assert_eq!(first, First::Approval(approval.clone()));
    assert_eq!(deployed.approve(&approval), Ok(()));
    assert!(ledger.0.borrow().contains_key("alpha"));
    let mut granted = launched("alpha", "l.ts", "launcher");
    granted.plugin.grant.plugins = true;
    assert_eq!(deployed.open("launcher"), Opening::Launch(granted.clone()));
    assert_eq!(started_with(&site, &ledger).home, Home::Claimed(granted));
    assert_eq!(
        deployed.plugins(),
        [
            PluginInfo {
                name: String::from("launcher"),
                marketplace: String::from("alpha"),
                description: Some(String::from("Starts things")),
                entry: true,
            },
            PluginInfo {
                name: String::from("provider"),
                marketplace: String::from("alpha"),
                description: None,
                entry: true,
            },
        ]
    );
    let kept = ledger
        .0
        .borrow_mut()
        .insert(String::from("alpha"), String::from("{"))
        .expect("the approval is kept");
    let Opening::Refused { failure: shown, .. } = deployed.open("launcher") else {
        panic!("a corrupt record refuses the plugin");
    };
    let unreadable = "cannot read the approvals of marketplace alpha: it is not valid JSON: ";
    assert!(shown.message.starts_with(unreadable), "{shown:?}");
    assert!(
        deployed
            .approve(&approval)
            .is_err_and(|message| message.starts_with(unreadable))
    );
    assert_eq!(ledger.0.borrow()["alpha"], "{");
    ledger.0.borrow_mut().insert(String::from("alpha"), kept);
    let mut broken = approval;
    broken.request = Value::Null;
    assert!(deployed.approve(&broken).is_err());
    let (_, unreadable) = read(&site_without_index(), "", &ledger);
    assert_eq!(unreadable.plugins(), []);
    assert!(matches!(
        unreadable.open("launcher"),
        Opening::Refused { .. }
    ));
    let providing = offering(&[(
        "alpha",
        json!({ "plugins": [{ "name": "launcher", "entry": "l.ts", "home": true, "uses": { "gone": "^1.0.0" } }] }),
    )]);
    assert_eq!(
        started_with(&providing, &ledger).home,
        Home::Refused {
            name: String::from("launcher"),
            failure: failure(
                "plugin launcher of marketplace alpha cannot run: it uses gone ^1.0.0, but no installed plugin is named gone; install a marketplace whose gone provides a version in ^1.0.0"
            )
        }
    );
}

fn deployed_first(fetch: &Site, query: &str, ledger: &Kept) -> (First<()>, Deployed) {
    let (start, deployed) = read(fetch, query, ledger);
    (start.first, deployed)
}

fn started_with(fetch: &Site, ledger: &Kept) -> Start<()> {
    read(fetch, "", ledger).0
}

fn site_without_index() -> Site {
    site(&[])
}

#[test]
fn a_marketplace_for_another_tx_is_refused_and_owns_no_name() {
    let version = env!("CARGO_PKG_VERSION");
    let site = offering(&[
        (
            "aaa",
            json!({ "tx": ">=99.0.0", "plugins": [
                { "name": "launcher", "entry": "l.ts", "home": true },
                { "name": "board", "entry": "old.ts" },
                { "name": "ancient", "entry": "a.ts" }
            ] }),
        ),
        (
            "bbb",
            json!({ "tx": format!("^{version}"), "plugins": [
                { "name": "board", "entry": "b.ts" },
                { "name": "picker", "entry": "p.ts", "home": true }
            ] }),
        ),
    ]);
    let start = started(&site, "?plugin=ancient");
    assert_eq!(
        start.first,
        refused(
            "ancient",
            &format!(
                "marketplace aaa requires tx >=99.0.0, but this is tx {version}; the deployment must offer a version of it that supports this tx"
            )
        )
    );
    assert_eq!(start.home, Home::Claimed(launched("bbb", "p.ts", "picker")));
    assert_eq!(
        first(&site, "?plugin=board"),
        First::Plugin(launched("bbb", "b.ts", "board"))
    );
}

#[test]
fn a_broken_marketplace_does_not_hide_the_healthy_ones_after_it() {
    let mut site = offering(&[(
        "bbb",
        json!({ "plugins": [
            { "name": "launcher", "entry": "l.ts", "home": true },
            { "name": "board", "entry": "b.ts" }
        ] }),
    )]);
    site.0.insert(
        String::from("_index.json"),
        json!({ "marketplaces": ["bbb", "aaa", "aab"] })
            .to_string()
            .into_bytes(),
    );
    site.0
        .insert(String::from("aab/.tx/config.json"), b"[]".to_vec());
    let start = started(&site, "?plugin=board");
    assert_eq!(start.first, First::Plugin(launched("bbb", "b.ts", "board")));
    assert_eq!(
        start.home,
        Home::Claimed(launched("bbb", "l.ts", "launcher"))
    );
    let invalid = Manifest::parse(b"[]").expect_err("the desktop refuses the manifest");
    assert_eq!(
        first(&site, "?plugin=chess"),
        refused(
            "chess",
            &format!(
                "unknown plugin \"chess\": no marketplace of this deployment offers a plugin by that name; marketplace aaa is broken and may offer it: cannot read .tx/config.json: no such file in the deployment (HTTP 404); marketplace aab is broken and may offer it: {invalid}"
            )
        )
    );
}

#[test]
fn each_deployment_address_keeps_its_own_approvals() {
    assert_ne!(
        approvals_key("/tenant-a", "alpha"),
        approvals_key("/tenant-b", "alpha")
    );
    assert_ne!(
        approvals_key("/tools/tx/", "alpha"),
        approvals_key("/tools/tx/index.html", "alpha")
    );
    assert_ne!(
        approvals_key("/tenant-a", "alpha"),
        approvals_key("/tenant-a", "beta")
    );
    assert_eq!(
        approvals_key("/tenant-a", "alpha"),
        r#"["tx.approvals","/tenant-a","alpha"]"#
    );
}

#[test]
fn each_deployment_address_keeps_its_stored_values_in_a_database_of_its_own() {
    assert_eq!(
        storage_database("/tools/tx/"),
        r#"["tx.storage","/tools/tx/"]"#
    );
    assert_ne!(
        storage_database("/tools/tx/"),
        storage_database("/tools/tx/index.html")
    );
    assert_ne!(
        storage_database("/tenant-a"),
        approvals_key("/tenant-a", "alpha")
    );
}

#[test]
fn a_plugin_approved_for_storage_is_scoped_to_its_marketplace_and_name() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [{ "name": "notes", "entry": "n.ts", "capabilities": { "storage": true } }] }),
    )]);
    let ledger = Kept::default();
    let (start, deployed) = read(&site, "?plugin=notes", &ledger);
    let First::Approval(approval) = start.first else {
        panic!("the plugin is withheld");
    };
    assert_eq!(
        approval.text,
        [
            "Marketplace alpha declares access that needs your approval:",
            "  notes",
            "    storage: keep values between runs",
        ]
    );
    assert_eq!(deployed.approve(&approval), Ok(()));
    let mut granted = launched("alpha", "n.ts", "notes");
    granted.plugin.grant.storage = Some(String::from("alpha/notes"));
    assert_eq!(deployed.open("notes"), Opening::Launch(granted));
}

#[test]
fn a_plugin_approved_for_raised_bounds_launches_with_them_in_bytes() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [
            { "name": "large", "entry": "l.ts", "capabilities": { "memory": 256, "response": 16 } },
            { "name": "small", "entry": "s.ts", "capabilities": { "memory": 8 } }
        ] }),
    )]);
    let ledger = Kept::default();
    let (start, deployed) = read(&site, "?plugin=large", &ledger);
    let First::Approval(approval) = start.first else {
        panic!("the plugin is withheld");
    };
    assert_eq!(
        approval.text,
        [
            "Marketplace alpha declares access that needs your approval:",
            "  large",
            "    memory: up to 256 MiB",
            "    response: fetch responses up to 16 MiB",
        ]
    );
    let mut small = launched("alpha", "s.ts", "small");
    small.plugin.grant.memory = Some(8 * 1024 * 1024);
    assert_eq!(deployed.open("small"), Opening::Launch(small));
    assert_eq!(deployed.approve(&approval), Ok(()));
    let mut granted = launched("alpha", "l.ts", "large");
    granted.plugin.grant.memory = Some(256 * 1024 * 1024);
    granted.plugin.grant.response = Some(16 * 1024 * 1024);
    assert_eq!(deployed.open("large"), Opening::Launch(granted));
}

#[test]
fn a_deployment_of_a_manifest_alone_offers_a_plugin_without_an_entry() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [
            { "name": "clock", "web": { "module": "clock/page.ts", "styles": ["clock/page.css"] }, "home": true },
            { "name": "board", "entry": "b.ts" }
        ] }),
    )]);
    let (start, deployed) = read(&site, "?plugin=clock", &Kept::default());
    assert_eq!(start.home, Home::Unclaimed);
    let mut clock = launched("alpha", "", "clock");
    clock.plugin.entry = None;
    assert_eq!(start.first, First::Plugin(clock));
    let listed: Vec<_> = deployed
        .plugins()
        .into_iter()
        .map(|plugin| (plugin.name, plugin.entry))
        .collect();
    assert_eq!(
        listed,
        [
            (String::from("clock"), false),
            (String::from("board"), true)
        ]
    );
}

#[test]
fn an_address_gives_its_arguments_to_the_plugin_it_names_and_not_to_the_home_screen() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [{ "name": "notes", "entry": "n.ts", "home": true }] }),
    )]);
    let ledger = Kept::default();
    let (start, deployed) = read(
        &site,
        "?arg=open&plugin=notes&arg=a%20b&arg=&arg=--help",
        &ledger,
    );
    let plain = launched("alpha", "n.ts", "notes");
    assert_eq!(
        start.first,
        First::Plugin(Launch {
            args: ["open", "a b", "", "--help"].map(String::from).to_vec(),
            ..plain.clone()
        })
    );
    assert_eq!(start.home, Home::Claimed(plain.clone()));
    assert_eq!(deployed.open("notes"), Opening::Launch(plain));
}

#[test]
fn an_approval_request_carries_the_arguments_of_the_address_and_approves_nothing_more_for_them() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [{ "name": "notes", "entry": "n.ts", "capabilities": { "storage": true } }] }),
    )]);
    let approved = |query: &str| {
        let ledger = Kept::default();
        let (first, deployed) = deployed_first(&site, query, &ledger);
        let First::Approval(approval) = first else {
            panic!("the plugin is withheld");
        };
        assert_eq!(deployed.approve(&approval), Ok(()));
        let recorded = ledger.0.borrow()["alpha"].clone();
        (approval, recorded)
    };
    let (plain, recorded) = approved("?plugin=notes");
    let (carrying, recorded_with_arguments) = approved("?plugin=notes&arg=open&arg=");
    assert_eq!(plain.args, [""; 0]);
    assert_eq!(carrying.args, ["open", ""]);
    assert_eq!(carrying.text, plain.text);
    assert_eq!(carrying.request, plain.request);
    assert_eq!(recorded_with_arguments, recorded);
}

#[test]
fn a_provider_without_an_entry_in_a_deployment_satisfies_a_uses_and_opens_from_a_launcher_as_its_diagnostic()
 {
    let offered = |version: &str| {
        offering(&[(
            "alpha",
            json!({ "plugins": [
                { "name": "clock", "web": "clock.ts", "provides": { "version": version } },
                { "name": "opener", "entry": "o.ts", "uses": { "clock": "^1.0.0" } }
            ] }),
        )])
    };
    let ledger = Kept::default();
    let (first, deployed) = deployed_first(&offered("1.2.0"), "?plugin=opener", &ledger);
    let First::Approval(approval) = first else {
        panic!("the plugin asks for the provider it uses: {first:?}");
    };
    assert_eq!(deployed.approve(&approval), Ok(()));
    let Opening::Launch(opener) = deployed.open("opener") else {
        panic!("the provider satisfies the use");
    };
    assert_eq!(opener.plugin.uses["clock"].entry, None);
    let Opening::Launch(clock) = deployed.open("clock") else {
        panic!("a plugin without an entry opens as its diagnostic");
    };
    assert_eq!(
        clock.plugin.entry(),
        Err(failure(
            "clock has no screen or command: it declares only a browser module"
        ))
    );
    assert_eq!(
        deployed_first(&offered("2.0.0"), "?plugin=opener", &ledger).0,
        refused(
            "opener",
            "plugin opener of marketplace alpha cannot run: it uses clock ^1.0.0, but plugin clock of marketplace alpha provides 2.0.0; update marketplace alpha, or install a marketplace whose clock provides a version in ^1.0.0"
        )
    );
}

#[test]
fn a_plugin_without_an_entry_that_declares_access_asks_for_approval_and_then_opens_as_its_diagnostic()
 {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [
            { "name": "clock", "web": "clock.ts", "capabilities": { "storage": true } }
        ] }),
    )]);
    let ledger = Kept::default();
    let (first, deployed) = deployed_first(&site, "?plugin=clock", &ledger);
    let First::Approval(approval) = first else {
        panic!("the declared access needs approval: {first:?}");
    };
    assert_eq!(deployed.approve(&approval), Ok(()));
    let mut clock = launched("alpha", "", "clock");
    clock.plugin.entry = None;
    clock.plugin.grant.storage = Some(String::from("alpha/clock"));
    assert_eq!(
        clock.plugin.entry(),
        Err(failure(
            "clock has no screen or command: it declares only a browser module"
        ))
    );
    assert_eq!(
        deployed_first(&site, "?plugin=clock", &ledger).0,
        First::Plugin(clock)
    );
}

#[test]
fn a_browser_module_that_awaits_approval_holds_back_no_screen_and_is_approved_with_what_asks() {
    let site = offering(&[(
        "alpha",
        json!({ "plugins": [
            { "name": "notes", "entry": "n.ts", "web": "f.ts", "webUses": { "widgets": "^1.0.0" } },
            { "name": "store", "entry": "s.ts", "capabilities": { "storage": true } },
            { "name": "widgets", "web": "w.ts", "provides": { "version": "1.0.0" } }
        ] }),
    )]);
    let ledger = Kept::default();
    assert_eq!(
        deployed_first(&site, "?plugin=notes", &ledger).0,
        First::Plugin(launched("alpha", "n.ts", "notes"))
    );
    let (first, deployed) = deployed_first(&site, "?plugin=store", &ledger);
    let First::Approval(approval) = first else {
        panic!("the declared access needs approval: {first:?}");
    };
    assert_eq!(
        approval.text[1..3],
        [
            "  notes",
            "    its browser module uses widgets ^1.0.0 of marketplace alpha, which reaches nothing outside itself",
        ]
    );
    assert_eq!(deployed.approve(&approval), Ok(()));
    let recorded: Value = serde_json::from_str(&ledger.0.borrow()["alpha"]).expect("a record");
    assert_eq!(
        recorded,
        json!({ "plugins": {
            "notes": { "capabilities": {}, "webUses": { "widgets": { "marketplace": "alpha", "reach": {} } } },
            "store": { "capabilities": { "storage": true } }
        } })
    );
}
