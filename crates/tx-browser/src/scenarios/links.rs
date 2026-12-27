use std::{
    thread,
    time::{Duration, Instant},
};

use tx_ui::shortened;

use super::{Context, RED_PIXELS, displays, letter, named, red, unlit_over};
use crate::{
    browser::{Browser, Graphics, HEIGHT, WIDTH},
    fixtures,
    page::{Page, Pointer, Screen},
    server::{OPENED, Server},
};

pub const RECORDER: &str = r#"(() => {
  const opened = [];
  const times = [];
  Object.defineProperty(window, "txOpened", { value: opened });
  Object.defineProperty(window, "txOpenedAt", { value: times });
  const original = window.open.bind(window);
  window.open = (url, target, features) => {
    const address = String(url);
    times.push(Date.now());
    opened.push(`${address} ${String(target)} ${String(features)} ${navigator.userActivation.isActive ? "active" : "inactive"}`);
    return address.startsWith("mailto:") ? null : original(url, target, features);
  };
})();"#;
const INACTIVE: &str = r#"Object.defineProperty(UserActivation.prototype, "isActive", { configurable: true, get: () => false });"#;
pub const RECORDED: &str = "JSON.stringify(window.txOpened ?? [])";
const OPENED_AT: &str = "(window.txOpenedAt ?? []).at(-1) ?? null";
const FRAMES: &str =
    "new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(() => drawn(0))))";
const ISOLATED: &str = "JSON.stringify([window.opener === null, document.referrer])";
pub const FEATURES: &str = "_blank noopener,noreferrer active";
const MAIL: &str = "mailto:links@example.com";
const SETTLE: Duration = Duration::from_millis(400);
const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const RUN: Duration = Duration::from_millis(450);

struct Linked<'a> {
    page: Page<'a>,
    server: Server,
    origin: String,
    recorded: usize,
    served: usize,
    syncs: u32,
    clicked: Option<Instant>,
}

