//! The energy cards with bars: usage, solar, gas, water and the single devices.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, block, fit, rgb, text_width, wrap};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, flag, none};
use crate::chart_touch::{self, Line, Place, Tip};
use crate::color::Rgb;
use crate::energy::{self, Energy, Kind, Period, Range, Source};
use crate::energy_cards::{BATTERY_IN, BATTERY_OUT, GAS, GRID_IN, SOLAR, WATER, grid_out, money, shade};
use crate::energy_date::PRIMARY;
use crate::energy_devices::UNKNOWN;
use crate::format;
use crate::grid::Rect;
use crate::history::{COLORS, local};
use crate::legend::Entry;
use crate::statistics::{Chart, Dashed, Plot, Points, Series, Span, TITLE};
use crate::store::Store;
use crate::time_axis::DAY;
use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike};
use crate::zones::Local;
use serde_json::{Value, json};
use slint::Color;
use std::collections::BTreeMap;

const HOUR: f64 = 3600.0;
const PADDING: f32 = 17.0;
/// Days before the first and after the last month.
const MONTH_PADDING: f64 = 5.0;
/// Height of a value next to the title, and the room around it.
const CHIP: f32 = 26.8;
const CHIP_GAP: f32 = 8.0;
/// A source with a smaller part of the energy does not count.
const NEGLIGIBLE: f64 = 0.01;
/// What no device has measured, and what they have measured too much.
const UNTRACKED: &str = "untracked";
const OVER_REPORTED: &str = "over-reported";
/// The most devices that a touch lists.
const LISTED: usize = 10;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Graph {
    Usage,
    Solar,
    Gas,
    Water,
    Devices,
}

/// Energy by the start of the period, in seconds.
type Values = BTreeMap<i64, f64>;

fn values(changes: &[(f64, f64)]) -> Values {
    changes.iter().map(|(at, v)| (*at as i64, *v)).collect()
}

fn rounded(value: f64) -> f64 {
    (value * 1000.0).round()
}

/// Shortens the bars of sources by what did not reach the house. If several
/// sources were in use, nobody knows which one it was, so that their sum is
/// returned.
fn shorten(sources: &mut [Values], unused: &Values, used: &Values) -> Values {
    let mut together = Values::new();
    for (at, _) in unused.iter().filter(|u| rounded(*u.1) != 0.0) {
        let total: f64 = sources.iter().filter_map(|s| s.get(at)).sum();
        let active: Vec<usize> = (0..sources.len()).filter(|i| sources[*i].get(at).is_some_and(|v| *v > total * NEGLIGIBLE)).collect();
        for source in sources.iter_mut() {
            source.remove(at);
        }
        let used = used.get(at).copied().unwrap_or(0.0);
        match active.as_slice() {
            [one] => _ = sources[*one].insert(*at, used),
            _ if rounded(used) != 0.0 => _ = together.insert(*at, used),
            _ => (),
        }
    }
    together
}

pub(crate) fn named(text: &str, name: &str) -> String {
    text.replace("{name}", name)
}

pub(crate) fn day_title(store: &Store, day: &DateTime<Local>) -> String {
    format::short_weekday_and_day(store, day.date_naive())
}

/// The time axis for a range, with bars for these periods.
fn span(range: Range, period: Period) -> Span {
    let start = energy::midnight(range.first).timestamp() as f64;
    let last = energy::midnight(range.last).timestamp() as f64;
    match period {
        Period::Hour => {
            let end = energy::midnight(range.last + Duration::days(1)).timestamp() as f64;
            Span { start, end: end - HOUR / 2.0, band: HOUR, parts: 6.0 }
        }
        Period::Day => Span { start, end: last, band: DAY, parts: 6.0 },
        Period::Month => {
            let month = energy::midnight(energy::month_start(range.last, 0)).timestamp() as f64;
            let months = (range.last.year() - range.first.year()) * 12 + range.last.month() as i32 - range.first.month() as i32;
            let starts = (0..=months.max(0)).map(|n| energy::month_start(range.first, n));
            let starts: Vec<_> = starts.collect();
            let band = starts.windows(2).map(|m| (m[1] - m[0]).num_days()).min().unwrap_or(30) as f64 * DAY;
            Span { start: start - MONTH_PADDING * DAY, end: month + MONTH_PADDING * DAY, band, parts: f64::from(months.clamp(1, 5)) }
        }
    }
}

impl Graph {
    fn sources(self, energy: &Energy) -> Vec<&Source> {
        let kind = match self {
            Self::Usage | Self::Devices => return vec![],
            Self::Solar => Kind::Solar,
            Self::Gas => Kind::Gas,
            Self::Water => Kind::Water,
        };
        energy.of(kind).collect()
    }

    fn unit(self, energy: &Energy) -> &str {
        match self {
            Self::Gas => &energy.gas_unit,
            Self::Water => &energy.water_unit,
            _ => "kWh",
        }
    }

    fn color(self) -> Rgb {
        match self {
            Self::Gas => GAS,
            Self::Water => WATER,
            _ => SOLAR,
        }
    }
}

