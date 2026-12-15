use std::io::Cursor;

use image::{Delay, Frame as Still, ImageFormat, Rgba, RgbaImage, codecs::gif::GifEncoder};
use tx_ui::{
    Command, DRAWN_BOUND, Decode, IN_FLIGHT, KEPT_BOUND, Picture, Remote, Request, Shown, Source,
    shrunk, stated,
};

fn url(path: &str) -> String {
    format!("https://img.example.com{path}")
}

fn wanted(path: &str, width: u32, height: u32) -> Request {
    Request::new(Source::Remote(url(path)), width, height)
}

fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, Rgba([200, 30, 30, 255]));
    let mut bytes = Cursor::new(Vec::new());
    if format == ImageFormat::Jpeg {
        image::DynamicImage::ImageRgba8(image)
            .into_rgb8()
            .write_to(&mut bytes, format)
            .expect("the picture encodes");
    } else {
        image
            .write_to(&mut bytes, format)
            .expect("the picture encodes");
    }
    bytes.into_inner()
}

fn png(width: u32, height: u32) -> Vec<u8> {
    encoded(width, height, ImageFormat::Png)
}

fn starts(commands: &[Command]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Start(url) => Some(url.clone()),
            _ => None,
        })
        .collect()
}

fn cancels(commands: &[Command]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Cancel(url) => Some(url.clone()),
            _ => None,
        })
        .collect()
}

fn decodes(commands: &[Command]) -> Vec<Decode> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Decode(decode) => Some(decode.clone()),
            _ => None,
        })
        .collect()
}

fn arrivals(commands: &[Command]) -> Vec<(String, Option<(f32, f32)>)> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Arrived(url, size) => {
                Some((url.clone(), size.map(|size| (size.width(), size.height()))))
            }
            _ => None,
        })
        .collect()
}

fn blank(width: u32, height: u32) -> Picture {
    Picture {
        width,
        height,
        rgba: Vec::new(),
    }
}

fn finish(remote: &mut Remote<Picture>, decode: &Decode) -> Vec<Command> {
    let request = &decode.request;
    let picture = decode.stated.fitted(request.width, request.height);
    let cost = u64::from(picture.0) * u64::from(picture.1) * 4;
    remote.decoded(decode.ticket, Ok((blank(picture.0, picture.1), cost)))
}

fn state(remote: &Remote<Picture>, request: &Request) -> &'static str {
    match remote.state(request) {
        Shown::Loading => "loading",
        Shown::Drawn(_) => "drawn",
        Shown::Placeholder => "placeholder",
    }
}

#[test]
fn six_requests_are_in_flight_and_the_next_in_description_order_starts_when_one_ends() {
    let mut remote = Remote::<Picture>::default();
    let screen: Vec<Request> = (1..=8)
        .map(|n| wanted(&format!("/{n}.png"), 20, 20))
        .collect();
    let first = remote.want(&screen);
    assert_eq!(IN_FLIGHT, 6);
    assert_eq!(
        starts(&first),
        (1..=6)
            .map(|n| url(&format!("/{n}.png")))
            .collect::<Vec<_>>()
    );
    assert!(remote.busy());
    assert!(remote.want(&screen).is_empty());
    let reordered: Vec<Request> = [8, 7, 6, 5, 4, 3, 2, 1]
        .iter()
        .map(|n| wanted(&format!("/{n}.png"), 20, 20))
        .collect();
    assert_eq!(starts(&remote.want(&reordered)), Vec::<String>::new());
    let ended = remote.received(&url("/3.png"), Err(String::from("HTTP 404")));
    assert_eq!(starts(&ended), [url("/8.png")]);
    assert_eq!(arrivals(&ended), [(url("/3.png"), None)]);
    let next = remote.received(&url("/2.png"), Err(String::from("HTTP 404")));
    assert_eq!(starts(&next), [url("/7.png")]);
    assert!(remote.received(&url("/2.png"), Ok(png(1, 1))).is_empty());
}

