//! The custom card `mini-graph-card`: a value with its history as a graph.
//!
//! How it groups readings, scales and colours them follows version 0.13.0 of
//! the original, see NOTICE.md. What only shows while a mouse is over the
//! card is left out.

use crate::canvas::{self, Canvas, Face, fit_styled, styled_width};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, as_config, flag, none};
use crate::css;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::store::{Entity, Feed, Recorded, Store};
use chrono::{DateTime, Days, Duration, NaiveTime, TimeZone, Timelike};
use crate::zones::Local;
use serde_json::{Value, json};
use slint::Color;
use std::fmt::Write;

/// Width of the drawing that the sizes in the configuration refer to.
const VIEW: f32 = 500.0;
const MAX_BARS: f64 = 96.0;
const ICON: f32 = 24.0;
const PAD: f32 = 16.0;

const COLORS: [&str; 13] = [
    "var(--accent-color)", "#3498db", "#e74c3c", "#9b59b6", "#f1c40f", "#2ecc71", "#1abc9c", "#34495e", "#e67e22",
    "#7f8c8d", "#27ae60", "#2980b9", "#8e44ad",
];

pub(crate) struct MiniGraphCard;

impl Card for MiniGraphCard {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        match Graph::new(ui, card) {
            Ok(graph) => graph.layout(width).height,
            Err(_) => crate::cards::ROW,
        }
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        let hours = hours(card);
        let mut plain = vec![];
        let mut out = vec![];
        for entity in entities(card).iter().filter(|e| flag(&e["show_graph"], true)) {
            let Some(id) = entity["entity"].as_str().map(str::to_string) else { continue };
            match feed(entity, hours) {
                Some(feed @ Feed::Attribute { .. }) if !out.contains(&feed) => out.push(feed),
                Some(Feed::History { .. }) if !plain.contains(&id) => plain.push(id),
                _ => {}
            }
        }
        // One request for each, because the same entity is often in other cards.
        out.extend(plain.into_iter().map(|id| Feed::History { entities: vec![id], hours: hours.to_string() }));
        out
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        match Graph::new(ui, card) {
            Ok(graph) => graph.draw(ui, area),
            Err(message) => ui.notice(area, &message),
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).filter(|v| v.is_finite())
}

/// The number at the start of a text.
fn leading(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    let end = text.find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+' | 'e' | 'E')).unwrap_or(text.len());
    (1..=end).rev().find_map(|end| text.get(..end)?.parse().ok()).filter(|v: &f64| v.is_finite())
}

fn entities(card: &Value) -> Vec<Value> {
    card["entities"].as_array().into_iter().flatten().map(as_config).collect()
}

fn hours(card: &Value) -> f64 {
    number(&card["hours_to_show"]).filter(|h| *h > 0.0).unwrap_or(24.0).min(87600.0)
}

fn feed(entity: &Value, hours: f64) -> Option<Feed> {
    let id = entity["entity"].as_str()?.to_string();
    let hours = hours.to_string();
    Some(match entity["attribute"].as_str() {
        Some(path) => Feed::Attribute { entity: id, path: path.into(), hours },
        None => Feed::History { entities: vec![id], hours },
    })
}

/// How a browser places a line of text: half of what it needs, and its middle
/// in a line of the given height.
fn middle(size: f32, line: f32) -> f32 {
    let (above, below) = canvas::line_space(size);
    ((line - above - below) / 2.0).floor() + (above + below) / 2.0
}

fn line(size: f32) -> f32 {
    let (above, below) = canvas::line_space(size);
    above + below
}

/// One value for each part of the time, from the oldest to the latest.
fn group(history: &[(f64, f64)], end: f64, hours: f64, per_hour: f64, how: &str) -> Vec<f64> {
    let count = (hours * per_hour).ceil().clamp(1.0, 20000.0) as usize;
    let mut groups: Vec<Vec<f64>> = vec![vec![]; count];
    for (at, value) in history {
        let place = hours * per_hour - (end - at) / 3600.0 * per_hour;
        if place <= 0.0 {
            // Of the older ones, the last is still valid at the start.
            groups[0] = vec![*value];
        } else if let Some(group) = groups.get_mut(place as usize) {
            group.push(*value);
        }
    }
    let Some(mut last) = groups.iter().find_map(|g| g.last().copied()) else { return vec![] };
    let low = |g: &[f64]| g.iter().copied().fold(f64::INFINITY, f64::min);
    let high = |g: &[f64]| g.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let changes = matches!(how, "delta" | "diff");
    groups
        .iter_mut()
        .map(|g| {
            let (Some(first), Some(latest)) = (g.first().copied(), g.last().copied()) else {
                return if changes { 0.0 } else { last };
            };
            last = latest;
            match how {
                "median" => {
                    g.sort_by(f64::total_cmp);
                    (g[(g.len() - 1) / 2] + g[g.len() / 2]) / 2.0
                }
                "max" => high(g),
                "min" => low(g),
                "first" => first,
                "last" => latest,
                "sum" => g.iter().sum(),
                "delta" => high(g) - low(g),
                "diff" => latest - first,
                _ => g.iter().sum::<f64>() / g.len() as f64,
            }
        })
        .collect()
}

/// Lower and upper end of an axis. A limit such as "~50" gives way to the data.
fn bounds(series: &[&[f64]], low: &Value, high: &Value, least: &Value) -> (f64, f64) {
    let soft = |v: &Value| v.as_str().is_some_and(|t| t.starts_with('~'));
    let limit = |v: &Value| if soft(v) { v.as_str()?[1..].trim().parse().ok() } else { number(v) };
    let values = || series.iter().flat_map(|s| s.iter().copied());
    let end = |setting: &Value, widen: fn(f64, f64) -> f64, none: f64| match limit(setting) {
        Some(limit) if soft(setting) => values().fold(limit, widen),
        Some(limit) => limit,
        None => Some(values().fold(none, widen)).filter(|v| v.is_finite()).unwrap_or(0.0),
    };
    let (mut min, mut max) = (end(low, f64::min, f64::INFINITY), end(high, f64::max, f64::NEG_INFINITY));
    let missing = number(least).unwrap_or(0.0) - (max - min).abs();
    if missing > 0.0 {
        let gives = |this: &Value, other: &Value| f64::from(!((!this.is_null() && !soft(this)) || other.is_null()));
        let (below, above) = match (gives(low, high), gives(high, low)) {
            (0.0, 0.0) => (0.5, 0.5),
            (a, b) => (a / (a + b), b / (a + b)),
        };
        min -= missing * below;
        max += missing * above;
    }
    (min, max)
}

fn mix(a: Color, b: Color, part: f64) -> Color {
    let channel = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * part).round() as u8;
    Color::from_argb_u8(channel(a.alpha(), b.alpha()), channel(a.red(), b.red()), channel(a.green(), b.green()), channel(a.blue(), b.blue()))
}

