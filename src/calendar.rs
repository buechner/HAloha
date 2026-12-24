//! The events of calendars, and which days a calendar card shows.

use crate::format;
use crate::store::{Feed, Store};
use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::Value;
use std::cmp::Ordering;
use std::rc::Rc;

/// An event, in local time.
#[derive(Debug, Clone, PartialEq)]
pub struct Occasion {
    pub calendar: String,
    /// Needed to change it. Not every calendar has one.
    pub id: String,
    /// Which one of the repetitions it is.
    pub repetition: String,
    pub title: String,
    pub location: String,
    pub description: String,
    /// The rule of an event that repeats.
    pub rule: String,
    pub tentative: bool,
    pub all_day: bool,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}

/// `None` if the calendar could not be read.
pub type Occasions = Option<Vec<Rc<Occasion>>>;

fn next_day(day: NaiveDate) -> NaiveDate {
    day.checked_add_days(Days::new(1)).unwrap_or(day)
}

/// `end` of days is the day after the last one.
fn point(value: &Value) -> Option<(NaiveDateTime, bool)> {
    let text = value.as_str()?;
    if let Ok(day) = text.parse::<NaiveDate>() {
        return Some((day.and_time(NaiveTime::MIN), true));
    }
    let at = DateTime::parse_from_rfc3339(text).map(|at| at.with_timezone(&Local).naive_local());
    at.or_else(|_| text.parse::<NaiveDateTime>()).ok().map(|at| (at, false))
}

pub fn parse(calendar: &str, event: &Value) -> Occasions {
    let list = event["events"].as_array()?;
    let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let events = list.iter().filter_map(|raw| {
        let (start, all_day) = point(&raw["start"])?;
        let (end, _) = point(&raw["end"])?;
        Some(Rc::new(Occasion {
            calendar: calendar.to_string(),
            id: text(&raw["uid"]),
            repetition: text(&raw["recurrence_id"]),
            title: text(&raw["summary"]),
            location: text(&raw["location"]),
            description: text(&raw["description"]),
            rule: text(&raw["rrule"]),
            tentative: raw["status"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("tentative")),
            all_day,
            start,
            end,
        }))
    });
    Some(events.collect())
}

impl Occasion {
    /// The days from the first up to but not including the last.
    pub fn days(&self) -> (NaiveDate, NaiveDate) {
        let first = self.start.date();
        // An event that ends at midnight is not on the next day.
        let last = if self.end.time() == NaiveTime::MIN { self.end.date() } else { next_day(self.end.date()) };
        (first, last.max(next_day(first)))
    }

    /// Whether it has a time and is on one day only, which a dot shows.
    pub fn is_short(&self) -> bool {
        let (first, last) = self.days();
        !self.all_day && last == next_day(first)
    }

    /// Order in which events are placed.
    pub fn order(&self, other: &Self) -> Ordering {
        self.start
            .cmp(&other.start)
            .then_with(|| (other.end - other.start).cmp(&(self.end - self.start)))
            .then_with(|| self.all_day.cmp(&other.all_day))
            .then_with(|| self.title.to_lowercase().cmp(&other.title.to_lowercase()))
    }

    /// The time in a part from `first` up to `last`. Empty for whole days.
    pub fn time(&self, store: &Store, (first, last): (NaiveDate, NaiveDate), with_end: bool) -> String {
        let days = self.days();
        let (starts, ends) = (days.0 == first, days.1 == last);
        if self.all_day {
            return String::new();
        }
        let start = if starts { self.start.time() } else { NaiveTime::MIN };
        if with_end && (starts || ends) {
            let end = if ends { self.end.time() } else { NaiveTime::MIN };
            return format!("{} - {}", clock(store, start), clock(store, end));
        }
        if starts { clock(store, start) } else { String::new() }
    }

    /// When it is, for the details.
    pub fn when(&self, store: &Store) -> String {
        let (first, last) = self.days();
        let last = last.pred_opt().unwrap_or(last);
        let time = |at: &NaiveDateTime| match Local.from_local_datetime(at).earliest() {
            Some(at) => format::time(store, &at),
            None => clock(store, at.time()),
        };
        let date = |day| format::long_date(store, day);
        let at = if format::is_german(store) { "um" } else { "at" };
        match (first == last, self.all_day) {
            (true, true) => date(first),
            (true, false) => format!("{} {} - {}", date(first), time(&self.start), time(&self.end)),
            (false, true) => format!("{} - {}", date(first), date(last)),
            (false, false) => format!(
                "{} {at} {} - {} {at} {}",
                date(first), time(&self.start), date(self.end.date()), time(&self.end)
            ),
        }
    }
}

