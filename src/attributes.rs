//! All that Home Assistant knows about an entity: its ID, times and attributes.
//!
//! Texts, units and sizes follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::Kind;
use crate::canvas::{Align, Canvas, text_width, wrap};
use crate::cards::{Builder, LINE};
use crate::chart_touch::quiet;
use crate::format;
use crate::grid::Rect;
use crate::store::{Entity, Store};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone};
use serde_json::Value;
use std::cmp::Ordering;

const SIZE: f32 = 14.0;
/// Border and padding of a row.
const EDGE: f32 = 13.0;
const GAP: f32 = 16.0;
/// Longer values end here. Some integrations keep whole files in an attribute.
const MOST_LINES: usize = 200;

/// Names of the supported features and their bits.
fn features(domain: &str) -> Option<&'static [(&'static str, u64)]> {
    Some(match domain {
        "ai_task" => &[("Generate data", 1), ("Support attachments", 2), ("Generate image", 4), ("Evaluate", 8)],
        "alarm_control_panel" => &[
            ("Arm home", 1), ("Arm away", 2), ("Arm night", 4), ("Trigger", 8), ("Arm custom bypass", 16), ("Arm vacation", 32),
        ],
        "assist_satellite" => &[("Announce", 1)],
        "calendar" => &[("Create event", 1), ("Delete event", 2), ("Update event", 4)],
        "camera" => &[("On off", 1), ("Stream", 2)],
        "climate" => &[
            ("Target temperature", 1), ("Target temperature range", 2), ("Target humidity", 4), ("Fan mode", 8), ("Preset mode", 16),
            ("Swing mode", 32), ("Aux heat", 64), ("Turn off", 128), ("Turn on", 256), ("Swing horizontal mode", 512),
        ],
        "conversation" => &[("Control", 1)],
        "cover" => &[
            ("Open", 1), ("Close", 2), ("Set position", 4), ("Stop", 8), ("Open tilt", 16), ("Close tilt", 32), ("Stop tilt", 64),
            ("Set tilt position", 128), ("Speed", 256),
        ],
        "fan" => &[("Set speed", 1), ("Oscillate", 2), ("Direction", 4), ("Preset mode", 8), ("Turn off", 16), ("Turn on", 32)],
        "humidifier" => &[("Modes", 1)],
        "lawn_mower" => &[("Start mowing", 1), ("Pause", 2), ("Dock", 4), ("Stop", 8)],
        "light" => &[("Effect", 4), ("Flash", 8), ("Transition", 32)],
        "lock" => &[("Open", 1)],
        "media_player" => &[
            ("Pause", 1), ("Seek", 2), ("Volume set", 4), ("Volume mute", 8), ("Previous track", 16), ("Next track", 32),
            ("Turn on", 128), ("Turn off", 256), ("Play media", 512), ("Volume step", 1024), ("Select source", 2048), ("Stop", 4096),
            ("Clear playlist", 8192), ("Play", 16384), ("Shuffle set", 32768), ("Select sound mode", 65536), ("Browse media", 131_072),
            ("Repeat set", 262_144), ("Grouping", 524_288), ("Media announce", 1_048_576), ("Media enqueue", 2_097_152),
            ("Search media", 4_194_304),
        ],
        "notify" => &[("Title", 1)],
        "remote" => &[("Learn command", 1), ("Delete command", 2), ("Activity", 4)],
        "siren" => &[("Turn on", 1), ("Turn off", 2), ("Tones", 4), ("Volume set", 8), ("Duration", 16)],
        "timer_list" => &[
            ("Create timer", 1), ("Pause timer", 2), ("Cancel timer", 4), ("Add time", 8), ("Remove timer", 16), ("Finish timer", 32),
        ],
        "todo" => &[
            ("Create todo item", 1), ("Delete todo item", 2), ("Update todo item", 4), ("Move todo item", 8),
            ("Set due date on item", 16), ("Set due datetime on item", 32), ("Set description on item", 64),
        ],
        "update" => &[("Install", 1), ("Specific version", 2), ("Progress", 4), ("Backup", 8), ("Release notes", 16)],
        "vacuum" => &[
            ("Turn on", 1), ("Turn off", 2), ("Pause", 4), ("Stop", 8), ("Return home", 16), ("Fan speed", 32), ("Status", 128),
            ("Send command", 256), ("Locate", 512), ("Clean spot", 1024), ("Map", 2048), ("State", 4096), ("Start", 8192),
            ("Clean area", 16384),
        ],
        "valve" => &[("Open", 1), ("Close", 2), ("Set position", 4), ("Stop", 8)],
        "water_heater" => &[("Target temperature", 1), ("Operation mode", 2), ("Away mode", 4), ("On off", 8)],
        "weather" => &[("Forecast daily", 1), ("Forecast hourly", 2), ("Forecast twice daily", 4)],
        _ => return None,
    })
}

