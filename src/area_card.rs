//! The area card and the buttons that switch all lights or covers of an area.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::action;
use crate::areas::{Area, Member};
use crate::canvas::{Canvas, rgb};
use crate::cards::{Actions, BORDER, Builder, ROW, feature_rows, flag, grid_size, inline, none, or};
use crate::client::Command;
use crate::color::{self, Rgb};
use crate::css;
use crate::features::{self, GAP, HEIGHT, Press};
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::{CAMERA, COVER, Shown, silent};
use crate::store::{Entity, domain};
use crate::Kind;
use serde_json::{Value, json};

/// Height of the name and the values below a picture.
const INFO: f32 = 54.0;
const ICON: Rgb = 0x44739e;
const ALERT: Rgb = 0xff9800;

/// Sensors that are added up. Of all others, the median counts.
const SUMS: [&str; 10] = [
    "power", "apparent_power", "reactive_power", "energy", "reactive_energy", "current", "gas", "monetary", "volume", "water",
];

/// Kinds of entities that one button switches, in the order of the buttons.
const GROUPS: [&str; 13] = [
    "light", "fan", "cover-shutter", "cover-blind", "cover-curtain", "cover-shade", "cover-awning", "cover-garage",
    "cover-gate", "cover-door", "cover-window", "cover-damper", "switch",
];

pub(crate) fn display(card: &Value) -> &str {
    let old = if card["show_camera"] == true { "camera" } else { "picture" };
    card["display_type"].as_str().unwrap_or(old)
}

/// Whether the text is below the icon, which only the compact type can do.
pub(crate) fn vertical(card: &Value) -> bool {
    display(card) == "compact" && flag(&card["vertical"], false)
}

/// Rows and columns in a section.
pub(crate) fn rows(card: &Value) -> usize {
    let features = features::list(card).len();
    let beside = inline(card) && features > 0;
    let more = if display(card) == "compact" { usize::from(vertical(card)) } else if beside { 3 } else { 2 };
    1 + feature_rows(card) + more
}

pub(crate) fn card_size(card: &Value) -> f32 {
    let more = if display(card) == "compact" { usize::from(vertical(card)) } else { 2 };
    (1 + feature_rows(card) + more) as f32
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len() % 2 == 0 { (values[middle] + values[middle - 1]) / 2.0 } else { values[middle] }
}

/// The state that stands for several entities of one domain.
fn group_state(entities: &[&Entity]) -> &'static str {
    let any = |state: &str| entities.iter().any(|e| e.state == state);
    if entities.iter().all(|e| e.state == "unavailable") {
        "unavailable"
    } else if entities.iter().all(|e| e.is_missing_value()) {
        "unknown"
    } else if entities[0].domain() == "cover" {
        ["opening", "closing", "open"].into_iter().find(|s| any(s)).unwrap_or("closed")
    } else if any("on") {
        "on"
    } else {
        "off"
    }
}

/// Switches all of them to the same state.
fn toggle_all(entities: &[&Entity]) -> Command {
    let domain = entities[0].domain();
    let state = group_state(entities);
    let service = match (domain, state) {
        ("cover", "opening" | "closing") => "stop_cover",
        ("cover", "open") => "close_cover",
        ("cover", _) => "open_cover",
        (_, "on") => "turn_off",
        _ => "turn_on",
    };
    let ids: Vec<&str> = entities.iter().map(|e| e.id.as_str()).collect();
    Command::CallService { domain: domain.into(), service: service.into(), data: json!({"entity_id": ids}), target: None }
}

/// A rectangle whose upper corners are round.
fn roof(w: f32, h: f32, r: f32) -> String {
    format!("M 0 {h:.2} V {r:.2} Q 0 0 {r:.2} 0 H {:.2} Q {w:.2} 0 {w:.2} {r:.2} V {h:.2} Z", w - r)
}

