//! The distribution card: the shares of several entities in their sum, as a bar
//! with a legend.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, arc, block, rgb, text_width, wrap};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, Builder, ROW, TITLE, as_config, flag, none};
use crate::chart_touch::{Key, key};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::history::COLORS;
use crate::store::domain;
use serde_json::Value;
use slint::Color;
use std::fmt::Write;

/// Border and padding.
const EDGE: f32 = 17.0;
const BAR: f32 = 12.0;
const ROUND: f32 = 4.0;
/// Between the entries of the legend and its rows, and above it.
const SPACE: f32 = 12.0;
const FONT: f32 = 12.0;
const LINE: f32 = 19.2;
/// Height of a row with the button for more.
const HIGH: f32 = 24.3;
const CHIP: f32 = 24.0;
const CHIP_FONT: f32 = 12.25;
const BULLET: f32 = 12.0;
/// Before the name, and before the value.
const INDENT: f32 = 16.0;
const ASIDE: f32 = 8.0;
/// A legend has two rows, and three if it is narrow.
const ROWS: usize = 2;
const NARROW: f32 = 450.0;
const TEXT: f32 = 14.0;
const TEXT_LINE: f32 = 22.4;
/// Stands among the hidden entries for the button that shows all of the legend.
const MORE: &str = "";

pub(crate) struct Distribution;

struct Part {
    entity: String,
    name: String,
    /// As it is shown, or nothing for an entity that does not exist.
    text: String,
    /// In the basic unit, if it is more than nothing.
    value: Option<f64>,
    color: Color,
    hidden: bool,
}

/// What the card shows.
enum Content {
    /// Why it cannot be shown.
    Problem(String),
    /// There are no entities yet.
    Empty,
    Parts(Vec<Part>),
}

/// The legend as it is laid out.
struct Legend {
    entries: Vec<Entry>,
    /// Place and text of the button, and whether all is shown.
    more: Option<(Rect, String, bool)>,
    height: f32,
}

struct Entry {
    /// Which part it is about.
    part: usize,
    lines: Vec<String>,
    place: Rect,
}

/// What a unit with a prefix, such as kW, is worth in its basic unit.
fn factor(unit: Option<&str>) -> f64 {
    let mut letters = unit.unwrap_or("").chars();
    let (Some(prefix), Some(_)) = (letters.next(), letters.next()) else { return 1.0 };
    match prefix {
        'T' => 1e12,
        'G' => 1e9,
        'M' => 1e6,
        'k' => 1e3,
        'm' => 1e-3,
        '\u{b5}' | '\u{3bc}' => 1e-6,
        _ => 1.0,
    }
}

/// How many entries fit in the rows, with room for the button after them unless
/// all of them fit.
fn fitting(widths: &[f32], more: f32, width: f32, rows: usize) -> usize {
    let fits = |end: f32, w: f32| end == 0.0 || end + SPACE + w <= width;
    let (mut row, mut end, mut fit) = (1, 0.0, 0);
    for (index, w) in widths.iter().enumerate() {
        if row < rows || fits(end, more) {
            fit = index;
        }
        if fits(end, *w) {
            end += if end == 0.0 { *w } else { SPACE + w };
        } else {
            row += 1;
            end = *w;
        }
        if row > rows {
            return fit;
        }
    }
    widths.len()
}

/// The part of the bar from `from` to `to`. The bar has round corners.
fn slice(bar: Rect, from: f32, to: f32) -> String {
    // How far the upper and the lower edge are away from the bar at a place.
    let inset = |x: f32| {
        let aside = (ROUND - x).max(x - (bar.w - ROUND)).clamp(0.0, ROUND);
        ROUND - (ROUND * ROUND - aside * aside).sqrt()
    };
    let steps = (0..=8).map(|i| i as f32 * ROUND / 8.0);
    let corners = steps.clone().chain(steps.map(|x| bar.w - ROUND + x));
    let places: Vec<f32> = std::iter::once(from).chain(corners.filter(|x| *x > from && *x < to)).chain([to]).collect();
    let mut out = String::new();
    for x in &places {
        let _ = write!(out, "{} {:.2} {:.2} ", if out.is_empty() { 'M' } else { 'L' }, bar.x + x, bar.y + inset(*x));
    }
    for x in places.iter().rev() {
        let _ = write!(out, "L {:.2} {:.2} ", bar.x + x, bar.y + bar.h - inset(*x));
    }
    out + "Z"
}

