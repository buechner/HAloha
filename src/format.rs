//! Names, states and icons as Home Assistant shows them.

use crate::color::is_timestamp_domain;
use crate::locale::{Locale, Order, with_digits};
use crate::store::{Entity, Store};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use crate::zones::Local;
use serde_json::Value;

/// Lines of a name and a code point, sorted by name.
static GLYPHS: &str = include_str!("../assets/mdi-codepoints.txt");

/// Searches the list where it is, so that no table takes memory.
fn code_point(name: &str) -> Option<char> {
    let (mut low, mut high) = (0, GLYPHS.len());
    while low < high {
        let middle = (low + high) / 2;
        let start = GLYPHS[..middle].rfind('\n').map_or(0, |i| i + 1);
        let end = GLYPHS[middle..].find('\n').map_or(GLYPHS.len(), |i| middle + i);
        let (found, code) = GLYPHS[start..end].split_once(' ')?;
        match name.cmp(found) {
            std::cmp::Ordering::Equal => return char::from_u32(u32::from_str_radix(code, 16).ok()?),
            std::cmp::Ordering::Less => high = start,
            std::cmp::Ordering::Greater => low = end + 1,
        }
    }
    None
}

/// The names of all icons, without `mdi:`.
pub(crate) fn icons() -> impl Iterator<Item = &'static str> {
    GLYPHS.lines().filter_map(|line| Some(line.split_once(' ')?.0))
}

/// The character of an `mdi:` icon in the bundled icon font.
pub fn glyph(icon: &str) -> String {
    icon.strip_prefix("mdi:")
        .and_then(code_point)
        .or_else(|| code_point("bookmark"))
        .map(String::from)
        .unwrap_or_default()
}

/// A text of this program or of the frontend of Home Assistant, which does not send its own.
pub fn text(store: &Store, key: &'static str) -> &'static str {
    let text = store.locale.text(key);
    debug_assert!(text.is_some(), "no text for {key}");
    text.unwrap_or(key)
}

/// The text for a number of things, which is at `{count}`.
pub fn counted(store: &Store, key: &str, count: usize) -> String {
    store.locale.counted(key, count as u64).unwrap_or_default().replace("{count}", &with_digits(count.to_string(), store.locale.digits))
}

/// A number with its unit, such as "5 seconds".
pub fn numbered(store: &Store, key: &str, count: i64) -> String {
    store.locale.counted(key, count.unsigned_abs()).unwrap_or_default().replace("{n}", &with_digits(count.to_string(), store.locale.digits))
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

pub fn name(entity: &Entity, configured: &Value) -> String {
    if let Some(name) = configured.as_str() {
        return name.to_string();
    }
    entity
        .attr_str("friendly_name")
        .map(str::to_string)
        .unwrap_or_else(|| {
            entity.id.split_once('.').map_or("", |(_, object)| object).replace('_', " ")
        })
}

pub fn number(value: &str, precision: Option<usize>, locale: &Locale) -> String {
    let Ok(parsed) = value.trim().parse::<f64>() else {
        return value.to_string();
    };
    if !parsed.is_finite() {
        return value.to_string();
    }
    let own = value.trim().split_once('.').map_or(0, |(_, d)| d.len()).min(20);
    let digits = precision.unwrap_or(own);
    // Halves are rounded away from zero, as in a browser.
    let size = if digits < own { parsed.abs().next_up() } else { parsed.abs() };
    let plain = format!("{size:.digits$}");
    let (whole, fraction) = plain.split_once('.').unwrap_or((&plain, ""));
    let (group, decimal) = (locale.group, locale.decimal);
    let mut out = String::new();
    if parsed < 0.0 && plain.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push_str(locale.minus);
    }
    for (index, digit) in whole.chars().enumerate() {
        let left = whole.len() - index;
        let new = if locale.pairs { left == 3 || left > 3 && left % 2 == 1 } else { left.is_multiple_of(3) };
        if index > 0 && whole.len() >= locale.group_from && new {
            out.push_str(group);
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push_str(decimal);
        out.push_str(fraction);
    }
    with_digits(out, locale.digits)
}

/// A number with at least `min` and at most `max` decimals.
pub fn rounded(value: f64, min: usize, max: usize, locale: &Locale) -> String {
    // Halves are rounded away from zero, as in a browser.
    let value = if value > 0.0 { value.next_up() } else if value < 0.0 { value.next_down() } else { value };
    let mut text = format!("{value:.max$}");
    if let Some((_, decimals)) = text.split_once('.') {
        let spare = decimals.len() - min.min(decimals.len());
        let zeros = decimals.bytes().rev().take_while(|b| *b == b'0').count().min(spare);
        text.truncate(text.len() - zeros);
    }
    number(text.trim_end_matches('.'), None, locale)
}

/// One of the names in a list such as "Mon|Tue|Wed".
fn listed(store: &Store, list: &str, index: u32) -> &'static str {
    let names = store.locale.text(&format!("names.{list}")).unwrap_or_default();
    names.split('|').nth(index as usize).unwrap_or_default()
}

/// Fills a pattern such as `{d}. {M} {y}`. After a colon it says which of the two times it means.
fn fill(store: &Store, pattern: &str, first: NaiveDateTime, second: NaiveDateTime) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((token, after)) = after.split_once('}') else { break };
        out.push_str(before);
        rest = after;
        let (token, at) = token.split_once(':').map_or((token, first), |(t, n)| (t, if n == "2" { second } else { first }));
        let (year, month, day) = store.locale.date(at.date());
        let _ = match token {
            "d" => write!(out, "{day}"),
            "dd" => write!(out, "{day:02}"),
            "m" => write!(out, "{month}"),
            "mm" => write!(out, "{month:02}"),
            "y" => write!(out, "{year}"),
            "yy" => write!(out, "{:02}", year % 100),
            "h" => write!(out, "{}", at.hour()),
            "hh" => write!(out, "{:02}", at.hour()),
            "i" => write!(out, "{}", at.hour12().1),
            "ii" => write!(out, "{:02}", at.hour12().1),
            "min" => write!(out, "{:02}", at.minute()),
            "sec" => write!(out, "{:02}", at.second()),
            "ms" => write!(out, "{:03}", at.and_utc().timestamp_subsec_millis()),
            "a" => out.write_str(half_of_day(store, at.time())),
            name if name.starts_with(['W', 'E']) => out.write_str(listed(store, name, at.weekday().num_days_from_monday())),
            name => out.write_str(listed(store, name, month - 1)),
        };
    }
    store.locale.in_digits(out + rest)
}

