//! The cards of Mushroom for one kind of entity each, such as cover and climate.

use crate::canvas::{Canvas, Face, rgb, styled_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, Builder, flag, none, or, supports};
use crate::color::Rgb;
use crate::dials::{DialSpec, Field};
use crate::features::{Press, Spot, assumed, call, texts};
use crate::format;
use crate::grid::Rect;
use crate::media_card;
use crate::mushroom::{BLUE, Head, Look, Mark, ORANGE, PAD, RED, is_active, masonry, paint, taps, text};
use crate::mushroom_chips::alarm_color;
use crate::store::Entity;
use serde_json::{Value, json};
use slint::{Color, ModelRc, VecModel};

const GREEN: Rgb = 0x4caf50;
const TEAL: Rgb = 0x009688;
const DEEP_ORANGE: Rgb = 0xff6f22;
const INDIGO: Rgb = 0x3f51b5;
const PURPLE: Rgb = 0x926bc7;
const GREY: Rgb = 0x9e9e9e;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Device {
    Alarm,
    Climate,
    Cover,
    Fan,
    Humidifier,
    Lock,
    Media,
    Number,
    Person,
    Select,
    Update,
    Vacuum,
}

pub(crate) struct Empty;

/// Number of a control in the list of its card, and the icon to choose it.
type Control = (u8, &'static str);

struct Button {
    icon: &'static str,
    press: Press,
    enabled: bool,
    /// Colour of the button that shows the current state.
    active: Option<Rgb>,
}

impl Button {
    fn new(icon: &'static str, entity: &Entity, service: &str, data: Value, enabled: bool) -> Self {
        Self { icon, press: Press::Call(call(&entity.id, service, data)), enabled, active: None }
    }
}

fn available(entity: &Entity) -> bool {
    entity.state != "unavailable"
}

fn wants(card: &Value, key: &str, name: &str) -> bool {
    card[key].as_array().is_some_and(|list| list.iter().any(|entry| entry == name))
}

fn listed(card: &Value, key: &str) -> bool {
    card[key].as_array().is_some_and(|list| !list.is_empty())
}

/// Colour and icon of what a climate device can do.
fn climate_look(mode: &str, disabled: Rgb) -> (Rgb, &'static str) {
    match mode {
        "auto" => (GREEN, "mdi:thermostat-auto"),
        "heat_cool" => (GREEN, "mdi:sun-snowflake-variant"),
        "heat" | "heating" => (DEEP_ORANGE, "mdi:fire"),
        "cool" | "cooling" => (BLUE, "mdi:snowflake"),
        "dry" | "drying" => (ORANGE, "mdi:water-percent"),
        "fan_only" => (TEAL, "mdi:fan"),
        "idle" => (disabled, "mdi:clock-outline"),
        "off" => (disabled, "mdi:power"),
        _ => (disabled, "mdi:thermostat"),
    }
}

/// The modes that the card shows, in the order of Home Assistant.
fn climate_modes(card: &Value, entity: &Entity) -> Vec<&'static str> {
    let known = texts(entity, "hvac_modes");
    ["auto", "heat_cool", "heat", "cool", "dry", "fan_only", "off"]
        .into_iter()
        .filter(|mode| known.contains(mode) && wants(card, "hvac_modes", mode))
        .collect()
}

/// Target, value and colour of the fields for the temperature.
fn temperatures(entity: &Entity) -> Vec<(i32, f64, Option<Rgb>)> {
    let value = |key: &str| entity.attr_f64(key);
    match (value("temperature"), value("target_temp_low").zip(value("target_temp_high"))) {
        (Some(value), _) if supports(entity, 1) => vec![(1, value, None)],
        (_, Some((low, high))) if supports(entity, 2) => vec![(2, low, Some(DEEP_ORANGE)), (3, high, Some(BLUE))],
        _ => vec![],
    }
}

fn is_installing(entity: &Entity) -> bool {
    matches!(entity.attr("in_progress"), Some(Value::Bool(true) | Value::Number(_)))
}

