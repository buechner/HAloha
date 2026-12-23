//! The parts of CSS that people use to place and colour picture elements.

use crate::canvas::{Palette, rgb};
use crate::color;
use serde_json::Value;
use slint::Color;

pub fn color(text: &str, palette: &Palette) -> Option<Color> {
    let text = text.trim().trim_end_matches("!important").trim();
    if let Some(hex) = text.strip_prefix('#') {
        let long: String = if hex.len() <= 4 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
        let value = u32::from_str_radix(&long, 16).ok()?;
        return match long.len() {
            6 => Some(rgb(value)),
            8 => Some(Color::from_argb_encoded(value.rotate_right(8))),
            _ => None,
        };
    }
    if let Some((name, arguments)) = call(text) {
        if name == "var" {
            let (name, fallback) = arguments.split_once(',').map_or((arguments, None), |(n, f)| (n, Some(f)));
            return variable(name.trim(), palette).or_else(|| color(fallback?, palette));
        }
        if !matches!(name, "rgb" | "rgba") {
            return None;
        }
        let parts: Vec<f32> = arguments
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .enumerate()
            .map(|(i, p)| match (p.strip_suffix('%'), i) {
                (Some(p), 3) => p.parse::<f32>().map(|v| v / 100.0),
                (Some(p), _) => p.parse::<f32>().map(|v| v * 2.55),
                (None, _) => p.parse(),
            })
            .collect::<Result<_, _>>()
            .ok()?;
        let channel = |i: usize| parts[i].clamp(0.0, 255.0).round() as u8;
        let alpha = parts.get(3).map_or(255, |a| (a.clamp(0.0, 1.0) * 255.0).round() as u8);
        return (parts.len() >= 3).then(|| Color::from_argb_u8(alpha, channel(0), channel(1), channel(2)));
    }
    Some(match text.to_ascii_lowercase().as_str() {
        "transparent" => Color::default(),
        "white" => rgb(0xffffff),
        "black" => rgb(0x000000),
        "red" => rgb(0xff0000),
        "green" => rgb(0x008000),
        "lime" => rgb(0x00ff00),
        "blue" => rgb(0x0000ff),
        "yellow" => rgb(0xffff00),
        "orange" => rgb(0xffa500),
        "purple" => rgb(0x800080),
        "pink" => rgb(0xffc0cb),
        "magenta" | "fuchsia" => rgb(0xff00ff),
        "cyan" | "aqua" => rgb(0x00ffff),
        "gray" | "grey" => rgb(0x808080),
        "lightgray" | "lightgrey" => rgb(0xd3d3d3),
        "darkgray" | "darkgrey" => rgb(0xa9a9a9),
        "silver" => rgb(0xc0c0c0),
        "gold" => rgb(0xffd700),
        "brown" => rgb(0xa52a2a),
        "navy" => rgb(0x000080),
        "teal" => rgb(0x008080),
        "maroon" => rgb(0x800000),
        "olive" => rgb(0x808000),
        "darkred" => rgb(0x8b0000),
        "darkgreen" => rgb(0x006400),
        "darkblue" => rgb(0x00008b),
        "darkorange" => rgb(0xff8c00),
        "lightblue" => rgb(0xadd8e6),
        "lightgreen" => rgb(0x90ee90),
        "skyblue" => rgb(0x87ceeb),
        "steelblue" => rgb(0x4682b4),
        "tomato" => rgb(0xff6347),
        "coral" => rgb(0xff7f50),
        "crimson" => rgb(0xdc143c),
        _ => return None,
    })
}

/// Colours of the default theme.
fn variable(name: &str, palette: &Palette) -> Option<Color> {
    let name = name.strip_prefix("--")?;
    Some(match name {
        "primary-text-color" | "text-primary-color" => palette.text,
        "secondary-text-color" => palette.secondary,
        "disabled-text-color" | "disabled-color" => palette.disabled,
        "card-background-color" | "ha-card-background" => palette.card,
        "primary-background-color" => palette.background,
        "divider-color" => palette.divider,
        "state-icon-color" => rgb(color::STATE_ICON),
        "error-color" => rgb(0xdb4437),
        "warning-color" => rgb(0xffa600),
        "success-color" => rgb(0x43a047),
        "info-color" => rgb(0x039be5),
        _ => rgb(color::named(name.strip_suffix("-color")?, 0x808080)?),
    })
}

