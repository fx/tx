use std::{
    ops::RangeInclusive,
    thread,
    time::{Duration, Instant},
};

use image::RgbaImage;

use super::{Context, exactly, named};
use crate::{
    browser::Graphics,
    page::{Page, Screen},
};

const WIDTH: u32 = 900;
const HEIGHT: u32 = 860;
const OUTLINE: [u8; 3] = [0x7d, 0xd3, 0xfc];
const FRAME: [u8; 3] = [0x00, 0xff, 0x00];
const OUTLINES: usize = 42;
const FRAMES: usize = 32;
const PATIENCE: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_millis(50);

struct Cells {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Cells {
    fn hold(&self, x: u32, y: u32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

fn cells(text: &str) -> Option<Cells> {
    let (corner, size) = text.trim().split_once(' ')?;
    let (x, y) = corner.split_once(',')?;
    let (width, height) = size.split_once('x')?;
    Some(Cells {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
        width: width.parse().ok()?,
        height: height.parse().ok()?,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Outline,
    Frame,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::Frame => "frame",
        }
    }

    fn colour(self) -> [u8; 3] {
        match self {
            Self::Outline => OUTLINE,
            Self::Frame => FRAME,
        }
    }
}

struct Shape {
    kind: Kind,
    rect: Cells,
    shown: Vec<Cells>,
}

fn shape(kind: Kind, line: &str) -> Option<Shape> {
    let [red, green, blue] = kind.colour();
    let colour = format!(" {red:02x}{green:02x}{blue:02x}");
    let (drawn, shown) = line
        .strip_prefix(kind.name())?
        .trim_start()
        .split_once(" shown ")?;
    let (rect, _) = drawn.split_once(&colour)?;
    Some(Shape {
        kind,
        rect: cells(rect)?,
        shown: shown.split("; ").map(cells).collect::<Option<_>>()?,
    })
}

fn shapes(screen: &Screen, kind: Kind) -> Vec<Shape> {
    screen
        .shapes
        .iter()
        .filter_map(|line| shape(kind, line))
        .collect()
}

fn pixel(length: f64) -> u32 {
    (0..=WIDTH)
        .find(|x| f64::from(*x) >= length - 0.5)
        .unwrap_or(WIDTH)
}

fn column(x: u32, width: f64) -> u32 {
    (0..=WIDTH)
        .find(|cell| f64::from(cell + 1) * width > f64::from(x))
        .unwrap_or(WIDTH)
}

impl Shape {
    fn shown(&self, x: u32, y: u32) -> bool {
        self.shown.iter().any(|piece| piece.hold(x, y))
    }

    fn rows(&self, height: f64) -> RangeInclusive<u32> {
        let (inset, tall) = match self.kind {
            Kind::Outline => (0.0, self.rect.height),
            Kind::Frame => (0.5, self.rect.height - 1),
        };
        let top = pixel((f64::from(self.rect.y) + inset) * height);
        top..=top + pixel(f64::from(tall) * height) - 1
    }

    fn lit(&self, shot: &RgbaImage, columns: RangeInclusive<u32>, y: u32) -> Vec<u32> {
        columns
            .filter(|x| {
                shot.get_pixel_checked(*x, y)
                    .is_some_and(|pixel| exactly(*pixel, self.kind.colour()))
            })
            .collect()
    }

    fn faults(&self, shot: &RgbaImage, cell: (f64, f64)) -> Option<String> {
        let rows = self.rows(cell.1);
        let around = pixel(f64::from(self.rect.x) * cell.0).saturating_sub(2)
            ..=pixel(f64::from(self.rect.x + self.rect.width) * cell.0) + 2;
        let span = self.lit(shot, around.clone(), *rows.end());
        let (Some(left), Some(right)) = (span.first().copied(), span.last().copied()) else {
            return Some(format!("{} has no bottom edge", self.name()));
        };
        let wrong: Vec<String> = rows
            .clone()
            .filter_map(|y| {
                let lit = self.lit(shot, around.clone(), y);
                let row = column(y, cell.1);
                let edge = y == *rows.start() || y == *rows.end();
                let wanted: Vec<u32> = (left..=right)
                    .filter(|x| edge || *x == left || *x == right)
                    .filter(|x| {
                        let seen = match *x {
                            x if x == left => self.rect.x,
                            x if x == right => self.rect.x + self.rect.width - 1,
                            x => column(x, cell.0),
                        };
                        self.shown(seen, row)
                    })
                    .collect();
                let apart = lit
                    .iter()
                    .filter(|x| !wanted.contains(x))
                    .chain(wanted.iter().filter(|x| !lit.contains(x)));
                let cut = |x: u32| {
                    edge && self.shown(column(x.saturating_sub(1), cell.0), row)
                        != self.shown(column(x + 1, cell.0), row)
                };
                let apart: Vec<u32> = apart.copied().filter(|x| !cut(*x)).collect();
                (!apart.is_empty()).then(|| {
                    format!(
                        "row {y} is drawn at {:?}..{:?}, not {:?}..{:?}",
                        lit.first(),
                        lit.last(),
                        wanted.first(),
                        wanted.last()
                    )
                })
            })
            .collect();
        wrong.first().map(|first| {
            format!(
                "{} is wrong in {} of its {} pixel rows: {first}",
                self.name(),
                wrong.len(),
                rows.count()
            )
        })
    }

    fn name(&self) -> String {
        let Cells {
            x,
            y,
            width,
            height,
        } = self.rect;
        format!("{} {x},{y} {width}x{height}", self.kind.name())
    }
}

fn blank(shot: &RgbaImage) -> bool {
    let first = shot.get_pixel(0, 0);
    shot.pixels().all(|pixel| pixel == first)
}

fn inspected(page: &mut Page<'_>, shapes: &[Shape]) -> Result<bool, String> {
    let graphics = page.browser.graphics;
    let cell = page.pointer("the cell's size", |_| true)?.cell;
    let session = page.session.clone();
    let started = Instant::now();
    loop {
        let shot = page.browser.screenshot(&session)?;
        if graphics == Graphics::WebGpu && blank(&shot) {
            return Ok(false);
        }
        let faults: Vec<String> = shapes
            .iter()
            .filter_map(|shape| shape.faults(&shot, cell))
            .collect();
        if faults.is_empty() {
            return Ok(true);
        }
        if started.elapsed() > PATIENCE {
            return Err(format!(
                "{} of {} shapes are not drawn whole\n{}",
                faults.len(),
                shapes.len(),
                faults.join("\n")
            ));
        }
        thread::sleep(STEP);
    }
}

fn counted(shapes: &[Shape], kind: Kind, wanted: usize) -> Result<(), String> {
    if shapes.len() == wanted {
        return Ok(());
    }
    Err(format!(
        "the screen has {} of {wanted} shapes of the kind {}",
        shapes.len(),
        kind.name()
    ))
}

fn help(context: &mut Context<'_>) -> Result<bool, String> {
    let url = context.server.address("?plugin=demo");
    let mut page = Page::open(context.browser, &url, HEIGHT)?;
    page.shows("describe a screen as a tree of nodes")?;
    page.resize(WIDTH, HEIGHT)?;
    page.click()?;
    let tab = named("Tab", "Tab", 9, "tab");
    let mut screen = page.until_screen("a wider screen", |screen| screen.size.columns > 100)?;
    while !screen.shows("j/k choose enter open") {
        let before = screen.text.clone();
        page.key(&tab.down)?;
        screen = page.until_screen("the next screen", |screen| screen.text != before)?;
        if screen.shows("describe a screen as a tree of nodes") {
            return Err(String::from(
                "the demonstration has no screen with the help box",
            ));
        }
    }
    let row = screen
        .text
        .iter()
        .position(|line| line.contains("─help─"))
        .and_then(|row| u16::try_from(row + 1).ok())
        .ok_or_else(|| String::from("the demonstration shows no help box"))?;
    let at = page.pointer("the cell's size", |_| true)?.at(8, row);
    page.mouse("mouseMoved", at, 0)?;
    let screen = page.until_screen("the help box's outline", |screen| {
        shapes(screen, Kind::Outline).len() == 1
    })?;
    let checked = inspected(&mut page, &shapes(&screen, Kind::Outline))?;
    page.close()?;
    Ok(checked)
}

pub fn edged(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=edged");
    let mut page = Page::open(context.browser, &url, HEIGHT)?;
    page.shows("edged")?;
    page.resize(WIDTH, HEIGHT)?;
    let screen = page.until_screen("a wider screen", |screen| screen.size.columns > 100)?;
    let mut drawn = shapes(&screen, Kind::Outline);
    counted(&drawn, Kind::Outline, OUTLINES)?;
    let frames = shapes(&screen, Kind::Frame);
    counted(&frames, Kind::Frame, FRAMES)?;
    drawn.extend(frames);
    let whole = inspected(&mut page, &drawn);
    page.close()?;
    let helped = help(context);
    match (whole, helped) {
        (Ok(true), Ok(true)) => Ok(vec![format!(
            "{OUTLINES} outlines, {FRAMES} frames and the demonstration's help box have every edge in line, but for what a later background covers"
        )]),
        (Ok(_), Ok(_)) => Ok(vec![String::from(
            "the headless screenshot of a WebGPU canvas is blank; edges are checked in pixels under WebGL 2",
        )]),
        (whole, helped) => Err([whole.err(), helped.err()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")),
    }
}
