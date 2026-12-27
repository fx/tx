use std::{
    io::Cursor,
    thread,
    time::{Duration, Instant},
};

use image::{ImageFormat, Rgba, RgbaImage};
use tx_loopback::{Answer, Loopback, Pace};

use super::{BACKGROUND, Context, TALL, displays, exactly, function, letter, open, pictured};
use crate::{
    browser::Graphics,
    fixtures::{self, Origins},
    page::{Images, Page},
};

const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const APPROVAL: &str = "needs your approval";
const LISTED: &str = "images: load and show pictures from these origins";
const SIDE: u32 = 2200;

fn png(width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(width, height, Rgba([20, 140, 220, 255]))
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

fn deployed(context: &Context<'_>) -> Result<(), String> {
    let first = context.pictures.origin(0).to_owned();
    let second = context.pictures.origin(1).to_owned();
    let port = first.rsplit(':').next().unwrap_or_default();
    let origins = Origins {
        first: &first,
        second: &second,
        stranger: context.stranger.origin(0),
        undeclared: &format!("https://localhost:{port}"),
        plain: &format!("http://127.0.0.1:{port}"),
    };
    context.deployment.picture(&origins)?;
    context.deployment.offer(&[fixtures::PICTURES])
}

fn approved(page: &mut Page<'_>, ready: &str) -> Result<Option<String>, String> {
    let started = Instant::now();
    let mut asked: Option<String> = None;
    loop {
        if let Some(screen) = page.screen()? {
            let flat = screen.flat();
            if screen.shows(APPROVAL) {
                if asked.as_deref() != Some(flat.as_str()) {
                    page.click()?;
                    page.key(&letter("y").down)?;
                    asked = Some(flat);
                }
            } else if screen.shows(ready) {
                return Ok(asked);
            }
        }
        if started.elapsed() > PATIENCE {
            return Err(format!(
                "the screen showed neither its approval nor \"{ready}\""
            ));
        }
        thread::sleep(STEP);
    }
}

fn until(server: &Loopback, what: &str, done: impl Fn(&Loopback) -> bool) -> Result<(), String> {
    if server.until(PATIENCE, done) {
        Ok(())
    } else {
        Err(format!(
            "timed out waiting for {what}; the server received {:?}, closed {:?}",
            server.paths(),
            server
                .paths()
                .iter()
                .filter(|path| server.closed(path) > 0)
                .collect::<Vec<_>>()
        ))
    }
}

fn shown(page: &mut Page<'_>, what: &str, wanted: &[&str]) -> Result<Images, String> {
    page.images(what, |images| pictured(images, wanted))
}

fn answered(context: &Context<'_>) -> Result<(), String> {
    let pictures = context.pictures;
    pictures.reset();
    context.stranger.reset();
    pictures.answer(
        "/avatar.png",
        Answer::body(png(84, 60)?)
            .header("cache-control", "public, max-age=86400, immutable")
            .header("etag", "\"avatar\"")
            .header("last-modified", "Mon, 01 Jan 2024 00:00:00 GMT"),
    );
    pictures.answer("/huge.png", Answer::body(vec![0; 8 * 1024 * 1024 + 1]));
    pictures.answer("/broad.png", Answer::body(png(10_000, 1)?));
    pictures.answer(
        "/page.png",
        Answer::body(b"<!doctype html><title>a page</title>".to_vec())
            .header("content-type", "text/html"),
    );
    pictures.answer(
        "/drawing.svg",
        Answer::body(br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#.to_vec())
            .header("content-type", "image/svg+xml"),
    );
    pictures.answer("/gone.png", Answer::status(404));
    pictures.answer("/moved.png", Answer::redirect("/target.png"));
    pictures.answer("/target.png", Answer::body(png(4, 4)?));
    pictures.answer("/private.png", Answer::body(png(4, 4)?).private());
    pictures.answer("/framed.png", Answer::body(png(8, 4)?));
    context
        .stranger
        .answer("/avatar.png", Answer::body(png(4, 4)?));
    Ok(())
}

const FAILED: [&str; 11] = [
    "drawn",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
    "placeholder",
];

fn carried(server: &Loopback, path: &str) -> Result<String, String> {
    let received = server.received();
    let request = received
        .iter()
        .find(|received| received.path == path)
        .ok_or_else(|| format!("{path} was not requested"))?;
    for absent in ["cookie", "authorization", "referer"] {
        if let Some(value) = request.header(absent) {
            return Err(format!("the request for {path} carried {absent}: {value}"));
        }
    }
    if request.method != "GET" {
        return Err(format!("{path} was requested with {}", request.method));
    }
    let mut names: Vec<&str> = request
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    names.sort_unstable();
    Ok(format!(
        "the page's request for {path} is a GET carrying only {}",
        names.join(", ")
    ))
}

fn requested_once(server: &Loopback, paths: &[&str]) -> Result<(), String> {
    for path in paths {
        let count = server.count(path);
        if count != 1 {
            return Err(format!("{path} was requested {count} times, not once"));
        }
    }
    Ok(())
}

pub fn pictures(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    answered(context)?;
    deployed(context)?;
    let (pictures, stranger) = (context.pictures, context.stranger);
    let mut page = open(context, "?plugin=pictures", TALL)?;
    let asked = displays(&mut page, APPROVAL, LISTED)?;
    for origin in [pictures.origin(0), pictures.origin(1), stranger.origin(0)] {
        displays(&mut page, APPROVAL, origin)?;
    }
    page.evaluate("document.cookie = \"tx-session=1; path=/\"")?;
    approved(&mut page, "pictures pictures")?;
    let first = shown(
        &mut page,
        "the declared picture to draw and every other to fail",
        &FAILED,
    )?;
    until(pictures, "every request to end", |server| {
        server
            .paths()
            .iter()
            .all(|path| server.finished(path) + server.closed(path) == server.count(path))
    })?;
    requested_once(
        pictures,
        &[
            "/avatar.png",
            "/huge.png",
            "/broad.png",
            "/page.png",
            "/drawing.svg",
            "/gone.png",
            "/moved.png",
            "/private.png",
        ],
    )?;
    let headers = carried(pictures, "/avatar.png")?;
    if pictures.count("/target.png") != 0 {
        return Err(String::from("the redirect from /moved.png was followed"));
    }
    if pictures.received().len() != 8 {
        return Err(format!(
            "the page requested more than the declared addresses: {:?}",
            pictures.paths()
        ));
    }
    if !stranger.received().is_empty() {
        return Err(format!(
            "the browser trusted a certificate the run did not make: {:?}",
            stranger.paths()
        ));
    }
    for key in ["x", "z"] {
        page.key(&letter(key).down)?;
    }
    page.key(&letter("h").down)?;
    page.shows("pictures empty")?;
    page.key(&letter("p").down)?;
    shown(
        &mut page,
        "the picture to return from the kept bytes",
        &FAILED,
    )?;
    requested_once(pictures, &["/avatar.png"])?;
    page.click()?;
    page.key(&function(8).down)?;
    until(
        pictures,
        "the picture to be requested again after a reload",
        |server| server.count("/avatar.png") == 2,
    )?;
    shown(
        &mut page,
        "the picture to draw again after a reload",
        &FAILED,
    )?;
    page.close()?;
    Ok(vec![
        asked,
        format!("states: {}", first.pictures.join(", ")),
        headers,
        String::from(
            "the redirect was reported, not followed; the server without cross-origin permission answered and the picture failed; the run's certificate was trusted and another refused before any request",
        ),
        String::from(
            "the picture was requested once across redraws, a removal and a return, and again after a reload despite headers that let a browser cache it",
        ),
    ])
}

fn held(context: &Context<'_>) -> Result<(), String> {
    let pictures = context.pictures;
    pictures.reset();
    for n in 1..=7 {
        pictures.answer(
            &format!("/held{n}.png"),
            Answer::body(png(4, 4)?).paced(Pace::Held),
        );
    }
    pictures.answer(
        "/slow.png",
        Answer::body(vec![7; 1024 * 1024]).paced(Pace::Slow),
    );
    Ok(())
}

fn released(pictures: &Loopback) {
    for n in 1..=7 {
        pictures.release(&format!("/held{n}.png"));
    }
}

fn in_flight(page: &mut Page<'_>, pictures: &Loopback) -> Result<String, String> {
    approved(page, "pictures pictures")?;
    page.key(&letter("q").down)?;
    let held = |server: &Loopback| -> Vec<(usize, String)> {
        server
            .received()
            .into_iter()
            .filter(|received| received.path.starts_with("/held"))
            .map(|received| (received.origin, received.path))
            .collect()
    };
    until(pictures, "six requests in flight", |server| {
        held(server).len() == 6
    })?;
    let mut paths: Vec<String> = held(pictures).into_iter().map(|(_, path)| path).collect();
    paths.sort();
    let six: Vec<String> = (1..=6).map(|n| format!("/held{n}.png")).collect();
    if paths != six {
        return Err(format!("the first six requests were {paths:?}"));
    }
    let origins: Vec<usize> = held(pictures)
        .into_iter()
        .map(|(origin, _)| origin)
        .collect();
    if !(origins.contains(&0) && origins.contains(&1)) {
        return Err(format!("the requests used the origins {origins:?}"));
    }
    pictures.release("/held2.png");
    until(
        pictures,
        "the seventh request once one is decoded",
        |server| server.count("/held7.png") == 1,
    )?;
    released(pictures);
    shown(page, "the seven held pictures to draw", &["drawn"; 7])?;
    page.key(&letter("w").down)?;
    until(pictures, "the slow picture to be requested", |server| {
        server.count("/slow.png") == 1
    })?;
    page.key(&letter("h").down)?;
    until(
        pictures,
        "the slow request to close when its image leaves",
        |server| server.closed("/slow.png") == 1,
    )?;
    Ok(String::from(
        "six requests were in flight across both origins and the seventh started once one was decoded; a request closed when its image left",
    ))
}

pub fn queued(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    held(context)?;
    deployed(context)?;
    let pictures = context.pictures;
    let mut page = open(context, "?plugin=pictures", TALL)?;
    let flight = in_flight(&mut page, pictures);
    released(pictures);
    let flight = flight?;
    page.close()?;
    let mut page = open(context, "?plugin=slowed", TALL)?;
    approved(&mut page, "slowed")?;
    until(
        pictures,
        "the slowed plugin's picture to be requested",
        |server| server.count("/slow.png") == 2,
    )?;
    let (closed, count) = (pictures.closed("/slow.png"), pictures.count("/slow.png"));
    page.click()?;
    page.key(&function(8).down)?;
    until(
        pictures,
        "the request to close on a reload and start again",
        |server| server.closed("/slow.png") > closed && server.count("/slow.png") > count,
    )?;
    page.close()?;
    Ok(vec![
        flight,
        String::from("a reload closed the request and made it again"),
    ])
}

pub fn budgeted(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let pictures = context.pictures;
    pictures.reset();
    let big = png(2048, 2048)?;
    for n in 1..=12 {
        pictures.answer(&format!("/big{n}.png"), Answer::body(big.clone()));
    }
    deployed(context)?;
    let mut page = open(context, "?plugin=pictures", TALL)?;
    approved(&mut page, "pictures pictures")?;
    page.resize(SIDE, SIDE)?;
    page.key(&letter("b").down)?;
    let wanted = [["drawn"; 8].as_slice(), ["placeholder"; 4].as_slice()].concat();
    let stacked = shown(
        &mut page,
        "the first eight stacked pictures to draw",
        &wanted,
    )?;
    let paths: Vec<String> = (1..=12).map(|n| format!("/big{n}.png")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    requested_once(pictures, &paths)?;
    page.close()?;
    Ok(vec![format!(
        "on a page of {SIDE} by {SIDE} pixels, twelve stacked pictures of 2048 by 2048 pixels drew as {}",
        stacked.pictures.join(", ")
    )])
}

pub fn framed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    answered(context)?;
    deployed(context)?;
    let pictures = context.pictures;
    let mut page = open(context, "?plugin=framed", TALL)?;
    approved(&mut page, "framed")?;
    page.shows_line("framed")?;
    shown(&mut page, "the provided picture to draw", &["drawn"])?;
    requested_once(pictures, &["/framed.png"])?;
    page.close()?;
    Ok(vec![String::from(
        "a picture in nodes another plugin returned drew under the screen plugin's images",
    )])
}

const PANEL: [u8; 3] = [0x20, 0x50, 0x20];
const SCALES: [f64; 5] = [1.0, 1.2, 1.25, 1.33, 1.5];
const CELL: (f64, f64) = (8.43, 20.0);
const WHOLE: u32 = 500;
const RINGED: Place = (34, 16, 20, 1);
const PLACES: [Place; 5] = [
    (1, 1, 11, 5),
    (15, 2, 17, 8),
    (34, 1, 20, 10),
    (63, 3, 9, 4),
    (74, 3, 12, 4),
];
const UNCOVERED: [&str; 7] = [
    "drawn",
    "drawn",
    "drawn",
    "drawn",
    "placeholder",
    "drawn",
    "drawn",
];
const COVERED: [&str; 8] = [
    "drawn",
    "drawn",
    "drawn",
    "drawn",
    "placeholder",
    "drawn",
    "drawn",
    "drawn",
];
const BODY: [u8; 3] = [0x30, 0x60, 0xc0];
const FOOT: [u8; 3] = [0xe0, 0x30, 0x20];
const BENEATH: [u8; 3] = [0x50, 0x30, 0x10];
const NARROW: [(&str, Place, [u8; 3]); 4] = [
    ("the bottom edge of the narrow picture", (6, 13, 2, 1), FOOT),
    ("the top of the narrow picture", (6, 8, 2, 3), BODY),
    (
        "the margin left of the narrow picture",
        (1, 8, 4, 6),
        BENEATH,
    ),
    (
        "the margin right of the narrow picture",
        (9, 8, 4, 6),
        BENEATH,
    ),
];
const PANELS: [(&str, Place); 5] = [
    ("a", (5, 2, 20, 4)),
    ("b", (16, 4, 62, 3)),
    ("d", (41, 4, 7, 5)),
    ("e", (0, 1, 48, 1)),
    ("h", (81, 4, 11, 2)),
];
const FLUSH: (&str, Place) = ("g", (54, 2, 6, 6));
const FULL: Place = (0, 1, 90, 14);
const INSIDE: Place = (3, 3, 17, 8);

type Place = (u16, u16, u16, u16);

fn blocks() -> Result<Vec<u8>, String> {
    let level = |place: u32, step: u32| u8::try_from(place / 20 * step % 256).unwrap_or(0);
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_fn(400, 440, |x, y| {
        Rgba([level(x, 67), level(y, 91), 255, 255])
    })
    .write_to(&mut bytes, ImageFormat::Png)
    .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

fn narrow() -> Result<Vec<u8>, String> {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_fn(100, 400, |_, y| {
        let [red, green, blue] = if y < 300 { BODY } else { FOOT };
        Rgba([red, green, blue, 255])
    })
    .write_to(&mut bytes, ImageFormat::Png)
    .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

fn ringed(scale: f64) -> Result<Vec<u8>, String> {
    let side = |cells: u16, length: f64| {
        let wanted = f64::from(cells) * length * scale;
        (1..=1000)
            .find(|side| f64::from(*side) >= wanted - 0.5)
            .unwrap_or(1)
    };
    let (width, height) = (side(RINGED.2, CELL.0), side(RINGED.3, CELL.1));
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_fn(width, height, |x, y| {
        let ring = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
        let [red, green, blue] = if ring { FOOT } else { BODY };
        Rgba([red, green, blue, 255])
    })
    .write_to(&mut bytes, ImageFormat::Png)
    .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

#[derive(Clone, Copy)]
struct Raster {
    cell: (f64, f64),
    scale: f64,
}

impl Raster {
    fn holds(self, (left, top, width, height): Place, (x, y): (u32, u32)) -> bool {
        let edge = |cells: u16, length: f64| (f64::from(cells) * length * self.scale - 0.5).ceil();
        let (x, y) = (f64::from(x), f64::from(y));
        x >= edge(left, self.cell.0)
            && x < edge(left + width, self.cell.0)
            && y >= edge(top, self.cell.1)
            && y < edge(top + height, self.cell.1)
    }

    fn enclosed(self, shot: &RgbaImage, place: Place) -> Result<(), String> {
        let lit: Vec<(u32, u32)> = shot
            .enumerate_pixels()
            .filter(|&(x, y, pixel)| self.holds(place, (x, y)) && !exactly(*pixel, BACKGROUND))
            .map(|(x, y, _)| (x, y))
            .collect();
        let columns = lit.iter().map(|(x, _)| *x);
        let rows = lit.iter().map(|(_, y)| *y);
        let (Some(left), Some(right), Some(top), Some(bottom)) = (
            columns.clone().min(),
            columns.max(),
            rows.clone().min(),
            rows.max(),
        ) else {
            return Err(String::from("the picture is not on screen"));
        };
        let (across, down) = (left.midpoint(right), top.midpoint(bottom));
        for (side, x, y) in [
            ("first column", left, down),
            ("last column", right, down),
            ("first row", across, top),
            ("last row", across, bottom),
        ] {
            let pixel = shot.get_pixel(x, y);
            if pixel[0] <= pixel[2] {
                return Err(format!(
                    "the picture's {side} is not drawn: the pixel at {x},{y} is {pixel:?}"
                ));
            }
        }
        Ok(())
    }

    fn filled(self, shot: &RgbaImage, place: Place, colour: [u8; 3]) -> Result<(), String> {
        shot.enumerate_pixels()
            .find(|&(x, y, pixel)| self.holds(place, (x, y)) && !exactly(*pixel, colour))
            .map_or(Ok(()), |(x, y, pixel)| {
                Err(format!("the pixel at {x},{y} is {pixel:?}, not {colour:?}"))
            })
    }

    fn drawn(self, shot: &RgbaImage, place: Place) -> usize {
        shot.enumerate_pixels()
            .filter(|&(x, y, pixel)| {
                self.holds(place, (x, y)) && !exactly(*pixel, BACKGROUND) && !exactly(*pixel, PANEL)
            })
            .count()
    }
}

fn differs(
    before: &RgbaImage,
    after: &RgbaImage,
    painted: impl Fn((u32, u32)) -> Option<[u8; 3]>,
) -> Option<String> {
    if before.dimensions() != after.dimensions() {
        return Some(String::from("the two screenshots differ in size"));
    }
    before
        .enumerate_pixels()
        .zip(after.pixels())
        .find_map(|((x, y, old), new)| {
            let wanted = painted((x, y)).unwrap_or([old[0], old[1], old[2]]);
            (!exactly(*new, wanted))
                .then(|| format!("the pixel at {x},{y} is {new:?}, not {wanted:?}"))
        })
}

fn settled<T>(
    page: &mut Page<'_>,
    what: &str,
    judge: impl Fn(RgbaImage) -> Result<T, String>,
) -> Result<T, String> {
    let started = Instant::now();
    loop {
        let session = page.session.clone();
        let judged = judge(page.browser.screenshot(&session)?);
        if judged.is_ok() || started.elapsed() > PATIENCE {
            return judged.map_err(|error| format!("{what}: {error}"));
        }
        thread::sleep(STEP);
    }
}

fn panelled(page: &mut Page<'_>, key: &'static str, place: Place) -> Result<(), String> {
    page.key(&letter(key).down)?;
    let (x, y, width, height) = place;
    let shape = format!("background {x},{y} {width}x{height} 205020");
    page.until_screen(&format!("the panel at {x},{y}"), |screen| {
        screen.shapes.contains(&shape)
    })
    .map(drop)
}

fn covering(
    page: &mut Page<'_>,
    raster: Raster,
    before: &RgbaImage,
    (key, place): (&'static str, Place),
) -> Result<usize, String> {
    panelled(page, key, place)?;
    let what = format!("the panel at {place:?} at scale {}", raster.scale);
    settled(page, &what, |after| {
        differs(before, &after, |at| {
            raster.holds(place, at).then_some(PANEL)
        })
        .map_or(Ok(()), Err)
    })?;
    Ok(raster.drawn(before, place))
}

fn compared(page: &mut Page<'_>, raster: Raster) -> Result<usize, String> {
    for (what, place, colour) in NARROW {
        let what = format!("{what} at scale {}", raster.scale);
        settled(page, &what, |shot| raster.filled(&shot, place, colour))?;
    }
    let what = format!("the ringed picture at scale {}", raster.scale);
    settled(page, &what, |shot| raster.enclosed(&shot, RINGED))?;
    let before = settled(page, "the uncovered pictures", |shot| {
        PLACES
            .iter()
            .all(|place| raster.drawn(&shot, *place) > 0)
            .then_some(shot)
            .ok_or_else(|| String::from("a picture is not on screen"))
    })?;
    let mut hidden = 0;
    for panel in PANELS {
        let beneath = covering(page, raster, &before, panel)?;
        if beneath == 0 {
            return Err(format!("the panel at {:?} covers no picture", panel.1));
        }
        hidden += beneath;
    }
    let spilt = covering(page, raster, &before, FLUSH)?;
    if spilt > 0 {
        return Err(format!(
            "{spilt} pixels of a picture are drawn past its last cell"
        ));
    }
    fully(page, raster, &before)?;
    Ok(hidden)
}

fn fully(page: &mut Page<'_>, raster: Raster, before: &RgbaImage) -> Result<(), String> {
    let least = raster.drawn(before, PLACES[1]) / 2;
    panelled(page, "f", FULL)?;
    let what = format!("the panel over every picture at scale {}", raster.scale);
    let covered = settled(page, &what, |shot| {
        let beneath = raster.drawn(&shot, PLACES[2]);
        let inside = raster.drawn(&shot, INSIDE);
        if beneath == 0 && inside > least {
            Ok(shot)
        } else {
            Err(format!(
                "{beneath} pixels of a picture beneath the panel are drawn, and {inside} of the picture in it"
            ))
        }
    })?;
    page.key(&letter("c").down)?;
    settled(page, "the pictures once the panel closed", |after| {
        differs(before, &after, |_| None).map_or(Ok(()), Err)
    })?;
    panelled(page, "r", FULL)?;
    settled(page, "the panel with nothing beneath it", |alone| {
        differs(&alone, &covered, |_| None).map_or(Ok(()), Err)
    })
}

fn reopened(page: &mut Page<'_>) -> Result<(), String> {
    let uncovered = shown(
        page,
        "the six pictures to draw and the missing one to fail",
        &UNCOVERED,
    )?;
    panelled(page, "f", FULL)?;
    shown(
        page,
        "the hidden pictures to stay loaded beside the one in the panel",
        &COVERED,
    )?;
    page.key(&letter("c").down)?;
    let again = page.images("the pictures to be uncovered", |images| {
        images.placed == uncovered.placed
    })?;
    if again == uncovered {
        Ok(())
    } else {
        Err(format!(
            "the uncovered pictures are not as they were: {again:?}"
        ))
    }
}

pub fn covered(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    deployed(context)?;
    let pictures = context.pictures;
    let graphics = context.browser.graphics;
    let url = context.server.address("?plugin=covered");
    let mut notes = Vec::new();
    for scale in SCALES {
        pictures.reset();
        pictures.answer("/pattern.png", Answer::body(blocks()?));
        pictures.answer("/narrow.png", Answer::body(narrow()?));
        pictures.answer("/ringed.png", Answer::body(ringed(scale)?));
        pictures.answer("/gone.png", Answer::status(404));
        let mut page = Page::scaled(context.browser, &url, WHOLE, scale)?;
        approved(&mut page, "covered")?;
        page.click()?;
        reopened(&mut page)?;
        let cell = page.pointer("the cell's size", |_| true)?.cell;
        if graphics == Graphics::WebGl2 {
            let hidden = compared(&mut page, Raster { cell, scale })?;
            notes.push(format!(
                "at scale {scale}, five panels hid {hidden} pixels of the pictures and changed none outside themselves, a narrow picture was drawn whole with what lies beneath beside it, and a picture's first and last rows and columns were drawn"
            ));
        }
        requested_once(
            pictures,
            &["/pattern.png", "/narrow.png", "/ringed.png", "/gone.png"],
        )?;
        page.close()?;
    }
    if graphics == Graphics::WebGpu {
        notes.push(String::from(
            "the headless screenshot of a WebGPU canvas is blank; the cut pictures are checked in pixels under WebGL 2",
        ));
    }
    Ok(notes)
}