/// Splits a text, but not inside of brackets.
pub(crate) fn split(text: &str, at: impl Fn(char) -> bool) -> Vec<&str> {
    let mut depth = 0;
    text.split(|c: char| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0 && at(c)
    })
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect()
}

/// A linear gradient: its angle, and colours with their positions from 0 to 1.
pub(crate) fn gradient(text: &str, palette: &Palette) -> Option<(f32, Vec<(Color, f32)>)> {
    let ("linear-gradient", arguments) = call(text)? else { return None };
    let mut parts = split(arguments, |c| c == ',');
    let direction = match *parts.first()? {
        "to top" => Some(0.0),
        "to top right" | "to right top" => Some(45.0),
        "to right" => Some(90.0),
        "to bottom right" | "to right bottom" => Some(135.0),
        "to bottom" => Some(180.0),
        "to bottom left" | "to left bottom" => Some(225.0),
        "to left" => Some(270.0),
        "to top left" | "to left top" => Some(315.0),
        other => other.strip_suffix("deg").and_then(|d| d.parse().ok()),
    };
    if direction.is_some() {
        parts.remove(0);
    }
    let last = parts.len().checked_sub(1)?.max(1) as f32;
    let stops: Option<Vec<_>> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            let words = split(part, char::is_whitespace);
            let position = words.get(1).and_then(|p| p.strip_suffix('%')?.parse::<f32>().ok()).map_or(i as f32 / last, |p| p / 100.0);
            Some((color(words[0], palette)?, position))
        })
        .collect();
    Some((direction.unwrap_or(180.0), stops?))
}

/// Splits `name(arguments)`.
fn call(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.split_once('(')?;
    Some((name.trim(), rest.trim_end().strip_suffix(')')?))
}

/// All `name(arguments)` in a list such as a filter.
fn calls(text: &str) -> Vec<(&str, &str)> {
    text.split_inclusive(')').filter_map(|part| call(part.trim())).collect()
}

/// A length in pixels. `whole` is what 100 % means.
pub(crate) fn length(text: &str, whole: f32, font: f32) -> Option<f32> {
    let text = text.trim();
    let split = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f32 = number.parse().ok()?;
    match unit.trim() {
        "" | "px" => Some(number),
        "%" => Some(number / 100.0 * whole),
        "em" => Some(number * font),
        "rem" => Some(number * 14.0),
        "pt" => Some(number * 4.0 / 3.0),
        _ => None,
    }
}

/// Where and how an element of a picture is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub top: Option<f32>,
    pub bottom: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Movement as a share of the own size, and in pixels.
    pub shift: ((f32, f32), (f32, f32)),
    pub scale: f32,
    pub color: Option<Color>,
    pub background: Option<Color>,
    pub font: f32,
    pub icon: Option<f32>,
    pub padding: Option<f32>,
    pub radius: f32,
    pub opacity: f32,
    pub bold: bool,
    pub hidden: bool,
    pub filter: String,
}

