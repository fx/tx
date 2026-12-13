use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use tx_market::{
    approval::{Admission, Record, admit},
    launch::Offering,
    manifest::Manifest,
};
use tx_plugin::Plugin;
use tx_ui::{Located, Opening, admitted};

const DEEP: usize = 30;

const SMALL: &str = r#"deep/user /marketplaces/deep user.ts provides=false grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p0a", "p0b"] } (p0a=deep/p0a /marketplaces/deep p0a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p1a", "p1b"] } (p1a=deep/p1a /marketplaces/deep p1a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p2a", "p2b"] } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: ["git"], plugins: false, uses: [] } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: ["https://example.com"], exec: [], plugins: false, uses: [] } ()) p1b=deep/p1b /marketplaces/deep p1b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p2a", "p2b"] } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: ["git"], plugins: false, uses: [] } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: ["https://example.com"], exec: [], plugins: false, uses: [] } ())) p0b=deep/p0b /marketplaces/deep p0b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p1a", "p1b"] } (p1a=deep/p1a /marketplaces/deep p1a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p2a", "p2b"] } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: ["git"], plugins: false, uses: [] } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: ["https://example.com"], exec: [], plugins: false, uses: [] } ()) p1b=deep/p1b /marketplaces/deep p1b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: [], plugins: false, uses: ["p2a", "p2b"] } (p2a=deep/p2a /marketplaces/deep p2a.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: [], exec: ["git"], plugins: false, uses: [] } () p2b=deep/p2b /marketplaces/deep p2b.ts provides=true grant=Grant { clipboard: false, storage: None, fetch: ["https://example.com"], exec: [], plugins: false, uses: [] } ())))"#;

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
        plugin.entry,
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
