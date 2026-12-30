//! Loads images from Home Assistant or the web, and prepares them for the screen.

use anyhow::{Context, Result, bail};
use resvg::{tiny_skia, usvg};
use crate::image_colors::{self, Colors};
use image::{DynamicImage, ImageDecoder, ImageReader};
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{LazyLock, Mutex, PoisonError};

/// Logos of integrations. Their address needs a token that changes.
pub const BRANDS: &str = "/api/brands/";

/// Comes before the address of a picture that Home Assistant only gives to those who are logged in.
pub const SIGNED: &str = "signed:";

/// Moving pictures of a camera, which Home Assistant offers for each one.
pub const CAMERA_STREAM: &str = "/api/camera_proxy_stream/";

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
    /// Where it is shown, if it is a background. It decides about the size.
    pub fit: Option<Fit>,
}

impl Request {
    /// One picture is enough for everything that shows the same image. A
    /// moving one also serves those that asked for a still one.
    pub fn join(&mut self, other: &Request) {
        self.width = self.width.max(other.width);
        self.every = self.every.max(other.every);
        self.colors |= other.colors;
        if other.source.starts_with(CAMERA_STREAM) {
            self.source.clone_from(&other.source);
        }
    }
}

/// The CSS property `background-size`: up to two lengths in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    Cover,
    Contain,
    Set(Option<f32>, Option<f32>),
}

/// The place of a background picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub area: (f32, f32),
    pub size: Size,
    /// For both directions, a share of the free space and pixels.
    pub at: [(f32, f32); 2],
    pub repeat: [bool; 2],
    pub scale: f32,
    /// The most pixels it may have. A picture behind a long page would need much memory.
    pub most: f32,
}

/// What is needed of an image. Only that is kept in memory.
struct Cut {
    /// Position and size in the original.
    from: [u32; 4],
    /// In pixels of the screen.
    size: (u32, u32),
    place: Place,
}

impl Cut {
    fn new(natural: (u32, u32), width: u32, fit: Option<&Fit>) -> Self {
        let (w, h) = (natural.0.max(1), natural.1.max(1));
        match fit {
            Some(fit) => fit.cut([w, h]),
            None => Cut { from: [0, 0, w, h], size: (width, target_height(width, h as f32, w as f32)), place: Place::default() },
        }
    }
}

impl Fit {
    fn cut(&self, natural: [u32; 2]) -> Cut {
        let own = natural.map(|n| n as f32);
        let area = [self.area.0.max(1.0), self.area.1.max(1.0)];
        let ratios = [area[0] / own[0], area[1] / own[1]];
        let mut size = match self.size {
            Size::Cover => own.map(|n| n * ratios[0].max(ratios[1])),
            Size::Contain => own.map(|n| n * ratios[0].min(ratios[1])),
            Size::Set(None, None) => own,
            Size::Set(Some(w), None) => [w, w * own[1] / own[0]],
            Size::Set(None, Some(h)) => [h * own[0] / own[1], h],
            Size::Set(Some(w), Some(h)) => [w, h],
        };
        let tiled = [0, 1].map(|i| self.repeat[i] && size[i] < area[i] - 0.5);
        // Tiles are drawn with one pixel of the picture for each pixel of the layout.
        let flat = tiled != [false; 2];
        for i in [0, 1] {
            size[i] = if tiled[i] { size[i].round().max(1.0) } else { size[i].max(0.1) };
        }
        let mut cut = Cut { from: [0, 0, natural[0], natural[1]], size: (1, 1), place: Place { tiled, ..Default::default() } };
        let mut pixels = [1.0; 2];
        for i in [0, 1] {
            let start = (area[i] - size[i]) * self.at[i].0 + self.at[i].1;
            if tiled[i] {
                let first = start.rem_euclid(size[i]) - size[i];
                (cut.place.area[i], cut.place.area[i + 2]) = (first, area[i] - first);
                pixels[i] = size[i];
                continue;
            }
            // Whole pixels of the original, of which all are at least partly visible.
            let unit = size[i] / own[i];
            let from = (-start / unit + 0.001).floor().clamp(0.0, own[i] - 1.0);
            let to = ((area[i] - start) / unit - 0.001).ceil().clamp(from + 1.0, own[i]);
            (cut.from[i], cut.from[i + 2]) = (from as u32, (to - from) as u32);
            (cut.place.area[i], cut.place.area[i + 2]) = (start + from * unit, (to - from) * unit);
            pixels[i] = cut.place.area[i + 2] * if flat { 1.0 } else { self.scale };
        }
        // Otherwise it would be scaled by a hair.
        cut.place.area = cut.place.area.map(|v| (v * 64.0).round() / 64.0);
        let share = if flat { 1.0 } else { (self.most / (pixels[0] * pixels[1])).sqrt().min(1.0) };
        let [w, h] = pixels.map(|p| (p * share).round().clamp(1.0, 8192.0) as u32);
        cut.size = (w, h);
        cut
    }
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
    pub place: Place,
    /// Whether more will follow, from a camera.
    pub live: bool,
}

