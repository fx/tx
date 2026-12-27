use std::{
    thread,
    time::{Duration, Instant},
};

use image::RgbaImage;

use super::{BACKGROUND, Context, exactly};
use crate::{
    browser::{Graphics, HEIGHT},
    page::Page,
};

const OUTLINE: [u8; 3] = [0x7d, 0xd3, 0xfc];
const FILL: [u8; 3] = [0x33, 0x41, 0x55];
const SCALES: [f64; 4] = [1.0, 1.2, 1.25, 1.5];
const PATIENCE: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_millis(50);

type Sides = [u32; 4];

fn nodes() -> Vec<Sides> {
    [(1, 2), (4, 4), (7, 6)]
        .into_iter()
        .flat_map(|(y, from)| {
            (0..8).map(move |index| {
                let x = index * 11 + 1;
                [x, y + 1, x + from + index % 4, y + 3]
            })
        })
        .collect()
}

fn edge(cells: u32, length: f64) -> u32 {
    (0..=u32::from(u16::MAX))
        .find(|pixel| f64::from(*pixel) >= f64::from(cells) * length - 0.5)
        .unwrap_or_default()
}

fn fault(shot: &RgbaImage, node: Sides, (width, height): (f64, f64)) -> Option<String> {
    let [left, top, right, bottom] = node;
    let [left, right] = [left, right].map(|cells| edge(cells, width));
    let [top, bottom] = [top, bottom].map(|cells| edge(cells, height));
    (top - 3..bottom + 3)
        .flat_map(|y| (left - 3..right + 3).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
            let outermost = x == left || x + 1 == right || y == top || y + 1 == bottom;
            let pixel = *shot.get_pixel_checked(x, y)?;
            let expected = if !inside {
                exactly(pixel, BACKGROUND)
            } else if outermost {
                exactly(pixel, OUTLINE)
            } else {
                exactly(pixel, FILL) || exactly(pixel, OUTLINE)
            };
            (!expected).then(|| format!("cells {node:?}: the pixel at {x},{y} is {pixel:?}"))
        })
}

fn inspected(page: &mut Page<'_>, cell: (f64, f64)) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let session = page.session.clone();
        let shot = page.browser.screenshot(&session)?;
        let faults: Vec<String> = nodes()
            .into_iter()
            .filter_map(|node| fault(&shot, node, cell))
            .collect();
        if faults.is_empty() {
            return Ok(());
        }
        if started.elapsed() > PATIENCE {
            return Err(faults.join("\n"));
        }
        thread::sleep(STEP);
    }
}

pub fn seated(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=seated");
    if context.browser.graphics == Graphics::WebGpu {
        let mut page = Page::open(context.browser, &url, HEIGHT)?;
        page.shows("seated")?;
        page.close()?;
        return Ok(vec![String::from(
            "the headless screenshot of a WebGPU canvas is blank; outlines are checked in pixels under WebGL 2",
        )]);
    }
    for scale in SCALES {
        let mut page = Page::scaled(context.browser, &url, HEIGHT, scale)?;
        page.shows("seated")?;
        let (width, height) = page.pointer("the cell's size", |_| true)?.cell;
        inspected(&mut page, (width * scale, height * scale))
            .map_err(|error| format!("at scale {scale}: {error}"))?;
        page.close()?;
    }
    Ok(vec![format!(
        "{} outlines lie on the edge of their own background at {} device scales",
        nodes().len(),
        SCALES.len()
    )])
}
