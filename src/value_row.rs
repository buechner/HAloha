//! Numbers, selections and texts in the entities card, with fields to change them.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::canvas::text_width;
use crate::cards::{Actions, Builder};
use crate::client::Command;
use crate::features::{Choice, Press, Spot, call, texts};
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::store::{Entity, Store};
use serde_json::{Value, json};

const FIELD: f32 = 56.0;
const ICON: f32 = 40.0;
/// More steps than this are typed, if the entity leaves the choice.
const MOST_STEPS: f64 = 256.0;

/// Whether a number is changed with a slider.
pub(crate) fn has_slider(entity: &Entity) -> bool {
    match (entity.domain(), entity.attr_str("mode")) {
        ("number" | "input_number", Some("slider")) => true,
        ("number", Some("auto")) => {
            let (least, most, step) = limits(entity);
            (most - least) / step <= MOST_STEPS
        }
        _ => false,
    }
}

/// The lowest and the highest number, and the step.
pub(crate) fn limits(entity: &Entity) -> (f64, f64, f64) {
    (
        entity.attr_f64("min").unwrap_or(0.0),
        entity.attr_f64("max").unwrap_or(100.0),
        entity.attr_f64("step").filter(|s| *s > 0.0).unwrap_or(1.0),
    )
}

/// The field at the right end of a row.
#[derive(Debug, PartialEq)]
pub(crate) struct ValueRow {
    kind: Kind,
    pub w: f32,
    pub height: f32,
    /// Whether the name is inside of the field.
    pub names: bool,
}

impl ValueRow {
    /// The field in the window with the details, which already has the name as its title.
    pub fn in_window(entity: &Entity, w: f32) -> Option<Self> {
        let row = Self::new(entity, w)?;
        Some(match entity.domain() {
            "select" | "input_select" => Self { kind: Kind::Option, w: w - 44.6, height: 48.0, ..row },
            "text" => Self { w: w - 37.0, ..row },
            "input_text" => Self { w: 178.0f32.min(w / 2.0), names: false, ..row },
            _ => row,
        })
    }

    /// `None` if the entity has no such field.
    pub fn new(entity: &Entity, w: f32) -> Option<Self> {
        let (kind, w, height) = match entity.domain() {
            "number" | "input_number" if !has_slider(entity) => (Kind::Input, number_width(entity).min(w - ICON), FIELD + 8.0),
            "select" | "input_select" => (Kind::Choice, w - ICON, FIELD),
            "text" | "input_text" => (Kind::Input, w - ICON, FIELD + 8.0),
            _ => return None,
        };
        Some(Self { kind, w, height, names: names_itself(entity) })
    }
}

/// Whether the name is inside of the field.
fn names_itself(entity: &Entity) -> bool {
    matches!(entity.domain(), "select" | "input_select" | "text" | "input_text")
}

fn unit(entity: &Entity) -> &str {
    entity.attr_str("unit_of_measurement").unwrap_or("")
}

/// Browsers make the field as wide as its longest number.
fn number_width(entity: &Entity) -> f32 {
    let digits = |key: &str| entity.attr_f64(key).map(|n| n.trunc().to_string().len());
    let input = match (digits("min"), digits("max")) {
        (Some(least), Some(most)) => {
            let step = limits(entity).2.to_string();
            let decimals = step.split_once('.').map_or(0, |(_, d)| d.len() + 1);
            21.0 + 7.0 * (least.max(most) + decimals) as f32
        }
        _ => 146.0,
    };
    32.0 + input + if unit(entity).is_empty() { 0.0 } else { text_width(unit(entity), 14.0, false) }
}

/// What has been typed, as a command. `None` if nothing has changed.
pub(crate) fn set_text(entity: &Entity, text: &str) -> Option<Command> {
    if entity.domain().ends_with("number") {
        let number: f64 = text.trim().replace(',', ".").parse().ok().filter(|n: &f64| n.is_finite())?;
        return (entity.state.parse() != Ok(number)).then(|| call(&entity.id, "set_value", json!({"value": number})));
    }
    // These have a meaning of their own.
    let allowed = !matches!(text, "unknown" | "unavailable");
    (allowed && text != entity.state).then(|| call(&entity.id, "set_value", json!({"value": text})))
}

