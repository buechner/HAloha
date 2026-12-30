//! The energy distribution card: circles with dots that move between them.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, arc, bar, fit, rgb, text_width};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, TITLE, flag, none};
use crate::color::Rgb;
use crate::energy::{Energy, Kind, Source, short, short_unit};
use crate::energy_cards::{BATTERY_IN, BATTERY_OUT, GAS, GRID_IN, NON_FOSSIL, SOLAR, WATER, grid_out};
use crate::energy_date::PRIMARY;
use crate::format;
use crate::grid::Rect;
use crate::{Flow, Kind as ItemKind};
use serde_json::{Value, json};
use slint::Color;
use std::fmt::Write;

const PADDING: f32 = 17.0;
/// Below a title, the circles start closer.
const BELOW_TITLE: f32 = TITLE - 8.0 + 1.0;
const CIRCLE: f32 = 80.0;
const LABEL: f32 = 20.0;
const FONT: f32 = 12.0;
/// Heights of the rows with circles.
const TOP: f32 = 130.0;
const MIDDLE: f32 = 100.0;
const BOTTOM: f32 = 110.0;
const FOOTER: f32 = 49.0;
/// Milliseconds between two steps of the dots.
const BEAT: u64 = 100;
/// Length of the curve between two circles, and of the lines before and
/// after it.
const CURVE: f32 = 52.5;
const LEAD: f32 = 15.0;
const TAIL: f32 = 20.0;

pub(crate) struct Distribution;

/// What there is to show.
struct Parts {
    solar: bool,
    gas: bool,
    water: bool,
    battery: bool,
    grid: bool,
    low_carbon: Option<f64>,
}

impl Parts {
    fn of(energy: &Energy) -> Self {
        Self {
            solar: energy.has(Kind::Solar),
            gas: energy.has(Kind::Gas),
            water: energy.has(Kind::Water),
            battery: energy.has(Kind::Battery),
            grid: energy.has(Kind::Grid),
            low_carbon: energy.fossil.zip(energy.total.from_grid).map(|(fossil, all)| all - fossil),
        }
    }

    fn top(&self) -> bool {
        self.solar || self.gas || self.water || self.low_carbon.is_some()
    }

    fn bottom(&self) -> bool {
        self.battery || self.gas && self.water
    }

    fn height(&self) -> f32 {
        let part = |there, height| if there { height } else { 0.0 };
        part(self.top(), TOP) + MIDDLE + part(self.bottom(), BOTTOM)
    }
}

/// A line, a curve, and another line, in parts of the area between the
/// circles.
struct Way {
    points: [(f32, f32); 6],
}

impl Way {
    /// From a circle above or below to one beside: `down` and `right` are 1 or
    /// -1, and `high` is the height of the curve.
    fn curved(x: f32, y: f32, down: f32, right: f32, high: f32) -> Self {
        let turn = (x, y + down * LEAD);
        let end = (x + right * 30.0, turn.1 + down * high);
        let points = [(x, y), turn, (x, end.1 + down * 5.0), (x + right * 10.0, end.1), end, (end.0 + right * TAIL, end.1)];
        Self { points }
    }

    fn straight(from: (f32, f32), to: (f32, f32)) -> Self {
        Self { points: [from, to, to, to, to, to] }
    }

    fn placed(&self, area: Rect) -> [(f32, f32); 6] {
        let scale = area.w.max(area.h) / 100.0;
        self.points.map(|(x, y)| (area.w / 2.0 + (x - 50.0) * scale, area.h / 2.0 + (y - 50.0) * scale))
    }

    fn path(&self, area: Rect) -> String {
        let [a, b, p, q, c, d] = self.placed(area);
        let mut out = format!("M {:.2} {:.2} L {:.2} {:.2}", a.0, a.1, b.0, b.1);
        if b != c {
            let _ = write!(out, " C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} L {:.2} {:.2}", p.0, p.1, q.0, q.1, c.0, c.1, d.0, d.1);
        }
        out
    }

