//! Entity states and the metadata needed to show them.

use crate::condition::Zones;
use crate::detail_rows::Typed;
use crate::script_choices::Source;
use crate::script_fields::{self, Candidate};
use crate::summaries::{self, Summaries};
use crate::timer_list::{self, ListedTimer};
use crate::locale::Locale;
use crate::links::Links;
use crate::logbook::{self, Entry};
use crate::targets::Targets;
use crate::areas::Area;
use crate::calendar::{self, Occasions, Shown};
use crate::chart_touch::Probe;
use crate::zoom::{Roam, Zoom};
use crate::energy::{Energy, Known, Picker, Range, Selection};
use crate::image_colors::Colors;
use crate::mini_graph_card;
use crate::pictures::{self, Place, Request};
use crate::statistic_card::{self, Figure};
use crate::statistics::{self, Statistics};
use crate::todo_card::{self, Drag, Task};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entity {
    pub id: String,
    pub state: String,
    pub attributes: Map<String, Value>,
    pub last_changed: f64,
    pub last_updated: f64,
}

impl Feed {
    /// The last day of one entity.
    pub fn logbook(entity: &str) -> Self {
        Feed::Logbook { entities: vec![entity.to_string()], hours: "24".into(), states: vec![] }
    }

    /// Whether this one has everything that the other one has.
    pub fn covers(&self, other: &Feed) -> bool {
        match (self, other) {
            (Feed::History { entities, hours }, Feed::History { entities: wanted, hours: time }) => {
                hours == time && wanted.iter().all(|id| entities.contains(id))
            }
            _ => self == other,
        }
    }
}

impl Entity {
    pub fn domain(&self) -> &str {
        domain(&self.id)
    }
    pub fn attr(&self, key: &str) -> Option<&Value> {
        self.attributes.get(key).filter(|v| !v.is_null())
    }
    pub fn attr_str(&self, key: &str) -> Option<&str> {
        self.attr(key)?.as_str()
    }
    pub fn attr_f64(&self, key: &str) -> Option<f64> {
        self.attr(key)?.as_f64()
    }
    pub fn is_missing_value(&self) -> bool {
        self.state == "unavailable" || self.state == "unknown"
    }
}

/// The text about an update, with important messages first.
fn release_notes(answer: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    // Older versions only send the text.
    let notes = if answer.is_string() { text(answer) } else { text(&answer["release_notes"]) };
    let messages = answer["messages"].as_array().into_iter().flatten().map(|m| text(&m["message"]));
    messages.chain([notes]).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
}

pub fn domain(id: &str) -> &str {
    id.split('.').next().unwrap_or("")
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    pub icon: Option<String>,
    pub platform: String,
    pub translation_key: Option<String>,
    pub precision: Option<usize>,
}

/// Data beside the entity states that some cards need.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Feed {
    Forecast { entity: String, kind: String },
    /// `hours` is a text so that the feed can be a key.
    History { entities: Vec<String>, hours: String },
    /// The history of one attribute, which can be a path such as "list.0.name".
    Attribute { entity: String, path: String, hours: String },
    /// `days` is a text for the same reason.
    Statistics { ids: Vec<String>, days: String, period: String, types: Vec<String>, unit: Option<String> },
    /// One number for a whole period, which is kept as JSON.
    Statistic { id: String, period: String },
    /// Events from `start` to `end`. Unlike the others, the card changes it.
    Calendar { entity: String, start: String, end: String },
    /// The energy of whole days, with the last one.
    Energy { start: String, end: String },
    /// The power of the sources in whole days.
    Power { start: String, end: String },
    /// The tasks of a to-do list.
    Todo { entity: String },
    /// What happened to entities. If there are `states`, only changes to them count.
    Logbook { entities: Vec<String>, hours: String, states: Vec<String> },
    /// The text of a markdown card, with the whole card as JSON.
    Template { card: String },
    /// The states of entities that the dashboard need not have, such as the members of a group.
    Members { entities: Vec<String> },
    /// What is new in an update.
    ReleaseNotes { entity: String },
    /// Whether the system makes backups before updates.
    BackupSettings,
    /// The settings of an entity, such as the presets of a timer.
    Entry { entity: String },
    /// What all scripts say about themselves.
    Scripts,
    /// Entities to choose from, by domain, or all of them.
    Candidates { domains: Vec<String> },
    /// Something else to choose from.
    Source(Source),
    /// Which scripts have fields.
    Forms,
    /// The entities of a device, an area, a floor or a label. `main` leaves out those for settings and diagnosis.
    Reach { kind: String, id: String, main: bool },
    /// The timers in a list of timers.
    Timers { entity: String },
    /// What needs to be repaired, only for administrators.
    Repairs,
    /// Devices that have been found, only for administrators.
    Discovered,
    /// Whether a visibility condition is met, which is kept as JSON.
    Condition { condition: String },
}

