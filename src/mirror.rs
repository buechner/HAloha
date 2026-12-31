//! Mirrors a view for languages that are written from right to left.
//!
//! Cards are laid out as if all languages were written from left to right. At the end, their
//! drawings and places are turned around, except for what the original leaves as it is, such as
//! charts, clocks and gauges.
//!
//! What stays as it is follows the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Canvas, number};
use crate::cards::Builder;
use crate::grid::Rect;
use crate::{Badge, Item, Kind};
use slint::{Model, ModelRc, SharedString, VecModel};
use std::fmt::Write;
use std::ops::Range;
use unicode_bidi::{BidiInfo, Level};

/// An invisible letter that says that a text starts from the left. Two of them mean that all of it does.
const LEFT_TO_RIGHT: char = '\u{200e}';
pub(crate) const ALL_LEFT_TO_RIGHT: &str = "\u{200e}\u{200e}";
const RIGHT_TO_LEFT: char = '\u{200f}';

/// How much a drawing has had at some moment: shapes, texts, pictures and touch areas.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mark([usize; 4]);

/// A part of a drawing that is not turned around, but only moves together with its area.
#[derive(Debug)]
pub struct Kept {
    parts: [Range<usize>; 4],
    area: (f32, f32),
}

/// A letter that decides about the direction of a text: whether it is one from right to left.
fn direction(letter: char) -> Option<bool> {
    match letter {
        '\u{590}'..='\u{5ff}' | '\u{608}' | '\u{60b}' | '\u{60d}' | '\u{61b}'..='\u{64a}' | '\u{66d}'..='\u{66f}' | '\u{671}'..='\u{6d5}'
        | '\u{6e5}' | '\u{6e6}' | '\u{6ee}' | '\u{6ef}' | '\u{6fa}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'
        | RIGHT_TO_LEFT => Some(true),
        LEFT_TO_RIGHT => Some(false),
        _ if letter.is_alphabetic() => Some(false),
        _ => None,
    }
}

/// Whether the first letter is one from right to left.
pub(crate) fn from_right(text: &str) -> bool {
    text.chars().find_map(direction) == Some(true)
}

/// Whether there are letters from right to left.
pub(crate) fn has_own_letters(text: &str) -> bool {
    text.chars().any(|c| direction(c) == Some(true))
}

/// Renderers take the direction of a text from its first letter. In the original it is that of
/// the page, which only makes a difference if there is more than letters in it.
pub(crate) fn directed(text: &str) -> Option<String> {
    let first = text.chars().find_map(direction);
    let plain = text.starts_with(ALL_LEFT_TO_RIGHT) || text.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '…'));
    (first != Some(true) && !plain).then(|| format!("{RIGHT_TO_LEFT}{text}"))
}

fn direct(text: &mut SharedString) {
    if let Some(better) = directed(text) {
        *text = better.into();
    }
}

/// Turns a path around in a drawing of this width. `None` if there is a command that this does
/// not know.
fn turned(commands: &str, width: f32) -> Option<String> {
    let mut out = String::with_capacity(commands.len() + 16);
    let mut rest = commands;
    let mut command = 'M';
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(next) = rest.chars().next() else { return Some(out) };
        if next.is_ascii_alphabetic() {
            command = next;
            rest = &rest[1..];
        }
        let _ = write!(out, "{command}");
        let across = |x: f32| if command.is_ascii_lowercase() { -x } else { width - x };
        match command.to_ascii_uppercase() {
            'Z' => {}
            'H' => _ = write!(out, " {:.2}", across(number(&mut rest)?)),
            'V' => _ = write!(out, " {:.2}", number(&mut rest)?),
            kind @ ('M' | 'L' | 'Q' | 'C') => {
                for _ in 0..match kind { 'C' => 3, 'Q' => 2, _ => 1 } {
                    let (x, y) = (number(&mut rest)?, number(&mut rest)?);
                    let _ = write!(out, " {:.2} {y:.2}", across(x));
                }
                // More points after the first one are lines.
                if kind == 'M' {
                    command = if command == 'm' { 'l' } else { 'L' };
                }
            }
            'A' => {
                let mut value = || number(&mut rest);
                let (rx, ry, turn, large, sweep) = (value()?, value()?, value()?, value()?, value()?);
                let (x, y) = (value()?, value()?);
                let _ = write!(out, " {rx:.2} {ry:.2} {:.2} {large} {} {:.2} {y:.2}", -turn, 1.0 - sweep, across(x));
            }
            _ => return None,
        }
        out.push(' ');
    }
}

