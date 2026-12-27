use std::sync::atomic::{AtomicU64, Ordering};

use crate::{
    Destinations, Frame, Input, Key, Message, Modifier, Modifiers, Pacer, Press, Rect, Reserved,
    Selection, Shape, Size, Spot, Target, destinations, keys::Waits, layout::whole,
};

const ROUNDING: f64 = 1e-6;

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
pub enum Wheeling {
    #[default]
    Unbroken,
    Interrupted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub screen: Option<Screen>,
    pub held: bool,
    pub withheld: bool,
    pub behind: bool,
    pub wheeling: Wheeling,
}

impl Reach {
    #[must_use]
    pub fn merged(self, newer: Self) -> Self {
        let interrupted = self.held
            || self.screen != newer.screen
            || [self.wheeling, newer.wheeling].contains(&Wheeling::Interrupted);
        Self {
            withheld: self.withheld || newer.withheld,
            behind: self.behind || newer.behind,
            wheeling: if interrupted {
                Wheeling::Interrupted
            } else {
                Wheeling::Unbroken
            },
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
    Wheel {
        id: String,
        rows: i64,
    },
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
    Wheel {
        screen: Option<Screen>,
        at: Spot,
        id: String,
        rows: i64,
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

#[derive(Clone, Debug, PartialEq)]
struct Turning {
    id: String,
    leftover: f64,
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
    turning: Option<Turning>,
}

fn region(frame: &Frame, at: Option<Spot>) -> Option<String> {
    at.and_then(|spot| frame.region(spot))
        .map(|region| region.id.clone())
}

fn turned(frame: Option<&Frame>, at: Option<Spot>) -> Option<&str> {
    frame
        .zip(at)
        .and_then(|(frame, at)| frame.wheel(at))
        .map(|region| region.id.as_str())
}

fn settled(rows: f64) -> f64 {
    let nearest = rows.round();
    if (rows - nearest).abs() < ROUNDING {
        nearest
    } else {
        rows
    }
}

fn signed(rows: f64) -> i64 {
    let count = i64::from(whole(rows.abs()));
    if rows < 0.0 { -count } else { count }
}

impl Pointer {
    pub fn receive(&mut self, reach: Reach) -> Option<Aim> {
        let elsewhere = reach.screen != self.screen;
        self.screen = reach.screen;
        self.held = reach.held;
        if let Some(pressed) = self.pressed.as_mut().filter(|_| reach.held || elsewhere) {
            pressed.clicks = false;
        }
        if reach.held || elsewhere || reach.wheeling == Wheeling::Interrupted {
            self.turning = None;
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

    pub fn wheel(
        &mut self,
        at: Option<Spot>,
        frame: Option<&Frame>,
        delta_rows: f64,
    ) -> Option<Aim> {
        if !delta_rows.is_finite() || delta_rows == 0.0 {
            return None;
        }
        let before = self.turning.take();
        let id = turned(frame.filter(|_| !self.held), at)?;
        let leftover = before
            .filter(|before| before.id == id && before.leftover * delta_rows >= 0.0)
            .map_or(0.0, |before| before.leftover);
        let total = settled(leftover + delta_rows);
        self.turning = Some(Turning {
            id: id.to_owned(),
            leftover: total.fract(),
        });
        let rows = signed(total);
        at.filter(|_| rows != 0).map(|at| Aim::Wheel {
            screen: self.screen,
            at,
            id: id.to_owned(),
            rows,
        })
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
                if self.knows(region.as_deref()) {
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
            Aim::Wheel {
                screen,
                at,
                id,
                rows,
            } => (screen == self.screen && turned(frame, Some(at)) == Some(id.as_str()))
                .then_some(Message::Pointer(screen, Pointed::Wheel { id, rows })),
        }
    }

    fn knows(&self, region: Option<&str>) -> bool {
        matches!(&self.delivered, Delivered::Region(known) if known.as_deref() == region)
    }

    fn waits(&self, frame: Option<&Frame>, input: &Input, turning: &str) -> Waits {
        match input {
            Input::Pointer(Aim::Wheel { screen, at, id, .. })
                if *screen == self.screen
                    && id == turning
                    && turned(frame, Some(*at)) == Some(turning) =>
            {
                Waits::Absorbed
            }
            Input::Pointer(Aim::Hover { screen, at })
                if *screen != self.screen
                    || frame.is_none_or(|frame| self.knows(region(frame, *at).as_deref())) =>
            {
                Waits::Queued
            }
            _ => Waits::Next,
        }
    }

    fn gathered(
        &self,
        frame: Option<&Frame>,
        pacer: &mut Pacer,
        message: Message,
    ) -> Option<Message> {
        let Message::Pointer(screen, Pointed::Wheel { id, mut rows }) = message else {
            return Some(message);
        };
        pacer.absorb(|input| {
            let waits = self.waits(frame, input, &id);
            if let (Waits::Absorbed, Input::Pointer(Aim::Wheel { rows: more, .. })) = (waits, input)
            {
                rows = rows.saturating_add(*more);
            }
            waits
        });
        (rows != 0).then_some(Message::Pointer(screen, Pointed::Wheel { id, rows }))
    }

    pub fn dispatch(
        &mut self,
        frame: Option<&Frame>,
        pacer: &mut Pacer,
        mut next: Option<Input>,
    ) -> Option<Message> {
        while let Some(input) = next {
            let message = self
                .resolve(frame, input)
                .and_then(|message| self.gathered(frame, pacer, message));
            if message.is_some() {
                return message;
            }
            next = pacer.presented();
        }
        None
    }

    fn dragging(&self) -> bool {
        self.pressed.as_ref().is_some_and(|pressed| pressed.moved)
    }

    #[must_use]
    pub fn target<'a>(&self, frame: &'a Frame) -> Option<&'a Target> {
        if self.held || self.dragging() {
            return None;
        }
        self.at.and_then(|at| frame.target(at))
    }

    #[must_use]
    pub fn highlight<'a>(&self, frame: &'a Frame) -> Option<&'a Target> {
        self.target(frame).filter(|target| target.highlight)
    }

    #[must_use]
    pub fn destinations(&self, frame: &Frame) -> Destinations {
        if self.held || self.dragging() {
            return Destinations::default();
        }
        let pointed = self.target(frame).and_then(|target| target.href.as_deref());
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
