//! The table of energy sources with what they have counted and cost.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::Kind as ItemKind;
use crate::canvas::{Align, Canvas, bar, block, fit, rgb, text_width, wrap};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, flag, none};
use crate::color::Rgb;
use crate::energy::{Energy, Kind, Source};
use crate::energy_cards::{BATTERY_IN, BATTERY_OUT, GAS, GRID_IN, SOLAR, WATER, grid_out, money, shade};
use crate::energy_date::PRIMARY;
use crate::energy_graph::named;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::statistics::TITLE;
use serde_json::Value;

const HEAD: f32 = 56.0;
const ROW: f32 = 52.0;
const FONT: f32 = 14.0;
/// Size of the values of the period to compare with.
const SMALL: f32 = 12.0;
/// Width of the column with colours, and the smallest one for names.
const MARK: f32 = 50.0;
const NAME: f32 = 100.0;
const PADDING: f32 = 16.0;

pub(crate) struct Table;

struct Row {
    color: Option<Rgb>,
    name: String,
    amount: String,
    cost: String,
    total: bool,
    entity: Option<String>,
}

/// Amount and costs, summed up over sources.
#[derive(Default, Clone, Copy)]
struct Sum {
    amount: f64,
    cost: Option<f64>,
}

impl Sum {
    fn add(&mut self, other: Sum) {
        self.amount += other.amount;
        if let Some(cost) = other.cost {
            *self.cost.get_or_insert(0.0) += cost;
        }
    }
}

/// The energy to show, and that of the other period.
type Pair<'e> = (&'e Energy, Option<&'e Energy>);

/// A source has a row if anything was counted
/// in one of the two periods.
fn counted((energy, other): Pair, ids: &[String], cost: Option<&String>) -> Option<Sum> {
    let there = |e: &Energy| ids.iter().any(|id| e.growth(id).is_some()) || cost.is_some_and(|id| e.growth(id).is_some_and(|c| c != 0.0));
    let any = there(energy) || other.is_some_and(there);
    any.then(|| Sum { amount: energy.sum(ids), cost: cost.map(|id| energy.growth(id).unwrap_or(0.0)) })
}