impl Builder<'_> {
    fn energy_chart(&self, graph: Graph, card: &Value, energy: &Energy) -> Chart {
        let combine = self.combines(card, energy);
        let half = if energy.range.period() == Period::Hour { HOUR / 2.0 } else { 0.0 };
        let mut chart = Chart { unit: graph.unit(energy).into(), span: Some(span(energy.range, energy.range.period())), slim: true, ..Default::default() };
        if graph == Graph::Devices {
            chart.series = self.single_devices(card, energy, half, None);
            return chart;
        }
        let mut add = |name: String, color: Rgb, points: Points| {
            chart.series.push(Series { name, color, opacity: 1.0, fill: 0.5, points, ..Default::default() });
        };
        if graph == Graph::Usage {
            for (name, color, values) in self.usage(energy, combine) {
                add(name, color, values.into_iter().map(|(at, v)| (at as f64 + half, Some(v))).collect());
            }
            return chart;
        }
        let sources = graph.sources(energy);
        let mut groups: Vec<Vec<&Source>> = sources.iter().map(|s| vec![*s]).collect();
        if combine && sources.len() > 1 {
            groups = vec![sources];
        }
        let store = self.context.store;
        let names: Vec<String> = groups
            .iter()
            .map(|group| match group.as_slice() {
                [one] => one.name.clone().unwrap_or_else(|| one.from.first().map(|id| energy.label(store, id)).unwrap_or_default()),
                _ => format::text(store, match graph {
                    Graph::Gas => "energy.gas",
                    Graph::Water => "energy.water",
                    _ => "energy.solar",
                }).into(),
            })
            .collect();
        let titled = |key, name: &str| named(format::text(store, key), name);
        for (index, group) in groups.iter().enumerate() {
            let ids: Vec<&str> = group.iter().flat_map(|s| &s.from).map(String::as_str).collect();
            let points = energy.joined(&ids).into_iter().filter(|p| p.1 != 0.0).map(|(at, v)| (at + half, Some(v)));
            let name = if graph == Graph::Solar { titled("energy.production", &names[index]) } else { names[index].clone() };
            add(name, shade(graph.color(), index, self.dark), points.collect());
        }
        if graph == Graph::Solar {
            let lines = self.expected(energy, &groups, half).into_iter();
            chart.lines = lines.map(|(index, points)| Dashed { name: titled("energy.forecast", &names[index]), points }).collect();
        }
        chart
    }

    /// The same with the bars of the period to compare with, each beside the one of now.
    fn compared_chart(&self, graph: Graph, card: &Value, energy: &Energy, earlier: Option<&Energy>) -> Chart {
        let mut chart = self.energy_chart(graph, card, energy);
        let Some(earlier) = earlier else { return chart };
        let mut other = self.energy_chart(graph, card, earlier);
        if graph == Graph::Devices {
            // They are the same devices in the same order.
            let half = if earlier.range.period() == Period::Hour { HOUR / 2.0 } else { 0.0 };
            other.series = self.single_devices(card, earlier, half, Some(energy));
        }
        let moved = |time: f64| {
            let day = local(time).date_naive();
            let there = energy.range.beside(earlier.range, day);
            energy::midnight(there).timestamp() as f64 + time - energy::midnight(day).timestamp() as f64
        };
        for mut series in other.series {
            series.points.iter_mut().for_each(|p| p.0 = moved(p.0));
            (series.opacity, series.fill, series.earlier) = (0.5, 0.2, true);
            chart.series.push(series);
        }
        // The end of a longer month needs more room.
        let end = energy.range.beside(earlier.range, earlier.range.last);
        if end > energy.range.last {
            chart.span = Some(span(Range { last: end, ..energy.range }, energy.range.period()));
        }
        chart
    }

    /// The bars of the devices, from the one that has used the most, and of what
    /// they have not measured. `order` is the energy that decides about the order.
    fn single_devices(&self, card: &Value, energy: &Energy, half: f64, order: Option<&Energy>) -> Vec<Series> {
        let store = self.context.store;
        let bars = |id: &str, name: String, color: Rgb, values: &Values| Series {
            id: id.into(),
            name,
            color,
            opacity: 1.0,
            fill: 0.5,
            points: values.iter().map(|(at, v)| (*at as f64 + half, Some(*v))).collect(),
            ..Default::default()
        };
        let mut found: Vec<(f64, Series)> = vec![];
        for (index, device) in energy.devices.iter().enumerate() {
            let children: Vec<&str> = energy.devices.iter().filter(|d| d.parent.as_ref() == Some(&device.id)).map(|d| d.id.as_str()).collect();
            // What the devices below have used is shown there.
            let below = values(&energy.joined(&children));
            let mut own = values(energy.changes(&device.id));
            own.retain(|_, v| *v != 0.0);
            for (at, value) in &mut own {
                *value = (*value - below.get(at).unwrap_or(&0.0)).max(0.0);
            }
            let mut name = energy.device_label(store, device);
            if !children.is_empty() {
                name = format!("{name} ({})", format::text(store, "energy.untracked"));
            }
            let ranked = |id: &str| order.unwrap_or(energy).growth(id).unwrap_or(0.0);
            let used = ranked(&device.id) - children.iter().map(|id| ranked(id)).sum::<f64>();
            found.push((used, bars(&device.id, name, COLORS[index % COLORS.len()], &own)));
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        if let Some(most) = card["max_devices"].as_u64().filter(|m| *m > 0) {
            found.truncate(usize::try_from(most).unwrap_or(usize::MAX));
        }
        let mut series: Vec<Series> = found.into_iter().map(|f| f.1).collect();

        let total = &energy.total;
        if [total.from_grid, total.solar, total.from_battery, total.home].iter().any(Option::is_some) {
            let mut measured = Values::new();
            for (at, value) in series.iter().flat_map(|s| &s.points) {
                *measured.entry((at - half) as i64).or_default() += value.unwrap_or(0.0);
            }
            let rest = energy.steps.iter().map(|(at, _, flows)| (*at as i64, flows.used_total - measured.get(&(*at as i64)).unwrap_or(&0.0)));
            let (over, rest): (Values, Values) = rest.partition(|r| r.1 < 0.0);
            series.push(bars(UNTRACKED, format::text(store, "energy.untracked_use").into(), UNKNOWN, &rest));
            if !over.is_empty() {
                series.push(bars(OVER_REPORTED, format::text(store, "energy.over_reported").into(), UNKNOWN, &over));
            }
        }
        series
    }

    /// The bars of the devices under a touch, the largest first. Of many devices
    /// the small ones are one line together, with their number instead of a bar.
    fn largest<'b>(&self, bars: Vec<(&'b Series, f64)>) -> (Vec<(&'b Series, f64)>, Option<(usize, f64)>) {
        let (mut devices, rest): (Vec<_>, Vec<_>) =
            bars.into_iter().partition(|(s, v)| *v >= 0.0005 && !matches!(s.id.as_str(), UNTRACKED | OVER_REPORTED));
        devices.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut others = None;
        if devices.len() >= LISTED + 2 {
            others = Some((devices.len() - LISTED, devices[LISTED..].iter().map(|d| d.1).sum()));
            devices.truncate(LISTED);
        }
        devices.extend(rest);
        (devices, others)
    }

    /// Lines for what the solar panels are expected to produce, with the
    /// number of their group.
    fn expected(&self, energy: &Energy, groups: &[Vec<&Source>], half: f64) -> Vec<(usize, Vec<(f64, f64, f64)>)> {
        let (from, to) = (energy::midnight(energy.range.first), energy::midnight(energy.range.last + Duration::days(1)));
        let mut below = Values::new();
        let mut lines = vec![];
        for (index, group) in groups.iter().enumerate() {
            let mut ids: Vec<&String> = group.iter().flat_map(|s| &s.forecasts).collect();
            ids.sort();
            ids.dedup();
            let mut sums = Values::new();
            for (at, watt_hours) in ids.iter().filter_map(|id| energy.forecasts.get(*id)).flatten() {
                let Some(time) = Local.timestamp_opt(*at as i64, 0).single().filter(|t| *t >= from && *t < to) else { continue };
                let start = match energy.range.period() {
                    Period::Hour => time.timestamp() - i64::from(time.minute() * 60 + time.second()),
                    Period::Day => energy::midnight(time.date_naive()).timestamp(),
                    Period::Month => energy::midnight(energy::month_start(time.date_naive(), 0)).timestamp(),
                };
                *sums.entry(start).or_default() += watt_hours / 1000.0;
            }
            // Several forecasts are on top of each other.
            let line: Vec<(f64, f64, f64)> = sums
                .into_iter()
                .map(|(at, v)| {
                    let sum = below.entry(at).or_default();
                    *sum += v;
                    (at as f64 + half, *sum, v)
                })
                .collect();
            if !line.is_empty() {
                lines.push((index, line));
            }
        }
        lines
    }

    /// Name, colour and values of the bars of the usage, from the inside to
    /// the outside. What leaves the house is negative.
    fn usage(&self, energy: &Energy, combine: bool) -> Vec<(String, Rgb, Values)> {
        let store = self.context.store;
        let text = |key| format::text(store, key);
        let returned = grid_out(self.dark);
        let label = |ids: &[String]| ids.first().map(|id| energy.label(store, id)).unwrap_or_default();
        let sum = |ids: &[String]| values(&energy.joined(&ids.iter().map(String::as_str).collect::<Vec<_>>()));
        let of_steps = |value: &dyn Fn(usize) -> f64| -> Values { energy.steps.iter().enumerate().map(|(i, s)| (s.0 as i64, value(i))).collect() };

        // The sources of one direction, with their names.
        let direction = |kind: Kind, out: bool| -> Vec<(String, Values)> {
            let ids = |s: &Source| if out { s.to.clone() } else { s.from.clone() };
            let list: Vec<&Source> = energy.of(kind).filter(|s| kind == Kind::Battery || !ids(s).is_empty()).collect();
            let action = |both: bool, name: &str| match (kind, out) {
                (Kind::Battery, true) => named(text("energy.charged"), name),
                (Kind::Battery, false) => named(text("energy.discharged"), name),
                (_, true) if both => named(text("energy.exported"), name),
                (_, false) if both => named(text("energy.consumed"), name),
                _ => name.to_string(),
            };
            if combine && energy.of(kind).count() > 1 && !list.is_empty() {
                let both = energy.of(kind).any(|s| if out { !s.from.is_empty() } else { !s.to.is_empty() });
                let name = text(if kind == Kind::Battery { "energy.battery" } else { "energy.grid" });
                return vec![(action(both, name), sum(&list.iter().flat_map(|s| ids(s)).collect::<Vec<_>>()))];
            }
            list.into_iter()
                .map(|s| {
                    let name = s.name.as_ref().map_or_else(|| label(&ids(s)), |name| action(!s.from.is_empty() && !s.to.is_empty(), name));
                    // A battery that measures its ways shows only what reached the house.
                    let home = s.ways.as_ref().filter(|_| !out).map(|w| w[2].iter().cloned().collect::<Vec<_>>());
                    (name, sum(&home.unwrap_or_else(|| ids(s))))
                })
                .collect()
        };
        let negative = |values: Values| -> Values { values.into_iter().map(|(at, v)| (at, -v)).collect() };
        let several = |list: Vec<(String, Values)>, color: Rgb| -> Vec<(String, Rgb, Values)> {
            list.into_iter().enumerate().map(|(i, (name, values))| (name, shade(color, i, self.dark), values)).collect()
        };

        let mut bars = vec![];
        let out = |kind, color| several(direction(kind, true).into_iter().map(|(name, v)| (name, negative(v))).collect(), color);
        bars.extend(out(Kind::Battery, BATTERY_IN));
        bars.extend(out(Kind::Grid, returned));
        if energy.has(Kind::Solar) {
            bars.push((text("energy.solar").into(), SOLAR, of_steps(&|i| energy.steps[i].2.used_solar)));
        }
        let combined = |kind| combine && energy.of(kind).count() > 1;
        let measured = energy.of(Kind::Battery).any(|s| s.ways.is_some());
        if energy.has(Kind::Battery) {
            let mut list = direction(Kind::Battery, false);
            let flags: Vec<bool> = if measured && !combined(Kind::Battery) {
                energy.of(Kind::Battery).map(|s| s.ways.is_none()).collect()
            } else {
                vec![true; list.len()]
            };
            let mut estimated: Vec<Values> = list.iter().zip(&flags).filter(|l| *l.1).map(|l| l.0.1.clone()).collect();
            let known: Vec<&Values> = list.iter().zip(&flags).filter(|l| !*l.1).map(|l| &l.0.1).collect();
            let of = |list: &[Values], at: f64| list.iter().filter_map(|v| v.get(&(at as i64))).sum::<f64>();
            let used = of_steps(&|i| {
                let step = &energy.steps[i];
                step.2.used_battery - known.iter().filter_map(|v| v.get(&(step.0 as i64))).map(|v| v.max(0.0)).sum::<f64>()
            });
            let unused = of_steps(&|i| of(&estimated, energy.steps[i].0) - used.get(&(energy.steps[i].0 as i64)).copied().unwrap_or(0.0));
            let together = shorten(&mut estimated, &unused, &used);
            let mut estimated = estimated.into_iter();
            for (entry, _) in list.iter_mut().zip(&flags).filter(|l| *l.1) {
                entry.1 = estimated.next().unwrap_or_default();
            }
            bars.extend(several(list, BATTERY_OUT));
            bars.push((text("energy.battery").into(), BATTERY_OUT, together));
        }
        let mut list = direction(Kind::Grid, false);
        let mut together = Values::new();
        if energy.has(Kind::Battery) {
            let unused = of_steps(&|i| {
                let (_, meters, flows) = &energy.steps[i];
                if measured { meters.from_grid.unwrap_or(0.0) - flows.used_grid } else { flows.grid_to_battery }
            });
            let mut all: Vec<Values> = list.iter_mut().map(|l| std::mem::take(&mut l.1)).collect();
            together = shorten(&mut all, &unused, &of_steps(&|i| energy.steps[i].2.used_grid));
            for (entry, values) in list.iter_mut().zip(all) {
                entry.1 = values;
            }
        }
        bars.extend(several(list, GRID_IN));
        bars.push((text("energy.grid").into(), GRID_IN, together));
        if energy.total.home.is_some() {
            let name = energy.of(Kind::Home).find_map(|s| s.name.clone()).unwrap_or_else(|| store.home_name.clone());
            let rest = of_steps(&|i| {
                let flows = &energy.steps[i].2;
                (flows.used_total - flows.used_grid - flows.used_solar - flows.used_battery).max(0.0)
            });
            bars.push((name, PRIMARY, rest));
        }
        bars.retain(|b| !b.2.is_empty());
        bars
    }

    /// What stands at the right of a title.
    fn energy_chips(&self, graph: Graph, energy: &Energy) -> Vec<String> {
        if graph == Graph::Devices {
            return vec![];
        }
        let store = self.context.store;
        let number = |v: f64, digits| format::rounded(v, 0, digits, &store.locale);
        if graph == Graph::Usage {
            let used = Some(energy.flows.used_total).filter(|v| *v > 0.0);
            let used = used.map(|v| format!("{} kWh", number(v, 2)));
            return used.into_iter().chain(energy.net_cost().map(|c| money(store, c))).collect();
        }
        let total: f64 = graph.sources(energy).iter().map(|s| energy.sum(&s.from)).sum();
        if total == 0.0 {
            return vec![];
        }
        let precision = if graph == Graph::Gas { energy.gas_precision(store) } else { None };
        let shown = precision.map_or_else(|| number(total, 2), |p| format::rounded(total, p, p, &store.locale));
        vec![format::with_unit(shown, graph.unit(energy), &store.locale)]
    }

    fn energy_legend(&self, graph: Graph, card: &Value, chart: &Chart) -> Vec<Entry> {
        // One entry is for the bars of both periods.
        let listed = chart.series.iter().filter(|s| !s.earlier || !chart.series.iter().any(|o| !o.earlier && o.key() == s.key()));
        if graph == Graph::Devices {
            let entry = |s: &Series| Entry {
                id: s.key().into(),
                name: s.name.clone(),
                value: if s.points.is_empty() || s.earlier { String::new() } else { self.kwh(s.points.iter().filter_map(|p| p.1).sum()) },
                color: rgb(s.color).with_alpha(0.5),
                entity: self.context.store.get(&s.id).map(|e| e.id.clone()),
            };
            return listed.map(entry).collect();
        }
        if graph != Graph::Usage || !flag(&card["show_legend"], true) {
            return vec![];
        }
        let entry = |s: &Series| Entry { id: s.name.clone(), name: s.name.clone(), value: String::new(), color: rgb(s.color).with_alpha(0.5), entity: None };
        listed.map(entry).collect()
    }

    /// The values at the time that is nearest, and below them those of the
    /// period to compare with.
    fn energy_tip(&self, graph: Graph, (energy, earlier): (&Energy, Option<&Energy>), chart: &Chart, plot: &Plot, at: (f32, f32)) -> Option<Tip> {
        let time = chart.nearest(plot.time(at)?)?;
        let mut lines = self.tip_part(graph, energy, chart, time, time, earlier);
        if let Some(earlier) = earlier {
            let day = local(time).date_naive();
            let mut days = earlier.range.first.iter_days().take_while(|d| *d <= earlier.range.last);
            if let Some(then) = days.find(|d| energy.range.beside(earlier.range, *d) == day) {
                let then = energy::midnight(then).timestamp() as f64 + time - energy::midnight(day).timestamp() as f64;
                let more = self.tip_part(graph, earlier, chart, time, then, Some(energy));
                if !lines.is_empty() && !more.is_empty() {
                    lines.push(Line::plain(String::new()));
                }
                lines.extend(more);
            }
        }
        if lines.is_empty() {
            return None;
        }
        let mut marks = Canvas::default();
        chart_touch::pointer(&mut marks, plot.x(time), plot.top, plot.bottom);
        Some(Tip { place: Place::Free, marks, lines })
    }

    /// What a touch shows for one of the periods. The bars are at `time` in the
    /// chart, and `then` is when it was.
    fn tip_part(&self, graph: Graph, energy: &Energy, chart: &Chart, time: f64, then: f64, other: Option<&Energy>) -> Vec<Line> {
        let store = self.context.store;
        let earlier = other.is_some_and(|o| o.range.first > energy.range.first);
        let shown = |value: f64| {
            let text = format::rounded(value, 0, if value < 0.1 { 3 } else { 2 }, &store.locale);
            (text != "0").then(|| format::with_unit(text, &chart.unit, &store.locale))
        };
        let mut sorted: Vec<_> = chart.series.iter().filter(|s| s.earlier == earlier).filter_map(|s| Some((s, s.at(time)?))).collect();
        if graph == Graph::Usage {
            // As the bars are on the screen, from the top to the bottom.
            let (mut above, below): (Vec<_>, Vec<_>) = sorted.into_iter().partition(|b| b.1 >= 0.0);
            above.reverse();
            above.extend(below);
            sorted = above;
        }
        let mut others = None;
        if graph == Graph::Devices {
            (sorted, others) = self.largest(sorted);
        }
        let day = local(then);
        let years = other.is_some_and(|o| o.range.first.year() != energy.range.first.year());
        let title = match energy.range.period() {
            Period::Month => format::month(store, day.date_naive(), true),
            Period::Day if years => format::medium_date(store, day.date_naive()),
            Period::Day => day_title(store, &day),
            Period::Hour => {
                let start = format::time(store, &local(then - HOUR / 2.0));
                let hour = if sorted.is_empty() { start } else { format!("{start} – {}", format::time(store, &local(then + HOUR / 2.0))) };
                match other {
                    None => hour,
                    Some(_) if years => format!("{}: {hour}", format::medium_date(store, day.date_naive())),
                    Some(_) => format!("{}: {hour}", format::short_date(store, &day)),
                }
            }
        };
        let row = |color, name: &str, value| shown(value).map(|text| Line::dot(color, format!("{name}: {text}")));
        let mut lines = vec![Line::title(title)];
        let named = |s: &Series| energy.rooms.get(&s.id).map_or_else(|| s.name.clone(), |room| format!("{} · {room}", s.name));
        lines.extend(sorted.iter().filter_map(|(s, value)| row(rgb(s.color).with_alpha(s.fill), &named(s), *value)));
        if let Some((count, value)) = others {
            let name = format::counted(store, "energy.other_devices", count);
            // It stands before what was not measured.
            let at = 1 + LISTED.min(lines.len() - 1);
            row(Color::default(), &name, value).into_iter().for_each(|line| lines.insert(at, line));
        }
        for line in chart.lines.iter().filter(|_| !earlier) {
            let value = line.points.iter().find(|p| p.0 == time).map(|p| p.2);
            lines.extend(value.and_then(|v| row(self.palette.text, &line.name, v)));
        }
        if lines.len() == 1 {
            return vec![];
        }
        let used: Vec<f64> = sorted.iter().map(|b| b.1).chain(others.map(|o| o.1)).filter(|v| *v > 0.0 && shown(*v).is_some()).collect();
        if used.len() > 1 {
            let total = format::rounded(used.iter().sum(), 0, 2, &store.locale);
            let text = format::text(store, if graph == Graph::Solar { "energy.total_produced" } else { "energy.total_used" });
            let text = text.replace("{num}", &format::with_unit(total, &chart.unit, &store.locale));
            lines.push(Line { bold: true, ..Line::plain(text) });
        }
        lines
    }

    /// Says that a graph has nothing to show.
    pub(crate) fn no_energy(&self, canvas: &mut Canvas, range: Range, area: Rect) {
        let today = range.first == self.clock().date_naive();
        let text = format::text(self.context.store, if today { "energy.no_data" } else { "energy.no_data_period" });
        // The text leaves room for the labels of the axis.
        let inner = area.w - BORDER - 34.0;
        let lines = wrap(text, 14.0, inner * 0.6);
        let left = 33.0 + (inner - lines.iter().map(|l| text_width(l, 14.0, false)).fold(0.0, f32::max)) / 2.0;
        let first = (area.h - 22.4 * lines.len() as f32) / 2.0 + 11.2;
        for (index, line) in lines.iter().enumerate() {
            canvas.text(line, left, first + 22.4 * index as f32, 14.0, self.palette.text, false, Align::Left);
        }
    }

    /// The title of a card, with small values at the right. Those that do not
    /// fit are in a row of their own. Returns the room above the chart.
    pub(crate) fn energy_title(&self, canvas: &mut Canvas, card: &Value, chips: &[String], width: f32) -> f32 {
        let palette = self.palette;
        let Some(title) = card["title"].as_str() else { return PADDING };
        let wide = |chip: &String| text_width(chip, 14.0, true) + 16.0;
        let room = (width - 2.0 * PADDING - text_width(title, 24.0, false)).max(0.0);
        let mut rows: Vec<(f32, Vec<&String>)> = vec![];
        for chip in chips {
            match rows.last_mut() {
                Some((used, row)) if *used + CHIP_GAP + wide(chip) <= room => {
                    *used += CHIP_GAP + wide(chip);
                    row.push(chip);
                }
                _ => rows.push((wide(chip), vec![chip])),
            }
        }
        let all = rows.len() as f32 * (CHIP + CHIP_GAP) - CHIP_GAP;
        let high = all.max(TITLE - 20.0);
        let middle = 21.0 + high / 2.0;
        let mut left = width;
        for (index, (used, row)) in rows.iter().enumerate() {
            let y = middle - all / 2.0 + index as f32 * (CHIP + CHIP_GAP);
            let mut x = width - PADDING - used;
            left = left.min(x);
            for chip in row {
                canvas.stroke(block(x + 0.5, y + 0.5, wide(chip) - 1.0, CHIP - 1.0, 7.5, 7.5), palette.divider, 1.0);
                canvas.text(chip, x + 8.0, y + CHIP / 2.0, 14.0, palette.text, true, Align::Left);
                x += wide(chip) + CHIP_GAP;
            }
        }
        let room = left.min(width - PADDING) - PADDING;
        canvas.text(&fit(title, 24.0, false, room), PADDING, middle, 24.0, palette.text, false, Align::Left);
        21.0 + high
    }
}

