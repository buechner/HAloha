//! Dates and times in the entities card, with fields to change them.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md. There, the time beside a
//! date reaches over the edge of the card. Here, the date gives way.

use crate::Kind;
use crate::calendar;
use crate::cards::{Actions, Builder};
use crate::client::Command;
use crate::day_picker::{TypedTime, number};
use crate::features::{Press, day_of, set_moment};
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::store::{Entity, Store};
use chrono::{DateTime, NaiveTime, Timelike};
use crate::zones::Local;
use serde_json::{Value, json};

const FIELD: f32 = 56.0;
const ICON: f32 = 40.0;
const GAP: f32 = 4.0;
/// A date alone, and the least width beside a time.
const DATE: f32 = 202.0;
const LEAST: f32 = 44.0;
/// With less than this, a date and a time are below each other in the window with the details.
const NARROW: f32 = 160.0;
/// From the row to the edge of the card.
const EDGE: f32 = 15.0;

/// Attribute of the fields of scripts whose time has seconds.
pub(crate) const PRECISE: &str = "with_seconds";

/// Where the fields of a row are: from the left, and how wide.
#[derive(Debug, PartialEq)]
pub(crate) struct DateRow {
    date: Option<(f32, f32)>,
    time: Option<(f32, f32)>,
    /// How much lower the time is.
    drop: f32,
}

impl DateRow {
    /// The fields in the window with the details, below the state.
    pub fn in_window(store: &Store, entity: &Entity, w: f32) -> Option<Self> {
        let row = Self::new(store, entity, w)?;
        let half_days = store.locale.half_days;
        let clock = if half_days { 204.0 } else { 124.0 };
        // A time with 24 hours has a small space beside it.
        let time = Some((w - clock - if half_days { 0.0 } else { 3.0 }, clock));
        let helper = entity.domain() == "input_datetime";
        Some(match (row.date.is_some(), row.time.is_some()) {
            (true, true) => {
                let room = time.map_or(0.0, |(x, _)| x) - GAP;
                let wide = if helper { room } else { room.min(DATE) };
                if room >= NARROW {
                    Self { date: Some((room - wide, wide)), time, drop: if helper { 0.0 } else { 4.0 } }
                } else {
                    // The time gets its own line.
                    Self { date: Some((0.0, w)), time, drop: FIELD }
                }
            }
            (true, false) => {
                let wide = if helper { w } else { DATE.min(w) };
                Self { date: Some((w - wide, wide)), time: None, drop: 0.0 }
            }
            _ => Self { date: None, time, drop: 0.0 },
        })
    }

    /// The height of the fields in that window.
    pub fn window_height(&self, entity: &Entity) -> f32 {
        let below = if self.date.is_some() && entity.domain() != "input_datetime" { 8.0 } else { 0.0 };
        (FIELD + self.drop).max(FIELD + below)
    }

    /// `None` if the entity is neither a date nor a time.
    pub fn new(store: &Store, entity: &Entity, w: f32) -> Option<Self> {
        let has = |key: &str| entity.attr(key) == Some(&Value::Bool(true));
        let (date, time) = match entity.domain() {
            "date" => (true, false),
            "time" => (false, true),
            "datetime" => (true, true),
            "input_datetime" => (has("has_date"), has("has_time")),
            _ => return None,
        };
        let half_days = store.locale.half_days;
        let clock = if half_days { 204.0 } else { 124.0 };
        Some(match (date, time) {
            (true, true) => {
                let date = (w - ICON - GAP - clock).max(LEAST);
                let x = ICON + date + GAP;
                Self { date: Some((ICON, date)), time: Some((x, clock.min(w + EDGE - x))), drop: 0.0 }
            }
            (true, false) => {
                let wide = if entity.domain() == "date" { w / 2.0 } else { DATE.min(w * 0.6) };
                Self { date: Some((w - wide, wide)), time: None, drop: 0.0 }
            }
            // A time with 24 hours has a small space beside it.
            (false, true) => Self { date: None, time: Some((w - clock - if half_days { 0.0 } else { 3.0 }, clock)), drop: 0.0 },
            (false, false) => return None,
        })
    }

    pub fn height(&self) -> f32 {
        if self.date.is_some() { FIELD + 8.0 } else { FIELD }
    }

    /// Whether the name is inside of the date.
    pub fn both(&self) -> bool {
        self.date.is_some() && self.time.is_some()
    }

    /// How much of the row the fields take.
    pub fn tail(&self, w: f32) -> f32 {
        w - self.date.or(self.time).map_or(w, |(x, _)| x)
    }
}

