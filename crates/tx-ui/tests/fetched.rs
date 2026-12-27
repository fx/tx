use std::{
    fs,
    io::Cursor,
    rc::Rc,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use image::{ImageFormat, Rgba, RgbaImage};
use tempfile::TempDir;
use tx_loopback::{Answer, Loopback, Pace};
use tx_plugin::{Desktop, Identity, Limits, Origins, Pictures, Plugin, Routed, block_on};
use tx_ui::{
    Arrival, CELL, Convert, Fingerprint, Launch, Loader, Modifiers, Picture, Request, Session,
    Shown, Source, Steady, press, requested,
};

const PATIENCE: Duration = Duration::from_secs(20);
const SCALE: f32 = 1.0;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(width, height, Rgba([10, 120, 200, 255]))
        .write_to(&mut bytes, ImageFormat::Png)
        .expect("the picture encodes");
    bytes.into_inner()
}

fn plugin(nodes: &str) -> String {
    format!(
        r#"let showing = true;
let views = 0;
let panelled = false;
tx.mount({{
  view: () => {{
    views += 1;
    const shown = showing ? {nodes} : [];
    const panel = panelled ? [{{ type: "col", variable: "cursor", children: [] }}] : [];
    const screen = {{ type: "col", children: [...shown, {{ type: "text", text: `views ${{views}}` }}] }};
    return {{ type: "layer", children: [screen, ...panel] }} as unknown as Node;
  }},
  key: (key: Key) => {{
    if (key.key === "h") {{
      showing = false;
    }}
    if (key.key === "s") {{
      showing = true;
    }}
    if (key.key === "p") {{
      panelled = !panelled;
    }}
  }},
}});
"#
    )
}

