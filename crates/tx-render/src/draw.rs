use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, ContentMask, Div, FontWeight, ObjectFit, Pixels, RenderImage, SharedString,
    canvas, div, point, prelude::*, px, rgb, rgba, size,
};
use tx_ui::{
    AddressLine, Area, Cache, Color, Corner, Corners, Edge, Frame, Glyph, Line, Ornament, Picture,
    Placement, Rect, Request, State, Stroke, Target, Theme, Variable, requested,
};

use crate::Cell;

const PLACEHOLDER: &str = "░";
const ROUNDING: f32 = 0.4;
const INSET: f32 = 1.0 / 16.0;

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
        self.left(rect.right()) - self.left(rect.x)
    }

    fn height(self, rect: Rect) -> Pixels {
        self.top(rect.bottom()) - self.top(rect.y)
    }
}

fn units(cells: u32) -> f32 {
    f32::from(u16::try_from(cells).unwrap_or(u16::MAX))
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

fn stroke(line: &Line, shown: Rect, metrics: Metrics) -> Div {
    let (left, top) = within(line.rect, shown, metrics);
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
        placed(metrics, *shown)
            .overflow_hidden()
            .child(stroke(line, *shown, metrics))
            .into_any_element()
    })
}

fn edges(edge: &Edge, metrics: Metrics) -> impl Iterator<Item = AnyElement> {
    edge.shown.iter().map(move |shown| {
        let (left, top) = within(edge.rect, *shown, metrics);
        let outline = rounded(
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
        );
        placed(metrics, *shown)
            .overflow_hidden()
            .child(outline)
            .into_any_element()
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
        size: size(metrics.left(area.width), metrics.top(area.height)),
    }
}

fn pieces(placement: &Placement, metrics: Metrics) -> Vec<Bounds<Pixels>> {
    placement
        .shown
        .iter()
        .map(|shown| {
            Bounds::from_corners(
                point(metrics.left(shown.x), metrics.top(shown.y)),
                point(metrics.left(shown.right()), metrics.top(shown.bottom())),
            )
        })
        .collect()
}

fn mask(piece: Bounds<Pixels>, metrics: Metrics) -> ContentMask<Pixels> {
    ContentMask {
        bounds: piece.dilate(px(-INSET / metrics.scale)),
    }
}

fn pictured(placement: &Placement, picture: &Arc<RenderImage>, metrics: Metrics) -> AnyElement {
    let whole = drawn(placement, metrics);
    let masks: Vec<ContentMask<Pixels>> = pieces(placement, metrics)
        .into_iter()
        .map(|piece| mask(piece, metrics))
        .collect();
    let picture = Arc::clone(picture);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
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
        },
    )
    .absolute()
    .left(whole.left())
    .top(whole.top())
    .w(whole.size.width)
    .h(whole.size.height)
    .into_any_element()
}

fn missing(placement: &Placement, piece: Bounds<Pixels>, metrics: Metrics) -> AnyElement {
    let visible = placement.visible;
    let width = usize::try_from(visible.width).unwrap_or(0);
    let rows = (0..visible.height).map(|_| {
        div()
            .h(px(metrics.cell.height))
            .whitespace_nowrap()
            .child(SharedString::from(PLACEHOLDER.repeat(width)))
    });
    let pattern = div()
        .absolute()
        .left(metrics.left(visible.x) - piece.left())
        .top(metrics.top(visible.y) - piece.top())
        .flex()
        .flex_col()
        .text_color(rgb(placement.placeholder.rgb()))
        .children(rows);
    div()
        .absolute()
        .left(piece.left())
        .top(piece.top())
        .w(piece.size.width)
        .h(piece.size.height)
        .overflow_hidden()
        .child(pattern)
        .into_any_element()
}

fn image(placement: &Placement, state: Option<&State<Shown>>, metrics: Metrics) -> Vec<AnyElement> {
    match state {
        Some(State::Ready(Some(picture))) => vec![pictured(placement, picture, metrics)],
        Some(State::Failed) => pieces(placement, metrics)
            .into_iter()
            .map(|piece| missing(placement, piece, metrics))
            .collect(),
        Some(State::Loading | State::Ready(None)) | None => Vec::new(),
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
    elements.extend(
        frame.images().iter().flat_map(|placement| {
            image(placement, images.get(&request(placement, metrics)), metrics)
        }),
    );
    elements.extend(frame.edges().iter().flat_map(|edge| edges(edge, metrics)));
    elements
}

#[cfg(test)]
mod tests {
    use gpui::{px, size};
    use tx_ui::{
        Color, Content, Node, Placement, Rect, Request, Size, Source, Style, Theme, layout,
    };

    use super::{Metrics, Run, drawn, mask, pieces, request, runs, within};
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

    const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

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

    fn sides(placement: &Placement, metrics: Metrics) -> Vec<[f32; 4]> {
        pieces(placement, metrics)
            .into_iter()
            .map(|piece| {
                let bounds = mask(piece, metrics).bounds;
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
    fn a_picture_a_pixel_wider_than_its_cells_is_clipped_at_their_edge() {
        let metrics = metrics(1.0);
        let area = rect(34, 1, 20, 10);
        let placement = cut(area, vec![area]);
        assert_eq!(device(drawn(&placement, metrics).right(), metrics), 456.0);
        assert_eq!(device(metrics.left(54), metrics), 455.0);
        assert_eq!(sides(&placement, metrics), [[287.0, 20.0, 455.0, 220.0]]);
    }

    #[test]
    fn a_picture_keeps_its_drawn_size_at_every_column() {
        let metrics = metrics(1.0);
        for x in 0..200 {
            let whole = drawn(&cut(rect(x, 0, 20, 10), Vec::new()), metrics);
            assert_eq!(whole.left(), metrics.left(x), "{x}");
            assert_eq!(whole.size, size(px(169.0), px(200.0)), "{x}");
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
    fn a_hidden_picture_has_no_pieces() {
        let placement = cut(rect(3, 1, 5, 2), Vec::new());
        assert_eq!(pieces(&placement, metrics(1.0)), []);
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
