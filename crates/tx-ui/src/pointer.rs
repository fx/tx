use crate::{Frame, Modifiers, Spot, Target};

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
    Click { id: String, count: u32 },
    Hover(Option<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pressed {
    at: Spot,
    moved: bool,
}

#[derive(Debug, Default)]
pub struct Pointer {
    at: Option<Spot>,
    pressed: Option<Pressed>,
    region: Option<String>,
    stale: bool,
    held: bool,
}

impl Pointer {
    pub fn receive(&mut self, held: bool, withheld: bool) {
        self.held = held;
        self.stale |= held || withheld;
    }

    pub fn moved(&mut self, frame: &Frame, at: Option<Spot>) -> Vec<Pointed> {
        let changed = at != self.at;
        self.at = at;
        if let Some(pressed) = &mut self.pressed
            && Some(pressed.at) != at
        {
            pressed.moved = true;
        }
        if self.held || !(changed || self.stale) {
            return Vec::new();
        }
        self.stale = false;
        let region = at
            .and_then(|spot| frame.region(spot))
            .map(|region| region.id.clone());
        let mut pointed = Vec::new();
        if self.region.is_some() && region.is_some() && self.region != region {
            pointed.push(Pointed::Hover(None));
        }
        pointed.push(Pointed::Hover(region.clone()));
        self.region = region;
        pointed
    }

    pub fn left(&mut self, frame: &Frame) -> Vec<Pointed> {
        self.moved(frame, None)
    }

    pub fn pressed(&mut self, pointing: Pointing) {
        if pointing.button != Button::Primary {
            return;
        }
        self.pressed = pointing.at.map(|at| Pressed { at, moved: false });
    }

    pub fn lifted(&mut self) {
        self.pressed = None;
    }

    pub fn released(&mut self, frame: &Frame, pointing: Pointing) -> Option<Pointed> {
        if pointing.button != Button::Primary {
            return None;
        }
        let pressed = self.pressed.take()?;
        let at = pointing
            .at
            .filter(|at| !pressed.moved && *at == pressed.at)?;
        if self.held {
            return None;
        }
        frame.target(at).map(|target| Pointed::Click {
            id: target.id.clone(),
            count: pointing.count,
        })
    }

    #[must_use]
    pub fn highlight<'a>(&self, frame: &'a Frame) -> Option<&'a Target> {
        if self.held || self.pressed.is_some_and(|pressed| pressed.moved) {
            return None;
        }
        self.at.and_then(|at| frame.target(at))
    }
}
