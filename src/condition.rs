//! Visibility conditions of cards, sections and conditional cards.

use crate::client::is_entity_id;
use crate::store::{Entity, Feed, Store};
use chrono::{DateTime, Datelike, NaiveDateTime, NaiveTime};
use crate::zones::Local;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

pub struct Context<'a> {
    pub store: &'a Store,
    /// Width of the window, for `screen` conditions.
    pub width: f32,
    /// Seconds since 1970, for `time` conditions.
    pub now: f64,
    /// How many columns a view with sections has space for, for `view_columns`
    /// conditions. Other views have no such number.
    pub columns: Option<usize>,
}

/// While the answer depends on Home Assistant and is not there yet, or is an
/// error, the card is hidden like in the original.
pub fn all(context: &Context, conditions: &Value) -> bool {
    every(context, conditions) == Some(true)
}

/// Whether only Home Assistant can evaluate a condition, such as `template` or `sun`.
fn is_remote(condition: &Value) -> bool {
    let given = |keys: &[&str]| keys.iter().any(|key| !condition[*key].is_null());
    match condition["condition"].as_str().unwrap_or("state") {
        "screen" | "user" | "view_columns" | "location" | "time" | "and" | "or" | "not" => false,
        // With `entity_id` it is written like in an automation, which can do more.
        kind @ ("state" | "numeric_state") => given(&["entity_id"]) && {
            let names_entity = |v: &Value| v.as_str().is_some_and(is_entity_id);
            let special = if kind == "state" {
                names_entity(&condition["state"]) || condition["state"].as_array().is_some_and(|list| list.iter().any(names_entity))
            } else {
                condition["above"].is_string() || condition["below"].is_string()
            };
            special || !condition["entity_id"].is_string() || given(&["attribute", "for", "match", "value_template"])
        },
        _ => true,
    }
}

/// The conditions in a part of a dashboard that Home Assistant has to evaluate.
pub fn feeds(config: &Value) -> Vec<Feed> {
    fn walk(conditions: &Value, out: &mut Vec<Feed>) {
        for condition in listed(conditions) {
            if is_remote(condition) {
                out.push(Feed::Condition { condition: condition.to_string() });
            } else {
                walk(&condition["conditions"], out);
            }
        }
    }
    let mut out = vec![];
    walk(&config["visibility"], &mut out);
    walk(&config["conditions"], &mut out);
    out
}

/// Whether a condition is met, or nothing if that is not known.
fn check(context: &Context, condition: &Value) -> Option<bool> {
    if is_remote(condition) {
        return context.store.conditions.get(&condition.to_string()).copied();
    }
    Some(match condition["condition"].as_str().unwrap_or("state") {
        "state" => state(context, condition),
        "numeric_state" => numeric(context, condition),
        "screen" => screen(condition["media_query"].as_str().unwrap_or(""), context.width),
        "user" => context.store.user.as_deref().is_some_and(|user| names(&condition["users"], user)),
        "time" => time(condition, context.now),
        "location" => location(context.store, condition),
        "view_columns" => context.columns.is_none_or(|columns| {
            let limit = |key: &str| condition[key].as_f64();
            limit("min").is_none_or(|min| columns as f64 >= min) && limit("max").is_none_or(|max| columns as f64 <= max)
        }),
        "and" | "or" | "not" if condition["conditions"].is_null() => true,
        "and" => return every(context, &condition["conditions"]),
        "or" => return some(context, &condition["conditions"]),
        // Not all of them, unlike in automations, where it is none of them.
        "not" => return every(context, &condition["conditions"]).map(|met| !met),
        _ => return None,
    })
}

/// The conditions of a list, or a single one, without those that are switched off.
fn listed(conditions: &Value) -> impl Iterator<Item = &Value> {
    let list = conditions.as_array().map_or(std::slice::from_ref(conditions), Vec::as_slice);
    list.iter().filter(|c| c.is_object() && c["enabled"] != false)
}

fn every(context: &Context, conditions: &Value) -> Option<bool> {
    listed(conditions).map(|c| check(context, c)).fold(Some(true), |all, one| match (all, one) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), one) => one,
        (None, _) => None,
    })
}

