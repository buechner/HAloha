//! Dashboards that Home Assistant does not save, but generates from the areas and devices of the
//! home: the overview, the older one with all entities, the one with areas, and the pages with
//! lights, climate, security, maintenance and energy.
//!
//! The rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

mod energy;

use crate::attributes;
use crate::features;
use crate::format;
use crate::locale::Locale;
use crate::store::{Entity, domain};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Pages of Home Assistant that are dashboards without a configuration.
pub const PAGES: [&str; 6] = ["home", "light", "climate", "security", "maintenance", "energy"];

const DASHBOARDS: [&str; 4] = ["home", "original-states", "areas", "energy"];
const VIEWS: [&str; 11] = [
    "home-overview", "home-area", "home-media-players", "home-other-devices", "original-states", "areas-overview", "area", "light", "climate",
    "security", "maintenance",
];
const COLUMNS: u8 = 3;

fn is_view(strategy: &Value) -> bool {
    VIEWS.contains(&kind(strategy)) || energy::VIEWS.contains(&kind(strategy))
}

/// Whether the dashboard can be generated here, if it is not saved.
pub fn can(config: &Value) -> bool {
    config.get("strategy").is_none_or(|s| DASHBOARDS.contains(&kind(s)))
}

/// Whether there is something to generate.
pub fn needed(config: &Value) -> bool {
    let list = |value: &Value, key: &str| value[key].as_array().cloned().unwrap_or_default();
    config.get("strategy").is_some_and(|s| DASHBOARDS.contains(&kind(s)))
        || list(config, "views").iter().any(|view| {
            view.get("strategy").is_some_and(is_view) || list(view, "sections").iter().any(|s| s.get("strategy").is_some())
        })
}

/// What stands for a page of Home Assistant.
pub fn page(name: &str) -> Value {
    match name {
        "home" => json!({"strategy": {"type": "home"}}),
        "energy" => json!({"strategy": {"type": "energy", "panel": true}}),
        _ => json!({"views": [{"path": name, "subview": true, "strategy": {"type": name}}]}),
    }
}

/// What has to be asked for, by the name under which `Home::new` expects the answer.
pub fn requests(language: &str) -> Vec<(&'static str, Value)> {
    let texts = |category: &str| json!({"type": "frontend/get_translations", "language": language, "category": category});
    vec![
        ("states", json!({"type": "get_states"})),
        ("entities", json!({"type": "config/entity_registry/list_for_display"})),
        ("devices", json!({"type": "config/device_registry/list"})),
        ("areas", json!({"type": "config/area_registry/list"})),
        ("floors", json!({"type": "config/floor_registry/list"})),
        ("panels", json!({"type": "get_panels"})),
        ("config", json!({"type": "get_config"})),
        ("energy", json!({"type": "energy/get_prefs"})),
        ("energy_settings", json!({"type": "frontend/get_system_data", "key": "energy"})),
        ("home", json!({"type": "frontend/get_system_data", "key": "home"})),
        ("security", json!({"type": "frontend/get_system_data", "key": "security"})),
        ("usage", json!({"type": "usage_prediction/common_control"})),
        ("titles", texts("title")),
        ("classes", texts("entity_component")),
    ]
}

/// Events after which the result can be different.
pub const EVENTS: [&str; 5] =
    ["area_registry_updated", "device_registry_updated", "entity_registry_updated", "floor_registry_updated", "core_config_updated"];

fn kind(strategy: &Value) -> &str {
    strategy["type"].as_str().unwrap_or("")
}

struct Thing {
    entity: Entity,
    /// Whether the registry knows it.
    listed: bool,
    hidden: bool,
    /// `config`, `diagnostic` or nothing.
    category: Option<String>,
    platform: String,
    /// The name without that of the device.
    name: Option<String>,
    device: Option<String>,
    area: Option<String>,
}

#[derive(Clone, Copy)]
struct Filter {
    domains: &'static [&'static str],
    /// "none" stands for entities without a class. Without classes, all fit.
    classes: &'static [&'static str],
    /// `Some(None)` is for those that are neither settings nor diagnostics.
    category: Option<Option<&'static str>>,
}

const fn main(domains: &'static [&'static str]) -> Filter {
    Filter { domains, classes: &[], category: Some(None) }
}

const fn classes(domains: &'static [&'static str], classes: &'static [&'static str]) -> Filter {
    Filter { domains, classes, category: Some(None) }
}

const LIGHT: &[Filter] = &[main(&["light"])];
const CLIMATE: &[Filter] = &[
    main(&["climate"]),
    main(&["humidifier"]),
    main(&["fan"]),
    main(&["water_heater"]),
    classes(&["cover"], &["awning", "blind", "curtain", "shade", "shutter", "window", "none"]),
    classes(&["binary_sensor"], &["window"]),
];
const SECURITY: &[Filter] = &[
    main(&["camera"]),
    main(&["alarm_control_panel"]),
    main(&["lock"]),
    classes(&["cover"], &["door", "garage", "gate", "window"]),
    classes(
        &["binary_sensor"],
        &["lock", "door", "window", "garage_door", "opening", "carbon_monoxide", "gas", "glass_break", "moisture", "safety", "smoke", "tamper"],
    ),
    Filter { domains: &["binary_sensor"], classes: &["tamper"], category: Some(Some("diagnostic")) },
];
const MEDIA: &[Filter] = &[main(&["media_player"])];
const MAINTENANCE: &[Filter] = &[
    Filter { domains: &["sensor"], classes: &["battery"], category: None },
    Filter { domains: &["binary_sensor"], classes: &["battery", "problem"], category: None },
];
/// Binary sensors that are an alert by themselves.
const DANGERS: [&str; 6] = ["carbon_monoxide", "gas", "glass_break", "moisture", "safety", "smoke"];
const WARNS: [&str; 4] = ["alarm_control_panel", "binary_sensor", "cover", "lock"];
/// Domains that are not on the pages with all entities.
const LEFT_OUT: [&str; 17] = [
    "ai_task", "automation", "configurator", "device_tracker", "event", "geo_location", "notify", "persistent_notification", "script", "sun", "tag",
    "todo", "zone", "assist_satellite", "conversation", "stt", "tts",
];
const HELPERS: [&str; 9] =
    ["input_boolean", "input_button", "input_text", "input_number", "input_datetime", "input_select", "counter", "timer", "schedule"];
const SENSORS: [&str; 7] = ["sensor", "binary_sensor", "calendar", "camera", "device_tracker", "image", "weather"];
const SHORTCUTS: [&str; 7] = ["light", "climate", "security", "media_players", "maintenance", "weather", "energy"];
const COVERS: [&str; 10] = ["shutter", "blind", "curtain", "shade", "awning", "garage", "gate", "door", "window", "damper"];

/// All that is known about the home while its dashboards are generated.
pub struct Home {
    locale: Locale,
    things: Vec<Thing>,
    index: HashMap<String, usize>,
    devices: HashMap<String, Value>,
    areas: Vec<Value>,
    floors: Vec<Value>,
    answers: HashMap<&'static str, Value>,
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|t| !t.is_empty()).map(str::to_string)
}

fn go(path: impl Into<String>) -> Value {
    json!({"action": "navigate", "navigation_path": path.into()})
}

fn heading(text: &str, style: &str) -> Value {
    json!({"type": "heading", "heading": text, "heading_style": style})
}

fn with(mut value: Value, more: Value) -> Value {
    if let (Some(value), Value::Object(more)) = (value.as_object_mut(), more) {
        value.extend(more);
    }
    value
}

/// The sections of this view use the whole width of the screen.
fn go_wide(view: Value) -> Value {
    with(view, json!({"full_width": true}))
}

fn wide(min: bool) -> Value {
    if min { json!({"condition": "view_columns", "min": 2}) } else { json!({"condition": "view_columns", "max": 1}) }
}

fn device_name(device: &Value) -> Option<String> {
    text(&device["name_by_user"]).or_else(|| text(&device["name"]))
}

/// A page with nothing on it.
fn empty(icon: &str, title: &str, content: &str) -> Value {
    json!({"type": "panel", "cards": [{"type": "empty-state", "icon": icon, "content_only": true, "title": title, "content": content}]})
}

/// Sections side by side, with badges above them.
fn columns(mut sections: Vec<Value>, badges: Vec<Value>) -> Value {
    let most = sections.len().clamp(2, 3);
    // A single one would leave the header narrow.
    if let [only] = &mut sections[..] {
        only["column_span"] = 2.into();
    }
    json!({"type": "sections", "header": {"badges_position": "bottom"}, "max_columns": most, "sections": sections, "badges": badges})
}

