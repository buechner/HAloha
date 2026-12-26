// Copyright © 2026 the HAloha authors
// SPDX-License-Identifier: GPL-3.0-only

//! Added by HAloha, see CHANGES-HALOHA.md.
//!
//! A copy of the picture in normal memory. It is always up to date, so only what
//! changed has to be drawn, no matter how many buffers the display takes turns with.
//! A buffer of the display then gets what changed since it was on the screen last.

use std::collections::VecDeque;
use std::ops::Range;

/// A display takes turns with at most this many buffers.
const MAX_AGE: usize = 3;

/// A part of the picture, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub x: Range<usize>,
    pub y: Range<usize>,
}

#[derive(Default)]
pub struct Shadow {
    /// Whole words, so that it is aligned for every type of pixel.
    words: Vec<u32>,
    /// What the latest frames changed, the newest first.
    changes: VecDeque<Vec<Area>>,
    ranges: Vec<Range<usize>>,
}

impl Shadow {
    /// The picture as bytes, and whether it holds the frame before.
    pub fn picture(&mut self, len: usize) -> (&mut [u8], bool) {
        let words = len.div_ceil(size_of::<u32>());
        let known = self.words.len() == words;
        if !known {
            self.words = vec![0; words];
            self.changes.clear();
        }
        (&mut bytemuck::cast_slice_mut(&mut self.words)[..len], known)
    }

    /// Brings a buffer up to date after a frame that changed `areas`. The buffer has
    /// the content of `age` frames ago, or an unknown one if that is 0.
    pub fn bring_to(
        &mut self,
        target: &mut [u8],
        age: u8,
        areas: Vec<Area>,
        row_bytes: usize,
        pixel_bytes: usize,
    ) {
        self.changes.push_front(areas);
        self.changes.truncate(MAX_AGE);
        let picture = &bytemuck::cast_slice(&self.words)[..target.len()];
        let age = age as usize;
        if age == 0 || age > self.changes.len() {
            target.copy_from_slice(picture);
            return;
        }
        let areas = || self.changes.iter().take(age).flatten();
        let top = areas().map(|a| a.y.start).min().unwrap_or(0);
        let bottom = areas().map(|a| a.y.end).max().unwrap_or(0);
        for y in top..bottom {
            // The areas of several frames overlap. Copying to the display is slow, so
            // every pixel is copied only once.
            self.ranges.clear();
            self.ranges.extend(areas().filter(|a| a.y.contains(&y)).map(|a| a.x.clone()));
            self.ranges.sort_unstable_by_key(|r| r.start);
            let mut done = 0;
            for range in &self.ranges {
                let start = range.start.max(done);
                if start < range.end {
                    let bytes = y * row_bytes + start * pixel_bytes..y * row_bytes + range.end * pixel_bytes;
                    target[bytes.clone()].copy_from_slice(&picture[bytes]);
                    done = range.end;
                }
            }
        }
    }

    /// To be called when a frame did not reach the screen: nothing is known about the
    /// buffers of the display then.
    pub fn forget(&mut self) {
        self.changes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 40;
    const HEIGHT: usize = 30;
    const PIXEL: usize = 4;
    const ROW: usize = WIDTH * PIXEL + 8;

    /// Numbers that look random and are the same in every run.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, end: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % end
        }
    }

    fn paint(picture: &mut [u8], area: &Area, value: u8) {
        for y in area.y.clone() {
            picture[y * ROW + area.x.start * PIXEL..y * ROW + area.x.end * PIXEL].fill(value);
        }
    }

    #[test]
    fn every_buffer_shows_the_picture_whatever_its_age() {
        for buffers in 1..=5 {
            let mut dice = Dice(buffers as u64);
            let mut shadow = Shadow::default();
            // Old content that must not stay.
            let mut display = vec![vec![0xee; ROW * HEIGHT]; buffers];
            let mut last_shown = vec![None; buffers];
            for frame in 0..300 {
                let index = frame % buffers;
                let (picture, known) = shadow.picture(ROW * HEIGHT);
                assert_eq!(known, frame > 0);
                let mut areas: Vec<_> = (0..dice.roll(5))
                    .map(|_| {
                        let (x, y) = (dice.roll(WIDTH), dice.roll(HEIGHT));
                        Area { x: x..x + dice.roll(WIDTH - x + 1), y: y..y + dice.roll(HEIGHT - y + 1) }
                    })
                    .collect();
                if frame == 0 {
                    areas = vec![Area { x: 0..WIDTH, y: 0..HEIGHT }];
                }
                areas.iter().for_each(|area| paint(picture, area, (frame % 200) as u8 + 1));
                let expected = picture.to_vec();
                let age = last_shown[index].map_or(0, |last| (frame - last) as u8);
                shadow.bring_to(&mut display[index], age, areas, ROW, PIXEL);
                // Now and then a frame does not reach the screen.
                if dice.roll(20) == 0 {
                    shadow.forget();
                    last_shown.fill(None);
                } else {
                    last_shown[index] = Some(frame);
                }
                assert!(display[index] == expected, "frame {frame} with {buffers} buffers");
            }
        }
    }

    #[test]
    fn only_what_changed_is_copied() {
        let mut shadow = Shadow::default();
        let mut target = vec![0; ROW * HEIGHT];
        shadow.picture(target.len()).0.fill(1);
        shadow.bring_to(&mut target, 0, vec![], ROW, PIXEL);
        assert!(target.iter().all(|b| *b == 1));

        // The rest of the picture is not looked at, which is how it can be told apart.
        shadow.picture(target.len()).0.fill(2);
        shadow.bring_to(&mut target, 1, vec![Area { x: 3..5, y: 2..4 }], ROW, PIXEL);
        assert_eq!(target.iter().filter(|b| **b == 2).count(), 2 * 2 * PIXEL);
        // An older buffer also gets the change before, and the common part once.
        shadow.picture(target.len()).0.fill(3);
        shadow.bring_to(&mut target, 2, vec![Area { x: 4..8, y: 2..3 }], ROW, PIXEL);
        assert_eq!(target.iter().filter(|b| **b == 3).count(), (5 + 2) * PIXEL);
    }

    #[test]
    fn another_size_starts_again() {
        let mut shadow = Shadow::default();
        assert!(!shadow.picture(10).1);
        assert!(shadow.picture(10).1);
        assert!(!shadow.picture(20).1);
        assert_eq!(shadow.picture(20).0.len(), 20);
    }
}