impl Linked<'_> {
    fn address(&self, name: &str) -> String {
        format!("{}{OPENED}{name}", self.origin)
    }

    fn calls(&mut self) -> Result<Vec<String>, String> {
        let recorded = self.page.evaluate(RECORDED)?;
        serde_json::from_str(recorded.as_str().unwrap_or("null"))
            .map_err(|error| format!("the page recorded no calls of window.open: {error}"))
    }

    fn key(&mut self, character: &'static str) -> Result<(), String> {
        self.page.key(&letter(character).down)
    }

    fn enter(&mut self) -> Result<(), String> {
        self.page.key(&named("Enter", "Enter", 13, "enter").down)
    }

    fn sync(&mut self) -> Result<Screen, String> {
        self.syncs += 1;
        self.key("z")?;
        self.page.shows(&format!("syncs {} |", self.syncs))
    }

    fn pressed(&mut self, keys: &[&'static str]) -> Result<Screen, String> {
        for key in keys {
            self.key(key)?;
        }
        self.sync()
    }

    fn click(&mut self, at: (f64, f64), count: u32) -> Result<(), String> {
        if let Some(rest) = self
            .clicked
            .and_then(|clicked| RUN.checked_sub(clicked.elapsed()))
        {
            thread::sleep(rest);
        }
        self.page.mouse("mouseMoved", at, 0)?;
        self.page.evaluate(FRAMES)?;
        if count == 1 {
            self.page.clicked(at, 1)?;
        } else {
            self.page.clicks(at, count)?;
        }
        self.clicked = Some(Instant::now());
        Ok(())
    }

    fn lines(&mut self, what: &str, wanted: &[(u64, String)]) -> Result<(), String> {
        let found = self.page.pointer(what, |pointer| pointer.lines == wanted);
        found.map(drop).map_err(|error| {
            let shown = self
                .page
                .pointer("the pointer probe", |_| true)
                .map_or_else(|_| String::new(), |pointer| format!("{:?}", pointer.lines));
            format!("{error}: wanted {wanted:?}, shown {shown}")
        })
    }

    fn opened(&mut self, what: &str, wanted: &[String]) -> Result<String, String> {
        self.sync()?;
        let calls = self.calls()?;
        let fresh = calls.get(self.recorded..).unwrap_or_default().to_vec();
        let expected: Vec<String> = wanted
            .iter()
            .map(|address| format!("{address} {FEATURES}"))
            .collect();
        if fresh != expected {
            return Err(format!(
                "{what}: window.open was called with {fresh:?}, not {expected:?}"
            ));
        }
        self.recorded = calls.len();
        let pages: Vec<String> = wanted
            .iter()
            .filter(|address| address.starts_with(&self.origin))
            .map(|address| {
                format!(
                    "{} referer absent",
                    address.strip_prefix(&self.origin).unwrap_or_default()
                )
            })
            .collect();
        let started = Instant::now();
        loop {
            let served = self.server.opened();
            let fresh = served.get(self.served..).unwrap_or_default().to_vec();
            if fresh == pages {
                self.served = served.len();
                return Ok(format!("{what}: {}", expected.join(", ")));
            }
            if started.elapsed() > PATIENCE || fresh.len() > pages.len() {
                return Err(format!(
                    "{what}: the harness served {fresh:?}, not {pages:?}"
                ));
            }
            thread::sleep(STEP);
        }
    }

    fn nothing(&mut self, what: &str) -> Result<String, String> {
        self.sync()?;
        thread::sleep(SETTLE);
        let calls = self.calls()?;
        let fresh = calls.get(self.recorded..).unwrap_or_default();
        let served = self.server.opened();
        let pages = served.get(self.served..).unwrap_or_default();
        if !fresh.is_empty() || !pages.is_empty() {
            return Err(format!(
                "{what}: window.open was called with {fresh:?} and the harness served {pages:?}"
            ));
        }
        Ok(format!("{what}: nothing opened"))
    }

    fn resized(&mut self, cell: (f64, f64), columns: u16, rows: u16) -> Result<Screen, String> {
        let extent = |count: u16, size: f64| {
            let pixels = ((f64::from(count) + 0.5) * size).round();
            format!("{pixels}").parse::<u32>().unwrap_or(1)
        };
        self.page
            .resize(extent(columns, cell.0), extent(rows, cell.1))?;
        self.page.until_sized(columns, rows)
    }

    fn isolated(&mut self) -> Result<String, String> {
        let prefix = format!("{}{OPENED}", self.origin);
        let started = Instant::now();
        let target = loop {
            if let Some(target) = self.page.browser.pages(&prefix).into_iter().next() {
                break target;
            }
            if started.elapsed() > PATIENCE {
                return Err(String::from(
                    "no new page was visible to the DevTools protocol",
                ));
            }
            self.page.evaluate("0")?;
            thread::sleep(STEP);
        };
        let isolated = self.page.browser.inspect(&target, ISOLATED)?;
        if isolated.as_str() == Some("[true,\"\"]") {
            Ok(String::from(
                "a new page opened, visible to the DevTools protocol, with no opener and no referrer",
            ))
        } else {
            Err(format!(
                "the opened page reports [opener is null, referrer] as {isolated}"
            ))
        }
    }
}

fn close_opened(browser: &mut Browser, origin: &str) {
    for target in browser.pages(&format!("{origin}{OPENED}")) {
        drop(browser.call(
            None,
            "Target.closeTarget",
            &serde_json::json!({ "targetId": target }),
        ));
    }
}

fn drawn_picture(linked: &mut Linked<'_>, graphics: Graphics) -> Result<String, String> {
    let session = linked.page.session.clone();
    let count = red(linked.page.browser, &session)?;
    match graphics {
        Graphics::WebGl2 if count < RED_PIXELS => Err(format!(
            "the linked picture is not drawn: {count} red pixels"
        )),
        Graphics::WebGl2 => Ok(format!("the linked picture is drawn: {count} red pixels")),
        Graphics::WebGpu => Ok(String::from(
            "the headless screenshot of a WebGPU canvas is blank; the picture is checked in pixels under WebGL 2",
        )),
    }
}

