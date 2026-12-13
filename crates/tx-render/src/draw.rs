use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, ImageSource, ObjectFit, RenderImage, SharedString, div, img,
    prelude::*, px, rgb, size,
};
use tx_ui::{Cache, Frame, Glyph, Ink, Picture, Placement, Request, State, Theme, Variable};

use crate::Cell;

const PLACEHOLDER: &str = "░";

#[derive(Clone, Copy)]
pub struct Metrics {
    pub cell: Cell,
    pub scale: f32,
}

impl Metrics {
    fn left(self, cells: u32) -> gpui::Pixels {
        px(units(cells) * self.cell.width)
    }

    fn top(self, cells: u32) -> gpui::Pixels {
        px(units(cells) * self.cell.height)
    }
}

fn units(cells: u32) -> f32 {
    f32::from(u16::try_from(cells).unwrap_or(u16::MAX))
}

struct Run {
    x: u32,
    y: u32,
    cells: u32,
    text: String,
    ink: Ink,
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
            let (text, cells) = match &cell.glyph {
                Glyph::Covered => continue,
                Glyph::Blank => (" ", 1),
                Glyph::Narrow(cluster) => (cluster.as_str(), 1),
                Glyph::Wide(cluster) => (cluster.as_str(), 2),
            };
            let joins = cells == 1
                && current
                    .as_ref()
                    .is_some_and(|run| run.ink == cell.ink && run.x + run.cells == x);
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
                ink: cell.ink,
            });
        }
        runs.extend(current);
    }
    runs.retain(|run| run.ink.bg.is_some() || run.text.chars().any(|part| part != ' '));
    runs
}

fn text(run: Run, metrics: Metrics) -> AnyElement {
    let mut element = div()
        .absolute()
        .left(metrics.left(run.x))
        .top(metrics.top(run.y))
        .w(metrics.left(run.cells))
        .h(px(metrics.cell.height))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(rgb(run.ink.fg.rgb()));
    if let Some(color) = run.ink.bg {
        element = element.bg(rgb(color.rgb()));
    }
    if run.ink.bold {
        element = element.font_weight(FontWeight::BOLD);
    }
    element
        .child(SharedString::from(run.text))
        .into_any_element()
}

pub fn request(placement: &Placement, metrics: Metrics) -> Request {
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
    state: Option<&State<Arc<RenderImage>>>,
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
        State::Loading => None,
        State::Ready(picture) => {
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
    images: &Cache<Arc<RenderImage>>,
    metrics: Metrics,
    theme: &Theme,
) -> Vec<AnyElement> {
    let mut elements: Vec<AnyElement> = runs(frame)
        .into_iter()
        .map(|run| text(run, metrics))
        .collect();
    elements.extend(frame.images().iter().filter_map(|placement| {
        image(
            placement,
            images.get(&request(placement, metrics)),
            metrics,
            theme,
        )
    }));
    elements
}