/// Whether a player shows what is played instead of its name and state.
fn shows_media(card: &Value, entity: &Entity) -> bool {
    flag(&card["use_media_info"], false) && !matches!(entity.state.as_str(), "unavailable" | "unknown" | "off")
}

fn media_buttons(card: &Value, entity: &Entity) -> Vec<Button> {
    let wanted = |name: &str, features: u64| wants(card, "media_controls", name) && supports(entity, features);
    let plain = |icon, service: &str| Button::new(icon, entity, service, Value::Null, true);
    let state = entity.state.as_str();
    if state == "off" {
        return if wanted("on_off", 128) { vec![plain("mdi:power", "turn_on")] } else { vec![] };
    }
    let unsure = assumed(entity);
    let has_media = matches!(state, "playing" | "paused") || unsure;
    let mut buttons = vec![];
    if wanted("on_off", 256) {
        buttons.push(plain("mdi:power", "turn_off"));
    }
    if has_media && wanted("shuffle", 32768) {
        let on = entity.attr("shuffle") == Some(&Value::Bool(true));
        let icon = if on { "mdi:shuffle" } else { "mdi:shuffle-disabled" };
        buttons.push(Button::new(icon, entity, "shuffle_set", json!({"shuffle": !on}), true));
    }
    if has_media && wanted("previous", 16) {
        buttons.push(plain("mdi:skip-previous", "media_previous_track"));
    }
    if unsure {
        for (feature, icon, service) in [(16384, "mdi:play", "media_play"), (1, "mdi:pause", "media_pause"), (4096, "mdi:stop", "media_stop")] {
            if wanted("play_pause_stop", feature) {
                buttons.push(plain(icon, service));
            }
        }
    } else {
        let button = match state {
            "playing" if supports(entity, 1) => Some((1, "mdi:pause", "media_pause")),
            "playing" => Some((4096, "mdi:stop", "media_stop")),
            "paused" | "idle" => Some((16384, "mdi:play", "media_play")),
            "on" => Some((16384 | 1, "mdi:play-pause", "media_play")),
            _ => None,
        };
        if let Some((features, icon, service)) = button.filter(|b| wanted("play_pause_stop", b.0)) {
            buttons.push(plain(icon, if features == 16385 && !supports(entity, 16384) { "media_play_pause" } else { service }));
        }
    }
    if has_media && wanted("next", 32) {
        buttons.push(plain("mdi:skip-next", "media_next_track"));
    }
    if has_media && wanted("repeat", 262_144) {
        let (icon, next) = match entity.attr_str("repeat") {
            Some("all") => ("mdi:repeat", "one"),
            Some("one") => ("mdi:repeat-once", "off"),
            _ => ("mdi:repeat-off", "all"),
        };
        buttons.push(Button::new(icon, entity, "repeat_set", json!({"repeat": next}), true));
    }
    buttons
}

/// Whether the volume has a slider, a button for silence, and louder and quieter.
fn volume_parts(card: &Value, entity: &Entity) -> [bool; 3] {
    [("volume_set", 4), ("volume_mute", 8), ("volume_buttons", 1024)]
        .map(|(name, feature)| wants(card, "volume_controls", name) && supports(entity, feature))
}

fn vacuum_buttons(card: &Value, entity: &Entity) -> Vec<Button> {
    let state = entity.state.as_str();
    let can = |features: u64| supports(entity, features);
    let (active, cleaning) = (is_active(entity), matches!(state, "cleaning" | "on"));
    let stopped = matches!(state, "docked" | "off" | "idle" | "returning");
    [
        ("on_off", can(1) && !active, "mdi:power", "turn_on", true),
        ("on_off", can(2) && active, "mdi:power", "turn_off", true),
        ("start_pause", can(8192) && !cleaning, "mdi:play", "start", true),
        ("start_pause", can(8192) && can(4) && cleaning, "mdi:pause", "pause", true),
        ("start_pause", !can(8192) && can(4), "mdi:play-pause", "start_pause", true),
        ("stop", can(8), "mdi:stop", "stop", !stopped),
        ("clean_spot", can(1024), "mdi:target-variant", "clean_spot", true),
        ("locate", can(512), "mdi:map-marker", "locate", state != "returning"),
        ("return_home", can(16), "mdi:home-map-marker", "return_to_base", true),
    ]
    .into_iter()
    .filter(|(command, shown, ..)| *shown && wants(card, "commands", command))
    .map(|(_, _, icon, service, enabled)| Button::new(icon, entity, service, Value::Null, enabled))
    .collect()
}

