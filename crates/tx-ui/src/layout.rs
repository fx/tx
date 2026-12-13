use crate::{
    Content, Ink, Interactive, Node, Sizing, Source, Style, Theme, Variable, clusters, grid, width,
};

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
    fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Glyph {
    #[default]
    Blank,
    Narrow(String),
    Wide(String),
    Covered,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    size: Size,
    cells: Vec<Cell>,
    images: Vec<Placement>,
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
    pub fn images(&self) -> &[Placement] {
        &self.images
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
                let line: String = row
                    .iter()
                    .map(|cell| match &cell.glyph {
                        Glyph::Blank => " ",
                        Glyph::Narrow(cluster) | Glyph::Wide(cluster) => cluster,
                        Glyph::Covered => "",
                    })
                    .collect();
                line.trim_end_matches(' ').to_owned()
            })
            .collect()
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
        count(self.rows.len())
    }
}

pub trait Nodes {
    fn measure(&self, node: &Interactive) -> (u32, u32);

    fn draw(&self, node: &Interactive, width: u32, height: u32) -> Drawing;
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

#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn main(self, horizontal: u32, vertical: u32) -> u32 {
        match self {
            Self::Horizontal => horizontal,
            Self::Vertical => vertical,
        }
    }

    fn cross(self, horizontal: u32, vertical: u32) -> u32 {
        match self {
            Self::Horizontal => vertical,
            Self::Vertical => horizontal,
        }
    }

    fn fixed(self, sizing: Sizing) -> Option<u32> {
        match self {
            Self::Horizontal => sizing.width,
            Self::Vertical => sizing.height,
        }
    }

    fn rect(self, main_start: u32, cross_start: u32, main: u32, cross: u32) -> Rect {
        match self {
            Self::Horizontal => Rect {
                x: main_start,
                y: cross_start,
                width: main,
                height: cross,
            },
            Self::Vertical => Rect {
                x: cross_start,
                y: main_start,
                width: cross,
                height: main,
            },
        }
    }
}

struct Measured<'a> {
    node: &'a Node,
    width: u32,
    height: u32,
    children: Vec<Measured<'a>>,
}

impl Measured<'_> {
    fn grows(&self, axis: Axis) -> bool {
        self.node.sizing.grow && axis.fixed(self.node.sizing).is_none()
    }
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn stacked(children: &[Measured<'_>], gap: u32, axis: Axis) -> (u32, u32) {
    let gaps = gap.saturating_mul(count(children.len().saturating_sub(1)));
    let main = children
        .iter()
        .map(|child| axis.main(child.width, child.height))
        .fold(gaps, u32::saturating_add);
    let cross = children
        .iter()
        .map(|child| axis.cross(child.width, child.height))
        .max()
        .unwrap_or(0);
    match axis {
        Axis::Horizontal => (main, cross),
        Axis::Vertical => (cross, main),
    }
}

fn adapts(node: &Node) -> bool {
    node.sizing.width.is_none()
        && match &node.content {
            Content::Grid(grid) => grid.flows(),
            Content::Row { children, .. }
            | Content::Col { children, .. }
            | Content::Box { children, .. } => children.iter().any(adapts),
            Content::Text(_) | Content::Image(_) | Content::Interactive(_) => false,
        }
}

fn across<'a>(
    children: &'a [Node],
    gap: u32,
    available: u32,
    nodes: &dyn Nodes,
) -> Vec<Measured<'a>> {
    let fixed: Vec<Option<Measured<'a>>> = children
        .iter()
        .map(|child| (!adapts(child)).then(|| measure(child, nodes, available, false)))
        .collect();
    let adapting = count(fixed.iter().filter(|child| child.is_none()).count());
    let used = fixed.iter().flatten().map(|child| child.width).fold(
        gap.saturating_mul(count(children.len().saturating_sub(1))),
        u32::saturating_add,
    );
    let share = available
        .saturating_sub(used)
        .checked_div(adapting)
        .unwrap_or(0);
    children
        .iter()
        .zip(fixed)
        .map(|(child, measured)| measured.unwrap_or_else(|| measure(child, nodes, share, false)))
        .collect()
}