fn clicks(linked: &mut Linked<'_>, pointer: &Pointer, rows: u64) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let plain = linked.address("plain");
    linked.page.mouse("mouseMoved", pointer.at(1, 0), 0)?;
    linked.lines("the pointer line for plain", &[(rows - 1, plain.clone())])?;
    let over = linked.page.pointer("the highlight over plain", |shown| {
        shown
            .highlight
            .as_deref()
            .is_some_and(|highlight| highlight.starts_with(&format!("{plain} at")))
    })?;
    if over.cursor != "pointer" {
        return Err(format!("the cursor over a link is \"{}\"", over.cursor));
    }
    linked.click(pointer.at(1, 0), 1)?;
    notes.push(linked.opened("a click", std::slice::from_ref(&plain))?);
    notes.push(linked.isolated()?);
    linked.click(pointer.at(1, 0), 2)?;
    notes.push(linked.opened("a double click", std::slice::from_ref(&plain))?);
    linked.click(pointer.at(1, 1), 2)?;
    notes.push(linked.opened(
        "a double click on a link with click",
        &[linked.address("counted")],
    )?);
    linked.page.shows("countedx1 countedx2")?;
    linked.click(pointer.at(2, 2), 1)?;
    notes.push(linked.opened("a link inside a clickable row", &[linked.address("nested")])?);
    linked.click(pointer.at(12, 2), 1)?;
    linked.lines("no line over the row", &[])?;
    notes.push(linked.nothing("the row beside the link")?);
    linked.page.shows("countedx2 rowx1")?;
    linked.click(pointer.at(2, 3), 1)?;
    notes.push(linked.nothing("a clickable node inside a link")?);
    linked.page.shows("rowx1 buttonx1")?;
    linked.click(pointer.at(12, 3), 1)?;
    notes.push(linked.opened("the link around it", &[linked.address("outer")])?);
    let picture = linked.address("picture");
    linked.page.mouse("mouseMoved", pointer.at(3, 5), 0)?;
    linked
        .page
        .pointer("the highlight over the picture", |shown| {
            shown
                .highlight
                .as_deref()
                .is_some_and(|highlight| highlight.starts_with(&format!("{picture} at")))
        })?;
    let graphics = linked.page.browser.graphics;
    notes.push(drawn_picture(linked, graphics)?);
    linked.click(pointer.at(3, 5), 1)?;
    notes.push(linked.opened("an image with its picture drawn", &[picture])?);
    linked.click(pointer.at(12, 4), 1)?;
    notes.push(linked.opened(
        "an image showing the placeholder",
        &[linked.address("placeholder")],
    )?);
    linked.click(pointer.at(1, 6), 1)?;
    notes.push(linked.opened(
        "a mail address, recorded and not passed on",
        &[String::from(MAIL)],
    )?);
    Ok(notes)
}

fn unlit(linked: &mut Linked<'_>, pointer: &Pointer, rows: u64) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    for (name, at) in [
        ("quiet/text", pointer.at(1, 9)),
        ("quiet/picture", pointer.at(20, 5)),
    ] {
        let address = linked.address(name);
        linked.page.mouse("mouseMoved", at, 0)?;
        linked.lines(
            &format!("the pointer line for {name}"),
            &[(rows - 1, address.clone())],
        )?;
        unlit_over(&mut linked.page, name)?;
        linked.click(at, 1)?;
        notes.push(linked.opened(
            &format!("{name}, unlit under the pointing cursor"),
            &[address],
        )?);
    }
    Ok(notes)
}

fn placed(
    linked: &mut Linked<'_>,
    pointer: &Pointer,
    size: (u64, u64),
) -> Result<Vec<String>, String> {
    let (columns, rows) = size;
    let mut notes = Vec::new();
    let (plain, low) = (linked.address("plain"), linked.address("low"));
    linked.page.mouse(
        "mouseMoved",
        pointer.at(1, u16::try_from(rows - 1).unwrap_or(0)),
        0,
    )?;
    linked.lines("the pointer line on the top row", &[(0, low.clone())])?;
    linked.pressed(&["f"])?;
    linked.lines(
        "both lines on the top rows",
        &[(0, format!("Enter {plain}")), (1, low)],
    )?;
    linked.page.mouse("mouseMoved", pointer.at(1, 1), 0)?;
    let counted = linked.address("counted");
    linked.lines(
        "both lines on the bottom rows",
        &[(rows - 2, format!("Enter {plain}")), (rows - 1, counted)],
    )?;
    notes.push(String::from("the address lines take the bottom rows, or the top while the pointer is on the bottom, both at once"));
    linked.page.mouse("mouseMoved", pointer.at(40, 12), 0)?;
    linked.enter()?;
    notes.push(linked.opened("Enter on a focused link", std::slice::from_ref(&plain))?);
    linked.pressed(&["p"])?;
    linked.enter()?;
    notes.push(linked.opened("Enter on a focused image", &[linked.address("picture")])?);
    linked.pressed(&["u"])?;
    let long = linked.address(&format!("long/{}", "a".repeat(120)));
    linked.page.mouse("mouseMoved", pointer.at(1, 7), 0)?;
    let cells = usize::try_from(columns).unwrap_or_default();
    let kept = shortened(&long, cells);
    if !kept.starts_with(&linked.origin) || !kept.ends_with('…') {
        return Err(format!("{kept} does not keep its host"));
    }
    linked.lines(
        "a long address keeping its host",
        &[(rows - 1, kept.clone())],
    )?;
    notes.push(format!("a long address keeps its host: {kept}"));
    Ok(notes)
}

