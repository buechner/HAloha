//! Which entities the targets of activity cards stand for, and what the lists call them.
//!
//! The rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};

const PARTS: [&str; 5] = ["entity_id", "device_id", "area_id", "floor_id", "label_id"];

/// How much a row tells about its entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Only what happened.
    None,
    Entity,
    Device,
    Area,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// In alphabetical order.
    pub entities: Vec<String>,
    /// The least that keeps the entities apart.
    pub detail: Detail,
    /// Number of devices that do not exist any more.
    pub missing: usize,
}

/// What the registries call an entity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    /// Empty if neither the entity nor its device has one.
    pub name: String,
    pub area: String,
    /// The parts of its device, if that is not the name already.
    pub device: String,
}

/// By the text of the target, and by entity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Targets {
    pub targets: HashMap<String, Target>,
    pub names: HashMap<String, Names>,
}

/// One value or a list of them.
fn list(value: &Value) -> impl Iterator<Item = &str> {
    let one = value.as_str().into_iter();
    one.chain(value.as_array().into_iter().flatten().filter_map(Value::as_str))
}

/// The target of a card, or `None` if it has no valid one.
pub fn of(card: &Value) -> Option<Value> {
    let ids = |value: &Value| -> Vec<Value> {
        let entry = |v: &Value| if v.is_object() { v["entity"].clone() } else { v.clone() };
        match value {
            Value::Array(items) => items.iter().map(entry).filter(Value::is_string).collect(),
            Value::Null => vec![],
            other => vec![entry(other)],
        }
    };
    if !card["entities"].is_null() {
        let ids = ids(&card["entities"]);
        return (!ids.is_empty()).then(|| json!({"entity_id": ids}));
    }
    let given = card["target"].as_object()?;
    let mut target = Map::new();
    for part in PARTS {
        let ids = if part == "entity_id" { ids(&card["target"][part]) } else { list(&card["target"][part]).map(Value::from).collect() };
        if !ids.is_empty() {
            target.insert(part.into(), ids.into());
        }
    }
    if target.is_empty() {
        return None;
    }
    if let Some(exclude) = given.get("exclude").filter(|e| e.is_object()) {
        target.insert("exclude".into(), exclude.clone());
    }
    Some(target.into())
}

/// The configured detail, unless it depends on the entities.
pub fn detail(card: &Value) -> Option<Detail> {
    Some(match card["name_detail"].as_str()? {
        "none" => Detail::None,
        "entity" => Detail::Entity,
        "device" => Detail::Device,
        "area" => Detail::Area,
        _ => return None,
    })
}

/// A target that can be used without asking for the registries.
pub fn plain(card: &Value, target: &Value) -> Option<Target> {
    if target.as_object().is_none_or(|t| t.keys().any(|key| key != "entity_id")) {
        return None;
    }
    let entities: BTreeSet<String> = list(&target["entity_id"]).map(str::to_string).collect();
    let nameless = detail(card).map_or(entities.len() == 1, |d| d == Detail::None);
    nameless.then(|| Target { entities: entities.into_iter().collect(), detail: Detail::None, missing: 0 })
}

