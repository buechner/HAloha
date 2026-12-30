//! The badges at the top of a view: small rounded signs in rows.

use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::cards::{Actions, Builder, flag, is_action, none, or};
use crate::energy::{self, Energy, Kind, Known, Source};
use crate::energy_cards::{GAS, WATER};
use crate::grid::Rect;
use crate::picture_cards::{COVER, Shown, silent};
use crate::sankey_cards::litres;
use crate::store::Entity;
use crate::{color, entity_filter, format, tile_cards};
use serde_json::{Value, json};
use slint::Color;

pub(crate) const HEIGHT: f32 = 36.0;
/// Between two badges, and between two rows of them.
const GAP: f32 = 8.0;
/// Between the border and the content, with the border.
const SIDE: f32 = 13.0;
const ICON: f32 = 18.0;
const PICTURE: f32 = 30.0;
/// The browser adds this to each letter.
const SPACING: f32 = 0.1;
const TEXT: f32 = 12.0;
const LABEL: f32 = 10.0;
/// Milliseconds between two steps of a pulsing alert.
const STEP: u64 = 100;
const RED: u32 = 0xf44336;

/// Badges with what is used right now.
const TOTALS: [&str; 3] = ["power-total", "gas-total", "water-total"];

/// The colour that an alert lies in, and whether it comes and goes.
type Wash = (Color, bool);

pub(crate) struct Badge {
    icon: String,
    color: Color,
    label: String,
    text: String,
    picture: Option<(String, String)>,
    wash: Option<Wash>,
    border: Option<Color>,
    /// The text is not wider than this.
    limit: f32,
    actions: Actions,
}

/// What takes a place in a row of badges.
enum Unit {
    One(Badge),
    /// The badges of a filter stay together. It can be empty.
    Group(Vec<Badge>),
}

/// Badges at their places, which start at 0, and the height of all.
#[derive(Default)]
pub(crate) struct Rows {
    pub badges: Vec<(Badge, Rect)>,
    pub width: f32,
    pub height: f32,
}

fn spaced(text: &str, size: f32) -> f32 {
    if text.is_empty() { 0.0 } else { text_width(text, size, true) + SPACING * text.chars().count() as f32 }
}

impl Badge {
    fn new(icon: String, color: Color, actions: Actions) -> Self {
        Self { icon, color, label: String::new(), text: String::new(), picture: None, wash: None, border: None, limit: f32::MAX, actions }
    }

    /// Name and state, as far as they are shown.
    fn texts(mut self, card: &Value, name: String, state: String) -> Self {
        let wanted = |key: &str, default: bool| flag(&card[key], default);
        (self.label, self.text) = match (wanted("show_name", false), wanted("show_state", true)) {
            (true, true) => (name, state),
            (true, false) => (String::new(), name),
            (false, true) => (String::new(), state),
            (false, false) => Default::default(),
        };
        self
    }

    /// From the left edge to the text.
    fn start(&self) -> f32 {
        match (&self.picture, self.icon.is_empty()) {
            (Some(_), _) => 3.0 + PICTURE + GAP,
            (None, false) => SIDE - 4.0 + ICON + GAP,
            (None, true) => SIDE,
        }
    }

    fn width(&self) -> f32 {
        if self.text.is_empty() && self.label.is_empty() {
            return HEIGHT;
        }
        let text = spaced(&self.text, TEXT).min(self.limit).max(spaced(&self.label, LABEL));
        (self.start() + text + SIDE).max(HEIGHT)
    }

