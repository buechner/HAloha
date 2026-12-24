//! The entity filter card: another card with those entities that meet conditions.

use crate::card::Card;
use crate::cards::{Builder, as_config};
use crate::condition;
use crate::grid::Rect;
use crate::store::{Entity, Feed};
use serde_json::{Value, json};
use std::cmp::Ordering;

pub(crate) struct EntityFilter;

/// Why Home Assistant would not accept a card.
fn problem(card: &Value) -> Option<&'static str> {
    let entries = || card["entities"].as_array().into_iter().flatten();
    let both = |c: &Value| !c["conditions"].is_null() && !c["state_filter"].is_null();
    let no_list = |c: &Value| ["conditions", "state_filter"].iter().any(|k| !c[*k].is_null() && !c[*k].is_array());
    let all = || std::iter::once(card).chain(entries());
    if entries().next().is_none() {
        Some("Entities must be specified")
    } else if all().all(|c| c["conditions"].is_null() && c["state_filter"].is_null()) {
        Some("At least one conditions or state_filter is required")
    } else if all().any(no_list) {
        Some("Conditions or state_filter must be an array")
    } else if all().any(both) {
        Some("Conditions and state_filter may not be simultaneously defined")
    } else {
        None
    }
}

/// The card inside, with the given entities.
fn inner(card: &Value, entities: Vec<Value>) -> Value {
    let mut inner = json!({"type": "entities"});
    if let (Some(out), Some(card)) = (inner.as_object_mut(), card["card"].as_object()) {
        out.extend(card.clone());
    }
    inner["entities"] = entities.into();
    inner
}

/// Conditions without an entity are about the one that is checked.
fn about(condition: &Value, id: &str) -> Value {
    let mut condition = condition.clone();
    // Its text is the key of an answer, so nothing may be added to other conditions.
    match condition.get_mut("conditions").unwrap_or(&mut Value::Null) {
        Value::Array(list) => list.iter_mut().for_each(|c| *c = about(c, id)),
        nested @ Value::Object(_) => *nested = json!([about(nested, id)]),
        _ => {
            let missing = condition["entity"].as_str().is_none_or(str::is_empty) && condition["entity_id"].is_null();
            if missing && matches!(condition["condition"].as_str(), None | Some("state" | "numeric_state")) {
                condition["entity"] = id.into();
            }
        }
    }
    condition
}

/// The number that a value is, also as a text.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        other => other.as_f64(),
    }
}

/// A filter of the older kind: a state, or a comparison.
fn passes(entity: &Entity, filter: &Value) -> bool {
    let compared = filter.is_object();
    let state = match filter["attribute"].as_str() {
        Some(key) if compared => entity.attr(key).cloned(),
        _ => Some(entity.state.as_str().into()),
    };
    let value = if compared { &filter["value"] } else { filter };
    let equal = || match (state.as_ref().and_then(number), number(value)) {
        (Some(a), Some(b)) => a == b,
        _ => state.as_ref() == Some(value),
    };
    let order = || match (state.as_ref()?, value) {
        (Value::String(a), Value::String(b)) => Some(a.as_str().cmp(b.as_str())),
        (a, b) => number(a)?.partial_cmp(&number(b)?),
    };
    let contained = || match value {
        Value::Array(list) => Some(list.iter().any(|v| match (v, &state) {
            (Value::String(v), Some(Value::String(state))) => v == state,
            (v, Some(Value::String(state))) => v.to_string() == *state,
            _ => false,
        })),
        Value::String(text) => Some(state.as_ref().is_some_and(|s| text.contains(&plain(s)))),
        _ => None,
    };
    match if compared { filter["operator"].as_str().unwrap_or("") } else { "==" } {
        "==" => equal(),
        "!=" => !equal(),
        "<" => order() == Some(Ordering::Less),
        "<=" => order().is_some_and(Ordering::is_le),
        ">" => order() == Some(Ordering::Greater),
        ">=" => order().is_some_and(Ordering::is_ge),
        "in" => contained() == Some(true),
        "not in" => contained() == Some(false),
        "regex" => value
            .as_str()
            .and_then(|pattern| regex_lite::Regex::new(pattern).ok())
            .is_some_and(|r| r.is_match(&state.as_ref().map_or_else(|| "undefined".into(), plain))),
        _ => false,
    }
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

fn matches(ui: &Builder, card: &Value, entry: &Value) -> bool {
    let Some(entity) = ui.entity(&entry["entity"]) else { return false };
    let own = |key: &str| Some(&entry[key]).filter(|v| !v.is_null()).or(Some(&card[key])).and_then(Value::as_array);
    if let Some(conditions) = own("conditions").filter(|_| entry["state_filter"].is_null()) {
        return conditions.iter().all(|c| condition::all(&ui.context, &about(c, &entity.id)));
    }
    own("state_filter").is_none_or(|filters| filters.iter().any(|f| passes(entity, f)))
}

/// The card to show now.
fn filtered(ui: &Builder, card: &Value) -> Value {
    let entries = card["entities"].as_array().into_iter().flatten().map(as_config);
    inner(card, entries.filter(|entry| matches(ui, card, entry)).collect())
}

/// The badges that a filter shows now, or why Home Assistant would not accept it.
pub(crate) fn badges(ui: &Builder, card: &Value) -> Result<Vec<Value>, &'static str> {
    let entries: Vec<Value> = card["entities"].as_array().into_iter().flatten().map(as_config).collect();
    if entries.is_empty() {
        return Err("Entities must be specified");
    }
    let lists = card["conditions"].is_array() || card["state_filter"].is_array();
    if !lists && !entries.iter().all(|e| e["state_filter"].is_array()) {
        return Err("Incorrect filter config");
    }
    Ok(entries.into_iter().filter(|entry| matches(ui, card, entry)).collect())
}