/// A recorded state. There can be many thousands, so it is small.
#[derive(Debug, Clone)]
pub struct Point {
    pub at: f64,
    pub state: Recorded,
    /// Only for entities whose graph shows attributes.
    pub attributes: Option<Box<Map<String, Value>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Recorded {
    Number(f64),
    /// Points with the same text share it.
    Text(Rc<str>),
}

impl Recorded {
    pub fn new(text: &str, before: Option<&Point>) -> Self {
        // A code such as "007" is no number.
        let code = text.len() > 1 && text.starts_with('0') && !text.starts_with("0.");
        match text.parse::<f64>() {
            Ok(number) if number.is_finite() && !code => Recorded::Number(number),
            _ => match before.map(|p| &p.state) {
                Some(Recorded::Text(last)) if **last == *text => Recorded::Text(last.clone()),
                _ => Recorded::Text(text.into()),
            },
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Recorded::Number(number) => Some(*number),
            Recorded::Text(_) => None,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Recorded::Number(number) => number.to_string(),
            Recorded::Text(text) => text.to_string(),
        }
    }
}

impl Point {
    pub fn attribute(&self, key: &str) -> Option<&Value> {
        self.attributes.as_ref()?.get(key)
    }
}

/// An image that has been loaded, or could not be loaded.
#[derive(Debug, Clone)]
pub struct Picture {
    pub request: Request,
    pub image: Option<slint::Image>,
    /// Width of the original in pixels.
    pub natural: u32,
    pub colors: Option<Colors>,
    /// Of a background.
    pub place: Place,
    pub at: f64,
    /// Whether a camera sends more of them.
    pub live: bool,
    /// Whether there is a web page instead of an image.
    pub page: bool,
}

/// A changed copy of an image.
#[derive(Debug)]
pub struct Filtered {
    /// Time of the original.
    at: f64,
    image: slint::Image,
    /// Whether the view needed it since the last cleaning.
    used: bool,
}

#[derive(Debug, Default)]
pub struct Store {
    /// Evaluated texts of markdown cards.
    pub templates: HashMap<String, String>,
    /// The answers to conditions, without those that are not known.
    pub conditions: HashMap<String, bool>,
    pub pictures: HashMap<String, Picture>,
    /// Images with a filter, by key and filter, with the time of the original.
    pub filtered: RefCell<HashMap<(String, String), Filtered>>,
    /// By entity and type, for example "daily".
    pub forecasts: HashMap<(String, String), Vec<Value>>,
    pub history: HashMap<Feed, HashMap<String, Vec<Point>>>,
    /// Newest first. `None` if Home Assistant has no logbook.
    pub logbook: HashMap<Feed, Option<Vec<Rc<Entry>>>>,
    /// Names of the users by their ID, once the logbook has been open.
    pub people: HashMap<String, String>,
    pub statistics: HashMap<Feed, Statistics>,
    pub figures: HashMap<Feed, Figure>,
    pub calendars: HashMap<Feed, Occasions>,
    /// What calendar cards show, once somebody has changed it.
    pub shown: HashMap<Rc<str>, Shown>,
    /// The energy of periods, or why it could not be loaded.
    pub energy: HashMap<Feed, Result<Energy, String>>,
    /// What the cards of a collection show until something new is there.
    pub energy_before: HashMap<String, Feed>,
    /// What has been selected for each collection.
    pub selections: HashMap<String, Selection>,
    /// The open calendar of a date selection.
    pub picker: Option<Picker>,
    /// The unit of money.
    pub currency: String,
    pub home_name: String,
    /// Whether lengths are in miles.
    pub imperial: bool,
    /// The tasks of to-do lists.
    pub tasks: HashMap<String, Vec<Rc<Task>>>,
    /// The to-do list cards whose tasks can be moved, and the task that is on its way.
    pub reordering: BTreeSet<Rc<str>>,
    pub drag: Option<Drag>,
    /// Whether a narrow screen shows the sidebar of the view instead of its sections.
    pub side: bool,
    /// What has been typed into alarm and to-do list cards.
    pub codes: HashMap<Rc<str>, String>,
    pub entities: HashMap<String, Entity>,
    pub registry: HashMap<String, Registry>,
    /// The entities of activity cards, once they are known.
    pub targets: Targets,
    /// The areas that the dashboard shows, once they are known.
    pub areas: Option<HashMap<String, Area>>,
    /// What shortcuts and alerts show about their targets.
    pub links: Links,
    /// Who is logged in, and whether this is an administrator.
    pub user: Option<String>,
    pub admin: bool,
    /// Which entities the summaries of the home count.
    pub summaries: Summaries,
    /// How many problems there are, once it is known.
    pub repairs: Option<usize>,
    /// The devices that have been found, once they are known.
    pub discovered: Option<BTreeSet<String>>,
    /// The timers of lists, once they are known.
    pub timers: HashMap<String, Vec<ListedTimer>>,
    /// Zones that location conditions ask for.
    pub zones: Zones,
    pub translations: HashMap<String, String>,
    pub component_icons: Value,
    pub entity_icons: Value,
    pub locale: Locale,
    pub temperature_unit: String,
    /// Settings of entities that features need, such as favourite positions.
    pub options: HashMap<String, Value>,
    /// Locks whose door button was pressed: whether it is done, and until when to show it.
    pub doors: HashMap<String, (bool, f64)>,
    /// Lights whose tile shows the saturation instead of the hue.
    pub expanded: BTreeSet<String>,
    /// Where a chart has been touched, to show its values there.
    pub probe: Option<Probe>,
    /// The parts of graphs that are shown, by chart.
    pub zooms: HashMap<Rc<str>, Zoom>,
    /// How drawings such as those of flows are enlarged, by chart.
    pub roams: HashMap<Rc<str>, Roam>,
    /// What is hidden in charts, by chart.
    pub hidden: HashMap<Rc<str>, BTreeSet<String>>,
    /// The slider that a light card shows, if it has several.
    pub controls: HashMap<String, u8>,
    /// What is new in updates whose details are open.
    pub notes: HashMap<String, String>,
    /// Whether there are backups before updates of Home Assistant and of apps.
    pub backups: Option<(bool, bool)>,
    /// Cameras without moving pictures, and when to try those again.
    pub stills: HashMap<String, f64>,
    /// The names of scripts as actions, by entity.
    pub unique_ids: HashMap<String, String>,
    /// For the window of a script: all scripts with their fields, and what can be chosen in those.
    pub scripts: Option<Value>,
    pub candidates: Option<Vec<Candidate>>,
    pub registries: HashMap<Source, Value>,
    /// What parts of a target contain, or nothing if Home Assistant cannot tell.
    pub reach: HashMap<Feed, Option<Vec<String>>>,
    /// Required fields of the scripts that have any, once it is known.
    pub forms: Option<HashMap<String, Vec<String>>>,
    /// What the next window with details already knows about the fields.
    pub given: Option<Value>,
    /// What has been changed in the window with the details.
    pub typed: Typed,
}

impl Store {
    /// A loaded image with a CSS filter applied.
    pub fn picture(&self, key: &str, filter: &str) -> Option<slint::Image> {
        let picture = self.pictures.get(key)?;
        let image = picture.image.as_ref()?;
        if filter.is_empty() {
            return Some(image.clone());
        }
        let id = (key.to_string(), filter.to_string());
        let mut cache = self.filtered.borrow_mut();
        if let Some(known) = cache.get_mut(&id).filter(|f| f.at == picture.at) {
            known.used = true;
            return Some(known.image.clone());
        }
        let result = pictures::filtered(image, filter)?;
        cache.insert(id, Filtered { at: picture.at, image: result.clone(), used: true });
        Some(result)
    }

