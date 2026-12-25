//! The features of a tile that show the forecast of a weather service as small graphs.
//!
//! Sizes and colours follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, rgb, text_width};
use crate::cards::{Actions, Builder, flag, none, supports};
use crate::color::{self, Rgb};
use crate::features::Spot;
use crate::format;
use crate::sparkline::{curve, limits};
use crate::store::{Entity, Feed};
use chrono::{DateTime, Local};
use serde_json::Value;
use slint::Color;

const DAILY: u64 = 1;
const HOURLY: u64 = 2;
const TWICE_DAILY: u64 = 4;
const HOUR: f64 = 3600.0;
/// Height of the labels with their distance.
const LABELS: f32 = 12.0;
const LABEL_SIZE: f32 = 9.0;
const RAIN: Rgb = 0x2196f3;

/// Colours of the temperatures from -6 °C on, one for every degree.
const COLDEST: f64 = -6.0;
const PALETTE: [Rgb; 49] = [
    0x249df2, 0x239dec, 0x239fec, 0x23a3eb, 0x23a6eb, 0x23a9e9, 0x22abe6, 0x22aee4, 0x22b1e0, 0x21b1dd,
    0x23b6da, 0x28b8d6, 0x2abdd3, 0x2fbfcf, 0x34c4cc, 0x36c6c9, 0x43c9c0, 0x59c9b3, 0x6fc9a3, 0x82c992,
    0x98c985, 0xa8c977, 0xb9c762, 0xc7c74d, 0xd1be31, 0xdbb921, 0xe6ba22, 0xecc123, 0xecba23, 0xeeb424,
    0xecaa23, 0xeca023, 0xec9723, 0xec8f23, 0xec8523, 0xec7c23, 0xee7f24, 0xe67122, 0xdf6321, 0xdf5b21,
    0xdd5421, 0xdb4c21, 0xdb4121, 0xdb3721, 0xd62f20, 0xcc301f, 0xc22a1d, 0xca2d1e, 0xc82c1d,
];

fn at(celsius: f64) -> Color {
    let place = (celsius - COLDEST).clamp(0.0, (PALETTE.len() - 1) as f64);
    let index = place as usize;
    let next = PALETTE[(index + 1).min(PALETTE.len() - 1)];
    rgb(next).mix(&rgb(PALETTE[index]), place.fract() as f32)
}

/// Colours from the higher temperature to the lower one.
fn shades(low: f64, high: f64) -> [Color; 5] {
    [0.0, 0.25, 0.5, 0.75, 1.0].map(|share| at(high + (low - high) * share))
}

/// The colours of one day. They differ less than the temperatures, most of all if it is cold.
fn day_shades(low: f64, high: f64) -> [Color; 5] {
    let middle = (low + high) / 2.0;
    let share = (0.025 * middle - 0.15).clamp(0.05, 1.0);
    let [high, middle, low] = [high, middle, low].map(|t| at(middle + share * (t - middle)));
    [high, high.mix(&middle, 0.5), middle, middle.mix(&low, 0.5), low]
}

/// Whether there is a forecast of any kind.
pub fn has_forecast(entity: &Entity) -> bool {
    entity.domain() == "weather" && supports(entity, DAILY | HOURLY | TWICE_DAILY)
}

/// The kind of forecast that is shown if none is configured.
pub fn usual_kind(entity: &Entity) -> Option<&'static str> {
    has_forecast(entity).then(|| kind(entity, &Value::Null))
}

/// The configured kind of forecast, or else the first one that the service has.
fn kind(entity: &Entity, config: &Value) -> &'static str {
    let kinds = [("daily", DAILY), ("twice_daily", TWICE_DAILY), ("hourly", HOURLY)];
    let mut known = kinds.into_iter().filter(|(_, feature)| supports(entity, *feature)).map(|(name, _)| name);
    let first = known.clone().next().unwrap_or("daily");
    known.find(|name| config["forecast_type"] == *name).unwrap_or(first)
}

fn count(value: &Value, usual: usize) -> usize {
    value.as_f64().map_or(usual, |v| v.max(1.0) as usize)
}

fn local(seconds: f64) -> DateTime<Local> {
    DateTime::from_timestamp(seconds as i64, 0).unwrap_or_default().with_timezone(&Local)
}

fn time(entry: &Value) -> Option<f64> {
    let at = DateTime::parse_from_rfc3339(entry["datetime"].as_str()?).ok()?;
    Some(at.timestamp_millis() as f64 / 1000.0)
}

