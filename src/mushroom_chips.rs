//! The chips card of Mushroom: small round buttons in rows.

use crate::canvas::{Canvas, Face, block, rgb, styled_width};
use crate::card::Card;
use crate::cards::{Actions, Builder, flag};
use crate::color::{self, Rgb};
use crate::grid::Rect;
use crate::mushroom::{self, Symbol, action, is_active, paint, taps, text, text_align, weather};
use crate::picture_cards::{COVER, Shown, silent};
use crate::store::Feed;
use crate::{condition, format};
use serde_json::Value;
use slint::Color;

pub(crate) struct Chips;

const HEIGHT: f32 = 38.0;
const GAP: f32 = 8.0;
const FONT: f32 = 10.8;
const ICON: f32 = 18.0;
/// Between the border and the content, with the border.
const SIDE: f32 = 10.0;
/// Between icon and text.
const SPACE: f32 = 5.4;
const AVATAR: f32 = 28.8;
const TEMPLATES: [&str; 4] = ["content", "icon", "icon_color", "picture"];

#[derive(Default)]
struct Chip {
    symbol: Symbol,
    ink: Color,
    text: String,
    pulse: bool,
    actions: Actions,
}

/// What takes a place in a row.
enum Entry {
    Chip(Chip),
    /// A chip without its entity shows nothing, but the gaps stay.
    Nothing,
    Spacer,
}

impl Chip {
    fn width(&self) -> f32 {
        let text = if self.text.is_empty() { 0.0 } else { styled_width(&self.text, FONT, Face::Bold) };
        match self.symbol {
            Symbol::Picture(..) if text == 0.0 => HEIGHT,
            Symbol::Picture(..) => 4.6 + AVATAR + SPACE + text + SIDE,
            Symbol::None => (2.0 * SIDE + text).max(HEIGHT),
            _ if text == 0.0 => HEIGHT,
            _ => 2.0 * SIDE + ICON + SPACE + text,
        }
    }

    fn draw(self, ui: &mut Builder, area: Rect) {
        let mut canvas = Canvas::default();
        let round = HEIGHT / 2.0;
        canvas.fill(block(0.0, 0.0, area.w, HEIGHT, round, round), ui.palette.card);
        canvas.stroke(block(0.5, 0.5, area.w - 1.0, HEIGHT - 1.0, round - 0.5, round - 0.5), ui.palette.divider, 1.0);
        let mut x = SIDE;
        let mut icon = Canvas::default();
        let mut picture = None;
        let width = styled_width(&self.text, FONT, Face::Bold);
        match self.symbol {
            Symbol::Picture(key, source) => {
                picture = Some(Shown { key, source, ..Default::default() });
                x = 4.6 + AVATAR + SPACE;
            }
            Symbol::None => x = (area.w - width) / 2.0,
            Symbol::Glyph(glyph) => {
                let target = if self.pulse { &mut icon } else { &mut canvas };
                target.icon(&glyph, x + ICON / 2.0, round, ICON, self.ink);
                x += ICON + SPACE;
            }
            Symbol::Weather(name) => {
                canvas.picture(name, x + ICON / 2.0, round, ICON);
                x += ICON + SPACE;
            }
        }
        if !self.text.is_empty() {
            canvas.styled(&self.text, x, round - 0.5, FONT, ui.palette.text, Face::Bold);
        }
        ui.canvas(area, canvas, false, 0.0, self.actions);
        ui.last_radius(round);
        if self.pulse {
            ui.canvas(area, icon, false, 0.0, silent());
            ui.last_pulse();
        }
        if picture.is_some() {
            let place = Rect { x: area.x + 4.6, y: area.y + 4.6, w: AVATAR, h: AVATAR };
            ui.image(picture, place, COVER, false, AVATAR / 2.0, 1.0, silent());
        }
    }
}

