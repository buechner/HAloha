//! The graph with the power of the solar panels, the grid and the batteries.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Canvas, rgb};
use crate::card::Card;
use crate::cards::{Builder, flag};
use crate::chart_touch::{self, Line, Place, Tip, quiet};
use crate::color::Rgb;
use crate::distribution_card::factor;
use crate::energy::{self, Energy, Kind, Known};
use crate::energy_cards::{BATTERY_OUT, GRID_IN, SOLAR, shade};
use crate::energy_graph::{day_title, named};
use crate::format;
use crate::grid::Rect;
use crate::history::local;
use crate::legend::Entry;
use crate::statistics::{Chart, Dashed, Layers, Plot, Series, Span, TITLE, layered};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const PADDING: f32 = 17.0;
/// What the house uses, as an entry of the legend.
const USAGE: &str = "usage";
const UNITS: [&str; 5] = ["W", "kW", "MW", "GW", "TW"];
/// Times are in whole milliseconds, so that they can differ by one.
const SOON: f64 = 0.001;
/// Size of the points at a touch.
const POINT: f32 = 6.0;

pub(crate) struct PowerSources;

/// Sources that are shown as one.
struct Group {
    id: String,
    kind: Kind,
    rates: Vec<String>,
    name: String,
    /// Names of what comes from the source, and of what goes into it.
    from: String,
    to: String,
    color: Rgb,
}

fn number(kind: Kind) -> usize {
    match kind {
        Kind::Solar => 0,
        Kind::Battery => 1,
        _ => 2,
    }
}