fn cover_buttons(entity: &Entity) -> Vec<Button> {
    let state = entity.state.as_str();
    let position = entity.attr_f64("current_position");
    let open = position.map_or(state == "open", |p| p == 100.0) || state == "opening";
    let closed = position.map_or(state == "closed", |p| p == 0.0) || state == "closing";
    let sideways = matches!(entity.attr_str("device_class"), Some("awning" | "curtain" | "door" | "gate"));
    let (opens, closes) =
        if sideways { ("mdi:arrow-expand-horizontal", "mdi:arrow-collapse-horizontal") } else { ("mdi:arrow-up", "mdi:arrow-down") };
    [(1, opens, "open_cover", !open || assumed(entity)), (8, "mdi:stop", "stop_cover", true), (2, closes, "close_cover", !closed || assumed(entity))]
        .into_iter()
        .filter(|b| supports(entity, b.0))
        .map(|(_, icon, service, enabled)| Button::new(icon, entity, service, Value::Null, enabled))
        .collect()
}

impl Device {
    /// Settings that show controls, or nothing if they are always there.
    fn has_controls(self, card: &Value) -> bool {
        let any = |keys: &[&str]| keys.iter().any(|key| flag(&card[*key], false));
        match self {
            Self::Person => false,
            Self::Lock | Self::Number | Self::Select => true,
            Self::Alarm => listed(card, "states"),
            Self::Climate => any(&["show_temperature_control"]) || listed(card, "hvac_modes"),
            Self::Cover => any(&["show_buttons_control", "show_position_control", "show_tilt_position_control"]),
            Self::Fan => any(&["show_percentage_control", "show_oscillate_control", "show_direction_control"]),
            Self::Humidifier => any(&["show_target_humidity_control"]),
            Self::Media => listed(card, "media_controls") || listed(card, "volume_controls"),
            Self::Update => any(&["show_buttons_control"]),
            Self::Vacuum => listed(card, "commands"),
        }
    }

    fn collapses(self, card: &Value) -> bool {
        matches!(self, Self::Climate | Self::Fan | Self::Humidifier | Self::Media | Self::Update) && flag(&card["collapsible_controls"], false)
    }

    /// The controls of which one is shown at a time.
    fn controls(self, card: &Value, entity: &Entity) -> Vec<Control> {
        if self.collapses(card) && !is_active(entity) {
            return vec![];
        }
        let on = |key: &str, features: u64| flag(&card[key], false) && supports(entity, features);
        let all: Vec<(bool, &'static str)> = match self {
            Self::Climate => vec![
                (flag(&card["show_temperature_control"], false) && !temperatures(entity).is_empty(), "mdi:thermometer"),
                (!climate_modes(card, entity).is_empty(), "mdi:thermostat"),
            ],
            Self::Cover => vec![
                (on("show_buttons_control", 1 | 2 | 8), "mdi:gesture-tap-button"),
                (on("show_position_control", 4), "mdi:gesture-swipe-horizontal"),
                (on("show_tilt_position_control", 128), "mdi:rotate-right"),
            ],
            Self::Media => vec![
                (!media_buttons(card, entity).is_empty(), "mdi:play-pause"),
                (volume_parts(card, entity).contains(&true), "mdi:volume-high"),
            ],
            Self::Fan => vec![(fan_parts(card, entity).contains(&true), "")],
            Self::Update => vec![(on("show_buttons_control", 1), "")],
            Self::Vacuum => vec![(!vacuum_buttons(card, entity).is_empty(), "")],
            _ => vec![(self.has_controls(card), "")],
        };
        (0u8..).zip(all).filter(|(_, (shown, _))| *shown).map(|(index, (_, icon))| (index, icon)).collect()
    }