fn some(context: &Context, conditions: &Value) -> Option<bool> {
    listed(conditions).map(|c| check(context, c)).fold(Some(false), |any, one| match (any, one) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), one) => one,
        (None, _) => None,
    })
}

/// Whether a text, or one of a list, is the wanted one.
fn names(value: &Value, wanted: &str) -> bool {
    value == wanted || value.as_array().is_some_and(|list| list.iter().any(|v| v == wanted))
}

/// Whether the tab of a view is shown. It can be limited to some users.
pub fn has_tab(view: &Value, user: Option<&str>) -> bool {
    match &view["visible"] {
        Value::Array(list) => user.is_some_and(|user| list.iter().any(|v| v["user"] == user)),
        visible => *visible != false,
    }
}

fn time(condition: &Value, now: f64) -> bool {
    let now = DateTime::from_timestamp_millis((now * 1000.0) as i64).unwrap_or_default().with_timezone(&Local);
    in_time(condition, now.naive_local())
}

fn in_time(condition: &Value, now: NaiveDateTime) -> bool {
    let weekdays = &condition["weekdays"];
    let day = now.weekday().to_string().to_lowercase();
    if !weekdays.is_null() && *weekdays != json!([]) && !names(weekdays, &day) {
        return false;
    }
    // Without quotes, YAML makes a number of a time, which is an error in the original too.
    let (after, before) = (&condition["after"], &condition["before"]);
    if [after, before].iter().any(|t| !t.is_null() && !t.is_string()) {
        return false;
    }
    let read = |value: &Value| {
        let mut parts = value.as_str()?.split(':').map(|part| part.trim().parse::<u32>());
        let (hour, minute, second) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next().unwrap_or(Ok(0)).ok()?);
        NaiveTime::from_hms_opt(hour, minute, second)
    };
    let now = now.time();
    match (read(after), read(before)) {
        // The time goes past midnight.
        (Some(after), Some(before)) if before < after => now >= after || now <= before,
        (after, before) => after.is_none_or(|after| now >= after) && before.is_none_or(|before| now <= before),
    }
}

/// Whether the person that belongs to the user is at one of the places.
fn location(store: &Store, condition: &Value) -> bool {
    let person = |e: &&Entity| e.domain() == "person" && store.user.as_deref().is_some_and(|user| e.attr("user_id").is_some_and(|id| id == user));
    // Two persons with the same user are a mistake, but the answer must not change by chance.
    let Some(person) = store.entities.values().filter(person).min_by(|a, b| a.id.cmp(&b.id)) else { return false };
    let state = person.state.as_str();
    if names(&condition["locations"], state) || condition["away"] == true && state == "not_home" {
        return true;
    }
    let Some(zones) = store.zones.get(&condition["target"].to_string()) else { return false };
    let chosen = |zone: &str| zones.iter().any(|z| z == zone) && store.get(zone).is_some();
    // The state of a person is the name of the zone, unless the zone is passive.
    let gives_state = |zone: &str| {
        let Some(zone) = store.get(zone).filter(|z| z.attr("passive").is_none_or(|p| *p != true)) else { return false };
        if zone.id == "zone.home" { state == "home" } else { zone.attr("friendly_name").is_some_and(|name| name == state) }
    };
    let inside: Vec<&str> = person.attr("in_zones").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    if inside.is_empty() {
        return state != "not_home" && zones.iter().any(|zone| gives_state(zone));
    }
    if condition["match_mode"] == "active_zone" {
        return inside.iter().find(|zone| gives_state(zone)).is_some_and(|zone| chosen(zone));
    }
    inside.iter().any(|zone| chosen(zone))
}

/// What the location conditions of a dashboard need.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Places {
    used: bool,
    targets: Vec<Value>,
}

const TARGETS: [&str; 5] = ["entity_id", "device_id", "area_id", "floor_id", "label_id"];

impl Places {
    pub fn of(config: &Value) -> Self {
        fn walk(value: &Value, out: &mut Places) {
            if value["condition"] == "location" {
                out.used = true;
                if usable(&value["target"], true) && !out.targets.contains(&value["target"]) {
                    out.targets.push(value["target"].clone());
                }
            }
            match value {
                Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
                Value::Object(map) => map.values().for_each(|v| walk(v, out)),
                _ => {}
            }
        }
        let mut out = Self::default();
        walk(config, &mut out);
        out
    }

