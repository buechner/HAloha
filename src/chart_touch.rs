//! What a touch does in a chart: a tap shows the values at that place, and the
//! entries of a legend hide what they stand for.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::Kind;
use crate::canvas::{Canvas, Face, block, fit_styled, rgb, styled_width};
use crate::cards::{Actions, Builder, none};
use crate::color::Rgb;
use crate::features::Press;
use crate::grid::Rect;
use crate::legend::MORE;
use serde_json::Value;
use slint::Color;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::rc::Rc;

const FONT: f32 = 12.0;
const LINE: f32 = 18.0;
/// Border and padding together.
const EDGE: f32 = 11.0;
/// Space between the border and what was touched.
const ASIDE: f32 = 12.0;
const FREE: f32 = 20.0;
const MARGIN: f32 = 3.0;
/// Least distance to the edge of the window.
const WINDOW: f32 = 8.0;
const DOT: f32 = 10.0;
const POINTER: Rgb = 0x039be5;
/// Length and distance of the dashes of the line through the chart.
const DASH: (f32, f32) = (3.5, 6.0);

/// Identifies a chart, as long as its configuration stays the same.
pub(crate) type Key = Rc<str>;

/// A place in a chart that has been touched.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub chart: Key,
    pub x: f32,
    pub y: f32,
}

/// `index` tells the charts of the same card apart.
pub(crate) fn key(card: &Value, index: usize) -> Key {
    format!("{index}:{card}").into()
}

/// Hides the entry of a legend, or shows it again.
pub(crate) fn toggle(hidden: &mut BTreeSet<String>, id: &str) {
    if !hidden.remove(id) {
        hidden.insert(id.to_string());
    }
}

/// Shows only this entry, or all of them if that is already so.
pub(crate) fn solo(hidden: &mut BTreeSet<String>, id: &str, all: &[String]) {
    let others: BTreeSet<String> = all.iter().filter(|other| *other != id).cloned().collect();
    // This does not open or close the legend.
    let more = hidden.take(MORE);
    *hidden = if *hidden == others { BTreeSet::new() } else { others };
    hidden.extend(more);
}

/// A line of the small window with the values.
pub(crate) struct Line {
    /// Colour of the dot in front of it.
    pub dot: Option<Color>,
    pub text: String,
    pub bold: bool,
    pub centered: bool,
}

impl Line {
    pub fn plain(text: String) -> Self {
        Self { dot: None, text, bold: false, centered: false }
    }

    pub fn title(text: String) -> Self {
        Self { dot: None, text, bold: true, centered: true }
    }

    pub fn dot(color: Color, text: String) -> Self {
        Self { dot: Some(color), text, bold: false, centered: false }
    }

    fn face(&self) -> Face {
        if self.bold { Face::Bold } else { Face::Regular }
    }

    fn indent(&self) -> f32 {
        if self.dot.is_some() { DOT + 7.0 } else { 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Place {
    /// Beside the touch, near the top of the chart.
    Top,
    /// Beside the touch, at the same height.
    Level,
    /// Below or above the touch. It may be larger than the chart.
    Free,
}

/// The upper left corner of a window of this size.
fn corner(chart: Rect, at: (f32, f32), size: (f32, f32), place: Place, window: f32) -> (f32, f32) {
    let ((x, y), (w, h)) = (at, size);
    if place == Place::Free {
        let left = if x + FREE + w + 2.0 > chart.w { x - FREE - w } else { x + FREE };
        let top = if y + FREE + h > chart.h { y - FREE - h } else { y + FREE };
        let left = (chart.x + left + MARGIN).min(window - WINDOW - w).max(WINDOW);
        return (left, (chart.y + top).max(WINDOW));
    }
    let mut left = x + ASIDE;
    if left + w > chart.w {
        left = x - ASIDE - w;
    }
    let left = left.min(chart.w - w).max(0.0);
    let top = if place == Place::Top { 10.0 } else { y - h / 2.0 };
    (chart.x + left + MARGIN, chart.y + top.min(chart.h - h).max(0.0))
}

/// The time of the points that are nearest to `at`. Of two that are equally
/// near, it is the earlier one.
pub(crate) fn nearest(times: impl Iterator<Item = f64>, at: f64) -> Option<f64> {
    times.min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()).then(a.total_cmp(b)))
}

/// A broken line from the top to the bottom of a chart.
pub(crate) fn pointer(canvas: &mut Canvas, x: f32, top: f32, bottom: f32) {
    let mut path = String::new();
    let mut y = top;
    while y < bottom {
        let _ = write!(path, "M {x:.1} {y:.1} V {:.1} ", (y + DASH.0).min(bottom));
        y += DASH.1;
    }
    canvas.stroke(path, rgb(POINTER), 1.0);
}

/// A round point of a line.
pub(crate) fn point(canvas: &mut Canvas, x: f32, y: f32, size: f32, color: Color) {
    let r = size / 2.0;
    canvas.fill(block(x - r, y - r, size, size, r, r), color);
}

pub(crate) fn quiet() -> Actions {
    Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() }
}

/// The values at a place of a chart.
pub(crate) struct Tip {
    pub place: Place,
    /// What is drawn into the chart, seen from its corner.
    pub marks: Canvas,
    pub lines: Vec<Line>,
}

