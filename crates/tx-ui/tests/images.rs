use std::{
    fs,
    io::Cursor,
    os::unix::{fs::symlink, net::UnixListener},
    path::Path,
};

use image::{ImageFormat, Rgba, RgbaImage};
use tempfile::TempDir;
use tx_ui::{
    ASSET_BOUND, Assets, Cache, Dimensions, Loaded, NOT_AN_ASSET, Picture, Request, Source, State,
    inline, load, rendered,
};

const RED: [u8; 4] = [255, 0, 0, 255];
const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;

struct Place {
    outside: TempDir,
}

impl Place {
    fn new() -> Self {
        let outside = tempfile::tempdir().expect("a temporary directory");
        fs::create_dir_all(outside.path().join("market/plugin")).expect("the marketplace");
        Self { outside }
    }

    fn market(&self) -> std::path::PathBuf {
        self.outside.path().join("market")
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.outside.path().join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        fs::write(path, bytes).expect("the file is written");
    }

    fn assets(&self) -> Assets {
        Assets::new(&self.market(), "plugin/index.ts")
    }

    fn load(&self, src: &str) -> Result<Picture, String> {
        load(
            &self.assets(),
            &Request::new(Source::Asset(src.to_owned()), 40, 40),
        )
        .map(drawn)
    }
}

fn encoded(format: ImageFormat) -> Vec<u8> {
    let mut image = RgbaImage::new(2, 1);
    image.put_pixel(0, 0, Rgba(RED));
    image.put_pixel(1, 0, Rgba([0, 0, 255, 255]));
    let mut bytes = Cursor::new(Vec::new());
    if format == ImageFormat::Jpeg {
        image::DynamicImage::ImageRgba8(image)
            .into_rgb8()
            .write_to(&mut bytes, format)
            .expect("the image encodes");
    } else {
        image
            .write_to(&mut bytes, format)
            .expect("the image encodes");
    }
    bytes.into_inner()
}

fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
    let at = usize::try_from((y * picture.width + x) * 4).expect("an index");
    picture
        .rgba
        .get(at..at + 4)
        .and_then(|pixel| <[u8; 4]>::try_from(pixel).ok())
        .expect("the pixel exists")
}

fn drawn(loaded: Loaded) -> Picture {
    loaded.picture.expect("the picture is drawn")
}

fn loaded(markup: &str, width: u32, height: u32) -> Result<Loaded, String> {
    load(
        &Assets::new(Path::new("/nonexistent"), "index.ts"),
        &Request::new(Source::Svg(markup.to_owned()), width, height),
    )
}

fn svg(markup: &str, width: u32, height: u32) -> Result<Picture, String> {
    loaded(markup, width, height).map(drawn)
}

fn size(width: f32, height: f32) -> Dimensions {
    Dimensions::new(width, height).expect("a drawable size")
}

#[test]
fn every_supported_raster_format_is_decoded() {
    let place = Place::new();
    for (name, format) in [
        ("plugin/a.png", ImageFormat::Png),
        ("plugin/a.GIF", ImageFormat::Gif),
        ("plugin/a.webp", ImageFormat::WebP),
        ("plugin/a.jpeg", ImageFormat::Jpeg),
        ("plugin/b.jpg", ImageFormat::Jpeg),
    ] {
        place.write(&format!("market/{name}"), &encoded(format));
        let picture = place
            .load(name.trim_start_matches("plugin/"))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!((picture.width, picture.height), (2, 1), "{name}");
        if format != ImageFormat::Jpeg {
            assert_eq!(pixel(&picture, 0, 0), RED, "{name}");
        }
    }
}