/// The time of day that an entity stands for.
fn time_of(entity: &Entity) -> Option<NaiveTime> {
    match DateTime::parse_from_rfc3339(&entity.state) {
        Ok(at) => Some(at.with_timezone(&Local).time()),
        Err(_) => {
            let time = entity.state.rsplit(' ').next()?;
            // The fields of scripts may have no seconds.
            NaiveTime::parse_from_str(time, "%H:%M:%S%.f").or_else(|_| NaiveTime::parse_from_str(time, "%H:%M")).ok()
        }
    }
}

/// What has been changed of a time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Part<'t> {
    Hour(&'t str),
    Minute(&'t str),
    Second(&'t str),
    Half,
}

impl<'t> Part<'t> {
    /// Of the text that the fields send.
    pub fn read(text: &'t str) -> Option<Self> {
        let part = |letter: char, part: fn(&'t str) -> Self| text.strip_prefix(letter).map(part);
        part('h', Self::Hour).or_else(|| part('m', Self::Minute)).or_else(|| part('s', Self::Second))
    }
}

/// Changes a part of the time of an entity, but not its day. `None` if it stays the same.
pub(crate) fn set_part(store: &Store, entity: &Entity, part: Part, now: f64) -> Option<Command> {
    let known = time_of(entity);
    let mut typed = known.map(|time| TypedTime::new(store, time)).unwrap_or_default();
    let mut second = known.map_or(0, |t| t.second());
    match part {
        Part::Hour(text) => typed.hour = text.into(),
        Part::Minute(text) => typed.minute = text.into(),
        Part::Second(text) => second = number(text).min(59),
        Part::Half if known.is_none() => return None,
        Part::Half => typed.afternoon = !typed.afternoon,
    }
    let time = typed.time(store).with_second(second)?;
    if known.and_then(|known| known.with_nanosecond(0)) == Some(time) {
        return None;
    }
    let data = json!({"time": time.format("%H:%M:%S").to_string()});
    let service = |domain: &str, service: &str| {
        let mut data = data.clone();
        data["entity_id"] = entity.id.as_str().into();
        Command::CallService { domain: domain.into(), service: service.into(), data, target: None }
    };
    Some(match entity.domain() {
        "datetime" => set_moment(entity, day_of(entity).unwrap_or_else(|| calendar::today(now)), time),
        "input_datetime" => service("input_datetime", "set_datetime"),
        _ => service("time", "set_value"),
    })
}

impl Builder<'_> {
    pub(crate) fn date_fields(&mut self, entity: &Entity, name: &str, row: &DateRow, area: Rect) {
        let store = self.context.store;
        let gone = entity.state == "unavailable";
        let place = |(x, w): (f32, f32)| Rect { x: area.x + x, y: area.y, w, h: FIELD };
        if let Some(at) = row.date {
            let press = if gone { Press::Nothing } else { Press::Date(entity.id.clone()) };
            self.push(Kind::Day, place(at), |item| {
                item.primary = if row.both() { name } else { "" }.into();
                item.value = day_of(entity).map(|day| format::numeric_date(store, day)).unwrap_or_default().into();
                item.disabled = gone;
            }, Actions { press: Some(press), ..silent() });
        }
        if let Some(at) = row.time {
            let place = place(at);
            self.time_field(entity, gone, Rect { y: place.y + row.drop, ..place });
        }
    }

    pub(crate) fn time_field(&mut self, entity: &Entity, gone: bool, place: Rect) {
        let store = self.context.store;
        let time = time_of(entity);
        let typed = time.map(|time| TypedTime::new(store, time)).unwrap_or_default();
        let precise = entity.attr(PRECISE) == Some(&Value::Bool(true));
        self.push(Kind::Time, place, |item| {
            item.key = entity.id.as_str().into();
            item.value = typed.hour.as_str().into();
            item.secondary = typed.minute.as_str().into();
            item.button = typed.half(store).into();
            if precise {
                item.toggle = 1;
                item.primary = time.map(|t| format!("{:02}", t.second())).unwrap_or_default().into();
            }
            item.disabled = gone;
        }, Actions { press: Some(Press::Time(entity.id.clone())), ..silent() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;

    fn store(id: &str, state: &str, half_days: bool) -> Store {
        let mut store = Store::new("en");
        store.locale.half_days = half_days;
        let domain = id.split('.').next().unwrap();
        let attributes = if domain == "input_datetime" { json!({"has_date": state.contains('-'), "has_time": state.contains(':')}) } else { json!({}) };
        store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
        store
    }

    fn sent(id: &str, state: &str, half_days: bool, part: Part) -> Option<(String, Value)> {
        let store = store(id, state, half_days);
        set_part(&store, store.get(id).unwrap(), part, 0.0).map(|command| match command {
            Command::CallService { domain, service, mut data, .. } => {
                assert!(data["entity_id"] == id, "{data}");
                let key = if data["datetime"].is_string() { "datetime" } else { "time" };
                (format!("{domain}.{service}"), data[key].take())
            }
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn a_part_of_a_time_can_be_changed() {
        let time = |state: &str, half_days: bool, part: Part| {
            sent("time.a", state, half_days, part).map(|(service, time)| {
                assert_eq!(service, "time.set_value");
                time.as_str().unwrap().to_string()
            })
        };
        assert_eq!(time("12:30:15", false, Part::Hour("7")).as_deref(), Some("07:30:15"));
        assert_eq!(time("12:30:15", false, Part::Minute("5")).as_deref(), Some("12:05:15"));
        assert_eq!(time("12:30:15", false, Part::Minute("")).as_deref(), Some("12:00:15"));
        assert_eq!(time("12:30:15", false, Part::Minute("30")), None, "nothing has changed");
        // With 12 hours.
        assert_eq!(time("13:30:00", true, Part::Hour("2")).as_deref(), Some("14:30:00"));
        assert_eq!(time("09:30:00", true, Part::Hour("12")).as_deref(), Some("00:30:00"));
        assert_eq!(time("09:30:00", true, Part::Half).as_deref(), Some("21:30:00"));
        assert_eq!(time("12:30:00", true, Part::Half).as_deref(), Some("00:30:00"));
        assert_eq!(time("12:30:15", false, Part::Second("7")).as_deref(), Some("12:30:07"));
        assert_eq!(time("09:30:15", true, Part::Second("")).as_deref(), Some("09:30:00"));
        // Without a time yet.
        assert_eq!(time("unknown", false, Part::Hour("8")).as_deref(), Some("08:00:00"));
        assert_eq!(time("unknown", true, Part::Half), None);
    }

    #[test]
    fn the_day_stays() {
        let (service, time) = sent("input_datetime.a", "2026-07-01 08:00:00", false, Part::Hour("9")).unwrap();
        assert_eq!((service.as_str(), time), ("input_datetime.set_datetime", json!("09:00:00")));
        let (service, at) = sent("datetime.a", "2026-07-01T12:00:00+00:00", false, Part::Minute("45")).unwrap();
        assert_eq!((service.as_str(), at), ("datetime.set_value", json!("2026-07-01T12:45:00.000Z")));
        // Without a day, it is today.
        assert!(sent("datetime.a", "unknown", false, Part::Hour("9")).unwrap().1.as_str().unwrap().starts_with("19"));
    }

    #[test]
    fn reads_what_the_fields_send() {
        assert_eq!((Part::read("h12"), Part::read("m"), Part::read("s7"), Part::read("x")), (Some(Part::Hour("12")), Some(Part::Minute("")), Some(Part::Second("7")), None));
    }

    fn view(id: &str, state: &str, half_days: bool, w: f32) -> View {
        let store = store(id, state, half_days);
        let config = json!({"cards": [{"type": "entities", "entities": [{"entity": id, "name": "Alarm"}]}]});
        Builder::new(&store, w, true, 0.0).view(&config)
    }

    #[test]
    fn fields_stay_in_the_card() {
        for (id, state, kinds, height) in [
            ("date.a", "2026-07-01", vec![Kind::Day], 64.0),
            ("time.a", "08:00:00", vec![Kind::Time], 56.0),
            ("datetime.a", "2026-07-01T12:00:00+00:00", vec![Kind::Day, Kind::Time], 64.0),
            ("input_datetime.a", "2026-07-01 08:00:00", vec![Kind::Day, Kind::Time], 64.0),
            ("input_datetime.a", "2026-07-01", vec![Kind::Day], 64.0),
            ("input_datetime.a", "08:00:00", vec![Kind::Time], 56.0),
        ] {
            for (half_days, w) in [(false, 400.0), (true, 400.0), (true, 250.0)] {
                let view = view(id, state, half_days, w);
                let card = view.items.iter().find(|i| i.kind == Kind::Surface).unwrap();
                let row = view.items.iter().find(|i| i.kind == Kind::Row).unwrap();
                let fields: Vec<_> = view.items.iter().filter(|i| matches!(i.kind, Kind::Day | Kind::Time)).collect();
                assert_eq!(fields.iter().map(|i| i.kind).collect::<Vec<_>>(), kinds);
                assert_eq!(row.h, height);
                assert!(fields.iter().all(|f| f.x + f.w <= card.x + card.w), "{id} {w}");
                // The name is in the row or in the date.
                let both = kinds.len() == 2;
                assert_eq!((row.primary.as_str(), fields[0].primary.as_str()), if both { ("", "Alarm") } else { ("Alarm", "") });
            }
        }
    }

    #[test]
    fn shows_nothing_for_an_unknown_time() {
        let view = view("datetime.a", "unknown", true, 400.0);
        let find = |kind: Kind| view.items.iter().find(|i| i.kind == kind).unwrap();
        assert_eq!((find(Kind::Day).value.as_str(), find(Kind::Time).value.as_str(), find(Kind::Time).button.as_str()), ("", "", "AM"));
    }
}
