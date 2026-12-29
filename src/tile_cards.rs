//! Cards that look like a tile: a shortcut, and an alert about an entity.

use crate::Kind;
use crate::canvas::rgb;
use crate::card::{Card, GridSize};
use crate::cards::{Actions, Builder, flag, grid_size, none, or, tile_height};
use crate::grid::Rect;
use crate::store::Entity;
use crate::{color, css, format, links};
use serde_json::Value;
use slint::Color;

pub(crate) struct Shortcut;
pub(crate) struct Alert;

/// Milliseconds between two steps of a pulsing alert.
const STEP: u64 = 100;

pub(crate) fn vertical(card: &Value) -> bool {
    flag(&card["vertical"], false)
}

pub(crate) fn size(card: &Value) -> GridSize {
    let (columns, rows) = if vertical(card) { (3, 2) } else { (6, 1) };
    GridSize { columns: Some(6), rows: Some(rows), min_columns: columns, min_rows: rows }
}

pub(crate) fn masonry(card: &Value) -> f32 {
    if vertical(card) { 2.0 } else { 1.0 }
}

pub(crate) fn filled(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

impl Card for Shortcut {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        size(card)
    }

    fn height(&self, _ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        tile_height(card, filled(&card["description"]).is_some())
    }

    /// The name of a script is that of its entity.
    fn entities(&self, card: &Value) -> Vec<String> {
        let script = links::service(&card["tap_action"]).filter(|s| s.starts_with("script."));
        script.map(str::to_string).into_iter().collect()
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let (label, icon) = target(ui, &card["tap_action"]);
        let label = filled(&card["label"]).map_or(label, str::to_string);
        let icon = filled(&card["icon"]).map_or(icon, str::to_string);
        let color = filled(&card["color"]).and_then(|name| ui.any_color(name)).unwrap_or(rgb(0x009ac7));
        let fixed = ui.in_section && grid_size(card).1.is_some();
        let actions = Actions { tap: or(&card["tap_action"], none()), hold: or(&card["hold_action"], none()), double: card["double_tap_action"].clone(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        ui.push(Kind::Tile, area, |item| {
            item.icon = format::glyph(&icon).into();
            item.has_color = true;
            item.color = color;
            item.primary = label.into();
            item.secondary = card["description"].as_str().unwrap_or("").into();
            item.vertical = vertical(card);
            item.fixed = fixed;
        }, actions);
    }
}

/// Name and icon of what an action does.
pub(crate) fn target(ui: &Builder, action: &Value) -> (String, String) {
    let store = ui.context.store;
    let known = |key: &str| store.links.get(key).cloned().unwrap_or_default();
    match action["action"].as_str().unwrap_or("none") {
        "navigate" => {
            let link = known(action["navigation_path"].as_str().unwrap_or(""));
            (link.label.unwrap_or_default(), link.icon.unwrap_or_else(|| "mdi:link".into()))
        }
        "perform-action" | "call-service" => {
            let Some(service) = links::service(action) else { return (String::new(), "mdi:room-service".into()) };
            let link = known(service);
            let script = || store.get(service).map(|e| format::name(e, &Value::Null));
            let domain = crate::store::domain(service);
            let icon = link.icon.or_else(|| store.component_icons[domain]["_"]["default"].as_str().map(str::to_string));
            (link.label.or_else(script).unwrap_or_else(|| service.into()), icon.unwrap_or_else(|| links::domain_icon(domain).into()))
        }
        "assist" => ("Assist".into(), "mdi:microphone".into()),
        "url" => (action["url_path"].as_str().unwrap_or("").into(), "mdi:open-in-new".into()),
        _ => (String::new(), "mdi:link".into()),
    }
}

/// Whether the state is one to be warned about.
pub(crate) fn is_active(entity: &Entity) -> bool {
    let state = entity.state.as_str();
    match entity.domain() {
        "alarm_control_panel" => state == "triggered",
        "cover" => state == "open",
        "lock" => matches!(state, "jammed" | "unlocked" | "open"),
        _ => state == "on",
    }
}

/// Whether there is something to be warned about, and the colour of an alert.
pub(crate) fn alert_color(ui: &Builder, card: &Value, entity: &Entity) -> (bool, Option<Color>) {
    let active = is_active(entity);
    let (key, default) = if active { ("alert_color", "state") } else { ("clear_color", "none") };
    let color = match card[key].as_str().unwrap_or(default) {
        "none" => None,
        "state" => color::state_color(entity, ui.disabled).map(rgb),
        name => ui.any_color(name),
    };
    (active, color)
}

pub(crate) fn problem(card: &Value) -> Option<&'static str> {
    let Some(id) = card["entity"].as_str().filter(|id| id.contains('.')) else { return Some("Invalid configuration") };
    let known = matches!(crate::store::domain(id), "alarm_control_panel" | "binary_sensor" | "cover" | "lock");
    (!known).then_some("Specify an entity from within the alarm_control_panel, binary_sensor, cover, lock domains")
}

impl Card for Alert {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        size(card)
    }

    fn height(&self, _ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        tile_height(card, !flag(&card["hide_state"], false))
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if let Some(problem) = problem(card) {
            return ui.notice(area, problem);
        }
        let Some(entity) = ui.entity(&card["entity"]) else {
            return ui.missing(area, &card["entity"]);
        };
        let store = ui.context.store;
        let (active, color) = alert_color(ui, card, entity);
        let pulse = active && color.is_some() && flag(&card["pulse"], false);
        let secondary = if flag(&card["hide_state"], false) {
            String::new()
        } else {
            // Seconds are counted while the change is new.
            ui.ticking |= ui.now - entity.last_changed < 60.0;
            let mut text = format!("{} · {}", format::state(store, entity), format::short_relative_time(store, entity.last_changed, ui.now));
            if let Some(room) = store.links.get(&entity.id).and_then(|l| l.label.as_deref()) {
                text = format!("{text} · {room}");
            }
            text
        };
        let actions = Actions {
            entity: Some(entity.id.clone()),
            tap: card["tap_action"].clone(),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            ..Default::default()
        };
        let quiet = ui.palette.secondary;
        // In a section, the original does not fill its rows.
        let area = if ui.in_section { Rect { h: self.height(ui, card, area.w), ..area } } else { area };
        ui.push(Kind::Tile, area, |item| {
            item.icon = format::icon(store, entity, &card["icon"]).into();
            item.has_color = true;
            item.color = color.unwrap_or(quiet);
            item.primary = format::name(entity, &card["name"]).into();
            item.secondary = secondary.into();
            item.vertical = vertical(card);
            item.wash = if color.is_some() { 0.3 } else { 0.0 };
            item.pulse = pulse;
        }, actions);
        if pulse {
            ui.beats(STEP);
        }
    }
}