fn image(src: &str, members: &str) -> String {
    format!(r#"{{ type: "image", src: "{src}"{members} }}"#)
}

fn listed(origins: &[&str]) -> Origins {
    Origins::Listed(origins.iter().map(|origin| (*origin).to_owned()).collect())
}

#[derive(Default)]
struct Wakes {
    count: Mutex<u64>,
    signal: Condvar,
}

struct Screen {
    _market: TempDir,
    session: Session<Desktop>,
    loader: Loader<Picture>,
    wakes: Arc<Wakes>,
    seen: u64,
    pictures: Box<dyn Fn() -> Result<Pictures, String>>,
    convert: Convert<Picture>,
}

impl Screen {
    fn new(loopback: &Loopback, nodes: &str, images: Origins) -> Self {
        let certificate = loopback.certificate().to_vec();
        Self::with(
            nodes,
            images,
            Box::new(move || Pictures::trusting(&certificate)),
            Some,
        )
    }

    fn with(
        nodes: &str,
        images: Origins,
        pictures: Box<dyn Fn() -> Result<Pictures, String>>,
        convert: Convert<Picture>,
    ) -> Self {
        let market = tempfile::tempdir().expect("a temporary directory");
        fs::write(market.path().join("index.ts"), plugin(nodes)).expect("the entry is written");
        let mut plugin = Plugin {
            marketplace: market.path().to_path_buf(),
            entry: Some(String::from("index.ts")),
            ..Plugin::default()
        };
        plugin.grant.images = images;
        let launch = Launch {
            plugin,
            name: String::from("pictures"),
            args: Vec::new(),
        };
        let session = block_on(Session::open(
            Desktop::new("3.0.0-test", Limits::default()),
            launch,
            Rc::new(Steady::started()),
            tx_ui::Size {
                columns: 300,
                rows: 130,
            },
        ));
        assert_eq!(session.failure(), None);
        let wakes = Arc::new(Wakes::default());
        let loader = Self::loader(&session, &wakes, pictures.as_ref(), convert);
        let mut screen = Self {
            _market: market,
            session,
            loader,
            wakes,
            seen: 0,
            pictures,
            convert,
        };
        screen.show();
        screen
    }

    fn loader(
        session: &Session<Desktop>,
        wakes: &Arc<Wakes>,
        pictures: &dyn Fn() -> Result<Pictures, String>,
        convert: Convert<Picture>,
    ) -> Loader<Picture> {
        let woken = Arc::clone(wakes);
        Loader::new(
            pictures(),
            session.launch().plugin.grant.images.clone(),
            Arc::new(move || {
                let mut count = woken.count.lock().expect("the wakes");
                *count += 1;
                woken.signal.notify_all();
            }),
            convert,
        )
    }

    fn requests(&self) -> Vec<Request> {
        self.session
            .frame()
            .images()
            .iter()
            .map(|placement| requested(placement, CELL.width(), CELL.height(), SCALE))
            .collect()
    }

    fn sources(&self) -> Vec<Source> {
        self.session
            .frame()
            .images()
            .iter()
            .map(|placement| placement.source.clone())
            .collect()
    }

    fn show(&mut self) {
        let requests = self.requests();
        self.loader.want(&requests);
    }

    fn woken(&mut self) {
        let mut count = self.wakes.count.lock().expect("the wakes");
        let deadline = Instant::now() + PATIENCE;
        while *count == self.seen {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the loader wakes the screen");
            count = self
                .wakes
                .signal
                .wait_timeout(count, left)
                .expect("the wakes")
                .0;
        }
        self.seen = *count;
    }

    fn step(&mut self) {
        self.woken();
        if self.loader.poll() {
            let run = self.session.run();
            for (url, size) in self.loader.arrivals() {
                let arrival = Arrival {
                    run,
                    source: Fingerprint::of(&Source::Remote(url)),
                    size,
                };
                block_on(self.session.image_arrived(&arrival));
            }
        }
        self.show();
    }

    fn settle(&mut self) {
        self.show();
        while self.loader.remote().busy() {
            self.step();
        }
    }

    fn states(&self) -> Vec<&'static str> {
        self.requests()
            .iter()
            .map(
                |request| match (&request.source, self.loader.state(request)) {
                    (Source::Remote(_), Shown::Drawn(_)) => "drawn",
                    (Source::Remote(_), Shown::Placeholder) => "placeholder",
                    (Source::Remote(_), Shown::Loading) => "loading",
                    (Source::Refused(_), _) => "refused",
                    (Source::Asset(_) | Source::Svg(_), _) => "local",
                },
            )
            .collect()
    }

    fn press(&mut self, key: &str) {
        let pressed = press(key, None, Modifiers::default()).expect("a key");
        block_on(self.session.press(&pressed));
        self.show();
    }

    fn reload(&mut self, images: Option<Origins>) {
        let mut launch = self.session.launch().clone();
        if let Some(images) = images {
            launch.plugin.grant.images = images;
        }
        self.loader.reset();
        block_on(self.session.reload(launch));
        self.loader = Self::loader(
            &self.session,
            &self.wakes,
            self.pictures.as_ref(),
            self.convert,
        );
        self.show();
    }
}

fn started() -> Loopback {
    Loopback::start().expect("the loopback server starts")
}

#[test]
fn a_picture_is_fetched_once_with_nothing_but_get_and_sized_by_its_arrival() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::body(png(84, 60)));
    let url = loopback.url(0, "/avatar.png");
    let nodes = format!("[{}]", image(&url, ", width: 20"));
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    assert_eq!(screen.sources(), [Source::Remote(url.clone())]);
    screen.settle();
    assert_eq!(screen.states(), ["drawn"]);
    let placement = &screen.session.frame().images()[0];
    assert_eq!((placement.area.width, placement.area.height), (20, 6));
    assert!(placement.sized);
    for key in ["a", "b", "s", "c"] {
        screen.press(key);
        screen.settle();
    }
    assert_eq!(screen.states(), ["drawn"]);
    assert_eq!(loopback.count("/avatar.png"), 1);
    let received = loopback.received();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].method, "GET");
    let mut names: Vec<String> = received[0]
        .headers
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    names.sort();
    assert_eq!(names, ["accept", "host"]);
    for absent in ["cookie", "authorization", "referer", "origin"] {
        assert_eq!(received[0].header(absent), None, "{absent}");
    }
}