fn within(linked: &mut Linked<'_>, pointer: &Pointer, rows: u64) -> Result<String, String> {
    let (first, tall) = (linked.address("first"), linked.address("tall"));
    linked.pressed(&["t", "o"])?;
    linked.page.mouse("mouseMoved", pointer.at(10, 3), 0)?;
    linked.lines(
        "both lines below a tall link",
        &[
            (rows - 2, format!("Enter {first}")),
            (rows - 1, tall.clone()),
        ],
    )?;
    let row = u16::try_from(rows - 2).unwrap_or(0);
    linked.page.mouse("mouseMoved", pointer.at(10, row), 0)?;
    linked.lines(
        "both lines moved to the top within the same link",
        &[(0, format!("Enter {first}")), (1, tall)],
    )?;
    linked.pressed(&["x", "u"])?;
    Ok(String::from(
        "the address lines are redrawn as the pointer moves them within one link",
    ))
}

fn ahead(
    linked: &mut Linked<'_>,
    pointer: &Pointer,
    size: (u64, u64),
) -> Result<Vec<String>, String> {
    let (_, rows) = size;
    let mut notes = Vec::new();
    linked.pressed(&["l", "o"])?;
    let (first, second) = (linked.address("first"), linked.address("second"));
    linked.page.mouse("mouseMoved", pointer.at(40, 12), 0)?;
    linked.lines("the focus line", &[(rows - 1, format!("Enter {first}"))])?;
    linked.enter()?;
    notes.push(linked.opened("Enter on the first link", std::slice::from_ref(&first))?);
    linked.key("n")?;
    linked.enter()?;
    notes.push(linked.nothing("Enter typed ahead of a key that moves focus")?);
    linked.lines(
        "the focus line after it",
        &[(rows - 1, format!("Enter {second}"))],
    )?;
    linked.enter()?;
    notes.push(linked.opened("Enter once the line shows the new address", &[second])?);
    Ok(notes)
}

fn slowed(linked: &mut Linked<'_>, pointer: &Pointer, rows: u64) -> Result<String, String> {
    let slowed = linked.address("slowed");
    linked.pressed(&["u"])?;
    linked.page.mouse("mouseMoved", pointer.at(1, 5), 0)?;
    linked.lines(
        "the pointer line for the slowed link",
        &[(rows - 1, slowed.clone())],
    )?;
    linked.click(pointer.at(1, 5), 1)?;
    let screen = linked.page.shows("slowed:")?;
    let returned = screen
        .text
        .iter()
        .find_map(|line| line.split("slowed:").nth(1))
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|digits| digits.parse::<f64>().ok())
        .ok_or_else(|| String::from("the slowed handler reported no time"))?;
    let note = linked.opened("a click on a link whose click handler is slow", &[slowed])?;
    let opened = linked
        .page
        .evaluate(OPENED_AT)?
        .as_f64()
        .unwrap_or(f64::MAX);
    if opened >= returned {
        return Err(format!(
            "the page opened the link at {opened}, once the slow click handler had returned at {returned}"
        ));
    }
    Ok(format!("{note}, before the slow click handler returned"))
}