/// Whether nothing is shown because no entity is left.
pub(crate) fn hidden(ui: &Builder, card: &Value) -> bool {
    card["show_empty"] == false && problem(card).is_none() && filtered(ui, card)["entities"] == json!([])
}

impl Card for EntityFilter {
    fn masonry_size(&self, ui: &Builder, card: &Value) -> f32 {
        if problem(card).is_some() { 1.0 } else { ui.card_size(&filtered(ui, card)) }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        if problem(card).is_some() {
            return crate::cards::ROW;
        }
        ui.measure(&filtered(ui, card), width)
    }

    /// Those for all entities, because others can be shown later.
    fn feeds(&self, card: &Value) -> Vec<Feed> {
        let entries = card["entities"].as_array().into_iter().flatten().map(as_config);
        crate::client::feeds_of(&inner(card, entries.collect()))
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        match problem(card) {
            Some(problem) => ui.notice(area, problem),
            None => ui.place(&filtered(ui, card), area),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "light.a": {"s": "on", "a": {"friendly_name": "A", "level": 5}},
            "light.b": {"s": "off", "a": {"friendly_name": "B", "modes": ["x"]}},
            "sensor.c": {"s": "21.0", "a": {"friendly_name": "C"}},
        }}));
        store
    }

    fn view(store: &Store, card: &Value) -> View {
        Builder::new(store, 400.0, true, 0.0).view(&json!({"cards": [card]}))
    }

    /// Names of the entities that are left.
    fn left(more: Value) -> String {
        let mut card = json!({"type": "entity-filter", "entities": ["light.a", "light.b", {"entity": "sensor.c"}, "light.gone"]});
        card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let store = store();
        view(&store, &card).items.iter().filter(|i| i.kind == crate::Kind::Row).map(|i| i.primary.to_string()).collect()
    }

    #[test]
    fn filters_by_conditions() {
        assert_eq!(left(json!({"conditions": [{"condition": "state", "state": "on"}]})), "A");
        assert_eq!(left(json!({"conditions": [{"condition": "state", "state_not": "on"}]})), "BC");
        assert_eq!(left(json!({"conditions": [{"condition": "numeric_state", "above": 20}]})), "C");
        let or = json!([{"condition": "or", "conditions": [{"condition": "state", "state": "off"}, {"condition": "numeric_state", "above": 20}]}]);
        assert_eq!(left(json!({"conditions": or})), "BC");
        // A condition can be about another entity, and an entry can have its own.
        assert_eq!(left(json!({"conditions": [{"condition": "state", "entity": "light.a", "state": "on"}]})), "ABC");
        let own = json!(["light.a", {"entity": "light.b", "conditions": [{"condition": "state", "state": "off"}]}]);
        assert_eq!(left(json!({"entities": own, "conditions": [{"condition": "state", "state": "x"}]})), "B");
        assert_eq!(left(json!({"entities": own})), "AB");
    }

    #[test]
    fn filters_by_state() {
        let by = |filter: Value| left(json!({"state_filter": [filter]}));
        let with = |operator: &str, value: Value| by(json!({"operator": operator, "value": value}));
        assert_eq!((by("on".into()), by(21.into()), by("21".into())), ("A".into(), "C".into(), "C".into()));
        assert_eq!((with("==", "21.00".into()), with("!=", "on".into())), ("C".into(), "BC".into()));
        assert_eq!((with(">", 20.into()), with("<=", "21".into()), with("<", 21.into())), ("C".into(), "".into(), "".into()));
        assert_eq!((with("in", json!(["on", "off"])), with("not in", json!(["on", "off"]))), ("AB".into(), "C".into()));
        assert_eq!((with("in", "only on".into()), with("in", 5.into()), with("not in", 5.into())), ("A".into(), "".into(), "".into()));
        assert_eq!((with("regex", "^o".into()), with("regex", "(".into())), ("AB".into(), "".into()));
        let attribute = |operator: &str, key: &str, value: Value| by(json!({"operator": operator, "attribute": key, "value": value}));
        assert_eq!((attribute(">=", "level", 5.into()), attribute("regex", "modes", "x".into())), ("A".into(), "B".into()));
        assert_eq!(left(json!({"state_filter": ["on", "off"]})), "AB");
    }

    #[test]
    fn shows_any_card_or_nothing() {
        let store = store();
        let mut card = json!({"type": "entity-filter", "entities": ["light.a"], "state_filter": ["on"], "card": {"type": "glance", "title": "On"}});
        assert_eq!(view(&store, &card).items.iter().filter(|i| i.kind == crate::Kind::Glance).count(), 1);
        card["state_filter"] = json!(["off"]);
        assert!(!view(&store, &card).items.is_empty(), "an empty card with its title");
        card["show_empty"] = false.into();
        assert!(view(&store, &card).items.is_empty());
        card["card"] = json!({"type": "history-graph", "hours_to_show": 5});
        assert_eq!(EntityFilter.feeds(&card), [Feed::History { entities: vec!["light.a".into()], hours: "5".into() }]);
        for (wrong, text) in [
            (json!({"entities": [], "conditions": []}), "Entities must be specified"),
            (json!({"entities": ["light.a"]}), "At least one conditions or state_filter is required"),
            (json!({"entities": ["light.a"], "conditions": {}}), "Conditions or state_filter must be an array"),
            (json!({"entities": ["light.a"], "conditions": [], "state_filter": []}), "Conditions and state_filter may not be simultaneously defined"),
        ] {
            let mut card = json!({"type": "entity-filter"});
            card.as_object_mut().unwrap().extend(wrong.as_object().unwrap().clone());
            assert_eq!(view(&store, &card).items[0].primary, text);
        }
    }
}