impl Builder<'_> {
    /// Whether there is a column for costs, and the rows.
    fn source_rows(&self, card: &Value, (energy, other): Pair) -> (bool, Vec<Row>) {
        let store = self.context.store;
        let text = |key| format::text(store, key);
        let picked = card["types"].as_array();
        let types = [
            (Kind::Home, "home"), (Kind::Solar, "solar"), (Kind::Battery, "battery"), (Kind::Grid, "grid"), (Kind::Gas, "gas"), (Kind::Water, "water"),
        ];
        let picked = |kind: Kind| picked.is_none_or(|list| types.iter().any(|t| t.0 == kind && list.iter().any(|l| l == t.1)));
        let of = |kind: Kind| -> Vec<&Source> { energy.of(kind).filter(|_| picked(kind)).collect() };
        let only_totals = flag(&card["show_only_totals"], false);
        let combine = !only_totals && self.combines(card, energy);
        let with_costs = [Kind::Grid, Kind::Gas, Kind::Water].into_iter().any(|k| of(k).iter().any(|s| s.cost.is_some() || s.pay.is_some()));

        let precision = energy.gas_precision(store);
        let amount = |value: f64, unit: &str, kind: Kind| {
            let (min, max) = precision.filter(|_| kind == Kind::Gas).map_or((0, 2), |p| (p, p));
            format::with_unit(format::rounded(value, min, max, &store.locale), unit, &store.locale)
        };
        let unit = |kind| match kind {
            Kind::Gas => energy.gas_unit.as_str(),
            Kind::Water => &energy.water_unit,
            _ => "kWh",
        };
        let row = |color, name: String, sum: Sum, kind: Kind, total| Row {
            color,
            name,
            amount: amount(sum.amount, unit(kind), kind),
            cost: sum.cost.filter(|_| with_costs).map(|c| money(store, c)).unwrap_or_default(),
            total,
            entity: None,
        };
        let known = |ids: &[String]| ids.first().filter(|id| ids.len() == 1 && store.get(id).is_some()).cloned();
        let label = |ids: &[String]| ids.first().map(|id| energy.label(store, id)).unwrap_or_default();
        let mut rows: Vec<Row> = vec![];
        let mut costs: Vec<f64> = vec![];

        for source in of(Kind::Home) {
            let Some(sum) = counted((energy, other), &source.to, None) else { continue };
            let name = source.name.clone().unwrap_or_else(|| store.home_name.clone());
            rows.push(Row { entity: known(&source.to), ..row(Some(PRIMARY), name, sum, Kind::Home, false) });
        }
        for (kind, color, title) in [
            (Kind::Solar, SOLAR, "energy.solar_total"),
            (Kind::Battery, BATTERY_OUT, "energy.battery_total"),
            (Kind::Grid, GRID_IN, "energy.grid_total"),
            (Kind::Gas, GAS, "energy.gas_total"),
            (Kind::Water, WATER, "energy.water_total"),
        ] {
            let sources = of(kind);
            if sources.is_empty() {
                continue;
            }
            let two_ways = matches!(kind, Kind::Battery | Kind::Grid);
            let together = combine && sources.len() > 1;
            let mut total = Sum::default();
            // What comes in and what goes out, if they are shown as one.
            let mut both: [Option<Sum>; 2] = [None, None];
            let mut index = [0, 0];
            for source in &sources {
                for (way, ids, cost) in [(0, &source.from, &source.cost), (1, &source.to, &source.pay)] {
                    if ids.is_empty() || way == 1 && !two_ways {
                        continue;
                    }
                    let nth = index[way];
                    index[way] += 1;
                    let opposite = if kind == Kind::Battery { counted((energy, other), if way == 0 { &source.to } else { &source.from }, None) } else { None };
                    let cost = cost.as_ref().filter(|_| kind != Kind::Battery && kind != Kind::Solar);
                    let Some(mut sum) = counted((energy, other), ids, cost).or(opposite.map(|_| Sum::default())) else { continue };
                    if way == 1 {
                        sum = Sum { amount: -sum.amount, cost: sum.cost.map(|c| -c) };
                    }
                    total.add(sum);
                    if kind == Kind::Grid {
                        // Its rows always show costs, but the total does not.
                        sum.cost.get_or_insert(0.0);
                    }
                    both[way].get_or_insert_default().add(sum);
                    if only_totals || together {
                        continue;
                    }
                    let base = match (kind, way) {
                        (Kind::Battery, 1) => BATTERY_IN,
                        (Kind::Grid, 1) => grid_out(self.dark),
                        _ => color,
                    };
                    let name = match (&source.name, kind) {
                        (None, _) => label(ids),
                        (Some(name), Kind::Battery) => named(text(if way == 0 { "energy.discharged" } else { "energy.charged" }), name),
                        (Some(name), Kind::Grid) if !source.from.is_empty() && !source.to.is_empty() => {
                            named(text(if way == 0 { "energy.imported" } else { "energy.exported" }), name)
                        }
                        (Some(name), _) => name.clone(),
                    };
                    rows.push(Row { entity: known(ids), ..row(Some(shade(base, nth, self.dark)), name, sum, kind, false) });
                }
            }
            if together && two_ways {
                let (name, keys) = if kind == Kind::Battery {
                    (text("energy.battery"), ["energy.discharged", "energy.charged"])
                } else {
                    (text("energy.grid"), ["energy.imported", "energy.exported"])
                };
                let back = if kind == Kind::Battery { BATTERY_IN } else { grid_out(self.dark) };
                for (way, color) in [(0, color), (1, back)] {
                    let Some(sum) = both[way] else { continue };
                    rows.push(row(Some(color), named(text(keys[way]), name), sum, kind, false));
                }
            }
            if kind == Kind::Grid {
                total.cost = energy.net_cost().or(other.and_then(Energy::net_cost).map(|_| 0.0));
            }
            costs.extend(total.cost);
            let mark = (only_totals || together && !two_ways).then_some(color);
            rows.push(row(mark, text(title).into(), total, kind, mark.is_none()));
        }
        if costs.len() > 1 {
            rows.push(Row {
                color: None,
                name: text("energy.total_costs").into(),
                amount: String::new(),
                cost: money(store, costs.iter().sum()),
                total: true,
                entity: None,
            });
        }
        (with_costs, rows)
    }
}

