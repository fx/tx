use std::{ops::Range, sync::Arc};

use gpui::{
    AnyElement, Bounds, ContentMask, Div, FontId, FontWeight, Hsla, ObjectFit, Pixels, RenderImage,
    ShapedGlyph, ShapedLine, SharedString, Window, canvas, div, point, prelude::*, px, rgb, rgba,
    size,
};
use tx_ui::{
    AddressLine, Area, Cache, Color, Corner, Corners, Edge, Frame, Glyph, Line, Ornament, Picture,
    Placement, Rect, Request, State, Stroke, Target, Theme, Variable, requested,
};

use crate::Cell;

const PLACEHOLDER: &str = "░";
const ROUNDING: f32 = 0.4;
const INSET: f32 = 1.0 / 16.0;
const LONGEST: u32 = 65_535;

#[derive(Clone, Copy)]
pub struct Metrics {
    pub cell: Cell,
    pub scale: f32,
}

impl Metrics {
    fn snapped(self, length: f32) -> Pixels {
        px((length * self.scale - 0.5).ceil() / self.scale)
    }

    fn half(self) -> Pixels {
        self.snapped(self.cell.width / 2.0)
    }

    fn middle(self) -> Pixels {
        self.snapped(self.cell.height / 2.0)
    }

    fn left(self, cells: u32) -> Pixels {
        self.snapped(units(cells) * self.cell.width)
    }

    fn top(self, cells: u32) -> Pixels {
        self.snapped(units(cells) * self.cell.height)
    }

    fn width(self, rect: Rect) -> Pixels {
        self.left(rect.x.saturating_add(rect.width.min(LONGEST))) - self.left(rect.x)
    }

    fn height(self, rect: Rect) -> Pixels {
        self.top(rect.y.saturating_add(rect.height.min(LONGEST))) - self.top(rect.y)
    }
}

fn units(cells: u32) -> f32 {
    let [high, low] = [cells >> 16, cells & 0xffff]
        .map(|half| f32::from(u16::try_from(half).unwrap_or(u16::MAX)));
    high * 65_536.0 + low
}

#[derive(Debug, PartialEq)]
struct Run {
    x: u32,
    y: u32,
    cells: u32,
    text: String,
    fg: Color,
    bold: bool,
    wide: bool,
}