#[test]
fn covering_pictures_changes_nothing_about_their_requests_their_pixels_or_their_share() {
    let loopback = started();
    let big = png(2048, 2048);
    let mut nodes = Vec::new();
    for n in 1..=9 {
        let path = format!("/big{n}.png");
        loopback.answer(&path, Answer::body(big.clone()));
        nodes.push(image(&loopback.url(0, &path), ", width: 250, height: 105"));
    }
    let nodes = format!(r#"[{{ type: "layer", children: [{}] }}]"#, nodes.join(", "));
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    let hidden = |screen: &Screen| {
        screen
            .session
            .frame()
            .images()
            .iter()
            .map(|placement| placement.shown.is_empty())
            .collect::<Vec<_>>()
    };
    screen.press("p");
    assert_eq!(hidden(&screen), [true; 9]);
    screen.settle();
    let drawn = [["drawn"; 8].as_slice(), &["placeholder"]].concat();
    assert_eq!(screen.states(), drawn);
    for covered in [false, true, false] {
        screen.press("p");
        assert_eq!(hidden(&screen), [covered; 9]);
        assert!(!screen.loader.remote().busy());
        assert_eq!(screen.states(), drawn);
    }
    assert_eq!(loopback.received().len(), 9);
}

#[test]
fn an_address_the_grant_does_not_allow_is_the_placeholder_and_is_never_requested() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::body(png(8, 8)));
    let approved = loopback.url(0, "/avatar.png");
    let other = loopback.url(1, "/avatar.png");
    let plain = approved.replacen("https://", "http://", 1);
    let credentialed = approved.replacen("https://", "https://someone:secret@", 1);
    let sized = ", width: 4, height: 2";
    let nodes = format!(
        "[{}, {}, {}, {}]",
        image(&approved, sized),
        image(&other, sized),
        image(&plain, sized),
        image(&credentialed, sized)
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    assert_eq!(
        screen.sources(),
        [
            Source::Remote(approved.clone()),
            Source::Refused(other.clone()),
            Source::Asset(plain.clone()),
            Source::Refused(credentialed.clone()),
        ]
    );
    screen.settle();
    assert_eq!(screen.states(), ["drawn", "refused", "local", "refused"]);
    assert_eq!(
        screen.session.frame().placements()[1]
            .split(' ')
            .take(2)
            .collect::<Vec<_>>(),
        ["refused", other.as_str()]
    );
    assert_eq!(loopback.received().len(), 1);
    assert_eq!(loopback.received()[0].origin, 0);

    let mut undeclared = Screen::new(&loopback, &nodes, Origins::default());
    undeclared.settle();
    assert_eq!(
        undeclared.states(),
        ["refused", "refused", "local", "refused"]
    );
    assert_eq!(loopback.received().len(), 1);
    undeclared.reload(Some(listed(&[loopback.origin(0), loopback.origin(1)])));
    undeclared.settle();
    assert_eq!(undeclared.states(), ["drawn", "drawn", "local", "refused"]);
    assert_eq!(loopback.received().len(), 3);
}

