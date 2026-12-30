//! The history graph card: recorded states as lines or coloured bars.

use crate::canvas::{Align, Canvas, fit, rgb, text_width};
use crate::cards::{BORDER, Builder, as_config, flag, row_count};
use crate::chart_touch::{self, Line, Place, Tip, quiet};
use crate::color::{self, Rgb};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::legend::{Entry, Legend};
use crate::store::{Entity, Feed, Point, Recorded, Store};
use crate::time_axis::{self, DAY, FONT, Tick};
use crate::zoom;
use chrono::DateTime;
use crate::zones::Local;
use serde_json::Value;
use slint::Color;
use std::collections::HashMap;
use std::fmt::Write;
use std::ops::Range;

const TITLE: f32 = 48.8;
const ROW: f32 = 30.0;
/// The unit above the axis needs this much room.
const PLOT_TOP: f32 = 19.0;
const PLOT_BOTTOM: f32 = 20.0;
/// Size of the point of a line whose value is shown.
const POINT: f32 = 6.0;
/// Height that a chart has at least in a low card.
const LOWEST: f32 = PLOT_TOP + PLOT_BOTTOM + 4.0;
/// What the slider needs below the bars, where there is already some space.
const BARS_SLIDER: f32 = zoom::SPACE - 10.0;
pub(crate) const GAP_OF_DATA: f64 = 0.02;

pub(crate) const COLORS: [Rgb; 54] = [
    0x4269d0, 0xf4bd4a, 0xff725c, 0x6cc5b0, 0xa463f2, 0xff8ab7, 0x9c6b4e, 0x97bbf5, 0x01ab63, 0x094bad, 0xc99000,
    0xd84f3e, 0x49a28f, 0x048732, 0xd96895, 0x8043ce, 0x7599d1, 0x7a4c31, 0x6989f4, 0xffd444, 0xff957c, 0x8fe9d3,
    0x62cc71, 0xffadda, 0xc884ff, 0xbadeff, 0xbf8b6d, 0x927acc, 0x97ee3f, 0xbf3947, 0x9f5b00, 0xf48758, 0x8caed6,
    0xf2b94f, 0xeff26e, 0xe43872, 0xd9b100, 0x9d7a00, 0x698cff, 0x00d27e, 0xd06800, 0x009f82, 0xc49200, 0xcbe8ff,
    0xfecddf, 0xc27eb6, 0x8cd2ce, 0xc4b8d9, 0xf883b0, 0xa49100, 0xf48800, 0x27d0df, 0xa04a9b, 0x4269d0,
];

struct Row {
    entity: String,
    name: String,
    color: Option<Rgb>,
}

struct Series {
    entity: String,
    name: String,
    value: String,
    color: Rgb,
    /// Filled down to the axis instead of drawn as a line.
    area: bool,
    hidden: bool,
    points: Vec<(f64, Option<f64>)>,
    /// How many of the points come from the long-term statistics.
    past: usize,
}

impl Series {
    fn id(&self) -> String {
        format!("{}:{}", self.entity, self.name)
    }

    /// The value at a time, and whether something was recorded right then.
    fn at(&self, time: f64, start: f64, end: f64) -> Option<(f64, bool)> {
        let before = || self.points.iter().rev().skip_while(|p| p.0 > time);
        let last = before().next()?;
        if last.0 == time || time == start || time == end {
            return last.1.map(|v| (v, true));
        }
        before().find_map(|p| p.1).map(|v| (v, false))
    }
}

struct Part {
    from: f64,
    to: f64,
    ticks: Vec<Tick>,
    zoomed: bool,
}

impl Part {
    /// Where a time is, from 0 at the left to 1 at the right.
    fn share(&self, time: f64) -> f32 {
        ((time - self.from) / (self.to - self.from)).clamp(0.0, 1.0) as f32
    }

    /// The same, but from the right to the left if it is turned around.
    fn across(&self, time: f64, turned: bool) -> f32 {
        if turned { 1.0 - self.share(time) } else { self.share(time) }
    }

    /// The time at a place.
    fn at(&self, across: f32, turned: bool) -> f64 {
        let share = if turned { 1.0 - across } else { across };
        self.from + f64::from(share) * (self.to - self.from)
    }

    /// The points that say how high the axis is, with one beside the part. The state before it
    /// is still valid at its start.
    fn of(&self, points: &[(f64, Option<f64>)]) -> Range<usize> {
        let first = points.iter().rposition(|p| p.0 <= self.from).unwrap_or(0);
        let last = if self.zoomed { points.iter().position(|p| p.0 > self.to).map_or(points.len(), |l| l + 1) } else { points.len() };
        first..last.max(first)
    }

    /// The points that are drawn.
    fn seen(&self, points: &[(f64, Option<f64>)]) -> Range<usize> {
        if !self.zoomed {
            return 0..points.len();
        }
        let Range { start, .. } = self.of(points);
        start..points.iter().position(|p| p.0 > self.to).unwrap_or(points.len()).max(start)
    }
}

struct Lines {
    unit: String,
    series: Vec<Series>,
}

struct Content {
    bars: Vec<Row>,
    lines: Vec<Lines>,
}

/// The feed that a card needs.
pub fn feed(card: &Value) -> Feed {
    Feed::History {
        entities: card["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| as_config(e)["entity"].as_str().map(str::to_string))
            .collect(),
        hours: card["hours_to_show"].as_f64().filter(|h| *h > 0.0).unwrap_or(24.0).to_string(),
    }
}

/// The hourly statistics of the entities that have some. They reach further back than the states.
fn past_feed(store: &Store, card: &Value) -> Option<Feed> {
    let hours = hours(card);
    let has_some = |id: &String| store.get(id).is_some_and(|e| e.domain() == "sensor" && e.attr("state_class").is_some());
    let Feed::History { entities, .. } = feed(card) else { return None };
    let ids: Vec<String> = entities.into_iter().filter(has_some).collect();
    let types = ["mean", "state"].map(str::to_string).to_vec();
    (hours >= 1.0 && !ids.is_empty())
        .then(|| Feed::Statistics { ids, days: (hours / 24.0).to_string(), period: "hour".into(), types, unit: None })
}

fn hours(card: &Value) -> f64 {
    card["hours_to_show"].as_f64().filter(|h| *h > 0.0).unwrap_or(24.0)
}

fn points<'a>(store: &'a Store, feed: &Feed, id: &str) -> &'a [Point] {
    store.history_of(feed).and_then(|h| h.get(id)).map_or(&[], Vec::as_slice)
}

