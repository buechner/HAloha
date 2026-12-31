//! What the fields of scripts can choose from: areas, floors, labels and devices, and colours.
//!
//! The registries are only loaded while the window of a script needs them, and without what is not used.
//! Rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::features::hue_color;
use crate::format;
use crate::store::{Store, domain};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// A list that Home Assistant keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Areas,
    Floors,
    Labels,
    Devices,
    /// Tells which integrations a device has, together with the next one.
    Entities,
    /// Only for administrators.
    Integrations,
}

impl Source {
    pub fn question(self) -> Value {
        json!({"type": match self {
            Self::Areas => "config/area_registry/list",
            Self::Floors => "config/floor_registry/list",
            Self::Labels => "config/label_registry/list",
            Self::Devices => "config/device_registry/list",
            Self::Entities => "config/entity_registry/list_for_display",
            Self::Integrations => "config_entries/get",
        }})
    }

    /// The part of an answer that is used, because a house can have thousands of entities.
    pub fn needed(self, mut answer: Value) -> Value {
        let keys: &[&str] = match self {
            Self::Areas => &["area_id", "name"],
            Self::Floors => &["floor_id", "name"],
            Self::Labels => &["label_id", "name"],
            Self::Devices => &["id", "name", "name_by_user", "manufacturer", "model", "model_id", "area_id", "config_entries"],
            Self::Entities => &["ei", "di", "pl"],
            Self::Integrations => &["entry_id", "domain"],
        };
        let list = if self == Self::Entities { answer["entities"].take() } else { answer };
        let Value::Array(list) = list else { return json!([]) };
        let used = list.into_iter().filter(|entry| match self {
            Self::Devices => entry["disabled_by"].is_null(),
            Self::Entities => entry["di"].is_string(),
            _ => true,
        });
        let small = used.map(|mut entry| {
            let part = |key: &&str| Some((key.to_string(), entry.get_mut(*key)?.take())).filter(|p| !p.1.is_null());
            Value::Object(keys.iter().filter_map(part).collect::<Map<_, _>>())
        });
        Value::Array(small.collect())
    }
}

fn entries(store: &Store, registry: Source) -> impl Iterator<Item = &Value> {
    store.registries.get(&registry).and_then(Value::as_array).into_iter().flatten()
}

fn list(value: &Value) -> Vec<&Value> {
    match value {
        Value::Null => vec![],
        Value::Array(items) => items.iter().collect(),
        one => vec![one],
    }
}

fn names(store: &Store, registry: Source, id: &str) -> Vec<(String, String)> {
    entries(store, registry).filter_map(|e| Some((e[id].as_str()?.to_string(), e["name"].as_str()?.to_string()))).collect()
}

fn sorted(mut options: Vec<(String, String)>) -> Vec<(String, String)> {
    options.sort_by_cached_key(|o| o.1.to_lowercase());
    options
}

/// The conditions for devices. Older scripts have them beside the other settings.
fn filters(more: &Value) -> Vec<&Value> {
    if more["filter"].is_null() { vec![more] } else { list(&more["filter"]) }
}

fn has_integration(more: &Value) -> bool {
    filters(more).into_iter().chain(list(&more["entity"])).any(|f| f["integration"].is_string())
}

/// What has to be loaded for a field, by the kind of its selector.
pub(crate) fn registries(kind: &str, more: &Value) -> Vec<Source> {
    match kind {
        "area" => vec![Source::Areas],
        "floor" => vec![Source::Floors],
        "label" => vec![Source::Labels],
        "device" => {
            let mut all = vec![Source::Devices, Source::Areas];
            if !more["entity"].is_null() || has_integration(more) {
                all.push(Source::Entities);
            }
            if has_integration(more) {
                all.push(Source::Integrations);
            }
            all
        }
        _ => vec![],
    }
}

/// Domains of entities whose classes decide about the devices.
pub(crate) fn device_domains(more: &Value) -> Vec<String> {
    let classes = list(&more["entity"]).into_iter().filter(|f| !f["device_class"].is_null());
    classes.flat_map(|f| if f["domain"].is_null() { vec![String::new()] } else { list(&f["domain"]).into_iter().filter_map(Value::as_str).map(str::to_string).collect() }).collect()
}

