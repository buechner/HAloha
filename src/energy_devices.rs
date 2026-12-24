//! The energy card that compares devices, with bars or as a ring.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, arc, bar, Canvas, Face, fit, rgb, styled_width, text_width, wrap};
use crate::card::Card;
use crate::cards::{Actions, Builder, flag, none};
use crate::color::Rgb;
use crate::energy::{self, Energy, Turn};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::history::{COLORS, Entry, axis, legend_height};
use crate::statistics::TITLE;
use serde_json::{Value, json};
use std::f32::consts::{PI, TAU};
use std::fmt::Write;

const PADDING: f32 = 17.0;
const FONT: f32 = 12.0;
/// Room at the right for the unit, and below for the numbers.
const RIGHT: f32 = 40.0;
const BELOW: f32 = 20.5;
const BAR: f32 = 20.0;
const BUTTON: f32 = 48.0;
/// Smallest height of the ring without its legend.
const RING: f32 = 200.0;
const LOWEST: f32 = 300.0;
const UNKNOWN: Rgb = 0x606060;
/// Smaller parts of the ring have no name next to them.
const NAMED: f32 = PI / 12.0;

pub(crate) struct Devices;

struct Part {
    name: String,
    value: f64,
    color: Rgb,
    entity: Option<String>,
}

/// Which charts are allowed, whether the ring is shown, and the parts.
struct Shown {
    both: bool,
    with_ring: bool,
    ring: bool,
    parts: Vec<Part>,
}

/// A part of a ring with round corners. Angles start at the right.
fn sector(cx: f32, cy: f32, (inner, outer): (f32, f32), (from, to): (f32, f32)) -> String {
    let point = |r: f32, a: f32| (cx + r * a.cos(), cy + r * a.sin());
    let round = 4f32.min((outer - inner) / 2.0).min((to - from) * inner / 2.0).max(0.0);
    let (near, far) = (round / inner, round / outer);
    let mut out = String::new();
    let (a, b, c) = (point(inner + round, from), point(outer - round, from), point(outer, from));
    let d = point(outer, from + far);
    let _ = write!(out, "M {:.2} {:.2} L {:.2} {:.2} Q {:.2} {:.2} {:.2} {:.2}", a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1);
    let curve = |out: &mut String, r: f32, from: f32, to: f32| {
        let steps = ((to - from).abs() / 0.35).ceil().max(1.0) as u32;
        for step in 1..=steps {
            let (x, y) = point(r, from + (to - from) * step as f32 / steps as f32);
            let _ = write!(out, " A {r:.2} {r:.2} 0 0 {} {x:.2} {y:.2}", u8::from(to > from));
        }
    };
    curve(&mut out, outer, from + far, to - far);
    let (a, b, c) = (point(outer, to), point(outer - round, to), point(inner + round, to));
    let (d, e) = (point(inner, to), point(inner, to - near));
    let _ = write!(
        out,
        " Q {:.2} {:.2} {:.2} {:.2} L {:.2} {:.2} Q {:.2} {:.2} {:.2} {:.2}",
        a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1, e.0, e.1
    );
    curve(&mut out, inner, to - near, from + near);
    let (a, b) = (point(inner, from), point(inner + round, from));
    let _ = write!(out, " Q {:.2} {:.2} {:.2} {:.2} Z", a.0, a.1, b.0, b.1);
    out
}