fn count(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

fn runs(frame: &Frame) -> Vec<Run> {
    let mut runs = Vec::new();
    for (y, row) in frame.rows().enumerate() {
        let y = count(y);
        let mut current: Option<Run> = None;
        for (x, cell) in row.iter().enumerate() {
            let x = count(x);
            let mut spun = [0; 4];
            let (text, cells) = match &cell.glyph {
                Glyph::Covered => continue,
                Glyph::Blank | Glyph::Drawn(Ornament::Line(_)) => (" ", 1),
                Glyph::Drawn(Ornament::Spinner(glyph)) => (&*glyph.encode_utf8(&mut spun), 1),
                Glyph::Narrow(cluster) => (cluster.as_str(), 1),
                Glyph::Wide(cluster) => (cluster.as_str(), 2),
            };
            let joins = cells == 1
                && current.as_ref().is_some_and(|run| {
                    !run.wide
                        && run.fg == cell.ink.fg
                        && run.bold == cell.ink.bold
                        && run.x + run.cells == x
                });
            if joins && let Some(run) = current.as_mut() {
                run.text.push_str(text);
                run.cells += 1;
                continue;
            }
            runs.extend(current.take());
            current = Some(Run {
                x,
                y,
                cells,
                text: text.to_owned(),
                fg: cell.ink.fg,
                bold: cell.ink.bold,
                wide: cells == 2,
            });
        }
        runs.extend(current);
    }
    runs.retain(|run| run.text.chars().any(|part| part != ' '));
    runs
}

fn text(run: Run, metrics: Metrics) -> AnyElement {
    let mut element = placed(
        metrics,
        Rect {
            x: run.x,
            y: run.y,
            width: run.cells,
            height: 1,
        },
    )
    .overflow_hidden()
    .whitespace_nowrap()
    .text_color(rgb(run.fg.rgb()));
    if run.bold {
        element = element.font_weight(FontWeight::BOLD);
    }
    element
        .child(SharedString::from(run.text))
        .into_any_element()
}

fn placed(metrics: Metrics, rect: Rect) -> Div {
    div()
        .absolute()
        .left(metrics.left(rect.x))
        .top(metrics.top(rect.y))
        .w(metrics.width(rect))
        .h(metrics.height(rect))
}

fn rounded(element: Div, corners: Corners, radius: Pixels) -> Div {
    let mut element = element;
    if corners.rounds(Corner::TopLeft) {
        element = element.rounded_tl(radius);
    }
    if corners.rounds(Corner::TopRight) {
        element = element.rounded_tr(radius);
    }
    if corners.rounds(Corner::BottomRight) {
        element = element.rounded_br(radius);
    }
    if corners.rounds(Corner::BottomLeft) {
        element = element.rounded_bl(radius);
    }
    element
}

fn radius(rows: u32, metrics: Metrics) -> Pixels {
    if rows == 1 {
        px(metrics.cell.height / 2.0)
    } else {
        px(metrics.cell.height * ROUNDING)
    }
}

fn area(area: &Area, metrics: Metrics) -> AnyElement {
    rounded(
        placed(metrics, area.rect).bg(rgb(area.colour.rgb())),
        area.corners,
        radius(area.rect.height, metrics),
    )
    .into_any_element()
}

pub fn highlight(target: &Target, metrics: Metrics, theme: &Theme) -> AnyElement {
    rounded(
        placed(metrics, target.area).bg(rgba(theme.highlights.hover.rgba())),
        target.corners,
        radius(target.area.height, metrics),
    )
    .into_any_element()
}

pub fn address(line: &AddressLine, metrics: Metrics, theme: &Theme) -> AnyElement {
    let ink = theme.paint(Variable::Chrome, Some(theme.background));
    let rect = Rect {
        x: 0,
        y: u32::from(line.row),
        width: tx_ui::width(&line.text),
        height: 1,
    };
    let mut element = placed(metrics, rect)
        .overflow_hidden()
        .whitespace_nowrap()
        .bg(rgb(ink.bg.unwrap_or(theme.background).rgb()))
        .text_color(rgb(ink.fg.rgb()));
    if ink.bold {
        element = element.font_weight(FontWeight::BOLD);
    }
    element
        .child(SharedString::from(line.text.clone()))
        .into_any_element()
}

pub fn selected(cells: Rect, metrics: Metrics, theme: &Theme) -> AnyElement {
    placed(metrics, cells)
        .bg(rgba(theme.highlights.selection.rgba()))
        .into_any_element()
}

fn within(rect: Rect, shown: Rect, metrics: Metrics) -> (Pixels, Pixels) {
    (
        metrics.left(rect.x) - metrics.left(shown.x),
        metrics.top(rect.y) - metrics.top(shown.y),
    )
}

fn piece(
    rect: Rect,
    shown: Rect,
    metrics: Metrics,
    shape: impl FnOnce(Pixels, Pixels) -> Div,
) -> AnyElement {
    let (left, top) = within(rect, shown, metrics);
    placed(metrics, shown)
        .overflow_hidden()
        .child(shape(left, top))
        .into_any_element()
}

fn stroke(line: &Line, left: Pixels, top: Pixels, metrics: Metrics) -> Div {
    let (half, middle) = (metrics.half(), metrics.middle());
    let colour = rgb(line.colour.rgb());
    let drawn = div().absolute();
    let joined = Rect {
        width: line.rect.width.saturating_sub(1),
        height: line.rect.height.saturating_sub(1),
        ..line.rect
    };
    match line.stroke {
        Stroke::Frame => rounded(
            drawn
                .left(left + half)
                .top(top + middle)
                .w(metrics.width(joined))
                .h(metrics.height(joined))
                .border_1()
                .border_color(colour),
            line.corners,
            px(metrics.cell.height * ROUNDING),
        ),
        Stroke::Across => drawn
            .left(left)
            .top(top + middle)
            .w(metrics.width(line.rect))
            .h(px(1.0))
            .bg(colour),
        Stroke::Down => drawn
            .left(left + half)
            .top(top)
            .w(px(1.0))
            .h(metrics.height(line.rect))
            .bg(colour),
    }
}

fn lines(line: &Line, metrics: Metrics) -> impl Iterator<Item = AnyElement> {
    line.shown.iter().map(move |shown| {
        piece(line.rect, *shown, metrics, |left, top| {
            stroke(line, left, top, metrics)
        })
    })
}

fn edges(edge: &Edge, metrics: Metrics) -> impl Iterator<Item = AnyElement> {
    edge.shown.iter().map(move |shown| {
        piece(edge.rect, *shown, metrics, |left, top| {
            rounded(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(metrics.width(edge.rect))
                    .h(metrics.height(edge.rect))
                    .border_1()
                    .border_color(rgb(edge.colour.rgb())),
                edge.corners,
                radius(edge.rect.height, metrics),
            )
        })
    })
}

pub fn request(placement: &Placement, metrics: Metrics) -> Request {
    requested(
        placement,
        metrics.cell.width,
        metrics.cell.height,
        metrics.scale,
    )
}

pub type Shown = Option<Arc<RenderImage>>;

pub fn state(state: Option<&State<Shown>>) -> &'static str {
    match state {
        Some(State::Ready(Some(_))) => "drawn",
        Some(State::Failed) => "placeholder",
        Some(State::Loading | State::Ready(None)) | None => "loading",
    }
}

