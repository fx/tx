use tx_market::{
    approval::{self, Admission, Request},
    catalog::Catalog,
    git::Environment,
    launch,
    store::Store,
};
use tx_plugin::PluginInfo;
use tx_ui::{Approval, Directory, Located, Opening, admitted, refusal};

use crate::VERSION;

pub fn catalog(environment: &Environment) -> Result<Catalog, String> {
    let store = Store::locate(environment)?;
    Catalog::read(&store, environment, VERSION)
}

pub fn unknown(catalog: &Catalog, name: &str) -> String {
    launch::unknown(
        &catalog.offerings(),
        &format!(
            "unknown command {name:?}; run tx --help to list the host commands and the installed plugins"
        ),
    )
}

pub fn withheld(name: &str, marketplace: &str) -> String {
    format!(
        "plugin {name} of marketplace {marketplace} is withheld until approved: approve it with `{}`, or remove the marketplace with `tx marketplace remove {marketplace}`",
        approval::approve_with(marketplace),
    )
}

pub fn admission(environment: &Environment, catalog: &Catalog, name: &str) -> Opening {
    let records = |marketplace: &str| {
        Store::locate(environment)?
            .approved(marketplace)
            .map_err(|message| {
                format!("cannot read the approvals of marketplace {marketplace}: {message}")
            })
    };
    let marketplaces: Vec<_> = catalog
        .marketplaces
        .iter()
        .map(|marketplace| (marketplace.name.clone(), marketplace.path.clone()))
        .collect();
    let offerings = catalog.offerings();
    let admission: Admission<'_> = approval::admit(&offerings, name, &records);
    admitted(
        admission,
        &Located {
            name,
            marketplaces: &marketplaces,
            unknown: unknown(catalog, name),
        },
    )
}

pub fn plugins(environment: &Environment) -> Vec<PluginInfo> {
    let Ok(catalog) = catalog(environment) else {
        return Vec::new();
    };
    launch::owners(&catalog.offerings())
        .into_iter()
        .map(|found| PluginInfo {
            name: found.plugin.name.clone(),
            marketplace: catalog.marketplaces[found.marketplace].name.clone(),
            description: found.plugin.description.clone(),
            entry: found.plugin.entry.is_some(),
        })
        .collect()
}

pub struct Catalogued(pub Environment);

impl Directory for Catalogued {
    fn open(&self, name: &str) -> Opening {
        match catalog(&self.0) {
            Ok(catalog) => admission(&self.0, &catalog, name),
            Err(message) => refusal(name, message),
        }
    }

    fn approve(&self, approval: &Approval) -> Result<(), String> {
        let request = Request::from_value(&approval.request)?;
        let store = Store::locate(&self.0)?;
        if !store.contains(&approval.marketplace) {
            return Err(format!(
                "marketplace {} is no longer installed, so nothing was approved",
                approval.marketplace
            ));
        }
        request.apply(
            &|marketplace| store.approved(marketplace),
            &mut |marketplace, record| store.approve(marketplace, record),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;
    use tx_market::{approval::Record, git::Environment};
    use tx_plugin::{Grant, Origins, PluginInfo, Value};
    use tx_ui::{Approval, Directory, Launch, Opening};

    use super::{Catalogued, plugins};

    struct Data(TempDir);

    impl Data {
        fn new(manifest: &str) -> Self {
            let data = Self(tempfile::tempdir().expect("a data directory"));
            let root = data.0.path().join("tx/marketplaces/tools/.tx");
            fs::create_dir_all(&root).expect("the marketplace");
            fs::write(root.join("config.json"), manifest).expect("the manifest");
            fs::write(root.join("../index.ts"), "").expect("the entry");
            data
        }

        fn environment(&self) -> Environment {
            Environment::default().with("XDG_DATA_HOME", self.0.path())
        }
    }

    const MANIFEST: &str = r#"{"plugins": [
        {"name": "fetcher", "entry": "index.ts", "description": "Fetches", "capabilities": {"fetch": ["https://api.example.com"]}},
        {"name": "provider", "entry": "index.ts", "provides": {"version": "1.0.0"}, "capabilities": {"exec": ["git"]}},
        {"name": "user", "entry": "index.ts", "uses": {"provider": "^1.0.0"}},
        {"name": "orphan", "entry": "index.ts", "uses": {"missing": "^1.0.0"}},
        {"name": "clock", "web": "index.ts"}
    ]}"#;