#[test]
fn an_asset_is_named_relative_to_the_entry_and_stays_inside_the_marketplace() {
    let place = Place::new();
    place.write("market/shared/logo.png", &encoded(ImageFormat::Png));
    place.write("secrets.png", &encoded(ImageFormat::Png));
    place.write("market/plugin/./here.png", &encoded(ImageFormat::Png));
    assert!(place.load("../shared/logo.png").is_ok());
    assert!(place.load("./here.png").is_ok());
    assert_eq!(
        place.load("../../secrets.png"),
        Err(String::from("an asset is a file inside the marketplace"))
    );
    let absolute = place.outside.path().join("secrets.png");
    assert_eq!(
        place.load(&absolute.to_string_lossy()),
        Err(String::from("an asset is a file inside the marketplace"))
    );
    for url in [
        "https://example.com/a.png",
        "file:///etc/a.png",
        "data:image/png;base64,AAAA",
        "x+y.z-1:a.png",
    ] {
        assert_eq!(
            place.load(url),
            Err(String::from(
                "an asset is named by a relative path, not a URL"
            )),
            "{url}"
        );
    }
    assert!(place.load("1:a.png").is_err());
    assert!(place.load(":a.png").is_err());
}

#[test]
fn a_symbolic_link_out_of_the_marketplace_is_refused() {
    let place = Place::new();
    place.write("secrets.png", &encoded(ImageFormat::Png));
    symlink(
        place.outside.path().join("secrets.png"),
        place.market().join("plugin/link.png"),
    )
    .expect("a link");
    assert_eq!(
        place.load("link.png"),
        Err(String::from(
            "an asset is a file inside the marketplace, and this one leaves it through a symbolic link"
        ))
    );
}

#[test]
fn what_cannot_be_read_is_refused() {
    let place = Place::new();
    assert_eq!(
        place.load("a.bmp"),
        Err(String::from(
            "only PNG, JPEG, WebP, GIF and SVG images are shown"
        ))
    );
    assert_eq!(
        place.load("noextension"),
        Err(String::from(
            "only PNG, JPEG, WebP, GIF and SVG images are shown"
        ))
    );
    assert!(
        place
            .load("missing.png")
            .is_err_and(|error| error.starts_with("no such file in the marketplace"))
    );
    fs::create_dir_all(place.market().join("plugin/folder.png")).expect("a directory");
    assert_eq!(
        place.load("folder.png"),
        Err(String::from("an asset is a regular file"))
    );
    let socket = UnixListener::bind(place.market().join("plugin/socket.png")).expect("a socket");
    assert!(
        place
            .load("socket.png")
            .is_err_and(|error| error.contains("No such device or address"))
    );
    drop(socket);
    let missing = Assets::new(&place.outside.path().join("gone"), "index.ts");
    assert_eq!(
        load(
            &missing,
            &Request::new(Source::Asset(String::from("a.png")), 1, 1)
        ),
        Err(String::from("the marketplace cannot be opened"))
    );
}

#[test]
fn an_asset_larger_than_the_bound_is_refused() {
    let place = Place::new();
    let large = vec![0_u8; usize::try_from(ASSET_BOUND).expect("a size") + 1];
    place.write("market/plugin/large.png", &large);
    assert_eq!(
        place.load("large.png"),
        Err(format!("an asset is at most {ASSET_BOUND} bytes"))
    );
}

#[test]
fn an_svg_file_one_byte_past_the_bound_is_refused_and_one_at_it_is_read() {
    let place = Place::new();
    let bound = usize::try_from(ASSET_BOUND).expect("a size");
    let mut within = SQUARE.as_bytes().to_vec();
    within.resize(bound, b' ');
    place.write("market/plugin/within.svg", &within);
    let mut past = within.clone();
    past.push(b' ');
    place.write("market/plugin/past.svg", &past);
    assert_eq!(
        place
            .load("within.svg")
            .map(|picture| (picture.width, picture.height)),
        Ok((40, 20))
    );
    assert_eq!(
        place.load("past.svg"),
        Err(format!("an asset is at most {ASSET_BOUND} bytes"))
    );
}

#[test]
fn a_remote_or_refused_source_is_never_read_as_an_asset() {
    let place = Place::new();
    for source in [
        Source::Remote(String::from("https://img.example.com/cat.png")),
        Source::Refused(String::from("https://img.example.com/cat.png")),
    ] {
        assert_eq!(
            load(&place.assets(), &Request::new(source, 4, 4)).map(drawn),
            Err(String::from(NOT_AN_ASSET))
        );
    }
}