impl Card for Table {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        let rows = ui.energy_now(card).map_or(0, |energy| {
            let earlier = ui.compared(card, energy);
            ui.source_rows(card, (energy, earlier)).1.len()
        });
        BORDER + if card["title"].is_string() { TITLE } else { 0.0 } + HEAD + ROW * rows as f32
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        let store = ui.context.store;
        let palette = ui.palette;
        let earlier = ui.compared(card, energy);
        let (with_costs, rows) = ui.source_rows(card, (energy, earlier));
        // It has the same rows.
        let before = earlier.map(|earlier| ui.source_rows(card, (earlier, Some(energy))).1).unwrap_or_default();
        let (amount, cost) = (format::text(store, "energy.energy"), format::text(store, "energy.cost"));
        let small = |key| if before.is_empty() { "" } else { format::text(store, key) };
        let (amount_before, cost_before) = (small("energy.previous_energy"), small("energy.previous_cost"));
        let column = |heads: [&str; 2], value: &dyn Fn(&Row) -> String| {
            // The second heading can break between its words.
            let words = heads[1].split_whitespace().map(|word| text_width(word, SMALL, false));
            let head = words.fold(text_width(heads[0], FONT, true), f32::max);
            let widest = rows.iter().map(|r| text_width(&value(r), FONT, r.total)).fold(head, f32::max);
            let widest = before.iter().map(|r| text_width(&value(r), SMALL, r.total)).fold(widest, f32::max);
            widest + 2.0 * PADDING + 2.0
        };
        let amounts = column([amount, amount_before], &|r| r.amount.clone());
        let costs = if with_costs { column([cost, cost_before], &|r| r.cost.clone()) } else { 0.0 };
        let shown = area.w - BORDER;
        let width = shown.max(MARK + NAME + amounts + costs);
        let names = width - MARK - amounts - costs;

        let mut canvas = Canvas::default();
        // Below the values are those of the other period.
        let up = if before.is_empty() { 0.0 } else { 8.0 };
        let line = |canvas: &mut Canvas, y: f32, name: &str, values: (&str, &str), under: (&str, &str), medium: bool| {
            canvas.text(&fit(name, FONT, medium, names - 2.0 * PADDING), MARK + PADDING, y, FONT, palette.text, medium, Align::Left);
            let values = [values.0, values.1].map(|v| store.locale.isolated_value(v.to_string()));
            canvas.text(&values[0], MARK + names + amounts - PADDING, y - up, FONT, palette.text, medium, Align::Right);
            canvas.text(&values[1], width - PADDING, y - up, FONT, palette.text, medium, Align::Right);
            for (text, x, medium) in [(under.0, MARK + names + amounts - PADDING, medium), (under.1, width - PADDING, medium)] {
                if !text.is_empty() {
                    canvas.text(&store.locale.isolated_value(text.to_string()), x, y + 10.0, SMALL, palette.secondary, medium, Align::Right);
                }
            }
        };
        canvas.text(&fit(format::text(store, "energy.source"), FONT, true, names - 2.0 * PADDING), MARK + PADDING, HEAD / 2.0, FONT, palette.text, true, Align::Left);
        for (head, second, w, x) in [(amount, amount_before, amounts, MARK + names + amounts), (cost, cost_before, costs, width)] {
            if w == 0.0 {
                continue;
            }
            let lines = wrap(second, SMALL, w - 2.0 * PADDING);
            let up = 7.5 * lines.len() as f32;
            canvas.text(head, x - PADDING, HEAD / 2.0 - up, FONT, palette.text, true, Align::Right);
            for (index, text) in lines.iter().enumerate() {
                canvas.text(text, x - PADDING, HEAD / 2.0 - up + 17.0 + 15.0 * index as f32, SMALL, palette.secondary, false, Align::Right);
            }
        }
        canvas.fill(bar(0.0, HEAD - 1.0, width, 1.0, [0.0; 2]), palette.divider);
        for (index, row) in rows.iter().enumerate() {
            let y = HEAD + ROW * index as f32;
            if row.total {
                canvas.fill(bar(0.0, y, width, 1.0, [0.0; 2]), palette.divider);
            }
            if index + 1 < rows.len() {
                canvas.fill(bar(0.0, y + ROW - 1.0, width, 1.0, [0.0; 2]), palette.divider);
            }
            if let Some(color) = row.color {
                let shape = block(PADDING + 0.5, y + 17.0, 33.0, 17.0, 3.5, 3.5);
                canvas.fill(shape.clone(), rgb(color).with_alpha(0.5));
                canvas.stroke(shape, rgb(color), 1.0);
            }
            line(&mut canvas, y + if row.total { 26.5 } else { 25.5 }, &row.name, (&row.amount, &row.cost), before.get(index).map_or(("", ""), |b| (&b.amount, &b.cost)), row.total);
            if let Some(entity) = &row.entity {
                canvas.hit(Rect { x: 0.0, y, w: width, h: ROW }, 0.0, Press::Details(entity.clone()));
            }
        }