#[test]
fn every_failure_is_the_placeholder_beside_a_picture_that_draws() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::body(png(84, 60)));
    loopback.answer("/huge.png", Answer::body(vec![0; 8 * 1024 * 1024 + 1]));
    loopback.answer(
        "/hidden.png",
        Answer::body(vec![0; 8 * 1024 * 1024 + 1]).undeclared(),
    );
    loopback.answer("/broad.png", Answer::body(png(10_000, 1)));
    loopback.answer(
        "/page.png",
        Answer::body(b"<!doctype html><title>a page</title>".to_vec())
            .header("content-type", "image/png"),
    );
    loopback.answer(
        "/drawing.svg",
        Answer::body(br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#.to_vec())
            .header("content-type", "image/svg+xml"),
    );
    loopback.answer("/gone.png", Answer::status(404));
    loopback.answer("/moved.png", Answer::redirect("/avatar.png"));
    loopback.answer(
        "/away.png",
        Answer::redirect(&loopback.url(1, "/avatar.png")),
    );
    let paths = [
        "/avatar.png",
        "/huge.png",
        "/hidden.png",
        "/broad.png",
        "/page.png",
        "/drawing.svg",
        "/gone.png",
        "/moved.png",
        "/away.png",
    ];
    let nodes: Vec<String> = paths
        .iter()
        .map(|path| image(&loopback.url(0, path), ", width: 4, height: 2"))
        .collect();
    let mut screen = Screen::new(
        &loopback,
        &format!("[{}]", nodes.join(", ")),
        listed(&[loopback.origin(0)]),
    );
    screen.settle();
    assert_eq!(
        screen.states(),
        [
            "drawn",
            "placeholder",
            "placeholder",
            "placeholder",
            "placeholder",
            "placeholder",
            "placeholder",
            "drawn",
            "placeholder"
        ]
    );
    assert_eq!(loopback.count("/avatar.png"), 2);
    assert!(
        loopback
            .received()
            .iter()
            .all(|received| received.origin == 0)
    );
    screen.press("a");
    screen.settle();
    assert_eq!(loopback.count("/gone.png"), 1);
}

#[test]
fn six_requests_are_in_flight_across_two_origins_and_the_seventh_starts_once_one_is_decoded() {
    let loopback = started();
    let mut nodes = Vec::new();
    for n in 1..=7 {
        let path = format!("/{n}.png");
        loopback.answer(&path, Answer::body(png(4, 4)).paced(Pace::Held));
        nodes.push(image(&loopback.url(n % 2, &path), ", width: 4, height: 2"));
    }
    let mut screen = Screen::new(
        &loopback,
        &format!("[{}]", nodes.join(", ")),
        listed(&[loopback.origin(0), loopback.origin(1)]),
    );
    assert!(loopback.until(PATIENCE, |server| server.received().len() == 6));
    let mut paths = loopback.paths();
    paths.sort();
    assert_eq!(
        paths,
        ["/1.png", "/2.png", "/3.png", "/4.png", "/5.png", "/6.png"]
    );
    assert_eq!(screen.loader.transfers(), 6);
    loopback.release("/2.png");
    screen.step();
    while screen.loader.transfers() < 6 {
        screen.step();
    }
    assert!(loopback.until(PATIENCE, |server| server.count("/7.png") == 1));
    let origins: Vec<usize> = loopback
        .received()
        .iter()
        .map(|received| received.origin)
        .collect();
    assert!(origins.contains(&0) && origins.contains(&1));
    for n in 1..=7 {
        loopback.release(&format!("/{n}.png"));
    }
    screen.settle();
    assert_eq!(screen.states(), ["drawn"; 7]);
}