/// Time of day as the calendar shows it.
fn clock(store: &Store, time: NaiveTime) -> String {
    time.format(if format::is_german(store) { "%H:%M" } else { "%-I:%M %p" }).to_string()
}

/// How a rule repeats an event, or nothing if there are no words for it.
/// Follows `toText` of rrule.js with the texts of Home Assistant.
pub fn rule_text(store: &Store, rule: &str) -> String {
    let de = format::is_german(store);
    let word = |en: &'static str| -> &'static str {
        if !de {
            return en;
        }
        match en {
            "every" => "jede(n/s)",
            "years" => "Jahre",
            "year" => "Jahr",
            "months" => "Monate",
            "month" => "Monat",
            "weeks" => "Wochen",
            "week" => "Woche",
            "weekdays" => "Wochentage",
            "weekday" => "Wochentag",
            "days" => "Tage",
            "day" => "Tag",
            "until" => "bis",
            "for" => "für",
            "in" => "im",
            "on" | "on the" => "am",
            "and" => "und",
            "last" => "letzte(n/r)",
            "time" | "times" => "Mal",
            other => other,
        }
    };
    let list = |items: Vec<String>, last: &str| match items.split_last() {
        Some((end, rest)) if !rest.is_empty() && !last.is_empty() => format!("{} {last} {end}", rest.join(", ")),
        _ => items.join(", "),
    };
    let nth = |n: i32| match n {
        -1 => word("last").to_string(),
        n if n < 0 => format!("{} {}", -n, word("last")),
        n => n.to_string(),
    };
    let build = || -> Option<String> {
        let (mut frequency, mut interval, mut months, mut month_days) = ("", 1u32, vec![], vec![]);
        let (mut every, mut some): (Vec<usize>, Vec<(usize, i32)>) = (vec![], vec![]);
        let mut end = String::new();
        for part in rule.split(';').filter(|p| !p.is_empty()) {
            let (key, value) = part.split_once('=')?;
            match key {
                "FREQ" => frequency = value,
                "INTERVAL" => interval = value.parse().ok()?,
                "BYMONTH" => months = value.split(',').map(str::parse::<u32>).collect::<Result<_, _>>().ok()?,
                "BYMONTHDAY" => month_days = value.split(',').map(str::parse::<i32>).collect::<Result<_, _>>().ok()?,
                "BYDAY" => {
                    for day in value.split(',') {
                        let (count, name) = day.split_at_checked(day.len().checked_sub(2)?)?;
                        let index = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| *d == name)?;
                        if count.is_empty() { every.push(index) } else { some.push((index, count.parse().ok()?)) }
                    }
                }
                "UNTIL" => {
                    let day = NaiveDate::parse_from_str(value.get(..8)?, "%Y%m%d").ok()?;
                    end = format!("{} {}", word("until"), format::long_date(store, day));
                }
                "COUNT" => {
                    let count: u32 = value.parse().ok()?;
                    end = format!("{} {count} {}", word("for"), word(if count % 100 == 1 { "time" } else { "times" }));
                }
                "WKST" => {}
                _ => return None,
            }
        }
        every.sort_unstable();
        some.sort_by_key(|s| s.0);
        month_days.sort_by_key(|d| (*d < 0, *d));
        let plural = interval % 100 != 1;
        let workdays = every == [0, 1, 2, 3, 4] && some.is_empty();
        let mut text = vec![word("every").to_string()];
        if interval != 1 {
            text.push(interval.to_string());
        }
        let month_names = months
            .iter()
            .map(|m| Some(format::month_name(store, NaiveDate::from_ymd_opt(2000, *m, 1)?)))
            .collect::<Option<Vec<_>>>()?;
        let month_names = list(month_names, word("and"));
        let unit = |one, many| word(if plural { many } else { one }).to_string();
        let mut with_days = true;
        match frequency {
            "DAILY" => {
                text.push(if workdays { unit("weekday", "weekdays") } else { unit("day", "days") });
                with_days = !workdays;
                if !months.is_empty() {
                    text.extend([word("in").to_string(), month_names]);
                }
            }
            "WEEKLY" => {
                if interval != 1 {
                    text.push(unit("week", "weeks"));
                }
                if workdays {
                    text.extend(if interval == 1 { vec![word("weekday").into()] } else { vec![word("on").into(), word("weekdays").into()] });
                    with_days = false;
                } else if every.len() == 7 {
                    text.push(unit("day", "days"));
                    with_days = false;
                } else {
                    if interval == 1 {
                        text.push(word("week").into());
                    }
                    if !months.is_empty() {
                        text.extend([word("in").to_string(), month_names]);
                    }
                }
            }
            "MONTHLY" | "YEARLY" => {
                let monthly = frequency == "MONTHLY";
                if months.is_empty() {
                    text.push(if monthly { unit("month", "months") } else { unit("year", "years") });
                } else {
                    if interval != 1 {
                        text.push(word(if monthly { "months" } else { "years" }).into());
                        if monthly && plural {
                            text.push(word("in").into());
                        }
                    }
                    text.push(month_names);
                }
                if monthly && workdays && month_days.is_empty() {
                    text.extend([word("on").to_string(), word("weekdays").to_string()]);
                    with_days = false;
                }
            }
            _ => return None,
        }
        let weekday = |index: usize| format::long_weekday(store, NaiveDate::from_ymd_opt(2001, 1, 1 + index as u32).unwrap_or_default());
        if with_days && !month_days.is_empty() {
            if !every.is_empty() {
                return None;
            }
            let days = month_days.iter().map(|d| nth(*d)).collect();
            text.extend([word("on the").to_string(), list(days, word("and"))]);
        } else if with_days {
            if !every.is_empty() && !workdays {
                text.extend([word("on").to_string(), list(every.iter().map(|d| weekday(*d)).collect(), "")]);
            }
            if !some.is_empty() {
                if !every.is_empty() {
                    text.push(word("and").into());
                }
                let days = some.iter().map(|(day, n)| format!("{} {}", nth(*n), weekday(*day))).collect();
                text.extend([word("on the").to_string(), list(days, word("and"))]);
            }
        }
        if !end.is_empty() {
            text.push(end);
        }
        Some(text.join(" "))
    };
    if rule.is_empty() {
        return String::new();
    }
    let text = build().unwrap_or_default();
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Month,
    Day,
    List,
}