/// A round step so that about five of them cover the range.
pub(crate) fn nice(value: f64) -> f64 {
    let scale = 10f64.powf(value.log10().floor());
    let fraction = value / scale;
    scale * match fraction {
        f if f < 1.5 => 1.0,
        f if f < 2.5 => 2.0,
        f if f < 4.0 => 3.0,
        f if f < 7.0 => 5.0,
        _ => 10.0,
    }
}

pub(crate) struct Axis {
    pub min: f64,
    pub max: f64,
    pub ticks: Vec<f64>,
    pub digits: usize,
}

impl Axis {
    /// Whether the label at a tick is shown. The first and the last one give way to their neighbour.
    pub fn is_labelled(&self, tick: f64, y: &dyn Fn(f64) -> f32) -> bool {
        const HIGH: f32 = 11.9;
        let near = |other: Option<&f64>| other.is_some_and(|o| (y(*o) - y(tick)).abs() < HIGH);
        let n = self.ticks.len();
        let next = if self.ticks.first() == Some(&tick) { self.ticks.get(1) } else { None };
        let before = if self.ticks.last() == Some(&tick) { n.checked_sub(2).map(|i| &self.ticks[i]) } else { None };
        !near(next) && !near(before)
    }
}

/// `gap` is the part of the range that is free above and below the data.
pub(crate) fn axis(low: f64, high: f64, unit: &str, card: &Value, gap: f64) -> Axis {
    let fit_data = flag(&card["fit_y_data"], false);
    let bound = |key: &str, data: f64, widen: fn(f64, f64) -> f64| {
        card[key].as_f64().map(|b| if fit_data { widen(b, data) } else { b })
    };
    let fixed_min = bound("min_y_axis", low.floor(), f64::min);
    let fixed_max = bound("max_y_axis", high.ceil(), f64::max);
    let limit = if unit == "%" && high <= 100.0 { 100.0 } else { f64::INFINITY };
    let (mut min, mut max) = if low == high {
        // A constant value gets room on both sides.
        if low == 0.0 { (0.0, 1.0) } else { (low - low.abs() / 2.0, high + high.abs() / 2.0) }
    } else {
        let gap = (high - low) * gap;
        (
            if low >= 0.0 { (low - gap).max(0.0) } else { low - gap },
            if high <= 0.0 { (high + gap).min(0.0) } else { high + gap },
        )
    };
    min = fixed_min.unwrap_or(min);
    max = fixed_max.unwrap_or(max.min(limit));
    if max <= min {
        max = min + 1.0;
    }
    let step = nice((max - min) / 5.0);
    if fixed_min.is_none() {
        min = (min / step + 1e-9).floor() * step;
    }
    if fixed_max.is_none() {
        max = (max / step - 1e-9).ceil() * step;
    }
    let first = (min / step - 1e-6).ceil() as i64;
    let last = (max / step + 1e-6).floor() as i64;
    let mut ticks: Vec<f64> = (first..=last).map(|n| n as f64 * step).collect();
    // Chosen ends that are not round have a tick of their own.
    if ticks.first().is_none_or(|t| t - min > step * 1e-6) {
        ticks.insert(0, min);
    }
    if ticks.last().is_none_or(|t| max - t > step * 1e-6) {
        ticks.push(max);
    }
    Axis {
        min,
        max,
        ticks,
        digits: (-(step.log10() + 1e-9).floor()).max(0.0) as usize,
    }
}

/// Draws a line without its tiny parts, as ECharts does. This turns many small steps into a slope.
struct Pen {
    path: String,
    at: (f32, f32),
}

impl Pen {
    fn to(&mut self, x: f32, y: f32) {
        let (dx, dy) = (x - self.at.0, y - self.at.1);
        if dx * dx + dy * dy < 0.5 {
            return;
        }
        let _ = match (dx == 0.0, dy == 0.0) {
            (_, true) => write!(self.path, " H {x:.1}"),
            (true, _) => write!(self.path, " V {y:.1}"),
            _ => write!(self.path, " L {x:.1} {y:.1}"),
        };
        self.at = (x, y);
    }
}

/// The end of a line, which never goes back from where it is. It can lead to either side.
fn beyond(at: f32, start: f32, end: f32) -> f32 {
    if start <= end { end.max(at) } else { end.min(at) }
}

/// Commands of a step line. Values in between that would share a pixel column are reduced to
/// their range.
fn step_line(points: &[(f64, Option<f64>)], x: impl Fn(f64) -> f32, y: impl Fn(f64) -> f32, end: f64) -> String {
    let mut pen = Pen { path: String::new(), at: (0.0, 0.0) };
    let mut height: Option<f32> = None;
    let mut index = 0;
    while index < points.len() {
        let column = (x(points[index].0) * 2.0).round();
        // The lowest and the highest value, each with its place in the order.
        let (mut low, mut high, mut last) = ((f32::INFINITY, 0), (f32::NEG_INFINITY, 0), None);
        while index < points.len() && (x(points[index].0) * 2.0).round() == column {
            last = points[index].1.map(&y);
            if let Some(v) = last {
                low = if v < low.0 { (v, index) } else { low };
                high = if v > high.0 { (v, index) } else { high };
            }
            index += 1;
        }
        let at = column / 2.0;
        if let Some(v) = height {
            pen.to(at, v);
        }
        if low.0.is_finite() {
            let (first, second) = if low.1 < high.1 { (low.0, high.0) } else { (high.0, low.0) };
            if height.is_none() {
                let _ = write!(pen.path, " M {at:.1} {first:.1}");
                pen.at = (at, first);
            }
            for v in [first, second, last.unwrap_or(second)] {
                pen.to(at, v);
            }
        }
        height = last;
    }
    if let Some(v) = height {
        pen.to(beyond(pen.at.0, x(points[0].0), x(end)), v);
    }
    pen.path.trim_start().to_string()
}