impl Builder<'_> {
    /// A colour of Home Assistant, or any of CSS.
    pub(crate) fn any_color(&self, name: &str) -> Option<Color> {
        match name {
            "primary-text" => Some(self.palette.text),
            "secondary-text" => Some(self.palette.secondary),
            _ => color::named(name, self.disabled).map(rgb).or_else(|| css::color(name, &self.palette)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::links::Link;
    use crate::store::Store;
    use serde_json::json;

    const NOW: f64 = 1_767_614_400.0;

    fn store(language: &str) -> Store {
        let mut store = Store::new(language);
        let state = |state: &str, name: &str, ago: f64| json!({"s": state, "lc": NOW - ago, "a": {"friendly_name": name}});
        store.apply_states(&json!({"a": {
            "lock.door": state("unlocked", "Door", 300.0), "binary_sensor.smoke": state("off", "Smoke", 20.0),
            "script.night": state("off", "Good night", 0.0),
        }}));
        store.links.insert("lock.door".into(), Link { label: Some("Hall".into()), icon: None });
        store.links.insert("/a/b".into(), Link { label: Some("Attic".into()), icon: Some("mdi:sofa".into()) });
        store
    }

    fn view(store: &Store, card: Value) -> View {
        Builder::new(store, 400.0, true, NOW).view(&json!({"cards": [card]}))
    }

    #[test]
    fn shortcuts_describe_their_target() {
        let store = store("en");
        let texts = |card: Value| {
            let item = view(&store, card).items[0].clone();
            (item.primary.to_string(), item.secondary.to_string(), item.icon.to_string())
        };
        let icon = format::glyph;
        let go = json!({"action": "navigate", "navigation_path": "/a/b"});
        assert_eq!(texts(json!({"type": "shortcut", "tap_action": go})), ("Attic".into(), "".into(), icon("mdi:sofa")));
        let own = json!({"type": "shortcut", "tap_action": go, "label": "Up", "description": "Stairs", "icon": "mdi:stairs"});
        assert_eq!(texts(own), ("Up".into(), "Stairs".into(), icon("mdi:stairs")));
        let call = |name: &str| json!({"type": "shortcut", "tap_action": {"action": "perform-action", "perform_action": name}});
        assert_eq!(texts(call("script.night")), ("Good night".into(), "".into(), icon("mdi:script-text")));
        assert_eq!(texts(call("unknown.thing")), ("unknown.thing".into(), "".into(), icon("mdi:room-service")));
        assert_eq!(Shortcut.entities(&call("script.night")), ["script.night"]);
        assert!(Shortcut.entities(&call("light.turn_on")).is_empty());
        let plain = view(&store, json!({"type": "shortcut", "label": "A"}));
        assert!(!plain.items[0].tappable && plain.items[0].color == rgb(0x009ac7));
    }

    #[test]
    fn alerts_are_coloured_while_active() {
        let store = store("en");
        let door = view(&store, json!({"type": "alert", "entity": "lock.door"}));
        let item = &door.items[0];
        assert_eq!((item.primary.as_str(), item.secondary.as_str()), ("Door", "Unlocked · 5 min. ago · Hall"));
        assert_eq!((item.color, item.wash, item.pulse, door.beat, door.ticking), (rgb(0xf44336), 0.3, false, None, false));
        let quiet = view(&store, json!({"type": "alert", "entity": "binary_sensor.smoke", "pulse": true, "alert_color": "blue"}));
        let item = &quiet.items[0];
        assert_eq!((item.secondary.as_str(), item.wash, item.pulse, quiet.beat, quiet.ticking), ("Off · 20 sec. ago", 0.0, false, None, true));
        let green = view(&store, json!({"type": "alert", "entity": "binary_sensor.smoke", "clear_color": "green", "hide_state": true}));
        assert_eq!((green.items[0].color, green.items[0].wash, green.items[0].secondary.as_str()), (rgb(0x4caf50), 0.3, ""));
        let pulsing = view(&store, json!({"type": "alert", "entity": "lock.door", "pulse": true, "alert_color": "#123456"}));
        assert_eq!((pulsing.items[0].pulse, pulsing.beat, pulsing.items[0].color), (true, Some(STEP), rgb(0x123456)));
        let section = json!({"sections": [{"cards": [{"type": "alert", "entity": "lock.door", "vertical": true}]}]});
        assert_eq!(Builder::new(&store, 400.0, true, NOW).view(&section).items[0].h, 102.8);
        assert!(view(&store, json!({"type": "alert", "entity": "light.a"})).items[0].primary.starts_with("Specify an entity"));
    }

    #[test]
    fn sizes_are_those_of_the_original() {
        for name in ["shortcut", "alert"] {
            let size = |card: Value| crate::card::find(name).unwrap().grid_size(&card);
            assert_eq!(size(json!({})), GridSize { columns: Some(6), rows: Some(1), min_columns: 6, min_rows: 1 });
            assert_eq!(size(json!({"vertical": true})), GridSize { columns: Some(6), rows: Some(2), min_columns: 3, min_rows: 2 });
        }
    }
}