pub fn picture(picture: Picture) -> Option<Arc<RenderImage>> {
    let mut pixels = picture.rgba;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    image::RgbaImage::from_raw(picture.width, picture.height, pixels)
        .map(|buffer| Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

fn drawn(placement: &Placement, metrics: Metrics) -> Bounds<Pixels> {
    let area = placement.area;
    Bounds {
        origin: point(metrics.left(area.x), metrics.top(area.y)),
        size: size(
            metrics
                .left(area.width.min(LONGEST))
                .min(metrics.width(area)),
            metrics
                .top(area.height.min(LONGEST))
                .min(metrics.height(area)),
        ),
    }
}

fn mask(shown: Rect, metrics: Metrics) -> ContentMask<Pixels> {
    let piece = Bounds {
        origin: point(metrics.left(shown.x), metrics.top(shown.y)),
        size: size(metrics.width(shown), metrics.height(shown)),
    };
    ContentMask {
        bounds: piece.dilate(px(-INSET / metrics.scale)),
    }
}

fn painted(
    whole: Bounds<Pixels>,
    paint: impl FnOnce(Bounds<Pixels>, &mut Window) + 'static,
) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint(bounds, window),
    )
    .absolute()
    .left(whole.left())
    .top(whole.top())
    .w(whole.size.width)
    .h(whole.size.height)
    .into_any_element()
}

fn pictured(placement: &Placement, picture: &Arc<RenderImage>, metrics: Metrics) -> AnyElement {
    let masks: Vec<ContentMask<Pixels>> = placement
        .shown
        .iter()
        .map(|shown| mask(*shown, metrics))
        .collect();
    let picture = Arc::clone(picture);
    painted(drawn(placement, metrics), move |bounds, window| {
        let fitted = ObjectFit::Contain.get_bounds(bounds, picture.size(0));
        for mask in masks {
            window.with_content_mask(Some(mask), |window| {
                drop(window.paint_image(
                    bounds,
                    fitted,
                    gpui::Corners::default(),
                    Arc::clone(&picture),
                    0,
                    false,
                ));
            });
        }
    })
}

#[derive(Debug, PartialEq)]
struct Patch {
    mask: ContentMask<Pixels>,
    columns: Range<usize>,
    rows: Vec<Pixels>,
}

fn patch(visible: Rect, shown: Rect, metrics: Metrics) -> Patch {
    let column = |x: u32| usize::try_from(x.saturating_sub(visible.x)).unwrap_or(0);
    let first = shown.x.saturating_sub(1).max(visible.x);
    let last = shown.right().saturating_add(1).min(visible.right());
    let top = shown.y.saturating_sub(1).max(visible.y);
    let bottom = shown.bottom().saturating_add(1).min(visible.bottom());
    Patch {
        mask: mask(shown, metrics),
        columns: column(first)..column(last),
        rows: (top..bottom).map(|row| metrics.top(row)).collect(),
    }
}