    fn flow(&self, area: Rect, seconds: f64, back: bool) -> Flow {
        let mut points = self.placed(area);
        let all = LEAD + CURVE + TAIL;
        let (mut first, second) = if self.points[1] == self.points[4] { (1.0, 0.0) } else { (LEAD / all, CURVE / all) };
        if back {
            points.reverse();
            first = 1.0 - first - second;
        }
        let [a, b, p, q, c, d] = points;
        Flow {
            ax: a.0, ay: a.1, bx: b.0, by: b.1, px: p.0, py: p.1, qx: q.0, qy: q.1, cx: c.0, cy: c.1, dx: d.0, dy: d.1,
            first,
            second,
            seconds: seconds as f32,
            size: 2.0 * area.w.max(area.h) / 100.0 + 4.0,
        }
    }
}

/// Whether an amount is more than an error of rounding.
fn moving(energy: f64) -> bool {
    (energy * 1000.0).round() > 0.0
}

/// The icon for a charge in percent.
fn charge_icon(charge: f64) -> String {
    match (charge / 10.0).round() * 10.0 {
        _ if charge <= 5.0 => "mdi:battery-alert-variant-outline".into(),
        100.0.. => "mdi:battery".into(),
        level => format!("mdi:battery-{level:.0}"),
    }
}

impl Card for Distribution {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        let Some(energy) = ui.energy_now(card) else { return 2.0 * PADDING + 20.0 };
        let top = if card["title"].is_string() { BELOW_TITLE } else { PADDING };
        let footer = if flag(&card["link_dashboard"], false) { FOOTER } else { 0.0 };
        top + Parts::of(energy).height() + PADDING + footer
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        let mut top = area.y + PADDING;
        ui.passive(ItemKind::Surface, area, |_| ());
        if card["title"].is_string() {
            ui.title(card, area, 20.0);
            top = area.y + BELOW_TITLE;
        }
        let width = (area.w - 2.0 * PADDING).min(500.0);
        ui.still(area, |ui| ui.distribution(energy, Rect { x: area.x + (area.w - width) / 2.0, y: top, w: width, h: 0.0 }));
        if flag(&card["link_dashboard"], false) {
            ui.energy_link(area);
        }
    }
}

