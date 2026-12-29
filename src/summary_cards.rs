//! Tiles of automatic dashboards: a button for several entities, summaries of the home, and what is to do for
//! administrators.
//!
//! Rules and sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::canvas::{Canvas, block, rgb};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, BORDER, Builder, flag, grid_size, is_action, none, or, tile_height};
use crate::energy::{Known, Range, short};
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::store::{Entity, Feed, Store, domain};
use crate::summaries::Summary;
use crate::tile_cards::{filled, is_active, masonry, size, vertical};
use crate::{color, format};
use serde_json::{Value, json};
use slint::Color;

/// What an update has to support to be installed.
const INSTALL: u64 = 1;
/// A battery is low up to this level.
const LOW: f64 = 20.0;
/// These warn about a danger.
const DANGERS: [&str; 6] = ["carbon_monoxide", "gas", "glass_break", "moisture", "safety", "smoke"];

pub(crate) struct ToggleGroup;
pub(crate) struct HomeSummary;

/// Cards for administrators that count what is to do.
pub(crate) enum Todo {
    Repairs,
    Updates,
    Discovered,
}

// ----- A button for several entities -----

fn members(card: &Value) -> Vec<&str> {
    card["entities"].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The action that switches all of a domain.
fn service(domain: &str, on: bool) -> &'static str {
    match (domain, on) {
        ("button" | "input_button", _) => "press",
        ("cover", true) => "open_cover",
        ("cover", false) => "close_cover",
        ("lock", true) => "unlock",
        ("lock", false) => "lock",
        ("valve", true) => "open_valve",
        ("valve", false) => "close_valve",
        ("scene", _) | (_, true) => "turn_on",
        _ => "turn_off",
    }
}

impl Card for ToggleGroup {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        size(card)
    }

    /// It has no border.
    fn height(&self, _ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        tile_height(card, filled(&card["title"]).is_some()) - BORDER
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let ids = members(card);
        let Some(first) = ids.first() else { return ui.notice(area, "Entities are required") };
        let store = ui.context.store;
        let on: Vec<&Entity> = ids.iter().filter_map(|id| store.get(id)).filter(|e| color::is_active(e)).collect();
        let label = match on.len() {
            0 => format::text(store, "toggle.none").to_string(),
            all if all == ids.len() => format::text(store, "toggle.all").into(),
            some => {
                let text = store.locale.counted("toggle.some", some as u64).unwrap_or_default();
                text.replace("{on_count}", &some.to_string()).replace("{total_count}", &ids.len().to_string())
            }
        };
        let tint = on.first().and_then(|first| match filled(&card["color"]) {
            Some(name) => ui.any_color(name),
            None => color::state_color(first, ui.disabled).map(rgb),
        });
        let (primary, secondary) = match filled(&card["title"]) {
            Some(title) => (title.to_string(), label),
            None => (label, String::new()),
        };
        let kind = domain(first);
        let press = json!({"action": "perform-action", "perform_action": format!("{kind}.{}", service(kind, on.is_empty())), "data": {"entity_id": ids}});
        let fixed = ui.in_section && grid_size(card).1.is_some();
        // A tile leaves room for the border that this one does not have.
        let half = BORDER / 2.0;
        let area = Rect { x: area.x - half, y: area.y - half, w: area.w + BORDER, h: area.h + BORDER };
        let quiet = rgb(0x9e9e9e);
        ui.push(Kind::Tile, area, |item| {
            item.icon = format::glyph("mdi:power").into();
            item.has_color = true;
            item.color = tint.unwrap_or(quiet);
            item.primary = primary.into();
            item.secondary = secondary.into();
            item.vertical = vertical(card);
            item.fixed = fixed;
            item.bare = true;
        }, Actions { tap: none(), hold: none(), icon_tap: press, icon_hold: none(), ..Default::default() });
    }
}

// ----- Tiles that count something -----

/// What such a tile shows. The text is `None` while it is loading.
struct Shown {
    icon: &'static str,
    color: Color,
    label: String,
    text: Option<String>,
}

