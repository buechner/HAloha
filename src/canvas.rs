//! Shapes and texts at fixed positions, for cards that are drawings.

use crate::color::Rgb;
use crate::letters;
use crate::features::Press;
use crate::grid::Rect;
use crate::mirror::Kept;
use crate::{Hit, Label, Picture, Shades, Shape};
use slint::Color;
use std::fmt::Write;
use std::hash::{DefaultHasher, Hasher};
use std::sync::LazyLock;

/// Colours of the default themes of the Home Assistant frontend.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Color,
    pub card: Color,
    pub text: Color,
    pub secondary: Color,
    pub divider: Color,
    pub disabled: Color,
    /// Around menus and between columns of features.
    pub line: Color,
    /// Empty part of the slider of a light card.
    pub track: Color,
    /// Text on a light button, and the button.
    pub accent: Color,
    pub accent_back: Color,
    /// The same for something dangerous.
    pub danger: Color,
    pub danger_back: Color,
    /// Head of a table, and of a small window.
    pub head: Color,
    pub popover_head: Color,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let pick = |a: Rgb, b: Rgb| rgb(if dark { a } else { b });
        Self {
            background: pick(0x111111, 0xfafafa),
            card: pick(0x1c1c1c, 0xffffff),
            text: pick(0xe1e1e1, 0x141414),
            secondary: pick(0x9b9b9b, 0x5e5e5e),
            divider: if dark { Color::from_argb_u8(0x1f, 0xe1, 0xe1, 0xe1) } else { Color::from_argb_u8(0x1f, 0, 0, 0) },
            disabled: pick(0x464646, 0xbdbdbd),
            line: pick(0x5e5e5e, 0xcccccc),
            track: pick(0x6e6e6e, 0xc2c2c2),
            accent: pick(0x37c8fd, 0x009ac7),
            accent_back: pick(0x002e3e, 0xdff3fc),
            danger: pick(0xf3676c, 0xb30532),
            danger_back: pick(0x3e0913, 0xffdedc),
            head: pick(0x272727, 0xf5f5f5),
            popover_head: pick(0x282828, 0xe5e5e5),
        }
    }
}

pub fn rgb(value: Rgb) -> Color {
    Color::from_argb_encoded(0xff00_0000 | value)
}

/// The bundled fonts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Face {
    Regular,
    Medium,
    Bold,
    Italic,
    BoldItalic,
    Mono,
    Light,
}

static FACES: LazyLock<[ttf_parser::Face; 7]> = LazyLock::new(|| {
    let fonts: [&'static [u8]; 7] = [
        include_bytes!("../assets/fonts/Roboto-Regular.ttf"),
        include_bytes!("../assets/fonts/Roboto-Medium.ttf"),
        include_bytes!("../assets/fonts/Roboto-Bold.ttf"),
        include_bytes!("../assets/fonts/Roboto-Italic.ttf"),
        include_bytes!("../assets/fonts/Roboto-BoldItalic.ttf"),
        include_bytes!("../assets/fonts/RobotoMono-Regular.ttf"),
        include_bytes!("../assets/fonts/Roboto-Light.ttf"),
    ];
    fonts.map(|data| ttf_parser::Face::parse(data, 0).expect("bundled font"))
});

/// Whether the bundled fonts have a letter.
pub(crate) fn is_bundled(letter: char) -> bool {
    FACES[Face::Regular as usize].glyph_index(letter).is_some()
}

pub fn styled_width(text: &str, size: f32, face: Face) -> f32 {
    if letters::foreign(text) {
        return letters::width(text, size, face);
    }
    let face = &FACES[face as usize];
    let em = f32::from(face.units_per_em());
    let units: f32 = text
        .chars()
        .map(|c| match face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)) {
            Some(advance) => f32::from(advance),
            // Joiners and variants of emoji take no space, emoji are wide.
            None if matches!(c, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}') => 0.0,
            None if c >= '\u{2600}' => em,
            None => 0.54 * em,
        })
        .sum();
    units * size / em
}