#[test]
fn one_address_is_requested_once_for_every_image_that_names_it() {
    let mut remote = Remote::<Picture>::default();
    let commands = remote.want(&[
        wanted("/cat.png", 20, 20),
        wanted("/cat.png", 40, 40),
        wanted("/cat.png", 0, 0),
    ]);
    assert_eq!(starts(&commands), [url("/cat.png")]);
    let arrived = remote.received(&url("/cat.png"), Ok(png(84, 60)));
    assert_eq!(arrivals(&arrived), [(url("/cat.png"), Some((84.0, 60.0)))]);
    let first = decodes(&arrived);
    assert_eq!(first.len(), 1, "one decode at a time");
    assert_eq!(first[0].request, wanted("/cat.png", 20, 20));
    let second = decodes(&finish(&mut remote, &first[0]));
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].request, wanted("/cat.png", 40, 40));
    assert!(decodes(&finish(&mut remote, &second[0])).is_empty());
    assert!(!remote.busy());
    assert_eq!(state(&remote, &wanted("/cat.png", 20, 20)), "drawn");
    assert_eq!(state(&remote, &wanted("/cat.png", 0, 0)), "loading");
    assert!(
        remote
            .decoded(first[0].ticket, Ok((blank(1, 1), 4)))
            .is_empty()
    );
}

#[test]
fn a_request_no_visible_image_names_is_cancelled_and_a_reset_cancels_every_one() {
    let mut remote = Remote::<Picture>::default();
    assert_eq!(
        starts(&remote.want(&[wanted("/slow.png", 20, 20)])),
        [url("/slow.png")]
    );
    let left = remote.want(&[]);
    assert_eq!(cancels(&left), [url("/slow.png")]);
    assert!(remote.received(&url("/slow.png"), Ok(png(2, 2))).is_empty());
    assert_eq!(remote.kept(), 0);
    assert_eq!(
        starts(&remote.want(&[wanted("/slow.png", 20, 20)])),
        [url("/slow.png")]
    );
    let screen: Vec<Request> = (1..=8)
        .map(|n| wanted(&format!("/{n}.png"), 20, 20))
        .collect();
    remote.want(&screen);
    let mut cancelled = remote.reset();
    cancelled.sort_by_key(|command| format!("{command:?}"));
    assert_eq!(cancels(&cancelled).len(), IN_FLIGHT);
    assert!(!remote.busy());
    assert_eq!(
        starts(&remote.want(&[wanted("/slow.png", 20, 20)])),
        [url("/slow.png")]
    );
}

#[test]
fn a_failed_picture_shows_the_placeholder_and_is_not_requested_again_until_it_returns() {
    let mut remote = Remote::<Picture>::default();
    let gone = wanted("/gone.png", 20, 20);
    remote.want(std::slice::from_ref(&gone));
    remote.received(&url("/gone.png"), Err(String::from("HTTP 404")));
    assert_eq!(state(&remote, &gone), "placeholder");
    assert!(remote.want(std::slice::from_ref(&gone)).is_empty());
    assert!(
        remote
            .want(&[gone.clone(), wanted("/x.png", 0, 0)])
            .iter()
            .all(|command| !matches!(command, Command::Start(url) if url.ends_with("gone.png")))
    );
    remote.want(&[]);
    assert_eq!(
        starts(&remote.want(std::slice::from_ref(&gone))),
        [url("/gone.png")]
    );
}