/// A date or time in one of the formats of the language.
pub fn formatted(store: &Store, key: &str, at: NaiveDateTime) -> String {
    fill(store, store.locale.text(key).unwrap_or_default(), at, at)
}

fn date(store: &Store, key: &str, day: NaiveDate) -> String {
    formatted(store, key, day.and_time(NaiveTime::MIN))
}

fn clock_format(store: &Store, half: &str, full: &str, time: NaiveTime) -> String {
    formatted(store, if store.locale.half_days { half } else { full }, NaiveDate::default().and_time(time))
}

/// A date and a time in one text.
pub fn date_and_time(store: &Store, date: &str, time: &str) -> String {
    text(store, "both.long").replace("{date}", date).replace("{time}", time)
}

/// "AM" or "PM", as the language calls it.
pub fn half_of_day(store: &Store, time: NaiveTime) -> &'static str {
    text(store, if time.hour() < 12 { "am" } else { "pm" })
}

pub fn weekday(store: &Store, day: chrono::Weekday) -> String {
    listed(store, "E", day.num_days_from_monday()).into()
}

/// The letter of a weekday in a narrow column.
pub fn weekday_letter(store: &Store, day: NaiveDate) -> String {
    let index = day.weekday().num_days_from_monday();
    match store.locale.own("names.N") {
        Some(_) => listed(store, "N", index).into(),
        None => listed(store, "W", index).chars().take(1).collect(),
    }
}

/// The number of a day in its month.
pub fn day_number(store: &Store, day: NaiveDate) -> String {
    part_of_date(store, store.locale.date(day).2)
}

/// A number within a date or time.
pub fn part_of_date(store: &Store, number: impl ToString) -> String {
    store.locale.in_digits(number.to_string())
}

/// Only the year, which some languages write with a word.
pub fn year(store: &Store, day: NaiveDate) -> String {
    date(store, "date.year", day)
}

/// Time of day, with 12 or 24 hours. Only some languages leave out the zero in "08:05".
pub fn time(store: &Store, at: &DateTime<Local>) -> String {
    time_of_day(store, at.time())
}

pub fn time_with_seconds(store: &Store, at: &DateTime<Local>) -> String {
    clock_format(store, "exact.12", "seconds.24", at.time())
}

fn time_of_day(store: &Store, time: NaiveTime) -> String {
    clock_format(store, "clock.12", "time.24", time)
}

/// Time of day with hours of the same width, unless there are 12 of them.
pub fn clock_time(store: &Store, time: NaiveTime) -> String {
    clock_format(store, "clock.12", "clock.24", time)
}

/// Only the hour, such as "8 AM".
pub fn hour(store: &Store, time: NaiveTime) -> String {
    clock_format(store, "hour.12", "hour.24", time)
}

/// The same with seconds.
pub fn exact_time(store: &Store, at: &DateTime<Local>) -> String {
    clock_format(store, "exact.12", "exact.24", at.time())
}

/// The same with thousandths, which are written the way of the language.
pub fn precise_time(store: &Store, at: &DateTime<Local>) -> String {
    let usual = text(store, if store.locale.half_days { "exact.12" } else { "exact.24" });
    let point = Locale::new(&store.locale.language).decimal;
    let time = NaiveDate::default().and_time(at.time());
    fill(store, &usual.replace("{sec}", &format!("{{sec}}{point}{{ms}}")), time, time)
}

pub fn exact_date_time(store: &Store, at: &DateTime<Local>) -> String {
    date_and_time(store, &long_date(store, at.date_naive()), &exact_time(store, at))
}

pub fn short_date(store: &Store, at: &DateTime<Local>) -> String {
    date(store, "date.short", at.date_naive())
}

/// Only of digits.
pub fn numeric_date(store: &Store, day: NaiveDate) -> String {
    let locale = &store.locale;
    let usual = text(store, "date.numeric");
    let Some(order) = locale.order else { return date(store, "date.numeric", day) };
    // The profile only changes the order. How it is written stays that of the language.
    let mut parts = [""; 3];
    let mut literals = vec![];
    let mut rest = usual;
    while let Some((before, (token, after))) = rest.split_once('{').and_then(|(b, a)| Some((b, a.split_once('}')?))) {
        literals.push(before);
        parts["dmy".find(&token[..1]).unwrap_or(0)] = token;
        rest = after;
    }
    let [d, m, y] = parts;
    let mark = literals.into_iter().find(|l| !l.is_empty()).unwrap_or_default();
    let tokens = match order {
        Order::Dmy => [d, m, y],
        Order::Mdy => [m, d, y],
        Order::Ymd => [y, m, d],
    };
    let last = if locale.language == "bg" && order == Order::Ymd { "" } else { rest };
    let pattern = tokens.map(|t| format!("{{{t}}}")).join(mark) + last;
    let at = day.and_time(NaiveTime::MIN);
    fill(store, &pattern, at, at)
}

/// With a short month.
pub fn medium_date(store: &Store, day: NaiveDate) -> String {
    date(store, "date.medium", day)
}

pub fn month_name(store: &Store, day: NaiveDate) -> String {
    listed(store, "M", store.locale.date(day).1 - 1).into()
}

pub fn short_month(store: &Store, day: NaiveDate) -> String {
    listed(store, "B", store.locale.date(day).1 - 1).into()
}

pub fn long_date(store: &Store, day: NaiveDate) -> String {
    date(store, "date.long", day)
}

pub fn long_weekday(store: &Store, day: NaiveDate) -> String {
    listed(store, "W", day.weekday().num_days_from_monday()).into()
}

