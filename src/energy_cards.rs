//! What the energy cards have in common, and the energy gauges.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, text_width, wrap};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, flag, none};
use crate::color::Rgb;
use crate::dials::{Reading, severity_color};
use crate::energy::{self, Energy, Known, Range, Selection};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::store::Feed;
use chrono::DateTime;
use crate::zones::Local;
use serde_json::Value;

pub(crate) const GRID_IN: Rgb = 0x488fc2;
pub(crate) const NON_FOSSIL: Rgb = 0x0f9d58;
pub(crate) const SOLAR: Rgb = 0xff9800;
pub(crate) const BATTERY_IN: Rgb = 0xf06292;
pub(crate) const BATTERY_OUT: Rgb = 0x4db6ac;
pub(crate) const GAS: Rgb = 0x8e021b;
pub(crate) const WATER: Rgb = 0x00bcd4;

const PADDING: f32 = 17.0;
const LINE: f32 = 22.4;
/// Height of a line in the name of a gauge.
const NAME: f32 = 16.0;
/// Largest width of a gauge, and what it needs below its arch.
const GAUGE: f32 = 250.0;
const GAUGE_GAP: f32 = 6.4;

pub(crate) fn grid_out(dark: bool) -> Rgb {
    if dark { 0xa280db } else { 0x8353d1 }
}

/// The colour of one of several sources of the same kind: each next one is
/// lighter or, on a light page, darker.
pub(crate) fn shade(color: Rgb, index: usize, dark: bool) -> Rgb {
    if index == 0 {
        return color;
    }
    // Between sRGB and CIELAB, with the white point D50 as in the browser.
    const WHITE: [f64; 3] = [0.96422, 1.0, 0.82521];
    let linear = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let [r, g, b] = [16, 8, 0].map(|shift| linear(f64::from(color >> shift & 0xff) / 255.0));
    let xyz = [
        0.436_074_7 * r + 0.385_064_9 * g + 0.143_080_4 * b,
        0.222_504_5 * r + 0.716_878_6 * g + 0.060_616_9 * b,
        0.013_932_2 * r + 0.097_104_5 * g + 0.714_173_3 * b,
    ];
    let bend = |t: f64| if t > 0.008_856_452 { t.cbrt() } else { t / 0.128_418_55 + 4.0 / 29.0 };
    let [x, y, z] = [0, 1, 2].map(|i| bend(xyz[i] / WHITE[i]));
    let y2 = y + 18.0 * index as f64 * if dark { 1.0 } else { -1.0 } / 116.0;
    let back = |t: f64| if t > 6.0 / 29.0 { t.powi(3) } else { 0.128_418_55 * (t - 4.0 / 29.0) };
    let [x, y, z] = [(x - y + y2, 0), (y2, 1), (z - y + y2, 2)].map(|(t, i)| back(t) * WHITE[i]);
    let rgb = [
        3.133_856_1 * x - 1.616_866_7 * y - 0.490_614_6 * z,
        -0.978_768_4 * x + 1.916_141_5 * y + 0.033_454 * z,
        0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z,
    ];
    let bent = |v: f64| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    rgb.iter().fold(0, |all, v| all << 8 | (bent(*v).clamp(0.0, 1.0) * 255.0).round() as Rgb)
}