/// Commands of the area below a step line.
fn step_area(points: &[(f64, Option<f64>)], x: impl Fn(f64) -> f32, y: impl Fn(f64) -> f32, end: f64, bottom: f32) -> String {
    let mut out = String::new();
    let mut open = false;
    let mut index = 0;
    let mut last_x = 0.0;
    while index < points.len() {
        let column = (x(points[index].0) * 2.0).round();
        let (mut last, mut seen) = (None, None);
        while index < points.len() && (x(points[index].0) * 2.0).round() == column {
            last = points[index].1.map(&y);
            seen = last.or(seen);
            index += 1;
        }
        let at = column / 2.0;
        last_x = at;
        if let Some(v) = seen {
            if open {
                let _ = write!(out, " H {at:.1}");
            } else {
                let _ = write!(out, " M {at:.1} {bottom:.1} L {at:.1} {v:.1}");
                open = true;
            }
            let _ = write!(out, " V {v:.1}");
        }
        if last.is_none() && open {
            if seen.is_none() {
                let _ = write!(out, " H {at:.1}");
            }
            let _ = write!(out, " V {bottom:.1} Z");
            open = false;
        }
    }
    if open {
        let _ = write!(out, " H {:.1} V {bottom:.1} Z", beyond(last_x, x(points[0].0), x(end)));
    }
    out.trim_start().to_string()
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok()).filter(|v| v.is_finite())
}

pub(crate) fn is_numeric(entity: &Entity) -> bool {
    entity.attr("unit_of_measurement").is_some()
        || entity.attr("state_class").is_some()
        || matches!(entity.domain(), "counter" | "input_number" | "number")
}

