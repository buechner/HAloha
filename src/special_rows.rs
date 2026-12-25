//! Rows of the entities card that do not show an entity, and what a card can have at its upper and
//! lower edge: buttons, a picture or a graph.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::action::toggles_by_default;
use crate::canvas::{Align, Canvas, Face, block, fit, rgb, styled_width, text_width};
use crate::cards::{Actions, Builder, ROW, as_config, flag, kind, none, or};
use crate::color::{self, STATE_ICON};
use crate::grid::Rect;
use crate::picture_cards::{CORNER, Shown, silent};
use crate::sparkline::{self, Footer};
use crate::store::{Entity, domain};
use crate::{condition, format};
use serde_json::{Value, json};
use slint::Color;

const FONT: f32 = 14.0;
/// Height of a row with an icon, and of one that only has text.
const WITH_ICON: f32 = 40.3;
const ONLY_TEXT: f32 = 22.4;
const BUTTON: f32 = 32.0;
const CHIP_FONT: f32 = 12.25;
const CHIP_ICON: f32 = 18.0;
const GAP: f32 = 8.0;
const SIDE: f32 = 12.0;
/// Around the line between the buttons and the rows.
const LINE_ROOM: f32 = 16.0;

/// Where buttons, a picture or a graph are in a card.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Edge {
    Header,
    Footer,
    /// Of an entity or statistic card, which has no line above its buttons.
    Below,
}

/// A small round button for an entity.
struct Chip {
    icon: Option<(String, Color)>,
    picture: Option<Shown>,
    name: String,
    actions: Actions,
}

impl Chip {
    fn width(&self) -> f32 {
        let start = if self.icon.is_some() || self.picture.is_some() { GAP + CHIP_ICON + GAP } else { 16.0 };
        start + if self.name.is_empty() { 0.0 } else { text_width(&self.name, CHIP_FONT, false) } + 16.0
    }
}

/// Places of the chips, and the height of all of them.
fn flow(chips: &[Chip], width: f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let places = chips.iter().map(|chip| {
        let w = chip.width().min(width);
        if x > 0.0 && x + w > width + 0.01 {
            (x, y) = (0.0, y + BUTTON + GAP);
        }
        let place = Rect { x, y, w, h: BUTTON };
        x += w + GAP;
        place
    });
    let places: Vec<Rect> = places.collect();
    let height = places.last().map_or(0.0, |p| p.y + p.h);
    (places, height)
}

/// Whether a row has a look of its own instead of that of an entity.
pub(crate) fn is_special(row: &Value) -> bool {
    matches!(kind(row), "buttons" | "button" | "call-service" | "perform-action" | "text" | "weblink" | "cast")
}

/// A row as the card shows it, or nothing if it is hidden.
pub(crate) fn resolve(ui: &Builder, row: Value) -> Option<Value> {
    let mut row = match kind(&row) {
        "conditional" => condition::all(&ui.context, &row["conditions"]).then(|| as_config(&row["row"]))?,
        // Nothing can be cast from here, as in a browser without support for it.
        "cast" if flag(&row["hide_if_unavailable"], false) => return None,
        _ => row,
    };
    // Rows of entities can be named, although their kind follows from the entity.
    if kind(&row).ends_with("-entity") && kind(&row) != "simple-entity" && let Some(row) = row.as_object_mut() {
        row.remove("type");
    }
    Some(row)
}

