use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use tx_loopback::{Answer, Loopback, Pace};
use tx_plugin::{ADDRESS_BOUND, HOPS, Origins, PICTURE_BOUND, Pictures, Received, Transfer};

const PATIENCE: Duration = Duration::from_secs(20);
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nnot decoded here";

struct Rig {
    server: Loopback,
    pictures: Pictures,
}

impl Rig {
    fn new() -> Self {
        let server = Loopback::start().expect("the loopback server starts");
        let pictures = Pictures::trusting(server.certificate()).expect("a client trusting it");
        Self { server, pictures }
    }

    fn first(&self) -> Origins {
        Origins::Listed(vec![self.server.origin(0).to_owned()])
    }

    fn start(&self, path: &str, images: &Origins) -> (Transfer, Receiver<Received>) {
        let (sender, receiver) = mpsc::channel();
        let transfer = self
            .pictures
            .transfer(&self.server.url(0, path), images, move |received| {
                drop(sender.send(received));
            });
        (transfer, receiver)
    }

    fn get(&self, path: &str, images: &Origins) -> Received {
        let (_transfer, receiver) = self.start(path, images);
        receiver.recv_timeout(PATIENCE).expect("the transfer ends")
    }
}

#[test]
fn a_picture_is_received_with_a_get_that_carries_nothing_of_the_user() {
    let rig = Rig::new();
    rig.server
        .answer("/cat.png", Answer::body(PICTURE.to_vec()));
    assert_eq!(rig.get("/cat.png", &rig.first()), Ok(PICTURE.to_vec()));
    let received = rig.server.received();
    assert_eq!(received.len(), 1);
    let request = &received[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("GET", "/cat.png")
    );
    let names: Vec<&str> = request
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["accept", "host"], "{:?}", request.headers);
    assert_eq!(rig.get("/cat.png", &Origins::Any), Ok(PICTURE.to_vec()));
}

#[test]
fn the_production_client_does_not_trust_the_test_certificate() {
    let server = Loopback::start().expect("the loopback server starts");
    server.answer("/cat.png", Answer::body(PICTURE.to_vec()));
    let pictures = Pictures::new().expect("the production client");
    let (sender, receiver) = mpsc::channel();
    let _transfer = pictures.transfer(&server.url(0, "/cat.png"), &Origins::Any, move |answer| {
        drop(sender.send(answer));
    });
    let answer = receiver.recv_timeout(PATIENCE).expect("the transfer ends");
    assert!(answer.is_err(), "{answer:?}");
    assert_eq!(server.count("/cat.png"), 0);
}

#[test]
fn a_status_outside_the_200_range_fails() {
    let rig = Rig::new();
    rig.server.answer("/gone.png", Answer::status(404));
    assert!(
        rig.get("/gone.png", &rig.first())
            .is_err_and(|reason| reason.contains("404"))
    );
    assert!(rig.get("/unknown.png", &rig.first()).is_err());
}

#[test]
fn a_redirect_is_followed_only_to_a_target_the_src_rule_allows() {
    let rig = Rig::new();
    let server = &rig.server;
    let origin = server.origin(0).to_owned();
    server.answer("/cat.png", Answer::body(PICTURE.to_vec()));
    server.answer("/moved.png", Answer::redirect("/cat.png"));
    server.answer("/away.png", Answer::redirect(&server.url(1, "/cat.png")));
    let userinfo = origin.replacen("https://", "https://user@", 1);
    server.answer(
        "/userinfo.png",
        Answer::redirect(&format!("{userinfo}/cat.png")),
    );
    server.answer(
        "/plain.png",
        Answer::redirect(&origin.replacen("https", "http", 1)),
    );
    let edge_path = format!("/{}", "e".repeat(ADDRESS_BOUND - origin.len() - 1));
    let long_path = format!("{edge_path}l");
    assert_eq!(origin.len() + edge_path.len(), ADDRESS_BOUND);
    server.answer(&edge_path, Answer::body(PICTURE.to_vec()));
    server.answer(&long_path, Answer::body(PICTURE.to_vec()));
    server.answer("/edge.png", Answer::redirect(&edge_path));
    server.answer("/long.png", Answer::redirect(&long_path));
    let images = rig.first();
    assert_eq!(rig.get("/moved.png", &images), Ok(PICTURE.to_vec()));
    assert_eq!(rig.get("/edge.png", &images), Ok(PICTURE.to_vec()));
    for refused in ["/away.png", "/userinfo.png", "/plain.png", "/long.png"] {
        let received = rig.get(refused, &images);
        assert!(
            received
                .as_ref()
                .is_err_and(|reason| reason.contains("is refused")),
            "{refused}: {received:?}"
        );
    }
    let at_targets: Vec<String> = server
        .received()
        .iter()
        .filter(|received| received.origin == 1 || received.path == long_path)
        .map(|received| received.path.clone())
        .collect();
    assert!(at_targets.is_empty(), "{at_targets:?}");
    assert_eq!(server.count("/cat.png"), 1);
    assert_eq!(server.count(&edge_path), 1);
    let both = Origins::Listed(vec![origin.clone(), server.origin(1).to_owned()]);
    assert_eq!(rig.get("/away.png", &both), Ok(PICTURE.to_vec()));
    assert_eq!(rig.get("/away.png", &Origins::Any), Ok(PICTURE.to_vec()));
}

