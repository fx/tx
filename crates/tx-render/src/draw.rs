use std::sync::Arc;

use gpui::{
    AnyElement, Div, FontWeight, ImageSource, ObjectFit, Pixels, RenderImage, SharedString, div,
    img, prelude::*, px, rgb, rgba, size,
};
use tx_ui::{
    AddressLine, Area, Cache, Color, Corner, Corners, Edge, Frame, Glyph, Line, Ornament, Picture,
    Placement, Rect, Request, State, Stroke, Target, Theme, Variable,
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

fn within(rect: Rect, shown: Rect, metrics: Metrics) -> (Pixels, Pixels) {
    (
        -metrics.left(shown.x.saturating_sub(rect.x)),
        -metrics.top(shown.y.saturating_sub(rect.y)),
    )
}

fn stroke(line: &Line, shown: Rect, metrics: Metrics) -> Div {
    let (left, top) = within(line.rect, shown, metrics);
    let half = px(metrics.cell.width / 2.0);
    let middle = px(metrics.cell.height / 2.0);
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
                .w(metrics.left(edge.rect.width))
                .h(metrics.top(edge.rect.height))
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
    if !placement.sized {
        return Request::new(placement.source.clone(), 0, 0);
    }
    let area = size(
        metrics.left(placement.area.width),
        metrics.top(placement.area.height),
    )
    .to_device_pixels(metrics.scale);
    Request::new(
        placement.source.clone(),
        u32::from(area.width),
        u32::from(area.height),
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
    theme: &Theme,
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
                    .text_color(rgb(theme.paint(Variable::Muted, None).fg.rgb()))
                    .children(rows)
                    .into_any_element(),
            )
        }
    }
}

pub fn elements(
    frame: &Frame,
    images: &Cache<Shown>,
    metrics: Metrics,
    theme: &Theme,
) -> Vec<AnyElement> {
    let mut elements: Vec<AnyElement> = frame
        .areas()
        .iter()
        .map(|shape| area(shape, metrics))
        .collect();
    elements.extend(frame.lines().iter().flat_map(|line| lines(line, metrics)));
    elements.extend(runs(frame).into_iter().map(|run| text(run, metrics)));
    elements.extend(frame.images().iter().filter_map(|placement| {
        image(
            placement,
            images.get(&request(placement, metrics)),
            metrics,
            theme,
        )
    }));
    elements.extend(frame.edges().iter().flat_map(|edge| edges(edge, metrics)));
    elements
}

#[cfg(test)]
mod tests {
    use tx_ui::{
        Color, Content, Node, Placement, Rect, Request, Size, Source, Style, Theme, layout,
    };

    use super::{Metrics, Run, request, runs};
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