impl Builder<'_> {
    fn row_icon(&self, row: &Value) -> Option<String> {
        let default = match kind(row) {
            "weblink" => Some("mdi:link"),
            "cast" => Some("mdi:television"),
            _ => None,
        };
        match (row["icon"].as_str().filter(|i| !i.is_empty()).or(default), self.entity(&row["entity"])) {
            (_, Some(entity)) => Some(format::icon(self.context.store, entity, &row["icon"])),
            (icon, None) => icon.map(format::glyph),
        }
    }

    pub(crate) fn special_height(&self, row: &Value, width: f32) -> f32 {
        match kind(row) {
            "buttons" => flow(&self.chips(row, None), width - 2.0 * SIDE).1 + 2.0 * GAP,
            _ if self.row_icon(row).is_some() => WITH_ICON,
            "text" => ONLY_TEXT,
            _ => BUTTON,
        }
    }

    pub(crate) fn special_row(&mut self, row: &Value, area: Rect) {
        let store = self.context.store;
        let palette = self.palette;
        if kind(row) == "buttons" {
            let chips = self.chips(row, None);
            return self.draw_chips(chips, Rect { x: area.x + SIDE, y: area.y + GAP, w: area.w - 2.0 * SIDE, h: area.h });
        }
        let mut canvas = Canvas::default();
        let middle = area.h / 2.0;
        let mut left = 32.0;
        if let Some(icon) = self.row_icon(row) {
            canvas.icon(&icon, 20.0, middle, 24.0, rgb(STATE_ICON));
            left = 56.0;
        }
        let entity = self.entity(&row["entity"]);
        let own = row["name"].as_str().unwrap_or("");
        let name = match kind(row) {
            "weblink" if own.is_empty() => row["url"].as_str().unwrap_or("").to_string(),
            "cast" if own.is_empty() => "Home Assistant Cast".into(),
            _ => entity.map_or_else(|| own.to_string(), |e| format::name(e, &row["name"])),
        };
        let room = area.w - left;
        match kind(row) {
            "text" => {
                let half = room / 2.0;
                let text = row["text"].as_str().map_or_else(|| row["text"].to_string(), str::to_string);
                canvas.text(&fit(&name, FONT, false, half), left, middle, FONT, palette.text, false, Align::Left);
                // A text that is cut off begins at its own half.
                let (x, align) = if text_width(&text, FONT, false) > half { (left + half, Align::Left) } else { (area.w, Align::Right) };
                canvas.text(&fit(&text, FONT, false, half), x, middle, FONT, palette.text, false, align);
                self.canvas(area, canvas, false, 0.0, silent());
            }
            "weblink" => {
                let ink = rgb(color::PRIMARY);
                let name = fit(&name, FONT, false, room);
                canvas.text(&name, left, middle, FONT, ink, false, Align::Left);
                let used = text_width(&name, FONT, false);
                canvas.fill(format!("M {left:.1} {0:.1} h {used:.1} v 1 h -{used:.1} Z", middle + 6.5), ink);
                let actions = Actions { tap: json!({"action": "url", "url_path": row["url"]}), ..silent() };
                self.canvas(area, canvas, false, 0.0, actions);
                self.last_radius(8.0);
            }
            "cast" => {
                let text = "Cast API unavailable";
                let used = canvas.text(text, area.w, middle, FONT, palette.text, false, Align::Right);
                canvas.text(&fit(&name, FONT, false, room - used), left, middle, FONT, palette.text, false, Align::Left);
                self.canvas(area, canvas, false, 0.0, silent());
            }
            _ => {
                let label = row["action_name"].as_str().filter(|n| !n.is_empty()).unwrap_or_else(|| format::text(store, "run")).to_string();
                let w = styled_width(&label, FONT, Face::Medium) + 26.0;
                canvas.text(&fit(&name, FONT, false, room - w), left, middle, FONT, palette.text, false, Align::Left);
                self.canvas(area, canvas, false, 0.0, silent());
                let mut button = Canvas::default();
                let round = BUTTON / 2.0;
                button.fill(block(0.0, 0.0, w, BUTTON, round, round), palette.accent_back);
                button.text(&label, w / 2.0, round, FONT, palette.accent, true, Align::Center);
                let place = Rect { x: area.x + area.w - w, y: area.y + (area.h - BUTTON) / 2.0, w, h: BUTTON };
                self.canvas(place, button, false, 0.0, run(row));
                self.last_radius(round);
            }
        }
    }

    /// The buttons of a row, or of an edge.
    fn chips(&self, part: &Value, edge: Option<Edge>) -> Vec<Chip> {
        let store = self.context.store;
        part["entities"].as_array().into_iter().flatten().map(as_config).map(|config| {
            let id = config["entity"].as_str().unwrap_or("");
            let entity = self.entity(&config["entity"]);
            let named = flag(&config["show_name"], false) && entity.is_some() || !config["name"].is_null() && flag(&config["show_name"], true);
            let name = match entity {
                Some(entity) => format::name(entity, &config["name"]),
                None => config["name"].as_str().unwrap_or("").to_string(),
            };
            let shows_icon = flag(&config["show_icon"], true);
            let picture = entity.filter(|_| shows_icon).and_then(|e| self.chip_picture(e, &config));
            let icon = (shows_icon && picture.is_none()).then(|| match (entity, config["icon"].as_str()) {
                (Some(entity), _) => (format::icon(store, entity, &config["icon"]), self.chip_color(entity)),
                (None, Some(icon)) => (format::glyph(icon), self.palette.secondary),
                (None, None) => (format::glyph("mdi:alert"), rgb(0xfce588)),
            });
            let default = match edge {
                Some(_) => "toggle",
                None if toggles_by_default(id) => "toggle",
                None => "more-info",
            };
            let mut tap = or(&config["tap_action"], json!({"action": default}));
            if edge.is_some() && domain(id) == "scene" {
                tap = json!({"action": "perform-action", "perform_action": "scene.turn_on", "target": {"entity_id": id}});
            }
            let actions = Actions {
                entity: Some(id.to_string()),
                tap,
                hold: or(&config["hold_action"], json!({"action": "more-info"})),
                double: config["double_tap_action"].clone(),
                ..silent()
            };
            let actions = if entity.is_some() { actions } else { silent() };
            Chip { icon, picture, name: if named { name } else { String::new() }, actions }
        }).collect()
    }

    /// Only what is active has the colour of its state.
    fn chip_color(&self, entity: &Entity) -> Color {
        let own = color::state_color(entity, self.disabled).is_some();
        if own && (color::is_active(entity) || entity.state == "unavailable") {
            rgb(color::icon_color(entity, None, self.disabled))
        } else {
            self.palette.secondary
        }
    }

    fn chip_picture(&self, entity: &Entity, config: &Value) -> Option<Shown> {
        if let Some(image) = config["image"].as_str().filter(|i| !i.is_empty()) {
            return Some(Shown { key: image.into(), source: image.into(), ..Default::default() });
        }
        let has_own = ["entity_picture_local", "entity_picture"].iter().any(|key| entity.attr_str(key).is_some_and(|p| !p.is_empty()));
        let (key, source) = self.entity_image(&entity.id).filter(|_| has_own && config["icon"].is_null())?;
        Some(Shown { key, source, ..Default::default() })
    }

    fn draw_chips(&mut self, chips: Vec<Chip>, area: Rect) {
        let palette = self.palette;
        let (places, _) = flow(&chips, area.w);
        for (chip, place) in chips.into_iter().zip(places) {
            let mut canvas = Canvas::default();
            let round = BUTTON / 2.0;
            canvas.fill(block(0.0, 0.0, place.w, BUTTON, round, round), palette.text.with_alpha(0.15));
            let mut x = 16.0;
            if chip.icon.is_some() || chip.picture.is_some() {
                x = GAP + CHIP_ICON + GAP;
            }
            if let Some((icon, color)) = &chip.icon {
                canvas.icon(icon, GAP + CHIP_ICON / 2.0, round + 0.6, CHIP_ICON, *color);
            }
            if !chip.name.is_empty() {
                let name = fit(&chip.name, CHIP_FONT, false, place.w - x - 16.0);
                canvas.text(&name, x, round - 0.5, CHIP_FONT, palette.text, false, Align::Left);
            }
            let place = Rect { x: area.x + place.x, y: area.y + place.y, ..place };
            self.canvas(place, canvas, false, 0.0, chip.actions);
            self.last_radius(round);
            if chip.picture.is_some() {
                let place = Rect { x: place.x + GAP, y: place.y + (BUTTON - CHIP_ICON) / 2.0, w: CHIP_ICON, h: CHIP_ICON };
                self.image(chip.picture, place, CORNER, false, CHIP_ICON / 2.0, 1.0, silent());
                if let Some(item) = self.last_picture() {
                    (item.radius, item.square_top, item.square_bottom) = (CHIP_ICON / 2.0, false, false);
                }
            }
        }
    }

    /// Height of an edge inside the border of a card, with the room between it and the rows.
    /// Without an edge it is the room that is left there.
    pub(crate) fn edge_height(&self, part: &Value, edge: Edge, width: f32) -> f32 {
        let room = if edge == Edge::Header { LINE_ROOM } else { 0.0 };
        match kind(part) {
            _ if part.is_null() => if edge == Edge::Footer { 16.0 } else { 0.0 },
            "buttons" => {
                let chips = flow(&self.chips(part, Some(edge)), width - 2.0 * SIDE).1;
                match edge {
                    Edge::Header => 16.0 + chips + GAP + 1.0 + LINE_ROOM,
                    Edge::Footer => LINE_ROOM + 1.0 + LINE_ROOM + GAP + chips + 16.0,
                    Edge::Below => chips + 2.0 * GAP,
                }
            }
            "picture" => part["image"].as_str().and_then(|image| self.aspect(image)).unwrap_or(0.0) * width + room,
            "graph" => width / 5.0 + room,
            _ => ROW + room,
        }
    }

    /// Draws an edge into its place, which has the height from above.
    pub(crate) fn edge(&mut self, part: &Value, edge: Edge, area: Rect) {
        let room = if edge == Edge::Header { LINE_ROOM } else { 0.0 };
        let place = Rect { h: area.h - room, ..area };
        match kind(part) {
            _ if part.is_null() => {}
            "buttons" => {
                let (chips_at, line_at) = match edge {
                    Edge::Header => (16.0, Some(area.h - LINE_ROOM - 1.0)),
                    Edge::Footer => (2.0 * LINE_ROOM + 1.0 + GAP, Some(LINE_ROOM)),
                    Edge::Below => (GAP, None),
                };
                if let Some(y) = line_at {
                    let mut canvas = Canvas::default();
                    canvas.fill(format!("M 0 0 H {:.1} V 1 H 0 Z", area.w), self.palette.divider);
                    self.canvas(Rect { y: area.y + y, h: 1.0, ..area }, canvas, false, 0.0, silent());
                }
                let chips = self.chips(part, Some(edge));
                self.draw_chips(chips, Rect { x: area.x + SIDE, y: area.y + chips_at, w: area.w - 2.0 * SIDE, h: 0.0 });
            }
            "picture" => {
                let image = part["image"].as_str().unwrap_or("").to_string();
                let shown = Shown { key: image.clone(), source: image, ..Default::default() };
                if place.h < 1.0 {
                    // It gets its place once its size is known.
                    return self.want(&shown, area.w);
                }
                let actions = Actions {
                    tap: or(&part["tap_action"], none()),
                    hold: or(&part["hold_action"], none()),
                    double: part["double_tap_action"].clone(),
                    ..silent()
                };
                let (radius, framed) = (self.corner(), self.frame.is_some());
                self.image(Some(shown), place, 0, false, radius, 1.0, actions);
                if let Some(item) = self.last_picture().filter(|_| !framed) {
                    (item.square_top, item.square_bottom) = (edge != Edge::Header, edge == Edge::Header);
                }
            }
            "graph" => {
                let Some(footer) = Footer::of(part) else { return self.notice(place, "This graph has no entity") };
                let mut canvas = Canvas::default();
                let radius = if edge == Edge::Header { 0.0 } else { self.lower_corners(Rect { h: place.h + 1.0, ..place })[0] };
                let readings = self.readings(&footer);
                if !sparkline::draw(&mut canvas, &footer, &readings, self.now, 0.0, place.h, (place.w, place.h), radius, rgb(0xff9800)) {
                    let text = format::text(self.context.store, "no_history");
                    canvas.text(text, place.w / 2.0, place.h / 2.0, FONT, self.palette.secondary, false, Align::Center);
                }
                let actions = Actions { entity: Some(footer.entity), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
                self.canvas(place, canvas, false, 0.0, actions);
            }
            other => self.notice(place, &format!("\"{other}\" is not supported here")),
        }
    }
}

