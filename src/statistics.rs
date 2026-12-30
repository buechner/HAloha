//! The statistics graph card: long-term statistics as lines or bars.

use crate::canvas::{Align, Canvas, fit, rgb, text_width};
use crate::cards::{BORDER, Builder, as_config, flag, row_count};
use crate::chart_touch::{self, Key, Line, Place, Tip, quiet};
use crate::color::{self, Rgb};
use crate::energy::{self, Period, Range};
use crate::format;
use crate::grid::Rect;
use crate::history::{Axis, COLORS, GAP_OF_DATA, axis, local, nice};
use crate::legend::Entry;
use crate::statistic_card;
use crate::store::{Feed, Store};
use crate::time_axis::{self, DAY, FONT};
use crate::zoom::{self, Zoom};
use serde_json::{Value, json};
use slint::Color;
use std::borrow::Cow;
use std::fmt::Write;

pub(crate) const TITLE: f32 = 48.8;
/// Room above the plot, with the unit, and below it, with the times.
const PLOT_TOP: f32 = 21.0;
const PLOT_BOTTOM: f32 = 20.5;
/// Smaller charts have no label at the start.
const NARROW: f32 = 250.0;
const LINE: f32 = 1.5;
/// Lengths of the parts and the gaps of a broken line.
const DASH: (f32, f32) = (7.0, 5.0);
const SHORT: (f32, f32) = (7.0, 2.0);
/// Bars of an axis with a fixed time are not wider.
const WIDEST: f32 = 50.0;
/// Colour of areas and of bars, as parts of the full colour.
const FAINT: f32 = 0.25;
/// Areas are drawn weaker than their colour.
const AREA: f32 = 0.7 * FAINT;
const HALF: f32 = 0.5;
/// How round lines are.
const SMOOTH: f32 = 0.4;
const ORDER: [&str; 6] = ["change", "state", "sum", "min", "max", "mean"];

/// Statistics as they were loaded.
#[derive(Debug, Default)]
pub struct Statistics {
    pub unit: Option<String>,
    pub list: Vec<Statistic>,
}

#[derive(Debug)]
pub struct Statistic {
    pub id: String,
    pub name: Option<String>,
    pub unit: Option<String>,
    /// Start and end of each period.
    pub times: Vec<(f64, f64)>,
    /// The values by type, without the types that have none. A missing value
    /// is not a number.
    pub values: Vec<(String, Vec<f64>)>,
}

impl Statistic {
    fn values(&self, kind: &str) -> Option<&[f64]> {
        self.values.iter().find(|v| v.0 == kind).map(|v| v.1.as_slice())
    }
}

/// The feed that a card needs.
pub fn feed(card: &Value) -> Feed {
    let types: Vec<String> = match &card["stat_types"] {
        Value::String(kind) => vec![kind.clone()],
        Value::Array(list) => list.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => ORDER.iter().map(ToString::to_string).collect(),
    };
    Feed::Statistics {
        ids: entries(card).filter_map(|e| e["entity"].as_str().map(str::to_string)).collect(),
        days: selected(card).map(str::to_string).unwrap_or_else(|| card["days_to_show"].as_f64().filter(|d| *d > 0.0).unwrap_or(30.0).to_string()),
        period: period(card).to_string(),
        types,
        unit: card["unit"].as_str().map(str::to_string),
    }
}

/// The first and the last day, if they are selected in an energy card.
fn selected(card: &Value) -> Option<&str> {
    card["days_to_show"].as_str().filter(|d| d.contains('/'))
}

fn entries(card: &Value) -> impl Iterator<Item = Value> {
    card["entities"].as_array().into_iter().flatten().map(as_config)
}

fn period(card: &Value) -> &str {
    card["period"].as_str().unwrap_or("hour")
}

/// The unit of a chart, with its class: the configured one if a statistic has
/// it, otherwise that of the first statistic.
pub fn unit(info: &Value, ids: &[String], configured: Option<&str>) -> Option<(String, String)> {
    let list = || info.as_array().into_iter().flatten();
    let with_unit = |meta: &Value| {
        Some((meta["unit_class"].as_str()?.to_string(), meta["display_unit_of_measurement"].as_str()?.to_string()))
    };
    let wanted = configured.and_then(|unit| list().filter_map(with_unit).find(|m| m.1 == unit));
    wanted.or_else(|| list().find(|m| Some(&m["statistic_id"]) == ids.first().map(|id| json!(id)).as_ref()).and_then(with_unit))
}

/// Keeps the numbers of an answer, which are far smaller than its text.
pub fn parse(ids: &[String], event: &Value) -> Statistics {
    let mut out = Statistics { unit: event["unit"].as_str().map(str::to_string), list: vec![] };
    for id in ids {
        let Some(rows) = event["statistics"][id].as_array().filter(|r| !r.is_empty()) else { continue };
        if out.list.iter().any(|s| s.id == *id) {
            continue;
        }
        let meta = event["info"].as_array().into_iter().flatten().find(|m| m["statistic_id"] == *id).unwrap_or(&Value::Null);
        let mut kept: Vec<&Value> = Vec::with_capacity(rows.len());
        for row in rows {
            if row["start"].is_number() && kept.last().is_none_or(|k| k["start"] != row["start"]) {
                kept.push(row);
            }
        }
        let time = |v: &Value| v.as_f64().unwrap_or(0.0) / 1000.0;
        let values = ORDER
            .iter()
            .map(|kind| (kind.to_string(), kept.iter().map(|r| r[*kind].as_f64().unwrap_or(f64::NAN)).collect::<Vec<_>>()))
            .filter(|v| v.1.iter().any(|v| v.is_finite()))
            .collect();
        out.list.push(Statistic {
            id: id.clone(),
            name: meta["name"].as_str().map(str::to_string),
            unit: meta["display_unit_of_measurement"].as_str().map(str::to_string),
            times: kept.iter().map(|r| (time(&r["start"]), time(&r["end"]))).collect(),
            values,
        });
    }
    out
}

pub(crate) type Points = Vec<(f64, Option<f64>)>;
/// Lower and upper end at each time.
type Ends = Vec<(f64, Option<(f64, f64)>)>;

#[derive(Default)]
pub(crate) struct Series {
    pub statistic: usize,
    /// What a touch in the legend hides, if it is not the name.
    pub id: String,
    pub name: String,
    /// Colour and opacity of the line, or of the border of a bar.
    pub color: Rgb,
    pub opacity: f32,
    /// Opacity of a bar.
    pub fill: f32,
    pub points: Points,
    /// The series below, down to which the area is filled.
    pub band: Option<usize>,
    /// Bars of the period to compare with, which have a stack of their own.
    pub earlier: bool,
}

pub(crate) struct Label {
    name: String,
    id: String,
    color: Color,
}

/// A time axis that does not depend on the data.
pub(crate) struct Span {
    pub start: f64,
    pub end: f64,
    /// Distance of the bars.
    pub band: f64,
    /// Wanted number of parts between the ticks.
    pub parts: f64,
}

/// A broken line above everything else.
pub(crate) struct Dashed {
    pub name: String,
    /// Time and height of each point, and its own value.
    pub points: Vec<(f64, f64, f64)>,
}