fn floor_icon(floor: &Value) -> String {
    let level = match floor["level"].as_i64() {
        Some(level @ 0..=3) => format!("mdi:home-floor-{level}"),
        Some(-1) => "mdi:home-floor-negative-1".into(),
        _ => "mdi:home".into(),
    };
    text(&floor["icon"]).unwrap_or(level)
}

fn sort_by_order<T>(list: &mut [T], order: &Value, id: impl Fn(&T) -> &str) {
    let order: Vec<&str> = items(order).filter_map(Value::as_str).collect();
    list.sort_by_key(|item| order.iter().position(|o| *o == id(item)).unwrap_or(usize::MAX));
}

/// The states in which an entity gives an alert.
fn alert_states(id: &str) -> Value {
    match domain(id) {
        "alarm_control_panel" => json!("triggered"),
        "cover" => json!("open"),
        "lock" => json!(["jammed", "unlocked", "open"]),
        _ => json!("on"),
    }
}

fn alert_visibility(id: &str) -> Value {
    json!([{"condition": "state", "entity": id, "state": alert_states(id)}])
}

/// A camera takes the space of two tiles.
fn size(id: &str) -> usize {
    if domain(id) == "camera" { 2 } else { 1 }
}

fn camera(id: &str) -> Value {
    json!({"type": "picture-entity", "entity": id, "show_name": false, "show_state": false, "grid_options": {"columns": 6, "rows": 2}})
}

fn ids(value: &Value) -> Vec<&str> {
    items(value).filter_map(Value::as_str).collect()
}

/// Groups that keep the order in which they were found.
fn grouped<'a>(list: &[&'a str], key: impl Fn(&str) -> Option<&'a str>) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = vec![];
    let mut places: HashMap<&str, usize> = HashMap::new();
    for id in list {
        let Some(name) = key(id) else { continue };
        let place = *places.entry(name).or_insert_with(|| {
            out.push((name, vec![]));
            out.len() - 1
        });
        out[place].1.push(id);
    }
    out
}

impl Home {
    pub fn new(mut answers: HashMap<&'static str, Value>, language: &str) -> Self {
        let mut take = |name: &'static str| answers.remove(name).unwrap_or_default();
        let states = take("states");
        let list = take("entities");
        let devices: HashMap<String, Value> = items(&take("devices")).filter_map(|d| Some((text(&d["id"])?, d.clone()))).collect();
        let areas: Vec<Value> = items(&take("areas")).cloned().collect();
        let floors: Vec<Value> = items(&take("floors")).cloned().collect();
        let known: HashSet<&str> = areas.iter().filter_map(|a| a["area_id"].as_str()).collect();
        let entries: HashMap<&str, &Value> = items(&list["entities"]).filter_map(|e| Some((e["ei"].as_str()?, e))).collect();
        let area_of = |device: &Value| text(&device["area_id"]).or_else(|| text(&devices.get(device["parent_device_id"].as_str()?)?["area_id"]));
        let things: Vec<Thing> = items(&states)
            .filter_map(|state| {
                let id = text(&state["entity_id"])?;
                let entry = entries.get(id.as_str()).copied();
                let entry = |key: &str| entry.map_or(&Value::Null, |e| &e[key]);
                let device = text(entry("di")).filter(|d| devices.contains_key(d));
                let area = text(entry("ai")).or_else(|| area_of(devices.get(device.as_ref()?)?)).filter(|a| known.contains(a.as_str()));
                let category = entry("ec").as_u64().and_then(|number| text(&list["entity_categories"][number.to_string()]));
                Some(Thing {
                    listed: entries.contains_key(id.as_str()),
                    hidden: entry("hb") == true,
                    category,
                    platform: text(entry("pl")).unwrap_or_default(),
                    name: text(entry("en")),
                    entity: Entity {
                        id,
                        state: text(&state["state"]).unwrap_or_default(),
                        attributes: state["attributes"].as_object().cloned().unwrap_or_default(),
                        last_changed: 0.0,
                        last_updated: 0.0,
                    },
                    device,
                    area,
                })
            })
            .collect();
        let index = things.iter().enumerate().map(|(i, t)| (t.entity.id.clone(), i)).collect();
        Self { locale: Locale::new(language), things, index, devices, areas, floors, answers }
    }