/// The value and the text of what can be chosen, for the selectors of this file.
pub(crate) fn options(store: &Store, kind: &str, more: &Value) -> Vec<(String, String)> {
    match kind {
        "area" => sorted(names(store, Source::Areas, "area_id")),
        "label" => sorted(names(store, Source::Labels, "label_id")),
        // They have an order of their own.
        "floor" => names(store, Source::Floors, "floor_id"),
        "device" => devices(store, more),
        _ => vec![],
    }
}

fn devices(store: &Store, more: &Value) -> Vec<(String, String)> {
    if registries("device", more).iter().any(|r| !store.registries.contains_key(r)) {
        return vec![];
    }
    let mut owned: HashMap<&str, Vec<&Value>> = HashMap::new();
    for entity in entries(store, Source::Entities) {
        owned.entry(entity["di"].as_str().unwrap_or("")).or_default().push(entity);
    }
    let domains: HashMap<&str, &str> =
        entries(store, Source::Integrations).filter_map(|e| Some((e["entry_id"].as_str()?, e["domain"].as_str()?))).collect();
    let of = |device: &Value| device["id"].as_str().and_then(|id| owned.get(id)).map_or(&[][..], Vec::as_slice);
    let same = |filter: &Value, value: &Value| list(filter).is_empty() || list(filter).contains(&value);
    let fits = |device: &Value| {
        filters(more).into_iter().any(|filter| {
            let integration = filter["integration"].as_str().is_none_or(|wanted| {
                list(&device["config_entries"]).into_iter().filter_map(Value::as_str).any(|id| domains.get(id) == Some(&wanted))
                    || of(device).iter().any(|e| e["pl"] == wanted)
            });
            integration && ["manufacturer", "model", "model_id"].iter().all(|key| filter[*key].is_null() || filter[*key] == device[*key])
        })
    };
    let has_entity = |device: &Value| {
        more["entity"].is_null()
            || of(device).iter().any(|entity| {
                let id = entity["ei"].as_str().unwrap_or("");
                list(&more["entity"]).into_iter().any(|filter| {
                    let class = || store.candidates.iter().flatten().find(|c| c.id == id).and_then(|c| c.class.clone()).map_or(Value::Null, Value::from);
                    same(&filter["domain"], &domain(id).into())
                        && same(&filter["integration"], &entity["pl"])
                        && (filter["device_class"].is_null() || same(&filter["device_class"], &class()))
                })
            })
    };
    let mut found: Vec<(&Value, String)> = entries(store, Source::Devices)
        .filter(|d| d["id"].is_string() && fits(d) && has_entity(d))
        .map(|d| (d, d["name_by_user"].as_str().or(d["name"].as_str()).unwrap_or(format::text(store, "home.unnamed_device")).to_string()))
        .collect();
    // Those with the same name also tell where they are.
    let (mut known, mut twice) = (HashSet::new(), HashSet::new());
    for (_, name) in &found {
        if !known.insert(name.clone()) {
            twice.insert(name.clone());
        }
    }
    let areas: HashMap<String, String> = if twice.is_empty() { HashMap::new() } else { names(store, Source::Areas, "area_id").into_iter().collect() };
    for (device, name) in &mut found {
        if let Some(area) = device["area_id"].as_str().and_then(|id| areas.get(id)).filter(|_| twice.contains(name)) {
            *name = format!("{name} · {area}");
        }
    }
    sorted(found.into_iter().map(|(d, name)| (d["id"].as_str().unwrap_or("").to_string(), name)).collect())
}

/// Which scripts have fields, and which of those are required. Of thousands of texts, only this is kept.
pub fn forms(scripts: &Value) -> Value {
    let all = scripts.as_object().into_iter().flatten().filter_map(|(name, script)| {
        let fields = script["fields"].as_object().filter(|f| !f.is_empty())?;
        let required: Vec<&String> = fields.iter().filter(|(_, raw)| raw["required"] == true).map(|(key, _)| key).collect();
        Some((name.clone(), json!(required)))
    });
    Value::Object(all.collect())
}