/// Where a chart is in its drawing.
pub(crate) struct Plot {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Time at the left edge, and from there to the right one.
    from: f64,
    span: f64,
    /// Values at the bottom and at the top.
    low: f64,
    high: f64,
}

impl Plot {
    pub fn y(&self, value: f64) -> f32 {
        self.bottom - ((value - self.low) / (self.high - self.low)) as f32 * (self.bottom - self.top)
    }

    /// The time at a place, if that is inside of the chart.
    pub fn time(&self, (x, y): (f32, f32)) -> Option<f64> {
        let inside = (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y);
        inside.then(|| self.from + f64::from((x - self.left) / (self.right - self.left)) * self.span)
    }

    pub fn x(&self, time: f64) -> f32 {
        self.left + ((time - self.from) / self.span) as f32 * (self.right - self.left)
    }
}

#[derive(Default)]
pub(crate) struct Chart {
    pub series: Vec<Series>,
    /// One entry for each statistic.
    pub labels: Vec<Label>,
    pub unit: String,
    pub span: Option<Span>,
    /// Bars have a limited width and thin borders.
    pub slim: bool,
    pub lines: Vec<Dashed>,
    pub layers: Option<Layers>,
    /// What is shown of it, if that is not all.
    pub part: Option<Extent>,
}

/// What the time axis shows.
#[derive(Clone, Copy)]
pub(crate) struct Extent {
    start: f64,
    end: f64,
    /// How long that is for the labels, and how long without zooming.
    days: f64,
    whole: f64,
    parts: f64,
}

/// The points in a window. Lines need the next one at both sides of it.
fn within<T>(points: Vec<T>, (from, to): (f64, f64), beside: bool, at: impl Fn(&T) -> f64) -> Vec<T> {
    let mut first = points.iter().position(|p| at(p) >= from).unwrap_or(points.len());
    let mut last = points.iter().rposition(|p| at(p) <= to).map_or(0, |l| l + 1);
    if beside {
        first = first.saturating_sub(1);
        last = (last + 1).min(points.len());
    }
    let count = last.saturating_sub(first);
    points.into_iter().skip(first).take(count).collect()
}

/// Lines on top of each other, with areas whose colour fades towards zero.
pub(crate) struct Layers {
    /// The numbers of the series as they are drawn.
    pub order: Vec<usize>,
    /// The first series that is below zero. All series have the same times.
    pub below: usize,
}

impl Chart {
    /// The time with a value that is nearest.
    pub fn nearest(&self, time: f64) -> Option<f64> {
        let lines = self.lines.iter().flat_map(|l| l.points.iter().map(|p| p.0));
        let times = self.series.iter().flat_map(|s| s.points.iter().map(|p| p.0)).chain(lines);
        chart_touch::nearest(times.filter(|t| self.part.is_none_or(|p| (p.start..=p.end).contains(t))), time)
    }

    fn extent(&self, now: f64) -> Extent {
        if let Some(part) = self.part {
            return part;
        }
        if let Some(Span { start, end, parts, .. }) = self.span {
            let days = (end - start) / DAY;
            return Extent { start, end, days, whole: days, parts };
        }
        let times = || self.series.iter().flat_map(|s| s.points.iter().map(|p| p.0));
        let (first, last) = times().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| (a.min(t), b.max(t)));
        let (mut start, mut end) = if first <= last { (first, last) } else { (now - DAY, now) };
        if end <= start {
            (start, end) = (start - DAY, start + DAY);
        }
        let days = (now - start) / DAY;
        Extent { start, end, days, whole: days, parts: 6.0 }
    }

    /// Leaves out what is not seen while the chart is zoomed.
    pub fn zoom(&mut self, zoom: Option<&Zoom>, now: f64, bars: bool) {
        let Some(zoom) = zoom else { return };
        let all = self.extent(now);
        let (start, end) = zoom.of((all.start, all.end));
        for series in &mut self.series {
            series.points = within(std::mem::take(&mut series.points), (start, end), !bars, |p| p.0);
        }
        for line in &mut self.lines {
            line.points = within(std::mem::take(&mut line.points), (start, end), !bars, |p| p.0);
        }
        self.part = Some(Extent { start, end, days: all.days * zoom.share(), ..all });
    }

    /// Leaves out series, but not their place among the bars.
    pub fn hide(&mut self, hidden: impl Fn(&Series) -> bool) {
        let gone: Vec<bool> = self.series.iter().map(hidden).collect();
        for (series, _) in self.series.iter_mut().zip(&gone).filter(|s| *s.1) {
            series.points = vec![];
        }
        for series in &mut self.series {
            series.band = series.band.filter(|b| !gone[*b]);
        }
    }
}

impl Series {
    pub fn key(&self) -> &str {
        if self.id.is_empty() { &self.name } else { &self.id }
    }

    /// The value at exactly this time.
    pub fn at(&self, time: f64) -> Option<f64> {
        self.points.iter().find(|p| p.0 == time)?.1
    }
}

fn kind(card: &Value) -> (bool, bool) {
    let kind = card["chart_type"].as_str().unwrap_or("line");
    (kind.starts_with("bar"), kind.ends_with("stack"))
}

fn is_external(id: &str) -> bool {
    id.contains(':')
}

/// The unit that all statistics share, if none was chosen.
fn common_unit(data: &Statistics) -> Option<String> {
    let first = data.list.first()?.unit.clone();
    data.unit.clone().or_else(|| first.filter(|u| data.list.iter().all(|s| s.unit.as_ref() == Some(u))))
}

