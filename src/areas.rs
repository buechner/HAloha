//! Which entities belong to the areas that a dashboard shows.

use crate::store::domain;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// Domains that the buttons of an area switch.
const CONTROLLED: [&str; 4] = ["light", "fan", "switch", "cover"];

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub entity: String,
    pub device: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Area {
    pub name: String,
    pub icon: Option<String>,
    pub picture: Option<String>,
    /// Sensors that stand for the whole area.
    pub temperature: Option<String>,
    pub humidity: Option<String>,
    /// Only those that a card of the dashboard may show, in the order of the registry.
    pub members: Vec<Member>,
}

/// The domains that the cards need, by area.
pub fn needed(config: &Value) -> HashMap<String, BTreeSet<&'static str>> {
    fn walk(value: &Value, out: &mut HashMap<String, BTreeSet<&'static str>>) {
        if value["type"] == "area" && let Some(area) = value["area"].as_str() {
            let domains = out.entry(area.to_string()).or_default();
            let filled = |key: &str| value[key].as_array().is_some_and(|l| !l.is_empty());
            if filled("sensor_classes") {
                domains.extend(["sensor", "climate", "humidifier"]);
            }
            if filled("alert_classes") {
                domains.insert("binary_sensor");
            }
            if value["display_type"] == "camera" || value["show_camera"] == true {
                domains.insert("camera");
            }
            if crate::features::list(value).iter().any(|f| f["type"] == "area-controls") {
                domains.extend(CONTROLLED);
            }
        }
        match value {
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = HashMap::new();
    walk(config, &mut out);
    out
}

/// Joins the three registries of Home Assistant for the needed areas.
pub fn build(needed: &HashMap<String, BTreeSet<&str>>, areas: &Value, devices: &Value, entities: &Value) -> HashMap<String, Area> {
    fn list(value: &Value) -> impl Iterator<Item = &Value> {
        value.as_array().into_iter().flatten()
    }
    let text = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_string);
    let mut out: HashMap<String, Area> = list(areas)
        .filter_map(|a| {
            let id = a["area_id"].as_str().filter(|id| needed.contains_key(*id))?;
            let area = Area {
                name: text(&a["name"]).unwrap_or_default(),
                icon: text(&a["icon"]),
                picture: text(&a["picture"]),
                temperature: text(&a["temperature_entity_id"]),
                humidity: text(&a["humidity_entity_id"]),
                members: vec![],
            };
            Some((id.to_string(), area))
        })
        .collect();
    let by_id: HashMap<&str, &Value> = list(devices).filter_map(|d| Some((d["id"].as_str()?, d))).collect();
    let device_area = |id: &str| {
        let device = by_id.get(id)?;
        device["area_id"].as_str().or_else(|| by_id.get(device["parent_device_id"].as_str()?)?["area_id"].as_str())
    };
    for entry in list(&entities["entities"]) {
        // Hidden ones, and those for settings or diagnostics, do not count.
        if entry["hb"] == true || !entry["ec"].is_null() {
            continue;
        }
        let Some(id) = entry["ei"].as_str() else { continue };
        let Some(area) = entry["ai"].as_str().or_else(|| device_area(entry["di"].as_str()?)) else { continue };
        if needed.get(area).is_some_and(|domains| domains.contains(domain(id))) && let Some(area) = out.get_mut(area) {
            area.members.push(Member { entity: id.to_string(), device: text(&entry["di"]) });
        }
    }
    out
}

/// Everything whose state the cards need.
pub fn entities(areas: &HashMap<String, Area>) -> BTreeSet<String> {
    areas
        .values()
        .flat_map(|a| a.members.iter().map(|m| &m.entity).chain(&a.temperature).chain(&a.humidity))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_entities_through_their_devices() {
        let config = json!({"views": [{"cards": [
            {"type": "area", "area": "a", "sensor_classes": ["power"]},
            {"type": "area", "area": "b", "features": [{"type": "area-controls"}]},
        ]}]});
        let areas = json!([
            {"area_id": "a", "name": "A", "icon": "mdi:sofa", "temperature_entity_id": "sensor.far"},
            {"area_id": "b", "name": "B"}, {"area_id": "c", "name": "C"},
        ]);
        let devices = json!([{"id": "1", "area_id": "a"}, {"id": "2", "parent_device_id": "1"}, {"id": "3"}]);
        let entities_json = json!({"entities": [
            {"ei": "sensor.x", "di": "2"}, {"ei": "sensor.battery", "di": "1", "ec": 1},
            {"ei": "sensor.hidden", "di": "1", "hb": true}, {"ei": "light.moved", "di": "1", "ai": "b"},
            {"ei": "light.unused", "di": "1"}, {"ei": "sensor.nowhere", "di": "3"},
        ]});
        let found = build(&needed(&config), &areas, &devices, &entities_json);
        let mut names: Vec<&str> = found.values().map(|a| a.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(found["a"].members, [Member { entity: "sensor.x".into(), device: Some("2".into()) }]);
        assert_eq!(entities(&found).into_iter().collect::<Vec<_>>(), ["light.moved", "sensor.far", "sensor.x"]);
    }
}