/// Hue, saturation and brightness of a colour with red, green and blue.
pub(crate) fn hsv(value: &Value) -> Option<[f64; 3]> {
    let part = |index: usize| value.get(index).and_then(Value::as_f64).map(|v| v.clamp(0.0, 255.0));
    let (r, g, b) = (part(0)?, part(1)?, part(2)?);
    let most = r.max(g).max(b);
    let range = most - r.min(g).min(b);
    let hue = if range == 0.0 {
        0.0
    } else if most == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    Some([hue * 60.0, if most == 0.0 { 0.0 } else { range / most * 100.0 }, most / 2.55])
}

pub(crate) fn rgb_of([hue, saturation, brightness]: [f64; 3]) -> [u8; 3] {
    hue_color(hue, saturation).map(|c| (c * brightness / 100.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Feed;

    #[test]
    fn devices_are_filtered() {
        let mut store = Store::new("en");
        let devices = json!([
            {"id": "a", "name": "Lamp", "manufacturer": "Ikea", "area_id": "r", "config_entries": ["e1"], "sw_version": "1"},
            {"id": "b", "name": "x", "name_by_user": "Lamp", "manufacturer": "Hue", "area_id": "s", "config_entries": ["e2"]},
            {"id": "c", "name": "button", "manufacturer": "Hue", "config_entries": []},
            {"id": "d", "name": "Old", "disabled_by": "user"},
        ]);
        let small = Source::Devices.needed(devices);
        assert_eq!((small.as_array().unwrap().len(), small[0].get("sw_version")), (3, None));
        let names = |store: &Store, more: Value| options(store, "device", &more).into_iter().map(|o| o.1).collect::<Vec<_>>();
        assert!(names(&store, json!({})).is_empty());
        store.apply_feed(Feed::Source(Source::Devices), &small, 0.0);
        store.apply_feed(Feed::Source(Source::Areas), &json!([{"area_id": "r", "name": "Room"}, {"area_id": "s", "name": "Stairs"}]), 0.0);
        assert_eq!(names(&store, json!({})), ["button", "Lamp · Room", "Lamp · Stairs"]);
        assert_eq!(names(&store, json!({"filter": [{"manufacturer": "Hue"}]})), ["button", "Lamp"]);
        assert_eq!(names(&store, json!({"manufacturer": "Ikea"})), ["Lamp"]);
        // The integration is only known with more lists.
        let zha = json!({"filter": {"integration": "zha"}});
        assert!(names(&store, zha.clone()).is_empty());
        let entities = json!({"entities": [{"ei": "light.b", "di": "b", "pl": "hue"}, {"ei": "event.c", "di": "c", "pl": "zha", "en": "x"}, {"ei": "sun.sun", "pl": "sun"}]});
        store.apply_feed(Feed::Source(Source::Entities), &Source::Entities.needed(entities), 0.0);
        // Not for everyone.
        store.apply_feed(Feed::Source(Source::Integrations), &Source::Integrations.needed(Value::Null), 0.0);
        assert_eq!(names(&store, zha.clone()), ["button"]);
        store.apply_feed(Feed::Source(Source::Integrations), &json!([{"entry_id": "e1", "domain": "zha"}]), 0.0);
        assert_eq!(names(&store, zha), ["button", "Lamp"]);
        assert_eq!(names(&store, json!({"entity": {"domain": ["light"]}})), ["Lamp"]);
        let bell = json!({"entity": [{"domain": "event", "device_class": "doorbell"}]});
        assert_eq!(device_domains(&bell), ["event"]);
        assert!(names(&store, bell.clone()).is_empty());
        store.apply_feed(Feed::Candidates { domains: vec![] }, &json!([{"entity_id": "event.c", "attributes": {"device_class": "doorbell"}}]), 0.0);
        assert_eq!(names(&store, bell), ["button"]);
    }

    #[test]
    fn colours_keep_their_parts() {
        for rgb in [[255, 0, 0], [0, 255, 0], [10, 20, 250], [255, 255, 255], [0, 0, 0], [130, 7, 99]] {
            assert_eq!(rgb_of(hsv(&json!(rgb)).unwrap()), rgb);
        }
        assert_eq!(hsv(&json!("red")), None);
    }

    #[test]
    fn only_scripts_with_fields_count() {
        let scripts = json!({"a": {"fields": {}}, "b": {"fields": {"x": {"required": true}, "y": {}}}, "c": {"fields": {"y": {}}}, "turn_on": {}});
        assert_eq!(forms(&scripts), json!({"b": ["x"], "c": []}));
    }
}
