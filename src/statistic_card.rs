//! The statistic card: one long-term statistic of a period as a number.

use crate::canvas::{Align, Canvas, fit, rgb, text_width};
use crate::cards::{Actions, BORDER, Builder, ROW, flag, none};
use crate::color;
use crate::format;
use crate::grid::Rect;
use crate::sparkline::Footer;
use crate::store::{Feed, Store};
use chrono::{DateTime, Days, Local, NaiveTime, TimeZone, Timelike};
use serde_json::{Value, json};

/// The period of a card that follows the date selection of the energy dashboard.
const ENERGY: &str = "energy_date_selection";

/// A statistic as it was loaded.
#[derive(Debug, Default)]
pub struct Figure {
    /// By type: a number, or null if there is none.
    values: Value,
    name: Option<String>,
    unit: Option<String>,
    error: Option<String>,
}

/// Why Home Assistant would not accept a card.
fn problem(card: &Value) -> Option<&'static str> {
    let empty = |value: &Value| value.is_null() || value == "" || value == false;
    if empty(&card["entity"]) {
        Some("Entity must be specified")
    } else if empty(&card["stat_type"]) {
        Some("Statistic type must be specified")
    } else if empty(&card["period"]) {
        Some("Period must be specified")
    } else {
        None
    }
}

/// The feed that a card needs.
pub fn feed(card: &Value) -> Option<Feed> {
    if problem(card).is_some() {
        return None;
    }
    let energy = flag(&card["energy_date_selection"], false) || card["period"] == ENERGY;
    let period = if energy { json!(ENERGY) } else { card["period"].clone() };
    Some(Feed::Statistic { id: card["entity"].as_str()?.to_string(), period: period.to_string() })
}

/// The request for a statistic.
pub fn request(id: &str, period: &str, language: &str, now: DateTime<Local>) -> Value {
    let mut message = json!({"type": "recorder/statistic_during_period", "statistic_id": id});
    let period: Value = serde_json::from_str(period).unwrap_or_default();
    if period == ENERGY {
        // Without a selection that is today, once it has a first full hour.
        let day = now.date_naive() - Days::new(u64::from(now.hour() == 0));
        let midnight = |day: chrono::NaiveDate| {
            Local.from_local_datetime(&day.and_time(NaiveTime::MIN)).earliest().unwrap_or(now).to_rfc3339()
        };
        message["fixed_period"] = json!({"start_time": midnight(day), "end_time": midnight(day + Days::new(1))});
        return message;
    }
    if period["fixed_period"].is_object() {
        let fixed = &period["fixed_period"];
        message["fixed_period"] = json!({"start_time": fixed["start"], "end_time": fixed["end"]});
    }
    if period["calendar"].is_object() {
        message["calendar"] = period["calendar"].clone();
        if period["calendar"]["period"] == "week" && period["calendar"]["first_weekday"].is_null() {
            message["calendar"]["first_weekday"] = if format::sunday_first(language) { "sun" } else { "mon" }.into();
        }
    }
    if period["rolling_window"].is_object() {
        message["rolling_window"] = period["rolling_window"].clone();
    }
    message
}

pub fn parse(event: &Value) -> Figure {
    let info = &event["info"][0];
    let text = |value: &Value| value.as_str().map(str::to_string);
    Figure {
        values: event["statistics"].clone(),
        name: text(&info["name"]).filter(|n| !n.is_empty()),
        unit: text(&info["statistics_unit_of_measurement"]),
        error: text(&event["error"]),
    }
}

fn figure<'a>(store: &'a Store, card: &Value) -> Option<&'a Figure> {
    store.figures.get(&feed(card)?)
}

