//! Loads images from Home Assistant or the web, and prepares them for the screen.

use anyhow::{Context, Result, bail};
use resvg::{tiny_skia, usvg};
use crate::image_colors::{self, Colors};
use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use std::io::Cursor;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

const MAX_BYTES: u64 = 30 * 1024 * 1024;

/// Logos of integrations. Their address needs a token that changes.
pub const BRANDS: &str = "/api/brands/";

/// An image that a card wants to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Stays the same when an entity gets a new image.
    pub key: String,
    /// A path on the Home Assistant server, a URL or a media source.
    pub source: String,
    /// Width on the screen in physical pixels.
    pub width: u32,
    /// Seconds until it is loaded again, or 0. Cameras need this.
    pub every: u32,
    /// Whether the main colours of the image are needed.
    pub colors: bool,
}

/// Images without transparency need a quarter less memory.
#[derive(Debug, Clone)]
pub enum Buffer {
    Opaque(SharedPixelBuffer<Rgb8Pixel>),
    Transparent(SharedPixelBuffer<Rgba8Pixel>),
}

impl Buffer {
    fn new(width: u32, height: u32, transparent: bool, pixels: impl Iterator<Item = [u8; 4]>) -> Self {
        if transparent {
            let mut buffer = SharedPixelBuffer::new(width, height);
            for (to, [r, g, b, a]) in buffer.make_mut_slice().iter_mut().zip(pixels) {
                *to = Rgba8Pixel { r, g, b, a };
            }
            Buffer::Transparent(buffer)
        } else {
            let mut buffer = SharedPixelBuffer::new(width, height);
            for (to, [r, g, b, _]) in buffer.make_mut_slice().iter_mut().zip(pixels) {
                *to = Rgb8Pixel { r, g, b };
            }
            Buffer::Opaque(buffer)
        }
    }

    pub fn into_image(self) -> slint::Image {
        match self {
            Buffer::Opaque(buffer) => slint::Image::from_rgb8(buffer),
            Buffer::Transparent(buffer) => slint::Image::from_rgba8(buffer),
        }
    }
}

/// An image in the size of the screen.
#[derive(Debug, Clone)]
pub struct Pixels {
    pub buffer: Buffer,
    /// Width of the original in pixels.
    pub natural: u32,
    pub colors: Option<Colors>,
}

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
});

/// The address of an image. Paths belong to the Home Assistant server.
///
/// The access token is never sent with it: images of entities carry their own
/// token in the address, and other servers must not see any.
pub fn address(base: &str, source: &str) -> Result<String> {
    if source.starts_with("http://") || source.starts_with("https://") {
        return Ok(source.to_string());
    }
    let Some(path) = source.strip_prefix('/') else { bail!("unsupported image address") };
    let host = base.split_once("://").map_or(0, |(scheme, _)| scheme.len() + 3);
    let end = base[host..].find('/').map_or(base.len(), |i| host + i);
    Ok(format!("{}/{path}", &base[..end]))
}

/// Blocks until the image is there. Call it on a thread of its own.
pub fn load(address: &str, width: u32, colors: bool) -> Result<Pixels> {
    // The address may contain a token, so it does not appear in messages.
    let mut response = AGENT.get(address).call().map_err(|error| match error {
        ureq::Error::StatusCode(code) => anyhow::anyhow!("the server answered {code}"),
        _ => anyhow::anyhow!("the server cannot be reached"),
    })?;
    let bytes = response.body_mut().with_config().limit(MAX_BYTES).read_to_vec().context("the image is too large or incomplete")?;
    decode(bytes, width, colors)
}

fn is_svg(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    start.trim_start_matches('\u{feff}').trim_start().starts_with('<') && start.contains("<svg")
}

/// Memory for decoding one image. Photos of more than about 40 megapixels need more.
const MAX_DECODED: u64 = 128 * 1024 * 1024;

/// Texts in SVG files need fonts. Most files have none, so these are only
/// loaded when they are needed.
static SVG_OPTIONS: LazyLock<usvg::Options> = LazyLock::new(|| {
    let mut options = usvg::Options::default();
    let fonts = options.fontdb_mut();
    fonts.load_system_fonts();
    fonts.load_font_data(include_bytes!("../assets/fonts/Roboto-Regular.ttf").to_vec());
    options
});

fn target_height(width: u32, height: f32, natural: f32) -> u32 {
    (width as f32 * height / natural.max(1.0)).round().clamp(1.0, 16384.0) as u32
}

