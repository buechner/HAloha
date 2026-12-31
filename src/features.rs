//! The controls inside of tile and thermostat cards.
//!
//! Which control a feature has, when it is disabled and what it sends follows
//! the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::energy;
use crate::action::Effect;
use crate::todo_card::Task;
use crate::canvas::{Align, Canvas, fit, rgb, text_width, wrap};
use crate::calendar::{Occasion, Turn};
use crate::cards::{Actions, Builder, flag, none, supports};
use crate::client::Command;
use crate::color::{self, Rgb};
use crate::dials::{self, DialSpec, Field};
use crate::format;
use crate::grid::Rect;
use crate::sparkline::{self, Footer};
use crate::store::{Entity, Store, domain};
use crate::{Kind, Slide};
use chrono::{DateTime, NaiveDate, NaiveTime, SecondsFormat};
use crate::zones::Local;
use serde_json::{Value, json};
use slint::{Color, Model, ModelRc, VecModel};
use std::rc::Rc;

pub const HEIGHT: f32 = 42.0;
/// Between features, and between the buttons of one.
pub const GAP: f32 = 12.0;
/// Height of the message for a type that does not exist.
const ERROR_HEIGHT: f32 = 56.0;
/// Features of the original that are not built yet.
const MISSING: [&str; 1] = ["area-controls"];

/// State, feature, icon and service of the modes of an alarm.
const ALARM_MODES: [(&str, u64, &str, &str); 6] = [
    ("disarmed", 0, "mdi:shield-off", "alarm_disarm"),
    ("armed_custom_bypass", 16, "mdi:shield", "alarm_arm_custom_bypass"),
    ("armed_vacation", 32, "mdi:airplane", "alarm_arm_vacation"),
    ("armed_night", 4, "mdi:moon-waning-crescent", "alarm_arm_night"),
    ("armed_away", 2, "mdi:lock", "alarm_arm_away"),
    ("armed_home", 1, "mdi:home", "alarm_arm_home"),
];

/// What a button does, if it is not a plain service call.
#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    Call(Command),
    /// Only keeps the touch from what is behind it.
    Nothing,
    /// Shows the sidebar of a view, or its sections again.
    Side(bool),
    /// Opens a list to choose from.
    Menu(Vec<Choice>),
    /// The same in a small menu next to the button.
    Pick(Vec<Choice>),
    /// Shows the other one of two sliders in full width.
    Expand(String),
    /// Shows another slider of a light card.
    Control { entity: String, control: u8 },
    Step { target: i32, up: bool },
    /// Asks for a code, which is added to the command.
    Code { title: String, numeric: bool, command: Command },
    /// Opens the details of an entity.
    Details(String),
    /// Runs a script, or opens its details if it asks for something. With `strict`, only fields count that
    /// it needs and that are not `given`.
    Run { script: String, strict: bool, given: Value, command: Command },
    /// Opens the graph of a card, given as JSON, in a large window.
    Graph(Rc<str>),
    /// Adds a digit to the code in an alarm card, or removes the code.
    Digit { card: Rc<str>, digit: Option<char> },
    /// Shows the values of a chart at the place that is touched.
    Probe(Rc<str>),
    /// Shows all of a graph again.
    Zoom(Rc<str>),
    /// The same for a drawing that is not about time.
    Roam(Rc<str>),
    /// Something in the window to choose what a player plays.
    Media(crate::media_browser::Act),
    /// Something in the window to group players.
    Group(crate::media_group::Act),
    /// Hides an entry of the legend of a chart, or shows it again.
    Hide { chart: Rc<str>, id: String },
    /// Hides all other entries, or shows them again.
    Solo { chart: Rc<str>, id: String, all: Vec<String> },
    /// Sends a command with the code in the card.
    Arm { card: Rc<str>, command: Command },
    Calendar { card: Rc<str>, turn: Turn },
    /// Does what the configuration of a button says.
    Act(Value),
    /// Asks for a new timer in a list.
    NewTimer(String),
    /// Closes that window, after sending something.
    Done(Option<Command>),
    /// Changes the presets of a timer.
    Presets(String, crate::timer_presets::Change),
    /// Something in the window to choose a target or an icon.
    Choose(crate::picker::Act),
    /// Shows a text for a while.
    Note(&'static str),
    /// The same for a text that is made up.
    Tell(String),
    /// Whether there is a backup before the update in the window with the details.
    Backup(bool),
    /// Changes the period of energy cards.
    Energy { key: String, turn: energy::Turn },
    /// Opens the details of an event with the colour of its calendar.
    Occasion(Rc<Occasion>, Rgb),
    /// Adds an event to a calendar, on a day or else now.
    NewOccasion(String, Option<NaiveDate>),
    /// A small menu next to the button.
    More(Vec<Entry>),
    /// Opens the details of what happened to this entity.
    Activity(String, Rc<crate::logbook::Entry>),
    /// Opens the details of a task on this to-do list.
    Task(Rc<Task>, String),
    /// Adds the typed text to a to-do list, or opens the window for more about it.
    Add { card: Rc<str>, entity: String, asks: bool },
    /// Opens a calendar to choose the day of an entity.
    Date(String),
    /// Before or after noon, for the time of an entity.
    Time(String),
    /// Has to be pressed twice.
    Twice { entity: String, then: Box<Press> },
}

/// A line of a menu that does more than to choose something.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    pub icon: String,
    pub danger: bool,
    /// To be answered first.
    pub question: Option<String>,
    pub effect: Effect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub label: String,
    /// A character of the icon font, or nothing.
    pub icon: String,
    pub selected: bool,
    pub command: Command,
}

#[derive(Default)]
struct Button {
    icon: &'static str,
    text: String,
    press: Option<Press>,
    disabled: bool,
    /// Filled with this colour, because it shows the current state.
    active: Option<Rgb>,
}

/// One feature at its place.
pub(crate) struct Spot<'f> {
    pub entity: &'f Entity,
    pub config: &'f Value,
    pub area: Rect,
    pub color: Rgb,
    pub unavailable: bool,
    /// Width of the whole colour circle, compared with the feature.
    pub turn: f32,
}

pub fn list(card: &Value) -> &[Value] {
    card["features"].as_array().map_or(&[], Vec::as_slice)
}

fn kind(feature: &Value) -> &str {
    feature["type"].as_str().unwrap_or("")
}

pub(crate) fn call(id: &str, service: &str, more: Value) -> Command {
    let mut data = json!({"entity_id": id});
    if let (Some(data), Value::Object(more)) = (data.as_object_mut(), more) {
        data.extend(more);
    }
    Command::CallService { domain: domain(id).into(), service: service.into(), data, target: None }
}

/// The day that an entity stands for.
pub(crate) fn day_of(entity: &Entity) -> Option<NaiveDate> {
    match DateTime::parse_from_rfc3339(&entity.state) {
        Ok(at) => Some(at.with_timezone(&Local).date_naive()),
        Err(_) => entity.state.get(..10)?.parse().ok(),
    }
}

/// Changes the day of an entity, but not its time.
pub(crate) fn set_day(entity: &Entity, day: NaiveDate) -> Command {
    match entity.domain() {
        "datetime" => {
            let time = DateTime::parse_from_rfc3339(&entity.state).map(|at| at.with_timezone(&Local).time()).unwrap_or_default();
            set_moment(entity, day, time)
        }
        "input_datetime" => call(&entity.id, "set_datetime", json!({"date": day.to_string()})),
        _ => call(&entity.id, "set_value", json!({"date": day.to_string()})),
    }
}

/// Sets the day and the time of an entity of the domain `datetime`.
pub(crate) fn set_moment(entity: &Entity, day: NaiveDate, time: NaiveTime) -> Command {
    let at = day.and_time(time);
    let at = at.and_local_timezone(Local).earliest().map_or_else(|| at.and_utc(), |at| at.to_utc());
    call(&entity.id, "set_value", json!({"datetime": at.to_rfc3339_opts(SecondsFormat::Millis, true)}))
}

