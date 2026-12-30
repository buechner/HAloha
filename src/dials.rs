//! The gauge, light, thermostat, humidifier and entity cards.

use crate::locale::Locale;
use crate::canvas::{Align, Canvas, arc, fit, rgb, text_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, BORDER, Builder, ROW, flag, none, or, row_count, supports};
use crate::color::{self, Rgb};
use crate::features;
use crate::format;
use crate::grid::Rect;
use crate::sparkline::{self, Footer};
use crate::special_rows::Edge;
use crate::store::Entity;
use crate::{Dial, Kind};
use serde_json::{Value, json};

const INFO: Rgb = 0x039be5;
/// Line spacing of the page around the drawing of a gauge.
const GAUGE_GAP: f32 = 5.4;

pub(crate) struct Gauge;

impl Card for Gauge {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        4.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { min_rows: 2, ..Default::default() }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        // A message instead of the card has a fixed height.
        if ui.entity(&card["entity"]).is_none() { ROW } else { ui.gauge_height(width) }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        ui.gauge(card, area);
    }
}

/// What a dial, slider or pair of buttons changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Field {
    /// Target 1 is a single value, 2 the low and 3 the high end.
    Temperature,
    Brightness,
    ColorTemp,
    Hue,
    /// The hue of a colour without any white.
    PureHue,
    Saturation,
    Position,
    Tilt,
    Percentage,
    Humidity,
    Number,
    Volume,
    /// Seconds of the playback.
    Seek,
}

impl Field {
    fn attribute(self, target: i32) -> &'static str {
        match self {
            Self::Temperature => ["temperature", "target_temp_low", "target_temp_high"][(target - 1).clamp(0, 2) as usize],
            Self::Brightness => "brightness",
            Self::ColorTemp => "color_temp_kelvin",
            Self::Hue | Self::PureHue | Self::Saturation => "hs_color",
            Self::Position => "current_position",
            Self::Tilt => "current_tilt_position",
            Self::Percentage => "percentage",
            Self::Humidity => "humidity",
            Self::Number => "value",
            Self::Volume => "volume_level",
            Self::Seek => "media_position",
        }
    }

    pub fn read(self, entity: &Entity, target: i32) -> Option<f64> {
        let value = entity.attr_f64(self.attribute(target));
        match self {
            Self::Brightness => value.map(|v| (v / 2.55).round()),
            Self::Volume => value.map(|v| (v * 100.0).round()),
            Self::Number => entity.state.parse().ok(),
            Self::Hue | Self::PureHue | Self::Saturation => entity.attr("hs_color")?.get(usize::from(self == Self::Saturation))?.as_f64(),
            _ => value,
        }
    }

    /// Changes the entity the way Home Assistant will do it, and returns the
    /// service with its data for that.
    pub fn write(self, entity: &mut Entity, spec: &DialSpec, target: i32, value: f64) -> (&'static str, Value) {
        let mut set = |key: &str, value: Value| {
            entity.attributes.insert(key.into(), value);
        };
        let key = self.attribute(target);
        match self {
            Self::Temperature if target == 1 => {
                set(key, value.into());
                ("set_temperature", json!({"temperature": value}))
            }
            Self::Temperature => {
                // One end pushes the other one along.
                let low = entity.attr_f64("target_temp_low").unwrap_or(spec.min);
                let high = entity.attr_f64("target_temp_high").unwrap_or(spec.max);
                let (low, high) = if target == 2 { (value, high.max(value)) } else { (low.min(value), value) };
                entity.attributes.insert("target_temp_low".into(), low.into());
                entity.attributes.insert("target_temp_high".into(), high.into());
                ("set_temperature", json!({"target_temp_low": low, "target_temp_high": high}))
            }
            Self::Brightness => {
                set(key, (value * 2.55).round().into());
                entity.state = "on".into();
                ("turn_on", json!({"brightness_pct": value}))
            }
            Self::ColorTemp => {
                set(key, value.into());
                entity.state = "on".into();
                ("turn_on", json!({"color_temp_kelvin": value}))
            }
            Self::PureHue => {
                set(key, json!([value, 100.0]));
                entity.state = "on".into();
                ("turn_on", json!({"hs_color": [value, 100.0]}))
            }
            Self::Hue | Self::Saturation => {
                let colored = matches!(entity.attr_str("color_mode"), Some("hs" | "xy" | "rgb" | "rgbw" | "rgbww"));
                let hue = Self::Hue.read(entity, 1).unwrap_or(0.0);
                let saturation = Self::Saturation.read(entity, 1).filter(|s| *s > 0.0 && colored).unwrap_or(100.0);
                let color = if self == Self::Hue { json!([value, saturation]) } else { json!([hue, value]) };
                entity.attributes.insert(key.into(), color.clone());
                entity.state = "on".into();
                ("turn_on", json!({"hs_color": color}))
            }
            Self::Position => {
                set(key, value.into());
                let valve = entity.domain() == "valve";
                (if valve { "set_valve_position" } else { "set_cover_position" }, json!({"position": value}))
            }
            Self::Tilt => {
                set(key, value.into());
                ("set_cover_tilt_position", json!({"tilt_position": value}))
            }
            Self::Percentage => {
                set(key, value.into());
                ("set_percentage", json!({"percentage": value}))
            }
            Self::Humidity => {
                set(key, value.into());
                ("set_humidity", json!({"humidity": value}))
            }
            Self::Number => {
                entity.state = value.to_string();
                ("set_value", json!({"value": value}))
            }
            Self::Volume => {
                set(key, (value / 100.0).into());
                ("volume_set", json!({"volume_level": value / 100.0}))
            }
            Self::Seek => {
                set(key, value.into());
                set("media_position_updated_at", chrono::Utc::now().to_rfc3339().into());
                ("media_seek", json!({"seek_position": value}))
            }
        }
    }
}

