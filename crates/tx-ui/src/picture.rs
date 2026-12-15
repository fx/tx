use std::{
    collections::HashMap,
    io::Cursor,
    path::{Component, Path, PathBuf},
    sync::{Arc, LazyLock},
};
#[cfg(not(target_family = "wasm"))]
use std::{
    fs::OpenOptions,
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
};

use image::{ImageFormat, ImageReader, Limits, imageops::FilterType};
use resvg::{
    tiny_skia::{IntSize, Pixmap, Transform},
    usvg::{self, ImageHrefResolver, Options, Tree, fontdb},
};

use crate::{Dimensions, Source, layout::whole};

pub const ASSET_BOUND: u64 = 8 * 1024 * 1024;
pub const FONT_FAMILY: &str = "DejaVu Sans Mono";
pub const FONTS: [&[u8]; 2] = [
    include_bytes!("../../../assets/fonts/dejavu/DejaVuSansMono.ttf"),
    include_bytes!("../../../assets/fonts/dejavu/DejaVuSansMono-Bold.ttf"),
];
const PIXEL_BOUND: u32 = 8192;
const DECODED_BOUND: u64 = 256 * 1024 * 1024;
const FORMATS: &str = "only PNG, JPEG, WebP, GIF and SVG images are shown";
pub const NOT_AN_ASSET: &str = "a remote picture is not an asset";
pub(crate) const UNDRAWABLE: &str = "the picture cannot be drawn";
const REMOTE_FORMATS: &str = "only PNG, JPEG, WebP and GIF pictures are shown from the network";

static FONT_DATABASE: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    for font in FONTS {
        fonts.load_font_data(font.to_vec());
    }
    fonts.set_monospace_family(FONT_FAMILY);
    fonts.set_sans_serif_family(FONT_FAMILY);
    fonts.set_serif_family(FONT_FAMILY);
    fonts.set_cursive_family(FONT_FAMILY);
    fonts.set_fantasy_family(FONT_FAMILY);
    Arc::new(fonts)
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Raster(ImageFormat),
    Svg,
}

impl Format {
    fn of(name: &str) -> Option<Self> {
        let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "png" => Some(Self::Raster(ImageFormat::Png)),
            "jpg" | "jpeg" => Some(Self::Raster(ImageFormat::Jpeg)),
            "webp" => Some(Self::Raster(ImageFormat::WebP)),
            "gif" => Some(Self::Raster(ImageFormat::Gif)),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    pub source: Source,
    pub width: u32,
    pub height: u32,
}

impl Request {
    #[must_use]
    pub fn new(source: Source, width: u32, height: u32) -> Self {
        let raster = match &source {
            Source::Asset(src) => Format::of(src) != Some(Format::Svg),
            Source::Refused(_) => true,
            Source::Svg(_) | Source::Remote(_) => false,
        };
        if raster {
            Self {
                source,
                width: 0,
                height: 0,
            }
        } else {
            Self {
                source,
                width: width.min(PIXEL_BOUND),
                height: height.min(PIXEL_BOUND),
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub size: Dimensions,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug)]
pub struct Assets {
    #[cfg(not(target_family = "wasm"))]
    root: Option<PathBuf>,
    base: PathBuf,
}

fn has_scheme(src: &str) -> bool {
    src.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|part| part.is_ascii_alphanumeric() || "+-.".contains(part))
    })
}

impl Assets {
    #[must_use]
    pub fn new(marketplace: &Path, entry: &str) -> Self {
        #[cfg(target_family = "wasm")]
        let _ = marketplace;
        Self {
            #[cfg(not(target_family = "wasm"))]
            root: marketplace.canonicalize().ok(),
            base: Path::new(entry)
                .parent()
                .map_or_else(PathBuf::new, Path::to_path_buf),
        }
    }