fn allot(children: &mut [Measured<'_>], gap: u32, given: u32, nodes: &dyn Nodes) {
    let axis = Axis::Horizontal;
    let growing = count(children.iter().filter(|child| child.grows(axis)).count());
    let fixed = children
        .iter()
        .filter(|child| !child.grows(axis))
        .map(|child| child.width)
        .fold(
            gap.saturating_mul(count(children.len().saturating_sub(1))),
            u32::saturating_add,
        );
    let left = given.saturating_sub(fixed);
    let share = left.checked_div(growing).unwrap_or(0);
    let extra = left.checked_rem(growing).unwrap_or(0);
    let mut grown = 0;
    for child in children.iter_mut().filter(|child| child.grows(axis)) {
        grown += 1;
        let allotted = share + u32::from(grown <= extra);
        *child = Measured {
            width: allotted,
            ..measure(child.node, nodes, allotted, true)
        };
    }
}

fn measure<'a>(node: &'a Node, nodes: &dyn Nodes, available: u32, exact: bool) -> Measured<'a> {
    let exact = exact || node.sizing.width.is_some();
    let available = node.sizing.width.unwrap_or(available);
    let (children, natural) = match &node.content {
        Content::Text(text) => {
            let widest = text.split('\n').map(width).max().unwrap_or(0);
            (Vec::new(), (widest, count(text.split('\n').count())))
        }
        Content::Row { gap, children } => {
            let mut children = across(children, *gap, available, nodes);
            let (natural, _) = stacked(&children, *gap, Axis::Horizontal);
            let given = if exact { available } else { natural };
            allot(&mut children, *gap, given, nodes);
            let natural = stacked(&children, *gap, Axis::Horizontal);
            (children, natural)
        }
        Content::Col { gap, children } => {
            let children: Vec<_> = children
                .iter()
                .map(|child| measure(child, nodes, available, false))
                .collect();
            let natural = stacked(&children, *gap, Axis::Vertical);
            (children, natural)
        }
        Content::Box { title, children } => {
            let inner = available.saturating_sub(2);
            let children: Vec<_> = children
                .iter()
                .map(|child| measure(child, nodes, inner, false))
                .collect();
            let (inner_width, inner_height) = stacked(&children, 0, Axis::Vertical);
            let titled = title
                .as_deref()
                .map_or(0, |title| width(title).saturating_add(4));
            let natural = (
                inner_width.saturating_add(2).max(titled),
                inner_height.saturating_add(2),
            );
            (children, natural)
        }
        Content::Image(_) => (Vec::new(), (0, 0)),
        Content::Grid(grid) => (Vec::new(), grid::size(grid, available)),
        Content::Interactive(interactive) => (Vec::new(), nodes.measure(interactive)),
    };
    Measured {
        node,
        width: node.sizing.width.unwrap_or(natural.0),
        height: node.sizing.height.unwrap_or(natural.1),
        children,
    }
}

fn frame_style(own: &Style) -> Style {
    Style {
        variable: Some(
            own.variable
                .clone()
                .unwrap_or_else(|| Variable::Chrome.name().to_owned()),
        ),
        ..own.clone()
    }
}

#[derive(Clone, Copy)]
struct Clip {
    right: u32,
    bottom: u32,
}

impl Clip {
    fn within(self, rect: Rect) -> Self {
        Self {
            right: self.right.min(rect.right()),
            bottom: self.bottom.min(rect.bottom()),
        }
    }

    fn visible(self, rect: Rect) -> Rect {
        Rect {
            x: rect.x,
            y: rect.y,
            width: self.right.min(rect.right()).saturating_sub(rect.x),
            height: self.bottom.min(rect.bottom()).saturating_sub(rect.y),
        }
    }
}

fn border(rect: Rect, x: u32, y: u32) -> Option<&'static str> {
    let top = y == rect.y;
    let bottom = y == rect.bottom().saturating_sub(1);
    let left = x == rect.x;
    let right = x == rect.right().saturating_sub(1);
    match (top, bottom, left, right) {
        (true, _, true, _) => Some("┌"),
        (true, _, _, true) => Some("┐"),
        (_, true, true, _) => Some("└"),
        (_, true, _, true) => Some("┘"),
        (true, _, _, _) | (_, true, _, _) => Some("─"),
        (_, _, true, _) | (_, _, _, true) => Some("│"),
        _ => None,
    }
}