fn chart(store: &Store, card: &Value, data: &Statistics, now: f64, disabled: Rgb) -> Chart {
    let Feed::Statistics { types, .. } = feed(card) else { unreachable!("made by feed") };
    let (bars, stacked) = kind(card);
    let hidden = flag(&card["hide_legend"], false);
    let centered = bars && matches!(period(card), "5minute" | "hour");
    let end = data.list.iter().filter_map(|s| s.times.last()).map(|t| t.0).fold(0.0, f64::max).min(now);
    let range = selected(card).and_then(|d| d.split_once('/')).and_then(|(first, last)| Range::parse(first, last));
    let end = range.map_or(end, |r| (r.instants().1.timestamp() as f64).min(now));
    let unit = common_unit(data);
    let mut out = Chart { series: vec![], labels: vec![], unit: unit.clone().unwrap_or_default(), ..Default::default() };
    if let Some(range) = range {
        let (start, end) = range.instants();
        let (start, end) = (start.timestamp() as f64, end.timestamp() as f64);
        // Lines reach to the end of the last period, bars only to its bar.
        let (last, band) = match period(card) {
            _ if !bars => (end, 0.0),
            "5minute" => (end, 300.0),
            "hour" => (end - 1799.0, 3600.0),
            "month" => (energy::midnight(energy::month_start(range.last, 0)).timestamp() as f64, 28.0 * DAY),
            "week" => (energy::midnight(range.last).timestamp() as f64, 7.0 * DAY),
            _ => (energy::midnight(range.last).timestamp() as f64, DAY),
        };
        out.span = Some(Span { start, end: last.max(start + 1.0), band, parts: 6.0 });
    }
    let mut colors = COLORS.iter().cycle();
    let mut done: Vec<String> = vec![];
    for entry in entries(card) {
        let Some(id) = entry["entity"].as_str() else { continue };
        let Some(index) = data.list.iter().position(|s| s.id == id) else { continue };
        if done.iter().any(|d| d == id) {
            continue;
        }
        done.push(id.to_string());
        let statistic = &data.list[index];
        let entity = store.get(id);
        let name = match (entry["name"].as_str(), entity) {
            (Some(name), _) => name.to_string(),
            (None, Some(entity)) => format::name(entity, &Value::Null),
            (None, None) => statistic.name.clone().unwrap_or_else(|| id.to_string()),
        };
        let configured = entry["color"].as_str().and_then(|c| color::named(c, disabled));
        let color = configured.or_else(|| colors.next().copied()).unwrap_or(COLORS[0]);

        let mut shown: Vec<&str> = types.iter().map(String::as_str).filter(|t| statistic.values(t).is_some()).collect();
        let has = |kind: &str| shown.contains(&kind);
        let (min, mean, max) = (has("min"), has("mean"), has("max"));
        let has_state = types.iter().any(|t| t == "state");
        let bands = !stacked && usize::from(min) + usize::from(mean) + usize::from(max) > 1;
        let (bottom, top) = (if min { "min" } else { "mean" }, if max { "max" } else { "mean" });
        if bands {
            shown.sort_by_key(|t| match *t {
                "min" => 0,
                "max" => 2,
                _ => 1,
            });
        }
        let first = out.series.len();
        for kind in &shown {
            let band = bands && (*kind == bottom || *kind == top);
            let faint = band && min && mean && max || has_state && matches!(*kind, "change" | "sum");
            let opacity = if !faint { 1.0 } else if hidden { 0.0 } else { HALF };
            let fill = if band { FAINT } else { HALF };
            let title = format::text(store, match *kind {
                "min" => "statistic.min",
                "max" => "statistic.max",
                "mean" => "statistic.mean",
                "state" => "statistic.state",
                "sum" => "statistic.sum",
                _ => "statistic.change",
            });
            let values = statistic.values(kind).unwrap_or(&[]);
            // A sum counts from the start of the chart.
            let base = if *kind == "sum" { values.iter().copied().find(|v| v.is_finite()).unwrap_or(0.0) } else { 0.0 };
            let mut points = Points::new();
            let mut last: Option<(f64, Option<f64>)> = None;
            for ((from, to), value) in statistic.times.iter().zip(values) {
                let limit = to.min(end);
                if *from > limit {
                    continue;
                }
                let value = Some(value - base).filter(|v| v.is_finite());
                if bars {
                    points.push((if centered { (from + to) / 2.0 } else { *from }, value));
                    continue;
                }
                if let Some((until, before)) = last.filter(|l| l.0 != *from) {
                    points.extend([(until, before), (until, None)]);
                }
                points.push((*from, value));
                last = Some((limit, value));
            }
            // The last period is not a single point.
            points.extend(last.filter(|l| points.last().is_some_and(|p| p.0 < l.0)));
            // The five minutes that statistics lag behind are filled with the state.
            let same_unit = unit.is_none() || statistic.unit.is_none() || unit == statistic.unit;
            if now - end <= 600.0
                && !stacked
                && same_unit
                && !is_external(id)
                && !matches!(*kind, "sum" | "change")
                && let Some(value) = entity.and_then(|e| e.state.parse::<f64>().ok()).filter(|v| v.is_finite())
            {
                points.push((now, Some(value)));
            }
            out.series.push(Series {
                id: String::new(),
                statistic: index,
                name: if name.is_empty() { title.to_string() } else { format!("{name} ({title})") },
                color,
                opacity,
                fill,
                points,
                band: (bands && !bars && *kind == top && shown.len() > 1)
                    .then(|| first + shown.iter().position(|t| *t == bottom).unwrap_or(0)),
                earlier: false,
            });
        }
        let main = shown.iter().position(|t| *t == "mean").unwrap_or(0);
        if let Some(series) = out.series.get(first + main) {
            let color = rgb(series.color).with_alpha(if bars { series.fill } else { series.opacity });
            out.labels.push(Label { name, id: id.to_string(), color });
        }
    }
    out
}

fn legend_entries(card: &Value, store: &Store, data: &Statistics, chart: &Chart) -> Vec<Entry> {
    if flag(&card["hide_legend"], false) {
        return vec![];
    }
    let entity = |id: &str| store.get(id).map(|e| e.id.clone());
    if chart.labels.len() > 1 {
        return chart
            .labels
            .iter()
            .map(|l| Entry { id: l.id.clone(), name: l.name.clone(), value: String::new(), color: l.color, entity: entity(&l.id) })
            .collect();
    }
    let bars = kind(card).0;
    chart
        .series
        .iter()
        .map(|s| Entry {
            id: s.name.clone(),
            name: s.name.clone(),
            value: String::new(),
            color: rgb(s.color).with_alpha(if bars { s.fill } else { s.opacity }),
            entity: entity(&data.list[s.statistic].id),
        })
        .collect()
}

/// Adds the values of the series below with the same sign. Returns the
/// lower and upper ends of each series, all with the same times.
fn stack(series: &[Series]) -> Vec<Ends> {
    let mut times: Vec<f64> = series.iter().flat_map(|s| s.points.iter().map(|p| p.0)).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut sums = [false, true].map(|_| vec![(0.0, 0.0); times.len()]);
    series
        .iter()
        .map(|s| {
            let mut rest = s.points.iter().peekable();
            times
                .iter()
                .zip(&mut sums[usize::from(s.earlier)])
                .map(|(at, sum)| {
                    let mut value = None;
                    while let Some(point) = rest.next_if(|p| p.0 <= *at) {
                        value = value.or(point.1);
                    }
                    let Some(value) = value else { return (*at, None) };
                    let sum = if value < 0.0 { &mut sum.0 } else { &mut sum.1 };
                    let from = *sum;
                    *sum += value;
                    (*at, Some((from, *sum)))
                })
                .collect()
        })
        .collect()
}

/// Adds the values of the series below, separately above and below zero. Hidden
/// series have no points.
pub(crate) fn layered(series: &[Series], below: usize) -> Vec<Ends> {
    let mut sums = [vec![], vec![]];
    let mut layer = |(index, series): (usize, &Series)| -> Ends {
        let sum = &mut sums[usize::from(index >= below)];
        sum.resize(series.points.len().max(sum.len()), 0.0);
        let add = |(point, sum): (&(f64, Option<f64>), &mut f64)| {
            let from = *sum;
            *sum += point.1.unwrap_or(0.0);
            (point.0, Some((from, *sum)))
        };
        series.points.iter().zip(sum).map(add).collect()
    };
    series.iter().enumerate().map(&mut layer).collect()
}