/// A bar with round ends, whose corners are not as high as they are wide.
fn pill(x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) -> String {
    // How far a curve bends to look like a part of an ellipse.
    const BEND: f32 = 0.448;
    let (r, b) = (x + w, y + h);
    format!(
        "M {:.2} {y:.2} H {:.2} C {:.2} {y:.2} {r:.2} {:.2} {r:.2} {:.2} V {:.2} C {r:.2} {:.2} {:.2} {b:.2} {:.2} {b:.2} H {:.2} C {:.2} {b:.2} {x:.2} {:.2} {x:.2} {:.2} V {:.2} C {x:.2} {:.2} {:.2} {y:.2} {:.2} {y:.2} Z",
        x + rx, r - rx, r - rx * BEND, y + ry * BEND, y + ry, b - ry, b - ry * BEND, r - rx * BEND, r - rx,
        x + rx, x + rx * BEND, b - ry * BEND, b - ry, y + ry, y + ry * BEND, x + rx * BEND, x + rx,
    )
}

/// A bar that stands on the ground.
fn column(x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) -> String {
    const BEND: f32 = 0.448;
    let (r, b) = (x + w, y + h);
    format!(
        "M {x:.2} {b:.2} V {:.2} C {x:.2} {:.2} {:.2} {y:.2} {:.2} {y:.2} H {:.2} C {:.2} {y:.2} {r:.2} {:.2} {r:.2} {:.2} V {b:.2} Z",
        y + ry, y + ry * BEND, x + rx * BEND, x + rx, r - rx, r - rx * BEND, y + ry * BEND, y + ry,
    )
}

/// The place of a forecast and what it shows.
struct Plan<'f> {
    list: &'f [Value],
    kind: &'static str,
    w: f32,
    /// Height of the graph. With labels, it is drawn as high as without them, and then made flatter by `flat`.
    h: f32,
    flat: f32,
    labels: bool,
    color: Option<Rgb>,
}

