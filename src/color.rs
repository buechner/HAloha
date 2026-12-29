//! State colours, ported from the Home Assistant frontend (Apache-2.0).

use crate::store::Entity;

pub type Rgb = u32;

pub const STATE_ICON: Rgb = 0x44739e;
const AMBER: Rgb = 0xffc107;
const BLUE: Rgb = 0x2196f3;
const CYAN: Rgb = 0x00bcd4;
const DEEP_ORANGE: Rgb = 0xff6f22;
const GREEN: Rgb = 0x4caf50;
pub const GREY: Rgb = 0x9e9e9e;
/// `--primary-color`, for what is active without a colour of its own.
pub const PRIMARY: Rgb = 0x009ac7;
const INDIGO: Rgb = 0x3f51b5;
const LIGHT_BLUE: Rgb = 0x03a9f4;
const ORANGE: Rgb = 0xff9800;
const RED: Rgb = 0xf44336;
const TEAL: Rgb = 0x009688;

/// The colour for the level of a battery.
pub fn battery(level: f64) -> Rgb {
    match level {
        v if v >= 70.0 => GREEN,
        v if v >= 30.0 => ORANGE,
        _ => RED,
    }
}

/// Domains whose state is the time of the last event.
pub fn is_timestamp_domain(domain: &str) -> bool {
    matches!(
        domain,
        "ai_task" | "button" | "conversation" | "event" | "image" | "infrared" | "input_button"
            | "notify" | "radio_frequency" | "scene" | "stt" | "tag" | "tts" | "wake_word" | "datetime"
    )
}

pub fn is_active(entity: &Entity) -> bool {
    let state = entity.state.as_str();
    let domain = entity.domain();
    if is_timestamp_domain(domain) {
        return state != "unavailable";
    }
    if entity.is_missing_value() || (state == "off" && domain != "alert") {
        return false;
    }
    match domain {
        "alarm_control_panel" => state != "disarmed",
        "alert" => state != "idle",
        "cover" | "valve" => state != "closed",
        "device_tracker" | "person" => state != "not_home",
        "lawn_mower" | "vacuum" => !matches!(state, "docked" | "paused" | "idle"),
        "lock" => state != "locked",
        "media_player" => state != "standby",
        "plant" => state == "problem",
        "group" => matches!(state, "on" | "home" | "open" | "locked" | "problem"),
        "timer" => state == "active",
        // The state is the number of running timers.
        "timer_list" => state != "0",
        "camera" => matches!(state, "streaming" | "recording"),
        _ => true,
    }
}

/// The mode whose colour stands for what a thermostat is doing.
pub fn action_mode(action: &str) -> Option<&'static str> {
    Some(match action {
        "heating" | "preheating" | "defrosting" => "heat",
        "cooling" => "cool",
        "drying" => "dry",
        "fan" => "fan_only",
        _ => return None,
    })
}

pub fn state_color(entity: &Entity, disabled: Rgb) -> Option<Rgb> {
    color_for(entity, &entity.state, disabled)
}