#[test]
fn only_png_jpeg_webp_and_gif_are_recognised_by_their_bytes_and_bounded_before_decoding() {
    for format in [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::WebP,
        ImageFormat::Gif,
    ] {
        let stated =
            stated(&encoded(3, 2, format)).unwrap_or_else(|error| panic!("{format:?}: {error}"));
        assert_eq!((stated.width, stated.height), (3, 2), "{format:?}");
        let picture = shrunk(&encoded(3, 2, format), stated, 30, 30).expect("it decodes");
        assert_eq!((picture.width, picture.height), (3, 2), "{format:?}");
    }
    let refused = [
        (
            b"<!doctype html><title>a page</title>".to_vec(),
            "only PNG, JPEG, WebP and GIF pictures are shown from the network",
        ),
        (
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#.to_vec(),
            "only PNG, JPEG, WebP and GIF pictures are shown from the network",
        ),
        (
            Vec::new(),
            "only PNG, JPEG, WebP and GIF pictures are shown from the network",
        ),
        (
            b"RIFF\0\0\0\0WAVE".to_vec(),
            "only PNG, JPEG, WebP and GIF pictures are shown from the network",
        ),
        (
            png(10_000, 1),
            "the picture states 10000 by 1 pixels, more than the 8192 a side and 268435456 bytes decoded a picture may have",
        ),
        (
            png(1, 9_000),
            "the picture states 1 by 9000 pixels, more than the 8192 a side and 268435456 bytes decoded a picture may have",
        ),
    ];
    for (bytes, reason) in refused {
        assert_eq!(stated(&bytes).map(|_| ()), Err(reason.to_owned()));
    }
    assert!(stated(b"\x89PNG\r\n\x1a\ntruncated").is_err());
    let mut broken = png(4, 4);
    broken.truncate(broken.len() - 20);
    let header = stated(&broken).expect("the header is whole");
    assert!(shrunk(&broken, header, 4, 4).is_err());
}

#[test]
fn an_animated_gif_is_its_first_frame_and_a_picture_is_shrunk_to_its_area_never_grown() {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        for colour in [[255, 0, 0, 255], [0, 0, 255, 255]] {
            let still = Still::from_parts(
                RgbaImage::from_pixel(4, 2, Rgba(colour)),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            );
            encoder.encode_frame(still).expect("a frame encodes");
        }
    }
    let animated = stated(&bytes).expect("a GIF");
    let first = shrunk(&bytes, animated, 4, 2).expect("it decodes");
    assert_eq!(first.rgba.get(..4), Some(&[255, 0, 0, 255][..]));
    let wide = stated(&png(200, 100)).expect("a PNG");
    let fitted = shrunk(&png(200, 100), wide, 50, 50).expect("it shrinks");
    assert_eq!((fitted.width, fitted.height), (50, 25));
    assert_eq!(wide.fitted(1000, 1000), (200, 100));
    assert_eq!(wide.fitted(0, 0), (1, 1));
    assert_eq!(wide.cost(50, 50), 50 * 25 * 4);
    assert_eq!(
        wide.size().map(|size| (size.width(), size.height())),
        Some((200.0, 100.0))
    );
}

#[test]
fn the_drawing_budget_is_given_in_description_order_and_again_only_when_the_screen_changes() {
    let mut remote = Remote::<Picture>::default();
    let picture = png(2048, 2048);
    let header = stated(&picture).expect("a PNG");
    assert_eq!(header.cost(4000, 4000) * 8, DRAWN_BOUND);
    let screen: Vec<Request> = (1..=12)
        .map(|n| wanted(&format!("/{n}.png"), 4000 - n * 10, 4000 - n * 10))
        .collect();
    let mut pending: Vec<Command> = remote.want(&screen);
    let mut decoded = Vec::new();
    let mut started = starts(&pending);
    while !started.is_empty() {
        let url = started.remove(0);
        pending = remote.received(&url, Ok(picture.clone()));
        started.extend(starts(&pending));
        let mut queue = decodes(&pending);
        while let Some(decode) = queue.pop() {
            decoded.push(decode.request.clone());
            let commands = finish(&mut remote, &decode);
            started.extend(starts(&commands));
            queue.extend(decodes(&commands));
        }
    }
    let shown: Vec<&str> = screen
        .iter()
        .map(|request| state(&remote, request))
        .collect();
    assert_eq!(
        shown,
        [["drawn"; 8].as_slice(), ["placeholder"; 4].as_slice()].concat()
    );
    assert_eq!(decoded.len(), 8);
    assert_eq!(remote.drawn(), DRAWN_BOUND);
    for _ in 0..10 {
        assert!(remote.want(&screen).is_empty());
    }
    let mut without = screen.clone();
    without.remove(2);
    let changed = remote.want(&without);
    assert_eq!(starts(&changed), Vec::<String>::new());
    let again = decodes(&changed);
    assert_eq!(
        again
            .iter()
            .map(|decode| decode.request.clone())
            .collect::<Vec<_>>(),
        [screen[8].clone()]
    );
    assert_eq!(state(&remote, &screen[8]), "loading");
    finish(&mut remote, &again[0]);
    let shown: Vec<&str> = without
        .iter()
        .map(|request| state(&remote, request))
        .collect();
    assert_eq!(
        shown,
        [["drawn"; 8].as_slice(), ["placeholder"; 3].as_slice()].concat()
    );
    assert_eq!(state(&remote, &screen[2]), "loading");
}

