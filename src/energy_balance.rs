//! The card with the balance of the grid: what was bought and sold, and the
//! difference, as numbers and as a bar.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, fit, rgb, text_width};
use crate::card::Card;
use crate::cards::Builder;
use crate::chart_touch::{Line, Place, Tip, key, quiet};
use crate::color::GREY;
use crate::distribution_card::slice;
use crate::energy::Energy;
use crate::energy_cards::{GRID_IN, grid_out};
use crate::format;
use crate::grid::Rect;
use serde_json::Value;
use slint::Color;

/// Border and padding.
const EDGE: f32 = 13.0;
const ICON: f32 = 36.0;
/// Where the texts start.
const LEFT: f32 = EDGE + ICON + 12.0;
const TITLE: f32 = 22.4;
const FONT: f32 = 12.0;
const LINE: f32 = 14.4;
/// Between the letters of the numbers.
const SPACE: f32 = 0.4;
/// The bar with its border, and from its lower edge to that of the card.
const BAR: f32 = 44.0;
const BELOW: f32 = 15.0;
const ROUND: f32 = 12.0;
/// How far the line in the middle sticks out.
const OUT: f32 = 6.0;
const FAINT: f32 = 0.3;

pub(crate) struct GridBalance;

/// A part of the equation at its place, from the upper left corner of all.
struct Term {
    text: String,
    color: Color,
    x: f32,
    line: usize,
    w: f32,
    /// What a touch says.
    info: Option<String>,
}

struct Balance {
    imported: f64,
    exported: f64,
}

impl Balance {
    fn of(energy: &Energy) -> Self {
        let round = |v: Option<f64>| (v.unwrap_or(0.0) * 1000.0).round() / 1000.0;
        Self { imported: round(energy.total.from_grid), exported: round(energy.total.to_grid) }
    }

    fn net(&self) -> f64 {
        self.imported - self.exported
    }

    /// Parts of one half of the bar: exported, imported, and the difference.
    fn shares(&self) -> [f32; 3] {
        let most = self.imported.max(self.exported);
        [self.exported, self.imported, self.net().abs()].map(|v| if most > 0.0 { (v / most) as f32 } else { 0.0 })
    }
}

impl Builder<'_> {
    fn balance_number(&self, value: f64) -> String {
        format::rounded(value, 0, if value.abs() < 0.01 { 3 } else { 2 }, &self.context.store.locale)
    }

    /// What a touch says about: exported, imported, and the difference.
    fn balance_infos(&self, balance: &Balance) -> [String; 3] {
        let net = if balance.net() >= 0.0 { "energy.net_imported" } else { "energy.net_exported" };
        [("energy.all_exported", balance.exported), ("energy.all_imported", balance.imported), (net, balance.net().abs())]
            .map(|(key, value)| format::text(self.context.store, key).replace("{value}", &self.balance_number(value)))
    }

    fn balance_terms(&self, balance: &Balance, room: f32) -> Vec<Term> {
        let quiet = self.palette.secondary;
        let (into, out) = (rgb(GRID_IN), rgb(grid_out(self.dark)));
        let number = |v: f64| format::with_unit(self.balance_number(v), "kWh", &self.context.store.locale);
        let [exported, imported, net] = self.balance_infos(balance);
        let all = [
            (number(balance.imported), into, Some(imported)),
            (" - ".into(), quiet, None),
            (number(balance.exported), out, Some(exported)),
            (" = ".into(), quiet, None),
            (number(balance.net()), if balance.net() >= 0.0 { into } else { out }, Some(net)),
        ];
        let (mut x, mut line) = (0.0, 0);
        let place = |(text, color, info): (String, Color, Option<String>)| {
            let w = text_width(&text, FONT, false) + SPACE * text.chars().count() as f32;
            if x > 0.0 && x + w > room {
                (x, line) = (0.0, line + 1);
            }
            let term = Term { text, color, x, line, w, info };
            x += w;
            term
        };
        all.into_iter().map(place).collect()
    }
}

fn text_height(terms: &[Term]) -> f32 {
    TITLE + LINE * (terms.last().map_or(0, |t| t.line) + 1) as f32
}

impl Card for GridBalance {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        1.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let lines = ui.energy_now(card).map_or(TITLE + LINE, |energy| text_height(&ui.balance_terms(&Balance::of(energy), width - LEFT - EDGE)));
        2.0 * EDGE - 1.0 + lines.max(ICON) + BAR + BELOW
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let Some(energy) = ui.energy_or_notice(card, area) else { return };
        let palette = ui.palette;
        let balance = Balance::of(energy);
        let mut canvas = Canvas::default();