/// Such as "Saturday, December 27".
pub fn weekday_and_day(store: &Store, day: NaiveDate) -> String {
    date(store, "date.weekday", day)
}

/// Such as "Sat, Dec 27".
pub fn short_weekday_and_day(store: &Store, day: NaiveDate) -> String {
    date(store, "date.weekday_short", day)
}

/// Two dates that name the month and year only once if they are the same.
pub fn date_range(store: &Store, first: NaiveDate, last: NaiveDate) -> String {
    let (from, to) = (store.locale.date(first), store.locale.date(last));
    let same_year = from.0 == to.0;
    let key = if same_year && from.1 == to.1 { "range.month" } else if same_year { "range.year" } else { "range" };
    fill(store, text(store, key), first.and_time(NaiveTime::MIN), last.and_time(NaiveTime::MIN))
}

/// The name of the month, also with the year.
pub fn month(store: &Store, day: NaiveDate, year: bool) -> String {
    if year { date(store, "date.month", day) } else { month_name(store, day) }
}

pub fn with_unit(value: String, unit: &str, locale: &Locale) -> String {
    let space = match unit {
        "" | "°" => "",
        "%" if !["de", "fr", "cs", "fi", "sk", "sv", "bg", "ru"].iter().any(|l| locale.language.starts_with(l)) => "",
        _ => " ",
    };
    format!("{value}{space}{unit}")
}

fn date_time(store: &Store, state: &str) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(state).ok()?.with_timezone(&Local);
    Some(long_date_time(store, at.naive_local()))
}

fn long_date_time(store: &Store, at: NaiveDateTime) -> String {
    date_and_time(store, &long_date(store, at.date()), &clock_time(store, at.time()))
}

/// A day, a time of day or both of them, which are the same in every time zone.
fn local_time(store: &Store, state: &str) -> Option<String> {
    if let Ok(day) = state.parse::<NaiveDate>() {
        return Some(long_date(store, day));
    }
    let clock = |text: &str| NaiveTime::parse_from_str(text, "%H:%M:%S%.f").or_else(|_| NaiveTime::parse_from_str(text, "%H:%M")).ok();
    match state.split_once(' ') {
        Some((day, time)) => Some(long_date_time(store, day.parse::<NaiveDate>().ok()?.and_time(clock(time)?))),
        None => Some(time_of_day(store, clock(state)?)),
    }
}

pub fn state(store: &Store, entity: &Entity) -> String {
    let (value, unit) = state_parts(store, entity);
    with_unit(value, &unit, &store.locale)
}

/// The state without its unit, and the unit.
pub fn state_parts(store: &Store, entity: &Entity) -> (String, String) {
    let plain = |text: String| (text, String::new());
    let state = entity.state.as_str();
    let domain = entity.domain();
    if state == "unavailable" {
        return plain(text(store, "unavailable").into());
    }
    if state == "unknown" {
        return plain(text(store, "unknown").into());
    }
    let class = entity.attr_str("device_class").unwrap_or("");
    let registry = store.registry.get(&entity.id);
    let translated = |suffix: &str| {
        let r = registry?;
        let key = r.translation_key.as_ref()?;
        store
            .translations
            .get(&format!("component.{}.entity.{domain}.{key}.{suffix}", r.platform))
    };
    let unit = entity.attr_str("unit_of_measurement");
    if unit.is_some()
        || entity.attr("state_class").is_some()
        || matches!(domain, "counter" | "input_number" | "number")
    {
        // Whole numbers that change in whole steps have no decimals.
        let whole = |n: Option<f64>| n.is_some_and(|n| n.fract() == 0.0);
        let whole = whole(entity.attr_f64("step")) && whole(state.parse().ok());
        let digits = registry.and_then(|r| r.precision).or(whole.then_some(0));
        let value = number(state, digits, &store.locale);
        let unit = translated("unit_of_measurement").map(String::as_str).or(unit);
        return (value, unit.unwrap_or("").to_string());
    }
    if (is_timestamp_domain(domain) || matches!(class, "timestamp" | "uptime"))
        && let Some(text) = date_time(store, state)
    {
        return plain(text);
    }
    if matches!(domain, "date" | "input_datetime" | "time")
        && let Some(text) = local_time(store, state)
    {
        return plain(text);
    }
    let named = translated(&format!("state.{state}"))
        .or_else(|| {
            store
                .translations
                .get(&format!("component.{domain}.entity_component.{class}.state.{state}"))
        })
        .or_else(|| {
            store
                .translations
                .get(&format!("component.{domain}.entity_component._.state.{state}"))
        })
        .cloned()
        .unwrap_or_else(|| state.to_string());
    plain(named)
}

pub fn attribute(store: &Store, entity: &Entity, key: &str) -> Option<String> {
    let (value, unit) = attribute_parts(store, entity, key)?;
    Some(with_unit(value, &unit, &store.locale))
}

/// The name of a value that an attribute can have.
pub fn attribute_value(store: &Store, entity: &Entity, key: &str, value: &str) -> String {
    let domain = entity.domain();
    if key == "device_class" {
        let path = format!("component.{domain}.entity_component.{value}.name");
        return store.translations.get(&path).cloned().unwrap_or_else(|| value.to_string());
    }
    // Integrations can have names for the modes of their own devices.
    let own = store.registry.get(&entity.id).and_then(|r| {
        let name = r.translation_key.as_deref()?;
        let path = format!("component.{}.entity.{domain}.{name}.state_attributes.{key}.state.{value}", r.platform);
        store.translations.get(&path)
    });
    let general = || store.translations.get(&format!("component.{domain}.entity_component._.state_attributes.{key}.state.{value}"));
    own.or_else(general).cloned().unwrap_or_else(|| value.to_string())
}

/// The icon for a value of an attribute, or a dot.
pub fn attribute_icon(store: &Store, entity: &Entity, key: &str, value: &str) -> String {
    let own = store.registry.get(&entity.id).and_then(|r| {
        let entry = &store.entity_icons[r.platform.as_str()][entity.domain()][r.translation_key.as_deref()?];
        from_translations(&entry["state_attributes"][key], value)
    });
    let general = || from_translations(&store.component_icons[entity.domain()]["_"]["state_attributes"][key], value);
    glyph(&own.or_else(general).unwrap_or_else(|| "mdi:circle-medium".into()))
}