impl Builder<'_> {
    pub(crate) fn forecast_feature(&mut self, spot: &Spot, rain: bool) {
        let kind = kind(spot.entity, spot.config);
        let feed = Feed::Forecast { entity: spot.entity.id.clone(), kind: kind.into() };
        if !self.feeds.contains(&feed) {
            self.feeds.push(feed);
        }
        let store = self.context.store;
        // Nothing has arrived yet.
        let Some(list) = store.forecasts.get(&(spot.entity.id.clone(), kind.to_string())) else { return };
        let area = spot.area;
        let labels = flag(&spot.config["show_labels"], true);
        let h = area.h - if labels { LABELS } else { 0.0 };
        let color = spot.config["color"].as_str().and_then(|c| color::named(c, self.disabled));
        let plan = Plan { list, kind, w: area.w, h, flat: h / area.h, labels, color };
        let canvas = match (rain, kind) {
            (false, "hourly") => self.hourly_temperatures(spot, &plan),
            (false, _) => self.daily_temperatures(spot, &plan),
            (true, _) => self.precipitation(spot, &plan),
        };
        let canvas = canvas.unwrap_or_else(|| {
            let mut canvas = Canvas::default();
            canvas.text(format::text(store, "no_forecast"), 0.0, area.h / 2.0, 12.0, self.palette.secondary, false, Align::Left);
            canvas
        });
        let quiet = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        self.canvas(area, canvas, false, 0.0, quiet);
    }

    fn celsius(&self, entity: &Entity, value: f64) -> f64 {
        if entity.attr_str("temperature_unit") == Some("°F") { (value - 32.0) * 5.0 / 9.0 } else { value }
    }

    fn daily_temperatures(&self, spot: &Spot, plan: &Plan) -> Option<Canvas> {
        const SPACE: f32 = 4.0;
        let days = count(&spot.config["days_to_show"], 7) * if plan.kind == "twice_daily" { 2 } else { 1 };
        let entries: Vec<(&Value, f64, f64)> = plan
            .list
            .iter()
            .filter_map(|entry| Some((entry, entry["templow"].as_f64()?, entry["temperature"].as_f64()?)))
            .take(days)
            .collect();
        let mut low = entries.iter().map(|e| e.1).reduce(f64::min)?;
        let mut high = entries.iter().map(|e| e.2).reduce(f64::max)?;
        if low == high {
            (low, high) = (low - 1.0, high + 1.0);
        }
        let mut canvas = Canvas::default();
        let slot = plan.w / entries.len() as f32;
        let w = (slot - 4.0).clamp(1.0, 8.0);
        let full = plan.h / plan.flat;
        let place = |value: f64| SPACE + ((high - value) / (high - low)) as f32 * (full - 2.0 * SPACE);
        for (index, (_, cold, warm)) in entries.iter().enumerate() {
            let y = place(*warm);
            let h = (place(*cold) - y).max(1.0);
            let round = (w / 2.0).min(h / 2.0);
            let (y, h) = (y * plan.flat, h * plan.flat);
            let bar = pill(slot * index as f32 + (slot - w) / 2.0, y, w, h, round, round * plan.flat);
            match plan.color {
                Some(color) => canvas.fill(bar, rgb(color)),
                None => {
                    let [cold, warm] = [cold, warm].map(|t| self.celsius(spot.entity, *t));
                    canvas.shade(bar, 0.0, (y, y + h), day_shades(cold, warm));
                }
            }
        }
        self.day_labels(&mut canvas, plan, entries.iter().map(|e| e.0));
        Some(canvas)
    }

    fn hourly_temperatures(&self, spot: &Spot, plan: &Plan) -> Option<Canvas> {
        let hours = count(&spot.config["hours_to_show"], 24);
        let now = self.now;
        let end = ((now + hours as f64 * HOUR) / HOUR).floor() * HOUR;
        let mut data: Vec<(f64, f64)> = spot.entity.attr_f64("temperature").map(|t| (now, t)).into_iter().collect();
        let later = plan.list.iter().filter_map(|entry| Some((time(entry)?, entry["temperature"].as_f64()?)));
        data.extend(later.take_while(|p| p.0 <= end).filter(|p| p.0 >= now));
        let low = data.iter().map(|p| p.1).reduce(f64::min)?;
        let high = data.iter().map(|p| p.1).reduce(f64::max)?;
        // Twice as much space as other graphs have.
        let (low, high, _) = limits(low, high);
        let (low, high, origin) = limits(low, high);
        // A temperature above zero has no space for those below it.
        let floor = if origin == 1.0 { low.max(0.0) } else { low };
        let scale = if high == floor { 1.0 } else { high - floor };
        let across = if end > now { end - now } else { 1.0 };
        let points: Vec<(f32, f32)> = data
            .iter()
            .map(|(at, t)| (((at - now) / across) as f32 * plan.w, plan.h - ((t - floor) / scale) as f32 * plan.h))
            .collect();
        let line = curve(&points, (0.0, 0.0));
        let (last, ground) = (points[points.len() - 1].0, origin * plan.h);
        let area = format!("{line} L {last:.2} {ground:.2} L 0 {ground:.2} Z");
        let mut canvas = Canvas::default();
        match plan.color {
            Some(color) => {
                canvas.fill(area, rgb(color).with_alpha(0.1));
                canvas.stroke(line, rgb(color).with_alpha(0.8), 2.0);
            }
            None => {
                let shades = shades(self.celsius(spot.entity, low), self.celsius(spot.entity, high));
                let pale = |alpha| shades.map(|c| c.with_alpha(alpha));
                canvas.shade(area, 0.0, (0.0, plan.h), pale(0.1));
                canvas.shade(line, 2.0, (0.0, plan.h), pale(0.8));
            }
        }
        if plan.labels {
            let step = ((hours as f64 / 4.0).round() as usize).max(1);
            let times = (0..=hours).step_by(step).map(|h| now + h as f64 * HOUR).take_while(|at| *at <= end);
            let labels: Vec<String> = times.map(|at| self.hour_label(at)).collect();
            let widths: Vec<f32> = labels.iter().map(|l| text_width(l, LABEL_SIZE, false)).collect();
            let gap = (plan.w - widths.iter().sum::<f32>()) / (labels.len().max(2) - 1) as f32;
            let mut x = 0.0;
            for (label, width) in labels.iter().zip(widths) {
                self.label(&mut canvas, plan, label, x);
                x += width + gap;
            }
        }
        Some(canvas)
    }

    fn precipitation(&self, spot: &Spot, plan: &Plan) -> Option<Canvas> {
        let chance = spot.config["precipitation_type"] == "probability";
        let field = if chance { "precipitation_probability" } else { "precipitation" };
        let inches = spot.entity.attr_str("precipitation_unit") == Some("in");
        let hours = count(&spot.config["hours_to_show"], 24);
        let start = (self.now / HOUR).ceil() * HOUR;
        // Every bar with the middle of its place.
        let (bars, slot, usual): (Vec<(&Value, f32)>, f32, f64) = if plan.kind == "hourly" {
            let slot = plan.w / hours as f32;
            let near = plan.list.iter().filter_map(|entry| {
                let hour = (time(entry)? - start) / HOUR;
                (hour >= 0.0 && hour < hours as f64).then_some((entry, (hour as f32 + 0.5) * slot))
            });
            (near.collect(), slot - 2.0, if inches { 0.1 } else { 2.5 })
        } else {
            let twice = plan.kind == "twice_daily";
            let days = count(&spot.config["days_to_show"], 7) * if twice { 2 } else { 1 };
            let shown = &plan.list[..days.min(plan.list.len())];
            let slot = plan.w / shown.len().max(1) as f32;
            let usual = match (twice, inches) {
                (true, true) => 0.25,
                (true, false) => 6.0,
                (false, true) => 0.4,
                (false, false) => 10.0,
            };
            (shown.iter().enumerate().map(|(i, entry)| (entry, (i as f32 + 0.5) * slot)).collect(), slot - 4.0, usual)
        };
        if bars.is_empty() {
            return None;
        }
        let values = bars.iter().filter_map(|(entry, _)| entry[field].as_f64());
        let most = if chance { 100.0 } else { values.fold(usual, f64::max) };
        // A graph of hours stands on the labels.
        let below = if plan.kind == "hourly" { 0.0 } else { 4.0 };
        let (full, flat) = (plan.h / plan.flat, plan.flat);
        let w = slot.clamp(1.0, 16.0);
        let ground = full - below;
        let mut marks = String::new();
        for (entry, x) in &bars {
            if !marks.is_empty() {
                marks.push(' ');
            }
            marks += &match entry[field].as_f64().filter(|v| *v > 0.0) {
                Some(value) => {
                    let h = ((value / most) as f32 * (ground - 4.0)).max(1.0);
                    let round = (w / 4.0).min(h);
                    column(x - w / 2.0, (ground - h) * flat, w, h * flat, round, round * flat)
                }
                None => pill(x - 1.5, (ground - 3.0) * flat, 3.0, 3.0 * flat, 1.5, 1.5 * flat),
            };
        }
        let mut canvas = Canvas::default();
        canvas.fill(marks, rgb(plan.color.unwrap_or(RAIN)).with_alpha(0.4));
        if plan.kind != "hourly" {
            self.day_labels(&mut canvas, plan, bars.iter().map(|b| b.0));
        } else if plan.labels {
            let cell = plan.w / hours as f32;
            for hour in (0..hours).step_by(((hours as f64 / 4.0).round() as usize).max(1)) {
                let label = self.hour_label(start + hour as f64 * HOUR);
                // One that is wider than its hour begins with it.
                let space = (cell - text_width(&label, LABEL_SIZE, false)).max(0.0);
                self.label(&mut canvas, plan, &label, cell * hour as f32 + space / 2.0);
            }
        }
        Some(canvas)
    }

    fn day_labels<'v>(&self, canvas: &mut Canvas, plan: &Plan, entries: impl Iterator<Item = &'v Value>) {
        if !plan.labels {
            return;
        }
        let step = if plan.kind == "twice_daily" { 2 } else { 1 };
        let letter = |entry: &Value| {
            let day = time(entry).map(local)?.date_naive();
            format::long_weekday(self.context.store, day).chars().next().map(String::from)
        };
        let letters: Vec<String> = entries.step_by(step).map(|e| letter(e).unwrap_or_default()).collect();
        let cell = plan.w / letters.len().max(1) as f32;
        for (index, text) in letters.iter().enumerate() {
            let x = cell * index as f32 + (cell - text_width(text, LABEL_SIZE, false)) / 2.0;
            self.label(canvas, plan, text, x);
        }
    }

    fn label(&self, canvas: &mut Canvas, plan: &Plan, text: &str, x: f32) {
        canvas.text(text, x, plan.h + 7.0, LABEL_SIZE, self.palette.secondary, false, Align::Left);
    }

    fn hour_label(&self, at: f64) -> String {
        format::hour(self.context.store, local(at).time())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;
    use chrono::{Days, TimeZone};
    use serde_json::json;
    use slint::Model;

    /// The 24th of December 2026 at 14:30, a Thursday.
    fn now() -> f64 {
        Local.with_ymd_and_hms(2026, 12, 24, 14, 30, 0).unwrap().timestamp() as f64
    }

    fn show(features: u64, feature: Value, forecast: Option<Value>) -> View {
        let mut store = Store::new("en");
        let attributes = json!({"supported_features": features, "temperature": 5, "temperature_unit": "°C", "precipitation_unit": "mm"});
        store.apply_states(&json!({"a": {"weather.a": {"s": "sunny", "a": attributes}}}));
        let card = json!({"cards": [{"type": "tile", "entity": "weather.a", "features": [feature]}]});
        let feeds = Builder::new(&store, 400.0, true, now()).view(&card).feeds;
        if let Some(forecast) = forecast {
            store.apply_feed(feeds[0].clone(), &json!({"forecast": forecast}), now());
        }
        Builder::new(&store, 400.0, true, now()).view(&card)
    }

    fn kinds(view: &View) -> Vec<&str> {
        view.feeds.iter().filter_map(|f| if let Feed::Forecast { kind, .. } = f { Some(kind.as_str()) } else { None }).collect()
    }

    /// Number of shapes, and the labels.
    fn drawn(view: &View) -> (usize, Vec<String>) {
        let item = view.items.last().unwrap();
        (item.shapes.row_count(), item.labels.iter().map(|l| l.text.to_string()).collect())
    }

    fn days() -> Value {
        let day = |i: u64| (local(now()) + Days::new(i)).to_rfc3339();
        (0..9).map(|i| json!({"datetime": day(i), "temperature": 5 + i, "templow": i, "precipitation": i % 3})).collect()
    }

    #[test]
    fn asks_for_a_forecast_that_exists() {
        let wants = |features, kind: &str| {
            let view = show(features, json!({"type": "temperature-forecast", "forecast_type": kind}), None);
            kinds(&view).join(",")
        };
        assert_eq!((wants(7, "hourly"), wants(1, "hourly"), wants(6, "")), ("hourly".into(), "daily".into(), "twice_daily".into()));
        // A service without forecasts leaves the feature out.
        assert_eq!(wants(0, "daily"), "");
        let none = show(1, json!({"type": "precipitation-forecast"}), Some(json!([])));
        assert_eq!(drawn(&none), (0, vec!["No forecast data available".to_string()]));
    }

    #[test]
    fn shows_days() {
        let view = show(1, json!({"type": "temperature-forecast"}), Some(days()));
        assert_eq!(drawn(&view), (7, ["T", "F", "S", "S", "M", "T", "W"].map(String::from).to_vec()));
        let view = show(1, json!({"type": "temperature-forecast", "days_to_show": 3, "show_labels": false}), Some(days()));
        assert_eq!(drawn(&view), (3, vec![]));
        // All bars of rain have one colour and are one shape. The first one is dry.
        let view = show(4, json!({"type": "precipitation-forecast", "days_to_show": 2}), Some(days()));
        assert_eq!(drawn(&view), (1, vec!["T".to_string(), "S".to_string()]));
        let path = view.items.last().unwrap().shapes.row_data(0).unwrap().commands;
        assert_eq!(path.matches('Z').count(), 4);
    }

    #[test]
    fn shows_hours() {
        let hour = |i: i64| local(now() + (i as f64 - 1.5) * HOUR).to_rfc3339();
        let list: Value = (0..40).map(|i| json!({"datetime": hour(i), "temperature": i, "precipitation_probability": 50})).collect();
        let view = show(2, json!({"type": "temperature-forecast"}), Some(list.clone()));
        // The last label would be after the last full hour.
        assert_eq!(drawn(&view), (2, ["2 PM", "8 PM", "2 AM", "8 AM"].map(String::from).to_vec()));
        let line = view.items.last().unwrap().shapes.row_data(1).unwrap().commands;
        // From now to the 24th hour, and nothing from before.
        assert!(line.starts_with("M 0.00 ") && line.matches('Q').count() == 25, "{line}");
        let view = show(2, json!({"type": "precipitation-forecast", "hours_to_show": 8, "precipitation_type": "probability"}), Some(list));
        assert_eq!(drawn(&view), (1, ["3 PM", "5 PM", "7 PM", "9 PM"].map(String::from).to_vec()));
    }

    #[test]
    fn colours_follow_the_temperature() {
        assert_eq!((at(-20.0), at(0.0), at(60.0)), (rgb(0x249df2), rgb(0x22abe6), rgb(0xc82c1d)));
        assert_eq!(shades(0.0, 40.0), [at(40.0), at(30.0), at(20.0), at(10.0), at(0.0)]);
        // On a cold day all of the bar looks nearly the same.
        assert_eq!(day_shades(-6.0, 6.0)[2], rgb(0x22abe6));
        assert_eq!(day_shades(43.0, 51.0), [rgb(0xc82c1d); 5]);
    }
}