/// Space of a line of Roboto above and below its baseline. Browsers round both.
pub(crate) fn line_space(size: f32) -> (f32, f32) {
    ((0.9277 * size).round(), (0.2441 * size).round())
}

pub fn text_width(text: &str, size: f32, medium: bool) -> f32 {
    styled_width(text, size, if medium { Face::Medium } else { Face::Regular })
}

/// Breaks a text into lines at its spaces. A longer word sticks out.
pub fn wrap(text: &str, size: f32, width: f32) -> Vec<String> {
    wrap_styled(text, size, width, Face::Regular)
}

pub fn wrap_styled(text: &str, size: f32, width: f32, face: Face) -> Vec<String> {
    if letters::foreign(text) {
        return letters::wrap(text, width, |line| styled_width(line, size, face));
    }
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if styled_width(&longer, size, face) <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(word.to_string());
    }
    lines
}

/// Shortens a text that does not fit.
pub fn fit(text: &str, size: f32, medium: bool, width: f32) -> String {
    fit_styled(text, size, if medium { Face::Medium } else { Face::Regular }, width)
}

pub fn fit_styled(text: &str, size: f32, face: Face, width: f32) -> String {
    if styled_width(text, size, face) <= width {
        return text.to_string();
    }
    let room = width - styled_width("…", size, face);
    let short = letters::start(text, |short| styled_width(short, size, face) <= room);
    format!("{}…", short.trim_end())
}

fn shape(commands: String, area: Option<Rect>) -> Shape {
    let Rect { x, y, w, h } = area.unwrap_or_default();
    Shape { commands: commands.into(), x, y, w, h, ..Default::default() }
}

/// Takes a number from the start of what is left of a path.
pub(crate) fn number(rest: &mut &str) -> Option<f32> {
    *rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    let sign = usize::from(rest.starts_with('-'));
    let end = rest[sign..].find(|c: char| !c.is_ascii_digit() && c != '.').map_or(rest.len(), |at| at + sign);
    let (value, left) = rest.split_at(end);
    *rest = left;
    value.parse().ok()
}

/// The area that a path needs, in whole pixels. Slint fills all of the area of a
/// path, so that a small one draws faster. `None` if there is a command that
/// this does not know.
fn bounds(commands: &str, around: f32) -> Option<Rect> {
    let mut rest = commands;
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut start = (x, y);
    let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    let mut command = 'M';
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(next) = rest.chars().next() else { break };
        if next.is_ascii_alphabetic() {
            command = next;
            rest = &rest[1..];
        }
        let (dx, dy) = if command.is_ascii_lowercase() { (x, y) } else { (0.0, 0.0) };
        let mut reach = |x: f32, y: f32| {
            low = (low.0.min(x), low.1.min(y));
            high = (high.0.max(x), high.1.max(y));
        };
        match command.to_ascii_uppercase() {
            'Z' => (x, y) = start,
            'H' => x = number(&mut rest)? + dx,
            'V' => y = number(&mut rest)? + dy,
            kind @ ('M' | 'L' | 'Q' | 'C') => {
                let points = match kind {
                    'C' => 3,
                    'Q' => 2,
                    _ => 1,
                };
                for _ in 0..points {
                    (x, y) = (number(&mut rest)? + dx, number(&mut rest)? + dy);
                    reach(x, y);
                }
                if kind == 'M' {
                    start = (x, y);
                    // More points after the first one are lines.
                    command = if command == 'm' { 'l' } else { 'L' };
                }
            }
            'A' => {
                let mut value = || number(&mut rest);
                let radius = value()?.max(value()?);
                let (_, large, sweep) = (value()?, value()? != 0.0, value()? != 0.0);
                let to = (value()? + dx, value()? + dy);
                // The whole circle is close enough.
                let (across, down) = (to.0 - x, to.1 - y);
                let way = across.hypot(down);
                let radius = radius.max(way / 2.0);
                let off = (radius * radius - way * way / 4.0).max(0.0).sqrt() / way.max(1e-6) * if large == sweep { -1.0 } else { 1.0 };
                let middle = ((x + to.0) / 2.0 - down * off, (y + to.1) / 2.0 + across * off);
                reach(middle.0 - radius, middle.1 - radius);
                reach(middle.0 + radius, middle.1 + radius);
                (x, y) = to;
            }
            _ => return None,
        }
        reach(x, y);
    }
    if low.0 > high.0 {
        return None;
    }
    // One more pixel for soft edges.
    let around = around + 1.0;
    let (left, top) = ((low.0 - around).floor(), (low.1 - around).floor());
    Some(Rect { x: left, y: top, w: (high.0 + around).ceil() - left, h: (high.1 + around).ceil() - top })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Default)]
