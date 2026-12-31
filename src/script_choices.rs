//! What the fields of scripts can choose from: areas, floors, labels and devices, and colours.
//!
//! The registries are only loaded while the window of a script needs them, and without what is not used.
//! Rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::features::hue_color;
use crate::format;
use crate::script_fields::Candidate;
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
    /// The same with the areas and labels of all entities, for targets.
    Places,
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
            Self::Entities | Self::Places => "config/entity_registry/list_for_display",
            Self::Integrations => "config_entries/get",
        }})
    }

    /// The part of an answer that is used, because a house can have thousands of entities.
    pub fn needed(self, mut answer: Value) -> Value {
        let keys: &[&str] = match self {
            Self::Areas => &["area_id", "name", "icon", "floor_id", "labels"],
            Self::Floors => &["floor_id", "name", "icon", "level"],
            Self::Labels => &["label_id", "name", "icon"],
            Self::Devices => &["id", "name", "name_by_user", "manufacturer", "model", "model_id", "area_id", "config_entries", "labels"],
            Self::Entities => &["ei", "di", "pl"],
            Self::Places => &["ei", "di", "pl", "ai", "lb"],
            Self::Integrations => &["entry_id", "domain"],
        };
        let list = if matches!(self, Self::Entities | Self::Places) { answer["entities"].take() } else { answer };
        let Value::Array(list) = list else { return json!([]) };
        let used = list.into_iter().filter(|entry| match self {
            Self::Devices => entry["disabled_by"].is_null(),
            Self::Entities => entry["di"].is_string(),
            _ => true,
        });
        let small = used.map(|mut entry| {
            let part = |key: &&str| Some((key.to_string(), entry.get_mut(*key)?.take())).filter(|p| !p.1.is_null() && p.1 != json!([]));
            Value::Object(keys.iter().filter_map(part).collect::<Map<_, _>>())
        });
        Value::Array(small.collect())
    }
}

pub(crate) fn entries(store: &Store, registry: Source) -> impl Iterator<Item = &Value> {
    store.registries.get(&registry).and_then(Value::as_array).into_iter().flatten()
}

pub(crate) fn list(value: &Value) -> Vec<&Value> {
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

/// Whether only areas and floors with certain devices or entities can be chosen.
pub(crate) fn is_scoped(more: &Value) -> bool {
    !more["entity"].is_null() || !more["device"].is_null()
}

/// The entities that a field can have.
pub(crate) fn entities<'s>(store: &'s Store, more: &Value) -> Vec<&'s Candidate> {
    let has = |list: &Value, id: &str| list.as_array().is_some_and(|all| all.iter().any(|i| i == id));
    let (include, exclude) = (&more["include_entities"], &more["exclude_entities"]);
    let named = |c: &&Candidate| (include.is_null() || has(include, &c.id)) && !has(exclude, &c.id);
    reachable(store, &filters(more)).unwrap_or_default().into_iter().filter(named).collect()
}