#[test]
fn a_picture_that_does_not_fit_leaves_room_for_a_later_one_that_does() {
    let mut remote = Remote::<Picture>::default();
    let big = wanted("/big.png", 8000, 8000);
    let small = wanted("/small.png", 20, 20);
    let huge = png(6000, 6000);
    let header = stated(&huge).expect("a PNG");
    assert!(header.cost(8000, 8000) > DRAWN_BOUND);
    remote.want(&[big.clone(), small.clone()]);
    remote.received(&url("/big.png"), Ok(huge));
    let commands = remote.received(&url("/small.png"), Ok(png(10, 10)));
    let decode = decodes(&commands);
    assert_eq!(decode.len(), 1);
    assert_eq!(decode[0].request, small);
    finish(&mut remote, &decode[0]);
    assert_eq!(state(&remote, &big), "placeholder");
    assert_eq!(state(&remote, &small), "drawn");
}

#[test]
fn a_picture_that_cannot_be_decoded_shows_the_placeholder() {
    let mut remote = Remote::<Picture>::default();
    let request = wanted("/broken.png", 20, 20);
    remote.want(std::slice::from_ref(&request));
    let commands = remote.received(&url("/broken.png"), Ok(png(4, 4)));
    let decode = decodes(&commands);
    remote.decoded(decode[0].ticket, Err(String::from("corrupt")));
    assert_eq!(state(&remote, &request), "placeholder");
    assert!(remote.want(std::slice::from_ref(&request)).is_empty());
    let resized = wanted("/broken.png", 30, 30);
    let commands = remote.want(&[request.clone(), resized.clone()]);
    assert_eq!(state(&remote, &request), "placeholder");
    assert_eq!(
        decodes(&commands)
            .iter()
            .map(|decode| decode.request.clone())
            .collect::<Vec<_>>(),
        [resized]
    );
    finish(&mut remote, &decodes(&commands)[0]);
    remote.want(&[]);
    let again = remote.want(std::slice::from_ref(&request));
    assert_eq!(state(&remote, &request), "loading");
    assert_eq!(decodes(&again).len(), 1);
}

#[test]
fn received_pictures_are_kept_within_their_bound_the_least_recently_shown_dropped_first() {
    let mut remote = Remote::<Picture>::default();
    for n in 0..8u8 {
        let request = wanted(&format!("/{n}.png"), 0, 0);
        remote.want(std::slice::from_ref(&request));
        remote.received(&url(&format!("/{n}.png")), Ok(filler(n)));
    }
    assert_eq!(remote.kept(), KEPT_BOUND);
    let first = wanted("/0.png", 0, 0);
    assert_eq!(
        starts(&remote.want(std::slice::from_ref(&first))),
        Vec::<String>::new()
    );
    remote.want(&[wanted("/8.png", 0, 0)]);
    remote.received(&url("/8.png"), Ok(filler(8)));
    assert_eq!(remote.kept(), KEPT_BOUND);
    assert_eq!(
        starts(&remote.want(std::slice::from_ref(&first))),
        Vec::<String>::new()
    );
    assert_eq!(
        starts(&remote.want(&[wanted("/1.png", 0, 0)])),
        [url("/1.png")]
    );
}