/// The order in which the parts of a line are shown from the left, each with whether it is written
/// from right to left. `None` is something without letters, such as an icon.
pub(crate) fn order(parts: &[Option<&str>], from_right: bool) -> Vec<(usize, Range<usize>, bool)> {
    let line: String = parts.iter().map(|p| p.unwrap_or("\u{fffc}")).collect();
    let bidi = BidiInfo::new(&line, Some(if from_right { Level::rtl() } else { Level::ltr() }));
    let Some(paragraph) = bidi.paragraphs.first() else { return vec![] };
    let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
    let mut starts = vec![0];
    starts.extend(parts.iter().scan(0, |at, p| {
        *at += p.map_or(3, str::len);
        Some(*at)
    }));
    let mut out = vec![];
    for run in runs {
        let back = levels[run.start].is_rtl();
        // The parts of a run, which can start and end within a part.
        let within = |index: usize| {
            let (a, b) = (starts[index].max(run.start), starts[index + 1].min(run.end));
            (a < b).then(|| (index, a - starts[index]..b - starts[index], back))
        };
        let inside = (0..parts.len()).filter_map(within);
        if back { out.extend(inside.rev()) } else { out.extend(inside) }
    }
    out
}

impl Canvas {
    /// The start of a part that is not turned around.
    pub fn mark(&self) -> Mark {
        Mark([self.shapes.len(), self.labels.len(), self.pictures.len(), self.hits.len()])
    }

    /// What has been drawn since then is not turned around. Of `area`, it uses the width.
    pub fn keep(&mut self, Mark(from): Mark, area: Rect) {
        let Mark(to) = self.mark();
        self.kept.push(Kept { parts: std::array::from_fn(|i| from[i]..to[i]), area: (area.x, area.w) });
    }

    /// Where the window is, before the drawing is turned around with it.
    pub(crate) fn window_in(&self, seen: Rect) -> Rect {
        self.kept.first().map_or(seen, |Kept { area: (x, w), .. }| Rect { x: 2.0 * x + w - seen.x - seen.w, ..seen })
    }

    /// Turns it around in this width.
    pub(crate) fn mirror(&mut self, width: f32) {
        let kept = std::mem::take(&mut self.kept);
        // How far something moves that is not turned around.
        let still = |part: usize, index: usize| {
            kept.iter().find(|k| k.parts[part].contains(&index)).map(|k| width - 2.0 * k.area.0 - k.area.1)
        };
        for (index, shape) in self.shapes.iter_mut().enumerate() {
            match still(0, index) {
                // Without an own area the whole drawing would have to move.
                Some(by) if by != 0.0 => {
                    let Some(commands) = turned(&shape.commands, 0.0).and_then(|c| turned(&c, by)) else { continue };
                    shape.commands = commands.into();
                    shape.x += by;
                }
                Some(_) => {}
                None => {
                    let Some(commands) = turned(&shape.commands, width) else { continue };
                    shape.commands = commands.into();
                    if shape.w > 0.0 {
                        shape.x = width - shape.x - shape.w;
                    }
                    let shades = &mut shape.shades;
                    if shades.across {
                        std::mem::swap(&mut shades.a, &mut shades.e);
                        std::mem::swap(&mut shades.b, &mut shades.d);
                        (shades.from, shades.to) = (1.0 - shades.to, 1.0 - shades.from);
                    }
                }
            }
        }
        for (index, label) in self.labels.iter_mut().enumerate() {
            match still(1, index) {
                Some(by) => label.x += by,
                None => {
                    (label.x, label.end) = (width - label.x, true);
                    if !label.icon {
                        direct(&mut label.text);
                    }
                }
            }
        }
        for (index, picture) in self.pictures.iter_mut().enumerate() {
            picture.x = still(2, index).map_or(width - picture.x - picture.size, |by| picture.x + by);
        }
        for (index, hit) in self.hits.iter_mut().enumerate() {
            hit.x = still(3, index).map_or(width - hit.x - hit.w, |by| hit.x + by);
        }
    }
}

impl Builder<'_> {
    /// What this draws is not turned around, but only moves together with its area.
    pub(crate) fn still<T>(&mut self, area: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.steady.replace(self.steady.unwrap_or(area));
        let out = draw(self);
        self.steady = outer;
        out
    }

    /// Whether the view will be turned around.
    pub(crate) fn mirrored(&self) -> bool {
        self.context.store.locale.right_to_left
    }

    /// Where an area is that is not turned around, as if it were.
    pub(crate) fn steadied(&self, area: Rect) -> Rect {
        self.steady.map_or(area, |s| Rect { x: 2.0 * s.x + s.w - area.x - area.w, ..area })
    }

    /// Puts the drawing into place that belongs to an item of this width.
    pub(crate) fn turn(&self, canvas: &mut Canvas, width: f32) {
        if self.mirrored() && self.steady.is_none() {
            canvas.mirror(width);
        }
    }
}