/// `colors` also looks for the main colours of the image.
pub fn decode(bytes: Vec<u8>, width: u32, colors: bool) -> Result<Pixels> {
    /// Large photos need much memory until they are scaled, so one at a time.
    static DECODING: Mutex<()> = Mutex::new(());
    let _turn = DECODING.lock().unwrap_or_else(PoisonError::into_inner);
    let width = width.clamp(1, 4096);
    if is_svg(&bytes) {
        let texts = bytes.windows(5).any(|w| w == b"<text");
        let plain = usvg::Options::default();
        let options = if texts { &*SVG_OPTIONS } else { &plain };
        let tree = usvg::Tree::from_data(&bytes, options).context("invalid SVG")?;
        drop(bytes);
        let size = tree.size();
        let height = target_height(width, size.height(), size.width());
        let mut pixmap = tiny_skia::Pixmap::new(width, height).context("the image is too large")?;
        let scale = tiny_skia::Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
        resvg::render(&tree, scale, &mut pixmap.as_mut());
        let transparent = pixmap.pixels().iter().any(|p| p.alpha() != 255);
        let colors = if colors {
            let pixels = pixmap.pixels().iter().map(|p| p.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]);
            image::RgbaImage::from_raw(width, height, pixels.collect()).and_then(|i| image_colors::of(&i.into()))
        } else {
            None
        };
        let pixels = pixmap.pixels().iter().map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        });
        let buffer = Buffer::new(width, height, transparent, pixels);
        return Ok(Pixels { buffer, natural: size.width().ceil() as u32, colors });
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().context("unknown image format")?;
    // Cameras store photos sideways and note how to turn them.
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let natural = image.width();
    let colors = if colors { image_colors::of(&image) } else { None };
    // Scaling once and well here looks better than scaling while drawing.
    let height = target_height(width, image.height() as f32, natural as f32);
    if (natural, image.height()) != (width, height) {
        image = image.resize_exact(width, height, FilterType::Triangle);
    }
    let buffer = if image.color().has_alpha() {
        let image = image.into_rgba8();
        let transparent = image.pixels().any(|p| p[3] != 255);
        Buffer::new(width, height, transparent, image.pixels().map(|p| p.0))
    } else {
        let image = image.into_rgb8();
        Buffer::Opaque(SharedPixelBuffer::clone_from_slice(image.as_raw(), width, height))
    };
    Ok(Pixels { buffer, natural, colors })
}

/// A copy of the image with a CSS filter.
pub fn filtered(image: &slint::Image, filter: &str) -> Option<slint::Image> {
    let source = image.to_rgba8()?;
    let change = crate::css::filter(filter);
    let pixels = source.as_slice().iter().map(|p| change([p.r, p.g, p.b, p.a]));
    let transparent = filter.contains("opacity") || source.as_slice().iter().any(|p| p.a != 255);
    Some(Buffer::new(source.width(), source.height(), transparent, pixels).into_image())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_stay_on_the_server() {
        let base = "https://ha.example:8123/prefix/";
        assert_eq!(address(base, "/local/a.png").unwrap(), "https://ha.example:8123/local/a.png");
        assert_eq!(address("http://ha", "/api/x?token=1").unwrap(), "http://ha/api/x?token=1");
        assert_eq!(address(base, "https://other/a.png").unwrap(), "https://other/a.png");
        assert!(address(base, "file:///etc/passwd").is_err());
        assert!(address(base, "a.png").is_err());
    }

    #[test]
    fn images_get_the_size_of_the_screen() {
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(400, 200).write_to(&mut png, image::ImageFormat::Png).unwrap();
        for (wanted, expected) in [(100, (100, 50)), (1000, (1000, 500)), (400, (400, 200))] {
            let pixels = decode(png.get_ref().clone(), wanted, false).unwrap();
            assert_eq!(pixels.natural, 400);
            // No transparency, so three bytes for each pixel.
            assert!(matches!(pixels.buffer, Buffer::Opaque(_)));
            let size = pixels.buffer.into_image().size();
            assert_eq!((size.width, size.height), expected);
        }
        assert!(decode(b"not an image".to_vec(), 10, false).is_err());
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;
        let pixels = decode(svg.into(), 100, false).unwrap();
        assert_eq!(pixels.natural, 20);
        let image = pixels.buffer.into_image();
        assert_eq!((image.size().width, image.size().height), (100, 50));
        let grey = filtered(&image, "grayscale(100%)").unwrap().to_rgba8().unwrap();
        assert_eq!((grey.as_slice()[0].r, grey.as_slice()[0].g), (54, 54));
    }
}