impl Builder<'_> {
    fn counting_tile(&mut self, card: &Value, area: Rect, shown: Shown, tap: Value, wash: f32) {
        let actions = Actions { tap, hold: or(&card["hold_action"], none()), double: card["double_tap_action"].clone(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        let fixed = self.in_section && grid_size(card).1.is_some();
        let loading = shown.text.is_none();
        self.push(Kind::Tile, area, |item| {
            item.icon = format::glyph(shown.icon).into();
            item.has_color = true;
            item.color = shown.color;
            item.primary = shown.label.into();
            // While it is loading, its line stays free.
            item.secondary = shown.text.unwrap_or_else(|| " ".into()).into();
            item.vertical = vertical(card);
            item.fixed = fixed;
            item.wash = wash;
        }, actions);
        if loading {
            let (x, y) = if vertical(card) { (8.0, area.h / 2.0 + 28.0) } else { (56.0, area.h / 2.0 + 7.0) };
            let place = Rect { x: area.x + x, y: area.y + y, w: (area.w - x - 12.0).max(1.0), h: 9.0 };
            let mut canvas = Canvas::default();
            canvas.fill(block(0.0, 0.0, place.w, place.h, 4.0, 4.0), rgb(if self.dark { 0x2a2a2a } else { 0xd8d8d8 }));
            self.canvas(place, canvas, false, 0.0, silent());
        }
    }
}

fn states<'s>(store: &'s Store, summary: Summary) -> Vec<&'s Entity> {
    store.summaries.of(summary).iter().filter_map(|id| store.get(id)).collect()
}

/// The counted text, or the one for none.
fn count_or(store: &Store, count: usize, key: &str, none: &'static str) -> String {
    if count > 0 { format::counted(store, key, count) } else { format::text(store, none).into() }
}

fn alerts(card: &Value) -> impl Iterator<Item = &Value> {
    card["alert_entities"].as_array().into_iter().flatten()
}

fn warns(store: &Store, alert: &Value) -> bool {
    alert["entity"].as_str().and_then(|id| store.get(id)).is_some_and(is_active)
}

/// Whether it is only a warning, and no alarm.
fn is_warning(store: &Store, alert: &Value) -> bool {
    match alert["severity"].as_str() {
        Some(severity) => severity == "warning",
        None => match alert["entity"].as_str().and_then(|id| store.get(id)) {
            Some(entity) if entity.domain() == "alarm_control_panel" => false,
            Some(entity) if entity.domain() == "binary_sensor" => !entity.attr_str("device_class").is_some_and(|c| DANGERS.contains(&c)),
            _ => true,
        },
    }
}

fn climate(store: &Store) -> String {
    let values = states(store, Summary::Climate).into_iter().filter_map(|e| e.state.parse::<f64>().ok()).filter(|v| v.is_finite() && *v != 0.0);
    let (low, high) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)));
    if low > high {
        return String::new();
    }
    let [low, high] = [low, high].map(|v| format::rounded(v, 1, 1, &store.locale));
    if low == high { format!("{low}°") } else { format!("{low} - {high}°") }
}

fn security(store: &Store, card: &Value) -> String {
    let warnings = alerts(card).filter(|a| is_warning(store, a) && warns(store, a)).count();
    let warnings = (warnings > 0).then(|| format::counted(store, "summary.warnings.count", warnings));
    let known = states(store, Summary::Security);
    if known.is_empty() {
        return warnings.unwrap_or_default();
    }
    let open = known.iter().filter(|e| e.domain() == "lock" && matches!(e.state.as_str(), "unlocked" | "jammed" | "open")).count();
    let disarmed = known.iter().filter(|e| e.domain() != "lock" && e.state == "disarmed").count();
    let state = if open > 0 {
        Some(format::counted(store, "summary.locks.count", open))
    } else if disarmed > 0 {
        Some(format::counted(store, "summary.alarms.count", disarmed))
    } else {
        warnings.is_none().then(|| format::text(store, "summary.security.none").into())
    };
    warnings.into_iter().chain(state).collect::<Vec<_>>().join(", ")
}

