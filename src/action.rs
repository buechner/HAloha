//! What a tap does, following the action handling of the frontend.

use crate::client::Command;
use crate::energy::Turn;
use crate::format;
use crate::media_browser;
use crate::store::{Store, domain};
use serde_json::{Value, json};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    MoreInfo(String),
    Navigate(String),
    Send(Command),
    Message(String),
    /// Changes the presets of a timer.
    Presets(String, crate::timer_presets::Change),
    /// To the view that was open before.
    Back,
    /// Something in the window to choose what a player plays.
    Media(media_browser::Act),
    /// Opens the window to group a player with others.
    Group(String),
    /// Changes the period of energy cards.
    Energy(String, Turn),
    /// Starts or ends to move the tasks of a to-do list card.
    Reorder(Rc<str>),
}

/// Domains that toggle by default when tapped.
pub fn toggles_by_default(entity: &str) -> bool {
    matches!(
        domain(entity),
        "fan" | "input_boolean" | "light" | "switch" | "group" | "automation" | "humidifier" | "valve"
    )
}

pub fn service(domain: &str, service: &str, entity: &str) -> Command {
    Command::CallService {
        domain: domain.into(),
        service: service.into(),
        data: json!({"entity_id": entity}),
        target: None,
    }
}

pub fn toggle(store: &Store, entity: &str) -> Command {
    let domain = domain(entity);
    // These domains have a toggle action, and Home Assistant owns its meaning.
    if matches!(
        domain,
        "media_player" | "cover" | "valve" | "fan" | "climate" | "switch" | "light" | "script"
            | "automation" | "siren" | "humidifier" | "remote" | "input_boolean"
    ) {
        return service(domain, "toggle", entity);
    }
    let turn_on = store
        .get(entity)
        .is_some_and(|e| matches!(e.state.as_str(), "closed" | "locked" | "off"));
    match (domain, turn_on) {
        ("button" | "input_button", _) => service(domain, "press", entity),
        ("scene", _) => service("scene", "turn_on", entity),
        ("lock", true) => service("lock", "unlock", entity),
        ("lock", false) => service("lock", "lock", entity),
        ("group", _) => service("homeassistant", if turn_on { "turn_on" } else { "turn_off" }, entity),
        (_, true) => service(domain, "turn_on", entity),
        (_, false) => service(domain, "turn_off", entity),
    }
}

/// Commands of a switch, or of its two buttons for off and on.
pub fn switch_commands(store: &Store, entity: &str, buttons: bool) -> Vec<Command> {
    if !buttons {
        return vec![toggle(store, entity)];
    }
    let (domain, services) = match domain(entity) {
        "group" => ("homeassistant", ["turn_off", "turn_on"]),
        "valve" => ("valve", ["close_valve", "open_valve"]),
        "lock" => ("lock", ["lock", "unlock"]),
        "cover" => ("cover", ["close_cover", "open_cover"]),
        other => (other, ["turn_off", "turn_on"]),
    };
    services.map(|s| service(domain, s, entity)).to_vec()
}

/// Text of the question to ask first, if the action needs a confirmation.
pub fn confirmation(store: &Store, action: &Value) -> Option<String> {
    let confirmation = action.get("confirmation").filter(|c| !c.is_null() && **c != false)?;
    Some(
        confirmation["text"]
            .as_str()
            .unwrap_or_else(|| format::text(store, "confirm"))
            .to_string(),
    )
}

pub fn effect(store: &Store, entity: Option<&str>, action: &Value) -> Effect {
    let missing = |what: &str| Effect::Message(format!("The action has no {what}"));
    let player = || action["entity"].as_str().or(entity);
    match action["action"].as_str().unwrap_or("more-info") {
        "none" => Effect::None,
        "back" => Effect::Back,
        "menu" => Effect::Message(format::text(store, "no_menu").into()),
        "quickbar" => Effect::Message(format::text(store, "no_search").into()),
        "browse-media" => player().map_or_else(|| missing("entity"), |id| Effect::Media(media_browser::Act::Start(id.into(), None))),
        "join" => player().map_or_else(|| missing("entity"), |id| Effect::Group(id.into())),
        "more-info" => action["entity"]
            .as_str()
            .or(entity)
            .map_or_else(|| missing("entity"), |id| Effect::MoreInfo(id.into())),
        "toggle" => entity.map_or_else(|| missing("entity"), |id| Effect::Send(toggle(store, id))),
        "url" => match action["url_path"].as_str() {
            Some(path) if path.starts_with('/') => Effect::Navigate(path.into()),
            Some(url) => Effect::Message(format!("Websites cannot be opened here: {url}")),
            None => missing("address"),
        },
        "navigate" => action["navigation_path"]
            .as_str()
            .map_or_else(|| missing("path"), |path| Effect::Navigate(path.into())),
        "perform-action" | "call-service" => {
            let name = action["perform_action"].as_str().or_else(|| action["service"].as_str());
            let Some((domain, service)) = name.and_then(|n| n.split_once('.')) else {
                return missing("service");
            };
            let data = action
                .get("data")
                .or_else(|| action.get("service_data"))
                .filter(|d| d.is_object())
                .cloned()
                .unwrap_or_else(|| json!({}));
            Effect::Send(Command::CallService {
                domain: domain.into(),
                service: service.into(),
                data,
                target: action.get("target").filter(|t| t.is_object()).cloned(),
            })
        }
        other => Effect::Message(format!("The action \"{other}\" is not supported here")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {"lock.a": {"s": "locked", "a": {}}, "group.g": {"s": "on", "a": {}}}}));
        store
    }

    #[test]
    fn toggles_like_the_frontend() {
        let store = store();
        assert_eq!(toggle(&store, "light.a"), service("light", "toggle", "light.a"));
        assert_eq!(toggle(&store, "lock.a"), service("lock", "unlock", "lock.a"));
        assert_eq!(toggle(&store, "group.g"), service("homeassistant", "turn_off", "group.g"));
        assert_eq!(toggle(&store, "scene.s"), service("scene", "turn_on", "scene.s"));
    }

    #[test]
    fn reads_configured_actions() {
        let store = store();
        assert_eq!(effect(&store, Some("light.a"), &json!({"action": "none"})), Effect::None);
        assert_eq!(effect(&store, Some("light.a"), &Value::Null), Effect::MoreInfo("light.a".into()));
        let call = json!({"action": "call-service", "service": "light.turn_on", "service_data": {"brightness": 5}, "target": {"entity_id": "light.b"}});
        assert_eq!(
            effect(&store, None, &call),
            Effect::Send(Command::CallService {
                domain: "light".into(),
                service: "turn_on".into(),
                data: json!({"brightness": 5}),
                target: Some(json!({"entity_id": "light.b"})),
            })
        );
    }

    #[test]
    fn asks_before_confirmed_actions() {
        let store = store();
        assert_eq!(confirmation(&store, &json!({"action": "toggle"})), None);
        assert_eq!(confirmation(&store, &json!({"confirmation": {"text": "Sure?"}})).as_deref(), Some("Sure?"));
        assert!(confirmation(&store, &json!({"confirmation": true})).is_some());
    }
}