impl<'a> Builder<'a> {
    fn power_now(&mut self, card: &Value) -> Option<&'a Energy> {
        match self.power(card) {
            Ok(Known::There(energy)) => Some(energy),
            _ => None,
        }
    }

    /// The current power of a sensor in W.
    pub(crate) fn watts(&self, id: &str) -> Option<f64> {
        let entity = self.context.store.get(id)?;
        let value = entity.state.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
        Some(value * factor(entity.attr_str("unit_of_measurement")))
    }

    pub(crate) fn short_power(&self, watts: f64) -> String {
        let (mut value, mut unit) = (watts, 0);
        while value.abs() >= 1000.0 && unit + 1 < UNITS.len() {
            (value, unit) = (value / 1000.0, unit + 1);
        }
        let locale = &self.context.store.locale;
        format::with_unit(format::rounded(value, 0, if unit == 0 { 0 } else { 3 }, locale), UNITS[unit], locale)
    }

    /// The sources from the bottom to the top.
    fn power_groups(&self, card: &Value, energy: &Energy) -> Vec<Group> {
        let store = self.context.store;
        let selected = energy::key(card).ok().and_then(|key| store.selections.get(key)?.combine);
        let combine = flag(&card["combine_sources"], !energy.can_combine() || selected.unwrap_or(true));
        let mut groups: Vec<Group> = vec![];
        for (kind, color, name) in [(Kind::Solar, SOLAR, "energy.solar"), (Kind::Battery, BATTERY_OUT, "energy.battery"), (Kind::Grid, GRID_IN, "energy.grid")] {
            let rates: Vec<_> = energy.of(kind).enumerate().filter_map(|(i, s)| Some((i, s, s.rate.clone()?))).collect();
            if rates.is_empty() {
                continue;
            }
            if combine || rates.len() == 1 {
                let name = format::text(store, name).to_string();
                let rates = rates.into_iter().map(|r| r.2).collect();
                groups.push(Group { id: format!("{kind:?}"), kind, rates, from: name.clone(), to: name.clone(), name, color });
                continue;
            }
            for (index, source, rate) in rates {
                let name = source.name.clone().unwrap_or_else(|| energy.label(store, &rate));
                let ways = match (&source.name, kind) {
                    (Some(_), Kind::Battery) => Some(("energy.discharged", "energy.charged")),
                    (Some(_), Kind::Grid) if !source.from.is_empty() && !source.to.is_empty() => Some(("energy.imported", "energy.exported")),
                    _ => None,
                };
                let title = |key: Option<&'static str>| key.map_or_else(|| name.clone(), |key| named(format::text(store, key), &name));
                let (from, to) = (title(ways.map(|w| w.0)), title(ways.map(|w| w.1)));
                groups.push(Group { id: format!("{kind:?}-{rate}"), kind, rates: vec![rate], from, to, name, color: shade(color, index, self.dark) });
            }
        }
        groups
    }

    /// The sensor for the whole house, if there is one.
    pub(crate) fn home_rate(energy: &Energy) -> Option<&str> {
        energy.of(Kind::Home).last()?.rate.as_deref()
    }

    fn power_chart(&self, energy: &Energy, groups: &[Group]) -> Chart {
        let (start, end) = energy.range.instants();
        let seconds = |t: chrono::DateTime<crate::zones::Local>| t.timestamp_millis() as f64 / 1000.0;
        let span = Span { start: seconds(start), end: seconds(end), band: 0.0, parts: 6.0 };
        // Today ends with what the sensors show now.
        let today = energy.range == energy::Range::day(self.clock().date_naive());
        let rows = |id: &str| {
            let live = today.then(|| self.watts(id)).flatten().map(|w| (self.now, self.now, w / 1000.0));
            energy.means(id).iter().copied().chain(live)
        };
        let mut times: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
        for (index, group) in groups.iter().enumerate() {
            for (from, to, mean) in group.rates.iter().flat_map(|id| rows(id)) {
                let at = ((from + to) * 500.0) as i64;
                times.entry(at).or_insert_with(|| vec![0.0; groups.len()])[index] += mean;
            }
        }
        let home: Vec<_> = Self::home_rate(energy).into_iter().flat_map(rows).collect();
        if times.is_empty() {
            times = home.iter().map(|h| (((h.0 + h.1) * 500.0) as i64, vec![])).collect();
        }
        let mut next = 0;
        let mut usage = Vec::with_capacity(times.len());
        for (at, values) in &times {
            let at = *at as f64 / 1000.0;
            while home.get(next + 1).is_some_and(|h| h.0 <= at + SOON) {
                next += 1;
            }
            let measured = home.get(next).filter(|h| h.0 <= at + SOON && at <= h.1 + SOON).map(|h| h.2);
            let used = measured.unwrap_or_else(|| values.iter().sum()).max(0.0);
            usage.push((at, used, used));
        }

        let series = |index: usize, below: bool| {
            let group: &Group = &groups[index];
            let part = |v: f64| if below { v.min(0.0) } else { v.max(0.0) };
            Series {
                id: group.id.clone(),
                name: if below { &group.to } else { &group.from }.clone(),
                color: group.color,
                opacity: 1.0,
                fill: 1.0,
                points: times.iter().map(|(at, v)| (*at as f64 / 1000.0, Some(part(v[index])))).collect(),
                ..Default::default()
            }
        };
        let mut all: Vec<Series> = (0..groups.len()).map(|i| series(i, false)).collect();
        // The first ones are in front, and what is below zero is in front of that.
        let mut order: Vec<(usize, usize)> = groups.iter().enumerate().map(|(i, g)| (2 - number(g.kind), i)).collect();
        for (index, group) in groups.iter().enumerate().filter(|g| g.1.kind != Kind::Solar) {
            order.push((4 - number(group.kind), all.len()));
            all.push(series(index, true));
        }
        order.sort();
        Chart {
            unit: "kW".into(),
            span: Some(span),
            slim: true,
            series: all,
            lines: vec![Dashed { name: format::text(self.context.store, "energy.power_used").into(), points: usage }],
            layers: Some(Layers { order: order.into_iter().map(|o| o.1).collect(), below: groups.len() }),
            ..Default::default()
        }
    }

    /// The entries with the current power.
    fn power_legend(&self, card: &Value, energy: &Energy, groups: &[Group]) -> Vec<Entry> {
        if !flag(&card["show_legend"], true) {
            return vec![];
        }
        let sum = |ids: &[String]| ids.iter().filter_map(|id| self.watts(id)).fold(None, |all: Option<f64>, w| Some(all.unwrap_or(0.0) + w));
        let shown = |watts: Option<f64>| watts.map(|w| self.short_power(w)).unwrap_or_default();
        let mut groups: Vec<&Group> = groups.iter().collect();
        groups.sort_by_key(|g| [0, 2, 1][number(g.kind)]);
        let powers: Vec<_> = groups.iter().map(|g| sum(&g.rates)).collect();
        let total = powers.iter().flatten().copied().reduce(|a, b| a + b);
        let used = Self::home_rate(energy).and_then(|id| self.watts(id)).or(total).map(|w| w.max(0.0));
        let mut entries: Vec<Entry> = groups
            .iter()
            .zip(powers)
            .map(|(g, power)| Entry { id: g.id.clone(), name: g.name.clone(), value: shown(power), color: rgb(g.color).with_alpha(0.75), entity: None })
            .collect();
        let name = format::text(self.context.store, "energy.power_used").into();
        entries.push(Entry { id: USAGE.into(), name, value: shown(used), color: self.palette.text, entity: None });
        entries
    }

    fn power_tip(&self, energy: &Energy, chart: &Chart, plot: &Plot, at: (f32, f32)) -> Option<Tip> {
        let store = self.context.store;
        let time = chart.nearest(plot.time(at)?)?;
        let day = local(time);
        let title = if energy.range.fine_period() == "day" { day_title(store, &day) } else { format::time(store, &day) };
        let mut lines = vec![Line::title(title)];
        let mut marks = Canvas::default();
        chart_touch::pointer(&mut marks, plot.x(time), plot.top, plot.bottom);
        let mut show = |name: &str, color, value: f64, height: f64| {
            chart_touch::point(&mut marks, plot.x(time), plot.y(height), POINT, color);
            let text = format::rounded(value, 0, if value < 0.1 { 3 } else { 2 }, &store.locale);
            if text != "0" && text != "-0" {
                lines.push(Line::dot(color, format!("{name}: {}", format::with_unit(text, &chart.unit, &store.locale))));
            }
        };
        let ends = layered(&chart.series, chart.layers.as_ref()?.below);
        for (series, ends) in chart.series.iter().zip(&ends) {
            let Some((from, to)) = ends.iter().find(|e| e.0 == time).and_then(|e| e.1) else { continue };
            show(&series.name, rgb(series.color), series.at(time).unwrap_or(to - from), to);
        }
        for line in &chart.lines {
            if let Some(point) = line.points.iter().find(|p| p.0 == time) {
                show(&line.name, self.palette.text, point.2, point.1);
            }
        }
        (lines.len() > 1).then_some(Tip { place: Place::Free, marks, lines })
    }
}