impl Builder<'_> {
    /// Leads to the energy dashboard.
    fn energy_link(&mut self, area: Rect) {
        let palette = self.palette;
        let mut canvas = Canvas::default();
        let label = fit(format::text(self.context.store, "energy.go_to_dashboard"), 14.0, true, area.w - 44.0);
        canvas.text(&label, 13.0, 16.5, 14.0, palette.accent, true, Align::Left);
        let line = Rect { x: area.x + 1.0, y: area.y + area.h - FOOTER - 1.0, w: area.w - BORDER, h: 1.0 };
        let mut divider = Canvas::default();
        divider.fill(bar(0.0, 0.0, line.w, 1.0, [0.0; 2]), palette.divider);
        self.canvas(line, divider, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
        let place = Rect { x: area.x + 9.0, y: area.y + area.h - 41.0, w: text_width(&label, 14.0, true) + 26.0, h: 32.0 };
        let go = Actions { tap: json!({"action": "navigate", "navigation_path": "/energy"}), hold: none(), ..Default::default() };
        self.canvas(place, canvas, false, 0.0, go);
    }

    /// How much goes into a battery, in kWh.
    fn capacity(&self, source: &Source) -> Option<f64> {
        let Some(sensor) = &source.capacity_sensor else { return source.capacity };
        let sensor = self.context.store.get(sensor)?;
        let factor = match sensor.attr_str("unit_of_measurement")? {
            "Wh" => 0.001,
            "kWh" => 1.0,
            "MWh" => 1000.0,
            _ => return None,
        };
        sensor.state.parse::<f64>().ok().map(|c| c * factor).filter(|c| c.is_finite() && *c > 0.0)
    }

    /// The charge of all batteries, weighted by how much goes into them.
    fn charge(&self, energy: &Energy) -> Option<f64> {
        // It is the charge of this moment, not of a period in the past.
        if energy.range.last < self.clock().date_naive() {
            return None;
        }
        let charges = energy.of(Kind::Battery).filter_map(|s| Some((self.context.store.get(s.charge.as_ref()?)?.state.parse::<f64>().ok()?, self.capacity(s))));
        let charges: Vec<_> = charges.filter(|c| c.0.is_finite()).collect();
        let known: Vec<f64> = charges.iter().filter_map(|c| c.1).collect();
        let mean = if known.is_empty() { 1.0 } else { known.iter().sum::<f64>() / known.len() as f64 };
        let weight = |c: &(f64, Option<f64>)| c.1.unwrap_or(mean);
        let all: f64 = charges.iter().map(weight).sum();
        (all > 0.0).then(|| charges.iter().map(|c| c.0 * weight(c)).sum::<f64>() / all)
    }

    fn distribution(&mut self, energy: &Energy, place: Rect) {
        let store = self.context.store;
        let palette = self.palette;
        let parts = Parts::of(energy);
        let (total, flows) = (energy.total, energy.flows);
        let text = |key| format::text(store, key);
        let value = |v: Option<f64>| v.unwrap_or(0.0);
        let to_grid_color = grid_out(self.dark);

        // All energy has the unit that fits to the highest one.
        let shown = [parts.low_carbon, total.solar, total.to_grid, total.from_grid, Some(flows.used_total), total.to_battery, total.from_battery];
        let highest = shown.into_iter().flatten().fold(0.0, f64::max);
        let unit = short_unit(highest, "kWh");
        let kwh = |v: f64| short(store, v, "kWh", Some(unit), None);

        let height = parts.height();
        let area = Rect { h: height, ..place };
        let mut canvas = Canvas::default();
        // Middles of the columns, and where the rows start.
        let (left, middle, right) = (CIRCLE / 2.0, area.w / 2.0, area.w - CIRCLE / 2.0);
        let second = if parts.top() { TOP } else { 0.0 };
        let third = second + MIDDLE;
        let label = |canvas: &mut Canvas, text: &str, x: f32, y: f32| {
            canvas.text(&fit(text, FONT, false, CIRCLE), x, y + 9.6, FONT, palette.secondary, false, Align::Center);
        };
        let ring = |canvas: &mut Canvas, x: f32, y: f32, color| {
            canvas.stroke(arc(x, y + CIRCLE / 2.0, CIRCLE / 2.0 - 1.0, 0.0, 360.0), color, 2.0);
        };
        let circle = |canvas: &mut Canvas, x: f32, y: f32, color: Rgb, icon: &str, ink, text: &str| {
            ring(canvas, x, y, rgb(color));
            canvas.icon(&format::glyph(icon), x, y + 33.0, 24.0, ink);
            canvas.text(text, x, y + 53.0, FONT, palette.text, false, Align::Center);
        };
        // A row of a circle with a small arrow.
        let amount = |canvas: &mut Canvas, x: f32, y: f32, icon: &str, text: &str, color| {
            let from = x - (FONT + text_width(text, FONT, false)) / 2.0;
            canvas.icon(&format::glyph(icon), from + 6.0, y - 1.0, FONT, color);
            canvas.text(text, from + FONT, y, FONT, color, false, Align::Left);
        };
        // Straight lines to other circles: middle, top, whether it goes up,
        // color, and whether something moves.
        let mut lines: Vec<(f32, f32, bool, Rgb, bool)> = vec![];

        if let Some(low_carbon) = parts.low_carbon {
            label(&mut canvas, text("energy.low_carbon"), left, 0.0);
            circle(&mut canvas, left, LABEL, NON_FOSSIL, "mdi:leaf", rgb(NON_FOSSIL), &kwh(low_carbon));
            lines.push((left, LABEL + CIRCLE, false, NON_FOSSIL, false));
        }
        if parts.solar {
            label(&mut canvas, text("energy.solar"), middle, 0.0);
            circle(&mut canvas, middle, LABEL, SOLAR, "mdi:solar-power", palette.text, &kwh(value(total.solar)));
        }
        let gas = energy.of(Kind::Gas).map(|s| energy.sum(&s.from)).sum::<f64>();
        let water = energy.of(Kind::Water).map(|s| energy.sum(&s.from)).sum::<f64>();
        let water_text = short(store, water, &energy.water_unit, None, None);
        if parts.gas {
            label(&mut canvas, text("energy.gas"), right, 0.0);
            let shown = short(store, gas, &energy.gas_unit, None, energy.gas_precision(store));
            circle(&mut canvas, right, LABEL, GAS, "mdi:fire", palette.text, &shown);
            lines.push((right, LABEL + CIRCLE, false, GAS, gas > 0.0));
        } else if parts.water {
            label(&mut canvas, text("energy.water"), right, 0.0);
            circle(&mut canvas, right, LABEL, WATER, "mdi:water", palette.text, &water_text);
            lines.push((right, LABEL + CIRCLE, false, WATER, water > 0.0));
        }

        if parts.grid {
            ring(&mut canvas, left, second, rgb(GRID_IN));
            let rows = [
                total.to_grid.map(|v| (v, "mdi:arrow-left", to_grid_color)),
                total.from_grid.map(|v| (v, "mdi:arrow-right", GRID_IN)),
            ];
            let rows: Vec<_> = rows.into_iter().flatten().collect();
            let from = second + (CIRCLE - 26.0 - 14.0 * rows.len() as f32) / 2.0;
            canvas.icon(&format::glyph("mdi:transmission-tower"), left, from + 12.0, 24.0, palette.text);
            let two = total.to_grid.is_some();
            for (row, (v, icon, color)) in rows.into_iter().enumerate() {
                if !two {
                    canvas.text(&kwh(v), left, from + 33.0, FONT, rgb(color), false, Align::Center);
                    continue;
                }
                amount(&mut canvas, left, from + 33.0 + 14.0 * row as f32, icon, &kwh(v), rgb(color));
            }
            label(&mut canvas, text("energy.grid"), left, second + CIRCLE);
        }

        canvas.icon(&format::glyph("mdi:home"), right, second + 33.0, 24.0, palette.text);
        canvas.text(&kwh(flows.used_total.max(0.0)), right, second + 53.0, FONT, palette.text, false, Align::Center);
        if !(parts.gas && parts.water) {
            let name = energy.of(Kind::Home).find_map(|s| s.name.as_deref()).unwrap_or(&store.home_name);
            label(&mut canvas, name, right, second + CIRCLE);
        }
        let used = [flows.used_grid, flows.used_battery, flows.used_solar].map(|v| v.max(0.0));
        let sum: f64 = used.iter().sum();
        if sum > 0.0 && (parts.solar || parts.low_carbon.is_some()) {
            // The part from the grid that was made of fossil fuels.
            let from_grid = value(total.from_grid);
            let high = energy.fossil.filter(|_| from_grid > 0.0).map_or(used[0], |f| f * used[0] / from_grid).clamp(0.0, used[0]);
            let mut at = 0.0;
            for (v, color) in [(high, GRID_IN), (used[0] - high, NON_FOSSIL), (used[1], BATTERY_OUT), (used[2], SOLAR)] {
                let to = at + (v / sum * 360.0) as f32;
                if to - at > 0.05 {
                    canvas.stroke(arc(right, second + CIRCLE / 2.0, 38.0, at, to), rgb(color), 4.0);
                }
                at = to;
            }
        } else {
            ring(&mut canvas, right, second, rgb(PRIMARY));
        }

        if parts.battery {
            let y = third + 10.0;
            ring(&mut canvas, middle, y, rgb(BATTERY_OUT));
            let charge = self.charge(energy);
            let icon = charge.map_or_else(|| "mdi:battery-high".into(), charge_icon);
            let percent = charge.map(|c| format::with_unit(format::rounded(c, 0, 0, &store.locale), "%", &store.locale)).unwrap_or_default();
            let from = middle - (24.0 + text_width(&percent, FONT, false)) / 2.0;
            canvas.icon(&format::glyph(&icon), from + 12.0, y + 25.0, 24.0, palette.text);
            canvas.text(&percent, from + 24.0, y + 26.0, FONT, palette.text, false, Align::Left);
            amount(&mut canvas, middle, y + 46.0, "mdi:arrow-down", &kwh(value(total.to_battery)), rgb(BATTERY_IN));
            amount(&mut canvas, middle, y + 60.0, "mdi:arrow-up", &kwh(value(total.from_battery)), rgb(BATTERY_OUT));
            label(&mut canvas, text("energy.battery"), middle, y + CIRCLE);
        }
        if parts.gas && parts.water {
            circle(&mut canvas, right, third + 10.0, WATER, "mdi:water", palette.text, &water_text);
            label(&mut canvas, text("energy.water"), right, third + 10.0 + CIRCLE);
            lines.push((right, third - 20.0, true, WATER, water > 0.0));
        }
        for (x, y, _, color, _) in &lines {
            canvas.stroke(format!("M {x:.1} {y:.1} v 30"), rgb(*color), 1.0);
        }
        self.canvas(area, canvas, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
        for (x, y, up, color, _) in lines.into_iter().filter(|l| l.4) {
            let (from, to) = if up { (30.0, 0.0) } else { (0.0, 30.0) };
            let flow = Flow { ax: 40.0, ay: from, bx: 40.0, by: to, cx: 40.0, cy: to, dx: 40.0, dy: to, first: 1.0, seconds: 2.0, size: 6.0, ..Default::default() };
            self.moving_dot(Rect { x: area.x + x - 40.0, y: area.y + y, w: CIRCLE, h: 30.0 }, flow, color);
        }
        self.flows(energy, &parts, area);
    }

    /// The lines between solar panels, grid, battery and house.
    fn flows(&mut self, energy: &Energy, parts: &Parts, area: Rect) {
        let flows = energy.flows;
        let (used_solar, used_grid, used_battery) = (flows.used_solar, flows.used_grid, flows.used_battery);
        let to_grid = energy.total.to_grid.unwrap_or(0.0);
        // Exported without solar panels and batteries.
        let home_to_grid = (to_grid - flows.solar_to_grid - flows.battery_to_grid).max(0.0);
        let all = [
            flows.solar_to_grid, used_solar, used_grid, home_to_grid, flows.solar_to_battery, used_battery, flows.grid_to_battery, flows.battery_to_grid,
        ];
        let all: f64 = all.into_iter().sum();
        let seconds = |v: f64| if all > 0.0 { 6.0 - v / all * 5.0 } else { 6.0 };
        let returned = grid_out(self.dark);
        // A way, its color, and what moves on it: how much, whether backwards, and the color.
        let mut ways: Vec<(Way, Color, Vec<(f64, bool, Rgb)>)> = vec![];
        let (aside, high) = if parts.battery { (5.0, 30.0) } else { (3.0, 35.0) };
        if parts.solar && energy.total.to_grid.is_some() {
            ways.push((Way::curved(50.0 - aside, 0.0, 1.0, -1.0, high), rgb(returned), vec![(flows.solar_to_grid, false, returned)]));
        }
        if parts.solar {
            ways.push((Way::curved(50.0 + aside, 0.0, 1.0, 1.0, high), rgb(SOLAR), vec![(used_solar, false, SOLAR)]));
        }
        if parts.battery {
            ways.push((Way::curved(55.0, 100.0, -1.0, 1.0, 30.0), rgb(BATTERY_OUT), vec![(used_battery, false, BATTERY_OUT)]));
            if parts.grid {
                let moves = vec![(flows.grid_to_battery, true, GRID_IN), (flows.battery_to_grid, false, returned)];
                let color = moves.iter().rev().find(|m| moving(m.0)).map_or(self.palette.text, |m| rgb(m.2));
                ways.push((Way::curved(45.0, 100.0, -1.0, -1.0, 30.0), color, moves));
            }
            if parts.solar {
                ways.push((Way::straight((50.0, 0.0), (50.0, 100.0)), rgb(BATTERY_IN), vec![(flows.solar_to_battery, false, BATTERY_IN)]));
            }
        }
        if parts.grid {
            let y = if parts.battery { 50.0 } else if parts.solar { 56.0 } else { 53.0 };
            ways.push((Way::straight((0.0, y), (100.0, y)), rgb(GRID_IN), vec![(used_grid, false, GRID_IN), (home_to_grid, true, returned)]));
        }

        let bottom = area.y + area.h + 16.0;
        let (gap, high) = if parts.bottom() { (100.0, 156.0) } else { (0.0, 146.0) };
        let w = (area.w - 160.0).clamp(1.0, 340.0);
        let place = Rect { x: area.x + (area.w - w) / 2.0, y: bottom - gap - high, w, h: high - 16.0 };
        let mut canvas = Canvas::default();
        for (way, color, _) in &ways {
            canvas.stroke(way.path(place), *color, 1.0);
        }
        let outer = self.clip;
        self.clip = Some(place);
        self.canvas(place, canvas, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
        for (way, _, moves) in &ways {
            for (v, back, color) in moves.iter().filter(|m| moving(m.0)) {
                self.moving_dot(place, way.flow(place, seconds(*v), *back), *color);
            }
        }
        self.clip = outer;
    }

    fn moving_dot(&mut self, area: Rect, flow: Flow, color: Rgb) {
        self.beats(BEAT);
        self.passive(ItemKind::Flow, area, |item| {
            item.flow = flow;
            item.color = rgb(color);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy_cards::tests::{store, texts, view};
    use crate::store::Store;
    use serde_json::json;

    #[test]
    fn a_larger_battery_counts_more() {
        let (mut store, now) = store();
        let battery = |charge: &str, more: Value| {
            let mut source = json!({"type": "battery", "stat_energy_from": "t:out", "stat_energy_to": "t:in", "stat_soc": charge});
            source.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            source
        };
        let day = crate::energy::tests::sample().range;
        let energy = |first: Value, second: Value| {
            let sources = [battery("sensor.a", first), battery("sensor.b", second)];
            Energy::parse(day, &json!({"preferences": {"energy_sources": sources}}))
        };
        let charge = |store: &Store, energy: &Energy| Builder::new(store, 400.0, true, now).charge(energy).map(f64::round);
        let size = |state: &str, unit: &str| json!({"s": state, "a": {"unit_of_measurement": unit}});
        store.apply_states(&json!({"a": {"sensor.a": size("20", "%"), "sensor.b": size("80", "%"), "sensor.size": size("15000", "Wh")}}));
        let sensor = || json!({"entity_capacity": "sensor.size", "capacity": 1});
        assert_eq!(charge(&store, &energy(json!({}), json!({}))), Some(50.0));
        // 5 and 15 kWh; the sensor counts, not the number beside it.
        assert_eq!(charge(&store, &energy(json!({"capacity": 5}), sensor())), Some(65.0));
        for (state, unit) in [("unavailable", "Wh"), ("15", "%"), ("0", "kWh")] {
            store.apply_states(&json!({"a": {"sensor.size": size(state, unit)}}));
            // Without a value, it is taken for as large as the others.
            assert_eq!(charge(&store, &energy(json!({"capacity": 5}), sensor())), Some(50.0), "{state} {unit}");
        }
    }

    #[test]
    fn shows_where_energy_goes() {
        let (mut store, now) = store();
        store.home_name = "Villa".into();
        store.apply_states(&json!({"a": {"sensor.charge": {"s": "63", "a": {"unit_of_measurement": "%"}}}}));
        let card = json!({"type": "energy-distribution", "link_dashboard": true});
        let shown = view(&store, now, card.clone());
        let all = texts(&shown);
        for text in ["3 kWh", "0.5 kWh", "5 kWh", "6 kWh", "1.75 m³", "120 L", "63%", "Go to the energy dashboard"] {
            assert!(all.iter().any(|t| t == text), "{text} is missing in {all:?}");
        }
        assert!(shown.items.iter().filter(|i| i.kind == crate::Kind::Flow).count() >= 5);
        assert!(!texts(&view(&store, now, json!({"type": "energy-distribution"}))).contains(&"Go to the energy dashboard".into()));
        // On the next day the charge is another one.
        assert!(!texts(&view(&store, now + 86400.0, json!({"type": "energy-distribution"}))).contains(&"63%".into()));
    }
}