#[test]
fn no_more_redirects_are_followed_than_the_limit() {
    let rig = Rig::new();
    for hop in 0..=HOPS {
        rig.server.answer(
            &format!("/hop{hop}.png"),
            Answer::redirect(&format!("/hop{}.png", hop + 1)),
        );
    }
    rig.server
        .answer(&format!("/hop{HOPS}.png"), Answer::body(PICTURE.to_vec()));
    assert_eq!(rig.get("/hop0.png", &rig.first()), Ok(PICTURE.to_vec()));
    rig.server.answer(
        &format!("/hop{HOPS}.png"),
        Answer::redirect(&format!("/hop{}.png", HOPS + 1)),
    );
    rig.server.answer(
        &format!("/hop{}.png", HOPS + 1),
        Answer::body(PICTURE.to_vec()),
    );
    let received = rig.get("/hop0.png", &rig.first());
    assert!(
        received
            .as_ref()
            .is_err_and(|reason| reason.contains("redirected more than")),
        "{received:?}"
    );
    assert_eq!(rig.server.count(&format!("/hop{}.png", HOPS + 1)), 0);
}

#[test]
fn a_body_past_the_bound_stops_being_received() {
    let rig = Rig::new();
    let bound = usize::try_from(PICTURE_BOUND).expect("the bound fits");
    rig.server
        .answer("/exact.png", Answer::body(vec![7; bound]).undeclared());
    rig.server
        .answer("/huge.png", Answer::body(vec![7; bound + 1]));
    rig.server
        .answer("/over.png", Answer::body(vec![7; bound + 1]).undeclared());
    rig.server.answer(
        "/streamed.png",
        Answer::body(vec![7; bound * 2]).undeclared(),
    );
    assert_eq!(
        rig.get("/exact.png", &rig.first()).map(|bytes| bytes.len()),
        Ok(bound)
    );
    let larger = |path: &str| {
        Err(format!(
            "the picture at {} is larger than {PICTURE_BOUND} bytes",
            rig.server.url(0, path)
        ))
    };
    assert_eq!(rig.get("/over.png", &rig.first()), larger("/over.png"));
    for over in ["/huge.png", "/streamed.png"] {
        assert_eq!(rig.get(over, &rig.first()), larger(over), "{over}");
        assert!(
            rig.server
                .until(PATIENCE, |server| server.closed(over) == 1),
            "{over} was received in full"
        );
    }
}

#[test]
fn a_body_cut_short_by_the_server_fails() {
    let rig = Rig::new();
    rig.server
        .answer("/cut.png", Answer::body(vec![7; 64]).cut());
    let received = rig.get("/cut.png", &rig.first());
    assert!(
        received
            .as_ref()
            .is_err_and(|reason| reason.contains("could not be read")),
        "{received:?}"
    );
}

#[test]
fn dropping_a_transfer_closes_its_request() {
    let rig = Rig::new();
    rig.server.answer(
        "/slow.png",
        Answer::body(vec![7; 256 * 1024]).paced(Pace::Slow),
    );
    let (transfer, receiver) = rig.start("/slow.png", &rig.first());
    assert!(
        rig.server
            .until(PATIENCE, |server| server.count("/slow.png") == 1)
    );
    drop(transfer);
    assert!(
        rig.server
            .until(PATIENCE, |server| server.closed("/slow.png") == 1)
    );
    assert_eq!(rig.server.finished("/slow.png"), 0);
    assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn a_held_answer_waits_until_released() {
    let rig = Rig::new();
    rig.server.answer(
        "/held.png",
        Answer::body(PICTURE.to_vec()).paced(Pace::Held),
    );
    let (_transfer, receiver) = rig.start("/held.png", &rig.first());
    assert!(
        rig.server
            .until(PATIENCE, |server| server.count("/held.png") == 1)
    );
    assert!(receiver.recv_timeout(Duration::from_millis(200)).is_err());
    rig.server.release("/held.png");
    assert_eq!(receiver.recv_timeout(PATIENCE), Ok(Ok(PICTURE.to_vec())));
}

#[test]
fn a_first_address_the_plugin_is_not_approved_for_is_refused_before_any_request() {
    let rig = Rig::new();
    rig.server
        .answer("/cat.png", Answer::body(PICTURE.to_vec()));
    let address = rig.server.url(0, "/cat.png");
    let elsewhere = Origins::Listed(vec![String::from("https://img.example.com")]);
    assert_eq!(
        rig.get("/cat.png", &elsewhere),
        Err(format!(
            "the address {address} is refused: {} is not an origin the plugin is approved to show pictures from",
            rig.server.origin(0)
        ))
    );
    let plain = address.replacen("https", "http", 1);
    let (sender, receiver) = mpsc::channel();
    let _transfer = rig
        .pictures
        .transfer(&plain, &Origins::Any, move |received| {
            drop(sender.send(received));
        });
    assert_eq!(
        receiver.recv_timeout(PATIENCE).expect("the transfer ends"),
        Err(format!(
            "the address {plain} is refused: it is not an https address"
        ))
    );
    assert_eq!(rig.server.received(), []);
}