#[test]
fn a_request_is_closed_when_its_image_leaves_and_when_the_plugin_is_reloaded() {
    let loopback = started();
    loopback.answer(
        "/slow.png",
        Answer::body(vec![7; 1024 * 1024]).paced(Pace::Slow),
    );
    let nodes = format!(
        "[{}]",
        image(&loopback.url(0, "/slow.png"), ", width: 4, height: 2")
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    assert!(loopback.until(PATIENCE, |server| server.count("/slow.png") == 1));
    screen.press("h");
    assert_eq!(screen.loader.transfers(), 0);
    assert!(loopback.until(PATIENCE, |server| server.closed("/slow.png") == 1));
    screen.press("s");
    assert!(loopback.until(PATIENCE, |server| server.count("/slow.png") == 2));
    screen.reload(None);
    assert!(loopback.until(PATIENCE, |server| server.closed("/slow.png") == 2));
    assert!(loopback.until(PATIENCE, |server| server.count("/slow.png") == 3));
    assert_eq!(loopback.finished("/slow.png"), 0);
}

#[test]
fn a_cancelled_transfer_s_completion_is_not_taken_for_its_replacement_s() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::status(404));
    let nodes = format!(
        "[{}]",
        image(&loopback.url(0, "/avatar.png"), ", width: 4, height: 2")
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    screen.woken();
    screen.press("h");
    loopback.answer("/avatar.png", Answer::body(png(8, 8)).paced(Pace::Held));
    screen.press("s");
    assert!(loopback.until(PATIENCE, |server| server.count("/avatar.png") == 2));
    assert!(!screen.loader.poll());
    assert_eq!(screen.loader.transfers(), 1);
    assert_eq!(screen.states(), ["loading"]);
    loopback.release("/avatar.png");
    screen.settle();
    assert_eq!(screen.states(), ["drawn"]);
    assert_eq!(loopback.closed("/avatar.png"), 0);
}

#[test]
fn the_drawing_budget_draws_the_first_eight_of_twelve_stacked_pictures() {
    let loopback = started();
    let picture = png(2048, 2048);
    let mut layered = Vec::new();
    for n in 1..=12 {
        let path = format!("/{n}.png");
        loopback.answer(&path, Answer::body(picture.clone()));
        layered.push(image(&loopback.url(0, &path), ", width: 250, height: 110"));
    }
    let nodes = format!(
        r#"[{{ type: "layer", children: [{}] }}]"#,
        layered.join(", ")
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    screen.settle();
    let expected = [["drawn"; 8].as_slice(), ["placeholder"; 4].as_slice()].concat();
    assert_eq!(screen.states(), expected);
    assert_eq!(screen.loader.remote().drawn(), tx_ui::DRAWN_BOUND);
    assert_eq!(loopback.received().len(), 12);
}

#[test]
fn a_picture_that_leaves_and_returns_is_drawn_from_the_kept_bytes_until_a_reload() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::body(png(84, 60)));
    let nodes = format!(
        "[{}]",
        image(&loopback.url(0, "/avatar.png"), ", width: 20, height: 6")
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    screen.settle();
    screen.press("h");
    screen.settle();
    assert_eq!(screen.loader.remote().drawn(), 0);
    screen.press("s");
    screen.settle();
    assert_eq!(screen.states(), ["drawn"]);
    assert_eq!(loopback.count("/avatar.png"), 1);
    screen.reload(None);
    screen.settle();
    assert_eq!(screen.states(), ["drawn"]);
    assert_eq!(loopback.count("/avatar.png"), 2);
}

#[test]
fn a_server_without_cross_origin_permission_is_drawn_on_the_desktop() {
    let loopback = started();
    loopback.answer("/private.png", Answer::body(png(4, 4)).private());
    let nodes = format!(
        "[{}]",
        image(&loopback.url(0, "/private.png"), ", width: 4, height: 2")
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    screen.settle();
    assert_eq!(screen.states(), ["drawn"]);
}

#[test]
fn a_picture_received_before_a_reload_is_not_shown_after_it() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::body(png(8, 8)));
    let nodes = format!(
        "[{}]",
        image(&loopback.url(0, "/avatar.png"), ", width: 4, height: 2")
    );
    let mut screen = Screen::new(&loopback, &nodes, listed(&[loopback.origin(0)]));
    screen.woken();
    screen.loader.reset();
    assert!(!screen.loader.poll());
    assert_eq!(screen.loader.arrivals(), []);
    assert_eq!(screen.states(), ["loading"]);
    screen.settle();
    assert_eq!(screen.states(), ["drawn"]);
    assert_eq!(loopback.count("/avatar.png"), 2);
}

