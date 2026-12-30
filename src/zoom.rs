//! Shows a part of the time in a graph, after a double tap or with two fingers.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::Kind;
use crate::canvas::{Canvas, block, rgb};
use crate::cards::{Actions, Builder};
use crate::chart_touch::{Key, Tip, quiet};
use crate::color::PRIMARY;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;

/// What a double tap shows, in percent.
const PART: f32 = 30.0;
/// The smallest part, in percent.
const LEAST: f32 = 1.0;
const HEIGHT: f32 = 24.0;
const BELOW: f32 = 4.0;
/// What the slider takes from the height of a graph.
pub(crate) const SPACE: f32 = BELOW + HEIGHT + 8.0;
/// A touch that moves further is no tap.
const STILL: f32 = 4.0;
/// Width of the button in front of the slider.
const RESET: f32 = 24.0;
/// A handle, with its distance from the end.
const HANDLE: f32 = 22.0;
/// Width of the smallest part. It leaves room to grab it between the handles.
const NARROWEST: f32 = 2.0 * HANDLE + HEIGHT;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Start,
    End,
    All,
}

/// The part of a graph that is shown, in percent.
#[derive(Debug, Clone, PartialEq)]
pub struct Zoom {
    start: f32,
    end: f32,
    /// What is moved, from where, and the part at that time.
    grabbed: Option<(Part, f32, (f32, f32))>,
}

/// Two fingers on a graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Pinch {
    /// The last scale that Slint has reported.
    scale: f32,
    /// How far apart the fingers are, compared with the start.
    apart: f32,
}

impl Pinch {
    pub fn start() -> Self {
        Self { scale: 1.0, apart: 1.0 }
    }

    /// How much larger everything gets since the last time. Slint multiplies the steps, which is right
    /// for those of a trackpad. The steps of a touchscreen are parts of the first distance instead.
    pub fn step(&mut self, scale: f32, trackpad: bool) -> f32 {
        let step = scale / std::mem::replace(&mut self.scale, scale).max(0.001);
        let before = self.apart;
        self.apart = if trackpad { before * step } else { before + step - 1.0 }.max(0.01);
        self.apart / before
    }
}

impl Zoom {
    /// The whole time.
    pub fn all() -> Self {
        Self { start: 0.0, end: 100.0, grabbed: None }
    }

    /// Makes everything larger or smaller. What is at `share` of the width stays there.
    pub fn stretch(&mut self, share: f32, by: f32) {
        let span = self.end - self.start;
        let new = (span / by).max(LEAST.min(span));
        let start = self.start + (span - new) * share.clamp(0.0, 1.0);
        (self.start, self.end) = (start.max(0.0), (start + new).min(100.0));
    }

    /// The part around a tap, which is a share of the width.
    pub fn around(share: f32) -> Self {
        let start = (share * 100.0 - PART / 2.0).clamp(0.0, 100.0 - PART);
        Self { start, end: start + PART, grabbed: None }
    }

    /// Whether the slider is of no use any more.
    pub fn is_over(&self) -> bool {
        self.grabbed.is_none() && self.start <= 0.0 && self.end >= 100.0
    }

    /// The part between two times.
    pub fn of(&self, (from, to): (f64, f64)) -> (f64, f64) {
        let at = |percent: f32| from + (to - from) * f64::from(percent) / 100.0;
        (at(self.start), at(self.end))
    }

    /// The part of the whole time that is shown.
    pub fn share(&self) -> f64 {
        f64::from(self.end - self.start) / 100.0
    }

    /// A touch of the slider. Beside the part, it moves the part there.
    pub fn grab(&mut self, x: f32, width: f32) {
        let room = (width - NARROWEST).max(1.0);
        let left = room * self.start / 100.0;
        let right = room * self.end / 100.0 + NARROWEST;
        if !(left..=right).contains(&x) {
            let middle = (x - NARROWEST / 2.0) / room * 100.0;
            self.shift(Part::All, (self.start, self.end), middle - (self.start + self.end) / 2.0);
        }
        let part = if !(left..=right).contains(&x) {
            Part::All
        } else if x < left + HANDLE {
            Part::Start
        } else if x > right - HANDLE {
            Part::End
        } else {
            Part::All
        };
        self.grabbed = Some((part, x, (self.start, self.end)));
    }

    pub fn pull(&mut self, x: f32, width: f32) {
        if let Some((part, from, range)) = self.grabbed {
            self.shift(part, range, (x - from) / (width - NARROWEST).max(1.0) * 100.0);
        }
    }

    /// Returns whether it was only tapped.
    pub fn release(&mut self, x: f32) -> bool {
        self.grabbed.take().is_some_and(|(_, from, _)| (x - from).abs() <= STILL)
    }

    fn shift(&mut self, part: Part, (start, end): (f32, f32), by: f32) {
        (self.start, self.end) = match part {
            Part::All => {
                let by = by.min(100.0 - end).max(-start);
                (start + by, end + by)
            }
            Part::Start => ((start + by).max(0.0).min((end - LEAST).max(start)), end),
            Part::End => (start, (end + by).min(100.0).max((start + LEAST).min(end))),
        };
    }
}

