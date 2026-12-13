use std::{collections::HashMap, future, path::PathBuf};

use serde_json::{Value, json};
use tx_market::manifest::Manifest;
use tx_plugin::{Body, Cause, Failure, Fetch, Plugin, block_on};
use tx_ui::{Launch, Opening};
use tx_web::{DEPLOYMENT, FILE_BOUND, opening, requested};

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

fn refused(name: &str, message: &str) -> Opening {
    Opening::Refused {
        name: name.to_owned(),
        failure: Failure {
            cause: Cause::Load,
            message: message.to_owned(),
            position: None,
        },
    }
}

#[test]
fn the_plugin_parameter_is_read_from_the_query() {
    assert_eq!(requested(""), None);
    assert_eq!(requested("?"), None);
    assert_eq!(requested("?theme=dark"), None);
    assert_eq!(requested("?plugin=board"), Some(String::from("board")));
    assert_eq!(requested("plugin=board"), Some(String::from("board")));
    assert_eq!(
        requested("?a=1&plugin=board&plugin=notes&args=x"),
        Some(String::from("board"))
    );
    assert_eq!(requested("?plugin"), Some(String::new()));
    assert_eq!(requested("?pl%75gin=b%6Fard"), Some(String::from("board")));
    assert_eq!(requested("?plugin=a+b%2"), Some(String::from("a b%2")));
    assert_eq!(requested("?plugin=%zz%4"), Some(String::from("%zz%4")));
    assert_eq!(requested("?plugin=%ff"), Some(String::from("\u{fffd}")));
}

#[test]
fn an_address_without_a_plugin_opens_the_home_screen() {
    assert_eq!(block_on(opening(&deployment(), "")), Opening::Home);
    assert_eq!(block_on(opening(&site(&[]), "?other=1")), Opening::Home);
}

#[test]
fn an_address_naming_a_plugin_opens_it_from_the_marketplace_whose_name_sorts_first() {
    let launch = |marketplace: &str, entry: &str, name: &str| {
        Opening::Plugin(Launch {
            plugin: Plugin {
                marketplace: PathBuf::from(DEPLOYMENT).join(marketplace),
                entry: entry.to_owned(),
            },
            name: name.to_owned(),
            args: Vec::new(),
        })
    };
    assert_eq!(
        block_on(opening(&deployment(), "?plugin=board")),
        launch("games", "board/index.ts", "board")
    );
    assert_eq!(
        block_on(opening(&deployment(), "?plugin=notes&args=--force")),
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
        block_on(opening(&unordered, "?plugin=notes")),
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
        block_on(opening(&lower, "?plugin=notes")),
        launch("alpha", "alpha.ts", "notes")
    );
}

#[test]
fn a_name_no_marketplace_offers_is_an_unknown_plugin_and_locates_no_file() {
    assert_eq!(
        block_on(opening(&deployment(), "?plugin=chess")),
        refused(
            "chess",
            "unknown plugin \"chess\": no marketplace of this deployment offers a plugin by that name"
        )
    );
    for query in [
        "?plugin=",
        "?plugin=../tools/.tx/config.json",
        "?plugin=https://example.com/a.ts",
        "?plugin=.hidden",
        "?plugin=a%2Fb",
    ] {
        assert_eq!(
            block_on(opening(&deployment(), query)),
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
                "cannot read the manifest of the marketplace \"tools\": no such file in the deployment (HTTP 404)",
            ),
        ),
    ] {
        assert_eq!(
            block_on(opening(&site(&files), "?plugin=board")),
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
    assert!(matches!(
        block_on(opening(&exact, "?plugin=board")),
        Opening::Plugin(_)
    ));
    let index = "the marketplace index marketplaces/_index.json of this deployment";
    let over = site(&[
        ("_index.json", padded(bound + 1)),
        ("tools/.tx/config.json", manifest),
    ]);
    assert_eq!(
        block_on(opening(&over, "?plugin=board")),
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
        block_on(opening(&garbled, "?plugin=board")),
        refused("board", &desktop(&[b'{', 0xff]))
    );
}

fn desktop(manifest: &[u8]) -> String {
    let error = Manifest::parse(manifest).expect_err("the desktop refuses the manifest");
    format!("marketplace \"tools\": {error}")
}

#[test]
fn a_reserved_name_in_the_address_is_refused() {
    for name in ["update", "marketplace"] {
        assert_eq!(
            block_on(opening(&deployment(), &format!("?plugin={name}"))),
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
            block_on(opening(&site(&files), "?plugin=board")),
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
        block_on(opening(&site(&files), "?plugin=board")),
        refused("board", &desktop(invalid.as_bytes()))
    );
}
