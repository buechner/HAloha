//! The weather forecast card.

use crate::canvas::{Align, Canvas, fit, text_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, BORDER, Builder, LINE, ROW, flag, none};
use crate::forecast::usual_kind;
use crate::format;
use crate::grid::Rect;
use crate::store::{Entity, Feed, Store};
use chrono::{DateTime, Datelike, NaiveDate};
use crate::zones::Local;
use serde_json::Value;

/// Width of a forecast slot with its padding.
const SLOT: f32 = 64.0;

pub(crate) struct Weather;

impl Card for Weather {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        rows(card) as f32
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let both = flag(&card["show_current"], true) && flag(&card["show_forecast"], true);
        GridSize {
            columns: Some(12),
            rows: Some(rows(card)),
            min_columns: if both { 5 } else { 4 },
            min_rows: rows(card) - usize::from(daily(card)),
        }
    }

    fn height(&self, ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        // A message instead of the card has a fixed height.
        if ui.entity(&card["entity"]).is_none() { ROW } else { ui.weather_height(card) }
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        match (card["entity"].as_str(), kind(card)) {
            (Some(entity), kind) if card["show_forecast"] != false && !matches!(kind, "" | "legacy") => {
                vec![Feed::Forecast { entity: entity.into(), kind: kind.into() }]
            }
            _ => vec![],
        }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        ui.weather(card, area);
    }
}

fn daily(card: &Value) -> bool {
    flag(&card["show_forecast"], true) && kind(card) == "daily"
}

fn rows(card: &Value) -> usize {
    1 + usize::from(flag(&card["show_current"], true))
        + usize::from(flag(&card["show_forecast"], true))
        + usize::from(daily(card))
}

struct Slot<'a> {
    raw: &'a Value,
    at: DateTime<Local>,
}

impl<'a> Slot<'a> {
    fn new(raw: &'a Value) -> Option<Self> {
        let at = DateTime::parse_from_rfc3339(raw["datetime"].as_str()?).ok()?.with_timezone(&Local);
        Some(Self { raw, at })
    }
}

fn slots<'a>(store: &'a Store, card: &Value) -> Vec<Slot<'a>> {
    if !flag(&card["show_forecast"], true) {
        return vec![];
    }
    let key = (card["entity"].as_str().unwrap_or("").to_string(), kind(card).to_string());
    let count = card["forecast_slots"].as_u64().unwrap_or(5) as usize;
    let list = store.forecasts.get(&key).map_or(&[][..], Vec::as_slice);
    if list.len() <= 2 {
        return vec![];
    }
    list.iter()
        .take(count)
        .filter_map(Slot::new)
        .collect()
}

fn kind(card: &Value) -> &str {
    card["forecast_type"].as_str().unwrap_or("")
}

fn today(now: f64) -> NaiveDate {
    DateTime::from_timestamp(now as i64, 0).unwrap_or_default().with_timezone(&Local).date_naive()
}

/// Icon of an attribute in the header.
fn attribute_icon(key: &str) -> Option<&'static str> {
    Some(match key {
        "apparent_temperature" | "temperature" => "mdi:thermometer",
        "cloud_coverage" => "mdi:weather-cloudy",
        "dew_point" => "mdi:thermometer-water",
        "humidity" => "mdi:water-percent",
        "wind_bearing" | "wind_speed" | "wind_gust_speed" => "mdi:weather-windy",
        "pressure" => "mdi:gauge",
        "uv_index" => "mdi:sun-wireless",
        "visibility" => "mdi:weather-fog",
        "precipitation" => "mdi:weather-rainy",
        _ => return None,
    })
}

fn wind(store: &Store, entity: &Entity) -> String {
    let speed = format::attribute(store, entity, "wind_speed").unwrap_or_else(|| "-".into());
    let bearing = match entity.attr("wind_bearing") {
        Some(Value::String(text)) => text.clone(),
        Some(degrees) => {
            const NAMES: [&str; 16] = [
                "wind.n", "wind.nne", "wind.ne", "wind.ene", "wind.e", "wind.ese", "wind.se", "wind.sse", "wind.s", "wind.ssw",
                "wind.sw", "wind.wsw", "wind.w", "wind.wnw", "wind.nw", "wind.nnw",
            ];
            let name = NAMES[(((degrees.as_f64().unwrap_or(0.0) + 11.25) / 22.5) as usize) % 16];
            format::text(store, name).to_string()
        }
        None => return speed,
    };
    format!("{speed} ({bearing})")
}

/// The states with a picture. Others have an icon.
const PICTURES: [&str; 15] = [
    "clear-night", "cloudy", "exceptional", "fog", "hail", "lightning", "lightning-rainy", "partlycloudy", "pouring", "rainy", "snowy",
    "snowy-rainy", "sunny", "windy", "windy-variant",
];