/// Changes the places of items in an area of this width.
pub(crate) fn items(items: &mut [Item], width: f32) {
    for item in items {
        item.x = width - item.x - item.w;
        item.clip_x = width - item.clip_x - item.clip_w;
        if item.slider_w > 0.0 {
            item.slider_x = item.w - item.slider_x - item.slider_w;
        }
        if item.badges.row_count() > 0 {
            let mut badges: Vec<Badge> = item.badges.iter().collect();
            badges.reverse();
            badges.iter_mut().for_each(|b| direct(&mut b.text));
            item.badges = ModelRc::new(VecModel::from(badges));
        }
        // What is being typed must stay as it is.
        let typed = matches!(item.kind, Kind::Input | Kind::TextArea | Kind::Code | Kind::Entry | Kind::Time | Kind::Canvas);
        if !typed {
            direct(&mut item.value);
        }
        if item.kind != Kind::Time {
            direct(&mut item.primary);
            direct(&mut item.secondary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Align, block};
    use slint::Color;

    #[test]
    fn paths_are_turned_around() {
        assert_eq!(turned("M 10 20 h 5 V 30 l -2 1 Z", 100.0).unwrap(), "M 90.00 20.00 h -5.00 V 30.00 l 2.00 1.00 Z ");
        assert_eq!(turned("M 0,0 5,5", 10.0).unwrap(), "M 10.00 0.00 L 5.00 5.00 ");
        // An arc goes the other way round.
        assert_eq!(turned("M 50 40 A 10 10 0 0 1 60 50", 100.0).unwrap(), "M 50.00 40.00 A 10.00 10.00 -0.00 0 0 40.00 50.00 ");
        assert_eq!(turned("M 1 2 T 3 4", 10.0), None);
    }

    #[test]
    fn a_drawing_is_turned_around_except_for_what_stays() {
        let color = Color::default();
        let mut canvas = Canvas::default();
        canvas.fill(block(10.0, 0.0, 20.0, 10.0, 0.0, 0.0), color);
        canvas.text("Name", 10.0, 5.0, 14.0, color, false, Align::Left);
        let start = canvas.mark();
        canvas.fill(block(50.0, 0.0, 10.0, 10.0, 0.0, 0.0), color);
        canvas.text("12", 50.0, 5.0, 14.0, color, false, Align::Left);
        canvas.keep(start, Rect { x: 50.0, y: 0.0, w: 40.0, h: 10.0 });
        canvas.mirror(100.0);
        // One pixel around each shape is for soft edges.
        assert_eq!(canvas.shapes.iter().map(|s| (s.x, s.w)).collect::<Vec<_>>(), [(69.0, 22.0), (9.0, 12.0)]);
        assert!(canvas.shapes[1].commands.starts_with("M 10.00 0.00 H 20.00"), "{}", canvas.shapes[1].commands);
        assert_eq!(canvas.labels.iter().map(|l| (l.x, l.end)).collect::<Vec<_>>(), [(90.0, true), (10.0, false)]);
    }

    #[test]
    fn parts_of_a_line_are_put_in_order() {
        fn shown<'a>(parts: &[Option<&'a str>], from_right: bool) -> Vec<&'a str> {
            let place = |(index, range, _): (usize, Range<usize>, bool)| parts[index].map_or("*", |p| &p[range]);
            order(parts, from_right).into_iter().map(place).collect()
        }
        assert_eq!(shown(&[Some("This is "), Some("bold"), Some(".")], true), [".", "This is ", "bold"]);
        assert_eq!(shown(&[Some("This is "), Some("bold"), Some(".")], false), ["This is ", "bold", "."]);
        assert_eq!(shown(&[None, Some(" "), Some("باب"), Some(" "), Some("open door"), Some("!")], true), ["!", "open door", " ", "باب", " ", "*"]);
        assert_eq!(shown(&[Some("باب 4")], true), ["4", "باب "]);
    }

    #[test]
    fn texts_get_the_direction_of_the_page() {
        assert_eq!(directed("21.4 °C").as_deref(), Some("\u{200f}21.4 °C"));
        assert_eq!((directed("Living room"), directed("القبو 4"), directed("\u{200e}\u{200e}21.4 °C")), (None, None, None));
        // The sign of a number has a mark of its own.
        assert_eq!(directed("\u{200e}-5 °C").as_deref(), Some("\u{200f}\u{200e}-5 °C"));
    }
}