    fn refused(opening: &Opening) -> String {
        match opening {
            Opening::Refused { failure, .. } => failure.message.clone(),
            Opening::Launch(_) | Opening::Approval(_) => String::new(),
        }
    }

    fn approval_of(opening: Opening) -> Option<Approval> {
        match opening {
            Opening::Approval(approval) => Some(approval),
            Opening::Launch(_) | Opening::Refused { .. } => None,
        }
    }

    fn launch_of(opening: Opening) -> Option<Launch> {
        match opening {
            Opening::Launch(launch) => Some(launch),
            Opening::Approval(_) | Opening::Refused { .. } => None,
        }
    }

    #[test]
    fn a_withheld_plugin_opens_as_its_approval_and_runs_once_approved() {
        let data = Data::new(MANIFEST);
        let directory = Catalogued(data.environment());
        assert_eq!(refused(&directory.open("fetcher")), "");
        assert!(launch_of(directory.open("fetcher")).is_none());
        let approval = approval_of(directory.open("fetcher")).expect("fetcher is withheld");
        assert_eq!(approval.marketplace, "tools");
        assert_eq!(
            approval.text[0],
            "Marketplace tools declares access that needs your approval:"
        );
        assert_eq!(directory.approve(&approval), Ok(()));
        assert!(approval_of(directory.open("fetcher")).is_none());
        let launched = launch_of(directory.open("fetcher")).expect("fetcher runs");
        assert_eq!(
            launched.plugin.grant,
            Grant {
                fetch: Origins::Listed(vec![String::from("https://api.example.com")]),
                ..Grant::default()
            }
        );
        let user = launch_of(directory.open("user")).expect("user runs");
        assert_eq!(user.plugin.grant.uses, [String::from("provider")]);
        let provider = &user.plugin.uses["provider"];
        assert_eq!(
            (
                provider.identity.marketplace.as_str(),
                provider.identity.plugin.as_str(),
                provider.provides,
                provider.grant.exec.as_slice(),
            ),
            ("tools", "provider", true, &[String::from("git")][..])
        );
        assert_eq!(
            refused(&directory.open("orphan")),
            "plugin orphan of marketplace tools cannot run: it uses missing ^1.0.0, but no installed plugin is named missing; install a marketplace whose missing provides a version in ^1.0.0"
        );
        assert!(refused(&directory.open("nosuch")).starts_with("unknown command \"nosuch\""));
        assert_eq!(
            plugins(&data.environment()),
            [
                PluginInfo {
                    name: String::from("fetcher"),
                    marketplace: String::from("tools"),
                    description: Some(String::from("Fetches")),
                    entry: true,
                },
                PluginInfo {
                    name: String::from("provider"),
                    marketplace: String::from("tools"),
                    description: None,
                    entry: true,
                },
                PluginInfo {
                    name: String::from("user"),
                    marketplace: String::from("tools"),
                    description: None,
                    entry: true,
                },
                PluginInfo {
                    name: String::from("orphan"),
                    marketplace: String::from("tools"),
                    description: None,
                    entry: true,
                },
                PluginInfo {
                    name: String::from("clock"),
                    marketplace: String::from("tools"),
                    description: None,
                    entry: false,
                },
            ]
        );
    }