/// How a dial changes its entity.
#[derive(Debug, Clone, PartialEq)]
pub struct DialSpec {
    pub entity: String,
    pub field: Field,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

/// What a gauge shows.
pub(crate) struct Reading {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub text: String,
    /// Start, colour and label of the coloured parts.
    pub levels: Vec<(f64, Rgb, String)>,
    pub base: Rgb,
    pub needle: bool,
}

pub(crate) fn severity_color(name: &str) -> Option<Rgb> {
    Some(match name {
        "red" => 0xdb4437,
        "green" => 0x43a047,
        "yellow" => 0xffa600,
        "normal" => INFO,
        _ => return None,
    })
}

/// Start, colour and label of the coloured parts of a gauge, in order.
pub(crate) fn levels(card: &Value, disabled: Rgb) -> Vec<(f64, Rgb, String)> {
    let mut levels: Vec<(f64, Rgb, String)> = match (card["segments"].as_array(), card["severity"].as_object()) {
        (Some(segments), _) => segments
            .iter()
            .filter_map(|s| {
                let color = color::named(s["color"].as_str()?, disabled).unwrap_or(INFO);
                Some((s["from"].as_f64()?, color, s["label"].as_str().unwrap_or("").to_string()))
            })
            .collect(),
        (None, Some(severity)) => {
            severity.iter().filter_map(|(k, v)| Some((v.as_f64()?, severity_color(k)?, String::new()))).collect()
        }
        _ => vec![],
    };
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    levels
}

pub fn thermostat_rows(card: &Value) -> usize {
    (card["features"].as_array().map_or(0, Vec::len) * 2).div_ceil(3)
}

/// A number for the middle of a dial, whose decimals are smaller.
fn big_number(value: f64, locale: &Locale) -> (String, String) {
    let text = format::rounded(value, 0, 1, locale);
    let split = text.find(['.', ',']).unwrap_or(text.len());
    (text[..split].to_string(), text[split..].to_string())
}

pub(crate) fn mode_icon(mode: &str) -> &'static str {
    match mode {
        "cool" => "mdi:snowflake",
        "dry" => "mdi:water-percent",
        "fan_only" => "mdi:fan",
        "auto" => "mdi:thermostat-auto",
        "heat" => "mdi:fire",
        "off" => "mdi:power",
        "heat_cool" => "mdi:sun-snowflake-variant",
        _ => "mdi:thermostat",
    }
}