#[test]
fn an_image_that_does_not_decode_or_is_too_large_fails() {
    let place = Place::new();
    place.write("market/plugin/broken.png", b"not a png");
    assert!(place.load("broken.png").is_err());
    let mut wide = Cursor::new(Vec::new());
    RgbaImage::new(9000, 1)
        .write_to(&mut wide, ImageFormat::Png)
        .expect("the image encodes");
    place.write("market/plugin/wide.png", wide.get_ref());
    assert!(place.load("wide.png").is_err());
}

#[test]
fn vector_markup_is_drawn_to_fit_the_room_keeping_its_proportions() {
    let picture = svg(SQUARE, 100, 100).expect("the markup draws");
    assert_eq!((picture.width, picture.height), (100, 50));
    assert_eq!(pixel(&picture, 50, 25), RED);
    let tall = svg(SQUARE, 10, 100).expect("the markup draws");
    assert_eq!((tall.width, tall.height), (10, 5));
    assert_eq!(
        loaded(SQUARE, 0, 10),
        Ok(Loaded {
            size: size(20.0, 10.0),
            picture: None,
        })
    );
    assert!(loaded("<svg", 10, 10).is_err());
}

#[test]
fn vector_markup_from_a_file_is_drawn_at_the_requested_size() {
    let place = Place::new();
    place.write("market/plugin/square.svg", SQUARE.as_bytes());
    let request = Request::new(Source::Asset(String::from("square.svg")), 60, 60);
    assert_eq!((request.width, request.height), (60, 60));
    let loaded = load(&place.assets(), &request).expect("the file draws");
    assert_eq!(loaded.size, size(20.0, 10.0));
    let picture = drawn(loaded);
    assert_eq!((picture.width, picture.height), (60, 30));
}

#[test]
fn vector_markup_reaches_nothing_outside_itself() {
    let place = Place::new();
    place.write("market/plugin/red.png", &encoded(ImageFormat::Png));
    let file = place.market().join("plugin/red.png");
    let external = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10" xlink:href="{}"/><image width="10" height="10" href="https://example.com/a.png"/></svg>"#,
        file.display()
    );
    let picture = svg(&external, 10, 10).expect("the markup draws");
    assert!(picture.rgba.chunks(4).all(|pixel| pixel.get(3) == Some(&0)));
    let inline = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image width="10" height="10" preserveAspectRatio="none" href="data:image/png;base64,{}"/></svg>"#,
        base64(&encoded(ImageFormat::Png))
    );
    let picture = svg(&inline, 10, 10).expect("the markup draws");
    assert_eq!(pixel(&picture, 0, 5), RED);
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let padded = [0, 1, 2].map(|at| chunk.get(at).copied().unwrap_or(0));
        let group = u32::from(padded[0]) << 16 | u32::from(padded[1]) << 8 | u32::from(padded[2]);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let symbol = if index <= chunk.len() {
                ALPHABET
                    .get(usize::try_from(group >> shift & 63).unwrap_or(0))
                    .copied()
                    .map_or('=', char::from)
            } else {
                '='
            };
            text.push(symbol);
        }
    }
    text
}

#[test]
fn vector_text_is_set_in_the_bundled_font() {
    let text = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><text x="0" y="16" font-family="sans-serif" font-size="16" fill="#ffffff">tx</text></svg>"##;
    let picture = svg(text, 40, 20).expect("the markup draws");
    assert!(picture.rgba.chunks(4).any(|pixel| pixel.get(3) != Some(&0)));
}

#[test]
fn a_raster_request_does_not_depend_on_the_size_on_screen() {
    let asset = |width| Request::new(Source::Asset(String::from("a.png")), width, 10);
    assert_eq!(asset(10), asset(20));
    assert_eq!(asset(10).width, 0);
    let vector = |width| Request::new(Source::Svg(String::from("<svg/>")), width, 10);
    assert_ne!(vector(10), vector(20));
    assert_eq!(vector(100_000).width, 8192);
}