/// Leaves the lowest and highest of each group of points, so that there are
/// not more than `limit` groups. Gaps are kept.
fn thin(points: Points, limit: usize) -> Points {
    let size = (points.len() as f64 / limit.max(1) as f64).round() as usize;
    if size <= 1 {
        return points;
    }
    let mut out = Points::new();
    for run in points.split_inclusive(|p| p.1.is_none()) {
        for group in run.chunks(size) {
            let by = |a: &&(f64, Option<f64>), b: &&(f64, Option<f64>)| a.1.unwrap_or(0.0).total_cmp(&b.1.unwrap_or(0.0));
            let values = || group.iter().filter(|p| p.1.is_some());
            if let (Some(low), Some(high)) = (values().min_by(by), values().max_by(by)) {
                out.push(if low.0 <= high.0 { *low } else { *high });
                if low.0 != high.0 {
                    out.push(if low.0 <= high.0 { *high } else { *low });
                }
            }
            out.extend(group.last().filter(|p| p.1.is_none()));
        }
    }
    out
}

/// A part of a line without gaps: its start, and curves with two control
/// points and an end.
struct Curve {
    start: (f32, f32),
    parts: Vec<[(f32, f32); 3]>,
}

/// A round line through all points, which does not go beyond them.
fn smooth(points: &[(f32, f32)]) -> Option<Curve> {
    let start = *points.first()?;
    let mut kept = vec![start];
    for (index, point) in points.iter().enumerate().skip(1) {
        let before = kept[kept.len() - 1];
        let far = (point.0 - before.0).powi(2) + (point.1 - before.1).powi(2) >= 0.5;
        if far || index == points.len() - 1 && *point != before {
            kept.push(*point);
        }
    }
    let mut parts = Vec::with_capacity(kept.len());
    let mut out_of = start;
    for index in 1..kept.len() {
        let (before, point) = (kept[index - 1], kept[index]);
        let (into, next_out) = match kept.get(index + 1) {
            None => (point, point),
            Some(next) => {
                let last = (point.0 - before.0).hypot(point.1 - before.1).max(1e-3);
                let following = (next.0 - point.0).hypot(next.1 - point.1).max(1e-3);
                let ratio = following / (last + following);
                let axis = |before: f32, point: f32, next: f32| {
                    let out = (point + (next - before) * SMOOTH * ratio).clamp(point.min(next), point.max(next));
                    let into = (point - (out - point) * last / following).clamp(point.min(before), point.max(before));
                    (into, point + (point - into) * following / last)
                };
                let (x, y) = (axis(before.0, point.0, next.0), axis(before.1, point.1, next.1));
                ((x.0, y.0), (x.1, y.1))
            }
        };
        parts.push([out_of, into, point]);
        out_of = next_out;
    }
    Some(Curve { start, parts })
}

fn curves(points: &[Option<(f32, f32)>]) -> Vec<Curve> {
    let parts = points.split(Option::is_none);
    parts.filter_map(|part| smooth(&part.iter().flatten().copied().collect::<Vec<_>>())).collect()
}

fn write_forward(out: &mut String, curve: &Curve) {
    for [a, b, p] in &curve.parts {
        let _ = write!(out, " C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", a.0, a.1, b.0, b.1, p.0, p.1);
    }
}

fn line_path(curves: &[Curve]) -> String {
    let mut out = String::new();
    for curve in curves {
        let _ = write!(out, " M {:.1} {:.1}", curve.start.0, curve.start.1);
        write_forward(&mut out, curve);
    }
    out
}

/// The area between two lines, or above the bottom of the chart.
fn area_path(upper: &[Curve], lower: Option<&[Curve]>, bottom: f32) -> String {
    let mut out = String::new();
    for (index, curve) in upper.iter().enumerate() {
        let end = curve.parts.last().map_or(curve.start, |p| p[2]);
        let _ = write!(out, " M {:.1} {:.1}", curve.start.0, curve.start.1);
        write_forward(&mut out, curve);
        match lower.map(|l| l.get(index)) {
            Some(Some(lower)) => {
                let end = lower.parts.last().map_or(lower.start, |p| p[2]);
                let _ = write!(out, " L {:.1} {:.1}", end.0, end.1);
                for (index, [a, b, _]) in lower.parts.iter().enumerate().rev() {
                    let to = if index == 0 { lower.start } else { lower.parts[index - 1][2] };
                    let _ = write!(out, " C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", b.0, b.1, a.0, a.1, to.0, to.1);
                }
            }
            _ => _ = write!(out, " L {:.1} {bottom:.1} L {:.1} {bottom:.1}", end.0, curve.start.0),
        }
        out.push_str(" Z");
    }
    out
}

/// A round line as short straight ones.
fn corners(curve: &Curve) -> Vec<(f32, f32)> {
    let mut out = vec![curve.start];
    for [a, b, end] in &curve.parts {
        let from = out[out.len() - 1];
        let steps = ((end.0 - from.0).hypot(end.1 - from.1) / 3.0).ceil().clamp(1.0, 16.0) as usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let s = 1.0 - t;
            let axis = |from: f32, a: f32, b: f32, end: f32| s * s * s * from + 3.0 * s * s * t * a + 3.0 * s * t * t * b + t * t * t * end;
            out.push((axis(from.0, a.0, b.0, end.0), axis(from.1, a.1, b.1, end.1)));
        }
    }
    out
}

/// A broken line through points.
fn dashes(points: &[(f32, f32)], dash: (f32, f32)) -> String {
    let mut out = String::new();
    // How far the current dash or gap has come.
    let (mut drawn, mut done) = (true, 0.0);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        let point = |at: f32| (a.0 + (b.0 - a.0) * at / length, a.1 + (b.1 - a.1) * at / length);
        let mut at = 0.0;
        while at < length {
            let size = if drawn { dash.0 } else { dash.1 };
            let to = (at + size - done).min(length);
            if drawn {
                let (from, end) = (point(at), point(to));
                let _ = write!(out, " M {:.1} {:.1} L {:.1} {:.1}", from.0, from.1, end.0, end.1);
            }
            done += to - at;
            if done >= size - 1e-3 {
                (drawn, done) = (!drawn, 0.0);
            }
            at = to;
        }
    }
    out
}

/// A bar between two heights, with round corners at `to`.
fn bar_path(x: f32, w: f32, from: f32, to: f32, round: bool) -> String {
    let r = if round { 4f32.min(w / 2.0).min((from - to).abs()) } else { 0.0 };
    let inner = to + r * (from - to).signum();
    let right = x + w;
    format!(
        " M {x:.2} {from:.2} V {inner:.2} Q {x:.2} {to:.2} {:.2} {to:.2} H {:.2} Q {right:.2} {to:.2} {right:.2} {inner:.2} V {from:.2} Z",
        x + r, right - r
    )
}