        ui.passive(ItemKind::Surface, area, |_| ());
        let mut top = area.y + 1.0;
        if let Some(title) = card["title"].as_str() {
            let mut head = Canvas::default();
            head.text(&fit(title, 24.0, false, shown - 32.0), 16.0, 34.4, 24.0, palette.text, false, Align::Left);
            let place = Rect { x: area.x + 1.0, y: top, w: shown, h: TITLE };
            ui.canvas(place, head, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
            top += TITLE;
        }
        let content = HEAD + ROW * rows.len() as f32;
        let place = Rect { x: area.x + 1.0, y: top, w: shown, h: content.min(area.y + area.h - 1.0 - top).max(0.0) };
        let wide = if width > shown + 0.5 { width } else { 0.0 };
        let low = content > place.h + 0.5;
        ui.canvas(place, canvas, false, if low { 0.0 } else { wide }, Actions { tap: none(), hold: none(), ..Default::default() });
        if low {
            ui.scrolls(content);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy_cards::tests::store;
    use serde_json::json;

    #[test]
    fn rows_add_up() {
        let (store, now) = store();
        let energy = crate::energy::tests::sample();
        let ui = Builder::new(&store, 400.0, true, now);
        let rows = |card: Value| -> Vec<String> {
            let (_, rows) = ui.source_rows(&card, (&energy, None));
            rows.iter().map(|r| format!("{}|{}|{}|{}", r.name, r.amount, r.cost, if r.total { "total" } else { "" })).collect()
        };
        let all = rows(json!({}));
        assert_eq!(all[..3], ["Roof|4 kWh||", "Garage|1 kWh||", "Solar total|5 kWh||total"]);
        assert!(all.contains(&"Battery total|-1.5 kWh||total".into()), "{all:?}");
        assert!(all.contains(&"Grid total|2.5 kWh|€0.86|total".into()), "{all:?}");
        // Only the grid costs something, so that there is no sum of all costs.
        assert_eq!(all.last().unwrap(), "Water total|120 L||total");
        // With another period, both have the same rows.
        let nothing = Energy::parse(energy.range.shifted(true), &json!({"preferences": {"energy_sources": [
            {"type": "grid", "stat_energy_from": "t:in", "stat_energy_to": "t:out", "stat_compensation": "t:pay"},
            {"type": "solar", "stat_energy_from": "t:sun"},
        ]}, "costs": {"t:in": "t:cost"}}));
        assert!(ui.source_rows(&json!({}), (&nothing, None)).1.iter().all(|r| r.total));
        let card = json!({"types": ["grid"]});
        let both = [(&nothing, &energy), (&energy, &nothing)].map(|(a, b)| ui.source_rows(&card, (a, Some(b))).1);
        assert_eq!(both[0].len(), both[1].len());
        assert_eq!((both[0][0].amount.as_str(), both[1][0].amount.as_str()), ("0 kWh", "3 kWh"));
        // Without its parts, a sum looks like any other row.
        assert_eq!(rows(json!({"types": ["solar", "grid"], "show_only_totals": true})), ["Solar total|5 kWh||", "Grid total|2.5 kWh|€0.86|"]);
        assert_eq!(rows(json!({"types": ["solar"], "combine_sources": true})), ["Solar total|5 kWh||"]);
    }
}
