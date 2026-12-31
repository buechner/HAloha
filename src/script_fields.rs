//! The fields of a script in the window with its details, and the controls of a group in it.
//!
//! Both use what there is for entities: every field gets an entity of its own, such as `input_number.=volume`,
//! and a group one of the domain of its members, such as `light.>group.lamps`. No real entity has these
//! signs in its name. Commands for them are caught before they are sent.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::canvas::{Align, Canvas, block, fit, rgb, text_width, wrap};
use crate::cards::{Actions, Builder};
use crate::client::Command;
use crate::day_picker::number;
use crate::date_row::PRECISE;
use crate::detail_rows::{common_domain, members};
use crate::dials::{DialSpec, Field as Changes};
use crate::features::{self, Choice, Press, Spot, call, detail_controls};
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::media_field;
use crate::picker::{Act, Picker, What};
use crate::script_choices;
use crate::target_field;
use crate::store::{Entity, Feed, Store, domain};
use crate::value_row::limits;
use serde_json::{Map, Value, json};
use slint::{Color, ModelRc, VecModel};
use std::collections::{BTreeMap, BTreeSet};

const FIELD: &str = ".=";
const GROUP: &str = ".>";

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const LINE: f32 = 16.0;
const HIGH: f32 = 56.0;
/// Fields that can show a hint keep the room for it.
const HINT: f32 = 84.0;
const EDGE: f32 = 17.0;
const GAP: f32 = 16.0;
const LEAST: f32 = 72.0;
const BOX: f32 = 28.0;
const SPACER: f32 = 32.0;
const NUMBER: f32 = 82.0;
const RADIO: f32 = 44.0;
const BETWEEN: f32 = 10.5;
const CHECK: f32 = 40.0;
const TIME: f32 = 191.0;
/// The part of that for the seconds.
const SECONDS: f32 = 67.0;
const DATE: f32 = 202.0;
/// The field that shows a colour.
const SWATCH: f32 = 32.0;
/// A line of a text with several, and what is around them.
const TEXT_LINE: f32 = 18.5;
const AROUND: f32 = 20.0;
const ADD: f32 = 32.0;
const DELETE: f32 = 48.0;

/// What has been filled in.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Filled {
    /// Unknown until the fields have been loaded.
    data: Option<Map<String, Value>>,
    /// Optional fields that are used, even if they have no value yet.
    checked: BTreeSet<String>,
    /// Durations as they are typed.
    durations: BTreeMap<String, [String; 3]>,
    /// Lists of texts, each with a number of its own that stays when others are removed.
    texts: BTreeMap<String, Vec<(usize, String)>>,
    /// How many texts there have been.
    count: usize,
    /// The text that has just been added, for the cursor.
    fresh: Option<usize>,
    /// Hue, saturation and brightness. Grey has no hue, but the slider keeps it.
    colors: BTreeMap<String, [f64; 3]>,
    /// Groups of targets that only show their title, such as `field/area`.
    pub(crate) folded: BTreeSet<String>,
    /// Comes before the defaults.
    given: Map<String, Value>,
}

/// An entity that fields and members can choose.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub(crate) class: Option<String>,
    pub(crate) features: u64,
    pub(crate) unit: Option<String>,
}

impl Candidate {
    /// Whether it is what a filter of a field asks for.
    pub(crate) fn fits(&self, filter: &Value) -> bool {
        let (domains, classes, units) = (words(&filter["domain"]), words(&filter["device_class"]), words(&filter["unit_of_measurement"]));
        let features: Vec<u64> = list(&filter["supported_features"]).into_iter().filter_map(Value::as_u64).collect();
        (domains.is_empty() || domains.contains(&domain(&self.id)))
            && (classes.is_empty() || self.class.as_deref().is_some_and(|c| classes.contains(&c)))
            && (units.is_empty() || self.unit.as_deref().is_some_and(|u| units.contains(&u)))
            && (features.is_empty() || features.iter().any(|f| self.features & f == *f))
    }
}

pub fn candidates(list: &Value) -> Vec<Candidate> {
    let mut all: Vec<Candidate> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|state| {
            let id = state["entity_id"].as_str()?;
            let more = &state["attributes"];
            Some(Candidate {
                id: id.into(),
                name: more["friendly_name"].as_str().unwrap_or(id).into(),
                class: more["device_class"].as_str().map(str::to_string),
                features: more["supported_features"].as_u64().unwrap_or(0),
                unit: more["unit_of_measurement"].as_str().map(str::to_string),
            })
        })
        .collect();
    all.sort_by_cached_key(|c| c.name.to_lowercase());
    all
}

/// What `selector` of a field asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sort {
    Switch,
    Text,
    /// A text with several lines.
    Lines,
    Texts,
    Color,
    /// The temperature of a white light.
    Warmth,
    Number,
    Slider,
    /// All options at once.
    List,
    Lists,
    /// The options in a menu.
    Menu,
    Menus,
    /// Several entities, devices, areas, floors or labels.
    Parts,
    Date,
    Time,
    Moment,
    Duration,
    /// Always has its value.
    Constant,
    /// Entities, devices, areas, floors and labels together.
    Target,
    Media,
    Icon,
    Other,
}

struct Field<'d> {
    key: &'d str,
    raw: &'d Value,
    sort: Sort,
}

fn list(value: &Value) -> Vec<&Value> {
    match value {
        Value::Null => vec![],
        Value::Array(items) => items.iter().collect(),
        one => vec![one],
    }
}

fn words(value: &Value) -> Vec<&str> {
    list(value).into_iter().filter_map(Value::as_str).collect()
}

impl<'d> Field<'d> {
    fn new(key: &'d str, raw: &'d Value) -> Option<Self> {
        let (kind, more) = raw["selector"].as_object()?.iter().next()?;
        let several = more["multiple"] == true;
        let options = more["options"].as_array().map_or(0, Vec::len);
        let sort = match kind.as_str() {
            "boolean" => Sort::Switch,
            "text" if several => Sort::Texts,
            "text" if more["multiline"] == true => Sort::Lines,
            "template" => Sort::Lines,
            "color_rgb" => Sort::Color,
            "color_temp" => Sort::Warmth,
            "text" => Sort::Text,
            "number" if more["mode"] == "box" || !more["min"].is_number() || !more["max"].is_number() => Sort::Number,
            "number" => Sort::Slider,
            "select" if more["custom_value"] == true && !several => Sort::Text,
            "select" => {
                let all = match more["mode"].as_str() {
                    Some("dropdown") => false,
                    Some(_) => true,
                    None => options < 6,
                };
                match (all, several) {
                    (true, false) => Sort::List,
                    (true, true) => Sort::Lists,
                    (false, false) => Sort::Menu,
                    (false, true) => Sort::Menus,
                }
            }
            "entity" | "area" | "floor" | "label" | "device" if several => Sort::Parts,
            "entity" | "area" | "floor" | "label" | "device" => Sort::Menu,
            "date" => Sort::Date,
            "time" => Sort::Time,
            "datetime" => Sort::Moment,
            "duration" if more["enable_day"] != true && more["allow_negative"] != true && more["mode"].as_str().is_none_or(|m| m == "positive") => Sort::Duration,
            "constant" => Sort::Constant,
            "target" => Sort::Target,
            "media" => Sort::Media,
            "icon" => Sort::Icon,
            _ => Sort::Other,
        };
        Some(Self { key, raw, sort })
    }