    /// Whether the list of areas is needed.
    pub fn needs_areas(&self) -> bool {
        let by_area = |target: &Value| ["floor_id", "label_id"].iter().any(|key| !target[*key].is_null());
        self.targets.iter().any(|t| by_area(t) || by_area(&t["exclude"]))
    }

    /// All persons and zones. Only their states tell which belongs to the user.
    pub fn entities(&self, registry: &Value) -> BTreeSet<String> {
        if !self.used {
            return BTreeSet::new();
        }
        let ids = registry["entities"].as_array().into_iter().flatten().filter_map(|e| e["ei"].as_str());
        let mut ids: BTreeSet<String> = ids.filter(|id| id.starts_with("person.") || id.starts_with("zone.")).map(str::to_string).collect();
        ids.insert("zone.home".into());
        ids
    }

    /// The zones of each target.
    pub fn zones(&self, registry: &Value, areas: &Value) -> Zones {
        let resolve = |target: &Value| {
            let excluded = zones_in(&target["exclude"], registry, areas);
            let zones = zones_in(target, registry, areas).into_iter().filter(|zone| !excluded.contains(zone));
            (target.to_string(), zones.collect())
        };
        self.targets.iter().map(resolve).collect()
    }
}

/// Zones by the target that names them.
pub type Zones = HashMap<String, Vec<String>>;

fn usable(target: &Value, outer: bool) -> bool {
    let ids = |value: &Value| value.is_string() || value.as_array().is_some_and(|list| list.iter().all(Value::is_string));
    target.as_object().is_some_and(|target| {
        target.iter().all(|(key, value)| if key == "exclude" { outer && usable(value, false) } else { TARGETS.contains(&key.as_str()) && ids(value) })
    })
}

fn zones_in(target: &Value, registry: &Value, areas: &Value) -> BTreeSet<String> {
    let has_label = |labels: &Value| labels.as_array().into_iter().flatten().filter_map(Value::as_str).any(|label| names(&target["label_id"], label));
    let area = |id: &str| {
        let more = |area: &Value| area["area_id"] == id && (has_label(&area["labels"]) || area["floor_id"].as_str().is_some_and(|floor| names(&target["floor_id"], floor)));
        names(&target["area_id"], id) || areas.as_array().is_some_and(|list| list.iter().any(more))
    };
    let direct = match &target["entity_id"] {
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
        one => one.as_str().into_iter().collect::<Vec<_>>(),
    };
    let found = registry["entities"].as_array().into_iter().flatten().filter(|e| has_label(&e["lb"]) || e["ai"].as_str().is_some_and(area));
    let ids = direct.into_iter().chain(found.filter_map(|e| e["ei"].as_str()));
    ids.filter(|id| id.starts_with("zone.")).map(str::to_string).collect()
}

fn entity_id(condition: &Value) -> &str {
    condition["entity_id"].as_str().or_else(|| condition["entity"].as_str()).unwrap_or("")
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

fn state(context: &Context, condition: &Value) -> bool {
    let entity = context.store.get(entity_id(condition));
    let current = match (entity, condition["attribute"].as_str()) {
        (None, _) => "unknown".to_string(),
        (Some(e), Some(key)) => e.attr(key).map_or_else(|| "unknown".into(), plain),
        (Some(e), None) => e.state.clone(),
    };
    let matches = |wanted: &Value| {
        let one = |v: &Value| {
            let v = plain(v);
            // A condition may name another entity instead of a state.
            v == current || context.store.get(&v).is_some_and(|e| e.state == current)
        };
        match wanted {
            Value::Array(list) => list.iter().any(one),
            v => one(v),
        }
    };
    match (&condition["state"], &condition["state_not"]) {
        (Value::Null, Value::Null) => false,
        (Value::Null, not) => !matches(not),
        (wanted, _) => matches(wanted),
    }
}

fn numeric(context: &Context, condition: &Value) -> bool {
    let Some(entity) = context.store.get(entity_id(condition)) else {
        return false;
    };
    let value = match condition["attribute"].as_str() {
        Some(key) => entity.attr(key).map(plain),
        None => Some(entity.state.clone()),
    };
    let Some(value) = value.and_then(|v| v.trim().parse::<f64>().ok()) else {
        return false;
    };
    let limit = |v: &Value| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => context.store.get(s).map_or(s.as_str(), |e| e.state.as_str()).parse().ok(),
        _ => None,
    };
    limit(&condition["above"]).is_none_or(|above| above < value)
        && limit(&condition["below"]).is_none_or(|below| below > value)
}

