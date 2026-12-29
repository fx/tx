mod audio;
mod browse;
mod edges;
mod links;
mod pictures;
mod react;
mod seated;
mod stopping;

use std::{
    path::PathBuf,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tx_loopback::Loopback;
use tx_plugin::{Desktop, Limits, Plugin, block_on};
use tx_ui::{
    Arrival, Assets, Dimensions, Fingerprint, Launch, Modifier, Modifiers, Press, Request, Session,
    Size, Source, Steady, load, press,
};

use crate::{
    browser::{Browser, Graphics, HEIGHT, WIDTH},
    fixtures::{self, Deployment},
    page::{Images, Page, Pointer, Screen},
    server::{self, Server},
};

const TALL: u32 = 1100;
const RED_PIXELS: usize = 64;
const NOTICE: &str = "tx: no plugin claims the home screen\nAdd ?plugin=<name> to the address to open a plugin by name.\n\nF8 reload   F9 home";

pub struct Context<'a> {
    pub browser: &'a mut Browser,
    pub server: &'a Server,
    pub deployment: &'a Deployment,
    pub pictures: &'a Loopback,
    pub stranger: &'a Loopback,
}

pub type Scenario = fn(&mut Context<'_>) -> Result<Vec<String>, String>;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    ("home screen", home),
    (
        "the home screen claim opens first and keeps its state",
        claimed,
    ),
    ("rendering and key parity with the desktop", board),
    ("the demo plugin matches the desktop", demo),
    (
        "the demonstration's sound screen plays its tone through Web Audio and shows that it ended",
        sounded,
    ),
    (
        "an approved plugin plays whole data at the lowest and highest rates, a WAV file written in pieces, two playbacks at once, a stop and data it cannot decode through Web Audio, converted to the context's rate in segments that never overlap; a context closed under a playback stops it and the next play opens another, F8 stops a playback and closes its context, a play before any click or key press is refused and opens nothing, an undeclared plugin and a page without Web Audio are refused, a start held past its bound without a reported user activation is refused, a play or write whose segment cannot be scheduled rejects and closes its context, a play after a close not yet announced plays on a new context, and a playback nobody waits for closes its context once it ends",
        audio::audible,
    ),
    (
        "rules, layers, rounding, outlines and padding draw the cells and shapes the desktop draws",
        drawn,
    ),
    (
        "an outline and a frame show every edge in one line at each column and width, also beside a later background that covers part of them",
        edges::edged,
    ),
    (
        "an outline lies on the outermost pixels of its node's own background at each column and width and at several device scales",
        seated::seated,
    ),
    (
        "an image given one axis, the other or neither occupies a square until its picture loads and then the cells its proportions give, as on the desktop, and a missing picture shows its placeholder over a square, dark on the cursor bar",
        sizing,
    ),
    (
        "a spinner turns through its four glyphs with nothing delivered and without running the plugin, and with none on screen the page draws nothing",
        turning,
    ),
    (
        "a plugin that polls while idle and returns the same frozen object draws no frame, answers a key with what it then shows, and is laid out again on a resize",
        idle,
    ),
    (
        "a promise-form dialog takes keys, settles after its flash and refuses a second",
        dialogs,
    ),
    (
        "the pointer clicks, double-clicks and hovers and the wheel turns through the nodes that ask, under the pointing cursor and the highlight, which a target that turns it off goes without, the wheel in whole rows, never during approval or a dialog, and never as a key press",
        pointed,
    ),
    (
        "a link opens from a click or Enter only as its address line showed it, once for a double click, by the topmost target, from an image drawn or not, from a text or an image that turns its highlight off and stays unlit under the pointing cursor, as a provided node, on narrow and one-row screens, never typed ahead, under a dialog, from a focused select, without a user activation or as a refused href, and a mail address is recorded and not passed on, in a new page with no opener and no referrer, before a slow click handler returns, with its lines redrawn as the pointer moves them",
        links::links,
    ),
    (
        "tx.browse opens one address for each key the user presses, after the approval request showed it, refuses a second call for the key, an address the check refuses and an undeclared plugin by throwing, and on Escape, which the browser does not count as a user activation, opens nothing and throws nothing, while the worker's address check agrees with tx-plugin's on one table",
        browse::browse,
    ),
    (
        "dragging, an Alt-drag, a double and a triple click select on any screen and copy on release and on a Ctrl+Shift+C the page receives, leaving drawn lines out and a text node's own lines in, and any other key clears the selection and still reaches the plugin",
        selecting,
    ),
    (
        "a grid draws its table, keeps an undefined action and refuses printing from a screen",
        grid,
    ),
    (
        "a select result keeps an undefined option value in both forms",
        unset,
    ),
    (
        "Ctrl+V, Ctrl+Shift+V, Shift+Insert and a paste without a key each raise the browser's paste event, which reaches an open dialog, then a focused input, then the screen's paste normalised and bounded, never as a key and never as a key press for the clipboard or opening a plugin",
        pasted,
    ),
    ("each reserved key reaches the application", reserved),
    (
        "an address gives its arguments to the plugin it names once the plugin is approved, F8 on the plugin and on a request approved meanwhile keeps them, going back shows the screen as it was left, a plugin opened from the home screen gets none, one opened as a select submits appears without another key, and they stand in for no key press",
        argued,
    ),
    ("F8 reloads the edited plugin", reload),
    ("failure screens", failures),
    (
        "an unhandled rejection fails the plugin as on the desktop",
        rejections,
    ),
    ("the time bound ends a runaway plugin and F8 recovers", time),
    (
        "a screen and a provider that declare nothing sleep, a screen ticks with tx.sleep, a sleep lasts no less than asked, a loop of empty sleeps turns no faster than the shortest sleep while keys are answered, a result arrives beside a pending sleep, time asleep is not bounded but what runs after it is, and a failure or F8 drops a pending sleep",
        sleeping,
    ),
    (
        "several chains of results, each result asked for by the one before it, show their progress, answer a key pressed midway before they end, show their last result and are described fewer times than they have results",
        chained,
    ),
    ("the worker reaches no browser facility", isolation),
    (
        "a module or an asset is read only up to its bound, a module's bound follows the plugin's declared memory, and an SVG one byte past it shows the placeholder",
        bounded,
    ),
    (
        "a deployment redirect is refused, never followed",
        redirected,
    ),
    (
        "an approved plugin fetches without credentials, is refused a redirect and exec, keeps and lists values in IndexedDB per plugin and per deployment across a reload and a marketplace offered again, is refused storage without IndexedDB, and is approved only at its own address",
        approved,
    ),
    (
        "the demonstration launcher claims the home screen and opens a plugin",
        launched,
    ),
    (
        "a streamed response resolves at its headers and shows each piece before the next is written, a chunk that arrives during a resume waits for the next one, leaving the loop, a sleep-based close and F8 close the connection the server sees, a body of 64 MiB nobody reads at first stops the page asking the browser for more at the held bound and is then read whole, a body sent one byte at a time stops it at the held chunks and is then read whole too, closing, leaving the loop, a failure and F8 close a stream paused there, a connection dropped there rejects the next step with nothing held delivered, a connection dropped behind a chunk not yet delivered rejects the step that waits, a stream is refused off its origins, across origins and through a redirect, a request given origins of its own is held to them, plain and streamed, with nothing sent when it is refused, and the demonstration streams its source and closes it while it waits",
        streamed,
    ),
    (
        "a plugin approved for fetch as true is shown that it can reach any address, fetches and streams from an origin no list names without credentials, and is still refused another scheme and credentials in the URL, still fails on a redirect, and is still blocked by the browser's cross-origin rules",
        anywhere,
    ),
    (
        "a plugin approved for a larger fetch response is shown the raised bound, receives a body over the default bound and is refused one past its own",
        responding,
    ),
    (
        "the demonstration's request plugin, approved for any address, shows the status of an address pasted into it, the failure of one the browser's cross-origin rules block, and the refusal of another scheme",
        addressed,
    ),
    (
        "a plugin calls the capability another provides, directly, through a provider that awaits it, and to a provider that awaits a host capability, which learns who called and is contained when it fails",
        provided,
    ),
    (
        "a plugin approved for images is shown its origins, draws a picture of a declared origin through the page's request with no cookie or referrer, shows the placeholder for an undeclared origin, an http address, a picture past the received or decoded bound, a page, an SVG, a 404, a redirect it does not follow, a server without cross-origin permission and a certificate the run did not make, keeps the bytes across a removal and a return, and requests again after a reload",
        pictures::pictures,
    ),
    (
        "six remote pictures are requested at once across two origins, the seventh once one is decoded, and a request closes when its image leaves and when the plugin is reloaded",
        pictures::queued,
    ),
    (
        "the drawing budget draws the first eight of twelve stacked pictures and shows the placeholder for the rest",
        pictures::budgeted,
    ),
    (
        "a remote picture in nodes another plugin returns is judged and drawn by the screen's plugin",
        pictures::framed,
    ),
    (
        "a panel drawn after pictures, one of them missing, hides them where it covers them and nowhere else, to the pixel and at several columns, widths and device scales, a picture inside the panel is drawn, a picture narrower than its cells is drawn whole with the background beneath beside it, and closing the panel shows every picture again without another request",
        pictures::covered,
    ),
    (
        "F8 calls the stop handler of the plugin on screen and starts it afresh once the handler's write has landed",
        stopping::reloaded,
    ),
    (
        "the bound stops a reloaded plugin's busy runs two seconds after F8, a key's run in progress at F8 counting against it, and a second F8 stops them at once, the handler's write kept each time and the unfinished handler named on the console",
        stopping::cut,
    ),
    (
        "a reload and a repeated F8 leave another plugin's busy runs to finish, with its worker and state kept",
        stopping::alone,
    ),
    (
        "closing the page fires pagehide with persisted false, posts the notice without waiting and keeps a resolved write, and closing it during a reload's wait posts the notice to every plugin the reload left running and not again to the reloaded one nor to a provider the reload cut before notifying it",
        stopping::closed,
    ),
    (
        "F8 while a provider's entry module waits for a call of the reloaded plugin cuts the provider's start at the deadline without notifying it, and starts the reloaded plugin afresh within the bound",
        stopping::overtaken,
    ),
    (
        "a page frozen and resumed, and told it was hidden and shown again as a tab switch tells it, gives no notice",
        stopping::hidden,
    ),
    (
        "a write a reload's handler began, held by the page's storage past the bound, lands before the fresh start, while a held read or list does not hold the fresh start",
        stopping::held,
    ),
    (
        "a plugin that declares only a browser module is listed without an entry, refuses a call from the plugin that uses it, opens as its diagnostic from a launcher and from the address, and nothing of it is requested",
        paged,
    ),
    (
        "a page imports the vendored React modules through an import map, each exports the names the record gives, and a component that uses hooks of react and react-dom draws, answers a click and is drawn again within flushSync, with nothing on the console",
        react::react,
    ),
];

struct Stroke {
    down: Value,
    framework: &'static str,
    typed: Option<&'static str>,
    modifiers: Modifiers,
}

fn typed(key: &'static str, code: &str, vk: u32, shift: bool) -> Stroke {
    Stroke {
        down: json!({
            "type": "keyDown", "key": key, "code": code, "text": key,
            "unmodifiedText": key, "windowsVirtualKeyCode": vk,
            "modifiers": if shift { 8 } else { 0 },
        }),
        framework: key,
        typed: Some(key),
        modifiers: Modifiers::default().with(Modifier::Shift, shift),
    }
}

fn named(key: &str, code: &str, vk: u32, framework: &'static str) -> Stroke {
    Stroke {
        down: json!({ "type": "rawKeyDown", "key": key, "code": code, "windowsVirtualKeyCode": vk }),
        framework,
        typed: None,
        modifiers: Modifiers::default(),
    }
}

fn letter(character: &'static str) -> Stroke {
    let upper = character.to_uppercase();
    let vk = upper.chars().next().map_or(0, u32::from);
    typed(character, &format!("Key{upper}"), vk, false)
}

fn shifted_b() -> Stroke {
    let mut stroke = typed("B", "KeyB", 66, true);
    stroke.framework = "b";
    stroke
}

fn control_x() -> Stroke {
    Stroke {
        down: json!({
            "type": "rawKeyDown", "key": "x", "code": "KeyX",
            "windowsVirtualKeyCode": 88, "modifiers": 2,
        }),
        framework: "x",
        typed: None,
        modifiers: Modifiers::default().with(Modifier::Ctrl, true),
    }
}

fn control_shift_c() -> Stroke {
    Stroke {
        down: json!({
            "type": "rawKeyDown", "key": "C", "code": "KeyC",
            "windowsVirtualKeyCode": 67, "modifiers": 10,
        }),
        framework: "c",
        typed: None,
        modifiers: Modifiers::default()
            .with(Modifier::Ctrl, true)
            .with(Modifier::Shift, true),
    }
}

fn chord(key: &str, code: &str, vk: u32, modifiers: u32) -> Value {
    json!({
        "type": "rawKeyDown", "key": key, "code": code,
        "windowsVirtualKeyCode": vk, "modifiers": modifiers,
    })
}

fn pastes() -> [(&'static str, Value); 3] {
    [
        ("Ctrl+V", chord("v", "KeyV", 86, 2)),
        ("Ctrl+Shift+V", chord("V", "KeyV", 86, 10)),
        ("Shift+Insert", chord("Insert", "Insert", 45, 8)),
    ]
}

fn space() -> Stroke {
    let mut stroke = typed(" ", "Space", 32, false);
    stroke.framework = "space";
    stroke
}

fn function(number: u32) -> Stroke {
    let key: &'static str = match number {
        8 => "F8",
        9 => "F9",
        _ => "F10",
    };
    let framework: &'static str = match number {
        8 => "f8",
        9 => "f9",
        _ => "f10",
    };
    named(key, key, 111 + number, framework)
}

fn native_press(stroke: &Stroke) -> Result<Press, String> {
    press(stroke.framework, stroke.typed, stroke.modifiers)
        .ok_or_else(|| format!("no native press for {}", stroke.framework))
}

struct Native {
    screen: Screen,
    failure: Option<String>,
}

fn run_natively(
    deployment: &Deployment,
    marketplace: &str,
    entry: &str,
    size: Size,
    strokes: &[Stroke],
) -> Result<Native, String> {
    let presses = strokes
        .iter()
        .map(native_press)
        .collect::<Result<Vec<_>, _>>()?;
    let launch = Launch {
        plugin: Plugin {
            marketplace: deployment.marketplace(marketplace),
            entry: Some(entry.to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        },
        name: entry.split('/').next().unwrap_or(entry).to_owned(),
        args: Vec::new(),
    };
    let engine = Desktop::new(env!("CARGO_PKG_VERSION"), Limits::default());
    Ok(block_on(async {
        let mut session = Session::open(engine, launch, Rc::new(Steady::started()), size).await;
        for press in &presses {
            session.press(press).await;
        }
        let failure = session.failure().map(|failure| failure.message.clone());
        let screen = Screen {
            size,
            text: session.frame().text(),
            inks: session.frame().inks(),
            shapes: session.frame().shapes(),
        };
        Native { screen, failure }
    }))
}

fn native(
    deployment: &Deployment,
    marketplace: &str,
    entry: &str,
    size: Size,
    strokes: &[Stroke],
) -> Result<Screen, String> {
    let run = run_natively(deployment, marketplace, entry, size, strokes)?;
    match run.failure {
        Some(message) => Err(format!("the desktop run failed: {message}")),
        None => Ok(run.screen),
    }
}

fn native_failure(
    deployment: &Deployment,
    entry: &str,
    strokes: &[Stroke],
) -> Result<String, String> {
    let size = Size {
        columns: 80,
        rows: 24,
    };
    run_natively(deployment, fixtures::MARKETPLACE, entry, size, strokes)?
        .failure
        .ok_or_else(|| format!("{entry} did not fail on the desktop"))
}

fn same(web: &Screen, desktop: &Screen) -> Result<(), String> {
    if web == desktop {
        return Ok(());
    }
    Err(format!(
        "the web and the desktop differ at {}x{}\n--- web ---\n{}\n{}\n{}\n--- desktop ---\n{}\n{}\n{}",
        web.size.columns,
        web.size.rows,
        web.text.join("\n"),
        web.inks.join("\n"),
        web.shapes.join("\n"),
        desktop.text.join("\n"),
        desktop.inks.join("\n"),
        desktop.shapes.join("\n")
    ))
}

fn open<'a>(context: &'a mut Context<'_>, query: &str, height: u32) -> Result<Page<'a>, String> {
    let url = context.server.address(query);
    Page::open(context.browser, &url, height)
}

fn home(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "", HEIGHT)?;
    let screen = page.shows_only(NOTICE)?;
    page.close()?;
    Ok(vec![format!(
        "{}x{} cells",
        screen.size.columns, screen.size.rows
    )])
}