impl Style {
    /// `area` is the size of the picture.
    pub fn new(style: &Value, area: (f32, f32), palette: &Palette) -> Self {
        let text = |key: &str| {
            let value = &style[key];
            value.as_str().map(str::to_string).or_else(|| value.as_f64().map(|n| n.to_string()))
        };
        let font = text("font-size")
            .and_then(|t| match t.trim() {
                "small" => Some(13.0),
                "medium" => Some(16.0),
                "large" => Some(18.0),
                "x-large" => Some(24.0),
                "xx-large" => Some(32.0),
                other => length(other, 14.0, 14.0),
            })
            .unwrap_or(14.0);
        let size = |key: &str, whole: f32| text(key).and_then(|t| length(&t, whole, font));
        let mut shift = ((-0.5, -0.5), (0.0, 0.0));
        let mut scale = 1.0;
        if let Some(transform) = text("transform") {
            shift = ((0.0, 0.0), (0.0, 0.0));
            for (name, arguments) in calls(&transform) {
                let list: Vec<&str> = arguments.split(',').map(str::trim).collect();
                // Percentages depend on the size of the element.
                let part = |i: usize| -> (f32, f32) {
                    let Some(t) = list.get(i) else { return (0.0, 0.0) };
                    match t.strip_suffix('%') {
                        Some(p) => (p.parse::<f32>().unwrap_or(0.0) / 100.0, 0.0),
                        None => (0.0, length(t, 0.0, font).unwrap_or(0.0)),
                    }
                };
                match name {
                    "translate" | "translateX" => {
                        let (x, y) = (part(0), if name == "translate" { part(1) } else { (0.0, 0.0) });
                        shift.0.0 += x.0;
                        shift.1.0 += x.1;
                        shift.0.1 += y.0;
                        shift.1.1 += y.1;
                    }
                    "translateY" => {
                        shift.0.1 += part(0).0;
                        shift.1.1 += part(0).1;
                    }
                    "scale" => scale *= list[0].parse::<f32>().unwrap_or(1.0).abs(),
                    _ => {}
                }
            }
        }
        let paint = |key: &str| text(key).and_then(|t| color(&t, palette));
        Self {
            left: size("left", area.0),
            right: size("right", area.0),
            top: size("top", area.1),
            bottom: size("bottom", area.1),
            width: size("width", area.0),
            height: size("height", area.1),
            shift,
            scale,
            color: paint("color"),
            background: paint("background-color").or_else(|| paint("background")),
            font,
            icon: size("--mdc-icon-size", 24.0),
            padding: text("padding").and_then(|t| length(t.split(' ').next()?, area.0, font)),
            radius: size("border-radius", 100.0).unwrap_or(0.0),
            opacity: text("opacity")
                .and_then(|t| t.strip_suffix('%').map_or_else(|| t.parse().ok(), |p| p.parse::<f32>().ok().map(|p| p / 100.0)))
                .unwrap_or(1.0f32)
                .clamp(0.0, 1.0),
            bold: matches!(text("font-weight").as_deref(), Some("bold" | "bolder" | "500" | "600" | "700" | "800" | "900")),
            hidden: text("display").as_deref() == Some("none") || text("visibility").as_deref() == Some("hidden"),
            filter: text("filter").unwrap_or_default(),
        }
    }

    /// Position of an element of this size, relative to the picture.
    pub fn place(&self, (w, h): (f32, f32), area: (f32, f32)) -> (f32, f32) {
        let x = self.left.or(self.right.map(|r| area.0 - r - w)).unwrap_or(0.0);
        // Without a position it would follow after the picture.
        let y = self.top.or(self.bottom.map(|b| area.1 - b - h)).unwrap_or(area.1);
        (x + self.shift.0.0 * w + self.shift.1.0, y + self.shift.0.1 * h + self.shift.1.1)
    }
}

/// Height of a picture divided by its width, from `16:9`, `16x9`, `1.78` or `56%`.
pub fn aspect_ratio(value: &Value) -> Option<f32> {
    let text = value.as_str()?.trim();
    let positive = |v: f32| (v.is_finite() && v > 0.0).then_some(v);
    if let Some(percent) = text.strip_suffix('%') {
        return positive(percent.trim().parse::<f32>().ok()? / 100.0);
    }
    let mut parts = text.split(['x', ':']).map(|p| p.trim().parse::<f32>());
    let width = parts.next()?.ok()?;
    let height = parts.next().unwrap_or(Ok(1.0)).ok()?;
    if parts.next().is_some() { None } else { positive(height / width) }
}