    #[test]
    fn a_raised_bound_is_withheld_until_approved_and_then_reaches_the_grant() {
        let data = Data::new(
            r#"{"plugins": [
                {"name": "large", "entry": "index.ts", "capabilities": {"memory": 512, "response": 32}},
                {"name": "small", "entry": "index.ts", "capabilities": {"memory": 16, "response": 2}}
            ]}"#,
        );
        let directory = Catalogued(data.environment());
        let small = launch_of(directory.open("small")).expect("a lowered bound needs no approval");
        assert_eq!(
            (small.plugin.grant.memory, small.plugin.grant.response),
            (Some(16 * 1024 * 1024), Some(2 * 1024 * 1024))
        );
        assert!(launch_of(directory.open("large")).is_none());
        let approval = approval_of(directory.open("large")).expect("large is withheld");
        assert_eq!(
            approval.text[1..],
            [
                "  large",
                "    memory: up to 512 MiB",
                "    response: fetch responses up to 32 MiB",
            ]
        );
        assert_eq!(directory.approve(&approval), Ok(()));
        let large = launch_of(directory.open("large")).expect("large runs");
        assert_eq!(
            large.plugin.grant,
            Grant {
                memory: Some(512 * 1024 * 1024),
                response: Some(32 * 1024 * 1024),
                ..Grant::default()
            }
        );
    }

    #[test]
    fn a_held_browser_module_leaves_its_screen_open_and_is_approved_with_what_asks() {
        let data = Data::new(
            r#"{"plugins": [
                {"name": "notes", "entry": "index.ts", "web": "index.ts", "webUses": {"widgets": "^1.0.0"}},
                {"name": "store", "entry": "index.ts", "capabilities": {"storage": true}},
                {"name": "widgets", "web": "index.ts", "provides": {"version": "1.0.0"}}
            ]}"#,
        );
        let directory = Catalogued(data.environment());
        assert!(launch_of(directory.open("notes")).is_some());
        let approval = approval_of(directory.open("store")).expect("store is withheld");
        assert_eq!(
            approval.text[1..3],
            [
                "  notes",
                "    its browser module uses widgets ^1.0.0 of marketplace tools, which reaches nothing outside itself",
            ]
        );
        assert_eq!(directory.approve(&approval), Ok(()));
        let written = fs::read(data.0.path().join("tx/approvals/tools.json")).expect("the record");
        let record = Record::parse(&written).expect("a record");
        assert_eq!(
            record.plugins["notes"].web_uses["widgets"].marketplace,
            "tools"
        );
        assert!(launch_of(directory.open("notes")).is_some());
    }

    #[test]
    fn an_approval_that_cannot_be_recorded_or_read_is_reported() {
        let data = Data::new(MANIFEST);
        let directory = Catalogued(data.environment());
        let mut approval = approval_of(directory.open("fetcher")).expect("fetcher is withheld");
        let shown = approval.request.clone();
        approval.request = Value::Null;
        assert!(directory.approve(&approval).is_err());
        approval.request = shown;
        let approvals = data.0.path().join("tx/approvals");
        fs::create_dir_all(&approvals).expect("the approvals");
        fs::write(approvals.join("tools.json"), "{").expect("a broken record");
        assert!(
            refused(&directory.open("fetcher"))
                .starts_with("cannot read the approvals of marketplace tools: ")
        );
        assert!(
            directory
                .approve(&approval)
                .is_err_and(|message| message.contains("is not an approval record"))
        );
        assert_eq!(
            fs::read_to_string(approvals.join("tools.json")).expect("the record"),
            "{"
        );
        fs::remove_dir_all(data.0.path().join("tx/marketplaces/tools")).expect("removed");
        assert_eq!(
            directory.approve(&approval),
            Err(String::from(
                "marketplace tools is no longer installed, so nothing was approved"
            ))
        );
        let nowhere = Catalogued(Environment::default());
        assert!(refused(&nowhere.open("fetcher")).starts_with("cannot locate the data directory"));
        assert!(nowhere.approve(&approval).is_err());
        assert_eq!(plugins(&Environment::default()), []);
    }
}