fn pattern(line: &ShapedLine) -> Vec<(FontId, ShapedGlyph)> {
    line.runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| (run.font_id, glyph.clone())))
        .collect()
}

fn missing(placement: &Placement, metrics: Metrics) -> AnyElement {
    let visible = placement.visible;
    let patches: Vec<Patch> = placement
        .shown
        .iter()
        .map(|shown| patch(visible, *shown, metrics))
        .collect();
    let text = PLACEHOLDER.repeat(usize::try_from(visible.width).unwrap_or(0));
    let left = metrics.left(visible.x);
    let colour = Hsla::from(rgb(placement.placeholder.rgb()));
    painted(drawn(placement, metrics), move |_, window| {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let height = window.pixel_snap(window.line_height());
        let run = style.to_run(text.len());
        let line =
            window
                .text_system()
                .shape_line(SharedString::from(text), font_size, &[run], None);
        let glyphs = pattern(&line);
        let baseline = (height - line.ascent - line.descent) / 2.0 + line.ascent;
        for patch in patches {
            let glyphs = glyphs.get(patch.columns).unwrap_or(&[]);
            window.with_content_mask(Some(patch.mask), |window| {
                window.paint_layer(|window| {
                    for top in patch.rows {
                        for (font, glyph) in glyphs {
                            let origin = point(left, top + baseline) + glyph.position;
                            drop(window.paint_glyph(origin, *font, glyph.id, font_size, colour));
                        }
                    }
                });
            });
        }
    })
}

fn image(
    placement: &Placement,
    state: Option<&State<Shown>>,
    metrics: Metrics,
) -> Option<AnyElement> {
    match state? {
        State::Ready(Some(picture)) => Some(pictured(placement, picture, metrics)),
        State::Failed => Some(missing(placement, metrics)),
        State::Loading | State::Ready(None) => None,
    }
}

