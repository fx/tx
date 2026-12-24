use tx_market::{
    catalog::Catalog,
    compatibility::{self, Compatibility},
    launch::{self, Found, Offering, Resolution},
    manifest::{MANIFEST, Manifest},
};

use crate::support::{Sandbox, VERSION};

fn parsed(text: &str) -> Manifest {
    Manifest::parse(text.as_bytes()).expect("a valid manifest")
}

fn names(found: &[Found<'_>]) -> Vec<(usize, String)> {
    found
        .iter()
        .map(|found| (found.marketplace, found.plugin.name.clone()))
        .collect()
}

fn named(found: Option<Found<'_>>) -> Option<(usize, String)> {
    found.map(|found| (found.marketplace, found.plugin.name.clone()))
}

#[test]
fn the_first_claim_that_owns_its_name_has_the_home_screen() {
    let refused = parsed(
        r#"{"plugins": [{"name": "old", "entry": "o.ts", "home": true}, {"name": "launcher", "entry": "l.ts"}]}"#,
    );
    let alpha = parsed(
        r#"{"plugins": [{"name": "notes", "entry": "n.ts"}, {"name": "launcher", "entry": "l.ts", "home": true}, {"name": "second", "entry": "s.ts", "home": true}]}"#,
    );
    let beta = parsed(
        r#"{"plugins": [{"name": "notes", "entry": "n.ts", "home": true}, {"name": "menu", "entry": "m.ts", "home": true}]}"#,
    );
    let offerings = [
        Offering {
            name: "aaa",
            manifest: Some(&refused),
            refusal: Some("marketplace aaa requires tx >=9"),
        },
        Offering {
            name: "broken",
            manifest: None,
            refusal: Some("invalid manifest .tx/config.json: expected an object"),
        },
        Offering {
            name: "alpha",
            manifest: Some(&alpha),
            refusal: None,
        },
        Offering {
            name: "beta",
            manifest: Some(&beta),
            refusal: None,
        },
    ];
    let claims = launch::claims(&offerings);
    assert_eq!(named(claims.home), Some((2, String::from("launcher"))));
    assert_eq!(
        names(&claims.lost),
        [
            (2, String::from("second")),
            (3, String::from("notes")),
            (3, String::from("menu")),
        ]
    );
    assert_eq!(
        names(&launch::owners(&offerings)),
        [
            (2, String::from("notes")),
            (2, String::from("launcher")),
            (2, String::from("second")),
            (3, String::from("menu")),
        ]
    );
    let hidden_first = [offerings[3], offerings[2]];
    let claims = launch::claims(&hidden_first);
    assert_eq!(named(claims.home), Some((0, String::from("notes"))));
    assert_eq!(
        launch::claims(&[offerings[0], offerings[1]]),
        launch::Claims::default()
    );
}

#[test]
fn a_name_resolves_to_its_owner_a_withheld_plugin_or_an_incompatible_marketplace() {
    let refused = parsed(
        r#"{"plugins": [{"name": "notes", "entry": "n.ts"}, {"name": "ancient", "entry": "a.ts"}]}"#,
    );
    let tools = parsed(
        r#"{"plugins": [{"name": "notes", "entry": "n.ts"}, {"name": "clip", "entry": "c.ts", "capabilities": {"clipboard": true}}]}"#,
    );
    let offerings = [
        Offering {
            name: "aaa",
            manifest: Some(&refused),
            refusal: Some("too new"),
        },
        Offering {
            name: "broken",
            manifest: None,
            refusal: Some("invalid manifest .tx/config.json: expected an object"),
        },
        Offering {
            name: "tools",
            manifest: Some(&tools),
            refusal: None,
        },
    ];
    assert_eq!(
        launch::resolve(&offerings, "notes"),
        Resolution::Owned(Found {
            marketplace: 2,
            plugin: &tools.plugins[0],
        })
    );
    assert_eq!(
        launch::resolve(&offerings, "clip"),
        Resolution::Owned(Found {
            marketplace: 2,
            plugin: &tools.plugins[1],
        })
    );
    assert_eq!(
        launch::resolve(&offerings, "ancient"),
        Resolution::Incompatible {
            marketplace: 0,
            reason: "too new",
        }
    );
    assert_eq!(launch::resolve(&offerings, "absent"), Resolution::Unknown);
    assert_eq!(
        launch::unknown(&offerings, "unknown plugin \"absent\""),
        "unknown plugin \"absent\"; marketplace broken is broken and may offer it: invalid manifest .tx/config.json: expected an object"
    );
    assert_eq!(
        launch::unknown(&[offerings[0], offerings[2]], "unknown plugin \"absent\""),
        "unknown plugin \"absent\""
    );
}

fn add(sandbox: &Sandbox, name: &str, plugins: &str) {
    sandbox.directory(
        &format!("work/{name}"),
        &[
            (MANIFEST, &format!(r#"{{"plugins": [{plugins}]}}"#)),
            ("index.ts", ""),
        ],
    );
    let outcome = sandbox.run(&["add", name]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

#[test]
fn the_listing_reports_the_home_screen_and_the_claims_that_lost_to_it() {
    let sandbox = Sandbox::new();
    add(
        &sandbox,
        "beta",
        r#"{"name": "menu", "entry": "index.ts", "home": true}, {"name": "launcher", "entry": "index.ts", "home": true}"#,
    );
    add(
        &sandbox,
        "alpha",
        r#"{"name": "launcher", "entry": "index.ts", "home": true, "description": "Pick a plugin"}"#,
    );
    let listing = sandbox.run(&["list"]);
    let lines: Vec<_> = listing.out.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "  launcher - Pick a plugin (has the home screen)",
            lines[1],
            "  menu (its home screen claim lost to marketplace alpha's launcher)",
            "  launcher (hidden by marketplace alpha's) (its home screen claim lost to marketplace alpha's launcher)",
        ]
    );
    let catalog = Catalog::read(&sandbox.store(), &sandbox.environment(), VERSION)
        .expect("the catalog is read");
    assert_eq!(catalog.marketplaces[0].path, sandbox.store().path("alpha"));
    assert_eq!(
        named(catalog.claims().home),
        Some((0, String::from("launcher")))
    );
}

#[test]
fn a_claim_that_owns_no_name_has_no_effect() {
    let sandbox = Sandbox::new();
    add(
        &sandbox,
        "alpha",
        r#"{"name": "notes", "entry": "index.ts"}"#,
    );
    add(
        &sandbox,
        "beta",
        r#"{"name": "notes", "entry": "index.ts", "home": true}"#,
    );
    let listing = sandbox.run(&["list"]);
    assert!(
        listing.out.ends_with(
            "  notes (hidden by marketplace alpha's) (its home screen claim has no effect: it does not own its name)\n"
        ),
        "{listing:?}"
    );
}

#[test]
fn a_deployed_marketplace_is_refused_without_naming_a_remedy_the_web_lacks() {
    let newer = parsed(r#"{"tx": ">=9.0.0", "plugins": [{"name": "notes", "entry": "n.ts"}]}"#);
    assert_eq!(
        compatibility::deployed("tools", &newer, "3.2.0"),
        Compatibility::Refused(String::from(
            "marketplace tools requires tx >=9.0.0, but this is tx 3.2.0; the deployment must offer a version of it that supports this tx"
        ))
    );
    let open = parsed(r#"{"tx": "^3.0.0", "plugins": [{"name": "notes", "entry": "n.ts"}]}"#);
    assert_eq!(
        compatibility::deployed("tools", &open, "3.2.0"),
        Compatibility::Compatible
    );
    let any = parsed(r#"{"plugins": [{"name": "notes", "entry": "n.ts"}]}"#);
    assert_eq!(
        compatibility::deployed("tools", &any, "not a version"),
        Compatibility::Compatible
    );
}

#[test]
fn a_claim_without_an_entry_claims_nothing_and_the_next_one_wins() {
    let sandbox = Sandbox::new();
    add(
        &sandbox,
        "alpha",
        r#"{"name": "clock", "web": "index.ts", "home": true}"#,
    );
    let claimed = || {
        let catalog = Catalog::read(&sandbox.store(), &sandbox.environment(), VERSION)
            .expect("the catalog is read");
        named(catalog.claims().home)
    };
    assert_eq!(claimed(), None);
    add(
        &sandbox,
        "beta",
        r#"{"name": "menu", "entry": "index.ts", "home": true}"#,
    );
    assert_eq!(claimed(), Some((1, String::from("menu"))));
    let listing = sandbox.run(&["list"]);
    let lines: Vec<_> = listing.out.lines().collect();
    assert_eq!(
        (lines[1], lines[3]),
        (
            "  clock (its home screen claim has no effect: it declares no entry)",
            "  menu (has the home screen)"
        )
    );
}