/// Brightness as the eye sees it, from 0 to 1.
pub(crate) fn luminance(color: Rgb) -> f64 {
    let part = |shift: u32| {
        let v = f64::from((color >> shift) & 0xff) / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
}

/// Whether black text is readable on the colour.
fn is_light(color: Rgb) -> bool {
    luminance(color) > 0.5
}

/// How long a state lasted, in seconds.
fn lasting(seconds: f64) -> String {
    let all = (seconds * 1000.0).round() as i64;
    let (h, m, s, ms) = (all / 3_600_000, all / 60_000 % 60, all / 1000 % 60, all % 1000);
    match (h, m, ms) {
        (1.., ..) => format!("{h}:{m:02}:{s:02}"),
        (_, 1.., _) => format!("{m}:{s:02}"),
        (_, _, 1..) => format!("{s}.{ms:03}"),
        _ => s.to_string(),
    }
}

pub(crate) fn local(at: f64) -> DateTime<Local> {
    DateTime::from_timestamp_millis((at * 1000.0) as i64).unwrap_or_default().with_timezone(&Local)
}

fn entries(lines: &Lines) -> Vec<Entry> {
    let visible = lines.series.iter().filter(|s| !s.area);
    visible
        .map(|s| Entry { id: s.id(), name: s.name.clone(), value: s.value.clone(), color: rgb(s.color), entity: Some(s.entity.clone()) })
        .collect()
}

impl Builder<'_> {
    /// Sorts the entities into bars and charts with a common unit.
    fn history_content(&self, card: &Value) -> Content {
        let mut content = self.history_all(card);
        for (index, lines) in content.lines.iter_mut().enumerate() {
            let key = chart_touch::key(card, index + 1);
            for series in lines.series.iter_mut().filter(|s| !s.area) {
                series.hidden = self.is_hidden(&key, &series.id());
            }
        }
        content
    }

    fn history_all(&self, card: &Value) -> Content {
        let store = self.context.store;
        let feed = feed(card);
        let mut content = Content { bars: vec![], lines: vec![] };
        let past = past_feed(store, card).and_then(|f| store.statistics.get(&f));
        for entry in card["entities"].as_array().into_iter().flatten().map(as_config) {
            let Some(id) = entry["entity"].as_str() else { continue };
            let entity = store.get(id);
            let recorded = points(store, &feed, id);
            if entity.is_none() && recorded.is_empty() {
                continue;
            }
            let configured = entry["color"].as_str().and_then(|c| color::named(c, self.disabled));
            let name = match (entry["name"].as_str(), entity) {
                (Some(name), _) => name.to_string(),
                (None, Some(entity)) => format::name(entity, &Value::Null),
                (None, None) => id.to_string(),
            };
            let domain = crate::store::domain(id);
            let unit = match (domain, entity) {
                ("climate" | "water_heater", _) => store.temperature_unit.clone(),
                ("humidifier", _) => "%".into(),
                (_, Some(e)) if is_numeric(e) => e.attr_str("unit_of_measurement").unwrap_or(" ").to_string(),
                _ => {
                    content.bars.push(Row { entity: id.to_string(), name, color: configured });
                    continue;
                }
            };
            let class = entity.and_then(|e| e.attr_str("device_class")).unwrap_or("");
            let group = if flag(&card["split_device_classes"], false) { format!("{unit}_{class}") } else { unit };
            // Without recorded history the current state is all there is.
            let now;
            let recorded = match (recorded, entity) {
                ([], Some(e)) => {
                    now = [Point { at: e.last_updated, state: Recorded::new(&e.state, None), attributes: Some(Box::new(e.attributes.clone())) }];
                    &now[..]
                }
                (list, _) => list,
            };
            let lines = match content.lines.iter().position(|l| l.unit == group) {
                Some(index) => &mut content.lines[index],
                None => {
                    content.lines.push(Lines { unit: group, series: vec![] });
                    content.lines.last_mut().expect("just added")
                }
            };
            self.series(&mut lines.series, id, &name, configured, entity, recorded);
            let past = past.and_then(|p| p.list.iter().find(|s| s.id == id));
            if let (Some(past), Some(series)) = (past, lines.series.last_mut()) {
                let first = series.points.first().map_or(f64::INFINITY, |p| p.0);
                let values = |kind: &str| past.values.iter().find(|v| v.0 == kind).map(|v| &v.1);
                let (mean, state) = (values("mean"), values("state"));
                let value = |i: usize| [mean, state].into_iter().flatten().map(|v| v[i]).find(|v| v.is_finite());
                let before = past.times.iter().enumerate().take_while(|(_, t)| t.1 < first).map(|(i, t)| (t.1, value(i)));
                let before: Vec<_> = before.filter(|p| p.1.is_some()).collect();
                series.past = before.len();
                series.points.splice(0..0, before);
            }
        }
        for lines in &mut content.lines {
            if let Some((unit, _)) = lines.unit.split_once('_') {
                lines.unit = unit.to_string();
            }
        }
        content
    }

    fn series(&self, out: &mut Vec<Series>, id: &str, name: &str, configured: Option<Rgb>, entity: Option<&Entity>, recorded: &[Point]) {
        let store = self.context.store;
        let domain = crate::store::domain(id);
        let add = |out: &mut Vec<Series>, name: String, value: String, color: Option<Rgb>, area: bool, points| {
            let used = out.iter().filter(|s: &&Series| !s.area).count();
            let color = color.unwrap_or(COLORS[used % COLORS.len()]);
            out.push(Series { entity: id.to_string(), name, value, color, area, hidden: false, points, past: 0 });
        };
        let attribute = |key: &str| -> Vec<(f64, Option<f64>)> {
            recorded.iter().map(|p| (p.at, p.attribute(key).and_then(number))).collect()
        };
        let shown = |key: &str| entity.and_then(|e| format::attribute(store, e, key)).unwrap_or_default();
        let titled = |key: &'static str| format::text(store, key).replace("{name}", name);
        match domain {
            "climate" | "water_heater" => {
                let has_action = recorded.iter().any(|p| p.attribute("hvac_action").is_some());
                let mode_of = |p: &Point| -> String {
                    if domain == "climate" && has_action {
                        let action = p.attribute("hvac_action").and_then(Value::as_str).unwrap_or("");
                        color::action_mode(action).unwrap_or("off").to_string()
                    } else {
                        p.state.text()
                    }
                };
                add(out, titled("current_temperature"), shown("current_temperature"), None, false, attribute("current_temperature"));
                for (mode, color) in [("heat", 0xff6f22), ("cool", 0x2196f3), ("dry", 0xff9800), ("fan_only", 0x00bcd4)] {
                    let area: Vec<_> = recorded
                        .iter()
                        .map(|p| (p.at, p.attribute("current_temperature").and_then(number).filter(|_| mode_of(p) == mode)))
                        .collect();
                    if area.iter().any(|p| p.1.is_some()) {
                        add(out, String::new(), String::new(), Some(color), true, area);
                    }
                }
                let range = recorded.iter().any(|p| {
                    p.attribute("target_temp_high") != p.attribute("target_temp_low")
                });
                if range {
                    let title = |mode| titled("target_temperature_mode").replace("{mode}", format::text(store, mode));
                    add(out, title("high"), shown("target_temp_high"), None, false, attribute("target_temp_high"));
                    add(out, title("low"), shown("target_temp_low"), None, false, attribute("target_temp_low"));
                } else {
                    add(out, titled("target_temperature"), shown("temperature"), None, false, attribute("temperature"));
                }
            }
            "humidifier" => {
                add(out, titled("target_humidity"), shown("humidity"), None, false, attribute("humidity"));
                let current = attribute("current_humidity");
                let has_current = current.iter().any(|p| p.1.is_some());
                let level = if has_current { current.clone() } else { attribute("humidity") };
                if has_current {
                    add(out, titled("current_humidity"), shown("current_humidity"), None, false, current);
                }
                let has_action = recorded.iter().any(|p| p.attribute("action").is_some());
                let area = level
                    .into_iter()
                    .zip(recorded)
                    .map(|((at, v), p)| {
                        let action = p.attribute("action").and_then(Value::as_str);
                        let on = if has_action { matches!(action, Some("humidifying" | "drying")) } else { p.state.text() == "on" };
                        (at, v.filter(|_| on))
                    })
                    .collect();
                add(out, String::new(), String::new(), Some(0x2196f3), true, area);
            }
            _ => {
                let points = recorded.iter().map(|p| (p.at, p.state.number())).collect();
                let value = entity.map(|e| format::state(store, e)).unwrap_or_default();
                add(out, name.to_string(), value, configured, false, points);
            }
        }
    }

    /// The arrow beside the title of a graph, which opens it in a large window.
    pub(crate) fn opener(&self, canvas: &mut Canvas, card: &Value, w: f32) {
        canvas.icon(&format::glyph(self.context.store.locale.forth()), w - 29.0, 37.0, 24.0, self.palette.text);
        canvas.hit(Rect { x: w - 49.0, y: 17.0, w: 40.0, h: 40.0 }, 20.0, Press::Graph(card.to_string().into()));
    }

    /// The legend of one of the charts with lines, which come after the bars.
    fn legend_of(&self, card: &Value, index: usize, lines: &Lines, width: f32) -> Legend {
        let entries = if flag(&card["show_names"], true) { entries(lines) } else { vec![] };
        self.legend(card, &chart_touch::key(card, index + 1), entries, width)
    }

    /// Whether the states of a card are shown as coloured bars.
    pub(crate) fn has_bars(&self, card: &Value) -> bool {
        !self.history_all(card).bars.is_empty()
    }

    pub(crate) fn history_height(&self, card: &Value, w: f32) -> f32 {
        let width = w - BORDER - 32.0;
        let content = self.history_content(card);
        let title = if card["title"].is_string() { TITLE } else { 0.0 };
        if content.bars.is_empty() && content.lines.is_empty() || self.context.store.history_of(&feed(card)).is_none() {
            return BORDER + title + 60.0 + 8.0;
        }
        let chart = (width / 2.0).clamp(200.0, 350.0);
        let slider = if self.zoom(&chart_touch::key(card, 0)).is_some() { BARS_SLIDER } else { 0.0 };
        let bars = if content.bars.is_empty() { 0.0 } else { 16.0 + bars_height(card, content.bars.len()) + slider };
        let lines: f32 = content.lines.iter().enumerate().map(|(i, l)| 8.0 + chart + self.legend_of(card, i, l, width).height()).sum();
        let blocks = content.lines.len() + usize::from(!content.bars.is_empty());
        BORDER + title + bars + lines + 18.0 * blocks.saturating_sub(1) as f32 + 8.0
    }

    pub(crate) fn history(&mut self, card: &Value, area: Rect) {
        let store = self.context.store;
        let palette = self.palette;
        let feed = feed(card);
        let mut canvas = Canvas::default();
        let (left, width) = (17.0, area.w - BORDER - 32.0);
        let mut y = 1.0;
        if let Some(title) = card["title"].as_str() {
            canvas.text(&fit(title, 24.0, false, width - 32.0), left, y + 34.4, 24.0, palette.text, false, Align::Left);
            self.opener(&mut canvas, card, area.w);
            y += TITLE;
        }
        let content = self.history_content(card);
        let loaded = store.history_of(&feed).is_some();
        if !loaded || content.bars.is_empty() && content.lines.is_empty() {
            let text = format::text(store, if loaded { "no_history" } else { "loading_history" });
            canvas.text(text, area.w / 2.0, y + 30.0, 14.0, palette.secondary, false, Align::Center);
            return self.canvas(area, canvas, true, 0.0, quiet());
        }

        // Steps of ten seconds avoid drawing everything again for every event.
        let newest = store.history_of(&feed).into_iter().flat_map(|h| h.values()).filter_map(|p| p.last()).map(|p| p.at).fold(0.0, f64::max);
        let end = ((self.now / 10.0).floor() * 10.0).max(newest.min(self.now + 60.0));
        let mut start = end - hours(card) * 3600.0;
        if flag(&card["start_with_data"], false) {
            let first = store.history_of(&feed).into_iter().flat_map(|h| h.values()).filter_map(|p| p.first()).map(|p| p.at);
            start = first.fold(end - 60.0, f64::min).max(start);
        }
        // What the recorder no longer has is asked for only if something is missing.
        let recorded = |s: &Series| s.points.get(s.past).is_none_or(|p| p.0 <= start + 3600.0);
        if let Some(past) = past_feed(store, card).filter(|f| !self.feeds.contains(f))
            && content.lines.iter().flat_map(|l| &l.series).any(|s| !recorded(s))
        {
            self.feeds.push(past);
        }
        let log = flag(&card["logarithmic_scale"], false);
        // Each chart can show another part of the time.
        // From right to left, the axis with the values is at the right, but time goes on as usual.
        // All of it is drawn the other way round here, because it will be turned around.
        let turned = self.mirrored();
        let part = |index: usize| {
            let zoom = self.zoom(&chart_touch::key(card, index));
            let whole = (end - start) / DAY;
            let (from, to) = zoom.map_or((start, end), |z| z.of((start, end)));
            Part { from, to, ticks: time_axis::ticks(store, from, to, zoom.map_or(whole, |z| whole * z.share()), whole), zoomed: zoom.is_some() }
        };
        let parts: Vec<Part> = (1..=content.lines.len()).map(part).collect();

        // All charts of a card share the width of the labels on the left.
        let axes: Vec<Axis> = content
            .lines
            .iter()
            .zip(&parts)
            .map(|(lines, part)| {
                let values = lines.series.iter().filter(|s| !s.hidden).flat_map(|s| {
                    s.points[part.of(&s.points)].iter().filter_map(|p| p.1).filter(|v| !log || *v > 0.0)
                });
                let (low, high) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
                if log {
                    let (low, high) = if low.is_finite() { (low, high) } else { (1.0, 1.0) };
                    return crate::statistics::log_axis(low, high, card);
                }
                if low.is_finite() { axis(low, high, &lines.unit, card, GAP_OF_DATA) } else { axis(0.0, 1.0, "", card, GAP_OF_DATA) }
            })
            .collect();
        let tick_text = |axis: &Axis, v: f64| {
            let digits = if v == 0.0 { 0 } else { axis.digits };
            format::rounded(v, digits, digits, &store.locale)
        };
        let below = card["label_position"] == "below";
        let names = flag(&card["show_names"], true);
        let mut gutter = if axes.is_empty() { 0.0 } else { 25.0f32 };
        for axis in &axes {
            for v in &axis.ticks {
                gutter = gutter.max(text_width(&tick_text(axis, *v), FONT, false).ceil() + 5.0);
            }
        }
        let mut beside = 0.0f32;
        if names && !below {
            let limit = if card["grid_options"]["columns"].as_u64().unwrap_or(12) <= 12 { 105.0 } else { 185.0 };
            for row in &content.bars {
                let w = text_width(&row.name, FONT, false);
                gutter = gutter.max((w.ceil() + 5.0).min(limit));
                beside = beside.max(w);
            }
        }
        // The place of a chart. Its own labels need a little more room than those of the others.
        let place = |part: &'_ Part, widest: f32| {
            let gutter = gutter.max(widest + 8.0);
            let full = width - 1.0 - gutter;
            // The last label must not leave the card.
            let mut w = full;
            for Tick { at, text, bold, .. } in part.ticks.iter().filter(|t| part.across(t.at, turned) > 0.5) {
                w = w.min((width - gutter - text_width(text, FONT, *bold) / 2.0) / part.across(*at, turned));
            }
            (gutter, w, full)
        };
        let seen = |part: &'_ Part, gutter: f32, w: f32, full: f32| -> Vec<(Tick, f32)> {
            let found = time_axis::visible(&part.ticks, (part.from, part.to), |t| part.across(t, turned) * full, |t| left + gutter + part.across(t, turned) * w);
            found.into_iter().map(|(tick, x)| (tick.clone(), x)).collect()
        };
        let times = |canvas: &mut Canvas, seen: &[(Tick, f32)], y: f32| {
            for (tick, middle) in seen {
                canvas.text(&tick.text, *middle, y, FONT, palette.text, tick.bold, Align::Center);
            }
        };
        let mut below_charts = vec![];
        let mut probes = vec![];

        if !content.bars.is_empty() {
            y += 16.0;
            let height = bars_height(card, content.bars.len());
            let row_height = (height - 40.0) / content.bars.len() as f32;
            let mut generic = HashMap::new();
            let key = chart_touch::key(card, 0);
            let part = part(0);
            let (window, slider) = ((part.from, part.to), if part.zoomed { BARS_SLIDER } else { 0.0 });
            let (gutter, plot_width, full) = place(&part, beside.min(gutter - 5.0));
            let seen = seen(&part, gutter, plot_width, full);
            let plot_left = left + gutter;
            let x = |t: f64| plot_left + part.across(t, turned) * plot_width;
            let place = Rect { x: left, y, w: width, h: height + slider };
            let across = |x: f32| if turned { width - x } else { x };
            let probed = self.probed(&key).map(|at| (across(at.0), at.1)).filter(|at| at.0 >= gutter && at.0 <= gutter + plot_width);
            let mut tip = None;
            for (index, row) in content.bars.iter().enumerate() {
                let middle = y + 10.0 + row_height * (index as f32 + 0.5);
                if names && below {
                    canvas.text(&fit(&row.name, FONT, false, plot_width), plot_left + 2.0, middle + 18.0, FONT, palette.text, false, Align::Left);
                } else if names {
                    canvas.text(&fit(&row.name, FONT, false, gutter - 5.0), plot_left - 5.0, middle, FONT, palette.text, false, Align::Right);
                }
                self.bar(&mut canvas, row, &feed, window, &x, middle, &mut generic);
                if let Some(at) = probed.filter(|at| (at.1 + y - middle).abs() <= row_height / 2.0) {
                    let time = part.at((at.0 - gutter) / plot_width, turned);
                    tip = self.bar_tip(row, &feed, window, time, &mut generic).map(|lines| {
                        let mut marks = Canvas::default();
                        chart_touch::pointer(&mut marks, across(at.0), 10.0, height - 30.0);
                        Tip { place: Place::Level, marks, lines }
                    });
                }
            }
            probes.push((key, place, tip));
            let bottom = y + height - 30.0;
            let marks: String = seen.iter().map(|t| format!("M {:.1} {bottom:.1} v 5 ", t.1)).collect();
            canvas.stroke(marks, palette.divider, 1.0);
            times(&mut canvas, &seen, bottom + 13.0);
            y += height + slider;
        }

        let mut legends: Vec<Legend> = content.lines.iter().enumerate().map(|(i, l)| self.legend_of(card, i, l, width)).collect();
        // Each chart gets the same height together with its legend.
        let room = row_count(card).map(|_| {
            let count = content.lines.len() as f32;
            let separators = (count - f32::from(content.bars.is_empty())).max(0.0) * 18.0;
            (area.h - 1.0 - 8.0 - y - separators) / count.max(1.0) - 8.0
        });
        if let Some(room) = room {
            legends = legends.into_iter().map(|l| l.within(room)).collect();
        }
        for (index, (lines, axis)) in content.lines.iter().zip(&axes).enumerate() {
            if index > 0 || !content.bars.is_empty() {
                canvas.stroke(format!("M {left:.1} {0:.1} H {1:.1}", y + 17.0, left + width), palette.divider, 2.0);
                y += 18.0;
            }
            y += 8.0;
            let chart = room.map_or((width / 2.0).clamp(200.0, 350.0), |room| (room - legends[index].height()).max(LOWEST));
            let part = &parts[index];
            let slider = if part.zoomed { zoom::SPACE } else { 0.0 };
            let (top, bottom) = (y + PLOT_TOP, y + chart - PLOT_BOTTOM - slider);
            let widest = axis.ticks.iter().map(|v| text_width(&tick_text(axis, *v), FONT, false)).fold(0.0, f32::max);
            let (gutter, plot_width, full) = place(part, widest);
            let seen = seen(part, gutter, plot_width, full);
            let (plot_left, right) = (left + gutter, left + gutter + plot_width);
            let x = |t: f64| plot_left + part.across(t, turned) * plot_width;
            let height = |v: f64| if log { v.max(axis.min).log10() } else { v };
            let scale = |v: f64| bottom - ((height(v) - height(axis.min)) / (height(axis.max) - height(axis.min))) as f32 * (bottom - top);
            canvas.text(&lines.unit, plot_left, y + 5.0, FONT, palette.text, false, Align::Left);
            let mut grid = String::new();
            for v in &axis.ticks {
                let _ = write!(grid, "M {:.1} {:.1} H {right:.1} ", plot_left - 5.0, scale(*v));
                if axis.is_labelled(*v, &scale) {
                    canvas.text(&tick_text(axis, *v), plot_left - 5.0, scale(*v) - 0.5, FONT, palette.text, false, Align::Right);
                }
            }
            for t in &part.ticks {
                let _ = write!(grid, "M {:.1} {top:.1} V {bottom:.1} ", x(t.at));
            }
            seen.iter().for_each(|t| _ = write!(grid, "M {:.1} {bottom:.1} v 5 ", t.1));
            let _ = write!(grid, "M {plot_left:.1} {top:.1} V {bottom:.1} M {right:.1} {top:.1} V {bottom:.1}");
            canvas.stroke(grid, palette.divider, 1.0);
            times(&mut canvas, &seen, bottom + 13.0);
            // Values outside of a fixed axis stay inside of the chart.
            let clamped = |v: f64| scale(v).clamp(top, bottom);
            for s in &lines.series {
                if s.area {
                    canvas.fill(step_area(&s.points[part.seen(&s.points)], x, clamped, part.to, bottom), rgb(s.color).with_alpha(0.35));
                }
            }
            for s in lines.series.iter().filter(|s| !s.area && !s.hidden) {
                let shown = part.seen(&s.points);
                let recorded = &s.points[s.past.clamp(shown.start, shown.end)..shown.end];
                if s.past > shown.start {
                    let past = &s.points[shown.start..(s.past + 1).min(shown.end)];
                    let until = recorded.first().map_or(part.to, |p| p.0);
                    canvas.stroke(step_line(past, x, clamped, until), rgb(s.color).with_alpha(0.5), 1.5);
                }
                canvas.stroke(step_line(recorded, x, clamped, part.to), rgb(s.color), 1.5);
            }
            let key = chart_touch::key(card, index + 1);
            let inside = |at: &(f32, f32)| at.0 >= gutter && at.0 <= gutter + plot_width && (top..=bottom).contains(&(at.1 + y));
            let across = |x: f32| if turned { width - x } else { x };
            let tip = self.probed(&key).map(|at| (across(at.0), at.1)).filter(inside).and_then(|at| {
                let time = part.at((at.0 - gutter) / plot_width, turned);
                self.lines_tip(lines, (part.from, part.to), time, (top - y, bottom - y), &|t| across(x(t) - left), &|v| clamped(v) - y)
            });
            probes.push((key, Rect { x: left, y, w: width, h: chart }, tip));
            y += chart;
            below_charts.push(y);
            y += legends[index].height();
        }
        self.canvas(area, canvas, true, 0.0, quiet());
        for (key, place, tip) in probes {
            self.time_probe(&key, Rect { x: area.x + place.x, y: area.y + place.y, ..place }, tip);
        }
        for (legend, y) in legends.iter().zip(below_charts) {
            self.draw_legend(legend, area.x + left, area.y + y);
        }
    }

    /// The values of all lines at the recorded time that is nearest.
    fn lines_tip(
        &self,
        lines: &Lines,
        (start, end): (f64, f64),
        time: f64,
        (top, bottom): (f32, f32),
        x: &dyn Fn(f64) -> f32,
        y: &dyn Fn(f64) -> f32,
    ) -> Option<Tip> {
        let store = self.context.store;
        let shown = || lines.series.iter().filter(|s| !s.area && !s.hidden && !s.points.is_empty());
        let recorded = shown().flat_map(|s| s.points.iter().map(|p| p.0.max(start)).filter(|t| *t <= end).chain([end]));
        let time = chart_touch::nearest(recorded, time)?;
        let mut marks = Canvas::default();
        chart_touch::pointer(&mut marks, x(time), top, bottom);
        let mut rows = vec![Line::plain(format::exact_date_time(store, &local(time)))];
        for s in shown() {
            let Some((value, right_then)) = s.at(time, start, end) else { continue };
            if right_then {
                chart_touch::point(&mut marks, x(time), y(value), POINT, rgb(s.color));
            }
            let text = match store.get(&s.entity) {
                Some(e) => format::state(store, &Entity { state: value.to_string(), ..e.clone() }),
                None => format::with_unit(format::number(&value.to_string(), None, &store.locale), lines.unit.trim(), &store.locale),
            };
            rows.push(Line::dot(rgb(s.color), format!("{}: {text}", s.name)));
            if s.past > 0 {
                let recorded = s.points.get(s.past).is_some_and(|p| p.0 <= time);
                let source = format::text(store, if recorded { "source_history" } else { "source_stats" });
                rows.push(Line::plain(format!("\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}{source}")));
            }
        }
        Some(Tip { place: Place::Top, marks, lines: rows })
    }

    /// The states of an entity with the times at which they began.
    fn states(&self, row: &Row, feed: &Feed) -> Vec<(f64, String)> {
        let mut list: Vec<(f64, String)> = vec![];
        let mut last = None;
        for p in points(self.context.store, feed, &row.entity) {
            if last != Some(&p.state) {
                list.push((p.at, p.state.text()));
                last = Some(&p.state);
            }
        }
        if let (true, Some(e)) = (list.is_empty(), self.context.store.get(&row.entity)) {
            list.push((e.last_changed, e.state.clone()));
        }
        list
    }

    fn state_text(&self, entity: Option<&Entity>, state: &str) -> String {
        entity.map_or_else(|| state.to_string(), |e| format::state(self.context.store, &Entity { state: state.to_string(), ..e.clone() }))
    }

    /// What an entity did at a time, and for how long.
    fn bar_tip(&self, row: &Row, feed: &Feed, window: (f64, f64), time: f64, generic: &mut HashMap<String, Rgb>) -> Option<Vec<Line>> {
        let store = self.context.store;
        let list = self.states(row, feed);
        let index = list.iter().rposition(|s| s.0 <= time)?;
        let from = list[index].0.max(window.0);
        let until = list.get(index + 1).map_or(window.1, |n| n.0);
        let entity = store.get(&row.entity);
        let color = self.state_shade(entity, row, &list[index].1, generic)?;
        Some(vec![
            Line::title(row.name.clone()),
            Line::dot(rgb(color), self.state_text(entity, &list[index].1)),
            Line::plain(format::exact_date_time(store, &local(from))),
            Line::plain(format::exact_date_time(store, &local(until))),
            Line::plain(format!("{}: {}", format::text(store, "duration"), lasting(until - from))),
        ])
    }

    #[allow(clippy::too_many_arguments)]
    fn bar(&self, canvas: &mut Canvas, row: &Row, feed: &Feed, window: (f64, f64), x: &dyn Fn(f64) -> f32, middle: f32, generic: &mut HashMap<String, Rgb>) {
        let store = self.context.store;
        let entity = store.get(&row.entity);
        let list = self.states(row, feed);
        for (index, (from, state)) in list.iter().enumerate() {
            let until = list.get(index + 1).map_or(window.1, |n| n.0);
            let (a, b) = (x(*from), x(until));
            let turned = a > b;
            let (a, b) = (a.min(b), a.max(b));
            let Some(color) = self.state_shade(entity, row, state, generic) else { continue };
            if until < window.0 || b - a < 0.3 {
                continue;
            }
            canvas.fill(format!("M {a:.1} {:.1} H {b:.1} V {:.1} H {a:.1} Z", middle - 10.0, middle + 10.0), rgb(color));
            let text = self.state_text(entity, state);
            if text_width(&text, FONT, false).ceil() < b - a - 8.0 {
                let ink = if is_light(color) { Color::from_rgb_u8(0, 0, 0) } else { Color::from_rgb_u8(255, 255, 255) };
                let (start, align) = if turned { (b - 4.0, Align::Right) } else { (a + 4.0, Align::Left) };
                canvas.text(&text, start, middle, FONT, ink, false, align);
            }
        }
    }

    /// Colours of states, as the bar of the entity shows them.
    pub(crate) fn shades(&self, entity: &Entity, feed: &Feed, states: &[&str]) -> Vec<Option<Rgb>> {
        let row = Row { entity: entity.id.clone(), name: String::new(), color: None };
        let mut generic = HashMap::new();
        for (_, state) in self.states(&row, feed) {
            self.state_shade(Some(entity), &row, &state, &mut generic);
        }
        states.iter().map(|state| self.state_shade(Some(entity), &row, state, &mut generic)).collect()
    }

    /// Colour of a state in a bar. Unavailable leaves a gap.
    fn state_shade(&self, entity: Option<&Entity>, row: &Row, state: &str, generic: &mut HashMap<String, Rgb>) -> Option<Rgb> {
        match state {
            "unavailable" => return None,
            "unknown" => return Some(0x606060),
            _ => {}
        }
        if let Some(e) = entity {
            let e = Entity { state: state.to_string(), ..e.clone() };
            let zone = matches!(e.domain(), "person" | "device_tracker") && !matches!(state, "home" | "not_home");
            if !zone && let Some(color) = color::state_color(&e, self.disabled) {
                return Some(row.color.filter(|_| color::is_active(&e)).unwrap_or(color));
            }
            let options = e.attr("options").and_then(Value::as_array);
            if let Some(index) = options.and_then(|o| o.iter().position(|v| v == state)) {
                return Some(COLORS[index % COLORS.len()]);
            }
        }
        let next = COLORS[generic.len() % COLORS.len()];
        Some(*generic.entry(state.to_string()).or_insert(next))
    }
}