    fn kind(&self) -> (&'d str, &'d Value) {
        self.raw["selector"].as_object().and_then(|s| s.iter().next()).map_or(("", &Value::Null), |(kind, more)| (kind.as_str(), more))
    }

    fn required(&self) -> bool {
        self.raw["required"] == true
    }

    /// Whether a box in front of it decides if it is used.
    fn optional(&self) -> bool {
        let default = &self.raw["default"];
        let falsy = default.is_null() || *default == false || *default == "" || *default == 0;
        !self.required() && (self.sort != Sort::Switch || falsy)
    }

    fn name(&self) -> &'d str {
        self.raw["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(self.key)
    }

    fn id(&self) -> String {
        let domain = match self.sort {
            Sort::Switch => "input_boolean",
            Sort::Number | Sort::Slider | Sort::Warmth => "input_number",
            Sort::Color => "color",
            Sort::Menu | Sort::Menus | Sort::Parts | Sort::List | Sort::Lists => "input_select",
            Sort::Date | Sort::Time | Sort::Moment => "input_datetime",
            Sort::Duration => "duration",
            _ => "input_text",
        };
        format!("{domain}{FIELD}{}", self.key)
    }

    /// The value and the text of what can be chosen.
    fn options(&self, store: &Store) -> Vec<(String, String)> {
        let (kind, more) = self.kind();
        match kind {
            "entity" | "area" | "floor" | "label" | "device" => script_choices::options(store, kind, more),
            _ => {
                let mut options: Vec<(String, String)> = list(&more["options"])
                    .into_iter()
                    .filter_map(|option| match option {
                        Value::String(text) => Some((text.clone(), text.clone())),
                        other => {
                            let value = other["value"].as_str()?;
                            Some((value.into(), other["label"].as_str().unwrap_or(value).into()))
                        }
                    })
                    .collect();
                if more["sort"] == true {
                    options.sort_by_cached_key(|o| o.1.to_lowercase());
                }
                options
            }
        }
    }

    /// The entity whose controls the field uses.
    fn entity(&self, value: &Value) -> Entity {
        let (_, more) = self.kind();
        let state = match value {
            Value::Null => "unknown".to_string(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let attributes = match self.sort {
            Sort::Number | Sort::Slider => {
                let (least, most) = (more["min"].as_f64(), more["max"].as_f64());
                let step = more["step"].as_f64().unwrap_or_else(|| {
                    let mut step = 1.0;
                    if let (true, Some(least), Some(most)) = (more["step"] == "any", least, most) {
                        while step > (most - least) / 100.0 && step > 1e-6 {
                            step /= 10.0;
                        }
                    }
                    step
                });
                json!({"min": least, "max": most, "step": step, "mode": "box", "unit_of_measurement": more["unit_of_measurement"]})
            }
            Sort::Warmth => {
                let (min, max) = self.warmth();
                json!({"min": min, "max": max, "step": 1, "mode": "slider"})
            }
            Sort::Date | Sort::Time | Sort::Moment => json!({"has_date": self.sort != Sort::Time, "has_time": self.sort != Sort::Date, (PRECISE): self.sort == Sort::Moment || more["no_second"] != true}),
            Sort::Text => json!({"mode": if more["type"] == "password" { "password" } else { "text" }}),
            _ => json!({}),
        };
        let state = if matches!(self.sort, Sort::Text | Sort::Lines) && value.is_null() { String::new() } else { state };
        let attributes = match attributes {
            Value::Object(all) => all.into_iter().filter(|(_, v)| !v.is_null()).collect(),
            _ => Map::new(),
        };
        Entity { id: self.id(), state, attributes, ..Default::default() }
    }

    fn by_kelvin(&self) -> bool {
        self.kind().1["unit"] == "kelvin"
    }

    /// The least and the most of a colour temperature.
    fn warmth(&self) -> (f64, f64) {
        let more = self.kind().1;
        let limit = |key: &str, old: &str, usual: f64| more[key].as_f64().or(more[old].as_f64()).unwrap_or(usual);
        if self.by_kelvin() { (limit("min", "", 2700.0), limit("max", "", 6500.0)) } else { (limit("min", "min_mireds", 153.0), limit("max", "max_mireds", 500.0)) }
    }
}

/// The description of a script and its fields, once it has been loaded.
fn definition<'s>(store: &'s Store, script: &str) -> Option<&'s Value> {
    let known = &store.scripts.as_ref()?[service(store, script)];
    known.is_object().then_some(known)
}

/// The name of a field in the open window, the ID of its entity, and the kind and settings of its selector.
pub(crate) fn named_field<'s>(store: &'s Store, key: &str) -> Option<(&'s str, String, (&'s str, &'s Value))> {
    let field = fields(definition(store, store.typed.owner.as_deref()?)?).into_iter().find(|f| f.key == key)?;
    Some((field.name(), field.id(), field.kind()))
}

/// What a field in the open window has now.
pub(crate) fn value<'s>(store: &'s Store, key: &str) -> &'s Value {
    store.typed.fields.data.as_ref().and_then(|d| d.get(key)).unwrap_or(&Value::Null)
}

/// Everything that the window of a script needs, also while another one is in front of it.
pub(crate) fn feeds(store: &Store, script: &str) -> Vec<Feed> {
    let mut all = vec![Feed::Entry { entity: script.into() }, Feed::Scripts];
    if let Some(definition) = definition(store, script) {
        all.extend(choices(store, &fields(definition)));
    }
    all
}

/// The action that runs a script. It keeps its name when the entity gets another ID.
pub(crate) fn service<'s>(store: &'s Store, script: &'s str) -> &'s str {
    store.unique_ids.get(script).map_or_else(|| script.split_once('.').map_or("", |(_, name)| name), String::as_str)
}

/// The fields in the order of the script. Those in a section stand between the others.
fn fields(definition: &Value) -> Vec<Field<'_>> {
    let mut all = vec![];
    for (key, raw) in definition["fields"].as_object().into_iter().flatten() {
        match raw["fields"].as_object() {
            Some(inner) => all.extend(inner.iter().filter_map(|(key, raw)| Field::new(key, raw))),
            None => all.extend(Field::new(key, raw)),
        }
    }
    all
}