/// How a drawing is enlarged and moved, both compared with its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Roam {
    pub scale: f32,
    /// Where the upper left corner of the drawing is.
    pub corner: (f32, f32),
    /// Whether it is above the page, which would take the moves of a finger. This only changes
    /// between two gestures.
    pub above: bool,
}

/// How large a drawing can get.
const LARGEST: f32 = 4.0;

impl Roam {
    pub fn all() -> Self {
        Self { scale: 1.0, corner: (0.0, 0.0), above: false }
    }

    /// What a double tap shows.
    pub fn double() -> Self {
        Self { scale: 2.0, corner: (-0.5, -0.5), above: true }
    }

    pub fn is_over(&self) -> bool {
        self.scale < 1.001
    }

    /// Makes everything larger or smaller. What is at this place stays there.
    pub fn stretch(&mut self, (x, y): (f32, f32), by: f32) {
        let scale = (self.scale * by).clamp(1.0, LARGEST);
        let by = scale / self.scale;
        self.scale = scale;
        self.corner = (x - (x - self.corner.0) * by, y - (y - self.corner.1) * by);
        self.shift((0.0, 0.0));
    }

    /// Moves the drawing, which always fills its place.
    pub fn shift(&mut self, (x, y): (f32, f32)) {
        let least = 1.0 - self.scale;
        self.corner = ((self.corner.0 + x).clamp(least, 0.0), (self.corner.1 + y).clamp(least, 0.0));
    }
}

/// Size of the button that shows all of a drawing again, and its icon.
const BUTTON: f32 = 32.0;
const ICON: f32 = 24.0;

