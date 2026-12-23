//! Finds the main colours of a cover image for the media control card.
//!
//! The colours have to be those of the original, so this follows the median cut
//! of node-vibrant (MIT) and the choice of the Home Assistant frontend
//! (Apache-2.0), see NOTICE.md.

use crate::color::Rgb;
use image::{DynamicImage, GenericImageView};

/// Colours are counted with this many bits per channel.
const BITS: u32 = 5;
const SHIFT: u32 = 8 - BITS;
/// Boxes that the colours are divided into.
const BOXES: usize = 12;
/// Two colours are similar if their channels differ less than this together.
const SIMILAR: i32 = 150;

/// Colours of the background and of the text on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub back: Rgb,
    pub ink: Rgb,
}

#[derive(Clone, Copy)]
struct Bin {
    at: [u32; 3],
    count: u32,
}

/// A range of colours. Both ends belong to it.
struct Cube {
    low: [u32; 3],
    high: [u32; 3],
    bins: Vec<Bin>,
    count: u32,
}

impl Cube {
    fn new(low: [u32; 3], high: [u32; 3], bins: Vec<Bin>) -> Self {
        let count = bins.iter().map(|b| b.count).sum();
        Self { low, high, bins, count }
    }

    fn volume(&self) -> u64 {
        (0..3).map(|i| u64::from(self.high[i] - self.low[i] + 1)).product()
    }

    fn average(&self) -> [i32; 3] {
        [0, 1, 2].map(|i| {
            let sum: f64 = self.bins.iter().map(|b| f64::from(b.count) * (f64::from(b.at[i]) + 0.5) * f64::from(1 << SHIFT)).sum();
            (sum / f64::from(self.count.max(1))) as i32
        })
    }

    /// Cuts the longest side beyond the middle of its larger part.
    fn split(self) -> (Cube, Option<Cube>) {
        if self.count < 2 {
            return (self, None);
        }
        let side = |i: usize| self.high[i] - self.low[i];
        let longest = (0..3).map(side).max().unwrap_or(0);
        let axis = (0..3).find(|i| side(*i) == longest).unwrap_or(0);
        let (first, last) = (self.low[axis] as usize, self.high[axis] as usize);
        // How many pixels are up to each place.
        let mut sums = vec![0u32; last + 1];
        for bin in &self.bins {
            sums[bin.at[axis] as usize] += bin.count;
        }
        for i in first + 1..=last {
            sums[i] += sums[i - 1];
        }
        let middle = (first..=last).find(|i| sums[*i] * 2 > self.count).unwrap_or(first);
        let (left, right) = ((middle - first) as f64, (last - middle) as f64);
        let mut cut = if left <= right {
            ((middle as f64 + right / 2.0) as usize).min(last.saturating_sub(1))
        } else {
            ((middle as f64 - 1.0 - left / 2.0).max(0.0) as usize).clamp(first, last)
        };
        while sums[cut] == 0 {
            cut += 1;
        }
        while sums[cut] == self.count && cut > first && sums[cut - 1] > 0 {
            cut -= 1;
        }
        let (mut high, mut low) = (self.high, self.low);
        high[axis] = cut as u32;
        low[axis] = cut as u32 + 1;
        let (below, above) = self.bins.into_iter().partition(|b| b.at[axis] <= cut as u32);
        let above: Vec<Bin> = above;
        let rest = (!above.is_empty()).then(|| Cube::new(low, self.high, above));
        (Cube::new(self.low, high, below), rest)
    }
}

/// The colours of the boxes with their number of pixels.
fn quantize(pixels: impl Iterator<Item = [u8; 4]>) -> Vec<([i32; 3], u32)> {
    let mut counts = vec![0u32; 1 << (3 * BITS)];
    for [r, g, b, a] in pixels {
        if a > 0 {
            let [r, g, b] = [r, g, b].map(|c| usize::from(c >> SHIFT));
            counts[(r << (2 * BITS)) + (g << BITS) + b] += 1;
        }
    }
    let mask = (1 << BITS) - 1;
    let bins: Vec<Bin> = (0u32..)
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(i, count)| Bin { at: [i >> (2 * BITS), (i >> BITS) & mask, i & mask], count })
        .collect();
    if bins.is_empty() {
        return vec![];
    }
    let low = [0, 1, 2].map(|i| bins.iter().map(|b| b.at[i]).min().unwrap_or(0));
    let high = [0, 1, 2].map(|i| bins.iter().map(|b| b.at[i]).max().unwrap_or(0));
    let mut cubes = vec![Cube::new(low, high, bins)];
    while cubes.len() < BOXES {
        cubes.sort_by_key(|c| c.count);
        let Some(largest) = cubes.pop() else { break };
        let (first, second) = largest.split();
        cubes.push(first);
        match second {
            Some(second) => cubes.push(second),
            None => break,
        }
    }
    cubes.sort_by_key(|c| u64::from(c.count) * c.volume());
    cubes.iter().rev().map(|c| (c.average(), c.count)).collect()
}