/// What a calendar card shows now.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub mode: Mode,
    /// Without a day it stays at today, also after midnight.
    pub day: Option<NaiveDate>,
    /// The day whose events are all shown in a small window.
    pub all_of: Option<NaiveDate>,
}

/// What a tap inside of a calendar card does to it.
#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    Mode(Mode),
    Next,
    Previous,
    Today,
    /// Opens one day of a month.
    Day(NaiveDate),
    /// Shows all events of a day, or closes that window.
    All(Option<NaiveDate>),
}

impl Shown {
    pub fn start(card: &Value) -> Self {
        let mode = match card["initial_view"].as_str() {
            Some("dayGridDay") => Mode::Day,
            Some("listWeek") => Mode::List,
            // A week is not among the views that the card offers.
            _ => Mode::Month,
        };
        Self { mode, day: None, all_of: None }
    }

    pub fn turn(&mut self, turn: Turn, today: NaiveDate) {
        self.all_of = None;
        let day = self.day.unwrap_or(today);
        let new = match (turn, self.mode) {
            (Turn::All(all), _) => return self.all_of = all,
            (Turn::Mode(mode), _) => return self.mode = mode,
            (Turn::Today, _) => None,
            (Turn::Day(day), _) => {
                self.mode = Mode::Day;
                Some(day)
            }
            (Turn::Next, Mode::Month) => day.with_day(1).and_then(|d| d.checked_add_months(Months::new(1))),
            (Turn::Previous, Mode::Month) => day.with_day(1).and_then(|d| d.checked_sub_months(Months::new(1))),
            (Turn::Next, mode) => day.checked_add_days(Days::new(if mode == Mode::Day { 1 } else { 7 })),
            (Turn::Previous, mode) => day.checked_sub_days(Days::new(if mode == Mode::Day { 1 } else { 7 })),
        };
        self.day = new.filter(|d| *d != today);
    }

