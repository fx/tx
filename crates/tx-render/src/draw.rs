use std::{ops::Range, sync::Arc};

use gpui::{
    AnyElement, Div, FontWeight, ImageSource, ObjectFit, Pixels, RenderImage, SharedString, div,
    img, prelude::*, px, rgb, rgba,
};
use tx_ui::{
    AddressLine, Area, Cache, Color, Corner, Corners, Edge, Frame, Glyph, Line, Ornament, Picture,
    Placement, Rect, Request, State, Stroke, Target, Theme, Variable, requested,
};

use crate::Cell;

const PLACEHOLDER: &str = "░";
const ROUNDING: f32 = 0.4;

#[derive(Clone, Copy)]
pub struct Metrics {
    pub cell: Cell,
    pub scale: f32,
}

impl Metrics {
    fn left(self, cells: u32) -> Pixels {
        px(units(cells) * self.cell.width)
    }

    fn top(self, cells: u32) -> Pixels {
        px(units(cells) * self.cell.height)
    }

    fn snapped(self, length: Pixels) -> Pixels {
        px((f32::from(length) * self.scale - 0.5).ceil() / self.scale)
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
        .w(metrics.left(rect.width))
        .h(metrics.top(rect.height))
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

#[derive(Debug, PartialEq)]
struct Span {
    start: Pixels,
    length: Pixels,
    offset: Pixels,
}

fn span(whole: Range<u32>, shown: Range<u32>, at: impl Fn(u32) -> Pixels) -> Span {
    let origin = at(whole.start);
    let far = if shown.end == whole.end {
        origin + at(whole.end.saturating_sub(whole.start))
    } else {
        at(shown.end)
    };
    let start = at(shown.start);
    Span {
        start,
        length: far - start,
        offset: origin - start,
    }
}

fn across(rect: Rect, shown: Rect, metrics: Metrics) -> Span {
    span(rect.x..rect.right(), shown.x..shown.right(), |cells| {
        metrics.snapped(metrics.left(cells))
    })
}

fn down(rect: Rect, shown: Rect, metrics: Metrics) -> Span {
    span(rect.y..rect.bottom(), shown.y..shown.bottom(), |cells| {
        metrics.snapped(metrics.top(cells))
    })
}

fn piece(
    rect: Rect,
    shown: Rect,
    metrics: Metrics,
    shape: impl FnOnce(Pixels, Pixels) -> Div,
) -> AnyElement {
    let across = across(rect, shown, metrics);
    let down = down(rect, shown, metrics);
    div()
        .absolute()
        .left(across.start)
        .top(down.start)
        .w(across.length)
        .h(down.length)
        .overflow_hidden()
        .child(shape(across.offset, down.offset))
        .into_any_element()
}

fn stroke(line: &Line, left: Pixels, top: Pixels, metrics: Metrics) -> Div {
    let half = metrics.snapped(px(metrics.cell.width / 2.0));
    let middle = metrics.snapped(px(metrics.cell.height / 2.0));
    let colour = rgb(line.colour.rgb());
    let drawn = div().absolute();
    match line.stroke {
        Stroke::Frame => rounded(
            drawn
                .left(left + half)
                .top(top + middle)
                .w(metrics.left(line.rect.width.saturating_sub(1)))
                .h(metrics.top(line.rect.height.saturating_sub(1)))
                .border_1()
                .border_color(colour),
            line.corners,
            px(metrics.cell.height * ROUNDING),
        ),
        Stroke::Across => drawn
            .left(left)
            .top(top + middle)
            .w(metrics.left(line.rect.width))
            .h(px(1.0))
            .bg(colour),
        Stroke::Down => drawn
            .left(left + half)
            .top(top)
            .w(px(1.0))
            .h(metrics.top(line.rect.height))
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
                    .w(metrics.left(edge.rect.width))
                    .h(metrics.top(edge.rect.height))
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

fn image(
    placement: &Placement,
    state: Option<&State<Shown>>,
    metrics: Metrics,
) -> Option<AnyElement> {
    let visible = placement.visible;
    let outer = div()
        .absolute()
        .left(metrics.left(visible.x))
        .top(metrics.top(visible.y))
        .w(metrics.left(visible.width))
        .h(metrics.top(visible.height))
        .overflow_hidden();
    match state? {
        State::Loading | State::Ready(None) => None,
        State::Ready(Some(picture)) => {
            let area = placement.area;
            let inner = div()
                .absolute()
                .left(-metrics.left(visible.x.saturating_sub(area.x)))
                .top(-metrics.top(visible.y.saturating_sub(area.y)))
                .w(metrics.left(area.width))
                .h(metrics.top(area.height))
                .child(
                    img(ImageSource::Render(Arc::clone(picture)))
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                );
            Some(outer.child(inner).into_any_element())
        }
        State::Failed => {
            let width = usize::try_from(visible.width).unwrap_or(0);
            let rows = (0..visible.height).map(|_| {
                div()
                    .h(px(metrics.cell.height))
                    .whitespace_nowrap()
                    .child(SharedString::from(PLACEHOLDER.repeat(width)))
            });
            Some(
                outer
                    .flex()
                    .flex_col()
                    .text_color(rgb(placement.placeholder.rgb()))
                    .children(rows)
                    .into_any_element(),
            )
        }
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
    elements.extend(frame.images().iter().filter_map(|placement| {
        image(placement, images.get(&request(placement, metrics)), metrics)
    }));
    elements.extend(frame.edges().iter().flat_map(|edge| edges(edge, metrics)));
    elements
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use gpui::{Pixels, px};
    use tx_ui::{
        Color, Content, Node, Placement, Rect, Request, Size, Source, Style, Theme, layout,
    };

    use super::{Metrics, Run, Span, across, down, request, runs, units};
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

    fn device(length: Pixels, scale: f32) -> f32 {
        (f32::from(length) * scale - 0.5).ceil()
    }

    fn joined(whole: Range<u32>, pieces: [Span; 2], cut: u32, length: f32, scale: f32) {
        let at = |cells: u32| device(px(units(cells) * length), scale);
        let what = format!("{whole:?} cut at {cut}, {length}, {scale}");
        let start = at(whole.start);
        let [first, last] = pieces.map(|piece| {
            let near = device(piece.start, scale);
            assert_eq!(
                near + device(piece.offset, scale),
                start,
                "{what}: {piece:?} holds the shape at its place"
            );
            (near, near + device(piece.length, scale))
        });
        assert_eq!(first, (start, at(cut)), "{what}: the first piece");
        assert_eq!(
            last,
            (at(cut), start + at(whole.end - whole.start)),
            "{what}: the last piece"
        );
    }

    #[test]
    fn a_shape_is_cut_inside_on_the_grid_and_keeps_its_own_ends() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (width, height) in [(8.43, 20.0), (7.5, 17.3), (9.0, 21.0), (8.4, 19.9)] {
                let metrics = Metrics {
                    cell: Cell { width, height },
                    scale,
                };
                for (at, cells) in (0..100).flat_map(|at| (2..24).map(move |cells| (at, cells))) {
                    let square = |at: u32, cells: u32| Rect {
                        x: at,
                        y: at,
                        width: cells,
                        height: cells,
                    };
                    let whole = square(at, cells);
                    for cut in 1..cells {
                        let pieces = [square(at, cut), square(at + cut, cells - cut)];
                        for (length, span) in [
                            (width, across as fn(Rect, Rect, Metrics) -> Span),
                            (height, down),
                        ] {
                            joined(
                                at..at + cells,
                                pieces.map(|piece| span(whole, piece, metrics)),
                                at + cut,
                                length,
                                scale,
                            );
                        }
                    }
                }
            }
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
