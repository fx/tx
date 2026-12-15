use std::collections::HashMap;

use crate::Source;

pub const PROPORTIONS_BOUND: usize = 4096;
pub const CELL: Dimensions = Dimensions {
    width: 8.4,
    height: 20.0,
};

#[derive(Clone, Copy, Debug)]
pub struct Dimensions {
    width: f32,
    height: f32,
}

impl Dimensions {
    #[must_use]
    pub fn new(width: f32, height: f32) -> Option<Self> {
        let drawable = |length: f32| length.is_finite() && length > 0.0;
        (drawable(width) && drawable(height)).then_some(Self { width, height })
    }

    #[must_use]
    pub fn width(self) -> f32 {
        self.width
    }

    #[must_use]
    pub fn height(self) -> f32 {
        self.height
    }
}

impl PartialEq for Dimensions {
    fn eq(&self, other: &Self) -> bool {
        self.width.to_bits() == other.width.to_bits()
            && self.height.to_bits() == other.height.to_bits()
    }
}

impl Eq for Dimensions {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub source: Source,
    pub size: Option<Dimensions>,
}

#[derive(Debug)]
pub struct Proportions {
    cell: Dimensions,
    known: HashMap<Source, (Dimensions, u64)>,
    shown: u64,
}

impl Default for Proportions {
    fn default() -> Self {
        Self {
            cell: CELL,
            known: HashMap::new(),
            shown: 0,
        }
    }
}

impl Proportions {
    #[must_use]
    pub fn cell(&self) -> Dimensions {
        self.cell
    }

    pub fn measure(&mut self, cell: Dimensions) -> bool {
        let changed = self.cell != cell;
        self.cell = cell;
        changed
    }

    #[must_use]
    pub fn get(&self, source: &Source) -> Option<Dimensions> {
        self.known.get(source).map(|(size, _)| *size)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.known.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    fn stamp(&mut self) -> u64 {
        self.shown = self.shown.wrapping_add(1);
        self.shown
    }

    pub fn arrived(&mut self, arrival: &Arrival) {
        let Some(size) = arrival.size else {
            return;
        };
        let stamp = self.stamp();
        self.known.insert(arrival.source.clone(), (size, stamp));
        if self.known.len() > PROPORTIONS_BOUND
            && let Some(oldest) = self
                .known
                .iter()
                .min_by_key(|(_, (_, shown))| *shown)
                .map(|(source, _)| source.clone())
        {
            self.known.remove(&oldest);
        }
    }

    pub fn shown<'a>(&mut self, sources: impl IntoIterator<Item = &'a Source>) {
        for source in sources {
            let stamp = self.stamp();
            if let Some((_, shown)) = self.known.get_mut(source) {
                *shown = stamp;
            }
        }
    }

    pub fn forget(&mut self) {
        self.known.clear();
    }
}
