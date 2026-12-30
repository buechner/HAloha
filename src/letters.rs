//! Texts with letters that the bundled fonts do not have, such as Chinese, Hindi or Arabic.
//!
//! The system has fonts for them, as in a browser. Letters can change their form next to each
//! other, and not every script has spaces between words. So these texts are measured and
//! broken into lines by the same code that draws them. All others never get here.

use crate::canvas::{Face, is_bundled};
use crate::texts;
use parley::style::{FontFamily, FontFamilyName, FontStyle, FontWeight, GenericFamily};
use parley::{FontContext, Layout, LayoutContext, StyleProperty};
use std::cell::RefCell;
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

/// Texts are measured in this size, and then scaled.
const SIZE: f32 = 100.0;
/// More widths than a page needs. Beyond that, all are forgotten.
const KNOWN: usize = 4000;

struct Measure {
    fonts: FontContext,
    layouts: LayoutContext<()>,
    widths: HashMap<(u8, String), f32>,
}

impl Measure {
    fn new() -> Self {
        // The window uses these fonts, too. Tests have none.
        #[cfg(not(test))]
        let fonts = FontContext { collection: slint::fontique_012::shared_collection(), ..Default::default() };
        #[cfg(test)]
        let fonts = FontContext::new();
        Self { fonts, layouts: LayoutContext::new(), widths: HashMap::new() }
    }

    fn layout(&mut self, text: &str, face: Face, width: Option<f32>) -> Layout<()> {
        let mut builder = self.layouts.ranged_builder(&mut self.fonts, text, 1.0, false);
        let family = if face == Face::Mono { "Roboto Mono" } else { "Roboto" };
        // The same order as in Slint.
        let families = [FontFamilyName::named(family), GenericFamily::SystemUi.into(), GenericFamily::SansSerif.into()];
        builder.push_default(FontFamily::List(families.as_slice().into()));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(match face {
            Face::Light => 300.0,
            Face::Medium => 500.0,
            Face::Bold | Face::BoldItalic => 700.0,
            _ => 400.0,
        })));
        let slanted = matches!(face, Face::Italic | Face::BoldItalic);
        builder.push_default(StyleProperty::FontStyle(if slanted { FontStyle::Italic } else { FontStyle::Normal }));
        builder.push_default(StyleProperty::FontSize(SIZE));
        let mut layout = builder.build(text);
        layout.break_all_lines(width);
        layout
    }

    fn has_letters(&mut self, text: &str) -> bool {
        let layout = self.layout(text, Face::Regular, None);
        // Letters without a font have the number zero.
        let mut runs = layout.lines().flat_map(|line| line.runs().collect::<Vec<_>>());
        !runs.any(|run| run.clusters().any(|cluster| cluster.glyphs().any(|glyph| glyph.id == 0)))
    }
}

thread_local! {
    static MEASURE: RefCell<Option<Measure>> = const { RefCell::new(None) };
}

fn measure<T>(run: impl FnOnce(&mut Measure) -> T) -> T {
    MEASURE.with_borrow_mut(|m| run(m.get_or_insert_with(Measure::new)))
}

/// Whether a text needs this module. Emoji and icons do not.
pub(crate) fn foreign(text: &str) -> bool {
    text.chars().any(|c| c >= '\u{530}' && c.is_alphanumeric() && !is_bundled(c))
}

pub(crate) fn width(text: &str, size: f32, face: Face) -> f32 {
    let wide = measure(|m| {
        let key = (face as u8, text.to_string());
        if let Some(width) = m.widths.get(&key) {
            return *width;
        }
        if m.widths.len() >= KNOWN {
            m.widths.clear();
        }
        let width = m.layout(text, face, None).full_width();
        m.widths.insert(key, width);
        width
    });
    wide * size / SIZE
}

/// The parts between which a line can end. Spaces belong to the part before them.
pub(crate) fn parts(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return vec![];
    }
    let layout = measure(|m| m.layout(text, Face::Regular, Some(0.0)));
    let mut out: Vec<&str> = layout.lines().map(|l| &text[l.text_range()]).filter(|p| !p.is_empty()).collect();
    // Nothing gets lost, whatever the layout does.
    if out.iter().map(|p| p.len()).sum::<usize>() != text.len() {
        out = text.split_inclusive(' ').collect();
    }
    out
}

/// Breaks a text into lines. One without any place for it sticks out.
pub(crate) fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lines: Vec<String> = vec![];
    for part in parts(&text) {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line}{part}");
            if measure(longer.trim_end()) <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(part.to_string());
    }
    lines.iter_mut().for_each(|l| l.truncate(l.trim_end().len()));
    lines
}

/// Takes away the last letter with all that belongs to it.
pub(crate) fn shorten(text: &mut String) -> bool {
    let last = text.grapheme_indices(true).next_back().map(|(at, _)| at);
    text.truncate(last.unwrap_or(0));
    last.is_some()
}