    /// The day for a new event, if it is not to start now.
    pub fn new_day(&self, today: NaiveDate) -> Option<NaiveDate> {
        let day = self.day.unwrap_or(today);
        match self.mode {
            Mode::Day => Some(day),
            Mode::Month if (day.year(), day.month()) != (today.year(), today.month()) => day.with_day(1),
            _ => None,
        }
    }

    /// The first day that is shown, and the number of days.
    pub fn range(&self, store: &Store, today: NaiveDate) -> (NaiveDate, usize) {
        let day = self.day.unwrap_or(today);
        match self.mode {
            Mode::Day => (day, 1),
            Mode::List => (day, 7),
            Mode::Month => {
                let first = day.with_day(1).unwrap_or(day);
                let monday = !format::sunday_first(&store.language);
                let weekday = if monday { first.weekday().num_days_from_monday() } else { first.weekday().num_days_from_sunday() };
                (first.checked_sub_days(Days::new(u64::from(weekday))).unwrap_or(first), 42)
            }
        }
    }

    pub fn title(&self, store: &Store, today: NaiveDate) -> String {
        let day = self.day.unwrap_or(today);
        match self.mode {
            Mode::Month => format!("{} {}", format::month_name(store, day), day.year()),
            Mode::Day => format::long_date(store, day),
            Mode::List => format::date_range(store, day, day.checked_add_days(Days::new(6)).unwrap_or(day)),
        }
    }
}