    pub fn is_filtered(&self, key: &str) -> bool {
        self.filtered.borrow().keys().any(|(known, _)| known == key)
    }

    /// Those of other domains stay.
    pub fn add_component_icons(&mut self, icons: Value) {
        match (&mut self.component_icons, icons) {
            (Value::Object(known), Value::Object(icons)) => known.extend(icons),
            (known, icons) => *known = icons,
        }
    }

    /// Frees all images that the open view does not show.
    pub fn keep_pictures(&mut self, wanted: &[Request]) {
        self.pictures.retain(|key, _| wanted.iter().any(|w| w.key == *key));
        self.filtered.borrow_mut().retain(|_, f| std::mem::take(&mut f.used));
    }

    /// Starts with the English texts and icons of Home Assistant, so the first
    /// frame is readable before the server has sent its own.
    pub fn new(language: &str) -> Self {
        Self {
            translations: serde_json::from_str(include_str!("../assets/ha/en.json"))
                .expect("bundled translations"),
            component_icons: serde_json::from_str(include_str!("../assets/ha/icons.json"))
                .expect("bundled icons"),
            locale: Locale::new(language),
            temperature_unit: "°C".into(),
            ..Default::default()
        }
    }

    /// Recorded states for a feed. A filter card asks for those of all its
    /// entities, and then shows only some of them.
    pub fn history_of(&self, feed: &Feed) -> Option<&HashMap<String, Vec<Point>>> {
        self.history.get(feed).or_else(|| {
            self.history.iter().find(|(other, _)| other.covers(feed)).map(|(_, history)| history)
        })
    }

