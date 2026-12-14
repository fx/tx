use super::{Nodes, Rect};
use crate::{Content, Node, Padding, Sizing, grid, width};

pub(super) type Extent = (u32, u32);

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    pub(super) fn main(self, horizontal: u32, vertical: u32) -> u32 {
        match self {
            Self::Horizontal => horizontal,
            Self::Vertical => vertical,
        }
    }

    pub(super) fn cross(self, horizontal: u32, vertical: u32) -> u32 {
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

    pub(super) fn fixed_across(self, sizing: Sizing) -> Option<u32> {
        match self {
            Self::Horizontal => sizing.height,
            Self::Vertical => sizing.width,
        }
    }

    pub(super) fn rect(self, main_start: u32, cross_start: u32, main: u32, cross: u32) -> Rect {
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

pub(super) fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn grows(node: &Node, axis: Axis) -> bool {
    node.sizing.grow && axis.fixed(node.sizing).is_none()
}

pub(super) fn stretches(node: &Node) -> bool {
    matches!(
        node.content,
        Content::Row { .. }
            | Content::Col { .. }
            | Content::Box { .. }
            | Content::Layer { .. }
            | Content::Rule { .. }
            | Content::Grid(_)
    )
}

pub(super) fn padding(node: &Node) -> Padding {
    match node.content {
        Content::Row { .. } | Content::Col { .. } | Content::Box { .. } | Content::Layer { .. } => {
            node.sizing.pad
        }
        _ => Padding::default(),
    }
}

fn gaps(gap: u32, children: usize) -> u32 {
    gap.saturating_mul(count(children.saturating_sub(1)))
}

fn stacked(sizes: &[Extent], gap: u32, axis: Axis) -> Extent {
    let main = sizes
        .iter()
        .map(|(width, height)| axis.main(*width, *height))
        .fold(gaps(gap, sizes.len()), u32::saturating_add);
    let cross = sizes
        .iter()
        .map(|(width, height)| axis.cross(*width, *height))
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
            | Content::Box { children, .. }
            | Content::Layer { children } => children.iter().any(adapts),
            Content::Text(_)
            | Content::Rule { .. }
            | Content::Spinner
            | Content::Image(_)
            | Content::Interactive(_) => false,
        }
}

fn across(children: &[Node], gap: u32, available: u32, nodes: &dyn Nodes) -> Vec<Extent> {
    let fixed: Vec<Option<Extent>> = children
        .iter()
        .map(|child| (!adapts(child)).then(|| measure(child, nodes, available, false)))
        .collect();
    let adapting = count(fixed.iter().filter(|child| child.is_none()).count());
    let used = fixed
        .iter()
        .flatten()
        .map(|(width, _)| *width)
        .fold(gaps(gap, children.len()), u32::saturating_add);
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

pub(super) fn shares(
    children: &[Node],
    sizes: &[Extent],
    gap: u32,
    given: u32,
    axis: Axis,
) -> Vec<u32> {
    let growing = count(children.iter().filter(|child| grows(child, axis)).count());
    let fixed = children
        .iter()
        .zip(sizes)
        .filter(|(child, _)| !grows(child, axis))
        .map(|(_, (width, height))| axis.main(*width, *height))
        .fold(gaps(gap, children.len()), u32::saturating_add);
    let left = given.saturating_sub(fixed);
    let share = left.checked_div(growing).unwrap_or(0);
    let extra = left.checked_rem(growing).unwrap_or(0);
    let mut grown = 0;
    children
        .iter()
        .zip(sizes)
        .map(|(child, (width, height))| {
            if grows(child, axis) {
                grown += 1;
                share + u32::from(grown <= extra)
            } else {
                axis.main(*width, *height)
            }
        })
        .collect()
}

pub(super) fn row(
    children: &[Node],
    gap: u32,
    available: u32,
    exact: bool,
    nodes: &dyn Nodes,
) -> Vec<Extent> {
    let sizes = across(children, gap, available, nodes);
    let given = if exact {
        available
    } else {
        stacked(&sizes, gap, Axis::Horizontal).0
    };
    let widths = shares(children, &sizes, gap, given, Axis::Horizontal);
    children
        .iter()
        .zip(sizes)
        .zip(widths)
        .map(|((child, size), allotted)| {
            if grows(child, Axis::Horizontal) {
                (allotted, measure(child, nodes, allotted, true).1)
            } else {
                size
            }
        })
        .collect()
}

pub(super) fn column(children: &[Node], available: u32, nodes: &dyn Nodes) -> Vec<Extent> {
    children
        .iter()
        .map(|child| measure(child, nodes, available, false))
        .collect()
}

fn content(node: &Node, nodes: &dyn Nodes, available: u32, exact: bool) -> Extent {
    match &node.content {
        Content::Text(text) => {
            let widest = text.split('\n').map(width).max().unwrap_or(0);
            (widest, count(text.split('\n').count()))
        }
        Content::Row { gap, children } => stacked(
            &row(children, *gap, available, exact, nodes),
            *gap,
            Axis::Horizontal,
        ),
        Content::Col { gap, children } => {
            stacked(&column(children, available, nodes), *gap, Axis::Vertical)
        }
        Content::Box { children, .. } => stacked(
            &column(children, available.saturating_sub(2), nodes),
            0,
            Axis::Vertical,
        ),
        Content::Layer { children } => {
            let sizes = column(children, available, nodes);
            (
                sizes.iter().map(|(width, _)| *width).max().unwrap_or(0),
                sizes.iter().map(|(_, height)| *height).max().unwrap_or(0),
            )
        }
        Content::Rule { vertical: true } => (1, 0),
        Content::Rule { vertical: false } => (0, 1),
        Content::Spinner => (1, 1),
        Content::Image(_) => (0, 0),
        Content::Grid(grid) => grid::size(grid, available),
        Content::Interactive(interactive) => nodes.measure(interactive),
    }
}

pub(super) fn measure(node: &Node, nodes: &dyn Nodes, available: u32, exact: bool) -> Extent {
    let exact = exact || node.sizing.width.is_some();
    let available = node.sizing.width.unwrap_or(available);
    let pad = padding(node);
    let inner = available.saturating_sub(pad.x.saturating_mul(2));
    let (across, down) = content(node, nodes, inner, exact);
    let padded = (
        across.saturating_add(pad.x.saturating_mul(2)),
        down.saturating_add(pad.y.saturating_mul(2)),
    );
    let natural = match &node.content {
        Content::Box { title, .. } => {
            let titled = title
                .as_deref()
                .map_or(0, |title| width(title).saturating_add(4));
            (
                padded.0.saturating_add(2).max(titled),
                padded.1.saturating_add(2),
            )
        }
        _ => padded,
    };
    (
        node.sizing.width.unwrap_or(natural.0),
        node.sizing.height.unwrap_or(natural.1),
    )
}