/// What has to be loaded for a field, by the kind of its selector.
pub(crate) fn registries(kind: &str, more: &Value) -> Vec<Source> {
    match kind {
        "area" | "floor" if is_scoped(more) => registries("target", more),
        "area" => vec![Source::Areas, Source::Floors],
        "floor" => vec![Source::Floors],
        // They tell where an entity is.
        "entity" => {
            let mut all = vec![Source::Places, Source::Devices, Source::Areas];
            if filters(more).iter().any(|f| f["device"]["integration"].is_string()) {
                all.push(Source::Integrations);
            }
            all
        }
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
        "target" => {
            let mut all = vec![Source::Places, Source::Devices, Source::Areas, Source::Floors, Source::Labels];
            if list(&more["device"]).iter().any(|f| f["integration"].is_string()) {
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
        "area" | "floor" if is_scoped(more) => {
            let places = targets(store, more, &Value::Null).map(|t| t.places).unwrap_or_default();
            let key = format!("{kind}_id");
            let all = places.iter().filter(|p| p.floor == (kind == "floor")).filter_map(|p| Some((p.entry[&key].as_str()?.to_string(), p.entry["name"].as_str()?.to_string())));
            if kind == "area" { sorted(all.collect()) } else { all.collect() }
        }
        "entity" => entities(store, more).into_iter().map(|c| (c.id.clone(), c.name.clone())).collect(),
        "area" => sorted(names(store, Source::Areas, "area_id")),
        "label" => sorted(names(store, Source::Labels, "label_id")),
        // They have an order of their own.
        "floor" => names(store, Source::Floors, "floor_id"),
        "device" => devices(store, more),
        _ => vec![],
    }
}

/// The devices with their entities, and what the integrations are called.
struct Owned<'s> {
    entities: HashMap<&'s str, Vec<&'s Value>>,
    domains: HashMap<&'s str, &'s str>,
}

impl<'s> Owned<'s> {
    fn new(store: &'s Store, source: Source) -> Self {
        let mut entities: HashMap<&str, Vec<&Value>> = HashMap::new();
        for entity in entries(store, source) {
            if let Some(device) = entity["di"].as_str() {
                entities.entry(device).or_default().push(entity);
            }
        }
        let domains = entries(store, Source::Integrations).filter_map(|e| Some((e["entry_id"].as_str()?, e["domain"].as_str()?))).collect();
        Self { entities, domains }
    }

    fn of(&self, device: &Value) -> &[&'s Value] {
        device["id"].as_str().and_then(|id| self.entities.get(id)).map_or(&[][..], Vec::as_slice)
    }

    fn fits(&self, device: &Value, filters: &[&Value]) -> bool {
        filters.iter().any(|filter| {
            let integration = filter["integration"].as_str().is_none_or(|wanted| {
                list(&device["config_entries"]).into_iter().filter_map(Value::as_str).any(|id| self.domains.get(id) == Some(&wanted))
                    || self.of(device).iter().any(|e| e["pl"] == wanted)
            });
            integration && ["manufacturer", "model", "model_id"].iter().all(|key| filter[*key].is_null() || filter[*key] == device[*key])
        })
    }
}

fn devices(store: &Store, more: &Value) -> Vec<(String, String)> {
    if registries("device", more).iter().any(|r| !store.registries.contains_key(r)) {
        return vec![];
    }
    let owned = Owned::new(store, Source::Entities);
    let filters = filters(more);
    let same = |filter: &Value, value: &Value| list(filter).is_empty() || list(filter).contains(&value);
    let has_entity = |device: &Value| {
        more["entity"].is_null()
            || owned.of(device).iter().any(|entity| {
                let id = entity["ei"].as_str().unwrap_or("");
                list(&more["entity"]).into_iter().any(|filter| {
                    let class = || store.candidates.iter().flatten().find(|c| c.id == id).and_then(|c| c.class.clone()).map_or(Value::Null, Value::from);
                    same(&filter["domain"], &domain(id).into())
                        && same(&filter["integration"], &entity["pl"])
                        && (filter["device_class"].is_null() || same(&filter["device_class"], &class()))
                })
            })
    };
    named(store, entries(store, Source::Devices).filter(|d| owned.fits(d, &filters) && has_entity(d)))
}

pub(crate) fn device_name<'s>(store: &'s Store, device: &'s Value) -> &'s str {
    device["name_by_user"].as_str().or(device["name"].as_str()).unwrap_or(format::text(store, "home.unnamed_device"))
}

/// The IDs and names of devices.
fn named<'s>(store: &'s Store, devices: impl Iterator<Item = &'s Value>) -> Vec<(String, String)> {
    sorted(devices.filter_map(|d| Some((d["id"].as_str()?.to_string(), device_name(store, d).to_string()))).collect())
}

/// What a target can consist of.
#[derive(Default)]
pub(crate) struct Targets<'s> {
    pub entities: Vec<&'s Candidate>,
    pub devices: Vec<(String, String)>,
    /// Floors, each with its areas behind it, and at the end the areas without a floor.
    pub places: Vec<Place<'s>>,
    pub labels: Vec<&'s Value>,
}

