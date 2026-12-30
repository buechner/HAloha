//! The types of views: where the cards, the heading and the badges of a view go.

use crate::badges::Rows;
use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::cards::{BORDER, Builder, GAP, ROW, Strip, View, as_config, cards, grid_size, kind};
use crate::{color, format};
use crate::features::Press;
use crate::grid::{self, Cell, Rect};
use crate::picture_cards::silent;
use serde_json::Value;
use slint::Color;

/// Beside the columns of a masonry view and of a view with a sidebar.
const VIEW_MARGIN: f32 = 4.0;
/// Between two rows of sections, and around all of them.
const ROW_GAP: f32 = 24.0;
/// Around a section with a background.
const PADDING: f32 = 8.0;
/// Widest heading of a view.
const HEADING: f32 = 700.0;
/// Buttons that switch between the sections and the sidebar, and the space around them.
const SWITCH: f32 = 56.0;
const SWITCH_GAP: f32 = 12.0;


fn has_background(section: &Value) -> bool {
    section["background"] == true || section["background"].is_object()
}

fn span(section: &Value) -> usize {
    section["column_span"].as_u64().unwrap_or(1).max(1) as usize
}

fn text<'a>(config: &'a Value, key: &str) -> &'a str {
    config[key].as_str().unwrap_or("")
}

/// Sections without a background that stand beside one with a background get
/// the same space above and below.
fn aligned(sections: &[&Value], columns: usize) -> Vec<bool> {
    let mut out = vec![false; sections.len()];
    if columns < 2 {
        return out;
    }
    let (mut first, mut used) = (0, 0);
    let mut close = |row: std::ops::Range<usize>| {
        if sections[row.clone()].iter().any(|s| has_background(s)) {
            row.for_each(|i| out[i] = !has_background(sections[i]));
        }
    };
    for (index, section) in sections.iter().enumerate() {
        let span = span(section).min(columns);
        if used + span > columns {
            close(first..index);
            (first, used) = (index, 0);
        }
        used += span;
    }
    close(first..sections.len());
    out
}