fn alike(
    linked: &mut Linked<'_>,
    cell: (f64, f64),
    size: (u64, u64),
) -> Result<Vec<String>, String> {
    let (_, rows) = size;
    let mut notes = Vec::new();
    let screen = linked.resized(cell, 30, u16::try_from(rows).unwrap_or(1))?;
    let rows = u64::from(screen.size.rows);
    linked
        .page
        .mouse("mouseMoved", (cell.0 * 10.5, cell.1 * 12.5), 0)?;
    let (one, two) = (linked.address("alike/one"), linked.address("alike/two"));
    let (shown, other) = (shortened(&one, 24), shortened(&two, 24));
    if shown != other {
        return Err(format!("{shown} and {other} do not read alike at 24 cells"));
    }
    linked.pressed(&["a"])?;
    linked.lines(
        "the alike focus line",
        &[(rows - 1, format!("Enter {shown}"))],
    )?;
    linked.key("n")?;
    linked.enter()?;
    notes.push(linked.nothing(&format!(
        "Enter between two addresses that both read \"{shown}\""
    ))?);
    linked.enter()?;
    notes.push(linked.opened("Enter again", &[two])?);
    Ok(notes)
}

fn narrow(
    linked: &mut Linked<'_>,
    pointer: &Pointer,
    (columns, rows): (u16, u16),
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let cell = pointer.cell;
    let plain = linked.address("plain");
    linked.pressed(&["x", "f"])?;
    linked.resized(cell, 15, rows)?;
    linked.page.mouse("mouseMoved", pointer.at(1, 0), 0)?;
    linked.lines("no line at 15 cells", &[])?;
    linked.click(pointer.at(1, 0), 1)?;
    linked.enter()?;
    notes.push(linked.nothing("a click and Enter at 15 cells")?);
    for width in [16, 21] {
        linked.resized(cell, width, rows)?;
        let line = shortened(&plain, usize::from(width));
        linked.page.mouse("mouseMoved", pointer.at(1, 0), 0)?;
        linked.lines(
            &format!("the pointer line alone at {width} cells"),
            &[(u64::from(rows) - 1, line.clone())],
        )?;
        linked.enter()?;
        notes.push(linked.nothing(&format!("Enter at {width} cells"))?);
        linked.click(pointer.at(1, 0), 1)?;
        notes.push(linked.opened(
            &format!("a click at {width} cells, under \"{line}\""),
            std::slice::from_ref(&plain),
        )?);
    }
    linked.page.mouse("mouseMoved", pointer.at(1, 7), 0)?;
    let long = linked.address(&format!("long/{}", "a".repeat(120)));
    let end = shortened(&long, 21);
    if !end.starts_with('…') {
        return Err(format!("{end} does not keep the end of its host"));
    }
    linked.lines(
        "a long address keeping the end of its host",
        &[(u64::from(rows) - 1, end.clone())],
    )?;
    notes.push(format!("a long address keeps the end of its host: {end}"));
    linked.resized(cell, 22, rows)?;
    linked.page.mouse("mouseMoved", pointer.at(10, 12), 0)?;
    linked.lines(
        "the focus line at 22 cells",
        &[(
            u64::from(rows) - 1,
            format!("Enter {}", shortened(&plain, 16)),
        )],
    )?;
    linked.enter()?;
    notes.push(linked.opened("Enter at 22 cells", std::slice::from_ref(&plain))?);
    linked.resized(cell, 80, 1)?;
    linked.page.mouse("mouseMoved", pointer.at(1, 0), 0)?;
    linked.lines(
        "the pointer line over the link on one row",
        &[(0, plain.clone())],
    )?;
    linked.click(pointer.at(1, 0), 1)?;
    linked.page.resize(WIDTH, HEIGHT)?;
    linked.page.until_sized(columns, rows)?;
    notes.push(linked.opened(
        "a click on a link under its line on a screen of one row",
        &[plain],
    )?);
    Ok(notes)
}

fn held(linked: &mut Linked<'_>, pointer: &Pointer) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    linked.key("c")?;
    linked.page.shows("Pick")?;
    linked.page.mouse("mouseMoved", pointer.at(40, 12), 0)?;
    linked.lines("no focus line for a select carrying href", &[])?;
    let before = linked.calls()?.len();
    linked.enter()?;
    linked.page.shows("submit:pick")?;
    thread::sleep(SETTLE);
    if linked.calls()?.len() != before || linked.server.opened().len() != linked.served {
        return Err(String::from("a focused select carrying href opened it"));
    }
    notes.push(String::from(
        "a focused select carrying href took Enter and opened nothing",
    ));
    linked.pressed(&["x", "f"])?;
    linked.key("s")?;
    linked.page.shows("Pick one")?;
    linked.page.mouse("mouseMoved", pointer.at(1, 1), 0)?;
    linked.lines("no line while a dialog is open", &[])?;
    linked.click(pointer.at(1, 1), 1)?;
    linked.enter()?;
    linked.page.shows("picked:1")?;
    notes.push(linked.nothing("a click and Enter while a dialog is open")?);
    linked.key("b")?;
    notes.push(displays(
        &mut linked.page,
        "href",
        "is not an address tx opens: its scheme javascript is not http, https or mailto",
    )?);
    Ok(notes)
}