/// The icon for the level of a battery.
pub fn battery_icon(level: Option<f64>) -> String {
    match level {
        None => "mdi:battery-unknown".into(),
        Some(level) if level <= 5.0 => "mdi:battery-alert-variant-outline".into(),
        Some(level) => match (level / 10.0).round() as i64 {
            10.. => "mdi:battery".into(),
            step => format!("mdi:battery-{}", step * 10),
        },
    }
}

/// The value of an attribute without its unit, and the unit.
pub fn attribute_parts(store: &Store, entity: &Entity, key: &str) -> Option<(String, String)> {
    let value = entity.attr(key)?;
    let Some(number_value) = value.as_f64() else {
        let text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
        return Some((attribute_value(store, entity, key, &text), String::new()));
    };
    let own = |name: &str, fallback: &str| entity.attr_str(name).unwrap_or(fallback).to_string();
    let unit = match key {
        "brightness" | "percentage" | "current_position" | "current_humidity" | "humidity" | "battery_level"
        | "cloud_coverage" => "%".to_string(),
        "temperature" | "current_temperature" | "target_temp_low" | "target_temp_high" | "apparent_temperature"
        | "dew_point" => own("temperature_unit", &store.temperature_unit),
        "wind_speed" | "wind_gust_speed" => own("wind_speed_unit", ""),
        "pressure" => own("pressure_unit", ""),
        "visibility" => own("visibility_unit", ""),
        "precipitation" => own("precipitation_unit", ""),
        _ => String::new(),
    };
    let text = match key {
        "brightness" => rounded(number_value / 255.0 * 100.0, 0, 0, &store.locale),
        "percentage" | "current_position" | "battery_level" => rounded(number_value, 0, 0, &store.locale),
        _ => rounded(number_value, 0, 3, &store.locale),
    };
    Some((text, unit))
}

/// Second line of a tile: `state_content` or the default of the domain. An object with a `text`,
/// which only generated dashboards have, is shown as it is.
pub fn state_content(store: &Store, entity: &Entity, configured: &Value, now: f64) -> String {
    let default: &[&str] = match entity.domain() {
        "climate" => &["state", "current_temperature"],
        "cover" | "valve" => &["state", "current_position"],
        "humidifier" => &["state", "current_humidity"],
        "fan" => &["percentage"],
        "light" => &["brightness"],
        "timer" => &["remaining_time"],
        "update" => &["install_status"],
        _ => &["state"],
    };
    let parts: Vec<Result<&str, &str>> = match configured {
        Value::String(one) => vec![Ok(one.as_str())],
        Value::Array(many) => many.iter().filter_map(|part| part.as_str().map(Ok).or_else(|| part["text"].as_str().map(Err))).collect(),
        _ => default.iter().copied().map(Ok).collect(),
    };
    let texts: Vec<String> = parts
        .into_iter()
        .filter_map(|part| part.map_or_else(|text| Some(text.to_string()), |part| match part {
            "state" => Some(match parse_time(&entity.state) {
                Some(at) if is_timestamp(entity) => relative_time(store, at, now),
                _ => state(store, entity),
            }),
            "remaining_time" if entity.domain() == "timer" => Some(remaining_time(store, entity, now)),
            "install_status" if entity.domain() == "update" => Some(install_status(store, entity)),
            "name" => Some(name(entity, &Value::Null)),
            "last_changed" | "last-changed" => Some(relative_time(store, entity.last_changed, now)),
            "last_updated" | "last-updated" => Some(relative_time(store, entity.last_updated, now)),
            // Without a value only the state counts, such as "off" or "closed".
            "brightness" | "percentage" | "current_position" if entity.attr_f64(part) == Some(0.0) => None,
            other => attribute(store, entity, other),
        }))
        .collect();
    if texts.is_empty() {
        state(store, entity)
    } else {
        texts.join(" · ")
    }
}

pub(crate) fn parse_time(text: &str) -> Option<f64> {
    DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp_millis() as f64 / 1000.0)
}

/// Whether the state is a time that tiles show as "5 minutes ago".
fn is_timestamp(entity: &Entity) -> bool {
    crate::color::is_timestamp_domain(entity.domain()) || entity.domain() == "sensor" && entity.attr_str("device_class") == Some("timestamp")
}

/// `1:05:00`, `5:00` or `30`.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as i64;
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (h, m) {
        (0, 0) => s.to_string(),
        (0, _) => format!("{m}:{s:02}"),
        _ => format!("{h}:{m:02}:{s:02}"),
    }
}

/// The state of a timer, or how long it still runs.
pub fn remaining_time(store: &Store, entity: &Entity, now: f64) -> String {
    let state = state(store, entity);
    let remaining = match entity.state.as_str() {
        "active" => entity.attr_str("finishes_at").and_then(parse_time).map(|end| (end - now).max(0.0)),
        _ => entity.attr_str("remaining").map(|text| text.split(':').fold(0.0, |sum, part| sum * 60.0 + part.parse().unwrap_or(0.0))),
    };
    match remaining {
        _ if entity.state == "idle" => state,
        Some(0.0) => state,
        left if entity.state == "paused" => format!("{} ({state})", clock(left.unwrap_or(0.0))),
        left => clock(left.unwrap_or(0.0)),
    }
}

/// Also shows how far an installation is.
fn install_status(store: &Store, entity: &Entity) -> String {
    let installing = match entity.attr("in_progress") {
        Some(Value::Bool(yes)) => *yes,
        other => other.is_some_and(Value::is_number),
    };
    if !installing {
        let latest = entity.attr_str("latest_version").filter(|_| entity.state == "off");
        return latest.filter(|v| entity.attr_str("skipped_version") == Some(v)).map_or_else(|| state(store, entity), str::to_string);
    }
    let shows_progress = entity.attr_f64("supported_features").unwrap_or(0.0) as u64 & 4 != 0;
    match entity.attr_f64("update_percentage") {
        _ if !shows_progress => text(store, "installing").to_string(),
        None => text(store, "preparing").to_string(),
        Some(percentage) => {
            let digits = entity.attr_f64("display_precision").unwrap_or(0.0) as usize;
            let progress = with_unit(rounded(percentage, digits, digits, &store.locale), "%", &store.locale);
            format!("{} ({progress})", text(store, "installing"))
        }
    }
}