fn maintenance(store: &Store) -> String {
    let known = states(store, Summary::Maintenance);
    let charging = |e: &Entity| store.summaries.chargers.get(&e.id).and_then(|id| store.get(id)).is_some_and(|c| c.state == "on");
    let class = |e: &Entity| e.attr_str("device_class").unwrap_or("").to_string();
    let low = known.iter().filter(|e| match e.domain() {
        "binary_sensor" => e.state == "on" && class(e) == "battery",
        _ => e.state.parse::<f64>().is_ok_and(|v| v <= LOW) && !charging(e),
    });
    let counts = [
        ("summary.batteries.count", low.count()),
        ("summary.problems.count", known.iter().filter(|e| e.state == "on" && class(e) == "problem").count()),
        ("summary.unavailable.count", known.iter().filter(|e| e.state == "unavailable").count()),
    ];
    let parts: Vec<String> = counts.into_iter().filter(|c| c.1 > 0).map(|(key, count)| format::counted(store, key, count)).collect();
    if parts.is_empty() { format::text(store, "summary.maintenance.none").into() } else { parts.join(", ") }
}

impl Card for HomeSummary {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        size(card)
    }

    fn height(&self, _ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        tile_height(card, true)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let store = ui.context.store;
        let in_state = |summary, state: &str| states(store, summary).iter().filter(|e| e.state == state).count();
        let (icon, tint, label, text) = match card["summary"].as_str().unwrap_or("") {
            "alerts" => {
                let count = alerts(card).filter(|a| warns(store, a)).count();
                ("mdi:alarm-plus", 0xf44336, "summary.alerts", Some(if count > 0 { format::counted(store, "summary.alerts.count", count) } else { String::new() }))
            }
            "light" => ("mdi:lamps", 0xffc107, "panel.light", Some(count_or(store, in_state(Summary::Light, "on"), "summary.light.count", "summary.light.none"))),
            "climate" => ("mdi:home-thermometer", 0xff6f22, "panel.climate", Some(climate(store))),
            "security" => ("mdi:security", 0x607d8b, "panel.security", Some(security(store, card))),
            "media_players" => {
                let count = in_state(Summary::Media, "playing");
                ("mdi:multimedia", 0x2196f3, "summary.media_players", Some(count_or(store, count, "summary.media_players.count", "summary.media_players.none")))
            }
            "maintenance" => ("mdi:wrench", 0x9e9e9e, "panel.maintenance", Some(maintenance(store))),
            "energy" => {
                let today = ui.clock().date_naive().to_string();
                let known = Range::parse(&today, &today).map(|day| ui.ask_energy("today", day.feed()));
                let used = match known {
                    Some(Ok(Known::There(energy))) => Some(short(store, energy.flows.used_total, "kWh", None, None)),
                    _ => None,
                };
                ("mdi:lightning-bolt", 0xffc107, "summary.energy", used)
            }
            "persons" => ("mdi:account-multiple", 0x4caf50, "summary.persons", Some(count_or(store, in_state(Summary::Persons, "home"), "summary.persons.count", "summary.persons.none"))),
            _ => return ui.notice(area, "Invalid configuration"),
        };
        let shown = Shown { icon, color: rgb(tint), label: format::text(store, label).into(), text };
        let wash = if card["summary"] == "alerts" { 0.3 } else { 0.0 };
        ui.counting_tile(card, area, shown, or(&card["tap_action"], none()), wash);
    }
}

// ----- For administrators -----

impl Todo {
    fn of(card: &Value) -> Option<Self> {
        match card["type"].as_str()? {
            "repairs" => Some(Self::Repairs),
            "updates" => Some(Self::Updates),
            "discovered-devices" => Some(Self::Discovered),
            _ => None,
        }
    }

    /// `None` while it is loading.
    fn count(&self, store: &Store) -> Option<usize> {
        match self {
            Self::Repairs => store.repairs,
            Self::Discovered => store.discovered.as_ref().map(|d| d.len()),
            Self::Updates => {
                store.summaries.lists.get(&Summary::Updates)?;
                let installs = |e: &&Entity| e.state == "on" && e.attr("supported_features").and_then(Value::as_u64).unwrap_or(0) & INSTALL > 0;
                Some(states(store, Summary::Updates).into_iter().filter(installs).count())
            }
        }
    }
}

