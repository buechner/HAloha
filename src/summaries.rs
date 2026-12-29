//! What the cards count that sum up the whole home: lights, locks, batteries, updates and more.
//!
//! The rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::store::domain;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Summary {
    Light,
    Climate,
    Security,
    Media,
    Maintenance,
    Persons,
    Updates,
}

/// The entities of the whole home that a summary counts. They are found once for each connection
/// and dashboard.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summaries {
    pub lists: HashMap<Summary, Vec<String>>,
    /// Which sensor says that a battery is being charged.
    pub chargers: HashMap<String, String>,
}

/// What is needed of a state to know who counts it.
#[derive(Debug, Clone)]
pub struct Known {
    id: String,
    class: Option<String>,
    members: Vec<String>,
}

const COUNTED: [&str; 8] = ["alarm_control_panel", "binary_sensor", "light", "lock", "media_player", "person", "sensor", "update"];

/// Where flows come from that show a device that has been found.
const SOURCES: [&str; 13] = [
    "bluetooth", "dhcp", "discovery", "esphome", "hardware", "hassio", "homekit", "integration_discovery", "mqtt", "ssdp", "unignore", "usb", "zeroconf",
];

/// The summaries that the cards of a dashboard show.
pub fn wanted(config: &Value) -> BTreeSet<Summary> {
    fn walk(value: &Value, out: &mut BTreeSet<Summary>) {
        match value["type"].as_str() {
            Some("home-summary") => out.extend(match value["summary"].as_str().unwrap_or("") {
                "light" => Some(Summary::Light),
                "climate" => Some(Summary::Climate),
                "security" => Some(Summary::Security),
                "media_players" => Some(Summary::Media),
                "maintenance" => Some(Summary::Maintenance),
                "persons" => Some(Summary::Persons),
                _ => None,
            }),
            Some("updates") => _ = out.insert(Summary::Updates),
            _ => {}
        }
        match value {
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(config, &mut out);
    out
}

/// Whether the states of the whole home have to be known. The areas name their sensors themselves.
pub fn needs_states(wanted: &BTreeSet<Summary>) -> bool {
    wanted.iter().any(|s| *s != Summary::Climate)
}

/// Keeps the little that is needed of all states.
pub fn known(states: &Value) -> Vec<Known> {
    let text = |value: &Value| value.as_str().map(str::to_string);
    states
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|state| {
            let id = state["entity_id"].as_str()?;
            let more = &state["attributes"];
            let members = if more["group_entities"].is_null() { &more["entity_id"] } else { &more["group_entities"] };
            let members: Vec<String> = members.as_array().into_iter().flatten().filter_map(text).collect();
            let class = text(&more["device_class"]);
            let counts = match domain(id) {
                "sensor" => class.as_deref() == Some("battery"),
                "binary_sensor" => matches!(class.as_deref(), Some("battery" | "battery_charging" | "problem")),
                other => COUNTED.contains(&other),
            };
            (counts || !members.is_empty()).then(|| Known { id: id.into(), class, members })
        })
        .collect()
}

/// Without the groups that have one of the others in them, however deep.
fn without_groups(list: Vec<String>, states: &[Known]) -> Vec<String> {
    let members: HashMap<&str, &Vec<String>> = states.iter().map(|s| (s.id.as_str(), &s.members)).collect();
    let mut listed: HashSet<String> = list.iter().cloned().collect();
    list.into_iter()
        .filter(|group| {
            let mut seen = HashSet::from([group.as_str()]);
            let mut queue = VecDeque::from([group.as_str()]);
            while let Some(id) = queue.pop_front() {
                for member in members.get(id).into_iter().copied().flatten() {
                    if !seen.insert(member) {
                        continue;
                    }
                    if listed.contains(member) {
                        // Of two groups that have each other, one stays.
                        listed.remove(group);
                        return false;
                    }
                    queue.push_back(member);
                }
            }
            true
        })
        .collect()
}

impl Summaries {
    /// `registry` is the list of entities for the display, and `areas` that of the areas.
    pub fn find(wanted: &BTreeSet<Summary>, states: &[Known], registry: &Value, areas: &Value) -> Self {
        let entries: HashMap<&str, &Value> =
            registry["entities"].as_array().into_iter().flatten().filter_map(|e| Some((e["ei"].as_str()?, e))).collect();
        let hidden = |id: &str| entries.get(id).is_some_and(|e| e["hb"] == true);
        // Settings and diagnoses of a device do not count.
        let main = |id: &str| entries.get(id).is_none_or(|e| e["ec"].is_null());
        let pick = |fits: &dyn Fn(&Known) -> bool| states.iter().filter(|s| fits(s)).map(|s| s.id.clone()).collect::<Vec<String>>();
        let of = |domains: &[&str]| pick(&|s| domains.contains(&domain(&s.id)) && main(&s.id) && !hidden(&s.id));
        let mut out = Self::default();
        for summary in wanted {
            let list = match summary {
                Summary::Light => without_groups(of(&["light"]), states),
                Summary::Security => of(&["alarm_control_panel", "lock"]),
                Summary::Media => of(&["media_player"]),
                Summary::Persons => pick(&|s| domain(&s.id) == "person" && !hidden(&s.id)),
                Summary::Updates => pick(&|s| domain(&s.id) == "update"),
                Summary::Maintenance => {
                    pick(&|s| matches!(domain(&s.id), "binary_sensor" | "sensor") && matches!(s.class.as_deref(), Some("battery" | "problem")) && !hidden(&s.id))
                }
                Summary::Climate => {
                    areas.as_array().into_iter().flatten().filter_map(|a| a["temperature_entity_id"].as_str()).map(str::to_string).collect()
                }
            };
            if *summary == Summary::Maintenance {
                let device = |id: &str| entries.get(id).and_then(|e| e["di"].as_str());
                let mut charging: HashMap<&str, &str> = HashMap::new();
                for state in states.iter().filter(|s| s.class.as_deref() == Some("battery_charging")) {
                    if let Some(device) = device(&state.id) {
                        charging.entry(device).or_insert(&state.id);
                    }
                }
                let charger = |id: &String| Some((id.clone(), charging.get(device(id)?)?.to_string()));
                out.chargers = list.iter().filter(|id| domain(id) == "sensor").filter_map(charger).collect();
            }
            out.lists.insert(*summary, list);
        }
        out
    }

    /// All entities whose states are needed.
    pub fn entities(&self) -> BTreeSet<String> {
        self.lists.values().flatten().chain(self.chargers.values()).cloned().collect()
    }

    pub fn of(&self, summary: Summary) -> &[String] {
        self.lists.get(&summary).map_or(&[], Vec::as_slice)
    }
}

/// How many of the listed problems are not ignored.
pub fn problems(list: &Value) -> usize {
    list["issues"].as_array().into_iter().flatten().filter(|i| i["ignored"] != true).count()
}

/// Applies the changes to the devices that have been found.
pub fn found_devices(known: &mut Option<BTreeSet<String>>, event: &Value) {
    let Some(messages) = event.as_array() else { return };
    if messages.is_empty() || messages.iter().any(|m| m["type"].is_null()) {
        *known = Some(BTreeSet::new());
    }
    let known = known.get_or_insert_default();
    for message in messages {
        let Some(id) = message["flow_id"].as_str().or(message["flow"]["flow_id"].as_str()) else { continue };
        if message["type"] == "removed" {
            known.remove(id);
        } else if message["flow"]["context"]["source"].as_str().is_some_and(|s| SOURCES.contains(&s)) {
            known.insert(id.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_what_the_cards_sum_up() {
        let config = json!({"views": [{"sections": [{"cards": [
            {"type": "home-summary", "summary": "light"}, {"type": "home-summary", "summary": "energy"}, {"type": "updates"},
        ]}]}]});
        assert_eq!(wanted(&config), BTreeSet::from([Summary::Light, Summary::Updates]));
        assert!(needs_states(&wanted(&config)) && !needs_states(&BTreeSet::from([Summary::Climate])));
        assert!(wanted(&json!({"cards": [{"type": "repairs"}]})).is_empty());
    }

    #[test]
    fn counts_the_same_entities_as_the_original() {
        let state = |id: &str, more: Value| json!({"entity_id": id, "state": "on", "attributes": more});
        let states = known(&json!([
            state("light.a", json!({})), state("light.b", json!({"group_entities": [], "entity_id": ["light.a"]})), state("light.hidden", json!({})), state("light.led", json!({})),
            state("light.all", json!({"entity_id": ["group.inner"]})), state("group.inner", json!({"entity_id": ["light.a"]})),
            state("light.one", json!({"entity_id": ["light.two"]})), state("light.two", json!({"entity_id": ["light.one"]})),
            state("lock.a", json!({})), state("alarm_control_panel.a", json!({})), state("camera.a", json!({})),
            state("sensor.phone", json!({"device_class": "battery"})), state("sensor.t", json!({"device_class": "temperature"})),
            state("binary_sensor.charges", json!({"device_class": "battery_charging"})), state("binary_sensor.leak", json!({"device_class": "problem"})),
            state("update.a", json!({})), state("person.a", json!({})), state("media_player.a", json!({})),
        ]));
        assert!(!states.iter().any(|s| s.id == "sensor.t" || s.id == "camera.a"));
        let registry = json!({"entities": [
            {"ei": "light.hidden", "hb": true}, {"ei": "light.led", "ec": 0}, {"ei": "update.a", "hb": true, "ec": 0},
            {"ei": "sensor.phone", "di": "d1", "ec": 1}, {"ei": "binary_sensor.charges", "di": "d1"},
        ]});
        let areas = json!([{"area_id": "a", "temperature_entity_id": "sensor.t"}, {"area_id": "b", "temperature_entity_id": null}]);
        use Summary::*;
        let found = Summaries::find(&BTreeSet::from([Light, Climate, Security, Media, Maintenance, Persons, Updates]), &states, &registry, &areas);
        assert_eq!(found.of(Light), ["light.a", "light.b", "light.two"]);
        assert_eq!(found.of(Climate), ["sensor.t"]);
        assert_eq!(found.of(Security), ["lock.a", "alarm_control_panel.a"]);
        assert_eq!(found.of(Maintenance), ["sensor.phone", "binary_sensor.leak"]);
        assert_eq!(found.chargers["sensor.phone"], "binary_sensor.charges");
        assert_eq!((found.of(Media), found.of(Persons), found.of(Updates)), (&["media_player.a".into()][..], &["person.a".into()][..], &["update.a".into()][..]));
        assert!(found.entities().contains("binary_sensor.charges"));
        assert!(Summaries::default().of(Light).is_empty());
    }

    #[test]
    fn devices_come_and_go() {
        let mut known = None;
        let flow = |kind: Value, id: &str, source: &str| json!({"type": kind, "flow_id": id, "flow": {"flow_id": id, "context": {"source": source}}});
        found_devices(&mut known, &Value::Null);
        assert_eq!(known, None);
        found_devices(&mut known, &json!([flow(Value::Null, "a", "zeroconf"), flow(Value::Null, "b", "user")]));
        assert_eq!(known.as_ref().unwrap().len(), 1);
        found_devices(&mut known, &json!([flow(json!("added"), "c", "usb")]));
        found_devices(&mut known, &json!([{"type": "removed", "flow_id": "a"}]));
        assert_eq!(known, Some(BTreeSet::from(["c".to_string()])));
        found_devices(&mut known, &json!([]));
        assert_eq!(known, Some(BTreeSet::new()));
        assert_eq!(problems(&json!({"issues": [{"ignored": false}, {"ignored": true}, {}]})), 2);
    }
}
