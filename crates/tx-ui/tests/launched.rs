use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use tx_market::{
    approval::{Admission, Approved, Record, Used, admit},
    launch::Offering,
    manifest::{
        Capabilities, Manifest,
        Origins::{Any, Listed},
    },
};
use tx_plugin::{Grant, Origins, Plugin};
use tx_ui::{Located, Opening, admitted};

const DEEP: usize = 30;

const SMALL: &str = r#"deep/user /marketplaces/deep user.ts provides=false grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p0a", "p0b"], memory: None, response: None } (p0a=deep/p0a /marketplaces/deep p0a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p1a", "p1b"], memory: None, response: None } (p1a=deep/p1a /marketplaces/deep p1a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p2a", "p2b"], memory: None, response: None } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: ["git"], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed(["https://example.com"]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } ()) p1b=deep/p1b /marketplaces/deep p1b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p2a", "p2b"], memory: None, response: None } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: ["git"], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed(["https://example.com"]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } ())) p0b=deep/p0b /marketplaces/deep p0b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p1a", "p1b"], memory: None, response: None } (p1a=deep/p1a /marketplaces/deep p1a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p2a", "p2b"], memory: None, response: None } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: ["git"], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed(["https://example.com"]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } ()) p1b=deep/p1b /marketplaces/deep p1b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: ["p2a", "p2b"], memory: None, response: None } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed([]), listen: Listed([]), images: Listed([]), exec: ["git"], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, browse: false, storage: None, storage_bounds: StorageBounds { value: 4194304, total: 67108864 }, fetch: Listed(["https://example.com"]), listen: Listed([]), images: Listed([]), exec: [], audio: false, plugins: false, marketplaces: false, uses: [], memory: None, response: None } ())))"#;

fn layered(depth: usize) -> String {
    let mut plugins = vec![String::from(
        r#"{"name": "user", "entry": "user.ts", "uses": {"p0a": "^1.0.0", "p0b": "^1.0.0"}}"#,
    )];
    for layer in 0..depth {
        for side in ["a", "b"] {
            let below = layer + 1;
            let uses = if below < depth {
                format!(r#", "uses": {{"p{below}a": "^1.0.0", "p{below}b": "^1.0.0"}}"#)
            } else if side == "a" {
                String::from(r#", "capabilities": {"exec": ["git"]}"#)
            } else {
                String::from(r#", "capabilities": {"fetch": ["https://example.com"]}"#)
            };
            plugins.push(format!(
                r#"{{"name": "p{layer}{side}", "entry": "p{layer}{side}.ts", "provides": {{"version": "1.0.0"}}{uses}}}"#
            ));
        }
    }
    format!(r#"{{"plugins": [{}]}}"#, plugins.join(","))
}

fn launched(depth: usize) -> Plugin {
    let parsed = Manifest::parse(layered(depth).as_bytes()).expect("a valid manifest");
    let offerings = [Offering {
        name: "deep",
        manifest: Some(&parsed),
        refusal: None,
    }];
    let stored = RefCell::new(Record::default());
    let read = |_: &str| Ok(stored.borrow().clone());
    let Admission::Withheld { request, .. } = admit(&offerings, "user", &read) else {
        panic!("the user waits for approval");
    };
    request
        .apply(&read, &mut |_: &str, record: &Record| {
            *stored.borrow_mut() = record.clone();
            Ok(())
        })
        .expect("the approval is recorded");
    let marketplaces = [(String::from("deep"), PathBuf::from("/marketplaces/deep"))];
    let located = Located {
        name: "user",
        marketplaces: &marketplaces,
        unknown: String::from("unknown"),
    };
    match admitted(admit(&offerings, "user", &read), &located) {
        Opening::Launch(launch) => launch.plugin,
        _ => panic!("the user launches once approved"),
    }
}

fn described(plugin: &Plugin) -> String {
    let uses: Vec<String> = plugin
        .uses
        .iter()
        .map(|(name, used)| format!("{name}={}", described(used)))
        .collect();
    format!(
        "{}/{} {} {} provides={} grant={:?} ({})",
        plugin.identity.marketplace,
        plugin.identity.plugin,
        plugin.marketplace.display(),
        plugin.entry.as_deref().unwrap_or("none"),
        plugin.provides,
        plugin.grant,
        uses.join(" ")
    )
}

#[test]
fn a_small_diamond_launches_as_before() {
    assert_eq!(described(&launched(3)), SMALL);
}

#[test]
fn a_deep_diamond_launches_quickly() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let plugin = launched(DEEP);
        let shared = Arc::ptr_eq(
            &plugin.uses["p0a"].uses["p1a"],
            &plugin.uses["p0b"].uses["p1a"],
        );
        drop(sender.send((plugin.uses.keys().cloned().collect::<Vec<_>>(), shared)));
    });
    let (uses, shared) = receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("the launch finishes in time");
    assert_eq!(uses, ["p0a", "p0b"]);
    assert!(shared);
}

const SPLIT: &str = r#"{"plugins": [
  {"name": "partial", "entry": "partial.ts", "capabilities": {"fetch": ["https://a.example", "https://b.example"], "exec": ["x", "y"]}},
  {"name": "provider", "entry": "provider.ts", "provides": {"version": "1.0.0"}, "capabilities": {"fetch": ["https://a.example", "https://b.example"], "exec": ["x", "y"]}},
  {"name": "caller", "entry": "caller.ts", "uses": {"provider": "^1.0.0"}}
]}"#;