/// What has to be loaded for the choices of the fields.
fn choices(store: &Store, fields: &[Field]) -> Vec<Feed> {
    let of = |kind: &str| fields.iter().filter(|f| f.kind().0 == kind).map(|f| f.kind().1).collect::<Vec<_>>();
    let mut feeds: Vec<Feed> = vec![];
    for field in fields {
        let (kind, more) = field.kind();
        feeds.extend(script_choices::registries(kind, more).into_iter().map(Feed::Source));
        if field.sort == Sort::Target {
            feeds.extend(target_field::feeds(more, value(store, field.key)));
        }
    }
    let mut domains: BTreeSet<String> = of("device").into_iter().flat_map(script_choices::device_domains).collect();
    let direct = of("entity").into_iter().flat_map(|more| if more["filter"].is_null() { vec![more] } else { list(&more["filter"]) });
    let scoped = ["area", "floor"].into_iter().flat_map(of).filter(|more| script_choices::is_scoped(more));
    let targets = of("target").into_iter().chain(scoped).flat_map(|more| if more["entity"].is_null() { vec![more] } else { list(&more["entity"]) });
    for filter in direct.chain(targets) {
        let wanted = words(&filter["domain"]);
        // An empty text stands for all of them.
        domains.extend(if wanted.is_empty() { vec![""] } else { wanted }.into_iter().map(str::to_string));
    }
    if of("media").into_iter().any(|more| media_field::accepts(more).is_empty()) {
        domains.insert("media_player".into());
    }
    if !domains.is_empty() {
        let domains = if domains.contains("") { vec![] } else { domains.into_iter().collect() };
        feeds.push(Feed::Candidates { domains });
    }
    feeds
}

/// What the fields have before anything is changed.
fn defaults(fields: &[Field]) -> Map<String, Value> {
    fields
        .iter()
        .filter_map(|field| {
            let value = match &field.raw["default"] {
                Value::Null if field.required() && field.sort == Sort::Switch => Value::Bool(false),
                Value::Null => return None,
                value => value.clone(),
            };
            Some((field.key.to_string(), value))
        })
        .collect()
}

/// Whether a script has to ask for something before it runs: for its fields, or with `strict` only for
/// those that are required and not in `given`.
pub(crate) fn asks(store: &Store, script: &str, strict: bool, given: &Value) -> bool {
    // Until it is known, the window is the safe way.
    let Some(forms) = &store.forms else { return true };
    let name = script.split_once('.').map_or("", |(_, name)| name);
    forms.get(name).is_some_and(|required| !strict || required.iter().any(|key| given[key.as_str()].is_null()))
}

/// What a script gets when it runs.
pub(crate) fn data(store: &Store) -> Value {
    Value::Object(store.typed.fields.data.clone().unwrap_or_default())
}

/// Whether everything has been filled in that a script needs, and it may run now.
pub(crate) fn ready(store: &Store, script: &Entity) -> bool {
    let Some(definition) = definition(store, &script.id) else { return true };
    let mut required = definition["fields"].as_object().into_iter().flatten().filter(|(_, raw)| raw["required"] == true).peekable();
    if required.peek().is_none() || script.attr_str("mode") == Some("restart") {
        return true;
    }
    let current = script.attr_f64("current").unwrap_or(0.0);
    let more = matches!(script.attr_str("mode"), Some("queued" | "parallel")) && current < script.attr_f64("max").unwrap_or(10.0);
    let data = store.typed.fields.data.as_ref();
    required.all(|(key, _)| data.is_some_and(|d| d.contains_key(key))) && (script.state == "off" || script.state == "on" && more)
}

/// A whole number stays one.
fn exact(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 { json!(value as i64) } else { json!(value) }
}

fn duration(value: &Value) -> [String; 3] {
    let part = |key: &str| value[key].as_f64().unwrap_or(0.0);
    let seconds = match value {
        Value::Number(all) => all.as_f64().unwrap_or(0.0),
        Value::String(text) => text.split(':').fold(0.0, |sum, part| sum * 60.0 + part.trim().parse::<f64>().unwrap_or(0.0)),
        _ => part("hours") * 3600.0 + part("minutes") * 60.0 + part("seconds"),
    }
    .max(0.0) as i64;
    [(seconds / 3600).to_string(), format!("{:02}", seconds / 60 % 60), format!("{:02}", seconds % 60)]
}

/// Takes a command that is for a field. One for a group becomes a command for the real one.
pub(crate) fn catch(command: Command) -> Result<Command, Command> {
    let Command::CallService { domain, service, mut data, target } = command else { return Err(command) };
    let id = data["entity_id"].as_str().unwrap_or("").to_string();
    if let Some((_, group)) = id.split_once(GROUP) {
        data["entity_id"] = group.into();
    }
    let command = Command::CallService { domain, service, data, target };
    if id.contains(FIELD) { Ok(command) } else { Err(command) }
}

/// The fields of a new timer in a list, which has a window of its own.
pub(crate) const TIMER_TIME: &str = "duration.=duration";
pub(crate) const TIMER_NAME: &str = "input_text.=name";

/// Hours, minutes and seconds of a new timer as they are typed, and its name.
pub(crate) fn new_timer(store: &Store) -> ([String; 3], String) {
    let form = &store.typed.fields;
    let known = |key: &str| form.data.as_ref().and_then(|d| d.get(key));
    let parts = form.durations.get("duration").cloned().unwrap_or_else(|| duration(known("duration").unwrap_or(&json!({"minutes": 5}))));
    (parts, known("name").and_then(Value::as_str).unwrap_or("").to_string())
}

/// The same fields with this duration.
pub(crate) fn with_duration(seconds: i64) -> Filled {
    let duration = json!({"hours": seconds / 3600, "minutes": seconds / 60 % 60, "seconds": seconds % 60});
    Filled { data: Some(Map::from_iter([("duration".to_string(), duration)])), ..Default::default() }
}

pub(crate) fn is_field(id: &str) -> bool {
    id.contains(FIELD)
}

/// The cursor is in the new text now.
pub(crate) fn seen(store: &mut Store) {
    store.typed.fields.fresh = None;
}