    fn taps(self, card: &Value) -> Actions {
        match self {
            Self::Climate | Self::Cover | Self::Fan | Self::Humidifier => taps(card, "toggle"),
            _ => Actions { hold: or(&card["hold_action"], none()), ..taps(card, "more-info") },
        }
    }

    /// Colour of the entity and its slider, or nothing if it is grey.
    fn color(self, ui: &Builder, card: &Value, entity: &Entity) -> Option<Rgb> {
        let own = |default: Rgb| paint(text(card, "icon_color"), ui.disabled).unwrap_or(default);
        let while_active = |default: Rgb| is_active(entity).then(|| own(default));
        let state = entity.state.as_str();
        match self {
            // It keeps its colour without a connection.
            Self::Alarm => Some(alarm_color(state)),
            Self::Climate => available(entity).then(|| climate_look(state, ui.disabled).0),
            Self::Cover => matches!(state, "open" | "opening").then(|| own(BLUE)),
            Self::Fan => while_active(GREEN),
            Self::Humidifier => while_active(PURPLE),
            Self::Lock => available(entity).then_some(match state {
                "locked" => GREEN,
                "unlocked" => RED,
                "locking" | "unlocking" => ORANGE,
                _ => BLUE,
            }),
            Self::Media => while_active(INDIGO),
            Self::Number | Self::Select | Self::Person => while_active(BLUE),
            Self::Update => available(entity).then_some(match state {
                _ if is_installing(entity) => BLUE,
                "on" => ORANGE,
                "off" => GREEN,
                _ => GREY,
            }),
            Self::Vacuum => while_active(TEAL),
        }
    }

    fn state(self, ui: &Builder, card: &Value, entity: &Entity) -> String {
        let store = ui.context.store;
        let percent = |value: f64| format::with_unit(format::rounded(value, 0, 0, &store.locale), "%", &store.locale);
        let mut state = format::state(store, entity);
        let mut more = vec![];
        let shown = |key: &str| format::attribute(store, entity, key).filter(|_| entity.attr(key).is_some_and(|v| !v.is_null()));
        match self {
            Self::Climate => more = vec![shown("current_temperature"), shown("current_humidity")],
            Self::Cover => more = vec![entity.attr_f64("current_position").filter(|p| *p != 0.0).map(percent)],
            Self::Fan if entity.state == "on" => state = entity.attr_f64("percentage").map_or(state, percent),
            Self::Humidifier => more = vec![shown("current_humidity")],
            Self::Media => {
                if shows_media(card, entity) {
                    state = Some(media_card::description(entity)).filter(|d| !d.is_empty()).unwrap_or(state);
                }
                let volume = entity.attr_f64("volume_level").filter(|_| flag(&card["show_volume_level"], false));
                more = vec![volume.map(|v| percent(v * 100.0))];
            }
            _ => {}
        }
        more.into_iter().flatten().fold(state, |all, part| format!("{all} · {part}"))
    }

    /// The sign at the icon of an entity that can be reached.
    fn mark(self, ui: &Builder, entity: &Entity) -> Option<Mark> {
        let sign = |icon: &str, color: Rgb| Some(Mark::Glyph(format::glyph(icon), rgb(color)));
        let action = |key: &str| entity.attr_str(key).filter(|action| !matches!(*action, "" | "off"));
        match self {
            Self::Climate => {
                let (color, icon) = climate_look(action("hvac_action")?, ui.disabled);
                sign(icon, color)
            }
            Self::Humidifier if action("action")? == "idle" => sign("mdi:clock-outline", ui.disabled),
            Self::Humidifier => sign("mdi:water-percent", PURPLE),
            Self::Person => match entity.state.as_str() {
                "unknown" => sign("mdi:help", GREY),
                "not_home" => sign("mdi:home-export-outline", RED),
                "home" => sign("mdi:home", GREEN),
                state => {
                    let zones = ui.context.store.entities.values().filter(|e| e.domain() == "zone");
                    match zones.into_iter().find(|zone| zone.attr_str("friendly_name") == Some(state)) {
                        Some(zone) => sign(zone.attr_str("icon").unwrap_or("mdi:home"), BLUE),
                        None => sign("mdi:home", GREEN),
                    }
                }
            },
            _ => None,
        }
    }