/// An icon makes the second line higher.
const ICON_LINE: f32 = 24.3;

type Second = Option<(Option<&'static str>, String)>;

impl Builder<'_> {
    /// The forecast that the row in a list needs.
    pub(crate) fn weather_forecast(&self, entity: &Entity) -> Option<Feed> {
        Some(Feed::Forecast { entity: entity.id.clone(), kind: usual_kind(entity)?.into() })
    }

    /// Temperature or state, and high and low of today or something else.
    fn weather_texts(&self, entity: &Entity) -> (String, Second) {
        let store = self.context.store;
        let key = (entity.id.clone(), usual_kind(entity).unwrap_or("").to_string());
        let list = store.forecasts.get(&key).map_or(&[][..], Vec::as_slice);
        let slots: Vec<Slot> = list.iter().filter_map(Slot::new).collect();
        let temperature = entity.attr("temperature").filter(|t| !t.is_null() && !entity.is_missing_value());
        let first = temperature.and_then(|_| format::attribute(store, entity, "temperature"));
        (first.unwrap_or_else(|| format::state(store, entity)), self.weather_attribute(&Value::Null, entity, &slots, false))
    }

    /// Height of the texts in a list.
    pub(crate) fn weather_lines(&self, entity: &Entity) -> f32 {
        LINE + self.weather_texts(entity).1.map_or(0.0, |(icon, _)| if icon.is_some() { ICON_LINE } else { LINE })
    }

    /// Draws the picture and the texts of a row in a list. Returns the width of the texts.
    pub(crate) fn weather_row(&self, entity: &Entity, canvas: &mut Canvas, area: Rect) -> f32 {
        const PICTURE: f32 = 40.0;
        // The name keeps some space.
        const LEAST: f32 = 60.0;
        let middle = area.h / 2.0;
        if PICTURES.contains(&entity.state.as_str()) {
            canvas.picture(&entity.state, PICTURE / 2.0, middle, PICTURE);
        } else {
            canvas.icon(&format::icon(self.context.store, entity, &Value::Null), PICTURE / 2.0, middle, PICTURE, self.palette.text);
        }
        let (first, second) = self.weather_texts(entity);
        let end = middle + self.weather_lines(entity) / 2.0;
        let y = middle - self.weather_lines(entity) / 2.0 + LINE / 2.0;
        let (first, second) = (self.context.store.locale.isolated(first), second.map(|(icon, text)| (icon, self.context.store.locale.isolated(text))));
        let mut width = canvas.text(&first, area.w, y, 14.0, self.palette.text, false, Align::Right);
        if let Some((icon, text)) = second {
            let y = end - if icon.is_some() { ICON_LINE } else { LINE } / 2.0;
            let line_start = canvas.mark();
            let mut used = canvas.text(&text, area.w, y, 14.0, self.palette.secondary, false, Align::Right);
            if let Some(icon) = icon {
                canvas.icon(&format::glyph(icon), area.w - used - 15.5, y, 24.0, self.palette.secondary);
                used += 27.5;
            }
            width = width.max(used);
            canvas.keep(line_start, Rect { x: area.w - used, w: used, ..area });
        }
        width.min(area.w - PICTURE - 24.0 - LEAST)
    }

    fn weather_heights(&self, card: &Value, slots: &[Slot], short: bool) -> (f32, f32, f32) {
        let current = slots.is_empty() || flag(&card["show_current"], true);
        let header = if !current { 0.0 } else if short { 48.0 } else { 64.0 };
        let gap = if !current || slots.is_empty() { 0.0 } else if short { 12.0 } else { 16.0 };
        let icon = if short { 40.0 } else { 52.0 };
        let low = if kind(card) == "hourly" && slots.iter().all(|s| s.raw["templow"].is_null()) { 0.0 } else { 22.4 };
        let days = if kind(card) == "twice_daily" && !short { 20.0 } else { 0.0 };
        let forecast = if slots.is_empty() { 0.0 } else { days + 12.0 + icon + 16.0 + low + 12.0 };
        (header, gap, forecast)
    }

    fn weather_height(&self, card: &Value) -> f32 {
        let slots = slots(self.context.store, card);
        let total = |short| {
            let (a, b, c) = self.weather_heights(card, &slots, short);
            a + b + c + 32.0 + BORDER
        };
        // Below this height the card uses its compact form.
        if total(false) < 235.0 { total(true) } else { total(false) }
    }

    fn weather(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        if entity.state == "unavailable" {
            return self.notice(area, &format!("{}: {}", format::text(store, "unavailable"), entity.id));
        }
        let slots = slots(store, card);
        let short = area.h < 235.0;
        let (header, gap, forecast) = self.weather_heights(card, &slots, short);
        let room = area.h - BORDER - 32.0;
        let top = 17.0 + ((room - header - gap - forecast) / 2.0).max(0.0);

        let mut canvas = Canvas::default();
        if header > 0.0 {
            self.weather_header(&mut canvas, card, entity, &slots, Rect { x: 17.0, y: top, w: area.w - BORDER - 32.0, h: header });
        }
        let actions = self.entity_actions(entity, card);
        self.canvas(area, canvas, true, 0.0, actions.clone());
        if slots.is_empty() {
            return;
        }
        let y = top + header + gap;
        let place = Rect { x: area.x + 1.0, y: area.y + y, w: area.w - BORDER, h: forecast.min(area.h - 17.0 - y).max(0.0) };
        self.forecast(card, &slots, short, place, actions);
    }

    fn weather_header(&self, canvas: &mut Canvas, card: &Value, entity: &Entity, slots: &[Slot], area: Rect) {
        let store = self.context.store;
        let icon = area.h;
        let middle = area.y + area.h / 2.0;
        let (narrow, tiny) = (area.w + 32.0 < 375.0, area.w + 32.0 < 300.0);
        let (size, unit_size) = match (icon < 64.0, narrow) {
            (true, _) => (24.0, if narrow { 16.0 } else { 24.0 }),
            (false, true) => (20.0, 16.0),
            (false, false) => (28.0, 24.0),
        };
        canvas.picture(&entity.state, area.x + icon / 2.0, middle, icon);
        let left = area.x + icon + 16.0;
        let right = area.x + area.w;
        let palette = self.palette;

        let whole = card["round_temperature"] == true;
        let temperature = entity.attr_f64("temperature");
        let value = temperature.map(|t| format::rounded(t, 0, if whole { 0 } else { 3 }, &store.locale)).unwrap_or_default();
        let unit = entity.attr_str("temperature_unit").unwrap_or(&store.temperature_unit);
        let space = text_width(" ", size, false);
        let temperature_width = text_width(&value, size, false) + space + text_width(unit, unit_size, false);
        let line = size * 1.2;
        let unit_y = |y: f32| y - (size - unit_size) * 0.6 + 1.0;
        let state = format::state(store, entity);
        if tiny {
            // Name and attribute are hidden, and the temperature is below the state.
            canvas.text(&fit(&state, size, false, right - left), left, middle - line / 2.0, size, palette.text, false, Align::Left);
            if temperature.is_some() {
                let start = canvas.mark();
                let used = canvas.text(&value, left, middle + line / 2.0, size, palette.text, false, Align::Left);
                canvas.text(unit, left + used + space, unit_y(middle + line / 2.0), unit_size, palette.text, false, Align::Left);
                canvas.keep(start, Rect { x: left, w: temperature_width, ..area });
            }
            return;
        }
        let attribute = self.weather_attribute(card, entity, slots, whole);
        // An icon makes the second line higher.
        let lift = if attribute.as_ref().is_some_and(|a| a.0.is_some()) { 2.6 } else { 0.0 };
        let first = middle - 8.4 - lift;
        let second = middle + line / 2.0 - lift;
        let attribute_width = attribute.as_ref().map_or(0.0, |(icon, text)| {
            text_width(text, 14.0, false) + if icon.is_some() { 24.0 } else { 0.0 }
        });
        let room = right - left - 12.0 - temperature_width.max(attribute_width);
        canvas.text(&fit(&state, size, false, room), left, first, size, palette.text, false, Align::Left);
        let name = format::name(entity, &card["name"]);
        canvas.text(&fit(&name, 14.0, false, room), left, second, 14.0, palette.secondary, false, Align::Left);
        if temperature.is_some() {
            let start = canvas.mark();
            canvas.text(unit, right, unit_y(first), unit_size, palette.text, false, Align::Right);
            canvas.text(&value, right - temperature_width, first, size, palette.text, false, Align::Left);
            canvas.keep(start, Rect { x: right - temperature_width, w: temperature_width, ..area });
        }
        if let Some((icon, text)) = attribute {
            let start = canvas.mark();
            let used = canvas.text(&text, right, second, 14.0, palette.secondary, false, Align::Right);
            if let Some(icon) = icon {
                canvas.icon(&format::glyph(icon), right - used - 14.0, second + 1.0, 20.0, palette.secondary);
            }
            canvas.keep(start, Rect { x: right - attribute_width, w: attribute_width, ..area });
        }
    }

    /// Second line on the right: configured, or high and low of today.
    fn weather_attribute(&self, card: &Value, entity: &Entity, slots: &[Slot], whole: bool) -> Option<(Option<&'static str>, String)> {
        let store = self.context.store;
        if let Some(key) = card["secondary_info_attribute"].as_str() {
            let text = if key == "wind_speed" { wind(store, entity) } else { format::attribute(store, entity, key)? };
            let icon = attribute_icon(key);
            return Some((icon, if icon.is_some() { text } else { format!("{} {text}", key.replace('_', " ")) }));
        }
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for slot in slots.iter().take_while(|s| s.at.date_naive() == today(self.now)) {
            let Some(temperature) = slot.raw["temperature"].as_f64() else { continue };
            high = high.max(temperature);
            low = low.min(slot.raw["templow"].as_f64().unwrap_or(temperature));
        }
        let show = |v: f64| {
            let unit = entity.attr_str("temperature_unit").unwrap_or(&store.temperature_unit);
            format::with_unit(format::rounded(v, 0, if whole { 0 } else { 3 }, &store.locale), unit, &store.locale)
        };
        if high.is_finite() {
            return Some((None, format!("{} / {}", show(high), show(low))));
        }
        if let Some(amount) = slots.first().and_then(|s| s.raw["precipitation"].as_f64()) {
            let unit = entity.attr_str("precipitation_unit").unwrap_or("mm");
            let text = format::with_unit(format::rounded(amount, 0, 1, &store.locale), unit, &store.locale);
            return Some((attribute_icon("precipitation"), text));
        }
        Some((attribute_icon("humidity"), format::attribute(store, entity, "humidity")?))
    }

    fn forecast(&mut self, card: &Value, slots: &[Slot], short: bool, area: Rect, actions: Actions) {
        let store = self.context.store;
        let palette = self.palette;
        let (hourly, halves) = (kind(card) == "hourly", kind(card) == "twice_daily");
        let digits = if card["round_temperature"] == true { 0 } else { 3 };
        // The compact form has the day as an extra column between the slots.
        let mut columns: Vec<(Option<&Slot>, Option<String>)> = vec![];
        let mut day = today(self.now);
        let mut first = true;
        for slot in slots.iter().filter(|s| !s.raw["temperature"].is_null() || !s.raw["templow"].is_null()) {
            let new_day = slot.at.date_naive() != day;
            day = slot.at.date_naive();
            let name = || format::weekday(store, slot.at.weekday());
            if halves && short && new_day {
                columns.push((None, Some(name())));
            }
            columns.push((Some(slot), (halves && !short && (new_day || first)).then(name)));
            first = false;
        }
        let needed = SLOT * columns.len() as f32;
        let room = area.w - 32.0;
        let scroll = if needed > room { needed + 32.0 } else { 0.0 };
        let step = if needed > room { SLOT } else { room / columns.len().max(1) as f32 };
        let (size, icon_box) = if short { (32.0, 40.0) } else { (40.0, 52.0) };

        let mut canvas = Canvas::default();
        for (index, (slot, heading)) in columns.iter().enumerate() {
            let x = 16.0 + step * (index as f32 + 0.5);
            let mut y = 0.0;
            if halves && !short {
                if let Some(heading) = heading {
                    canvas.text(heading, x, 6.0, 12.0, palette.secondary, true, Align::Center);
                }
                y = 20.0;
            }
            let Some(slot) = slot else {
                canvas.text(heading.as_deref().unwrap_or(""), x, 6.0, 12.0, palette.secondary, true, Align::Center);
                continue;
            };
            let label = match (halves, hourly) {
                (true, _) if slot.raw["is_daytime"] == false => format::text(store, "night").to_string(),
                (true, _) => format::text(store, "day").to_string(),
                (_, true) => format::time(store, &slot.at),
                _ => format::weekday(store, slot.at.weekday()),
            };
            canvas.text(&label, x, y + 6.0, 12.0, palette.secondary, false, Align::Center);
            y += 16.0;
            if let Some(condition) = slot.raw["condition"].as_str() {
                let night = slot.raw["is_daytime"] == false && condition == "partlycloudy";
                let name = if night { "partlycloudy-night" } else { condition };
                canvas.picture(name, x, y + icon_box / 2.0, size);
            }
            y += icon_box + 4.0;
            let degrees = |v: &Value| v.as_f64().map(|v| format!("{}°", format::rounded(v, 0, digits, &store.locale)));
            let high = degrees(&slot.raw["temperature"]).unwrap_or_else(|| "—".into());
            canvas.text(&high, x, y + 8.0, 16.0, palette.text, false, Align::Center);
            let low = degrees(&slot.raw["templow"]).or((!hourly).then(|| "—".into()));
            if let Some(low) = low {
                canvas.text(&low, x, y + 20.0 + 11.2, 14.0, palette.secondary, false, Align::Center);
            }
        }
        let actions = Actions { icon_tap: none(), icon_hold: none(), ..actions };
        self.canvas(area, canvas, false, scroll, actions);
    }
}