impl Builder<'_> {
    pub(crate) fn roam(&self, chart: &Key) -> Option<&Roam> {
        self.context.store.roams.get(chart).filter(|r| !r.is_over())
    }

    /// The same as `probe` for a drawing that can be enlarged and then moved. A tap on one of the
    /// `spots` does something else.
    pub(crate) fn roam_probe(&mut self, chart: &Key, area: Rect, spots: Vec<(Rect, Press)>, tip: Option<Tip>) {
        let above = self.context.store.roams.get(chart).is_some_and(|r| r.above);
        let actions = Actions { press: Some(Press::Probe(chart.clone())), presses: vec![Press::Roam(chart.clone())], spots, ..quiet() };
        self.push(Kind::Probe, area, |item| item.roams = above, actions);
        if above {
            self.rise();
        }
        if self.roam(chart).is_some() {
            let mut reset = Canvas::default();
            reset.fill(block(0.0, 0.0, BUTTON, BUTTON, 8.0, 8.0), self.palette.divider);
            reset.fill(block(1.0, 1.0, BUTTON - 2.0, BUTTON - 2.0, 7.0, 7.0), self.palette.card);
            reset.icon(&format::glyph("mdi:restart"), BUTTON / 2.0, BUTTON / 2.0, ICON, rgb(PRIMARY));
            reset.hit(Rect { x: 0.0, y: 0.0, w: BUTTON, h: BUTTON }, 8.0, Press::Roam(chart.clone()));
            let place = Rect { x: area.x + area.w - BUTTON - 4.0, y: area.y + 16.0, w: BUTTON, h: BUTTON };
            self.canvas(place, reset, false, 0.0, quiet());
            if above {
                self.rise();
            }
        }
        self.show_tip(chart, area, tip);
    }

    pub(crate) fn zoom(&self, chart: &Key) -> Option<&Zoom> {
        self.context.store.zooms.get(chart)
    }

    /// The same as `probe` for a graph that a double tap can zoom. While it is,
    /// there is a slider at its lower edge.
    pub(crate) fn time_probe(&mut self, chart: &Key, area: Rect, tip: Option<Tip>) {
        self.probe(chart, area, tip);
        if let Some(actions) = self.actions.last_mut() {
            actions.presses = vec![Press::Zoom(chart.clone())];
        }
        let Some(Zoom { start, end, .. }) = self.zoom(chart).cloned() else { return };
        let y = area.y + area.h - BELOW - HEIGHT;
        let mut reset = Canvas::default();
        reset.icon(&format::glyph("mdi:restart"), RESET / 2.0, HEIGHT / 2.0, 18.0, self.palette.secondary);
        reset.hit(Rect { x: 0.0, y: 0.0, w: RESET, h: HEIGHT }, HEIGHT / 2.0, Press::Zoom(chart.clone()));
        self.canvas(Rect { x: area.x, y, w: RESET, h: HEIGHT }, reset, false, 0.0, quiet());
        let left = RESET + BELOW;
        let actions = Actions { presses: vec![Press::Zoom(chart.clone())], ..quiet() };
        self.push(Kind::Zoom, Rect { x: area.x + left, y, w: area.w - left, h: HEIGHT }, |item| {
            item.icon = format::glyph("mdi:drag-vertical-variant").into();
            (item.slider_least, item.slider_most) = (start, end);
        }, actions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zoom(start: f32, end: f32) -> Zoom {
        Zoom { start, end, grabbed: None }
    }

    /// Moves the slider, on which one pixel is one percent.
    fn moved(mut zoom: Zoom, from: f32, to: f32) -> (f32, f32) {
        let width = 100.0 + NARROWEST;
        zoom.grab(from, width);
        zoom.pull(to, width);
        (zoom.start, zoom.end)
    }

    #[test]
    fn a_double_tap_shows_what_is_around_it() {
        let around = |share| (Zoom::around(share).start, Zoom::around(share).end);
        assert_eq!([around(0.5), around(0.05), around(1.0)], [(35.0, 65.0), (0.0, 30.0), (70.0, 100.0)]);
        assert_eq!(Zoom::around(0.5).of((1000.0, 2000.0)), (1350.0, 1650.0));
        assert!((Zoom::around(0.5).share() - 0.3).abs() < 1e-6);
    }

    #[test]
    fn two_fingers_show_less_or_more() {
        let after = |mut zoom: Zoom, share, by| {
            zoom.stretch(share, by);
            (zoom.start, zoom.end)
        };
        assert_eq!(after(Zoom::all(), 0.5, 2.0), (25.0, 75.0));
        assert_eq!(after(Zoom::all(), 0.0, 4.0), (0.0, 25.0));
        assert_eq!(after(zoom(20.0, 60.0), 0.25, 2.0), (25.0, 45.0));
        assert_eq!(after(zoom(20.0, 60.0), 0.5, 0.8), (15.0, 65.0));
        assert_eq!(after(zoom(0.0, 40.0), 0.5, 0.5), (0.0, 60.0));
        assert_eq!(after(zoom(20.0, 60.0), 0.5, 1000.0), (39.5, 40.5));
        assert_eq!(after(zoom(20.0, 60.0), 0.5, 0.001), (0.0, 100.0));
    }

    #[test]
    fn a_drawing_gets_larger_and_moves() {
        let mut roam = Roam::all();
        roam.stretch((0.25, 0.5), 2.0);
        assert_eq!((roam.scale, roam.corner), (2.0, (-0.25, -0.5)));
        // It always fills its place.
        roam.shift((0.1, -3.0));
        assert_eq!((roam.scale, roam.corner), (2.0, (-0.15, -1.0)));
        roam.stretch((0.0, 1.0), 10.0);
        assert_eq!((roam.scale, roam.corner), (4.0, (-0.3, -3.0)));
        roam.stretch((0.5, 0.5), 0.1);
        assert_eq!((roam.scale, roam.corner, roam.is_over()), (1.0, (0.0, 0.0), true));
        assert!(!Roam::double().is_over());
    }

    #[test]
    fn the_time_follows_the_fingers() {
        // The fingers get twice as far apart, and back, in 100 steps each.
        let (mut pinch, mut scale, mut all) = (Pinch::start(), 1.0, 1.0);
        let mut run = |by: f32| {
            for _ in 0..100 {
                scale *= 1.0 + by;
                all *= pinch.step(scale, false);
            }
            all
        };
        assert!((run(0.01) - 2.0).abs() < 0.01);
        assert!((run(-0.01) - 1.0).abs() < 0.01);
        let mut pinch = Pinch::start();
        assert_eq!(pinch.step(1.5, true) * pinch.step(3.0, true), 3.0);
    }

    #[test]
    fn the_slider_moves_the_part_or_its_ends() {
        // The part goes from 20 to 118.
        assert_eq!(moved(zoom(20.0, 50.0), 30.0, 20.0), (10.0, 50.0));
        assert_eq!(moved(zoom(20.0, 50.0), 30.0, 90.0), (49.0, 50.0));
        assert_eq!(moved(zoom(20.0, 50.0), 110.0, 300.0), (20.0, 100.0));
        assert_eq!(moved(zoom(20.0, 50.0), 110.0, 0.0), (20.0, 21.0));
        assert_eq!(moved(zoom(20.0, 50.0), 70.0, 75.0), (25.0, 55.0));
        assert_eq!(moved(zoom(20.0, 50.0), 70.0, 300.0), (70.0, 100.0));
        // A touch beside it moves it there.
        assert_eq!(moved(zoom(20.0, 50.0), 134.0, 134.0), (70.0, 100.0));
        assert_eq!(moved(zoom(60.0, 80.0), 5.0, 5.0), (0.0, 20.0));
    }

    #[test]
    fn the_slider_stays_while_it_is_held() {
        let mut all = zoom(0.0, 100.0);
        assert!(all.is_over() && !zoom(0.0, 99.0).is_over());
        all.grab(50.0, 300.0);
        assert!(!all.is_over());
        assert!(!all.release(60.0));
        assert!(all.is_over() && !all.release(50.0));
        all.grab(50.0, 300.0);
        assert!(all.release(52.0));
    }
}