fn linked_page<'a>(
    context: &'a mut Context<'_>,
    query: &str,
    scripts: &[&str],
) -> Result<Linked<'a>, String> {
    let server = context.server.clone();
    let origin = format!("http://127.0.0.1:{}", server.port);
    let url = server.address(query);
    let page = Page::prepared(context.browser, &url, HEIGHT, scripts)?;
    Ok(Linked {
        page,
        server,
        origin,
        recorded: 0,
        served: 0,
        syncs: 0,
        clicked: None,
    })
}

fn followed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut linked = linked_page(context, "?plugin=linked", &[RECORDER])?;
    linked.served = linked.server.opened().len();
    let screen = linked.page.shows("syncs 0 |")?;
    let (columns, rows) = (u64::from(screen.size.columns), u64::from(screen.size.rows));
    let pointer = linked.page.pointer("the pointer probe", |_| true)?;
    let mut notes = clicks(&mut linked, &pointer, rows)?;
    notes.extend(unlit(&mut linked, &pointer, rows)?);
    notes.extend(placed(&mut linked, &pointer, (columns, rows))?);
    notes.push(within(&mut linked, &pointer, rows)?);
    notes.extend(ahead(&mut linked, &pointer, (columns, rows))?);
    notes.push(slowed(&mut linked, &pointer, rows)?);
    notes.extend(alike(&mut linked, pointer.cell, (columns, rows))?);
    notes.extend(narrow(
        &mut linked,
        &pointer,
        (screen.size.columns, screen.size.rows),
    )?);
    notes.extend(held(&mut linked, &pointer)?);
    linked.page.close()?;
    Ok(notes)
}

fn inactive(context: &mut Context<'_>) -> Result<String, String> {
    let mut linked = linked_page(context, "?plugin=linked", &[RECORDER, INACTIVE])?;
    linked.served = linked.server.opened().len();
    linked.page.shows("syncs 0 |")?;
    let pointer = linked.page.pointer("the pointer probe", |_| true)?;
    linked.click(pointer.at(1, 0), 1)?;
    linked.pressed(&["f"])?;
    linked.enter()?;
    let note = linked.nothing("a click and Enter without a user activation")?;
    linked.page.close()?;
    Ok(note)
}

fn provided(context: &mut Context<'_>) -> Result<String, String> {
    let mut linked = linked_page(context, "?plugin=linking", &[RECORDER])?;
    linked.served = linked.server.opened().len();
    linked.page.shows("linking needs your approval")?;
    linked.page.click()?;
    linked.key("y")?;
    linked.page.shows("linking ready")?;
    linked.key("g")?;
    linked.page.shows("provided")?;
    let pointer = linked.page.pointer("the pointer probe", |_| true)?;
    linked.click(pointer.at(1, 0), 1)?;
    let wanted = linked.address("provided");
    let calls = |linked: &mut Linked<'_>| linked.calls().map(|calls| calls.len());
    let started = Instant::now();
    while calls(&mut linked)? == 0 && started.elapsed() < PATIENCE {
        thread::sleep(STEP);
    }
    let recorded = linked.calls()?;
    let note = if recorded == [format!("{wanted} {FEATURES}")] {
        Ok(format!(
            "a link returned through provides and uses opened {wanted}"
        ))
    } else {
        Err(format!(
            "a link returned through provides and uses called window.open with {recorded:?}"
        ))
    };
    linked.page.close()?;
    note
}

pub fn links(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    context.deployment.link(&origin)?;
    context.deployment.offer(&[fixtures::LINKED])?;
    context.browser.discover()?;
    let outcome = followed(context).and_then(|mut notes| {
        notes.push(inactive(context)?);
        notes.push(provided(context)?);
        Ok(notes)
    });
    close_opened(context.browser, &origin);
    context.deployment.offer(&[])?;
    outcome
}