impl<'a> Builder<'a> {
    fn area_of(&self, card: &Value) -> Option<&'a Area> {
        self.context.store.areas.as_ref()?.get(card["area"].as_str()?)
    }

    fn members<'b>(&'b self, area: &'b Area, card: &'b Value) -> impl Iterator<Item = (&'b Member, &'a Entity)> {
        let excluded = |id: &str| card["exclude_entities"].as_array().is_some_and(|l| l.iter().any(|e| e == id));
        let known = area.members.iter().filter_map(|m| Some((m, self.context.store.get(&m.entity)?)));
        known.filter(move |(m, _)| !excluded(&m.entity))
    }

    fn header_height(card: &Value, w: f32) -> f32 {
        let ratio = css::aspect_ratio(&card["aspect_ratio"]).filter(|r| *r > 0.0).unwrap_or(9.0 / 16.0);
        (w - BORDER) * ratio
    }

    fn area_below(&self, card: &Value) -> f32 {
        if inline(card) {
            return feature_rows(card) as f32 * (HEIGHT + GAP);
        }
        let height = |f: &Value| if f["type"] == "area-controls" { HEIGHT } else { 0.0 };
        features::list(card).iter().map(|f| height(f) + GAP).sum()
    }

    pub(crate) fn area_height(&self, card: &Value, w: f32) -> f32 {
        let Some(area) = self.area_of(card) else { return ROW };
        let below = self.area_below(card);
        if display(card) != "compact" {
            return BORDER + Self::header_height(card, w) + INFO + below;
        }
        let head = match (vertical(card), self.area_values(card, area).is_empty()) {
            (false, _) => ROW,
            (true, true) => 88.4,
            (true, false) => 102.8,
        };
        head + below
    }

    /// The values of the sensors, such as "21 °C · 48 %".
    fn area_values(&self, card: &Value, area: &Area) -> String {
        let store = self.context.store;
        let language = &store.locale;
        let mut out = vec![];
        for class in card["sensor_classes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let main = match class {
                "temperature" => area.temperature.as_deref(),
                "humidity" => area.humidity.as_deref(),
                _ => None,
            };
            if let Some(id) = main {
                out.extend(store.get(id).filter(|e| !e.is_missing_value()).map(|e| format::state(store, e)));
                continue;
            }
            let mut values = vec![];
            let mut unit: Option<String> = None;
            let mut devices = vec![];
            for (member, entity) in self.members(area, card) {
                if entity.domain() != "sensor" || entity.attr_str("device_class") != Some(class) {
                    continue;
                }
                let own = entity.attr_str("unit_of_measurement");
                let numeric = own.is_some() || entity.attr("state_class").is_some();
                let Some(value) = entity.state.parse::<f64>().ok().filter(|v| numeric && v.is_finite()) else { continue };
                // Values in other units cannot be combined.
                if unit.is_none() {
                    unit = own.map(str::to_string);
                }
                if own == unit.as_deref() {
                    values.push(value);
                    devices.extend(member.device.as_deref());
                }
            }
            // Thermostats and humidifiers measure too, unless their sensor was counted.
            if matches!(class, "temperature" | "humidity") {
                for (member, entity) in self.members(area, card) {
                    let fits = entity.domain() == "climate" || class == "humidity" && entity.domain() == "humidifier";
                    if !fits || member.device.as_deref().is_some_and(|d| devices.contains(&d)) {
                        continue;
                    }
                    let Some(value) = entity.attr_f64(&format!("current_{class}")) else { continue };
                    unit.get_or_insert_with(|| if class == "humidity" { "%".into() } else { store.temperature_unit.clone() });
                    values.push(value);
                }
            }
            if values.is_empty() {
                continue;
            }
            let value = if SUMS.contains(&class) { values.iter().sum() } else { median(values) };
            let number = format::rounded(value, 0, 1, language);
            out.push(match unit.filter(|u| !u.is_empty()) {
                Some(unit) => format::with_unit(number, &unit, language),
                None => number,
            });
        }
        out.join(" · ")
    }

    /// For each kind of alert, the first sensor that is on.
    fn area_alerts(&self, card: &Value, area: &Area) -> Vec<String> {
        let classes = card["alert_classes"].as_array().into_iter().flatten().filter_map(Value::as_str);
        classes
            .filter_map(|class| {
                let mut sensors = self.members(area, card).map(|(_, e)| e).filter(|e| e.domain() == "binary_sensor");
                sensors.find(|e| e.state == "on" && e.attr_str("device_class") == Some(class))
            })
            .map(|e| format::icon(self.context.store, e, &Value::Null))
            .collect()
    }

    pub(crate) fn area_card(&mut self, card: &Value, area: Rect) {
        let store = self.context.store;
        let Some(room) = self.area_of(card) else {
            if store.areas.is_some() {
                return self.notice(area, format::text(store, "area_not_found"));
            }
            // The areas are still on their way.
            return self.passive(Kind::Surface, area, |_| {});
        };
        let compact = display(card) == "compact";
        let tint = card["color"].as_str().and_then(|c| color::named(c, self.disabled)).unwrap_or(ICON);
        let below = self.area_below(card);
        let head = if compact { 0.0 } else { (area.h - BORDER - INFO - below).max(0.0) };
        let link = match card["navigation_path"].as_str() {
            Some(path) => json!({"action": "navigate", "navigation_path": path}),
            None => none(),
        };
        let tap = or(&card["tap_action"], link);
        let alerts = self.area_alerts(card, room);
        let values = self.area_values(card, room);
        let side = area.w / 2.0 - self.column_gap() / 2.0 - 24.0;
        let list = features::list(card);
        let beside = inline(card) && !list.is_empty();
        let fixed = compact && self.in_section && grid_size(card).1.is_some();
        self.push(Kind::Tile, area, |item| {
            item.icon = format::glyph(room.icon.as_deref().unwrap_or("mdi:texture-box")).into();
            item.has_color = true;
            item.color = rgb(tint);
            item.primary = card["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&room.name).into();
            item.secondary = values.into();
            item.vertical = vertical(card);
            item.fixed = fixed;
            item.offset = below;
            item.head = head;
            item.tail = if beside { side + 12.0 } else { 0.0 };
            if let Some(icon) = alerts.first().filter(|_| compact) {
                item.mark = icon.into();
                item.ink = rgb(ALERT);
            }
        }, Actions { tap: tap.clone(), ..silent() });
        if !compact {
            self.area_picture(card, room, Rect { x: area.x + 1.0, y: area.y + 1.0, w: area.w - BORDER, h: head }, tint, tap, &alerts);
        }

        let mut rest = list;
        if beside {
            let h = if below > 0.0 && fixed { HEIGHT } else { 36.0 };
            // Lower than the middle by the part of the border that is above.
            let top = area.y + area.h - below - (ROW + h) / 2.0;
            let place = Rect { x: area.x + area.w - 12.0 - side, y: if compact { area.y + (area.h - below - h) / 2.0 } else { top }, w: side, h };
            self.area_controls(card, room, &list[0], place, true);
            rest = &list[1..];
        }
        let mut y = area.y + area.h - below;
        let x = area.x + 12.0;
        let w = area.w - 24.0;
        if inline(card) {
            // The line between the columns is in the middle of their gap.
            let gap = self.column_gap() + 24.0;
            for row in rest.chunks(2) {
                let w = if row.len() == 2 { (w - gap) / 2.0 } else { w };
                for (i, feature) in row.iter().enumerate() {
                    self.area_controls(card, room, feature, Rect { x: x + (w + gap) * i as f32, y, w, h: HEIGHT }, false);
                }
                if row.len() == 2 {
                    let line = self.palette.line;
                    self.passive(Kind::Pill, Rect { x: area.x + area.w / 2.0 - 0.5, y, w: 1.0, h: HEIGHT }, |item| item.color = line);
                }
                y += HEIGHT + GAP;
            }
        } else {
            for feature in rest.iter() {
                self.area_controls(card, room, feature, Rect { x, y, w, h: HEIGHT }, false);
                y += GAP + if feature["type"] == "area-controls" { HEIGHT } else { 0.0 };
            }
        }
    }

    /// The upper part: a camera, the picture of the area or its large icon.
    fn area_picture(&mut self, card: &Value, room: &Area, area: Rect, tint: Rgb, tap: Value, alerts: &[String]) {
        let camera = if display(card) == "camera" {
            self.members(room, card).map(|(_, e)| e.id.clone()).find(|id| domain(id) == "camera")
        } else {
            None
        };
        let own = &card["image_tap_action"];
        let actions = match (own.is_null(), &camera) {
            (false, _) => Actions { entity: camera.clone(), tap: own.clone(), ..silent() },
            (true, Some(id)) => Actions { entity: Some(id.clone()), tap: json!({"action": "more-info"}), ..silent() },
            (true, None) => Actions { tap, ..silent() },
        };
        let shown = match &camera {
            Some(id) => self.entity_image(id).map(|(key, source)| Shown { key, source, every: CAMERA, ..Default::default() }),
            None => room.picture.clone().filter(|_| display(card) != "icon").map(|source| Shown { key: source.clone(), source, ..Default::default() }),
        };
        let radius = self.corner();
        if shown.is_some() {
            self.image(shown, area, COVER, false, radius, 1.0, actions);
            self.square_bottom();
        } else {
            let mut canvas = Canvas::default();
            canvas.fill(roof(area.w, area.h, radius), rgb(tint).with_alpha(0.12));
            if let Some(icon) = &room.icon {
                canvas.icon(&format::glyph(icon), area.w / 2.0, area.h / 2.0, 48.0, rgb(tint));
            }
            self.canvas(area, canvas, false, 0.0, actions);
        }
        if !alerts.is_empty() {
            let mut canvas = Canvas::default();
            for (i, icon) in alerts.iter().enumerate() {
                let x = 20.0 + 32.0 * i as f32;
                canvas.icon(&format::glyph("mdi:circle"), x, 20.0, 28.8, rgb(ALERT));
                canvas.icon(icon, x, 20.0, 16.0, rgb(0xffffff));
            }
            self.canvas(Rect { h: 40.0, ..area }, canvas, false, 0.0, silent());
        }
    }

    /// Buttons for the lights, covers and so on of an area.
    fn area_controls(&mut self, card: &Value, room: &Area, feature: &Value, area: Rect, narrow: bool) {
        if feature["type"] != "area-controls" {
            return;
        }
        let store = self.context.store;
        let excluded = |id: &str| card["exclude_entities"].as_array().is_some_and(|l| l.iter().any(|e| e == id));
        let default: Vec<Value> = GROUPS.iter().map(|g| json!(g)).collect();
        let configured = feature["controls"].as_array();
        let mut looks: Vec<(String, Option<Rgb>, Command)> = vec![];
        for control in configured.unwrap_or(&default) {
            let name = control["entity_id"].as_str().or_else(|| control.as_str()).unwrap_or("");
            if !GROUPS.contains(&name) {
                let Some(entity) = store.get(name).filter(|_| !excluded(name)) else { continue };
                let color = color::is_active(entity).then(|| color::state_color(entity, self.disabled)).flatten();
                let command = match entity.domain() {
                    "cover" | "light" | "fan" | "switch" => toggle_all(&[entity]),
                    _ => action::toggle(store, name),
                };
                looks.push((format::icon(store, entity, &Value::Null), color, command));
                continue;
            }
            let (kind, class) = name.split_once('-').map_or((name, None), |(kind, class)| (kind, Some(class)));
            let entities: Vec<&Entity> = self
                .members(room, card)
                .map(|(_, e)| e)
                .filter(|e| e.domain() == kind && (class.is_none() || e.attr_str("device_class") == class))
                .collect();
            if entities.is_empty() {
                continue;
            }
            // An entity that looks like all of them together.
            let mut all = Entity { id: format!("{kind}.all"), state: group_state(&entities).into(), ..Default::default() };
            if let Some(class) = class {
                all.attributes.insert("device_class".into(), class.into());
            }
            let color = color::is_active(&all).then(|| color::state_color(&all, self.disabled)).flatten();
            looks.push((format::icon(store, &all, &Value::Null), color, toggle_all(&entities)));
        }
        if configured.is_none() {
            looks.truncate(4);
        }
        let count = looks.len() as f32;
        let mut w = (area.w - GAP * (count - 1.0)) / count;
        if narrow {
            w = w.min(48.0);
        }
        let left = area.x + area.w - w * count - GAP * (count - 1.0);
        for (i, (icon, color, command)) in looks.into_iter().enumerate() {
            let place = Rect { x: left + (w + GAP) * i as f32, w, ..area };
            let (back, ink) = match color {
                Some(color) => (rgb(color).with_alpha(0.2), rgb(color)),
                None => (self.track(), self.palette.text.with_alpha(0.95)),
            };
            self.press(place, back, ink, &icon, 20.0, Canvas::default(), Some(Press::Call(command)), None);
        }
    }

    /// Below a picture there may be text on the same card.
    pub(crate) fn square_bottom(&mut self) {
        if let Some(item) = self.last_picture() {
            item.square_bottom = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use std::collections::HashMap;

    fn store() -> Store {
        let mut store = Store::new("en");
        let member = |entity: &str, device: &str| Member { entity: entity.into(), device: Some(device.into()) };
        store.areas = Some(HashMap::from([(
            "a".to_string(),
            Area {
                name: "Living room".into(),
                members: vec![
                    member("sensor.t1", "1"), member("sensor.t2", "2"), member("sensor.p1", "1"), member("sensor.p2", "2"),
                    member("climate.own", "1"), member("climate.other", "3"), member("binary_sensor.m", "4"),
                    member("light.a", "5"), member("light.b", "6"), member("cover.a", "7"),
                ],
                ..Default::default()
            },
        )]));
        let sensor = |class: &str, unit: &str, state: &str| json!({"s": state, "a": {"device_class": class, "unit_of_measurement": unit}});
        store.apply_states(&json!({"a": {
            "sensor.t1": sensor("temperature", "°C", "20"), "sensor.t2": sensor("temperature", "°C", "21.26"),
            "sensor.p1": sensor("power", "W", "100"), "sensor.p2": sensor("power", "W", "50.5"),
            "climate.own": {"s": "heat", "a": {"current_temperature": 99}},
            "climate.other": {"s": "heat", "a": {"current_temperature": 25, "current_humidity": 40}},
            "binary_sensor.m": {"s": "on", "a": {"device_class": "motion"}},
            "light.a": {"s": "off", "a": {}}, "light.b": {"s": "on", "a": {}},
            "cover.a": {"s": "closed", "a": {"device_class": "blind"}},
        }}));
        store
    }

    fn show(store: &Store, mut card: Value) -> crate::cards::View {
        card["type"] = "area".into();
        let view = json!({"type": "sections", "sections": [{"cards": [card]}]});
        Builder::new(store, 400.0, true, 0.0).view(&view)
    }

    #[test]
    fn combines_the_sensors_of_an_area() {
        let store = store();
        let text = |card: Value| show(&store, card).items[0].secondary.to_string();
        // The median of 20, 21.26 and 25: one thermostat has its own sensor.
        assert_eq!(text(json!({"area": "a", "sensor_classes": ["temperature", "power", "humidity"]})), "21.3 °C · 150.5 W · 40%");
        assert_eq!(text(json!({"area": "a", "sensor_classes": ["temperature"], "exclude_entities": ["climate.other", "sensor.t2"]})), "20 °C");
        assert_eq!(text(json!({"area": "a"})), "");
    }

    #[test]
    fn has_the_rows_of_the_original() {
        let store = store();
        let height = |card: Value| show(&store, card).items[0].h;
        let controls = json!([{"type": "area-controls"}]);
        assert_eq!(height(json!({"area": "a"})), 184.0);
        assert_eq!(height(json!({"area": "a", "features": controls})), 248.0);
        assert_eq!(height(json!({"area": "a", "features": controls, "features_position": "inline"})), 248.0);
        assert_eq!(height(json!({"area": "a", "display_type": "compact"})), 56.0);
        assert_eq!(height(json!({"area": "a", "display_type": "compact", "vertical": true})), 120.0);
        // Only the compact type can be vertical.
        assert_eq!(height(json!({"area": "a", "vertical": true})), 184.0);
    }

    #[test]
    fn switches_all_lights_together() {
        let store = store();
        let view = show(&store, json!({"area": "a", "display_type": "compact", "features": [{"type": "area-controls"}]}));
        let calls: Vec<Value> = view.actions.iter().filter_map(|a| match a.press.as_ref()? {
            Press::Call(Command::CallService { domain, service, data, .. }) => Some(json!([domain, service, data["entity_id"]])),
            _ => None,
        }).collect();
        assert_eq!(calls, [json!(["light", "turn_off", ["light.a", "light.b"]]), json!(["cover", "open_cover", ["cover.a"]])]);
    }

    #[test]
    fn shows_alerts_and_missing_areas() {
        let store = store();
        let view = show(&store, json!({"area": "a", "display_type": "compact", "alert_classes": ["moisture", "motion"]}));
        assert_ne!(view.items[0].mark, "");
        assert_eq!(show(&store, json!({"area": "x"})).items[0].kind, Kind::Notice);
    }
}