/// Whether a card is only for others, or has nothing to show.
pub(crate) fn hidden(store: &Store, card: &Value) -> bool {
    Todo::of(card).is_some_and(|todo| !store.admin || flag(&card["hide_empty"], false) && todo.count(store) == Some(0))
}

impl Card for Todo {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        size(card)
    }

    fn height(&self, _ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        tile_height(card, true)
    }

    fn feeds(&self, _card: &Value) -> Vec<Feed> {
        match self {
            Self::Repairs => vec![Feed::Repairs],
            Self::Updates => vec![],
            Self::Discovered => vec![Feed::Discovered],
        }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let store = ui.context.store;
        let (icon, tint, label, count, none, path) = match self {
            Self::Repairs => ("mdi:wrench", 0xffa600, "repairs", "repairs.count", "repairs.none", "/config/repairs"),
            Self::Updates => ("mdi:package-up", 0x039be5, "updates", "updates.count", "updates.none", "/config/updates"),
            Self::Discovered => ("mdi:devices", 0x039be5, "discovered", "discovered.count", "discovered.none", "/config/integrations"),
        };
        let text = self.count(store).map(|n| count_or(store, n, count, none));
        let tap = &card["tap_action"];
        // Without a useful action, it opens the settings.
        let tap = if is_action(tap) { tap.clone() } else { json!({"action": "navigate", "navigation_path": path}) };
        ui.counting_tile(card, area, Shown { icon, color: rgb(tint), label: format::text(store, label).into(), text }, tap, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use std::collections::BTreeSet;

    fn store() -> Store {
        let mut store = Store::new("en");
        let state = |state: &str, class: &str| json!({"s": state, "a": {"device_class": class, "supported_features": 1}});
        store.apply_states(&json!({"a": {
            "light.a": state("on", ""), "light.b": state("off", ""), "lock.a": state("unlocked", ""), "lock.b": state("locked", ""), "alarm_control_panel.a": state("disarmed", ""),
            "sensor.t1": state("19.56", "temperature"), "sensor.t2": state("21", "temperature"), "sensor.t3": state("unknown", "temperature"),
            "sensor.low": state("20", "battery"), "sensor.full": state("80", "battery"), "sensor.charged": state("5", "battery"), "binary_sensor.plug": state("on", "battery_charging"),
            "binary_sensor.leak": state("on", "problem"), "sensor.gone": state("unavailable", "battery"),
            "binary_sensor.water": state("on", "moisture"), "binary_sensor.door": state("on", "door"),
            "person.a": state("home", ""), "media_player.a": state("idle", ""), "update.a": state("on", ""), "update.b": state("off", ""),
            "cover.a": state("open", ""), "cover.b": state("closed", ""),
        }}));
        let list = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        store.summaries.lists = [
            (Summary::Light, list(&["light.a", "light.b"])), (Summary::Climate, list(&["sensor.t1", "sensor.t2", "sensor.t3"])),
            (Summary::Security, list(&["lock.a", "lock.b", "alarm_control_panel.a"])), (Summary::Persons, list(&["person.a"])), (Summary::Media, list(&["media_player.a"])),
            (Summary::Maintenance, list(&["sensor.low", "sensor.full", "sensor.charged", "binary_sensor.leak", "sensor.gone"])), (Summary::Updates, list(&["update.a", "update.b"])),
        ].into();
        store.summaries.chargers = [("sensor.charged".to_string(), "binary_sensor.plug".to_string())].into();
        store.admin = true;
        store
    }

    fn view(store: &Store, card: Value) -> View {
        Builder::new(store, 440.0, true, 0.0).view(&json!({"cards": [card]}))
    }

    fn summary(store: &Store, name: &str) -> String {
        let alerts = json!([{"entity": "binary_sensor.water"}, {"entity": "binary_sensor.door"}, {"entity": "lock.b"}]);
        view(store, json!({"type": "home-summary", "summary": name, "alert_entities": alerts})).items[0].secondary.to_string()
    }

    #[test]
    fn summaries_count_like_the_original() {
        let mut store = store();
        for (name, text) in [
            ("light", "1 on"), ("climate", "19.6 - 21.0°"), ("security", "1 warning, 1 unlocked"), ("media_players", "No media playing"),
            ("maintenance", "1 low battery, 1 problem, 1 unavailable device"), ("persons", "1 person home"), ("alerts", "2 active alerts"),
        ] {
            assert_eq!(summary(&store, name), text, "{name}");
        }
        store.apply_states(&json!({"c": {"lock.a": {"+": {"s": "locked"}}, "binary_sensor.door": {"+": {"s": "off"}}, "light.a": {"+": {"s": "off"}}}}));
        assert_eq!((summary(&store, "security").as_str(), summary(&store, "light").as_str()), ("1 disarmed", "All off"));
        store.apply_states(&json!({"c": {"alarm_control_panel.a": {"+": {"s": "armed_home"}}}}));
        assert_eq!(summary(&store, "security"), "All secure");
        store.summaries = Default::default();
        assert_eq!((summary(&store, "security").as_str(), summary(&store, "climate").as_str()), ("", ""));
    }

    #[test]
    fn energy_waits_for_the_day() {
        let store = store();
        let view = view(&store, json!({"type": "home-summary", "summary": "energy"}));
        // The bar stands for a text that is still loading.
        assert_eq!((view.items.len(), view.feeds.len()), (2, 1));
        assert!(matches!(&view.feeds[0], Feed::Energy { start, end } if start == end));
        assert!(!view.items[0].tappable);
    }

    #[test]
    fn a_group_switches_all_of_it() {
        let store = store();
        let shown = |card: Value| {
            let view = view(&store, card);
            let item = &view.items[0];
            let call = &view.actions[0].icon_tap;
            (item.primary.to_string(), item.secondary.to_string(), call["perform_action"].as_str().unwrap_or("").to_string(), item.color)
        };
        let lights = json!({"type": "toggle-group", "entities": ["light.a", "light.b"], "title": "Lights", "color": "red"});
        assert_eq!(shown(lights), ("Lights".into(), "1 of 2 on".into(), "light.turn_off".into(), rgb(0xf44336)));
        assert_eq!(shown(json!({"type": "toggle-group", "entities": ["light.b"], "color": "red"})), ("All off".into(), "".into(), "light.turn_on".into(), rgb(0x9e9e9e)));
        assert_eq!(shown(json!({"type": "toggle-group", "entities": ["cover.a"]})).2, "cover.close_cover");
        assert_eq!(shown(json!({"type": "toggle-group", "entities": ["lock.b"]})).2, "lock.unlock");
        let view = view(&store, json!({"type": "toggle-group", "entities": ["light.a", "light.b"]}));
        assert_eq!((view.items[0].bare, view.items[0].tappable, view.items[0].icon_tappable, view.items[0].primary.as_str()), (true, false, true, "1 of 2 on"));
        assert_eq!(view.actions[0].icon_tap["data"]["entity_id"], json!(["light.a", "light.b"]));
        assert_eq!(self::view(&store, json!({"type": "toggle-group"})).items[0].primary, "Entities are required");
    }

    #[test]
    fn some_cards_are_for_administrators() {
        let mut store = store();
        let shown = |store: &Store, card: Value| view(store, card).items.iter().map(|i| i.secondary.to_string()).collect::<Vec<_>>();
        assert_eq!(shown(&store, json!({"type": "updates"})), ["1 update available"]);
        // While it is loading, there is a bar.
        assert_eq!(shown(&store, json!({"type": "repairs", "hide_empty": true})).len(), 2);
        store.repairs = Some(0);
        store.discovered = Some(BTreeSet::from(["a".into(), "b".into()]));
        assert_eq!(shown(&store, json!({"type": "repairs"})), ["No issues"]);
        assert!(shown(&store, json!({"type": "repairs", "hide_empty": true})).is_empty());
        assert_eq!(shown(&store, json!({"type": "discovered-devices", "hide_empty": true})), ["2 devices to add"]);
        assert_eq!(view(&store, json!({"type": "repairs"})).actions[0].tap["navigation_path"], "/config/repairs");
        store.admin = false;
        for name in ["repairs", "updates", "discovered-devices"] {
            assert!(shown(&store, json!({"type": name})).is_empty());
        }
    }
}