impl Builder<'_> {
    /// Where a chart has been touched, seen from its corner.
    pub(crate) fn probed(&self, chart: &Key) -> Option<(f32, f32)> {
        self.context.store.probe.as_ref().filter(|p| p.chart == *chart).map(|p| (p.x, p.y))
    }

    /// Lets a chart be touched, and shows the values at the place where it was.
    pub(crate) fn probe(&mut self, chart: &Key, area: Rect, tip: Option<Tip>) {
        self.push(Kind::Probe, area, |_| {}, Actions { press: Some(Press::Probe(chart.clone())), ..quiet() });
        self.show_tip(chart, area, tip);
    }

    pub(crate) fn show_tip(&mut self, chart: &Key, area: Rect, tip: Option<Tip>) {
        if let (Some(at), Some(tip)) = (self.probed(chart), tip) {
            // The window is placed as if the page were not turned around yet.
            let (area, at) = if self.mirrored() { (self.steadied(area), (area.w - at.0, at.1)) } else { (area, at) };
            self.tip(area, at, tip);
        }
    }

    pub(crate) fn is_hidden(&self, chart: &Key, id: &str) -> bool {
        self.context.store.hidden.get(chart).is_some_and(|h| h.contains(id))
    }

    /// Shows a small window with values, above everything else.
    fn tip(&mut self, chart: Rect, at: (f32, f32), Tip { place, mut marks, lines }: Tip) {
        if lines.is_empty() {
            return;
        }
        let palette = self.palette;
        let window = self.context.width;
        let room = if place == Place::Free { window - 2.0 * WINDOW } else { chart.w } - 2.0 * EDGE;
        let texts: Vec<String> = lines.iter().map(|l| fit_styled(&l.text, FONT, l.face(), room - l.indent())).collect();
        let widths: Vec<f32> = lines.iter().zip(&texts).map(|(l, text)| styled_width(text, FONT, l.face())).collect();
        let inner = lines.iter().zip(&widths).map(|(l, w)| l.indent() + w).fold(0.0, f32::max).ceil();
        let (w, h) = (inner + 2.0 * EDGE, LINE * lines.len() as f32 + 2.0 * EDGE);
        let (x, y) = corner(chart, at, (w, h), place, window);

        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, w, h, 4.0, 4.0), palette.card);
        canvas.stroke(block(0.5, 0.5, w - 1.0, h - 1.0, 3.5, 3.5), palette.divider, 1.0);
        for (index, ((line, text), width)) in lines.iter().zip(&texts).zip(&widths).enumerate() {
            let middle = EDGE + LINE * (index as f32 + 0.5);
            if let Some(color) = line.dot {
                point(&mut canvas, EDGE + DOT / 2.0, middle, DOT, color);
            }
            let left = if line.centered { EDGE + (inner - width) / 2.0 } else { EDGE + line.indent() };
            canvas.styled(text, left, middle, FONT, palette.text, line.face());
        }
        marks.keep(Default::default(), Rect { x: 0.0, ..chart });
        self.tips.push((chart, marks));
        self.tips.push((Rect { x, y, w, h }, canvas));
    }

    /// Moves the windows with values above the page.
    pub(crate) fn raise_tips(&mut self) {
        for (area, canvas) in std::mem::take(&mut self.tips) {
            self.canvas(area, canvas, false, 0.0, quiet());
            self.rise();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_stay_beside_the_touch() {
        let chart = Rect { x: 100.0, y: 50.0, w: 400.0, h: 200.0 };
        let at = |x, y, place| corner(chart, (x, y), (150.0, 60.0), place, 600.0);
        assert_eq!(at(50.0, 100.0, Place::Top), (100.0 + 62.0 + 3.0, 60.0));
        // At the right there is no room.
        assert_eq!(at(300.0, 100.0, Place::Top), (100.0 + 138.0 + 3.0, 60.0));
        assert_eq!(at(50.0, 5.0, Place::Level).1, 50.0);
        assert_eq!(at(50.0, 195.0, Place::Level).1, 190.0);
        // Above, if there is no room below.
        assert_eq!(at(50.0, 100.0, Place::Free), (173.0, 170.0));
        assert_eq!(at(50.0, 150.0, Place::Free), (173.0, 120.0));
        // Never outside of the window.
        assert_eq!(corner(chart, (100.0, 0.0), (590.0, 60.0), Place::Free, 600.0).0, WINDOW);
    }

    #[test]
    fn a_long_press_shows_one_entry_or_all() {
        let all = ["a", "b", "c"].map(String::from);
        let mut hidden = BTreeSet::new();
        toggle(&mut hidden, "b");
        assert!(hidden.contains("b"));
        solo(&mut hidden, "b", &all);
        assert_eq!(hidden, BTreeSet::from(["a".to_string(), "c".to_string()]));
        solo(&mut hidden, "b", &all);
        assert!(hidden.is_empty());
        // An open legend stays open.
        toggle(&mut hidden, MORE);
        solo(&mut hidden, "b", &all);
        assert_eq!(hidden.len(), 3);
        solo(&mut hidden, "b", &all);
        assert_eq!(hidden, BTreeSet::from([MORE.to_string()]));
    }

    #[test]
    fn the_nearest_time_is_found() {
        assert_eq!(nearest([1.0, 4.0, 9.0].into_iter(), 6.0), Some(4.0));
        assert_eq!(nearest([1.0, 3.0].into_iter(), 2.0), Some(1.0));
        assert_eq!(nearest(std::iter::empty(), 2.0), None);
    }
}