impl Builder<'_> {
    pub(crate) fn value_field(&mut self, entity: &Entity, name: &str, row: &ValueRow, area: Rect) {
        let store = self.context.store;
        let gone = entity.state == "unavailable";
        let place = Rect { x: area.x + area.w - row.w, y: area.y, w: row.w, h: FIELD };
        if row.kind == Kind::Option {
            let spot = Spot { entity, config: &Value::Null, area: Rect { h: row.height, ..place }, color: 0, unavailable: gone, turn: 1.0 };
            return self.dropdown(&spot, choices(store, entity), "", None);
        }
        if row.kind == Kind::Choice {
            let choices = choices(store, entity);
            let value = choices.iter().find(|c| c.selected).map_or(entity.state.clone(), |c| c.label.clone());
            let press = if gone || choices.is_empty() { Press::Nothing } else { Press::Menu(choices) };
            self.push(Kind::Choice, place, |item| {
                item.primary = name.into();
                item.value = value.into();
                item.disabled = gone;
            }, Actions { press: Some(press), ..silent() });
            return;
        }
        let number = !names_itself(entity);
        let password = entity.attr_str("mode") == Some("password");
        let value = match entity.state.parse::<f64>() {
            Ok(value) if number => value.to_string().replace('.', store.locale.decimal),
            Err(_) if number => String::new(),
            _ => entity.state.clone(),
        };
        self.push(Kind::Input, place, |item| {
            item.key = entity.id.as_str().into();
            item.primary = if row.names { name } else { "" }.into();
            item.value = value.into();
            item.secondary = if number { unit(entity) } else { format::text(store, "empty_value") }.into();
            item.toggle = if number { 2 } else { i32::from(password) };
            // The most letters.
            item.tail = entity.attr_f64("max").filter(|_| !number).unwrap_or(0.0) as f32;
            item.disabled = gone;
        }, silent());
    }
}