    fn head(self, ui: &Builder, card: &Value, look: &Look) -> Head {
        let Some(entity) = ui.entity(&card["entity"]) else {
            return ui.entity_head(card, look, None, None, 0.2, "");
        };
        let state = self.state(ui, card, entity);
        let tint = self.color(ui, card, entity);
        let mut head = if self == Self::Media && shows_media(card, entity) {
            let mut card = card.clone();
            let title = media_card::title(entity);
            if !title.is_empty() {
                card["name"] = title.into();
            }
            card["icon"] = match entity.attr_str("app_name").unwrap_or("").to_lowercase().as_str() {
                "spotify" => "mdi:spotify".into(),
                "google podcasts" => "mdi:google-podcast".into(),
                "plex" => "mdi:plex".into(),
                "soundcloud" => "mdi:soundcloud".into(),
                "youtube" => "mdi:youtube".into(),
                "oto music" => "mdi:music-circle".into(),
                "netflix" => "mdi:netflix".into(),
                _ => Value::Null,
            };
            ui.entity_head(&card, look, Some(entity), tint, 0.2, &state)
        } else {
            ui.entity_head(card, look, Some(entity), tint, 0.2, &state)
        };
        if self == Self::Person && tint.is_some() {
            head.ink = ui.palette.text;
            head.circle = head.ink.with_alpha(0.05);
        }
        if look.icon && available(entity) {
            head.mark = self.mark(ui, entity);
        }
        head.pulse = match self {
            Self::Alarm => matches!(entity.state.as_str(), "arming" | "triggered" | "pending" | "unavailable"),
            Self::Update => is_installing(entity),
            _ => false,
        };
        head
    }