fn counted(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "", HEIGHT)?;
    page.shows("counter 0")?;
    page.close()?;
    let mut page = open(context, "?plugin=counter", HEIGHT)?;
    page.shows("counter 0")?;
    page.click()?;
    page.key(&letter("a").down)?;
    page.key(&letter("b").down)?;
    page.shows("counter 2")?;
    page.key(&function(9).down)?;
    page.key(&letter("c").down)?;
    page.shows("counter 3")?;
    page.close()?;
    let mut page = open(context, "?plugin=board", HEIGHT)?;
    page.shows("none")?;
    page.click()?;
    page.key(&letter("a").down)?;
    page.shows("a(a)")?;
    page.key(&function(9).down)?;
    page.shows("counter 0")?;
    page.key(&letter("b").down)?;
    page.shows("counter 1")?;
    page.close()?;
    Ok(vec![String::from(
        "the first claim that owns its name wins over the claim of a marketplace for another tx and past a broken one",
    )])
}

fn claimed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer(&[fixtures::LAUNCH])?;
    let outcome = counted(context);
    context.deployment.offer(&[])?;
    outcome
}

fn red(browser: &mut Browser, session: &str) -> Result<usize, String> {
    let shot = browser.screenshot(session)?;
    Ok(shot
        .pixels()
        .filter(|pixel| pixel[0] > 200 && pixel[1] < 64 && pixel[2] < 64)
        .count())
}

fn board(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let deployment = context.deployment;
    let graphics = context.browser.graphics;
    let mut page = open(context, "?plugin=board", HEIGHT)?;
    let first = page.shows("board ")?;
    let label = format!("board {}x{}", first.size.columns, first.size.rows);
    if !first.shows(&label) {
        return Err(format!("the board does not show its size as \"{label}\""));
    }
    let images = page.shows("none")?;
    same(
        &images,
        &native(
            deployment,
            fixtures::MARKETPLACE,
            "board/index.ts",
            images.size,
            &[],
        )?,
    )?;
    let strokes = [
        letter("a"),
        shifted_b(),
        control_x(),
        named("Enter", "Enter", 13, "enter"),
        named("ArrowDown", "ArrowDown", 40, "down"),
        named("Tab", "Tab", 9, "tab"),
        space(),
        named("Escape", "Escape", 27, "escape"),
    ];
    page.click()?;
    for stroke in &strokes {
        page.key(&stroke.down)?;
    }
    let pressed = page.shows("escape")?;
    let expected = "a(a) shift+b(B) ctrl+x enter down tab space( ) escape";
    if !pressed.shows(expected) {
        return Err(format!("the keys arrived as\n{}", pressed.text.join("\n")));
    }
    let desktop = native(
        deployment,
        fixtures::MARKETPLACE,
        "board/index.ts",
        pressed.size,
        &strokes,
    )?;
    same(&pressed, &desktop)?;
    let session = page.session.clone();
    let mut notes = vec![format!("keys: {expected}")];
    let red = red(page.browser, &session)?;
    match (graphics, red >= RED_PIXELS) {
        (_, true) => notes.push(format!("{red} red pixels of the PNG on screen")),
        (Graphics::WebGpu, false) => notes.push(String::from(
            "the headless screenshot of a WebGPU canvas is blank; pixels are checked under WebGL 2",
        )),
        (Graphics::WebGl2, false) => {
            return Err(format!(
                "only {red} red pixels on screen: the PNG was not drawn"
            ));
        }
    }
    page.close()?;
    Ok(notes)
}

const CURSOR: [u8; 3] = [0xd4, 0xd4, 0xd4];
const CURSOR_PIXELS: usize = 2_000;

fn themed(screen: &Screen) -> Result<String, String> {
    let row = |wanted: &str| {
        screen
            .text
            .iter()
            .position(|line| line.contains(wanted))
            .and_then(|index| screen.inks.get(index))
            .ok_or_else(|| format!("the demo shows no row with \"{wanted}\""))
    };
    let cursor = row("> ")?;
    let muted = row("[x] describe a screen")?;
    let strong = row(" done")?;
    let checks = [
        (cursor, "/d4d4d4", "an inverse cursor row"),
        (muted, "8a8a8a/-", "a muted row"),
        (strong, " bold", "a bold count"),
    ];
    for (inks, wanted, what) in checks {
        if !inks.contains(wanted) {
            return Err(format!("{what} is not themed: {inks}"));
        }
    }
    Ok(format!("cursor row {cursor}; muted row {muted}"))
}

fn demo(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let deployment = context.deployment;
    let graphics = context.browser.graphics;
    let mut page = open(context, "?plugin=demo", HEIGHT)?;
    page.shows("describe a screen as a tree of nodes")?;
    let strokes = [
        letter("j"),
        named("ArrowDown", "ArrowDown", 40, "down"),
        space(),
    ];
    page.click()?;
    for stroke in &strokes {
        page.key(&stroke.down)?;
    }
    let screen = page.shows("key: space")?;
    same(
        &screen,
        &native(
            deployment,
            fixtures::DEMO,
            "index.ts",
            screen.size,
            &strokes,
        )?,
    )?;
    let mut notes = vec![themed(&screen)?];
    let session = page.session.clone();
    let shot = page.browser.screenshot(&session)?;
    let lit = shot
        .pixels()
        .filter(|pixel| pixel[0] == CURSOR[0] && pixel[1] == CURSOR[1] && pixel[2] == CURSOR[2])
        .count();
    match (graphics, lit >= CURSOR_PIXELS) {
        (_, true) => notes.push(format!("{lit} pixels of the cursor row's inverse background on screen")),
        (Graphics::WebGpu, false) => notes.push(String::from(
            "the headless screenshot of a WebGPU canvas is blank; the cursor row is checked in pixels under WebGL 2",
        )),
        (Graphics::WebGl2, false) => {
            return Err(format!("only {lit} pixels of the cursor row's background on screen"));
        }
    }
    page.close()?;
    Ok(notes)
}

