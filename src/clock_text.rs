//! Time zones, times and dates of the clock and date cards.

use crate::format;
use crate::store::Store;
use chrono::{DateTime, Datelike, Local, NaiveDateTime, Timelike};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use tz::TimeZone;

/// The time that a clock shows.
pub enum Moment {
    At(NaiveDateTime),
    UnknownZone(String),
}

/// Time in the zone of a card, or else in that of this computer.
pub fn moment(card: &Value, now: f64) -> Moment {
    let utc = DateTime::from_timestamp_millis((now * 1000.0) as i64).unwrap_or_default();
    let Some(name) = card["time_zone"].as_str().filter(|z| !z.is_empty()) else {
        return Moment::At(utc.with_timezone(&Local).naive_local());
    };
    match offset(name, utc.timestamp()) {
        Some(seconds) => Moment::At(utc.naive_utc() + chrono::Duration::seconds(seconds.into())),
        None => Moment::UnknownZone(format!("Invalid time zone: {name}")),
    }
}

/// Seconds to add to UTC, from the time zones of the system.
fn offset(name: &str, at: i64) -> Option<i32> {
    thread_local! {
        static ZONES: RefCell<HashMap<String, Option<TimeZone>>> = RefCell::default();
    }
    if name == "UTC" {
        return Some(0);
    }
    ZONES.with_borrow_mut(|zones| {
        let zone = zones.entry(name.to_string()).or_insert_with(|| {
            // Only names, because this would also accept rules and any file.
            let valid = name.starts_with(|c: char| c.is_ascii_uppercase())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c));
            let known = valid && std::path::Path::new("/usr/share/zoneinfo").join(name).is_file();
            TimeZone::from_posix_tz(name).ok().filter(|_| known)
        });
        zone.as_ref()?.find_local_time_type(at).ok().map(|kind| kind.ut_offset())
    })
}

/// Hour, minute, second, and AM or PM in a clock with 12 hours.
pub fn time(store: &Store, card: &Value, at: NaiveDateTime) -> (String, String, String, Option<&'static str>) {
    let short = match card["time_format"].as_str() {
        Some("12") => true,
        Some("24") => false,
        _ => !format::is_german(store) && store.language != "en-GB",
    };
    let (afternoon, hour) = at.hour12();
    let two = |n: u32| format!("{n:02}");
    if short {
        (hour.to_string(), two(at.minute()), two(at.second()), Some(if afternoon { "PM" } else { "AM" }))
    } else {
        (two(at.hour()), two(at.minute()), two(at.second()), None)
    }
}

const PARTS: [&str; 15] = [
    "weekday-short", "weekday-long", "day-numeric", "day-2-digit", "month-short", "month-long", "month-numeric",
    "month-2-digit", "year-2-digit", "year-numeric", "separator-dash", "separator-slash", "separator-dot",
    "separator-comma", "separator-new-line",
];

fn preset(card: &Value) -> Option<&str> {
    card["date_format"].as_str().filter(|p| matches!(*p, "short" | "medium" | "long" | "full" | "iso"))
}

fn parts(card: &Value) -> impl Iterator<Item = &str> {
    card["date_format"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|p| PARTS.contains(p))
}

pub fn has_date(card: &Value) -> bool {
    preset(card).is_some() || parts(card).next().is_some()
}

/// Whether a small round clock writes its date smaller.
pub fn is_long(card: &Value) -> bool {
    matches!(preset(card), Some("long" | "full")) || parts(card).any(|p| matches!(p, "month-long" | "weekday-long"))
}

/// The date in the format of a card, where `\n` starts a new line.
pub fn date(store: &Store, card: &Value, at: NaiveDateTime) -> String {
    if let Some(preset) = preset(card) {
        return styled(store, preset, at);
    }
    let day = at.date();
    let mut out = String::new();
    let mut after_value = false;
    for part in parts(card) {
        let separator = match part {
            "separator-dash" => "-",
            "separator-slash" => "/",
            "separator-dot" => ".",
            "separator-comma" => ", ",
            "separator-new-line" => "\n",
            _ => "",
        };
        if !separator.is_empty() {
            out.push_str(separator);
            after_value = false;
            continue;
        }
        if after_value {
            out.push(' ');
        }
        out += &match part {
            "weekday-short" => format::weekday(store, day.weekday()),
            "weekday-long" => format::long_weekday(store, day),
            "day-numeric" => day.day().to_string(),
            "day-2-digit" => format!("{:02}", day.day()),
            "month-short" => short_month(store, at, true),
            "month-long" => format::month_name(store, day),
            "month-numeric" => day.month().to_string(),
            "month-2-digit" => format!("{:02}", day.month()),
            "year-2-digit" => format!("{:02}", day.year() % 100),
            _ => day.year().to_string(),
        };
        after_value = true;
    }
    out
}

/// The name of a month alone has three letters in German.
fn short_month(store: &Store, at: NaiveDateTime, alone: bool) -> String {
    match format::is_german(store) {
        true => format::month_name(store, at.date()).chars().take(3).collect(),
        false if store.language == "en-GB" && at.month() == 9 => "Sept".into(),
        false => at.format(if alone { "%b" } else { "%h" }).to_string(),
    }
}