impl Builder<'_> {
    pub fn view(mut self, view: &Value) -> View {
        let width = self.context.width;
        self.ask_for_badges(view);
        let height = if view.get("strategy").is_some() {
            self.notice(
                Rect { x: 8.0, y: 8.0, w: (width - 16.0).max(0.0), h: ROW },
                "This view is generated in the browser and cannot be shown here",
            );
            ROW + 16.0
        } else if kind(view) == "sidebar" {
            self.sidebar(view, width)
        } else if view["sections"].is_array() && kind(view) != "masonry" {
            self.sections(view, width)
        } else if kind(view) == "panel" || view["panel"] == true {
            match cards(view).next() {
                Some(card) => self.panel(card, width),
                None => 0.0,
            }
        } else {
            self.masonry(view, width)
        };
        self.finish(height)
    }

    /// One card that fills the view. It is higher only if its content is.
    fn panel(&mut self, mut card: &Value, w: f32) -> f32 {
        if !self.visible(card) {
            return 0.0;
        }
        while kind(card) == "conditional" {
            card = &card["card"];
        }
        // The cards inside of a stack keep their borders.
        let bare = matches!(kind(card), "heading" | "vertical-stack" | "horizontal-stack" | "grid");
        let edge = if bare { 0.0 } else { BORDER };
        let h = (self.measure(card, w + edge) - edge).max(self.height);
        self.flat = !bare;
        // The place for the border is outside of the view.
        self.place(card, Rect { x: -edge / 2.0, y: -edge / 2.0, w: w + edge, h: h + edge });
        self.flat = false;
        h
    }

    // ----- Sections -----

    fn sections(&mut self, view: &Value, width: f32) -> f32 {
        const MIN: f32 = 320.0;
        let widest = if view["full_width"] == true { f32::INFINITY } else { 500.0 };
        let gap = if width <= 600.0 { 8.0 } else { 32.0 };
        let available = ((width - gap) / (MIN + gap)).floor().max(1.0) as usize;
        let available = available.min(view["max_columns"].as_u64().unwrap_or(4).max(1) as usize);
        self.context.columns = Some(available);
        let sections = self.shown_sections(view);
        let sidebar = Some(&view["sidebar"]).filter(|s| s.is_object() && self.visible(s));
        let beside = sidebar.is_some() && available > 1;
        let total = sections.iter().map(|s| span(s)).sum::<usize>() + usize::from(sidebar.is_some());
        let limit = available.min(total).max(1);
        let limit = limit as f32 * widest + (limit - 1) as f32 * gap;
        let columns = if sidebar.is_some() { (available.min(total) - 1).max(1) } else { available.min(total).max(1) };
        let tracks = columns + usize::from(beside);
        let inner = (width - 2.0 * gap).min(limit).max(0.0);
        let left = (width - inner) / 2.0;
        let column = (inner - (tracks - 1) as f32 * gap) / tracks as f32;
        let content = column * columns as f32 + gap * (columns - 1) as f32;

        let top = if view["top_margin"] == true { 80.0 } else { 0.0 };
        let footer = self.view_footer(&view["footer"], width, inner);
        let mut y = top;
        y += self.header(view, left, y + ROW_GAP, inner).map_or(0.0, |h| h + ROW_GAP);
        y += ROW_GAP;

        // On a narrow screen, a sidebar with two names can be switched to.
        let names = sidebar.filter(|s| !beside && text(s, "content_label") != "" && text(s, "sidebar_label") != "");
        let side = self.context.store.side;
        let bottom = if names.is_some() { SWITCH + SWITCH_GAP } else { 0.0 };
        let mut end = y;
        if names.is_none() || !side {
            let margins = aligned(&sections, columns);
            let dense = view["dense_section_placement"] == true;
            let cells: Vec<Cell> = sections
                .iter()
                .zip(&margins)
                .map(|(section, margin)| {
                    let columns = span(section).min(columns);
                    let w = column * columns as f32 + gap * (columns - 1) as f32;
                    Cell {
                        columns,
                        rows: section["row_span"].as_u64().unwrap_or(1).max(1) as usize,
                        height: self.framed(section, 0.0, 0.0, w, columns, false) + if *margin { 2.0 * PADDING } else { 0.0 },
                    }
                })
                .collect();
            let (rects, height) = grid::place_flow(&cells, columns, content, gap, ROW_GAP, dense);
            for (((section, rect), cell), margin) in sections.iter().zip(rects).zip(&cells).zip(margins) {
                let top = y + rect.y + if margin { PADDING } else { 0.0 };
                self.framed(section, left + rect.x, top, rect.w, cell.columns, true);
            }
            end = y + height + bottom;
        }
        if let Some(sidebar) = sidebar.filter(|_| names.is_none() || side) {
            let (x, mut at) = match (beside, names) {
                (true, _) => (left + content + gap, y),
                (false, Some(_)) => (left, y),
                (false, None) => {
                    // Both share the space that the page does not need.
                    let sections = self.shown_sections(sidebar);
                    let own: f32 = sections.iter().map(|s| self.framed(s, 0.0, 0.0, column, 1, false) + ROW_GAP).sum();
                    let free = self.height + top - end - own - ROW_GAP - footer;
                    (left, end + ROW_GAP + free.max(0.0) / 2.0)
                }
            };
            for (index, section) in self.shown_sections(sidebar).into_iter().enumerate() {
                at += if index > 0 { ROW_GAP } else { 0.0 };
                at += self.framed(section, x, at, column, 1, true);
            }
            end = end.max(at + bottom);
        }
        end += ROW_GAP;
        if let Some(names) = names {
            self.side_switch(names, width, side);
        }
        end + footer
    }

    fn shown_sections<'c>(&self, config: &'c Value) -> Vec<&'c Value> {
        let sections = config["sections"].as_array().into_iter().flatten();
        sections.filter(|s| self.visible(s)).filter(|s| cards(s).any(|c| self.visible(c))).collect()
    }

    /// A section with its background, if it has one. Returns its height.
    fn framed(&mut self, section: &Value, x: f32, y: f32, width: f32, span: usize, draw: bool) -> f32 {
        if !has_background(section) {
            return self.section(section, x, y, width, span, draw);
        }
        let inner = width - 2.0 * PADDING;
        let h = self.section(section, 0.0, 0.0, inner, span, false) + 2.0 * PADDING;
        if draw {
            let look = &section["background"];
            let opacity = look["opacity"].as_f64().unwrap_or(50.0) as f32 / 100.0;
            let color = look["color"].as_str().and_then(|name| self.any_color(name));
            let color = color.unwrap_or(self.palette.popover_head);
            let mut canvas = Canvas::default();
            canvas.fill(block(0.0, 0.0, width, h, 16.0, 16.0), color.with_alpha(opacity.clamp(0.0, 1.0)));
            self.canvas(Rect { x, y, w: width, h }, canvas, false, 0.0, silent());
            self.section(section, x + PADDING, y + PADDING, inner, span, true);
        }
        h
    }

    /// Lays out one section on its 12-column grid and returns its height.
    fn section(&mut self, section: &Value, x: f32, y: f32, width: f32, span: usize, draw: bool) -> f32 {
        let total = 12 * span;
        let track = (width - GAP * (total - 1) as f32) / total as f32;
        self.in_grid = true;
        let cards: Vec<&Value> = cards(section).filter(|c| self.visible(c)).collect();
        let cells: Vec<Cell> = cards
            .iter()
            .map(|card| {
                let (columns, rows) = grid_size(card);
                let columns = columns.unwrap_or(total).min(total);
                let w = track * columns as f32 + GAP * (columns - 1) as f32;
                match rows {
                    Some(rows) => Cell { columns, rows, height: rows as f32 * (ROW + GAP) - GAP },
                    None => Cell { columns, rows: 1, height: self.measure(card, w) },
                }
            })
            .collect();
        let (rects, height) = grid::place(&cells, total, width, GAP, GAP);
        if draw {
            for ((card, rect), cell) in cards.iter().zip(rects).zip(&cells) {
                // A card with a fixed number of rows does not stretch.
                let h = if grid_size(card).1.is_some() { cell.height } else { rect.h };
                self.in_cell(card, Rect { x: x + rect.x, y: y + rect.y, w: rect.w, h });
            }
        }
        self.in_grid = false;
        height
    }

    /// Places a card as those of a section, some of which then have fixed heights.
    fn in_cell(&mut self, card: &Value, area: Rect) {
        self.in_section = matches!(kind(card), "tile" | "sensor" | "entity" | "area" | "shortcut" | "alert" | "custom:mushroom-template-card");
        self.place(card, area);
        self.in_section = false;
    }

    // ----- Heading and footer -----

    /// The heading of a view with its card and its badges, and its height. A
    /// view that has neither has none.
    fn header(&mut self, view: &Value, left: f32, y: f32, width: f32) -> Option<f32> {
        let config = &view["header"];
        let card = &config["card"];
        let has_card = card.is_object();
        let layout = config["layout"].as_str().unwrap_or("center");
        // Card and badges beside each other.
        let beside = layout == "responsive" && has_card && self.context.width >= 768.0;
        let align = if beside { 1.0 } else if layout == "center" { 0.5 } else { 0.0 };
        let wrap = beside || config["badges_wrap"] != "scroll";
        let on_top = config["badges_position"] == "top";
        let any_badges = view["badges"].as_array().is_some_and(|b| !b.is_empty());
        let shown = has_card && self.visible(card);

        let half = if beside && any_badges { (width - GAP) / 2.0 } else { width };
        let card_w = half.min(HEADING);
        let rest = if beside && shown { width - card_w - GAP } else { width };
        let rows = self.badge_rows(view, rest, align, wrap);
        if !has_card && rows.is_none() {
            return None;
        }
        self.align = if layout == "center" { 0.5 } else { 0.0 };
        // At least one line of a title.
        let card_h = if shown { self.measure(card, card_w).max(28.0) } else { 0.0 };
        let badges_h = rows.as_ref().map_or(0.0, |r| r.height);
        let (card_y, badges_y, height) = if beside {
            let height = card_h.max(badges_h);
            if on_top { (0.0, 0.0, height) } else { (height - card_h, height - badges_h, height) }
        } else {
            // The gap stays while all badges are hidden.
            let gap = if shown && any_badges { 16.0 } else { 0.0 };
            if on_top { (badges_h + gap, 0.0, badges_h + gap + card_h) } else { (0.0, card_h + gap, card_h + gap + badges_h) }
        };
        if shown {
            let x = left + if layout == "center" { (width - card_w) / 2.0 } else { 0.0 };
            self.place(card, Rect { x, y: y + card_y, w: card_w, h: card_h });
        }
        self.align = 0.0;
        if let Some(rows) = rows {
            let area = Rect { x: left + width - rest, y: y + badges_y, w: rest, h: badges_h };
            self.header_badges(rows, area, align, wrap);
        }
        Some(height)
    }

    fn header_badges(&mut self, rows: Rows, area: Rect, align: f32, wrap: bool) {
        if wrap {
            return self.draw_badges(rows, area.x, area.y);
        }
        let width = rows.width;
        if width <= area.w {
            return self.draw_badges(rows, area.x + (area.w - width) * align, area.y);
        }
        let first = self.items.len();
        self.draw_badges(rows, 0.0, 0.0);
        self.strip = Some(Strip { area, width, items: self.items.split_off(first), actions: self.actions.split_off(first) });
    }

    /// Keeps what was drawn since `items` and `above` at its place while the page scrolls.
    fn pin(&mut self, items: usize, above: usize) {
        let drawn: Vec<_> = self.items.drain(items..).zip(self.actions.drain(items..)).collect();
        self.above.splice(above..above, drawn);
        for (item, _) in &mut self.above[above..] {
            item.pinned = true;
        }
    }

    /// A drawing that takes the touches for what is behind it.
    fn plate(&mut self, area: Rect, spread: f32, mut canvas: Canvas) {
        let whole = Rect { x: area.x - spread, y: area.y - spread, w: area.w + 2.0 * spread, h: area.h + 2.0 * spread };
        canvas.hit(Rect { x: spread, y: spread, w: area.w, h: area.h }, -1.0, Press::Nothing);
        self.canvas(whole, canvas, false, 0.0, silent());
    }

    /// One card that stays at the bottom of the screen. Returns its height on the page.
    fn view_footer(&mut self, config: &Value, width: f32, inner: f32) -> f32 {
        let card = &config["card"];
        if !card.is_object() || !self.visible(card) {
            return 0.0;
        }
        let limit = config["max_width"].as_f64().filter(|w| *w > 0.0).unwrap_or(600.0) as f32;
        let w = inner.min(limit);
        self.in_grid = true;
        let h = match grid_size(card).1 {
            Some(rows) => rows as f32 * (ROW + GAP) - GAP,
            None => self.measure(card, w),
        };
        let h = if self.height > 0.0 { h.min(self.height / 4.0) } else { h };
        let place = Rect { x: (width - w) / 2.0, y: self.height - ROW_GAP - PADDING - h, w, h };
        let (items, above) = (self.items.len(), self.above.len());
        self.plate(place, SHADOW, shadow(w, h, 12.0, self.dark));
        self.in_cell(card, place);
        self.in_grid = false;
        self.pin(items, above);
        h + 2.0 * PADDING
    }

    /// Two buttons at the bottom of the screen: for the sections and for the sidebar.
    fn side_switch(&mut self, names: &Value, width: f32, side: bool) {
        const PAD: f32 = 6.0;
        let labels = [text(names, "content_label"), text(names, "sidebar_label")];
        let widest = labels.iter().map(|l| text_width(l, 14.0, true)).fold(0.0, f32::max);
        let w = (2.0 * (widest + 12.0) + 3.0 * PAD).max(280.0).min(width * 0.9);
        let area = Rect { x: (width - w) / 2.0, y: self.height - SWITCH_GAP - SWITCH, w, h: SWITCH };
        let (items, above) = (self.items.len(), self.above.len());
        self.plate(area, SHADOW, shadow(w, SWITCH, SWITCH / 2.0, self.dark));
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, w, SWITCH, SWITCH / 2.0, SWITCH / 2.0), self.palette.card);
        let each = (w - 3.0 * PAD) / 2.0;
        let h = SWITCH - 2.0 * PAD;
        for (index, label) in labels.into_iter().enumerate() {
            let x = PAD + index as f32 * (each + PAD);
            let selected = side == (index == 1);
            if selected {
                canvas.fill(block(x, PAD, each, h, h / 2.0, h / 2.0), rgb(color::PRIMARY));
            }
            let ink = if selected { Color::from_rgb_u8(255, 255, 255) } else { self.palette.text };
            let short = fit(label, 14.0, true, each - 12.0);
            canvas.text(&short, x + each / 2.0, SWITCH / 2.0, 14.0, ink, true, Align::Center);
            canvas.hit(Rect { x, y: PAD, w: each, h }, h / 2.0, Press::Side(index == 1));
        }
        self.canvas(area, canvas, false, 0.0, silent());
        self.pin(items, above);
    }

    // ----- Columns -----

    /// The badges above the columns of a view. Returns where the columns start.
    fn top_badges(&mut self, view: &Value) -> f32 {
        match self.badge_rows(view, self.context.width - 16.0, 0.5, true) {
            Some(rows) => {
                let height = rows.height;
                self.draw_badges(rows, 8.0, 8.0);
                height + 12.0
            }
            None => 4.0,
        }
    }

    fn masonry(&mut self, view: &Value, width: f32) -> f32 {
        let cards: Vec<&Value> = cards(view).filter(|c| self.visible(c)).collect();
        let columns = [300.0, 600.0, 900.0, 1200.0].iter().filter(|w| width >= **w).count().max(1);
        let columns = columns.min(cards.len()).max(1);
        let mut sizes = vec![0.0f32; columns];
        let targets: Vec<usize> = cards
            .iter()
            .map(|card| {
                // The first column that is still short, otherwise the shortest one.
                let target = sizes.iter().position(|s| *s < 5.0).unwrap_or_else(|| {
                    (0..columns).min_by(|a, b| sizes[*a].total_cmp(&sizes[*b])).unwrap_or(0)
                });
                sizes[target] += self.card_size(card);
                target
            })
            .collect();
        // Columns that stayed empty are removed, and the others share the space.
        let columns = targets.iter().max().map_or(1, |last| last + 1);
        let limit = if width < 600.0 { 600.0 } else { 500.0 };
        let column = ((width - 2.0 * VIEW_MARGIN) / columns as f32).min(limit);
        let left = (width - column * columns as f32) / 2.0;
        let columns: Vec<(f32, f32)> = (0..columns).map(|c| (left + column * c as f32, column)).collect();
        self.columns(view, cards.into_iter().zip(targets), &columns)
    }

    /// Two columns, of which the right one is narrow. On small screens there is only one.
    fn sidebar(&mut self, view: &Value, width: f32) -> f32 {
        const MAIN: f32 = 1620.0;
        const SIDE: f32 = 380.0;
        let two = width >= 760.0;
        let is_side = |card: &Value| two && card["view_layout"]["position"] == "sidebar";
        let cards: Vec<(&Value, usize)> = cards(view).filter(|c| self.visible(c)).map(|c| (c, usize::from(is_side(c)))).collect();
        let room = width - 2.0 * VIEW_MARGIN;
        // The widths that the cards ask for get two thirds and one third of the free space.
        let wish = |column: usize| cards.iter().filter(|c| c.1 == column).map(|c| self.wish(c.0) + 8.0).fold(0.0, f32::max);
        let (main, side) = (wish(0), wish(1));
        let side = if two { (side + ((room - main - side) / 3.0).max(0.0)).min(SIDE) } else { 0.0 };
        let main = (room - side).min(MAIN);
        let left = (width - main - side) / 2.0;
        self.columns(view, cards.into_iter(), &[(left, main), (left + main, side)])
    }

    /// About the width that a card has if nothing limits it, as a browser finds it.
    fn wish(&self, card: &Value) -> f32 {
        let name = |entry: &Value, medium: bool| {
            let entry = as_config(entry);
            let name = self.entity(&entry["entity"]).map_or_else(|| text(&entry, "name").to_string(), |e| format::name(e, &entry["name"]));
            text_width(&name, 14.0, medium)
        };
        let entries = || card["entities"].as_array().into_iter().flatten();
        let children = || cards(card).map(|c| self.wish(c));
        match kind(card) {
            "entities" => entries().map(|e| name(e, false)).fold(0.0, f32::max) + 135.0,
            "glance" => entries().map(|e| name(e, false) + 7.7).sum::<f32>() + 35.0,
            "tile" => name(card, true) + 68.0,
            "thermostat" | "humidifier" => 338.0,
            "weather-forecast" => 354.0,
            "button" => 302.0,
            "history-graph" | "statistics-graph" => 750.0,
            "vertical-stack" => children().fold(0.0, f32::max),
            "horizontal-stack" | "grid" => children().sum(),
            "conditional" => self.wish(&card["card"]),
            _ => 200.0,
        }
    }

    /// Cards below each other in columns, given by their left edge and width.
    fn columns<'c>(&mut self, view: &Value, cards: impl Iterator<Item = (&'c Value, usize)>, columns: &[(f32, f32)]) -> f32 {
        let margin = 4.0;
        let mut bottoms = vec![self.top_badges(view); columns.len()];
        for (card, target) in cards {
            let (x, w) = columns[target];
            let w = w - 2.0 * margin;
            let h = self.measure(card, w);
            self.natural = true;
            self.place(card, Rect { x: x + margin, y: bottoms[target] + 4.0, w, h });
            self.natural = false;
            // The margins of neighbouring cards collapse to the larger one.
            bottoms[target] += h + 8.0;
        }
        bottoms.into_iter().fold(0.0, f32::max)
    }
}