/// Days since the start of the week.
pub fn weekday_index(store: &Store, day: NaiveDate) -> u64 {
    store.locale.days_into_week(day).into()
}

/// Asks before tasks are removed from a list.
pub fn remove_question(store: &Store, count: usize) -> String {
    format!("{}\n\n{}", text(store, "todo.remove"), counted(store, "todo.remove", count))
}

/// How long ago something was, or in how long it is.
fn relative(store: &Store, kind: &str, at: f64, now: f64) -> String {
    let local = |seconds: f64| DateTime::from_timestamp(seconds as i64, 0).unwrap_or_default().with_timezone(&Local).date_naive();
    // The distance has the same limits in both directions; only the words differ.
    let future = at > now;
    let (from, to) = if future { (now, at) } else { (at, now) };
    distance_text(store, kind, future, distance(store, to - from, local(from), local(to)))
}

fn distance_text(store: &Store, kind: &str, future: bool, (count, unit): (i64, &str)) -> String {
    // Such as "yesterday".
    if let Some(text) = store.locale.own(&format!("{kind}.{unit}.{}", if future { count } else { -count })) {
        return text.into();
    }
    let way = if future { "next" } else { "past" };
    let text = store.locale.counted(&format!("{kind}.{unit}.{way}"), count.unsigned_abs());
    text.unwrap_or_default().replace("{n}", &with_digits(count.to_string(), store.locale.digits))
}

pub fn relative_time(store: &Store, at: f64, now: f64) -> String {
    capitalized(&relative(store, "ago", at.min(now), now))
}

/// A time in the way that `time_format` of a row asks for: "relative", "total", "date", "time" or "datetime".
pub fn moment(store: &Store, text: &str, wanted: &Value, now: f64) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(text).ok()?.with_timezone(&Local);
    let seconds = at.timestamp_millis() as f64 / 1000.0;
    let style = wanted["style"].as_str();
    Some(match wanted.as_str().or(wanted["type"].as_str()).unwrap_or("relative") {
        "date" if style == Some("short") => numeric_date(store, at.date_naive()),
        "date" => long_date(store, at.date_naive()),
        "time" if style == Some("long") => time_with_seconds(store, &at),
        "time" => time(store, &at),
        "datetime" if style == Some("short") => format!("{}, {}", numeric_date(store, at.date_naive()), clock_time(store, at.time())),
        "datetime" => long_date_time(store, at.naive_local()),
        "total" => {
            let today = DateTime::from_timestamp(now as i64, 0)?.with_timezone(&Local).date_naive();
            let (from, to) = if seconds <= now { (at.date_naive(), today) } else { (today, at.date_naive()) };
            let (count, unit) = distance(store, (now - seconds).abs(), from, to);
            let text = store.locale.counted(&format!("unit.{unit}"), count.unsigned_abs());
            text.unwrap_or_default().replace("{n}", &with_digits(count.to_string(), store.locale.digits))
        }
        _ => due_time(store, seconds, now),
    })
}

/// The same for a time that can also be in the future, such as "In 3 days".
pub fn due_time(store: &Store, at: f64, now: f64) -> String {
    capitalized(&relative(store, "ago", at, now))
}

/// The same with abbreviations, for the middle of a text.
pub fn short_relative_time(store: &Store, at: f64, now: f64) -> String {
    relative(store, "ago_short", at.min(now), now)
}

/// Same limits and rounding as the original: "4.6 minutes" are 5, and days,
/// weeks and months follow the calendar.
fn distance(store: &Store, seconds: f64, from: NaiveDate, to: NaiveDate) -> (i64, &'static str) {
    let (minutes, hours) = (seconds / 60.0, seconds / 3600.0);
    let days = (to - from).num_days();
    let week = |date: NaiveDate| {
        date - chrono::Duration::days(weekday_index(store, date) as i64)
    };
    let weeks = (week(to) - week(from)).num_weeks();
    let years = i64::from(to.year() - from.year());
    let months = years * 12 + i64::from(to.month()) - i64::from(from.month());
    if seconds < 59.0 {
        (seconds.round() as i64, "second")
    } else if minutes < 59.0 {
        (minutes.round() as i64, "minute")
    } else if hours < 22.0 || days == 0 {
        (hours.round() as i64, "hour")
    } else if days < 5 || weeks == 0 {
        (days, "day")
    } else if weeks < 4 || months == 0 {
        (weeks, "week")
    } else if months < 11 || years == 0 {
        (months, "month")
    } else {
        (years, "year")
    }
}

fn from_translations(entry: &Value, state: &str) -> Option<String> {
    if let Some(icon) = entry["state"][state].as_str() {
        return Some(icon.to_string());
    }
    if let (Some(range), Ok(value)) = (entry["range"].as_object(), state.parse::<f64>()) {
        let best = range
            .iter()
            .filter_map(|(from, icon)| Some((from.parse::<f64>().ok()?, icon.as_str()?)))
            .filter(|(from, _)| *from <= value)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, icon)) = best {
            return Some(icon.to_string());
        }
    }
    entry["default"].as_str().map(str::to_string)
}