fn bars_height(card: &Value, rows: usize) -> f32 {
    let below = card["label_position"] == "below" && flag(&card["show_names"], true);
    rows as f32 * if below { 64.0 } else { ROW } + 30.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chosen_ends_have_labels() {
        let a = axis(6.2, 20.0, "", &json!({"min_y_axis": 0, "max_y_axis": 17.3}), 0.02);
        assert_eq!(a.ticks, [0.0, 3.0, 6.0, 9.0, 12.0, 15.0, 17.3]);
        let near = |tick| a.is_labelled(tick, &|v| 200.0 - v as f32 * 5.0);
        assert!(!near(17.3) && near(15.0) && near(0.0));
        assert!(a.is_labelled(17.3, &|v| 200.0 - v as f32 * 10.0));
    }

    #[test]
    fn small_steps_become_a_slope() {
        let points: Vec<_> = (0..6).map(|n| (n as f64 * 0.5, Some(n as f64 * 0.5))).collect();
        let path = step_line(&points, |t| t as f32, |v| v as f32, 3.0);
        assert_eq!(path, "M 0.0 0.0 L 0.5 0.5 L 1.0 1.0 L 1.5 1.5 L 2.0 2.0 L 2.5 2.5");
    }

    /// Statistics are only asked for if states are missing, and end where those begin.
    #[test]
    fn statistics_come_before_the_states() {
        const NOW: f64 = 1_000_000.0;
        let card = json!({"type": "history-graph", "entities": ["sensor.a"], "hours_to_show": 48});
        let new_store = || {
            let mut store = Store::new("en");
            let sensor = json!({"s": "5", "a": {"unit_of_measurement": "W", "state_class": "measurement"}, "lc": NOW});
            store.apply_states(&json!({"a": {"sensor.a": sensor}}));
            store
        };
        let mut store = new_store();
        let ago = |hours: f64| NOW - hours * 3600.0;
        let states = |first: f64| json!({"states": {"sensor.a": [{"s": "4", "a": {}, "lu": ago(first)}]}, "start_time": ago(48.0), "end_time": NOW});
        let past = past_feed(&store, &card).unwrap();
        let asks = |store: &Store| {
            let mut builder = Builder::new(store, 500.0, true, NOW);
            builder.history(&card, Rect { x: 0.0, y: 0.0, w: 500.0, h: 300.0 });
            builder.feeds.contains(&past)
        };
        store.apply_feed(feed(&card), &states(48.0), NOW);
        assert!(!asks(&store));
        let mut store = new_store();
        store.apply_feed(feed(&card), &states(24.0), NOW);
        let rows: Vec<Value> = (0..48).map(|n| json!({"start": ago(48.0 - n as f64) * 1000.0, "end": ago(47.0 - n as f64) * 1000.0, "mean": n})).collect();
        store.apply_feed(past.clone(), &json!({"statistics": {"sensor.a": rows}, "info": []}), NOW);
        assert!(asks(&store));
        let content = Builder::new(&store, 500.0, true, NOW).history_all(&card);
        let line = &content.lines[0].series[0];
        assert_eq!((line.past, line.points.len(), line.points[22].1, line.points[23].1), (23, 24, Some(22.0), Some(4.0)));
        assert!(past_feed(&store, &json!({"entities": ["sensor.a"], "hours_to_show": 0.5})).is_none());
    }

    #[test]
    fn a_line_has_the_value_that_was_valid() {
        let points = vec![(0.0, Some(1.0)), (10.0, Some(3.0)), (20.0, None), (30.0, Some(2.0))];
        let line = Series { entity: "sensor.a".into(), name: "A".into(), value: String::new(), color: 0, area: false, hidden: false, points, past: 0 };
        let at = |time| line.at(time, 5.0, 40.0);
        assert_eq!(at(10.0), Some((3.0, true)));
        assert_eq!(at(15.0), Some((3.0, false)));
        // At the edges of the chart the state from before counts.
        assert_eq!((at(5.0), at(40.0)), (Some((1.0, true)), Some((2.0, true))));
        assert_eq!(at(20.0), None);
        assert_eq!(at(25.0), Some((3.0, false)));
        assert_eq!(line.at(-1.0, -5.0, 40.0), None);
    }

    #[test]
    fn a_part_starts_with_the_state_before_it() {
        let points: Vec<_> = (0..10).map(|t| (f64::from(t) * 10.0, Some(1.0))).collect();
        let part = |from, to, zoomed| Part { from, to, ticks: vec![], zoomed };
        let zoomed = part(35.0, 55.0, true);
        // The axis also has room for the next point.
        assert_eq!((zoomed.seen(&points), zoomed.of(&points)), (3..6, 3..7));
        assert_eq!((zoomed.share(45.0), zoomed.share(90.0), zoomed.at(0.5, false)), (0.5, 1.0, 45.0));
        assert_eq!((zoomed.across(40.0, true), zoomed.at(0.75, true)), (0.75, 40.0));
        assert_eq!(part(35.0, 90.0, false).seen(&points), 0..10);
        assert_eq!(part(200.0, 300.0, true).seen(&points), 9..10);
        assert_eq!(part(200.0, 300.0, true).seen(&[]), 0..0);
    }

    #[test]
    fn durations_are_as_short_as_possible() {
        assert_eq!([3725.4, 107.0, 9.0, 1.05].map(lasting), ["1:02:05", "1:47", "9", "1.050"]);
    }

    #[test]
    fn axes_have_round_steps() {
        let a = axis(6.7, 17.3, "°C", &json!({}), 0.02);
        assert_eq!((a.min, a.max, a.ticks.len(), a.digits), (6.0, 18.0, 7, 0));
        let a = axis(48.0, 72.0, "%", &json!({}), 0.02);
        assert_eq!((a.min, a.max), (45.0, 75.0));
        // Never beyond 100 %, nor below zero.
        let a = axis(0.0, 100.0, "%", &json!({}), 0.02);
        assert_eq!((a.min, a.max), (0.0, 100.0));
        let a = axis(20.0, 20.0, "°C", &json!({}), 0.02);
        assert!(a.min < 20.0 && a.max > 20.0);
        let a = axis(1.0, 1.2, "", &json!({}), 0.02);
        assert_eq!(a.digits, 2);
        let a = axis(10.0, 20.0, "", &json!({"min_y_axis": 0, "max_y_axis": 15}), 0.02);
        assert_eq!((a.min, a.max), (0.0, 15.0));
    }

    #[test]
    fn lines_hold_their_value_and_have_gaps() {
        let points = [(0.0, Some(1.0)), (10.0, Some(3.0)), (20.0, None), (30.0, Some(2.0))];
        let path = step_line(&points, |t| t as f32, |v| v as f32, 40.0);
        assert_eq!(path, "M 0.0 1.0 H 10.0 V 3.0 H 20.0 M 30.0 2.0 H 40.0");
        let area = step_area(&points[..2], |t| t as f32, |v| v as f32, 20.0, 9.0);
        assert!(area.ends_with("H 20.0 V 9.0 Z"), "{area}");
    }

    #[test]
    fn many_points_stay_a_short_path() {
        let points: Vec<_> = (0..50_000).map(|i| (f64::from(i), Some(f64::from(i % 7)))).collect();
        let path = step_line(&points, |t| t as f32 / 250.0, |v| v as f32, 50_000.0);
        assert!(path.len() < 20_000, "{}", path.len());
    }
}