fn reach(fetch: &[&str], exec: &[&str]) -> Capabilities {
    Capabilities {
        fetch: Listed(fetch.iter().map(|origin| (*origin).to_owned()).collect()),
        exec: exec.iter().map(|program| (*program).to_owned()).collect(),
        ..Capabilities::default()
    }
}

fn split(approved: &Capabilities, name: &str) -> Opening {
    let parsed = Manifest::parse(SPLIT.as_bytes()).expect("a valid manifest");
    let offerings = [Offering {
        name: "split",
        manifest: Some(&parsed),
        refusal: None,
    }];
    let alone = |capabilities: &Capabilities| Approved {
        capabilities: capabilities.clone(),
        ..Approved::default()
    };
    let caller = Approved {
        uses: [(
            String::from("provider"),
            Used {
                marketplace: String::from("split"),
                reach: approved.clone(),
            },
        )]
        .into_iter()
        .collect(),
        ..Approved::default()
    };
    let record = Record {
        plugins: [
            (String::from("partial"), alone(approved)),
            (String::from("provider"), alone(approved)),
            (String::from("caller"), caller),
        ]
        .into_iter()
        .collect(),
    };
    let read = |_: &str| Ok(record.clone());
    let marketplaces = [(String::from("split"), PathBuf::from("/marketplaces/split"))];
    let located = Located {
        name,
        marketplaces: &marketplaces,
        unknown: String::from("unknown"),
    };
    admitted(admit(&offerings, name, &read), &located)
}

#[test]
fn a_plugin_or_provider_approved_for_part_of_what_it_declares_is_not_launched_with_any_of_it() {
    let part = reach(&["https://a.example"], &["x"]);
    assert!(matches!(split(&part, "partial"), Opening::Approval(_)));
    let Opening::Refused { failure, .. } = split(&part, "caller") else {
        panic!("a caller of a partly approved provider is not launched");
    };
    assert!(
        failure
            .message
            .contains("plugin provider of marketplace split is withheld until approved"),
        "{failure:?}"
    );
    let whole = reach(&["https://a.example", "https://b.example"], &["x", "y"]);
    let granted = Grant {
        fetch: Origins::Listed(vec![
            String::from("https://a.example"),
            String::from("https://b.example"),
        ]),
        exec: whole.exec.clone(),
        ..Grant::default()
    };
    let Opening::Launch(partial) = split(&whole, "partial") else {
        panic!("a wholly approved plugin is launched");
    };
    assert_eq!(partial.plugin.grant, granted);
    let Opening::Launch(caller) = split(&whole, "caller") else {
        panic!("the caller of a wholly approved provider is launched");
    };
    assert_eq!(caller.plugin.grant.fetch, Origins::default());
    assert_eq!(caller.plugin.uses["provider"].grant, granted);
}

