mod measure;
mod paint;

use std::{fmt, time::Duration};

use tx_plugin::{Origins, Remote, remote};

use crate::{Color, Ink, Interactive, Proportions, Source, Variable, width};

pub(crate) use measure::whole;
pub use paint::{compose, layout};

pub const SPINNER: [char; 4] = ['◐', '◓', '◑', '◒'];
pub const STEP: Duration = Duration::from_millis(125);

#[must_use]
pub fn spinner(now: Duration) -> char {
    let steps = now.as_millis() / STEP.as_millis();
    let at = usize::try_from(steps % 4).unwrap_or(0);
    SPINNER.get(at).copied().unwrap_or('◐')
}

#[must_use]
pub fn next_step(now: Duration) -> Duration {
    let steps = now.as_millis() / STEP.as_millis() + 1;
    Duration::from_millis(u64::try_from(steps.saturating_mul(STEP.as_millis())).unwrap_or(u64::MAX))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Size {
    pub columns: u16,
    pub rows: u16,
}

impl Size {
    #[must_use]
    pub fn to_value(self) -> serde_json::Value {
        serde_json::json!({ "columns": self.columns, "rows": self.rows })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    #[must_use]
    pub fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    #[must_use]
    pub fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    #[must_use]
    pub fn holds(self, spot: Spot) -> bool {
        let (x, y) = (u32::from(spot.column), u32::from(spot.row));
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{},{} {}x{}",
            self.x, self.y, self.width, self.height
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Glyph {
    #[default]
    Blank,
    Narrow(String),
    Wide(String),
    Covered,
    Drawn(Ornament),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ornament {
    Line(char),
    Spinner(char),
}

impl Ornament {
    #[must_use]
    pub fn glyph(self) -> char {
        match self {
            Self::Line(glyph) | Self::Spinner(glyph) => glyph,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub glyph: Glyph,
    pub ink: Ink,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub source: Source,
    pub area: Rect,
    pub visible: Rect,
    pub shown: Vec<Rect>,
    pub sized: bool,
    pub placeholder: Color,
}

impl Placement {
    #[must_use]
    pub fn covers(&self, spot: Spot) -> bool {
        self.shown.iter().any(|shown| shown.holds(spot))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomRight,
        Self::BottomLeft,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomRight => "bottom-right",
            Self::BottomLeft => "bottom-left",
        }
    }

    fn bit(self) -> u8 {
        match self {
            Self::TopLeft => 1,
            Self::TopRight => 2,
            Self::BottomRight => 4,
            Self::BottomLeft => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Corners(u8);

impl Corners {
    pub const SQUARE: Self = Self(0);
    pub const ROUND: Self = Self(15);

    #[must_use]
    pub fn rounds(self, corner: Corner) -> bool {
        self.0 & corner.bit() != 0
    }

    #[must_use]
    pub fn without(self, corner: Corner, cut: bool) -> Self {
        if cut {
            Self(self.0 & !corner.bit())
        } else {
            self
        }
    }

    fn of(round: bool, area: Rect, visible: Rect) -> Self {
        if !round {
            return Self::SQUARE;
        }
        let left = visible.x != area.x;
        let top = visible.y != area.y;
        let right = visible.right() != area.right();
        let bottom = visible.bottom() != area.bottom();
        Self::ROUND
            .without(Corner::TopLeft, top || left)
            .without(Corner::TopRight, top || right)
            .without(Corner::BottomRight, bottom || right)
            .without(Corner::BottomLeft, bottom || left)
    }
}

impl fmt::Display for Corners {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for corner in Corner::ALL {
            if self.rounds(corner) {
                write!(formatter, " {}", corner.name())?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stroke {
    Frame,
    Across,
    Down,
}

impl Stroke {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Frame => "frame",
            Self::Across => "rule across",
            Self::Down => "rule down",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub rect: Rect,
    pub colour: Color,
    pub corners: Corners,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub stroke: Stroke,
    pub rect: Rect,
    pub colour: Color,
    pub corners: Corners,
    pub shown: Vec<Rect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub rect: Rect,
    pub colour: Color,
    pub corners: Corners,
    pub shown: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub column: u16,
    pub row: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub click: Option<String>,
    pub href: Option<String>,
    pub highlight: bool,
    pub area: Rect,
    pub corners: Corners,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub id: String,
    pub area: Rect,
}

fn topmost(regions: &[Region], spot: Spot) -> Option<&Region> {
    regions.iter().rev().find(|region| region.area.holds(spot))
}

fn listed(rects: &[Rect]) -> String {
    rects
        .iter()
        .map(Rect::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    size: Size,
    cells: Vec<Cell>,
    images: Vec<Placement>,
    areas: Vec<Area>,
    lines: Vec<Line>,
    edges: Vec<Edge>,
    targets: Vec<Target>,
    regions: Vec<Region>,
    wheels: Vec<Region>,
    focus: Option<String>,
}

impl Frame {
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    pub fn rows(&self) -> impl Iterator<Item = &[Cell]> {
        let columns = usize::from(self.size.columns);
        (0..usize::from(self.size.rows)).map(move |row| {
            self.cells
                .get(row * columns..(row + 1) * columns)
                .unwrap_or(&[])
        })
    }

    #[must_use]
    pub fn cell(&self, column: u16, row: u16) -> Option<&Cell> {
        if column >= self.size.columns {
            return None;
        }
        self.cells
            .get(usize::from(row) * usize::from(self.size.columns) + usize::from(column))
    }

    #[must_use]
    pub fn spins(&self) -> bool {
        self.rows().zip(0..).any(|(row, y)| {
            row.iter().zip(0..).any(|(cell, x)| {
                matches!(cell.glyph, Glyph::Drawn(Ornament::Spinner(_)))
                    && !self.covered(Spot { column: x, row: y })
            })
        })
    }

    fn covered(&self, spot: Spot) -> bool {
        self.images.iter().any(|placement| placement.covers(spot))
    }

    #[must_use]
    pub fn images(&self) -> &[Placement] {
        &self.images
    }

    #[must_use]
    pub fn judged(mut self, images: &Origins) -> Self {
        for placement in &mut self.images {
            if let Source::Remote(src) = &placement.source {
                placement.source = match remote(src, images) {
                    Remote::Allowed(serialised) => Source::Remote(serialised),
                    Remote::Local | Remote::Refused(_) => Source::Refused(src.clone()),
                };
            }
        }
        self
    }

    #[must_use]
    pub fn placements(&self) -> Vec<String> {
        self.images
            .iter()
            .map(|placement| {
                let source = match &placement.source {
                    Source::Asset(src) | Source::Remote(src) => src.clone(),
                    Source::Refused(src) => format!("refused {src}"),
                    Source::Svg(_) => String::from("svg"),
                };
                let settled = if placement.sized {
                    "settled"
                } else {
                    "provisional"
                };
                let shown = match placement.shown.as_slice() {
                    [] => String::from(" shown nowhere"),
                    [whole] if *whole == placement.visible => String::new(),
                    pieces => format!(" shown {}", listed(pieces)),
                };
                format!(
                    "{source} {} visible {}{shown} {settled}",
                    placement.area, placement.visible
                )
            })
            .collect()
    }

    #[must_use]
    pub fn areas(&self) -> &[Area] {
        &self.areas
    }

    #[must_use]
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    #[must_use]
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    #[must_use]
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    #[must_use]
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    #[must_use]
    pub fn wheels(&self) -> &[Region] {
        &self.wheels
    }

    #[must_use]
    pub fn focus(&self) -> Option<&str> {
        self.focus.as_deref()
    }

    #[must_use]
    pub fn target(&self, spot: Spot) -> Option<&Target> {
        self.targets
            .iter()
            .rev()
            .find(|target| target.area.holds(spot))
    }

    #[must_use]
    pub fn region(&self, spot: Spot) -> Option<&Region> {
        topmost(&self.regions, spot)
    }

    #[must_use]
    pub fn wheel(&self, spot: Spot) -> Option<&Region> {
        topmost(&self.wheels, spot)
    }

    #[must_use]
    pub fn inks(&self) -> Vec<String> {
        self.rows()
            .map(|row| {
                let mut runs: Vec<(usize, usize, Ink)> = Vec::new();
                for (column, cell) in row.iter().enumerate() {
                    match runs.last_mut() {
                        Some((_, end, ink)) if *ink == cell.ink => *end = column,
                        _ => runs.push((column, column, cell.ink)),
                    }
                }
                runs.iter()
                    .map(|(start, end, ink)| {
                        let bg = ink
                            .bg
                            .map_or_else(|| String::from("-"), |bg| format!("{:06x}", bg.rgb()));
                        let weight = if ink.bold { " bold" } else { "" };
                        format!("{start}-{end} {:06x}/{bg}{weight}", ink.fg.rgb())
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    #[must_use]
    pub fn text(&self) -> Vec<String> {
        self.rows()
            .map(|row| {
                let mut line = String::new();
                for cell in row {
                    match &cell.glyph {
                        Glyph::Blank => line.push(' '),
                        Glyph::Narrow(cluster) | Glyph::Wide(cluster) => line.push_str(cluster),
                        Glyph::Drawn(ornament) => line.push(ornament.glyph()),
                        Glyph::Covered => {}
                    }
                }
                line.trim_end_matches(' ').to_owned()
            })
            .collect()
    }

    #[must_use]
    pub fn shapes(&self) -> Vec<String> {
        let areas = self.areas.iter().map(|area| {
            format!(
                "background {} {:06x}{}",
                area.rect,
                area.colour.rgb(),
                area.corners
            )
        });
        let lines = self.lines.iter().map(|line| {
            format!(
                "{} {} {:06x}{} shown {}",
                line.stroke.name(),
                line.rect,
                line.colour.rgb(),
                line.corners,
                listed(&line.shown)
            )
        });
        let edges = self.edges.iter().map(|edge| {
            format!(
                "outline {} {:06x}{} shown {}",
                edge.rect,
                edge.colour.rgb(),
                edge.corners,
                listed(&edge.shown)
            )
        });
        areas.chain(lines).chain(edges).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub variable: Variable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drawing {
    pub rows: Vec<Vec<Run>>,
}

impl Drawing {
    #[must_use]
    pub fn width(&self) -> u32 {
        self.rows
            .iter()
            .map(|row| row.iter().map(|run| width(&run.text)).sum())
            .max()
            .unwrap_or(0)
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        measure::count(self.rows.len())
    }
}

pub trait Nodes {
    fn measure(&self, node: &Interactive) -> (u32, u32);

    fn draw(&self, node: &Interactive, width: u32, height: u32) -> Drawing;

    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

#[derive(Clone, Copy)]
struct Scene<'a> {
    nodes: &'a dyn Nodes,
    proportions: &'a Proportions,
}

struct Undrawn;

impl Nodes for Undrawn {
    fn measure(&self, _: &Interactive) -> (u32, u32) {
        (0, 0)
    }

    fn draw(&self, _: &Interactive, _: u32, _: u32) -> Drawing {
        Drawing::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{next_step, spinner};

    fn at(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn the_spinner_s_glyph_follows_from_the_clock_alone() {
        let glyphs: String = [0, 124, 125, 249, 250, 375, 499, 500, 1000, 1125]
            .into_iter()
            .map(|millis| spinner(at(millis)))
            .collect();
        assert_eq!(glyphs, "◐◐◓◓◑◒◒◐◐◓");
    }

    #[test]
    fn the_spinner_s_next_step_is_the_next_multiple_of_its_interval() {
        assert_eq!(next_step(at(0)), at(125));
        assert_eq!(next_step(at(124)), at(125));
        assert_eq!(next_step(at(125)), at(250));
        assert_eq!(next_step(at(1060)), at(1125));
    }
}