    fn lexical(&self, src: &str) -> Result<(PathBuf, Format), String> {
        if has_scheme(src) {
            return Err(String::from(
                "an asset is named by a relative path, not a URL",
            ));
        }
        let mut lexical = PathBuf::new();
        for component in self.base.components().chain(Path::new(src).components()) {
            match component {
                Component::Normal(part) => lexical.push(part),
                Component::CurDir => {}
                Component::ParentDir if lexical.pop() => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(String::from("an asset is a file inside the marketplace"));
                }
            }
        }
        let format = Format::of(src).ok_or_else(|| String::from(FORMATS))?;
        Ok((lexical, format))
    }

    pub fn name(&self, src: &str) -> Result<String, String> {
        self.lexical(src).map(|(lexical, _)| {
            lexical
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
    }

    #[cfg(not(target_family = "wasm"))]
    fn locate(&self, src: &str) -> Result<(PathBuf, Format), String> {
        let Some(root) = &self.root else {
            return Err(String::from("the marketplace cannot be opened"));
        };
        let (lexical, format) = self.lexical(src)?;
        let canonical = root
            .join(lexical)
            .canonicalize()
            .map_err(|error| format!("no such file in the marketplace ({error})"))?;
        if !canonical.starts_with(root) {
            return Err(String::from(
                "an asset is a file inside the marketplace, and this one leaves it through a symbolic link",
            ));
        }
        Ok((canonical, format))
    }

    #[cfg(not(target_family = "wasm"))]
    fn read(&self, src: &str) -> Result<(Format, Vec<u8>), String> {
        let (path, format) = self.locate(src)?;
        let read = || -> io::Result<Option<Vec<u8>>> {
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&path)?;
            if !file.metadata()?.is_file() {
                return Ok(None);
            }
            let mut bytes = Vec::new();
            file.take(ASSET_BOUND + 1).read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        };
        let bytes = read()
            .map_err(|error| error.to_string())?
            .ok_or_else(|| String::from("an asset is a regular file"))?;
        bounded(&bytes)?;
        Ok((format, bytes))
    }
}

#[must_use]
pub fn oversized() -> String {
    format!("an asset is at most {ASSET_BOUND} bytes")
}

fn bounded(bytes: &[u8]) -> Result<(), String> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > ASSET_BOUND {
        return Err(oversized());
    }
    Ok(())
}

fn decoded(format: ImageFormat, bytes: &[u8]) -> Result<image::RgbaImage, String> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(PIXEL_BOUND);
    limits.max_image_height = Some(PIXEL_BOUND);
    limits.max_alloc = Some(DECODED_BOUND);
    reader.limits(limits);
    Ok(reader
        .decode()
        .map_err(|error| error.to_string())?
        .into_rgba8())
}