    fn draw_control(self, ui: &mut Builder, card: &Value, entity: &Entity, control: u8, area: Rect) {
        let fill = !Look::of(card).horizontal;
        let color = self.color(ui, card, entity).unwrap_or(ui.disabled);
        let spot = Spot { entity, config: card, area, color, unavailable: !available(entity), turn: 1.0 };
        let limit = |key: &str, other: f64| entity.attr_f64(key).unwrap_or(other);
        let step = |key: &str| entity.attr_f64(key).filter(|s| *s > 0.0);
        match (self, control) {
            (Self::Alarm, _) => {
                let modes = if entity.state == "disarmed" { card["states"].as_array().cloned().unwrap_or_default() } else { vec!["disarmed".into()] };
                let buttons = modes.iter().filter_map(Value::as_str).filter_map(|mode| {
                    let (icon, press) = ui.alarm_press(entity, mode)?;
                    Some(Button { icon, press, enabled: true, active: None })
                });
                let buttons = buttons.collect();
                ui.group(area, entity, buttons, fill);
            }
            (Self::Climate, 0) => {
                let step = step("target_temp_step").unwrap_or(if ui.context.store.temperature_unit == "°F" { 1.0 } else { 0.5 });
                let digits = usize::from(step != 1.0);
                let limits = (limit("min_temp", 7.0), limit("max_temp", 35.0), step);
                let fields = temperatures(entity);
                let places = places(area, fields.len(), if fill { f32::INFINITY } else { area.h * 3.0 });
                for (place, (target, value, tint)) in places.into_iter().zip(fields) {
                    let text = format::rounded(value, digits, digits, &ui.context.store.locale);
                    ui.stepper(&Spot { area: place, ..spot }, Field::Temperature, target, limits, &text, tint);
                }
            }
            (Self::Climate, _) => {
                let buttons = climate_modes(card, entity).into_iter().map(|mode| {
                    let (color, icon) = climate_look(mode, GREY);
                    let active = (entity.state == mode).then_some(color);
                    Button { active, ..Button::new(icon, entity, "set_hvac_mode", json!({"hvac_mode": mode}), true) }
                });
                ui.group(area, entity, buttons.collect(), fill);
            }
            (Self::Cover, 0) => ui.group(area, entity, cover_buttons(entity), fill),
            (Self::Cover, 1) => {
                let value = entity.attr_f64("current_position");
                ui.slider(&spot, Field::Position, 1, (0.0, 100.0, 1.0), value, color, |slide| slide.mode = 5);
            }
            (Self::Cover, _) => {
                let value = limit("current_tilt_position", 0.0);
                // They get wider towards the closed end.
                let slats: Vec<f32> = (0..24).rev().map(|i| 0.2 + 0.8 * i as f32 / 24.0).collect();
                ui.slider(&spot, Field::Tilt, 1, (0.0, 100.0, 1.0), Some(value), color, |slide| {
                    slide.mode = 6;
                    if !spot.unavailable {
                        slide.slats = ModelRc::new(VecModel::from(slats));
                    }
                });
            }
            (Self::Fan, _) => fan(ui, &spot),
            (Self::Humidifier, _) => {
                let or = |key: &str, other: f64| entity.attr_f64(key).filter(|v| *v != 0.0).unwrap_or(other);
                let limits = (or("min_humidity", 0.0), or("max_humidity", 100.0), 1.0);
                ui.slider(&spot, Field::Humidity, 1, limits, entity.attr_f64("humidity"), color, |slide| slide.mode = 5);
            }
            (Self::Lock, _) => {
                let lock = |icon, service| Button { icon, press: ui.lock_press(entity, service), enabled: true, active: None };
                let buttons = match entity.state.as_str() {
                    "locked" => vec![lock("mdi:lock-open", "unlock")],
                    "unlocked" if supports(entity, 1) => vec![lock("mdi:lock", "lock"), lock("mdi:door-open", "open")],
                    "unlocked" => vec![lock("mdi:lock", "lock")],
                    "locking" | "unlocking" => vec![Button { enabled: false, ..lock("mdi:lock-clock", "lock") }],
                    _ => vec![],
                };
                ui.group(area, entity, buttons, fill);
            }
            (Self::Media, 0) => ui.group(area, entity, media_buttons(card, entity), fill),
            (Self::Media, _) => volume(ui, &spot, fill),
            (Self::Number, _) => {
                let limits = (limit("min", 0.0), limit("max", 100.0), step("step").unwrap_or(1.0));
                let value = entity.state.parse().ok();
                if card["display_mode"] == "buttons" {
                    let mut plain = entity.clone();
                    plain.attributes.remove("unit_of_measurement");
                    let text = if value.is_some() { format::state(ui.context.store, &plain) } else { "-".into() };
                    return ui.stepper(&spot, Field::Number, 1, limits, &text, None);
                }
                let unit = entity.attr_str("unit_of_measurement").unwrap_or("");
                let unit = if unit.is_empty() { String::new() } else { format::with_unit(String::new(), unit, &ui.context.store.locale) };
                ui.slider(&spot, Field::Number, 1, limits, value, color, |slide| {
                    slide.mode = 5;
                    slide.unit = unit.into();
                });
            }
            (Self::Select, _) => {
                let choice = |option| ui.state_choice(&spot, option, "", call(&entity.id, "select_option", json!({"option": option})));
                let choices = texts(entity, "options").into_iter().map(choice).collect();
                ui.dropdown(&spot, choices, "", None);
            }
            (Self::Update, _) => {
                let latest = entity.attr_str("latest_version").filter(|v| !v.is_empty());
                let skipped = latest.is_some() && latest == entity.attr_str("skipped_version");
                let (active, idle) = (is_active(entity), !is_installing(entity));
                let button = |icon, service, enabled| Button::new(icon, entity, service, Value::Null, enabled && idle);
                let skip = button("mdi:cancel", "skip", active && !skipped);
                ui.group(area, entity, vec![skip, button("mdi:cellphone-arrow-down", "install", active || skipped)], fill);
            }
            (Self::Vacuum, _) => ui.group(area, entity, vacuum_buttons(card, entity), fill),
            (Self::Person, _) => {}
        }
    }
}

