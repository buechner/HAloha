//! Templates of `button-card`, which a dashboard keeps in
//! `button_card_templates`.
//!
//! They are merged into the cards once, when the dashboard arrives, so that
//! everything else only sees complete cards. The rules are those of version 7
//! of the original (MIT), see NOTICE.md.

use serde_json::{Map, Value};

/// Templates that one card can use. It also ends those that use themselves.
const LIMIT: usize = 200;

/// Completes all cards of a dashboard and removes its templates.
///
/// A card whose template is missing keeps the name of it in `template`.
pub(crate) fn expand(dashboard: &mut Value) {
    let templates = dashboard.as_object_mut().and_then(|d| d.remove("button_card_templates")).unwrap_or_default();
    walk(dashboard, &templates);
}

fn walk(value: &mut Value, templates: &Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|v| walk(v, templates)),
        Value::Object(map) if map.get("type").is_some_and(|t| t == "custom:button-card") => {
            if !truthy(map.get("template")) {
                map.remove("template");
                return;
            }
            match complete(map, templates, &mut LIMIT.clone()) {
                Ok(card) => *map = card,
                Err(missing) => {
                    map.insert("template".into(), missing.into());
                }
            }
        }
        Value::Object(map) => map.values_mut().for_each(|v| walk(v, templates)),
        _ => {}
    }
}

fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)) && v != "")
}

/// A card or template with everything from the templates that it names.
fn complete(config: &Map<String, Value>, templates: &Value, left: &mut usize) -> Result<Map<String, Value>, String> {
    let names = match config.get("template") {
        Some(Value::Array(names)) => names.as_slice(),
        name if truthy(name) => name.map(std::slice::from_ref).unwrap_or_default(),
        _ => return Ok(config.clone()),
    };
    let mut out = Map::new();
    let mut states = vec![];
    for name in names {
        let name = name.as_str().map_or_else(|| name.to_string(), str::to_string);
        let template = templates[&name].as_object().filter(|_| *left > 0).ok_or(name)?;
        *left -= 1;
        let template = complete(template, templates, left)?;
        states = merge_states(states, template.get("state"));
        merge_config(&mut out, &template);
    }
    states = merge_states(states, config.get("state"));
    merge_config(&mut out, config);
    out.insert("state".into(), states.into());
    out.remove("template");
    Ok(out)
}

fn merge(into: &mut Map<String, Value>, from: &Map<String, Value>) {
    for (key, new) in from {
        match (into.get_mut(key), new) {
            (Some(Value::Array(old)), Value::Array(new)) => {
                for entry in new {
                    // A list inside of the list is joined, too.
                    match entry {
                        Value::Array(inner) => old.extend(inner.iter().cloned()),
                        other => old.push(other.clone()),
                    }
                }
            }
            (Some(Value::Object(old)), Value::Object(new)) => merge(old, new),
            // A list and an object: JavaScript numbers the entries of the list.
            (Some(old @ (Value::Array(_) | Value::Object(_))), Value::Array(_) | Value::Object(_)) => {
                let mut both = numbered(old);
                merge(&mut both, &numbered(new));
                *old = both.into();
            }
            _ => {
                into.insert(key.clone(), new.clone());
            }
        }
    }
}

fn numbered(value: &Value) -> Map<String, Value> {
    match value {
        Value::Array(items) => items.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
        other => other.as_object().cloned().unwrap_or_default(),
    }
}

fn merge_config(into: &mut Map<String, Value>, from: &Map<String, Value>) {
    merge(into, from);
    if let Some(name) = from.get("name") {
        into.insert("name".into(), name.clone());
    }
}

/// Entries of `state` with the same `id` become one.
fn merge_states(mut into: Vec<Value>, from: Option<&Value>) -> Vec<Value> {
    let from = from.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let known = into.len();
    for state in from {
        let id = Some(&state["id"]).filter(|id| truthy(Some(id)) && **id != 0);
        let mut found = false;
        for old in into[..known].iter_mut().filter(|old| id.is_some_and(|id| old["id"] == *id)) {
            found = true;
            if let (Some(old), Some(new)) = (old.as_object_mut(), state.as_object()) {
                merge_config(old, new);
            }
        }
        if !found {
            into.push(state.clone());
        }
    }
    into
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn expanded(templates: Value, card: Value) -> Value {
        let mut card = card;
        card["type"] = "custom:button-card".into();
        let mut dashboard = json!({"button_card_templates": templates, "views": [{"cards": [{"type": "grid", "cards": [card]}]}]});
        expand(&mut dashboard);
        assert!(dashboard["button_card_templates"].is_null());
        let mut card = dashboard["views"][0]["cards"][0]["cards"][0].take();
        card.as_object_mut().unwrap().remove("type");
        card
    }

    #[test]
    fn templates_are_merged_into_cards() {
        let templates = json!({
            "base": {
                "size": "20%", "show_state": true, "variables": {"a": 1, "b": 2},
                "styles": {"card": [{"color": "red"}], "name": [{"color": "blue"}]},
                "state": [{"id": "on", "value": "on", "color": "red", "styles": {"card": [{"x": 1}]}}, {"value": "off"}],
            },
            "big": {"template": "base", "size": "80%", "variables": {"b": 3}, "state": [{"id": "on", "color": "green"}]},
            "named": {"name": "N", "styles": {"card": [{"color": "white"}]}},
        });
        assert_eq!(
            expanded(templates.clone(), json!({
                "template": ["big", "named"], "entity": "light.a", "variables": {"c": 4}, "styles": {"card": [{"color": "black"}]},
                "state": [{"id": "on", "styles": {"card": [{"x": 2}]}}, {"id": "new", "value": 5}],
            })),
            json!({
                "entity": "light.a", "size": "80%", "show_state": true, "name": "N", "variables": {"a": 1, "b": 3, "c": 4},
                "styles": {"card": [{"color": "red"}, {"color": "white"}, {"color": "black"}], "name": [{"color": "blue"}]},
                "state": [
                    {"id": "on", "value": "on", "color": "green", "styles": {"card": [{"x": 1}, {"x": 2}]}},
                    {"value": "off"},
                    {"id": "new", "value": 5},
                ],
            })
        );
        let mixed = json!({"template": "base", "styles": {"card": {"color": "black"}}});
        assert_eq!(expanded(templates.clone(), mixed)["styles"]["card"], json!({"0": {"color": "red"}, "color": "black"}));
        assert_eq!(expanded(templates, json!({"name": "A"})), json!({"name": "A"}));
    }

    #[test]
    fn missing_and_endless_templates_are_named() {
        let templates = json!({"a": {"template": "gone"}, "b": {"template": ["b", "b"]}, "c": 5});
        for (template, missing) in [("x", "x"), ("a", "gone"), ("b", "b"), ("c", "c")] {
            assert_eq!(expanded(templates.clone(), json!({"template": template}))["template"], missing);
        }
        expand(&mut json!(null));
        expand(&mut json!([1]));
    }
}