/// The colours of `color_thresholds`, from the highest value to the lowest.
fn thresholds(card: &Value, palette: &canvas::Palette) -> Result<Vec<(f64, Color)>, String> {
    let list = card["color_thresholds"].as_array().map_or(&[][..], Vec::as_slice);
    let color = |stop: &Value| css::color(stop["color"].as_str().or(stop.as_str()).unwrap_or(""), palette).unwrap_or(palette.text);
    let values: Vec<Option<f64>> = list.iter().map(|s| number(&s["value"])).collect();
    let mut out = vec![];
    for (index, stop) in list.iter().enumerate() {
        // Without a value, it is evenly between its neighbours.
        let left = (0..=index).rev().find_map(|i| Some((i, values[i]?)));
        let right = (index..list.len()).find_map(|i| Some((i, values[i]?)));
        let (Some((from, low)), Some((to, high))) = (left, right) else {
            return Err("mini-graph-card: the first and last color threshold need a value".into());
        };
        let part = if to > from { (index - from) as f64 / (to - from) as f64 } else { 0.0 };
        out.push((low + (high - low) * part, color(stop)));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    if card["color_thresholds_transition"].as_str().is_some_and(|t| t != "smooth") {
        let next: Vec<Color> = (0..out.len()).map(|i| out[(i + 1).min(out.len() - 1)].1).collect();
        out = out.iter().zip(next).flat_map(|(stop, next)| [*stop, (stop.0 - 0.0001, next)]).collect();
    }
    Ok(out)
}

/// The colour for a value.
fn blend(stops: &[(f64, Color)], value: f64) -> Option<Color> {
    let index = stops.iter().position(|s| s.0 < value);
    Some(match index {
        Some(0) => stops[0].1,
        Some(i) => mix(stops[i - 1].1, stops[i].1, (stops[i - 1].0 - value) / (stops[i - 1].0 - stops[i].0)),
        None => stops.last()?.1,
    })
}

fn log(value: f64) -> f64 {
    value.max(1.0).log10()
}

type Dot = (f32, f32);

fn between(a: Dot, b: Dot, part: f32) -> Dot {
    (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
}

/// The line through the points as short straight pieces. A smooth one is
/// curved from the middle of one stretch to the middle of the next.
fn trace(points: &[Dot], smooth: bool, step: f32) -> Vec<Dot> {
    fn piece(out: &mut Vec<Dot>, a: Dot, by: Dot, b: Dot, step: f32) {
        let length = (by.0 - a.0).hypot(by.1 - a.1) + (b.0 - by.0).hypot(b.1 - by.1);
        let steps = (length / step).ceil().clamp(1.0, 64.0);
        out.extend((1..=steps as u32).map(|i| {
            let part = i as f32 / steps;
            between(between(a, by, part), between(by, b, part), part)
        }));
    }
    let Some(first) = points.first() else { return vec![] };
    let mut out = vec![*first];
    let mut last = *first;
    for (index, point) in points.iter().enumerate().skip(1) {
        let middle = between(points[index - 1], *point, 0.5);
        let (by, to) = if smooth { (points[index - 1], middle) } else { (middle, *point) };
        piece(&mut out, last, by, to, step);
        last = to;
    }
    if smooth {
        let end = points[points.len() - 1];
        piece(&mut out, last, between(last, end, 0.5), end, step);
    }
    thin(out)
}

/// Of many points in the same half pixel, only the ends and extremes count.
fn thin(points: Vec<Dot>) -> Vec<Dot> {
    let mut out = Vec::with_capacity(points.len());
    for column in points.chunk_by(|a, b| (a.0 * 2.0).floor() == (b.0 * 2.0).floor()) {
        if column.len() <= 4 {
            out.extend(column);
            continue;
        }
        let extreme = |sign: f32| (0..column.len()).max_by(|&a, &b| (sign * column[a].1).total_cmp(&(sign * column[b].1))).unwrap_or(0);
        let mut kept = [0, extreme(1.0), extreme(-1.0), column.len() - 1];
        kept.sort_unstable();
        out.extend(kept.map(|i| column[i]));
    }
    out
}

fn path(points: &[Dot]) -> String {
    let mut out = String::with_capacity(points.len() * 14);
    for (index, (x, y)) in points.iter().enumerate() {
        let _ = write!(out, "{} {x:.2} {y:.2} ", if index == 0 { "M" } else { "L" });
    }
    out
}

/// The inside of the card, whose lower corners cut off the graph.
struct Frame {
    left: f32,
    right: f32,
    bottom: f32,
    /// At the left and at the right.
    radius: [f32; 2],
}

impl Frame {
    /// The lowest visible place at `x`.
    fn floor(&self, x: f32) -> f32 {
        let cut = |radius: f32, inside: f32| {
            let side = radius - inside.clamp(0.0, radius);
            radius - (radius * radius - side * side).max(0.0).sqrt()
        };
        self.bottom - cut(self.radius[0], x - self.left).max(cut(self.radius[1], self.right - x))
    }

    /// The area below a line, as far as it is between two heights.
    fn below(&self, line: &[Dot], (top, bottom): (f32, f32)) -> Option<String> {
        let (first, last) = (line.first()?.0, line.last()?.0);
        let mut around: Vec<Dot> = vec![];
        let mut add = |x: f32, y: f32| {
            let dot = (x, y.clamp(top, bottom).min(self.floor(x)));
            // Level stretches need only their ends.
            if let [.., a, b] = around[..]
                && a.1 == dot.1
                && b.1 == dot.1
            {
                around.pop();
            }
            around.push(dot);
        };
        line.iter().for_each(|p| add(p.0, p.1));
        add(last, bottom);
        let corner = |from: f32, radius: f32| (0..=8).map(move |i| from - radius * i as f32 / 8.0);
        for x in corner(self.right, self.radius[1]).chain(corner(self.left + self.radius[0], self.radius[0])).filter(|x| *x > first && *x < last) {
            add(x, bottom);
        }
        add(first, bottom);
        around.iter().any(|p| p.1 < bottom.min(self.floor(p.0)) - 0.01).then(|| path(&around) + "Z")
    }
}

/// A value with its unit in one size.
struct Reading {
    value: String,
    unit: String,
    /// Of the text around it: the value is 2.4 times as big.
    size: f32,
    color: Color,
    dot: Option<Color>,
    /// Index of the entity.
    index: usize,
}

impl Reading {
    fn height(&self) -> f32 {
        2.4 * 1.2 * self.size
    }

    fn width(&self) -> f32 {
        styled_width(&self.value, 2.4 * self.size, Face::Light) + 3.5 + styled_width(&self.unit, 1.4 * self.size, Face::Regular)
    }

    fn draw(&self, canvas: &mut Canvas, x: f32, y: f32, room: f32) {
        let (big, small) = (2.4 * self.size, 1.4 * self.size);
        let unit = styled_width(&self.unit, small, Face::Regular);
        let value = fit_styled(&self.value, big, Face::Light, (room - 3.5 - unit).max(big));
        canvas.styled(&value, x, y + middle(big, self.height()), big, self.color, Face::Light);
        let left = x + styled_width(&value, big, Face::Light) + 3.5;
        let line = 1.6 * small;
        canvas.styled(&self.unit, left, y + self.height() - line + middle(small, line), small, self.color.with_alpha(0.6), Face::Regular);
    }
}

/// Where the parts are, with the top left corner of the card as the origin.
struct Layout {
    height: f32,
    left: f32,
    /// Between the paddings.
    inner: f32,
    header: f32,
    states: f32,
    info: f32,
    legend: f32,
    /// Entries of the legend in rows, with their texts and widths.
    entries: Vec<Vec<(usize, String, f32)>>,
    /// Size of the graph.
    graph: (f32, f32),
}

struct Graph<'a> {
    card: &'a Value,
    store: &'a Store,
    palette: canvas::Palette,
    now: DateTime<Local>,
    entities: Vec<Value>,
    states: Vec<&'a Entity>,
    stops: Vec<(f64, Color)>,
    /// Name of the diagram: "line", "bar" or nothing.
    kind: &'a str,
    size: f32,
    header_size: f32,
    grouped: bool,
    /// Whether it is laid out with a border that it does not have.
    part: bool,
    hours: f64,
    per_hour: f64,
    line_width: f32,
    /// By entity: the history, and its values for the graph.
    history: Vec<Vec<(f64, f64)>>,
    series: Vec<Vec<f64>>,
}

impl<'a> Graph<'a> {
    fn new(ui: &Builder<'a>, card: &'a Value) -> Result<Self, String> {
        let store = ui.context.store;
        let entities = entities(card);
        if entities.is_empty() {
            return Err("mini-graph-card: entities are missing".into());
        }
        let mut states = vec![];
        for entity in &entities {
            let id = entity["entity"].as_str().unwrap_or("?");
            states.push(store.get(id).ok_or_else(|| format!("{}: {id}", format::text(store, "not_found")))?);
        }
        let kind = match &card["show"]["graph"] {
            Value::Null | Value::Bool(true) => "line",
            Value::Bool(false) => "",
            other => other.as_str().unwrap_or("line"),
        };
        let hours = hours(card);
        let mut per_hour = match card["group_by"].as_str() {
            Some("date") => 1.0 / 24.0,
            Some("hour") => 1.0,
            _ => number(&card["points_per_hour"]).filter(|p| *p > 0.0).unwrap_or(0.5),
        };
        if kind == "bar" {
            per_hour = per_hour.min(MAX_BARS / (hours * entities.len() as f64));
        }
        let mut graph = Self {
            stops: thresholds(card, &ui.palette)?,
            card,
            store,
            palette: ui.palette,
            now: DateTime::from_timestamp_millis((ui.now * 1000.0) as i64).unwrap_or_default().with_timezone(&Local),
            states,
            kind,
            size: number(&card["font_size"]).filter(|s| *s > 0.0).map_or(14.0, |s| s as f32 * 0.14),
            header_size: number(&card["font_size_header"]).filter(|s| *s > 0.0).unwrap_or(14.0) as f32,
            grouped: flag(&card["group"], false),
            part: ui.edge > 0.0,
            hours,
            per_hour,
            line_width: number(&card["line_width"]).map_or(5.0, |w| w.max(0.0) as f32),
            history: vec![],
            series: vec![],
            entities,
        };
        let end = graph.end().timestamp_millis() as f64 / 1000.0;
        for entity in &graph.entities {
            let history = graph.readings(entity, end - hours * 3600.0);
            let how = entity["aggregate_func"].as_str().or(card["aggregate_func"].as_str()).unwrap_or("avg");
            let points = match history.last() {
                Some(last) if flag(&entity["fixed_value"], false) => vec![*last, *last],
                _ => history.clone(),
            };
            graph.series.push(group(&points, end, hours, per_hour, how));
            graph.history.push(history);
        }
        Ok(graph)
    }

    fn shows(&self, key: &str, default: bool) -> bool {
        flag(&self.card["show"][key], default)
    }

    fn visible(&self, index: usize) -> bool {
        flag(&self.entities[index]["show_graph"], true)
    }

    /// End of the graph: now, or that of the current hour or day.
    fn end(&self) -> DateTime<Local> {
        let now = self.now;
        let local = |day: chrono::NaiveDate, time| Local.from_local_datetime(&day.and_time(time)).earliest();
        match self.card["group_by"].as_str() {
            Some("date") => local(now.date_naive() + Days::new(1), NaiveTime::MIN),
            Some("hour") => now.with_minute(0).and_then(|t| t.with_second(0)).map(|t| t + Duration::hours(1)),
            _ => None,
        }
        .unwrap_or(now)
    }

    /// The numbers of an entity since `start`.
    fn readings(&self, entity: &Value, start: f64) -> Vec<(f64, f64)> {
        let recorded = feed(entity, self.hours)
            .and_then(|feed| self.store.history.get(&feed))
            .and_then(|all| all.get(entity["entity"].as_str()?));
        let map = self.card["state_map"].as_array();
        let value = |state: &Recorded| {
            let index = map.and_then(|map| map.iter().position(|s| mapped(s) == state.text()));
            index.map(|i| i as f64).or_else(|| match state {
                Recorded::Number(number) => Some(*number),
                Recorded::Text(text) => leading(text),
            })
        };
        let points = recorded.into_iter().flatten();
        points.filter_map(|p| Some((p.at.max(start), value(&p.state)?))).collect()
    }

    /// The state as text and, if it is one, as a number.
    fn state(&self, index: usize) -> (String, Option<f64>) {
        let series = &self.series[index];
        if self.card["show"]["state"] == "last"
            && let Some(last) = series.last()
        {
            let before = series.len().checked_sub(2).map_or(last, |i| &series[i]);
            let value = if self.smooth(index) { (last + before) / 2.0 } else { *last };
            return (self.label(value), Some(value));
        }
        let entity = self.states[index];
        let text = match self.entities[index]["attribute"].as_str() {
            Some(path) => match attribute(&Value::Object(entity.attributes.clone()), path) {
                Value::String(text) => text,
                Value::Null => return ("—".into(), None),
                other => other.to_string(),
            },
            None if entity.is_missing_value() => return (format::state(self.store, entity), None),
            None => entity.state.clone(),
        };
        let value = leading(&text);
        let map = self.card["state_map"].as_array().into_iter().flatten().find(|s| mapped(s) == text);
        let shown = match (map, value) {
            (Some(state), _) => map_label(state),
            (None, Some(value)) => self.digits(value),
            (None, None) => text,
        };
        (shown, value)
    }

    /// A value of the graph, which can stand for a state.
    fn label(&self, value: f64) -> String {
        let state = (value.fract() == 0.0 && value >= 0.0).then(|| &self.card["state_map"][value as usize]);
        match state.filter(|s| !s.is_null()) {
            Some(state) => map_label(state),
            None => self.digits(value),
        }
    }

    fn digits(&self, value: f64) -> String {
        let value = value * 10f64.powf(number(&self.card["value_factor"]).unwrap_or(0.0));
        let decimals = number(&self.card["decimals"]).map(|d| d.clamp(0.0, 12.0) as usize);
        let (min, max) = decimals.map_or((0, 2), |d| (d, d));
        let scale = 10f64.powi(max as i32);
        format::rounded((value * scale + 0.5).floor() / scale + 0.0, min, max, &self.store.locale)
    }

    fn unit(&self, index: usize) -> String {
        let entity = &self.entities[index];
        let configured = [&entity["unit"], &self.card["unit"]].into_iter().find_map(|u| u.as_str());
        let own = || self.states[index].attr_str("unit_of_measurement").filter(|_| entity["attribute"].is_null());
        // Spaces around it have no width in HTML.
        configured.or_else(own).unwrap_or("").trim().to_string()
    }

    fn name(&self, index: usize) -> String {
        format::name(self.states[index], &self.entities[index]["name"])
    }

    fn css(&self, text: &Value) -> Option<Color> {
        css::color(text.as_str()?, &self.palette)
    }

    /// The colour of an entity, regardless of its value.
    fn plain(&self, index: usize) -> Color {
        let configured = &self.card["line_color"];
        let color = |index: usize| match configured {
            Value::Array(list) => self.css(list.get(index)?),
            Value::String(_) if index == 0 => self.css(configured),
            Value::String(_) => self.css(&json!(COLORS.get(index - 1)?)),
            _ => self.css(&json!(COLORS.get(index)?)),
        };
        color(index).or_else(|| color(0)).unwrap_or(self.palette.text)
    }

    fn color(&self, value: f64, index: usize) -> Color {
        let own = self.css(&self.entities[index]["color"]);
        own.or_else(|| blend(&self.stops, value)).unwrap_or_else(|| self.plain(index))
    }

    fn smooth(&self, index: usize) -> bool {
        flag(&self.entities[index]["smoothing"], flag(&self.card["smoothing"], true))
    }

    fn reading(&self, index: usize, size: f32) -> Reading {
        let (value, number) = self.state(index);
        let entity = &self.entities[index];
        let color = self.color(number.unwrap_or(0.0), index);
        Reading {
            value,
            unit: self.unit(index),
            size,
            color: if flag(&entity["state_adaptive_color"], false) { color } else { self.palette.text },
            dot: flag(&entity["show_indicator"], false).then_some(color),
            index,
        }
    }

    /// The states below or beside the first one.
    fn others(&self) -> Vec<Reading> {
        let shown: Vec<usize> = (1..self.entities.len()).filter(|&i| flag(&self.entities[i]["show_state"], false)).collect();
        // A single one is as big as the first.
        let size = if shown.len() == 1 { self.size } else { 0.6 * self.size };
        shown.into_iter().map(|i| self.reading(i, size)).collect()
    }

    fn icon_beside_state(&self) -> bool {
        self.card["align_icon"] == "state"
    }

    /// Lowest, average and highest value with their times.
    fn info(&self) -> Vec<[String; 3]> {
        let history = &self.history[0];
        if history.is_empty() {
            return vec![];
        }
        let unit = self.unit(0);
        let value = |v: f64| format!("{} {unit}", self.label(v)).trim_end().to_string();
        let time = |at: f64| {
            let at = DateTime::from_timestamp(at as i64, 0).unwrap_or_default().with_timezone(&Local);
            let half = !flag(&self.card["hour24"], false);
            let key = match (self.hours > 24.0, half) {
                (true, true) => "mini.12",
                (true, false) => "mini.24",
                (false, true) => "clock.12",
                (false, false) => "clock.24",
            };
            format::formatted(self.store, key, at.naive_local())
        };
        let extreme = |name: &str, better: fn(f64, f64) -> bool| {
            let point = history.iter().skip(1).fold(history[0], |a, b| if better(b.1, a.1) { *b } else { a });
            [name.to_string(), value(point.1), time(point.0)]
        };
        let extrema = self.shows("extrema", false);
        let average = history.iter().map(|p| p.1).sum::<f64>() / history.len() as f64;
        let mut out = vec![];
        if extrema {
            out.push(extreme("Min", |a, b| a < b));
        }
        if self.shows("average", false) {
            out.push(["Avg".into(), value(average), String::new()]);
        }
        if extrema {
            out.push(extreme("Max", |a, b| a > b));
        }
        out
    }

    fn legend(&self, width: f32) -> Vec<Vec<(usize, String, f32)>> {
        let named: Vec<usize> =
            (0..self.entities.len()).filter(|&i| self.visible(i) && flag(&self.entities[i]["show_legend"], true)).collect();
        if named.len() < 2 || self.kind.is_empty() || !self.shows("legend", true) {
            return vec![];
        }
        let around = 10.0 + 3.0 * 0.4 * self.size;
        let mut rows: Vec<Vec<(usize, String, f32)>> = vec![vec![]];
        let mut used = 0.0;
        for index in named {
            let mut text = self.name(index);
            if flag(&self.entities[index]["show_legend_state"], false) {
                let unit = self.unit(index);
                let space = if matches!(unit.as_str(), "%" | "") { "" } else { " " };
                let _ = write!(text, " ({}{space}{unit})", self.state(index).0);
            }
            let text = fit_styled(&text, self.size, Face::Regular, width - around);
            let w = around + styled_width(&text, self.size, Face::Regular);
            if used > 0.0 && used + w > width {
                rows.push(vec![]);
                used = 0.0;
            }
            used += w;
            if let Some(row) = rows.last_mut() {
                row.push((index, text, w));
            }
        }
        rows
    }

    /// Width of the border, which a grouped card only has as a part of another card.
    fn edge(&self) -> f32 {
        if self.grouped && !self.part { 0.0 } else { BORDER / 2.0 }
    }

    fn legend_row(&self) -> f32 {
        line(self.size).max(10.0) + 0.8 * self.size
    }

    fn layout(&self, width: f32) -> Layout {
        let (edge, pad) = (self.edge(), if self.grouped { 0.0 } else { PAD });
        let inner = (width - 2.0 * (edge + pad)).max(1.0);
        let mut y = edge + pad;
        let header = y;
        let (name, icon) = (self.shows("name", true), self.shows("icon", true) && !self.icon_beside_state());
        let graph = !self.kind.is_empty();
        let info = !self.info().is_empty();
        let states = self.shows("state", true) || self.card["show"]["state"] == "last";
        // Every part but the last has a space below it.
        if name || icon {
            y += if icon { ICON } else { 0.0f32 }.max(if name { 1.68 * self.header_size } else { 0.0 });
            y += if graph || info || states { PAD } else { 0.0 };
        }
        let top = y;
        if states {
            y += self.states_height() + if graph || info { PAD } else { 0.0 };
        }
        let below = y;
        if info {
            y += 3.0 * line(self.size);
        }
        let legend = y;
        let entries = self.legend(inner);
        if !entries.is_empty() {
            y += self.legend_row() * entries.len() as f32 + 8.0;
        }
        let across = width - 2.0 * edge;
        let height = number(&self.card["height"]).map_or(100.0, |h| h.max(0.0) as f32);
        let graph = if graph { (across, across * height / VIEW) } else { (across, 0.0) };
        Layout { height: y + graph.1 + edge, left: edge + pad, inner, header, states: top, info: below, legend, entries, graph }
    }

    fn states_height(&self) -> f32 {
        let others = self.others();
        let gaps = 8.4 * others.len().saturating_sub(1) as f32;
        let icon = if self.icon_beside_state() && self.shows("icon", true) { ICON } else { 0.0 };
        (2.88 * self.size).max(others.iter().map(Reading::height).sum::<f32>() + gaps).max(icon)
    }

    fn draw(&self, ui: &mut Builder, area: Rect) {
        let layout = self.layout(area.w);
        let mut canvas = Canvas::default();
        let edge = self.edge();
        if self.grouped && !ui.bare {
            canvas.fill(canvas::block(0.0, 0.0, area.w, area.h, 12.0, 12.0), self.palette.card);
        }
        let action = &self.card["tap_action"];
        // The entities beside the first one open their own details.
        let details = action["action"].is_null() || action["action"] == "more-info";
        let own = |index: usize| details.then(|| Press::Details(action["entity"].as_str().unwrap_or(&self.states[index].id).to_string()));
        self.draw_header(&mut canvas, &layout);
        if self.shows("state", true) || self.card["show"]["state"] == "last" {
            self.draw_states(&mut canvas, &layout, own);
        }
        self.draw_info(&mut canvas, &layout);
        // The graph is at the bottom of a higher card.
        let spare = area.h - layout.height;
        for (row, entries) in layout.entries.iter().enumerate() {
            let y = layout.legend + spare + self.legend_row() * row as f32;
            let free = (layout.inner - entries.iter().map(|e| e.2).sum::<f32>()).max(0.0) / (entries.len() + 1) as f32;
            let mut x = layout.left;
            for (index, text, width) in entries {
                x += free;
                let gap = 0.4 * self.size;
                let center = y + self.legend_row() / 2.0;
                let color = self.color(self.state(*index).1.unwrap_or(0.0), *index);
                canvas.fill(canvas::arc(x + gap + 5.0, center, 5.0, 0.0, 360.0) + " Z", color);
                canvas.styled(text, x + 2.0 * gap + 10.0, center, self.size, self.palette.text.with_alpha(0.75), Face::Regular);
                if let Some(press) = own(*index) {
                    canvas.hit(Rect { x, y, w: *width, h: self.legend_row() }, self.legend_row() / 2.0, press);
                }
                x += width;
            }
        }
        if !self.kind.is_empty() && layout.graph.1 > 0.0 {
            let radius = if self.grouped && !ui.bare { [12.0; 2] } else { ui.lower_corners(area) };
            let radius = radius.map(|r| r.min(layout.graph.0 / 2.0));
            let frame = Frame { left: edge, right: area.w - edge, bottom: area.h - edge, radius };
            // Edges between bands of colour are only invisible on whole pixels.
            let scale = ui.scale.max(0.1);
            let snap = |y: f32| ((area.y + y) * scale).round() / scale - area.y;
            let start = canvas.mark();
            self.draw_graph(&mut canvas, &frame, area.h - edge - layout.graph.1, layout.graph, snap);
            canvas.keep(start, Rect { x: 0.0, ..area });
        }
        let mut actions = Actions { hold: none(), icon_tap: none(), icon_hold: none(), ..ui.entity_actions(self.states[0], self.card) };
        if details && let Some(entity) = action["entity"].as_str() {
            actions.entity = Some(entity.to_string());
        }
        ui.canvas(area, canvas, !self.grouped, 0.0, actions);
    }

    /// The colour of the first entity, if a part of the card adapts to it.
    fn adaptive(&self, key: &str) -> Option<Color> {
        self.shows(key, false).then(|| self.color(self.state(0).1.unwrap_or(0.0), 0))
    }

    fn draw_icon(&self, canvas: &mut Canvas, x: f32, y: f32) {
        let color = self.adaptive("icon_adaptive_color").unwrap_or(canvas::rgb(crate::color::STATE_ICON));
        canvas.icon(&format::icon(self.store, self.states[0], &self.card["icon"]), x, y, ICON, color);
    }

    fn draw_header(&self, canvas: &mut Canvas, layout: &Layout) {
        let size = self.header_size;
        let (name, icon) = (self.shows("name", true), self.shows("icon", true) && !self.icon_beside_state());
        let before = self.card["align_icon"] == "left";
        let icon_width = 1.7 * size;
        let beside = if icon { icon_width + if before { 0.6 * size } else { 0.0 } } else { 0.0 };
        let text = self.card["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| self.name(0), str::to_string);
        let text = if name { fit_styled(&text, 1.2 * size, Face::Medium, layout.inner - beside) } else { String::new() };
        let width = styled_width(&text, 1.2 * size, Face::Medium);
        let free = (layout.inner - beside - width).max(0.0);
        // Free space before the first part, and between both.
        let count = f32::from(u8::from(name) + u8::from(icon));
        let (start, gap) = match self.card["align_header"].as_str() {
            Some("center") => (free / (2.0 * count.max(1.0)), free / count.max(1.0)),
            Some("left") => (0.0, 0.0),
            Some("right") => (free, 0.0),
            _ => (0.0, free),
        };
        let gap = if name && icon { gap } else { 0.0 };
        let x = layout.left + start;
        let (icon_x, name_x) = if before && icon { (x, x + beside + gap) } else { (x + width + gap, x) };
        if icon {
            self.draw_icon(canvas, icon_x + icon_width.max(ICON) / 2.0, layout.header + ICON / 2.0);
        }
        if name {
            let high = 1.68 * size;
            let row = if icon { high.max(ICON) } else { high };
            let color = self.adaptive("name_adaptive_color").unwrap_or(self.palette.text.with_alpha(0.65));
            let y = layout.header + (row - high) / 2.0 + line(1.2 * size) / 2.0;
            canvas.styled(&text, name_x, y, 1.2 * size, color, Face::Medium);
        }
    }

    fn draw_states(&self, canvas: &mut Canvas, layout: &Layout, own: impl Fn(usize) -> Option<Press>) {
        let main = self.reading(0, self.size);
        let others = self.others();
        let height = self.states_height();
        let icon = self.icon_beside_state() && self.shows("icon", true);
        let icon_width = if icon { 1.7 * self.size } else { 0.0 };
        let align = self.card["align_state"].as_str().unwrap_or("left");
        let dot = if main.dot.is_some() { 10.0 } else { 0.0 };
        let apart = if others.is_empty() || matches!(align, "center" | "right") { 0.0 } else { 1.4 * self.size };
        let side = others.iter().map(Reading::width).fold(0.0, f32::max).min(layout.inner / 2.0);
        let room = layout.inner - side - apart - icon_width - dot;
        let first = dot + main.width().min(room);
        let parts = 1.0 + f32::from(u8::from(!others.is_empty())) + f32::from(u8::from(icon));
        let free = (layout.inner - first - apart - side - icon_width).max(0.0);
        let left = layout.left;
        // Places of the first state, the others, and the icon.
        let (x, others_x, icon_x) = match align {
            "right" => (left + layout.inner - first, left, left + side),
            "center" => {
                let gap = free / (parts + 1.0);
                (left + gap, left + 2.0 * gap + first, left + parts * gap + first + side)
            }
            _ => {
                let gap = if parts > 1.0 { free / (parts - 1.0) } else { 0.0 };
                (left, left + first + gap + apart, left + layout.inner - icon_width)
            }
        };
        if let Some(color) = main.dot {
            canvas.fill(canvas::arc(x + 5.0, layout.states + main.height() / 2.0, 5.0, 0.0, 360.0) + " Z", color);
        }
        main.draw(canvas, x + dot, layout.states, room);
        if icon {
            self.draw_icon(canvas, icon_x + icon_width.max(ICON) / 2.0, layout.states + height / 2.0);
        }
        let mut y = layout.states;
        for other in &others {
            let width = other.width().min(side);
            let x = others_x
                + match align {
                    "right" => 0.0,
                    "center" => (side - width) / 2.0,
                    _ => side - width,
                };
            if let Some(color) = other.dot.filter(|_| others.len() > 1) {
                let radius = other.size / 2.0;
                canvas.fill(canvas::arc(x - 3.2 * radius + radius, y + other.height() / 2.0, radius, 0.0, 360.0) + " Z", color);
            }
            other.draw(canvas, x, y, side);
            if let Some(press) = own(other.index) {
                canvas.hit(Rect { x: x - 6.0, y, w: width + 12.0, h: other.height() }, 8.0, press);
            }
            y += other.height() + 8.4;
        }
    }

    fn draw_info(&self, canvas: &mut Canvas, layout: &Layout) {
        let info = self.info();
        let face = |row: usize| if row == 0 { Face::Medium } else { Face::Regular };
        let width = |entry: &[String; 3]| (0..3).map(|row| styled_width(&entry[row], self.size, face(row))).fold(0.0, f32::max);
        let widths: Vec<f32> = info.iter().map(width).collect();
        let gap = (layout.inner - widths.iter().sum::<f32>()).max(0.0) / (info.len().max(2) - 1) as f32;
        let mut x = layout.left;
        for (index, entry) in info.iter().enumerate() {
            let across = if index == 0 { 0.0 } else if index + 1 == info.len() { 1.0 } else { 0.5 };
            for (row, text) in entry.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                let left = x + (widths[index] - styled_width(text, self.size, face(row))) * across;
                let y = layout.info + line(self.size) * (row as f32 + 0.5);
                let alpha = if row == 0 { 0.9 } else { 0.75 };
                canvas.styled(text, left, y, self.size, self.palette.text.with_alpha(alpha), face(row));
            }
            x += widths[index] + gap;
        }
    }

    fn draw_graph(&self, canvas: &mut Canvas, frame: &Frame, top: f32, (width, height): (f32, f32), snap: impl Fn(f32) -> f32) {
        let card = self.card;
        let scale = width / VIEW;
        let whole = height / scale;
        let fill = card["show"]["fill"] != false;
        let line_width = self.line_width;
        let margin = if fill { 0.0 } else { line_width };
        let (inner_w, inner_h) = (VIEW - 2.0 * margin, whole - 4.0 * line_width);
        let secondary = |i: usize| self.entities[i]["y_axis"] == "secondary";
        let axis = |second: bool, suffix: &str| {
            let of = |key: &str| &card[format!("{key}{suffix}").as_str()];
            let series: Vec<&[f64]> = (0..self.series.len())
                .filter(|&i| self.visible(i) && secondary(i) == second)
                .map(|i| self.series[i].as_slice())
                .collect();
            (!series.is_empty()).then(|| bounds(&series, of("lower_bound"), of("upper_bound"), of("min_bound_range")))
        };
        let axes = [axis(false, ""), axis(true, "_secondary")];
        let logarithmic = flag(&card["logarithmic"], false);
        let on_axis = |v: f64| if logarithmic { log(v) } else { v };
        let shown: Vec<usize> = (0..self.series.len()).filter(|&i| self.visible(i) && !self.series[i].is_empty()).collect();
        let points = |index: usize| -> (Vec<Dot>, (f64, f64)) {
            let (min, max) = axes[usize::from(secondary(index))].unwrap_or_default();
            let (min, max) = (on_axis(min), on_axis(max));
            let ratio = Some((max - min) / f64::from(inner_h)).filter(|r| *r != 0.0 && r.is_finite()).unwrap_or(1.0);
            let step = Some(f64::from(inner_w) / (self.hours * self.per_hour - 1.0)).filter(|s| *s > 0.0 && s.is_finite());
            let step = step.unwrap_or(f64::from(inner_w)) as f32;
            let values = &self.series[index];
            let place = |(i, v): (usize, &f64)| {
                let y = inner_h - ((on_axis(*v) - min) / ratio) as f32 + 2.0 * line_width;
                (frame.left + (step * i as f32 + margin) * scale, top + y * scale)
            };
            let mut dots: Vec<Dot> = values.iter().enumerate().map(place).collect();
            if let ([dot], false) = (&dots[..], self.kind == "bar") {
                dots.push((frame.left + (inner_w + margin) * scale, dot.1));
            }
            (dots, (min, max))
        };

        if self.kind == "bar" {
            let spacing = number(&card["bar_spacing"]).unwrap_or(4.0) as f32;
            let count = (self.hours * self.per_hour).ceil().max(1.0) as f32;
            let each = (inner_w - spacing) / count / shown.len().max(1) as f32;
            for (position, &index) in shown.iter().enumerate() {
                for (i, ((_, y), value)) in points(index).0.iter().zip(&self.series[index]).enumerate() {
                    let x = each * (i * shown.len() + position) as f32 + spacing;
                    let left = frame.left + x * scale;
                    let wide = (each - spacing).max(0.5) * scale;
                    // In a corner of the card, its upper edge can be round too.
                    let bar: Vec<Dot> = (0..=8).map(|i| (left + wide * i as f32 / 8.0, *y)).collect();
                    if let Some(area) = frame.below(&bar, (top, frame.bottom)) {
                        canvas.fill(area, self.color(*value, index));
                    }
                }
            }
        } else {
            let mut lines = vec![];
            for &index in &shown {
                let entity = &self.entities[index];
                let (dots, range) = points(index);
                let many = !self.stops.is_empty() && self.css(&entity["color"]).is_none();
                let trace = trace(&dots, self.smooth(index), if many { 2.0 } else { 3.0 });
                // The colour at a height, which stands for a value.
                let stops: Vec<(f64, Color)> = self.stops.iter().map(|s| (on_axis(s.0), s.1)).collect();
                let single = self.css(&entity["color"]).unwrap_or_else(|| self.plain(index));
                let color = move |y: f32| {
                    let value = range.1 - f64::from((y - top) / height) * (range.1 - range.0);
                    if many { blend(&stops, value).unwrap_or(single) } else { single }
                };
                let fade = card["show"]["fill"] == "fade";
                if fill && flag(&entity["show_fill"], true) {
                    let steps = if many || fade { (height / 3.0).ceil().clamp(1.0, 64.0) as u32 } else { 1 };
                    let part = |step: u32| step as f32 / steps as f32;
                    let look = |step: u32| {
                        let middle = (part(step) + part(step + 1)) / 2.0;
                        let alpha = if fade { 0.4 * (1.0 - 0.85 * middle) } else { 0.15 };
                        color(top + height * middle).with_alpha(alpha)
                    };
                    let edge = |step: u32| if step == 0 || step == steps { top + height * part(step) } else { snap(top + height * part(step)) };
                    let mut from = 0;
                    for step in 1..=steps {
                        if step == steps || look(step) != look(from) {
                            if let Some(area) = frame.below(&trace, (edge(from), edge(step))) {
                                canvas.fill(area, look(from));
                            }
                            from = step;
                        }
                    }
                }
                lines.push((index, dots, trace, many, color));
            }
            for (index, _, trace, many, color) in &lines {
                if !flag(&self.entities[*index]["show_line"], true) || line_width == 0.0 {
                    continue;
                }
                // The corners of the card cut off its ends.
                let inside = |p: &Dot| p.1 <= frame.floor(p.0);
                let Some(from) = trace.iter().position(inside) else { continue };
                let to = trace.iter().rposition(inside).unwrap_or(from);
                let trace = &trace[from..=to];
                // The colour changes in steps of three pixels.
                let look = |i: usize| {
                    let y = (trace[i].1 + trace[i + 1].1) / 2.0 - top;
                    color(if *many { top + ((y / 3.0).floor() + 0.5) * 3.0 } else { top })
                };
                let mut parts: Vec<(Color, String)> = vec![];
                let mut start = 0;
                for i in 1..trace.len() {
                    if i + 1 == trace.len() || look(i) != look(start) {
                        // It begins a little earlier, so that no gap remains.
                        let piece = path(&trace[start.saturating_sub(1)..=i]);
                        match parts.iter_mut().find(|p| p.0 == look(start)) {
                            Some(part) => part.1 += &piece,
                            None => parts.push((look(start), piece)),
                        }
                        start = i;
                    }
                }
                for (color, commands) in parts {
                    canvas.stroke(commands, color, line_width * scale);
                }
            }
            if card["show"]["points"] == true {
                for (index, dots, _, many, _) in &lines {
                    if !flag(&self.entities[*index]["show_points"], true) {
                        continue;
                    }
                    let values = &self.series[*index];
                    let own = self.color(self.state(*index).1.unwrap_or(0.0), *index);
                    for i in 0..dots.len() {
                        let value = |i: usize| values[i.min(values.len() - 1)];
                        let (dot, value) = match (self.smooth(*index), i) {
                            (true, 0) => continue,
                            (true, i) => (between(dots[i - 1], dots[i], 0.5), (value(i - 1) + value(i)) / 2.0),
                            (false, i) => (dots[i], value(i)),
                        };
                        let circle = canvas::arc(dot.0, dot.1, line_width * scale, 0.0, 360.0) + " Z";
                        canvas.fill(circle.clone(), self.palette.background);
                        canvas.stroke(circle, if *many { self.color(value, *index) } else { own }, line_width * scale / 2.0);
                    }
                }
            }
        }

        for (axis, key, right) in [(axes[0], "labels", false), (axes[1], "labels_secondary", true)] {
            let Some((min, max)) = axis.filter(|_| self.shows(key, false) && !shown.is_empty()) else { continue };
            let size = 0.15 * self.size + 8.5;
            let (gap, high) = (0.6 * size, line(size) + 0.4 * size);
            for (value, y) in [(max, top + gap), (min, top + height - gap - high)] {
                let text = self.label(value);
                let w = styled_width(&text, size, Face::Regular) + 1.2 * size;
                let x = if right { frame.right - gap - w } else { frame.left + gap };
                canvas.fill(canvas::block(x, y, w, high, size, size), self.palette.background.with_alpha(0.75));
                canvas.styled(&text, x + 0.6 * size, y + high / 2.0, size, self.palette.text.with_alpha(0.75), Face::Regular);
            }
        }
    }
}

fn mapped(state: &Value) -> &str {
    state["value"].as_str().or(state.as_str()).unwrap_or("\0")
}

fn map_label(state: &Value) -> String {
    match &state["label"] {
        Value::String(label) if !label.is_empty() => label.clone(),
        Value::Number(label) => label.to_string(),
        _ => mapped(state).to_string(),
    }
}

/// An attribute, or a part of one such as "list.0.name".
pub(crate) fn attribute(attributes: &Value, path: &str) -> Value {
    attributes.pointer(&format!("/{}", path.replace('.', "/"))).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{entity_ids, feeds_of};
    use crate::{Item, Kind};
    use slint::Model;

    const NOW: f64 = 1_800_000_000.0;

    fn store(cards: &Value) -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "sensor.a": {"s": "21.456", "a": {"friendly_name": "Room", "unit_of_measurement": "°C"}, "lc": NOW},
            "sensor.gone": {"s": "unavailable", "a": {}, "lc": NOW},
            "binary_sensor.b": {"s": "on", "a": {"friendly_name": "Door"}, "lc": NOW},
            "weather.w": {"s": "sunny", "a": {"temperature": 7.5, "days": [{"low": 3}]}, "lc": NOW},
        }}));
        for feed in feeds_of(cards) {
            let list = |f: &dyn Fn(u32) -> Value| (0..=48).map(|i| {
                let mut point = f(i);
                point["lu"] = (NOW - f64::from(48 - i) * 1800.0).into();
                point
            }).collect::<Vec<_>>();
            let states = json!({
                "sensor.a": list(&|i| json!({"s": (20 + i % 4).to_string()})),
                "binary_sensor.b": list(&|i| json!({"s": if i % 8 < 4 { "off" } else { "on" }})),
                "weather.w": list(&|i| json!({"s": "sunny", "a": {"temperature": i % 6, "days": [{"low": i}]}})),
            });
            store.apply_feed(feed, &json!({"states": states}), NOW);
        }
        store
    }

    fn item(more: Value) -> Item {
        let mut card = json!({"type": "custom:mini-graph-card", "entities": ["sensor.a"]});
        card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let view = json!({"sections": [{"cards": [card]}]});
        Builder::new(&store(&view), 416.0, true, NOW).view(&view).items.remove(0)
    }

    fn texts(item: &Item) -> Vec<String> {
        item.labels.iter().filter(|l| !l.icon && !l.text.is_empty()).map(|l| l.text.to_string()).collect()
    }

    // The sizes are those of the original in a browser.
    #[test]
    fn has_the_size_of_the_original() {
        let height = |more| (item(more).h * 10.0).round() / 10.0;
        assert_eq!(height(json!({})), 193.9);
        assert_eq!(height(json!({"show": {"graph": false}})), 98.3);
        assert_eq!(height(json!({"show": {"extrema": true}})), 241.9);
        assert_eq!(height(json!({"entities": ["sensor.a", "sensor.a"]})), 229.1);
        assert_eq!(height(json!({"group": true, "show": {"name": false, "icon": false, "state": false}})), 80.0);
        assert_eq!(texts(&item(json!({}))), ["Room", "21.46", "°C"]);
        assert_eq!(texts(&item(json!({"name": "A", "unit": " F", "decimals": 1, "value_factor": 1}))), ["A", "214.6", "F"]);
        assert_eq!(texts(&item(json!({"entities": ["sensor.gone"]})))[1], "Unavailable");
    }

    #[test]
    fn groups_readings() {
        let history = [(-90.0, 1.0), (0.0, 5.0), (600.0, 1.0), (1200.0, 3.0), (5400.0, 8.0)];
        let at = |how| group(&history, 10800.0, 3.0, 1.0, how);
        assert_eq!(at("avg"), [3.0, 8.0, 8.0]);
        assert_eq!(at("median"), [3.0, 8.0, 8.0]);
        assert_eq!((at("min")[0], at("max")[0], at("first")[0], at("last")[0], at("sum")[0]), (1.0, 5.0, 5.0, 3.0, 9.0));
        assert_eq!(at("delta"), [4.0, 0.0, 0.0]);
        assert_eq!(at("diff"), [-2.0, 0.0, 0.0]);
        assert!(group(&[], 0.0, 3.0, 1.0, "avg").is_empty());
        // The start is unknown when the first reading is later.
        assert_eq!(group(&[(9000.0, 4.0)], 10800.0, 3.0, 1.0, "avg"), [4.0, 4.0, 4.0]);
    }

    #[test]
    fn limits_give_way_only_when_they_are_soft() {
        let data: [&[f64]; 1] = [&[2.0, 8.0]];
        let none = Value::Null;
        assert_eq!(bounds(&data, &none, &none, &none), (2.0, 8.0));
        assert_eq!(bounds(&data, &json!(4), &json!("~6"), &none), (4.0, 8.0));
        assert_eq!(bounds(&data, &json!("~0"), &json!("~10"), &none), (0.0, 10.0));
        assert_eq!(bounds(&data, &none, &none, &json!(10)), (0.0, 10.0));
        assert_eq!(bounds(&data, &json!(0), &json!("~8"), &json!(10)), (0.0, 10.0));
    }

    #[test]
    fn colours_follow_the_value() {
        let palette = canvas::Palette::new(true);
        let card = |kind| json!({"color_thresholds_transition": kind, "color_thresholds": [
            {"value": 0, "color": "#000000"}, "#0000ff", {"value": 20, "color": "#ff0000"},
        ]});
        let smooth = thresholds(&card("smooth"), &palette).unwrap();
        let at = |value| blend(&smooth, value).unwrap();
        assert_eq!((at(-5.0), at(10.0), at(99.0)), (canvas::rgb(0), canvas::rgb(0x0000ff), canvas::rgb(0xff0000)));
        assert_eq!(at(5.0), canvas::rgb(0x000080));
        let hard = thresholds(&card("hard"), &palette).unwrap();
        assert_eq!(blend(&hard, 19.0), Some(canvas::rgb(0x0000ff)));
        assert!(thresholds(&json!({"color_thresholds": ["#ffffff"]}), &palette).is_err());
        // Many colours need few shapes.
        let many = item(json!({"color_thresholds": [{"value": 20, "color": "blue"}, {"value": 23, "color": "red"}], "points_per_hour": 20, "height": 200}));
        assert!((3..120).contains(&many.shapes.row_count()), "{}", many.shapes.row_count());
    }

    #[test]
    fn states_and_attributes_can_be_drawn() {
        let map = json!([{"value": "off", "label": "Closed"}, {"value": "on", "label": "Open"}]);
        let door = item(json!({"entities": ["binary_sensor.b"], "state_map": map, "show": {"labels": true}}));
        assert_eq!(texts(&door), ["Door", "Open", "Open", "Closed"]);
        assert_eq!(door.shapes.row_count(), 4);

        let card = json!({"type": "custom:mini-graph-card", "entities": [
            {"entity": "weather.w", "attribute": "temperature"}, {"entity": "weather.w", "attribute": "days.0.low", "show_state": true}, "sensor.a", "sensor.a",
        ]});
        assert_eq!(feeds_of(&card), [
            Feed::Attribute { entity: "weather.w".into(), path: "temperature".into(), hours: "24".into() },
            Feed::Attribute { entity: "weather.w".into(), path: "days.0.low".into(), hours: "24".into() },
            Feed::History { entities: vec!["sensor.a".into()], hours: "24".into() },
        ]);
        assert!(entity_ids(&card).contains("weather.w"));
        let weather = item(json!({"entities": card["entities"], "show": {"legend": false, "labels": true}}));
        assert_eq!(texts(&weather), ["w", "7.5", "3", "45.5", "1.5"]);
        // The second state opens its own details.
        assert_eq!(weather.hits.row_count(), 1);
    }

    #[test]
    fn dense_histories_stay_small() {
        let dots: Vec<Dot> = (0..20000).map(|i| (i as f32 / 50.0, (i * 7919 % 100) as f32)).collect();
        let line = trace(&dots, true, 3.0);
        assert!(line.len() < 3300, "{}", line.len());
        assert_eq!((line[0], line[line.len() - 1]), (dots[0], dots[19999]));
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (more, message) in [
            (json!({"entities": []}), "entities are missing"),
            (json!({"entities": ["sensor.nothing"]}), "sensor.nothing"),
            (json!({"color_thresholds": [{"color": "red"}]}), "need a value"),
        ] {
            let item = item(more);
            assert!(item.kind == Kind::Notice && item.primary.contains(message), "{message}: {}", item.primary);
        }
    }

    #[test]
    fn strange_settings_do_no_harm() {
        let numbers = [json!(0), json!(-3), json!("x"), json!(1e12), json!(0.001), json!(null)];
        for key in ["hours_to_show", "points_per_hour", "height", "line_width", "font_size", "font_size_header", "bar_spacing", "decimals", "value_factor", "lower_bound", "upper_bound", "min_bound_range"] {
            for number in &numbers {
                for graph in [json!("line"), json!("bar"), json!(true), json!(7)] {
                    item(json!({
                        key: number, "logarithmic": graph == "line", "entities": ["sensor.a", {"entity": "sensor.gone", "show_state": true}],
                        "show": {"graph": graph, "points": true, "labels": true, "extrema": true, "average": true, "fill": "fade", "state": "last"},
                        "color_thresholds": [{"value": 1, "color": "?"}, {"value": 1, "color": "red"}],
                    }));
                }
            }
        }
        for width in [1.0, 20.0, 40.0] {
            let view = json!({"cards": [{"type": "custom:mini-graph-card", "entities": ["sensor.a", "sensor.a"]}]});
            Builder::new(&store(&view), width, false, NOW).view(&view);
        }
    }
}
