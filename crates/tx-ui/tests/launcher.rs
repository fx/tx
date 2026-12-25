use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, mpsc},
    time::Duration,
};

use tx_plugin::{Desktop, Grant, Limits, Plugin, PluginInfo, block_on};
use tx_ui::{Clock, Launch, Session, Size};

const PATIENCE: Duration = Duration::from_secs(60);

struct Still;

impl Clock for Still {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

fn listed() -> Vec<PluginInfo> {
    vec![PluginInfo {
        name: String::from("notes"),
        marketplace: String::from("tools"),
        description: Some(String::from("Keeps notes")),
        entry: true,
    }]
}

fn opened(plugins: bool) -> (Session<Desktop>, mpsc::Receiver<()>) {
    let (wake, woken) = mpsc::channel();
    let engine = Desktop::new("3.4.0", Limits::default()).serving(
        Some(Arc::new(move || {
            let _ = wake.send(());
        })),
        Arc::new(listed),
    );
    let session = block_on(Session::open(
        engine,
        Launch {
            plugin: Plugin {
                marketplace: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."),
                entry: Some(String::from("plugins/launcher/index.ts")),
                grant: Grant {
                    plugins,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("launcher"),
            args: Vec::new(),
        },
        Rc::new(Still),
        Size {
            columns: 80,
            rows: 4,
        },
    ));
    (session, woken)
}

#[test]
fn the_launcher_says_that_it_is_listing_until_the_list_arrives() {
    let (mut session, woken) = opened(true);
    assert_eq!(
        session.frame().text(),
        ["Listing the installed plugins", "", "", ""]
    );
    woken.recv_timeout(PATIENCE).expect("the list arrives");
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(
        session.frame().text()[..2],
        ["╔═ Plugins ══════════╗", "║ notes  Keeps notes ║"]
    );
}

#[test]
fn the_launcher_shows_why_the_plugins_cannot_be_listed() {
    let (mut session, _woken) = opened(false);
    block_on(session.resume());
    block_on(session.describe());
    assert_eq!(session.failure(), None);
    assert_eq!(
        session.frame().text(),
        [
            "The installed plugins cannot be listed.",
            "Error: tx.plugins is refused: the plugin has not declared the plugins capability",
            "",
            ""
        ]
    );
}
