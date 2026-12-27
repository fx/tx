use super::{
    Area, Cell, Corners, Drawing, Edge, Frame, Glyph, Line, Nodes, Ornament, Placement, Rect,
    Region, Scene, Size, Stroke, Target, Undrawn,
    measure::{self, Axis, Extent, growable, padding, stretches},
};
use crate::{
    Content, Ink, Node, Outline, Padding, Proportions, Style, Theme, Tone, Variable, clusters,
    grid, width,
};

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

#[derive(Clone, Copy)]
struct Room {
    rect: Rect,
    clip: Clip,
    tone: Tone,
}

fn padded(rect: Rect, pad: Padding) -> Rect {
    Rect {
        x: rect.x.saturating_add(pad.x),
        y: rect.y.saturating_add(pad.y),
        width: rect.width.saturating_sub(pad.x.saturating_mul(2)),
        height: rect.height.saturating_sub(pad.y.saturating_mul(2)),
    }
}

fn border(rect: Rect, x: u32, y: u32, round: bool) -> Option<char> {
    let top = y == rect.y;
    let bottom = y == rect.bottom().saturating_sub(1);
    let left = x == rect.x;
    let right = x == rect.right().saturating_sub(1);
    match (top, bottom, left, right) {
        (true, _, true, _) => Some(if round { '╭' } else { '┌' }),
        (true, _, _, true) => Some(if round { '╮' } else { '┐' }),
        (_, true, true, _) => Some(if round { '╰' } else { '└' }),
        (_, true, _, true) => Some(if round { '╯' } else { '┘' }),
        (true, _, _, _) | (_, true, _, _) => Some('─'),
        (_, _, true, _) | (_, _, _, true) => Some('│'),
        _ => None,
    }
}

fn cells(rect: Rect) -> impl Iterator<Item = (u32, u32)> {
    (rect.y..rect.bottom()).flat_map(move |y| (rect.x..rect.right()).map(move |x| (x, y)))
}

fn ring(rect: Rect) -> impl Iterator<Item = (u32, u32)> {
    let last = rect.bottom().saturating_sub(1);
    let right = rect.right().saturating_sub(1);
    cells(rect).filter(move |&(x, y)| y == rect.y || y == last || x == rect.x || x == right)
}

fn spans(cells: impl IntoIterator<Item = (u32, u32)>) -> Vec<Rect> {
    let mut runs: Vec<Rect> = Vec::new();
    for (x, y) in cells {
        match runs.last_mut() {
            Some(run) if run.y == y && run.right() == x => run.width += 1,
            _ => runs.push(Rect {
                x,
                y,
                width: 1,
                height: 1,
            }),
        }
    }
    let mut merged: Vec<Rect> = Vec::new();
    for run in runs {
        match merged
            .iter_mut()
            .find(|above| above.x == run.x && above.width == run.width && above.bottom() == run.y)
        {
            Some(above) => above.height += 1,
            None => merged.push(run),
        }
    }
    merged
}

#[derive(Clone)]
struct Slot {
    cell: Cell,
    owner: Option<usize>,
    painted: u32,
}

struct Painter<'a> {
    theme: &'a Theme,
    scene: Scene<'a>,
    columns: u32,
    rows: u32,
    slots: Vec<Slot>,
    order: u32,
    images: Vec<Placement>,
    areas: Vec<Area>,
    lines: Vec<Line>,
    edges: Vec<(Edge, u32)>,
    targets: Vec<Target>,
    regions: Vec<Region>,
    wheels: Vec<Region>,
    focus: Option<String>,
}