/// An axis whose steps are powers of ten.
pub(crate) fn log_axis(low: f64, high: f64, card: &Value) -> Axis {
    let whole = |v: f64, round: fn(f64) -> f64| if v.abs() < 1.0 { v } else { round(v) };
    let fit_data = flag(&card["fit_y_data"], false);
    let bound = |key: &str| card[key].as_f64();
    let min = match bound("min_y_axis") {
        Some(b) if fit_data => b.min(whole(low, f64::floor)),
        Some(b) => b,
        None => whole(low * 0.95, f64::floor),
    };
    let max = match bound("max_y_axis") {
        Some(b) if fit_data => b.max(whole(high, f64::ceil)),
        Some(b) => b,
        None => whole(high * 1.05, f64::ceil),
    };
    let min = min.max(f64::EPSILON);
    let max = if max > min { max } else { min * 10.0 };
    let span = max.log10() - min.log10();
    let mut step = 10f64.powf(span.log10().floor());
    if 5.0 / span * step <= 0.5 {
        step *= 10.0;
    }
    let step = step.max(1.0);
    let first = (min.log10() / step).ceil() as i64;
    let last = (max.log10() / step).floor() as i64;
    let mut ticks = vec![min];
    ticks.extend((first..=last).map(|n| 10f64.powf(n as f64 * step)).filter(|t| *t > min && *t < max));
    ticks.push(max);
    let range = nice((high - low).max(f64::EPSILON) / 5.0);
    Axis { min, max, ticks, digits: if high > low { (-(range.log10() + 1e-9).floor()).max(0.0) as usize } else { 1 } }
}