fn top(card: &Value) -> f32 {
    if card["title"].as_str().is_some_and(|t| !t.is_empty()) { TITLE - 7.0 } else { 1.0 }
}

/// Height of a text of this many lines instead of the bar.
fn text_height(lines: usize) -> f32 {
    32.0 + lines as f32 * TEXT_LINE
}

fn notice_height(problem: &str, w: f32) -> f32 {
    ROW.max(wrap(problem, TEXT, (w - 54.0).max(1.0)).len() as f32 * 16.4 + 16.0)
}

impl Builder<'_> {
    fn shares(&self, card: &Value, chart: &Key) -> Content {
        let store = self.context.store;
        let entries = match &card["entities"] {
            Value::Array(list) => list.as_slice(),
            Value::Null => &[],
            _ => return Content::Problem("Entities need to be an array".into()),
        };
        if entries.is_empty() {
            return Content::Empty;
        }
        let entries: Vec<Value> = entries.iter().map(as_config).collect();
        let id = |entry: &Value| entry["entity"].as_str().unwrap_or("").to_string();
        if let Some(position) = entries.iter().position(|e| !id(e).contains('.')) {
            return Content::Problem(format!("Invalid entity ID at position {position}: {}", id(&entries[position])));
        }

        let (mut domains, mut classes) = (vec![], vec![]);
        let mut parts = vec![];
        for (index, entry) in entries.iter().enumerate() {
            let id = id(entry);
            let found = store.get(&id);
            if let Some(entity) = found {
                let class = entity.attr_str("device_class").filter(|c| !c.is_empty()).unwrap_or("none");
                for (list, one) in [(&mut domains, domain(&entity.id)), (&mut classes, class)] {
                    if !list.contains(&one) {
                        list.push(one);
                    }
                }
            }
            let color = entry["color"].as_str().filter(|c| !c.is_empty()).and_then(|c| self.any_color(c));
            parts.push(Part {
                name: found.map_or_else(|| id.clone(), |e| format::name(e, &entry["name"])),
                text: found.map(|e| format::state(store, e)).unwrap_or_default(),
                value: found.and_then(|e| {
                    let value = e.state.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)?;
                    Some(value * factor(e.attr_str("unit_of_measurement")))
                }),
                color: color.unwrap_or_else(|| rgb(COLORS[index % COLORS.len()])),
                hidden: self.is_hidden(chart, &id),
                entity: id,
            });
        }
        if domains.is_empty() {
            return Content::Problem(format!("{}: {}", format::text(store, "not_found"), parts[0].entity));
        }
        for (list, key) in [(domains, "distribution.domains"), (classes, "distribution.classes")] {
            if list.len() > 1 {
                return Content::Problem(format!("{} {}", format::text(store, key), list.join(", ")));
            }
        }
        Content::Parts(parts)
    }

    /// The legend in rows from the upper left corner.
    fn distribution_legend(&self, card: &Value, chart: &Key, parts: &[Part], width: f32) -> Legend {
        let store = self.context.store;
        let value = |part: &Part| if part.text.is_empty() { 0.0 } else { ASIDE + text_width(&part.text, FONT, false) };
        // A name that is too long for a row breaks into lines.
        let widths: Vec<f32> = parts.iter().map(|p| (INDENT + text_width(&p.name, FONT, false) + value(p)).min(width)).collect();
        let button = |text: &str| ASIDE + text_width(text, CHIP_FONT, true) + 4.0 + 18.0 + ASIDE;
        let more = |count: usize| format!("{} ({count})", format::text(store, "legend.more"));
        let rows = if width < NARROW { ROWS + 1 } else { ROWS };
        // The button is as wide as it will be.
        let first = fitting(&widths, button(&more(parts.len())), width, rows);
        let fit = fitting(&widths, button(&more(parts.len() - first)), width, rows);

        let all = flag(&card["expand_legend"], false) != self.is_hidden(chart, MORE);
        let shown = if all { parts.len() } else { fit };
        let mut entries: Vec<Entry> = vec![];
        let (mut x, mut y, mut high) = (0.0, 0.0, 0.0f32);
        // The entries of a row are as high as its highest one.
        let mut put = |w: f32, h: f32| {
            if x > 0.0 && x + w > width + 0.05 {
                (x, y, high) = (0.0, y + high + SPACE, 0.0);
            }
            let place = Rect { x, y, w, h };
            x += w + SPACE;
            high = high.max(h);
            (place, y + high)
        };
        let mut height = 0.0;
        for (part, w) in widths.iter().enumerate().take(shown) {
            let room = w - INDENT - value(&parts[part]) + 0.05;
            let mut lines = wrap(&parts[part].name, FONT, room.max(1.0));
            lines.truncate(4);
            let (place, end) = put(*w, lines.len().max(1) as f32 * LINE);
            entries.push(Entry { part, lines, place });
            height = end;
        }
        let more = (fit < parts.len()).then(|| {
            let text = if all { format::text(store, "legend.less").to_string() } else { more(parts.len() - fit) };
            let (place, end) = put(button(&text), HIGH);
            height = end;
            (place, text, all)
        });
        for index in 0..entries.len() {
            let row = |e: &&Entry| e.place.y == entries[index].place.y;
            let button = more.as_ref().map(|(place, ..)| place).filter(|p| p.y == entries[index].place.y);
            let high = entries.iter().filter(row).map(|e| e.place.h).chain(button.map(|p| p.h)).fold(0.0, f32::max);
            entries[index].place.h = high;
        }
        Legend { entries, more, height }
    }

    /// Lines of the text that is there when no entity has a value.
    fn no_data(&self, width: f32) -> Vec<String> {
        wrap(format::text(self.context.store, "distribution.no_data"), TEXT, width)
    }

    fn no_entities(&self, width: f32) -> Vec<String> {
        wrap(format::text(self.context.store, "distribution.empty"), TEXT, width)
    }

    /// From the content to the legend.
    fn above_legend(&self, parts: &[Part], width: f32) -> f32 {
        16.0 + SPACE + if parts.iter().any(|p| p.value.is_some()) { 2.0 + BAR } else { text_height(self.no_data(width).len()) }
    }
}

