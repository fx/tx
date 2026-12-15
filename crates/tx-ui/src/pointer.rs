use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    Destinations, Frame, Input, Key, Message, Modifier, Modifiers, Pacer, Press, Rect, Reserved,
    Selection, Shape, Size, Spot, Target, destinations,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Screen(u64);

impl Screen {
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Delivered,
    Withheld,
    Behind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub screen: Option<Screen>,
    pub held: bool,
    pub withheld: bool,
    pub behind: bool,
}

impl Reach {
    #[must_use]
    pub fn merged(self, newer: Self) -> Self {
        Self {
            withheld: self.withheld || newer.withheld,
            behind: self.behind || newer.behind,
            ..newer
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointing {
    pub at: Option<Spot>,
    pub button: Button,
    pub modifiers: Modifiers,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pointed {
    Click {
        id: Option<String>,
        count: u32,
        open: Option<String>,
    },
    Hover(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    Hover {
        screen: Option<Screen>,
        at: Option<Spot>,
    },
    Click {
        screen: Option<Screen>,
        at: Spot,
        click: Option<String>,
        count: u32,
        seen: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Released {
    Click(Aim),
    Copy(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keyed {
    Delivered,
    Copied(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pressed {
    at: Spot,
    moved: bool,
    shape: Shape,
    clicks: bool,
    seen: Option<String>,
}

#[derive(Debug, Default)]
enum Delivered {
    #[default]
    Unknown,
    Region(Option<String>),
}

#[derive(Debug, Default)]
pub struct Pointer {
    screen: Option<Screen>,
    at: Option<Spot>,
    pressed: Option<Pressed>,
    delivered: Delivered,
    sent: Option<Spot>,
    stale: bool,
    held: bool,
    selection: Option<Selection>,
    shown: Destinations,
}

fn region(frame: &Frame, at: Option<Spot>) -> Option<String> {
    at.and_then(|spot| frame.region(spot))
        .map(|region| region.id.clone())
}

impl Pointer {
    pub fn receive(&mut self, reach: Reach) -> Option<Aim> {
        let elsewhere = reach.screen != self.screen;
        self.screen = reach.screen;
        self.held = reach.held;
        if let Some(pressed) = self.pressed.as_mut().filter(|_| reach.held || elsewhere) {
            pressed.clicks = false;
        }
        let unsure = reach.held || reach.withheld || elsewhere;
        self.stale |= unsure;
        if unsure {
            self.delivered = Delivered::Unknown;
        } else if reach.behind {
            self.delivered = Delivered::Region(None);
            return Some(Aim::Hover {
                screen: self.screen,
                at: self.sent,
            });
        }
        None
    }

    pub fn moved(&mut self, at: Option<Spot>) -> Option<Aim> {
        let changed = at != self.at;
        self.at = at;
        self.drag(at);
        if self.held || !(changed || self.stale) {
            return None;
        }
        self.stale = false;
        Some(Aim::Hover {
            screen: self.screen,
            at,
        })
    }

    fn drag(&mut self, at: Option<Spot>) {
        let Some(pressed) = self.pressed.as_mut() else {
            return;
        };
        if !pressed.moved && Some(pressed.at) == at {
            return;
        }
        let started = !pressed.moved;
        pressed.moved = true;
        let (anchor, shape) = (pressed.at, pressed.shape);
        match at {
            Some(head) => {
                self.selection = Some(Selection {
                    anchor,
                    head,
                    shape,
                });
            }
            None if started => self.selection = None,
            None => {}
        }
    }

    pub fn left(&mut self) -> Option<Aim> {
        self.moved(None)
    }

    pub fn pressed(&mut self, pointing: Pointing) {
        if pointing.button != Button::Primary {
            return;
        }
        let seen = self.shown.pointer.clone();
        let shape = if pointing.modifiers.holds(Modifier::Alt) {
            Shape::Block
        } else {
            Shape::Stream
        };
        self.pressed = pointing.at.map(|at| Pressed {
            at,
            moved: false,
            shape,
            clicks: !self.held,
            seen,
        });
    }

    pub fn lifted(&mut self) {
        self.pressed = None;
    }

    pub fn released(&mut self, frame: Option<&Frame>, pointing: Pointing) -> Option<Released> {
        if pointing.button != Button::Primary {
            return None;
        }
        self.drag(pointing.at);
        let pressed = self.pressed.take()?;
        if pressed.moved {
            return self.copied(frame).map(Released::Copy);
        }
        let at = pressed.at;
        let target = frame
            .and_then(|frame| frame.target(at))
            .filter(|_| !self.held);
        if let Some(target) = target {
            self.selection = None;
            return pressed.clicks.then(|| {
                Released::Click(Aim::Click {
                    screen: self.screen,
                    at,
                    click: target.click.clone(),
                    count: pointing.count,
                    seen: pressed.seen,
                })
            });
        }
        self.selection = frame.and_then(|frame| match pointing.count {
            2 => Selection::word(frame, at),
            3.. => Some(Selection::row(frame, at)),
            _ => None,
        });
        self.copied(frame).map(Released::Copy)
    }

    fn copied(&self, frame: Option<&Frame>) -> Option<String> {
        self.selection
            .zip(frame)
            .map(|(selection, frame)| selection.text(frame))
            .filter(|text| !text.is_empty())
    }

    pub fn key(&mut self, frame: Option<&Frame>, press: Option<&Press>) -> Keyed {
        if press == Some(&Press::Reserved(Reserved::Copy)) {
            return Keyed::Copied(self.copied(frame));
        }
        self.selection = None;
        Keyed::Delivered
    }

    #[must_use]
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }

    #[must_use]
    pub fn selected(&self, size: Size) -> Vec<Rect> {
        self.selection
            .map_or_else(Vec::new, |selection| selection.cells(size))
    }

    pub fn resolve(&mut self, frame: Option<&Frame>, input: Input) -> Option<Message> {
        let aim = match input {
            Input::Press(press) => return Some(Message::Press(press)),
            Input::Pointer(aim) => aim,
        };
        let frame = frame.filter(|_| !self.held);
        match aim {
            Aim::Hover { screen, at } => {
                let Some(region) = frame
                    .filter(|_| screen == self.screen)
                    .map(|frame| region(frame, at))
                else {
                    self.stale = true;
                    return None;
                };
                if matches!(&self.delivered, Delivered::Region(known) if *known == region) {
                    return None;
                }
                self.delivered = Delivered::Region(region.clone());
                self.sent = at;
                Some(Message::Pointer(screen, Pointed::Hover(region)))
            }
            Aim::Click {
                screen,
                at,
                click,
                count,
                seen,
            } => {
                let target = frame?.target(at).filter(|_| screen == self.screen)?;
                let id = click.filter(|click| target.click.as_ref() == Some(click));
                let open = seen.filter(|seen| count == 1 && target.href.as_ref() == Some(seen));
                (id.is_some() || open.is_some())
                    .then_some(Message::Pointer(screen, Pointed::Click { id, count, open }))
            }
        }
    }

    pub fn dispatch(
        &mut self,
        frame: Option<&Frame>,
        pacer: &mut Pacer,
        mut next: Option<Input>,
    ) -> Option<Message> {
        while let Some(input) = next {
            if let Some(message) = self.resolve(frame, input) {
                return Some(message);
            }
            next = pacer.presented();
        }
        None
    }

    fn dragging(&self) -> bool {
        self.pressed.as_ref().is_some_and(|pressed| pressed.moved)
    }

    #[must_use]
    pub fn highlight<'a>(&self, frame: &'a Frame) -> Option<&'a Target> {
        if self.held || self.dragging() {
            return None;
        }
        self.at.and_then(|at| frame.target(at))
    }

    #[must_use]
    pub fn destinations(&self, frame: &Frame) -> Destinations {
        if self.held || self.dragging() {
            return Destinations::default();
        }
        let pointed = self
            .at
            .and_then(|at| frame.target(at))
            .and_then(|target| target.href.as_deref());
        destinations(frame.size(), self.at, pointed, frame.focus())
    }

    pub fn show(&mut self, frame: &Frame) -> Destinations {
        self.shown = self.destinations(frame);
        self.shown.clone()
    }

    #[must_use]
    pub fn outdated(&self, frame: &Frame) -> bool {
        self.destinations(frame) != self.shown
    }

    #[must_use]
    pub fn noticed(&self, press: Press) -> Press {
        match press {
            Press::Key(key) => Press::Key(Key {
                seen: self.shown.focus.clone(),
                ..key
            }),
            other => other,
        }
    }
}