/// Same order as the frontend: card, registry, attribute, platform, special
/// cases, device class, domain.
pub fn icon(store: &Store, entity: &Entity, configured: &Value) -> String {
    let domain = entity.domain();
    let registry = store.registry.get(&entity.id);
    if let Some(icon) = configured
        .as_str()
        .or_else(|| registry.and_then(|r| r.icon.as_deref()))
        .or_else(|| entity.attr_str("icon"))
    {
        return glyph(icon);
    }
    let platform = registry.and_then(|r| {
        let entry = &store.entity_icons[r.platform.as_str()][domain][r.translation_key.as_deref()?];
        from_translations(entry, &entity.state)
    });
    let special = || match domain {
        "sun" if entity.state == "above_horizon" => Some("mdi:white-balance-sunny".to_string()),
        "sun" => Some("mdi:weather-night".to_string()),
        "input_datetime" if entity.attr("has_date") != Some(&Value::Bool(true)) => {
            Some("mdi:clock".to_string())
        }
        "input_datetime" if entity.attr("has_time") != Some(&Value::Bool(true)) => {
            Some("mdi:calendar".to_string())
        }
        _ => None,
    };
    let component = || {
        let icons = &store.component_icons[domain];
        let entry = entity
            .attr_str("device_class")
            .and_then(|class| icons.get(class))
            .unwrap_or(&icons["_"]);
        // A battery icon has steps that the server does not send.
        if domain == "sensor"
            && entity.attr_str("device_class") == Some("battery")
            && let Ok(level) = entity.state.parse::<f64>()
        {
            return Some(battery_icon(Some(level)));
        }
        from_translations(entry, &entity.state)
    };
    // Domains for which the server has no icons.
    let fallback = || match domain {
        "counter" => "mdi:counter",
        "input_boolean" => "mdi:toggle-switch",
        "input_button" => "mdi:button-pointer",
        "input_datetime" => "mdi:calendar-clock",
        "input_number" | "number" => "mdi:ray-vertex",
        "input_select" | "select" => "mdi:format-list-bulleted",
        "input_text" | "text" => "mdi:form-textbox",
        "schedule" => "mdi:calendar-clock",
        "timer" => "mdi:timer-outline",
        "group" => "mdi:google-circles-communities",
        "plant" => "mdi:flower",
        "proximity" => "mdi:apple-safari",
        _ => "mdi:bookmark",
    };
    glyph(&platform.or_else(special).or_else(component).unwrap_or_else(|| fallback().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_can_be_those_of_the_server() {
        let store = Store::new("de");
        crate::zones::set_server("Asia/Kathmandu");
        crate::zones::set_profile(&serde_json::json!({"time_zone": "server"}));
        let row = serde_json::json!("datetime");
        assert_eq!(moment(&store, "2026-12-24T20:30:00+00:00", &row, 0.0).as_deref(), Some("25. Dezember 2026 um 02:15"));
    }

    #[test]
    fn many_languages_have_their_own_forms() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
        let (morning, evening) = (NaiveTime::from_hms_opt(8, 5, 0).unwrap(), NaiveTime::from_hms_opt(20, 5, 0).unwrap());
        let cases = [
            ("pl", "9 marca 2026", "marzec", "9.03.2026", "poniedziałek, 9 marca", "08:05", "9–15 mar 2026", "5 dni temu"),
            ("ru", "9 марта 2026 г.", "март", "09.03.2026", "понедельник, 9 марта", "08:05", "9–15 мар. 2026 г.", "5 дней назад"),
            ("fr", "9 mars 2026", "mars", "09/03/2026", "lundi 9 mars", "08:05", "9–15 mars 2026", "Il y a 5 jours"),
            ("el", "9 Μαρτίου 2026", "Μαρτίου", "9/3/2026", "Δευτέρα 9 Μαρτίου", "8:05 π.μ.", "9–15 Μαρ 2026", "Πριν από 5 ημέρες"),
            ("hu", "2026. március 9.", "március", "2026. 03. 09.", "március 9., hétfő", "08:05", "2026. márc. 9–15.", "5 nappal ezelőtt"),
        ];
        for (language, long, month, numeric, weekday, clock, range, ago) in cases {
            let store = Store::new(language);
            let past = distance_text(&store, "ago", false, (5, "day"));
            let shown = [
                long_date(&store, day), month_name(&store, day), numeric_date(&store, day), weekday_and_day(&store, day),
                clock_time(&store, morning), date_range(&store, day, day + chrono::Days::new(6)).replace('\u{2009}', " "), capitalized(&past),
            ];
            assert_eq!(shown, [long, month, numeric, weekday, clock, range, ago], "{language}");
        }
        let greek = Store::new("el");
        assert_eq!((hour(&greek, evening), text(&greek, "cancel")), ("8 μ.μ.".into(), "Ακύρωση"));
        // The order of the profile keeps the marks of the language.
        let mut hungarian = Store::new("hu");
        hungarian.locale.order = Some(Order::Dmy);
        assert_eq!(numeric_date(&hungarian, day), "09. 03. 2026.");
    }

    #[test]
    fn many_languages_write_numbers_their_way() {
        let shown = |language: &str| number("-1234.5", None, &Locale::new(language));
        assert_eq!(["en", "de", "es", "sv", "pl", "fr"].map(shown), ["-1,234.5", "-1.234,5", "-1234,5", "−1\u{a0}234,5", "-1234,5", "-1\u{202f}234,5"]);
        assert_eq!(number("12345", None, &Locale::new("pl")), "12\u{a0}345");
        let store = Store::new("pl");
        assert_eq!([1, 2, 5].map(|n| counted(&store, "todo.remove", n).split_whitespace().nth(1).unwrap().to_string()), ["pozycja", "pozycje", "pozycji"]);
    }

    #[test]
    fn languages_count_in_their_own_way() {
        let day = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let count = |language, value| number(value, None, &Store::new(language).locale);
        assert_eq!(count("hi", "-12345678.5"), "-1,23,45,678.5");
        assert_eq!([count("hi", "999"), count("hi", "1000"), count("hi", "100000")], ["999", "1,000", "1,00,000"]);
        assert_eq!([count("bn", "123456.7"), count("ja", "123456.7")], ["১,২৩,৪৫৬.৭", "123,456.7"]);
        let dates = |language| {
            let store = Store::new(language);
            [long_date(&store, day), year(&store, day), month(&store, day, true)]
        };
        assert_eq!(dates("ja"), ["2026年1月5日", "2026年", "2026年1月"]);
        assert_eq!(dates("th"), ["5 มกราคม 2569", "พ.ศ. 2569", "มกราคม 2569"]);
        assert_eq!(dates("bn"), ["৫ জানুয়ারি, ২০২৬", "২০২৬", "জানুয়ারি ২০২৬"]);
        assert_eq!(dates("de"), ["5. Januar 2026", "2026", "Januar 2026"]);
        assert_eq!(["zh", "ja", "hi", "de"].map(|l| weekday_letter(&Store::new(l), day)), ["一", "月", "सो", "M"]);
        let evening = NaiveTime::from_hms_opt(20, 4, 0).unwrap();
        assert_eq!(["ko", "bn", "zh-TW"].map(|l| clock_time(&Store::new(l), evening)), ["오후 8:04", "২০:০৪", "下午8:04"]);
        // The profile chooses the digits of numbers, but not those of dates.
        let mut own = Store::new("bn");
        own.locale = own.locale.with_profile(&serde_json::json!({"number_format": "comma_decimal"}));
        assert_eq!((number("123456", None, &own.locale), year(&own, day)), ("123,456".into(), "২০২৬".into()));
    }

    #[test]
    fn rounds_halves_like_a_browser() {
        let locale = Store::new("en").locale;
        let cases = [("64.5", 0), ("65.5", 0), ("-64.5", 0), ("0.125", 2), ("0.375", 2), ("1.005", 2), ("2.5", 0), ("0.5", 0), ("-0.5", 0), ("1.45", 1), ("0.25", 1)];
        let all = cases.map(|(value, digits)| number(value, Some(digits), &locale));
        assert_eq!(all, ["65", "66", "-65", "0.13", "0.38", "1.01", "3", "1", "-1", "1.5", "0.3"]);
        // Nothing is added to what is not rounded.
        assert_eq!(["64.49", "0.0", "0.1", "0.4"].map(|v| number(v, Some(0), &locale)), ["64", "0", "0", "0"]);
        assert_eq!(number("0.1", Some(20), &locale).len(), 22);
        assert_eq!(number("21.55", None, &locale), "21.55");
    }

    #[test]
    fn tiles_describe_special_entities() {
        let mut store = Store::new("en");
        store.apply_states(&serde_json::json!({"a": {
            "timer.a": {"s": "active", "a": {"remaining": "0:05:00", "finishes_at": "1970-01-01T00:20:00+00:00"}},
            "timer.p": {"s": "paused", "a": {"remaining": "1:02:03"}},
            "cover.c": {"s": "closed", "a": {"current_position": 0}},
            "scene.s": {"s": "1970-01-01T00:10:00+00:00", "a": {}},
            "update.u": {"s": "on", "a": {"in_progress": true, "update_percentage": 40, "supported_features": 5}},
        }}));
        let content = |id: &str| state_content(&store, store.get(id).unwrap(), &Value::Null, 900.0);
        assert_eq!(content("timer.a"), "5:00");
        assert_eq!(content("timer.p"), "1:02:03 (Paused)");
        assert_eq!(content("cover.c"), "Closed");
        assert_eq!(content("scene.s"), "5 minutes ago");
        assert_eq!(content("update.u"), "Installing (40%)");
    }

    #[test]
    fn relative_times_follow_the_original() {
        let (de, en) = (Store::new("de"), Store::new("en"));
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        // A Wednesday.
        let today = day(2026, 12, 23);
        for (seconds, from, german, english) in [
            (0.3, today, "Jetzt", "Now"),
            (9.0, today, "Vor 9 Sekunden", "9 seconds ago"),
            (59.0, today, "Vor 1 Minute", "1 minute ago"),
            (276.0, today, "Vor 5 Minuten", "5 minutes ago"),
            (3560.0, today, "Vor 1 Stunde", "1 hour ago"),
            (79000.0, day(2026, 12, 22), "Vor 22 Stunden", "22 hours ago"),
            (90000.0, day(2026, 12, 22), "Gestern", "Yesterday"),
            (180000.0, day(2026, 12, 21), "Vorgestern", "2 days ago"),
            (6.0 * 86400.0, day(2026, 12, 17), "Letzte Woche", "Last week"),
            (21.0 * 86400.0, day(2026, 12, 2), "Vor 3 Wochen", "3 weeks ago"),
            (40.0 * 86400.0, day(2026, 11, 13), "Letzten Monat", "Last month"),
            (400.0 * 86400.0, day(2025, 11, 18), "Letztes Jahr", "Last year"),
        ] {
            assert_eq!(capitalized(&distance_text(&de, "ago", false, distance(&de, seconds, from, today))), german);
            assert_eq!(capitalized(&distance_text(&en, "ago", false, distance(&en, seconds, from, today))), english);
        }
        assert_eq!(relative_time(&de, 1000.0, 1009.0), "Vor 9 Sekunden");
    }
    use serde_json::json;

    fn entity(id: &str, state: &str, attributes: Value) -> Entity {
        Entity {
            id: id.into(),
            state: state.into(),
            attributes: attributes.as_object().unwrap().clone(),
            ..Default::default()
        }
    }

    #[test]
    fn numbers_follow_the_language() {
        assert_eq!(number("1234.5", None, &Locale::new("en")), "1,234.5");
        assert_eq!(number("1234.5", Some(2), &Locale::new("de")), "1.234,50");
        assert_eq!(number("-0.04", Some(1), &Locale::new("en")), "0.0");
        assert_eq!(number("abc", None, &Locale::new("en")), "abc");
    }

    #[test]
    fn a_profile_can_change_the_formats() {
        let at = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(8, 5, 9).unwrap().and_local_timezone(Local).unwrap();
        let look = |language: &str, profile: Value| {
            let mut store = Store::new(language);
            store.locale = store.locale.with_profile(&profile);
            [time(&store, &at), exact_time(&store, &at), long_date_time(&store, at.naive_local()), hour(&store, at.time()), numeric_date(&store, at.date_naive())]
        };
        let (twelve, day) = (json!({"time_format": "12", "date_format": "YMD"}), json!({"time_format": "24", "date_format": "DMY"}));
        assert_eq!(look("de", Value::Null), ["8:05", "08:05:09", "4. Dezember 2026 um 08:05", "08 Uhr", "4.12.2026"]);
        assert_eq!(look("de", twelve.clone()), ["8:05 AM", "8:05:09 AM", "4. Dezember 2026 um 8:05 AM", "8 AM", "2026.12.4"]);
        assert_eq!(look("en", Value::Null), ["8:05 AM", "8:05:09 AM", "December 4, 2026 at 8:05 AM", "8 AM", "12/4/2026"]);
        assert_eq!(look("en", day), ["08:05", "08:05:09", "December 4, 2026 at 08:05", "08", "4/12/2026"]);
        assert_eq!(look("en-GB", Value::Null), ["8:05", "08:05:09", "4 December 2026 at 08:05", "08", "04/12/2026"]);
        assert_eq!(look("en-GB", twelve), ["8:05 am", "8:05:09 am", "4 December 2026 at 8:05 am", "8 am", "2026/12/04"]);
    }

    #[test]
    fn dates_and_times_are_written_out() {
        let show = |language: &str, id: &str, value: &str| state(&Store::new(language), &entity(id, value, json!({})));
        assert_eq!(show("de", "date.a", "2020-01-01"), "1. Januar 2020");
        assert_eq!(show("en", "input_datetime.a", "2026-12-24 08:05:00"), "December 24, 2026 at 8:05 AM");
        assert_eq!(show("de", "input_datetime.a", "2026-12-24 08:05:00"), "24. Dezember 2026 um 08:05");
        assert_eq!(show("en", "time.a", "20:05:00"), "8:05 PM");
        assert_eq!(show("en", "time.a", "soon"), "soon");
        assert_eq!(show("en", "sensor.a", "2020-01-01"), "2020-01-01");
    }

    #[test]
    fn states_are_translated_and_have_units() {
        let store = Store::new("en");
        assert_eq!(state(&store, &entity("switch.a", "on", json!({}))), "On");
        let wet = entity("binary_sensor.a", "on", json!({"device_class": "moisture"}));
        assert_eq!(state(&store, &wet), "Wet");
        let temperature = json!({"unit_of_measurement": "°C"});
        assert_eq!(state(&store, &entity("sensor.t", "15.6", temperature)), "15.6 °C");
        assert_eq!(state(&store, &entity("sensor.h", "54", json!({"unit_of_measurement": "%"}))), "54%");
    }

    #[test]
    fn tiles_show_the_default_content_of_the_domain() {
        let store = Store::new("en");
        let light = entity("light.a", "on", json!({"brightness": 180}));
        assert_eq!(state_content(&store, &light, &Value::Null, 0.0), "71%");
        let off = entity("light.a", "off", json!({"brightness": null}));
        assert_eq!(state_content(&store, &off, &Value::Null, 0.0), "Off");
        let cover = entity("cover.a", "open", json!({"current_position": 70}));
        assert_eq!(state_content(&store, &cover, &Value::Null, 0.0), "Open · 70%");
    }

    #[test]
    fn finds_every_icon() {
        for line in GLYPHS.lines() {
            let (name, code) = line.split_once(' ').unwrap();
            assert_eq!(code_point(name), char::from_u32(u32::from_str_radix(code, 16).unwrap()), "{name}");
        }
        for missing in ["", "zzz", "aaa", "home-", "hom", "0"] {
            assert_eq!(code_point(missing), None, "{missing}");
        }
    }

    #[test]
    fn icons_come_from_home_assistant() {
        let store = Store::new("en");
        let off = entity("light.a", "off", json!({}));
        assert_eq!(icon(&store, &off, &Value::Null), glyph("mdi:lightbulb-off"));
        assert_eq!(icon(&store, &off, &json!("mdi:sofa")), glyph("mdi:sofa"));
        assert_ne!(glyph("mdi:sofa"), glyph("mdi:does-not-exist"));
    }

    #[test]
    fn abbreviates_relative_times() {
        let (de, en) = (Store::new("de"), Store::new("en"));
        let now = 1_767_614_400.0;
        for (seconds, german, english) in [
            (0.0, "jetzt", "now"), (1.0, "vor 1 Sek.", "1 sec. ago"), (300.0, "vor 5 Min.", "5 min. ago"), (7200.0, "vor 2 Std.", "2 hr. ago"),
            (86400.0, "gestern", "yesterday"), (18.0 * 86400.0, "vor 3 Wochen", "3 wk. ago"), (800.0 * 86400.0, "vor 3 Jahren", "3 yr. ago"),
        ] {
            assert_eq!(short_relative_time(&de, now - seconds, now), german);
            assert_eq!(short_relative_time(&en, now - seconds, now), english);
        }
    }

    #[test]
    fn due_times_can_be_in_the_future() {
        use chrono::TimeZone;
        let at = |day: u32, month: u32, hour: u32| {
            Local.with_ymd_and_hms(2026, month, day, hour, 0, 0).unwrap().timestamp() as f64
        };
        // A Wednesday.
        let now = at(9, 9, 12);
        let times = [at(9, 9, 15), at(10, 9, 23), at(11, 9, 23), at(12, 9, 23), at(16, 9, 12), at(5, 10, 12), at(20, 11, 12), at(7, 9, 12)];
        let texts = |language: &str| times.map(|t| due_time(&Store::new(language), t, now));
        assert_eq!(
            texts("de"),
            ["In 3 Stunden", "Morgen", "Übermorgen", "In 3 Tagen", "Nächste Woche", "Nächsten Monat", "In 2 Monaten", "Vorgestern"]
        );
        assert_eq!(
            texts("en"),
            ["In 3 hours", "Tomorrow", "In 2 days", "In 3 days", "Next week", "Next month", "In 2 months", "2 days ago"]
        );
    }

    #[test]
    fn whole_steps_have_no_decimals() {
        let show = |value: &str, step: f64| {
            let mut store = Store::new("en");
            store.apply_states(&json!({"a": {"number.a": {"s": value, "a": {"step": step}}}}));
            state(&store, store.get("number.a").unwrap())
        };
        assert_eq!([show("42.0", 1.0), show("42.5", 1.0), show("42.0", 0.5)], ["42", "42.5", "42.0"]);
    }
}