/// How far the shadow of a card goes.
const SHADOW: f32 = 16.0;

/// A soft edge around a card that lies above others. It starts at `SHADOW`.
fn shadow(w: f32, h: f32, radius: f32, dark: bool) -> Canvas {
    let mut canvas = Canvas::default();
    let ink = Color::from_argb_u8(if dark { 15 } else { 8 }, 0, 0, 0);
    for step in 0..6 {
        let spread = 12.0 - 2.5 * step as f32;
        let r = (radius + spread).max(0.0);
        canvas.fill(block(SHADOW - spread, SHADOW - spread + 4.0, w + 2.0 * spread, h + 2.0 * spread, r, r), ink);
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;
    use crate::store::Store;
    use serde_json::json;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {"light.a": {"s": "on", "a": {"friendly_name": "Lamp"}}}}));
        store
    }

    fn show(view: Value, width: f32) -> View {
        Builder::new(&store(), width, true, 0.0).height(900.0).view(&view)
    }

    fn section(more: Value) -> Value {
        let mut section = json!({"cards": [{"type": "tile", "entity": "light.a"}]});
        section.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        section
    }

    fn tiles(view: &View) -> Vec<(f32, f32, f32)> {
        view.items.iter().filter(|i| i.kind == crate::Kind::Tile).map(|i: &Item| (i.x, i.y, i.w)).collect()
    }

    #[test]
    fn a_background_needs_space() {
        let plain = tiles(&show(json!({"sections": [section(json!({})), section(json!({}))]}), 800.0));
        let view = show(json!({"sections": [section(json!({"background": true})), section(json!({}))]}), 800.0);
        let framed = tiles(&view);
        assert_eq!((framed[0].0, framed[0].1), (plain[0].0 + 8.0, 32.0));
        // The other one moves down with it, but stays as wide as it was.
        assert_eq!(framed[1], (plain[1].0, 32.0, plain[1].2));
        assert_eq!(view.height, 24.0 + 72.0 + 24.0);
        // Below each other, there is nothing to align.
        let narrow = show(json!({"sections": [section(json!({"background": true})), section(json!({}))]}), 380.0);
        assert_eq!(tiles(&narrow)[1].1, 24.0 + 72.0 + 24.0);
    }

    #[test]
    fn a_heading_moves_the_sections_down() {
        let view = |header: Value| json!({"header": header, "badges": ["light.a"], "sections": [section(json!({}))]});
        let top = |header: Value, width: f32| tiles(&show(view(header), width))[0].1;
        let card = json!({"type": "markdown", "text_only": true, "content": "Hello"});
        assert_eq!(top(json!({}), 1000.0), 24.0 + 36.0 + 24.0);
        assert_eq!(top(json!({"card": card}), 1000.0), 24.0 + 28.0 + 16.0 + 36.0 + 24.0);
        // Beside each other if there is room.
        assert_eq!(top(json!({"card": card, "layout": "responsive"}), 1000.0), 24.0 + 36.0 + 24.0);
        assert_eq!(top(json!({"card": card, "layout": "responsive"}), 700.0), 24.0 + 28.0 + 16.0 + 36.0 + 24.0);
        assert_eq!(tiles(&show(json!({"sections": [section(json!({}))], "top_margin": true}), 1000.0))[0].1, 104.0);
    }

    #[test]
    fn many_badges_can_scroll() {
        let view = |count: usize| {
            show(json!({"header": {"badges_wrap": "scroll"}, "badges": vec!["light.a"; count], "sections": [section(json!({}))]}), 500.0)
        };
        assert!(view(2).strip.is_none());
        let strip = view(20).strip.unwrap();
        assert!(strip.width > strip.area.w && strip.items.len() == 20 && strip.area.h == 36.0);
        assert_eq!(view(20).actions.len(), view(20).items.len() + 20);
    }

    #[test]
    fn a_footer_stays_at_the_bottom() {
        let card = json!({"type": "tile", "entity": "light.a"});
        let view = show(json!({"sections": [section(json!({}))], "footer": {"card": card, "max_width": 400}}), 1000.0);
        let tile = view.above.last().unwrap();
        assert!(view.above.iter().all(|i| i.pinned));
        assert_eq!((tile.x, tile.y, tile.w, tile.h), (300.0, 900.0 - 32.0 - 56.0, 400.0, 56.0));
        assert_eq!(view.height, 24.0 + 56.0 + 24.0 + 72.0);
        assert_eq!(view.actions.len(), view.items.len() + view.above.len());
    }

    #[test]
    fn sections_can_have_a_sidebar() {
        let view = |more: Value| {
            let mut sidebar = json!({"sections": [section(json!({}))]});
            sidebar.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({"sections": [section(json!({}))], "sidebar": sidebar})
        };
        let wide = tiles(&show(view(json!({})), 1000.0));
        assert!(wide.len() == 2 && wide[0].1 == wide[1].1 && wide[0].0 < wide[1].0);
        let hidden = json!({"visibility": [{"condition": "state", "entity": "light.a", "state": "off"}]});
        assert_eq!(tiles(&show(view(hidden), 1000.0)).len(), 1);
        let below = tiles(&show(view(json!({})), 380.0));
        assert!(below.len() == 2 && below[1].1 > below[0].1);

        let named = view(json!({"content_label": "Main", "sidebar_label": "More"}));
        assert_eq!(show(named.clone(), 1000.0).above.len(), 0);
        let narrow = show(named, 380.0);
        assert_eq!((tiles(&narrow).len(), narrow.above.len()), (1, 2));
    }

    #[test]
    fn a_view_with_a_sidebar_has_two_columns() {
        let list = json!({"type": "entities", "entities": ["light.a"]});
        let side = json!({"type": "tile", "entity": "light.a", "view_layout": {"position": "sidebar"}});
        let view = json!({"type": "sidebar", "cards": [side, list]});
        let tile = tiles(&show(view.clone(), 1400.0))[0];
        assert_eq!(tile, (1400.0 - 4.0 - 380.0 + 4.0, 8.0, 372.0));
        // In one column, the order is that of the configuration.
        let narrow = show(view, 700.0);
        assert_eq!(tiles(&narrow), [(8.0, 8.0, 684.0)]);
    }

    #[test]
    fn dense_sections_fill_holes() {
        let wide = section(json!({"column_span": 2}));
        let view = |dense: bool| json!({"dense_section_placement": dense, "max_columns": 2, "sections": [section(json!({})), wide, section(json!({}))]});
        assert!(tiles(&show(view(false), 1000.0))[2].1 > tiles(&show(view(true), 1000.0))[2].1);
    }
}