pub fn dims(entity: &Entity) -> bool {
    entity.attr("supported_color_modes").and_then(Value::as_array).is_some_and(|modes| {
        modes.iter().any(|m| !matches!(m.as_str(), Some("onoff" | "unknown") | None))
    })
}

impl Builder<'_> {
    // ----- Gauge -----

    fn gauge_height(&self, w: f32) -> f32 {
        (w - BORDER - 24.0).min(250.0) * 0.55 + GAUGE_GAP + 24.0 + 28.0 + BORDER
    }

    /// The arch of a gauge with its value, around the middle `cx`.
    pub(crate) fn arch(&self, canvas: &mut Canvas, (cx, top, w, h): (f32, f32, f32, f32), reading: &Reading) {
        let start = canvas.mark();
        let (value, min, max) = (reading.value, reading.min, reading.max);
        let (mut text, mut levels) = (reading.text.clone(), reading.levels.clone());
        let angle = |v: f64| 180.0 + (((v - min) / (max - min)).clamp(0.0, 1.0) * 180.0) as f32;
        let (cy, r, thick) = (top + w * 0.5, w * 0.4, w * 0.12);
        canvas.stroke(arc(cx, cy, r, 180.0, 360.0), self.palette.background, thick);
        if reading.needle {
            if levels.is_empty() {
                levels.push((min, reading.base, String::new()));
            }
            if levels[0].0 != min {
                levels.insert(0, (min, INFO, String::new()));
            }
            for (from, color, _) in &levels {
                if angle(*from) < 359.9 {
                    canvas.stroke(arc(cx, cy, r, angle(*from), 360.0), rgb(*color), thick);
                }
            }
            if let Some((_, _, label)) = levels.iter().rev().find(|l| value >= l.0)
                && !label.is_empty()
            {
                text = label.clone();
            }
            // The needle points outwards and lies on the arc.
            let (sin, cos) = (angle(value) - 180.0).to_radians().sin_cos();
            let at = |x: f32, y: f32| {
                let (x, y) = (x * w / 100.0, y * w / 100.0);
                format!("{:.2} {:.2}", cx + x * cos - y * sin, cy + x * sin + y * cos)
            };
            let (a, b) = (w / 100.0, 2.0 * w / 100.0);
            let shape = format!(
                "M {} L {} A {a:.2} {a:.2} 0 0 0 {} L {} A {b:.2} {b:.2} 0 0 0 {} Z",
                at(-34.0, -3.0), at(-40.0, -1.0), at(-40.0, 1.0), at(-34.0, 3.0), at(-34.0, -3.0)
            );
            canvas.fill(shape.clone(), self.palette.text);
            canvas.stroke(shape, self.palette.card, w / 100.0);
        } else {
            let color = match levels.iter().rev().find(|l| value >= l.0) {
                Some(level) => level.1,
                None if levels.is_empty() => reading.base,
                None => INFO,
            };
            if angle(value) > 180.0 {
                canvas.stroke(arc(cx, cy, r, 180.0, angle(value)), rgb(color), thick);
            }
        }
        // The text fills a box of limited height and width.
        let size = (0.39 * h / 1.172).min(0.5 * w / text_width(&text, 1.0, false).max(0.1));
        canvas.text(&text, cx, top + 0.9 * h - 0.586 * size, size, self.palette.text, false, Align::Center);
        canvas.keep(start, Rect { x: cx - w / 2.0, y: top, w, h });
    }

    fn gauge(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let attribute = card["attribute"].as_str();
        let raw = match attribute {
            Some(key) => entity.attr(key).and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok())),
            None => entity.state.parse().ok(),
        };
        let Some(value) = raw else {
            let key = if entity.state == "unavailable" { "unavailable" } else { "not_a_number" };
            return self.notice(area, &format!("{}: {}", format::text(store, key), entity.id));
        };
        let (text, unit) = match attribute {
            Some(key) => format::attribute_parts(store, entity, key).unwrap_or_default(),
            None => format::state_parts(store, entity),
        };
        let text = format::with_unit(text, card["unit"].as_str().unwrap_or(&unit), &store.locale);

        let min = card["min"].as_f64().unwrap_or(0.0);
        let max = card["max"].as_f64().unwrap_or(100.0);
        let levels = levels(card, self.disabled);
        let base = card["color"].as_str().and_then(|c| color::named(c, self.disabled)).unwrap_or(INFO);
        let needle = flag(&card["needle"], false);

        let inner_w = area.w - BORDER - 24.0;
        let inner_h = area.h - BORDER - 24.0 - 28.0;
        // With a fixed height the drawing also has to fit into the height.
        let fixed = row_count(card).is_some();
        let w = if fixed { inner_w.min(inner_h / 0.55) } else { inner_w }.clamp(0.0, 250.0);
        let gap = if fixed { 8.5 } else { GAUGE_GAP };
        let h = w * 0.55 + gap;
        let top = 1.0 + 12.0 + (inner_h - h) / 2.0;
        let cx = area.w / 2.0;
        let mut canvas = Canvas::default();
        self.arch(&mut canvas, (cx, top, w, h), &Reading { value, min, max, text, levels, base, needle });
        let name = fit(&format::name(entity, &card["name"]), 14.0, false, inner_w);
        let y = area.h - 1.0 - 12.0 - 14.0;
        let y = if fixed { y } else { top + h + 14.0 };
        canvas.text(&name, cx, y, 14.0, self.palette.text, false, Align::Center);
        let actions = self.entity_actions(entity, card);
        self.canvas(area, canvas, true, 0.0, actions);
    }

    // ----- Entity -----

    pub(crate) fn entity_card(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let (value, unit) = match card["attribute"].as_str() {
            Some(key) => {
                let (value, unit) = format::attribute_parts(store, entity, key)
                    .unwrap_or_else(|| (format::text(store, "unknown").into(), String::new()));
                (value, unit)
            }
            None => format::state_parts(store, entity),
        };
        let unit = card["unit"].as_str().unwrap_or(&unit);
        let colored = sparkline::colored(card, entity.domain() == "light");
        let icon = if colored { color::icon_color(entity, card["color"].as_str(), self.disabled) } else { color::STATE_ICON };

        let mut canvas = Canvas::default();
        let width = area.w - BORDER - 32.0;
        let name = fit(&format::name(entity, &card["name"]), 16.0, true, width - 24.0);
        canvas.text(&name, 17.0, 29.0, 16.0, self.palette.secondary, true, Align::Left);
        canvas.icon(&format::icon(store, entity, &card["icon"]), area.w - 29.0, 30.0, 24.0, rgb(icon));
        // The value is in the middle of the space that a higher card has left.
        let footer = Footer::of(card);
        let spare = (area.h - self.entity_height(card, area.w)).max(0.0);
        // In a section the graph is fixed to the bottom, and the text stays at the top.
        let y = 61.8 + if (footer.is_some() || !card["footer"].is_null()) && self.in_section { 0.0 } else { spare / 2.0 };
        if let Some(footer) = &footer {
            let accent = if card["color"].is_string() { rgb(icon) } else { rgb(0xff9800) };
            self.footer(&mut canvas, footer, area, accent);
        }
        let unit_width = if unit.is_empty() { 0.0 } else { text_width(unit, 16.0, false) + 4.0 };
        let value = fit(&value, 28.0, false, width - unit_width);
        let start = canvas.mark();
        let used = canvas.text(&value, 17.0, y, 28.0, self.palette.text, false, Align::Left);
        if !unit.is_empty() {
            canvas.text(unit, 17.0 + used + 4.0, y + 4.2, 16.0, self.palette.secondary, false, Align::Left);
        }
        // The original writes the value of a sensor card from the left in all languages.
        if card["type"] == "sensor" {
            canvas.keep(start, Rect { x: 0.0, ..area });
        }
        let actions = self.entity_actions(entity, card);
        self.canvas(area, canvas, true, 0.0, actions);
        self.lower_edge(card, footer, area);
    }

    /// What is below the value of an entity or statistic card.
    pub(crate) fn lower_edge(&mut self, card: &Value, graph: Option<Footer>, area: Rect) {
        if let Some(footer) = graph {
            return self.footer_details(footer, area);
        }
        let area = Rect { x: area.x + 1.0, y: area.y + 1.0, w: area.w - BORDER, h: area.h - BORDER };
        let h = self.edge_height(&card["footer"], Edge::Below, area.w);
        self.edge(&card["footer"], Edge::Below, Rect { y: area.y + area.h - h, h, ..area });
    }

    /// The graph always opens the details, whatever the card does.
    pub(crate) fn footer_details(&mut self, footer: Footer, area: Rect) {
        let height = (area.w - BORDER) / 5.0;
        let actions = Actions { entity: Some(footer.entity), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        let place = Rect { y: area.y + area.h - height, h: height, ..area };
        self.canvas(place, Canvas::default(), false, 0.0, actions);
    }

    pub(crate) fn entity_height(&self, card: &Value, w: f32) -> f32 {
        95.6 + if Footer::of(card).is_some() { (w - BORDER) / 5.0 } else { self.edge_height(&card["footer"], Edge::Below, w - BORDER) }
    }

    /// Values of a small graph with their times.
    pub(crate) fn readings(&self, footer: &Footer) -> Vec<(f64, Option<f64>)> {
        let store = self.context.store;
        let recorded = store.history.get(&footer.feed());
        let now = store.get(&footer.entity).and_then(|e| e.state.parse::<f64>().ok());
        let mut readings: Vec<(f64, Option<f64>)> = recorded
            .and_then(|h| h.get(&footer.entity))
            .into_iter()
            .flatten()
            .map(|p| (p.at, p.state.number()))
            .collect();
        if readings.is_empty() {
            // The current value as a level line, also while loading.
            readings.push((self.now - footer.hours * 3600.0, now));
        }
        readings
    }

    pub(crate) fn footer(&self, canvas: &mut Canvas, footer: &Footer, area: Rect, color: slint::Color) {
        let store = self.context.store;
        let readings = self.readings(footer);
        let width = area.w - BORDER;
        let start = canvas.mark();
        if !sparkline::draw(canvas, footer, &readings, self.now, 1.0, area.h - 1.0, (width, width / 5.0), if self.frame.is_some() { self.lower_corners(area)[0] } else { 11.0 }, color) {
            let text = format::text(store, "no_history");
            canvas.text(text, area.w / 2.0, area.h - width / 10.0, 14.0, self.palette.secondary, false, Align::Center);
        }
        canvas.keep(start, Rect { x: 0.0, ..area });
    }

    // ----- Light -----

    fn light_size(w: f32) -> f32 {
        (w - BORDER - 32.0).clamp(100.0, 200.0)
    }

    pub(crate) fn light_height(&self, w: f32) -> f32 {
        // The name moves up into the opening of the slider.
        Self::light_size(w) + 32.0 - 56.0 + 32.0 + 53.8 + BORDER
    }

    fn more_info(&mut self, entity: &Entity, area: Rect) {
        let actions = Actions { entity: Some(entity.id.clone()), hold: none(), ..Default::default() };
        let color = self.palette.secondary;
        let button = Rect { x: area.x + area.w - 49.0, y: area.y + 1.0, w: 48.0, h: 48.0 };
        self.push(Kind::IconButton, button, |item| {
            item.icon = format::glyph("mdi:dots-vertical").into();
            item.color = color;
        }, actions);
    }

    pub(crate) fn light(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let size = Self::light_size(area.w);
        let top = 1.0 + (area.h - self.light_height(area.w)) / 2.0 + 16.0;
        let mut canvas = Canvas::default();
        let name = fit(&format::name(entity, &card["name"]), 16.8, false, area.w - BORDER - 32.0);
        let name_y = top + size + 16.0 - 56.0 + 16.0 + 26.9 + 13.4;
        canvas.text(&name, area.w / 2.0, name_y, 16.8, self.palette.text, false, Align::Center);
        if entity.is_missing_value() {
            let state = format::state(store, entity);
            canvas.text(&state, area.w / 2.0, name_y - 26.9, 16.8, self.palette.text, false, Align::Center);
        }
        let quiet = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        self.canvas(area, canvas, true, 0.0, quiet);

        let color = color::icon_color(entity, None, self.disabled);
        let dial = Dial {
            light: true,
            hidden: !dims(entity),
            min: 1.0,
            max: 100.0,
            step: 1.0,
            has_value: true,
            value: (entity.attr_f64("brightness").unwrap_or(0.0) / 255.0 * 100.0).round() as f32,
            color: rgb(0x009ac7),
            track: self.palette.track,
            locked: entity.state == "unavailable",
            icon: format::icon(store, entity, &card["icon"]).into(),
            icon_color: rgb(color),
            unit: format::with_unit(String::new(), "%", &store.locale).into(),
            ..Default::default()
        };
        let actions = Actions {
            entity: Some(entity.id.clone()),
            tap: or(&card["tap_action"], json!({"action": "toggle"})),
            hold: card["hold_action"].clone(),
            double: card["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            dial: Some(DialSpec { entity: entity.id.clone(), field: Field::Brightness, min: 1.0, max: 100.0, step: 1.0 }),
            ..Default::default()
        };
        let place = Rect { x: area.x + (area.w - size) / 2.0, y: area.y + top, w: size, h: size };
        self.push(Kind::Dial, place, |item| item.dial = dial, actions);
        self.more_info(entity, area);
    }

    // ----- Thermostat -----

    pub(crate) fn thermostat_height(&self, card: &Value, w: f32) -> f32 {
        BORDER + 48.0 + (w - BORDER).min(336.0)
            + self.entity(&card["entity"]).map_or(0.0, |e| features::total_height(e, features::list(card)))
    }

    pub(crate) fn thermostat(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let heater = entity.domain() == "water_heater";
        self.dial_title(entity, card, area);

        let state = entity.state.as_str();
        let attr = |key: &str| entity.attr_f64(key);
        let current = attr("current_temperature");
        let available = state != "unavailable";
        let single = supports(entity, 1) && attr("temperature").is_some();
        let dual = !heater && !single && supports(entity, 2)
            && attr("target_temp_low").is_some() && attr("target_temp_high").is_some();
        let active = color::is_active(entity);
        let state_color = color::state_color(entity, self.disabled);
        let action = entity.attr_str("hvac_action").filter(|a| *a != "off");
        let action_color = action
            .filter(|_| active)
            .and_then(color::action_mode)
            .and_then(|mode| color::color_for(entity, mode, self.disabled));
        let fahrenheit = store.temperature_unit == "°F";
        let step = attr("target_temp_step").filter(|s| *s > 0.0).unwrap_or(if fahrenheit { 1.0 } else { 0.5 });
        let digits = step.to_string().split_once('.').map_or(0, |(_, d)| d.len());
        let modes: Vec<&str> =
            entity.attr("hvac_modes").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        // A device that only heats or only cools keeps that side also in "auto".
        let mut sides = modes.iter().copied().filter(|m| matches!(*m, "heat" | "cool" | "heat_cool"));
        let mode = match (sides.next(), sides.next(), state) {
            (Some(only), None, "off" | "auto") => only,
            _ => state,
        };
        let mode = match mode {
            _ if heater => 0,
            "heat" => 0,
            "cool" => 1,
            _ => 2,
        };
        let shows_current = flag(&card["show_current_as_primary"], false) && current.is_some() && !heater;
        let target = |key: &str| {
            format::with_unit(
                format::rounded(attr(key).unwrap_or(0.0), digits, digits, &store.locale),
                &store.temperature_unit,
                &store.locale,
            )
        };
        let has_target = single || dual;
        let label = if !available {
            format::text(store, "unavailable").to_string()
        } else if heater {
            if single { format::text(store, "target").into() } else { format::state(store, entity) }
        } else if action.is_some() {
            format::attribute(store, entity, "hvac_action").unwrap_or_default()
        } else if shows_current || has_target {
            format::state(store, entity)
        } else {
            String::new()
        };
        let (secondary_icon, secondary) = if shows_current && single {
            ("mdi:thermostat", target("temperature"))
        } else if shows_current && dual {
            ("mdi:thermostat", format!("{} · {}", target("target_temp_low"), target("target_temp_high")))
        } else if let (Some(_), false) = (current, shows_current) {
            ("mdi:thermometer", format::attribute(store, entity, "current_temperature").unwrap_or_default())
        } else {
            ("", String::new())
        };
        let big = shows_current.then(|| {
            big_number(current.unwrap_or(0.0), &store.locale)
        });
        let (big, decimals) = big.unwrap_or_default();
        let neutral = |rgb_value: Option<Rgb>| rgb_value.map_or(self.palette.disabled, rgb);
        let track = self.palette.disabled;
        let side = |mode: &str| neutral(color::color_for(entity, if active { mode } else { "off" }, self.disabled));
        let (min, max) = (attr("min_temp").unwrap_or(7.0), attr("max_temp").unwrap_or(35.0));
        let ink = action_color.map_or(self.palette.text, rgb);
        let dial = Dial {
            min: min as f32,
            max: max as f32,
            step: step as f32,
            digits: digits as i32,
            separator: store.locale.decimal.into(),
            unit: store.temperature_unit.as_str().into(),
            has_value: single && available,
            value: attr("temperature").unwrap_or(0.0) as f32,
            dual: dual && available,
            low: attr("target_temp_low").unwrap_or(0.0) as f32,
            high: attr("target_temp_high").unwrap_or(0.0) as f32,
            has_current: current.is_some_and(|c| c >= min && c <= max),
            current: current.unwrap_or(0.0) as f32,
            mode,
            inactive: !active,
            color: neutral(state_color),
            low_color: side("heat"),
            high_color: side("cool"),
            track: track.with_alpha(0.3),
            glow: action_color.map_or(track.with_alpha(0.0), |c| rgb(c).with_alpha(0.15)),
            locked: !available || !has_target,
            label: label.into(),
            label_color: if available { ink } else { self.palette.secondary },
            secondary: store.locale.isolated(secondary).into(),
            secondary_kept: true,
            secondary_icon: if secondary_icon.is_empty() { "".into() } else { format::glyph(secondary_icon).into() },
            big: big.into(),
            big_decimals: decimals.into(),
            state_text: if available && !has_target && !shows_current && !heater { format::state(store, entity).into() } else { "".into() },
            ..Default::default()
        };
        let spec = DialSpec { entity: entity.id.clone(), field: Field::Temperature, min, max, step };
        self.dial_card(entity, card, area, dial, spec);
    }

    pub(crate) fn humidifier(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        self.dial_title(entity, card, area);
        let store = self.context.store;
        let attr = |key: &str| entity.attr_f64(key);
        let available = entity.state != "unavailable";
        let active = color::is_active(entity);
        let (target, current) = (attr("humidity"), attr("current_humidity"));
        let shows_current = flag(&card["show_current_as_primary"], false) && current.is_some();
        let action = entity.attr_str("action").filter(|a| *a != "off");
        let action_color = action
            .filter(|a| *a != "idle" && active)
            .and_then(|_| color::color_for(entity, "on", self.disabled));
        let label = if !available {
            format::text(store, "unavailable").to_string()
        } else if action.is_some() {
            format::attribute(store, entity, "action").unwrap_or_default()
        } else if shows_current || target.is_some() {
            format::state(store, entity)
        } else {
            String::new()
        };
        let percent = |v: f64| format::with_unit(format::rounded(v, 0, 2, &store.locale), "%", &store.locale);
        let (icon, secondary) = match (shows_current, target, current) {
            (true, Some(target), _) => ("mdi:thermostat", percent(target)),
            (false, _, Some(current)) => ("mdi:water-percent", percent(current)),
            _ => ("", String::new()),
        };
        let (min, max) = (attr("min_humidity").unwrap_or(0.0), attr("max_humidity").unwrap_or(100.0));
        let (big, decimals) = if shows_current { big_number(current.unwrap_or(0.0), &store.locale) } else { Default::default() };
        let step = attr("target_humidity_step").filter(|s| *s > 0.0).unwrap_or(1.0);
        let track = self.palette.disabled;
        let dial = Dial {
            min: min as f32,
            max: max as f32,
            step: step as f32,
            unit: "%".into(),
            has_value: target.is_some() && available,
            value: target.unwrap_or(0.0) as f32,
            has_current: current.is_some_and(|c| c >= min && c <= max),
            current: current.unwrap_or(0.0) as f32,
            // A dehumidifier works from the target up to the current value.
            mode: i32::from(entity.attr_str("device_class") == Some("dehumidifier")),
            inactive: !active,
            color: color::state_color(entity, self.disabled).map_or(track, rgb),
            track: track.with_alpha(0.3),
            glow: action_color.map_or(track.with_alpha(0.0), |c| rgb(c).with_alpha(0.15)),
            locked: !available || target.is_none(),
            label: label.into(),
            label_color: match action_color {
                _ if !available => self.palette.secondary,
                Some(color) => rgb(color),
                None => self.palette.text,
            },
            secondary: secondary.into(),
            secondary_icon: if icon.is_empty() { "".into() } else { format::glyph(icon).into() },
            big: big.into(),
            big_decimals: decimals.into(),
            unit_below: true,
            state_text: if available && target.is_none() && !shows_current { format::state(store, entity).into() } else { "".into() },
            ..Default::default()
        };
        let spec = DialSpec { entity: entity.id.clone(), field: Field::Humidity, min, max, step };
        self.dial_card(entity, card, area, dial, spec);
    }

    fn dial_title(&mut self, entity: &Entity, card: &Value, area: Rect) {
        let mut canvas = Canvas::default();
        let name = fit(&format::name(entity, &card["name"]), 16.0, false, area.w - BORDER - 60.0);
        canvas.text(&name, area.w / 2.0, 25.0, 16.0, self.palette.text, false, Align::Center);
        let quiet = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        self.canvas(area, canvas, true, 0.0, quiet);
    }

    /// The dial below the title, and the features below it.
    fn dial_card(&mut self, entity: &Entity, card: &Value, area: Rect, dial: Dial, spec: DialSpec) {
        let features = features::total_height(entity, features::list(card));
        let room = area.h - BORDER - 48.0 - features;
        let size = (area.w - BORDER - 16.0).min(room).clamp(0.0, 320.0);
        let actions = Actions {
            entity: Some(entity.id.clone()),
            tap: none(),
            hold: none(),
            icon_tap: none(),
            icon_hold: none(),
            dial: Some(spec),
            ..Default::default()
        };
        // Without room for buttons the opening at the bottom is cut off.
        let h = if size < 250.0 { size - 16.0 } else { size };
        let place = Rect {
            x: area.x + (area.w - size) / 2.0,
            y: area.y + 49.0 + (room - h) / 2.0,
            w: size,
            h: size,
        };
        self.push(Kind::Dial, place, |item| item.dial = dial, actions);
        self.more_info(entity, area);

        let place = Rect { x: area.x + 13.0, y: area.y + area.h - 1.0 - features, w: area.w - BORDER - 24.0, h: features };
        let color = color::state_color(entity, self.disabled).unwrap_or(color::STATE_ICON);
        self.features(entity, features::list(card), place, 1, color, None, 1.0);
    }
}