fn entry(ui: &Builder, card: &Value) -> Option<Entry> {
    let store = ui.context.store;
    let kind = text(card, "type");
    let ink = ui.palette.text;
    let icon = |default: &str| Symbol::Glyph(format::glyph(card["icon"].as_str().unwrap_or(default)));
    let color = |name: &str| paint(name, ui.disabled).map(rgb);
    let own = |tap: &str| Actions { tap: action(tap), ..silent() };
    let mut chip = Chip { ink, ..Default::default() };
    match kind {
        "spacer" => return Some(Entry::Spacer),
        "conditional" => {
            let shown = condition::all(&ui.context, &card["conditions"]);
            return shown.then(|| entry(ui, &card["chip"])).flatten();
        }
        "action" => {
            chip.symbol = icon("mdi:flash");
            chip.ink = color(text(card, "icon_color")).unwrap_or(ink);
            chip.actions = taps(card, "more-info");
        }
        "back" => (chip.symbol, chip.actions) = (icon("mdi:arrow-left"), own("back")),
        "menu" => (chip.symbol, chip.actions) = (icon("mdi:menu"), own("menu")),
        "quickbar" => (chip.symbol, chip.actions) = (icon("mdi:magnify"), own("quickbar")),
        "template" => {
            let value = |key: &str| ui.templated(card, key);
            chip.symbol = Symbol::new(&value("picture"), &value("icon"));
            chip.ink = color(&value("icon_color")).unwrap_or(ink);
            chip.text = value("content");
            chip.actions = taps(card, "toggle");
        }
        "entity" | "light" | "weather" | "alarm-control-panel" => {
            let Some(entity) = ui.entity(&card["entity"]) else { return Some(Entry::Nothing) };
            let state = format::state(store, entity);
            chip.actions = taps(card, if kind == "light" { "toggle" } else { "more-info" });
            if kind == "weather" {
                chip.symbol = weather(&entity.state).map_or(Symbol::None, Symbol::Weather);
                let conditions = flag(&card["show_conditions"], false).then_some(state);
                let temperature = flag(&card["show_temperature"], false).then(|| format::attribute(store, entity, "temperature")).flatten();
                chip.text = conditions.into_iter().chain(temperature).collect::<Vec<_>>().join(" · ");
                return Some(Entry::Chip(chip));
            }
            chip.symbol = Symbol::Glyph(format::icon(store, entity, &card["icon"]));
            chip.text = ui.info(card["content_info"].as_str().unwrap_or("state"), entity, card, &state);
            let active = is_active(entity);
            match kind {
                "alarm-control-panel" => {
                    chip.ink = rgb(alarm_color(&entity.state));
                    chip.pulse = matches!(entity.state.as_str(), "arming" | "triggered" | "pending" | "unavailable");
                }
                "light" if active => {
                    let light = Some(entity).filter(|_| flag(&card["use_light_color"], false)).and_then(color::light_color);
                    chip.ink = rgb(light.unwrap_or(0xff9800));
                }
                "entity" => {
                    if active {
                        chip.ink = color(text(card, "icon_color")).unwrap_or(ink);
                    }
                    if flag(&card["use_entity_picture"], false)
                        && let Some((key, source)) = ui.entity_image(&entity.id)
                    {
                        chip.symbol = Symbol::Picture(key, source);
                    }
                }
                _ => {}
            }
        }
        // Unknown kinds show nothing, as in the original.
        _ => return None,
    }
    Some(Entry::Chip(chip))
}

pub(crate) fn alarm_color(state: &str) -> Rgb {
    match state.split('_').next().unwrap_or("") {
        "disarmed" => 0x2196f3,
        "armed" => 0x4caf50,
        "triggered" => 0xf44336,
        "unavailable" => 0xff9800,
        _ => 0x9e9e9e,
    }
}

type Row = Vec<(Entry, f32)>;

fn rows(ui: &Builder, card: &Value, width: f32) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    let mut used = 0.0;
    for entry in card["chips"].as_array().into_iter().flatten().filter_map(|chip| entry(ui, chip)) {
        let w = if let Entry::Chip(chip) = &entry { chip.width().min(width) } else { 0.0 };
        match rows.last_mut() {
            Some(row) if used + GAP + w <= width + 0.01 => {
                used += GAP + w;
                row.push((entry, w));
            }
            _ => {
                used = w;
                rows.push(vec![(entry, w)]);
            }
        }
    }
    rows
}

fn row_height(row: &Row) -> f32 {
    if row.iter().any(|(entry, _)| matches!(entry, Entry::Chip(_))) { HEIGHT } else { 0.0 }
}

impl Card for Chips {
    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let rows = rows(ui, card, width);
        rows.iter().map(row_height).sum::<f32>() + GAP * rows.len().saturating_sub(1) as f32
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        let chips = card["chips"].as_array().into_iter().flatten();
        // The chip may be inside of a condition.
        let chips = chips.map(|chip| if chip["type"] == "conditional" { &chip["chip"] } else { chip });
        chips.filter(|chip| chip["type"] == "template").flat_map(|chip| mushroom::templates(chip, &TEMPLATES)).collect()
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let mut y = area.y;
        for row in rows(ui, card, area.w) {
            let h = row_height(&row);
            let count = row.len() as f32;
            let free = area.w - row.iter().map(|(_, w)| w).sum::<f32>() - GAP * (count - 1.0);
            let spacers = row.iter().filter(|(entry, _)| matches!(entry, Entry::Spacer)).count();
            let (mut x, mut gap, mut stretch) = (area.x, GAP, 0.0);
            match text_align(card) {
                _ if spacers > 0 => stretch = free / spacers as f32,
                1 => x += free / 2.0,
                2 => x += free,
                3 if count > 1.0 => gap += free / (count - 1.0),
                _ => {}
            }
            for (entry, w) in row {
                match entry {
                    Entry::Chip(chip) => {
                        chip.draw(ui, Rect { x, y, w, h: HEIGHT });
                        x += w;
                    }
                    Entry::Spacer => x += stretch,
                    Entry::Nothing => {}
                }
                x += gap;
            }
            y += h + GAP;
        }
    }
}