    fn text(&self, key: &'static str) -> &'static str {
        self.locale.text(key).unwrap_or(key)
    }

    fn answer(&self, name: &str) -> &Value {
        self.answers.get(name).unwrap_or(&Value::Null)
    }

    fn get(&self, id: &str) -> Option<&Thing> {
        self.index.get(id).map(|i| &self.things[*i])
    }

    fn there(&self, id: &Value) -> Option<String> {
        text(id).filter(|id| self.index.contains_key(id))
    }

    fn has_page(&self, name: &str) -> bool {
        self.answer("panels")[name].is_object()
    }

    fn runs(&self, component: &str) -> bool {
        items(&self.answer("config")["components"]).any(|c| c == component)
    }

    fn all(&self) -> Vec<&str> {
        self.things.iter().map(|t| t.entity.id.as_str()).collect()
    }

    /// Those that fit, in the order of the filters.
    fn pick<'a>(&self, among: &[&'a str], filters: &[Filter]) -> Vec<&'a str> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        for filter in filters {
            let fits = |id: &str| {
                self.get(id).is_some_and(|thing| {
                    let class = thing.entity.attr_str("device_class").unwrap_or("none");
                    !thing.hidden
                        && filter.domains.contains(&domain(id))
                        && (filter.classes.is_empty() || filter.classes.contains(&class))
                        && filter.category.is_none_or(|c| c == thing.category.as_deref())
                })
            };
            out.extend(among.iter().copied().filter(|id| fits(id) && seen.insert(*id)));
        }
        out
    }

    fn in_area<'a>(&self, among: &[&'a str], area: Option<&str>) -> Vec<&'a str> {
        among.iter().copied().filter(|id| self.get(id).is_some_and(|t| !t.hidden && t.area.as_deref() == area)).collect()
    }

    fn is_main(&self, id: &str) -> bool {
        self.get(id).is_some_and(|t| !t.hidden && t.category.is_none())
    }

    /// Entities of devices that are in no area.
    fn without_area(&self) -> Vec<&str> {
        const PLATFORMS: [&str; 7] = ["automation", "script", "hassio", "backup", "mobile_app", "zone", "person"];
        let fits = |t: &&Thing| {
            t.area.is_none()
                && t.listed
                && !t.hidden
                && t.category.is_none()
                && t.device.is_some()
                && !LEFT_OUT.contains(&t.entity.domain())
                && !PLATFORMS.contains(&t.platform.as_str())
        };
        self.things.iter().filter(fits).map(|t| t.entity.id.as_str()).collect()
    }

    /// The name of an entity below that of its device.
    fn short_name(&self, id: &str) -> String {
        let Some(thing) = self.get(id) else { return id.into() };
        let full = format::name(&thing.entity, &Value::Null);
        let Some(device) = thing.device.as_ref().and_then(|d| device_name(&self.devices[d])) else { return full };
        let name = thing.name.clone().unwrap_or(full);
        let rest = name.strip_prefix(device.as_str()).map(|rest| rest.trim_start_matches([' ', ':', '-']));
        match rest {
            Some("") => device,
            Some(rest) => {
                let mut letters = rest.chars();
                letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
            }
            None => name,
        }
    }

    /// These come from the whole home, so they name their area.
    fn favorite(&self, id: &str) -> Value {
        if domain(id) == "camera" {
            return camera(id);
        }
        let area = self.get(id).and_then(|t| self.area_by_id(t.area.as_ref()?)?["name"].as_str());
        let area = area.map(|name| json!({"text": name}));
        let content: Vec<Value> = std::iter::once(json!("state")).chain(area).collect();
        json!({"type": "tile", "entity": id, "state_content": content, "show_entity_picture": true})
    }

    fn tile(&self, id: &str, featured: bool) -> Value {
        if domain(id) == "camera" {
            return camera(id);
        }
        let mut card = json!({"type": "tile", "entity": id});
        let known = ["light-brightness", "cover-open-close", "target-temperature", "fan-speed", "alarm-modes", "lock-commands"];
        let fits = |feature: &&str| self.get(id).is_some_and(|t| features::supported(&t.entity, feature) == Some(true));
        if let Some(feature) = known.iter().find(|f| featured && fits(f)) {
            card["features"] = json!([{"type": feature}]);
        }
        card
    }

    fn tiles(&self, list: &[&str], featured: bool) -> Vec<Value> {
        list.iter().map(|id| self.tile(id, featured)).collect()
    }

    /// Replaces everything that is to be generated by what it stands for.
    pub fn expand(&self, mut config: Value) -> Value {
        if let Some(strategy) = config.get("strategy").filter(|s| DASHBOARDS.contains(&kind(s))) {
            config = self.dashboard(&options(strategy));
        }
        for view in config["views"].as_array_mut().into_iter().flatten() {
            if let Some(strategy) = view.get("strategy").filter(|s| is_view(s)) {
                let made = self.view(&options(strategy));
                *view = merged(made, view);
            }
            for section in view["sections"].as_array_mut().into_iter().flatten() {
                if let Some(strategy) = section.get("strategy") {
                    let made = match kind(strategy) {
                        "common-controls" => self.often_used(&options(strategy)).0,
                        other => json!({"type": "grid", "cards": [{"type": format!("strategy {other}")}]}),
                    };
                    *section = merged(made, section);
                }
            }
        }
        config["generated"] = true.into();
        config
    }

    fn dashboard(&self, strategy: &Value) -> Value {
        if self.answer("config")["state"] == "NOT_RUNNING" {
            let card = json!({"type": "markdown", "content": self.text("starting")});
            return json!({"views": [{"type": "sections", "sections": [{"cards": [card]}]}]});
        }
        let sub = |title: &str, path: String, strategy: Value| json!({"title": title, "path": path, "subview": true, "strategy": strategy});
        match kind(strategy) {
            "home" => {
                // The page of Home Assistant has its settings elsewhere.
                let mut own = self.answer("home")["value"].as_object().cloned().unwrap_or_default();
                own.insert("alert_entities".into(), self.answer("security")["value"]["alert_entities"].clone());
                own.extend(strategy.as_object().cloned().unwrap_or_default());
                own.insert("type".into(), "home-overview".into());
                let mut views = vec![json!({"title": self.text("panel.home"), "icon": "mdi:home", "path": "overview", "strategy": own})];
                for area in &self.areas {
                    let id = area["area_id"].as_str().unwrap_or("");
                    views.push(sub(area["name"].as_str().unwrap_or(id), format!("areas-{id}"), json!({"type": "home-area", "area": id})));
                }
                views.push(sub(self.text("summary.media_players"), "media-players".into(), json!({"type": "home-media-players"})));
                views.push(sub(self.text("home.devices"), "other-devices".into(), json!({"type": "home-other-devices"})));
                json!({"views": views})
            }
            "areas" => {
                let shown = with(strategy.clone(), json!({"type": "areas-overview"}));
                let mut views = vec![json!({"title": self.text("panel.home"), "icon": "mdi:home", "path": "home", "strategy": shown})];
                for area in self.chosen_areas(strategy) {
                    let id = area["area_id"].as_str().unwrap_or("");
                    let groups = strategy["areas_options"][id]["groups_options"].clone();
                    views.push(sub(area["name"].as_str().unwrap_or(id), format!("areas-{id}"), json!({"type": "area", "area": id, "groups_options": groups})));
                }
                json!({"views": views})
            }
            "energy" => self.energy_dashboard(strategy),
            _ => json!({"views": [{"strategy": strategy}]}),
        }
    }

    fn view(&self, strategy: &Value) -> Value {
        match kind(strategy) {
            "home-overview" => self.overview(strategy),
            "home-area" => self.home_area(strategy["area"].as_str().unwrap_or("")),
            "home-media-players" => {
                let one = |id: &str| json!({"type": "media-control", "entity": id});
                let heads = ("home.other_areas", "home.other_media", "home.media");
                self.by_area(&self.pick(&self.all(), MEDIA), heads, "areas-", &|_, _| Value::Null, &|_, list| list.iter().map(|id| one(id)).collect())
            }
            "home-other-devices" => self.other_devices(),
            "original-states" => self.all_entities(strategy),
            "areas-overview" => self.areas_overview(strategy),
            "area" => self.area(strategy),
            kind if energy::VIEWS.contains(&kind) => self.energy_view(strategy),
            "light" => self.lights(),
            "climate" => self.climate(),
            "security" => self.security(strategy),
            _ => self.maintenance(),
        }
    }

    fn area_by_id(&self, id: &str) -> Option<&Value> {
        self.areas.iter().find(|a| a["area_id"] == id)
    }

    /// The floors with their areas, and at the end the areas without one.
    fn by_floor(&self) -> Vec<(Option<&Value>, Vec<&Value>)> {
        let on = |floor: Option<&str>| self.areas.iter().filter(|a| a["floor_id"].as_str().filter(|f| !f.is_empty()) == floor).collect::<Vec<_>>();
        let mut out: Vec<_> = self.floors.iter().map(|f| (Some(f), on(f["floor_id"].as_str()))).collect();
        let rest = on(None);
        if !rest.is_empty() {
            out.push((None, rest));
        }
        out
    }

    // The overview.

    fn overview(&self, strategy: &Value) -> Value {
        let span = COLUMNS;
        let mut floors = vec![];
        let by_floor = self.by_floor();
        let area_card = |area: &&Value| {
            let id = area["area_id"].as_str().unwrap_or("");
            let sensors: &[&str] = if text(&area["temperature_entity_id"]).is_some() { &["temperature"] } else { &[] };
            json!({
                "type": "area", "area": id, "display_type": "compact", "sensor_classes": sensors, "vertical": true,
                "tap_action": go(format!("areas-{id}")), "grid_options": {"rows": 2, "columns": 4},
            })
        };
        let many = by_floor.len() > 1;
        for (floor, areas) in by_floor.iter().filter_map(|(f, areas)| Some(((*f)?, areas))).filter(|(_, areas)| !areas.is_empty()) {
            let title = if many { floor["name"].as_str().unwrap_or("") } else { self.text("home.areas") };
            let mut cards = vec![with(heading(title, "title"), json!({"icon": floor_icon(floor)}))];
            cards.extend(areas.iter().map(area_card));
            floors.push(json!({"type": "grid", "column_span": span, "cards": cards}));
        }
        let rest = by_floor.last().filter(|(floor, _)| floor.is_none()).map(|(_, areas)| &areas[..]).unwrap_or_default();
        let devices = !self.without_area().is_empty();
        if !rest.is_empty() || devices {
            let title = match (self.floors.is_empty(), rest.is_empty()) {
                (true, true) => None,
                (true, false) => Some(self.text("home.areas")),
                (false, true) => Some(self.text("home.devices")),
                (false, false) => Some(self.text("home.other_areas")),
            };
            let mut cards: Vec<Value> = title.map(|t| heading(t, "title")).into_iter().collect();
            cards.extend(rest.iter().map(area_card));
            if devices {
                // The home is always there, so it stands for all of them.
                cards.push(json!({
                    "type": "tile", "entity": "zone.home", "vertical": true, "name": self.text("home.devices"), "icon": "mdi:devices",
                    "hide_state": true, "tap_action": go("other-devices"), "grid_options": {"rows": 2, "columns": 4},
                }));
            }
            floors.push(json!({"type": "grid", "column_span": span, "cards": cards}));
        }

        let head = with(heading(self.text("home.favorites"), "title"), json!({"visibility": [wide(true)], "grid_options": {"rows": "auto"}}));
        let own: Vec<&str> = ids(&strategy["favorite_entities"]).into_iter().filter(|id| self.index.contains_key(*id)).collect();
        let favorites = if strategy["hide_suggested_entities"] != true {
            let limit = own.iter().map(|id| size(id)).sum::<usize>().max(8);
            let (section, there) = self.often_used(&json!({"limit": limit, "include_entities": own, "heading": head}));
            there.then_some(section)
        } else {
            let cards = std::iter::once(head).chain(own.iter().map(|id| self.favorite(id)));
            (!own.is_empty()).then(|| json!({"type": "grid", "cards": cards.collect::<Vec<_>>()}))
        };
        let favorites = favorites.map(|section| with(section, json!({"column_span": span})));

        let alerts: Vec<&Value> = items(&strategy["alert_entities"]).filter(|a| self.severity(a) == "alert").collect();
        let any_alert = json!({"condition": "or", "conditions": alerts.iter().map(|a| {
            json!({"condition": "and", "conditions": alert_visibility(a["entity"].as_str().unwrap_or(""))})
        }).collect::<Vec<_>>()});
        let alert = (!alerts.is_empty()).then(|| {
            json!({"type": "home-summary", "summary": "alerts", "alert_entities": alerts, "tap_action": go("/security"), "visibility": [any_alert]})
        });

        let summaries = self.summaries(strategy);
        let shown = summaries.iter().any(|card| card["hide_empty"] != true);
        let welcome = || (self.text("home.welcome_title"), self.text("home.welcome_content"));
        if floors.is_empty() && alert.is_none() && favorites.is_none() && !shown {
            let (title, content) = welcome();
            return empty("mdi:home-assistant", title, content);
        }
        let sized = |columns: u8| summaries.iter().map(move |card| with(card.clone(), json!({"grid_options": {"columns": columns}})));
        let summary_head = heading(self.text("home.summaries"), "title");

        let mut sections = vec![];
        if floors.is_empty() && favorites.is_none() && !shown {
            let (title, content) = welcome();
            let card = empty("mdi:home-assistant", title, content)["cards"][0].clone();
            sections.push(json!({"type": "grid", "column_span": span, "cards": [
                {"type": "conditional", "conditions": [{"condition": "not", "conditions": [any_alert]}], "card": card},
            ]}));
        }
        if let Some(alert) = &alert {
            let card = with(alert.clone(), json!({"grid_options": {"columns": 6}}));
            sections.push(json!({"type": "grid", "column_span": span, "visibility": [wide(false)], "cards": [card]}));
        }
        sections.extend(favorites);
        let cards: Vec<Value> = std::iter::once(summary_head.clone()).chain(sized(6)).collect();
        sections.push(json!({"type": "grid", "column_span": span, "visibility": [wide(false)], "cards": cards}));
        sections.extend(floors);

        let mut side = vec![with(summary_head, json!({"grid_options": {"rows": "auto"}}))];
        side.extend(alert.map(|card| with(card, json!({"grid_options": {"columns": 12}}))));
        side.extend(sized(12));
        let mut view = json!({
            "type": "sections", "max_columns": span, "sections": sections,
            "sidebar": {"sections": [{"type": "grid", "cards": side}], "visibility": [wide(true)]},
        });
        if strategy["hide_welcome_message"] != true {
            let content = format!("## {}", self.text("home.welcome_user").replace("{user}", "{{ user }}"));
            view["header"] = json!({"layout": "responsive", "card": {"type": "markdown", "text_only": true, "content": content}});
        }
        view
    }

    fn severity<'a>(&self, alert: &'a Value) -> &'a str {
        if let Some(own) = alert["severity"].as_str() {
            return own;
        }
        let danger = self.get(alert["entity"].as_str().unwrap_or("")).is_some_and(|thing| match thing.entity.domain() {
            "alarm_control_panel" => true,
            "binary_sensor" => thing.entity.attr_str("device_class").is_some_and(|c| DANGERS.contains(&c)),
            _ => false,
        });
        if danger { "alert" } else { "warning" }
    }

    fn summaries(&self, strategy: &Value) -> Vec<Value> {
        let all = self.all();
        let any = |filters: &[Filter]| !self.pick(&all, filters).is_empty();
        let summary = |name: &str, path: &str| json!({"type": "home-summary", "summary": name, "tap_action": go(path)});
        let build = |key: &str| match key {
            "light" => (self.has_page(key) && any(LIGHT)).then(|| summary(key, "/light")),
            "climate" => {
                let measured = |a: &Value| self.there(&a["temperature_entity_id"]).or_else(|| self.there(&a["humidity_entity_id"])).is_some();
                (self.has_page(key) && (self.areas.iter().any(measured) || any(CLIMATE))).then(|| summary(key, "/climate"))
            }
            "security" => (self.has_page(key) && any(SECURITY)).then(|| {
                let mut card = summary(key, "/security");
                if items(&strategy["alert_entities"]).next().is_some() {
                    card["alert_entities"] = strategy["alert_entities"].clone();
                }
                card
            }),
            "media_players" => any(MEDIA).then(|| summary(key, "media-players")),
            "maintenance" => (self.has_page(key) && any(MAINTENANCE)).then(|| summary(key, "/maintenance")),
            "weather" => {
                let first = self.pick(&all, &[main(&["weather"])]).into_iter().min()?;
                Some(json!({"type": "tile", "entity": first, "name": self.text("home.weather"), "state_content": ["temperature", "state"]}))
            }
            _ => (self.has_page("energy") && self.has_grid()).then(|| summary("energy", "/energy")),
        };
        let mut out = vec![
            json!({"type": "repairs", "hide_empty": true, "tap_action": go("/config/repairs")}),
            json!({"type": "updates", "hide_empty": true, "tap_action": go("/config/updates")}),
            json!({"type": "discovered-devices", "hide_empty": true}),
        ];
        let mut seen: HashSet<&str> = HashSet::new();
        for item in items(&strategy["shortcuts"]) {
            if item["type"] != "summary" {
                let label = json!({"label": item["label"], "icon": item["icon"], "color": item["color"]});
                out.push(with(json!({"type": "shortcut", "tap_action": go(item["path"].as_str().unwrap_or(""))}), label));
            } else if let Some(key) = SHORTCUTS.iter().find(|k| item["key"] == **k)
                && seen.insert(key)
                && item["hidden"] != true
            {
                out.extend(build(key));
            }
        }
        out.extend(SHORTCUTS.iter().filter(|key| !seen.contains(*key)).filter_map(|key| build(key)));
        out
    }

    fn has_grid(&self) -> bool {
        // Older versions have a list of meters.
        let measured = |s: &Value| text(&s["stat_energy_from"]).is_some() || items(&s["flow_from"]).any(|f| text(&f["stat_energy_from"]).is_some());
        items(&self.answer("energy")["energy_sources"]).any(|s| s["type"] == "grid" && measured(s))
    }

    /// The entities that are used most at this time of the day, and whether there are any.
    fn often_used(&self, strategy: &Value) -> (Value, bool) {
        let mut cards = vec![];
        if strategy["heading"].is_object() {
            cards.push(strategy["heading"].clone());
        } else if let Some(title) = text(&strategy["title"]) {
            cards.push(json!({"type": "heading", "heading": title, "icon": strategy["icon"], "visibility": strategy["title_visibilty"]}));
        }
        let limit = strategy["limit"].as_u64().unwrap_or(8) as usize;
        let mut list: Vec<&str> = ids(&strategy["include_entities"]).into_iter().filter(|id| self.index.contains_key(*id)).collect();
        let own = list.len();
        let mut used: usize = list.iter().map(|id| size(id)).sum();
        let left_out = ids(&strategy["exclude_entities"]);
        let predicts = self.runs("usage_prediction");
        for id in ids(&self.answer("usage")["entities"]).into_iter().filter(|_| predicts) {
            let fits = self.get(id).is_some_and(|t| !t.hidden) && !left_out.contains(&id) && !list[..own].contains(&id);
            if fits && used + size(id) <= limit {
                used += size(id);
                list.push(id);
            }
        }
        if list.is_empty() {
            let why = if predicts { self.text("home.usage_empty") } else { self.text("home.usage_missing") };
            cards.push(json!({"type": "markdown", "content": why}));
        }
        cards.extend(list.iter().map(|id| self.favorite(id)));
        let hide = list.is_empty() && strategy["hide_empty"] == true;
        (json!({"type": "grid", "cards": cards, "disabled": hide}), !list.is_empty())
    }

    fn badges(&self, area: &Value) -> Vec<Value> {
        [("temperature_entity_id", "red"), ("humidity_entity_id", "indigo")]
            .into_iter()
            .filter_map(|(key, color)| Some(json!({"type": "entity", "entity": text(&area[key])?, "color": color})))
            .collect()
    }

    /// Buttons that show whether a light of the area is on, and switch all of them.
    fn switches(&self, area: &Value, lights: &[&str], narrow: bool) -> Value {
        let on = json!({"condition": "or", "conditions": lights.iter().map(|id| json!({"condition": "state", "entity": id, "state": "on"})).collect::<Vec<_>>()});
        let button = |lit: bool| {
            let mut visibility = if narrow { vec![wide(false)] } else { vec![] };
            visibility.push(if lit { on.clone() } else { json!({"condition": "not", "conditions": [on]}) });
            json!({
                "type": "button", "icon": "mdi:power", "text": if lit { self.text("home.on") } else { self.text("home.off") },
                "color": if lit { json!("orange") } else { Value::Null }, "visibility": visibility,
                "tap_action": {
                    "action": "perform-action", "perform_action": if lit { "light.turn_off" } else { "light.turn_on" },
                    "target": {"area_id": area["area_id"]},
                },
            })
        };
        json!([button(false), button(true)])
    }

    fn home_area(&self, id: &str) -> Value {
        let Some(area) = self.area_by_id(id) else { return self.blank(&Value::Null) };
        let all = self.in_area(&self.all(), Some(id));
        let mut sections = vec![];
        let mut used: HashSet<&str> = HashSet::new();
        let groups = [
            ("panel.light", "mdi:lamps", LIGHT, "light"),
            ("panel.climate", "mdi:home-thermometer", CLIMATE, "climate"),
            ("panel.security", "mdi:security", SECURITY, "security"),
            ("summary.media_players", "mdi:multimedia", MEDIA, "media-players"),
        ];
        for (name, icon, filters, page) in groups {
            let list = self.pick(&all, filters);
            used.extend(&list);
            if list.is_empty() {
                continue;
            }
            let mut head = json!({"type": "heading", "heading": self.text(name), "icon": icon});
            if page == "media-players" {
                head["tap_action"] = go(page);
            } else if self.has_page(page) {
                head["tap_action"] = go(format!("/{page}"));
            }
            if page == "light" {
                head["badges"] = self.switches(area, &list, false);
            }
            sections.push(json!({"type": "grid", "cards": std::iter::once(head).chain(self.tiles(&list, true)).collect::<Vec<_>>()}));
        }
        let mut titled = |name: &'static str, icon: &str, domain: &'static [&'static str]| {
            let list = self.pick(&all, &[main(domain)]);
            used.extend(&list);
            let head = json!({"type": "heading", "heading": self.text(name), "icon": icon});
            (!list.is_empty()).then(|| json!({"type": "grid", "cards": std::iter::once(head).chain(self.tiles(&list, true)).collect::<Vec<_>>()}))
        };
        sections.extend(titled("home.scenes", "mdi:palette", &["scene"]));
        let automations = titled("home.automations", "mdi:robot", &["automation"]);

        let rest: Vec<&str> = all.iter().copied().filter(|id| !used.contains(id)).collect();
        let mut devices = grouped(&rest, |id| self.get(id)?.device.as_deref());
        devices.push(("", rest.iter().copied().filter(|id| self.get(id).is_some_and(|t| t.device.is_none())).collect()));
        let mut by_device = vec![];
        for (device, list) in devices {
            const BATTERY: &[Filter] = &[Filter { domains: &["sensor"], classes: &["battery"], category: None }];
            let batteries = self.pick(&list, BATTERY);
            let shown: Vec<&str> = list.into_iter().filter(|id| !batteries.contains(id) && self.is_main(id)).collect();
            if shown.is_empty() {
                continue;
            }
            let name = match self.devices.get(device) {
                Some(device) => device_name(device).unwrap_or_else(|| self.text("home.unnamed_device").into()),
                None => self.text("home.others").into(),
            };
            let badges: Vec<Value> =
                batteries.iter().take(1).map(|id| json!({"type": "entity", "entity": id, "tap_action": {"action": "more-info"}})).collect();
            let mut cards = vec![json!({"type": "heading", "heading": name, "badges": badges})];
            cards.extend(shown.iter().map(|id| with(self.tile(id, true), json!({"name": self.short_name(id)}))));
            by_device.push(json!({"type": "grid", "cards": cards}));
        }
        if !by_device.is_empty() {
            sections.push(json!({"type": "grid", "column_span": 3, "cards": [heading("", "subtitle")]}));
            sections.extend(by_device);
        }
        sections.extend(automations);
        if sections.is_empty() {
            return self.blank(area);
        }
        columns(sections, self.badges(area))
    }

    fn blank(&self, area: &Value) -> Value {
        let icon = text(&area["icon"]).unwrap_or_else(|| "mdi:shape-square-rounded-plus".into());
        empty(&icon, self.text("home.area_empty_title"), self.text("home.area_empty_content"))
    }

    fn other_devices(&self) -> Value {
        let sections: Vec<Value> = grouped(&self.without_area(), |id| self.get(id)?.device.as_deref())
            .into_iter()
            .map(|(device, list)| {
                let name = device_name(&self.devices[device]).unwrap_or_else(|| self.text("home.unnamed_device").into());
                let rows: Vec<Value> = list.iter().map(|id| json!({"entity": id, "name": self.short_name(id)})).collect();
                json!({"type": "grid", "cards": [
                    {"type": "heading", "heading": name, "tap_action": {"action": "none"}}, {"type": "entities", "entities": rows},
                ]})
            })
            .collect();
        if sections.is_empty() {
            return empty("mdi:check-all", self.text("home.organized_title"), self.text("home.organized_content"));
        }
        columns(sections, vec![])
    }

    // The pages that the summaries lead to.

    /// Sections for the floors, with a small heading for each area. `heads` are the titles of areas
    /// without a floor, and of entities without an area if there are others and if there are none.
    /// `badges` are those of the heading of an area.
    fn by_area(
        &self,
        list: &[&str],
        heads: (&'static str, &'static str, &'static str),
        path: &str,
        badges: &dyn Fn(&Value, &[&str]) -> Value,
        cards: &dyn Fn(Option<&Value>, &[&str]) -> Vec<Value>,
    ) -> Value {
        let by_floor = self.by_floor();
        let many = by_floor.len() > 1;
        let mut sections = vec![];
        for (floor, areas) in by_floor {
            let title = match floor {
                _ if !many => self.text("home.areas"),
                Some(floor) => floor["name"].as_str().unwrap_or(""),
                None => self.text(heads.0),
            };
            let mut out = vec![json!({"type": "heading", "heading": title, "icon": floor.map(floor_icon)})];
            for area in areas {
                let id = area["area_id"].as_str().unwrap_or("");
                let there = self.in_area(list, Some(id));
                let own = cards(Some(area), &there);
                if own.is_empty() {
                    continue;
                }
                let mut head = heading(area["name"].as_str().unwrap_or(id), "subtitle");
                if !path.starts_with('/') || self.has_page("home") {
                    head["tap_action"] = go(format!("{path}{id}"));
                }
                head["badges"] = badges(area, &there);
                out.push(head);
                out.extend(own);
            }
            if out.len() > 1 {
                sections.push(json!({"type": "grid", "column_span": 2, "cards": out}));
            }
        }
        let rest = cards(None, &self.in_area(list, None));
        if !rest.is_empty() {
            let title = self.text(if sections.is_empty() { heads.2 } else { heads.1 });
            let cards: Vec<Value> = std::iter::once(json!({"type": "heading", "heading": title})).chain(rest).collect();
            sections.push(json!({"type": "grid", "column_span": 2, "cards": cards}));
        }
        json!({"type": "sections", "max_columns": 2, "sections": sections})
    }

    fn lights(&self) -> Value {
        let heads = ("home.other_areas", "home.other_lights", "home.lights");
        let view = self.by_area(&self.pick(&self.all(), LIGHT), heads, "/home/areas-", &|area, list| self.switches(area, list, true), &|area, list| {
            if area.is_none() || list.is_empty() {
                return self.tiles(list, false);
            }
            let sized = |card: Value| with(card, json!({"visibility": [wide(true)], "grid_options": {"columns": 6, "rows": 1}}));
            let mut out = vec![sized(json!({"type": "toggle-group", "color": "amber", "entities": list}))];
            for (i, card) in self.tiles(list, false).into_iter().enumerate() {
                // An empty place below the button for all lights.
                if i % 3 == 0 && i > 0 {
                    out.push(sized(json!({"type": "vertical-stack", "cards": []})));
                }
                out.push(card);
            }
            out
        });
        with(view, json!({"title": self.text("panel.light")}))
    }

    fn climate(&self) -> Value {
        let class = |name: &str, fallback: &str| {
            text(&self.answer("classes")["resources"][format!("component.sensor.entity_component.{name}.name")]).unwrap_or_else(|| fallback.into())
        };
        let heads = ("home.other_areas", "home.other_devices", "home.devices");
        let view = self.by_area(&self.pick(&self.all(), CLIMATE), heads, "/home/areas-", &|_, _| Value::Null, &|area, list| {
            let trend = |id: &str, name: String| json!({"type": "tile", "entity": id, "name": name, "features": [{"type": "trend-graph"}]});
            let sensor = |key: &str| self.there(&area?[key]);
            let (warm, wet) = (sensor("temperature_entity_id"), sensor("humidity_entity_id"));
            let mut out = vec![];
            out.extend(warm.as_ref().map(|id| trend(id, class("temperature", "Temperature"))));
            out.extend(wet.as_ref().map(|id| trend(id, class("humidity", "Humidity"))));
            out.extend(self.tiles(list, true));
            out
        });
        with(view, json!({"title": self.text("panel.climate")}))
    }

    fn security(&self, strategy: &Value) -> Value {
        let own = with(self.answer("security")["value"].clone(), strategy.clone());
        let own = if own.is_object() { own } else { strategy.clone() };
        let all = self.all();
        let list = self.pick(&all, SECURITY);
        let heads = ("home.other_areas", "home.other_devices", "home.devices");
        let mut view = self.by_area(&list, heads, "/home/areas-", &|_, _| Value::Null, &|_, list| self.tiles(list, false));
        let favorites: Vec<&str> = ids(&own["favorite_entities"]).into_iter().filter(|id| list.contains(id)).collect();
        if let (false, Some(sections)) = (favorites.is_empty(), view["sections"].as_array_mut()) {
            let head = heading(self.text("home.favorites"), "title");
            let cards: Vec<Value> = std::iter::once(head).chain(favorites.iter().map(|id| self.favorite(id))).collect();
            sections.insert(0, json!({"type": "grid", "column_span": 2, "cards": cards}));
        }
        let alerts: Vec<Value> = items(&own["alert_entities"])
            .filter_map(|alert| Some((alert, alert["entity"].as_str().filter(|id| WARNS.contains(&domain(id)))?)))
            .map(|(alert, id)| {
                let color = if self.severity(alert) == "alert" { "red" } else { "amber" };
                json!({"type": "alert", "entity": id, "alert_color": color, "visibility": alert_visibility(id), "grid_options": {"columns": 12}})
            })
            .collect();
        let active = json!([{"condition": "or", "conditions": alerts.iter().map(|a| json!({"condition": "and", "conditions": a["visibility"]})).collect::<Vec<_>>()}]);
        let mut side = vec![];
        if !alerts.is_empty() {
            let cards: Vec<Value> = std::iter::once(heading(self.text("home.active_alerts"), "title")).chain(alerts).collect();
            side.push(json!({"type": "grid", "visibility": active, "cards": cards}));
        }
        let watched: Vec<&str> = list.iter().copied().chain(all.into_iter().filter(|id| domain(id) == "person")).collect();
        let logs = self.runs("logbook") && !watched.is_empty();
        if logs {
            side.push(json!({"type": "grid", "cards": [
                heading(self.text("home.activity"), "title"),
                {"type": "logbook", "target": {"entity_id": watched}, "hours_to_show": 24, "grid_options": {"columns": 12}},
            ]}));
        }
        if !side.is_empty() {
            view["sidebar"] = json!({"sections": side, "content_label": self.text("home.devices"), "sidebar_label": self.text("home.activity")});
            if !logs {
                view["sidebar"]["visibility"] = active;
            }
        }
        with(view, json!({"max_columns": 3, "title": self.text("panel.security")}))
    }

    fn maintenance(&self) -> Value {
        let heads = ("home.other_devices", "home.other_devices", "home.devices");
        let tile = |id: &&str| {
            let thing = self.get(id);
            let device = thing.and_then(|t| device_name(self.devices.get(t.device.as_ref()?)?));
            let problem = thing.is_some_and(|t| t.entity.attr_str("device_class") == Some("problem"));
            let short = self.short_name(id);
            let name = match device {
                Some(device) if problem && device != short => format!("{device} {short}"),
                Some(device) => device,
                None => short,
            };
            json!({"type": "tile", "entity": id, "name": name})
        };
        let view = self.by_area(&self.pick(&self.all(), MAINTENANCE), heads, "/home/areas-", &|_, _| Value::Null, &|_, list| list.iter().map(tile).collect());
        with(view, json!({"title": self.text("panel.maintenance")}))
    }

    // The dashboard with areas.

    fn chosen_areas(&self, strategy: &Value) -> Vec<&Value> {
        let hidden = ids(&strategy["areas_display"]["hidden"]);
        let mut out: Vec<&Value> = self.areas.iter().filter(|a| !hidden.contains(&a["area_id"].as_str().unwrap_or(""))).collect();
        sort_by_order(&mut out, &strategy["areas_display"]["order"], |a| a["area_id"].as_str().unwrap_or(""));
        out
    }

    fn areas_overview(&self, strategy: &Value) -> Value {
        let areas = self.chosen_areas(strategy);
        let mut floors: Vec<&Value> = self.floors.iter().collect();
        sort_by_order(&mut floors, &strategy["floors_display"]["order"], |f| f["floor_id"].as_str().unwrap_or(""));
        let on = |floor: Option<&str>| areas.iter().copied().filter(|a| a["floor_id"].as_str().filter(|f| !f.is_empty()) == floor).collect::<Vec<_>>();
        let mut groups: Vec<(Option<&Value>, Vec<&Value>)> = floors.iter().map(|f| (Some(*f), on(f["floor_id"].as_str()))).collect();
        groups.push((None, on(None)));
        groups.retain(|(_, areas)| !areas.is_empty());
        let single = groups.len() == 1;
        let card = |area: &Value| {
            let id = area["area_id"].as_str().unwrap_or("");
            let own = &strategy["areas_options"][id];
            let hidden: Vec<&str> = own["groups_options"].as_object().into_iter().flat_map(|g| g.values()).flat_map(|g| ids(&g["hidden"])).collect();
            let there: Vec<&str> = self.in_area(&self.all(), Some(id)).into_iter().filter(|e| !hidden.contains(e) && self.is_main(e)).collect();
            let mut controls: Vec<String> = ["light", "fan"].into_iter().filter(|d| there.iter().any(|e| domain(e) == *d)).map(str::to_string).collect();
            let covers = |class: &&str| {
                there.iter().filter(|e| domain(e) == "cover").any(|e| self.get(e).is_some_and(|t| t.entity.attr_str("device_class") == Some(class)))
            };
            controls.extend(COVERS.iter().filter(|c| covers(c)).map(|c| format!("cover-{c}")));
            let sensors: Vec<&str> =
                ["temperature", "humidity"].into_iter().filter(|s| text(&area[format!("{s}_entity_id")]).is_some()).collect();
            let large = own["card_size"] == "large";
            let features = if controls.is_empty() { json!([]) } else { json!([{"type": "area-controls", "controls": controls}]) };
            json!({
                "type": "area", "area": id, "display_type": if large { "camera" } else { "compact" }, "sensor_classes": sensors,
                "exclude_entities": hidden, "features": features, "features_position": "inline", "navigation_path": format!("areas-{id}"),
                "grid_options": {"rows": if large { 4 } else { 1 }, "columns": 12},
            })
        };
        let sections: Vec<Value> = groups
            .iter()
            .map(|(floor, areas)| {
                let title = match floor {
                    Some(floor) => floor["name"].as_str().unwrap_or(""),
                    None if single => self.text("home.areas"),
                    None => self.text("home.other_areas"),
                };
                let head = with(heading(title, "title"), json!({"icon": floor.map_or_else(|| "mdi:home".into(), floor_icon)}));
                json!({"type": "grid", "cards": std::iter::once(head).chain(areas.iter().map(|a| card(a))).collect::<Vec<_>>()})
            })
            .collect();
        json!({"type": "sections", "max_columns": 3, "sections": sections})
    }

    fn area(&self, strategy: &Value) -> Value {
        const GROUPS: [(&str, &str, &str, &[Filter]); 7] = [
            ("lights", "areas.lights", "mdi:lamps", LIGHT),
            ("covers", "areas.covers", "mdi:blinds-horizontal", &[main(&["cover"]), classes(&["binary_sensor"], &["door", "garage_door", "window"])]),
            ("climate", "areas.climate", "mdi:home-thermometer", &[main(&["climate"]), main(&["humidifier"]), main(&["water_heater"]), main(&["fan"])]),
            ("media_players", "areas.media_players", "mdi:multimedia", MEDIA),
            ("security", "areas.security", "mdi:security", &[main(&["alarm_control_panel"]), main(&["lock"]), main(&["camera"])]),
            ("actions", "areas.actions", "mdi:robot", &[main(&["script", "scene"]), main(&["automation"])]),
            (
                "others",
                "areas.others",
                "mdi:shape",
                &[
                    main(&["vacuum"]),
                    main(&["lawn_mower"]),
                    main(&["valve"]),
                    main(&["switch", "button", "input_boolean", "input_button"]),
                    main(&["select", "number", "input_select", "input_number", "counter", "timer", "timer_list"]),
                ],
            ),
        ];
        let id = strategy["area"].as_str().unwrap_or("");
        let Some(area) = self.area_by_id(id) else { return self.blank(&Value::Null) };
        let all = self.in_area(&self.all(), Some(id));
        let mut sections = vec![];
        for (group, name, icon, filters) in GROUPS {
            let own = &strategy["groups_options"][group];
            let hidden = ids(&own["hidden"]);
            let mut list = self.pick(&all, filters);
            list.retain(|id| !hidden.contains(id));
            sort_by_order(&mut list, &own["order"], |id| id);
            if !list.is_empty() {
                let head = json!({"type": "heading", "heading": self.text(name), "icon": icon});
                sections.push(json!({"type": "grid", "cards": std::iter::once(head).chain(self.tiles(&list, true)).collect::<Vec<_>>()}));
            }
        }
        columns(sections, self.badges(area))
    }

    // The older overview with all entities.

    fn all_entities(&self, strategy: &Value) -> Value {
        let shown = |t: &&Thing| {
            !LEFT_OUT.contains(&t.entity.domain()) && !t.hidden && t.category.is_none() && !matches!(t.platform.as_str(), "backup" | "mobile_app")
        };
        let list: Vec<&str> = self.things.iter().filter(shown).map(|t| t.entity.id.as_str()).collect();
        let mut cards = vec![];
        let mut areas: Vec<&Value> = self.areas.iter().collect();
        sort_by_order(&mut areas, &strategy["areas"]["order"], |a| a["area_id"].as_str().unwrap_or(""));
        let hidden = ids(&strategy["areas"]["hidden"]);
        for area in areas {
            let id = area["area_id"].as_str().unwrap_or("");
            if !hidden.contains(&id) {
                cards.extend(self.cards_of(&self.in_area(&list, Some(id)), area["name"].as_str().unwrap_or(id), false));
            }
        }
        let mut rest = if strategy["hide_entities_without_area"] == true { vec![] } else { self.in_area(&list, None) };
        let mut devices = grouped(&rest, |id| self.get(id)?.device.as_deref());
        devices.retain(|(_, list)| list.len() > 1);
        let of_devices: HashSet<&str> = devices.iter().flat_map(|(_, list)| list.iter().copied()).collect();
        rest.retain(|id| !of_devices.contains(id));

        let mut groups: Vec<&Thing> = rest.iter().filter(|id| domain(id) == "group").filter_map(|id| self.get(id)).collect();
        groups.sort_by(|a, b| a.entity.attr_f64("order").partial_cmp(&b.entity.attr_f64("order")).unwrap_or(std::cmp::Ordering::Equal));
        let none = Value::Null;
        let mut members: HashSet<&str> = HashSet::new();
        for group in &groups {
            let own = ids(group.entity.attr("entity_id").unwrap_or(&none));
            cards.extend(self.cards_of(&own, &format::name(&group.entity, &Value::Null), false));
            members.extend(own);
        }
        rest.retain(|id| domain(id) != "group" && !members.contains(id));
        if self.has_grid() && strategy["hide_energy"] != true {
            cards.push(json!({"type": "energy-distribution", "title": self.text("home.energy_today"), "link_dashboard": true}));
        }

        let persons: Vec<&str> = rest.iter().copied().filter(|id| domain(id) == "person").collect();
        let picture = |id: &&str| self.get(id).is_some_and(|t| t.entity.attr_str("entity_picture").is_some());
        // Those without a picture have their initials there, which only a browser draws.
        let (seen, plain): (Vec<&str>, Vec<&str>) = if persons.len() == 1 { (vec![], persons) } else { persons.into_iter().partition(picture) };
        if !seen.is_empty() {
            let pictures: Vec<Value> =
                seen.iter().map(|id| json!({"type": "picture-entity", "entity": id, "aspect_ratio": "1", "show_name": false})).collect();
            cards.push(json!({"type": "grid", "square": true, "columns": 3, "cards": pictures}));
        }
        if !plain.is_empty() {
            cards.push(json!({"type": "entities", "entities": plain}));
        }
        let mut kinds: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for id in rest.iter().copied().filter(|id| domain(id) != "person") {
            kinds.entry(if HELPERS.contains(&domain(id)) { "" } else { domain(id) }).or_default().push(id);
        }
        let titles = &self.answer("titles")["resources"];
        let title = |kind: &str| match kind {
            "" => self.text("home.helpers").to_string(),
            kind => text(&titles[format!("component.{kind}.title")]).unwrap_or_else(|| kind.into()),
        };
        let mut kinds: Vec<(String, Vec<&str>)> = kinds.into_iter().map(|(kind, list)| (title(kind), list)).collect();
        kinds.sort_by(|a, b| attributes::compare(&a.0, &b.0));
        for (title, mut list) in kinds {
            list.sort_by(|a, b| attributes::compare(&self.full_name(a), &self.full_name(b)));
            cards.extend(self.cards_of(&list, &title, false));
        }

        let name = |id: &str| device_name(&self.devices[id]).unwrap_or_else(|| self.text("home.unnamed_device").into());
        let mut devices: Vec<(String, Vec<&str>)> = devices.into_iter().map(|(id, list)| (name(id), list)).collect();
        devices.sort_by(|a, b| attributes::compare(&a.0, &b.0));
        for (title, list) in devices {
            cards.extend(self.cards_of(&list, &title, true));
        }
        if cards.is_empty() {
            return empty("mdi:home-assistant", self.text("home.welcome_title"), self.text("home.welcome_content"));
        }
        json!({"path": "default_view", "title": "Home", "cards": cards})
    }

    fn full_name(&self, id: &str) -> String {
        self.get(id).map_or_else(|| id.into(), |t| format::name(&t.entity, &Value::Null))
    }

    /// One card for most of the entities, and an own one for each of the others.
    fn cards_of(&self, list: &[&str], title: &str, short: bool) -> Vec<Value> {
        let mut cards = vec![];
        let (mut rows, mut buttons): (Vec<&str>, Vec<&str>) = (vec![], vec![]);
        for id in list {
            cards.push(match domain(id) {
                "alarm_control_panel" => json!({"type": "alarm-panel", "entity": id}),
                "camera" => json!({"type": "picture-entity", "entity": id}),
                "image" => json!({"type": "picture", "image_entity": id}),
                "climate" => {
                    let modes = self.get(id).and_then(|t| t.entity.attr("hvac_modes")).cloned().unwrap_or_default();
                    let mut card = json!({"type": "thermostat", "entity": id});
                    if items(&modes).count() > 1 {
                        card["features"] = json!([{"type": "climate-hvac-modes", "hvac_modes": modes}]);
                    }
                    card
                }
                "humidifier" => json!({"type": "humidifier", "entity": id, "features": [{"type": "humidifier-toggle"}]}),
                "media_player" => json!({"type": "media-control", "entity": id}),
                "plant" => json!({"type": "plant-status", "entity": id}),
                "weather" => json!({"type": "weather-forecast", "entity": id, "show_forecast": false}),
                "scene" | "script" => {
                    buttons.push(id);
                    continue;
                }
                _ => {
                    rows.push(id);
                    continue;
                }
            });
        }
        let name = |id: &str| if short { self.short_name(id) } else { self.full_name(id) };
        if rows.is_empty() {
            rows.append(&mut buttons);
        }
        rows.sort_by(|a, b| {
            let sensor = |id: &str| SENSORS.contains(&domain(id));
            sensor(a).cmp(&sensor(b)).then_with(|| attributes::compare(&name(a), &name(b)))
        });
        if !rows.is_empty() {
            let rows: Vec<Value> = rows.iter().map(|id| if short { json!({"entity": id, "name": name(id)}) } else { json!(id) }).collect();
            let mut card = json!({"type": "entities", "title": title, "entities": rows});
            if !buttons.is_empty() {
                let buttons: Vec<Value> = buttons.iter().map(|id| json!({"entity": id, "show_icon": true, "show_name": true})).collect();
                card["footer"] = json!({"type": "buttons", "entities": buttons});
            }
            cards.insert(0, card);
        }
        if cards.len() < 2 { cards } else { vec![json!({"type": "grid", "square": false, "columns": 1, "cards": cards})] }
    }
}