/// Changes a field.
pub(crate) fn apply(store: &mut Store, command: &Command) {
    let Command::CallService { service, data: sent, .. } = command else { return };
    let Some((_, key)) = sent["entity_id"].as_str().and_then(|id| id.split_once(FIELD)) else { return };
    let has = |part: &str| store.get(&format!("input_datetime{FIELD}{key}")).is_some_and(|e| e.attr(part) == Some(&Value::Bool(true)));
    let both = has("has_date") && has("has_time");
    let form = &mut store.typed.fields;
    let (key, part) = key.split_once(FIELD).map_or((key, None), |(key, part)| (key, Some(part)));
    let number = part.and_then(|part| part.parse::<usize>().ok());
    if matches!(service.as_str(), "add_item" | "remove_item") || number.is_some() {
        return form.change_texts(key, service, number, sent);
    }
    let data = form.data.get_or_insert_default();
    let known = data.get(key).cloned().unwrap_or(Value::Null);
    let value = match service.as_str() {
        "use" => {
            form.texts.remove(key);
            if sent["on"] == true {
                form.checked.insert(key.into());
                sent["value"].clone()
            } else {
                form.checked.remove(key);
                form.durations.remove(key);
                Value::Null
            }
        }
        "fold" => {
            let group = format!("{key}/{}", sent["group"].as_str().unwrap_or(""));
            if !form.folded.remove(&group) {
                form.folded.insert(group);
            }
            return;
        }
        "add_target" => {
            let old = &sent["replace"];
            let rest = old[0].as_str().zip(old[1].as_str()).map_or_else(|| known.clone(), |(kind, id)| target_field::without(&known, kind, id));
            // A new part has to be seen.
            let kind = sent["kind"].as_str().unwrap_or("");
            form.folded.remove(&format!("{key}/{}", if kind == "floor" { "area" } else { kind }));
            target_field::with(&rest, kind, sent["id"].as_str().unwrap_or(""))
        }
        "remove_target" => target_field::without(&known, sent["kind"].as_str().unwrap_or(""), sent["id"].as_str().unwrap_or("")),
        "add_option" => {
            let mut chosen: Vec<Value> = list(&known).into_iter().filter(|v| **v != "").cloned().collect();
            let new = &sent["option"];
            if !chosen.contains(new) {
                match chosen.iter().position(|v| *v == sent["replace"]) {
                    Some(at) => chosen[at] = new.clone(),
                    None => chosen.push(new.clone()),
                }
            }
            chosen.into()
        }
        "set_media" => media_field::set(&known, sent["index"].as_u64().map(|i| i as usize), sent["value"].clone()),
        _ if part.is_some() => media_field::set_text(&known, part.unwrap_or(""), sent["value"].as_str().unwrap_or("")),
        // As for a light.
        "turn_on" => {
            let color = form.colors.entry(key.into()).or_insert([0.0, 0.0, 100.0]);
            if let (Some(hue), Some(saturation)) = (sent["hs_color"][0].as_f64(), sent["hs_color"][1].as_f64()) {
                (color[0], color[1]) = (hue, saturation);
            }
            color[2] = sent["brightness_pct"].as_f64().unwrap_or(color[2]);
            json!(script_choices::rgb_of(*color))
        }
        "set_datetime" => {
            // A moment has both, and changes only one of them.
            let (day, time) = known.as_str().map_or((None, None), |k| k.split_once(' ').map_or((Some(k), None), |(d, t)| (Some(d), Some(t))));
            match (sent["date"].as_str(), sent["time"].as_str(), both) {
                (Some(date), _, true) => format!("{date} {}", time.unwrap_or("00:00:00")).into(),
                (_, Some(time), true) => day.map_or(Value::Null, |day| format!("{day} {time}").into()),
                (Some(text), ..) | (_, Some(text), _) => text.into(),
                _ => return,
            }
        }
        "select_option" => sent["option"].clone(),
        "toggle_option" => {
            let mut chosen: Vec<Value> = list(&known).into_iter().filter(|v| **v != "").cloned().collect();
            match chosen.iter().position(|v| *v == sent["option"]) {
                Some(at) => _ = chosen.remove(at),
                None => chosen.push(sent["option"].clone()),
            }
            if chosen.is_empty() { Value::Null } else { chosen.into() }
        }
        _ => match &sent["value"] {
            Value::String(text) if text.is_empty() => Value::Null,
            Value::Number(value) => value.as_f64().map_or(Value::Null, exact),
            value => value.clone(),
        },
    };
    // An empty field is left out.
    if value.is_null() {
        data.remove(key);
    } else {
        data.insert(key.into(), value);
    }
}

impl Filled {
    /// Adds, removes or changes one of several texts.
    fn change_texts(&mut self, key: &str, service: &str, number: Option<usize>, sent: &Value) {
        let texts = self.texts.entry(key.into()).or_default();
        match service {
            "add_item" => {
                self.count += 1;
                texts.push((self.count, String::new()));
                self.fresh = Some(self.count);
            }
            "remove_item" => texts.retain(|t| Some(t.0) != number),
            // It may have been removed in the meantime.
            _ => {
                if let Some(text) = texts.iter_mut().find(|t| Some(t.0) == number) {
                    text.1 = sent["value"].as_str().unwrap_or("").into();
                }
            }
        }
        let data = self.data.get_or_insert_default();
        if texts.is_empty() {
            data.remove(key);
        } else {
            data.insert(key.into(), texts.iter().map(|t| t.1.as_str()).collect());
        }
    }