impl Card for Distribution {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { min_columns: 3, ..Default::default() }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let inner = (width - 2.0 * EDGE).max(1.0);
        let chart = key(card, 0);
        match ui.shares(card, &chart) {
            Content::Problem(problem) => notice_height(&problem, width),
            Content::Empty => top(card) + 16.0 + 56.0 + text_height(ui.no_entities(inner).len()) + EDGE,
            Content::Parts(parts) => {
                let legend = ui.distribution_legend(card, &chart, &parts, inner);
                top(card) + ui.above_legend(&parts, inner) + legend.height + EDGE
            }
        }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let palette = ui.palette;
        let chart = key(card, 0);
        let inner = (area.w - 2.0 * EDGE).max(1.0);
        let start = top(card);
        let content = match ui.shares(card, &chart) {
            Content::Problem(problem) => return ui.notice(area, &problem),
            content => content,
        };
        let mut canvas = Canvas::default();
        if start > 1.0 {
            let title = crate::canvas::fit(card["title"].as_str().unwrap_or(""), 24.0, false, inner);
            canvas.text(&title, EDGE, 35.4, 24.0, palette.text, false, Align::Left);
            canvas.space(-0.29);
        }
        let quiet = Actions { tap: none(), hold: none(), ..Default::default() };
        let centered = |canvas: &mut Canvas, lines: &[String], y: f32| {
            for (index, line) in lines.iter().enumerate() {
                let y = y + (index as f32 + 0.5) * TEXT_LINE;
                canvas.text(line, area.w / 2.0, y, TEXT, palette.secondary, false, Align::Center);
            }
        };
        let Content::Parts(parts) = content else {
            let y = start + 32.0;
            canvas.icon(&format::glyph("mdi:chart-box"), area.w / 2.0, y + 24.0, 48.0, palette.secondary.with_alpha(0.3));
            centered(&mut canvas, &ui.no_entities(inner), y + 56.0);
            return ui.canvas(area, canvas, true, 0.0, quiet);
        };