pub struct Canvas {
    pub shapes: Vec<Shape>,
    pub labels: Vec<Label>,
    pub pictures: Vec<Picture>,
    /// Areas that can be touched, and what they do. Later ones are on top.
    pub hits: Vec<Hit>,
    pub presses: Vec<Press>,
    /// What is only seen in a part of the drawing.
    pub window: Option<Box<(Rect, Canvas)>>,
    /// Parts that are not turned around if the language is written from right to left.
    pub kept: Vec<Kept>,
}

impl Canvas {
    pub fn hit(&mut self, area: Rect, radius: f32, press: Press) {
        self.hits.push(Hit { x: area.x, y: area.y, w: area.w, h: area.h, radius });
        self.presses.push(press);
    }

    /// Cuts off the last text at this width.
    pub fn cut(&mut self, width: f32) {
        if let Some(label) = self.labels.last_mut() {
            label.room = width.max(1.0);
        }
    }

    /// Space between the letters of the last text.
    pub fn space(&mut self, spacing: f32) {
        if let Some(label) = self.labels.last_mut() {
            label.spacing = spacing;
        }
    }

    /// Puts the shapes, texts and pictures of another drawing on top.
    pub fn add(&mut self, other: Canvas) {
        self.shapes.extend(other.shapes);
        self.labels.extend(other.labels);
        self.pictures.extend(other.pictures);
    }

    pub fn stroke(&mut self, commands: String, color: Color, width: f32) {
        let area = bounds(&commands, width);
        self.shapes.push(Shape { stroke: color, stroke_width: width, ..shape(commands, area) });
    }

    pub fn fill(&mut self, commands: String, color: Color) {
        let area = bounds(&commands, 0.0);
        self.shapes.push(Shape { fill: color, ..shape(commands, area) });
    }

    /// Fills a shape with colours that change from the top to the bottom, or draws a line
    /// of this width. The colours are those at the heights `top` and `bottom`, and between them.
    pub fn shade(&mut self, commands: String, line: f32, (top, bottom): (f32, f32), [a, b, c, d, e]: [Color; 5]) {
        let Some(area) = bounds(&commands, line) else { return };
        // The picture of a line is larger by its width.
        let place = |y: f32| (y - area.y + line / 2.0) / (area.h + line);
        let shades = Shades { a, b, c, d, e, from: place(top), to: place(bottom), across: false };
        self.shapes.push(Shape { shades, stroke_width: line, ..shape(commands, Some(area)) });
    }

    /// Fills a shape with colours that change from the left to the right.
    pub fn shade_across(&mut self, commands: String, (left, right): (f32, f32), [a, b, c, d, e]: [Color; 5]) {
        let Some(area) = bounds(&commands, 0.0) else { return };
        let place = |x: f32| (x - area.x) / area.w;
        let shades = Shades { a, b, c, d, e, from: place(left), to: place(right), across: true };
        self.shapes.push(Shape { shades, ..shape(commands, Some(area)) });
    }