/// A CSS filter for RGBA pixels. Blur and shadows are left out.
pub fn filter(filter: &str) -> impl Fn([u8; 4]) -> [u8; 4] {
    enum Step {
        Matrix([[f32; 3]; 3]),
        Linear(f32, f32),
        Alpha(f32),
    }
    let mut steps = vec![];
    for (name, argument) in calls(filter) {
        let argument = argument.trim();
        let amount = match argument.strip_suffix('%') {
            Some(p) => p.trim().parse::<f32>().map(|p| p / 100.0),
            None if argument.is_empty() => Ok(1.0),
            None => argument.parse(),
        };
        let amount = amount.unwrap_or(1.0).max(0.0);
        // Mixes the identity with a full effect.
        let mix = |full: [[f32; 3]; 3], share: f32| {
            let mut out = full;
            for (r, row) in out.iter_mut().enumerate() {
                for (c, v) in row.iter_mut().enumerate() {
                    *v = *v * share + if r == c { 1.0 - share } else { 0.0 };
                }
            }
            Step::Matrix(out)
        };
        const GREY: [[f32; 3]; 3] = [[0.2126, 0.7152, 0.0722]; 3];
        steps.push(match name {
            "grayscale" => mix(GREY, amount.min(1.0)),
            "saturate" => mix([[0.213, 0.715, 0.072]; 3], 1.0 - amount),
            "sepia" => mix([[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]], amount.min(1.0)),
            "brightness" => Step::Linear(amount, 0.0),
            "contrast" => Step::Linear(amount, 0.5 - 0.5 * amount),
            "invert" => Step::Linear(1.0 - 2.0 * amount.min(1.0), amount.min(1.0)),
            "opacity" => Step::Alpha(amount.min(1.0)),
            "hue-rotate" => {
                let number = |suffix: &str| argument.strip_suffix(suffix).and_then(|n| n.trim().parse::<f32>().ok());
                let angle = number("deg")
                    .map(f32::to_radians)
                    .or_else(|| number("turn").map(|t| t * std::f32::consts::TAU))
                    .or_else(|| number("rad"))
                    .unwrap_or(0.0);
                let (s, c) = angle.sin_cos();
                Step::Matrix([
                    [0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928],
                    [0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283],
                    [0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072],
                ])
            }
            _ => continue,
        });
    }
    move |mut pixel| {
        let mut v = [0, 1, 2].map(|i| f32::from(pixel[i]) / 255.0);
        for step in &steps {
            match step {
                Step::Matrix(m) => v = m.map(|row| (row[0] * v[0] + row[1] * v[1] + row[2] * v[2]).clamp(0.0, 1.0)),
                Step::Linear(slope, offset) => v = v.map(|x| (x * slope + offset).clamp(0.0, 1.0)),
                Step::Alpha(share) => pixel[3] = (f32::from(pixel[3]) * share).round() as u8,
            }
        }
        for i in 0..3 {
            pixel[i] = (v[i] * 255.0).round() as u8;
        }
        pixel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_colors() {
        let palette = Palette::new(true);
        let read = |t: &str| color(t, &palette).map(|c| c.as_argb_encoded());
        assert_eq!(read("#f00"), Some(0xffff0000));
        assert_eq!(read("#11223344"), Some(0x44112233));
        assert_eq!(read("rgba(255, 0, 0, 0.5)"), Some(0x80ff0000));
        assert_eq!(read("rgb(1 2 3 / 50%)"), Some(0x80010203));
        assert_eq!(read("var(--red-color)"), Some(0xfff44336));
        assert_eq!(read("var(--my-own, white)"), Some(0xffffffff));
        assert_eq!(read("var(--my-own)"), None);
        assert_eq!(read("nonsense"), None);
    }

    #[test]
    fn places_elements() {
        let palette = Palette::new(true);
        let area = (400.0, 200.0);
        let place = |style: Value| Style::new(&style, area, &palette).place((40.0, 20.0), area);
        // Elements are centred on their position unless a transform says otherwise.
        assert_eq!(place(json!({"left": "50%", "top": "25%"})), (180.0, 40.0));
        assert_eq!(place(json!({"left": "10px", "top": 0, "transform": "none"})), (10.0, 0.0));
        assert_eq!(place(json!({"right": "0", "bottom": "0", "transform": "translate(0, -10px)"})), (360.0, 170.0));
        let style = Style::new(&json!({"transform": "translate(-50%, -50%) scale(2)", "font-size": "2em", "opacity": "40%"}), area, &palette);
        assert_eq!((style.scale, style.font, style.opacity), (2.0, 28.0, 0.4));
    }

    #[test]
    fn reads_aspect_ratios() {
        for (text, ratio) in [("16:9", 0.5625), ("16x9", 0.5625), ("2", 0.5), ("50%", 0.5)] {
            assert_eq!(aspect_ratio(&json!(text)), Some(ratio), "{text}");
        }
        for bad in [json!("0:1"), json!("a"), json!("1:2:3"), json!(969), Value::Null] {
            assert_eq!(aspect_ratio(&bad), None, "{bad}");
        }
    }

    #[test]
    fn filters_pixels() {
        let filtered = |text: &str, pixel: [u8; 4]| filter(text)(pixel);
        assert_eq!(filtered("grayscale(100%)", [255, 0, 0, 255]), [54, 54, 54, 255]);
        assert_eq!(filtered("brightness(50%) opacity(0.5)", [200, 100, 0, 255]), [100, 50, 0, 128]);
        assert_eq!(filtered("invert(1)", [255, 0, 10, 255]), [0, 255, 245, 255]);
        assert_eq!(filtered("hue-rotate(360deg) saturate(1) contrast(100%) blur(5px)", [10, 20, 30, 40]), [10, 20, 30, 40]);
    }
}