/// The targets of a dashboard that need the registries.
pub fn wanted(config: &Value) -> Vec<Value> {
    fn walk(value: &Value, out: &mut Vec<Value>) {
        if value["type"] == "logbook"
            && let Some(target) = of(value).filter(|t| plain(value, t).is_none())
            && !out.contains(&target)
        {
            out.push(target);
        }
        match value {
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(config, &mut out);
    out
}

struct Registries<'v> {
    areas: HashMap<&'v str, &'v Value>,
    devices: HashMap<&'v str, &'v Value>,
    entities: HashMap<&'v str, &'v Value>,
}

impl<'v> Registries<'v> {
    fn device(&self, entry: &Value) -> Option<&'v Value> {
        self.devices.get(entry["di"].as_str()?).copied()
    }

    fn parent(&self, device: &Value) -> Option<&'v Value> {
        self.devices.get(device["parent_device_id"].as_str()?).copied()
    }

    /// A part of a device is where the device is, unless it has a place of its own.
    fn device_area(&self, device: &'v Value) -> Option<&'v str> {
        device["area_id"].as_str().or_else(|| self.parent(device)?["area_id"].as_str())
    }

    fn area(&self, entry: &'v Value) -> Option<&'v str> {
        let area = entry["ai"].as_str().or_else(|| self.device_area(self.device(entry)?));
        area.filter(|id| self.areas.contains_key(id))
    }

    fn resolve(&self, target: &'v Value) -> BTreeSet<&'v str> {
        let part = |name: &str| list(&target[name]).collect::<HashSet<_>>();
        let (mut entities, mut areas): (BTreeSet<&str>, _) = (list(&target["entity_id"]).collect(), part("area_id"));
        let (direct, floors, labels) = (part("device_id"), part("floor_id"), part("label_id"));
        let labelled = |labels_of: &'v Value| list(labels_of).any(|label| labels.contains(label));
        areas.extend(self.areas.iter().filter(|(_, a)| labelled(&a["labels"]) || a["floor_id"].as_str().is_some_and(|f| floors.contains(f))).map(|(id, _)| id));
        // Labels do not count for the parts of a device.
        let devices: HashSet<&str> = self.devices.iter()
            .filter(|(id, d)| {
                direct.contains(*id) || d["parent_device_id"].as_str().is_some_and(|p| direct.contains(p)) || labelled(&d["labels"])
            })
            .map(|(id, _)| *id)
            .collect();
        for (id, entry) in &self.entities {
            let in_area = match entry["ai"].as_str() {
                Some(area) => areas.contains(area),
                None => self.device(entry).and_then(|d| self.device_area(d)).is_some_and(|a| areas.contains(a)),
            };
            if in_area || labelled(&entry["lb"]) || entry["di"].as_str().is_some_and(|d| devices.contains(d)) {
                entities.insert(id);
            }
        }
        entities
    }

    fn target(&self, target: &'v Value) -> Target {
        let mut entities = self.resolve(target);
        if target["exclude"].is_object() {
            let without = self.resolve(&target["exclude"]);
            entities.retain(|id| !without.contains(id));
        }
        let entries = || entities.iter().map(|id| self.entities.get(id).copied());
        // One that has none is not together with the others.
        let same = |places: HashSet<Option<&str>>| places.len() == 1 && !places.contains(&None);
        let detail = if entities.len() <= 1 {
            Detail::None
        } else if same(entries().map(|e| self.device(e?)?["id"].as_str()).collect()) {
            Detail::Entity
        } else if same(entries().map(|e| self.area(e?)).collect()) {
            Detail::Device
        } else {
            Detail::Area
        };
        Target {
            detail,
            missing: list(&target["device_id"]).filter(|id| !self.devices.contains_key(id)).count(),
            entities: entities.into_iter().map(str::to_string).collect(),
        }
    }

    fn names(&self, entry: &'v Value) -> Names {
        let text = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_string);
        let called = |device: &Value| text(&device["name_by_user"]).or_else(|| text(&device["name"]));
        let own = text(&entry["en"]);
        // The name of a device belongs to that of the entity only if the registry says so.
        let follows = entry["np"] == "device";
        let device = self.device(entry);
        let parent = device.filter(|d| follows && d["next_name_part"] == "parent_device").and_then(|d| self.parent(d)).and_then(called);
        let device = device.filter(|_| follows || own.is_none()).and_then(called);
        let place = |device: Option<String>| parent.into_iter().chain(device).collect::<Vec<_>>().join(" ▸ ");
        let area = self.area(entry).and_then(|id| text(&self.areas[id]["name"])).unwrap_or_default();
        match own {
            Some(name) => Names { name, area, device: place(device) },
            None => Names { name: device.unwrap_or_default(), area, device: place(None) },
        }
    }
}

/// Finds the entities of the targets in the three registries of Home Assistant.
pub fn resolve(wanted: &[Value], areas: &Value, devices: &Value, entities: &Value) -> Targets {
    fn by<'v>(list: &'v Value, key: &str) -> HashMap<&'v str, &'v Value> {
        list.as_array().into_iter().flatten().filter_map(|v| Some((v[key].as_str()?, v))).collect()
    }
    if wanted.is_empty() {
        return Targets::default();
    }
    let known = Registries { areas: by(areas, "area_id"), devices: by(devices, "id"), entities: by(&entities["entities"], "ei") };
    let targets: HashMap<String, Target> = wanted.iter().map(|target| (target.to_string(), known.target(target))).collect();
    let names = targets.values().flat_map(|t| &t.entities).filter_map(|id| Some((id.clone(), known.names(known.entities.get(id.as_str())?))));
    let names = names.collect();
    Targets { targets, names }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(target: Value) -> Target {
        let areas = json!([
            {"area_id": "a", "name": "Attic", "floor_id": "up", "labels": []}, {"area_id": "b", "name": "Bath", "floor_id": null, "labels": ["wet"]},
        ]);
        let devices = json!([
            {"id": "1", "name": "One", "area_id": "a", "labels": []}, {"id": "2", "name": "Two", "parent_device_id": "1", "labels": []},
            {"id": "3", "name": "Three", "labels": ["old"]},
        ]);
        let entities = json!({"entities": [
            {"ei": "light.one", "di": "1", "lb": []}, {"ei": "light.part", "di": "2", "lb": []}, {"ei": "light.moved", "di": "1", "ai": "b", "lb": []},
            {"ei": "light.three", "di": "3", "lb": []}, {"ei": "sensor.alone", "lb": ["old"]},
        ]});
        let all = resolve(std::slice::from_ref(&target), &areas, &devices, &entities);
        all.targets[&target.to_string()].clone()
    }

    #[test]
    fn finds_the_entities_of_devices_areas_floors_and_labels() {
        for (target, entities, detail) in [
            (json!({"entity_id": ["light.x"]}), vec!["light.x"], Detail::None),
            (json!({"entity_id": ["light.x", "light.one"]}), vec!["light.one", "light.x"], Detail::Area),
            // A device has its parts and what stands elsewhere, an area only what is there.
            (json!({"device_id": ["1"]}), vec!["light.moved", "light.one", "light.part"], Detail::Area),
            (json!({"area_id": ["a"]}), vec!["light.one", "light.part"], Detail::Device),
            (json!({"floor_id": "up"}), vec!["light.one", "light.part"], Detail::Device),
            (json!({"label_id": ["old"]}), vec!["light.three", "sensor.alone"], Detail::Area),
            (json!({"label_id": ["wet"]}), vec!["light.moved"], Detail::None),
            (json!({"device_id": ["1"], "exclude": {"area_id": ["b"], "device_id": ["2"]}}), vec!["light.one"], Detail::None),
        ] {
            let result = found(target.clone());
            assert_eq!((result.entities, result.detail, result.missing), (entities.iter().map(|e| e.to_string()).collect(), detail, 0), "{target}");
        }
        assert_eq!(found(json!({"entity_id": ["light.one", "light.moved"]})).detail, Detail::Entity);
        assert_eq!(found(json!({"device_id": ["1", "gone", "lost"]})).missing, 2);
    }

    #[test]
    fn asks_only_if_a_card_needs_it() {
        let config = json!({"cards": [
            {"type": "logbook", "entities": ["light.a"]}, {"type": "logbook", "target": {"entity_id": "light.a"}},
            {"type": "logbook", "entities": ["light.a", {"entity": "light.b"}], "name_detail": "none"},
            {"type": "logbook", "entities": []}, {"type": "logbook", "target": {"area_id": []}}, {"type": "logbook"},
            {"type": "tile", "target": {"area_id": "a"}},
        ]});
        assert_eq!(wanted(&config), Vec::<Value>::new());
        let config = json!({"cards": [
            {"type": "logbook", "entities": ["light.a", {"entity": "light.b"}]}, {"type": "logbook", "target": {"area_id": "a"}},
            {"type": "logbook", "target": {"area_id": ["a"], "entity_id": []}}, {"type": "logbook", "entities": ["light.a"], "name_detail": "area"},
        ]});
        assert_eq!(wanted(&config), [json!({"entity_id": ["light.a", "light.b"]}), json!({"area_id": ["a"]}), json!({"entity_id": ["light.a"]})]);
        assert!(of(&json!({"entities": []})).is_none() && of(&json!({"target": {"exclude": {"area_id": "a"}}})).is_none());
    }

    #[test]
    fn names_entities_as_the_registry_says() {
        let areas = json!([{"area_id": "a", "name": "Attic"}]);
        let devices = json!([
            {"id": "1", "name": "Box", "name_by_user": "My box", "area_id": "a"},
            {"id": "2", "name": "Slot", "parent_device_id": "1", "next_name_part": "parent_device"},
        ]);
        let entities = json!({"entities": [
            {"ei": "a.own", "en": "Power", "di": "1", "np": "device"}, {"ei": "a.none", "di": "1"}, {"ei": "a.part", "en": "Volts", "di": "2", "np": "device"},
            {"ei": "a.apart", "en": "Apart", "di": "1"}, {"ei": "a.free", "en": "Free"},
        ]});
        let ids = ["a.own", "a.none", "a.part", "a.apart", "a.free", "a.unknown"];
        let all = resolve(&[json!({"entity_id": ids})], &areas, &devices, &entities).names;
        let names = |id: &str| all.get(id).map(|n| (n.name.as_str(), n.area.as_str(), n.device.as_str()));
        assert_eq!(names("a.own"), Some(("Power", "Attic", "My box")));
        assert_eq!(names("a.none"), Some(("My box", "Attic", "")));
        assert_eq!(names("a.part"), Some(("Volts", "Attic", "My box ▸ Slot")));
        assert_eq!(names("a.apart"), Some(("Apart", "Attic", "")));
        assert_eq!(names("a.free"), Some(("Free", "", "")));
        assert_eq!(names("a.unknown"), None);
    }
}