#[test]
fn a_shrunk_picture_released_when_its_image_leaves_is_made_again_from_the_kept_bytes() {
    let mut remote = Remote::<Picture>::default();
    let request = wanted("/cat.png", 20, 20);
    remote.want(std::slice::from_ref(&request));
    let commands = remote.received(&url("/cat.png"), Ok(png(8, 8)));
    finish(&mut remote, &decodes(&commands)[0]);
    assert_eq!(state(&remote, &request), "drawn");
    let late = remote.want(&[]);
    assert!(late.is_empty());
    assert_eq!(remote.drawn(), 0);
    let back = remote.want(std::slice::from_ref(&request));
    assert_eq!(starts(&back), Vec::<String>::new());
    assert_eq!(decodes(&back).len(), 1);
    let resized = wanted("/cat.png", 40, 40);
    let commands = remote.want(std::slice::from_ref(&resized));
    assert!(decodes(&commands).is_empty(), "one decode at a time");
    assert_eq!(
        remote
            .decoded(decodes(&back)[0].ticket, Ok((blank(8, 8), 256)))
            .len(),
        1
    );
    assert_eq!(state(&remote, &request), "loading");
}

#[test]
fn two_images_of_one_address_and_size_share_one_picture_and_one_share_of_the_budget() {
    let mut remote = Remote::<Picture>::default();
    let same = wanted("/cat.png", 20, 20);
    remote.want(&[same.clone(), same.clone()]);
    let commands = remote.received(&url("/cat.png"), Ok(png(8, 8)));
    let decode = decodes(&commands);
    assert_eq!(decode.len(), 1);
    assert!(decodes(&finish(&mut remote, &decode[0])).is_empty());
    assert_eq!(remote.drawn(), 8 * 8 * 4);
    let huge = wanted("/huge.png", 8000, 8000);
    remote.want(&[huge.clone(), huge.clone()]);
    remote.received(&url("/huge.png"), Ok(png(6000, 6000)));
    assert_eq!(state(&remote, &huge), "placeholder");
}

fn padded(mut bytes: Vec<u8>, seed: u8) -> Vec<u8> {
    bytes.resize(8 * 1024 * 1024, seed);
    bytes
}

fn filler(seed: u8) -> Vec<u8> {
    padded(png(1, 1), seed)
}

fn urls(paths: impl IntoIterator<Item = String>) -> Vec<String> {
    paths.into_iter().map(|path| url(&path)).collect()
}

fn served(
    remote: &mut Remote<Picture>,
    first: &[Command],
    body: impl Fn(&str) -> Vec<u8>,
) -> Vec<String> {
    let mut requested = Vec::new();
    let mut started = starts(first);
    let mut queue = decodes(first);
    loop {
        if !started.is_empty() {
            let url = started.remove(0);
            requested.push(url.clone());
            let commands = remote.received(&url, Ok(body(&url)));
            started.extend(starts(&commands));
            queue.extend(decodes(&commands));
        } else if let Some(decode) = queue.pop() {
            let commands = finish(remote, &decode);
            started.extend(starts(&commands));
            queue.extend(decodes(&commands));
        } else {
            return requested;
        }
        assert!(remote.kept() <= KEPT_BOUND);
    }
}

