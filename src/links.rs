//! Names and icons of what a card points to: other views, areas and actions.
//!
//! Only shortcut and alert cards need them, so they are only requested for those.

use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// A part is missing until Home Assistant has answered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Link {
    pub label: Option<String>,
    pub icon: Option<String>,
}

/// By path, action, or the entity whose area is meant.
pub type Links = HashMap<String, Link>;

/// What the cards of a dashboard point to.
#[derive(Debug, Default, PartialEq)]
pub struct Wanted {
    pub paths: BTreeSet<String>,
    pub services: BTreeSet<String>,
    /// Entities whose area is shown.
    pub entities: BTreeSet<String>,
}

#[derive(Debug, PartialEq)]
enum Target<'a> {
    Area(&'a str),
    Device(&'a str),
    /// An app of the supervisor.
    App(&'a str),
    Settings(&'a str),
    Panel(&'a str, Option<&'a str>),
}

fn target(path: &str) -> Target<'_> {
    let mut parts = path.strip_prefix('/').unwrap_or(path).split(['/', '?']);
    let mut next = || parts.next().filter(|p| !p.is_empty());
    let (panel, sub, third, id) = (next().unwrap_or(""), next(), next(), next());
    match (panel, sub, third, id) {
        ("config", Some("areas"), Some("area"), Some(id)) => Target::Area(id),
        ("config", Some("devices"), Some("device"), Some(id)) => Target::Device(id),
        ("app", Some(slug), ..) => Target::App(slug),
        ("config", Some(page), ..) if settings(page, false).is_some() => Target::Settings(page),
        (_, Some(view), ..) if view.starts_with("areas-") => Target::Area(&view["areas-".len()..]),
        (panel, view, ..) => Target::Panel(panel, view),
    }
}

/// Name and icon of a page of the settings.
fn settings(page: &str, german: bool) -> Option<(&'static str, &'static str)> {
    let (en, de, icon) = match page {
        "automation" => ("Automations", "Automationen", "mdi:robot"),
        "scene" => ("Scenes", "Szenen", "mdi:palette"),
        "script" => ("Scripts", "Skripte", "mdi:script-text"),
        "tools" => ("Tools", "Werkzeuge", "mdi:hammer"),
        "integrations" => ("Integrations", "Integrationen", "mdi:puzzle"),
        "devices" => ("Devices", "Geräte", "mdi:devices"),
        "entities" => ("Entities", "Entitäten", "mdi:shape"),
        _ => return None,
    };
    Some((if german { de } else { en }, icon))
}

/// Home Assistant names its own pages by a key.
fn panel_title(title: &str, german: bool) -> &str {
    let (en, de) = match title {
        "energy" => ("Energy", "Energie"),
        "calendar" => ("Calendar", "Kalender"),
        "config" => ("Settings", "Einstellungen"),
        "states" | "home" => ("Overview", "Übersicht"),
        "map" => ("Map", "Landkarte"),
        "logbook" => ("Activity", "Aktivität"),
        "history" => ("History", "Verlauf"),
        "todo" => ("To-do lists", "To-do-Listen"),
        "media_browser" => ("Media", "Medien"),
        "profile" => ("Profile", "Profil"),
        "light" => ("Lights", "Beleuchtung"),
        "security" => ("Security", "Sicherheit"),
        "climate" => ("Climate", "Raumklima"),
        "maintenance" => ("Maintenance", "Wartung"),
        "demo" => ("Demo", "Demo"),
        "apps" => ("Apps", "Apps"),
        own => (own, own),
    };
    if german { de } else { en }
}

fn panel_icon(panel: &str) -> &'static str {
    match panel {
        "calendar" => "mdi:calendar",
        "energy" => "mdi:lightning-bolt",
        "history" => "mdi:chart-box",
        "logbook" => "mdi:format-list-bulleted-type",
        "map" => "mdi:map",
        "profile" => "mdi:account",
        "media-browser" => "mdi:play-box-multiple",
        "todo" => "mdi:clipboard-list",
        _ => "mdi:link",
    }
}

fn link(label: impl Into<String>, icon: impl Into<String>) -> Link {
    Link { label: Some(label.into()), icon: Some(icon.into()) }
}

pub fn wanted(config: &Value) -> Wanted {
    fn walk(value: &Value, out: &mut Wanted) {
        let text = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_string);
        match value["type"].as_str() {
            Some("shortcut") if text(&value["label"]).is_none() || text(&value["icon"]).is_none() => {
                let action = &value["tap_action"];
                match action["action"].as_str() {
                    Some("navigate") => out.paths.extend(text(&action["navigation_path"])),
                    Some("perform-action" | "call-service") => out.services.extend(service(action).map(str::to_string)),
                    _ => {}
                }
            }
            Some("alert") if value["hide_state"] != true => out.entities.extend(text(&value["entity"])),
            _ => {}
        }
        match value {
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Wanted::default();
    walk(config, &mut out);
    out
}

/// The action that is performed, such as `light.turn_on`.
pub fn service(action: &Value) -> Option<&str> {
    let name = action["perform_action"].as_str().filter(|n| !n.is_empty()).or_else(|| action["service"].as_str())?;
    name.contains('.').then_some(name)
}

impl Wanted {
    /// Whether the lists of areas, devices and entities are needed.
    pub fn needs_rooms(&self) -> bool {
        !self.entities.is_empty() || self.paths.iter().any(|p| matches!(target(p), Target::Area(_) | Target::Device(_)))
    }

    pub fn needs_panels(&self) -> bool {
        self.paths.iter().any(|p| matches!(target(p), Target::Panel(..)))
    }

    /// Integrations whose actions are used.
    pub fn domains(&self) -> BTreeSet<&str> {
        self.services.iter().filter_map(|s| Some(s.split_once('.')?.0)).collect()
    }

    /// Links that are known without asking.
    pub fn fixed(&self, language: &str) -> Links {
        let german = language.starts_with("de");
        let known = |path: &String| {
            let link = match target(path) {
                Target::App(slug) => link(slug, "mdi:puzzle"),
                Target::Settings(page) => settings(page, german).map(|(name, icon)| link(name, icon))?,
                _ => return None,
            };
            Some((path.clone(), link))
        };
        self.paths.iter().filter_map(known).collect()
    }

    /// Links to the views of a dashboard, which then count as known.
    pub fn take_views(&mut self, dashboard: &str, config: &Value) -> Links {
        let links = self.views(dashboard, config);
        self.paths.retain(|path| !links.contains_key(path));
        links
    }

    pub fn views(&self, dashboard: &str, config: &Value) -> Links {
        let find = |path: &String| {
            let Target::Panel(panel, Some(wanted)) = target(path) else { return None };
            let views = config["views"].as_array().filter(|_| panel == dashboard)?;
            let named = |(index, view): &(usize, &Value)| match view["path"].as_str() {
                Some(path) => path == wanted,
                None => index.to_string() == wanted,
            };
            let (index, view) = views.iter().enumerate().find(named)?;
            let title = view["title"].as_str().map(str::to_string);
            let title = title.or_else(|| view["path"].as_str().filter(|p| !p.is_empty()).map(title_case));
            Some((path.clone(), link(title.unwrap_or_else(|| index.to_string()), view["icon"].as_str().unwrap_or("mdi:view-compact"))))
        };
        self.paths.iter().filter_map(find).collect()
    }

    /// Links to the pages in the answer to `get_panels`, and the other
    /// dashboards whose views have to be looked up.
    pub fn panels(&self, panels: &Value, language: &str) -> (Links, BTreeSet<String>) {
        let mut links = Links::new();
        let mut dashboards = BTreeSet::new();
        for path in &self.paths {
            let Target::Panel(name, view) = target(path) else { continue };
            let panel = &panels[name];
            let is_dashboard = panel["component_name"] == "lovelace";
            let title = match name {
                "marketplace" if panel.is_object() => Some("Marketplace"),
                "profile" if panel.is_object() => Some("profile"),
                _ => panel["title"].as_str().filter(|t| !t.is_empty()),
            };
            let label = title.map_or(name, |t| panel_title(t, language.starts_with("de")));
            let icon = panel["icon"].as_str().filter(|i| !i.is_empty());
            let default = if is_dashboard { "mdi:view-dashboard" } else if panel.is_object() { panel_icon(name) } else { "mdi:link" };
            links.insert(path.clone(), link(label, icon.unwrap_or(default)));
            if is_dashboard && view.is_some() {
                dashboards.insert(name.to_string());
            }
        }
        (links, dashboards)
    }

    /// Links to areas and devices, and the areas of entities, from the lists of
    /// Home Assistant.
    pub fn rooms(&self, areas: &Value, devices: &Value, entities: &Value) -> Links {
        let find = |list: &'_ Value, key: &str, id: &str| list.as_array().into_iter().flatten().find(|a| a[key] == id).cloned().unwrap_or_default();
        let text = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_string);
        let mut links = Links::new();
        for path in &self.paths {
            let found = match target(path) {
                Target::Area(id) => {
                    let area = find(areas, "area_id", id);
                    link(text(&area["name"]).unwrap_or_else(|| id.into()), text(&area["icon"]).unwrap_or_else(|| "mdi:texture-box".into()))
                }
                Target::Device(id) => {
                    let device = find(devices, "id", id);
                    let name = text(&device["name_by_user"]).or_else(|| text(&device["name"]));
                    link(name.unwrap_or_else(|| id.into()), "mdi:devices")
                }
                _ => continue,
            };
            links.insert(path.clone(), found);
        }
        for id in &self.entities {
            let entry = find(&entities["entities"], "ei", id);
            let of_device = || {
                let device = find(devices, "id", entry["di"].as_str()?);
                text(&device["area_id"]).or_else(|| text(&find(devices, "id", device["parent_device_id"].as_str()?)["area_id"]))
            };
            let area = text(&entry["ai"]).or_else(of_device);
            if let Some(name) = area.and_then(|area| text(&find(areas, "area_id", &area)["name"])) {
                links.insert(id.clone(), Link { label: Some(name), icon: None });
            }
        }
        links
    }

    /// Names of actions, from the translations of their integrations.
    pub fn service_names(&self, answer: &Value) -> Links {
        let name = |service: &String| {
            let (domain, action) = service.split_once('.')?;
            let label = answer["resources"][format!("component.{domain}.services.{action}.name")].as_str()?;
            Some((service.clone(), Link { label: Some(label.into()), icon: None }))
        };
        self.services.iter().filter_map(name).collect()
    }

    pub fn service_icons(&self, answer: &Value) -> Links {
        let icon = |service: &String| {
            let (domain, action) = service.split_once('.')?;
            let icon = answer["resources"][domain][action]["service"].as_str()?;
            Some((service.clone(), Link { label: None, icon: Some(icon.into()) }))
        };
        self.services.iter().filter_map(icon).collect()
    }
}

/// `living_room` is "Living Room".
fn title_case(text: &str) -> String {
    let words = text.split('_').filter(|w| !w.is_empty()).map(|word| {
        let mut letters = word.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>()).unwrap_or_default()
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Adds what is new, and keeps the rest.
pub fn merge(links: &mut Links, more: Links) {
    for (key, new) in more {
        let link = links.entry(key).or_default();
        link.label = new.label.or(link.label.take());
        link.icon = new.icon.or(link.icon.take());
    }
}

/// Icon of an integration that does not name one itself.
pub fn domain_icon(domain: &str) -> &'static str {
    match domain {
        "ai_task" => "mdi:star-four-points",
        "alert" => "mdi:alert",
        "automation" => "mdi:robot",
        "calendar" | "date" => "mdi:calendar",
        "climate" => "mdi:thermostat",
        "conversation" => "mdi:forum-outline",
        "counter" => "mdi:counter",
        "datetime" | "input_datetime" | "schedule" => "mdi:calendar-clock",
        "demo" | "homeassistant" => "mdi:home-assistant",
        "device_tracker" | "person" => "mdi:account",
        "google_assistant" => "mdi:google-assistant",
        "group" => "mdi:google-circles-communities",
        "homekit" => "mdi:home-automation",
        "image" => "mdi:image",
        "input_boolean" => "mdi:toggle-switch",
        "input_button" => "mdi:button-pointer",
        "input_number" | "number" => "mdi:ray-vertex",
        "input_select" | "select" => "mdi:format-list-bulleted",
        "input_text" | "text" => "mdi:form-textbox",
        "lawn_mower" => "mdi:robot-mower",
        "light" => "mdi:lightbulb",
        "notify" => "mdi:comment-alert",
        "persistent_notification" => "mdi:bell",
        "plant" => "mdi:flower",
        "remote" => "mdi:remote",
        "scene" => "mdi:palette",
        "script" => "mdi:script-text",
        "siren" => "mdi:bullhorn",
        "stt" => "mdi:microphone-message",
        "template" => "mdi:code-braces",
        "time" => "mdi:clock",
        "timer" => "mdi:timer-outline",
        "todo" => "mdi:clipboard-list",
        "tts" => "mdi:speaker-message",
        "vacuum" => "mdi:robot-vacuum",
        "weather" => "mdi:weather-partly-cloudy",
        "zone" => "mdi:map-marker-radius",
        _ => "mdi:room-service",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn paths(list: &[&str]) -> Wanted {
        Wanted { paths: list.iter().map(|p| p.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn collects_only_what_cards_show() {
        let go = |path: &str| json!({"action": "navigate", "navigation_path": path});
        let config = json!({"cards": [
            {"type": "shortcut", "tap_action": go("/a/b")},
            {"type": "shortcut", "label": "L", "icon": "mdi:x", "tap_action": go("/unused")},
            {"type": "tile", "tap_action": go("/unused")},
            {"type": "vertical-stack", "cards": [{"type": "shortcut", "tap_action": {"action": "perform-action", "perform_action": "light.turn_on"}}]},
            {"type": "alert", "entity": "lock.a"}, {"type": "alert", "entity": "lock.b", "hide_state": true},
        ]});
        let found = wanted(&config);
        assert_eq!(found.paths, BTreeSet::from(["/a/b".to_string()]));
        assert_eq!(found.domains(), BTreeSet::from(["light"]));
        assert_eq!(found.entities, BTreeSet::from(["lock.a".to_string()]));
        assert!(found.needs_rooms() && found.needs_panels() && !paths(&["/config/scene", "/app/x"]).needs_panels());
    }

    #[test]
    fn names_views_and_panels() {
        let mut wanted = paths(&["/home-1/attic_room", "/home-1/1", "/home-1/gone", "/energy", "/other/2", "/profile", "nowhere", "/config/script/edit/x", "/app/slug"]);
        let config = json!({"views": [{"path": "attic_room", "icon": "mdi:sofa"}, {"title": "Second"}]});
        let own = wanted.take_views("home-1", &config);
        assert_eq!(own["/home-1/attic_room"], link("Attic Room", "mdi:sofa"));
        assert_eq!(own["/home-1/1"], link("Second", "mdi:view-compact"));
        let panels = json!({
            "home-1": {"component_name": "lovelace", "title": "Home"}, "other": {"component_name": "lovelace", "title": "Other", "icon": "mdi:car"},
            "energy": {"component_name": "energy", "title": "energy", "icon": "mdi:lightning-bolt"}, "profile": {"component_name": "profile"},
        });
        let (links, dashboards) = wanted.panels(&panels, "de");
        assert!(!links.contains_key("/home-1/1"));
        assert_eq!(links["/home-1/gone"], link("Home", "mdi:view-dashboard"));
        assert_eq!(links["/energy"], link("Energie", "mdi:lightning-bolt"));
        assert_eq!(links["/other/2"], link("Other", "mdi:car"));
        assert_eq!(links["/profile"], link("Profil", "mdi:account"));
        assert_eq!(links["nowhere"], link("nowhere", "mdi:link"));
        assert!(dashboards.contains("other"));
        let fixed = wanted.fixed("en");
        assert_eq!((&fixed["/config/script/edit/x"], &fixed["/app/slug"]), (&link("Scripts", "mdi:script-text"), &link("slug", "mdi:puzzle")));
    }

    #[test]
    fn names_areas_devices_and_actions() {
        let mut wanted = paths(&["/home/areas-attic", "/config/areas/area/gone", "/config/devices/device/d1"]);
        wanted.entities = ["lock.own", "lock.device", "lock.part", "lock.none"].map(String::from).into();
        wanted.services = ["light.turn_on", "light.odd"].map(String::from).into();
        let areas = json!([{"area_id": "attic", "name": "Attic", "icon": "mdi:stairs"}, {"area_id": "bath", "name": "Bath"}]);
        let devices = json!([{"id": "d1", "name": "Device", "name_by_user": "Mine", "area_id": "bath"}, {"id": "d2", "parent_device_id": "d1"}]);
        let entities = json!({"entities": [{"ei": "lock.own", "ai": "attic", "di": "d1"}, {"ei": "lock.device", "di": "d1"}, {"ei": "lock.part", "di": "d2"}, {"ei": "lock.none"}]});
        let links = wanted.rooms(&areas, &devices, &entities);
        assert_eq!(links["/home/areas-attic"], link("Attic", "mdi:stairs"));
        assert_eq!(links["/config/areas/area/gone"], link("gone", "mdi:texture-box"));
        assert_eq!(links["/config/devices/device/d1"], link("Mine", "mdi:devices"));
        let area = |id: &str| links.get(id).and_then(|l| l.label.as_deref());
        assert_eq!(["lock.own", "lock.device", "lock.part", "lock.none"].map(area), [Some("Attic"), Some("Bath"), Some("Bath"), None]);

        let mut all = wanted.service_names(&json!({"resources": {"component.light.services.turn_on.name": "Turn on light"}}));
        merge(&mut all, wanted.service_icons(&json!({"resources": {"light": {"turn_on": {"service": "mdi:lightbulb-on"}}}})));
        assert_eq!(all, Links::from([("light.turn_on".into(), link("Turn on light", "mdi:lightbulb-on"))]));
    }
}