/// What a list has the options of: another attribute, or the state itself.
fn option_of(domain: &str, key: &str) -> Option<&'static str> {
    Some(match (domain, key) {
        ("climate", "hvac_modes") | ("input_select" | "select" | "sensor", "options") => "",
        ("climate", "fan_modes") => "fan_mode",
        ("climate" | "fan", "preset_modes") => "preset_mode",
        ("climate", "swing_modes") => "swing_mode",
        ("climate", "swing_horizontal_modes") => "swing_horizontal_mode",
        ("cover", "supported_speeds") => "speed",
        ("event", "event_types") => "event_type",
        ("humidifier", "available_modes") => "mode",
        ("light", "effect_list") => "effect",
        ("light", "supported_color_modes") => "color_mode",
        ("media_player", "sound_mode_list") => "sound_mode",
        ("media_player", "source_list") => "source",
        ("remote", "activity_list") => "current_activity",
        ("vacuum", "fan_speed_list") => "fan_speed",
        ("water_heater", "operation_list") => "operation_mode",
        _ => return None,
    })
}

fn unit<'v>(store: &'v Store, entity: &'v Entity, key: &str) -> &'v str {
    let own = |name: &str, other: &'v str| entity.attr_str(name).unwrap_or(other);
    match (entity.domain(), key) {
        ("weather", "visibility") => own("visibility_unit", "km"),
        ("weather", "precipitation") => own("precipitation_unit", "mm"),
        ("weather", "pressure") => own("pressure_unit", "hPa"),
        ("weather", "apparent_temperature" | "dew_point" | "temperature" | "templow") => own("temperature_unit", &store.temperature_unit),
        ("weather", "wind_gust_speed" | "wind_speed") => own("wind_speed_unit", "km/h"),
        ("weather", "cloud_coverage" | "humidity" | "precipitation_probability") => "%",
        ("weather", _) => "",
        (
            _,
            "temperature" | "current_temperature" | "target_temperature" | "target_temp_temp" | "target_temp_high" | "target_temp_low"
            | "target_temp_step" | "min_temp" | "max_temp",
        ) => &store.temperature_unit,
        (
            "climate",
            "humidity" | "current_humidity" | "target_humidity_low" | "target_humidity_high" | "target_humidity_step" | "min_humidity"
            | "max_humidity",
        )
        | ("humidifier", "humidity" | "current_humidity" | "min_humidity" | "max_humidity" | "target_humidity_step")
        | ("cover", "current_position" | "current_tilt_position")
        | ("valve", "current_position")
        | ("fan", "percentage")
        | ("light", "brightness")
        | ("sensor", "battery_level")
        | ("media_player", "volume_level") => "%",
        ("light", "color_temp" | "max_mireds" | "min_mireds") => "mired",
        ("light", "color_temp_kelvin" | "min_color_temp_kelvin" | "max_color_temp_kelvin") => "K",
        ("sun", "azimuth" | "elevation") => "°",
        _ => "",
    }
}