    /// Gives each text its number, and each colour its parts.
    fn split(&mut self, fields: &[Field], data: &Map<String, Value>) {
        for field in fields {
            let value = data.get(field.key).unwrap_or(&Value::Null);
            match field.sort {
                Sort::Texts if !self.texts.contains_key(field.key) => {
                    let first = self.count + 1;
                    let texts: Vec<(usize, String)> = words(value).into_iter().enumerate().map(|(index, text)| (first + index, text.into())).collect();
                    self.count += texts.len();
                    self.texts.insert(field.key.into(), texts);
                }
                Sort::Color => {
                    let known = self.colors.get(field.key).is_some_and(|c| json!(script_choices::rgb_of(*c)) == *value);
                    if !known {
                        match script_choices::hsv(value) {
                            Some(color) => _ = self.colors.insert(field.key.into(), color),
                            None => _ = self.colors.remove(field.key),
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The entities of texts and colours, which need more than the value.
    fn parts(&self) -> Vec<Entity> {
        let texts = self.texts.iter().flat_map(|(key, texts)| texts.iter().map(move |(number, text)| (format!("input_text{FIELD}{key}{FIELD}{number}"), text)));
        let texts = texts.map(|(id, text)| Entity { id, state: text.clone(), ..Default::default() });
        let colors = self.colors.iter().map(|(key, [hue, saturation, brightness])| {
            let attributes = Map::from_iter([
                ("hs_color".to_string(), json!([hue, saturation])),
                ("color_mode".to_string(), json!("hs")),
                ("brightness".to_string(), json!(brightness * 2.55)),
            ]);
            Entity { id: format!("color{FIELD}{key}"), state: "on".into(), attributes, ..Default::default() }
        });
        texts.chain(colors).collect()
    }
}

/// A part of a duration has been typed. `false` if it is not for a field.
pub(crate) fn typed(store: &mut Store, id: &str, text: &str) -> bool {
    let Some(key) = id.strip_prefix("duration").and_then(|id| id.strip_prefix(FIELD)) else { return false };
    let form = &mut store.typed.fields;
    let data = form.data.get_or_insert_default();
    let parts = form.durations.entry(key.into()).or_insert_with(|| duration(data.get(key).unwrap_or(&Value::Null)));
    if let Some(index) = text.chars().next().and_then(|part| "hms".find(part)) {
        parts[index] = text[1..].to_string();
    }
    let [hours, minutes, seconds] = parts.each_ref().map(|part| number(part));
    data.insert(key.into(), json!({"hours": hours, "minutes": minutes, "seconds": seconds}));
    true
}

/// The entity that stands for a group with its own controls: the one of its members with the state of the group.
fn stand_in(store: &Store, group: &Entity) -> Option<Entity> {
    let common = common_domain(group).filter(|_| group.domain() == "group")?;
    if detail_controls(common).is_empty() {
        return None;
    }
    let known: Vec<&Entity> = members(group).into_iter().filter_map(|id| store.get(id)).collect();
    let base = known.iter().find(|e| e.state == group.state).or(known.first())?;
    let mut entity = Entity { id: format!("{common}{GROUP}{}", group.id), ..(*base).clone() };
    if let Some(name) = group.attr("friendly_name") {
        entity.attributes.insert("friendly_name".into(), name.clone());
    }
    Some(entity)
}

/// The ID of the entity whose controls a group shows.
pub(crate) fn controls_of<'s>(store: &'s Store, group: &Entity) -> Option<&'s Entity> {
    store.get(&store.typed.stand_in.as_ref()?.id).filter(|e| e.id.ends_with(&format!("{GROUP}{}", group.id)))
}

/// Keeps the entities for the open window up to date, and removes them with it.
pub(crate) fn prepare(store: &mut Store, open: Option<&str>) {
    if store.typed.owner.as_deref() != open {
        store.entities.retain(|id, _| !id.contains(FIELD) && !id.contains(GROUP));
        store.typed = crate::detail_rows::Typed { owner: open.map(str::to_string), ..Default::default() };
        if let Some(Value::Object(given)) = store.given.take() {
            store.typed.fields.given = given;
        }
        (store.scripts, store.candidates) = (None, None);
        store.registries.clear();
        store.reach.clear();
    }
    let Some(entity) = open.and_then(|id| store.get(id)).cloned() else { return };
    match entity.domain() {
        "group" => {
            let fresh = stand_in(store, &entity);
            // Its slider may have been moved already, so only news replace it.
            if fresh != store.typed.stand_in || fresh.as_ref().is_some_and(|e| store.get(&e.id).is_none()) {
                if let Some(entity) = &fresh {
                    store.entities.insert(entity.id.clone(), entity.clone());
                }
                store.typed.stand_in = fresh;
            }
        }
        "timer_list" => {
            let data = store.typed.fields.data.get_or_insert_with(|| Map::from_iter([("duration".to_string(), json!({"minutes": 5}))]));
            let state = data.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let attributes = Map::from_iter([("mode".to_string(), json!("text"))]);
            store.entities.insert(TIMER_NAME.into(), Entity { id: TIMER_NAME.into(), state, attributes, ..Default::default() });
        }
        "script" => {
            let Some(definition) = definition(store, &entity.id) else { return };
            let fields = fields(definition);
            let data = store.typed.fields.data.clone().unwrap_or_else(|| {
                let mut data = defaults(&fields);
                data.extend(store.typed.fields.given.clone());
                data
            });
            let entities: Vec<Entity> = fields.iter().map(|field| field.entity(data.get(field.key).unwrap_or(&Value::Null))).collect();
            let mut form = store.typed.fields.clone();
            form.split(&fields, &data);
            let mut typed = vec![];
            for field in fields.iter().filter(|f| f.sort == Sort::Media) {
                typed.extend(media_field::texts(store, &field.id(), field.kind().1, data.get(field.key).unwrap_or(&Value::Null)));
            }
            form.data = Some(data);
            // Texts that have been removed are not left behind.
            if !form.texts.is_empty() {
                store.entities.retain(|id, _| id.matches(FIELD).count() < 2);
            }
            let parts = form.parts().into_iter().chain(typed);
            store.typed.fields = form;
            store.entities.extend(entities.into_iter().chain(parts).map(|e| (e.id.clone(), e)));
        }
        _ => {}
    }
}

impl Builder<'_> {
    /// What a script says about itself, and its fields. Returns where they end.
    pub(crate) fn script_fields(&mut self, script: &Entity, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        for feed in feeds(store, &script.id) {
            self.need(feed);
        }
        let Some(definition) = definition(store, &script.id) else { return y };
        let mut y = y;
        let about = plain(definition["description"].as_str().unwrap_or(""));
        if !about.is_empty() {
            let mut canvas = Canvas::default();
            let lines: Vec<String> = about.lines().flat_map(|line| wrap(line, FONT, w - 32.0)).collect();
            for (index, line) in lines.iter().enumerate() {
                canvas.text(line, w / 2.0, 10.0 + 20.0 * index as f32, FONT, self.palette.text, false, Align::Center);
            }
            let h = 20.0 * lines.len() as f32;
            self.canvas(Rect { x: 0.0, y, w, h }, canvas, false, 0.0, silent());
            y += h + GAP;
        }
        let fields = fields(definition);
        if fields.is_empty() {
            return y;
        }
        let boxes = fields.iter().any(Field::optional);
        let first = self.items.len();
        let mut end = y + EDGE + LINE;
        for field in &fields {
            end = self.script_field(field, boxes, end, w);
        }
        end += EDGE;
        let mut canvas = Canvas::default();
        canvas.stroke(block(0.5, 0.5, w - 1.0, end - y - 1.0, 8.0, 8.0), self.palette.divider, 1.0);
        canvas.text(format::text(store, "script.fields"), EDGE, EDGE + LINE / 2.0, FONT, self.palette.text, true, Align::Left);
        let count = self.items.len();
        self.canvas(Rect { x: 0.0, y, w, h: end - y }, canvas, false, 0.0, silent());
        // Its line is behind the fields.
        let added = self.items.len() - count;
        self.items[first..].rotate_right(added);
        self.actions[first..].rotate_right(added);
        end + GAP
    }

    /// One field with its name. Returns where it ends.
    fn script_field(&mut self, field: &Field, boxes: bool, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        let inner = w - 2.0 * EDGE;
        let form = &store.typed.fields;
        let value = form.data.as_ref().and_then(|d| d.get(field.key)).unwrap_or(&Value::Null);
        let optional = field.optional();
        let on = !value.is_null() || form.checked.contains(field.key);
        let enabled = !optional || on;
        let prefix = if optional { BOX } else if boxes { SPACER } else { 0.0 };
        // As in a narrow window of the original, where only a switch is beside its name.
        let below = field.sort != Sort::Switch;
        let words_w = inner - prefix - if below { 0.0 } else { 48.0 + GAP };
        let about = plain(field.raw["description"].as_str().unwrap_or(""));
        let about: Vec<String> = about.lines().flat_map(|line| wrap(line, SMALL, words_w)).collect();
        let h = field_height(field, store, inner);
        let texts = LINE + 4.0 + 14.0 * about.len() as f32;
        let head = LEAST.max(texts + GAP);
        let (row, top) = if below { (head, y + head) } else { (head.max(h + 2.0 * GAP), y + (head.max(h + 2.0 * GAP) - 24.0) / 2.0) };
        let mut canvas = Canvas::default();
        let middle = row / 2.0;
        if optional {
            self.tick(&mut canvas, 0.0, middle - 10.0, on, true);
            let fallback = match &field.raw["default"] {
                Value::Null => match field.sort {
                    Sort::Switch => Value::Bool(false),
                    Sort::Number | Sort::Slider => exact(field.kind().1["min"].as_f64().unwrap_or(0.0)),
                    Sort::Constant => field.kind().1["value"].clone(),
                    Sort::Warmth => exact(field.warmth().0),
                    _ => Value::Null,
                },
                value => value.clone(),
            };
            canvas.hit(Rect { x: 0.0, y: 0.0, w: prefix + words_w, h: row }, 4.0, Press::Call(call(&field.id(), "use", json!({"on": !on, "value": if on { Value::Null } else { fallback }}))));
        }
        let start = middle - texts / 2.0;
        canvas.text(&fit(field.name(), FONT, false, words_w), prefix, start + LINE / 2.0, FONT, self.palette.text, false, Align::Left);
        for (index, line) in about.iter().enumerate() {
            canvas.text(line, prefix, start + LINE + 4.0 + 7.0 + 14.0 * index as f32, SMALL, self.palette.secondary, false, Align::Left);
        }
        self.canvas(Rect { x: EDGE, y, w: prefix + words_w, h: row }, canvas, false, 0.0, silent());
        self.field_control(field, value, enabled, Rect { x: EDGE, y: top, w: inner, h });
        if below { top + h + 8.0 } else { y + row }
    }

    /// The box of an option that can be chosen or not.
    fn tick(&self, canvas: &mut Canvas, x: f32, y: f32, on: bool, enabled: bool) {
        let shade = if enabled { 1.0 } else { 0.5 };
        if !on {
            let line = rgb(if self.dark { 0x7a7a7a } else { 0x989898 }).with_alpha(shade);
            canvas.stroke(block(x + 1.0, y + 1.0, 18.0, 18.0, 3.0, 3.0), line, 2.0);
            return;
        }
        canvas.fill(block(x, y, 20.0, 20.0, 4.0, 4.0), rgb(0x009ac7).with_alpha(shade));
        canvas.stroke(format!("M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1}", x + 5.0, y + 11.3, x + 8.4, y + 14.6, x + 14.8, y + 5.9), rgb(0xffffff), 1.8);
    }

    fn field_control(&mut self, field: &Field, value: &Value, enabled: bool, area: Rect) {
        let store = self.context.store;
        let id = field.id();
        let Some(entity) = store.get(&id) else { return };
        let place = Rect { h: HIGH, ..area };
        match field.sort {
            Sort::Switch => {
                let on = *value == true;
                let place = Rect { x: area.x + area.w - 48.0, y: area.y, w: 48.0, h: 24.0 };
                let press = if enabled { Press::Call(call(&id, "set", json!({"value": !on}))) } else { Press::Nothing };
                self.push(Kind::Switch, place, |item| {
                    item.toggle = if on { 2 } else { 1 };
                    item.vertical = true;
                    item.disabled = !enabled;
                }, Actions { press: Some(press), ..silent() });
            }
            Sort::Lines => self.lines_field(field, entity, enabled, area),
            Sort::Texts => self.texts_field(field, &id, enabled, area),
            Sort::Color => self.color_field(value, entity, enabled, area),
            Sort::Warmth => self.warmth_field(field, entity, enabled, area),
            Sort::Text | Sort::Number => self.typed_field(field, entity, enabled, place),
            Sort::Slider => {
                let (min, max, step) = limits(entity);
                let wide = area.w - NUMBER - GAP;
                let known: Option<f64> = entity.state.parse().ok();
                self.push(Kind::Row, Rect { y: area.y + 12.0, w: wide, h: 32.0, ..area }, |item| {
                    item.disabled = !enabled;
                    item.slider_w = wide;
                    item.slider_value = known.unwrap_or(min) as f32;
                    (item.slider_least, item.slider_most, item.slider_step) = (min as f32, max as f32, step as f32);
                }, Actions { dial: Some(DialSpec { entity: id.clone(), field: Changes::Number, min, max, step }), ..silent() });
                self.typed_field(field, entity, enabled, Rect { x: area.x + area.w - NUMBER, w: NUMBER, ..place });
            }
            Sort::List | Sort::Lists => {
                let several = field.sort == Sort::Lists;
                let chosen = words(value);
                let mut canvas = Canvas::default();
                let ink = if enabled { self.palette.text } else { self.palette.disabled };
                let (step, first) = if several { (CHECK, 0.0) } else { (RADIO + BETWEEN, 12.0) };
                for (index, (option, label)) in field.options(store).into_iter().enumerate() {
                    let on = chosen.contains(&option.as_str());
                    let top = index as f32 * step;
                    let middle = top + if several { CHECK } else { RADIO } / 2.0;
                    if several {
                        self.tick(&mut canvas, 0.0, middle - 10.0, on, enabled);
                    } else {
                        let icon = if on { "mdi:radiobox-marked" } else { "mdi:radiobox-blank" };
                        let tint = if on && enabled { self.palette.accent } else { self.palette.secondary.with_alpha(if enabled { 1.0 } else { 0.5 }) };
                        canvas.icon(&format::glyph(icon), first + 10.0, middle, 22.0, tint);
                    }
                    canvas.text(&fit(&label, FONT, false, area.w - first - BOX), first + BOX, middle, FONT, ink, false, Align::Left);
                    if enabled {
                        let service = if several { "toggle_option" } else { "select_option" };
                        canvas.hit(Rect { x: 0.0, y: top, w: area.w, h: step.min(RADIO) }, 4.0, Press::Call(call(&id, service, json!({"option": option}))));
                    }
                }
                self.canvas(area, canvas, false, 0.0, silent());
            }
            Sort::Menu | Sort::Menus => {
                let several = field.sort == Sort::Menus;
                let chosen = words(value);
                let options = field.options(store);
                let named = |value: &&str| options.iter().find(|o| o.0 == **value).map_or_else(|| value.to_string(), |o| o.1.clone());
                let shown = chosen.iter().map(named).collect::<Vec<_>>().join(", ");
                let hint = match field.kind().0 {
                    "entity" => format::text(store, "field.entity"),
                    "area" => format::text(store, "field.area"),
                    "device" => format::text(store, "field.device"),
                    "floor" => format::text(store, "field.floor"),
                    "label" => format::text(store, "field.label"),
                    _ => "",
                };
                let service = if several { "toggle_option" } else { "select_option" };
                let choices: Vec<Choice> = options
                    .iter()
                    .filter(|_| field.kind().0 == "select")
                    .map(|(option, label)| Choice {
                        label: label.clone(),
                        icon: String::new(),
                        selected: chosen.contains(&option.as_str()),
                        command: call(&id, service, json!({"option": option})),
                    })
                    .collect();
                let press = match field.kind().0 {
                    _ if !enabled => Press::Nothing,
                    "select" if choices.is_empty() => Press::Nothing,
                    "select" => Press::Menu(choices),
                    // There can be hundreds of the others.
                    _ => Press::Choose(Act::Open(Picker::new(field.key, What::One))),
                };
                self.push(Kind::Choice, place, |item| {
                    item.primary = hint.into();
                    item.value = shown.into();
                    item.disabled = !enabled;
                }, Actions { press: Some(press), ..silent() });
            }
            Sort::Date | Sort::Time | Sort::Moment => self.day_and_time(field, entity, enabled, area),
            Sort::Duration => {
                let [h, m, s] = store.typed.fields.durations.get(field.key).cloned().unwrap_or_else(|| duration(value));
                self.push(Kind::Time, Rect { w: TIME, ..place }, |item| {
                    item.key = id.as_str().into();
                    (item.value, item.secondary, item.primary) = (h.into(), m.into(), s.into());
                    item.vertical = true;
                    item.disabled = !enabled;
                }, Actions { entity: Some(id.clone()), ..silent() });
            }
            Sort::Parts => self.parts_field(field.key, &id, field.kind().0, value, enabled, area),
            Sort::Target => self.target_field(field.key, &id, field.kind().1, value, enabled, area),
            Sort::Media => self.media_picker(&id, field.kind().1, value, enabled, area),
            Sort::Icon => {
                let hint = field.kind().1["placeholder"].as_str().unwrap_or("");
                let chosen = value.as_str().filter(|v| !v.is_empty());
                let press = if enabled { Press::Choose(Act::Open(Picker::new(field.key, What::Icon))) } else { Press::Nothing };
                self.push(Kind::Choice, place, |item| {
                    item.value = chosen.unwrap_or(hint).into();
                    item.icon = chosen.or(Some(hint)).filter(|i| !i.is_empty()).map(format::glyph).unwrap_or_default().into();
                    item.disabled = !enabled;
                }, Actions { press: Some(press), ..silent() });
            }
            Sort::Constant | Sort::Other => {
                let text = match field.sort {
                    Sort::Constant => field.kind().1["label"].as_str().unwrap_or(""),
                    _ => format::text(store, "field.unsupported"),
                };
                let mut canvas = Canvas::default();
                for (index, line) in wrap(text, SMALL, area.w).iter().enumerate() {
                    canvas.text(line, 0.0, 8.0 + 14.0 * index as f32, SMALL, self.palette.secondary, false, Align::Left);
                }
                self.canvas(area, canvas, false, 0.0, silent());
            }
        }
    }

    fn typed_field(&mut self, field: &Field, entity: &Entity, enabled: bool, place: Rect) {
        let store = self.context.store;
        let number = field.sort != Sort::Text;
        let value = match entity.state.parse::<f64>() {
            Ok(value) if number => value.to_string().replace('.', store.locale.decimal),
            _ if number => String::new(),
            _ => entity.state.clone(),
        };
        let more = field.kind().1;
        let hint = if number { &more["unit_of_measurement"] } else { &more["placeholder"] }.as_str().unwrap_or("");
        self.push(Kind::Input, place, |item| {
            item.key = entity.id.as_str().into();
            item.value = value.into();
            item.secondary = hint.into();
            item.toggle = if number { 2 } else { i32::from(more["type"] == "password") };
            // At the left, unlike in lists.
            item.vertical = true;
            item.disabled = !enabled;
        }, silent());
    }

    fn lines_field(&mut self, field: &Field, entity: &Entity, enabled: bool, area: Rect) {
        self.push(Kind::TextArea, Rect { h: lines_height(&entity.state, area.w), ..area }, |item| {
            item.key = entity.id.as_str().into();
            item.value = entity.state.as_str().into();
            item.secondary = field.kind().1["placeholder"].as_str().unwrap_or("").into();
            item.disabled = !enabled;
        }, silent());
    }

    /// Texts below each other, each with a button that removes it, and one for another text.
    fn texts_field(&mut self, field: &Field, id: &str, enabled: bool, area: Rect) {
        let store = self.context.store;
        let form = &store.typed.fields;
        let mut y = area.y;
        for (number, text) in form.texts.get(field.key).into_iter().flatten() {
            let id = format!("{id}{FIELD}{number}");
            self.push(Kind::Input, Rect { x: area.x, y, w: area.w - DELETE, h: HIGH }, |item| {
                item.key = id.as_str().into();
                item.value = text.as_str().into();
                item.toggle = i32::from(field.kind().1["type"] == "password");
                item.vertical = true;
                item.disabled = !enabled;
                // The cursor goes there at once.
                item.fixed = form.fresh == Some(*number);
            }, silent());
            let ink = if enabled { self.palette.secondary } else { self.palette.disabled };
            let place = Rect { x: area.x + area.w - DELETE + 4.0, y: y + 6.0, w: 44.0, h: 44.0 };
            let press = enabled.then(|| Press::Call(call(&id, "remove_item", json!({}))));
            self.press(place, Color::default(), ink, &format::glyph("mdi:delete-outline"), 24.0, Canvas::default(), press, None);
            y += HIGH + 8.0;
        }
        self.plus_button(format::text(store, "field.add"), area.x, y, area.w, enabled.then(|| Press::Call(call(id, "add_item", json!({})))));
    }

    pub(crate) fn plus_button(&mut self, text: &str, x: f32, y: f32, room: f32, press: Option<Press>) {
        let ink = if press.is_some() { self.palette.accent } else { self.palette.disabled };
        let text = fit(text, FONT, true, room - 48.0);
        let mut labels = Canvas::default();
        labels.icon(&format::glyph("mdi:plus"), 20.0, ADD / 2.0, 18.0, ink);
        labels.text(&text, 34.0, ADD / 2.0, FONT, ink, true, Align::Left);
        let w = 34.0 + text_width(&text, FONT, true) + 14.0;
        self.press(Rect { x, y, w, h: ADD }, ink.with_alpha(0.2), ink, "", 0.0, labels, press, None);
    }

    /// A browser opens a window of the system for this. Here, there are three sliders below the colour.
    fn color_field(&mut self, value: &Value, entity: &Entity, enabled: bool, area: Rect) {
        let known = self.context.store.typed.fields.colors.get(entity.id.split_once(FIELD).map_or("", |(_, key)| key)).copied();
        let [hue, saturation, _] = known.unwrap_or([0.0, 100.0, 100.0]);
        let mut canvas = Canvas::default();
        if !value.is_null() && let Some(color) = known {
            let [r, g, b] = script_choices::rgb_of(color);
            canvas.fill(block(0.0, 0.0, area.w, SWATCH, 4.0, 4.0), Color::from_rgb_u8(r, g, b).with_alpha(if enabled { 1.0 } else { 0.5 }));
        }
        canvas.stroke(block(0.5, 0.5, area.w - 1.0, SWATCH - 1.0, 4.0, 4.0), self.palette.divider, 1.0);
        self.canvas(Rect { h: SWATCH, ..area }, canvas, false, 0.0, silent());
        let full = features::hue_color(hue, saturation);
        let sliders = [
            (Changes::Hue, 360.0, known.map(|c| c[0]), (0..=6).map(|i| features::hue_color(f64::from(i % 6) * 60.0, 100.0)).collect(), "°"),
            (Changes::Saturation, 100.0, known.map(|c| c[1]), vec![[255.0; 3], features::hue_color(hue, 100.0)], "%"),
            (Changes::Brightness, 100.0, known.map(|c| c[2]), vec![[0.0; 3], full], "%"),
        ];
        for (index, (changes, most, value, colors, unit)) in sliders.into_iter().enumerate() {
            let y = area.y + SWATCH + 8.0 + index as f32 * (features::HEIGHT + 8.0);
            self.color_slider(entity, enabled, Rect { y, h: features::HEIGHT, ..area }, changes, (0.0, most), value, colors, unit);
        }
    }

    fn warmth_field(&mut self, field: &Field, entity: &Entity, enabled: bool, area: Rect) {
        let (min, max) = field.warmth();
        let shade = |value: f64| features::kelvin(if field.by_kelvin() { value } else { 1e6 / value.max(1.0) });
        let colors = (0..=10).map(|i| shade(min + (max - min) * f64::from(i) / 10.0)).collect();
        let unit = if field.by_kelvin() { " K" } else { " mired" };
        self.color_slider(entity, enabled, Rect { h: features::HEIGHT, ..area }, Changes::Number, (min, max), entity.state.parse().ok(), colors, unit);
    }

    #[allow(clippy::too_many_arguments)]
    fn color_slider(&mut self, entity: &Entity, enabled: bool, area: Rect, changes: Changes, (min, max): (f64, f64), value: Option<f64>, colors: Vec<[f64; 3]>, unit: &str) {
        let spot = Spot { entity, config: &Value::Null, area, color: 0, unavailable: !enabled, turn: 1.0 };
        self.slider(&spot, changes, 1, (min, max, 1.0), value, 0, |slide| {
            slide.mode = 1;
            slide.unit = unit.into();
            slide.colors = ModelRc::new(VecModel::from(features::gradient(colors, !enabled)));
            slide.track = Color::default();
        });
    }

    fn day_and_time(&mut self, field: &Field, entity: &Entity, enabled: bool, area: Rect) {
        let store = self.context.store;
        let mut time_at = Rect { h: HIGH, ..area };
        if field.sort != Sort::Time {
            let place = Rect { w: if field.sort == Sort::Date { area.w } else { DATE.min(area.w) }, h: HIGH, ..area };
            let press = if enabled { Press::Date(entity.id.clone()) } else { Press::Nothing };
            self.push(Kind::Day, place, |item| {
                item.value = crate::features::day_of(entity).map(|day| format::numeric_date(store, day)).unwrap_or_default().into();
                item.disabled = !enabled;
            }, Actions { press: Some(press), ..silent() });
            if two_lines(store, area.w) { time_at.y += HIGH + 8.0 } else { time_at.x += DATE + 4.0 }
        }
        if field.sort != Sort::Date {
            let precise = entity.attr(PRECISE) == Some(&Value::Bool(true));
            let clock = if precise { clock(store) } else { clock(store) - SECONDS };
            self.time_field(entity, !enabled || field.sort == Sort::Moment && entity.state == "unknown", Rect { w: clock.min(area.w), ..time_at });
        }
    }
}

/// Whether a date and a time do not fit beside each other.
fn two_lines(store: &Store, w: f32) -> bool {
    w < DATE + 4.0 + clock(store)
}

/// The width of a time with seconds.
fn clock(store: &Store) -> f32 {
    if store.locale.half_days { TIME + 80.0 } else { TIME }
}

/// The height of a text with several lines, of which four are always there.
fn lines_height(text: &str, w: f32) -> f32 {
    let lines: usize = text.split('\n').map(|line| wrap(line, FONT, w - 34.0).len().max(1)).sum();
    AROUND + TEXT_LINE * lines.clamp(4, 16) as f32
}

fn field_height(field: &Field, store: &Store, room: f32) -> f32 {
    let count = || field.options(store).len().max(1) as f32;
    match field.sort {
        Sort::Text | Sort::Number | Sort::Date => HINT,
        Sort::Slider => HIGH + 8.0,
        Sort::List => count() * (RADIO + BETWEEN) - BETWEEN,
        Sort::Lists => count() * CHECK,
        Sort::Moment if two_lines(store, room) => 2.0 * HIGH + 8.0,
        Sort::Moment => HIGH + 8.0,
        Sort::Lines => lines_height(store.get(&field.id()).map_or("", |e| e.state.as_str()), room) + 8.0,
        Sort::Texts => store.typed.fields.texts.get(field.key).map_or(0, Vec::len) as f32 * (HIGH + 8.0) + ADD + 8.0,
        Sort::Parts => target_field::list_height(words(value(store, field.key)).len()),
        Sort::Target => target_field::height(value(store, field.key), &store.typed.fields.folded, field.key),
        Sort::Media => media_field::height(store, field.kind().1, value(store, field.key), room),
        Sort::Color => SWATCH + 3.0 * (features::HEIGHT + 8.0) + 8.0,
        Sort::Warmth => features::HEIGHT + 8.0,
        Sort::Constant | Sort::Other => 14.0 * wrap(format::text(store, "field.unsupported"), SMALL, room).len() as f32 + 2.0,
        _ => HIGH,
    }
}

/// A short text without its signs for bold and code.
fn plain(text: &str) -> String {
    text.trim().replace("**", "").replace("__", "").replace('`', "")
}

#[cfg(test)]
#[path = "script_fields_tests.rs"]
mod tests;