pub fn color_for(entity: &Entity, state: &str, unavailable: Rgb) -> Option<Rgb> {
    if state == "unavailable" {
        return Some(unavailable);
    }
    let class = entity.attr_str("device_class").unwrap_or("");
    let active = is_active(entity);
    let by_activity = |color| if active { color } else { GREY };
    Some(match entity.domain() {
        "sensor" if class == "battery" => battery(state.parse().ok()?),
        "alarm_control_panel" => match state {
            "arming" | "disarming" | "pending" => ORANGE,
            "triggered" => RED,
            s if s.starts_with("armed") => GREEN,
            _ => by_activity(AMBER),
        },
        "alert" => match state {
            "on" => RED,
            "off" => ORANGE,
            _ => GREY,
        },
        "binary_sensor" => match class {
            "battery" | "carbon_monoxide" | "gas" | "glass_break" | "heat" | "lock"
            | "moisture" | "problem" | "safety" | "smoke" | "sound" | "tamper"
                if state == "on" =>
            {
                RED
            }
            _ => by_activity(AMBER),
        },
        "climate" => match state {
            "auto" => GREEN,
            "cool" => BLUE,
            "dry" => ORANGE,
            "fan_only" => CYAN,
            "heat" => DEEP_ORANGE,
            _ => by_activity(AMBER),
        },
        "cover" | "valve" | "humidifier" => by_activity(BLUE),
        "device_tracker" | "person" if state == "home" => GREEN,
        "device_tracker" | "person" => by_activity(BLUE),
        "fan" => by_activity(CYAN),
        "lawn_mower" | "vacuum" if state == "error" => RED,
        "lawn_mower" | "vacuum" => by_activity(TEAL),
        "lock" => match state {
            "locked" => GREEN,
            "locking" | "unlocking" | "opening" => ORANGE,
            "jammed" | "unlocked" | "open" => RED,
            _ => by_activity(AMBER),
        },
        "media_player" => by_activity(LIGHT_BLUE),
        "plant" | "siren" => by_activity(RED),
        "sun" if state == "below_horizon" => INDIGO,
        "update" => by_activity(ORANGE),
        "water_heater" => match state {
            "eco" => GREEN,
            "electric" | "gas" | "heat_pump" => ORANGE,
            "high_demand" | "performance" => DEEP_ORANGE,
            _ => by_activity(AMBER),
        },
        "weather" => match state {
            "clear-night" => 0x6e41ab,
            "cloudy" => 0xbdbdbd,
            "exceptional" => RED,
            "fog" => GREY,
            "hail" => CYAN,
            "lightning" => 0xffeb3b,
            "lightning-rainy" => 0xcddc39,
            "partlycloudy" => 0x607d8b,
            "pouring" => INDIGO,
            "rainy" => BLUE,
            "snowy" => 0xc0e0ff,
            "snowy-rainy" => LIGHT_BLUE,
            "windy" | "windy-variant" => GREEN,
            _ => AMBER,
        },
        "automation" | "calendar" | "camera" | "group" | "input_boolean" | "light" | "remote"
        | "schedule" | "script" | "sun" | "switch" | "timer" | "timer_list" => by_activity(AMBER),
        _ => return None,
    })
}

/// A colour from a card configuration: a Home Assistant name or `#rrggbb`.
pub fn named(name: &str, disabled: Rgb) -> Option<Rgb> {
    Some(match name {
        "primary" => 0x009ac7,
        "accent" | "orange" => ORANGE,
        "disabled" => disabled,
        "inactive" | "grey" => GREY,
        "red" => RED,
        "pink" => 0xe91e63,
        "purple" => 0x926bc7,
        "deep-purple" => 0x6e41ab,
        "indigo" => INDIGO,
        "blue" => BLUE,
        "light-blue" => LIGHT_BLUE,
        "cyan" => CYAN,
        "teal" => TEAL,
        "green" => GREEN,
        "light-green" => 0x8bc34a,
        "lime" => 0xcddc39,
        "yellow" => 0xffeb3b,
        "amber" => AMBER,
        "deep-orange" => DEEP_ORANGE,
        "brown" => 0x795548,
        "light-grey" => 0xbdbdbd,
        "dark-grey" => 0x606060,
        "blue-grey" => 0x607d8b,
        "black" => 0x000000,
        "white" => 0xffffff,
        hex => {
            let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
            u32::from_str_radix(digits, 16).ok()?
        }
    })
}

fn light_rgb(entity: &Entity) -> Option<[f64; 3]> {
    let list = entity.attr("rgb_color")?.as_array()?;
    Some([list.first()?.as_f64()?, list.get(1)?.as_f64()?, list.get(2)?.as_f64()?])
}

fn pack(rgb: [f64; 3]) -> Rgb {
    rgb.iter()
        .fold(0, |acc, c| (acc << 8) | c.round().clamp(0.0, 255.0) as u32)
}

/// Colour that a light has, with enough contrast.
pub(crate) fn light_color(entity: &Entity) -> Option<Rgb> {
    light_rgb(entity).map(|rgb| pack(boost(rgb)))
}