    fn draw(self, ui: &mut Builder, area: Rect) {
        let round = HEIGHT / 2.0;
        let bare = self.text.is_empty() && self.label.is_empty();
        let start = self.start();
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, area.w, HEIGHT, round, round), ui.palette.card);
        if let Some((color, pulse)) = self.wash {
            let wash = |canvas: &mut Canvas, color| canvas.fill(block(0.0, 0.0, area.w, HEIGHT, round, round), color);
            if pulse {
                ui.canvas(area, std::mem::take(&mut canvas), false, 0.0, silent());
                let mut light = Canvas::default();
                wash(&mut light, color);
                ui.canvas(area, light, false, 0.0, silent());
                if let Some(item) = ui.last_item() {
                    item.wash = 0.3;
                }
                ui.beats(STEP);
            } else {
                wash(&mut canvas, color.with_alpha(0.3));
            }
        }
        canvas.stroke(block(0.5, 0.5, area.w - 1.0, HEIGHT - 1.0, round - 0.5, round - 0.5), self.border.unwrap_or(ui.palette.divider), 1.0);
        if self.picture.is_none() && !self.icon.is_empty() {
            let x = if bare { area.w / 2.0 } else { SIDE - 4.0 + ICON / 2.0 };
            canvas.icon(&self.icon, x, round, ICON, self.color);
        }
        let room = area.w - start - SIDE + 0.5;
        let mut line = |text: &str, y: f32, size: f32, color: Color| {
            let room = if size == TEXT { room.min(self.limit) } else { room };
            // The spacing makes a letter about 1.6 % wider.
            let short = if spaced(text, size) <= room { text.to_string() } else { fit(text, size, true, room * 0.984) };
            canvas.text(&short, start, y, size, color, true, Align::Left);
            canvas.space(SPACING);
        };
        if bare {
            // Only an icon.
        } else if self.label.is_empty() {
            line(&self.text, round, TEXT, ui.palette.text);
        } else {
            line(&self.label, 10.8, LABEL, ui.palette.secondary);
            line(&self.text, 23.0, TEXT, ui.palette.text);
        }
        ui.canvas(area, canvas, false, 0.0, self.actions);
        ui.last_radius(round);
        if let Some((key, source)) = self.picture {
            let place = Rect { x: area.x + 3.0, y: area.y + 3.0, w: PICTURE, h: PICTURE };
            ui.image(Some(Shown { key, source, ..Default::default() }), place, COVER, false, 12.0, 1.0, silent());
        }
    }
}

/// Badges are written as an entity ID, or as an object that may lack its type.
fn config(entry: &Value) -> Value {
    if entry.is_string() {
        return json!({"type": "entity", "entity": entry, "show_name": true});
    }
    let mut config = entry.clone();
    if let Some(map) = config.as_object_mut().filter(|map| map.get("type").is_none_or(|t| t == "" || t.is_null())) {
        map.insert("type".into(), "entity".into());
    }
    config
}

/// The older kinds of badges, as those of today.
fn migrated(mut config: Value) -> Value {
    if config["type"] == "state-label" {
        config = json!({"entity": config["entity"], "color": config["color"], "show_name": flag(&config["show_name"], true)});
    }
    if config["show_name"].is_null() && config["display_type"] == "complete" {
        config["show_name"] = true.into();
    }
    if config["show_state"].is_null() && config["display_type"] == "minimal" {
        config["show_state"] = false.into();
    }
    config
}