struct Painter<'a> {
    theme: &'a Theme,
    nodes: &'a dyn Nodes,
    columns: u32,
    cells: Vec<Cell>,
    images: Vec<Placement>,
}

impl Painter<'_> {
    fn put(&mut self, x: u32, y: u32, glyph: Glyph, ink: Ink) {
        let index = usize::try_from(u64::from(y) * u64::from(self.columns) + u64::from(x))
            .unwrap_or(usize::MAX);
        let replacement = Cell { glyph, ink };
        drop(
            self.cells
                .get_mut(index)
                .map(|cell| std::mem::replace(cell, replacement)),
        );
    }

    fn fill(&mut self, visible: Rect, ink: Ink) {
        for y in visible.y..visible.bottom() {
            for x in visible.x..visible.right() {
                self.put(x, y, Glyph::Blank, ink);
            }
        }
    }

    fn line(&mut self, line: &str, x: u32, y: u32, right: u32, ink: Ink) {
        let mut x = x;
        for (cluster, cells) in clusters(line) {
            if cells == 0 {
                continue;
            }
            if x.saturating_add(cells) > right {
                break;
            }
            if cells == 1 {
                self.put(x, y, Glyph::Narrow(cluster.to_owned()), ink);
            } else {
                self.put(x, y, Glyph::Wide(cluster.to_owned()), ink);
                self.put(x + 1, y, Glyph::Covered, ink);
            }
            x += cells;
        }
    }

    fn drawing(&mut self, drawing: &Drawing, rect: Rect, clip: Clip, inherited: Ink) {
        for (y, row) in (rect.y..clip.bottom).zip(&drawing.rows) {
            let mut x = rect.x;
            for run in row {
                let ink = self.theme.paint(run.variable, inherited.bg);
                self.line(&run.text, x, y, clip.right, ink);
                x = x.saturating_add(width(&run.text));
            }
        }
    }

    fn frame(&mut self, rect: Rect, visible: Rect, title: Option<&str>, ink: Ink) {
        for y in visible.y..visible.bottom() {
            for x in visible.x..visible.right() {
                if let Some(glyph) = border(rect, x, y) {
                    self.put(x, y, Glyph::Narrow(glyph.to_owned()), ink);
                }
            }
        }
        if let Some(title) = title.filter(|_| visible.height > 0) {
            let right = visible.right().min(rect.right().saturating_sub(2));
            self.line(title, rect.x.saturating_add(2), rect.y, right, ink);
        }
    }

    fn stack(
        &mut self,
        children: &[Measured<'_>],
        gap: u32,
        rect: Rect,
        clip: Clip,
        ink: Ink,
        axis: Axis,
    ) {
        let growing = count(children.iter().filter(|child| child.grows(axis)).count());
        let gaps = gap.saturating_mul(count(children.len().saturating_sub(1)));
        let fixed = children
            .iter()
            .filter(|child| !child.grows(axis))
            .map(|child| axis.main(child.width, child.height))
            .fold(gaps, u32::saturating_add);
        let left = axis.main(rect.width, rect.height).saturating_sub(fixed);
        let share = left.checked_div(growing).unwrap_or(0);
        let extra = left.checked_rem(growing).unwrap_or(0);
        let mut cursor = axis.main(rect.x, rect.y);
        let mut grown = 0;
        for child in children {
            let main = if child.grows(axis) {
                grown += 1;
                share + u32::from(grown <= extra)
            } else {
                axis.main(child.width, child.height)
            };
            let cross = axis.cross(child.width, child.height);
            let placed = axis.rect(cursor, axis.cross(rect.x, rect.y), main, cross);
            self.place(child, placed, clip, ink);
            cursor = cursor.saturating_add(main).saturating_add(gap);
        }
    }

    fn place(&mut self, measured: &Measured<'_>, rect: Rect, clip: Clip, inherited: Ink) {
        let node = measured.node;
        let ink = self.theme.resolve(inherited, &node.style);
        let clip = clip.within(rect);
        let visible = clip.visible(rect);
        if node.style.bg.is_some() || ink.bg != inherited.bg {
            self.fill(visible, ink);
        }
        match &node.content {
            Content::Text(text) => {
                for (y, line) in (rect.y..clip.bottom).zip(text.split('\n')) {
                    self.line(line, rect.x, y, clip.right, ink);
                }
            }
            Content::Row { gap, .. } => {
                self.stack(&measured.children, *gap, rect, clip, ink, Axis::Horizontal);
            }
            Content::Col { gap, .. } => {
                self.stack(&measured.children, *gap, rect, clip, ink, Axis::Vertical);
            }
            Content::Box { title, .. } => {
                let edge = self.theme.resolve(inherited, &frame_style(&node.style));
                self.frame(rect, visible, title.as_deref(), edge);
                let inner = Rect {
                    x: rect.x.saturating_add(1),
                    y: rect.y.saturating_add(1),
                    width: rect.width.saturating_sub(2),
                    height: rect.height.saturating_sub(2),
                };
                let clip = clip.within(inner);
                self.stack(&measured.children, 0, inner, clip, ink, Axis::Vertical);
            }
            Content::Image(source) => {
                if visible.width > 0 && visible.height > 0 {
                    self.images.push(Placement {
                        source: source.clone(),
                        area: rect,
                        visible,
                    });
                }
            }
            Content::Grid(grid) => {
                self.drawing(&grid::drawn(grid, rect.width), rect, clip, ink);
            }
            Content::Interactive(interactive) => {
                let drawing = self.nodes.draw(interactive, rect.width, rect.height);
                self.drawing(&drawing, rect, clip, ink);
            }
        }
    }
}