    /// `y` is the middle of the line. Returns the width of the text.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, text: &str, x: f32, y: f32, size: f32, color: Color, medium: bool, align: Align) -> f32 {
        let width = text_width(text, size, medium);
        let x = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        self.labels.push(Label { x, y, text: text.into(), size, color, medium, ..Default::default() });
        width
    }

    /// Text at the left end `x` in any of the fonts.
    pub fn styled(&mut self, text: &str, x: f32, y: f32, size: f32, color: Color, face: Face) {
        self.labels.push(Label {
            x,
            y,
            text: text.into(),
            size,
            color,
            medium: face == Face::Medium,
            bold: matches!(face, Face::Bold | Face::BoldItalic),
            italic: matches!(face, Face::Italic | Face::BoldItalic),
            mono: face == Face::Mono,
            light: face == Face::Light,
            ..Default::default()
        });
    }

    /// `x` and `y` are the centre.
    pub fn icon(&mut self, glyph: &str, x: f32, y: f32, size: f32, color: Color) {
        self.labels.push(Label { x: x - size / 2.0, y, text: glyph.into(), size, color, icon: true, ..Default::default() });
    }

    pub fn picture(&mut self, name: &str, x: f32, y: f32, size: f32) {
        self.pictures.push(Picture { name: name.into(), x: x - size / 2.0, y: y - size / 2.0, size, ..Default::default() });
    }

    /// The round picture of a person. The name tells it from other pictures.
    pub fn face(&mut self, name: String, source: slint::Image, x: f32, y: f32, size: f32) {
        self.pictures.push(Picture { name: name.into(), x: x - size / 2.0, y: y - size / 2.0, size, face: true, source });
    }

    /// Identifies the content, because models are compared by address.
    pub fn key(&self) -> String {
        /// Hashes text as it is written, without keeping it.
        struct Hashing(DefaultHasher);
        impl Write for Hashing {
            fn write_str(&mut self, text: &str) -> std::fmt::Result {
                self.0.write(text.as_bytes());
                Ok(())
            }
        }
        let mut out = Hashing(DefaultHasher::new());
        let _ = write!(out, "{:?}{:?}{:?}", self.shapes, self.labels, self.hits);
        // Without the pixels.
        for Picture { name, x, y, size, .. } in &self.pictures {
            let _ = write!(out, "{name:?}{x}/{y}/{size}");
        }
        format!("{:x}", out.0.finish())
    }
}

/// Outlines of a text around the centre `x` and `y`, turned clockwise, because
/// the renderer cannot turn texts.
pub fn turned(text: &str, x: f32, y: f32, size: f32, face: Face, degrees: f32) -> String {
    let font = &FACES[face as usize];
    let scale = size / f32::from(font.units_per_em());
    // The middle of a line is between the highest and the lowest letters.
    let base = f32::from(font.ascender() + font.descender()) / 2.0;
    let left = -styled_width(text, size, face) / 2.0 / scale;
    let mut outline = Outline { path: String::new(), turn: degrees.to_radians().sin_cos(), scale, center: (x, y), left, base };
    for glyph in text.chars().filter_map(|c| font.glyph_index(c)) {
        font.outline_glyph(glyph, &mut outline);
        outline.left += f32::from(font.glyph_hor_advance(glyph).unwrap_or(0));
    }
    outline.path
}

/// Writes the outline of letters, in units of the font, as a path.
struct Outline {
    path: String,
    /// Sine and cosine of the angle.
    turn: (f32, f32),
    scale: f32,
    center: (f32, f32),
    left: f32,
    base: f32,
}