/// A text of the integration, of the device class or of the domain.
fn translated<'s>(store: &'s Store, entity: &Entity, what: &str) -> Option<&'s String> {
    let domain = entity.domain();
    let find = |path: String| store.translations.get(&path);
    let own = store.registry.get(&entity.id).and_then(|r| {
        find(format!("component.{}.entity.{domain}.{}.state_attributes.{what}", r.platform, r.translation_key.as_deref()?))
    });
    let class = || find(format!("component.{domain}.entity_component.{}.state_attributes.{what}", entity.attr_str("device_class")?));
    own.or_else(class).or_else(|| find(format!("component.{domain}.entity_component._.state_attributes.{what}")))
}

pub(crate) fn label(store: &Store, entity: &Entity, key: &str) -> String {
    if let Some(name) = translated(store, entity, &format!("{key}.name")) {
        return name.clone();
    }
    let german = format::is_german(store);
    let known = match key {
        "assumed_state" if german => "Angenommener Zustand",
        "attribution" if german => "Zuschreibung",
        "device_class" if german => "Geräteklasse",
        "entity_picture" if german => "Entitätsbild",
        "friendly_name" if german => "Anzeigename",
        "icon" if german => "Symbol",
        "supported_features" if german => "Unterstützte Funktionen",
        "unit_of_measurement" if german => "Maßeinheit",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let words: Vec<&str> = key
        .split('_')
        .map(|word| match word {
            "id" => "ID",
            "ip" => "IP",
            "mac" => "MAC",
            "gps" => "GPS",
            other => other,
        })
        .collect();
    let text = words.join(" ");
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

/// A date or a time in the way of the language.
fn date(store: &Store, text: &str) -> Option<String> {
    let day = NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()?;
    if text.len() == 10 {
        return Some(format::long_date(store, day));
    }
    let time = text[10..].strip_prefix(['T', ' '])?;
    let text = format!("{day}T{time}");
    let zoned = || DateTime::parse_from_rfc3339(&text).or_else(|_| DateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M:%S%.f%z"));
    let at = match zoned() {
        Ok(at) => at.with_timezone(&Local),
        Err(_) => {
            let plain = ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"].iter().find_map(|f| NaiveDateTime::parse_from_str(&text, f).ok())?;
            Local.from_local_datetime(&plain).earliest()?
        }
    };
    Some(format::exact_date_time(store, &at))
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

/// A value that is no list and no object.
fn single(store: &Store, entity: &Entity, key: &str, value: &Value) -> String {
    let language = &store.locale;
    if value.is_null() {
        return format::text(store, "unknown").into();
    }
    if let Some(number) = value.as_f64() {
        let text = match (entity.domain(), key) {
            ("light", "brightness") => format!("{}", (number / 255.0 * 100.0).round()),
            ("media_player", "volume_level") => format!("{}", (number * 100.0).round()),
            ("media_player", "media_duration") => {
                let seconds = number as u64;
                let short = format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60);
                if seconds >= 3600 { format!("{}:{short}", seconds / 3600) } else { short }
            }
            ("input_datetime", "year") => plain(value),
            _ => format::rounded(number, 0, 2, language),
        };
        return format::with_unit(text, unit(store, entity, key), language);
    }
    let text = plain(value);
    if key == "device_class" {
        return format::attribute_value(store, entity, key, &text);
    }
    date(store, &text)
        .or_else(|| translated(store, entity, &format!("{key}.state.{text}")).cloned())
        .unwrap_or(text)
}

/// The value of an attribute, in lines that can still be too long.
pub(crate) fn value(store: &Store, entity: &Entity, key: &str, value: &Value) -> Vec<String> {
    if key == "supported_features"
        && let Some(known) = features(entity.domain())
    {
        let bits = value.as_u64().unwrap_or(0);
        let names: Vec<&str> = known.iter().filter(|f| bits & f.1 != 0).map(|f| f.0).collect();
        return vec![if names.is_empty() { format::text(store, "none").into() } else { names.join(", ") }];
    }
    match value {
        Value::Object(_) => yaml(value),
        Value::Array(list) if list.iter().any(|v| v.is_object() || v.is_array()) => yaml(value),
        Value::Array(list) => {
            let option = option_of(entity.domain(), key);
            let texts: Vec<String> = list
                .iter()
                .map(|item| match option {
                    Some("") => format::state(store, &Entity { state: plain(item), ..entity.clone() }),
                    other => single(store, entity, other.unwrap_or(key), item),
                })
                .collect();
            vec![texts.join(", ")]
        }
        _ => vec![single(store, entity, key, value)],
    }
}

/// A text in YAML, with quotes if it could be something else.
fn quoted(text: &str) -> String {
    let word = text.to_ascii_lowercase();
    let special = matches!(word.as_str(), "" | "~" | "null" | "true" | "false" | "y" | "n" | "yes" | "no" | "on" | "off");
    let unsafe_start = text.starts_with(|c: char| "-?:,[]{}#&*!|=>'\"%@`".contains(c) || c.is_whitespace());
    let unsafe_part = text.contains(": ") || text.contains(" #") || text.ends_with(|c: char| c == ':' || c.is_whitespace());
    let number = text.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '+') && text.parse::<f64>().is_ok();
    let day = text.get(..10).is_some_and(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok());
    if special || unsafe_start || unsafe_part || number || day { format!("'{}'", text.replace('\'', "''")) } else { text.into() }
}

/// Lines of YAML. They have no indentation, because the original drops it, too.
fn yaml(value: &Value) -> Vec<String> {
    fn entry(start: String, value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(text) if text.contains('\n') => {
                out.push(format!("{start} |-"));
                out.extend(text.lines().map(str::to_string));
            }
            Value::Object(o) if !o.is_empty() => nested(start, value, out),
            Value::Array(a) if !a.is_empty() => nested(start, value, out),
            Value::String(text) => out.push(format!("{start} {}", quoted(text))),
            other => out.push(format!("{start} {other}")),
        }
    }
    fn nested(start: String, value: &Value, out: &mut Vec<String>) {
        let mut lines = yaml(value);
        if start == "-" && !lines.is_empty() {
            lines[0] = format!("- {}", lines[0]);
        } else {
            out.push(start);
        }
        out.append(&mut lines);
    }
    let mut out = vec![];
    match value {
        Value::Object(o) if !o.is_empty() => o.iter().for_each(|(key, value)| entry(format!("{}:", quoted(key)), value, &mut out)),
        Value::Array(a) if !a.is_empty() => a.iter().for_each(|value| entry("-".into(), value, &mut out)),
        other => out.push(other.to_string()),
    }
    out
}

/// Breaks a text into lines, and words that are too long anywhere.
pub(crate) fn lines(text: &str, width: f32) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for line in wrap(text, SIZE, width) {
        if text_width(&line, SIZE, false) <= width {
            out.push(line);
            continue;
        }
        let mut part = String::new();
        let mut used = 0.0;
        // Browsers also break after a question mark.
        for piece in line.split_inclusive('?') {
            let whole = text_width(piece, SIZE, false);
            if !part.is_empty() && used + whole > width {
                out.push(std::mem::take(&mut part));
                used = 0.0;
            }
            for letter in piece.chars() {
                let w = text_width(letter.encode_utf8(&mut [0; 4]), SIZE, false);
                if used + w > width && !part.is_empty() {
                    out.push(std::mem::take(&mut part));
                    used = 0.0;
                }
                part.push(letter);
                used += w;
            }
        }
        out.push(part);
    }
    out
}