impl Builder<'_> {
    /// The badges of a view with a line for each row. `align` is 0 for the
    /// left, 0.5 for the middle and 1 for the right.
    pub(crate) fn badge_rows(&self, view: &Value, width: f32, align: f32, wrap: bool) -> Option<Rows> {
        let units: Vec<Unit> = view["badges"].as_array().into_iter().flatten().map(config).filter(|b| self.visible(b) && self.is_known(b)).map(|b| self.unit(&b)).collect();
        if units.is_empty() {
            return None;
        }
        let width = if wrap { width } else { f32::MAX };
        let mut blocks = Vec::with_capacity(units.len());
        for unit in units {
            blocks.push(match unit {
                Unit::One(badge) => {
                    let size = Rect { w: badge.width().min(width), h: HEIGHT, ..Default::default() };
                    Rows { width: size.w, height: HEIGHT, badges: vec![(badge, size)] }
                }
                Unit::Group(badges) => {
                    let sizes = badges.iter().map(|b| (b.width().min(width), HEIGHT)).collect();
                    let (places, w, height) = flow(sizes, width, 0.5, false);
                    Rows { badges: badges.into_iter().zip(places).collect(), width: w, height }
                }
            });
        }
        let (places, w, height) = flow(blocks.iter().map(|b| (b.width, b.height)).collect(), width, align, true);
        let badges = blocks.into_iter().zip(places).flat_map(|(block, at)| {
            block.badges.into_iter().map(move |(badge, r)| (badge, Rect { x: at.x + r.x, y: at.y + r.y, ..r }))
        });
        Some(Rows { badges: badges.collect(), width: w, height })
    }

    pub(crate) fn draw_badges(&mut self, rows: Rows, x: f32, y: f32) {
        for (badge, place) in rows.badges {
            badge.draw(self, Rect { x: x + place.x, y: y + place.y, ..place });
        }
    }

    fn unit(&self, card: &Value) -> Unit {
        if card["type"] == "entity-filter" {
            return match entity_filter::badges(self, card) {
                Ok(entries) => {
                    let entries = entries.into_iter().map(|mut entry| {
                        let kind = entry["type"].take();
                        entry["type"] = if kind.is_string() { kind } else { "entity".into() };
                        entry
                    });
                    Unit::Group(entries.filter(|b| self.visible(b)).map(|b| self.badge(&b)).collect())
                }
                Err(problem) => Unit::One(self.error_badge(problem)),
            };
        }
        Unit::One(self.badge(card))
    }

    fn badge(&self, card: &Value) -> Badge {
        match card["type"].as_str().unwrap_or("entity") {
            "entity" | "state-label" => self.entity_badge(&migrated(card.clone())),
            "shortcut" => self.shortcut_badge(card),
            "alert" => self.alert_badge(card),
            kind if TOTALS.contains(&kind) => self.total_badge(card).unwrap_or_else(|| Badge::new(String::new(), rgb(color::GREY), silent())),
            other if other.starts_with("custom:") => self.error_badge(&format!("Custom element doesn't exist: {}.", &other[7..])),
            other => self.error_badge(&format!("Unknown type encountered: {other}.")),
        }
    }

    fn error_badge(&self, problem: &str) -> Badge {
        let red = rgb(0xdb4437);
        let title = format::text(self.context.store, "error").into();
        Badge { label: title, text: problem.into(), border: Some(red), limit: 100.0, ..Badge::new(format::glyph("mdi:alert-circle"), red, silent()) }
    }

    fn missing_badge(&self, id: &Value) -> Badge {
        let label = id.as_str().unwrap_or("").to_string();
        let text = format::text(self.context.store, "not_found").into();
        Badge { label, text, ..Badge::new(format::glyph("mdi:alert-circle"), rgb(RED), silent()) }
    }

    fn badge_icon(&self, card: &Value, entity: &Entity) -> String {
        if flag(&card["show_icon"], true) { format::icon(self.context.store, entity, &card["icon"]) } else { String::new() }
    }

    fn entity_badge(&self, card: &Value) -> Badge {
        let store = self.context.store;
        let Some(entity) = self.entity(&card["entity"]) else { return self.missing_badge(&card["entity"]) };
        let active = color::is_active(entity);
        let named = card["color"].as_str().filter(|c| !c.is_empty());
        let own = match named {
            Some("state") | None => color::light_color(entity).or_else(|| color::state_color(entity, self.disabled)).map(rgb),
            Some(name) if active => self.any_color(name),
            Some(_) => None,
        };
        let color = own.unwrap_or(rgb(if active { color::PRIMARY } else { color::GREY }));
        let mut badge = Badge::new(self.badge_icon(card, entity), color, taps(card, Some(entity)));
        if !badge.icon.is_empty() && flag(&card["show_entity_picture"], false) {
            badge.picture = self.entity_image(&entity.id);
        }
        badge.texts(card, format::name(entity, &card["name"]), format::state_content(store, entity, &card["state_content"], self.now))
    }

    /// Badges for the energy need what is set up for it.
    pub(crate) fn ask_for_badges(&mut self, view: &Value) {
        for badge in view["badges"].as_array().into_iter().flatten() {
            if badge["type"].as_str().is_some_and(|kind| TOTALS.contains(&kind)) && self.visible(badge) {
                self.energy_now(badge);
            }
        }
    }

    fn energy_of_badge(&self, card: &Value) -> Option<&Energy> {
        let key = energy::key(card).ok()?;
        match self.context.store.energy_of(key, &self.energy_range(key).feed()) {
            Known::There(energy) => Some(energy),
            _ => None,
        }
    }

    /// Totals appear once they are loaded.
    fn is_known(&self, card: &Value) -> bool {
        card["type"].as_str().is_none_or(|kind| !TOTALS.contains(&kind)) || self.energy_of_badge(card).is_some()
    }

    /// What the home uses at the moment.
    fn total_badge(&self, card: &Value) -> Option<Badge> {
        let energy = self.energy_of_badge(card)?;
        let store = self.context.store;
        let number = |value: f64, digits: usize, unit: &str| format::with_unit(format::rounded(value, 0, digits, &store.locale), unit, &store.locale);
        let flow = |kind| {
            let (value, unit) = self.total_flow(energy, kind);
            number(value, 1, &unit)
        };
        let (icon, color, name, text) = match card["type"].as_str() {
            Some("power-total") => {
                let watts = self.total_power(energy);
                let text = if watts >= 1000.0 { number(watts / 1000.0, 2, "kW") } else { number(watts, 0, "W") };
                ("mdi:home-lightning-bolt", color::PRIMARY, "energy.power_total", text)
            }
            Some("gas-total") => ("mdi:fire", GAS, "energy.gas_rate", flow(Kind::Gas)),
            _ => ("mdi:water", WATER, "energy.water_rate", flow(Kind::Water)),
        };
        let label = tile_cards::filled(&card["title"]).unwrap_or(format::text(store, name)).to_string();
        Some(Badge { label, text, ..Badge::new(format::glyph(icon), rgb(color), silent()) })
    }

    fn total_power(&self, energy: &Energy) -> f64 {
        let rate = |source: &Source| source.rate.as_ref().and_then(|id| self.watts(id));
        // A sensor for the whole home knows better.
        if let Some(home) = energy.of(Kind::Home).find(|s| s.rate.is_some()).and_then(rate) {
            return home.max(0.0);
        }
        let sum = |kind, least: f64| energy.of(kind).filter_map(rate).map(|watts| watts.max(least)).sum::<f64>();
        (sum(Kind::Solar, 0.0) + sum(Kind::Grid, f64::MIN) + sum(Kind::Battery, f64::MIN)).max(0.0)
    }

    /// The sum in the unit of the first sensor.
    fn total_flow(&self, energy: &Energy, kind: Kind) -> (f64, String) {
        let mut total: Option<(f64, &str)> = None;
        for entity in energy.of(kind).filter_map(|s| self.context.store.get(s.rate.as_ref()?)) {
            let value = entity.state.trim().parse::<f64>().ok().filter(|v| v.is_finite());
            let (Some(value), Some(unit)) = (value.map(|v| v.max(0.0)), entity.attr_str("unit_of_measurement")) else { continue };
            total = Some(match total {
                None => (value, unit),
                Some((sum, first)) => match (litres(unit), litres(first)) {
                    (Some(own), Some(other)) if unit != first => (sum + value * own / other, first),
                    _ => (sum + value, first),
                },
            });
        }
        total.map(|(sum, unit)| (sum, unit.into())).unwrap_or_default()
    }

    fn shortcut_badge(&self, card: &Value) -> Badge {
        let (label, icon) = tile_cards::target(self, &card["tap_action"]);
        let text = tile_cards::filled(&card["text"]).map_or(label, str::to_string).trim().to_string();
        let icon = tile_cards::filled(&card["icon"]).map_or(icon, str::to_string);
        let color = tile_cards::filled(&card["color"]).and_then(|name| self.any_color(name)).unwrap_or(rgb(color::PRIMARY));
        Badge { text, ..Badge::new(format::glyph(&icon), color, taps(card, None)) }
    }

    fn alert_badge(&self, card: &Value) -> Badge {
        if let Some(problem) = tile_cards::problem(card) {
            return self.error_badge(problem);
        }
        let Some(entity) = self.entity(&card["entity"]) else { return self.missing_badge(&card["entity"]) };
        let (active, color) = tile_cards::alert_color(self, card, entity);
        let badge = Badge {
            wash: color.map(|c| (c, active && card["pulse"] == true)),
            ..Badge::new(self.badge_icon(card, entity), color.unwrap_or(self.palette.secondary), taps(card, Some(entity)))
        };
        let name = if card["show_name"].is_null() { &json!({"show_name": true, "show_state": card["show_state"]}) } else { card };
        badge.texts(name, format::name(entity, &card["name"]), format::state(self.context.store, entity))
    }
}