/// Where a background picture is drawn, and in which directions it is repeated.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub area: [f32; 4],
    pub tiled: [bool; 2],
}

/// The address of an image. Paths belong to the Home Assistant server.
///
/// The access token is never sent with it: images of entities carry their own
/// token in the address, and other servers must not see any.
pub fn address(base: &str, source: &str) -> Result<String> {
    if source.starts_with("http://") || source.starts_with("https://") {
        return Ok(source.to_string());
    }
    if source.starts_with("//") {
        let scheme = base.split_once("://").map_or("http", |(scheme, _)| scheme);
        return Ok(format!("{scheme}:{source}"));
    }
    let Some(path) = source.strip_prefix('/') else { bail!("unsupported image address") };
    let host = base.split_once("://").map_or(0, |(scheme, _)| scheme.len() + 3);
    let end = base[host..].find('/').map_or(base.len(), |i| host + i);
    Ok(format!("{}/{path}", &base[..end]))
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

/// The pixels that make up each pixel of the scaled line: the first one, and their weights.
fn weights(start: u32, length: u32, size: u32) -> Vec<(usize, Vec<f32>)> {
    let ratio = length as f32 / size as f32;
    let reach = ratio.max(1.0);
    (0..size)
        .map(|i| {
            let middle = (i as f32 + 0.5) * ratio;
            let first = (middle - reach).floor().clamp(0.0, length as f32 - 1.0) as u32;
            let end = ((middle + reach).ceil() as u32).clamp(first + 1, length);
            let mut out: Vec<f32> = (first..end).map(|p| (1.0 - ((p as f32 + 0.5 - middle) / reach).abs()).max(0.0)).collect();
            let sum: f32 = out.iter().sum();
            out.iter_mut().for_each(|w| *w /= sum);
            ((start + first) as usize, out)
        })
        .collect()
}

/// Scales a part of an image with `N` bytes per pixel. In contrast to the crate `image`,
/// it only keeps the lines that it needs next, which matters for large photos.
fn scale<const N: usize>(bytes: &[u8], (stride, [x, y, w, h]): (usize, [u32; 4]), out: &mut [u8], size: (u32, u32)) {
    let line = |row: usize| &bytes[row * stride * N..][..stride * N];
    let width = size.0 as usize * N;
    if (w, h) == size {
        for (i, out) in out.chunks_exact_mut(width).enumerate() {
            out.copy_from_slice(&line(y as usize + i)[x as usize * N..][..width]);
        }
        return;
    }
    let columns = weights(x, w, size.0);
    let mut lines: VecDeque<Vec<f32>> = VecDeque::new();
    let mut next = y as usize;
    for ((first, shares), out) in weights(y, h, size.1).into_iter().zip(out.chunks_exact_mut(width)) {
        while next < first + shares.len() {
            // Lines are used again, instead of new memory for each.
            let old = if lines.len() > next - first { lines.pop_front() } else { None };
            let mut scaled = old.unwrap_or_else(|| vec![0.0; width]);
            let from = line(next);
            for (to, (start, shares)) in scaled.chunks_exact_mut(N).zip(&columns) {
                let mut sum = [0.0; N];
                for (pixel, share) in from[start * N..].chunks_exact(N).zip(shares) {
                    for c in 0..N {
                        sum[c] += f32::from(pixel[c]) * share;
                    }
                }
                to.copy_from_slice(&sum);
            }
            lines.push_back(scaled);
            next += 1;
        }
        let kept = next - lines.len();
        let mut sums = vec![0.5; width];
        for (line, share) in lines.iter().skip(first - kept).zip(&shares) {
            sums.iter_mut().zip(line).for_each(|(sum, value)| *sum += value * share);
        }
        out.iter_mut().zip(sums).for_each(|(out, sum)| *out = sum as u8);
    }
}

/// `colors` also looks for the main colours of the image.
pub fn decode(bytes: Vec<u8>, width: u32, colors: bool, fit: Option<&Fit>) -> Result<Pixels> {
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
        let own = (size.width().ceil() as u32, size.height().ceil() as u32);
        let cut = match fit {
            Some(_) => Cut::new(own, width, fit),
            None => Cut { size: (width, target_height(width, size.height(), size.width())), ..Cut::new(own, width, None) },
        };
        let (width, height) = cut.size;
        let mut pixmap = tiny_skia::Pixmap::new(width, height).context("the image is too large")?;
        let [x, y, w, h] = cut.from.map(|v| v as f32);
        let (w, h) = if fit.is_some() { (w, h) } else { (size.width(), size.height()) };
        let scale = tiny_skia::Transform::from_translate(-x, -y).post_scale(width as f32 / w, height as f32 / h);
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
        return Ok(Pixels { buffer, natural: own.0, colors, place: cut.place, live: false });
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
    let cut = Cut::new((natural, image.height()), width, fit);
    let (width, height) = cut.size;
    let from = (natural as usize, cut.from);
    let buffer = if image.color().has_alpha() {
        let image = image.into_rgba8();
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        scale::<4>(image.as_raw(), from, buffer.make_mut_bytes(), cut.size);
        if buffer.as_slice().iter().any(|p| p.a != 255) {
            Buffer::Transparent(buffer)
        } else {
            let pixels = buffer.as_slice().iter().map(|p| [p.r, p.g, p.b, p.a]);
            Buffer::new(width, height, false, pixels)
        }
    } else {
        let image = image.into_rgb8();
        let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
        scale::<3>(image.as_raw(), from, buffer.make_mut_bytes(), cut.size);
        Buffer::Opaque(buffer)
    };
    Ok(Pixels { buffer, natural, colors, place: cut.place, live: false })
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
        assert_eq!(address(base, "//other/a.png").unwrap(), "https://other/a.png");
        assert!(address(base, "file:///etc/passwd").is_err());
        assert!(address(base, "a.png").is_err());
    }

    /// The crate `image` scales in the same way, but with more memory.
    #[test]
    fn scaling_is_exact() {
        let image = image::RgbaImage::from_fn(97, 61, |x, y| image::Rgba([(x * 37 + y * 11) as u8, (x * y) as u8, (y * 4) as u8, (x * 2) as u8]));
        for (part, size) in [([0, 0, 97, 61], (40, 25)), ([0, 0, 97, 61], (250, 150)), ([13, 7, 50, 40], (49, 90)), ([13, 7, 50, 40], (50, 40)), ([5, 5, 1, 1], (3, 2)), ([0, 0, 97, 61], (1, 1))] {
            let [x, y, w, h] = part;
            let expected = DynamicImage::from(image.clone()).crop_imm(x, y, w, h).resize_exact(size.0, size.1, image::imageops::FilterType::Triangle).into_rgba8();
            let mut out = vec![0; (size.0 * size.1 * 4) as usize];
            scale::<4>(image.as_raw(), (97, part), &mut out, size);
            let most = out.iter().zip(expected.as_raw()).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(most <= Some(1), "{part:?} {size:?} {most:?}");
        }
    }

    #[test]
    fn backgrounds_keep_what_is_visible() {
        let fit = |size, at, repeat| Fit { area: (800.0, 400.0), size, at: [(at, 0.0); 2], repeat: [repeat; 2], scale: 2.0, most: 1e9 };
        let cover = fit(Size::Cover, 0.5, false).cut([3000, 2000]);
        assert_eq!(cover.from, [0, 250, 3000, 1500]);
        assert_eq!((cover.size, cover.place.area), ((1600, 800), [0.0, 0.0, 800.0, 400.0]));
        // Behind a long page it is less sharp.
        let less = Fit { most: 320_000.0, ..fit(Size::Cover, 0.5, false) }.cut([3000, 2000]);
        assert_eq!((less.size, less.place), ((800, 400), cover.place));
        let contain = fit(Size::Contain, 1.0, false).cut([100, 100]);
        assert_eq!((contain.from, contain.size), ([0, 0, 100, 100], (800, 800)));
        assert_eq!(contain.place, Place { area: [400.0, 0.0, 400.0, 400.0], tiled: [false; 2] });
        let own = fit(Size::Set(None, None), 0.0, true);
        assert_eq!((own.cut([3000, 2000]).from, own.cut([3000, 2000]).size), ([0, 0, 800, 400], (1600, 800)));
        // A tile in the middle, so others begin before the edge.
        let tiles = fit(Size::Set(None, None), 0.5, true).cut([300, 100]);
        assert_eq!((tiles.size, tiles.place), ((300, 100), Place { area: [-50.0, -50.0, 850.0, 450.0], tiled: [true; 2] }));
        let row = fit(Size::Set(Some(200.0), Some(800.0)), 0.0, true).cut([100, 100]);
        assert_eq!((row.from, row.size, row.place.tiled), ([0, 0, 100, 50], (200, 400), [true, false]));
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect x="10" width="10" height="10" fill="#ff0000"/></svg>"##;
        let right = Fit { area: (10.0, 10.0), ..fit(Size::Cover, 1.0, false) };
        let Buffer::Opaque(red) = decode(svg.into(), 1, false, Some(&right)).unwrap().buffer else { panic!("the left half is not needed") };
        assert_eq!((red.width(), red.height(), red.as_slice()[0].r), (20, 20, 255));
    }

    #[test]
    fn images_get_the_size_of_the_screen() {
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(400, 200).write_to(&mut png, image::ImageFormat::Png).unwrap();
        for (wanted, expected) in [(100, (100, 50)), (1000, (1000, 500)), (400, (400, 200))] {
            let pixels = decode(png.get_ref().clone(), wanted, false, None).unwrap();
            assert_eq!(pixels.natural, 400);
            // No transparency, so three bytes for each pixel.
            assert!(matches!(pixels.buffer, Buffer::Opaque(_)));
            let size = pixels.buffer.into_image().size();
            assert_eq!((size.width, size.height), expected);
        }
        assert!(decode(b"not an image".to_vec(), 10, false, None).is_err());
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;
        let pixels = decode(svg.into(), 100, false, None).unwrap();
        assert_eq!(pixels.natural, 20);
        let image = pixels.buffer.into_image();
        assert_eq!((image.size().width, image.size().height), (100, 50));
        let grey = filtered(&image, "grayscale(100%)").unwrap().to_rgba8().unwrap();
        assert_eq!((grey.as_slice()[0].r, grey.as_slice()[0].g), (54, 54));
    }
}