/// The order of a dictionary, with numbers by their value.
pub(crate) fn compare(a: &str, b: &str) -> Ordering {
    fn parts(text: &str) -> Vec<(u64, String)> {
        let mut out: Vec<(u64, String)> = vec![];
        let mut digits = false;
        for c in text.chars().flat_map(char::to_lowercase) {
            let c = match c {
                'ä' | 'à' | 'á' | 'â' => 'a',
                'ö' | 'ó' | 'ô' => 'o',
                'ü' | 'ú' | 'û' => 'u',
                'é' | 'è' | 'ê' => 'e',
                'ß' => 's',
                other => other,
            };
            if let (Some(digit), true) = (c.to_digit(10), digits)
                && let Some(last) = out.last_mut()
            {
                last.0 = last.0.saturating_mul(10).saturating_add(digit.into());
                continue;
            }
            digits = c.is_ascii_digit();
            // Numbers are before letters, and spaces before both.
            out.push(match c.to_digit(10) {
                Some(digit) => (digit.into(), "0".into()),
                None => (0, c.into()),
            });
        }
        out
    }
    let key = |text| parts(text).into_iter().map(|(number, letter)| (letter, number)).collect::<Vec<_>>();
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

impl Builder<'_> {
    /// Returns where the lists end.
    pub(crate) fn attributes(&mut self, entity: &Entity, width: f32) -> f32 {
        let store = self.context.store;
        let time = |at: f64| Local.timestamp_opt(at as i64, 0).earliest().map_or(String::new(), |at| format::exact_date_time(store, &at));
        let text = |key| format::text(store, key).to_string();
        let general = vec![
            ("ID".to_string(), vec![entity.id.clone()]),
            (text("more.state"), vec![format::state(store, entity)]),
            (text("more.last_changed"), vec![time(entity.last_changed)]),
            (text("more.last_updated"), vec![time(entity.last_updated)]),
        ];
        let y = self.facts(format::text(store, "more.entity"), general, 28.0, width);
        let mut list: Vec<_> = entity.attributes.iter().map(|(k, v)| (label(store, entity, k), value(store, entity, k, v))).collect();
        list.sort_by(|a, b| compare(&a.0, &b.0));
        self.facts(format::text(store, "more.attributes"), list, y + 24.0, width)
    }

    /// A list of names and values in a frame.
    fn facts(&mut self, title: &str, list: Vec<(String, Vec<String>)>, y: f32, width: f32) -> f32 {
        let palette = self.palette;
        let mut heading = Canvas::default();
        heading.text(title, EDGE, 8.0, SIZE, palette.secondary, true, Align::Left);
        self.canvas(Rect { x: 0.0, y, w: width, h: 20.0 }, heading, false, 0.0, quiet());
        let top = y + 20.0;
        let room = width - 2.0 * EDGE;
        let mut rows = vec![];
        for (name, value) in list {
            let mut value: Vec<String> = value.iter().take(MOST_LINES).flat_map(|line| lines(line, room * 0.6)).collect();
            if value.len() > MOST_LINES {
                value.truncate(MOST_LINES);
                value.push("…".into());
            }
            let wide = value.iter().map(|l| text_width(l, SIZE, false)).fold(0.0, f32::max);
            let name = lines(&name, room - GAP - wide);
            let h = (name.len().max(value.len()) as f32 * LINE + 16.0).max(40.0);
            rows.push((name, value, h));
        }
        let empty = rows.is_empty();
        let inner = if empty { 40.0 } else { rows.iter().map(|r| r.2 + 1.0).sum::<f32>() - 1.0 };
        self.passive(Kind::Surface, Rect { x: 0.0, y: top, w: width, h: inner + 2.0 }, |_| {});
        let mut y = top + 1.0;
        if empty {
            let mut canvas = Canvas::default();
            canvas.text(format::text(self.context.store, "none"), width / 2.0, inner / 2.0, SIZE, palette.secondary, false, Align::Center);
            self.canvas(Rect { x: 0.0, y, w: width, h: inner }, canvas, false, 0.0, quiet());
        }
        for (index, (name, value, h)) in rows.into_iter().enumerate() {
            if index > 0 {
                self.passive(Kind::Divider, Rect { x: 1.0, y, w: width - 2.0, h: 1.0 }, |_| {});
                y += 1.0;
            }
            let mut canvas = Canvas::default();
            for (texts, x, color, align) in [(name, EDGE, palette.secondary, Align::Left), (value, width - EDGE, palette.text, Align::Right)] {
                let first = (h - LINE * texts.len() as f32) / 2.0;
                for (i, line) in texts.iter().enumerate() {
                    canvas.text(line, x, first + LINE * (i as f32 + 0.5), SIZE, color, false, align);
                }
            }
            self.canvas(Rect { x: 0.0, y, w: width, h }, canvas, false, 0.0, quiet());
            y += h;
        }
        top + inner + 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shown(language: &str, id: &str, attributes: Value) -> Vec<(String, String)> {
        let mut store = Store::new(language);
        store.apply_states(&json!({"a": {id: {"s": "on", "a": attributes}}}));
        let entity = store.get(id).unwrap();
        let mut list: Vec<_> =
            entity.attributes.iter().map(|(k, v)| (label(&store, entity, k), value(&store, entity, k, v).join("\n"))).collect();
        list.sort_by(|a, b| compare(&a.0, &b.0));
        list
    }

    /// Texts of the original frontend.
    #[test]
    fn values_are_written_as_in_the_original() {
        let attributes = json!({
            "yes": true, "nothing": null, "number": 12345.6789, "small": 0.00012, "day": "2026-05-06", "list": [1, 2.5, "three", true, null],
            "empty_list": [], "empty_object": {}, "mac_address": "aa:bb", "ip": "1.2.3.4", "user_id": "abc", "item_10": 1, "item_2": 2,
            "Ärger": "ü", "version": "2026.12.3", "friendly_name": "Zoo",
        });
        let list = shown("de", "sensor.zoo", attributes);
        let list: Vec<_> = list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(list, [
            ("Anzeigename", "Zoo"), ("Ärger", "ü"), ("Day", "6. Mai 2026"), ("Empty list", ""), ("Empty object", "{}"), ("IP", "1.2.3.4"),
            ("Item 2", "2"), ("Item 10", "1"), ("List", "1, 2,5, three, true, Unbekannt"), ("MAC address", "aa:bb"),
            ("Nothing", "Unbekannt"), ("Number", "12.345,68"), ("Small", "0"), ("User ID", "abc"), ("Version", "2026.12.3"), ("Yes", "true"),
        ]);
    }

    #[test]
    fn units_and_features_follow_the_domain() {
        let list = shown("en", "light.a", json!({"brightness": 128, "max_color_temp_kelvin": 6535, "supported_features": 36}));
        let values: Vec<_> = list.iter().map(|l| l.1.as_str()).collect();
        assert_eq!(values, ["50%", "6,535 K", "Effect, Transition"]);
        assert_eq!(shown("de", "media_player.a", json!({"media_duration": 213}))[0].1, "03:33");
        assert_eq!(shown("de", "sun.sun", json!({"azimuth": 259.08}))[0].1, "259,08°");
        assert_eq!(shown("en", "light.a", json!({"supported_features": 0}))[0].1, "None");
    }

    #[test]
    fn nested_values_are_yaml() {
        let text = yaml(&json!({"a": 1, "b": {"c": "text: with colon", "d": [1, 2]}, "e": null, "f": [], "m": "x\ny"})).join("\n");
        assert_eq!(text, "a: 1\nb:\nc: 'text: with colon'\nd:\n- 1\n- 2\ne: null\nf: []\nm: |-\nx\ny");
        assert_eq!(yaml(&json!([{"id": 1, "name": "One"}, {"tags": ["x", "y"]}])), ["- id: 1", "name: One", "- tags:", "- x", "- 'y'"]);
        assert_eq!(["yes", "12", "it's", "-a", "2026-05-06"].map(quoted), ["'yes'", "'12'", "it's", "'-a'", "'2026-05-06'"]);
    }

    #[test]
    fn long_words_are_broken() {
        let address = "/api/media_player_proxy/media_player.walkman?token=c8639e61769a8c7814528e8cacdf338e4b14b08ada3770ec09c25a8b867dfb8d";
        let parts = lines(address, 296.4);
        assert!(parts.len() > 2 && parts.concat() == address);
        assert!(parts.iter().all(|p| text_width(p, SIZE, false) <= 298.0), "{parts:?}");
        assert!(parts.iter().any(|p| p.starts_with("token=")));
        assert!(lines("", 100.0).is_empty());
    }
}
