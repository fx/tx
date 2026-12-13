use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use tx_plugin::{Desktop, Limits, Plugin, block_on};
use tx_ui::{
    Assets, Clock, Launch, Modifiers, Rect, Request, Session, Size, Source, Theme, Variable, load,
    press,
};

const SIZE: Size = Size {
    columns: 60,
    rows: 24,
};

fn demo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo")
}

#[derive(Clone, Default)]
struct Manual(Rc<Cell<Duration>>);

impl Clock for Manual {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

fn open() -> Session<Desktop> {
    block_on(Session::open(
        Desktop::new("3.0.0-test", Limits::default()),
        Launch {
            plugin: Plugin {
                marketplace: demo(),
                entry: String::from("index.ts"),
            },
            name: String::from("demo"),
            args: Vec::new(),
        },
        Rc::new(Manual::default()),
        SIZE,
    ))
}

#[test]
fn the_demonstration_plugin_draws_every_kind_of_node() {
    let session = open();
    assert_eq!(session.failure(), None);
    assert_eq!(
        session.frame().text()[..11],
        [
            "┌─tasks──────────────────────────────────────┐",
            "│> [x] describe a screen as a tree of nodes  │",
            "│  [x] lay it out in cells                   │",
            "│  [x] measure 漢字 and emoji 🎉 as two cells│",
            "│  [x] reload the plugin on screen           │",
            "│  [x] draw vector and raster images         │",
            "│  [x] resolve theme variables               │",
            "│  [ ] run on the web                        │",
            "└────────────────────────────────────────────┘",
            "",
            "┌─progress (svg)────────────────┐  ┌─asset (png)─┐",
        ]
    );
    let areas: Vec<Rect> = session
        .frame()
        .images()
        .iter()
        .map(|placement| placement.area)
        .collect();
    assert_eq!(
        areas,
        [
            Rect {
                x: 1,
                y: 11,
                width: 31,
                height: 5,
            },
            Rect {
                x: 36,
                y: 11,
                width: 10,
                height: 5,
            },
        ]
    );
    assert_eq!(
        session.frame().images()[1].source,
        Source::Asset(String::from("assets/disc.png"))
    );
}

#[test]
fn the_demonstration_plugin_images_load() {
    let session = open();
    let assets = Assets::new(&demo(), "index.ts");
    for placement in session.frame().images() {
        let picture = load(&assets, &Request::new(placement.source.clone(), 62, 40));
        assert!(picture.is_ok(), "{picture:?}");
    }
}

#[test]
fn the_demonstration_plugin_follows_its_keys() {
    let mut session = open();
    for name in ["down", "space"] {
        block_on(session.press(&press(name, None, Modifiers::default()).expect("a known key")));
    }
    let text = session.frame().text();
    assert_eq!(text[2], "│> [ ] lay it out in cells                   │");
    assert_eq!(text[18], "5/7 done  key: space  60x24");
}

#[test]
fn the_demonstration_plugin_names_roles_for_the_theme_to_draw() {
    let session = open();
    let theme = Theme::DEFAULT;
    let ink = |column: u16, row: u16| session.frame().cell(column, row).map(|cell| cell.ink);
    assert_eq!(ink(0, 0), Some(theme.paint(Variable::Chrome, None)));
    assert_eq!(ink(1, 1), Some(theme.paint(Variable::Cursor, None)));
    assert_eq!(ink(42, 1), Some(theme.paint(Variable::Cursor, None)));
    assert_eq!(ink(43, 1), Some(theme.canvas()));
    assert_eq!(ink(3, 2), Some(theme.paint(Variable::Muted, None)));
    assert_eq!(ink(3, 7), Some(theme.paint(Variable::Content, None)));
    assert_eq!(ink(0, 18), Some(theme.paint(Variable::Strong, None)));
    assert_eq!(ink(0, 20), Some(theme.paint(Variable::Chrome, None)));
}