/// Name, value and unit.
fn texts(store: &Store, card: &Value, figure: &Figure) -> (String, String, String) {
    let id = card["entity"].as_str().unwrap_or("");
    let entity = store.get(id);
    let name = match (entity, card["name"].as_str().filter(|n| !n.is_empty())) {
        (_, Some(name)) => name.to_string(),
        (Some(entity), None) => format::name(entity, &Value::Null),
        (None, None) => figure.name.clone().unwrap_or_else(|| id.to_string()),
    };
    let value = match figure.values.get(card["stat_type"].as_str().unwrap_or("")) {
        None => String::new(),
        Some(value) => value.as_f64().map_or_else(
            || "?".to_string(),
            |value| match store.registry.get(id).and_then(|e| e.precision) {
                Some(digits) => format::rounded(value, digits, digits, &store.language),
                None => format::rounded(value, 0, 2, &store.language),
            },
        ),
    };
    let unit = card["unit"].as_str().filter(|u| !u.is_empty());
    let unit = unit.or_else(|| entity.and_then(|e| e.attr_str("unit_of_measurement"))).or(figure.unit.as_deref());
    (name, value, unit.unwrap_or("").to_string())
}

impl Builder<'_> {
    pub(crate) fn statistic_height(&self, card: &Value, w: f32) -> f32 {
        if problem(card).is_some() {
            return ROW;
        }
        match figure(self.context.store, card).and_then(|f| f.error.as_ref()) {
            Some(error) => {
                let lines = (text_width(error, 14.0, true) * 1.1 / (w - 50.0).max(1.0)).ceil();
                ROW.max(lines * 16.4 + 16.0)
            }
            None => self.entity_height(card, w),
        }
    }

    pub(crate) fn statistic(&mut self, card: &Value, area: Rect) {
        if let Some(problem) = problem(card) {
            return self.notice(area, problem);
        }
        let store = self.context.store;
        let loading = Figure::default();
        let figure = figure(store, card).unwrap_or(&loading);
        if let Some(error) = &figure.error {
            return self.notice(area, error);
        }
        let (name, value, unit) = texts(store, card, figure);
        let entity = self.entity(&card["entity"]);
        let icon = match entity {
            Some(entity) => format::icon(store, entity, &card["icon"]),
            None => card["icon"].as_str().map(format::glyph).unwrap_or_default(),
        };

        let mut canvas = Canvas::default();
        let width = area.w - BORDER - 32.0;
        canvas.text(&fit(&name, 16.0, true, width - if icon.is_empty() { 0.0 } else { 24.0 }), 17.0, 29.0, 16.0, self.palette.secondary, true, Align::Left);
        canvas.icon(&icon, area.w - 29.0, 30.0, 24.0, rgb(color::STATE_ICON));
        let footer = Footer::of(card);
        // Unlike in an entity card, the value is at the bottom of a higher card.
        // Whole pixels, as a browser places text.
        let spare = (area.h - self.entity_height(card, area.w)).max(0.0).floor();
        let y = 61.8 + if footer.is_some() { spare / 2.0 } else { spare };
        let unit_width = if unit.is_empty() { 0.0 } else { text_width(&unit, 16.0, false) + 4.0 };
        let value = fit(&value, 28.0, false, width - unit_width);
        let used = canvas.text(&value, 17.0, y, 28.0, self.palette.text, false, Align::Left);
        canvas.text(&unit, 17.0 + used + 4.0, y + 4.2, 16.0, self.palette.secondary, false, Align::Left);
        if let Some(footer) = &footer {
            self.footer(&mut canvas, footer, area, rgb(0xff9800));
        }
        // It always opens the details, and other actions do not exist.
        let tap = if entity.is_some() { Value::Null } else { none() };
        let actions = Actions { entity: entity.map(|e| e.id.clone()), tap, hold: none(), ..Default::default() };
        self.canvas(area, canvas, true, 0.0, actions);
        if let Some(footer) = footer {
            self.footer_details(footer, area);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use slint::Model;

    fn card(more: Value) -> Value {
        let mut card = json!({"type": "statistic", "entity": "sensor.a", "stat_type": "change", "period": {"calendar": {"period": "month"}}});
        card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        card
    }

    fn view(store: &Store, card: &Value) -> View {
        Builder::new(store, 400.0, true, 0.0).view(&json!({"cards": [card]}))
    }

    fn labels(store: &Store, card: &Value) -> Vec<String> {
        view(store, card).items[0].labels.iter().map(|l| l.text.to_string()).filter(|t| !t.is_empty()).collect()
    }

    fn asked(card: &Value, language: &str, hour: u32) -> Value {
        let Some(Feed::Statistic { id, period }) = feed(card) else { panic!("no feed") };
        let mut message = request(&id, &period, language, Local.with_ymd_and_hms(2026, 12, 23, hour, 30, 0).unwrap());
        assert_eq!(message["type"], "recorder/statistic_during_period");
        assert_eq!(message["statistic_id"], "sensor.a");
        message.as_object_mut().unwrap().retain(|k, _| k != "type" && k != "statistic_id");
        message
    }

    #[test]
    fn asks_for_its_period() {
        assert_eq!(asked(&card(json!({})), "de", 12), json!({"calendar": {"period": "month"}}));
        let week = card(json!({"period": {"calendar": {"period": "week", "offset": -1}}}));
        assert_eq!(asked(&week, "de", 12), json!({"calendar": {"period": "week", "offset": -1, "first_weekday": "mon"}}));
        assert_eq!(asked(&week, "en", 12)["calendar"]["first_weekday"], "sun");
        let fixed = card(json!({"period": {"fixed_period": {"start": "2026-01-01", "end": "2026-02-01"}}}));
        assert_eq!(asked(&fixed, "de", 12), json!({"fixed_period": {"start_time": "2026-01-01", "end_time": "2026-02-01"}}));
        let rolling = json!({"rolling_window": {"duration": {"hours": 24}, "offset": {"hours": -1}}});
        assert_eq!(asked(&card(json!({"period": rolling})), "de", 12), rolling);
        // No limits: all that there is.
        assert_eq!(asked(&card(json!({"period": {}})), "de", 12), json!({}));
        for energy in [card(json!({"period": ENERGY})), card(json!({"energy_date_selection": true}))] {
            let day = |hour| asked(&energy, "de", hour)["fixed_period"]["start_time"].as_str().unwrap()[..19].to_string();
            assert_eq!((day(12), day(0)), ("2026-12-23T00:00:00".into(), "2026-12-22T00:00:00".into()));
        }
    }

    #[test]
    fn shows_the_value_or_why_not() {
        let mut store = Store::new("de");
        store.apply_states(&json!({"a": {"sensor.a": {"s": "5", "a": {"friendly_name": "Zähler", "unit_of_measurement": "kWh"}}}}));
        let plain = card(json!({}));
        assert_eq!(labels(&store, &plain)[0], "Zähler");
        assert!(!labels(&store, &plain).contains(&"?".to_string()), "nothing is known yet");
        let mut answer = |card: &Value, event: Value| store.apply_feed(feed(card).unwrap(), &event, 0.0);
        answer(&plain, json!({"statistics": {"change": 1234.5678, "mean": null}}));
        let external = card(json!({"entity": "x:gas"}));
        answer(&external, json!({"statistics": {"change": 2}, "info": [{"name": "Gas", "statistics_unit_of_measurement": "m³"}]}));
        let broken = card(json!({"entity": "x:broken"}));
        answer(&broken, json!({"error": "No recorder"}));

        assert!(labels(&store, &plain).ends_with(&["1.234,57".into(), "kWh".into()]));
        assert!(labels(&store, &card(json!({"stat_type": "mean", "unit": "W"}))).ends_with(&["?".into(), "W".into()]));
        assert_eq!(labels(&store, &external), ["Gas", "2", "m³"]);
        // Only an entity has details.
        assert!(view(&store, &plain).items[0].tappable && !view(&store, &external).items[0].tappable);
        let notice = |card: &Value| view(&store, card).items[0].primary.to_string();
        assert_eq!(notice(&broken), "No recorder");
        assert_eq!(notice(&card(json!({"stat_type": null}))), "Statistic type must be specified");
        assert_eq!(notice(&card(json!({"period": null}))), "Period must be specified");
    }
}