        let bar = area.h - BELOW - BAR;
        let room = area.w - LEFT - EDGE;
        let middle = (1.0 + bar) / 2.0;
        canvas.icon(&format::glyph("mdi:transmission-tower"), EDGE + ICON / 2.0, middle, 24.0, rgb(GREY));
        let terms = ui.balance_terms(&balance, room);
        let top = middle - text_height(&terms) / 2.0;
        let title = card["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(format::text(ui.context.store, "energy.balance"));
        canvas.text(&fit(title, 14.0, true, room), LEFT, top + TITLE / 2.0, 14.0, palette.text, true, Align::Left);
        canvas.space(0.1);
        for term in &terms {
            let y = top + TITLE + LINE * (term.line as f32 + 0.5);
            canvas.text(&term.text, LEFT + term.x, y, FONT, term.color, false, Align::Left);
            canvas.space(SPACE);
        }

        let (into, out) = (rgb(GRID_IN), rgb(grid_out(ui.dark)));
        let center = area.w / 2.0;
        let (left, right, r) = (EDGE + 0.5, area.w - EDGE - 0.5, ROUND - 0.5);
        let (upper, lower) = (bar + 0.5, bar + BAR - 0.5);
        for (x, inner, sweep, color) in [(left, left + r, 0, out), (right, right - r, 1, into)] {
            let path = format!(
                "M {center:.2} {upper:.2} L {inner:.2} {upper:.2} A {r} {r} 0 0 {sweep} {x:.2} {:.2} L {x:.2} {:.2} A {r} {r} 0 0 {sweep} {inner:.2} {lower:.2} L {center:.2} {lower:.2}",
                upper + r,
                lower - r
            );
            canvas.stroke(path, color.with_alpha(FAINT), 1.0);
        }
        let inner = Rect { x: EDGE + 1.0, y: bar + 1.0, w: area.w - 2.0 * EDGE - 2.0, h: BAR - 2.0 };
        let half = inner.w / 2.0;
        let [exported, imported, net] = balance.shares().map(|s| s * half);
        let mut fill = |from: f32, to: f32, color: Color| {
            if to > from {
                canvas.fill(slice(inner, ROUND - 1.0, from, to), color);
            }
        };
        fill(half - exported, half, out.with_alpha(FAINT));
        fill(half, half + imported, into.with_alpha(FAINT));
        let net = if balance.net() >= 0.0 { (half, half + net, into) } else { (half - net, half, out) };
        fill(net.0, net.1, net.2);
        canvas.fill(format!("M {:.2} {:.2} h 2 v {:.2} h -2 Z", center - 1.0, bar - OUT, BAR - 2.0 + 2.0 * OUT), palette.text);
        ui.canvas(area, canvas, true, 0.0, quiet());

        let says = |text: &String| Tip { place: Place::Free, marks: Canvas::default(), lines: vec![Line::plain(text.clone())] };
        let infos = ui.balance_infos(&balance);
        let chart = key(card, 0);
        let tip = ui.probed(&chart).and_then(|(x, _)| {
            // The difference is on top of the others.
            let parts = [(net.0, net.1, 2), (half - exported, half, 0), (half, half + imported, 1)];
            parts.iter().find(|p| x >= p.0 && x < p.1).map(|p| says(&infos[p.2]))
        });
        ui.probe(&chart, Rect { x: area.x + inner.x, y: area.y + inner.y, ..inner }, tip);
        let chart = key(card, 1);
        let tip = ui.probed(&chart).and_then(|(x, y)| {
            let line = (y / LINE).max(0.0) as usize;
            terms.iter().find(|t| t.line == line && x >= t.x && x < t.x + t.w)?.info.as_ref().map(says)
        });
        let equation = Rect { x: area.x + LEFT, y: area.y + top + TITLE, w: room, h: text_height(&terms) - TITLE };
        ui.probe(&chart, equation, tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::energy_cards::tests::{store, texts, view};
    use serde_json::json;

    #[test]
    fn shows_the_difference() {
        let (store, now) = store();
        let view = view(&store, now, json!({"type": "energy-grid-balance"}));
        assert_eq!(texts(&view)[1..], ["Grid energy balance", "3 kWh", " - ", "0.5 kWh", " = ", "2.5 kWh"]);
    }

    #[test]
    fn the_larger_one_fills_its_half() {
        assert_eq!(Balance { imported: 1.0, exported: 4.0 }.shares(), [1.0, 0.25, 0.75]);
        assert_eq!(Balance { imported: 0.0, exported: 0.0 }.shares(), [0.0; 3]);
    }

    #[test]
    fn numbers_break_into_lines() {
        let (store, now) = store();
        let ui = Builder::new(&store, 400.0, true, now);
        let balance = Balance { imported: 10.01, exported: 18.91 };
        let lines = |room| ui.balance_terms(&balance, room).iter().map(|t| t.line).collect::<Vec<_>>();
        assert_eq!((lines(383.0), lines(150.7)), (vec![0; 5], vec![0, 0, 0, 0, 1]));
        assert_eq!(ui.balance_infos(&balance)[2], "Net energy exported: 8.9 kWh");
        assert_eq!((ui.balance_number(0.004), ui.balance_number(0.0)), ("0.004".into(), "0".into()));
    }
}
