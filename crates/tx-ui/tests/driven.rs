use std::{
    collections::VecDeque,
    fs,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tempfile::TempDir;
use tx_plugin::{Desktop, Grant, Identity, Limits, Plugin, block_on};
use tx_ui::{
    Approval, Clock, Directory, First, Home, Inbox, Key, Launch, Message, Modifier, Modifiers,
    Opening, Press, Recorded, Sessions, Size, Start, Update, Waited, Waiting, press, serve,
};

const SIZE: Size = Size {
    columns: 80,
    rows: 6,
};

const LINK: &str = "https://example.com/linked";

const SOURCE: &str = r#"const log: string[] = [];
const tries = (label: string, act: () => void): void => {
  try {
    act();
    log.push(`${label}: done`);
  } catch (error) {
    log.push(`${label}: ${(error as Error).message}`);
  }
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      ...log.slice(-3).map((text) => ({ type: "text", text })),
      { type: "text", text: "link", href: "https://example.com/linked", focus: true },
    ],
  }),
  key: (key: Key) => {
    if (key.key === "c") {
      tries("copy", () => tx.clipboard.write("hello"));
      tries("open", () => tx.browse("https://example.com/"));
      tries("again", () => tx.browse("https://example.com/again"));
    }
  },
  paste: (text: string) => {
    log.push(`pasted ${text}`);
  },
});
"#;

#[derive(Clone, Default)]
struct Manual(Arc<AtomicU64>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

struct Market(TempDir);

impl Market {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::write(directory.path().join("index.ts"), SOURCE).expect("the entry is written");
        Self(directory)
    }

    fn launch(&self, granted: bool) -> Launch {
        Launch {
            plugin: Plugin {
                identity: Identity {
                    marketplace: String::from("tools"),
                    plugin: String::from("effects"),
                },
                marketplace: self.0.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant: Grant {
                    browse: granted,
                    clipboard: granted,
                    ..Grant::default()
                },
                ..Plugin::default()
            },
            name: String::from("effects"),
            args: Vec::new(),
        }
    }
}

struct Served(Launch);

impl Directory for Served {
    fn open(&self, _: &str) -> Opening {
        Opening::Launch(self.0.clone())
    }

    fn approve(&self, _: &Approval) -> Result<(), String> {
        Ok(())
    }
}

struct Scripted(VecDeque<Waited>);

impl Inbox for Scripted {
    fn wait(&mut self, _: Option<Duration>) -> Waiting<'_> {
        Box::pin(std::future::ready(
            self.0.pop_front().unwrap_or(Waited::Closed),
        ))
    }
}

fn key(name: &str) -> Waited {
    let pressed = press(name, None, Modifiers::default()).expect("a key the table knows");
    Waited::Message(Message::Press(pressed))
}

fn enter_seeing(address: &str) -> Waited {
    Waited::Message(Message::Press(Press::Key(Key {
        key: String::from("enter"),
        char: None,
        modifiers: Modifiers::default(),
        seen: Some(address.to_owned()),
    })))
}

fn served(launch: &Launch, driven: bool, waited: Vec<Waited>) -> Vec<Update> {
    let clock = Manual::default();
    let desktop = Desktop::new("3.0.0-test", Limits::default()).timing(Arc::new(clock.clone()));
    let sessions = block_on(Sessions::start(
        desktop,
        Start {
            home: Home::Unclaimed,
            first: First::Plugin(launch.clone()),
            driven,
        },
        Rc::new(clock),
        Box::new(Served(launch.clone())),
        SIZE,
    ));
    let mut updates = Vec::new();
    block_on(serve(
        sessions,
        &mut Scripted(VecDeque::from(waited)),
        &mut |update: Update| {
            updates.push(update);
            true
        },
    ));
    updates
}

fn recorded(updates: &[Update]) -> Vec<Recorded> {
    updates
        .iter()
        .flat_map(|update| update.recorded.iter().cloned())
        .collect()
}

fn handed(updates: &[Update]) -> (Vec<String>, Vec<String>) {
    let copied = updates
        .iter()
        .filter_map(|update| update.clipboard.clone())
        .collect();
    let opened = updates
        .iter()
        .flat_map(|update| update.open.iter().cloned())
        .collect();
    (copied, opened)
}

fn shown(updates: &[Update]) -> Vec<String> {
    updates.last().expect("an update").frame.text()[..4].to_vec()
}

#[test]
fn a_driven_run_records_a_permitted_write_and_address_in_order_and_hands_nothing_on() {
    let market = Market::new();
    let updates = served(&market.launch(true), true, vec![key("c")]);
    assert_eq!(
        recorded(&updates),
        [
            Recorded::Clipboard(String::from("hello")),
            Recorded::Open(String::from("https://example.com/")),
        ]
    );
    assert_eq!(handed(&updates), (Vec::new(), Vec::new()));
    let lines = shown(&updates);
    assert_eq!(lines[0], "copy: done");
    assert_eq!(lines[1], "open: done");
    assert!(
        lines[2].starts_with("again: tx.browse is refused: one address is opened for each key"),
        "{lines:?}"
    );
}

#[test]
fn a_window_hands_the_same_effects_to_the_platform_and_records_nothing() {
    let market = Market::new();
    let updates = served(&market.launch(true), false, vec![key("c")]);
    assert_eq!(recorded(&updates), Vec::new());
    assert_eq!(
        handed(&updates),
        (
            vec![String::from("hello")],
            vec![String::from("https://example.com/")]
        )
    );
}

#[test]
fn a_driven_run_refuses_what_was_not_approved_as_a_window_does() {
    let market = Market::new();
    let updates = served(&market.launch(false), true, vec![key("c")]);
    assert_eq!(recorded(&updates), Vec::new());
    let lines = shown(&updates);
    assert!(
        lines[0].starts_with(
            "copy: tx.clipboard is refused: the plugin has not declared the clipboard"
        ),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("open: tx.browse is refused: the plugin has not declared the browse"),
        "{lines:?}"
    );
}

#[test]
fn enter_on_a_focused_link_is_recorded_only_when_the_address_was_shown() {
    let market = Market::new();
    let updates = served(
        &market.launch(false),
        true,
        vec![
            enter_seeing("https://example.com/other"),
            enter_seeing(LINK),
        ],
    );
    assert_eq!(recorded(&updates), [Recorded::Open(String::from(LINK))]);
    assert_eq!(handed(&updates), (Vec::new(), Vec::new()));
}

#[test]
fn a_paste_shortcut_that_reaches_the_sessions_unread_delivers_nothing() {
    let market = Market::new();
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    let shortcut = press("v", Some("v"), ctrl).expect("the paste shortcut");
    assert_eq!(shortcut, Press::Pasting);
    let updates = served(
        &market.launch(true),
        true,
        vec![
            Waited::Message(Message::Press(shortcut)),
            Waited::Message(Message::Press(Press::Paste(String::from("given")))),
        ],
    );
    assert!(updates.iter().filter(|update| update.answered).count() >= 2);
    assert_eq!(shown(&updates)[0], "pasted given");
    assert_eq!(shown(&updates)[1], "link");
}
