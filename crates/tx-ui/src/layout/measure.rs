use super::{Rect, Scene};
use crate::{Content, Node, Padding, Sizing, Source, grid, width};

const PICTURE_BOUND: f64 = 8192.0;
const SLACK: f64 = 1e-9;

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

pub(super) fn growable(node: &Node) -> bool {
    node.sizing.grow && !matches!(node.content, Content::Image(_))
}

fn grows(node: &Node, axis: Axis) -> bool {
    growable(node) && axis.fixed(node.sizing).is_none()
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

fn across(children: &[Node], gap: u32, available: u32, scene: Scene<'_>) -> Vec<Extent> {
    let fixed: Vec<Option<Extent>> = children
        .iter()
        .map(|child| (!adapts(child)).then(|| measure(child, scene, available, false)))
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
        .map(|(child, measured)| measured.unwrap_or_else(|| measure(child, scene, share, false)))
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
    scene: Scene<'_>,
) -> Vec<Extent> {
    let sizes = across(children, gap, available, scene);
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
                (allotted, measure(child, scene, allotted, true).1)
            } else {
                size
            }
        })
        .collect()
}

pub(super) fn column(children: &[Node], available: u32, scene: Scene<'_>) -> Vec<Extent> {
    children
        .iter()
        .map(|child| measure(child, scene, available, false))
        .collect()
}

fn content(node: &Node, scene: Scene<'_>, available: u32, exact: bool) -> Extent {
    match &node.content {
        Content::Text(text) => {
            let widest = text.split('\n').map(width).max().unwrap_or(0);
            (widest, count(text.split('\n').count()))
        }
        Content::Row { gap, children } => stacked(
            &row(children, *gap, available, exact, scene),
            *gap,
            Axis::Horizontal,
        ),
        Content::Col { gap, children } => {
            stacked(&column(children, available, scene), *gap, Axis::Vertical)
        }
        Content::Box { children, .. } => stacked(
            &column(children, available.saturating_sub(2), scene),
            0,
            Axis::Vertical,
        ),
        Content::Layer { children } => {
            let sizes = column(children, available, scene);
            (
                sizes.iter().map(|(width, _)| *width).max().unwrap_or(0),
                sizes.iter().map(|(_, height)| *height).max().unwrap_or(0),
            )
        }
        Content::Rule { vertical: true } => (1, 0),
        Content::Rule { vertical: false } => (0, 1),
        Content::Spinner => (1, 1),
        Content::Image(source) => picture(node.sizing, source, available, scene),
        Content::Grid(grid) => grid::size(grid, available),
        Content::Interactive(interactive) => scene.nodes.measure(interactive),
    }
}

pub(super) fn measure(node: &Node, scene: Scene<'_>, available: u32, exact: bool) -> Extent {
    let exact = exact || node.sizing.width.is_some();
    let available = node.sizing.width.unwrap_or(available);
    let pad = padding(node);
    let inner = available.saturating_sub(pad.x.saturating_mul(2));
    let (across, down) = content(node, scene, inner, exact);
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

pub(crate) fn whole(value: f64) -> u32 {
    if value.is_nan() || value < 1.0 {
        return 0;
    }
    let (mut low, mut high) = (0, u32::MAX);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if f64::from(middle) <= value {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

fn exact(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

fn nearest(value: f64) -> u32 {
    whole(value + 0.5 + SLACK)
}

pub(super) fn sized(sizing: Sizing, source: &Source, scene: Scene<'_>) -> bool {
    (sizing.width.is_some() && sizing.height.is_some()) || scene.proportions.get(source).is_some()
}

fn picture(sizing: Sizing, source: &Source, available: u32, scene: Scene<'_>) -> Extent {
    let cell = scene.proportions.cell();
    let (wide, tall) = (exact(cell.width()), exact(cell.height()));
    let (across, down) = scene.proportions.get(source).map_or((tall, tall), |size| {
        (exact(size.width()), exact(size.height()))
    });
    let widest = whole(PICTURE_BOUND / wide);
    let tallest = whole(PICTURE_BOUND / tall);
    let bounded = |cells: u32, most: u32| cells.max(1).min(most);
    let rows = |columns: u32| match columns {
        0 => 0,
        columns => bounded(
            nearest(f64::from(columns) * wide * down / across / tall),
            tallest,
        ),
    };
    let columns = |rows: u32| match rows {
        0 => 0,
        rows => bounded(
            nearest(f64::from(rows) * tall * across / down / wide),
            widest,
        ),
    };
    match (sizing.width, sizing.height) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, rows(width)),
        (None, Some(height)) => (columns(height), height),
        (None, None) => {
            let own = bounded(nearest(across / wide), widest);
            if own > available {
                (available, rows(available))
            } else {
                (own, bounded(nearest(down / tall), tallest))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{exact, nearest};

    #[test]
    fn a_value_just_below_a_half_rounds_down_at_any_size() {
        assert_eq!(nearest(1.499_999_5), 1);
        assert_eq!(nearest(200.499_9), 200);
        assert_eq!(nearest(974.499_999), 974);
    }

    #[test]
    fn an_exact_half_rounds_up_at_any_size() {
        assert_eq!(nearest(0.5), 1);
        assert_eq!(nearest(2.5), 3);
        assert_eq!(nearest(0.1 * 3.0 * 5.0), 2);
        assert_eq!(nearest(200.5), 201);
        assert_eq!(nearest(974.5), 975);
    }

    #[test]
    fn a_half_that_single_precision_lands_below_still_rounds_up() {
        let cell = exact(8.4_f32);
        assert_eq!(nearest(5.0 * cell * 100.0 / 84.0 / 20.0), 3);
        assert_eq!(nearest(401.0 * cell * 100.0 / 84.0 / 20.0), 201);
        assert!(f64::from(8.4_f32) * 5.0 * 100.0 / 84.0 / 20.0 < 2.5);
    }

    #[test]
    fn a_picture_just_short_of_a_half_rounds_down_at_any_size() {
        let cell = exact(8.4_f32);
        let short = exact(99.999_95_f32);
        assert_eq!(nearest(401.0 * cell * short / 84.0 / 20.0), 200);
        assert_eq!(nearest(5.0 * cell * exact(99.999_9_f32) / 84.0 / 20.0), 2);
    }
}