/// Older configurations have everything below `options`.
fn options(strategy: &Value) -> Value {
    match (strategy.as_object().map(Map::len), &strategy["options"]) {
        (Some(2), Value::Object(own)) => with(json!({"type": strategy["type"]}), Value::Object(own.clone())),
        _ => strategy.clone(),
    }
}

/// What was generated, with what the configuration says beside the strategy.
fn merged(made: Value, own: &Value) -> Value {
    let mut own = own.as_object().cloned().unwrap_or_default();
    own.remove("strategy");
    with(made, Value::Object(own))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn home(more: Value) -> Home {
        let state = |id: &str, more: Value| json!({"entity_id": id, "state": "on", "attributes": more});
        let mut answers = json!({
            "states": [
                state("light.a", json!({"supported_color_modes": ["brightness"], "friendly_name": "Lamp"})), state("light.b", json!({})),
                state("light.hidden", json!({})), state("sensor.warm", json!({"device_class": "temperature"})),
                state("switch.plug", json!({"friendly_name": "Tree Outlet"})), state("sensor.power", json!({"friendly_name": "Tree Power"})),
                state("sensor.battery", json!({"device_class": "battery"})), state("lock.door", json!({})), state("script.x", json!({})),
                state("binary_sensor.smoke", json!({"device_class": "smoke"})), state("camera.yard", json!({})), state("group.g", json!({"entity_id": ["light.b"]})),
            ],
            "entities": {"entity_categories": {"0": "config", "1": "diagnostic"}, "entities": [
                {"ei": "light.a", "ai": "kitchen"}, {"ei": "light.hidden", "ai": "kitchen", "hb": true}, {"ei": "sensor.warm", "di": "part"},
                {"ei": "switch.plug", "di": "tree"}, {"ei": "sensor.power", "di": "tree"}, {"ei": "sensor.battery", "di": "tree", "ec": 1},
                {"ei": "lock.door", "ai": "gone"}, {"ei": "camera.yard", "ai": "yard"}, {"ei": "script.x", "di": "tree"},
            ]},
            "devices": [{"id": "tree", "name": "Tree"}, {"id": "part", "parent_device_id": "whole"}, {"id": "whole", "area_id": "kitchen"}],
            "areas": [{"area_id": "kitchen", "name": "Kitchen", "floor_id": "f", "temperature_entity_id": "sensor.warm"}, {"area_id": "yard", "name": "Yard"}],
            "floors": [{"floor_id": "f", "name": "Ground", "level": 0}],
            "panels": {"home": {}, "light": {}},
            "config": {"state": "RUNNING", "components": ["usage_prediction"]},
            "usage": {"entities": ["light.hidden", "camera.yard", "light.a", "light.none"]},
        });
        answers = with(answers, more);
        let names = requests("en").into_iter().map(|(name, _)| (name, answers[name].take()));
        Home::new(names.collect(), "en")
    }

    fn made(home: &Home, strategy: &str) -> Value {
        home.expand(json!({"strategy": {"type": strategy}}))
    }

    fn view<'a>(config: &'a Value, path: &str) -> &'a Value {
        items(&config["views"]).find(|v| v["path"] == path).unwrap()
    }

    /// The headings and entities of all sections, in their order.
    fn outline(view: &Value) -> Vec<Vec<&str>> {
        items(&view["sections"])
            .map(|section| {
                items(&section["cards"])
                    .filter_map(|c| ["heading", "entity", "area", "summary"].into_iter().find_map(|k| c[k].as_str()))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn overview_has_favorites_floors_and_devices() {
        let config = made(&home(json!({})), "home");
        let paths: Vec<&str> = items(&config["views"]).filter_map(|v| v["path"].as_str()).collect();
        assert_eq!(paths, ["overview", "areas-kitchen", "areas-yard", "media-players", "other-devices"]);
        let overview = view(&config, "overview");
        assert_eq!(
            outline(overview),
            [vec!["Favorites", "camera.yard", "light.a"], vec!["Summaries", "light"], vec!["Ground", "kitchen"], vec!["Other areas", "yard", "zone.home"]]
        );
        assert_eq!(overview["sections"][0]["cards"][2]["state_content"], json!(["state", {"text": "Kitchen"}]));
        assert_eq!(overview["header"]["card"]["content"], "## Welcome {{ user }}");
        assert!(!needed(&config) && needed(&json!({"strategy": {"type": "home"}})) && needed(&page("light")));
        // Only the area of its own counts, or that of the device it belongs to.
        assert_eq!(outline(view(&config, "areas-kitchen")), [vec!["Lights", "light.a"], vec![""], vec!["Unnamed device", "sensor.warm"]]);
        let devices = view(&config, "other-devices");
        assert_eq!(devices["sections"][0]["cards"][0]["heading"], "Tree");
        assert_eq!(devices["sections"][0]["cards"][1]["entities"], json!([{"entity": "switch.plug", "name": "Outlet"}, {"entity": "sensor.power", "name": "Power"}]));
    }

    #[test]
    fn overview_follows_its_settings() {
        let own = json!({"value": {
            "favorite_entities": ["lock.door", "light.gone"], "hide_suggested_entities": true, "hide_welcome_message": true,
            "shortcuts": [{"type": "custom", "path": "/wall", "label": "Wall"}, {"type": "summary", "key": "light", "hidden": true}],
        }});
        let alerts = json!({"value": {"alert_entities": [{"entity": "binary_sensor.smoke"}, {"entity": "lock.door"}]}});
        let config = made(&home(json!({"home": own, "security": alerts})), "home");
        let overview = view(&config, "overview");
        assert!(overview["header"].is_null());
        let outline = outline(overview);
        assert_eq!(outline[..3], [vec!["alerts"], vec!["Favorites", "lock.door"], vec!["Summaries"]]);
        assert!(items(&overview["sidebar"]["sections"][0]["cards"]).any(|c| c["type"] == "shortcut" && c["label"] == "Wall"));
        // Smoke is dangerous, and an open lock is not.
        assert_eq!(overview["sections"][0]["cards"][0]["alert_entities"], json!([{"entity": "binary_sensor.smoke"}]));
    }

    #[test]
    fn an_empty_home_says_so() {
        let empty = Home::new(HashMap::new(), "en");
        assert_eq!(made(&empty, "home")["views"][0]["cards"][0]["type"], "empty-state");
        assert_eq!(made(&empty, "original-states")["views"][0]["cards"][0]["type"], "empty-state");
        for name in PAGES {
            assert!(empty.expand(page(name))["views"].is_array());
        }
    }

    #[test]
    fn pages_list_the_areas() {
        let home = home(json!({}));
        let lights = home.expand(page("light"));
        assert_eq!(outline(&lights["views"][0]), [["Ground", "Kitchen", "light.a"].to_vec(), vec!["Other lights", "light.b"]]);
        assert_eq!(lights["views"][0]["subview"], true);
        let climate = home.expand(page("climate"));
        assert_eq!(outline(&climate["views"][0]), [vec!["Ground", "Kitchen", "sensor.warm"]]);
        // Batteries count although they are diagnostics. The device names them.
        let maintenance = home.expand(page("maintenance"));
        assert_eq!(maintenance["views"][0]["sections"][0]["cards"][1]["name"], "Tree");
        // An area that is gone is none.
        let security = home.expand(page("security"));
        assert_eq!(outline(&security["views"][0]), [vec!["Other areas", "Yard", "camera.yard"], vec!["Other devices", "lock.door", "binary_sensor.smoke"]]);
    }

    #[test]
    fn older_dashboards_have_all_entities() {
        let home = home(json!({"titles": {"resources": {"component.lock.title": "Lock"}}}));
        let old = made(&home, "original-states");
        let titles: Vec<&str> = items(&old["views"][0]["cards"]).filter_map(|c| c["title"].as_str().or(c["cards"][0]["title"].as_str())).collect();
        assert_eq!(titles, ["Kitchen", "g", "binary_sensor", "Lock", "Tree"]);
        let areas = home.expand(json!({"strategy": {"type": "areas", "areas_display": {"hidden": ["yard"]}}}));
        assert_eq!(outline(&areas["views"][0]), [["Ground", "kitchen"]]);
        assert_eq!(areas["views"][0]["sections"][0]["cards"][1]["features"][0]["controls"], json!(["light"]));
        assert_eq!(outline(view(&areas, "areas-kitchen")), [["Lights", "light.a"]]);
    }

    /// Parts of a saved dashboard can be generated, too.
    #[test]
    fn expands_views_and_sections() {
        let config = home(json!({})).expand(json!({"views": [
            {"title": "Mine", "path": "x", "strategy": {"type": "home-area", "options": {"area": "yard"}}},
            {"sections": [{"column_span": 2, "strategy": {"type": "common-controls", "limit": 2}}, {"cards": []}]},
            {"strategy": {"type": "custom:x"}},
        ]}));
        assert_eq!((config["views"][0]["title"].as_str(), outline(&config["views"][0])), (Some("Mine"), vec![vec!["Security", "camera.yard"]]));
        // A camera needs the place of two.
        assert_eq!(outline(&config["views"][1])[0], ["camera.yard"]);
        assert_eq!(config["views"][1]["sections"][0]["column_span"], 2);
        assert_eq!(config["views"][2]["strategy"]["type"], "custom:x");
    }
}