pub(crate) struct Place<'s> {
    pub entry: &'s Value,
    pub floor: bool,
    /// Whether it belongs to the floor above it.
    pub nested: bool,
    /// The last one of its floor.
    pub last: bool,
}

/// The entities that a target may have. `None` until they are known.
pub(crate) fn reachable<'s>(store: &'s Store, filters: &[&Value]) -> Option<Vec<&'s Candidate>> {
    let by_device = filters.iter().any(|f| !f["device"].is_null());
    let known: HashMap<&str, &Value> = if by_device || filters.iter().any(|f| !f["integration"].is_null()) {
        entries(store, Source::Places).filter_map(|e| Some((e["ei"].as_str()?, e))).collect()
    } else {
        HashMap::new()
    };
    let devices = by_device.then(|| {
        let all: HashMap<&str, &Value> = entries(store, Source::Devices).filter_map(|d| Some((d["id"].as_str()?, d))).collect();
        (Owned::new(store, Source::Places), all)
    });
    let fits = |candidate: &Candidate| {
        let entry = known.get(candidate.id.as_str());
        // An entity without a device fits no condition for devices.
        let has_device = |wanted: &Value| {
            let device = entry.and_then(|e| e["di"].as_str());
            devices.as_ref().zip(device).is_some_and(|((owned, all), id)| all.get(id).is_some_and(|d| owned.fits(d, &[wanted])))
        };
        let one = |f: &&Value| {
            candidate.fits(f) && (f["integration"].is_null() || entry.is_some_and(|e| e["pl"] == f["integration"])) && (f["device"].is_null() || has_device(&f["device"]))
        };
        filters.is_empty() || filters.iter().any(one)
    };
    Some(store.candidates.as_ref()?.iter().filter(|c| fits(c)).collect())
}