fn luminance(color: [i32; 3]) -> f64 {
    let [r, g, b] = color.map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn readable(a: [i32; 3], b: [i32; 3]) -> bool {
    let (a, b) = (luminance(a), luminance(b));
    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
    (contrast * 100.0).round() / 100.0 > 4.5
}

fn choose(mut colors: Vec<([i32; 3], u32)>) -> Option<Colors> {
    colors.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let (&(back, _), rest) = colors.split_first()?;
    let distance = |a: [i32; 3], b: [i32; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<i32>();
    // The most frequent colour that can be read, or one that is similar to it.
    let ink = rest.iter().enumerate().find_map(|(i, (color, _))| {
        if readable(back, *color) {
            return Some(*color);
        }
        rest[i + 1..].iter().map(|c| c.0).find(|other| distance(*color, *other) <= SIMILAR && readable(back, *other))
    });
    let [r, g, b] = back;
    let bright = (r * 299 + g * 587 + b * 114) / 1000 >= 200;
    let pack = |[r, g, b]: [i32; 3]| ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
    Some(Colors { back: pack(back), ink: pack(ink.unwrap_or(if bright { [0; 3] } else { [255; 3] })) })
}

/// The average of four pixels between their centres.
fn between(size: (u32, u32), x: f32, y: f32, pixel: impl Fn(u32, u32) -> [f32; 4]) -> [f32; 4] {
    let (left, top) = (x.floor(), y.floor());
    let (right, below) = (x - left, y - top);
    let at = |dx: f32, dy: f32| {
        let limit = |v: f32, size: u32| (v.max(0.0) as u32).min(size - 1);
        pixel(limit(left + dx, size.0), limit(top + dy, size.1))
    };
    let corners = [at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0)];
    [0, 1, 2, 3].map(|i| {
        let [a, b, c, d] = corners.map(|corner| corner[i]);
        (a * (1.0 - right) + b * right) * (1.0 - below) + (c * (1.0 - right) + d * right) * below
    })
}

/// A fifth of the size is enough to count colours. Which ones are the most
/// frequent depends on how the image is made smaller, so this does it like the
/// browser: from a mixture of the image and one of half the size. That one is
/// calculated where it is needed and takes no memory.
pub fn of(image: &DynamicImage) -> Option<Colors> {
    const HALF: f32 = 0.9;
    let (w, h) = image.dimensions();
    let half = ((w / 2).max(1), (h / 2).max(1));
    let full_pixel = |x: u32, y: u32| image.get_pixel(x.min(w - 1), y.min(h - 1)).0.map(f32::from);
    let half_pixel = |x: u32, y: u32| {
        let parts = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| full_pixel(2 * x + dx, 2 * y + dy));
        [0, 1, 2, 3].map(|i| (parts.iter().map(|p| p[i]).sum::<f32>() / 4.0).floor())
    };
    let (columns, rows) = ((w / 5).max(1), (h / 5).max(1));
    let pixels = (0..rows).flat_map(|y| (0..columns).map(move |x| (x, y))).map(|(x, y)| {
        let (u, v) = ((x as f32 + 0.5) / columns as f32, (y as f32 + 0.5) / rows as f32);
        let place = |size: (u32, u32)| (u * size.0 as f32 - 0.5, v * size.1 as f32 - 0.5);
        let ((x, y), (half_x, half_y)) = (place((w, h)), place(half));
        let (full, less) = (between((w, h), x, y, full_pixel), between(half, half_x, half_y, half_pixel));
        [0, 1, 2, 3].map(|i| (full[i] * (1.0 - HALF) + less[i] * HALF) as u8)
    });
    choose(quantize(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn picture(parts: &[([u8; 3], u32)]) -> DynamicImage {
        let mut image = RgbaImage::new(100, 100);
        let mut y = 0;
        for ([r, g, b], rows) in parts {
            for row in y..y + rows {
                (0..100).for_each(|x| image.put_pixel(x, row, Rgba([*r, *g, *b, 255])));
            }
            y += rows;
        }
        DynamicImage::ImageRgba8(image)
    }

    #[test]
    fn takes_the_most_frequent_colors_that_can_be_read() {
        // Red would be more frequent than yellow, but nobody could read it.
        let colors = of(&picture(&[([20, 30, 60], 60), ([90, 10, 10], 25), ([240, 200, 40], 15)])).unwrap();
        assert_eq!(colors, Colors { back: 0x141c3c, ink: 0xf4cc2c });
    }

    #[test]
    fn falls_back_to_black_or_white() {
        assert_eq!(of(&picture(&[([240, 240, 240], 100)])).unwrap().ink, 0);
        assert_eq!(of(&picture(&[([40, 40, 40], 100)])).unwrap().ink, 0xffffff);
        assert_eq!(of(&DynamicImage::ImageRgba8(RgbaImage::new(50, 50))), None);
    }
}