/// An amount of money.
pub(crate) fn money(store: &crate::store::Store, value: f64) -> String {
    let sign = match store.currency.as_str() {
        "EUR" | "" => "€",
        "USD" => "$",
        "GBP" => "£",
        "JPY" => "¥",
        "INR" => "₹",
        "KRW" => "₩",
        other => other,
    };
    let digits = if matches!(store.currency.as_str(), "JPY" | "KRW" | "CLP" | "VND" | "ISK") { 0 } else { 2 };
    let number = format::rounded(value, digits, digits, &store.locale);
    // The place of the sign follows the way numbers are written.
    match (store.locale.group, store.locale.decimal) {
        (_, ",") => return format!("{number} {sign}"),
        ("'", _) => return format!("{sign} {number}"),
        _ => {}
    }
    let space = if sign.len() == 3 && sign.is_ascii() { " " } else { "" };
    match number.strip_prefix('-') {
        Some(number) => format!("-{sign}{space}{number}"),
        None => format!("{sign}{space}{number}"),
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn clock(&self) -> DateTime<Local> {
        DateTime::from_timestamp(self.now as i64, 0).unwrap_or_default().with_timezone(&Local)
    }

    /// The period of the date selection that a card belongs to.
    pub(crate) fn energy_range(&self, key: &str) -> Range {
        let now = self.clock();
        if key == energy::LIVE_KEY {
            return Range::day(now.date_naive());
        }
        self.context.store.selections.get(key).map_or_else(|| Selection::default().range(now), |s| s.range(now))
    }

    /// What is known for a card. This also asks Home Assistant for it.
    pub(crate) fn energy(&mut self, card: &Value) -> Result<Known<'a>, &'static str> {
        let key = energy::key(card)?;
        self.ask_energy(key, self.energy_range(key).feed())
    }

    /// The same for the power of the sources.
    pub(crate) fn power(&mut self, card: &Value) -> Result<Known<'a>, &'static str> {
        let key = energy::key(card)?;
        self.ask_energy(&format!("power {key}"), self.energy_range(key).power_feed())
    }

    pub(crate) fn ask_energy(&mut self, key: &str, feed: Feed) -> Result<Known<'a>, &'static str> {
        if !self.feeds.contains(&feed) {
            self.feeds.push(feed.clone());
        }
        let store = self.context.store;
        let known = store.energy_of(key, &feed);
        if !self.energies.iter().any(|e| e.0 == key) {
            self.energies.push((key.to_string(), feed));
        }
        Ok(known)
    }

    /// The energy of the period to compare with, once it is there.
    pub(crate) fn compared(&mut self, card: &Value, energy: &Energy) -> Option<&'a Energy> {
        let key = energy::key(card).ok()?;
        let versus = self.context.store.selections.get(key)?.versus?;
        // While another period is loading, the last one is still shown.
        let earlier = energy.range.versus(versus);
        match self.ask_energy(&format!("versus {key}"), self.energy_range(key).versus(versus).feed()) {
            Ok(Known::There(energy)) if energy.range == earlier => Some(energy),
            _ => None,
        }
    }

    /// Only the energy, for the height of a card.
    pub(crate) fn energy_now(&mut self, card: &Value) -> Option<&'a Energy> {
        match self.energy(card) {
            Ok(Known::There(energy)) => Some(energy),
            _ => None,
        }
    }

    /// The energy to draw. Without it, the card says why it is missing.
    pub(crate) fn energy_or_notice(&mut self, card: &Value, area: Rect) -> Option<&'a Energy> {
        let known = self.energy(card);
        self.known_or_notice(known, area)
    }

    pub(crate) fn known_or_notice(&mut self, known: Result<Known<'a>, &'static str>, area: Rect) -> Option<&'a Energy> {
        match known {
            Err(problem) => self.notice(area, problem),
            Ok(Known::Failed(error)) => self.notice(area, error),
            Ok(Known::There(energy)) => return Some(energy),
            Ok(Known::Loading) => {
                let text = format::text(self.context.store, "energy.loading");
                self.message(area, text);
            }
        }
        None
    }

    /// Whether sources of the same kind are shown as one.
    pub(crate) fn combines(&self, card: &Value, energy: &Energy) -> bool {
        let selected = energy::key(card).ok().and_then(|key| self.context.store.selections.get(key)?.combine);
        flag(&card["combine_sources"], energy.can_combine() && selected.unwrap_or(false))
    }

    /// A card with nothing but a text.
    pub(crate) fn message(&mut self, area: Rect, text: &str) {
        let mut canvas = Canvas::default();
        self.centered(&mut canvas, text, Rect { x: 0.0, y: 0.0, ..area });
        self.canvas(area, canvas, true, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
    }

    /// A text in several lines in the middle of an area.
    pub(crate) fn centered(&self, canvas: &mut Canvas, text: &str, area: Rect) {
        let lines = wrap(text, 14.0, area.w - 2.0 * PADDING);
        let widest = lines.iter().map(|l| text_width(l, 14.0, false)).fold(0.0, f32::max);
        let (left, top) = (area.x + (area.w - widest) / 2.0, area.y + (area.h - lines.len() as f32 * LINE) / 2.0);
        for (index, line) in lines.iter().enumerate() {
            canvas.text(line, left, top + LINE * (index as f32 + 0.5), 14.0, self.palette.text, false, Align::Left);
        }
    }

    fn gauge_reading(&self, gauge: Gauge, energy: &Energy) -> Shown {
        let store = self.context.store;
        let text = |key| format::text(store, key);
        let (total, flows) = (&energy.total, &energy.flows);
        let from_grid = total.from_grid.unwrap_or(0.0);
        let percent = |value: f64, color: &str, name, info| {
            let shown = format::with_unit(format::rounded(value, 0, 0, &store.locale), "%", &store.locale);
            let base = severity_color(color).unwrap_or_default();
            Shown::Value(Reading { value, min: 0.0, max: 100.0, text: shown, levels: vec![], base, needle: false }, text(name), text(info))
        };
        let rating = |value: f64| match value {
            v if v > 75.0 => "green",
            v if v < 50.0 => "yellow",
            _ => "normal",
        };
        match gauge {
            Gauge::Sufficiency => {
                let used = flows.used_total.max(0.0);
                if used <= 0.0 {
                    return Shown::Text(text("energy.sufficiency_unknown"));
                }
                let value = (1.0 - (from_grid / used).min(1.0)) * 100.0;
                percent(value, rating(value), "energy.sufficiency", "energy.sufficiency_info")
            }
            Gauge::Solar if total.solar.is_none() => Shown::Nothing,
            Gauge::Solar if total.to_grid.is_none() => Shown::Text(text("energy.solar_used_unknown")),
            Gauge::Solar => match energy.solar_share() {
                Some(value) => percent(value, rating(value), "energy.solar_used", "energy.solar_used_info"),
                None => Shown::Text(text("energy.no_solar")),
            },
            Gauge::Carbon => {
                let Some(fossil) = energy.fossil else { return Shown::Nothing };
                let used = from_grid + (total.solar.unwrap_or(0.0) - total.to_grid.unwrap_or(0.0)).max(0.0);
                if used == 0.0 {
                    return Shown::Text(text("energy.carbon_unknown"));
                }
                let value = ((1.0 - fossil / used) * 100.0).round();
                let color = match value {
                    v if v < 10.0 => "red",
                    v if v < 30.0 => "yellow",
                    v if v > 75.0 => "green",
                    _ => "normal",
                };
                percent(value, color, "energy.carbon", "energy.carbon_info")
            }
            Gauge::Neutrality => {
                if total.from_grid.is_none() {
                    return Shown::Nothing;
                }
                let to_grid = total.to_grid.unwrap_or(0.0);
                let value = if to_grid > from_grid {
                    from_grid / to_grid - 1.0
                } else if to_grid < from_grid {
                    1.0 - to_grid / from_grid
                } else {
                    0.0
                };
                let number = format::rounded((to_grid - from_grid).abs(), 0, 2, &store.locale);
                let levels = vec![(-1.0, grid_out(self.dark), String::new()), (0.0, GRID_IN, String::new())];
                let reading = Reading { value, min: -1.0, max: 1.0, text: format!("{number} kWh"), levels, base: GRID_IN, needle: true };
                Shown::Value(reading, text(if to_grid >= from_grid { "energy.net_to_grid" } else { "energy.net_from_grid" }), text("energy.neutral_info"))
            }
        }
    }
}