/// The calendars of a card.
pub fn entities(card: &Value) -> impl Iterator<Item = &str> {
    card["entities"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// Identifies a card, so that it keeps what it shows.
pub fn key(card: &Value) -> Rc<str> {
    card.to_string().into()
}

pub fn today(now: f64) -> NaiveDate {
    DateTime::from_timestamp(now as i64, 0).unwrap_or_default().with_timezone(&Local).date_naive()
}

/// The subscription for the events of some days.
pub fn feed(entity: &str, first: NaiveDate, days: usize) -> Feed {
    let midnight = |day: NaiveDate| {
        let at = day.and_time(NaiveTime::MIN);
        Local.from_local_datetime(&at).earliest().map_or_else(|| at.and_utc().to_rfc3339(), |at| at.to_rfc3339())
    };
    let last = first.checked_add_days(Days::new(days as u64)).unwrap_or(first);
    Feed::Calendar { entity: entity.into(), start: midnight(first), end: midnight(last) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn date(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    fn event(start: &str, end: &str) -> Rc<Occasion> {
        parse("calendar.a", &json!({"events": [{"summary": "A", "start": start, "end": end}]})).unwrap().remove(0)
    }

    #[test]
    fn knows_the_days_and_times_of_events() {
        let store = Store::new("de");
        let days = event("2026-12-24", "2026-12-27");
        assert_eq!(days.days(), (date(12, 24), date(12, 27)));
        assert_eq!(days.when(&store), "24. Dezember 2026 - 26. Dezember 2026");
        // The end at midnight does not count as another day.
        let evening = event("2026-12-15T20:00:00", "2026-12-16T00:00:00");
        assert!(evening.is_short());
        let night = event("2026-12-15T20:00:00", "2026-12-16T01:00:00");
        assert!(!night.is_short());
        assert_eq!(night.when(&store), "15. Dezember 2026 um 20:00 - 16. Dezember 2026 um 1:00");
        let part = |day| night.time(&store, (date(12, day), date(12, day + 1)), true);
        assert_eq!((part(15), part(16)), ("20:00 - 00:00".into(), "00:00 - 01:00".into()));
        assert_eq!(night.time(&store, night.days(), false), "20:00");
        assert_eq!(night.time(&Store::new("en"), night.days(), true), "8:00 PM - 1:00 AM");
        // An event without a length is on its day.
        assert_eq!(event("2026-12-15T00:00:00", "2026-12-15T00:00:00").days(), (date(12, 15), date(12, 16)));
        assert_eq!(parse("calendar.a", &json!({"events": null})), None);
    }

    #[test]
    fn turns_pages() {
        let (store, today) = (Store::new("de"), date(12, 23));
        let mut shown = Shown::start(&json!({}));
        assert_eq!((shown.range(&store, today), shown.title(&store, today)), ((date(11, 30), 42), "Dezember 2026".into()));
        // English weeks start with Sunday.
        assert_eq!(shown.range(&Store::new("en"), today).0, date(11, 29));
        shown.turn(Turn::Next, today);
        assert_eq!(shown.title(&store, today), "Januar 2027");
        shown.turn(Turn::Mode(Mode::Day), today);
        assert_eq!(shown.title(&store, today), "1. Januar 2027");
        shown.turn(Turn::Today, today);
        assert_eq!(shown.day, None);
        shown.turn(Turn::Mode(Mode::List), today);
        assert_eq!(shown.title(&store, today), "23.–29. Dez. 2026");
        assert_eq!(shown.title(&Store::new("en"), today), "Dec 23 – 29, 2026");
        shown.turn(Turn::Next, today);
        assert_eq!(shown.title(&store, today), "30. Dez. 2026 – 5. Jan. 2027");
        shown.turn(Turn::Previous, today);
        assert_eq!(shown.day, None);
        shown.turn(Turn::Day(date(12, 3)), today);
        assert_eq!((shown.mode, shown.range(&store, today)), (Mode::Day, (date(12, 3), 1)));
    }

    /// Texts of rrule.js 2.8.1 with the words of Home Assistant.
    #[test]
    fn describes_rules() {
        let cases = [
            ("de", "FREQ=DAILY", "Jede(n/s) Tag"),
            ("en", "FREQ=DAILY", "Every day"),
            ("de", "FREQ=DAILY;INTERVAL=3;COUNT=5", "Jede(n/s) 3 Tage für 5 Mal"),
            ("en", "FREQ=DAILY;INTERVAL=3;COUNT=5", "Every 3 days for 5 times"),
            ("de", "FREQ=WEEKLY;BYDAY=TU", "Jede(n/s) Woche am Dienstag"),
            ("en", "FREQ=WEEKLY;BYDAY=TU", "Every week on Tuesday"),
            ("de", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR;UNTIL=20270131T000000", "Jede(n/s) 2 Wochen am Montag, Mittwoch, Freitag bis 31. Januar 2027"),
            ("en", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR;UNTIL=20270131T000000", "Every 2 weeks on Monday, Wednesday, Friday until January 31, 2027"),
            ("de", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "Jede(n/s) Wochentag"),
            ("en", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "Every weekday"),
            ("de", "FREQ=MONTHLY;BYMONTHDAY=3", "Jede(n/s) Monat am 3"),
            ("en", "FREQ=MONTHLY;BYMONTHDAY=3", "Every month on the 3"),
            ("de", "FREQ=MONTHLY;BYDAY=2TU", "Jede(n/s) Monat am 2 Dienstag"),
            ("en", "FREQ=MONTHLY;BYDAY=2TU", "Every month on the 2 Tuesday"),
            ("de", "FREQ=MONTHLY;BYDAY=-1FR;INTERVAL=2", "Jede(n/s) 2 Monate am letzte(n/r) Freitag"),
            ("en", "FREQ=MONTHLY;BYDAY=-1FR;INTERVAL=2", "Every 2 months on the last Friday"),
            ("de", "FREQ=YEARLY", "Jede(n/s) Jahr"),
            ("en", "FREQ=YEARLY", "Every year"),
            ("de", "FREQ=YEARLY;BYMONTH=5;BYMONTHDAY=1,15", "Jede(n/s) Mai am 1 und 15"),
            ("en", "FREQ=YEARLY;BYMONTH=5;BYMONTHDAY=1,15", "Every May on the 1 and 15"),
            ("de", "FREQ=MONTHLY;BYMONTHDAY=-1", "Jede(n/s) Monat am letzte(n/r)"),
            ("en", "FREQ=MONTHLY;BYMONTHDAY=-1", "Every month on the last"),
            ("de", "FREQ=WEEKLY;COUNT=1", "Jede(n/s) Woche für 1 Mal"),
            ("en", "FREQ=WEEKLY;COUNT=1", "Every week for 1 time"),
        ];
        for (language, rule, text) in cases {
            assert_eq!(rule_text(&Store::new(language), rule), text, "{rule}");
        }
        assert_eq!(rule_text(&Store::new("en"), "FREQ=YEARLY;BYWEEKNO=3"), "");
    }
}