impl Builder<'_> {
    fn devices(&self, card: &Value, energy: &Energy) -> Shown {
        let store = self.context.store;
        let modes: Vec<&str> = card["modes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let modes = if modes.is_empty() { vec!["bar", "pie"] } else { modes };
        let selection = energy::key(card).ok().and_then(|key| store.selections.get(key));
        let turned = modes.len() > 1 && selection.is_some_and(|s| s.turned.contains(&card.to_string()));
        let ring = modes[usize::from(turned)] == "pie";

        let total = |id: &str| energy.growth(id).unwrap_or(0.0);
        let without_parents = flag(&card["hide_compound_stats"], false);
        let mut parts = vec![];
        for (index, device) in energy.devices.iter().enumerate() {
            let children: Vec<_> = energy.devices.iter().filter(|d| d.parent.as_ref() == Some(&device.id)).collect();
            if without_parents && !children.is_empty() {
                continue;
            }
            // What the devices below have used is shown there.
            let value = total(&device.id);
            let value = value - value.min(children.iter().map(|d| total(&d.id)).sum());
            let mut name = energy.device_label(store, device);
            if !children.is_empty() {
                let _ = write!(name, " ({})", format::text(store, "energy.untracked"));
            }
            let entity = store.get(&device.id).map(|e| e.id.clone());
            parts.push(Part { name, value, color: COLORS[index % COLORS.len()], entity });
        }
        let rest = energy.flows.used_total - parts.iter().map(|p| p.value).sum::<f64>();
        if ring && rest > 0.0 {
            parts.push(Part { name: format::text(store, "energy.untracked_use").into(), value: rest, color: UNKNOWN, entity: None });
        }
        let all_shown = card["max_devices"].as_u64().filter(|m| *m > 0).unwrap_or(u64::MAX);
        parts.sort_by(|a, b| b.value.total_cmp(&a.value));
        parts.truncate(usize::try_from(all_shown).unwrap_or(usize::MAX));
        Shown { both: modes.len() > 1, with_ring: modes.contains(&"pie"), ring, parts }
    }

    fn kwh(&self, value: f64) -> String {
        format!("{} kWh", format::rounded(value, 0, 2, &self.context.store.language))
    }

    fn device_legend(&self, shown: &Shown) -> Vec<Entry> {
        let entry = |p: &Part| Entry { name: p.name.clone(), value: self.kwh(p.value), color: rgb(p.color).with_alpha(0.5), entity: p.entity.clone() };
        shown.parts.iter().filter(|_| shown.ring).map(entry).collect()
    }

    fn device_bars(&self, canvas: &mut Canvas, parts: &[Part], area: Rect) {
        let palette = self.palette;
        let store = self.context.store;
        let limit = if self.context.width < 600.0 { 100.0 } else { 200.0 };
        let widest = parts.iter().map(|p| text_width(&p.name, FONT, false)).fold(0.0, f32::max).min(limit);
        let left = area.x + 5.0 + 3.0 + widest + 5.0;
        let high = parts.iter().map(|p| p.value).fold(0.0, f64::max);
        let axis = axis(0.0, high, "", &json!({}), 0.0);
        let text = |v: f64| format::rounded(v, 0, axis.digits, &store.language);
        let last = axis.ticks.last().map_or(0.0, |t| text_width(&text(*t), FONT, false));
        let right = area.x + area.w - RIGHT - last / 2.0 - 3.0;
        let (top, bottom) = (area.y + 5.0, area.y + area.h - BELOW);
        let x = |v: f64| left + ((v - axis.min) / (axis.max - axis.min)) as f32 * (right - left);

        let mut grid = format!("M {left:.1} {bottom:.1} H {right:.1}");
        for tick in &axis.ticks {
            let _ = write!(grid, " M {:.1} {top:.1} V {:.1}", x(*tick), bottom + 5.0);
            canvas.text(&text(*tick), x(*tick), bottom + 13.5, FONT, palette.text, false, Align::Center);
        }
        canvas.stroke(grid, palette.divider, 1.0);
        canvas.text("kWh", right + 15.0, bottom - 1.0, FONT, palette.text, false, Align::Left);
        let band = (bottom - top) / parts.len().max(1) as f32;
        for (index, part) in parts.iter().enumerate() {
            let y = top + band * (index as f32 + 0.5);
            canvas.text(&fit(&part.name, FONT, false, limit), left - 5.0, y - 0.5, FONT, palette.text, false, Align::Right);
            if let Some(entity) = &part.entity {
                canvas.hit(Rect { x: area.x, y: y - 14.0, w: left - area.x, h: 28.0 }, -1.0, Press::Details(entity.clone()));
            }
            let w = x(part.value.max(0.0)) - left;
            let shape = crate::canvas::block(left, y - BAR / 2.0, w, BAR, 0.0, 4f32.min(w));
            canvas.fill(shape.clone(), rgb(part.color).with_alpha(0.5));
            canvas.stroke(shape, rgb(part.color), 1.0);
        }
    }

    fn device_ring(&self, canvas: &mut Canvas, parts: &[Part], area: Rect) {
        let palette = self.palette;
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        let half = area.w.min(area.h) / 2.0;
        let (inner, outer) = (0.4 * half, 0.7 * half);
        let sum: f64 = parts.iter().map(|p| p.value.max(0.0)).sum();
        // Labels of the same side do not cover each other.
        let mut used: [Vec<(f32, f32)>; 2] = [vec![], vec![]];
        let mut at = -PI / 2.0;
        for part in parts.iter().filter(|p| p.value > 0.0) {
            let to = at + (part.value / sum) as f32 * TAU;
            let shape = sector(cx, cy, (inner, outer), (at, to));
            canvas.fill(shape.clone(), rgb(part.color).with_alpha(0.5));
            canvas.stroke(shape, rgb(part.color), 1.0);
            let middle = (at + to) / 2.0;
            let wide = to - at;
            at = to;
            let right = middle.cos() >= 0.0;
            let side = if right { 1.0 } else { -1.0 };
            let edge = (cx + outer * middle.cos(), cy + outer * middle.sin());
            let bend = (cx + (outer + 15.0) * middle.cos(), cy + (outer + 15.0) * middle.sin());
            let end = bend.0 + side * 10.0;
            let room = if right { area.x + area.w - end - 5.0 } else { end - 5.0 - area.x };
            if wide < NAMED || room < 30.0 {
                continue;
            }
            let lines: Vec<String> = wrap(&part.name, FONT, room).iter().take(4).map(|l| fit(l, FONT, false, room)).collect();
            let height = 13.0 * lines.len() as f32;
            let place = (bend.1 - height / 2.0, bend.1 + height / 2.0);
            let used = &mut used[usize::from(right)];
            if used.iter().any(|u| place.0 < u.1 && u.0 < place.1) {
                continue;
            }
            used.push(place);
            let line = format!("M {:.1} {:.1} L {:.1} {:.1} H {end:.1}", edge.0, edge.1, bend.0, bend.1);
            canvas.stroke(line, rgb(part.color).with_alpha(0.5), 1.0);
            for (index, line) in lines.iter().enumerate() {
                let align = if right { Align::Left } else { Align::Right };
                canvas.text(line, end + side * 5.0, place.0 + 6.5 + 13.0 * index as f32, FONT, palette.text, false, align);
            }
        }
        for (text, y) in [(format::text(self.context.store, "energy.sum").to_string(), cy - 12.0), (self.kwh(sum), cy + 12.0)] {
            let x = cx - styled_width(&text, 14.0, Face::Bold) / 2.0;
            canvas.styled(&text, x, y, 14.0, palette.secondary, Face::Bold);
        }
    }
}