impl Outline {
    fn add(&mut self, command: char, points: &[(f32, f32)]) {
        let _ = write!(self.path, "{command}");
        for (x, y) in points {
            let (x, y) = ((x + self.left) * self.scale, (self.base - y) * self.scale);
            let (sin, cos) = self.turn;
            let _ = write!(self.path, " {:.2} {:.2}", self.center.0 + x * cos - y * sin, self.center.1 + x * sin + y * cos);
        }
        self.path.push(' ');
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add('M', &[(x, y)]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add('L', &[(x, y)]);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add('Q', &[(x1, y1), (x, y)]);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.add('C', &[(x1, y1), (x2, y2), (x, y)]);
    }

    fn close(&mut self) {
        self.path.push_str("Z ");
    }
}

/// A rectangle whose lower corners at the left and right are round.
pub fn bar(x: f32, y: f32, w: f32, h: f32, corners: [f32; 2]) -> String {
    let (right, bottom, [l, r]) = (x + w, y + h, corners.map(|c| c.min(h)));
    format!(
        "M {x:.2} {y:.2} H {right:.2} V {:.2} Q {right:.2} {bottom:.2} {:.2} {bottom:.2} H {:.2} Q {x:.2} {bottom:.2} {x:.2} {:.2} Z",
        bottom - r, right - r, x + l, bottom - l
    )
}

/// A rectangle whose corners are round at the left, at the right, or both.
pub fn block(x: f32, y: f32, w: f32, h: f32, left: f32, right: f32) -> String {
    let (r, b) = (x + w, y + h);
    let (left, right) = (left.min(h / 2.0).min(w / 2.0), right.min(h / 2.0).min(w / 2.0));
    let mut out = format!("M {:.2} {y:.2} H {:.2}", x + left, r - right);
    if right > 0.0 {
        let _ = write!(out, " A {right:.2} {right:.2} 0 0 1 {r:.2} {:.2} V {:.2} A {right:.2} {right:.2} 0 0 1 {:.2} {b:.2}", y + right, b - right, r - right);
    } else {
        let _ = write!(out, " V {b:.2}");
    }
    let _ = write!(out, " H {:.2}", x + left);
    if left > 0.0 {
        let _ = write!(out, " A {left:.2} {left:.2} 0 0 1 {x:.2} {:.2} V {:.2} A {left:.2} {left:.2} 0 0 1 {:.2} {y:.2}", b - left, y + left, x + left);
    }
    out + " Z"
}

/// Part of a circle, clockwise. Degrees start at the right, so 180 is left.
pub fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> String {
    let point = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        (cx + r * cos, cy + r * sin)
    };
    let (x, y) = point(from);
    let mut out = format!("M {x:.2} {y:.2}");
    // Long curves would get uneven edges, so the arc consists of short ones.
    let steps = ((to - from) / 20.0).ceil().max(1.0) as u32;
    for step in 1..=steps {
        let (x, y) = point(from + (to - from) * step as f32 / steps as f32);
        let _ = write!(out, " A {r:.2} {r:.2} 0 0 1 {x:.2} {y:.2}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_has_the_area_it_needs() {
        let area = |commands: &str, around| bounds(commands, around).map(|r| [r.x, r.y, r.x + r.w, r.y + r.h]);
        assert_eq!(area("M 10 20 L 30.5 5 H 40 v 5 Z", 0.0), Some([9.0, 4.0, 41.0, 21.0]));
        assert_eq!(area("M10,20 C 10 40 20,-5 50 30", 2.0), Some([7.0, -8.0, 53.0, 43.0]));
        // A quarter of a circle around 50, 50 in each direction.
        for (sweep, to) in [(1, "60 50"), (0, "40 50")] {
            assert_eq!(area(&format!("M 50 40 A 10 10 0 0 {sweep} {to}"), 0.0), Some([39.0, 39.0, 61.0, 61.0]));
        }
        assert_eq!(area("M 60 50 A 10 10 0 1 1 50 40", 0.0), Some([39.0, 39.0, 61.0, 61.0]));
        assert_eq!((area("M 1 2 T 3 4", 0.0), area("", 0.0)), (None, None));
    }

    #[test]
    fn measures_and_shortens_text() {
        assert!((text_width("00", 100.0, false) - 112.0).abs() < 2.0);
        assert_eq!(fit("Humidity", 14.0, false, 200.0), "Humidity");
        let short = fit("Outside temperature", 14.0, false, 60.0);
        assert!(short.ends_with('…') && text_width(&short, 14.0, false) <= 60.0);
    }
}