/// A tap on the badge of an entity opens its details, unless something else is configured.
fn taps(card: &Value, entity: Option<&Entity>) -> Actions {
    Actions {
        entity: entity.map(|e| e.id.clone()),
        tap: if entity.is_some() { card["tap_action"].clone() } else { or(&card["tap_action"], none()) },
        hold: or(&card["hold_action"], none()),
        double: Some(&card["double_tap_action"]).filter(|a| is_action(a)).cloned().unwrap_or_default(),
        ..silent()
    }
}

/// Places blocks in lines as text. Returns their places, and the width and
/// height of all. Lines are aligned in `width` if `fill` is set or there are
/// several, as in the original.
fn flow(sizes: Vec<(f32, f32)>, width: f32, align: f32, fill: bool) -> (Vec<Rect>, f32, f32) {
    // Number of blocks, width and height of each line.
    let mut lines: Vec<(usize, f32, f32)> = vec![];
    for (w, h) in &sizes {
        match lines.last_mut() {
            Some((count, used, high)) if *used + GAP + w <= width + 0.01 => {
                *count += 1;
                *used += GAP + w;
                *high = high.max(*h);
            }
            _ => lines.push((1, *w, *h)),
        }
    }
    let widest = lines.iter().map(|l| l.1).fold(0.0, f32::max);
    let own = if width < f32::MAX && (fill || lines.len() > 1) { width } else { widest };
    let mut out = Vec::with_capacity(sizes.len());
    let mut sizes = sizes.into_iter();
    let mut y = 0.0;
    for (count, used, high) in lines {
        let mut x = (own - used) * align;
        for (w, h) in sizes.by_ref().take(count) {
            out.push(Rect { x, y, w, h });
            x += w + GAP;
        }
        y += high + GAP;
    }
    (out, own, (y - GAP).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;

    fn store() -> Store {
        let mut store = Store::new("en");
        let state = |state: &str, name: &str| json!({"s": state, "a": {"friendly_name": name}});
        store.apply_states(&json!({"a": {
            "light.a": state("on", "Lamp"), "light.b": state("off", "Desk"), "switch.c": state("on", "Fan"),
            "binary_sensor.leak": state("on", "Leak"),
        }}));
        store
    }

    fn show(badges: Value) -> View {
        Builder::new(&store(), 800.0, true, 0.0).view(&json!({"badges": badges, "cards": []}))
    }

    fn texts(badges: Value) -> Vec<String> {
        let line = |item: &crate::Item| {
            use slint::Model;
            item.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>().join(": ")
        };
        show(badges).items.iter().map(line).collect()
    }

    #[test]
    fn shows_what_is_configured() {
        assert_eq!(texts(json!(["light.a"])), ["Lamp: On"]);
        assert_eq!(texts(json!([{"entity": "light.a"}, {"type": "state-label", "entity": "light.b"}])), ["On", "Desk: Off"]);
        assert_eq!(texts(json!([{"entity": "light.a", "show_state": false}, {"entity": "light.a", "show_name": true, "show_state": false}])), ["", "Lamp"]);
        assert_eq!(texts(json!([{"entity": "light.x"}])), ["light.x: Entity not found"]);
        assert_eq!(texts(json!([{"type": "alert", "entity": "binary_sensor.leak"}])), ["Leak: On"]);
        assert_eq!(texts(json!([{"type": "shortcut", "text": " Go "}])), ["Go"]);
        assert!(texts(json!([{"type": "nothing"}]))[0].starts_with("Error: Unknown"));
        let hidden = json!([{"condition": "state", "entity": "light.a", "state": "off"}]);
        assert!(texts(json!([{"entity": "light.a", "visibility": hidden}])).is_empty());
    }

    #[test]
    fn a_filter_keeps_its_badges_together() {
        let filter = |state: &str| json!({"type": "entity-filter", "entities": ["light.a", "light.b", {"entity": "switch.c", "show_name": true}], "state_filter": [state]});
        assert_eq!(texts(json!([filter("on")])), ["On", "Fan: On"]);
        assert!(texts(json!([{"type": "entity-filter", "entities": ["light.a"]}]))[0].starts_with("Error"));
        // As in the original, the gap of an empty filter stays.
        let x = |badges: Value| show(badges).items.last().unwrap().x;
        assert!(x(json!(["light.a", filter("x"), "light.b"])) > x(json!(["light.a", "light.b"])));
    }

    #[test]
    fn rows_break_and_are_aligned() {
        let sizes = || vec![(60.0, 36.0), (30.0, 36.0), (50.0, 36.0)];
        let (places, w, h) = flow(sizes(), 100.0, 0.5, true);
        assert_eq!((places[0].x, places[1].x, places[2].x, places[2].y, w, h), (1.0, 69.0, 25.0, 44.0, 100.0, 80.0));
        assert_eq!(flow(sizes(), f32::MAX, 0.5, false).1, 156.0);
        assert_eq!(flow(sizes(), 200.0, 1.0, true).0[0].x, 44.0);
    }

    #[test]
    fn a_pulsing_alert_moves_only_while_it_is_active() {
        let alert = |state: &str| json!([{"type": "alert", "entity": "binary_sensor.leak", "pulse": true, "visibility": [{"condition": "state", "entity": "binary_sensor.leak", "state": state}]}]);
        assert_eq!((show(alert("on")).beat, show(alert("off")).beat), (Some(STEP), None));
        assert_eq!(show(json!([{"type": "alert", "entity": "binary_sensor.leak"}])).beat, None);
    }
}