    /// The energy for a collection. That of the last period stays until the
    /// next one is there.
    pub fn energy_of(&self, key: &str, feed: &Feed) -> Known<'_> {
        let before = || self.energy.get(self.energy_before.get(key)?);
        match self.energy.get(feed).or_else(before) {
            None => Known::Loading,
            Some(Err(error)) => Known::Failed(error),
            Some(Ok(energy)) => Known::There(energy),
        }
    }

    /// Frees all energy that no card shows.
    pub fn keep_energy(&mut self, shown: &[(String, Feed)]) {
        self.energy_before.retain(|key, _| shown.iter().any(|s| s.0 == *key));
        for (key, feed) in shown {
            if self.energy.contains_key(feed) {
                self.energy_before.insert(key.clone(), feed.clone());
            }
        }
        let before = &self.energy_before;
        self.energy.retain(|feed, _| before.values().any(|f| f == feed));
    }

    pub fn get(&self, id: &str) -> Option<&Entity> {
        self.entities.get(id)
    }

    /// Apply one `subscribe_entities` event: `a` adds, `c` changes, `r` removes.
    /// Added states are objects keyed by entity ID with compressed field names.
    pub fn apply_states(&mut self, event: &Value) {
        if let Some(added) = event["a"].as_object() {
            for (id, raw) in added {
                let changed = raw["lc"].as_f64().unwrap_or_default();
                self.entities.insert(
                    id.clone(),
                    Entity {
                        id: id.clone(),
                        state: raw["s"].as_str().unwrap_or("unknown").to_string(),
                        attributes: raw["a"].as_object().cloned().unwrap_or_default(),
                        last_changed: changed,
                        // `lu` is only sent when it differs from `lc`.
                        last_updated: raw["lu"].as_f64().unwrap_or(changed),
                    },
                );
            }
        }
        if let Some(changed) = event["c"].as_object() {
            for (id, diff) in changed {
                let Some(entity) = self.entities.get_mut(id) else {
                    continue;
                };
                let plus = &diff["+"];
                if let Some(state) = plus["s"].as_str() {
                    entity.state = state.to_string();
                }
                if let Some(at) = plus["lc"].as_f64() {
                    entity.last_changed = at;
                    entity.last_updated = at;
                } else if let Some(at) = plus["lu"].as_f64() {
                    entity.last_updated = at;
                }
                if let Some(attributes) = plus["a"].as_object() {
                    for (key, value) in attributes {
                        entity.attributes.insert(key.clone(), value.clone());
                    }
                }
                for key in diff["-"]["a"].as_array().into_iter().flatten() {
                    if let Some(key) = key.as_str() {
                        entity.attributes.remove(key);
                    }
                }
            }
        }
        for id in event["r"].as_array().into_iter().flatten() {
            if let Some(id) = id.as_str() {
                self.entities.remove(id);
            }
        }
    }