/// Room above the chart.
fn head(card: &Value, both: bool) -> f32 {
    match (card["title"].is_string(), both) {
        (true, false) => TITLE + 1.0,
        (true, true) => 20.0 + BUTTON + 1.0,
        (false, false) => 20.0 + PADDING,
        (false, true) => 20.0 + BUTTON + PADDING,
    }
}

impl Shown {
    fn height(&self, legend: f32) -> f32 {
        let lowest = if self.with_ring { LOWEST } else { 100.0 };
        lowest.max(self.parts.len() as f32 * 28.0 + 50.0).max(if self.ring { RING + legend } else { 0.0 })
    }
}

impl Card for Devices {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let Some(energy) = ui.energy_now(card) else { return LOWEST };
        let shown = ui.devices(card, energy);
        let entries = ui.device_legend(&shown);
        let legend = if entries.is_empty() { 0.0 } else { legend_height(&entries, width - 2.0 * PADDING) };
        head(card, shown.both) + shown.height(legend) + PADDING
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        let palette = ui.palette;
        let shown = ui.devices(card, energy);
        let width = area.w - 2.0 * PADDING;
        let mut canvas = Canvas::default();
        let middle = if shown.both { 45.0 } else { 35.4 };
        if let Some(title) = card["title"].as_str() {
            let room = width - if shown.both { BUTTON } else { 0.0 };
            canvas.text(&fit(title, 24.0, false, room), PADDING, middle, 24.0, palette.text, false, Align::Left);
        }
        if shown.both {
            let x = area.w - PADDING - BUTTON;
            // The icons lie on their side, as the bars do.
            if shown.ring {
                for (y, w) in [(2.0, 18.0), (6.0, 11.0), (12.0, 14.0), (18.0, 7.0)] {
                    canvas.fill(bar(x + 15.0, middle - 12.0 + y, w, if y == 2.0 { 2.0 } else { 4.0 }, [0.0; 2]), palette.secondary);
                }
                canvas.fill(bar(x + 15.0, middle - 10.0, 2.0, 20.0, [0.0; 2]), palette.secondary);
            } else {
                for (from, to) in [(7.0, 117.0), (127.0, 353.0)] {
                    canvas.stroke(arc(x + 24.0, middle, 8.5, from, to), palette.secondary, 3.0);
                }
            }
            let key = energy::key(card).unwrap_or_default().to_string();
            canvas.hit(Rect { x, y: middle - 24.0, w: BUTTON, h: BUTTON }, 24.0, Press::Energy { key, turn: Turn::Ring(card.to_string()) });
        }
        let entries = ui.device_legend(&shown);
        let legend = if entries.is_empty() { 0.0 } else { legend_height(&entries, width) };
        let place = Rect { x: PADDING, y: head(card, shown.both), w: width, h: shown.height(legend) };
        if shown.ring {
            ui.device_ring(&mut canvas, &shown.parts, Rect { h: place.h - legend, ..place });
        } else {
            ui.device_bars(&mut canvas, &shown.parts, place);
        }
        ui.canvas(area, canvas, true, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
        if !entries.is_empty() {
            ui.legend(&entries, area.x + PADDING, area.y + place.y + place.h - legend + 12.0, width);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::energy_cards::tests::{store, texts, view};
    use serde_json::json;

    #[test]
    fn devices_are_bars_or_a_ring() {
        let (store, now) = store();
        let bars = texts(&view(&store, now, json!({"type": "energy-devices-graph", "modes": ["bar"]})));
        // The heater is a part of the heat pump and not counted twice.
        for name in ["Heat pump (untr…", "Heater"] {
            assert!(bars.contains(&name.into()), "{name} is missing in {bars:?}");
        }
        let ring = texts(&view(&store, now, json!({"type": "energy-devices-graph", "modes": ["pie"]})));
        assert!(ring.contains(&"Total".into()) && ring.contains(&"6 kWh".into()), "{ring:?}");
        assert!(texts(&view(&store, now, json!({"type": "energy-devices-graph", "max_devices": 1}))).len() < bars.len() + 2);
    }
}