/// Speed, oscillation and direction.
fn fan_parts(card: &Value, entity: &Entity) -> [bool; 3] {
    [("show_percentage_control", 1), ("show_oscillate_control", 2), ("show_direction_control", 4)]
        .map(|(key, feature)| flag(&card[key], false) && supports(entity, feature))
}

fn fan(ui: &mut Builder, spot: &Spot) {
    let (entity, area) = (spot.entity, spot.area);
    let [speed, oscillates, turns] = fan_parts(spot.config, entity);
    let gap = crate::mushroom::gap(area.h);
    let mut x = area.x;
    if speed {
        let buttons = f32::from(u8::from(oscillates) + u8::from(turns));
        let w = (area.w - buttons * (area.h + gap)).max(0.0);
        let step = entity.attr_f64("percentage_step").filter(|s| *s > 0.0).unwrap_or(1.0);
        let value = entity.attr_f64("percentage").map(f64::round);
        ui.slider(&Spot { area: Rect { w, ..area }, ..*spot }, Field::Percentage, 1, (0.0, 100.0, step), value, spot.color, |slide| slide.mode = 5);
        x += w + gap;
    }
    let active = is_active(entity);
    let mut add = |button: Button| {
        ui.group(Rect { x, w: area.h, ..area }, entity, vec![button], true);
        x += area.h + gap;
    };
    if oscillates {
        let on = entity.attr("oscillating") == Some(&Value::Bool(true));
        let icon = if on { "mdi:arrow-oscillating" } else { "mdi:arrow-oscillating-off" };
        add(Button { active: on.then_some(spot.color), ..Button::new(icon, entity, "oscillate", json!({"oscillating": !on}), active) });
    }
    if turns {
        let (icon, next) = match entity.attr_str("direction") {
            Some("reverse") => ("mdi:rotate-left", "forward"),
            Some("forward") => ("mdi:rotate-right", "reverse"),
            _ => ("mdi:rotate-right", "forward"),
        };
        add(Button::new(icon, entity, "set_direction", json!({"direction": next}), active));
    }
}

fn volume(ui: &mut Builder, spot: &Spot, fill: bool) {
    let (entity, area) = (spot.entity, spot.area);
    let [slides, mutes, steps] = volume_parts(spot.config, entity);
    let on = available(entity) && entity.state != "off";
    let mut buttons = vec![];
    if mutes {
        let muted = entity.attr("is_volume_muted") == Some(&Value::Bool(true));
        let icon = if muted { "mdi:volume-off" } else { "mdi:volume-high" };
        buttons.push(Button::new(icon, entity, "volume_mute", json!({"is_volume_muted": !muted}), on));
    }
    if steps {
        buttons.push(Button::new("mdi:volume-minus", entity, "volume_down", Value::Null, on));
        buttons.push(Button::new("mdi:volume-plus", entity, "volume_up", Value::Null, on));
    }
    if slides {
        let w = (area.w - buttons.len() as f32 * (area.h + PAD)).max(0.0);
        let value = entity.attr_f64("volume_level").map(|v| v * 100.0);
        ui.slider(&Spot { area: Rect { w, ..area }, unavailable: !on, ..*spot }, Field::Volume, 1, (0.0, 100.0, 1.0), value, spot.color, |slide| slide.mode = 5);
    }
    ui.group(area, entity, buttons, fill && !slides);
}