    /// Apply an event of a forecast or history subscription.
    pub fn apply_feed(&mut self, feed: Feed, event: &Value, now: f64) {
        match &feed {
            Feed::Forecast { entity, kind } => {
                let list = event["forecast"].as_array().cloned().unwrap_or_default();
                self.forecasts.insert((entity.clone(), kind.clone()), list);
            }
            Feed::Calendar { entity, .. } => {
                let events = calendar::parse(entity, event);
                self.calendars.insert(feed, events);
            }
            Feed::Energy { start, end } | Feed::Power { start, end } => {
                let Some(range) = Range::parse(start, end) else { return };
                let result = event["error"].as_str().map_or_else(|| Ok(Energy::parse(range, event)), |e| Err(e.to_string()));
                // If loading it again fails, the last values stay.
                if result.is_ok() || !matches!(self.energy.get(&feed), Some(Ok(_))) {
                    self.energy.insert(feed, result);
                }
            }
            // If the list cannot be read, the last tasks stay.
            Feed::Logbook { hours, states, .. } => {
                let hours = hours.parse().unwrap_or(24.0);
                let list = logbook::merge(self.logbook.get_mut(&feed), event, now, hours, states);
                self.logbook.insert(feed, list);
            }
            Feed::Members { .. } => self.apply_states(event),
            Feed::ReleaseNotes { entity } => {
                self.notes.insert(entity.clone(), release_notes(event));
            }
            Feed::Entry { entity } => {
                let entry = &event[entity.as_str()];
                if let Some(id) = entry["unique_id"].as_str() {
                    self.unique_ids.insert(entity.clone(), id.into());
                }
                if entry.is_object() {
                    self.options.insert(entity.clone(), entry["options"].clone());
                }
            }
            Feed::Scripts => self.scripts = Some(event.clone()),
            Feed::Candidates { .. } => self.candidates = Some(script_fields::candidates(event)),
            Feed::Source(registry) => _ = self.registries.insert(*registry, if event.is_null() { serde_json::json!([]) } else { event.clone() }),
            Feed::Reach { .. } => _ = self.reach.insert(feed.clone(), serde_json::from_value(event.clone()).ok()),
            Feed::Forms => self.forms = Some(serde_json::from_value(event.clone()).unwrap_or_default()),
            Feed::Timers { entity } => timer_list::apply(&mut self.timers, entity, event),
            Feed::Repairs => self.repairs = event["count"].as_u64().map(|n| n as usize),
            Feed::Discovered => summaries::found_devices(&mut self.discovered, event),
            Feed::BackupSettings => {
                let wanted = |key: &str| event[key] == true;
                self.backups = Some((wanted("core_backup_before_update"), wanted("add_on_backup_before_update")));
            }
            Feed::Todo { entity } => {
                if event["items"].is_array() {
                    self.tasks.insert(entity.clone(), todo_card::parse(event));
                }
            }
            Feed::Template { card } => {
                let text = match &event["result"] {
                    // Without a result, the text is shown as it was written.
                    Value::Null => {
                        let card: Value = serde_json::from_str(card).unwrap_or_default();
                        card["content"].as_str().unwrap_or("").to_string()
                    }
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                self.templates.insert(card.clone(), text);
            }
            // A condition that is switched off by a template has the result null.
            Feed::Condition { condition } => {
                match event.get("result") {
                    Some(result) => self.conditions.insert(condition.clone(), *result != false),
                    None => self.conditions.remove(condition),
                };
            }
            Feed::Statistic { .. } => {
                self.figures.insert(feed, statistic_card::parse(event));
            }
            Feed::Statistics { ids, .. } => {
                // If loading them again fails, the last ones stay.
                if event["statistics"].is_object() || !self.statistics.contains_key(&feed) {
                    let statistics = statistics::parse(ids, event);
                    self.statistics.insert(feed, statistics);
                }
            }
            Feed::History { hours, .. } | Feed::Attribute { hours, .. } => {
                const KEEP: [&str; 9] = [
                    "temperature", "current_temperature", "target_temp_low", "target_temp_high", "hvac_action",
                    "humidity", "mode", "action", "current_humidity",
                ];
                let path = if let Feed::Attribute { path, .. } = &feed { Some(path.clone()) } else { None };
                let start = now - hours.parse::<f64>().unwrap_or(24.0) * 3600.0;
                let history = self.history.entry(feed).or_default();
                for (id, states) in event["states"].as_object().into_iter().flatten() {
                    let list = history.entry(id.clone()).or_default();
                    let attributes = path.is_none() && matches!(domain(id), "climate" | "water_heater" | "humidifier");
                    for raw in states.as_array().into_iter().flatten() {
                        let Some(updated) = raw["lu"].as_f64() else { continue };
                        let value = path.as_ref().map(|path| match mini_graph_card::attribute(&raw["a"], path) {
                            Value::String(text) => text,
                            other => other.to_string(),
                        });
                        let state = value.as_deref().or(raw["s"].as_str()).unwrap_or("unknown");
                        let point = Point {
                            // `lc` is only sent when it differs from `lu`.
                            at: if attributes || path.is_some() { updated } else { raw["lc"].as_f64().unwrap_or(updated) },
                            state: Recorded::new(state, list.last()),
                            attributes: raw["a"].as_object().filter(|_| attributes).map(|all| {
                                let kept = all.iter().filter(|(k, v)| KEEP.contains(&k.as_str()) && !v.is_null());
                                Box::new(kept.map(|(k, v)| (k.clone(), v.clone())).collect())
                            }),
                        };
                        list.push(point);
                    }
                    list.sort_by(|a, b| a.at.total_cmp(&b.at));
                    // One older state is still valid at the start of the window.
                    let old = list.iter().take_while(|p| p.at < start).count().saturating_sub(1);
                    list.drain(..old);
                    if list.capacity() > 2 * list.len() {
                        list.shrink_to_fit();
                    }
                }
            }
        }
    }

    /// Result of `config/entity_registry/list_for_display`.
    pub fn set_registry(&mut self, result: &Value, ids: &BTreeSet<String>) {
        let text = |v: &Value| v.as_str().map(str::to_string);
        let entries = result["entities"]
            .as_array()
            .into_iter()
            .flatten()
            // A home can have thousands of entities, a dashboard shows a few.
            .filter(|e| e["ei"].as_str().is_some_and(|id| ids.contains(id)))
            .filter_map(|e| {
                Some((
                    text(&e["ei"])?,
                    Registry {
                        icon: text(&e["ic"]),
                        platform: text(&e["pl"]).unwrap_or_default(),
                        translation_key: text(&e["tk"]),
                        precision: e["dp"].as_u64().map(|p| p as usize),
                    },
                ))
            });
        // Entries of entities that are found later come on their own.
        self.registry.extend(entries);
    }

    /// Keep only what the viewer shows; the full set is several times larger.
    pub fn add_translations(&mut self, result: &Value) {
        for (key, value) in result["resources"].as_object().into_iter().flatten() {
            if (key.contains(".state.")
                || key.ends_with(".unit_of_measurement")
                // Names of device classes and attributes.
                || key.ends_with(".name") && (key.contains(".entity_component.") || key.contains(".state_attributes.")))
                && let Some(text) = value.as_str()
            {
                self.translations.insert(key.clone(), text.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_grows_and_drops_old_states() {
        let mut store = Store::new("en");
        let feed = Feed::History { entities: vec!["sensor.a".into()], hours: "1".into() };
        let event = |list: Value| serde_json::json!({"states": {"sensor.a": list}});
        let first = event(serde_json::json!([{"s": "1", "lu": 100.0}, {"s": "2", "lu": 900.0, "lc": 800.0}, {"s": "3", "lu": 5000.0}]));
        store.apply_feed(feed.clone(), &first, 4000.0);
        store.apply_feed(feed.clone(), &event(serde_json::json!([{"s": "4", "lu": 6000.0}])), 6000.0);
        let list = &store.history[&feed]["sensor.a"];
        // The window starts at 2400. The state from 800 is still valid then.
        let states: Vec<(f64, f64)> = list.iter().map(|p| (p.at, p.state.number().unwrap())).collect();
        assert_eq!(states, [(800.0, 2.0), (5000.0, 3.0), (6000.0, 4.0)]);
        assert!(std::mem::size_of::<Point>() <= 40);
        // Texts are shared, and codes are no numbers.
        let on = Point { at: 0.0, state: Recorded::new("on", None), attributes: None };
        let Recorded::Text(again) = Recorded::new("on", Some(&on)) else { panic!() };
        assert_eq!(Rc::strong_count(&again), 2);
        assert_eq!(Recorded::new("007", None).text(), "007");
    }

    #[test]
    fn unused_images_are_freed() {
        let mut store = Store::new("en");
        let request = |key: &str| Request { key: key.into(), source: key.into(), width: 1, every: 0, colors: false, fit: None };
        for key in ["a", "b"] {
            let image = slint::Image::from_rgb8(slint::SharedPixelBuffer::new(2, 2));
            store.pictures.insert(key.into(), Picture { request: request(key), image: Some(image), natural: 2, colors: None, place: Place::default(), at: 1.0, live: false, page: false });
            store.picture(key, "invert(1)").unwrap();
        }
        store.keep_pictures(&[request("a"), request("b")]);
        assert_eq!((store.pictures.len(), store.filtered.borrow().len()), (2, 2));
        store.picture("a", "invert(1)").unwrap();
        store.keep_pictures(&[request("a")]);
        assert_eq!((store.pictures.len(), store.filtered.borrow().len()), (1, 1));
    }

    /// Messages recorded from Home Assistant 2026.12.3 with its demo integration.
    #[test]
    fn applies_recorded_home_assistant_events() {
        let capture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/ha-2026.12-events.json")).unwrap();
        let events: Vec<&Value> = capture["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["type"] == "event")
            .map(|m| &m["event"])
            .collect();
        let mut store = Store::new("en");

        store.apply_states(events[0]);
        assert_eq!(store.entities.len(), 3);
        assert_eq!(store.get("light.bed_light").unwrap().state, "off");

        store.apply_states(events[1]);
        let light = store.get("light.bed_light").unwrap();
        assert_eq!(light.state, "on");
        assert_eq!(light.attr_f64("brightness"), Some(180.0));
        assert_eq!(light.attr_str("friendly_name"), Some("Bed Light"));

        store.apply_states(events[2]);
        let light = store.get("light.bed_light").unwrap();
        assert_eq!(light.state, "off");
        assert_eq!(light.attr("brightness"), None);
    }

    #[test]
    fn removes_attributes_and_entities() {
        let mut store = Store::new("en");
        store.apply_states(&serde_json::json!({"a": {"light.a": {"s": "on", "a": {"x": 1, "y": 2}, "lc": 1.0}}}));
        store.apply_states(&serde_json::json!({"c": {"light.a": {"-": {"a": ["x"]}}}}));
        assert!(store.get("light.a").unwrap().attr("x").is_none());
        assert!(store.get("light.a").unwrap().attr("y").is_some());
        store.apply_states(&serde_json::json!({"r": ["light.a"]}));
        assert!(store.get("light.a").is_none());
    }
}