#[test]
fn a_plugin_approved_for_any_origin_is_launched_with_any_origin() {
    let parsed = Manifest::parse(
        br#"{"plugins": [{"name": "open", "entry": "open.ts", "capabilities": {"fetch": true}}]}"#,
    )
    .expect("a valid manifest");
    let offerings = [Offering {
        name: "wide",
        manifest: Some(&parsed),
        refusal: None,
    }];
    let approved = |fetch: tx_market::manifest::Origins| Record {
        plugins: [(
            String::from("open"),
            Approved {
                capabilities: Capabilities {
                    fetch,
                    ..Capabilities::default()
                },
                ..Approved::default()
            },
        )]
        .into_iter()
        .collect(),
    };
    let marketplaces = [(String::from("wide"), PathBuf::from("/marketplaces/wide"))];
    let located = Located {
        name: "open",
        marketplaces: &marketplaces,
        unknown: String::from("unknown"),
    };
    let wide = approved(Any);
    let Opening::Launch(open) = admitted(
        admit(&offerings, "open", &|_: &str| Ok(wide.clone())),
        &located,
    ) else {
        panic!("a plugin approved for any origin is launched");
    };
    assert_eq!(open.plugin.grant.fetch, Origins::Any);
    let narrow = approved(Listed(vec![String::from("https://a.example")]));
    assert!(matches!(
        admitted(
            admit(&offerings, "open", &|_: &str| Ok(narrow.clone())),
            &located
        ),
        Opening::Approval(_)
    ));
}

fn bounded(record: &Record) -> Opening {
    declaring(
        br#"{"plugins": [{"name": "large", "entry": "large.ts", "capabilities": {"memory": 256, "response": 16}}]}"#,
        record,
    )
}

fn declaring(manifest: &[u8], record: &Record) -> Opening {
    let parsed = Manifest::parse(manifest).expect("a valid manifest");
    let offerings = [Offering {
        name: "bounds",
        manifest: Some(&parsed),
        refusal: None,
    }];
    let read = |_: &str| Ok(record.clone());
    let marketplaces = [(
        String::from("bounds"),
        PathBuf::from("/marketplaces/bounds"),
    )];
    let located = Located {
        name: "large",
        marketplaces: &marketplaces,
        unknown: String::from("unknown"),
    };
    admitted(admit(&offerings, "large", &read), &located)
}

#[test]
fn an_approved_raise_of_the_bounds_reaches_the_grant_in_bytes_and_an_unapproved_one_is_withheld() {
    let Opening::Approval(approval) = bounded(&Record::default()) else {
        panic!("the raised bounds wait for approval");
    };
    assert_eq!(
        approval.text,
        [
            "Marketplace bounds declares access that needs your approval:",
            "  large",
            "    memory: up to 256 MiB",
            "    response: fetch responses up to 16 MiB",
        ]
    );
    let lower = Record {
        plugins: [(
            String::from("large"),
            Approved {
                capabilities: Capabilities {
                    memory: Some(128),
                    response: Some(16),
                    ..Capabilities::default()
                },
                ..Approved::default()
            },
        )]
        .into(),
    };
    assert!(matches!(bounded(&lower), Opening::Approval(_)));
    let approved = Record {
        plugins: [(
            String::from("large"),
            Approved {
                capabilities: Capabilities {
                    memory: Some(256),
                    response: Some(16),
                    ..Capabilities::default()
                },
                ..Approved::default()
            },
        )]
        .into(),
    };
    let Opening::Launch(launch) = bounded(&approved) else {
        panic!("the approved bounds launch");
    };
    assert_eq!(launch.plugin.grant.memory, Some(256 * 1024 * 1024));
    assert_eq!(launch.plugin.grant.response, Some(16 * 1024 * 1024));
}

#[test]
fn a_lowered_memory_bound_launches_without_approval_and_keeps_the_default_response_bound() {
    let Opening::Launch(launch) = declaring(
        br#"{"plugins": [{"name": "large", "entry": "large.ts", "capabilities": {"memory": 8}}]}"#,
        &Record::default(),
    ) else {
        panic!("a lowered bound needs no approval");
    };
    assert_eq!(launch.plugin.grant.memory, Some(8 * 1024 * 1024));
    assert_eq!(launch.plugin.grant.response, None);
}

#[test]
fn the_approved_storage_bounds_reach_the_plugin_in_bytes() {
    use tx_market::{approval::Approved, manifest::Capabilities};

    let record = Record {
        plugins: [(
            String::from("large"),
            Approved {
                capabilities: Capabilities {
                    storage: true,
                    storage_value: Some(128),
                    storage_total: Some(512),
                    ..Capabilities::default()
                },
                ..Approved::default()
            },
        )]
        .into(),
    };
    let Opening::Launch(launch) = declaring(
        br#"{"plugins": [{"name": "large", "entry": "large.ts", "capabilities": {"storage":{"value":128,"total":512}}}]}"#,
        &record,
    ) else {
        panic!("the approved bounds launch");
    };
    assert_eq!(launch.plugin.grant.storage_bounds.value, 128 * 1024 * 1024);
    assert_eq!(launch.plugin.grant.storage_bounds.total, 512 * 1024 * 1024);
}