impl Painter<'_> {
    fn index(&self, x: u32, y: u32) -> Option<usize> {
        (x < self.columns && y < self.rows)
            .then(|| usize::try_from(u64::from(y) * u64::from(self.columns) + u64::from(x)).ok())
            .flatten()
    }

    fn next(&mut self) -> u32 {
        self.order = self.order.saturating_add(1);
        self.order
    }

    fn slot(&self, x: u32, y: u32) -> Option<&Slot> {
        self.index(x, y).and_then(|index| self.slots.get(index))
    }

    fn slot_mut(&mut self, x: u32, y: u32) -> Option<&mut Slot> {
        self.index(x, y).and_then(|index| self.slots.get_mut(index))
    }

    fn blank(&mut self, x: u32, y: u32) {
        drop(
            self.slot_mut(x, y)
                .map(|slot| std::mem::take(&mut slot.cell.glyph)),
        );
    }

    fn release(&mut self, x: u32, y: u32) {
        match self.slot(x, y).map(|slot| &slot.cell.glyph) {
            Some(Glyph::Wide(_)) => self.blank(x.saturating_add(1), y),
            Some(Glyph::Covered) => self.blank(x.saturating_sub(1), y),
            _ => {}
        }
    }

    fn put(&mut self, x: u32, y: u32, glyph: Glyph, ink: Ink, owner: Option<usize>) {
        self.release(x, y);
        drop(self.slot_mut(x, y).map(|slot| {
            let next = Slot {
                cell: Cell {
                    glyph,
                    ink: Ink {
                        bg: slot.cell.ink.bg,
                        ..ink
                    },
                },
                owner,
                painted: slot.painted,
            };
            std::mem::replace(slot, next)
        }));
    }

    fn background(&mut self, visible: Rect, ink: Ink, corners: Corners, order: u32) {
        if visible.is_empty() {
            return;
        }
        for (x, y) in cells(visible) {
            self.release(x, y);
            let next = Slot {
                cell: Cell {
                    glyph: Glyph::Blank,
                    ink,
                },
                owner: None,
                painted: order,
            };
            drop(
                self.slot_mut(x, y)
                    .map(|slot| std::mem::replace(slot, next)),
            );
        }
        self.areas.push(Area {
            rect: visible,
            colour: ink.bg.unwrap_or(self.theme.background),
            corners,
        });
    }

    fn text(&mut self, line: &str, x: u32, y: u32, right: u32, ink: Ink) {
        let mut x = x;
        for (cluster, cells) in clusters(line) {
            if cells == 0 {
                continue;
            }
            if x.saturating_add(cells) > right {
                break;
            }
            if cells == 1 {
                self.put(x, y, Glyph::Narrow(cluster.to_owned()), ink, None);
            } else {
                self.put(x, y, Glyph::Wide(cluster.to_owned()), ink, None);
                self.put(x + 1, y, Glyph::Covered, ink, None);
            }
            x += cells;
        }
    }

    fn drawing(
        &mut self,
        drawing: &Drawing,
        rect: Rect,
        clip: Clip,
        order: u32,
        ink: impl Fn(Variable) -> Ink,
    ) {
        for (y, row) in (rect.y..clip.bottom).zip(&drawing.rows) {
            let mut x = rect.x;
            for run in row {
                let ink = ink(run.variable);
                let cells = width(&run.text);
                if self.theme.inverts(run.variable) {
                    let span = clip.visible(Rect {
                        x,
                        y,
                        width: cells,
                        height: 1,
                    });
                    self.background(span, ink, Corners::SQUARE, order);
                }
                self.text(&run.text, x, y, clip.right, ink);
                x = x.saturating_add(cells);
            }
        }
    }

    fn stroke(&mut self, stroke: Stroke, rect: Rect, ink: Ink, corners: Corners) -> usize {
        self.lines.push(Line {
            stroke,
            rect,
            colour: ink.fg,
            corners,
            shown: Vec::new(),
        });
        self.lines.len() - 1
    }

    fn frame(&mut self, rect: Rect, visible: Rect, title: Option<&str>, ink: Ink, round: bool) {
        let line = self.stroke(Stroke::Frame, rect, ink, Corners::of(round, rect, visible));
        for (x, y) in cells(visible) {
            if let Some(glyph) = border(rect, x, y, round) {
                self.put(x, y, Glyph::Drawn(Ornament::Line(glyph)), ink, Some(line));
            }
        }
        if let Some(title) = title.filter(|_| visible.height > 0) {
            let right = visible.right().min(rect.right().saturating_sub(2));
            self.text(title, rect.x.saturating_add(2), rect.y, right, ink);
        }
    }

    fn rule(&mut self, rect: Rect, visible: Rect, vertical: bool, ink: Ink) {
        let (stroke, glyph, area) = if vertical {
            let x = rect.x.saturating_add(rect.width.saturating_sub(1) / 2);
            let area = Rect {
                x,
                width: rect.width.min(1),
                ..rect
            };
            (Stroke::Down, '│', area)
        } else {
            let y = rect.y.saturating_add(rect.height.saturating_sub(1) / 2);
            let area = Rect {
                y,
                height: rect.height.min(1),
                ..rect
            };
            (Stroke::Across, '─', area)
        };
        let line = self.stroke(stroke, area, ink, Corners::SQUARE);
        let shown = Clip {
            right: visible.right(),
            bottom: visible.bottom(),
        }
        .visible(area);
        for (x, y) in cells(shown) {
            self.put(x, y, Glyph::Drawn(Ornament::Line(glyph)), ink, Some(line));
        }
    }

    fn stack(&mut self, children: &[Node], sizes: &[Extent], gap: u32, room: Room, axis: Axis) {
        let Room { rect, clip, tone } = room;
        let given = axis.main(rect.width, rect.height);
        let mains = measure::shares(children, sizes, gap, given, axis);
        let mut cursor = axis.main(rect.x, rect.y);
        for ((child, (width, height)), main) in children.iter().zip(sizes).zip(mains) {
            let cross = if stretches(child) && axis.fixed_across(child.sizing).is_none() {
                axis.cross(rect.width, rect.height)
            } else {
                axis.cross(*width, *height)
            };
            let placed = axis.rect(cursor, axis.cross(rect.x, rect.y), main, cross);
            self.place(child, placed, clip, tone);
            cursor = cursor.saturating_add(main).saturating_add(gap);
        }
    }

    fn column(&self, children: &[Node], available: u32) -> Vec<Extent> {
        children
            .iter()
            .map(|child| {
                let exact = stretches(child) && child.sizing.width.is_none();
                measure::measure(child, self.scene, available, exact)
            })
            .collect()
    }

    fn layer(&mut self, children: &[Node], room: Room) {
        let Room {
            rect: inner,
            clip,
            tone,
        } = room;
        for child in children {
            let fills = stretches(child) || growable(child);
            let wide = fills && child.sizing.width.is_none();
            let tall = fills && child.sizing.height.is_none();
            let (width, height) = measure::measure(child, self.scene, inner.width, wide);
            let placed = Rect {
                x: inner.x,
                y: inner.y,
                width: if wide { inner.width } else { width },
                height: if tall { inner.height } else { height },
            };
            self.place(child, placed, clip, tone);
        }
    }

    fn boxed(
        &mut self,
        node: &Node,
        title: Option<&str>,
        children: &[Node],
        room: Room,
        inherited: Tone,
    ) {
        let Room { rect, clip, tone } = room;
        let visible = clip.visible(rect);
        let edge = self.theme.resolve(inherited, &frame_style(&node.style)).ink;
        self.frame(rect, visible, title, edge, node.style.round);
        let inner = padded(
            Rect {
                x: rect.x.saturating_add(1),
                y: rect.y.saturating_add(1),
                width: rect.width.saturating_sub(2),
                height: rect.height.saturating_sub(2),
            },
            padding(node),
        );
        let sizes = self.column(children, inner.width);
        let room = Room {
            rect: inner,
            clip: clip.within(inner),
            tone,
        };
        self.stack(children, &sizes, 0, room, Axis::Vertical);
    }

    fn contents(&mut self, node: &Node, room: Room, inherited: Tone, order: u32) {
        let Room { rect, clip, tone } = room;
        let theme = self.theme;
        let ink = tone.ink;
        let inner = padded(rect, padding(node));
        let within = Room {
            rect: inner,
            clip: clip.within(inner),
            tone,
        };
        match &node.content {
            Content::Text(text) => {
                for (y, line) in (rect.y..clip.bottom).zip(text.split('\n')) {
                    self.text(line, rect.x, y, clip.right, ink);
                }
            }
            Content::Row { gap, children } => {
                let sizes = measure::row(children, *gap, inner.width, true, self.scene);
                self.stack(children, &sizes, *gap, within, Axis::Horizontal);
            }
            Content::Col { gap, children } => {
                let sizes = self.column(children, inner.width);
                self.stack(children, &sizes, *gap, within, Axis::Vertical);
            }
            Content::Box { title, children } => {
                self.boxed(node, title.as_deref(), children, room, inherited);
            }
            Content::Layer { children } => self.layer(children, within),
            Content::Rule { vertical } => {
                let edge = self.theme.resolve(inherited, &frame_style(&node.style)).ink;
                self.rule(rect, clip.visible(rect), *vertical, edge);
            }
            Content::Spinner => {
                if !clip.visible(rect).is_empty() {
                    let glyph = Ornament::Spinner(super::spinner(self.scene.nodes.now()));
                    self.put(rect.x, rect.y, Glyph::Drawn(glyph), ink, None);
                }
            }
            Content::Image(source) => {
                let visible = clip.visible(rect);
                if !visible.is_empty() {
                    self.images.push(Placement {
                        source: source.clone(),
                        area: rect,
                        visible,
                        sized: measure::sized(node.sizing, source, self.scene),
                        placeholder: self.theme.paint(Variable::Muted, ink.bg).fg,
                    });
                }
            }
            Content::Grid(grid) => {
                let drawing = grid::drawn(grid, rect.width);
                self.drawing(&drawing, rect, clip, order, |variable| {
                    theme.paint(variable, ink.bg)
                });
            }
            Content::Interactive(interactive) => {
                let drawing = self.scene.nodes.draw(interactive, rect.width, rect.height);
                self.drawing(&drawing, rect, clip, order, |variable| {
                    theme.active(variable, ink.bg)
                });
            }
        }
    }

    fn place(&mut self, node: &Node, rect: Rect, clip: Clip, inherited: Tone) {
        let order = self.next();
        let tone = self.theme.resolve(inherited, &node.style);
        let ink = tone.ink;
        let clip = clip.within(rect);
        let visible = clip.visible(rect);
        let corners = Corners::of(node.style.round, rect, visible);
        if self.theme.backs(&node.style) {
            self.background(visible, ink, corners, order);
        }
        self.point(&node.style, visible, corners);
        if node.style.focus {
            self.focus.clone_from(&node.style.href);
        }
        self.contents(node, Room { rect, clip, tone }, inherited, order);
        if let Some(outline) = node.style.outline
            && !visible.is_empty()
        {
            let colour = match outline {
                Outline::Chrome => self.theme.paint(Variable::Chrome, ink.bg).fg,
                Outline::Color(colour) => colour,
            };
            let edge = Edge {
                rect: visible,
                colour,
                corners,
                shown: Vec::new(),
            };
            self.edges.push((edge, order));
        }
    }

    fn point(&mut self, style: &Style, visible: Rect, corners: Corners) {
        if visible.is_empty() {
            return;
        }
        if style.click.is_some() || style.href.is_some() {
            self.targets.push(Target {
                click: style.click.clone(),
                href: style.href.clone(),
                highlight: style.highlight != Some(false),
                area: visible,
                corners,
            });
        }
        let region = |id: &String| Region {
            id: id.clone(),
            area: visible,
        };
        self.regions.extend(style.hover.as_ref().map(region));
        self.wheels.extend(style.wheel.as_ref().map(region));
    }

    fn cover(&mut self, cover: &Drawing, canvas: Ink) {
        let order = self.next();
        let rows = (0..self.rows)
            .map(|y| Rect {
                x: 0,
                y,
                width: covered(cover, y, self.columns),
                height: 1,
            })
            .filter(|row| !row.is_empty())
            .collect::<Vec<_>>();
        for row in spans(rows.iter().flat_map(|row| cells(*row))) {
            self.background(row, canvas, Corners::SQUARE, order);
        }
        let whole = Rect {
            x: 0,
            y: 0,
            width: self.columns,
            height: self.rows,
        };
        let clip = Clip {
            right: self.columns,
            bottom: self.rows,
        };
        let theme = self.theme;
        self.drawing(cover, whole, clip, order, |variable| {
            theme.paint(variable, canvas.bg)
        });
    }

    fn owned(&self, line: usize, rect: Rect) -> Vec<Rect> {
        let screen = Clip {
            right: self.columns,
            bottom: self.rows,
        };
        spans(
            cells(screen.visible(rect))
                .filter(|&(x, y)| self.slot(x, y).is_some_and(|slot| slot.owner == Some(line))),
        )
    }

    fn outlined(&self, edge: &Edge, order: u32) -> Vec<Rect> {
        spans(
            ring(edge.rect)
                .filter(|&(x, y)| self.slot(x, y).is_some_and(|slot| slot.painted <= order)),
        )
    }

    fn finish(self, size: Size) -> Frame {
        let lines = self
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| Line {
                shown: self.owned(index, line.rect),
                ..line.clone()
            })
            .filter(|line| !line.shown.is_empty())
            .collect();
        let edges = self
            .edges
            .iter()
            .map(|(edge, order)| Edge {
                shown: self.outlined(edge, *order),
                ..edge.clone()
            })
            .filter(|edge| !edge.shown.is_empty())
            .collect();
        Frame {
            size,
            cells: self.slots.into_iter().map(|slot| slot.cell).collect(),
            images: self.images,
            areas: self.areas,
            lines,
            edges,
            targets: self.targets,
            regions: self.regions,
            wheels: self.wheels,
            focus: self.focus,
        }
    }
}