impl Card for PowerSources {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let inner = width - 2.0 * PADDING;
        let top = if card["title"].is_string() { TITLE + 1.0 } else { PADDING };
        let legend = ui.power_now(card).map_or(0.0, |energy| {
            let entries = ui.power_legend(card, energy, &ui.power_groups(card, energy));
            ui.legend(card, &chart_touch::key(card, 0), entries, inner).height()
        });
        top + (inner / 2.0).clamp(200.0, 350.0) + legend + PADDING
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let known = ui.power(card);
        let Some(energy) = ui.known_or_notice(known, area) else { return };
        let key = chart_touch::key(card, 0);
        let groups = ui.power_groups(card, energy);
        let mut chart = ui.power_chart(energy, &groups);
        let empty = chart.lines.iter().all(|l| l.points.is_empty());
        if empty {
            chart.lines.clear();
        }
        chart.hide(|s| ui.is_hidden(&key, s.key()));
        if ui.is_hidden(&key, USAGE) {
            chart.lines.clear();
        }
        chart.zoom(ui.zoom(&key), ui.now, false);
        let width = area.w - 2.0 * PADDING;
        let mut canvas = Canvas::default();
        let top = ui.energy_title(&mut canvas, card, &[], area.w);
        let place = Rect { x: PADDING, y: top, w: width, h: (width / 2.0).clamp(200.0, 350.0) };
        let plot = ui.statistics_plot(&mut canvas, &json!({"chart_type": "line", "period": "day"}), &chart, place);
        if empty {
            ui.no_energy(&mut canvas, energy.range, area);
        }
        let tip = ui.probed(&key).and_then(|at| ui.power_tip(energy, &chart, &plot, at));
        ui.canvas(area, canvas, true, 0.0, quiet());
        ui.time_probe(&key, Rect { x: area.x + place.x, y: area.y + place.y, ..place }, tip);
        let legend = ui.legend(card, &key, ui.power_legend(card, energy, &groups), width);
        ui.draw_legend(&legend, area.x + PADDING, area.y + place.y + place.h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy::{Range, midnight};
    use crate::energy_cards::tests::{store as energy_store, texts, view};
    use crate::store::Store;

    /// A house at three in the afternoon, with values for two hours of the day.
    fn store(home: bool) -> (Store, f64) {
        let (mut store, now) = energy_store();
        let range = Range::parse("2026-12-23", "2026-12-23").unwrap();
        let start = midnight(range.first).timestamp_millis();
        let rows = |values: [f64; 2]| -> Value {
            values.iter().enumerate().map(|(i, v)| json!({"start": start + i as i64 * 3_600_000, "end": start + (i as i64 + 1) * 3_600_000, "mean": v})).collect()
        };
        let mut sources = json!([
            {"type": "grid", "stat_energy_from": "t:in", "stat_energy_to": "t:out", "stat_rate": "sensor.grid"},
            {"type": "solar", "stat_energy_from": "t:sun", "stat_rate": "sensor.sun"},
            {"type": "solar", "stat_energy_from": "t:sun2", "stat_rate": "t:garage", "name": "Garage"},
            {"type": "battery", "stat_energy_from": "t:bo", "stat_energy_to": "t:bi", "stat_rate": "t:battery", "name": "Cellar"},
        ]);
        if home {
            sources.as_array_mut().unwrap().push(json!({"type": "home", "stat_rate": "sensor.home"}));
        }
        let event = json!({"preferences": {"energy_sources": sources}, "power": {
            "sensor.grid": rows([1.0, -2.0]), "sensor.sun": rows([0.5, 3.0]), "t:garage": rows([0.0, 1.0]), "t:battery": rows([0.25, -0.5]), "sensor.home": rows([1.5, 1.25]),
        }});
        store.apply_feed(range.power_feed(), &event, now);
        store.apply_states(&json!({"a": {
            "sensor.home": {"s": "2", "a": {"unit_of_measurement": "kW"}}, "sensor.grid": {"s": "-250", "a": {"unit_of_measurement": "W"}}, "sensor.sun": {"s": "1.5", "a": {"unit_of_measurement": "kW", "friendly_name": "Roof"}},
        }}));
        (store, now)
    }

    fn lines(store: &Store, now: f64, card: &Value) -> Chart {
        let ui = Builder::new(store, 400.0, true, now);
        let Some(Ok(energy)) = store.energy.get(&Range::parse("2026-12-23", "2026-12-23").unwrap().power_feed()) else { panic!("no power") };
        ui.power_chart(energy, &ui.power_groups(card, energy))
    }

    fn numbers(series: &Series) -> Vec<f64> {
        series.points.iter().filter_map(|p| p.1).collect()
    }

    #[test]
    fn sources_are_above_and_below_zero() {
        let (store, now) = store(false);
        let chart = lines(&store, now, &json!({}));
        let names: Vec<_> = chart.series.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Solar", "Battery", "Grid", "Battery", "Grid"]);
        // The last value is that of the sensors now.
        assert_eq!((numbers(&chart.series[0]), numbers(&chart.series[4])), (vec![0.5, 4.0, 1.5], vec![0.0, -2.0, -0.25]));
        assert_eq!(chart.lines[0].points.iter().map(|p| p.2).collect::<Vec<_>>(), [1.75, 1.5, 1.25]);
        // The grid is behind the battery and the panels.
        let layers = chart.layers.as_ref().unwrap();
        assert_eq!((layers.order.as_slice(), layers.below), ([2, 1, 0, 4, 3].as_slice(), 3));
        let ends = layered(&chart.series, 3);
        assert_eq!((ends[2][0].1, ends[4][1].1), (Some((0.75, 1.75)), Some((-0.5, -2.5))));
    }

    #[test]
    fn a_meter_of_the_house_is_the_usage() {
        let (store, now) = store(true);
        let now = now + 0.000_9;
        let used: Vec<f64> = lines(&store, now, &json!({})).lines[0].points.iter().map(|p| p.2).collect();
        assert_eq!(used, [1.5, 1.25, 2.0]);
    }

    #[test]
    fn sources_can_be_separate() {
        let (store, now) = store(false);
        let chart = lines(&store, now, &json!({"combine_sources": false}));
        let names: Vec<_> = chart.series.iter().map(|s| s.name.as_str()).collect();
        // Only one battery needs no name of its own.
        assert_eq!(names, ["Roof", "Garage", "Battery", "Grid", "Battery", "Grid"]);
        assert_ne!(chart.series[0].color, chart.series[1].color);
    }

    #[test]
    fn the_legend_shows_the_power_now() {
        let (store, now) = store(false);
        let shown = texts(&view(&store, now, json!({"type": "power-sources-graph"})));
        for text in ["Solar", "1.5 kW", "-250 W", "Consumption", "1.25 kW"] {
            assert!(shown.iter().any(|s| s == text), "{text} in {shown:?}");
        }
        assert!(!texts(&view(&store, now, json!({"type": "power-sources-graph", "show_legend": false}))).iter().any(|s| s == "Solar"));
    }
}