/// Icon colour of a tile. Pale light colours get more contrast.
pub fn tile_color(entity: &Entity, configured: Option<&str>, disabled: Rgb) -> Rgb {
    let default = if is_active(entity) { STATE_ICON } else { GREY };
    if let Some(name) = configured {
        return if is_active(entity) { named(name, disabled).unwrap_or(default) } else { default };
    }
    if matches!(entity.domain(), "person" | "device_tracker") {
        return default;
    }
    if entity.domain() == "light"
        && let Some(rgb) = light_rgb(entity)
    {
        return pack(boost(rgb));
    }
    state_color(entity, disabled).unwrap_or(default)
}

fn boost(rgb: [f64; 3]) -> [f64; 3] {
    let max = rgb.iter().copied().fold(0.0, f64::max);
    let min = rgb.iter().copied().fold(255.0, f64::min);
    let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
    if saturation < 0.1 {
        rgb.map(|c| if max > 0.0 { c / max * 225.0 } else { 225.0 })
    } else if saturation < 0.4 {
        // Same hue and value with a saturation of 0.4.
        rgb.map(|c| max - (max - c) * (0.4 / saturation))
    } else {
        rgb
    }
}

/// Icon colour in button, entities and glance cards, including brightness.
pub fn icon_color(entity: &Entity, configured: Option<&str>, disabled: Rgb) -> Rgb {
    match configured {
        Some("none") => return STATE_ICON,
        Some("state") | None => {}
        Some(name) => {
            return if is_active(entity) {
                named(name, disabled).unwrap_or(STATE_ICON)
            } else {
                STATE_ICON
            };
        }
    }
    let base = match entity.attr_str("hvac_action") {
        Some(action) => {
            let Some(mode) = action_mode(action) else { return STATE_ICON };
            color_for(entity, mode, disabled)
        }
        None => light_rgb(entity)
            .map(pack)
            .or_else(|| state_color(entity, disabled)),
    }
    .unwrap_or(STATE_ICON);
    // Outside of tiles, the generic inactive grey is replaced by the icon colour.
    let base = if base == GREY && !is_active(entity) { STATE_ICON } else { base };
    match entity.attr_f64("brightness") {
        Some(brightness) if entity.domain() != "plant" => {
            let factor = (brightness + 245.0) / 500.0;
            pack([16, 8, 0].map(|shift| f64::from((base >> shift) & 0xff) * factor))
        }
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entity(id: &str, state: &str, attributes: serde_json::Value) -> Entity {
        Entity {
            id: id.into(),
            state: state.into(),
            attributes: attributes.as_object().unwrap().clone(),
            ..Default::default()
        }
    }

    #[test]
    fn a_list_of_timers_is_active_while_one_runs() {
        let mut store = crate::store::Store::new("en");
        store.apply_states(&serde_json::json!({"a": {"timer_list.a": {"s": "2", "a": {}}, "timer_list.b": {"s": "0", "a": {}}}}));
        let color = |id: &str| state_color(&store.entities[id], GREY);
        assert_eq!((color("timer_list.a"), color("timer_list.b")), (Some(AMBER), Some(GREY)));
    }

    #[test]
    fn colors_follow_the_state() {
        let on = entity("switch.a", "on", json!({}));
        let off = entity("switch.a", "off", json!({}));
        assert_eq!(state_color(&on, 1), Some(AMBER));
        assert_eq!(state_color(&off, 1), Some(GREY));
        assert_eq!(tile_color(&off, None, 1), GREY);
        assert_eq!(icon_color(&off, None, 1), STATE_ICON);
        assert_eq!(state_color(&entity("switch.a", "unavailable", json!({})), 1), Some(1));
        assert_eq!(state_color(&entity("sensor.a", "5", json!({})), 1), None);
        assert_eq!(state_color(&entity("lock.a", "locked", json!({})), 1), Some(GREEN));
    }

    #[test]
    fn full_brightness_keeps_the_color() {
        let light = entity("light.a", "on", json!({"brightness": 255, "rgb_color": [255, 100, 0]}));
        assert_eq!(icon_color(&light, None, 1), 0xff6400);
    }

    #[test]
    fn pale_lights_get_contrast() {
        let light = entity("light.a", "on", json!({"rgb_color": [255, 255, 255]}));
        assert_eq!(tile_color(&light, None, 1), 0xe1e1e1);
    }
}