#[test]
fn a_picture_the_shell_cannot_draw_shows_the_placeholder() {
    let loopback = started();
    loopback.answer("/avatar.png", Answer::body(png(8, 8)));
    let nodes = format!(
        "[{}]",
        image(&loopback.url(0, "/avatar.png"), ", width: 4, height: 2")
    );
    let certificate = loopback.certificate().to_vec();
    let mut screen = Screen::with(
        &nodes,
        listed(&[loopback.origin(0)]),
        Box::new(move || Pictures::trusting(&certificate)),
        |_| None,
    );
    screen.settle();
    assert_eq!(screen.states(), ["placeholder"]);
    assert_eq!(screen.loader.remote().drawn(), 0);
}

#[test]
fn a_loader_without_a_client_shows_the_placeholder() {
    let nodes = format!(
        "[{}]",
        image("https://img.example.com/cat.png", ", width: 4, height: 2")
    );
    let mut screen = Screen::with(
        &nodes,
        listed(&["https://img.example.com"]),
        Box::new(|| Err(String::from("no client"))),
        Some,
    );
    screen.settle();
    assert_eq!(screen.states(), ["placeholder"]);
    assert_eq!(screen.loader.transfers(), 0);
}

fn provided(src: &str, screen: Origins, lent: Origins) -> Vec<Source> {
    let market = tempfile::tempdir().expect("a temporary directory");
    let user = r#"const pictures = tx.use<{ readonly picture: () => Promise<Node> }>("pictures");
let shown: Node = { type: "text", text: "waiting" };
pictures.picture().then((node) => {
  shown = node;
});
tx.mount({ view: (): Node => ({ type: "col", children: [shown] }) });
"#;
    fs::write(market.path().join("index.ts"), user).expect("the user");
    let served = format!(
        r#"tx.provide({{
  picture: (): unknown => ({{ type: "image", src: "{src}", width: 4, height: 2 }}),
}});
"#
    );
    fs::write(market.path().join("pictures.ts"), served).expect("the provider");
    let named = |name: &str, entry: &str| Plugin {
        identity: Identity {
            marketplace: String::from("pictures"),
            plugin: name.to_owned(),
        },
        marketplace: market.path().to_path_buf(),
        entry: Some(entry.to_owned()),
        ..Plugin::default()
    };
    let mut plugin = named("user", "index.ts");
    plugin.grant.uses = vec![String::from("pictures")];
    plugin.grant.images = screen;
    let mut lender = named("pictures", "pictures.ts");
    lender.provides = true;
    lender.grant.images = lent;
    plugin
        .uses
        .insert(String::from("pictures"), Arc::new(lender));
    let launch = Launch {
        plugin,
        name: String::from("user"),
        args: Vec::new(),
    };
    let mut session = block_on(Session::open(
        Routed::new(Desktop::new("3.0.0-test", Limits::default())),
        launch,
        Rc::new(Steady::started()),
        tx_ui::Size {
            columns: 40,
            rows: 10,
        },
    ));
    for _ in 0..10 {
        if !session.frame().images().is_empty() {
            break;
        }
        block_on(session.resume());
        block_on(session.describe());
    }
    assert_eq!(session.failure(), None);
    session
        .frame()
        .images()
        .iter()
        .map(|placement| placement.source.clone())
        .collect()
}

#[test]
fn a_remote_image_returned_by_another_plugin_is_judged_by_the_screen_s_plugin() {
    let src = "https://img.example.com/cat.png";
    let origin = || listed(&["https://img.example.com"]);
    assert_eq!(
        provided(src, origin(), Origins::default()),
        [Source::Remote(src.to_owned())]
    );
    assert_eq!(
        provided(src, Origins::default(), origin()),
        [Source::Refused(src.to_owned())]
    );
}