fn styled(store: &Store, preset: &str, at: NaiveDateTime) -> String {
    let day = at.date();
    let british = store.language == "en-GB";
    let long = match format::is_german(store) {
        false if british => format!("{} {} {}", day.day(), format::month_name(store, day), day.year()),
        _ => format::long_date(store, day),
    };
    match preset {
        "iso" => day.format("%Y-%m-%d").to_string(),
        "long" => long,
        "full" => format!("{}, {long}", format::long_weekday(store, day)),
        "medium" if format::is_german(store) => day.format("%d.%m.%Y").to_string(),
        "medium" if british => format!("{} {} {}", day.day(), short_month(store, at, false), day.year()),
        "medium" => day.format("%b %-d, %Y").to_string(),
        _ if format::is_german(store) => day.format("%d.%m.%y").to_string(),
        _ if british => day.format("%d/%m/%Y").to_string(),
        _ => day.format("%-m/%-d/%y").to_string(),
    }
}

/// What the date card shows without a format.
pub fn default_date(store: &Store, at: NaiveDateTime) -> String {
    let (day, month) = (at.day(), format::month_name(store, at.date()));
    let weekday = format::long_weekday(store, at.date());
    match format::is_german(store) {
        true => format!("{weekday}, {day}. {month}"),
        false if store.language == "en-GB" => format!("{weekday} {day} {month}"),
        false => format!("{weekday}, {month} {day}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use serde_json::json;

    fn at(hour: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 1, 5).unwrap().and_hms_opt(hour, 4, 9).unwrap()
    }

    /// Texts of `Intl.DateTimeFormat` in Chrome's engine.
    #[test]
    fn writes_dates_like_a_browser() {
        let cases = [
            ("short", "05.01.26", "1/5/26", "05/01/2026"),
            ("medium", "05.01.2026", "Jan 5, 2026", "5 Jan 2026"),
            ("long", "5. Januar 2026", "January 5, 2026", "5 January 2026"),
            ("full", "Montag, 5. Januar 2026", "Monday, January 5, 2026", "Monday, 5 January 2026"),
            ("iso", "2026-01-05", "2026-01-05", "2026-01-05"),
        ];
        for (preset, german, english, british) in cases {
            for (language, text) in [("de", german), ("en", english), ("en-GB", british)] {
                assert_eq!(date(&Store::new(language), &json!({"date_format": preset}), at(9)), text);
            }
        }
        let parts = json!({"date_format": ["weekday-short", "separator-comma", "day-2-digit", "month-short", "nonsense",
            "separator-new-line", "month-numeric", "separator-slash", "year-2-digit"]});
        assert_eq!(date(&Store::new("de"), &parts, at(9)), "Mo, 05 Jan\n1/26");
        assert_eq!(date(&Store::new("en"), &parts, at(9)), "Mon, 05 Jan\n1/26");
        assert_eq!(default_date(&Store::new("de"), at(9)), "Montag, 5. Januar");
        assert_eq!(default_date(&Store::new("en"), at(9)), "Monday, January 5");
        assert!(!has_date(&json!({"date_format": "nonsense"})) && !has_date(&json!({"date_format": []})));
    }

    #[test]
    fn writes_times_with_12_or_24_hours() {
        let (german, english) = (Store::new("de"), Store::new("en"));
        let text = |store, card: Value, hour| {
            let (h, m, s, half) = time(store, &card, at(hour));
            format!("{h}:{m}:{s} {}", half.unwrap_or("-"))
        };
        assert_eq!(text(&german, json!({}), 9), "09:04:09 -");
        assert_eq!(text(&english, json!({}), 0), "12:04:09 AM");
        assert_eq!(text(&english, json!({"time_format": "24"}), 0), "00:04:09 -");
        assert_eq!(text(&german, json!({"time_format": "12"}), 13), "1:04:09 PM");
    }

    #[test]
    fn knows_time_zones() {
        // Noon in UTC, in winter and in summer.
        let hour = |zone: &str, now: f64| match moment(&json!({"time_zone": zone}), now) {
            Moment::At(at) => Ok(at.hour()),
            Moment::UnknownZone(text) => Err(text),
        };
        let (winter, summer) = (1_767_614_400.0, 1_783_252_800.0);
        assert_eq!((hour("UTC", winter), hour("UTC", summer)), (Ok(12), Ok(12)));
        assert_eq!((hour("Europe/Berlin", winter), hour("Europe/Berlin", summer)), (Ok(13), Ok(14)));
        assert_eq!((hour("America/New_York", winter), hour("Asia/Tokyo", winter)), (Ok(7), Ok(21)));
        for bad in ["Mars/Base", "../../etc/passwd", "CET-1CEST", ":/etc/localtime"] {
            assert_eq!(hour(bad, winter), Err(format!("Invalid time zone: {bad}")));
        }
    }
}