impl Builder<'_> {
    fn statistics_of(&self, card: &Value) -> Option<(&Statistics, Chart)> {
        let data = self.context.store.statistics.get(&feed(card))?;
        // Steps of ten seconds avoid drawing everything again for every event.
        let now = (self.now / 10.0).floor() * 10.0;
        Some((data, chart(self.context.store, card, data, now, self.disabled)))
    }

    /// The card with the period that is selected in the energy cards.
    pub(crate) fn dated<'c>(&mut self, card: &'c Value) -> Cow<'c, Value> {
        if !statistic_card::follows_energy(card) {
            return Cow::Borrowed(card);
        }
        let range = self.energy_range(energy::key(card).unwrap_or_default());
        let mut card = card.clone();
        let feed = if card["type"] == "statistic" {
            let (start, end) = range.instants();
            card["period"] = json!({"fixed_period": {"start": start.to_rfc3339(), "end": (end + chrono::Duration::milliseconds(1)).to_rfc3339()}});
            statistic_card::feed(&card)
        } else {
            card["days_to_show"] = format!("{}/{}", range.first, range.last).into();
            if card["period"].is_null() || card["period"] == "auto" {
                card["period"] = json!(match range.period() {
                    Period::Hour => "hour",
                    Period::Day => "day",
                    Period::Month => "month",
                });
            }
            Some(feed(&card)).filter(|f| !matches!(f, Feed::Statistics { ids, .. } if ids.is_empty()))
        };
        self.feeds.extend(feed.filter(|f| !self.feeds.contains(f)));
        Cow::Owned(card)
    }

    /// Leaves out what is hidden by the legend.
    fn hide_statistics(&self, key: &Key, data: &Statistics, chart: &mut Chart) {
        let together = chart.labels.len() > 1;
        chart.hide(|s| self.is_hidden(key, if together { &data.list[s.statistic].id } else { &s.name }));
    }

    /// The values at the time that is nearest.
    fn statistics_tip(&self, card: &Value, data: &Statistics, chart: &Chart, plot: &Plot, at: (f32, f32)) -> Option<Tip> {
        let store = self.context.store;
        let time = chart.nearest(plot.time(at)?)?;
        let bars = kind(card).0;
        let moment = |at: f64| format::exact_date_time(store, &local(at));
        let date = |at: f64| format::long_date(store, local(at).date_naive());
        let mut lines = vec![];
        for s in &chart.series {
            let Some(value) = s.at(time) else { continue };
            let statistic = &data.list[s.statistic];
            if lines.is_empty() {
                let of_bar = |t: &&(f64, f64)| t.0 == time || (t.0 + t.1) / 2.0 == time;
                let (from, to) = statistic.times.iter().find(of_bar).copied().unwrap_or((time, time));
                lines.push(Line::plain(match period(card) {
                    _ if !bars => moment(time),
                    "day" => date(from),
                    "week" | "month" | "year" => format!("{} – {}", date(from), date(to)),
                    _ => format!("{} – {}", moment(from), format::exact_time(store, &local(to))),
                }));
            }
            let precision = store.registry.get(&statistic.id).and_then(|r| r.precision);
            let value = format::rounded(value, precision.unwrap_or(0), precision.unwrap_or(2), &store.locale);
            let value = format::with_unit(value, &chart.unit, &store.locale);
            let color = rgb(s.color).with_alpha(if bars { s.fill } else { s.opacity });
            lines.push(Line::dot(color, format!("{}: {value}", s.name)));
        }
        let mut marks = Canvas::default();
        chart_touch::pointer(&mut marks, plot.x(time), plot.top, plot.bottom);
        Some(Tip { place: Place::Top, marks, lines })
    }

    pub(crate) fn statistics_height(&mut self, card: &Value, w: f32) -> f32 {
        let key = chart_touch::key(card, 0);
        let card = &*self.dated(card);
        let width = w - BORDER - 32.0;
        let top = if card["title"].is_string() { TITLE } else { 16.0 };
        let Some((data, chart)) = self.statistics_of(card).filter(|(data, _)| !data.list.is_empty()) else {
            return BORDER + top + 60.0 + 16.0;
        };
        let entries = legend_entries(card, self.context.store, data, &chart);
        let legend = self.legend(card, &key, entries, width);
        BORDER + top + (width / 2.0).clamp(200.0, 350.0) + legend.height() + 16.0
    }

    pub(crate) fn statistics_graph(&mut self, card: &Value, area: Rect) {
        let key = chart_touch::key(card, 0);
        let card = &*self.dated(card);
        let store = self.context.store;
        let palette = self.palette;
        let mut canvas = Canvas::default();
        let (left, width) = (17.0, area.w - BORDER - 32.0);
        let mut y = 17.0;
        if let Some(title) = card["title"].as_str() {
            canvas.text(&fit(title, 24.0, false, width - 32.0), left, 35.4, 24.0, palette.text, false, Align::Left);
            self.opener(&mut canvas, card, area.w);
            y = 1.0 + TITLE;
        }
        let mut found = self.statistics_of(card);
        let loaded = found.is_some();
        let Some((data, chart)) = found.as_mut().filter(|(data, _)| !data.list.is_empty()) else {
            let text = format::text(store, if loaded { "no_statistics" } else { "loading_statistics" });
            canvas.text(text, area.w / 2.0, y + 30.0, 14.0, palette.secondary, false, Align::Center);
            return self.canvas(area, canvas, true, 0.0, quiet());
        };
        let entries = legend_entries(card, store, data, chart);
        let legend = self.legend(card, &key, entries, width);
        let (height, legend) = if row_count(card).is_some() {
            let room = area.h - 17.0 - y;
            let legend = legend.within(room);
            ((room - legend.height()).max(60.0), legend)
        } else {
            ((width / 2.0).clamp(200.0, 350.0), legend)
        };
        self.hide_statistics(&key, data, chart);
        chart.zoom(self.zoom(&key), self.now, kind(card).0);
        let place = Rect { x: left, y, w: width, h: height };
        let plot = self.statistics_plot(&mut canvas, card, chart, place);
        let tip = self.probed(&key).and_then(|at| self.statistics_tip(card, data, chart, &plot, at));
        self.canvas(area, canvas, true, 0.0, quiet());
        self.time_probe(&key, Rect { x: area.x + left, y: area.y + y, ..place }, tip);
        self.draw_legend(&legend, area.x + left, area.y + y + height);
    }

    /// Returns where the chart is in the area.
    pub(crate) fn statistics_plot(&self, canvas: &mut Canvas, card: &Value, chart: &Chart, area: Rect) -> Plot {
        let start_of_plot = canvas.mark();
        let store = self.context.store;
        let palette = self.palette;
        let (bars, stacked) = kind(card);
        let log = flag(&card["logarithmic_scale"], false);
        // Lower and upper end of each value.
        let ends: Vec<Ends> = if let Some(layers) = &chart.layers {
            layered(&chart.series, layers.below)
        } else if stacked {
            stack(&chart.series)
        } else {
            chart.series.iter().map(|s| s.points.iter().map(|p| (p.0, p.1.map(|v| (0.0, v)))).collect()).collect()
        };
        let lines = chart.lines.iter().flat_map(|l| &l.points).map(|p| p.1);
        let values = || ends.iter().flatten().filter_map(|p| p.1).map(|v| v.1).chain(lines.clone()).filter(|v| !log || *v > 0.0);
        let (mut low, mut high) = values().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        if low > high {
            (low, high) = (if log { 1.0 } else { 0.0 }, 1.0);
        }
        // Bars stand on zero, unless the axis is chosen.
        let from_zero = (bars || chart.layers.is_some()) && !log && card["min_y_axis"].is_null() && card["max_y_axis"].is_null();
        let axis = if log {
            log_axis(low, high, card)
        } else if from_zero {
            axis(low.min(0.0), high.max(0.0), &chart.unit, card, 0.0)
        } else {
            axis(low, high, &chart.unit, card, GAP_OF_DATA)
        };
        // Without anything to show there is only the time.
        let empty = chart.slim && ends.iter().all(Vec::is_empty) && chart.lines.is_empty();
        let axis = if empty { Axis { ticks: vec![], ..axis } } else { axis };
        let tick_text = |v: f64| {
            let digits = if v == 0.0 { 0 } else { axis.digits };
            format::rounded(v, digits, digits, &store.locale)
        };
        let widest = axis.ticks.iter().map(|t| text_width(&tick_text(*t), FONT, false)).fold(0.0, f32::max);
        let mut plot_left = area.x + widest + 12.0;
        let slider = if chart.part.is_some() { zoom::SPACE } else { 0.0 };
        let (top, bottom) = (area.y + PLOT_TOP, area.y + area.h - PLOT_BOTTOM - slider);

        let mut times: Vec<f64> = ends.iter().flatten().map(|p| p.0).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let Extent { start, end, days, whole, parts } = chart.extent(self.now);
        let ticks = time_axis::parted_ticks(store, start, end, days, whole, period(card), parts);
        if empty {
            // There are no numbers at the left that leave room for the first label.
            plot_left += ticks.first().map_or(0.0, |t| text_width(&t.text, FONT, t.bold) / 2.0 - 8.0).max(0.0);
        } else if let Some(first) = ticks.first().filter(|t| chart.layers.is_some() && t.at == start) {
            // Its label is below the edge, if there is room for it.
            let label = area.x + text_width(&first.text, FONT, first.bold) / 2.0 + 4.0;
            if area.w >= NARROW {
                plot_left = plot_left.max(label);
            }
        }
        // The smallest distance between bars is the room for each of them.
        let band = if bars { times.windows(2).map(|t| t[1] - t[0]).fold(f64::INFINITY, f64::min) } else { 0.0 };
        let band = if band.is_finite() { band } else { (end - start) / 2.0 };
        let band = chart.span.as_ref().map_or(band, |s| s.band);
        // The part of a zoomed chart has its bars cut off at the edges.
        let beside = if chart.part.is_some() { 0.0 } else { band };
        let (from, span) = (start - beside / 2.0, end - start + beside);

        // The last label must not leave the card.
        let mut plot_width = area.x + area.w - 1.0 - plot_left;
        let full_width = plot_width;
        let full = |t: f64| ((t - from) / span) as f32 * full_width;
        let seen = time_axis::visible(&ticks, (start, end), full, full);
        for tick in ticks.iter().filter(|t| t.at == end || seen.iter().any(|s| s.0.at == t.at)) {
            let share = ((tick.at - from) / span) as f32;
            if share > 0.5 {
                let room = area.x + area.w - text_width(&tick.text, FONT, tick.bold) / 2.0 - time_axis::MARGIN - plot_left;
                plot_width = plot_width.min(room / share);
            }
        }
        let right = plot_left + plot_width;
        let plot = Plot { left: plot_left - area.x, right: right - area.x, top: top - area.y, bottom: bottom - area.y, from, span, low: axis.min, high: axis.max };
        let x = |t: f64| plot_left + ((t - from) / span) as f32 * plot_width;
        let scale = |v: f64| {
            let part = |v: f64| if log { v.max(axis.min).log10() } else { v };
            let share = (part(v) - part(axis.min)) / (part(axis.max) - part(axis.min));
            // Values outside of a fixed axis stay inside of the chart.
            (bottom - share as f32 * (bottom - top)).clamp(top, bottom)
        };

        canvas.text(&chart.unit, plot_left, top - 9.0, FONT, palette.text, false, Align::Left);
        let mut grid = String::new();
        for v in &axis.ticks {
            let _ = write!(grid, "M {:.1} {:.1} H {right:.1} ", plot_left - 5.0, scale(*v));
            if !axis.is_labelled(*v, &scale) {
                continue;
            }
            canvas.text(&tick_text(*v), plot_left - 8.0, scale(*v) - 1.0, FONT, palette.text, false, Align::Right);
        }
        let inner = ticks.iter().map(|t| t.at).filter(|t| *t != start && *t != end);
        for at in [start, end].into_iter().chain(inner) {
            let _ = write!(grid, "M {:.1} {top:.1} V {bottom:.1} ", x(at));
        }
        if bars {
            let _ = write!(grid, "M {plot_left:.1} {top:.1} V {bottom:.1}");
        }
        for (tick, middle) in time_axis::visible(&ticks, (start, end), full, x) {
            let _ = write!(grid, "M {middle:.1} {bottom:.1} v 5 ");
            canvas.text(&tick.text, middle, bottom + 13.5, FONT, palette.text, tick.bold, Align::Center);
        }
        canvas.stroke(grid, palette.divider, 1.0);

        // What is beside a part is outside of it.
        let mut inner = Canvas::default();
        let outer = canvas;
        let canvas = if chart.part.is_some() { &mut inner } else { &mut *outer };
        if bars {
            let room = (band / span) as f32 * plot_width;
            self.statistics_bars(canvas, chart, &ends, stacked, room, &x, &scale);
            for line in &chart.lines {
                let points: Vec<_> = line.points.iter().map(|p| (x(p.0), scale(p.1))).collect();
                canvas.stroke(dashes(&points, DASH), palette.text, LINE);
            }
        } else {
            self.statistics_lines(canvas, chart, stacked, log, empty, &ends, plot_left..right, bottom, &x, &scale);
        }
        if chart.part.is_some() {
            let seen = Rect { x: plot_left, y: top - 1.0, w: plot_width, h: bottom - top + 2.0 };
            inner.keep(Default::default(), area);
            outer.window = Some(Box::new((seen, inner)));
        }
        outer.keep(start_of_plot, area);
        plot
    }

    #[allow(clippy::too_many_arguments)]
    fn statistics_lines(
        &self,
        canvas: &mut Canvas,
        chart: &Chart,
        stacked: bool,
        log: bool,
        empty: bool,
        ends: &[Ends],
        across: std::ops::Range<f32>,
        bottom: f32,
        x: &dyn Fn(f64) -> f32,
        scale: &dyn Fn(f64) -> f32,
    ) {
        let (plot_left, right) = (across.start, across.end);
        if let Some(layers) = &chart.layers {
            self.shaded_lines(canvas, chart, layers, ends, x, scale);
            if !empty {
                canvas.stroke(format!("M {plot_left:.1} {:.1} H {right:.1}", scale(0.0)), self.palette.secondary, LINE);
            }
            return;
        }
        let mut below: Option<Vec<Curve>> = None;
        let mut drawn: Vec<Vec<Curve>> = vec![];
        for (series, ends) in chart.series.iter().zip(ends) {
            let points: Points = ends.iter().map(|p| (p.0, p.1.map(|v| v.1).filter(|v| !log || *v > 0.0))).collect();
            let points = if stacked { points } else { thin(points, ((right - plot_left) * 2.0) as usize) };
            let line = curves(&points.iter().map(|p| p.1.map(|v| (x(p.0), scale(v)))).collect::<Vec<_>>());
            let lower = series.band.and_then(|b| drawn.get(b)).or(below.as_ref());
            if stacked || series.band.is_some() {
                canvas.fill(area_path(&line, lower.map(Vec::as_slice), bottom), rgb(series.color).with_alpha(AREA));
            }
            if series.opacity > 0.0 {
                canvas.stroke(line_path(&line), rgb(series.color).with_alpha(series.opacity), LINE);
            }
            if stacked {
                below = Some(line);
            } else {
                drawn.push(line);
            }
        }
    }

    fn shaded_lines(
        &self,
        canvas: &mut Canvas,
        chart: &Chart,
        layers: &Layers,
        ends: &[Ends],
        x: &dyn Fn(f64) -> f32,
        scale: &dyn Fn(f64) -> f32,
    ) {
        for index in &layers.order {
            let line = |end: fn((f64, f64)) -> f64| -> Vec<_> { ends[*index].iter().map(|p| p.1.map(|v| (x(p.0), scale(end(v))))).collect() };
            let (lower, upper) = (line(|v| v.0), line(|v| v.1));
            let heights = || lower.iter().chain(&upper).flatten().map(|p| p.1);
            let (top, bottom) = (heights().fold(f32::MAX, f32::min), heights().fold(f32::MIN, f32::max));
            let (lower, upper) = (curves(&lower), curves(&upper));
            let color = rgb(chart.series[*index].color);
            let mut colors = [0.75, 0.625, 0.5, 0.375, 0.25].map(|a| color.with_alpha(0.7 * a));
            if *index >= layers.below {
                colors.reverse();
            }
            canvas.shade(area_path(&upper, Some(&lower), bottom), 0.0, (top, bottom), colors);
            canvas.stroke(line_path(&upper), color, 1.0);
        }
        for line in &chart.lines {
            let points: Vec<_> = line.points.iter().map(|p| Some((x(p.0), scale(p.1)))).collect();
            for curve in curves(&points) {
                canvas.stroke(dashes(&corners(&curve), SHORT), self.palette.text, LINE);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn statistics_bars(
        &self,
        canvas: &mut Canvas,
        chart: &Chart,
        ends: &[Ends],
        stacked: bool,
        room: f32,
        x: &dyn Fn(f64) -> f32,
        scale: &dyn Fn(f64) -> f32,
    ) {
        let compared = chart.series.iter().any(|s| s.earlier);
        let columns = if stacked { 1 + usize::from(compared) } else { ends.len().max(1) };
        let between = room * (35.0 - 4.0 * columns as f32).max(15.0) / 100.0;
        let width = ((room - between) / (columns as f32 + (columns - 1) as f32 * 0.1)).max(1.0);
        let thin = chart.slim;
        let width = if thin { width.min(WIDEST) } else { width };
        let all = width * (columns as f32 + (columns - 1) as f32 * 0.1);
        for (index, (series, list)) in chart.series.iter().zip(ends).enumerate() {
            let column = if stacked { usize::from(compared && !series.earlier) } else { index } as f32 * width * 1.1;
            let mut path = String::new();
            for (at_index, (at, value)) in list.iter().enumerate() {
                let Some((from, to)) = value.filter(|v| v.0 != v.1) else { continue };
                // Only the outermost bar of a stack has round corners.
                let outermost = !stacked
                    || !ends[index + 1..].iter().zip(&chart.series[index + 1..]).any(|(later, other)| {
                        other.earlier == series.earlier && later[at_index].1.is_some_and(|v| v.0 != v.1 && (v.1 < v.0) == (to < from))
                    });
                let (from, to) = (scale(from), scale(to));
                // The border is inside of the bar, but a thin one is on its edge.
                let line = if thin { 0.0 } else { LINE.min((from - to).abs()).min(width) };
                let inset = line / 2.0 * (from - to).signum();
                let left = x(*at) - all / 2.0 + column + line / 2.0;
                path.push_str(&bar_path(left, width - line, from - inset, to + inset, outermost));
            }
            canvas.fill(path.clone(), rgb(series.color).with_alpha(series.fill));
            if series.opacity > 0.0 {
                canvas.stroke(path, rgb(series.color).with_alpha(series.opacity), if thin { 1.0 } else { LINE });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(ids: &[&str], rows: Value) -> Statistics {
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let info: Vec<Value> = ids
            .iter()
            .map(|id| json!({"statistic_id": id, "name": id, "display_unit_of_measurement": "kWh", "unit_class": "energy"}))
            .collect();
        parse(&ids, &json!({"info": info, "statistics": rows, "unit": "kWh"}))
    }

    fn hours(values: &[(i64, f64)], kinds: &[&str]) -> Value {
        values
            .iter()
            .map(|(hour, v)| {
                let mut row = json!({"start": hour * 3_600_000, "end": (hour + 1) * 3_600_000});
                kinds.iter().enumerate().for_each(|(i, k)| row[*k] = (v + i as f64).into());
                row
            })
            .collect()
    }

    #[test]
    fn hidden_bars_leave_their_place() {
        let data = data(&["a", "b"], json!({"a": hours(&[(1, 5.0), (2, 6.0)], &["change"]), "b": hours(&[(1, 1.0)], &["change"])}));
        let card = json!({"entities": ["a", "b"], "stat_types": ["change"], "chart_type": "bar"});
        let mut chart = points(&card, &data);
        let middle = 1.5 * 3600.0;
        assert_eq!(chart.nearest(middle + 100.0), Some(middle));
        assert_eq!((chart.series[0].at(middle), chart.series[0].at(1.0)), (Some(5.0), None));
        chart.hide(|s| s.statistic == 0);
        assert_eq!(chart.series.len(), 2);
        assert_eq!((chart.nearest(1e9), chart.series[0].at(middle)), (Some(middle), None));

        let store = Store::new("en");
        let ui = Builder::new(&store, 400.0, true, 1e9);
        let plot = Plot { left: 0.0, right: 100.0, top: 0.0, bottom: 100.0, from: 0.0, span: 10_000.0, low: 0.0, high: 1.0 };
        let tip = ui.statistics_tip(&card, &data, &chart, &plot, (50.0, 50.0)).unwrap();
        assert_eq!(tip.lines.len(), 2);
        assert!(tip.lines[0].text.contains(" – "));
        assert_eq!(tip.lines[1].text, "b (change): 1 kWh");
        assert!(ui.statistics_tip(&card, &data, &chart, &plot, (50.0, 101.0)).is_none());
    }

    fn points(card: &Value, data: &Statistics) -> Chart {
        chart(&Store::new("en"), card, data, 1e9, 0)
    }

    #[test]
    fn lines_have_gaps_and_end_at_the_last_start() {
        let card = json!({"entities": ["a:b"], "stat_types": "mean"});
        let data = data(&["a:b"], json!({"a:b": hours(&[(0, 1.0), (1, 2.0), (4, 3.0), (5, 4.0)], &["mean"])}));
        let chart = points(&card, &data);
        let h = 3600.0;
        assert_eq!(
            chart.series[0].points,
            [(0.0, Some(1.0)), (h, Some(2.0)), (2.0 * h, Some(2.0)), (2.0 * h, None), (4.0 * h, Some(3.0)), (5.0 * h, Some(4.0))]
        );
        assert_eq!(chart.unit, "kWh");
        assert_eq!(chart.series[0].name, "a:b (mean)");
    }

    #[test]
    fn a_band_lies_between_minimum_and_maximum() {
        let card = json!({"entities": ["a:b"]});
        let data = data(&["a:b"], json!({"a:b": hours(&[(0, 1.0), (1, 2.0)], &["min", "mean", "max"])}));
        let chart = points(&card, &data);
        let names: Vec<_> = chart.series.iter().map(|s| (s.name.as_str(), s.opacity, s.band)).collect();
        assert_eq!(names, [("a:b (min)", HALF, None), ("a:b (mean)", 1.0, None), ("a:b (max)", HALF, Some(0))]);
    }

    #[test]
    fn a_sum_counts_from_the_start() {
        let card = json!({"entities": ["a:b"], "stat_types": ["sum"]});
        let data = data(&["a:b"], json!({"a:b": hours(&[(0, 100.0), (1, 103.0)], &["sum"])}));
        assert_eq!(points(&card, &data).series[0].points[1].1, Some(3.0));
    }

    #[test]
    fn stacks_add_values_with_the_same_sign() {
        let card = json!({"entities": ["a:b", "a:c", "a:d"], "stat_types": "change", "chart_type": "bar-stack", "period": "day"});
        let row = |v: f64| hours(&[(0, v)], &["change"]);
        let data = data(&["a:b", "a:c", "a:d"], json!({"a:b": row(2.0), "a:c": row(-1.0), "a:d": row(3.0)}));
        let ends: Vec<_> = stack(&points(&card, &data).series).into_iter().map(|s| s[0].1).collect();
        assert_eq!(ends, [Some((0.0, 2.0)), Some((0.0, -1.0)), Some((2.0, 5.0))]);
    }

    #[test]
    fn a_zoomed_chart_keeps_what_is_seen() {
        let points = |from: i32, to: i32| (from..=to).map(|t| (f64::from(t) * 10.0, Some(1.0))).collect::<Points>();
        let chart = || Chart { series: vec![Series { points: points(0, 10), opacity: 1.0, ..Default::default() }], ..Default::default() };
        let zoom = Zoom::around(0.5);
        let (mut lines, mut bars) = (chart(), chart());
        lines.zoom(Some(&zoom), 100.0, false);
        bars.zoom(Some(&zoom), 100.0, true);
        // From 35 to 65. Lines also go on to the next points.
        assert_eq!((&lines.series[0].points, &bars.series[0].points), (&points(3, 7), &points(4, 6)));
        assert_eq!((lines.nearest(33.0), lines.nearest(99.0)), (Some(40.0), Some(60.0)));
        // Between two points there is still a line.
        assert_eq!(within(points(0, 10), (52.0, 58.0), true, |p| p.0), points(5, 6));
        assert!(within(points(0, 10), (52.0, 58.0), false, |p| p.0).is_empty());

        let store = Store::new("en");
        let ui = Builder::new(&store, 500.0, true, 100.0);
        let mut canvas = Canvas::default();
        let plot = ui.statistics_plot(&mut canvas, &json!({}), &lines, Rect { x: 0.0, y: 0.0, w: 400.0, h: 200.0 });
        assert!((plot.time((plot.left, 50.0)).unwrap() - 35.0).abs() < 0.01 && plot.bottom < 200.0 - zoom::SPACE);
        assert!(canvas.window.is_some_and(|w| w.0.x == plot.left && !w.1.shapes.is_empty()));
    }

    #[test]
    fn lines_stay_between_their_points() {
        let curve = smooth(&[(0.0, 0.0), (10.0, 20.0), (20.0, 0.0), (30.0, 0.0)]).unwrap();
        assert_eq!(curve.parts.len(), 3);
        for [a, b, _] in curve.parts {
            assert!((0.0..=20.0).contains(&a.1) && (0.0..=20.0).contains(&b.1));
        }
    }

    #[test]
    fn many_points_become_few_without_losing_extremes() {
        let mut points: Points = (0..9000).map(|i| (f64::from(i), Some(f64::from(i % 10)))).collect();
        points[4321].1 = Some(99.0);
        points[6000].1 = None;
        let few = thin(points, 700);
        assert!(few.len() < 1600, "{}", few.len());
        assert!(few.iter().any(|p| p.1 == Some(99.0)) && few.iter().any(|p| p.1.is_none()));
        assert!(few.windows(2).all(|p| p[0].0 <= p[1].0));
    }

    #[test]
    fn a_logarithmic_axis_has_powers_of_ten() {
        let axis = log_axis(0.5, 4700.0, &json!({}));
        assert_eq!(axis.ticks, [0.475, 1.0, 10.0, 100.0, 1000.0, 4935.0]);
    }

    #[test]
    fn the_configured_unit_wins_if_a_statistic_has_it() {
        let info = json!([
            {"statistic_id": "a:b", "unit_class": "energy", "display_unit_of_measurement": "kWh"},
            {"statistic_id": "a:c", "unit_class": "power", "display_unit_of_measurement": "W"},
        ]);
        let ids = ["a:b".to_string()];
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(unit(&info, &ids, Some("W")), pair("power", "W"));
        assert_eq!(unit(&info, &ids, Some("m")), pair("energy", "kWh"));
    }
}