pub fn elements(frame: &Frame, images: &Cache<Shown>, metrics: Metrics) -> Vec<AnyElement> {
    let mut elements: Vec<AnyElement> = frame
        .areas()
        .iter()
        .map(|shape| area(shape, metrics))
        .collect();
    elements.extend(frame.lines().iter().flat_map(|line| lines(line, metrics)));
    elements.extend(runs(frame).into_iter().map(|run| text(run, metrics)));
    let shown = frame
        .images()
        .iter()
        .filter(|placement| !placement.shown.is_empty());
    elements.extend(shown.filter_map(|placement| {
        image(placement, images.get(&request(placement, metrics)), metrics)
    }));
    elements.extend(frame.edges().iter().flat_map(|edge| edges(edge, metrics)));
    elements
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{RenderImage, point, px};
    use tx_ui::{
        Cache, Color, Content, Node, Placement, Rect, Request, Size, Sizing, Source, State, Style,
        Theme, layout,
    };

    use super::{
        LONGEST, Metrics, Run, Shown, count, drawn, elements, mask, patch, request, runs, units,
        within,
    };
    use crate::Cell;

    #[test]
    fn a_picture_whose_area_still_waits_on_its_proportions_is_only_measured() {
        let metrics = Metrics {
            cell: Cell::new(Some(8.0), 14.0, 20.0),
            scale: 2.0,
        };
        let area = Rect {
            x: 0,
            y: 0,
            width: 3,
            height: 2,
        };
        let placement = |source: Source, sized| Placement {
            source,
            area,
            visible: area,
            shown: vec![area],
            sized,
            placeholder: Theme::DEFAULT.dim,
        };
        let svg = Source::Svg(String::from("<svg/>"));
        assert_eq!(
            request(&placement(svg.clone(), false), metrics),
            Request::new(svg.clone(), 0, 0)
        );
        assert_eq!(
            request(&placement(svg.clone(), true), metrics),
            Request::new(svg, 48, 80)
        );
        let png = Source::Asset(String::from("a.png"));
        assert_eq!(
            request(&placement(png.clone(), false), metrics),
            request(&placement(png, true), metrics)
        );
    }

    const SCALES: [f32; 6] = [1.0, 1.2, 1.25, 1.33, 1.5, 2.0];

    fn metrics(scale: f32) -> Metrics {
        Metrics {
            cell: Cell::new(Some(8.43), 14.0, 20.0),
            scale,
        }
    }

    fn device(length: gpui::Pixels, metrics: Metrics) -> f32 {
        let device = f32::from(length) * metrics.scale;
        (device.abs() - 0.5).ceil().copysign(device)
    }

    fn rect(x: u32, y: u32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn every_piece_of_a_line_draws_it_through_the_same_device_pixels() {
        let whole = rect(0, 0, 90, 90);
        for scale in SCALES {
            let metrics = metrics(scale);
            for cell in 0..90 {
                let (left, top) = within(whole, rect(cell, cell, 1, 1), metrics);
                let across = device(left + metrics.half(), metrics);
                let down = device(top + metrics.middle(), metrics);
                assert_eq!(
                    [
                        across + device(metrics.left(cell), metrics),
                        down + device(metrics.top(cell), metrics),
                    ],
                    [metrics.half(), metrics.middle()].map(|length| device(length, metrics)),
                    "{cell} at {scale}"
                );
            }
        }
    }

    fn spans(whole: Rect, shown: Rect, metrics: Metrics) -> [[f32; 3]; 2] {
        let (left, top) = within(whole, shown, metrics);
        [
            [metrics.left(shown.x), metrics.width(shown), left],
            [metrics.top(shown.y), metrics.height(shown), top],
        ]
        .map(|[start, length, offset]| {
            let near = device(start, metrics);
            [
                near,
                near + device(length, metrics),
                near + device(offset, metrics),
            ]
        })
    }

    #[test]
    fn the_pieces_of_a_cut_shape_join_on_the_grid_and_hold_the_shape_in_place() {
        let square = |at: u32, cells: u32| rect(at, at, cells, cells);
        for scale in SCALES {
            for (width, height) in [(8.43, 20.0), (7.5, 17.3), (9.0, 21.0), (8.4, 19.9)] {
                let metrics = Metrics {
                    cell: Cell { width, height },
                    scale,
                };
                let edge = |cell: u32| {
                    [metrics.left(cell), metrics.top(cell)].map(|edge| device(edge, metrics))
                };
                for (at, cells) in (0..100).flat_map(|at| (2..24).map(move |cells| (at, cells))) {
                    let whole = square(at, cells);
                    let (start, end) = (edge(at), edge(at + cells));
                    for cut in 1..cells {
                        let middle = edge(at + cut);
                        let first = spans(whole, square(at, cut), metrics);
                        let last = spans(whole, square(at + cut, cells - cut), metrics);
                        for axis in [0, 1] {
                            let (start, middle, end) = (start[axis], middle[axis], end[axis]);
                            assert_eq!(
                                [first[axis], last[axis]],
                                [[start, middle, start], [middle, end, start]],
                                "{whole} cut at {cut}, {width} by {height} at {scale}"
                            );
                        }
                    }
                }
            }
        }
    }

    fn sides(placement: &Placement, metrics: Metrics) -> Vec<[f32; 4]> {
        placement
            .shown
            .iter()
            .map(|shown| {
                let bounds = mask(*shown, metrics).bounds;
                [
                    (f32::from(bounds.left()) * metrics.scale).floor(),
                    (f32::from(bounds.top()) * metrics.scale).floor(),
                    (f32::from(bounds.right()) * metrics.scale).ceil(),
                    (f32::from(bounds.bottom()) * metrics.scale).ceil(),
                ]
            })
            .collect()
    }

    fn cut(area: Rect, shown: Vec<Rect>) -> Placement {
        Placement {
            source: Source::Asset(String::from("a.png")),
            area,
            visible: area,
            shown,
            sized: true,
            placeholder: Theme::DEFAULT.dim,
        }
    }

    #[test]
    fn no_piece_of_a_picture_reaches_past_the_edges_of_its_cells() {
        for scale in SCALES {
            let metrics = metrics(scale);
            for x in 0..200 {
                for width in 1..60 {
                    let area = rect(x, x % 7, width, 3);
                    let cells = [
                        metrics.left(x),
                        metrics.top(area.y),
                        metrics.left(area.right()),
                        metrics.top(area.bottom()),
                    ]
                    .map(|edge| device(edge, metrics));
                    let placement = cut(area, vec![area]);
                    assert_eq!(sides(&placement, metrics), [cells], "{area} at {scale}");
                }
            }
        }
    }

    #[test]
    fn the_box_a_picture_is_fitted_into_is_inside_its_cells_and_no_larger_than_it_was_made_for() {
        for scale in SCALES {
            let metrics = metrics(scale);
            let made = |cells: u32, length: f32| device(px(units(cells) * length), metrics);
            for at in 0..200 {
                for cells in 1..60 {
                    let area = rect(at, at, cells, cells);
                    let whole = drawn(&cut(area, Vec::new()), metrics);
                    assert_eq!(
                        whole.origin,
                        point(metrics.left(at), metrics.top(at)),
                        "{area}"
                    );
                    let span = |near: u32, far: u32, edge: fn(Metrics, u32) -> gpui::Pixels| {
                        device(edge(metrics, far), metrics) - device(edge(metrics, near), metrics)
                    };
                    assert_eq!(
                        [whole.size.width, whole.size.height].map(|side| device(side, metrics)),
                        [
                            made(cells, metrics.cell.width).min(span(
                                at,
                                area.right(),
                                Metrics::left
                            )),
                            made(cells, metrics.cell.height).min(span(
                                at,
                                area.bottom(),
                                Metrics::top
                            )),
                        ],
                        "{area} at {scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_box_a_picture_is_fitted_into_is_a_pixel_smaller_only_where_its_cells_are_one_short() {
        let sides = |area: Rect, scale: f32| {
            let metrics = metrics(scale);
            let whole = drawn(&cut(area, Vec::new()), metrics);
            [whole.size.width, whole.size.height].map(|side| device(side, metrics))
        };
        assert_eq!(sides(rect(33, 1, 20, 10), 1.0), [169.0, 200.0]);
        assert_eq!(sides(rect(34, 1, 20, 10), 1.0), [168.0, 200.0]);
        assert_eq!(sides(rect(0, 0, 20, 1), 1.33), [224.0, 27.0]);
        assert_eq!(sides(rect(0, 1, 20, 1), 1.33), [224.0, 26.0]);
    }

    #[test]
    fn a_span_that_ends_past_the_largest_count_keeps_its_whole_length() {
        let image = |width: u32, height: u32| Node {
            sizing: Sizing {
                width: Some(width),
                height: Some(height),
                ..Sizing::default()
            },
            ..Node::new(Content::Image(Source::Svg(String::from("<svg/>"))))
        };
        let screen = Size {
            columns: 90,
            rows: 30,
        };
        for scale in SCALES {
            let metrics = metrics(scale);
            for at in [1_usize, 10, 29] {
                let start_at = count(at);
                for cells in [
                    LONGEST - start_at,
                    LONGEST - start_at + 1,
                    LONGEST,
                    70_000,
                    u32::MAX,
                ] {
                    let wide = Node::new(Content::Row {
                        gap: 0,
                        children: vec![Node::text(" ".repeat(at)), image(cells, 3)],
                    });
                    let tall = Node::col(vec![Node::text("\n".repeat(at - 1)), image(3, cells)]);
                    for (node, across) in [(wide, true), (tall, false)] {
                        let frame = layout(&node, screen, &Theme::DEFAULT);
                        let placement = &frame.images()[0];
                        let area = placement.area;
                        let whole = drawn(placement, metrics);
                        let (start, length, box_length, span, cell) = if across {
                            (
                                area.x,
                                area.width,
                                whole.size.width,
                                metrics.width(area),
                                metrics.cell.width,
                            )
                        } else {
                            (
                                area.y,
                                area.height,
                                whole.size.height,
                                metrics.height(area),
                                metrics.cell.height,
                            )
                        };
                        assert_eq!((start, length), (start_at, cells));
                        let wanted = units(cells.min(LONGEST)) * cell * scale;
                        for found in [box_length, span] {
                            let found = f32::from(found) * scale;
                            assert!(
                                (found - wanted).abs() < 1.5,
                                "{area} at {scale}: {found}, not {wanted}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn an_image_hidden_whole_adds_nothing_to_draw() {
        let metrics = metrics(1.0);
        let sized = |node: Node, width: u32| Node {
            sizing: Sizing {
                width: Some(width),
                height: Some(2),
                ..Sizing::default()
            },
            ..node
        };
        let source = Source::Svg(String::from("<svg/>"));
        let pixels = image::RgbaImage::new(1, 1);
        let picture = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        let panel = |width: u32| {
            sized(
                Node::new(Content::Row {
                    gap: 0,
                    children: Vec::new(),
                }),
                width,
            )
            .styled(Style {
                bg: Some(Color::new(0, 0xff, 0)),
                ..Style::default()
            })
        };
        let count = |state: State<Shown>, width: u32| {
            let image = sized(Node::new(Content::Image(source.clone())), 6);
            let frame = layout(
                &Node::new(Content::Layer {
                    children: vec![image, panel(width)],
                }),
                Size {
                    columns: 10,
                    rows: 3,
                },
                &Theme::DEFAULT,
            );
            let wanted = request(&frame.images()[0], metrics);
            let mut images = Cache::default();
            images.want(std::slice::from_ref(&wanted));
            images.put(&wanted, state);
            elements(&frame, &images, metrics).len()
        };
        for (covered, elements) in [(5, 2), (6, 1)] {
            assert_eq!(count(State::Failed, covered), elements);
            assert_eq!(
                count(State::Ready(Some(Arc::clone(&picture))), covered),
                elements
            );
        }
    }

    #[test]
    fn the_pieces_of_a_cut_picture_meet_the_panel_and_each_other_to_the_pixel() {
        for scale in SCALES {
            let metrics = metrics(scale);
            for x in 0..120 {
                for width in 3..40 {
                    let area = rect(x, 1, width, 5);
                    let hole = rect(x + 1 + width % 2, 2, width - 2 - width % 2, 2);
                    if hole.width == 0 {
                        continue;
                    }
                    let left = rect(x, 2, hole.x - x, 2);
                    let right = rect(hole.right(), 2, area.right() - hole.right(), 2);
                    let placement = cut(
                        area,
                        vec![rect(x, 1, width, 1), left, right, rect(x, 4, width, 2)],
                    );
                    let far = [metrics.left(area.right()), metrics.top(area.bottom())]
                        .map(|edge| device(edge, metrics));
                    let panel = [
                        metrics.left(hole.x),
                        metrics.top(hole.y),
                        metrics.left(hole.x) + metrics.width(hole),
                        metrics.top(hole.y) + metrics.height(hole),
                    ]
                    .map(|edge| device(edge, metrics));
                    let near = [metrics.left(x), metrics.top(1)].map(|edge| device(edge, metrics));
                    assert_eq!(
                        sides(&placement, metrics),
                        [
                            [near[0], near[1], far[0], panel[1]],
                            [near[0], panel[1], panel[0], panel[3]],
                            [panel[2], panel[1], far[0], panel[3]],
                            [near[0], panel[3], far[0], far[1]],
                        ],
                        "{area} at {scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_picture_a_container_cuts_off_ends_at_the_container_s_edge() {
        for scale in SCALES {
            let metrics = metrics(scale);
            for x in 0..120 {
                let shown = rect(x, 1, 5, 2);
                let placement = cut(rect(x, 1, 9, 4), vec![shown]);
                let edges = [
                    metrics.left(x),
                    metrics.top(1),
                    metrics.left(x + 5),
                    metrics.top(3),
                ]
                .map(|edge| device(edge, metrics));
                assert_eq!(sides(&placement, metrics), [edges], "{x} at {scale}");
            }
        }
    }

    #[test]
    fn a_piece_of_a_placeholder_is_clipped_to_its_own_device_pixels() {
        let metrics = metrics(1.2);
        let placement = cut(rect(0, 0, 12, 3), vec![rect(3, 0, 2, 3)]);
        assert_eq!(sides(&placement, metrics), [[30.0, 0.0, 51.0, 72.0]]);
        let patch = patch(placement.visible, placement.shown[0], metrics);
        assert_eq!(patch.mask, mask(placement.shown[0], metrics));
    }

    #[test]
    fn a_piece_of_a_placeholder_draws_its_cells_and_the_ones_around_them_in_place() {
        let visible = rect(5, 2, 12, 6);
        for scale in SCALES {
            let metrics = metrics(scale);
            for (shown, columns, rows) in [
                (visible, 0..12, 2..8),
                (rect(5, 2, 1, 1), 0..2, 2..4),
                (rect(9, 4, 2, 1), 3..7, 3..6),
                (rect(16, 7, 1, 1), 10..12, 6..8),
            ] {
                let patch = patch(visible, shown, metrics);
                assert_eq!(patch.columns, columns, "{shown}");
                let tops: Vec<_> = rows.map(|row| metrics.top(row)).collect();
                assert_eq!(patch.rows, tops, "{shown} at {scale}");
            }
        }
    }

    #[test]
    fn a_placeholder_cut_into_single_cells_draws_no_more_than_nine_cells_for_each() {
        let visible = rect(0, 0, 120, 30);
        let cells = (0..30).flat_map(|y| (0..120).map(move |x| (x, y)));
        let single: Vec<Rect> = cells
            .filter(|(x, y)| (x + y) % 2 == 0)
            .map(|(x, y)| rect(x, y, 1, 1))
            .collect();
        assert_eq!(single.len(), 1800);
        for shown in single {
            let patch = patch(visible, shown, metrics(1.2));
            assert!(patch.columns.len() * patch.rows.len() <= 9, "{shown}");
        }
    }

    #[test]
    fn one_cell_and_two_cell_characters_are_kept_in_separate_runs() {
        let frame = layout(
            &Node::text("ab中cd文e"),
            Size {
                columns: 12,
                rows: 1,
            },
            &Theme::DEFAULT,
        );
        let fg = Theme::DEFAULT.foreground;
        let run = |x: u32, text: &str, wide: bool| Run {
            x,
            y: 0,
            cells: if wide {
                2
            } else {
                u32::try_from(text.len()).unwrap_or(0)
            },
            text: text.to_owned(),
            fg,
            bold: false,
            wide,
        };
        assert_eq!(
            runs(&frame),
            [
                run(0, "ab", false),
                run(2, "中", true),
                run(4, "cd", false),
                run(6, "文", true),
                run(8, "e   ", false),
            ]
        );
    }

    #[test]
    fn line_glyphs_and_blanks_are_not_drawn_as_text() {
        let frame = layout(
            &Node::new(tx_ui::Content::Box {
                title: None,
                children: Vec::new(),
            }),
            Size {
                columns: 3,
                rows: 3,
            },
            &Theme::DEFAULT,
        );
        assert_eq!(runs(&frame), []);
    }

    #[test]
    fn a_spinner_is_drawn_as_one_cell_of_its_glyph_beside_text_and_lines() {
        let green = Color::new(0, 0xff, 0);
        let frame = layout(
            &Node::new(Content::Row {
                gap: 0,
                children: vec![
                    Node::text("ab"),
                    Node::new(Content::Spinner),
                    Node::new(Content::Rule { vertical: true }),
                    Node::new(Content::Spinner).styled(Style {
                        fg: Some(green),
                        bold: Some(true),
                        ..Style::default()
                    }),
                    Node::new(Content::Rule { vertical: true }),
                    Node::new(Content::Spinner),
                ],
            }),
            Size {
                columns: 7,
                rows: 1,
            },
            &Theme::DEFAULT,
        );
        assert_eq!(frame.text(), ["ab◐│◐│◐"]);
        let fg = Theme::DEFAULT.foreground;
        assert_eq!(
            runs(&frame),
            [
                Run {
                    x: 0,
                    y: 0,
                    cells: 3,
                    text: String::from("ab◐"),
                    fg,
                    bold: false,
                    wide: false,
                },
                Run {
                    x: 4,
                    y: 0,
                    cells: 1,
                    text: String::from("◐"),
                    fg: green,
                    bold: true,
                    wide: false,
                },
                Run {
                    x: 6,
                    y: 0,
                    cells: 1,
                    text: String::from("◐"),
                    fg,
                    bold: false,
                    wide: false,
                },
            ]
        );
    }
}
