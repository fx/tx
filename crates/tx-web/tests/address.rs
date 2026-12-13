use std::{collections::HashMap, future, path::PathBuf};

use serde_json::json;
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
fn an_address_naming_a_plugin_opens_it_from_the_first_marketplace_offering_it() {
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
        launch("tools", "plugins/notes/index.ts", "notes")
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
        (
            vec![
                (
                    "_index.json",
                    json!({ "marketplaces": ["tools"] }).to_string(),
                ),
                ("tools/.tx/config.json", json!({ "plugin": [] }).to_string()),
            ],
            String::from("the manifest of the marketplace \"tools\" carries no plugins array"),
        ),
        (
            vec![
                (
                    "_index.json",
                    json!({ "marketplaces": ["tools"] }).to_string(),
                ),
                (
                    "tools/.tx/config.json",
                    json!({ "plugins": [{ "name": "board", "entry": "" }] }).to_string(),
                ),
            ],
            String::from(
                "the manifest of the marketplace \"tools\" gives the plugin \"board\" no entry",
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
        refused(
            "board",
            "cannot read the manifest of the marketplace \"tools\": it is not UTF-8 text"
        )
    );
}
