//! Visibility conditions of cards, sections and conditional cards.

use crate::store::Store;
use serde_json::Value;

pub struct Context<'a> {
    pub store: &'a Store,
    /// Width of the window, for `screen` conditions.
    pub width: f32,
}

pub fn all(context: &Context, conditions: &Value) -> bool {
    match conditions {
        Value::Array(list) => list.iter().all(|c| check(context, c)),
        Value::Object(_) => check(context, conditions),
        _ => true,
    }
}

fn check(context: &Context, condition: &Value) -> bool {
    let nested = || condition["conditions"].as_array().into_iter().flatten();
    match condition["condition"].as_str().unwrap_or("state") {
        "state" => state(context, condition),
        "numeric_state" => numeric(context, condition),
        "and" => nested().all(|c| check(context, c)),
        "or" => condition["conditions"].is_null() || nested().any(|c| check(context, c)),
        "not" => !nested().any(|c| check(context, c)),
        "screen" => screen(condition["media_query"].as_str().unwrap_or(""), context.width),
        // Conditions about the user, the time or a location are not evaluated.
        // Showing the card is safer than silently hiding it.
        _ => true,
    }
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
    use serde_json::json;

    fn check_with(width: f32, conditions: Value) -> bool {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "switch.a": {"s": "on", "a": {}}, "sensor.t": {"s": "21.5", "a": {"level": 3}},
        }}));
        all(&Context { store: &store, width }, &conditions)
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
}