/// Supports the width queries that the dashboard editor of Home Assistant writes.
fn screen(query: &str, width: f32) -> bool {
    query.split(',').any(|alternative| {
        alternative.split(" and ").all(|part| {
            let part = part.trim().trim_matches(['(', ')']);
            let Some((key, value)) = part.split_once(':') else {
                return true;
            };
            let Ok(value) = value.trim().trim_end_matches("px").parse::<f32>() else {
                return true;
            };
            match key.trim() {
                "min-width" => width >= value,
                "max-width" => width <= value,
                _ => true,
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_with(width: f32, conditions: Value) -> bool {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "switch.a": {"s": "on", "a": {}}, "sensor.t": {"s": "21.5", "a": {"level": 3}},
        }}));
        all(&Context { store: &store, width, now: 0.0, columns: None }, &conditions)
    }

    #[test]
    fn evaluates_conditions() {
        let check = |c| check_with(800.0, c);
        assert!(check(json!([{"entity": "switch.a", "state": "on"}])));
        assert!(!check(json!([{"condition": "state", "entity": "switch.a", "state_not": ["on", "x"]}])));
        assert!(check(json!([{"condition": "numeric_state", "entity": "sensor.t", "above": 20, "below": "22"}])));
        assert!(!check(json!([{"condition": "numeric_state", "entity": "sensor.t", "attribute": "level", "above": 3}])));
        assert!(!check(json!([{"condition": "not", "conditions": [{"condition": "state", "entity": "switch.a", "state": "on"}]}])));
        assert!(!check(json!([{"entity": "switch.missing", "state": "on"}])));
    }

    #[test]
    fn evaluates_screen_width() {
        let query = json!([{"condition": "screen", "media_query": "(min-width: 768px) and (max-width: 1023px)"}]);
        assert!(check_with(800.0, query.clone()));
        assert!(!check_with(1200.0, query));
    }

    #[test]
    fn combines_what_is_known() {
        let check = |c: Value| check_with(800.0, json!([c]));
        let (on, off) = (json!({"entity": "switch.a", "state": "on"}), json!({"entity": "switch.a", "state": "off"}));
        let sun = json!({"condition": "sun", "after": "sunset"});
        assert!(check(json!({"condition": "not", "conditions": [on, off]})));
        assert!(!check(json!({"condition": "not", "conditions": on})));
        assert!(!check(json!({"condition": "not", "conditions": []})));
        assert!(!check(json!({"condition": "or", "conditions": []})));
        assert!(check(json!({"condition": "not"})) && check(json!({"condition": "or"})));
        assert!(!check(json!({"condition": "and", "conditions": [on, off]})));
        assert!(check(json!({"condition": "and", "conditions": [on, {"entity": "switch.a", "state": "off", "enabled": false}]})));
        // Everything that depends on an unknown condition is hidden.
        assert!(!check(sun.clone()) && !check(json!({"condition": "not", "conditions": [sun]})));
        assert!(!check(json!({"condition": "or", "conditions": [off, sun]})) && check(json!({"condition": "or", "conditions": [on, sun]})));
        assert!(check(json!({"condition": "not", "conditions": [off, sun]})));
    }

    #[test]
    fn uses_the_answers_of_home_assistant() {
        let sun = json!({"condition": "sun", "after": "sunset"});
        let not = json!({"visibility": [{"condition": "not", "conditions": [sun]}]});
        let feed = feeds(&not).remove(0);
        let mut store = Store::new("en");
        let mut check = |event: Value| {
            store.apply_feed(feed.clone(), &event, 0.0);
            let check = |c: &Value| all(&Context { store: &store, width: 800.0, now: 0.0, columns: None }, c);
            (check(&sun), check(&not["visibility"]))
        };
        assert_eq!(check(json!({"result": true})), (true, false));
        assert_eq!(check(json!({"result": false})), (false, true));
        // After an error the last answer no longer counts.
        assert_eq!(check(json!({"error": "gone"})), (false, false));
        assert_eq!(check(json!({"result": true, "template_errors": ["x"]})), (true, false));
        assert_eq!(check(Value::Null), (false, false));
    }

    #[test]
    fn asks_only_for_what_it_cannot_tell() {
        let count = |condition: Value| feeds(&json!({"conditions": [condition]})).len();
        for own in [
            json!({"entity": "sensor.a", "state": "on"}),
            json!({"condition": "state", "entity": "sensor.a", "attribute": "x", "state": "sensor.b"}),
            json!({"condition": "state", "entity_id": "sensor.a", "state": ["on", "off"]}),
            json!({"condition": "numeric_state", "entity_id": "sensor.a", "above": 3}),
            json!({"condition": "numeric_state", "entity": "sensor.a", "above": "sensor.b"}),
            json!({"condition": "view_columns", "min": 2}),
            json!({"condition": "sun", "after": "sunset", "enabled": false}),
        ] {
            assert_eq!(count(own.clone()), 0, "{own}");
        }
        for remote in [
            json!({"condition": "template", "value_template": "{{ true }}"}),
            json!({"condition": "zone", "entity_id": "person.a", "zone": "zone.home"}),
            json!({"condition": "light.is_on", "target": {"entity_id": "light.a"}}),
            json!({"condition": "state", "entity_id": "sensor.a", "state": "on", "for": "00:05:00"}),
            json!({"condition": "state", "entity_id": ["sensor.a", "sensor.b"], "state": "on"}),
            json!({"condition": "state", "entity_id": "sensor.a", "state": ["sensor.b"]}),
            json!({"condition": "numeric_state", "entity_id": "sensor.a", "below": "sensor.b"}),
        ] {
            assert_eq!(count(remote.clone()), 1, "{remote}");
        }
    }

    #[test]
    fn counts_the_columns() {
        let store = Store::new("en");
        let check = |columns, c: Value| {
            let mut c = c;
            c["condition"] = "view_columns".into();
            all(&Context { store: &store, width: 800.0, now: 0.0, columns }, &c)
        };
        assert_eq!([1, 2, 3, 4].map(|n| check(Some(n), json!({"min": 2, "max": 3}))), [false, true, true, false]);
        assert!(check(Some(4), json!({"min": 2})) && check(None, json!({"min": 2})));
    }

    #[test]
    fn evaluates_times() {
        // The first of January 2026 is a Thursday.
        let at = |time: &str, condition: Value| in_time(&condition, format!("2026-01-01T{time}").parse().unwrap());
        let day = json!({"after": "08:00", "before": "17:30:10"});
        assert_eq!(["07:59:59", "08:00:00", "17:30:10", "17:30:11"].map(|t| at(t, day.clone())), [false, true, true, false]);
        let night = json!({"after": "22:00", "before": "06:00"});
        assert_eq!(["21:59:59", "22:00:00", "03:00:00", "06:00:00", "06:00:01"].map(|t| at(t, night.clone())), [false, true, true, true, false]);
        assert!(at("12:00:00", json!({"after": "12:00"})) && !at("11:00:00", json!({"after": "12:00"})));
        assert!(at("12:00:00", json!({"before": "12:00", "after": ""})) && !at("13:00:00", json!({"before": "12:00"})));
        assert!(at("12:00:00", json!({"weekdays": ["mon", "thu"]})) && !at("12:00:00", json!({"weekdays": ["fri"]})));
        assert!(at("12:00:00", json!({"weekdays": []})) && !at("12:00:00", json!({"weekdays": ["thu"], "after": "13:00"})));
        assert!(!at("23:00:00", json!({"after": 1320})));
    }

    #[test]
    fn evaluates_the_user() {
        let mut store = Store::new("en");
        let check = |store: &Store, users: Value| all(&Context { store, width: 800.0, now: 0.0, columns: None }, &json!([{"condition": "user", "users": users}]));
        assert!(!check(&store, json!(["u1"])));
        store.user = Some("u1".into());
        assert!(check(&store, json!(["u2", "u1"])) && !check(&store, json!(["u2"])) && !check(&store, Value::Null));
        let tab = |visible: Value| has_tab(&json!({"visible": visible}), store.user.as_deref());
        assert!(tab(json!([{"user": "u1"}])) && !tab(json!([{"user": "u2"}])) && !tab(json!([])) && !tab(json!(false)) && tab(json!(true)));
        assert!(has_tab(&json!({}), None) && !has_tab(&json!({"visible": [{"user": "u1"}]}), None));
    }

    #[test]
    fn evaluates_the_location() {
        let registry = json!({"entities": [
            {"ei": "person.me"}, {"ei": "person.other"}, {"ei": "light.a", "ai": "city"},
            {"ei": "zone.work", "ai": "city"}, {"ei": "zone.gym", "lb": ["sport"]}, {"ei": "zone.town"},
        ]});
        let areas = json!([{"area_id": "city", "floor_id": "far", "labels": ["job"]}]);
        let check = |state: &str, zones: Value, condition: Value| {
            let mut store = Store::new("en");
            store.user = Some("u1".into());
            store.apply_states(&json!({"a": {
                "person.me": {"s": state, "a": {"user_id": "u1", "in_zones": zones}}, "person.other": {"s": "Gym", "a": {"user_id": "u2"}},
                "zone.home": {"s": "0", "a": {"friendly_name": "House"}}, "zone.work": {"s": "0", "a": {"friendly_name": "Work"}},
                "zone.gym": {"s": "0", "a": {"friendly_name": "Gym"}}, "zone.town": {"s": "0", "a": {"friendly_name": "Town", "passive": true}},
            }}));
            let mut condition = condition;
            condition["condition"] = "location".into();
            store.zones = Places::of(&condition).zones(&registry, &areas);
            all(&Context { store: &store, width: 800.0, now: 0.0, columns: None }, &condition)
        };
        let target = |target: Value| json!({"target": target});
        assert!(check("Work", json!([]), json!({"locations": ["home", "Work"]})) && !check("Gym", json!([]), json!({"locations": ["home"]})));
        assert!(check("not_home", json!([]), json!({"away": true})) && !check("home", json!([]), json!({"away": true})));
        // Also in a zone that does not become the state, if the tracker tells.
        let both = json!(["zone.town", "zone.work"]);
        let town = json!({"entity_id": "zone.town"});
        assert!(check("Work", both.clone(), target(town.clone())) && !check("Work", json!([]), target(town.clone())));
        assert!(!check("Work", both.clone(), json!({"target": town, "match_mode": "active_zone"})));
        assert!(check("Work", both.clone(), json!({"target": {"entity_id": ["zone.work"]}, "match_mode": "active_zone"})));
        assert!(check("home", json!([]), target(json!({"entity_id": "zone.home"}))) && !check("not_home", json!([]), target(json!({"entity_id": "zone.home"}))));
        for by in [json!({"area_id": "city"}), json!({"floor_id": ["far"]}), json!({"label_id": "job"})] {
            assert!(check("Work", both.clone(), target(by.clone())) && !check("Gym", json!(["zone.gym"]), target(by)));
        }
        assert!(check("Gym", json!(["zone.gym"]), target(json!({"label_id": ["sport"]}))));
        assert!(!check("Work", json!(["zone.work"]), target(json!({"area_id": "city", "exclude": {"entity_id": "zone.work"}}))));
        assert!(!check("Work", both, target(json!({"entity_id": "zone.work", "wrong": 1}))));

        let wanted = Places::of(&json!({"cards": [{"visibility": [{"condition": "not", "conditions": [{"condition": "location", "target": {"floor_id": "far"}}]}]}]}));
        assert!(wanted.needs_areas());
        let ids = ["person.me", "person.other", "zone.gym", "zone.home", "zone.town", "zone.work"].map(String::from);
        assert_eq!(wanted.entities(&registry), ids.into());
        assert!(Places::of(&json!({"cards": []})).entities(&registry).is_empty());
    }
}