fn natively_sized(
    deployment: &Deployment,
    size: Size,
    cell: Dimensions,
    held: bool,
) -> Vec<String> {
    let marketplace = deployment.marketplace(fixtures::MARKETPLACE);
    let launch = Launch {
        plugin: Plugin {
            marketplace: marketplace.clone(),
            entry: Some(fixtures::SIZING.to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        },
        name: String::from("sizing"),
        args: Vec::new(),
    };
    let engine = Desktop::new(env!("CARGO_PKG_VERSION"), Limits::default());
    let assets = Assets::new(&marketplace, fixtures::SIZING);
    let waiting = Source::Asset(String::from("held.png"));
    block_on(async {
        let mut session = Session::open(engine, launch, Rc::new(Steady::started()), size).await;
        session.measure(cell);
        let placements = session.frame().images().to_vec();
        for placement in placements {
            if !held && placement.source == waiting {
                continue;
            }
            let loaded = load(&assets, &Request::new(placement.source.clone(), 0, 0));
            let arrival = Arrival {
                run: session.run(),
                source: Fingerprint::of(&placement.source),
                size: loaded.ok().map(|loaded| loaded.size),
            };
            session.image_arrived(&arrival).await;
        }
        session.frame().placements()
    })
}

fn pictured(images: &Images, wanted: &[&str]) -> bool {
    images.pictures.len() == wanted.len()
        && images
            .pictures
            .iter()
            .zip(wanted)
            .all(|(shown, wanted)| shown == wanted)
}

const DARK: u8 = 0x5a;

fn corners(placed: &str) -> Option<[(u16, u16); 2]> {
    let mut words = placed.split(' ').skip(1);
    let (left, top) = words.next()?.split_once(',')?;
    let (width, height) = words.next()?.split_once('x')?;
    let [left, top, width, height] =
        [left, top, width, height].map(|cells| cells.parse::<u16>().ok());
    let (left, top) = (left?, top?);
    Some([(left, top), (left + width? - 1, top + height? - 1)])
}

fn patterned(
    page: &mut Page<'_>,
    graphics: Graphics,
    pointer: &Pointer,
    images: &Images,
) -> Result<String, String> {
    let missing = images
        .placed
        .iter()
        .find(|placed| placed.starts_with("missing.png"))
        .ok_or_else(|| String::from("no missing picture is placed"))?;
    let area = corners(missing)
        .ok_or_else(|| format!("the placeholder's area is not read from \"{missing}\""))?;
    let started = Instant::now();
    loop {
        let shown = pattern(page, graphics, pointer, area);
        if shown.is_ok() || started.elapsed() > Duration::from_secs(20) {
            return shown;
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn pattern(
    page: &mut Page<'_>,
    graphics: Graphics,
    pointer: &Pointer,
    [first, last]: [(u16, u16); 2],
) -> Result<String, String> {
    let (left, top) = pointer.at(first.0, first.1);
    let (right, bottom) = pointer.at(last.0, last.1);
    let session = page.session.clone();
    let shot = page.browser.screenshot(&session)?;
    let area: Vec<_> = shot
        .enumerate_pixels()
        .filter(|&(x, y, _)| {
            (left..=right).contains(&f64::from(x)) && (top..=bottom).contains(&f64::from(y))
        })
        .map(|(_, _, pixel)| *pixel)
        .collect();
    let bar = area.iter().filter(|pixel| exactly(**pixel, CURSOR)).count();
    let darkest = area.iter().map(|pixel| pixel[0]).min().unwrap_or(u8::MAX);
    match (graphics, bar > 0) {
        (_, true) if darkest < DARK => Ok(format!(
            "the placeholder on the cursor bar is as dark as {darkest:02x}, between {bar} pixels of the bar"
        )),
        (_, true) => Err(format!(
            "the placeholder on the cursor bar is no darker than {darkest:02x}"
        )),
        (Graphics::WebGpu, false) => Ok(String::from(
            "the headless screenshot of a WebGPU canvas is blank; the placeholder is checked in pixels under WebGL 2",
        )),
        (Graphics::WebGl2, false) => Err(String::from(
            "the cursor bar is not on screen around the placeholder",
        )),
    }
}

fn sizing(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let deployment = context.deployment;
    let graphics = context.browser.graphics;
    let server = context.server;
    server.reset();
    let mut page = open(context, "?plugin=sizing", HEIGHT)?;
    let screen = page.shows("sizing")?;
    let pointer = page.pointer("the cell's size", |_| true)?;
    let measured = page.evaluate("JSON.stringify(JSON.parse(globalThis.txPointer()).cell)")?;
    let [width, height]: [f32; 2] = measured
        .as_str()
        .and_then(|cell| serde_json::from_str(cell).ok())
        .ok_or_else(|| format!("the page reports no cell size: {measured}"))?;
    let cell = Dimensions::new(width, height)
        .ok_or_else(|| format!("the page reports a cell of {width} by {height}"))?;
    let before = natively_sized(deployment, screen.size, cell, false);
    if before
        .iter()
        .any(|placed| placed.ends_with(" settled") && placed.starts_with("held.png"))
    {
        return Err(format!(
            "the desktop settles the held picture before it loads: {before:?}"
        ));
    }
    let loading = [
        "loading",
        "loading",
        "loading",
        "placeholder",
        "placeholder",
        "drawn",
    ];
    let waiting = page.images("the held picture to wait in a square", |images| {
        images.placed == before && pictured(images, &loading)
    });
    let checked = waiting.and_then(|images| {
        let pattern = patterned(&mut page, graphics, &pointer, &images)?;
        Ok((images, pattern))
    });
    server.release(server::HELD);
    let (waiting, pattern) = checked?;
    let after = natively_sized(deployment, screen.size, cell, true);
    let drawn = [
        "drawn",
        "drawn",
        "drawn",
        "placeholder",
        "placeholder",
        "drawn",
    ];
    let loaded = page.images("the held picture to settle in its proportions", |images| {
        images.placed == after && pictured(images, &drawn)
    })?;
    page.close()?;
    Ok(vec![
        format!("a cell of {} by {} pixels", pointer.cell.0, pointer.cell.1),
        format!("while the picture loads: {}", waiting.placed.join("; ")),
        pattern,
        format!("once it has loaded: {}", loaded.placed.join("; ")),
    ])
}

const PILL: [u8; 3] = [0xff, 0x00, 0xff];
const RULE: [u8; 3] = [0x00, 0xff, 0x00];

fn near(pixel: image::Rgba<u8>, colour: [u8; 3]) -> bool {
    pixel
        .0
        .iter()
        .zip(colour)
        .all(|(channel, wanted)| channel.abs_diff(wanted) < 48)
}

fn bounds(shot: &image::RgbaImage, colour: [u8; 3]) -> Option<(u32, u32, u32, u32)> {
    shot.enumerate_pixels()
        .filter(|(_, _, pixel)| near(**pixel, colour))
        .fold(None, |found, (x, y, _)| {
            Some(found.map_or((x, y, x, y), |(left, top, right, bottom)| {
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            }))
        })
}

fn rounded(shot: &image::RgbaImage) -> Result<String, String> {
    let (left, top, right, bottom) =
        bounds(shot, PILL).ok_or_else(|| String::from("the rounded background was not drawn"))?;
    let middle = u32::midpoint(top, bottom);
    let centre = u32::midpoint(left, right);
    let at = |x: u32, y: u32| *shot.get_pixel(x, y);
    let corners = [(left, top), (right, top), (left, bottom), (right, bottom)];
    if corners.iter().any(|&(x, y)| near(at(x, y), PILL)) {
        return Err(format!(
            "the background from {left},{top} to {right},{bottom} has a square corner"
        ));
    }
    if !near(at(left, middle), PILL) || !near(at(centre, top), PILL) {
        return Err(format!(
            "the background from {left},{top} to {right},{bottom} is not filled along its edges"
        ));
    }
    Ok(format!(
        "a rounded background {}x{} pixels with its corners cut",
        right - left + 1,
        bottom - top + 1
    ))
}

fn thin(shot: &image::RgbaImage, ratio: f64) -> Result<String, String> {
    let (left, top, right, bottom) =
        bounds(shot, RULE).ok_or_else(|| String::from("the rule was not drawn"))?;
    let thickness = bottom - top + 1;
    if f64::from(thickness) > ratio.ceil() {
        return Err(format!(
            "the rule from {left},{top} to {right},{bottom} is {thickness} pixels thick"
        ));
    }
    Ok(format!(
        "a rule {} pixels long and {thickness} pixel thick",
        right - left + 1
    ))
}

fn drawn(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let deployment = context.deployment;
    let graphics = context.browser.graphics;
    let mut page = open(context, "?plugin=drawn", HEIGHT)?;
    let screen = page.shows("drawn")?;
    same(
        &screen,
        &native(
            deployment,
            fixtures::MARKETPLACE,
            fixtures::DRAWN,
            screen.size,
            &[],
        )?,
    )?;
    let failed: Vec<String> = page
        .messages()
        .into_iter()
        .filter(|message| message.contains("panicked") || message.starts_with("tx:"))
        .collect();
    if !failed.is_empty() {
        return Err(format!("drawing reported\n{}", failed.join("\n")));
    }
    let mut notes = vec![format!(
        "{} shapes drawn without error, as on the desktop",
        screen.shapes.len()
    )];
    let ratio = page
        .evaluate("window.devicePixelRatio")?
        .as_f64()
        .unwrap_or(1.0);
    let session = page.session.clone();
    let shot = page.browser.screenshot(&session)?;
    match (graphics, bounds(&shot, PILL).is_some()) {
        (_, true) => {
            notes.push(rounded(&shot)?);
            notes.push(thin(&shot, ratio)?);
        }
        (Graphics::WebGpu, false) => notes.push(String::from(
            "the headless screenshot of a WebGPU canvas is blank; rounding and line width are checked in pixels under WebGL 2",
        )),
        (Graphics::WebGl2, false) => {
            return Err(String::from("the rounded background is not on screen"));
        }
    }
    page.close()?;
    Ok(notes)
}

const TURN: [char; 4] = ['◐', '◓', '◑', '◒'];
const TURNING_FOR: Duration = Duration::from_secs(3);
const TURNING_AT_LEAST: Duration = Duration::from_millis(2500);
const GLYPHS: u128 = 4;
const TURNED_EVERY: u128 = 125;
const PUBLISHED_WITHIN: u128 = 500;
const SAMPLED: Duration = Duration::from_millis(20);
const STILL_FOR: Duration = Duration::from_secs(1);
const SETTLING: Duration = Duration::from_millis(300);
const POLLED_WITHIN: Duration = Duration::from_secs(20);
const LEAST_POLLS: u64 = 30;
const COUNTS_POLLS: &str = r#"(() => {
  window.txPolls = 0;
  const Original = window.Worker;
  window.Worker = class extends Original {
    constructor(url, options) {
      super(url, options);
      this.addEventListener("message", ({ data }) => {
        if (typeof data?.request === "string" && JSON.parse(data.request)[1] === "sleep") {
          window.txPolls += 1;
        }
      });
    }
  };
})();"#;
const POLLS: &str =
    "({ polls: window.txPolls, screen: JSON.parse(globalThis.txScreen() ?? \"null\") })";

fn phase(glyph: char) -> Option<u128> {
    TURN.iter()
        .zip(0..)
        .find_map(|(turn, at)| (*turn == glyph).then_some(at))
}

struct Sight {
    glyph: char,
    seen: u128,
    drawn_after: Option<u128>,
    frame: u64,
}

fn least_steps(seen: &[Sight]) -> Option<u128> {
    seen.windows(2)
        .map(|pair| match pair {
            [from, to] => Some((phase(to.glyph)? + GLYPHS - phase(from.glyph)?) % GLYPHS),
            _ => None,
        })
        .sum()
}

fn onward(seen: &[Sight]) -> bool {
    let timed = seen.get(1..).unwrap_or_default();
    let Some((after, last)) = timed
        .first()
        .and_then(|first| first.drawn_after)
        .zip(timed.last())
    else {
        return true;
    };
    least_steps(timed).is_some_and(|steps| {
        steps.saturating_sub(1) * TURNED_EVERY < last.seen - after + PUBLISHED_WITHIN
    })
}

fn every_glyph(seen: &[Sight]) -> bool {
    TURN.iter()
        .all(|glyph| seen.iter().any(|sight| sight.glyph == *glyph))
}

fn watched_enough(seen: &[Sight], now: u128) -> bool {
    let watched = now - seen.first().map_or(0, |first| first.seen);
    watched >= TURNING_FOR.as_millis()
        || (watched >= TURNING_AT_LEAST.as_millis() && every_glyph(seen))
}

fn timeline(seen: &[Sight]) -> String {
    seen.iter()
        .map(|sight| {
            format!(
                "{} at {} ms (frame {})",
                sight.glyph, sight.seen, sight.frame
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn turns(page: &mut Page<'_>, views: &str) -> Result<Vec<Sight>, String> {
    let started = Instant::now();
    let mut seen: Vec<Sight> = Vec::new();
    let mut sampled = None;
    while !watched_enough(&seen, started.elapsed().as_millis()) {
        let sampling = started.elapsed().as_millis();
        let screen = page
            .screen()?
            .ok_or("nothing is drawn while the spinner turns")?;
        let drawn = page.drawn()?;
        if screen.text.get(1).map(String::as_str) != Some(views) {
            return Err(format!(
                "the plugin was run while the spinner turned: {:?}",
                screen.text.get(1)
            ));
        }
        let glyph = screen
            .text
            .first()
            .and_then(|row| row.chars().next())
            .filter(|glyph| phase(*glyph).is_some())
            .ok_or_else(|| format!("the spinner's cell holds no spinner: {:?}", screen.text))?;
        if seen.last().map(|sight| sight.glyph) != Some(glyph) {
            seen.push(Sight {
                glyph,
                seen: started.elapsed().as_millis(),
                drawn_after: sampled,
                frame: drawn,
            });
        }
        sampled = Some(sampling);
        thread::sleep(SAMPLED);
    }
    if !every_glyph(&seen) {
        return Err(format!(
            "the spinner showed only {} in {} ms",
            timeline(&seen),
            TURNING_FOR.as_millis()
        ));
    }
    if !onward(&seen) {
        return Err(format!("the spinner turned backward: {}", timeline(&seen)));
    }
    Ok(seen)
}

fn settled_count(page: &mut Page<'_>) -> Result<u64, String> {
    let started = Instant::now();
    let mut last = page.drawn()?;
    loop {
        thread::sleep(SETTLING);
        let now = page.drawn()?;
        if now == last {
            return Ok(now);
        }
        if started.elapsed() > TURNING_FOR {
            return Err(format!(
                "the page kept drawing with no spinner on screen: {} frames in the last {} ms",
                now - last,
                SETTLING.as_millis()
            ));
        }
        last = now;
    }
}

fn turning(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=turning", HEIGHT)?;
    let shown = page.shows("loading")?;
    let views = shown.text.get(1).cloned().unwrap_or_default();
    let started = Instant::now();
    let seen = turns(&mut page, &views)?;
    let mut notes = vec![format!(
        "the spinner showed {} in {} ms with nothing delivered, and {views} throughout",
        timeline(&seen),
        started.elapsed().as_millis()
    )];
    page.click()?;
    page.key(&letter("s").down)?;
    let stopped = page.shows("loaded")?;
    let before = settled_count(&mut page)?;
    thread::sleep(STILL_FOR);
    let after = page.drawn()?;
    if after != before {
        return Err(format!(
            "the page drew {} frames in {} ms with no spinner on screen",
            after - before,
            STILL_FOR.as_millis()
        ));
    }
    if page.screen()?.as_ref() != Some(&stopped) {
        return Err(String::from(
            "the screen changed with no spinner on it and nothing delivered",
        ));
    }
    notes.push(format!(
        "with no spinner on screen the page drew no frame in {} ms, after {before} in all",
        STILL_FOR.as_millis()
    ));
    page.close()?;
    Ok(notes)
}

fn polled(page: &mut Page<'_>, nth: u32) -> Result<(Screen, u64), String> {
    page.key(&letter("a").down)?;
    let answer = format!(" polls before key {nth}");
    let counted = page.until_screen(&format!("the answer to key {nth}"), |screen| {
        screen
            .text
            .get(1)
            .is_some_and(|line| line.ends_with(&answer))
    })?;
    let polls = counted
        .text
        .get(1)
        .and_then(|line| line.split(' ').next())
        .and_then(|count| count.parse().ok())
        .ok_or_else(|| format!("the page shows no count\n{}", counted.text.join("\n")))?;
    Ok((counted, polls))
}

fn unmoved(page: &mut Page<'_>) -> Result<u64, String> {
    let started = Instant::now();
    let first = page.evaluate(POLLS)?;
    let number = |value: &Value| {
        value
            .as_u64()
            .ok_or_else(|| format!("the page reports no count of polls or frames: {value}"))
    };
    let (counted, drawn) = (number(&first["polls"])?, number(&first["screen"]["drawn"])?);
    let mut enough = None;
    loop {
        let late = started.elapsed() > POLLED_WITHIN;
        let now = page.evaluate(POLLS)?;
        let polls = number(&now["polls"])? - counted;
        if now["screen"] != first["screen"] {
            return Err(format!(
                "the page drew {} frames in {polls} polls while view returned the same frozen object",
                number(&now["screen"]["drawn"])? - drawn
            ));
        }
        if let Some(polls) = enough {
            return Ok(polls);
        }
        if polls >= LEAST_POLLS {
            settled_count(page)?;
            enough = Some(polls);
            continue;
        }
        if late {
            return Err(format!(
                "the plugin polled too seldom: {polls} times in {} ms, not {LEAST_POLLS}, with no frame drawn",
                started.elapsed().as_millis()
            ));
        }
        thread::sleep(SAMPLED);
    }
}

fn drawn_past(page: &mut Page<'_>, count: u64) -> Result<u64, String> {
    let started = Instant::now();
    loop {
        let drawn = page.drawn()?;
        if drawn > count {
            return Ok(drawn);
        }
        if started.elapsed() > TURNING_FOR {
            return Err(format!(
                "the page still had drawn {drawn} frames while view returned new descriptions"
            ));
        }
        thread::sleep(SAMPLED);
    }
}

fn idle(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=idle");
    let mut page = Page::prepared(context.browser, &url, HEIGHT, &[COUNTS_POLLS])?;
    let shown = page.shows("keeping")?;
    page.click()?;
    let (_, first) = polled(&mut page, 1)?;
    settled_count(&mut page)?;
    let polls = unmoved(&mut page)?;
    let (counted, last) = polled(&mut page, 2)?;
    if last < first + polls {
        return Err(format!(
            "the plugin counted {first} polls before key 1 and {last} before key 2, but the page saw {polls} between them"
        ));
    }
    page.resize(WIDTH / 2, HEIGHT / 2)?;
    let resized = page.until_screen("a narrower screen", |screen| {
        screen.size.columns < shown.size.columns
    })?;
    if resized.text.get(1) != counted.text.get(1) || resized.text.get(3) == counted.text.get(3) {
        return Err(format!(
            "the kept description was not laid out in the new space\n{}",
            resized.text.join("\n")
        ));
    }
    page.key(&letter("k").down)?;
    page.shows("rebuilding")?;
    let began = page.drawn()?;
    let drawn = drawn_past(&mut page, began + 1)?;
    page.close()?;
    Ok(vec![
        format!(
            "{polls} polls between two keys without a frame, of {} the plugin counted",
            last - first
        ),
        format!(
            "{} frames drawn by polls with a new object each time",
            drawn - began
        ),
        format!(
            "the kept description was laid out again in {}x{} cells",
            resized.size.columns, resized.size.rows
        ),
    ])
}

fn chosen(page: &mut Page<'_>, position: usize) -> Result<(), String> {
    for _ in 0..position {
        page.key(&named("ArrowDown", "ArrowDown", 40, "down").down)?;
    }
    page.key(&named("Enter", "Enter", 13, "enter").down)
}

fn dialogs(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=demo", HEIGHT)?;
    page.shows("describe a screen as a tree of nodes")?;
    page.click()?;
    page.key(&named("Tab", "Tab", 9, "tab").down)?;
    page.shows("choose a scenario")?;
    chosen(&mut page, 10)?;
    page.shows("Commit message")?;
    for stroke in [letter("h"), letter("i")] {
        page.key(&stroke.down)?;
    }
    page.key(&named("Enter", "Enter", 13, "enter").down)?;
    let answered = "tx.input: \"hi\"";
    page.shows(answered)?;
    chosen(&mut page, 11)?;
    page.shows("First question")?;
    page.key(&letter("x").down)?;
    page.key(&named("Enter", "Enter", 13, "enter").down)?;
    let refused = "tx.select is refused: a dialog is already open; first: \"x\"";
    page.shows(refused)?;
    page.close()?;
    Ok(vec![
        format!("answered: {answered}"),
        format!("second dialog: {refused}"),
    ])
}

const UNGESTURED: &str = "clipboard refused, open refused";
const BACKGROUND: [u8; 3] = [0x12, 0x12, 0x12];
const HOVERED: [u8; 3] = [0x24, 0x24, 0x24];

fn exactly(pixel: image::Rgba<u8>, colour: [u8; 3]) -> bool {
    pixel
        .0
        .iter()
        .zip(colour)
        .all(|(channel, wanted)| channel.abs_diff(wanted) <= 2)
}

fn highlighted(
    page: &mut Page<'_>,
    graphics: Graphics,
    pointer: &Pointer,
) -> Result<String, String> {
    let session = page.session.clone();
    let shot = page.browser.screenshot(&session)?;
    let pixel = |(x, y): (f64, f64)| {
        let index = |extent: u32, wanted: f64| {
            (0..extent)
                .find(|place| f64::from(*place) >= wanted)
                .unwrap_or(extent.saturating_sub(1))
        };
        *shot.get_pixel(index(shot.width(), x), index(shot.height(), y))
    };
    let (over, beside) = (pixel(pointer.at(60, 0)), pixel(pointer.at(60, 2)));
    match (graphics, exactly(beside, BACKGROUND)) {
        (_, true) if exactly(over, HOVERED) => Ok(format!(
            "the highlighted row is {:02x}{:02x}{:02x} over a background of {:02x}{:02x}{:02x}",
            over[0], over[1], over[2], beside[0], beside[1], beside[2]
        )),
        (_, true) => Err(format!(
            "the highlighted row is {over:?}, not the theme's hover highlight over the background"
        )),
        (Graphics::WebGpu, false) => Ok(String::from(
            "the headless screenshot of a WebGPU canvas is blank; the highlight is checked in pixels under WebGL 2",
        )),
        (Graphics::WebGl2, false) => {
            Err(format!("the background beside the highlight is {beside:?}"))
        }
    }
}

fn hovering(page: &mut Page<'_>, at: (f64, f64), id: &str) -> Result<Pointer, String> {
    page.mouse("mouseMoved", at, 0)?;
    let pointer = page.pointer(&format!("the highlight over {id}"), |pointer| {
        pointer
            .highlight
            .as_deref()
            .is_some_and(|highlight| highlight.starts_with(&format!("{id} at")))
    })?;
    if pointer.cursor != "pointer" {
        return Err(format!(
            "the cursor over {id} is \"{}\", not the pointing cursor",
            pointer.cursor
        ));
    }
    Ok(pointer)
}

fn unpointed(page: &mut Page<'_>, what: &str) -> Result<Pointer, String> {
    page.pointer(what, |pointer| {
        pointer.highlight.is_none() && pointer.cursor != "pointer"
    })
}

fn wheeling(
    page: &mut Page<'_>,
    [inner, row, away]: [(f64, f64); 3],
) -> Result<Vec<String>, String> {
    page.wheel(inner, 20.0)?;
    page.shows("seen 11 leave:zone wheel:listx1")?;
    let refused = displays(page, "note wheel", &format!("note wheel: {UNGESTURED}"))?;
    page.wheel(row, -40.0)?;
    page.shows("seen 12 wheel:listx1 wheel:listx-2")?;
    page.wheel(row, 10.0)?;
    page.wheel(row, 10.0)?;
    page.shows("seen 13 wheel:listx-2 wheel:listx1")?;
    page.wheel(away, 60.0)?;
    page.wheel(inner, 60.0)?;
    let turned = page.shows("seen 14 wheel:listx1 wheel:listx3")?;
    Ok(vec![
        refused,
        format!(
            "the wheel reached the region beneath the click targets, down, up and in two halves of a row: {}",
            turned.text[2].trim_end()
        ),
    ])
}

fn unlit_over(page: &mut Page<'_>, id: &str) -> Result<Pointer, String> {
    page.pointer(
        &format!("the pointing cursor and no highlight over {id}"),
        |pointer| pointer.highlight.is_none() && pointer.cursor == "pointer",
    )
}

fn unlit(page: &mut Page<'_>, pointer: &Pointer, away: (f64, f64)) -> Result<String, String> {
    let [quiet, nested, beneath] = [2, 9, 40].map(|column| pointer.at(column, 4));
    page.mouse("mouseMoved", away, 0)?;
    unpointed(page, "no highlight beside the targets")?;
    page.mouse("mouseMoved", quiet, 0)?;
    unlit_over(page, "quiet")?;
    page.clicked(quiet, 1)?;
    page.shows("seen 15 wheel:listx3 click:quietx1")?;
    hovering(page, nested, "nested")?;
    hovering(page, beneath, "beneath")?;
    page.mouse("mouseMoved", away, 0)?;
    unpointed(page, "no highlight beside the targets")?;
    Ok(String::from(
        "a target that turns its highlight off lit neither itself nor the target beneath it, kept the pointing cursor and took its click, and the target nested in it lit",
    ))
}

fn pointing(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let graphics = context.browser.graphics;
    let mut page = open(context, "?plugin=pointed", HEIGHT)?;
    page.shows("pointed needs your approval")?;
    page.click()?;
    let pointer = page.pointer("the pointer probe", |_| true)?;
    let (inner, row, double, zone, away) = (
        pointer.at(2, 0),
        pointer.at(20, 0),
        pointer.at(40, 0),
        pointer.at(3, 1),
        pointer.at(3, 3),
    );
    for at in [inner, zone] {
        page.mouse("mouseMoved", at, 0)?;
        page.clicked(at, 1)?;
    }
    page.wheel(inner, 60.0)?;
    unpointed(&mut page, "no highlight on the approval screen")?;
    page.mouse("mouseMoved", away, 0)?;
    page.key(&letter("y").down)?;
    page.shows("seen 0")?;
    let mut notes = vec![String::from(
        "nothing delivered for clicks, hovering and the wheel on the approval screen",
    )];
    let over = hovering(&mut page, inner, "inner")?;
    notes.push(format!(
        "{} under the \"{}\" cursor",
        over.highlight.unwrap_or_default(),
        over.cursor
    ));
    page.clicked(inner, 1)?;
    page.shows("seen 1 click:innerx1")?;
    notes.push(displays(
        &mut page,
        "note click",
        &format!("note click: {UNGESTURED}"),
    )?);
    let over = hovering(&mut page, row, "row")?;
    page.clicked(row, 1)?;
    page.shows("seen 2 click:innerx1 click:rowx1")?;
    notes.push(String::from(
        "the inner target took its click alone, and the row beside it took the next",
    ));
    hovering(&mut page, double, "row")?;
    notes.push(highlighted(&mut page, graphics, &over)?);
    page.clicks(double, 2)?;
    let doubled = page.shows("seen 4 click:rowx1 click:rowx2")?;
    notes.push(format!(
        "a double click counted: {}",
        doubled.text[2].trim_end()
    ));
    page.mouse("mouseMoved", zone, 0)?;
    page.shows("seen 5 click:rowx2 enter:zone")?;
    notes.push(displays(
        &mut page,
        "note enter",
        &format!("note enter: {UNGESTURED}"),
    )?);
    unpointed(&mut page, "no highlight over a hover region")?;
    page.mouse("mouseMoved", away, 0)?;
    page.shows("seen 6 enter:zone leave:zone")?;
    notes.push(displays(
        &mut page,
        "note leave",
        &format!("note leave: {UNGESTURED}"),
    )?);
    page.mouse("mouseMoved", zone, 0)?;
    page.shows("seen 7 leave:zone enter:zone")?;
    page.mouse("mouseMoved", (-20.0, -20.0), 0)?;
    page.shows("seen 8 enter:zone leave:zone")?;
    notes.push(String::from("leaving the page left the zone"));
    page.mouse("mouseMoved", zone, 0)?;
    page.shows("seen 9 leave:zone enter:zone")?;
    page.key(&letter("s").down)?;
    page.shows("Pick one")?;
    page.mouse("mouseMoved", inner, 0)?;
    unpointed(&mut page, "no highlight while the dialog is open")?;
    page.clicked(inner, 1)?;
    page.mouse("mouseMoved", away, 0)?;
    page.mouse("mouseMoved", row, 0)?;
    page.clicked(row, 1)?;
    page.wheel(row, 60.0)?;
    unpointed(&mut page, "no highlight while the dialog is open")?;
    page.key(&named("Escape", "Escape", 27, "escape").down)?;
    let closed = page.shows("inside zone")?;
    if !closed.shows("seen 9 leave:zone enter:zone") {
        return Err(format!(
            "an event was delivered while the dialog was open\n{}",
            closed.text.join("\n")
        ));
    }
    page.mouse("mouseMoved", away, 0)?;
    page.shows("seen 10 enter:zone leave:zone")?;
    notes.push(String::from(
        "nothing delivered while tx.select was open, and the first movement after it left the zone",
    ));
    notes.extend(wheeling(&mut page, [inner, row, away])?);
    notes.push(unlit(&mut page, &pointer, away)?);
    page.close()?;
    Ok(notes)
}

const SELECTION: [u8; 3] = [0x36, 0x36, 0x36];
const UNCHANGED: &str = "left as it was";
const ALT: u32 = 1;

fn shaded(page: &mut Page<'_>, graphics: Graphics, pointer: &Pointer) -> Result<String, String> {
    let session = page.session.clone();
    let shot = page.browser.screenshot(&session)?;
    let pixel = |(x, y): (f64, f64)| {
        let index = |extent: u32, wanted: f64| {
            (0..extent)
                .find(|place| f64::from(*place) >= wanted)
                .unwrap_or(extent.saturating_sub(1))
        };
        *shot.get_pixel(index(shot.width(), x), index(shot.height(), y))
    };
    let (over, beside) = (pixel(pointer.at(27, 1)), pixel(pointer.at(27, 2)));
    match (graphics, exactly(beside, BACKGROUND)) {
        (_, true) if exactly(over, SELECTION) => Ok(format!(
            "the selected cells are {:02x}{:02x}{:02x} over a background of {:02x}{:02x}{:02x}",
            over[0], over[1], over[2], beside[0], beside[1], beside[2]
        )),
        (_, true) => Err(format!(
            "a selected cell is {over:?}, not the theme's selection highlight over the background"
        )),
        (Graphics::WebGpu, false) => Ok(String::from(
            "the headless screenshot of a WebGPU canvas is blank; the selection is checked in pixels under WebGL 2",
        )),
        (Graphics::WebGl2, false) => {
            Err(format!("the background beside the selection is {beside:?}"))
        }
    }
}

fn plugin_keys(page: &mut Page<'_>, wanted: &str) -> Result<(), String> {
    let screen = page.shows(wanted)?;
    if screen.shows("shift+c") {
        return Err(format!(
            "Ctrl+Shift+C reached the plugin\n{}",
            screen.text.join("\n")
        ));
    }
    Ok(())
}

fn selections(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let graphics = context.browser.graphics;
    let mut page = open(context, "?plugin=selected", HEIGHT)?;
    let approval = page.shows("selected needs your approval")?;
    let pointer = page.pointer("the pointer probe", |_| true)?;
    let row = approval
        .text
        .iter()
        .position(|line| line.contains("selected needs your approval"))
        .and_then(|row| u16::try_from(row).ok())
        .ok_or("the approval screen names no plugin")?;
    page.put(UNCHANGED)?;
    page.clicks(pointer.at(2, row), 3)?;
    let approved = page.clipboard()?;
    if !approved.contains("selected needs your approval") {
        return Err(format!(
            "a triple click on the approval screen copied {approved:?}"
        ));
    }
    let mut notes = vec![format!(
        "a triple click on the approval screen copied {approved:?}"
    )];
    page.key(&letter("y").down)?;
    page.shows("keys none")?;
    page.put(UNCHANGED)?;
    page.key(&control_shift_c().down)?;
    plugin_keys(&mut page, "keys none")?;
    notes.push(page.copied("Ctrl+Shift+C with nothing selected", UNCHANGED)?);
    page.drag(pointer.at(0, 1), pointer.at(29, 1), 0)?;
    notes.push(page.copied("a drag across two boxes", " left 中x    right one")?);
    let shown = page.pointer("the selection across the row", |pointer| {
        pointer.selected == ["0,1 30x1"]
    })?;
    notes.push(format!("the selected cells are {:?}", shown.selected));
    notes.push(shaded(&mut page, graphics, &pointer)?);
    page.drag(pointer.at(19, 1), pointer.at(1, 1), 0)?;
    notes.push(page.copied("a backward drag", "left 中x    right o")?);
    page.put(UNCHANGED)?;
    page.drag(pointer.at(1, 1), pointer.at(19, 1), 0)?;
    notes.push(page.copied("the same drag forward", "left 中x    right o")?);
    page.clicks(pointer.at(15, 1), 2)?;
    notes.push(page.copied("a double click", "right")?);
    page.clicks(pointer.at(1, 4), 2)?;
    notes.push(page.copied("a double click on a text node's own line", "a─b")?);
    page.clicks(pointer.at(7, 4), 3)?;
    notes.push(page.copied("a triple click", " a─b │ c")?);
    page.drag(pointer.at(4, 2), pointer.at(1, 0), ALT)?;
    notes.push(page.copied("an Alt-drag up and left", "\nleft\n")?);
    page.put(UNCHANGED)?;
    page.key(&control_shift_c().down)?;
    notes.push(page.copied("Ctrl+Shift+C", "\nleft\n")?);
    plugin_keys(&mut page, "keys none")?;
    page.key(&named("Shift", "ShiftLeft", 16, "shift").down)?;
    page.pointer(
        "the selection kept through Shift pressed alone",
        |pointer| pointer.selected.len() == 3,
    )?;
    page.key(&named("ScrollLock", "ScrollLock", 145, "scrolllock").down)?;
    page.pointer(
        "the selection cleared by a key tx does not deliver",
        |pointer| pointer.selected.is_empty(),
    )?;
    plugin_keys(&mut page, "keys none")?;
    notes.push(String::from(
        "Shift alone kept the selection, and Scroll Lock, which no plugin receives, cleared it",
    ));
    page.drag(pointer.at(13, 1), pointer.at(17, 1), 0)?;
    notes.push(page.copied("a drag over a word", "right")?);
    page.key(&letter("z").down)?;
    plugin_keys(&mut page, "keys z")?;
    page.pointer("the selection cleared by a key", |pointer| {
        pointer.selected.is_empty()
    })?;
    page.put(UNCHANGED)?;
    page.key(&control_shift_c().down)?;
    page.key(&control_x().down)?;
    plugin_keys(&mut page, "keys z ctrl+x")?;
    notes.push(page.copied("Ctrl+Shift+C after a key cleared the selection", UNCHANGED)?);
    notes.push(String::from(
        "Ctrl+Shift+C never reached the plugin; z and Ctrl+X did, and z cleared the selection",
    ));
    page.close()?;
    Ok(notes)
}

fn pastes_without_a_key(page: &mut Page<'_>) -> Result<(), String> {
    let mut command = named("ScrollLock", "ScrollLock", 145, "scrolllock").down;
    command["commands"] = json!(["paste"]);
    page.key(&command)
}

fn shortcuts(page: &mut Page<'_>) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    page.shows("pasted needs your approval")?;
    page.put("y")?;
    for (_, stroke) in pastes() {
        page.key(&stroke)?;
    }
    page.key(&letter("y").down)?;
    page.shows("seen 0")?;
    notes.push(String::from(
        "no paste reached the approval screen, which only y approved",
    ));
    page.put("one\r\ntwo\rthree\tfour\u{1b}x")?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    let normalised = r#"seen 1 paste:"one\ntwo\nthree\tfourx""#;
    page.shows(normalised)?;
    notes.push(format!("Ctrl+V delivered {normalised}"));
    page.shows("note clipboard refused, open refused")?;
    notes.push(String::from(
        "a write to the clipboard and opening a plugin from paste were refused",
    ));
    page.put("ab")?;
    let mut seen = 1;
    for (name, stroke) in pastes() {
        page.key(&stroke)?;
        seen += 1;
        page.shows(&format!("seen {seen} "))?;
        notes.push(format!(
            "{name} raised the browser's paste event and delivered \"ab\""
        ));
    }
    let screen = page.shows(r#"seen 4 paste:"ab" paste:"ab" paste:"ab""#)?;
    if screen.shows("key:v") || screen.shows("key:insert") {
        return Err(format!(
            "a paste shortcut also arrived as a key\n{}",
            screen.text.join("\n")
        ));
    }
    page.key(&chord("v", "KeyV", 86, 3))?;
    page.shows("seen 5 paste:\"ab\" paste:\"ab\" key:v+ctrl+alt")?;
    notes.push(String::from("Ctrl+Alt+V arrived as a key, not a paste"));
    pastes_without_a_key(page)?;
    page.shows("seen 6 paste:\"ab\" key:v+ctrl+alt paste:\"ab\"")?;
    notes.push(String::from(
        "the browser's own paste command, with no key, delivered \"ab\"",
    ));
    let pointer = page.pointer("the pointer probe", |_| true)?;
    page.drag(pointer.at(0, 1), pointer.at(3, 1), 0)?;
    notes.push(page.copied("a drag over the note", "note")?);
    page.pointer("the selection", |pointer| !pointer.selected.is_empty())?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    page.pointer("the selection cleared by a paste", |pointer| {
        pointer.selected.is_empty()
    })?;
    page.shows("seen 7 key:v+ctrl+alt paste:\"ab\" paste:\"note\"")?;
    notes.push(String::from(
        "a paste cleared the selection and was still delivered",
    ));
    Ok(notes)
}

fn focused_and_bounded(page: &mut Page<'_>) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    page.key(&letter("n").down)?;
    page.shows("seen 8")?;
    let mut typed = String::new();
    for ((name, stroke), (text, kept)) in
        pastes()
            .into_iter()
            .zip([("c\nd", "cd"), ("e", "e"), ("f", "f")])
    {
        page.put(text)?;
        page.key(&stroke)?;
        typed.push_str(kept);
        page.shows_line(&format!("│ {typed}"))?;
        notes.push(format!("{name} pasted into the focused input"));
    }
    page.key(&named("F2", "F2", 113, "f2").down)?;
    page.shows("Ask")?;
    let mut asked = String::new();
    for ((name, stroke), (text, kept)) in
        pastes()
            .into_iter()
            .zip([("w\r\nx", "wx"), ("y", "y"), ("z", "z")])
    {
        page.put(text)?;
        page.key(&stroke)?;
        asked.push_str(kept);
        page.shows_line(&format!("│ {asked}"))?;
        notes.push(format!("{name} pasted into the open input dialog"));
    }
    page.key(&named("Enter", "Enter", 13, "enter").down)?;
    let answered = page.shows("seen 10 key:n key:f2 asked:wxyz")?;
    if !answered.shows("Name cdef") || answered.shows("cdefw") {
        return Err(format!(
            "the dialog's paste reached the focused input beneath it\n{}",
            answered.text.join("\n")
        ));
    }
    notes.push(String::from(
        "the dialog took its pastes alone, leaving the focused input beneath it as it was, and paste was never called",
    ));
    page.key(&named("F3", "F3", 114, "f3").down)?;
    page.shows("seen 11")?;
    let bound = tx_ui::PASTE_BOUND;
    page.put_made(&format!("\"a\".repeat({bound})"))?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    page.shows(&format!("seen 12 asked:wxyz key:f3 paste:{bound}"))?;
    page.put_made(&format!("\"a\".repeat({bound}) + \"b\""))?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    page.key(&letter("z").down)?;
    page.shows(&format!("seen 13 key:f3 paste:{bound} key:z"))?;
    notes.push(format!(
        "a paste of {bound} bytes was delivered and one byte more was dropped whole"
    ));
    Ok(notes)
}

fn pasting(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=pasted", HEIGHT)?;
    let mut notes = shortcuts(&mut page)?;
    notes.extend(focused_and_bounded(&mut page)?);
    page.close()?;
    let mut page = open(context, "?plugin=unpasted", HEIGHT)?;
    page.shows("unpasted keys none")?;
    for (_, stroke) in pastes() {
        page.key(&stroke)?;
    }
    page.key(&letter("z").down)?;
    page.shows("unpasted keys z")?;
    notes.push(String::from(
        "a screen without paste received neither the paste nor the shortcut as a key",
    ));
    page.close()?;
    Ok(notes)
}

fn sounded(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer_only(&[fixtures::SHOWCASE])?;
    let outcome = sounding(context);
    context.deployment.offer(&[])?;
    outcome
}

fn sounding(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=demo");
    let mut page = Page::prepared(context.browser, &url, TALL, &[&audio::recorder(48_000)])?;
    let kept = page.evaluate("JSON.stringify(Object.entries(localStorage))")?;
    let outcome = playing(&mut page);
    page.evaluate(&format!(
        "localStorage.clear(); for (const [key, value] of {}) localStorage.setItem(key, value); true",
        kept.as_str().unwrap_or("[]")
    ))?;
    page.close()?;
    outcome
}

fn playing(page: &mut Page<'_>) -> Result<Vec<String>, String> {
    displays(page, "demo needs your approval", "audio: play sound")?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("describe a screen as a tree of nodes")?;
    for _ in 0..11 {
        page.key(&named("Tab", "Tab", 9, "tab").down)?;
    }
    page.shows("press p to play a short tone")?;
    page.key(&letter("p").down)?;
    let ended = page.shows("the tone ended")?;
    let tone = audio::tone(page, 0.24, 12_000)?;
    Ok(vec![ended.flat(), tone])
}

fn demonstrated(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=demo", HEIGHT)?;
    let notes = demonstrating(&mut page);
    page.close()?;
    notes
}

fn demonstrating(page: &mut Page<'_>) -> Result<Vec<String>, String> {
    page.shows("describe a screen as a tree of nodes")?;
    page.click()?;
    for _ in 0..6 {
        page.key(&named("Tab", "Tab", 9, "tab").down)?;
    }
    page.shows("the input takes a paste")?;
    page.put("ab\r\ncd")?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    page.shows("characters 0, lines 0 abcd")?;
    page.key(&named("F2", "F2", 113, "f2").down)?;
    page.shows("the screen takes a paste")?;
    page.put("one\r\ntwo\tthree")?;
    page.key(&chord("Insert", "Insert", 45, 8))?;
    let screen = page.shows("characters 13, lines 2 abcd")?;
    if !screen.shows("one") || !screen.shows("two three") {
        return Err(format!(
            "the demonstration's paste screen does not show the paste\n{}",
            screen.text.join("\n")
        ));
    }
    let mut notes = vec![format!(
        "the demonstration's paste screen shows {:?}",
        screen.text[1].trim_end()
    )];
    let rows: Vec<String> = (1..=30).map(|row| format!("row {row}")).collect();
    page.put(&rows.join("\n"))?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    notes.push(scrolled(page, "0 above, 14 below", "row 16", "row 17")?);
    for _ in 0..14 {
        page.key(&named("ArrowDown", "ArrowDown", 40, "down").down)?;
    }
    notes.push(scrolled(page, "14 above, 0 below", "row 30", "row 14")?);
    Ok(notes)
}

fn scrolled(
    page: &mut Page<'_>,
    position: &str,
    last: &str,
    hidden: &str,
) -> Result<String, String> {
    page.shows(position)?;
    let screen = page.shows_line(&format!("{last} "))?;
    if screen
        .text
        .iter()
        .any(|line| line.contains(&format!("{hidden} ")))
    {
        return Err(format!(
            "the demonstration's paste screen shows {hidden} at {position}\n{}",
            screen.text.join("\n")
        ));
    }
    Ok(format!(
        "the demonstration's paste screen reads {position:?}, showing through {last} and not {hidden}"
    ))
}

fn pasted(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    context.browser.grant_clipboard(&origin)?;
    context.deployment.offer(&[fixtures::PASTED])?;
    let outcome = pasting(context).and_then(|mut notes| {
        notes.extend(demonstrated(context)?);
        Ok(notes)
    });
    context.deployment.offer(&[])?;
    outcome
}

fn selecting(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    context.browser.grant_clipboard(&origin)?;
    context.deployment.offer(&[fixtures::SELECTED])?;
    let outcome = selections(context);
    context.deployment.offer(&[])?;
    outcome
}

fn pointed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer(&[fixtures::POINTED])?;
    let outcome = pointing(context);
    context.deployment.offer(&[])?;
    outcome
}

const GRID_TABLE: [&str; 8] = [
    "host       state     load   region",
    "alpha      up         0.42  eu-west",
    "beta       down          —  eu-west",
    "gamma      up         1.07  us-east",
    "delta      draining  12.50  ap-south",
    "漢字-edge  up         0.03  ap-east",
    "",
    "5 hosts, 1 down",
];

const UNPRINTABLE: &str = "tx.grid.print is refused: a screen shows a grid as a grid node";

fn grid(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=demo", HEIGHT)?;
    page.shows("describe a screen as a tree of nodes")?;
    page.click()?;
    for _ in 0..2 {
        page.key(&named("Tab", "Tab", 9, "tab").down)?;
    }
    page.shows("a table of hosts")?;
    chosen(&mut page, 0)?;
    let table = page.shows("5 hosts, 1 down")?;
    if table.text.get(..GRID_TABLE.len()) != Some(&GRID_TABLE.map(String::from)[..]) {
        return Err(format!(
            "the table differs from the desktop's\n{}",
            table.text.join("\n")
        ));
    }
    page.key(&named("Escape", "Escape", 27, "escape").down)?;
    page.shows("print from the screen")?;
    chosen(&mut page, 5)?;
    page.shows(UNPRINTABLE)?;
    let mut notes = vec![
        format!("{} table lines as on the desktop", GRID_TABLE.len()),
        format!("print refused: {UNPRINTABLE}"),
    ];
    for (position, answered) in [
        (3, "value=\"beta\" action=undefined"),
        (4, "tx.grid.select: value=\"beta\" action=undefined"),
    ] {
        chosen(&mut page, position)?;
        page.shows("Fleet")?;
        for _ in 0..2 {
            chosen(&mut page, 1)?;
        }
        page.shows(answered)?;
        notes.push(format!("acknowledged: {answered}"));
    }
    page.close()?;
    Ok(notes)
}

fn unset(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=unset", HEIGHT)?;
    page.shows("unset")?;
    page.click()?;
    let mut notes = Vec::new();
    for (opening, answered) in [
        (
            None,
            "node selected=[undefined,1] value=undefined values={}",
        ),
        (
            Some(letter("p")),
            "promise selected=[undefined,1] value=undefined values={}",
        ),
    ] {
        if let Some(opening) = opening {
            page.key(&opening.down)?;
            page.shows("Pick")?;
        }
        for stroke in [
            space(),
            named("ArrowDown", "ArrowDown", 40, "down"),
            space(),
            named("ArrowUp", "ArrowUp", 38, "up"),
            named("Enter", "Enter", 13, "enter"),
        ] {
            page.key(&stroke.down)?;
        }
        page.shows(answered)?;
        notes.push(String::from(answered));
    }
    page.close()?;
    Ok(notes)
}

fn reserved(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=board", HEIGHT)?;
    page.shows("none")?;
    page.evaluate(
        "globalThis.seen = []; addEventListener(\"keydown\", (event) => seen.push([event.key, event.defaultPrevented]));",
    )?;
    page.click()?;
    page.key(&letter("a").down)?;
    page.shows("a(a)")?;
    for stroke in [function(10), control_shift_c(), letter("z")] {
        page.key(&stroke.down)?;
    }
    let after = page.shows("a(a) z(z)")?;
    if after.shows("f10") {
        return Err(String::from("F10 reached the plugin"));
    }
    if after.shows("shift+c") {
        return Err(String::from("Ctrl+Shift+C reached the plugin"));
    }
    page.key(&function(8).down)?;
    page.shows("none")?;
    page.key(&function(9).down)?;
    page.shows("no plugin claims the home screen")?;
    let seen = page.evaluate("JSON.stringify(seen)")?;
    let seen: Vec<(String, bool)> =
        serde_json::from_str(seen.as_str().unwrap_or("[]")).map_err(|error| error.to_string())?;
    for key in ["F9", "F10", "C", "F8"] {
        match seen.iter().find(|(name, _)| name == key) {
            Some((_, true)) => {}
            Some((_, false)) => {
                return Err(format!(
                    "{key} reached the page but the application did not take it"
                ));
            }
            None => return Err(format!("the browser withheld {key} from the page")),
        }
    }
    page.close()?;
    Ok(vec![format!("keydown seen by the page: {seen:?}")])
}

fn reload(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context
        .deployment
        .rewrite(fixtures::RELOAD, &fixtures::reload(1))?;
    let deployment = context.deployment;
    let mut page = open(context, "?plugin=reload", HEIGHT)?;
    page.shows("generation 1")?;
    deployment.rewrite(fixtures::RELOAD, &fixtures::reload(2))?;
    page.click()?;
    page.key(&function(8).down)?;
    page.shows("generation 2")?;
    deployment.rewrite(fixtures::RELOAD, &fixtures::reload(1))?;
    page.close()?;
    Ok(Vec::new())
}

fn argued(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.argue()?;
    context.deployment.offer(&[fixtures::ARGUED])?;
    let notes = opened_with_arguments(context);
    context.deployment.offer(&[])?;
    notes
}

const ARGUED: &str = "?plugin=argued&arg=open&arg=a%20b&arg=";
const GIVEN: &str = r#"["open","a b",""]"#;

fn opened_with_arguments(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, ARGUED, HEIGHT)?;
    page.shows("argued needs your approval")?;
    page.click()?;
    page.key(&letter("y").down)?;
    freshly_argued(&mut page)?;
    page.key(&letter("a").down)?;
    page.shows("argued opens 1 keys 1")?;
    page.key(&function(8).down)?;
    freshly_argued(&mut page)?;
    page.key(&letter("a").down)?;
    page.shows("argued opens 1 keys 1")?;
    page.key(&function(9).down)?;
    page.shows("opener ready")?;
    page.key(&letter("o").down)?;
    let left = page.shows("argued opens 1 keys 1")?;
    if !left.shows(GIVEN) {
        return Err(format!(
            "the screen lost its arguments\n{}",
            left.text.join("\n")
        ));
    }
    page.key(&function(9).down)?;
    page.shows("opener ready")?;
    page.key(&letter("u").down)?;
    let unargued = page.shows("argued opens 0 keys 0")?;
    if !unargued.shows("given nothing") {
        return Err(format!(
            "a plugin opened from the home screen was given arguments\n{}",
            unargued.text.join("\n")
        ));
    }
    page.key(&function(9).down)?;
    page.shows("opener ready")?;
    page.key(&letter("s").down)?;
    page.shows("Open from a select")?;
    page.key(&named("Enter", "Enter", 13, "enter").down)?;
    page.shows("argued opens 0 keys 0")?;
    let approvals = page.evaluate(
        "(() => { const kept = Object.entries(localStorage).filter(([key]) => key.endsWith(',\"argued\"]')); for (const [key] of kept) localStorage.removeItem(key); return JSON.stringify(kept); })()",
    )?;
    page.close()?;
    reloaded_request(context, approvals.as_str().unwrap_or("[]"))?;
    Ok(vec![
        format!("open was called once with {GIVEN} after the approval, and once after F8"),
        String::from(
            "the home screen's plugin went back to the screen as it was left, and opened another with no call of open",
        ),
        String::from("a plugin opened as a select submitted appeared with no further key"),
        format!("F8 on the request, approved meanwhile, opened the plugin with {GIVEN}"),
    ])
}

fn freshly_argued(page: &mut Page<'_>) -> Result<(), String> {
    let fresh = page.shows("argued opens 1 keys 0")?;
    if fresh.shows(GIVEN) && fresh.shows("clipboard needs a key, browse needs a key") {
        return Ok(());
    }
    Err(format!(
        "open did not get the arguments, or asked for a key press's right\n{}",
        fresh.text.join("\n")
    ))
}

fn reloaded_request(context: &mut Context<'_>, approvals: &str) -> Result<(), String> {
    let mut page = open(context, ARGUED, HEIGHT)?;
    page.shows("argued needs your approval")?;
    page.click()?;
    page.evaluate(&format!(
        "for (const [key, value] of {approvals}) localStorage.setItem(key, value); true"
    ))?;
    page.key(&function(8).down)?;
    freshly_argued(&mut page)?;
    page.close()
}

fn failures(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let cases = [
        ("?plugin=crash", "broken on purpose"),
        ("?plugin=separated", "at separated/lib.ts:2:7"),
        ("?plugin=nosuch", "unknown plugin \"nosuch\""),
        (
            "?plugin=nosuch",
            "aab-broken is broken and may offer it: invalid manifest",
        ),
        ("?plugin=..%2Fboard", "valid plugin name"),
        (
            "?plugin=update",
            "\"update\" is reserved for a command of tx",
        ),
        ("?plugin=secret", "secret needs your approval"),
        ("?plugin=ancient", "requires tx >=99.0.0"),
    ];
    for (query, wanted) in cases {
        let mut page = open(context, query, HEIGHT)?;
        page.shows(wanted)?;
        page.close()?;
    }
    Ok(Vec::new())
}

fn rejections(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let deployment = context.deployment;
    let mut notes = Vec::new();
    for (entry, query) in [
        (fixtures::REJECT_START, "?plugin=rejectstart"),
        (fixtures::REJECT_VIEW, "?plugin=rejectview"),
    ] {
        let wanted = native_failure(deployment, entry, &[])?;
        let mut page = open(context, query, HEIGHT)?;
        page.shows(&wanted)?;
        page.close()?;
        notes.push(format!("{entry}: {wanted}"));
    }
    let strokes = [letter("a")];
    for (entry, query) in [
        (fixtures::REJECT_KEY, "?plugin=rejectkey"),
        (fixtures::REJECT_THROW, "?plugin=rejectthrow"),
    ] {
        let wanted = native_failure(deployment, entry, &strokes)?;
        let mut page = open(context, query, HEIGHT)?;
        page.shows("reject ready")?;
        page.click()?;
        for stroke in &strokes {
            page.key(&stroke.down)?;
        }
        page.shows(&wanted)?;
        page.close()?;
        notes.push(format!("{entry} after a key: {wanted}"));
    }
    Ok(notes)
}

fn time(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=spin", HEIGHT)?;
    page.shows("spin 0")?;
    page.click()?;
    let started = std::time::Instant::now();
    page.key(&letter("a").down)?;
    page.shows("time bound of 1000 ms")?;
    let ended = started.elapsed();
    page.key(&function(8).down)?;
    page.shows("spin 0")?;
    page.close()?;
    Ok(vec![format!("ended after {} ms", ended.as_millis())])
}

fn figures(screen: &Screen, prefix: &str) -> Result<Vec<u128>, String> {
    let line = screen
        .text
        .iter()
        .find(|line| line.starts_with(prefix))
        .ok_or_else(|| {
            format!(
                "no line starts with \"{prefix}\"\n{}",
                screen.text.join("\n")
            )
        })?;
    Ok(line
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect())
}

fn sleeping(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut napper = open(context, "?plugin=napper", HEIGHT)?;
    napper.shows("naps 2")?;
    napper.close()?;
    let mut notes = vec![String::from(
        "a plugin that declares nothing ticked to 2 with no approval asked",
    )];
    let mut page = open(context, "?plugin=sleeper", HEIGHT)?;
    page.shows("sleeper needs your approval")?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("ticks 3")?;
    notes.push(String::from("the screen ticked to 3 with no key pressed"));
    page.key(&letter("z").down)?;
    page.key(&letter("w").down)?;
    let waited = page.shows("slept after")?;
    let after = figures(&waited, "slept after")?;
    if after.first().is_none_or(|after| *after < 300) {
        return Err(format!(
            "a sleep of 300 ms ended {after:?} ms after it began"
        ));
    }
    notes.push(format!(
        "a key pressed during the loop slept {after:?} ms for 300"
    ));
    page.key(&letter("n").down)?;
    let provided = figures(&page.shows("napped after")?, "napped after")?;
    if provided.first().is_none_or(|after| *after < 300) {
        return Err(format!(
            "a provider's sleep of 300 ms ended {provided:?} ms after it began"
        ));
    }
    notes.push(format!(
        "a provider that declares nothing slept {provided:?} ms for 300"
    ));
    let looped = page.shows(" in ")?;
    let shortest = tx_plugin::SHORTEST_SLEEP.as_millis();
    let [turns, spent] = figures(&looped, "turns")?[..] else {
        return Err(format!("the loop reported {}", looped.text.join("\n")));
    };
    if turns == 0 || turns > spent / shortest + 1 {
        return Err(format!(
            "a loop of empty sleeps turned {turns} times in {spent} ms, against a shortest sleep of {shortest} ms"
        ));
    }
    notes.push(format!(
        "a loop of empty sleeps turned {turns} times in {spent} ms"
    ));
    if looped.shows("time bound") {
        return Err(String::from("the loop of empty sleeps was stopped"));
    }
    page.key(&letter("c").down)?;
    page.shows("stored cleared")?;
    page.key(&letter("l").down)?;
    page.key(&function(8).down)?;
    page.shows("stored unread")?;
    std::thread::sleep(std::time::Duration::from_millis(2000));
    page.key(&letter("s").down)?;
    page.shows("stored absent")?;
    notes.push(String::from("a sleep pending at F8 never wrote its value"));
    page.key(&letter("l").down)?;
    std::thread::sleep(std::time::Duration::from_millis(2000));
    page.key(&letter("s").down)?;
    page.shows("stored true")?;
    page.key(&letter("c").down)?;
    page.shows("stored cleared")?;
    waking(&mut page, &mut notes)?;
    page.close()?;
    Ok(notes)
}

fn chained(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer(&[fixtures::CHAINED])?;
    let outcome = chaining(context);
    context.deployment.offer(&[])?;
    outcome
}

fn chaining(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=chained", HEIGHT)?;
    page.shows("chained needs your approval")?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("idle")?;
    page.key(&letter("b").down)?;
    let under_way = page.shows("chaining")?;
    let seen = figures(&under_way, "chaining")?;
    page.key(&letter("p").down)?;
    let pressed = page.shows("pressed after")?;
    if !pressed.shows("chaining") {
        return Err(format!(
            "the key was answered once the chains had ended\n{}",
            pressed.text.join("\n")
        ));
    }
    let answered = figures(&pressed, "pressed after")?;
    page.key(&letter("e").down)?;
    let ended = page.shows("chained")?;
    let (results, last) = (figures(&ended, "chained")?, figures(&ended, "ends at")?);
    let views = figures(&ended, "viewed")?;
    let ([seen], [answered], [results], [last], [views]) = (
        &seen[..],
        &answered[..],
        &results[..],
        &last[..],
        &views[..],
    ) else {
        return Err(format!("the chains reported\n{}", ended.text.join("\n")));
    };
    if seen > answered || answered >= results || results != last || views >= results {
        return Err(format!(
            "the chains showed {seen} results, answered a key after {answered}, and ended with {results} results for {last} and {views} descriptions"
        ));
    }
    page.close()?;
    Ok(vec![format!(
        "the chains showed {seen} results on the way, answered a key after {answered} and ended with {results} results in {views} descriptions"
    )])
}

fn waking(page: &mut Page<'_>, notes: &mut Vec<String>) -> Result<(), String> {
    page.key(&letter("x").down)?;
    let long = page.shows("slept long after")?;
    let after = figures(&long, "slept long after")?;
    if after.first().is_none_or(|after| *after < 1500) || long.shows("time bound") {
        return Err(format!(
            "a sleep of 1500 ms ended {after:?} ms after it began\n{}",
            long.text.join("\n")
        ));
    }
    notes.push(format!(
        "a sleep of 1500 ms, longer than the bound of 1000 ms, ended after {after:?} ms and what followed ran"
    ));
    page.key(&letter("r").down)?;
    let beside = figures(
        &page.shows("napped beside a sleep")?,
        "napped beside a sleep",
    )?;
    if beside.first().is_none_or(|spent| *spent >= 5000) {
        return Err(format!(
            "a result due beside a pending sleep of 5000 ms arrived after {beside:?} ms"
        ));
    }
    notes.push(format!(
        "a provider's result arrived {beside:?} ms in, while a sleep of 5000 ms was pending"
    ));
    page.key(&letter("f").down)?;
    page.shows("broken while asleep")?;
    std::thread::sleep(std::time::Duration::from_millis(1000));
    page.key(&function(8).down)?;
    page.shows("stored unread")?;
    page.key(&letter("s").down)?;
    page.shows("stored absent")?;
    notes.push(String::from(
        "a sleep pending when its plugin failed never wrote its value",
    ));
    page.key(&letter("p").down)?;
    page.shows("time bound of 1000 ms")?;
    page.key(&function(8).down)?;
    page.shows("stored unread")?;
    notes.push(String::from(
        "a loop that began after a sleep was stopped by the bound and F8 recovered",
    ));
    Ok(())
}

fn isolation(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let attempts: Vec<&str> = fixtures::PROBE
        .lines()
        .filter_map(|line| line.strip_prefix("await attempt(\""))
        .filter_map(|line| line.split('"').next())
        .collect();
    let last = attempts.last().copied().unwrap_or_default();
    let server = context.server;
    let mut page = open(context, "?plugin=probe", TALL)?;
    let screen = page.shows(&format!("{last}:"))?;
    let mut lines = Vec::new();
    for attempt in &attempts {
        let line = screen
            .text
            .iter()
            .find(|line| line.starts_with(&format!("{attempt}:")))
            .ok_or_else(|| {
                format!(
                    "the probe shows no line for {attempt}\n{}",
                    screen.text.join("\n")
                )
            })?;
        if !line.starts_with(&format!("{attempt}: refused")) {
            return Err(format!(
                "the worker reached a facility: {}",
                line.trim_end()
            ));
        }
        lines.push(line.trim_end().to_owned());
    }
    let leaked: Vec<PathBuf> = server
        .requests()
        .iter()
        .filter(|request| !request.starts_with(server::PREFIX))
        .map(PathBuf::from)
        .collect();
    if !leaked.is_empty() {
        return Err(format!("the worker reached the server: {leaked:?}"));
    }
    page.close()?;
    Ok(lines)
}

const MODULE_BOUND: u64 = 64 * 1024 * 1024 / 16;
const NARROWED_BOUND: u64 = 32 * 1024 * 1024 / 16;
const ASSET_BOUND: u64 = 8 * 1024 * 1024;
const SOCKET_SLACK: u64 = 64 * 1024 * 1024;

fn stopped(server: &Server, path: &str, bound: u64) -> Result<String, String> {
    let started = std::time::Instant::now();
    loop {
        let stream = server.stream(path);
        if stream.ended {
            if stream.sent > bound + SOCKET_SLACK {
                return Err(format!(
                    "{} bytes of {path} were sent before the browser stopped, more than its bound of {bound} and what sockets buffer",
                    stream.sent
                ));
            }
            return Ok(format!(
                "{path}: the browser stopped an endless body after {} bytes were sent (bound {bound})",
                stream.sent
            ));
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            return Err(format!(
                "the browser kept reading {path}: {} bytes sent and still open",
                stream.sent
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

fn bounded(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let server = context.server;
    server.reset();
    let mut page = open(context, "?plugin=endless", HEIGHT)?;
    page.shows(&format!("a module is at most {MODULE_BOUND} bytes"))?;
    page.close()?;
    let module = stopped(
        server,
        "/tools/tx/marketplaces/fixtures/endless/index.ts",
        MODULE_BOUND,
    )?;
    let mut page = open(context, "?plugin=narrowed", HEIGHT)?;
    page.shows(&format!("a module is at most {NARROWED_BOUND} bytes"))?;
    page.close()?;
    let narrowed = stopped(server, crate::server::NARROWED, NARROWED_BOUND)?;
    let mut page = open(context, "?plugin=huge", HEIGHT)?;
    page.shows("huge asset")?;
    let asset = stopped(
        server,
        "/tools/tx/marketplaces/fixtures/huge/big.png",
        ASSET_BOUND,
    )?;
    let svg = page.images(
        "an SVG at the bound to draw and one a byte past it to show the placeholder",
        |images| pictured(images, &["placeholder", "drawn", "placeholder"]),
    )?;
    page.close()?;
    Ok(vec![
        module,
        narrowed,
        asset,
        format!(
            "an endless PNG, an SVG of {ASSET_BOUND} bytes and one of a byte more show {}",
            svg.pictures.join(", ")
        ),
    ])
}

const REFUSED: &str = "which is refused";

fn squashed(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

fn requested(server: &Server, path: &str) -> bool {
    server.requests().iter().any(|request| request == path)
}

fn settled(server: &Server, paths: &[&str]) -> Result<(), String> {
    let started = std::time::Instant::now();
    while !paths.iter().all(|path| requested(server, path)) {
        if started.elapsed() > std::time::Duration::from_secs(20) {
            return Err(format!("the page never requested all of {paths:?}"));
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    Ok(())
}

fn redirected(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let server = context.server;
    let graphics = context.browser.graphics;
    let mut notes = Vec::new();
    for plugin in ["moved", "away"] {
        let mut page = open(context, &format!("?plugin={plugin}"), HEIGHT)?;
        let screen = page.shows("redirected")?;
        page.close()?;
        let shown = squashed(&screen.text.concat());
        let wanted = format!("the deployment redirected the request for {plugin}/");
        if !shown.contains(&squashed(&wanted)) || !shown.contains(&squashed(REFUSED)) {
            return Err(format!(
                "{plugin} did not fail with the refusal\n{}",
                screen.text.join("\n")
            ));
        }
        notes.push(format!("{plugin}: {}", screen.flat()));
    }
    let mut page = open(context, "?plugin=astray", HEIGHT)?;
    page.shows("astray assets")?;
    let sources: Vec<&str> = server::REDIRECTS
        .iter()
        .map(|(source, _)| *source)
        .filter(|source| source.contains("/astray/"))
        .collect();
    settled(server, &sources)?;
    let session = page.session.clone();
    let red = red(page.browser, &session)?;
    page.close()?;
    if graphics == Graphics::WebGl2 && red > 0 {
        return Err(format!(
            "{red} red pixels on screen: a redirected asset was drawn"
        ));
    }
    let elsewhere = format!("{}marketplaces/{}/", server::PREFIX, fixtures::ELSEWHERE);
    let followed: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|request| request.starts_with(&elsewhere))
        .collect();
    if !followed.is_empty() {
        return Err(format!("the page followed a redirect to {followed:?}"));
    }
    notes.push(String::from(
        "no redirect target was requested and no redirected asset was drawn",
    ));
    Ok(notes)
}

fn displays(page: &mut Page<'_>, marker: &str, wanted: &str) -> Result<String, String> {
    let screen = page.shows(marker)?;
    let shown = squashed(&screen.text.concat());
    if shown.contains(&squashed(wanted)) {
        Ok(screen.flat())
    } else {
        Err(format!(
            "the screen does not show \"{wanted}\"\n{}",
            screen.text.join("\n")
        ))
    }
}

fn granted(context: &mut Context<'_>, origin: &str) -> Result<Vec<String>, String> {
    let server = context.server;
    let mut page = open(context, "?plugin=granted", TALL)?;
    displays(&mut page, "granted needs your approval", origin)?;
    displays(
        &mut page,
        "granted needs your approval",
        "storage value: up to 128 MiB",
    )?;
    displays(
        &mut page,
        "granted needs your approval",
        "storage total: up to 512 MiB",
    )?;
    page.evaluate("document.cookie = \"tx-session=1; path=/\"")?;
    let ambient = page.evaluate(&format!(
        "fetch(\"{}\").then((response) => response.text())",
        server::ECHO
    ))?;
    if ambient.as_str() != Some("cookie sent referer sent") {
        return Err(format!(
            "the page's own request did not carry the cookie and referer the control needs: {ambient}"
        ));
    }
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("granted ready")?;
    page.key(&letter("f").down)?;
    let fetched = displays(
        &mut page,
        "fetched:",
        "fetched: 200 cookie absent referer absent",
    )?;
    page.key(&letter("r").down)?;
    let bounced = displays(
        &mut page,
        "bounced:",
        "tx.fetch on the web follows no redirect",
    )?;
    page.key(&letter("x").down)?;
    let ran = displays(&mut page, "ran:", "a browser cannot run a local program")?;
    page.key(&letter("i").down)?;
    let piped = displays(&mut page, "piped:", "a browser cannot run a local program")?;
    page.key(&letter("n").down)?;
    let spawned = displays(
        &mut page,
        "spawned:",
        "a browser cannot run a local program",
    )?;
    page.key(&letter("a").down)?;
    let played = displays(&mut page, "played:", "played: playing")?;
    page.key(&letter("s").down)?;
    displays(&mut page, "stored:", "stored: absent")?;
    let before = server.requests().len();
    page.key(&letter("w").down)?;
    let wrote = displays(&mut page, "wrote:", "wrote: written")?;
    page.key(&letter("b").down)?;
    displays(&mut page, "wrote: big", "wrote: big")?;
    page.key(&letter("l").down)?;
    displays(&mut page, "listed:", "listed: big,key")?;
    page.key(&letter("p").down)?;
    displays(&mut page, "prefixed:", "prefixed: big")?;
    let sent = server.requests().split_off(before);
    if !sent.is_empty() {
        return Err(format!("storing a value sent requests: {sent:?}"));
    }
    page.close()?;
    let mut page = open(context, "?plugin=granted", HEIGHT)?;
    page.shows("granted ready")?;
    page.key(&letter("s").down)?;
    let reloaded = displays(&mut page, "stored:", r#"stored: {"kept":"value"}"#)?;
    page.key(&letter("g").down)?;
    let big = displays(&mut page, "big:", "big: 4194305 characters")?;
    if page.browser.graphics == Graphics::WebGl2 {
        page.key(&letter("j").down)?;
        displays(&mut page, "full:", "full: saved")?;
        page.key(&letter("k").down)?;
        displays(
            &mut page,
            "over:",
            "a value is at most 134217728 bytes of JSON, and this one is 134217729",
        )?;
        page.key(&letter("h").down)?;
        displays(&mut page, "back:", "back: intact")?;
    }
    page.key(&letter("l").down)?;
    let listed = displays(&mut page, "listed:", "listed: big,key")?;
    let kept = kept(&mut page)?;
    page.close()?;
    let twin = twinned(context)?;
    let mut page = open(context, "index.html?plugin=granted", TALL)?;
    let apart = displays(&mut page, "granted needs your approval", origin)?;
    page.key(&letter("y").down)?;
    page.shows("granted ready")?;
    page.key(&letter("s").down)?;
    let separate = displays(&mut page, "stored:", "stored: absent")?;
    page.close()?;
    Ok(vec![
        fetched, bounced, ran, piped, spawned, played, wrote, reloaded, big, listed, kept, twin,
        apart, separate,
    ])
}

fn kept(page: &mut Page<'_>) -> Result<String, String> {
    let local = page.evaluate(
        "JSON.stringify(Object.keys(localStorage).filter((key) => !key.startsWith('[\"tx.approvals\"')).sort())",
    )?;
    if local.as_str() != Some("[]") {
        return Err(format!(
            "something other than approvals is kept in localStorage: {local}"
        ));
    }
    let databases = page.evaluate(
        "indexedDB.databases().then((found) => JSON.stringify(found.map((database) => database.name).sort()))",
    )?;
    let named = r#"[\"tx.storage\",\"/tools/tx/\"]"#;
    if !databases
        .as_str()
        .is_some_and(|names| names.contains(named))
    {
        return Err(format!(
            "the values are not kept in an IndexedDB database of their deployment: {databases}"
        ));
    }
    Ok(format!(
        "localStorage holds approvals only; IndexedDB databases {databases}"
    ))
}

fn twinned(context: &mut Context<'_>) -> Result<String, String> {
    let mut page = open(context, "?plugin=twin", TALL)?;
    page.shows("granted ready")?;
    page.key(&letter("s").down)?;
    displays(&mut page, "stored:", "stored: absent")?;
    page.key(&letter("v").down)?;
    displays(&mut page, "wrote:", "wrote: twin")?;
    page.key(&letter("s").down)?;
    let twin = displays(&mut page, "stored:", r#"stored: "twin""#)?;
    page.close()?;
    let mut page = open(context, "?plugin=granted", HEIGHT)?;
    page.shows("granted ready")?;
    page.key(&letter("s").down)?;
    displays(&mut page, "stored:", r#"stored: {"kept":"value"}"#)?;
    page.close()?;
    Ok(twin)
}

fn offered_again(context: &mut Context<'_>) -> Result<String, String> {
    context.deployment.offer(&[])?;
    let mut page = open(context, "?plugin=granted", HEIGHT)?;
    page.shows("unknown plugin")?;
    page.close()?;
    context.deployment.offer(&[fixtures::GRANTED])?;
    let mut page = open(context, "?plugin=granted", HEIGHT)?;
    page.shows("granted ready")?;
    page.key(&letter("s").down)?;
    let back = displays(&mut page, "stored:", r#"stored: {"kept":"value"}"#)?;
    page.key(&letter("d").down)?;
    displays(&mut page, "removed:", "removed: removed")?;
    page.key(&letter("s").down)?;
    displays(&mut page, "stored:", "stored: absent")?;
    page.close()?;
    Ok(back)
}

const WITHOUT_INDEXED_DB: &str =
    "Object.defineProperty(window, \"indexedDB\", { value: undefined, configurable: true });";

fn without_indexed_db(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=granted");
    let mut page = Page::prepared(context.browser, &url, TALL, &[WITHOUT_INDEXED_DB])?;
    page.shows("granted ready")?;
    let mut refused = Vec::new();
    for (key, label) in [
        ("s", "stored:"),
        ("w", "wrote:"),
        ("l", "listed:"),
        ("p", "prefixed:"),
        ("d", "removed:"),
    ] {
        page.key(&letter(key).down)?;
        refused.push(displays(
            &mut page,
            label,
            &format!("{label} Error: tx.storage is refused: this target does not provide the storage capability: this browser offers no IndexedDB to keep values in"),
        )?);
    }
    page.key(&letter("u").down)?;
    refused.push(displays(
        &mut page,
        "unpaired:",
        "unpaired: Error: tx.storage.read is refused: the key contains an unpaired UTF-16 surrogate",
    )?);
    page.close()?;
    Ok(refused)
}

fn approved(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    context.deployment.grant(&origin)?;
    context.deployment.offer(&[fixtures::GRANTED])?;
    let outcome = granted(context, &origin).and_then(|mut notes| {
        notes.push(offered_again(context)?);
        notes.extend(without_indexed_db(context)?);
        Ok(notes)
    });
    context.deployment.offer(&[])?;
    outcome
}

fn launcher(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "", TALL)?;
    displays(&mut page, "launcher needs your approval", ANY_ADDRESS)?;
    page.click()?;
    page.key(&letter("y").down)?;
    let listed = page.shows("> launcher")?;
    if !listed.shows("demo") {
        return Err(format!(
            "the launcher does not list demo\n{}",
            listed.text.join("\n")
        ));
    }
    page.key(&letter("j").down)?;
    page.shows("> demo")?;
    page.key(&named("Enter", "Enter", 13, "enter").down)?;
    page.shows("describe a screen as a tree of nodes")?;
    page.key(&function(9).down)?;
    page.shows("> demo")?;
    page.close()?;
    Ok(vec![listed.flat()])
}

fn launched(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer_only(&[fixtures::SHOWCASE])?;
    let outcome = launcher(context);
    context.deployment.offer(&[])?;
    outcome
}

fn using(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=wordy", TALL)?;
    let asked = displays(
        &mut page,
        "wordy needs your approval",
        "uses words ^1.0.0 of marketplace provided",
    )?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("wordy ready")?;
    page.key(&letter("g").down)?;
    let greeted = displays(
        &mut page,
        "greeted:",
        "greeted: words answers wordy of marketplace provided",
    )?;
    page.key(&letter("p").down)?;
    let relayed = displays(
        &mut page,
        "relayed:",
        "relayed: phrases for wordy after words answers phrases of marketplace provided",
    )?;
    page.key(&letter("l").down)?;
    let listed = displays(
        &mut page,
        "listed:",
        "listed: wordy sees phrases words wordy",
    )?;
    page.key(&letter("s").down)?;
    let spun = displays(
        &mut page,
        "spun:",
        "spun: Error: the provider words failed: the plugin ran longer than the time bound of 1000 ms",
    )?;
    page.key(&letter("g").down)?;
    let again = displays(
        &mut page,
        "greeted:",
        "greeted: words answers wordy of marketplace provided",
    )?;
    page.close()?;
    Ok(vec![asked, greeted, relayed, listed, spun, again])
}

fn provided(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer(&[fixtures::PROVIDED])?;
    let outcome = using(context);
    context.deployment.offer(&[])?;
    outcome
}

fn ended(server: &Server, path: &str) -> Result<server::Stream, String> {
    let started = Instant::now();
    loop {
        let stream = server.stream(path);
        if stream.ended {
            return Ok(stream);
        }
        if started.elapsed() > Duration::from_secs(20) {
            return Err(format!(
                "the server never saw {path} closed: {} bytes sent",
                stream.sent
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn pieces(page: &mut Page<'_>, server: &Server) -> Result<String, String> {
    page.key(&letter("s").down)?;
    page.shows("opened: 200")?;
    if server.stream(server::SLOW).sent != 0 {
        return Err(String::from(
            "a piece was written before the headers resolved",
        ));
    }
    for (released, shown) in [
        "text: caf",
        "text: café one",
        "text: café one two",
        "finished: 18 characters",
    ]
    .into_iter()
    .enumerate()
    {
        server.release(server::SLOW);
        let screen = page.shows(shown)?;
        if screen.shows("\u{fffd}") {
            return Err(format!(
                "a character split between writes was decoded wrongly after piece {released}"
            ));
        }
    }
    Ok(String::from(
        "the stream resolved before any piece was written, and each of four pieces, the first two splitting é, was on screen before the next was written",
    ))
}

fn batched(page: &mut Page<'_>, server: &Server) -> Result<String, String> {
    page.key(&letter("p").down)?;
    let shown = displays(page, "bounded:", "descriptions saw 0 1 chunks")?;
    ended(server, server::BURST)?;
    Ok(format!(
        "a chunk that arrived while the plugin was busy with the one before waited for the next resume, so a description followed each: {shown}"
    ))
}

fn closing(page: &mut Page<'_>, server: &Server) -> Result<Vec<String>, String> {
    page.key(&letter("b").down)?;
    page.shows("left: ")?;
    let left = ended(server, server::FLOOD)?;
    page.key(&letter("t").down)?;
    page.shows("timed out: 0 bytes")?;
    let silent = ended(server, server::SILENT)?;
    Ok(vec![
        format!(
            "leaving the loop after one chunk closed an endless body after {} bytes",
            left.sent
        ),
        format!(
            "a sleep of 1000 ms closed a silent stream; the server saw its connection closed having sent {} bytes of body",
            silent.sent
        ),
    ])
}

const READS: &str = r#"(() => {
  const reset = () => {
    window.txReads = { asked: 0, answered: 0, early: 0, read: 0, chunks: 0, largest: 0, most: 0, taken: 0, takes: 0, failed: 0 };
  };
  reset();
  window.txResetReads = reset;
  let signalled = Promise.resolve();
  const signal = (path) => {
    signalled = signalled.then(() => fetch(path)).then((answer) => answer.arrayBuffer());
  };
  let withheld;
  const deliver = () => {
    const messages = withheld;
    withheld = undefined;
    for (const { worker, data } of messages) {
      worker.dispatchEvent(new MessageEvent("message", { data }));
    }
  };
  const read = ReadableStreamDefaultReader.prototype.read;
  ReadableStreamDefaultReader.prototype.read = function () {
    const reads = window.txReads;
    reads.asked += 1;
    if (reads.read - reads.taken >= BOUND || reads.chunks - reads.takes >= CHUNKS) {
      reads.early += 1;
    }
    const step = read.call(this);
    step.then(({ done, value }) => {
      reads.answered += 1;
      if (!done) {
        reads.read += value.length;
        reads.chunks += Math.ceil(value.length / PIECE);
        reads.largest = Math.max(reads.largest, value.length);
        reads.most = Math.max(reads.most, reads.read - reads.taken);
        if (withheld !== undefined) {
          signal("TEAR");
        }
        if (reads.read === reads.chunks) {
          signal("NUDGE");
        }
      }
    }, () => {
      reads.answered += 1;
      if (withheld !== undefined) {
        setTimeout(deliver);
      }
    });
    return step;
  };
  const Original = window.Worker;
  window.Worker = class extends Original {
    constructor(url, options) {
      super(url, options);
      this.addEventListener("message", (event) => {
        const { data } = event;
        if (withheld !== undefined) {
          event.stopImmediatePropagation();
          withheld.push({ worker: this, data });
          return;
        }
        if (typeof data?.request !== "string") {
          return;
        }
        const [, kind, json] = JSON.parse(data.request);
        if (kind === "taken") {
          window.txReads.taken += JSON.parse(json)[1];
          window.txReads.takes += 1;
        }
      });
    }
    postMessage(message, ...rest) {
      if (typeof message === "string" && message.includes('"key":"m"')) {
        withheld = [];
        signal("TEAR");
      }
      super.postMessage(message, ...rest);
      if (typeof message?.settle === "string" && message.settle.includes("tx.fetch failed")) {
        window.txReads.failed += 1;
      }
    }
  };
})();"#;

struct Reads {
    asked: u64,
    answered: u64,
    early: u64,
    read: u64,
    chunks: u64,
    largest: u64,
    most: u64,
    taken: u64,
    failed: u64,
}

impl Reads {
    fn of(value: &Value) -> Option<Self> {
        let count = |name: &str| value[name].as_u64();
        Some(Self {
            asked: count("asked")?,
            answered: count("answered")?,
            early: count("early")?,
            read: count("read")?,
            chunks: count("chunks")?,
            largest: count("largest")?,
            most: count("most")?,
            taken: count("taken")?,
            failed: count("failed")?,
        })
    }

    fn paused(&self) -> bool {
        let full =
            self.read >= tx_plugin::HELD_BOUND || self.chunks >= tx_plugin::HELD_CHUNKS as u64;
        full && self.asked == self.answered
    }

    fn within(&self) -> Result<(), String> {
        if self.early == 0 && self.most < tx_plugin::HELD_BOUND + self.largest {
            return Ok(());
        }
        Err(format!(
            "the page held {} bytes with reads of at most {} bytes, and asked for more {} times while at a bound",
            self.most, self.largest, self.early
        ))
    }
}

fn reads(page: &mut Page<'_>, what: &str, done: impl Fn(&Reads) -> bool) -> Result<Reads, String> {
    let started = Instant::now();
    loop {
        let value = page.evaluate("window.txReads")?;
        if let Some(reads) = Reads::of(&value).filter(&done) {
            return Ok(reads);
        }
        if started.elapsed() > Duration::from_secs(120) {
            return Err(format!(
                "timed out waiting for {what}: the reads were {value}"
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn paused(page: &mut Page<'_>, server: &Server, key: &'static str) -> Result<Reads, String> {
    server.reset();
    page.evaluate("window.txResetReads()")?;
    page.key(&letter(key).down)?;
    page.shows("holding: nothing taken")?;
    reads(
        page,
        "the page to stop asking the browser for more at a held bound",
        Reads::paused,
    )
}

fn outpaced(page: &mut Page<'_>, server: &Server) -> Result<String, String> {
    let held = paused(page, server, "i")?;
    held.within()?;
    let sent = server.stream(server::WHOLE).sent;
    page.key(&letter("v").down)?;
    let all = server::WHOLE_SIZE as u64;
    let end = reads(page, "the plugin to take the whole body", |reads| {
        reads.taken >= all
    })?;
    page.shows(&format!("whole: {all} bytes, all in place"))?;
    end.within()?;
    Ok(format!(
        "with nothing taken the page asked the browser for nothing more at {} bytes in {} chunks, the server having sent {sent}, and then the plugin read {} bytes, each in its place, with never more than {} held and no read larger than {}",
        held.read, held.chunks, end.taken, end.most, end.largest
    ))
}

fn trickled(page: &mut Page<'_>, server: &Server) -> Result<String, String> {
    let bound = tx_plugin::HELD_CHUNKS as u64;
    let all = server::TINY_SIZE as u64;
    paused(page, server, "o")?;
    let started = Instant::now();
    while server.stream(server::TINY).sent <= bound {
        if started.elapsed() > Duration::from_secs(20) {
            return Err(String::from("the server never sent a byte past the bound"));
        }
        thread::sleep(Duration::from_millis(25));
    }
    let held = reads(page, "the reads at the pause", |_| true)?;
    if held.asked != bound || held.chunks != bound {
        return Err(format!(
            "with nothing taken and another byte sent the page had asked for {} chunks and held {}, not {bound}",
            held.asked, held.chunks
        ));
    }
    page.key(&letter("v").down)?;
    let end = reads(page, "the page to read the whole body", |reads| {
        reads.chunks >= all
    })?;
    page.shows(&format!("whole: {all} bytes, all in place"))?;
    end.within()?;
    Ok(format!(
        "with nothing taken of a body sent one byte at a time the page asked the browser for nothing more at {} chunks, and then the plugin read {} bytes, each in its place, with never a chunk asked for at the bound",
        held.chunks, end.read
    ))
}

fn dropping(page: &mut Page<'_>, server: &Server) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    for (key, shown) in [
        (letter("c"), "gone: closed the stream"),
        (letter("l"), "gone: left the loop"),
        (letter("f"), "broken while holding"),
        (function(8), "streamer ready"),
    ] {
        let held = paused(page, server, "h")?;
        page.key(&key.down)?;
        page.shows(shown)?;
        ended(server, server::FLOOD)?;
        notes.push(format!(
            "paused at {} bytes, the stream's connection closed: {shown}",
            held.read
        ));
        if shown == "broken while holding" {
            page.key(&function(8).down)?;
            page.shows("streamer ready")?;
        }
    }
    Ok(notes)
}

fn dropped(page: &mut Page<'_>, server: &Server) -> Result<String, String> {
    let held = paused(page, server, "d")?;
    server.release(server::DROPPED);
    ended(server, server::DROPPED)?;
    page.key(&letter("n").down)?;
    let first = displays(page, "step 1:", "bytes")?;
    reads(page, "the plugin to be given the failure", |reads| {
        reads.failed > 0
    })?;
    page.key(&letter("n").down)?;
    let second = displays(page, "step 2:", "tx.fetch failed: the request to")?;
    page.key(&letter("n").down)?;
    page.shows("step 3: finished")?;
    Ok(format!(
        "a connection dropped with {} chunks held gave {first}, then with the rest discarded {second}",
        held.chunks
    ))
}

fn refusing(page: &mut Page<'_>, server: &Server) -> Result<Vec<String>, String> {
    page.key(&letter("u").down)?;
    let undeclared = displays(page, "undeclared:", "is not an origin the plugin declared")?;
    page.key(&letter("x").down)?;
    let blocked = displays(page, "blocked:", "tx.fetch failed: the request to")?;
    page.key(&letter("r").down)?;
    let bounced = displays(page, "bounced:", "tx.fetch on the web follows no redirect")?;
    page.key(&letter("g").down)?;
    let narrowed = displays(page, "narrowed:", "11 cases as wanted, plain and streamed")?;
    if server
        .requests()
        .iter()
        .any(|path| path.ends_with("/refused") || path == server::LEFT)
    {
        return Err(String::from(
            "a refused request was sent, or a redirect was followed",
        ));
    }
    server.reset();
    page.key(&letter("w").down)?;
    page.shows("opened: 200")?;
    page.key(&function(8).down)?;
    page.shows("streamer ready")?;
    let reloaded = ended(server, server::SILENT)?;
    Ok(vec![
        undeclared,
        blocked,
        bounced,
        narrowed,
        format!(
            "F8 while the loop waited on a silent server closed the connection, the server having sent {} bytes of body",
            reloaded.sent
        ),
    ])
}

fn followed(context: &mut Context<'_>) -> Result<String, String> {
    let server = context.server;
    let mut page = open(context, "?plugin=streamdemo", TALL)?;
    page.shows("streamdemo needs your approval")?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("describe a screen as a tree of nodes")?;
    for _ in 0..9 {
        page.key(&named("Tab", "Tab", 9, "tab").down)?;
    }
    page.shows("press s to stream")?;
    page.key(&letter("s").down)?;
    page.shows("streaming: HTTP 200")?;
    page.shows("café, über, 漢字 and 🎉")?;
    page.key(&letter("c").down)?;
    page.shows("closed: close() dropped the connection")?;
    let demo = ended(server, server::DEMO)?;
    page.close()?;
    if demo.sent >= crate::source::total() {
        return Err(format!(
            "the demonstration's source sent all {} bytes before c closed it",
            demo.sent
        ));
    }
    Ok(format!(
        "the demonstration showed its split characters whole, and c closed its source after {} of {} bytes",
        demo.sent,
        crate::source::total()
    ))
}

fn torn(page: &mut Page<'_>, server: &Server) -> Result<String, String> {
    server.reset();
    page.evaluate("window.txResetReads()")?;
    page.key(&letter("e").down)?;
    page.shows("holding: nothing taken")?;
    page.key(&letter("m").down)?;
    let shown = displays(page, "torn:", "tx.fetch failed: the request to")?;
    let end = reads(page, "the chunk before the failure", |reads| reads.read > 0)?;
    if end.taken > 0 {
        return Err(format!(
            "the step took {} bytes the failure had overtaken",
            end.taken
        ));
    }
    Ok(format!(
        "a failure found while {} bytes waited behind a busy plugin rejected its step: {shown}",
        end.read
    ))
}

fn streaming(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let server = context.server;
    server.reset();
    let url = server.address("?plugin=streamer");
    let recorder = READS
        .replace("BOUND", &tx_plugin::HELD_BOUND.to_string())
        .replace("CHUNKS", &tx_plugin::HELD_CHUNKS.to_string())
        .replace("PIECE", &tx_plugin::CHUNK_BOUND.to_string())
        .replace("TEAR", server::TEAR)
        .replace("NUDGE", server::NUDGE);
    let mut page = Page::prepared(context.browser, &url, TALL, &[&recorder])?;
    page.shows("streamer needs your approval")?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("streamer ready")?;
    let mut notes = vec![pieces(&mut page, server)?, batched(&mut page, server)?];
    notes.extend(closing(&mut page, server)?);
    notes.push(outpaced(&mut page, server)?);
    notes.push(trickled(&mut page, server)?);
    notes.extend(dropping(&mut page, server)?);
    notes.push(dropped(&mut page, server)?);
    notes.push(torn(&mut page, server)?);
    notes.extend(refusing(&mut page, server)?);
    page.close()?;
    let mut page = open(context, "?plugin=unstreamed", HEIGHT)?;
    page.shows("unstreamed ready")?;
    page.click()?;
    page.key(&letter("s").down)?;
    notes.push(displays(
        &mut page,
        "refused:",
        "has not declared the fetch capability",
    )?);
    page.close()?;
    notes.push(followed(context)?);
    Ok(notes)
}

fn reaching(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=anywhere", TALL)?;
    let asked = displays(
        &mut page,
        "anywhere needs your approval",
        "fetch: send HTTP requests to any address, including ones on your own machine and network",
    )?;
    page.evaluate("document.cookie = \"tx-session=1; path=/\"")?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("anywhere ready")?;
    page.key(&letter("f").down)?;
    let fetched = displays(
        &mut page,
        "fetched:",
        "fetched: 200 cookie absent referer absent",
    )?;
    page.key(&letter("s").down)?;
    let streamed = displays(
        &mut page,
        "streamed:",
        "streamed: 200 cookie absent referer absent",
    )?;
    page.key(&letter("r").down)?;
    let bounced = displays(
        &mut page,
        "bounced:",
        "tx.fetch on the web follows no redirect",
    )?;
    page.key(&letter("x").down)?;
    let blocked = displays(&mut page, "blocked:", "tx.fetch failed: the request to")?;
    page.key(&letter("t").down)?;
    let schemed = displays(
        &mut page,
        "schemed:",
        "is not an absolute http or https URL without credentials",
    )?;
    page.key(&letter("c").down)?;
    let credentialed = displays(
        &mut page,
        "credentialed:",
        "is not an absolute http or https URL without credentials",
    )?;
    page.close()?;
    Ok(vec![
        asked,
        fetched,
        streamed,
        bounced,
        blocked,
        schemed,
        credentialed,
    ])
}

fn answered(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut page = open(context, "?plugin=responding", TALL)?;
    let asked = displays(
        &mut page,
        "responding needs your approval",
        "response: fetch responses up to 5 MiB",
    )?;
    page.click()?;
    page.key(&letter("y").down)?;
    page.shows("responding ready")?;
    page.key(&letter("f").down)?;
    let fetched = displays(
        &mut page,
        "fetched:",
        &format!("fetched: 200 {}", crate::server::LARGE_SIZE),
    )?;
    page.key(&letter("g").down)?;
    let refused = displays(&mut page, "refused:", "is larger than 5242880 bytes")?;
    page.close()?;
    Ok(vec![asked, fetched, refused])
}

fn responding(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    context.deployment.responding(&origin)?;
    context.deployment.offer(&[fixtures::RESPONDING])?;
    let outcome = answered(context);
    context.deployment.offer(&[])?;
    outcome
}

fn anywhere(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    let other = format!("http://localhost:{}", context.server.port);
    context.deployment.anywhere(&origin, &other)?;
    context.deployment.offer(&[fixtures::ANYWHERE])?;
    let outcome = reaching(context);
    context.deployment.offer(&[])?;
    outcome
}

fn submitted(page: &mut Page<'_>, url: &str, marker: &str, wanted: &str) -> Result<String, String> {
    page.put(url)?;
    page.key(&chord("v", "KeyV", 86, 2))?;
    page.key(&named("Enter", "Enter", 13, "enter").down)?;
    displays(page, marker, wanted)
}

const ANY_ADDRESS: &str =
    "fetch: send HTTP requests to any address, including ones on your own machine and network";

const READY: &str = "type or paste an address and press Enter to request it";

fn approved_once(page: &mut Page<'_>) -> Result<String, String> {
    let started = Instant::now();
    loop {
        if let Some(screen) = page.screen()? {
            if screen.shows(READY) {
                return Ok(String::from(
                    "request was approved with the showcase marketplace, whose approval showed it reaching any address",
                ));
            }
            if screen.shows("needs your approval") {
                let asked = displays(page, "needs your approval", ANY_ADDRESS)?;
                page.click()?;
                page.key(&letter("y").down)?;
                return Ok(asked);
            }
        }
        if started.elapsed() > Duration::from_secs(20) {
            return Err(String::from(
                "request showed neither its approval nor its screen",
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn requesting(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let port = context.server.port;
    let mut page = open(context, "?plugin=request", TALL)?;
    let asked = approved_once(&mut page)?;
    page.shows(READY)?;
    let echo = format!("http://127.0.0.1:{port}{}", server::ECHO);
    let fetched = submitted(
        &mut page,
        &echo,
        "HTTP 200",
        &format!("HTTP 200 from {echo}"),
    )?;
    let elsewhere = format!("http://localhost:{port}{}", server::ECHO);
    let blocked = submitted(
        &mut page,
        &elsewhere,
        "tx.fetch failed",
        &format!("tx.fetch failed: the request to {elsewhere} failed"),
    )?;
    let schemed = submitted(
        &mut page,
        "ftp://example.com/",
        "tx.fetch is refused",
        "tx.fetch is refused: \"ftp://example.com/\" is not an absolute http or https URL without credentials",
    )?;
    page.close()?;
    Ok(vec![asked, fetched, blocked, schemed])
}

fn addressed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.offer_only(&[fixtures::SHOWCASE])?;
    let outcome = requesting(context);
    context.deployment.offer(&[])?;
    outcome
}

fn streamed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    let other = format!("http://localhost:{}", context.server.port);
    context.deployment.stream(&origin, &other)?;
    context
        .deployment
        .offer(&[fixtures::STREAMED, fixtures::DEMO_STREAM])?;
    let outcome = streaming(context);
    context.deployment.offer(&[])?;
    outcome
}

const SCREENLESS: &str = "clock has no screen or command: it declares only a browser module";

fn unentered(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let server = context.server;
    let mut page = open(context, "?plugin=opener", TALL)?;
    let asked = displays(
        &mut page,
        "opener needs your approval",
        "uses clock ^1.0.0 of marketplace paged",
    )?;
    page.click()?;
    page.key(&letter("y").down)?;
    let listed = displays(&mut page, "listed:", "listed: clock false, opener true")?;
    page.key(&letter("c").down)?;
    let called = displays(
        &mut page,
        "called:",
        "called: Error: tx.use is refused: clock declares no entry, so it offers no functions here",
    )?;
    page.key(&letter("o").down)?;
    let opened = displays(&mut page, "clock failed", SCREENLESS)?;
    page.close()?;
    let mut page = open(context, "?plugin=clock", HEIGHT)?;
    let named = displays(&mut page, "clock failed", SCREENLESS)?;
    page.close()?;
    let marketplace = format!("{}marketplaces/{}/", server::PREFIX, fixtures::PAGED);
    let manifest = format!("{marketplace}.tx/config.json");
    let entry = format!("{marketplace}opener.ts");
    if !requested(server, &entry) {
        return Err(format!("the page never requested {entry}"));
    }
    let loaded: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|request| request.starts_with(&marketplace) || request.ends_with("clock.ts"))
        .filter(|request| *request != manifest && *request != entry)
        .collect();
    if !loaded.is_empty() {
        return Err(format!("the page requested {loaded:?}"));
    }
    Ok(vec![asked, listed, called, opened, named])
}

fn paged(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.page()?;
    context.deployment.offer(&[fixtures::PAGED])?;
    let outcome = unentered(context);
    context.deployment.offer(&[])?;
    outcome
}

#[cfg(test)]
mod tests {
    use super::{Sight, TURN, TURNED_EVERY, onward, watched_enough};

    const BETWEEN_SAMPLES: u128 = 23;
    const SAMPLES: u128 = 109;
    const ONWARD: u128 = 1;
    const BACKWARD: u128 = 3;

    fn sight(glyph: char, seen: u128, drawn_after: Option<u128>) -> Sight {
        Sight {
            glyph,
            seen,
            drawn_after,
            frame: 0,
        }
    }

    fn sights(timeline: &[(char, u128)]) -> Vec<Sight> {
        timeline
            .iter()
            .enumerate()
            .map(|(index, (glyph, seen))| {
                sight(*glyph, *seen, (index > 0).then(|| seen - BETWEEN_SAMPLES))
            })
            .collect()
    }

    fn steadily() -> impl Iterator<Item = u128> {
        (0..SAMPLES).map(|sample| sample * BETWEEN_SAMPLES)
    }

    fn sampled(turn: u128, every: u128, samples: impl IntoIterator<Item = u128>) -> Vec<Sight> {
        let mut seen: Vec<Sight> = Vec::new();
        let mut before = None;
        for at in samples {
            let shown = usize::try_from(at / every * turn % 4).expect("a glyph's place");
            if seen.last().map(|sight| sight.glyph) != Some(TURN[shown]) {
                seen.push(sight(TURN[shown], at, before));
            }
            before = Some(at);
        }
        seen
    }

    #[test]
    fn a_first_glyph_drawn_long_before_it_was_seen_turns_onward() {
        for timeline in [
            [('◓', 25), ('◐', 48), ('◓', 73), ('◑', 220), ('◒', 321)],
            [('◒', 3), ('◑', 39), ('◒', 177), ('◐', 278), ('◓', 420)],
            [('◑', 2), ('◓', 25), ('◑', 96), ('◒', 200), ('◐', 302)],
            [('◐', 3), ('◒', 40), ('◐', 111), ('◓', 204), ('◑', 332)],
        ] {
            assert!(onward(&sights(&timeline)), "{timeline:?}");
        }
    }

    #[test]
    fn a_glyph_chosen_before_the_last_sample_without_it_turns_onward() {
        assert!(onward(&[
            sight('◒', 107, None),
            sight('◐', 136, Some(130)),
            sight('◒', 378, Some(355)),
        ]));
        assert!(onward(&[
            sight('◒', 107, None),
            sight('◐', 480, Some(470)),
            sight('◒', 490, Some(480)),
        ]));
    }

    #[test]
    fn a_spinner_that_turns_onward_passes_however_long_the_stalls() {
        assert!(onward(&sampled(ONWARD, TURNED_EVERY, steadily())));
        for stall in [250, 375, 380, 499, 875, 1375] {
            assert!(
                onward(&sampled(
                    ONWARD,
                    TURNED_EVERY,
                    (0..12).map(|index| index * stall)
                )),
                "{stall}"
            );
        }
    }

    #[test]
    fn a_spinner_that_turns_backward_is_refused() {
        assert!(!onward(&sampled(BACKWARD, TURNED_EVERY, steadily())));
    }

    #[test]
    fn a_spinner_that_turns_backward_is_refused_across_three_stalls() {
        let stalls = [400..650, 1000..1250, 1600..1850];
        let samples = steadily().filter(|at| !stalls.iter().any(|stall| stall.contains(at)));
        assert!(!onward(&sampled(BACKWARD, TURNED_EVERY, samples)));
    }

    #[test]
    fn a_spinner_that_turns_backward_at_half_the_pace_is_refused() {
        assert!(!onward(&sampled(BACKWARD, 2 * TURNED_EVERY, steadily())));
    }

    #[test]
    fn a_first_probe_that_stalls_takes_nothing_from_the_time_watched() {
        let stalled = |watched| {
            steadily()
                .map(|at| at + 2000)
                .take_while(move |at| *at < watched)
        };
        let backward = |watched| sampled(BACKWARD, TURNED_EVERY, stalled(watched));
        for now in [2500, 4499] {
            assert!(!watched_enough(&backward(now), now), "{now}");
        }
        assert!(watched_enough(&backward(4500), 4500));
        assert!(!onward(&backward(4500)));
    }

    #[test]
    fn watching_ends_when_a_glyph_never_appears() {
        for (seen, ends) in [(vec![], 3000), (vec![sight('◐', 2000, None)], 5000)] {
            assert!(!watched_enough(&seen, ends - 1), "{ends}");
            assert!(watched_enough(&seen, ends), "{ends}");
        }
    }

    #[test]
    fn the_steps_seen_need_more_than_the_time_of_all_but_one() {
        let twelve_steps = |last| {
            [
                sight('◐', 0, None),
                sight('◓', 123, Some(100)),
                sight('◐', 200, Some(177)),
                sight('◒', 300, Some(277)),
                sight('◑', 400, Some(377)),
                sight('◓', last, Some(last - BETWEEN_SAMPLES)),
            ]
        };
        assert!(onward(&twelve_steps(976)));
        assert!(!onward(&twelve_steps(975)));
    }

    #[test]
    fn too_few_glyphs_to_time_are_not_refused() {
        let timeline = [('◐', 0), ('◒', 125)];
        for count in 0..=timeline.len() {
            assert!(onward(&sights(&timeline[..count])), "{count}");
        }
    }
}