#[test]
fn the_cache_keeps_what_the_description_names_and_nothing_else() {
    let one = Request::new(Source::Svg(String::from("1")), 1, 1);
    let two = Request::new(Source::Svg(String::from("2")), 1, 1);
    let mut cache = Cache::<u8>::default();
    let now = cache.generation();
    assert_eq!(
        cache.want(&[one.clone(), two.clone()]),
        [one.clone(), two.clone()]
    );
    assert_eq!(cache.get(&one), Some(&State::Loading));
    assert!(cache.arrive(&one, now, Some(1)));
    assert!(cache.arrive(&two, now, None));
    assert_eq!(cache.get(&one), Some(&State::Ready(1)));
    assert_eq!(cache.get(&two), Some(&State::Failed));
    assert_eq!(cache.want(std::slice::from_ref(&one)), []);
    assert_eq!(cache.get(&two), None);
    assert!(!cache.arrive(&two, now, Some(2)));
    cache.put(&one, State::Failed);
    assert_eq!(cache.get(&one), Some(&State::Failed));
    cache.put(&two, State::Ready(3));
    assert_eq!(cache.get(&two), None);
    cache.clear();
    assert_eq!(cache.get(&one), None);
}

#[test]
fn a_load_started_before_the_cache_was_cleared_is_discarded() {
    let one = Request::new(Source::Svg(String::from("1")), 1, 1);
    let mut cache = Cache::<u8>::default();
    let before = cache.generation();
    assert_eq!(
        cache.want(std::slice::from_ref(&one)),
        std::slice::from_ref(&one)
    );
    cache.clear();
    let after = cache.generation();
    assert_ne!(before, after);
    assert_eq!(
        cache.want(std::slice::from_ref(&one)),
        std::slice::from_ref(&one)
    );
    assert!(!cache.arrive(&one, before, Some(1)));
    assert_eq!(cache.get(&one), Some(&State::Loading));
    assert!(cache.arrive(&one, after, Some(2)));
    assert!(!cache.arrive(&one, before, None));
    assert_eq!(cache.get(&one), Some(&State::Ready(2)));
}

#[test]
fn bytes_fetched_from_a_deployment_are_drawn_by_the_same_rules() {
    let assets = Assets::new(Path::new("/nonexistent"), "plugin/index.ts");
    assert_eq!(
        assets.name("art/../logo.png"),
        Ok(String::from("plugin/logo.png"))
    );
    assert_eq!(
        assets.name("../shared/a.svg"),
        Ok(String::from("shared/a.svg"))
    );
    assert!(assets.name("../../outside.png").is_err());
    assert!(assets.name("https://example.com/a.png").is_err());
    assert!(assets.name("notes.txt").is_err());
    let raster = Request::new(Source::Asset(String::from("logo.png")), 40, 40);
    let decoded = rendered(&assets, "logo.png", &encoded(ImageFormat::Png), &raster)
        .expect("the fetched image decodes");
    assert_eq!(decoded.size, size(2.0, 1.0));
    let picture = drawn(decoded);
    assert_eq!((picture.width, picture.height), (2, 1));
    assert_eq!(pixel(&picture, 0, 0), RED);
    let vector = Request::new(Source::Asset(String::from("a.svg")), 40, 40);
    let vectored =
        drawn(rendered(&assets, "a.svg", SQUARE.as_bytes(), &vector).expect("the svg draws"));
    assert_eq!((vectored.width, vectored.height), (40, 20));
    assert!(rendered(&assets, "notes.txt", b"text", &raster).is_err());
    let large = vec![0; usize::try_from(ASSET_BOUND).expect("a size") + 1];
    assert_eq!(
        rendered(&assets, "logo.png", &large, &raster),
        Err(format!("an asset is at most {ASSET_BOUND} bytes"))
    );
    let inline_request = Request::new(Source::Svg(SQUARE.to_owned()), 20, 20);
    assert_eq!(inline(SQUARE, &inline_request), loaded(SQUARE, 20, 20));
}