fn choices(store: &Store, entity: &Entity) -> Vec<Choice> {
    let label = |option: &str| {
        // The options of a helper are the words of the user.
        if entity.domain() == "input_select" {
            return option.to_string();
        }
        format::state(store, &Entity { state: option.to_string(), ..entity.clone() })
    };
    texts(entity, "options")
        .into_iter()
        .map(|option| Choice {
            label: label(option),
            icon: String::new(),
            selected: entity.state == option,
            command: call(&entity.id, "select_option", json!({"option": option})),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::dials::Field;

    fn store(id: &str, state: &str, attributes: Value) -> Store {
        let mut store = Store::new("de");
        store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
        store
    }

    fn view(id: &str, state: &str, attributes: Value) -> View {
        let config = json!({"cards": [{"type": "entities", "entities": [{"entity": id, "name": "Name"}]}]});
        Builder::new(&store(id, state, attributes), 384.0, true, 0.0).view(&config)
    }

    fn typed(id: &str, state: &str, text: &str) -> Option<Value> {
        let store = store(id, state, json!({}));
        set_text(store.get(id).unwrap(), text).map(|command| match command {
            Command::CallService { service, mut data, .. } => {
                assert_eq!((service.as_str(), &data["entity_id"]), ("set_value", &json!(id)));
                data["value"].take()
            }
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn sends_what_is_typed() {
        assert_eq!(typed("number.a", "1.0", "2,5"), Some(json!(2.5)));
        assert_eq!(typed("input_number.a", "unknown", "-3"), Some(json!(-3.0)));
        assert_eq!(typed("number.a", "1.0", "1"), None, "nothing has changed");
        for wrong in ["", "-", "abc", "inf", "1,2,3"] {
            assert_eq!(typed("number.a", "1.0", wrong), None, "{wrong}");
        }
        assert_eq!(typed("text.a", "x", "1,5"), Some(json!("1,5")));
        assert_eq!(typed("input_text.a", "x", ""), Some(json!("")));
        assert_eq!(typed("input_text.a", "x", "x"), None);
        assert_eq!(typed("input_text.a", "x", "unknown"), None);
    }

    #[test]
    fn numbers_have_a_slider_or_a_field() {
        let slider = |domain: &str, mode: &str, most: f64| {
            let id = format!("{domain}.a");
            has_slider(store(&id, "1", json!({"mode": mode, "min": 0, "max": most, "step": 1})).get(&id).unwrap())
        };
        assert!(slider("number", "slider", 1000.0) && slider("input_number", "slider", 1000.0));
        assert!(slider("number", "auto", 256.0) && !slider("number", "auto", 257.0));
        assert!(!slider("number", "box", 10.0) && !slider("input_number", "box", 10.0));
    }

    #[test]
    fn fields_are_as_wide_as_in_a_browser() {
        let width = |least: f64, most: f64, step: f64| {
            let store = store("number.a", "1", json!({"mode": "box", "min": least, "max": most, "step": step}));
            ValueRow::new(store.get("number.a").unwrap(), 350.0).unwrap().w
        };
        assert_eq!([width(0.0, 1.0, 0.01), width(1.0, 1000.0, 1.0), width(0.0, 10.0, 1.0)], [81.0, 81.0, 67.0]);
    }

    #[test]
    fn a_slider_has_the_limits_of_the_number() {
        let view = view("input_number.a", "12.5", json!({"mode": "slider", "min": -10, "max": 30, "step": 0.5, "unit_of_measurement": "°C"}));
        let (item, actions) = view.items.iter().zip(&view.actions).find(|(i, _)| i.kind == Kind::Row).unwrap();
        assert_eq!((item.slider_least, item.slider_most, item.slider_step, item.slider_value), (-10.0, 30.0, 0.5, 12.5));
        let dial = actions.dial.as_ref().unwrap();
        assert_eq!((dial.field, dial.min, dial.max, dial.step), (Field::Number, -10.0, 30.0, 0.5));
        assert_eq!(item.h, 40.0);
    }

    #[test]
    fn a_selection_opens_a_menu() {
        let find = |state: &str| {
            let view = view("input_select.a", state, json!({"options": ["one", "two"]}));
            let (item, actions) = view.items.into_iter().zip(view.actions).find(|(i, _)| i.kind == Kind::Choice).unwrap();
            assert_eq!(item.primary, "Name");
            let names = match actions.press {
                Some(Press::Menu(choices)) => choices.iter().map(|c| (c.label.clone(), c.selected)).collect(),
                _ => vec![],
            };
            (item.value.to_string(), names)
        };
        assert_eq!(find("two"), ("two".into(), vec![("one".into(), false), ("two".into(), true)]));
        assert_eq!(find("unknown").0, "unknown");
        assert!(find("unavailable").1.is_empty());
    }

    #[test]
    fn shows_texts_and_numbers() {
        let find = |id: &str, state: &str, attributes: Value| {
            let view = view(id, state, attributes);
            let item = view.items.iter().find(|i| i.kind == Kind::Input).unwrap().clone();
            (item.primary.to_string(), item.value.to_string(), item.secondary.to_string(), item.toggle)
        };
        let words = |a: &str, b: &str, c: &str, kind: i32| (a.to_string(), b.to_string(), c.to_string(), kind);
        assert_eq!(find("number.a", "0.42", json!({"mode": "box", "unit_of_measurement": "V"})), words("", "0,42", "V", 2));
        assert_eq!(find("number.a", "unknown", json!({"mode": "box"})), words("", "", "", 2));
        assert_eq!(find("text.a", "Hi", json!({"mode": "text", "max": 5})), words("Name", "Hi", "(leerer Wert)", 0));
        assert_eq!(find("text.a", "Hi", json!({"mode": "password"})), words("Name", "Hi", "(leerer Wert)", 1));
    }
}