#[test]
fn a_request_holds_its_slot_until_its_picture_is_decoded_and_a_freed_slot_starts_the_first_waiting_one_at_once()
 {
    let mut remote = Remote::<Picture>::default();
    let screen: Vec<Request> = (1..=8)
        .map(|n| wanted(&format!("/{n}.png"), 20, 20))
        .collect();
    remote.want(&screen);
    let first = decodes(&remote.received(&url("/1.png"), Ok(png(4, 4))));
    assert_eq!(first.len(), 1);
    let second = remote.received(&url("/2.png"), Ok(png(4, 4)));
    assert_eq!(starts(&second), Vec::<String>::new());
    assert!(decodes(&second).is_empty());
    let failed = remote.received(&url("/3.png"), Err(String::from("HTTP 404")));
    assert_eq!(starts(&failed), [url("/7.png")]);
    let done = finish(&mut remote, &first[0]);
    assert_eq!(starts(&done), [url("/8.png")]);
    assert_eq!(decodes(&done)[0].request, screen[1]);
    assert_eq!(state(&remote, &screen[0]), "drawn");
}

#[test]
fn ten_visible_pictures_past_the_kept_bound_are_each_requested_once_across_a_long_decode() {
    let mut remote = Remote::<Picture>::default();
    let screen: Vec<Request> = (1..=10)
        .map(|n| wanted(&format!("/{n}.png"), 20, 20))
        .collect();
    let first = remote.want(&screen);
    assert_eq!(starts(&first), urls((1..=6).map(|n| format!("/{n}.png"))));
    let mut queue = Vec::new();
    for n in 1..=6 {
        let commands = remote.received(&url(&format!("/{n}.png")), Ok(filler(0)));
        assert_eq!(starts(&commands), Vec::<String>::new());
        queue.extend(decodes(&commands));
    }
    assert_eq!(queue.len(), 1);
    assert_eq!(remote.kept(), 6 * 8 * 1024 * 1024);
    assert!(remote.want(&screen).is_empty());
    let long = finish(&mut remote, &queue[0]);
    let requested = served(&mut remote, &long, |_| filler(0));
    assert_eq!(requested, urls((7..=10).map(|n| format!("/{n}.png"))));
    let shown: Vec<&str> = screen
        .iter()
        .map(|request| state(&remote, request))
        .collect();
    assert_eq!(shown, ["drawn"; 10]);
    assert!(!remote.busy());
}

#[test]
fn a_visible_picture_whose_bytes_were_dropped_is_requested_again_in_its_place_in_the_description() {
    let mut remote = Remote::<Picture>::default();
    let over = wanted("/a.png", 8000, 8000);
    remote.want(std::slice::from_ref(&over));
    remote.received(&url("/a.png"), Ok(padded(png(6000, 6000), 0)));
    assert_eq!(state(&remote, &over), "placeholder");
    assert!(!remote.busy());
    let mut screen = vec![over];
    screen.extend((1..=7).map(|n| wanted(&format!("/p{n}.png"), 20, 20)));
    screen.extend((1..=2).map(|n| wanted(&format!("/l{n}.png"), 20, 20)));
    let first = remote.want(&screen);
    assert_eq!(starts(&first), urls((1..=6).map(|n| format!("/p{n}.png"))));
    let mut queue = Vec::new();
    for n in 1..=6 {
        let commands = remote.received(&url(&format!("/p{n}.png")), Ok(filler(1)));
        assert_eq!(starts(&commands), Vec::<String>::new());
        queue.extend(decodes(&commands));
    }
    let one = finish(&mut remote, &queue[0]);
    assert_eq!(starts(&one), [url("/p7.png")]);
    assert_eq!(remote.kept(), KEPT_BOUND - 8 * 1024 * 1024);
    assert_eq!(
        starts(&remote.received(&url("/p7.png"), Ok(filler(1)))),
        Vec::<String>::new()
    );
    let two = finish(&mut remote, &decodes(&one)[0]);
    assert_eq!(starts(&two), [url("/l1.png")]);
    assert_eq!(
        starts(&remote.received(&url("/l1.png"), Ok(filler(1)))),
        Vec::<String>::new()
    );
    assert_eq!(remote.kept(), KEPT_BOUND);
    screen[0] = wanted("/a.png", 20, 20);
    let shared = remote.want(&screen);
    assert_eq!(starts(&shared), Vec::<String>::new());
    assert!(decodes(&shared).is_empty());
    let three = finish(&mut remote, &decodes(&two)[0]);
    assert_eq!(starts(&three), [url("/a.png")]);
    let requested = served(&mut remote, &three, |url| {
        if url.ends_with("/a.png") {
            padded(png(6000, 6000), 0)
        } else {
            filler(1)
        }
    });
    assert_eq!(requested, [url("/a.png"), url("/l2.png")]);
    let shown: Vec<&str> = screen
        .iter()
        .map(|request| state(&remote, request))
        .collect();
    assert_eq!(shown, ["drawn"; 10]);
    assert!(!remote.busy());
}