enum Shown {
    /// With the name, and an explanation.
    Value(Reading, &'static str, &'static str),
    Text(&'static str),
    Nothing,
}

#[derive(Clone, Copy)]
pub(crate) enum Gauge {
    Sufficiency,
    Solar,
    Carbon,
    Neutrality,
}

/// The name of a gauge, which can have several lines.
fn name_height(name: &str, width: f32) -> f32 {
    8.0 + NAME * wrap(name, 14.0, width - 2.0 * PADDING + 2.0).len() as f32
}

fn gauge_width(width: f32) -> f32 {
    (width - 2.0 * PADDING).clamp(0.0, GAUGE)
}

impl Card for Gauge {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        4.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let Some(energy) = ui.energy_now(card) else { return 2.0 * PADDING + 20.0 };
        match ui.gauge_reading(*self, energy) {
            Shown::Value(_, name, _) => gauge_width(width) * 0.55 + GAUGE_GAP + name_height(name, width) + 32.0 + BORDER,
            Shown::Text(text) => wrap(text, 14.0, width - 2.0 * PADDING).len() as f32 * LINE + 2.0 * PADDING,
            Shown::Nothing => 0.0,
        }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        let (reading, name, info) = match ui.gauge_reading(*self, energy) {
            Shown::Nothing => return,
            Shown::Text(text) => return ui.message(area, text),
            Shown::Value(reading, name, info) => (reading, name, info),
        };
        let w = gauge_width(area.w);
        let h = w * 0.55 + GAUGE_GAP;
        let (cx, top) = (area.w / 2.0, (area.h - h - name_height(name, area.w)) / 2.0);
        let mut canvas = Canvas::default();
        ui.arch(&mut canvas, (cx, top, w, h), &reading);
        for (index, line) in wrap(name, 14.0, area.w - 2.0 * PADDING + 2.0).iter().enumerate() {
            canvas.text(line, cx, top + h + 16.0 + NAME * index as f32, 14.0, ui.palette.text, false, Align::Center);
        }
        canvas.icon(&format::glyph("mdi:information-outline"), area.w - 17.0, 17.0, 24.0, ui.palette.secondary);
        canvas.hit(Rect { x: area.w - 33.0, y: 1.0, w: 32.0, h: 32.0 }, 16.0, Press::Note(info));
        ui.canvas(area, canvas, true, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cards::{Builder, View};
    use crate::store::Store;
    use chrono::TimeZone;
    use serde_json::json;

    /// A store that has the sample for the day before the 24th at noon.
    pub(crate) fn store() -> (Store, f64) {
        let mut store = Store::new("en");
        let energy = crate::energy::tests::sample();
        let now = Local.with_ymd_and_hms(2026, 12, 23, 15, 0, 0).unwrap().timestamp() as f64;
        store.energy.insert(energy.range.feed(), Ok(energy));
        store.currency = "EUR".into();
        (store, now)
    }

    pub(crate) fn view(store: &Store, now: f64, card: Value) -> View {
        Builder::new(store, 400.0, true, now).view(&json!({"cards": [card]}))
    }

    pub(crate) fn texts(view: &View) -> Vec<String> {
        use slint::Model;
        view.items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
    }

    #[test]
    fn gauges_show_shares() {
        let (store, now) = store();
        let show = |kind: &str| texts(&view(&store, now, json!({"type": kind})));
        assert_eq!(show("energy-self-sufficiency-gauge")[..2], ["50%", "Self-sufficiency"]);
        assert_eq!(show("energy-solar-consumed-gauge")[0], "86%");
        assert_eq!(show("energy-grid-neutrality-gauge")[..2], ["2.5 kWh", "Net imported from the grid"]);
        // Nobody knows how the electricity was made.
        assert!(show("energy-carbon-consumed-gauge").is_empty());
    }

    #[test]
    fn asks_for_the_selected_period() {
        let (store, now) = store();
        let ask = |key: &str| view(&store, now, json!({"type": "energy-self-sufficiency-gauge", "collection_key": key}));
        let feed = Feed::Energy { start: "2026-12-23".into(), end: "2026-12-23".into() };
        assert_eq!((ask("").feeds, ask("energy_a").energies), (vec![feed.clone()], vec![("energy_a".to_string(), feed)]));
        let wrong = ask("mine");
        assert_eq!(wrong.items[0].primary, "Collection keys must start with energy_.");
        assert!(wrong.feeds.is_empty());
    }

    #[test]
    fn next_sources_have_other_colors() {
        assert_eq!(shade(SOLAR, 0, true), SOLAR);
        let brightness = |c: Rgb| (c >> 16 & 0xff) + (c >> 8 & 0xff) + (c & 0xff);
        assert!(brightness(shade(SOLAR, 1, true)) > brightness(SOLAR));
        assert!(brightness(shade(SOLAR, 1, false)) < brightness(SOLAR));
        // Grey stays grey.
        let grey = shade(0x777777, 1, true);
        assert!((grey >> 16 & 0xff).abs_diff(grey & 0xff) <= 1);
    }

    #[test]
    fn money_has_two_decimals() {
        let mut store = Store::new("en");
        store.currency = "EUR".into();
        assert_eq!([money(&store, 7.514), money(&store, -0.5)], ["€7.51", "-€0.50"]);
        store.locale = crate::locale::Locale::new("de");
        assert_eq!(money(&store, 1234.5), "1.234,50 €");
        store.currency = "CHF".into();
        assert_eq!(money(&store, 1.0), "1,00 CHF");
    }
}