#[must_use]
pub fn layout(node: &Node, size: Size, theme: &Theme) -> Frame {
    compose(node, size, theme, &Undrawn, &Proportions::default(), None)
}

#[must_use]
pub fn compose(
    node: &Node,
    size: Size,
    theme: &Theme,
    nodes: &dyn Nodes,
    proportions: &Proportions,
    cover: Option<&Drawing>,
) -> Frame {
    let columns = u32::from(size.columns);
    let rows = u32::from(size.rows);
    let canvas = theme.canvas();
    let blank = Slot {
        cell: Cell {
            glyph: Glyph::Blank,
            ink: canvas,
        },
        owner: None,
        painted: 0,
    };
    let count = usize::from(size.columns) * usize::from(size.rows);
    let scene = Scene { nodes, proportions };
    let mut painter = Painter {
        theme,
        scene,
        columns,
        rows,
        slots: vec![blank; count],
        order: 0,
        images: Vec::new(),
        areas: Vec::new(),
        lines: Vec::new(),
        edges: Vec::new(),
        targets: Vec::new(),
        regions: Vec::new(),
        wheels: Vec::new(),
        focus: None,
    };
    let (width, height) = match node.content {
        Content::Image(_) => measure::measure(node, scene, columns, false),
        _ => (
            node.sizing.width.unwrap_or(columns),
            node.sizing.height.unwrap_or(rows),
        ),
    };
    let rect = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let clip = Clip {
        right: columns,
        bottom: rows,
    };
    painter.place(node, rect, clip, theme.tone(Variable::Content, None));
    if let Some(cover) = cover {
        painter.cover(cover, canvas);
        painter.images = painter
            .images
            .iter()
            .flat_map(|placement| uncovered(placement, cover, columns))
            .collect();
    }
    painter.finish(size)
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
            sized: placement.sized,
            placeholder: placement.placeholder,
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