/// What the button of a row does.
fn run(row: &Value) -> Actions {
    let entity = row["entity"].as_str();
    let default = match (kind(row), entity) {
        ("button", Some(id)) if toggles_by_default(id) => json!({"action": "toggle"}),
        ("button", Some(_)) => json!({"action": "more-info"}),
        ("button", None) => none(),
        _ => json!({
            "action": "perform-action",
            "perform_action": or(&row["action"], row["service"].clone()),
            "data": or(&row["data"], row["service_data"].clone()),
        }),
    };
    let hold = if entity.is_some() { json!({"action": "more-info"}) } else { none() };
    Actions {
        entity: entity.map(str::to_string),
        tap: or(&row["tap_action"], default),
        hold: or(&row["hold_action"], hold),
        double: row["double_tap_action"].clone(),
        ..silent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::{Feed, Store};
    use crate::{Item, Kind};
    use slint::Model;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "light.a": {"s": "on", "a": {"friendly_name": "Lamp"}, "lc": 0.0},
            "scene.a": {"s": "unknown", "a": {"friendly_name": "Evening"}, "lc": 0.0},
            "sensor.a": {"s": "20", "a": {"friendly_name": "Heat", "unit_of_measurement": "°C"}, "lc": 0.0},
            "sensor.time": {"s": "1970-01-01T00:00:00+00:00", "a": {"device_class": "timestamp", "since": "1970-01-01T00:00:00+00:00"}, "lc": 0.0},
            "weather.a": {"s": "sunny", "a": {"wind_speed": 3.5, "wind_speed_unit": "km/h"}, "lc": 0.0},
        }}));
        store
    }

    fn show(card: Value) -> View {
        let store = store();
        let view = Builder::new(&store, 500.0, true, 3600.0 * 3.0).view(&json!({"cards": [card]}));
        assert_eq!(view.items.len(), view.actions.len());
        view
    }

    fn rows(rows: Value) -> View {
        show(json!({"type": "entities", "entities": rows}))
    }

    fn texts(item: &Item) -> Vec<String> {
        item.labels.iter().map(|l| l.text.to_string()).filter(|t| t.chars().all(|c| c < '\u{f0000}')).collect()
    }

    fn all(view: &View) -> Vec<String> {
        view.items.iter().flat_map(texts).collect()
    }

    fn taps(view: &View) -> Vec<String> {
        view.actions.iter().filter(|a| a.tap["action"].as_str().is_some_and(|t| t != "none")).map(|a| a.tap["action"].as_str().unwrap().into()).collect()
    }

    #[test]
    fn buttons_do_what_they_are_told() {
        let view = rows(json!([
            {"type": "button", "entity": "light.a"}, {"type": "button", "entity": "sensor.a", "action_name": "Look"}, {"type": "button", "name": "Nothing"},
            {"type": "call-service", "name": "Service", "service": "light.turn_on", "service_data": {"entity_id": "light.a"}},
            {"type": "perform-action", "name": "Action", "action": "light.turn_off"},
        ]));
        assert_eq!(all(&view), ["Lamp", "Run", "Heat", "Look", "Nothing", "Run", "Service", "Run", "Action", "Run"]);
        assert_eq!(taps(&view), ["toggle", "more-info", "perform-action", "perform-action"]);
        let service = view.actions.iter().find(|a| a.tap["perform_action"] == "light.turn_on").unwrap();
        assert_eq!(service.tap["data"], json!({"entity_id": "light.a"}));
    }

    #[test]
    fn texts_and_links() {
        let view = rows(json!([
            {"type": "text", "name": "Name", "text": "Text"}, {"type": "weblink", "url": "/lovelace/a"}, {"type": "weblink", "url": "https://a.b", "name": "Page"},
            {"type": "cast", "view": "a"}, {"type": "cast", "view": "a", "hide_if_unavailable": true},
        ]));
        assert_eq!(all(&view), ["Name", "Text", "/lovelace/a", "Page", "Cast API unavailable", "Home Assistant Cast"]);
        assert_eq!(taps(&view), ["url", "url"]);
    }

    #[test]
    fn a_row_of_buttons_breaks() {
        let entities = json!(["light.a", {"entity": "light.a", "show_name": true}, {"entity": "sensor.a", "name": "Own", "show_icon": false}, "light.gone"]);
        let view = rows(json!([{"type": "buttons", "entities": entities}]));
        assert_eq!(all(&view), ["Lamp", "Own"]);
        // What does not exist cannot be used.
        assert_eq!(taps(&view), ["toggle", "toggle", "more-info"]);
        let many = vec!["light.a"; 20];
        let height = |list: Value| rows(json!([{"type": "buttons", "entities": list}])).height;
        assert_eq!(height(json!(many)) - height(json!(["light.a"])), 2.0 * (BUTTON + GAP));
    }

    #[test]
    fn edges_have_their_room() {
        let card = |more: Value| {
            let mut card = json!({"type": "entities", "entities": ["light.a"]});
            card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            show(card)
        };
        let plain = card(json!({})).height;
        let buttons = json!({"type": "buttons", "entities": ["light.a", "scene.a"]});
        let view = card(json!({"header": buttons, "footer": buttons}));
        assert_eq!(view.height - plain, 73.0 + 73.0);
        assert_eq!(taps(&view).iter().filter(|t| *t == "perform-action").count(), 2, "scenes are turned on");
        let graph = json!({"type": "graph", "entity": "sensor.a", "hours_to_show": 12});
        let view = card(json!({"header": graph, "footer": graph}));
        let width = view.items[0].w - 2.0;
        assert!((view.height - plain - 2.0 * width / 5.0).abs() < 0.01, "{}", view.height);
        // An unknown picture has no height yet, but is asked for.
        let view = card(json!({"footer": {"type": "picture", "image": "/local/a.png"}}));
        assert_eq!((view.height - plain, view.pictures.len()), (-16.0, 1));
        let feeds = crate::client::feeds_of(&json!({"type": "entities", "entities": [], "header": graph}));
        assert_eq!(feeds, [Feed::History { entities: vec!["sensor.a".into()], hours: "12".into() }]);
    }

    #[test]
    fn a_first_section_has_a_line_below_a_title() {
        let lines = |card: Value| show(card).items.iter().find(|i| i.kind == Kind::Section).unwrap().vertical;
        let rows = json!([{"type": "section", "label": "A"}, "light.a"]);
        assert!(!lines(json!({"type": "entities", "entities": rows})));
        assert!(lines(json!({"type": "entities", "entities": rows, "title": "T"})));
    }

    #[test]
    fn attributes_and_times() {
        let view = rows(json!([
            {"type": "attribute", "entity": "weather.a", "attribute": "wind_speed"},
            {"type": "attribute", "entity": "weather.a", "attribute": "wind_speed", "prefix": "about", "suffix": "knots"},
            {"type": "attribute", "entity": "weather.a", "attribute": "missing"},
            {"type": "attribute", "entity": "sensor.time", "attribute": "since", "time_format": "total"},
            "sensor.time",
            {"type": "sensor-entity", "entity": "sensor.time", "time_format": {"type": "total"}},
        ]));
        let values: Vec<_> = view.items.iter().filter(|i| i.kind == Kind::Row).map(|i| i.value.to_string()).collect();
        assert_eq!(values, ["3.5 km/h", "about 3.5 knots", "—", "3 hours", "3 hours ago", "3 hours"]);
    }
}