impl Card for Graph {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let inner = width - 2.0 * PADDING;
        let mut top = if card["title"].is_string() { TITLE + 1.0 } else { PADDING };
        let energy = ui.energy_now(card);
        let earlier = energy.and_then(|energy| ui.compared(card, energy));
        let legend = energy.map_or(0.0, |energy| {
            top = ui.energy_title(&mut Canvas::default(), card, &ui.energy_chips(*self, energy), width);
            let chart = ui.compared_chart(*self, card, energy, earlier);
            let entries = ui.energy_legend(*self, card, &chart);
            ui.legend(card, &chart_touch::key(card, 0), entries, inner).height()
        });
        top + (inner / 2.0).clamp(200.0, 350.0) + legend + PADDING
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        // This card stays as high as its content, also in a fixed number of rows.
        let high = if *self == Self::Devices { self.height(ui, card, area.w).min(area.h) } else { area.h };
        let area = Rect { h: high, ..area };
        let earlier = ui.compared(card, energy);
        let mut chart = ui.compared_chart(*self, card, energy, earlier);
        let empty = chart.series.iter().all(|s| s.points.is_empty());
        if let Some(span) = chart.span.as_mut().filter(|_| empty) {
            span.band = 0.0;
        }
        let key = chart_touch::key(card, 0);
        let entries = ui.energy_legend(*self, card, &chart);
        chart.hide(|s| ui.is_hidden(&key, s.key()));
        chart.zoom(ui.zoom(&key), ui.now, true);
        let width = area.w - 2.0 * PADDING;
        let mut canvas = Canvas::default();
        let top = ui.energy_title(&mut canvas, card, &ui.energy_chips(*self, energy), area.w);
        let place = Rect { x: PADDING, y: top, w: width, h: (width / 2.0).clamp(200.0, 350.0) };
        let period = if energy.range.period() == Period::Month { "month" } else { "day" };
        let plot = ui.statistics_plot(&mut canvas, &json!({"chart_type": "bar-stack", "period": period}), &chart, place);
        // The other graphs of the original stay empty without a word.
        if empty && *self == Graph::Usage {
            ui.no_energy(&mut canvas, energy.range, area);
        }
        let tip = ui.probed(&key).and_then(|at| ui.energy_tip(*self, (energy, earlier), &chart, &plot, at));
        ui.canvas(area, canvas, true, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
        ui.time_probe(&key, Rect { x: area.x + place.x, y: area.y + place.y, ..place }, tip);
        let legend = ui.legend(card, &key, entries, width);
        ui.draw_legend(&legend, area.x + PADDING, area.y + place.y + place.h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::Builder;
    use crate::energy_cards::tests::{store, texts, view};

    #[test]
    fn the_house_gets_what_is_left() {
        let map = |list: &[(i64, f64)]| list.iter().copied().collect::<Values>();
        let mut one = [map(&[(1, 5.0), (2, 4.0)])];
        assert!(shorten(&mut one, &map(&[(1, 2.0), (2, 0.0)]), &map(&[(1, 3.0)])).is_empty());
        assert_eq!(one[0], map(&[(1, 3.0), (2, 4.0)]));
        // Nobody knows which of two sources it was.
        let mut two = [map(&[(1, 5.0)]), map(&[(1, 1.0)])];
        assert_eq!(shorten(&mut two, &map(&[(1, 2.0)]), &map(&[(1, 4.0)])), map(&[(1, 4.0)]));
        assert!(two.iter().all(Values::is_empty));
    }

    #[test]
    fn bars_add_up_to_what_is_used() {
        let (store, now) = store();
        let energy = crate::energy::tests::sample();
        let ui = Builder::new(&store, 400.0, true, now);
        let sum = |positive: bool| -> f64 {
            ui.usage(&energy, false).iter().flat_map(|s| s.2.values().copied()).filter(|v| (*v > 0.0) == positive).sum()
        };
        assert!((sum(true) - energy.flows.used_total).abs() < 1e-6, "{} {}", sum(true), energy.flows.used_total);
        // Into the battery and into the grid.
        assert!((sum(false) + 2.5).abs() < 1e-6);
    }

    #[test]
    fn an_earlier_period_stands_beside_this_one() {
        let (store, now) = store();
        let (earlier, energy) = (crate::energy::tests::sample(), crate::energy::tests::sample_of("2026-12-24"));
        let ui = Builder::new(&store, 400.0, true, now);
        let chart = ui.compared_chart(Graph::Solar, &json!({}), &energy, Some(&earlier));
        let (then, today): (Vec<_>, Vec<_>) = chart.series.iter().partition(|s| s.earlier);
        assert_eq!((then.len(), today.len()), (2, 2));
        // A day later, they are at the same time.
        assert_eq!(then[0].points, today[0].points);
        let time = energy::midnight(energy.range.first).timestamp() as f64 + 11.5 * HOUR;
        assert_eq!(then[0].points[0], (time, Some(1.0)));
        // Both are one entry of the legend.
        let usage = ui.compared_chart(Graph::Usage, &json!({}), &energy, Some(&earlier));
        assert_eq!(ui.energy_legend(Graph::Usage, &json!({}), &usage).len() * 2, usage.series.len());
        let title = |of: &Energy, then: f64, other: &Energy| {
            let lines = ui.tip_part(Graph::Solar, of, &chart, time, then, Some(other));
            assert_eq!(lines.len(), 4);
            lines[0].text.clone()
        };
        assert!(title(&earlier, time - DAY, &energy).starts_with("Dec 23: 11:00"));
        assert!(title(&energy, time, &earlier).starts_with("Dec 24: 11:00"));
    }

    #[test]
    fn values_go_below_each_other_if_there_is_no_room() {
        let (store, now) = store();
        let ui = Builder::new(&store, 400.0, true, now);
        let chips = ["8,390.28 kWh".to_string(), "€673.67".to_string()];
        let high = |width: f32| ui.energy_title(&mut Canvas::default(), &json!({"title": "Usage"}), &chips, width);
        assert!(high(200.0) > high(400.0));
        assert_eq!(high(400.0), TITLE + 1.0);
    }

    #[test]
    fn a_touch_shows_the_energy_of_an_hour() {
        let (store, now) = store();
        let energy = crate::energy::tests::sample();
        let ui = Builder::new(&store, 400.0, true, now);
        let place = Rect { x: 0.0, y: 0.0, w: 400.0, h: 200.0 };
        let tip = |graph: Graph, bar: usize| {
            let chart = ui.energy_chart(graph, &json!({}), &energy);
            let plot = ui.statistics_plot(&mut Canvas::default(), &json!({"chart_type": "bar-stack", "period": "day"}), &chart, place);
            let times: Vec<f64> = chart.series.iter().flat_map(|s| s.points.iter().map(|p| p.0)).collect();
            let at = (plot.x(times[bar]), 100.0);
            ui.energy_tip(graph, (&energy, None), &chart, &plot, at).map(|t| t.lines.into_iter().map(|l| l.text).collect::<Vec<_>>())
        };
        let gas = tip(Graph::Gas, 0).unwrap();
        assert!(gas[0].contains(" – ") && gas[1].ends_with("m³"), "{gas:?}");
        assert_eq!(gas.len(), 2);
        // Only what was used is added up.
        let count = ui.energy_chart(Graph::Usage, &json!({}), &energy).series[0].points.len();
        let all: Vec<_> = (0..count).filter_map(|bar| tip(Graph::Usage, bar)).collect();
        for lines in &all {
            let used = lines[1..].iter().filter(|l| l.contains(": ") && !l.contains(": -")).count();
            assert_eq!(lines.last().unwrap().starts_with("Total "), used > 1, "{lines:?}");
        }
        assert!(!all.is_empty());
    }

    #[test]
    fn devices_and_what_they_have_not_measured_add_up() {
        let (store, now) = store();
        let energy = crate::energy::tests::sample();
        let ui = Builder::new(&store, 400.0, true, now);
        let series = ui.single_devices(&json!({}), &energy, 0.0, None);
        let names: Vec<_> = series.iter().map(|s| s.name.as_str()).collect();
        // The heater is a part of the heat pump and not counted twice.
        assert_eq!(names, ["Heat pump (untracked)", "Heater", "Untracked consumption"]);
        let sum = |s: &Series| s.points.iter().filter_map(|p| p.1).sum::<f64>();
        assert_eq!([sum(&series[0]), sum(&series[1])], [2.0, 0.5]);
        assert!((series.iter().map(sum).sum::<f64>() - energy.flows.used_total).abs() < 1e-6);
        // What is left out belongs to the rest, and the colour stays that of the device.
        let one = ui.single_devices(&json!({"max_devices": 1}), &energy, 0.0, None);
        assert_eq!((one.len(), one[0].color, series[1].color), (2, COLORS[0], COLORS[1]));
        assert!((one.iter().map(sum).sum::<f64>() - energy.flows.used_total).abs() < 1e-6);
    }

    #[test]
    fn devices_that_measure_too_much_are_below_zero() {
        let (store, now) = store();
        let mut energy = crate::energy::tests::sample();
        energy.steps[1].2.used_total = 1.0;
        let ui = Builder::new(&store, 400.0, true, now);
        let series = ui.single_devices(&json!({}), &energy, 0.0, None);
        let last = series.last().unwrap();
        assert_eq!((last.name.as_str(), last.points[0].1), ("Over-reported consumption", Some(-0.5)));
    }

    #[test]
    fn a_touch_lists_the_largest_devices() {
        let (store, now) = store();
        let ui = Builder::new(&store, 400.0, true, now);
        let named = |id: &str| Series { id: id.into(), name: id.into(), ..Default::default() };
        let all: Vec<Series> = (0..12).map(|i| named(&format!("d{i}"))).chain([named(UNTRACKED)]).collect();
        let bars = |from: usize| all[from..].iter().zip(from..).map(|(s, i)| (s, 1.0 + i as f64)).collect::<Vec<_>>();
        let (shown, others) = ui.largest(bars(0));
        assert_eq!((shown.len(), shown[0].0.id.as_str(), shown[10].0.id.as_str(), others), (11, "d11", UNTRACKED, Some((2, 3.0))));
        // One device alone would not save a line.
        assert_eq!(ui.largest(bars(1)).1, None);
    }

    #[test]
    fn all_graphs_are_shown() {
        let (store, now) = store();
        for (kind, unit) in [("usage", "kWh"), ("devices-detail", "kWh"), ("solar", "kWh"), ("gas", "m³"), ("water", "L")] {
            let shown = view(&store, now, json!({"type": format!("energy-{kind}-graph"), "title": "Graph"}));
            assert!(texts(&shown).contains(&unit.into()), "{kind}");
        }
    }
}