#[test]
fn a_picture_with_no_share_frees_its_slot_when_it_arrives_and_is_drawn_from_the_kept_bytes_once_given_one()
 {
    let mut remote = Remote::<Picture>::default();
    let over = wanted("/huge.png", 8000, 8000);
    let mut screen = vec![over.clone()];
    screen.extend((1..=6).map(|n| wanted(&format!("/{n}.png"), 20, 20)));
    assert_eq!(starts(&remote.want(&screen)).len(), IN_FLIGHT);
    let arrived = remote.received(&url("/huge.png"), Ok(png(6000, 6000)));
    assert_eq!(starts(&arrived), [url("/6.png")]);
    assert!(decodes(&arrived).is_empty());
    assert_eq!(state(&remote, &over), "placeholder");
    screen[0] = wanted("/huge.png", 20, 20);
    let shared = remote.want(&screen);
    assert_eq!(starts(&shared), Vec::<String>::new());
    let decode = decodes(&shared);
    assert_eq!(decode[0].request, screen[0]);
    finish(&mut remote, &decode[0]);
    assert_eq!(state(&remote, &screen[0]), "drawn");
}

#[test]
fn a_received_picture_whose_image_leaves_before_it_is_decoded_frees_its_slot_and_stays_kept() {
    let mut remote = Remote::<Picture>::default();
    let screen: Vec<Request> = (1..=7)
        .map(|n| wanted(&format!("/{n}.png"), 20, 20))
        .collect();
    remote.want(&screen);
    let first = decodes(&remote.received(&url("/1.png"), Ok(png(4, 4))));
    remote.received(&url("/2.png"), Ok(png(4, 4)));
    let mut without = screen.clone();
    without.remove(1);
    let left = remote.want(&without);
    assert_eq!(cancels(&left), Vec::<String>::new());
    assert_eq!(starts(&left), [url("/7.png")]);
    let back = remote.want(&screen);
    assert_eq!(starts(&back), Vec::<String>::new());
    assert!(decodes(&back).is_empty());
    let done = finish(&mut remote, &first[0]);
    assert_eq!(starts(&done), Vec::<String>::new());
    let decode = decodes(&done);
    assert_eq!(decode[0].request, screen[1]);
    finish(&mut remote, &decode[0]);
    assert_eq!(state(&remote, &screen[1]), "drawn");
}

#[test]
fn a_picture_over_the_drawing_budget_whose_bytes_are_dropped_is_not_requested_again() {
    let mut remote = Remote::<Picture>::default();
    let huge = wanted("/huge.png", 8000, 8000);
    let mut screen = vec![huge.clone()];
    screen.extend((1..=9).map(|n| wanted(&format!("/{n}.png"), 20, 20)));
    let first = remote.want(&screen);
    let picture = png(6000, 6000);
    let requested = served(&mut remote, &first, |url| {
        if url.ends_with("huge.png") {
            picture.clone()
        } else {
            filler(1)
        }
    });
    assert_eq!(state(&remote, &huge), "placeholder");
    assert_eq!(requested.len(), 10);
    assert!(remote.want(&screen).is_empty());
    assert!(!remote.busy());
}