pub(crate) fn texts<'v>(entity: &'v Entity, key: &str) -> Vec<&'v str> {
    entity.attr(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The configured ones that exist, in that order, or all of them.
fn filtered<'v>(available: Vec<&'v str>, configured: &'v Value) -> Vec<&'v str> {
    match configured.as_array() {
        Some(wanted) => wanted.iter().filter_map(Value::as_str).filter(|w| available.contains(w)).collect(),
        None => available,
    }
}

fn in_order(order: &[&'static str], available: &[&str]) -> Vec<&'static str> {
    order.iter().copied().filter(|o| available.contains(o)).collect()
}

pub(crate) fn assumed(entity: &Entity) -> bool {
    entity.attr("assumed_state") == Some(&Value::Bool(true))
}

pub(crate) fn shows_colors(entity: &Entity) -> bool {
    texts(entity, "supported_color_modes").iter().any(|m| matches!(*m, "hs" | "xy" | "rgb" | "rgbw" | "rgbww"))
}

pub(crate) fn shows_temperatures(entity: &Entity) -> bool {
    texts(entity, "supported_color_modes").contains(&"color_temp")
}

/// Whether the entity can do what the feature is for. `None` if there is no such feature.
pub(crate) fn supported(entity: &Entity, feature: &str) -> Option<bool> {
    let is = |names: &[&str]| names.contains(&entity.domain());
    let can = |name: &str, features: u64| entity.domain() == name && supports(entity, features);
    Some(match feature {
        "climate-hvac-modes" => is(&["climate"]),
        "climate-fan-modes" => can("climate", 8),
        "climate-preset-modes" => can("climate", 16),
        "climate-swing-modes" => can("climate", 32),
        "climate-swing-horizontal-modes" => can("climate", 512),
        "target-temperature" => can("climate", 3) || can("water_heater", 1),
        "target-humidity" => is(&["humidifier"]) || can("climate", 4),
        "water-heater-operation-modes" => is(&["water_heater"]),
        "humidifier-toggle" => is(&["humidifier"]),
        "humidifier-modes" => can("humidifier", 1),
        "fan-speed" => can("fan", 1),
        "fan-oscillate" => can("fan", 2),
        "fan-direction" => can("fan", 4),
        "fan-preset-modes" => can("fan", 8),
        "light-brightness" => is(&["light"]) && dials::dims(entity),
        "light-color-temp" => is(&["light"]) && shows_temperatures(entity),
        "light-color" => is(&["light"]) && shows_colors(entity),
        "light-color-favorites" => is(&["light"]) && (shows_colors(entity) || shows_temperatures(entity)),
        "light-effect" => can("light", 4) && !texts(entity, "effect_list").is_empty(),
        "cover-open-close" => can("cover", 3),
        "cover-position" | "cover-position-favorite" => can("cover", 4),
        "cover-tilt" => can("cover", 16 | 32),
        "cover-tilt-position" | "cover-tilt-favorite" => can("cover", 128),
        "valve-open-close" => can("valve", 3),
        "valve-position" | "valve-position-favorite" => can("valve", 4),
        "lock-commands" => is(&["lock"]),
        "lock-open-door" => can("lock", 1),
        "alarm-modes" => is(&["alarm_control_panel"]),
        "select-options" => is(&["select", "input_select"]),
        "numeric-input" => is(&["number", "input_number"]),
        "counter-actions" => is(&["counter"]),
        "timer-actions" | "timer-presets" => is(&["timer"]),
        "button" => is(&["button", "input_button", "scene", "script"]),
        "toggle" => is(&["switch", "input_boolean", "light", "fan", "siren", "automation"]),
        "vacuum-commands" => can("vacuum", 4 | 8 | 16 | 512 | 1024 | 8192),
        "vacuum-fan-speed" => can("vacuum", 32),
        "lawn-mower-commands" => can("lawn_mower", 1 | 2 | 4 | 8),
        "update-actions" => can("update", 1),
        "media-player-playback" => is(&["media_player"]),
        "media-player-volume-slider" | "media-player-volume-buttons" => can("media_player", 4),
        "media-player-source" => can("media_player", 2048),
        "media-player-sound-mode" => can("media_player", 65536) && !texts(entity, "sound_mode_list").is_empty(),
        "temperature-forecast" | "precipitation-forecast" => crate::forecast::has_forecast(entity),
        "date-set" => is(&["date", "datetime"]) || is(&["input_datetime"]) && entity.attr("has_date") == Some(&Value::Bool(true)),
        "bar-gauge" | "trend-graph" => {
            is(&["sensor"]) && ["state_class", "unit_of_measurement"].iter().any(|k| entity.attr(k).is_some())
        }
        _ => return None,
    })
}

/// An entity without the function leaves no space, but the gaps stay.
fn height(entity: &Entity, feature: &Value) -> f32 {
    match (supported(entity, kind(feature)), kind(feature)) {
        (Some(true), _) => HEIGHT,
        (Some(false), _) => 0.0,
        (None, name) if MISSING.contains(&name) || name.starts_with("custom:") => HEIGHT,
        (None, _) => ERROR_HEIGHT,
    }
}

/// Height of all features in one column, with the space below them.
pub fn total_height(entity: &Entity, features: &[Value]) -> f32 {
    features.iter().map(|f| height(entity, f) + GAP).sum()
}

/// Whether an entity has settings that its features need, such as favourites.
pub fn needs_options(feature: &str) -> bool {
    matches!(
        feature,
        "cover-position-favorite" | "cover-tilt-favorite" | "valve-position-favorite" | "light-color-favorites"
            | "timer-presets" | "alarm-modes" | "lock-commands" | "lock-open-door"
    )
}

/// Controls that the details of an entity offer, besides a switch.
pub(crate) fn detail_controls(domain: &str) -> &'static [&'static str] {
    match domain {
        "light" => &["light-brightness", "light-color-temp", "light-color"],
        "cover" => &["cover-open-close", "cover-position", "cover-tilt", "cover-tilt-position"],
        "valve" => &["valve-open-close", "valve-position"],
        "fan" => &["fan-speed"],
        "climate" => &["target-temperature", "climate-hvac-modes"],
        "water_heater" => &["target-temperature"],
        "humidifier" => &["target-humidity"],
        "media_player" => &["media-player-playback", "media-player-volume-slider"],
        _ => &[],
    }
}

/// Colour of light with this temperature.
pub(crate) fn kelvin(temperature: f64) -> [f64; 3] {
    let t = temperature / 100.0;
    let red = if t <= 66.0 { 255.0 } else { 329.698727446 * (t - 60.0).powf(-0.1332047592) };
    let green = if t <= 66.0 {
        99.4708025861 * t.ln() - 161.1195681661
    } else {
        288.1221695283 * (t - 60.0).powf(-0.0755148492)
    };
    let blue = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.5177312231 * (t - 10.0).ln() - 305.0447927307
    };
    [red, green, blue].map(|c| c.clamp(0.0, 255.0).round())
}

/// Full brightness; `hue` in degrees and `saturation` in percent.
pub(crate) fn hue_color(hue: f64, saturation: f64) -> [f64; 3] {
    let channel = |n: f64| {
        let k = (n + hue / 60.0) % 6.0;
        255.0 * (1.0 - saturation / 100.0 * k.min(4.0 - k).clamp(0.0, 1.0))
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

/// Colours from left to right. A light that is off has pale ones.
pub(crate) fn gradient(colors: Vec<[f64; 3]>, pale: bool) -> Vec<Color> {
    colors
        .into_iter()
        .map(|[r, g, b]| {
            let grey = 0.213 * r + 0.715 * g + 0.072 * b;
            let [r, g, b] = [r, g, b].map(|c| if pale { (c + grey) / 2.0 } else { c } as u8);
            Color::from_argb_u8(if pale { 102 } else { 255 }, r, g, b)
        })
        .collect()
}

/// Widths of slats, which are narrow where the position lets light through.
fn slats(entity: &Entity) -> Vec<f32> {
    const COUNT: usize = 24;
    let open = entity.attr_f64("open_tilt_position").unwrap_or(100.0);
    let angle = |tilt: f64| match (entity.attr_f64("tilt_start_angle"), entity.attr_f64("tilt_end_angle")) {
        (Some(start), Some(end)) => start + (end - start) * tilt / 100.0,
        _ if tilt <= open => if open == 0.0 { 0.0 } else { -90.0 * (open - tilt) / open },
        _ => 90.0 * (tilt - open) / (100.0 - open),
    };
    // The open end is on the left.
    (0..COUNT)
        .rev()
        .map(|i| {
            let closed = (angle((i as f64 + 0.5) / COUNT as f64 * 100.0).abs() / 90.0).min(1.0);
            (0.2 + 0.8 * closed) as f32
        })
        .collect()
}

/// Whole, different positions from 0 to 100.
fn favorite_positions(configured: &Value) -> Vec<i64> {
    let Some(list) = configured.as_array() else { return vec![0, 25, 75, 100] };
    let mut out = vec![];
    for value in list.iter().filter_map(Value::as_f64) {
        let value = value.round().clamp(0.0, 100.0) as i64;
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

/// `1:05:00`, `5:00` or `30`.
fn duration(store: &Store, seconds: i64) -> String {
    let text = format::clock(seconds as f64);
    match seconds {
        1 => format!("{text} {}", format::text(store, "second")),
        2..60 => format!("{text} {}", format::text(store, "seconds")),
        _ => text,
    }
}

/// The names of the speeds, if there are few enough for buttons.
fn fan_speeds(entity: &Entity) -> Vec<String> {
    let step = entity.attr_f64("percentage_step").filter(|s| *s > 0.0).unwrap_or(1.0);
    let count = (100.0 / step).round() as usize + 1;
    match count {
        2 => vec!["off".into(), "on".into()],
        3 => ["off", "low", "high"].map(String::from).to_vec(),
        4 => ["off", "low", "medium", "high"].map(String::from).to_vec(),
        5..=11 => std::iter::once("off".to_string()).chain((1..count).map(|i| i.to_string())).collect(),
        _ => vec![],
    }
}

impl Builder<'_> {
    /// Places features below each other, or in two columns.
    pub(crate) fn features(&mut self, entity: &Entity, features: &[Value], area: Rect, columns: usize, color: Rgb, configured: Option<&str>, turn: f32) {
        let mut y = area.y;
        if columns < 2 {
            for feature in features {
                let h = height(entity, feature);
                self.feature(entity, feature, Rect { y, h, ..area }, color, configured, turn);
                y += h + GAP;
            }
            return;
        }
        // The line between the columns is in the middle of their gap.
        let gap = self.column_gap() + 24.0;
        let w = (area.w - gap) / 2.0;
        for row in features.chunks(2) {
            if let [left, right] = row {
                self.feature(entity, left, Rect { y, w, h: HEIGHT, ..area }, color, configured, turn * 2.0);
                self.feature(entity, right, Rect { x: area.x + w + gap, y, w, h: HEIGHT }, color, configured, turn * 2.0);
                let line = self.palette.line;
                self.passive(Kind::Pill, Rect { x: area.x + area.w / 2.0 - 0.5, y, w: 1.0, h: HEIGHT }, |item| {
                    item.color = line;
                });
            } else {
                self.feature(entity, &row[0], Rect { y, h: HEIGHT, ..area }, color, configured, turn);
            }
            y += HEIGHT + GAP;
        }
    }

    /// Space between the columns of the grid that the card is in.
    pub(crate) fn column_gap(&self) -> f32 {
        if self.in_section { crate::cards::GAP } else { 0.0 }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn feature(&mut self, entity: &Entity, config: &Value, area: Rect, color: Rgb, configured: Option<&str>, turn: f32) {
        let name = kind(config);
        match supported(entity, name) {
            Some(true) => {}
            Some(false) => return,
            None => return self.notice(area, &format!("\"{name}\" is not supported yet")),
        }
        let spot = Spot { entity, config, area, color, unavailable: entity.state == "unavailable", turn };
        let store = self.context.store;
        let id = entity.id.as_str();
        let state = entity.state.as_str();
        let active = color::is_active(entity);
        // Colour of a position: the configured one also counts while it is closed.
        let position_color = || {
            if spot.unavailable {
                return self.disabled;
            }
            let named = configured.and_then(|c| color::named(c, self.disabled));
            named.unwrap_or(0x2196f3)
        };
        match name {
            "climate-hvac-modes" => {
                const ORDER: [&str; 7] = ["off", "fan_only", "dry", "cool", "heat", "heat_cool", "auto"];
                let modes = in_order(&ORDER, &texts(entity, "hvac_modes"));
                let choices = filtered(modes, &config["hvac_modes"])
                    .into_iter()
                    .map(|mode| self.state_choice(&spot, mode, dials::mode_icon(mode), call(id, "set_hvac_mode", json!({"hvac_mode": mode}))))
                    .collect();
                self.modes(&spot, choices, "icons", "mdi:thermostat", None);
            }
            "climate-fan-modes" => self.attribute_modes(&spot, "fan_mode", "fan_modes", "fan_modes", "mdi:fan", None),
            "climate-preset-modes" | "fan-preset-modes" => {
                self.attribute_modes(&spot, "preset_mode", "preset_modes", "preset_modes", "mdi:tune-variant", None);
            }
            "climate-swing-modes" => {
                self.attribute_modes(&spot, "swing_mode", "swing_modes", "swing_modes", "mdi:arrow-oscillating", None);
            }
            "climate-swing-horizontal-modes" => self.attribute_modes(
                &spot, "swing_horizontal_mode", "swing_horizontal_modes", "swing_horizontal_modes", "mdi:arrow-oscillating", None,
            ),
            "humidifier-modes" => self.attribute_modes(&spot, "mode", "available_modes", "modes", "mdi:tune-variant", None),
            "vacuum-fan-speed" => self.attribute_modes(&spot, "fan_speed", "fan_speed_list", "fan_speeds", "mdi:fan", None),
            "light-effect" => self.attribute_modes(&spot, "effect", "effect_list", "effects", "mdi:creation", Some("effect")),
            "media-player-source" => self.attribute_modes(&spot, "source", "source_list", "sources", "", Some("source")),
            "media-player-sound-mode" => {
                self.attribute_modes(&spot, "sound_mode", "sound_mode_list", "sound_modes", "", Some("sound_mode"));
            }
            "water-heater-operation-modes" => {
                const ORDER: [&str; 7] = ["off", "high_demand", "performance", "eco", "heat_pump", "gas", "electric"];
                let modes = in_order(&ORDER, &texts(entity, "operation_list"));
                let choices = filtered(modes, &config["operation_modes"])
                    .into_iter()
                    .map(|mode| {
                        let mut choice = self.state_choice(&spot, mode, "", call(id, "set_operation_mode", json!({"operation_mode": mode})));
                        choice.icon = format::attribute_icon(store, entity, "operation_mode", mode);
                        choice
                    })
                    .collect();
                self.modes(&spot, choices, "icons", "mdi:water-boiler", None);
            }
            "fan-direction" => {
                let choices = ["forward", "reverse"]
                    .map(|direction| self.attribute_choice(&spot, "direction", direction, "set_direction", "direction"))
                    .to_vec();
                self.modes(&spot, choices, "icons", "", None);
            }
            "select-options" => {
                let choices = filtered(texts(entity, "options"), &config["options"])
                    .into_iter()
                    .map(|option| self.state_choice(&spot, option, "", call(id, "select_option", json!({"option": option}))))
                    .collect();
                self.modes(&spot, choices, "dropdown", "", None);
            }
            "humidifier-toggle" => {
                let choices = [("off", "mdi:power"), ("on", "mdi:water-percent")]
                    .map(|(to, icon)| self.state_choice(&spot, to, icon, call(id, &format!("turn_{to}"), Value::Null)))
                    .to_vec();
                self.select(&spot, choices, None);
            }
            "fan-oscillate" => {
                let now = entity.attr("oscillating").and_then(Value::as_bool).unwrap_or(false);
                let choices = [(false, "mdi:arrow-oscillating-off"), (true, "mdi:arrow-oscillating")]
                    .map(|(on, icon)| Choice {
                        label: String::new(),
                        icon: format::glyph(icon),
                        selected: on == now,
                        command: call(id, "oscillate", json!({"oscillating": on})),
                    })
                    .to_vec();
                self.select(&spot, choices, None);
            }
            "fan-speed" => self.fan_speed(&spot, active),
            "alarm-modes" => self.alarm(&spot),
            "toggle" => {
                let (on, off) = match entity.domain() {
                    "light" => ("mdi:lightbulb-on", "mdi:lightbulb-off"),
                    "fan" => ("mdi:fan", "mdi:fan-off"),
                    "siren" => ("mdi:volume-high", "mdi:volume-off"),
                    _ => ("mdi:power", "mdi:power-off"),
                };
                let commands = [call(id, "turn_off", Value::Null), call(id, "turn_on", Value::Null)];
                if assumed(entity) || state == "unknown" {
                    let [turn_off, turn_on] = commands;
                    let button = |icon, command, active| Button {
                        icon,
                        press: Some(Press::Call(command)),
                        disabled: spot.unavailable,
                        active,
                        ..Default::default()
                    };
                    let buttons = vec![
                        button(off, turn_off, (state == "off").then_some(color)),
                        button(on, turn_on, (state == "on").then_some(color)),
                    ];
                    self.buttons(area, buttons);
                } else {
                    self.switch(&spot, state == "on", [off, on], commands);
                }
            }
            "valve-open-close" => {
                let open = matches!(state, "open" | "opening" | "closing");
                let position = entity.attr_f64("current_position");
                let sure = !assumed(entity);
                if !sure || state == "unknown" {
                    let color = |is: bool, active: bool| is.then_some(if active { 0x2196f3 } else { 0x9e9e9e });
                    let mut buttons = vec![];
                    if supports(entity, 2) {
                        buttons.push(Button {
                            icon: "mdi:valve-closed",
                            press: Some(Press::Call(call(id, "close_valve", Value::Null))),
                            disabled: spot.unavailable || sure && position == Some(0.0),
                            active: color(state == "closed", false),
                            ..Default::default()
                        });
                    }
                    if supports(entity, 8) {
                        buttons.push(self.plain(&spot, "mdi:stop", "stop_valve", true));
                    }
                    if supports(entity, 1) {
                        buttons.push(Button {
                            icon: "mdi:valve-open",
                            press: Some(Press::Call(call(id, "open_valve", Value::Null))),
                            disabled: spot.unavailable || sure && position == Some(100.0),
                            active: color(open, true),
                            ..Default::default()
                        });
                    }
                    self.buttons(area, buttons);
                } else {
                    let commands = [call(id, "close_valve", Value::Null), call(id, "open_valve", Value::Null)];
                    self.switch(&spot, open, ["mdi:valve-closed", "mdi:valve-open"], commands);
                }
            }
            "cover-open-close" => {
                let position = entity.attr_f64("current_position");
                let open = position.map_or(state == "open", |p| p == 100.0);
                let closed = position.map_or(state == "closed", |p| p == 0.0);
                let (opens, closes) = match entity.attr_str("device_class") {
                    Some("door") => ("mdi:door-open", "mdi:door-closed"),
                    Some("gate") => ("mdi:gate-open", "mdi:gate"),
                    Some("curtain") => ("mdi:arrow-expand-horizontal", "mdi:arrow-collapse-horizontal"),
                    Some("awning") => ("mdi:arrow-down", "mdi:arrow-up"),
                    _ => ("mdi:arrow-up", "mdi:arrow-down"),
                };
                let mut buttons = vec![];
                if supports(entity, 1) {
                    buttons.push(self.plain(&spot, opens, "open_cover", assumed(entity) || !open && state != "opening"));
                }
                if supports(entity, 8) {
                    buttons.push(self.plain(&spot, "mdi:stop", "stop_cover", true));
                }
                if supports(entity, 2) {
                    buttons.push(self.plain(&spot, closes, "close_cover", assumed(entity) || !closed && state != "closing"));
                }
                self.buttons(area, buttons);
            }
            "cover-tilt" => {
                let tilt = entity.attr_f64("current_tilt_position");
                let open = tilt.is_some() && tilt == entity.attr_f64("open_tilt_position").or(Some(100.0));
                let closed = tilt.is_some_and(|tilt| match entity.attr("closed_tilt_positions").and_then(Value::as_array) {
                    Some(list) => list.iter().any(|p| p.as_f64() == Some(tilt)),
                    None => tilt == 0.0,
                });
                let mut buttons = vec![];
                for (feature, icon, service, enabled) in [
                    (16, "mdi:arrow-top-right", "open_cover_tilt", assumed(entity) || !open),
                    (64, "mdi:stop", "stop_cover_tilt", true),
                    (32, "mdi:arrow-bottom-left", "close_cover_tilt", assumed(entity) || !closed),
                ] {
                    if supports(entity, feature) {
                        buttons.push(self.plain(&spot, icon, service, enabled));
                    }
                }
                self.buttons(area, buttons);
            }
            "cover-position" | "valve-position" => {
                let value = if active { entity.attr_f64("current_position").unwrap_or(0.0) } else { 0.0 };
                let color = position_color();
                self.slider(&spot, Field::Position, 1, (0.0, 100.0, 1.0), Some(value.round()), color, |slide| {
                    slide.inverted = true;
                    slide.handle = true;
                });
            }
            "cover-tilt-position" => {
                let value = entity.attr_f64("current_tilt_position").unwrap_or(0.0).round();
                let color = position_color();
                self.slider(&spot, Field::Tilt, 1, (0.0, 100.0, 1.0), Some(value), color, |slide| {
                    slide.inverted = true;
                    slide.mode = 1;
                    slide.slats = ModelRc::new(VecModel::from(slats(entity)));
                });
            }
            "cover-position-favorite" => self.favorites(&spot, "cover", "favorite_positions", "current_position", "set_cover_position", "position"),
            "cover-tilt-favorite" => {
                self.favorites(&spot, "cover", "favorite_tilt_positions", "current_tilt_position", "set_cover_tilt_position", "tilt_position");
            }
            "valve-position-favorite" => {
                self.favorites(&spot, "valve", "favorite_positions", "current_position", "set_valve_position", "position");
            }
            "light-brightness" => {
                let value = entity.attr_f64("brightness").map(|b| (b / 2.55).round().max(1.0));
                self.slider(&spot, Field::Brightness, 1, (1.0, 100.0, 1.0), value, color, |slide| slide.handle = active);
            }
            "light-color-temp" => {
                let min = entity.attr_f64("min_color_temp_kelvin").unwrap_or(2700.0);
                let max = entity.attr_f64("max_color_temp_kelvin").unwrap_or(6500.0);
                let colors = (0..=10).map(|i| kelvin(min + (max - min) * f64::from(i) / 10.0)).collect();
                let value = entity.attr_f64("color_temp_kelvin");
                self.slider(&spot, Field::ColorTemp, 1, (min, max, 1.0), value, color, |slide| {
                    slide.mode = 1;
                    slide.unit = " K".into();
                    slide.colors = ModelRc::new(VecModel::from(gradient(colors, !active)));
                    slide.track = Color::default();
                });
            }
            "light-color" => self.light_color(&spot, active),
            "light-color-favorites" => self.light_favorites(&spot),
            "target-temperature" => self.target_temperature(&spot),
            "target-humidity" => {
                let limits = (
                    entity.attr_f64("min_humidity").unwrap_or(0.0),
                    entity.attr_f64("max_humidity").unwrap_or(100.0),
                    entity.attr_f64("target_humidity_step").filter(|s| *s > 0.0).unwrap_or(1.0),
                );
                let value = entity.attr_f64("humidity");
                if config["style"] == "buttons" {
                    self.numbers(&spot, area, Field::Humidity, 1, limits, value, "%", None);
                } else {
                    self.slider(&spot, Field::Humidity, 1, limits, value, color, |_| {});
                }
            }
            "numeric-input" => {
                let limits = (
                    entity.attr_f64("min").unwrap_or(0.0),
                    entity.attr_f64("max").unwrap_or(100.0),
                    entity.attr_f64("step").filter(|s| *s > 0.0).unwrap_or(1.0),
                );
                let value = state.parse().ok();
                let unit = entity.attr_str("unit_of_measurement").unwrap_or("");
                if config["style"] == "buttons" {
                    self.numbers(&spot, area, Field::Number, 1, limits, value, unit, None);
                } else {
                    let unit = if unit.is_empty() { String::new() } else { format::with_unit(String::new(), unit, &store.locale) };
                    self.slider(&spot, Field::Number, 1, limits, value, color, |slide| slide.unit = unit.into());
                }
            }
            "media-player-volume-slider" | "media-player-volume-buttons" => {
                let mut area = area;
                if supports(entity, 8) && flag(&config["show_mute_button"], true) {
                    area.w -= HEIGHT + GAP;
                    let place = Rect { x: area.x + area.w + GAP, w: HEIGHT, ..area };
                    let muted = entity.attr("is_volume_muted") == Some(&Value::Bool(true));
                    self.buttons(place, vec![Button {
                        icon: if muted { "mdi:volume-off" } else { "mdi:volume-high" },
                        press: Some(Press::Call(call(id, "volume_mute", json!({"is_volume_muted": !muted})))),
                        disabled: spot.unavailable,
                        ..Default::default()
                    }]);
                }
                let spot = Spot { area, ..spot };
                let value = entity.attr_f64("volume_level").map(|v| (v * 100.0).round());
                if name == "media-player-volume-slider" {
                    self.slider(&spot, Field::Volume, 1, (0.0, 100.0, 1.0), value, color, |slide| slide.handle = active);
                } else {
                    let step = config["step"].as_f64().filter(|s| *s > 0.0).unwrap_or(5.0);
                    self.numbers(&spot, area, Field::Volume, 1, (0.0, 100.0, step), value, "%", None);
                }
            }
            "media-player-playback" => self.playback(&spot, active),
            "lock-commands" => {
                let waiting = matches!(state, "opening" | "unlocking" | "locking");
                let button = |service: &'static str, icon, done: bool| Button {
                    icon,
                    press: Some(self.lock_press(entity, service)),
                    disabled: spot.unavailable || !assumed(entity) && (done || waiting),
                    ..Default::default()
                };
                let buttons = vec![
                    button("lock", "mdi:lock", state == "locked"),
                    button("unlock", "mdi:lock-open-variant", state == "unlocked"),
                ];
                self.buttons(area, buttons);
            }
            "lock-open-door" => self.open_door(&spot),
            "button" => {
                let service = if matches!(entity.domain(), "button" | "input_button") { "press" } else { "turn_on" };
                let data = &config["data"];
                let more = if data.is_object() { json!({"variables": data}) } else { Value::Null };
                let mut press = Press::Call(call(id, service, more));
                if entity.domain() == "script" && let Press::Call(command) = press {
                    self.need(crate::store::Feed::Forms);
                    press = Press::Run { script: id.to_string(), strict: true, given: data.clone(), command };
                }
                self.buttons(area, vec![Button {
                    text: config["action_name"].as_str().unwrap_or(format::text(store, "press")).to_string(),
                    press: Some(press),
                    disabled: spot.unavailable,
                    ..Default::default()
                }]);
            }
            "counter-actions" => {
                let value: Option<f64> = state.parse().ok();
                let at = |key: &str| value.is_some() && value == entity.attr_f64(key);
                self.commands(&spot, "actions", &["decrement", "reset", "increment"], |action| match action {
                    "decrement" => Some(("mdi:minus", "decrement", !at("minimum"))),
                    "reset" => Some(("mdi:restore", "reset", true)),
                    "increment" => Some(("mdi:plus", "increment", !at("maximum"))),
                    _ => None,
                });
            }
            "timer-actions" => self.commands(&spot, "actions", &["start", "pause", "cancel"], |action| match action {
                "start" if state == "active" => Some(("mdi:restart", "start", true)),
                "start" => Some(("mdi:play", "start", true)),
                "pause" => Some(("mdi:pause", "pause", state == "active")),
                "cancel" => Some(("mdi:stop", "cancel", state != "idle")),
                "finish" => Some(("mdi:flag-checkered", "finish", state != "idle")),
                _ => None,
            }),
            "timer-presets" => {
                let presets = store.options.get(id).map(|o| &o["timer"]["presets"]).and_then(Value::as_array);
                let mut seconds: Vec<i64> = vec![];
                for value in presets.into_iter().flatten().filter_map(Value::as_f64) {
                    let value = value.floor() as i64;
                    if value > 0 && !seconds.contains(&value) {
                        seconds.push(value);
                    }
                }
                let start = |s: i64| call(id, "start", json!({"duration": s}));
                if seconds.is_empty() {
                } else if config["style"] == "dropdown" {
                    let choices = seconds
                        .into_iter()
                        .map(|s| Choice { label: duration(store, s), icon: String::new(), selected: false, command: start(s) })
                        .collect();
                    self.dropdown(&spot, choices, "mdi:timer-outline", Some("presets"));
                } else {
                    let buttons = seconds
                        .into_iter()
                        .map(|s| Button { text: duration(store, s), press: Some(Press::Call(start(s))), disabled: spot.unavailable, ..Default::default() })
                        .collect();
                    self.buttons(area, buttons);
                }
            }
            "vacuum-commands" => {
                let docked = matches!(state, "docked" | "off" | "idle");
                self.commands(&spot, "commands", &["start_pause", "stop", "return_home"], |command| {
                    let can = |feature: u64| supports(entity, feature);
                    match command {
                        "start_pause" if !can(4 | 8192) => None,
                        "start_pause" if !can(4096) && !can(8192) => Some(("mdi:play-pause", "start_pause", true)),
                        "start_pause" if matches!(state, "cleaning" | "on") && can(4) => Some(("mdi:pause", "pause", true)),
                        "start_pause" => Some(("mdi:play", "start", !matches!(state, "cleaning" | "on"))),
                        "stop" if can(8) => Some(("mdi:stop", "stop", !docked)),
                        "clean_spot" if can(1024) => Some(("mdi:target-variant", "clean_spot", true)),
                        "locate" if can(512) => Some(("mdi:map-marker", "locate", true)),
                        "return_home" if can(16) => Some(("mdi:home-import-outline", "return_to_base", state != "returning")),
                        _ => None,
                    }
                });
            }
            "lawn-mower-commands" => {
                self.commands(&spot, "commands", &["start_pause", "stop", "dock"], |command| match command {
                    "start_pause" if !supports(entity, 1 | 2) => None,
                    "start_pause" if state == "mowing" && supports(entity, 2) => Some(("mdi:pause", "pause", true)),
                    "start_pause" => Some(("mdi:play", "start_mowing", supports(entity, 1) && state != "mowing")),
                    "stop" if supports(entity, 8) => Some(("mdi:stop", "stop", !matches!(state, "docked" | "idle"))),
                    "dock" if supports(entity, 4) => Some(("mdi:home-import-outline", "dock", state != "docked")),
                    _ => None,
                });
            }
            "update-actions" => {
                let latest = entity.attr_str("latest_version");
                let skipped = latest.is_some() && latest == entity.attr_str("skipped_version");
                let installing = match entity.attr("in_progress") {
                    Some(Value::Bool(yes)) => *yes,
                    Some(Value::Number(_)) => true,
                    _ => false,
                };
                let mut skip = self.plain(&spot, "mdi:cancel", "skip", active && !skipped && !installing);
                skip.press = Some(Press::Call(call(id, "skip", Value::Null)));
                let backup = supports(entity, 8) && config["backup"] == "yes";
                self.buttons(area, vec![skip, Button {
                    icon: "mdi:cellphone-arrow-down",
                    press: Some(Press::Call(call(id, "install", json!({"backup": backup})))),
                    disabled: spot.unavailable || installing || !active && !skipped,
                    ..Default::default()
                }]);
            }
            "bar-gauge" => {
                let (min, max) = (config["min"].as_f64().unwrap_or(0.0), config["max"].as_f64().unwrap_or(100.0));
                let Some(value) = state.parse::<f64>().ok().filter(|_| min < max) else { return };
                let levels = dials::levels(config, self.disabled);
                let color = rgb(levels.iter().rev().find(|l| value >= l.0).map_or(color, |l| l.1));
                self.passive(Kind::Slide, area, |item| {
                    item.slide = Slide {
                        mode: 3,
                        max: 1.0,
                        has_value: true,
                        value: ((value - min) / (max - min)).clamp(0.0, 1.0) as f32,
                        color,
                        track: color.with_alpha(0.2),
                        ..Default::default()
                    };
                });
            }
            "temperature-forecast" => self.forecast_feature(&spot, false),
            "precipitation-forecast" => self.forecast_feature(&spot, true),
            "date-set" => self.buttons(area, vec![Button {
                text: format::text(store, "set_date").to_string(),
                press: Some(Press::Date(id.into())),
                disabled: matches!(state, "unavailable" | "unknown"),
                ..Default::default()
            }]),
            "trend-graph" => {
                let footer = Footer::trend(&entity.id, config);
                let mut canvas = Canvas::default();
                let readings = self.readings(&footer);
                if !sparkline::draw(&mut canvas, &footer, &readings, self.now, 0.0, area.h, (area.w, area.h), 8.0, rgb(color)) {
                    let text = format::text(store, "no_history");
                    canvas.text(text, area.w / 2.0, area.h / 2.0, 14.0, self.palette.text, false, Align::Center);
                }
                let quiet = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
                self.canvas(area, canvas, false, 0.0, quiet);
            }
            _ => {}
        }
    }

    // ----- Building blocks -----

    /// Text of a control, which is a little darker than other text.
    fn control_text(&self) -> Color {
        self.palette.text.with_alpha(0.84)
    }

    pub(crate) fn track(&self) -> Color {
        self.palette.disabled.with_alpha(0.2)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn press(&mut self, area: Rect, back: Color, ink: Color, icon: &str, size: f32, mut labels: Canvas, press: Option<Press>, dial: Option<DialSpec>) {
        self.turn(&mut labels, area.w);
        let tappable = press.is_some();
        let actions = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), press, dial, ..Default::default() };
        self.push(Kind::Option, area, |item| {
            item.color = back;
            item.ink = ink;
            item.icon = icon.into();
            item.icon_size = size;
            item.tappable = tappable;
            if !labels.labels.is_empty() {
                item.key = labels.key().into();
                item.labels = ModelRc::new(VecModel::from(labels.labels));
            }
        }, actions);
    }

    fn buttons(&mut self, area: Rect, buttons: Vec<Button>) {
        let count = buttons.len().max(1) as f32;
        let w = ((area.w - GAP * (count - 1.0)) / count).max(0.0);
        for (index, button) in buttons.into_iter().enumerate() {
            let place = Rect { x: area.x + (w + GAP) * index as f32, w, ..area };
            let back = match button.active {
                Some(color) if !button.disabled => rgb(color),
                _ => self.track(),
            };
            let ink = match button.active {
                _ if button.disabled => rgb(self.disabled).with_alpha(0.95),
                Some(_) => Color::from_rgb_u8(255, 255, 255),
                None => self.palette.text.with_alpha(0.95),
            };
            let mut labels = Canvas::default();
            if !button.text.is_empty() {
                let color = if button.disabled { rgb(self.disabled) } else { self.control_text() };
                let text = fit(&button.text, 14.0, true, w - 8.0);
                labels.text(&text, w / 2.0, area.h / 2.0, 14.0, color, true, Align::Center);
            }
            let icon = if button.icon.is_empty() { String::new() } else { format::glyph(button.icon) };
            self.press(place, back, ink, &icon, 20.0, labels, button.press.filter(|_| !button.disabled), None);
        }
    }

    fn plain(&self, spot: &Spot, icon: &'static str, service: &str, enabled: bool) -> Button {
        Button {
            icon,
            press: Some(Press::Call(call(&spot.entity.id, service, Value::Null))),
            disabled: spot.unavailable || !enabled,
            ..Default::default()
        }
    }

    /// Buttons for the configured or default commands. `look` returns icon,
    /// service and whether it is enabled, or nothing if there is no such command.
    fn commands(&mut self, spot: &Spot, key: &str, default: &[&'static str], look: impl Fn(&str) -> Option<(&'static str, &'static str, bool)>) {
        let wanted: Vec<&str> = match spot.config[key].as_array() {
            Some(list) => list.iter().filter_map(Value::as_str).collect(),
            None => default.to_vec(),
        };
        let buttons = wanted
            .into_iter()
            .filter_map(look)
            .map(|(icon, service, enabled)| self.plain(spot, icon, service, enabled))
            .collect();
        self.buttons(spot.area, buttons);
    }

    fn switch(&mut self, spot: &Spot, on: bool, icons: [&'static str; 2], commands: [Command; 2]) {
        let area = spot.area;
        let color = rgb(spot.color);
        let faded = if spot.unavailable { 0.5 } else { 1.0 };
        self.passive(Kind::Pill, area, |item| item.color = color.with_alpha(0.2 * faded));
        let thumb = Rect { x: area.x + if on { area.w / 2.0 } else { 0.0 }, w: area.w / 2.0, ..area };
        let white = Color::from_rgb_u8(255, 255, 255).with_alpha(faded);
        let icon = format::glyph(icons[usize::from(on)]);
        self.press(thumb, color.with_alpha(faded), white, &icon, 20.0, Canvas::default(), None, None);
        let [turn_off, turn_on] = commands;
        let press = Press::Call(if on { turn_off } else { turn_on });
        let clear = Color::default();
        self.press(area, clear, clear, "", 0.0, Canvas::default(), Some(press).filter(|_| !spot.unavailable), None);
    }

    /// One of several options side by side. `track` replaces the grey behind them.
    fn select(&mut self, spot: &Spot, choices: Vec<Choice>, track: Option<Color>) {
        let area = spot.area;
        let track = track.unwrap_or(self.track());
        self.passive(Kind::Pill, area, |item| item.color = track);
        let w = area.w / choices.len().max(1) as f32;
        let white = Color::from_rgb_u8(255, 255, 255);
        for (index, choice) in choices.into_iter().enumerate() {
            let place = Rect { x: area.x + w * index as f32, w, ..area };
            let (back, ink) = match (choice.selected, spot.unavailable) {
                (true, true) => (self.palette.disabled, self.palette.card),
                (true, false) => (rgb(spot.color), white),
                (false, true) => (Color::default(), self.palette.disabled),
                (false, false) => (Color::default(), self.palette.text),
            };
            let mut labels = Canvas::default();
            if choice.icon.is_empty() {
                // Two lines at most.
                let room = w - 8.0;
                let words = wrap(&choice.label, 14.0, room);
                let mut lines = vec![words.first().cloned().unwrap_or_default()];
                if words.len() > 1 {
                    lines.push(words[1..].join(" "));
                }
                let top = area.h / 2.0 - 8.4 * (lines.len() as f32 - 1.0);
                for (n, line) in lines.iter().enumerate() {
                    // A little too wide is allowed, as in the original.
                    let line = if text_width(line, 14.0, true) > room + 4.0 { fit(line, 14.0, true, room) } else { line.clone() };
                    labels.text(&line, w / 2.0, top + 16.8 * n as f32, 14.0, ink, true, Align::Center);
                }
            }
            let press = Some(Press::Call(choice.command)).filter(|_| !choice.selected && !spot.unavailable);
            self.press(place, back, ink, &choice.icon, 20.0, labels, press, None);
        }
    }

    /// A field that opens a list. `label` is a small line above the value.
    pub(crate) fn dropdown(&mut self, spot: &Spot, choices: Vec<Choice>, icon: &str, label: Option<&'static str>) {
        let area = spot.area;
        let (text, ink) = if spot.unavailable {
            (self.palette.disabled, self.palette.disabled)
        } else {
            (self.control_text(), self.palette.text)
        };
        let current = choices.iter().find(|c| c.selected);
        let icon = match current {
            Some(choice) if !choice.icon.is_empty() => choice.icon.clone(),
            _ if icon.is_empty() => String::new(),
            _ => format::glyph(icon),
        };
        let mut labels = Canvas::default();
        let mut x = 20.0;
        if !icon.is_empty() {
            labels.icon(&icon, 20.0, area.h / 2.0, 20.0, ink);
            x = 40.0;
        }
        let room = (area.w - x - 40.0).max(0.0);
        let label = label.map(|key| format::text(self.context.store, key));
        let middle = area.h / 2.0;
        let mut line = |text_: &str, y: f32, size: f32| {
            labels.text(&fit(text_, size, false, room), x, y, size, text, false, Align::Left);
        };
        match (label, current) {
            (Some(label), Some(choice)) => {
                line(label, middle - 8.0, 12.0);
                line(&choice.label, middle + 7.0, 14.0);
            }
            (None, Some(choice)) => line(&choice.label, middle, 14.0),
            (Some(label), None) => line(label, middle, 14.0),
            (None, None) => {}
        }
        labels.icon(&format::glyph("mdi:menu-down"), area.w - 20.0, middle, 20.0, ink);
        let press = (!spot.unavailable && !choices.is_empty()).then_some(Press::Menu(choices));
        self.press(area, self.track(), ink, "", 20.0, labels, press, None);
    }

    pub(crate) fn state_choice(&self, spot: &Spot, state: &str, icon: &str, command: Command) -> Choice {
        let other = Entity { state: state.to_string(), ..spot.entity.clone() };
        Choice {
            label: format::state(self.context.store, &other),
            icon: if icon.is_empty() { String::new() } else { format::glyph(icon) },
            selected: spot.entity.state == state,
            command,
        }
    }

    fn attribute_choice(&self, spot: &Spot, key: &str, value: &str, service: &str, field: &str) -> Choice {
        let store = self.context.store;
        Choice {
            label: format::attribute_value(store, spot.entity, key, value),
            icon: format::attribute_icon(store, spot.entity, key, value),
            selected: spot.entity.attr_str(key) == Some(value),
            command: call(&spot.entity.id, service, json!({field: value})),
        }
    }

    /// Modes that the entity lists in one attribute, with the current one in another.
    fn attribute_modes(&mut self, spot: &Spot, key: &str, list: &str, wanted: &str, icon: &str, label: Option<&'static str>) {
        // An empty list means all for those that have a visible label.
        let configured = &spot.config[wanted];
        let all = Value::Null;
        let configured = if label.is_some() && configured.as_array().is_some_and(Vec::is_empty) { &all } else { configured };
        let service = match key {
            "effect" => "turn_on".to_string(),
            "source" | "sound_mode" => format!("select_{key}"),
            _ => format!("set_{key}"),
        };
        let icons = !matches!(key, "source" | "sound_mode" | "fan_speed");
        let choices = filtered(texts(spot.entity, list), configured)
            .into_iter()
            .map(|value| {
                let mut choice = self.attribute_choice(spot, key, value, &service, key);
                if !icons {
                    choice.icon.clear();
                }
                choice
            })
            .collect();
        self.modes(spot, choices, "dropdown", icon, label);
    }

    fn modes(&mut self, spot: &Spot, mut choices: Vec<Choice>, default: &str, icon: &str, label: Option<&'static str>) {
        let style = spot.config["style"].as_str().unwrap_or(default);
        let feature = kind(spot.config);
        let labelled = feature == "select-options";
        let no_icons = label.is_some() || labelled || feature == "vacuum-fan-speed";
        match style {
            "icons" if !no_icons => self.select(spot, choices, None),
            "buttons" if labelled => {
                choices.iter_mut().for_each(|c| c.icon.clear());
                self.select(spot, choices, None);
            }
            _ => self.dropdown(spot, choices, icon, label),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn slider(&mut self, spot: &Spot, field: Field, target: i32, (min, max, step): (f64, f64, f64), value: Option<f64>, color: Rgb, more: impl FnOnce(&mut Slide)) {
        let store = self.context.store;
        let mut slide = Slide {
            min: min as f32,
            max: max as f32,
            step: step as f32,
            target,
            has_value: value.is_some(),
            value: value.unwrap_or(min).clamp(min, max.max(min)) as f32,
            disabled: spot.unavailable,
            color: rgb(color),
            track: rgb(color).with_alpha(0.2),
            unit: format::with_unit(String::new(), "%", &store.locale).into(),
            separator: store.locale.decimal.into(),
            group: store.locale.group.into(),
            turn: 1.0,
            ..Default::default()
        };
        more(&mut slide);
        let actions = Actions {
            tap: none(),
            hold: none(),
            icon_tap: none(),
            icon_hold: none(),
            dial: Some(DialSpec { entity: spot.entity.id.clone(), field, min, max, step }),
            ..Default::default()
        };
        self.push(Kind::Slide, spot.area, |item| {
            let list = |colors: &ModelRc<Color>| colors.iter().fold(String::new(), |all, c| format!("{all}{c:?}"));
            item.key = format!("{}{:?}", list(&slide.colors), slide.slats.iter().collect::<Vec<_>>()).into();
            item.slide = slide;
        }, actions);
    }

    /// A number with minus and plus. `digits` is a fixed number of decimals.
    #[allow(clippy::too_many_arguments)]
    fn numbers(&mut self, spot: &Spot, area: Rect, field: Field, target: i32, (min, max, step): (f64, f64, f64), value: Option<f64>, unit: &str, digits: Option<usize>) {
        const WIDTH: f32 = 35.0;
        let language = &self.context.store.locale;
        let number = value.map(|v| format::rounded(v, digits.unwrap_or(0), digits.unwrap_or(2), language)).unwrap_or_default();
        let text = if unit.is_empty() || area.w <= 100.0 {
            number
        } else if number.is_empty() {
            format::with_unit(String::new(), unit, language)
        } else {
            format::with_unit(number, unit, language)
        };
        let color = if spot.unavailable { self.palette.disabled } else { self.control_text() };
        let mut labels = Canvas::default();
        labels.text(&text, area.w / 2.0, area.h / 2.0, 14.0, color, true, Align::Center);
        let track = self.track();
        self.turn(&mut labels, area.w);
        self.passive(Kind::Pill, area, |item| {
            item.color = track;
            item.key = labels.key().into();
            item.labels = ModelRc::new(VecModel::from(labels.labels));
        });
        let spec = DialSpec { entity: spot.entity.id.clone(), field, min, max, step };
        for (up, icon) in [(false, "mdi:minus"), (true, "mdi:plus")] {
            let end = value.is_some_and(|v| if up { v >= max } else { v <= min });
            let place = Rect { x: if up { area.x + area.w - WIDTH } else { area.x }, w: WIDTH, ..area };
            let ink = match (spot.unavailable, end) {
                (true, _) => self.palette.disabled.with_alpha(0.4),
                (false, true) => self.palette.text.with_alpha(0.4),
                (false, false) => self.palette.text,
            };
            let press = (!spot.unavailable && !end).then_some(Press::Step { target, up });
            self.press(place, Color::default(), ink, &format::glyph(icon), 16.0, Canvas::default(), press, Some(spec.clone()));
        }
    }

    // ----- Features with more to decide -----

    fn target_temperature(&mut self, spot: &Spot) {
        let (entity, area) = (spot.entity, spot.area);
        let store = self.context.store;
        let unit = store.temperature_unit.clone();
        let step = entity.attr_f64("target_temp_step").filter(|s| *s > 0.0).unwrap_or(if unit == "°F" { 1.0 } else { 0.5 });
        let digits = step.to_string().split_once('.').map_or(0, |(_, d)| d.len());
        let min = entity.attr_f64("min_temp").unwrap_or(7.0);
        let max = entity.attr_f64("max_temp").unwrap_or(35.0);
        let slider = spot.config["style"] == "slider";
        let known = |key: &str| entity.attr_f64(key).filter(|_| !spot.unavailable);
        // The colour of the state, also if the card has another one.
        let color = color::state_color(entity, self.disabled).unwrap_or(spot.color);
        let range = known("target_temp_low").zip(known("target_temp_high"));
        let parts: Vec<(i32, Option<f64>, f64, f64)> = match (known("temperature"), range) {
            (Some(value), _) if supports(entity, 1) => vec![(1, Some(value), min, max)],
            (_, Some((low, high))) if entity.domain() == "climate" && supports(entity, 2) => {
                vec![(2, Some(low), min, high.min(max)), (3, Some(high), low.max(min), max)]
            }
            _ => vec![(1, None, min, max)],
        };
        let count = parts.len() as f32;
        let w = (area.w - GAP * (count - 1.0)) / count;
        for (index, (target, value, low, high)) in parts.into_iter().enumerate() {
            let area = Rect { x: area.x + (w + GAP) * index as f32, w, ..area };
            if slider {
                let spot = Spot { area, unavailable: value.is_none(), ..*spot };
                let suffix = format::with_unit(String::new(), &unit, &store.locale);
                self.slider(&spot, Field::Temperature, target, (min, max, step), value, color, |slide| slide.unit = suffix.into());
            } else {
                self.numbers(spot, area, Field::Temperature, target, (low, high, step), value, &unit, Some(digits));
            }
        }
    }

    fn fan_speed(&mut self, spot: &Spot, active: bool) {
        let entity = spot.entity;
        let step = entity.attr_f64("percentage_step").filter(|s| *s > 0.0).unwrap_or(1.0);
        let percentage = if active { entity.attr_f64("percentage").unwrap_or(0.0) } else { 0.0 };
        let speeds = fan_speeds(entity);
        let default = !speeds.is_empty() && speeds.len() <= 6;
        let buttons = match spot.config["style"].as_str() {
            Some(style) if speeds.len() >= 3 => style == "buttons",
            _ => default,
        };
        if !buttons || spot.area.w < speeds.len() as f32 * 24.0 {
            return self.slider(spot, Field::Percentage, 1, (0.0, 100.0, step), Some(percentage.round()), spot.color, |_| {});
        }
        let current = Some((percentage / step).round() as usize).filter(|i| *i < speeds.len()).unwrap_or(0);
        let choices = speeds
            .iter()
            .enumerate()
            .map(|(index, speed)| {
                let icon = match (speed.as_str(), index) {
                    ("off", _) => "mdi:fan-off",
                    ("on", _) => "mdi:fan",
                    ("low" | "medium" | "high", 1) => "mdi:fan-speed-1",
                    ("low" | "medium" | "high", 2) => "mdi:fan-speed-2",
                    ("low" | "medium" | "high", _) => "mdi:fan-speed-3",
                    _ => "",
                };
                Choice {
                    label: speed.clone(),
                    icon: if icon.is_empty() { String::new() } else { format::glyph(icon) },
                    selected: index == current,
                    command: call(&entity.id, "set_percentage", json!({"percentage": (index as f64 * step).floor()})),
                }
            })
            .collect();
        self.select(spot, choices, Some(rgb(spot.color).with_alpha(0.2)));
    }

    /// Icon and action for a mode of an alarm.
    pub(crate) fn alarm_press(&self, entity: &Entity, mode: &str) -> Option<(&'static str, Press)> {
        let store = self.context.store;
        let (_, _, icon, service) = ALARM_MODES.into_iter().find(|m| m.0 == mode)?;
        let has_default = store.options.get(&entity.id).is_some_and(|o| !o["alarm_control_panel"]["default_code"].is_null());
        let command = call(&entity.id, service, Value::Null);
        let disarm = mode == "disarmed";
        let required = disarm || entity.attr("code_arm_required") == Some(&Value::Bool(true));
        Some((icon, match entity.attr_str("code_format") {
            Some(format) if required && !has_default => Press::Code {
                title: format::text(store, if disarm { "disarm" } else { "arm" }).to_string(),
                numeric: format == "number",
                command,
            },
            _ => Press::Call(command),
        }))
    }

    fn alarm(&mut self, spot: &Spot) {
        let entity = spot.entity;
        if matches!(entity.state.as_str(), "triggered" | "arming" | "pending") {
            let press = self.alarm_press(entity, "disarmed").map(|(_, press)| press);
            return self.buttons(spot.area, vec![Button { icon: "mdi:shield-off", press, ..Default::default() }]);
        }
        let available: Vec<&str> = ALARM_MODES.iter().filter(|m| m.1 == 0 || supports(entity, m.1)).map(|m| m.0).collect();
        let modes = filtered(available, &spot.config["modes"]);
        let color = color::state_color(entity, self.disabled).unwrap_or(spot.color);
        let track = self.track();
        let area = spot.area;
        self.passive(Kind::Pill, area, |item| item.color = track);
        let w = area.w / modes.len().max(1) as f32;
        for (index, mode) in modes.into_iter().enumerate() {
            let Some((icon, press)) = self.alarm_press(entity, mode) else { continue };
            let selected = entity.state == mode;
            let place = Rect { x: area.x + w * index as f32, w, ..area };
            let (back, ink) = match (selected, spot.unavailable) {
                (true, _) => (rgb(color), Color::from_rgb_u8(255, 255, 255)),
                (false, true) => (Color::default(), self.palette.disabled),
                (false, false) => (Color::default(), self.palette.text),
            };
            let press = Some(press).filter(|_| !selected && !spot.unavailable);
            self.press(place, back, ink, &format::glyph(icon), 20.0, Canvas::default(), press, None);
        }
    }

    pub(crate) fn lock_press(&self, entity: &Entity, service: &'static str) -> Press {
        let store = self.context.store;
        let command = call(&entity.id, service, Value::Null);
        let has_default = store.options.get(&entity.id).is_some_and(|o| !o["lock"]["default_code"].is_null());
        if entity.attr_str("code_format").is_some() && !has_default {
            Press::Code { title: format::text(store, service).to_string(), numeric: false, command }
        } else {
            Press::Call(command)
        }
    }

    fn open_door(&mut self, spot: &Spot) {
        let (entity, area, store) = (spot.entity, spot.area, self.context.store);
        let asked = store.doors.get(&entity.id).filter(|(_, until)| *until > self.now).map(|(done, _)| *done);
        if asked == Some(true) {
            let green = Color::from_rgb_u8(0x43, 0xa0, 0x47);
            let text = format::text(store, "door_done");
            let mut canvas = Canvas::default();
            let left = (area.w - text_width(text, 14.0, true) - 32.0) / 2.0;
            canvas.icon(&format::glyph("mdi:check"), left + 12.0, area.h / 2.0, 24.0, green);
            canvas.text(text, left + 32.0, area.h / 2.0, 14.0, green, true, Align::Left);
            let clear = Color::default();
            return self.press(area, clear, clear, "", 0.0, canvas, None, None);
        }
        let state = entity.state.as_str();
        let waiting = matches!(state, "open" | "opening" | "unlocking" | "locking");
        let disabled = spot.unavailable || !assumed(entity) && waiting;
        let confirm = asked == Some(false);
        let mut labels = Canvas::default();
        let color = if disabled { rgb(self.disabled) } else { self.control_text() };
        let text = fit(format::text(store, if confirm { "door_confirm" } else { "door_open" }), 14.0, true, area.w - 8.0);
        labels.text(&text, area.w / 2.0, area.h / 2.0, 14.0, color, true, Align::Center);
        let back = if confirm && !disabled { rgb(0xffa600).with_alpha(0.2) } else { self.track() };
        let press = Press::Twice { entity: entity.id.clone(), then: Box::new(self.lock_press(entity, "open")) };
        self.press(area, back, color, "", 0.0, labels, Some(press).filter(|_| !disabled), None);
    }

    fn favorites(&mut self, spot: &Spot, group: &str, option: &str, key: &str, service: &str, field: &str) {
        let options = self.context.store.options.get(&spot.entity.id).map_or(&Value::Null, |o| &o[group][option]);
        let visible = ((spot.area.w / 30.0).floor() as usize).max(1);
        let current = spot.entity.attr_f64(key).map(|p| p.round() as i64);
        let choices: Vec<Choice> = favorite_positions(options)
            .into_iter()
            .take(visible)
            .map(|position| Choice {
                label: format!("{position}%"),
                icon: String::new(),
                selected: current == Some(position),
                command: call(&spot.entity.id, service, json!({field: position})),
            })
            .collect();
        if !choices.is_empty() {
            self.select(spot, choices, None);
        }
    }

    fn light_color(&mut self, spot: &Spot, active: bool) {
        const HUE: Field = Field::Hue;
        let (entity, area) = (spot.entity, spot.area);
        let part = |index: usize| entity.attr("hs_color").and_then(|c| c.get(index)).and_then(Value::as_f64);
        let (hue, saturation) = (part(0), part(1));
        let pale = !active && !spot.unavailable;
        let controls = spot.config["controls"].as_str().unwrap_or("hue");
        let both = controls != "hue" && controls != "saturation";
        // The other one is a small square that opens it.
        let second = both && self.context.store.expanded.contains(&entity.id);
        let wide = if both { area.w - HEIGHT - GAP } else { area.w };
        let places = if second {
            [Rect { w: HEIGHT, ..area }, Rect { x: area.x + HEIGHT + GAP, w: wide, ..area }]
        } else {
            [Rect { w: wide, ..area }, Rect { x: area.x + area.w - if both { HEIGHT } else { area.w }, w: if both { HEIGHT } else { area.w }, ..area }]
        };
        if controls != "saturation" {
            let colors = (0..=6).map(|i| hue_color(f64::from(i % 6) * 60.0, 100.0)).collect();
            let turn = (places[0].w * spot.turn).max(HEIGHT * 3.0);
            let spot = Spot { area: places[0], ..*spot };
            self.slider(&spot, HUE, 1, (0.0, 360.0, 1.0), Some(hue.unwrap_or(0.0)), spot.color, |slide| {
                slide.mode = 2;
                slide.has_value = hue.is_some() && !second;
                slide.disabled |= second;
                slide.turn = turn;
                slide.unit = "°".into();
                slide.colors = ModelRc::new(VecModel::from(gradient(colors, pale)));
                slide.track = Color::default();
            });
        }
        if controls != "hue" {
            let colors = match hue {
                Some(hue) => vec![hue_color(hue, 0.0), hue_color(hue, 100.0)],
                None => vec![[255.0; 3], [128.0; 3]],
            };
            let spot = Spot { area: places[1], ..*spot };
            self.slider(&spot, Field::Saturation, 1, (0.0, 100.0, 1.0), saturation, spot.color, |slide| {
                slide.mode = 1;
                slide.has_value &= !both || second;
                slide.colors = ModelRc::new(VecModel::from(gradient(colors, pale)));
                slide.track = Color::default();
            });
        }
        if both {
            let clear = Color::default();
            let press = Press::Expand(entity.id.clone());
            let place = places[usize::from(!second)];
            self.press(place, clear, clear, "", 0.0, Canvas::default(), Some(press).filter(|_| !spot.unavailable), None);
        }
    }

    fn light_favorites(&mut self, spot: &Spot) {
        let (entity, area, store) = (spot.entity, spot.area, self.context.store);
        let options = store.options.get(&entity.id);
        let colors: Vec<Value> = match options.map(|o| &o["light"]["favorite_colors"]) {
            Some(Value::Array(list)) => list.clone(),
            // Lights without a registry entry have none.
            None => return,
            Some(_) => {
                let by_kelvin = shows_temperatures(entity);
                let limit = |key: &str, other: f64| if by_kelvin { entity.attr_f64(key).unwrap_or(other) } else { other };
                let (min, max) = (limit("min_color_temp_kelvin", 2000.0), limit("max_color_temp_kelvin", 6500.0));
                let whites = (0..4).map(|i| (min + (max - min) / 3.0 * f64::from(i)).round()).map(|k| {
                    if by_kelvin { json!({"color_temp_kelvin": k}) } else { json!({"rgb_color": kelvin(k)}) }
                });
                let colors = [[127, 172, 255], [215, 150, 255], [255, 158, 243], [255, 110, 84]].map(|c| json!({"rgb_color": c}));
                whites.chain(colors.into_iter().filter(|_| shows_colors(entity))).collect()
            }
        };
        let visible = ((area.w + 8.0) / 40.0).floor() as usize;
        let count = colors.len().min(visible);
        let w = (area.w - 8.0 * count.saturating_sub(1) as f32) / count.max(1) as f32;
        for (index, favorite) in colors.into_iter().take(count).enumerate() {
            let list = |key: &str| -> Option<Vec<f64>> { favorite[key].as_array().map(|l| l.iter().filter_map(Value::as_f64).collect()) };
            let color = if let Some(k) = favorite["color_temp_kelvin"].as_f64() {
                kelvin(k)
            } else if let Some([h, s]) = list("hs_color").as_deref() {
                hue_color(*h, *s)
            } else if let Some([r, g, b, ..]) = list("rgb_color").or_else(|| list("rgbw_color")).or_else(|| list("rgbww_color")).as_deref() {
                [*r, *g, *b]
            } else {
                [225.0; 3]
            };
            let [r, g, b] = color.map(|c| c as u8);
            let place = Rect { x: area.x + (w + 8.0) * index as f32, w, ..area };
            let press = Press::Call(call(&entity.id, "turn_on", favorite));
            let color = Color::from_rgb_u8(r, g, b);
            self.press(place, color, color, "", 0.0, Canvas::default(), Some(press).filter(|_| !spot.unavailable), None);
        }
    }

    fn playback(&mut self, spot: &Spot, active: bool) {
        let entity = spot.entity;
        let state = entity.state.as_str();
        let unsure = assumed(entity);
        let default: &[&str] = if unsure {
            &["turn_on", "turn_off", "media_previous_track", "media_play", "media_pause", "media_next_track"]
        } else {
            &["power", "media_previous_track", "media_play_pause", "media_next_track"]
        };
        let wanted: Vec<&str> = match spot.config["controls"].as_array() {
            Some(list) => list.iter().filter_map(Value::as_str).collect(),
            None => default.to_vec(),
        };
        let can = |features: u64| supports(entity, features);
        let playing = state == "playing";
        let has_media = playing || state == "paused" || unsure;
        let is = |key: &str| entity.attr(key) == Some(&Value::Bool(true));
        let none = Value::Null;
        let mut buttons: Vec<Button> = wanted
            .into_iter()
            .filter_map(|control| {
                let (features, icon, service, data, enabled) = match control {
                    "turn_on" => (128, "mdi:power-on", "turn_on", none.clone(), !active || unsure),
                    "turn_off" => (256, "mdi:power-off", "turn_off", none.clone(), active || unsure),
                    "power" if active => (384, "mdi:power-standby", "turn_off", none.clone(), can(256)),
                    "power" => (384, "mdi:power-standby", "turn_on", none.clone(), can(128)),
                    "media_play" => (16384, "mdi:play", "media_play", none.clone(), unsure || active && !playing),
                    "media_pause" => (1, "mdi:pause", "media_pause", none.clone(), playing || unsure),
                    "media_play_pause" if !playing => (16385, "mdi:play", "media_play", none.clone(), active),
                    "media_play_pause" if can(1) => (16385, "mdi:pause", "media_pause", none.clone(), active),
                    "media_play_pause" => (16385, "mdi:stop", "media_stop", none.clone(), active),
                    "media_stop" => (4096, "mdi:stop", "media_stop", none.clone(), has_media),
                    "media_previous_track" => (16, "mdi:skip-previous", "media_previous_track", none.clone(), has_media),
                    "media_next_track" => (32, "mdi:skip-next", "media_next_track", none.clone(), has_media),
                    "volume_down" => (1024, "mdi:volume-minus", "volume_down", none.clone(), active),
                    "volume_up" => (1024, "mdi:volume-plus", "volume_up", none.clone(), active),
                    "volume_mute" => {
                        let muted = is("is_volume_muted");
                        let icon = if muted { "mdi:volume-off" } else { "mdi:volume-high" };
                        (8, icon, "volume_mute", json!({"is_volume_muted": !muted}), active)
                    }
                    "shuffle" => {
                        let on = is("shuffle");
                        let icon = if on { "mdi:shuffle" } else { "mdi:shuffle-disabled" };
                        (32768, icon, "shuffle_set", json!({"shuffle": !on}), has_media)
                    }
                    "repeat" => {
                        let (icon, next) = match entity.attr_str("repeat") {
                            Some("all") => ("mdi:repeat", "off"),
                            Some("one") => ("mdi:repeat-once", "all"),
                            _ => ("mdi:repeat-off", "one"),
                        };
                        (262144, icon, "repeat_set", json!({"repeat": next}), has_media)
                    }
                    _ => return None,
                };
                can(features).then(|| Button {
                    icon,
                    press: Some(Press::Call(call(&entity.id, service, data))),
                    disabled: spot.unavailable || !enabled,
                    ..Default::default()
                })
            })
            .collect();
        if flag(&spot.config["hide_disabled_controls"], false) {
            buttons.retain(|b| !b.disabled);
        }
        self.buttons(spot.area, buttons);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;

    fn show(id: &str, state: &str, attributes: Value, card: Value) -> View {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
        let mut card = card;
        card["type"] = "tile".into();
        card["entity"] = id.into();
        Builder::new(&store, 416.0, true, 1000.0).view(&json!({"cards": [card]}))
    }

    /// Services of all buttons, `-` for those that cannot be pressed.
    fn services(view: &View) -> Vec<String> {
        let buttons = view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Option);
        buttons
            .map(|(_, a)| match &a.press {
                Some(Press::Call(Command::CallService { service, .. })) => service.clone(),
                Some(other) => format!("{other:?}").split([' ', '(']).next().unwrap_or("").to_string(),
                None => "-".into(),
            })
            .collect()
    }

    #[test]
    fn the_details_offer_the_controls_of_the_entity() {
        let details = |id: &str, state: &str, attributes: Value| {
            let mut store = Store::new("en");
            store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
            let view = Builder::new(&store, 352.0, true, 1000.0).details(store.get(id).unwrap(), crate::details::Page::Main);
            assert_eq!(view.items.len(), view.actions.len());
            assert!(view.items.iter().all(|i| i.y >= 0.0 && i.y + i.h <= view.height));
            view
        };
        let lamp = details("light.a", "on", json!({"brightness": 181, "supported_color_modes": ["hs"]}));
        let slides: Vec<f32> = lamp.items.iter().filter(|i| i.kind == Kind::Slide).map(|i| i.slide.value).collect();
        assert_eq!((slides.len(), slides[0]), (2, 71.0));
        // The mode that is on cannot be chosen again.
        let climate = json!({"temperature": 22, "min_temp": 7, "max_temp": 30, "supported_features": 1, "hvac_modes": ["off", "heat"]});
        let climate = details("climate.a", "heat", climate);
        assert_eq!(services(&climate).iter().filter(|s| *s != "Step").collect::<Vec<_>>(), ["set_hvac_mode", "-"]);
        assert!(climate.actions.iter().any(|a| matches!(a.press, Some(Press::Step { .. }))));
    }

    #[test]
    fn features_stand_below_the_text() {
        let view = show("light.a", "on", json!({"brightness": 128, "supported_color_modes": ["color_temp"]}), json!({"features": [
            {"type": "light-brightness"}, {"type": "light-color"}, {"type": "light-color-temp"},
        ]}));
        let slides: Vec<&crate::Item> = view.items.iter().filter(|i| i.kind == Kind::Slide).collect();
        // The light has no colours: nothing is shown for them, but the gap stays.
        assert_eq!(slides.len(), 2);
        let top = view.items[0].y;
        assert_eq!((slides[0].y - top, slides[1].y - top), (56.0, 122.0));
        assert_eq!(view.items[0].h, 176.0);
        assert_eq!((slides[0].slide.value, slides[1].slide.has_value), (50.0, false));
    }

    #[test]
    fn the_first_feature_can_be_beside_the_text() {
        let view = show("light.a", "on", json!({"brightness": 128, "supported_color_modes": ["brightness"]}), json!({
            "features_position": "inline", "features": [{"type": "light-brightness"}],
        }));
        let (tile, slide) = (&view.items[0], &view.items[1]);
        assert_eq!((tile.h, slide.h), (56.0, 36.0));
        assert_eq!(slide.x + slide.w, tile.x + tile.w - 12.0);
        assert_eq!(slide.w, tile.w / 2.0 - 24.0);
    }

    #[test]
    fn buttons_follow_the_state() {
        let cover = |state: &str, position: i32| {
            services(&show("cover.a", state, json!({"supported_features": 15, "current_position": position}), json!({"features": [{"type": "cover-open-close"}]})))
        };
        assert_eq!(cover("open", 100), ["-", "stop_cover", "close_cover"]);
        assert_eq!(cover("closed", 0), ["open_cover", "stop_cover", "-"]);
        let timer = |state: &str| services(&show("timer.a", state, json!({}), json!({"features": [{"type": "timer-actions"}]})));
        assert_eq!(timer("idle"), ["start", "-", "-"]);
        assert_eq!(timer("active"), ["start", "pause", "cancel"]);
        let vacuum = |state: &str| {
            services(&show("vacuum.a", state, json!({"supported_features": 4 | 8 | 16 | 8192}), json!({"features": [{"type": "vacuum-commands"}]})))
        };
        assert_eq!(vacuum("docked"), ["start", "-", "return_to_base"]);
        assert_eq!(vacuum("cleaning"), ["pause", "stop", "return_to_base"]);
        let gone = show("cover.a", "unavailable", json!({"supported_features": 15}), json!({"features": [{"type": "cover-open-close"}]}));
        assert_eq!(services(&gone), ["-", "-", "-"]);
    }

    #[test]
    fn dangerous_things_need_a_code_or_two_taps() {
        let alarm = |required: bool| {
            let attributes = json!({"supported_features": 1, "code_format": "number", "code_arm_required": required});
            services(&show("alarm_control_panel.a", "disarmed", attributes, json!({"features": [{"type": "alarm-modes"}]})))
        };
        assert_eq!(alarm(true), ["-", "Code"]);
        assert_eq!(alarm(false), ["-", "alarm_arm_home"]);
        let lock = show("lock.a", "locked", json!({"supported_features": 1}), json!({"features": [{"type": "lock-open-door"}]}));
        assert_eq!(services(&lock), ["Twice"]);
    }

    #[test]
    fn fans_have_buttons_for_a_few_speeds() {
        let fan = |step: f64| show("fan.a", "on", json!({"supported_features": 1, "percentage": 33, "percentage_step": step}), json!({"features": [{"type": "fan-speed"}]}));
        assert_eq!(services(&fan(100.0 / 3.0)), ["set_percentage", "-", "set_percentage", "set_percentage"]);
        assert!(fan(1.0).items.iter().any(|i| i.kind == Kind::Slide));
    }

    #[test]
    fn a_day_keeps_its_time() {
        let command = |id: &str, state: &str, attributes: Value| {
            let mut store = Store::new("en");
            store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
            let entity = store.get(id).unwrap();
            assert_eq!((supported(entity, "date-set"), day_of(entity)), (Some(true), NaiveDate::from_ymd_opt(2026, 7, 1)));
            match set_day(entity, NaiveDate::from_ymd_opt(2026, 7, 9).unwrap()) {
                Command::CallService { domain, service, data, .. } => (format!("{domain}.{service}"), data),
                other => panic!("{other:?}"),
            }
        };
        let (service, data) = command("date.a", "2026-07-01", json!({}));
        assert_eq!((service.as_str(), &data["date"]), ("date.set_value", &json!("2026-07-09")));
        let (service, data) = command("input_datetime.a", "2026-07-01 08:00:00", json!({"has_date": true}));
        assert_eq!((service.as_str(), &data["date"]), ("input_datetime.set_datetime", &json!("2026-07-09")));
        let (service, data) = command("datetime.a", "2026-07-01T12:00:00+00:00", json!({}));
        assert_eq!((service.as_str(), &data["datetime"]), ("datetime.set_value", &json!("2026-07-09T12:00:00.000Z")));
    }

    #[test]
    fn unknown_features_are_named() {
        let view = show("light.a", "on", json!({}), json!({"features": [{"type": "nonsense"}, {"type": "area-controls"}]}));
        let texts: Vec<_> = view.items.iter().filter(|i| i.kind == Kind::Notice).map(|i| i.primary.to_string()).collect();
        assert_eq!(texts.len(), 2);
        assert!(texts[0].contains("nonsense") && texts[1].contains("area-controls"));
    }

    #[test]
    fn sends_what_the_original_sends() {
        let entity = |id: &str, state: &str, attributes: Value| {
            let mut store = Store::new("en");
            store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
            store.get(id).unwrap().clone()
        };
        let spec = |field| DialSpec { entity: String::new(), field, min: 0.0, max: 100.0, step: 1.0 };
        let mut light = entity("light.a", "off", json!({"hs_color": [20, 30], "color_mode": "hs"}));
        assert_eq!(Field::Hue.write(&mut light, &spec(Field::Hue), 1, 200.0), ("turn_on", json!({"hs_color": [200.0, 30.0]})));
        assert_eq!((light.state.as_str(), Field::Hue.read(&light, 1)), ("on", Some(200.0)));
        let mut white = entity("light.a", "on", json!({"hs_color": [20, 30], "color_mode": "color_temp"}));
        assert_eq!(Field::Hue.write(&mut white, &spec(Field::Hue), 1, 200.0).1, json!({"hs_color": [200.0, 100.0]}));
        let mut player = entity("media_player.a", "playing", json!({"volume_level": 0.2}));
        assert_eq!(Field::Volume.write(&mut player, &spec(Field::Volume), 1, 45.0), ("volume_set", json!({"volume_level": 0.45})));
        let mut valve = entity("valve.a", "open", json!({"current_position": 20}));
        assert_eq!(Field::Position.write(&mut valve, &spec(Field::Position), 1, 45.0).0, "set_valve_position");
        let mut climate = entity("climate.a", "heat_cool", json!({"target_temp_low": 19, "target_temp_high": 24}));
        assert_eq!(
            Field::Temperature.write(&mut climate, &spec(Field::Temperature), 2, 25.0).1,
            json!({"target_temp_low": 25.0, "target_temp_high": 25.0})
        );
    }
}