/// The longest start of a text that `fits`.
pub(crate) fn start(text: &str, fits: impl Fn(&str) -> bool) -> &str {
    let ends: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
    let count = ends.partition_point(|end| fits(&text[..*end]));
    &text[..ends.get(count.saturating_sub(1)).copied().unwrap_or(0)]
}

pub(crate) fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    text.graphemes(true)
}

/// Chinese, Japanese and Korean share many letters, which look a little different in each
/// language. This chooses the font for them.
pub fn prefer(language: &str) {
    use slint::fontique_012::fontique::{FallbackKey, Script};
    let locale = match language.replace('_', "-").to_ascii_lowercase().as_str() {
        "ja" => "ja",
        "ko" => "ko",
        l if ["zh-hant", "zh-tw", "zh-hk"].iter().any(|start| l.starts_with(start)) => "zh-Hant",
        l if l.starts_with("zh") => "zh-Hans",
        _ => return,
    };
    let mut fonts = slint::fontique_012::shared_collection();
    let han = Script::from_bytes(*b"Hani");
    // The font of one language can lack letters of the others.
    let mut families = vec![];
    for locale in [Some(locale), None, Some("zh-Hans"), Some("zh-Hant"), Some("ja"), Some("ko")] {
        let locale = locale.and_then(|l| l.parse().ok());
        let found: Vec<_> = fonts.fallback_families(FallbackKey::new(han, locale.as_ref())).collect();
        families.extend(found.into_iter().filter(|f| !families.contains(f)).collect::<Vec<_>>());
    }
    if !families.is_empty() {
        fonts.set_fallbacks(FallbackKey::new(han, None), families.into_iter());
    }
}

/// What to install if the system has no font for the letters of a language.
pub fn missing_font(language: &str) -> Option<String> {
    let names = texts::find(texts::of(language)?, "names.W")?;
    if !foreign(names) || measure(|m| m.has_letters(names)) {
        return None;
    }
    let main = language.split(['-', '_']).next().unwrap_or(language);
    let package = if ["ja", "ko", "zh"].contains(&main) { "fonts-noto-cjk" } else { "fonts-noto-core" };
    Some(format!(
        "This system has no font for the language {language:?}. On Debian and Raspberry Pi OS, install one with\n    sudo apt install {package}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas;

    #[test]
    fn only_some_texts_need_the_system() {
        assert!(["客厅", "ไฟ", "बत्ती", "ضوء", "תאורה", "Licht 灯", "Հ", "ა"].iter().all(|t| foreign(t)));
        assert!(["Küche", "Гостиная", "Σαλόνι", "21 °C", "👍🏽 ok", "\u{f0335}", "→", ""].iter().all(|t| !foreign(t)));
    }

    #[test]
    fn lines_end_where_the_language_allows_it() {
        assert_eq!(parts("寝室の設定"), ["寝", "室", "の", "設", "定"]);
        assert!(parts("").is_empty());
        // Not before a full stop.
        assert_eq!(parts("你好。再见"), ["你", "好。", "再", "见"]);
        assert_eq!(parts("거실 조명 ABC"), ["거", "실 ", "조", "명 ", "ABC"]);
        // Thai has words without spaces.
        assert_eq!(parts("อุณหภูมิห้องนอน"), ["อุณหภูมิ", "ห้อง", "นอน"]);
        assert_eq!(parts("बैठक की बत्ती"), ["बैठक ", "की ", "बत्ती"]);
        let lines = wrap("客厅  主灯 很亮", 3.0, |t| t.chars().count() as f32);
        assert_eq!(lines, ["客厅", "主灯", "很亮"]);
    }

    #[test]
    fn letters_stay_whole() {
        let mut text = "นั่ง".to_string();
        assert!(shorten(&mut text));
        assert_eq!(text, "นั่");
        assert!(shorten(&mut text) && text.is_empty() && !shorten(&mut text));
        assert_eq!(start("นั่งนี่", |t| t.chars().count() < 5), "นั่ง");
        assert_eq!(start("abc", |t| t.len() < 2), "a");
        assert_eq!(start("abc", |_| false), "");
    }

    #[test]
    fn widths_grow_with_the_size() {
        if !measure(|m| m.has_letters("客厅主灯")) {
            eprintln!("Skipped: this system has no font for Chinese");
            return;
        }
        let wide = canvas::text_width("客厅主灯", 14.0, false);
        assert!(wide > 40.0 && (canvas::text_width("客厅主灯", 28.0, false) - 2.0 * wide).abs() < 0.01);
        let short = canvas::fit("客厅主灯客厅主灯", 14.0, false, wide);
        assert!(short.ends_with('…') && canvas::text_width(&short, 14.0, false) <= wide, "{short}");
    }
}