/// Places beside each other, as wide as possible up to `most`, at the right.
fn places(area: Rect, count: usize, most: f32) -> Vec<Rect> {
    let gaps = count.saturating_sub(1) as f32 * PAD;
    let w = ((area.w - gaps) / count.max(1) as f32).clamp(0.0, most);
    let left = area.x + area.w - gaps - w * count as f32;
    (0..count).map(|i| Rect { x: left + i as f32 * (w + PAD), w, ..area }).collect()
}

impl Builder<'_> {
    /// Buttons that share the width, or squares at the right.
    fn group(&mut self, area: Rect, entity: &Entity, buttons: Vec<Button>, fill: bool) {
        let places = places(area, buttons.len(), if fill { f32::INFINITY } else { area.h });
        for (place, button) in places.into_iter().zip(buttons) {
            let enabled = button.enabled && available(entity);
            let (back, ink) = match button.active {
                _ if !enabled => (rgb(self.disabled).with_alpha(0.2), rgb(self.disabled)),
                Some(color) => (rgb(color).with_alpha(0.2), rgb(color)),
                None => (self.palette.text.with_alpha(0.05), self.palette.text),
            };
            self.press(place, back, ink, &format::glyph(button.icon), area.h / 2.0, Canvas::default(), Some(button.press).filter(|_| enabled), None);
        }
    }

    /// A number between minus and plus.
    fn stepper(&mut self, spot: &Spot, field: Field, target: i32, (min, max, step): (f64, f64, f64), text: &str, tint: Option<Rgb>) {
        let area = spot.area;
        let (back, ink) = match tint {
            _ if spot.unavailable => (rgb(self.disabled).with_alpha(0.2), rgb(self.disabled)),
            Some(color) => (rgb(color).with_alpha(0.05), rgb(color)),
            None => (self.palette.text.with_alpha(0.05), self.palette.text),
        };
        let mut labels = Canvas::default();
        labels.styled(text, (area.w - styled_width(text, 14.0, Face::Bold)) / 2.0, area.h / 2.0, 14.0, ink, Face::Bold);
        self.press(area, back, ink, "", 0.0, labels, None, None);
        let spec = DialSpec { entity: spot.entity.id.clone(), field, min, max, step };
        let size = area.h / 2.0;
        let w = (size + 20.0).min(area.w / 2.0);
        for (up, icon, x) in [(false, "mdi:minus", area.x), (true, "mdi:plus", area.x + area.w - w)] {
            let press = (!spot.unavailable).then_some(Press::Step { target, up });
            self.press(Rect { x, w, ..area }, Color::default(), ink, &format::glyph(icon), size, Canvas::default(), press, Some(spec.clone()));
        }
    }
}

impl Card for Device {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        if *self == Self::Cover { 1.0 } else { masonry(card, self.has_controls(card) && !self.collapses(card)) }
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let controls = self.has_controls(card);
        Look::of(card).grid(controls).changing(controls && self.collapses(card))
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        if card["entity"].is_null() {
            return 0.0;
        }
        let look = Look::of(card);
        let entity = ui.entity(&card["entity"]);
        let controls = entity.is_some_and(|e| !self.controls(card, e).is_empty());
        look.height(&self.head(ui, card, &look), entity.is_some(), controls, width)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if card["entity"].is_null() || area.h <= 0.0 {
            return;
        }
        let look = Look::of(card);
        let controls = ui.entity(&card["entity"]).map_or(vec![], |e| self.controls(card, e));
        let head = self.head(ui, card, &look);
        let cycle = *self == Self::Cover;
        ui.controlled(card, &look, head, area, self.taps(card), &controls, cycle, |ui, entity, control, area| {
            self.draw_control(ui, card, entity, control, area);
        });
    }
}

/// A gap between other cards.
impl Card for Empty {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        1.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { columns: Some(6), rows: Some(1), min_columns: 1, min_rows: 1 }
    }

    fn height(&self, _ui: &mut Builder, _card: &Value, _width: f32) -> f32 {
        0.0
    }

    fn draw(&self, _ui: &mut Builder, _card: &Value, _area: Rect) {}
}

#[cfg(test)]
#[path = "mushroom_devices_tests.rs"]
mod tests;