        if parts.iter().any(|p| p.value.is_some()) {
            let bar = Rect { x: EDGE, y: start + 18.0, w: inner, h: BAR };
            canvas.fill(slice(bar, 0.0, bar.w), palette.popover_head);
            let shown = || parts.iter().filter(|p| !p.hidden).filter_map(|p| Some((p, p.value?)));
            let sum: f64 = shown().map(|(_, value)| value).sum();
            let mut before = 0.0;
            for (part, value) in shown() {
                let from = (before / sum) as f32 * bar.w;
                before += value;
                let to = ((before / sum) as f32 * bar.w).min(bar.w);
                // The next one covers the end, so that nothing shines through between them.
                canvas.fill(slice(bar, from, (to + 1.0).min(bar.w)), part.color);
                // It is easier to touch than it looks.
                let touch = Rect { x: bar.x + from, y: bar.y - 10.0, w: to - from, h: bar.h + 16.0 };
                canvas.hit(touch, -1.0, Press::Details(part.entity.clone()));
            }
        } else {
            centered(&mut canvas, &ui.no_data(inner), start + 32.0);
        }

        let legend = ui.distribution_legend(card, &chart, &parts, inner);
        let (left, y) = (EDGE, start + ui.above_legend(&parts, inner));
        for Entry { part, lines, place } in &legend.entries {
            let part = &parts[*part];
            let faint = |color: Color| if part.hidden || part.value.is_none() { color.with_alpha(0.5) } else { color };
            let (x, middle) = (left + place.x, y + place.y + place.h / 2.0);
            canvas.fill(arc(x + BULLET / 2.0, middle, BULLET / 2.0, 0.0, 360.0), faint(part.color));
            let mut widest = 0.0f32;
            for (index, line) in lines.iter().enumerate() {
                let at = middle + (index as f32 - (lines.len() - 1) as f32 / 2.0) * LINE;
                let w = canvas.text(line, x + INDENT, at, FONT, faint(palette.text), false, Align::Left);
                widest = widest.max(w);
                if part.hidden {
                    canvas.stroke(format!("M {:.2} {:.2} h {w:.2}", x + INDENT, at.round() + 0.5), faint(palette.text), 1.0);
                }
            }
            let value = text_width(&part.text, FONT, false);
            canvas.text(&part.text, x + place.w - value, middle, FONT, faint(palette.secondary), false, Align::Left);
            if part.value.is_some() {
                let touch = Rect { x: x - 5.0, y: y + place.y - 5.0, w: place.w + 10.0, h: place.h + 10.0 };
                canvas.hit(touch, 8.0, Press::Hide { chart: chart.clone(), id: part.entity.clone() });
            }
        }
        if let Some((place, text, all)) = &legend.more {
            let place = Rect { x: left + place.x, y: y + place.y + (place.h - CHIP) / 2.0, w: place.w, h: CHIP };
            let middle = place.y + CHIP / 2.0;
            canvas.fill(block(place.x, place.y, place.w, place.h, CHIP / 2.0, CHIP / 2.0), rgb(if ui.dark { 0x393939 } else { 0xdedede }));
            canvas.text(text, place.x + ASIDE, middle, CHIP_FONT, palette.text, true, Align::Left);
            let icon = if *all { "mdi:chevron-up" } else { "mdi:chevron-down" };
            canvas.icon(&format::glyph(icon), place.x + place.w - ASIDE - 9.0, middle, 18.0, palette.text);
            canvas.hit(Rect { y: place.y - 5.0, h: CHIP + 10.0, ..place }, 12.0, Press::Hide { chart: chart.clone(), id: MORE.into() });
        }
        ui.canvas(area, canvas, true, 0.0, quiet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;
    use serde_json::json;
    use slint::Model;

    fn store(language: &str) -> Store {
        let mut store = Store::new(language);
        let watt = |state: &str, name: &str, unit: &str| json!({"s": state, "a": {"friendly_name": name, "unit_of_measurement": unit, "device_class": "power"}});
        store.apply_states(&json!({"a": {
            "sensor.a": watt("250", "Fridge", "W"), "sensor.b": watt("0.75", "Oven", "kW"), "sensor.c": watt("0", "Dryer", "W"),
            "sensor.d": watt("unavailable", "Broken", "W"), "sensor.e": watt("-5", "Export", "W"),
            "sensor.warm": {"s": "20", "a": {"device_class": "temperature"}}, "input_number.n": {"s": "1", "a": {}}, "sensor.plain": {"s": "1", "a": {}},
        }}));
        store
    }

    fn view(store: &Store, width: f32, card: &Value) -> View {
        Builder::new(store, width, true, 0.0).view(&json!({"type": "panel", "cards": [card]}))
    }

    fn texts(view: &View) -> Vec<String> {
        view.items[0].labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect()
    }

    /// Widths of the coloured parts, without the pixel below the next one.
    fn bar(view: &View) -> Vec<(Color, f32, f32)> {
        let presses = view.actions[0].presses.iter().zip(view.items[0].hits.iter());
        let touches: Vec<_> = presses.filter(|(p, _)| matches!(p, Press::Details(_))).map(|(_, hit)| (hit.x, hit.w)).collect();
        let colors = view.items[0].shapes.iter().skip(1).map(|s| s.fill);
        colors.zip(touches).map(|(color, (x, w))| (color, x, w)).collect()
    }

    #[test]
    fn shares_the_bar_by_value_in_the_basic_unit() {
        let store = store("en");
        let card = json!({"type": "distribution", "entities": ["sensor.a", {"entity": "sensor.b", "name": "Stove", "color": "red"}, "sensor.c", "sensor.d", "sensor.e", "sensor.gone"]});
        let view = view(&store, 832.0, &card);
        assert_eq!(texts(&view), ["Fridge", "250 W", "Stove", "0.75 kW", "Dryer", "0 W", "Broken", "Unavailable", "Export", "-5 W", "sensor.gone", ""]);
        let bar = bar(&view);
        assert_eq!(bar.len(), 2);
        assert_eq!((bar[0].0, bar[0].1, bar[0].2.round()), (rgb(COLORS[0]), EDGE, 200.0));
        assert_eq!((bar[1].0, bar[1].1.round(), bar[1].2.round()), (rgb(0xf44336), 217.0, 600.0));
        // Only those with a value can be hidden.
        let hides = view.actions[0].presses.iter().filter(|p| matches!(p, Press::Hide { .. })).count();
        assert_eq!(hides, 2);
    }

    #[test]
    fn units_with_a_prefix() {
        let all = [Some("kWh"), Some("MW"), Some("mA"), Some("\u{b5}g"), Some("W"), Some("m"), Some("°C"), Some(""), None].map(factor);
        assert_eq!(all, [1e3, 1e6, 1e-3, 1e-6, 1.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn hidden_entries_leave_the_bar_to_the_others() {
        let mut store = store("en");
        let card = json!({"type": "distribution", "entities": ["sensor.a", "sensor.b"]});
        let hide = |store: &mut Store, id: &str| crate::chart_touch::toggle(store.hidden.entry(key(&card, 0)).or_default(), id);
        hide(&mut store, "sensor.b");
        let one = view(&store, 832.0, &card);
        assert_eq!(bar(&one).iter().map(|p| p.2).collect::<Vec<_>>(), [800.0]);
        // The names stay, and the line through one is the only stroke.
        assert_eq!(texts(&one).len(), 4);
        assert_eq!(one.items[0].shapes.iter().filter(|s| s.stroke_width > 0.0).count(), 1);
        hide(&mut store, "sensor.a");
        assert_eq!(bar(&view(&store, 832.0, &card)), []);
        hide(&mut store, "sensor.b");
        assert_eq!(bar(&view(&store, 832.0, &card)).len(), 1);
    }

    #[test]
    fn a_long_legend_opens() {
        let mut store = store("de");
        let entities: Vec<&str> = ["sensor.a", "sensor.b"].into_iter().cycle().take(12).collect();
        let mut card = json!({"type": "distribution", "entities": entities});
        let last = |view: &View| texts(view).last().cloned().unwrap();
        let few = view(&store, 300.0, &card);
        assert_eq!(last(&few), "Mehr (7)");
        assert_eq!(texts(&few).len(), 5 * 2 + 1);
        crate::chart_touch::toggle(store.hidden.entry(key(&card, 0)).or_default(), MORE);
        let all = view(&store, 300.0, &card);
        assert_eq!(last(&all), "Weniger");
        assert_eq!(texts(&all).len(), 12 * 2 + 1);
        card["expand_legend"] = true.into();
        assert_eq!(last(&view(&store, 300.0, &card)), "Weniger");
        // There is nothing to open if all of it fits.
        card["entities"] = json!(["sensor.a"]);
        assert_eq!(last(&view(&store, 300.0, &card)), "250 W");
    }

    #[test]
    fn fits_entries_like_the_original() {
        assert_eq!(fitting(&[100.0, 100.0, 100.0, 100.0], 50.0, 212.0, 2), 4);
        assert_eq!(fitting(&[100.0; 5], 50.0, 212.0, 2), 3);
        assert_eq!(fitting(&[100.0; 5], 50.0, 100.0, 3), 2);
        assert_eq!(fitting(&[], 50.0, 100.0, 3), 0);
    }

    #[test]
    fn heights_like_the_original() {
        let store = store("en");
        let height = |card: Value, w: f32| (Distribution.height(&mut Builder::new(&store, w, true, 0.0), &card, w) * 10.0).round() / 10.0;
        assert_eq!(height(json!({"entities": ["sensor.a", "sensor.b"]}), 457.3), 79.2);
        assert_eq!(height(json!({"title": "A", "entities": ["sensor.a", "sensor.b"]}), 457.3), 144.0);
        assert_eq!(height(json!({"title": "A", "entities": ["sensor.c", "sensor.e"]}), 457.3), 184.4);
        assert_eq!(height(json!({}), 457.3), 144.4);
    }

    #[test]
    fn says_why_there_is_no_bar() {
        let store = store("en");
        let shown = |entities: Value| {
            let view = view(&store, 500.0, &json!({"type": "distribution", "entities": entities}));
            let text = view.items[0].primary.to_string();
            if text.is_empty() { texts(&view).join(" ") } else { text }
        };
        assert_eq!(shown(json!(["sensor.a", "sensor.warm"])), "All entities must have the same device class. Found: power, temperature");
        assert_eq!(shown(json!(["sensor.a", "sensor.plain"])), "All entities must have the same device class. Found: power, none");
        assert_eq!(shown(json!(["sensor.plain", "input_number.n"])), "All entities must be from the same domain. Found: sensor, input_number");
        assert_eq!(shown(json!(["sensor.gone"])), "Entity not found: sensor.gone");
        assert_eq!(shown(json!(["wrong"])), "Invalid entity ID at position 0: wrong");
        assert_eq!(shown(json!([])), "Add entities to display in the distribution chart");
        assert!(shown(json!(["sensor.c"])).starts_with("No data to display."));
    }

    #[test]
    fn a_long_name_breaks_into_lines() {
        let store = store("en");
        let card = json!({"type": "distribution", "entities": [{"entity": "sensor.a", "name": "A very long name of a fridge in the cellar"}]});
        let view = view(&store, 200.0, &card);
        assert!(texts(&view).len() > 2);
        assert!(view.items[0].labels.iter().all(|l| l.x + text_width(&l.text, l.size, false) <= view.items[0].w - EDGE + 0.1));
    }

    #[test]
    fn slices_keep_the_round_corners() {
        let bar = Rect { x: 0.0, y: 0.0, w: 100.0, h: BAR };
        assert_eq!(slice(bar, 10.0, 20.0), "M 10.00 0.00 L 20.00 0.00 L 20.00 12.00 L 10.00 12.00 Z");
        assert!(slice(bar, 0.0, 20.0).starts_with("M 0.00 4.00 L 0.50"));
        assert!(slice(bar, 99.0, 100.0).contains("L 100.00 4.00 L 100.00 8.00"));
    }
}