fn decode(format: ImageFormat, bytes: &[u8]) -> Result<Loaded, String> {
    let image = decoded(format, bytes)?;
    let length = |pixels: u32| f32::from(u16::try_from(pixels).unwrap_or(u16::MAX));
    let size = Dimensions::new(length(image.width()), length(image.height()))
        .ok_or(String::from("the image has no pixels"))?;
    Ok(Loaded {
        size,
        picture: Some(Picture {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        }),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stated {
    format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

impl Stated {
    #[must_use]
    pub fn size(self) -> Option<Dimensions> {
        let length = |pixels: u32| f32::from(u16::try_from(pixels).unwrap_or(u16::MAX));
        Dimensions::new(length(self.width), length(self.height))
    }

    #[must_use]
    pub fn fitted(self, width: u32, height: u32) -> (u32, u32) {
        let (own, room) = (
            (f64::from(self.width), f64::from(self.height)),
            (f64::from(width), f64::from(height)),
        );
        let scale = (room.0 / own.0).min(room.1 / own.1).min(1.0);
        let side = |length: f64, limit: u32| whole((length * scale).round()).clamp(1, limit);
        (side(own.0, self.width), side(own.1, self.height))
    }

    #[must_use]
    pub fn cost(self, width: u32, height: u32) -> u64 {
        let (width, height) = self.fitted(width, height);
        u64::from(width) * u64::from(height) * 4
    }
}

fn signature(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

pub fn stated(bytes: &[u8]) -> Result<Stated, String> {
    let format = signature(bytes).ok_or_else(|| String::from(REMOTE_FORMATS))?;
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|error| error.to_string())?;
    let stated = Stated {
        format,
        width,
        height,
    };
    stated
        .size()
        .ok_or(String::from("the image has no pixels"))?;
    if width > PIXEL_BOUND
        || height > PIXEL_BOUND
        || u64::from(width) * u64::from(height) * 4 > DECODED_BOUND
    {
        return Err(format!(
            "the picture states {width} by {height} pixels, more than the {PIXEL_BOUND} a side and {DECODED_BOUND} bytes decoded a picture may have"
        ));
    }
    Ok(stated)
}

pub fn shrunk(bytes: &[u8], stated: Stated, width: u32, height: u32) -> Result<Picture, String> {
    let image = decoded(stated.format, bytes)?;
    let (fitted_width, fitted_height) = stated.fitted(width, height);
    let image = if (fitted_width, fitted_height) == image.dimensions() {
        image
    } else {
        image::imageops::resize(&image, fitted_width, fitted_height, FilterType::Triangle)
    };
    Ok(Picture {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

fn options() -> Options<'static> {
    Options {
        font_family: FONT_FAMILY.to_owned(),
        fontdb: Arc::clone(&FONT_DATABASE),
        image_href_resolver: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    }
}

fn rasterize(markup: &[u8], width: u32, height: u32) -> Result<Loaded, String> {
    let tree =
        Tree::from_data(markup, &options()).map_err(|error: usvg::Error| error.to_string())?;
    let natural = tree.size();
    let size = Dimensions::new(natural.width(), natural.height())
        .ok_or(String::from("the image has no size"))?;
    let Some(room) = IntSize::from_wh(width, height) else {
        return Ok(Loaded {
            size,
            picture: None,
        });
    };
    let target = natural.to_int_size().scale_to(room);
    let mut pixmap = Pixmap::new(target.width(), target.height())
        .ok_or(String::from("the image has no room on screen"))?;
    let drawn = target.to_size();
    let transform = Transform::from_scale(
        drawn.width() / natural.width(),
        drawn.height() / natural.height(),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Ok(Loaded {
        size,
        picture: Some(Picture {
            width: target.width(),
            height: target.height(),
            rgba,
        }),
    })
}

fn draw(format: Format, bytes: &[u8], request: &Request) -> Result<Loaded, String> {
    match format {
        Format::Svg => rasterize(bytes, request.width, request.height),
        Format::Raster(format) => decode(format, bytes),
    }
}

#[cfg(not(target_family = "wasm"))]
pub fn load(assets: &Assets, request: &Request) -> Result<Loaded, String> {
    match &request.source {
        Source::Svg(markup) => inline(markup, request),
        Source::Asset(src) => {
            let (format, bytes) = assets.read(src)?;
            draw(format, &bytes, request)
        }
        Source::Remote(_) | Source::Refused(_) => Err(String::from(NOT_AN_ASSET)),
    }
}

pub fn inline(markup: &str, request: &Request) -> Result<Loaded, String> {
    rasterize(markup.as_bytes(), request.width, request.height)
}

pub fn rendered(
    assets: &Assets,
    src: &str,
    bytes: &[u8],
    request: &Request,
) -> Result<Loaded, String> {
    let (_, format) = assets.lexical(src)?;
    bounded(bytes)?;
    draw(format, bytes, request)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State<T> {
    Loading,
    Ready(T),
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generation(u64);

#[derive(Debug)]
pub struct Cache<T> {
    entries: HashMap<Request, State<T>>,
    generation: Generation,
}

impl<T> Default for Cache<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            generation: Generation(0),
        }
    }
}

impl<T> Cache<T> {
    pub fn want(&mut self, wanted: &[Request]) -> Vec<Request> {
        self.entries.retain(|request, _| wanted.contains(request));
        let mut fresh = Vec::new();
        for request in wanted {
            if !self.entries.contains_key(request) {
                self.entries.insert(request.clone(), State::Loading);
                fresh.push(request.clone());
            }
        }
        fresh
    }

    #[must_use]
    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn arrive(
        &mut self,
        request: &Request,
        generation: Generation,
        picture: Option<T>,
    ) -> bool {
        self.entries
            .get_mut(request)
            .filter(|_| generation == self.generation)
            .map(|state| *state = picture.map_or(State::Failed, State::Ready))
            .is_some()
    }

    pub fn put(&mut self, request: &Request, state: State<T>) {
        if let Some(entry) = self.entries.get_mut(request) {
            *entry = state;
        }
    }

    #[must_use]
    pub fn get(&self, request: &Request) -> Option<&State<T>> {
        self.entries.get(request)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.generation = Generation(self.generation.0.wrapping_add(1));
    }
}
