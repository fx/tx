use std::{
    num::NonZero,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use rodio::mixer::mixer;
use tx_plugin::{
    Closer, Desktop, Grant, Limits, Lost, Opened, Plugin, Speaker, Speakers, block_on,
};
use tx_ui::{Launch, Modifiers, Session, Size, Steady, press};

const SIZE: Size = Size {
    columns: 60,
    rows: 12,
};

fn demo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/demo")
}

struct Unplugged;

impl Speaker for Unplugged {
    fn open(&self, _: Lost, _: Closer) -> Result<Opened, String> {
        Err(String::from("no default output device"))
    }
}

struct Stopping(Arc<AtomicBool>);

impl Drop for Stopping {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Heard(Arc<AtomicBool>);

impl Speaker for Heard {
    fn open(&self, _: Lost, _: Closer) -> Result<Opened, String> {
        let rate = NonZero::new(8000).expect("a rate");
        let (mixer, mut source) = mixer(NonZero::<u16>::MIN, rate);
        let done = Arc::new(AtomicBool::new(false));
        let pulling = Arc::clone(&done);
        let heard = Arc::clone(&self.0);
        thread::spawn(move || {
            while !pulling.load(Ordering::SeqCst) {
                for sample in (&mut source).take(256) {
                    if sample != 0.0 {
                        heard.store(true, Ordering::SeqCst);
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
        Ok(Opened {
            mixer,
            rate,
            held: Box::new(Stopping(done)),
        })
    }
}

struct Rig {
    session: Session<Desktop>,
    woken: mpsc::Receiver<()>,
}

impl Rig {
    fn new(grant: Grant, speaker: Speakers) -> Self {
        let (wake, woken) = mpsc::channel();
        let engine = Desktop::new("3.0.0-test", Limits::default())
            .serving(
                Some(Arc::new(move || {
                    let _ = wake.send(());
                })),
                Arc::new(Vec::new),
            )
            .sounding(speaker);
        let session = block_on(Session::open(
            engine,
            Launch {
                plugin: Plugin {
                    marketplace: demo(),
                    entry: Some(String::from("index.ts")),
                    grant,
                    ..Plugin::default()
                },
                name: String::from("demo"),
                args: vec![String::from("sound")],
            },
            Rc::new(Steady::started()),
            SIZE,
        ));
        Self { session, woken }
    }

    fn play(&mut self) {
        let pressed = press("p", Some("p"), Modifiers::default()).expect("a key the table knows");
        block_on(self.session.press(&pressed));
    }

    fn text(&self) -> Vec<String> {
        self.session.frame().text()
    }

    fn until(&mut self, shown: &str) -> Vec<String> {
        while !self.text().iter().any(|line| line.contains(shown)) {
            self.woken
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("{shown:?} is never shown: {:?}", self.text()));
            block_on(self.session.resume());
            block_on(self.session.describe());
        }
        self.text()
    }
}

fn audible() -> Grant {
    Grant {
        audio: true,
        ..Grant::default()
    }
}

#[test]
fn the_demonstration_plugin_plays_a_tone_on_its_sound_screen() {
    let heard = Heard::default();
    let sounded = Arc::clone(&heard.0);
    let mut rig = Rig::new(audible(), Arc::new(heard));
    assert_eq!(
        rig.text()[..5],
        [
            "╭─sound────────────────────────────────────────────────────╮",
            "│ tx.audio plays samples on the default output device      │",
            "│ press p to play a short tone                             │",
            "╰──────────────────────────────────────────────────────────╯",
            "",
        ]
    );
    rig.play();
    rig.until("the tone ended");
    assert!(sounded.load(Ordering::SeqCst));
}

#[test]
fn the_demonstration_plugin_shows_why_a_tone_cannot_play() {
    let mut refused = Rig::new(Grant::default(), Arc::new(Heard::default()));
    refused.play();
    assert_eq!(
        refused.until("tx.audio is refused")[2..4],
        [
            "│ tx.audio is refused: the plugin has not declared the     │",
            "│ audio capability, or it was not approved                 │",
        ]
    );
    let mut unplugged = Rig::new(audible(), Arc::new(Unplugged));
    unplugged.play();
    assert_eq!(
        unplugged.until("could not open")[2..4],
        [
            "│ tx.audio could not open an output device: no default     │",
            "│ output device                                            │",
        ]
    );
}