/// Everything with an entity that the target may have, but not what is in `chosen` already.
pub(crate) fn targets<'s>(store: &'s Store, more: &Value, chosen: &Value) -> Option<Targets<'s>> {
    if registries("target", more).iter().any(|r| !store.registries.contains_key(r)) {
        return None;
    }
    let mut entities = reachable(store, &list(&more["entity"]))?;
    let ids: HashSet<&str> = entities.iter().map(|c| c.id.as_str()).collect();
    let is_chosen = |kind: &str, id: &Value| list(&chosen[format!("{kind}_id")]).contains(&id);
    let owned = Owned::new(store, Source::Places);
    let filters = list(&more["device"]);
    let reaches = |entity: &Value| entity["ei"].as_str().is_some_and(|id| ids.contains(id));
    let devices: Vec<&Value> =
        entries(store, Source::Devices).filter(|d| (filters.is_empty() || owned.fits(d, &filters)) && owned.of(d).iter().any(|e| reaches(e))).collect();
    // Areas and labels count if something in them can be used.
    let (mut areas, mut labels) = (HashSet::new(), HashSet::new());
    for (area, own) in devices.iter().map(|d| (&d["area_id"], &d["labels"])).chain(entries(store, Source::Places).filter(|e| reaches(e)).map(|e| (&e["ai"], &e["lb"]))) {
        areas.extend(area.as_str());
        labels.extend(list(own).into_iter().filter_map(Value::as_str));
    }
    let known = |set: &HashSet<&str>, id: &Value| id.as_str().is_some_and(|id| set.contains(id));
    let used: Vec<&Value> = entries(store, Source::Areas).filter(|a| known(&areas, &a["area_id"])).collect();
    labels.extend(used.iter().flat_map(|a| list(&a["labels"])).filter_map(Value::as_str));
    // A floor contains its areas.
    let open: Vec<&Value> = used.into_iter().filter(|a| !is_chosen("area", &a["area_id"]) && !is_chosen("floor", &a["floor_id"])).collect();
    let mut places = vec![];
    let floors: Vec<&Value> = entries(store, Source::Floors).collect();
    for floor in &floors {
        let own: Vec<&&Value> = open.iter().filter(|a| a["floor_id"] == floor["floor_id"]).collect();
        if own.is_empty() || is_chosen("floor", &floor["floor_id"]) {
            continue;
        }
        places.push(Place { entry: floor, floor: true, nested: false, last: false });
        let count = own.len();
        places.extend(own.into_iter().enumerate().map(|(index, area)| Place { entry: area, floor: false, nested: true, last: index + 1 == count }));
    }
    let single = open.iter().filter(|a| !floors.iter().any(|f| f["floor_id"] == a["floor_id"]));
    places.extend(single.map(|area| Place { entry: area, floor: false, nested: false, last: false }));
    entities.retain(|c| !list(&chosen["entity_id"]).iter().any(|id| **id == c.id.as_str()));
    let mut labels: Vec<&Value> = entries(store, Source::Labels).filter(|l| known(&labels, &l["label_id"]) && !is_chosen("label", &l["label_id"])).collect();
    labels.sort_by_cached_key(|l| l["name"].as_str().unwrap_or("").to_lowercase());
    let devices = named(store, devices.into_iter().filter(|d| !is_chosen("device", &d["id"])));
    Some(Targets { entities, devices, places, labels })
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
        assert_eq!(names(&store, json!({})), ["button", "Lamp", "Lamp"]);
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
    fn entities_are_filtered_by_unit_and_device() {
        let mut store = Store::new("en");
        let ids = |store: &Store, filter: Value| options(store, "entity", &json!({"filter": filter})).into_iter().map(|o| o.0).collect::<Vec<_>>();
        let state = |id: &str, unit: Value| json!({"entity_id": id, "attributes": {"unit_of_measurement": unit}});
        let states = json!([state("sensor.a", json!("W")), state("sensor.b", json!("kW")), state("sensor.c", json!("°C")), state("light.d", Value::Null)]);
        store.apply_feed(Feed::Candidates { domains: vec![] }, &states, 0.0);
        assert_eq!(ids(&store, json!({"unit_of_measurement": "W"})), ["sensor.a"]);
        assert_eq!(ids(&store, json!([{"unit_of_measurement": ["W", "kW"]}, {"domain": "light"}])), ["light.d", "sensor.a", "sensor.b"]);
        let hue = json!({"device": {"manufacturer": "Hue"}});
        assert!(ids(&store, hue.clone()).is_empty(), "the devices are not known yet");
        let entities = json!({"entities": [{"ei": "sensor.a", "di": "1", "pl": "hue"}, {"ei": "sensor.b", "di": "2", "pl": "zha"}, {"ei": "sensor.c", "pl": "hue"}, {"ei": "light.d", "di": "1", "pl": "other"}]});
        store.apply_feed(Feed::Source(Source::Places), &Source::Places.needed(entities), 0.0);
        let devices = json!([{"id": "1", "manufacturer": "Hue", "model": "x", "config_entries": ["e1"]}, {"id": "2", "manufacturer": "Hue", "model": "y", "config_entries": ["e2"]}]);
        store.apply_feed(Feed::Source(Source::Devices), &Source::Devices.needed(devices), 0.0);
        store.apply_feed(Feed::Source(Source::Integrations), &json!([{"entry_id": "e1", "domain": "bridge"}]), 0.0);
        assert_eq!(ids(&store, hue), ["light.d", "sensor.a", "sensor.b"]);
        assert_eq!(ids(&store, json!({"device": {}})), ["light.d", "sensor.a", "sensor.b"]);
        assert_eq!(ids(&store, json!({"domain": "sensor", "device": {"manufacturer": "Hue", "model": "x"}})), ["sensor.a"]);
        // The integration of the device, not that of the entity.
        assert_eq!(ids(&store, json!({"device": {"integration": "bridge"}})), ["light.d", "sensor.a"]);
        assert_eq!(ids(&store, json!({"integration": "hue", "device": {"integration": "bridge"}})), ["sensor.a"]);
        let needs = |filter: Value| registries("entity", &json!({"filter": filter})).contains(&Source::Integrations);
        assert_eq!([needs(json!([{"domain": "light"}, {"device": {"integration": "x"}}])), needs(json!({"device": {"model": "x"}, "integration": "x"}))], [true, false]);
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