#[must_use]
pub fn layout(node: &Node, size: Size, theme: &Theme) -> Frame {
    compose(node, size, theme, &Undrawn, None)
}

#[must_use]
pub fn compose(
    node: &Node,
    size: Size,
    theme: &Theme,
    nodes: &dyn Nodes,
    cover: Option<&Drawing>,
) -> Frame {
    let columns = u32::from(size.columns);
    let rows = u32::from(size.rows);
    let canvas = theme.canvas();
    let blank = Cell {
        glyph: Glyph::Blank,
        ink: canvas,
    };
    let mut painter = Painter {
        theme,
        nodes,
        columns,
        cells: vec![blank; usize::from(size.columns) * usize::from(size.rows)],
        images: Vec::new(),
    };
    let measured = measure(node, nodes, columns, true);
    let rect = Rect {
        x: 0,
        y: 0,
        width: node.sizing.width.unwrap_or(columns),
        height: node.sizing.height.unwrap_or(rows),
    };
    let clip = Clip {
        right: columns,
        bottom: rows,
    };
    painter.place(&measured, rect, clip, canvas);
    if let Some(cover) = cover {
        let whole = Rect {
            x: 0,
            y: 0,
            width: columns,
            height: rows,
        };
        painter.drawing(cover, whole, clip, canvas);
        painter.images = painter
            .images
            .iter()
            .flat_map(|placement| uncovered(placement, cover, columns))
            .collect();
    }
    Frame {
        size,
        cells: painter.cells,
        images: painter.images,
    }
}

fn covered(cover: &Drawing, y: u32, columns: u32) -> u32 {
    usize::try_from(y)
        .ok()
        .and_then(|row| cover.rows.get(row))
        .map_or(0, |row| {
            row.iter()
                .map(|run| width(&run.text))
                .fold(0, u32::saturating_add)
                .min(columns)
        })
}

fn uncovered(placement: &Placement, cover: &Drawing, columns: u32) -> Vec<Placement> {
    let visible = placement.visible;
    let mut pieces: Vec<Placement> = Vec::new();
    for y in visible.y..visible.bottom() {
        let x = covered(cover, y, columns).max(visible.x);
        if x >= visible.right() {
            continue;
        }
        if let Some(last) = pieces.last_mut()
            && last.visible.x == x
            && last.visible.bottom() == y
        {
            last.visible.height += 1;
            continue;
        }
        pieces.push(Placement {
            source: placement.source.clone(),
            area: placement.area,
            visible: Rect {
                x,
                y,
                width: visible.right() - x,
                height: 1,
            },
        });
    }
    pieces
}
