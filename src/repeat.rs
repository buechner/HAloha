//! The rule by which an event repeats, as the window to change an event shows it.
//!
//! Behaviour follows the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::calendar::rule_text;
use crate::day_picker::number;
use crate::energy::month_start;
use crate::store::Store;
use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime};

const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Frequency {
    None,
    Yearly,
    Monthly,
    Weekly,
    Daily,
    /// Something that the window cannot show, such as every hour.
    Other,
}

pub const FREQUENCIES: [Frequency; 5] = [Frequency::None, Frequency::Yearly, Frequency::Monthly, Frequency::Weekly, Frequency::Daily];

/// The day of a month on which an event repeats, seen from its first day.
#[derive(Debug, Clone, PartialEq)]
pub enum Monthly {
    /// Such as the 16th.
    Day,
    /// Such as the third Wednesday.
    Weekday,
    LastWeekday,
    LastDay,
    /// Another part of the rule, which does not fit to the first day.
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ends {
    Never,
    /// The number of times, as it is typed.
    After(String),
    On(NaiveDate),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Repeat {
    pub frequency: Frequency,
    /// As it is typed.
    pub interval: String,
    /// From Monday on.
    pub weekdays: [bool; 7],
    pub monthly: Monthly,
    pub ends: Ends,
}

fn only(day: NaiveDate) -> [bool; 7] {
    std::array::from_fn(|i| i == day.weekday().num_days_from_monday() as usize)
}

impl Monthly {
    /// What can be chosen for an event that starts on this day.
    pub fn choices(start: NaiveDate) -> Vec<Self> {
        let is_last = (start + Days::new(7)).month() != start.month();
        let mut all = vec![Self::Day];
        if !is_last || start.day() <= 28 {
            all.push(Self::Weekday);
        }
        if is_last {
            all.push(Self::LastWeekday);
        }
        if start + Days::new(1) == month_start(start, 1) {
            all.push(Self::LastDay);
        }
        all
    }

    fn part(&self, start: NaiveDate) -> String {
        let weekday = DAYS[start.weekday().num_days_from_monday() as usize];
        match self {
            Self::Day => format!("BYMONTHDAY={}", start.day()),
            Self::Weekday => format!("BYDAY=+{}{weekday}", (start.day() - 1) / 7 + 1),
            Self::LastWeekday => format!("BYDAY=-1{weekday}"),
            Self::LastDay => "BYMONTHDAY=-1".into(),
            Self::Other(part) => part.clone(),
        }
    }

    pub fn label(&self, store: &Store, interval: u32, start: NaiveDate) -> String {
        rule_text(store, &format!("FREQ=MONTHLY;INTERVAL={interval};{}", self.part(start)))
    }
}

impl Repeat {
    pub fn parse(rule: &str, start: NaiveDate) -> Self {
        let mut repeat = Self {
            frequency: if rule.is_empty() { Frequency::None } else { Frequency::Other },
            interval: "1".into(),
            weekdays: [false; 7],
            monthly: Monthly::Day,
            ends: Ends::Never,
        };
        let mut days = "";
        for (key, value) in rule.split(';').filter_map(|part| part.split_once('=')) {
            match key {
                "FREQ" => {
                    repeat.frequency = match value {
                        "YEARLY" => Frequency::Yearly,
                        "MONTHLY" => Frequency::Monthly,
                        "WEEKLY" => Frequency::Weekly,
                        "DAILY" => Frequency::Daily,
                        _ => Frequency::Other,
                    }
                }
                "INTERVAL" => repeat.interval = value.into(),
                "COUNT" => repeat.ends = Ends::After(value.into()),
                "UNTIL" => {
                    if let Some(day) = value.get(..8).and_then(|day| NaiveDate::parse_from_str(day, "%Y%m%d").ok()) {
                        repeat.ends = Ends::On(day);
                    }
                }
                "BYDAY" => days = value,
                "BYMONTHDAY" => {
                    let part = format!("BYMONTHDAY={}", value.split(',').next().unwrap_or(value));
                    repeat.monthly = Self::known(part, start);
                }
                _ => {}
            }
        }
        if repeat.frequency == Frequency::Monthly && !days.is_empty() && !days.contains(',') {
            let days = if days.starts_with(|c: char| c.is_ascii_digit()) { format!("+{days}") } else { days.into() };
            repeat.monthly = Self::known(format!("BYDAY={days}"), start);
        }
        if repeat.frequency == Frequency::Weekly {
            repeat.weekdays = std::array::from_fn(|i| days.split(',').any(|day| day == DAYS[i]));
        }
        if !repeat.weekdays.contains(&true) {
            repeat.weekdays = only(start);
        }
        repeat
    }

    fn known(part: String, start: NaiveDate) -> Monthly {
        Monthly::choices(start).into_iter().find(|choice| choice.part(start) == part).unwrap_or(Monthly::Other(part))
    }

    pub fn every(&self) -> u32 {
        number(&self.interval).max(1)
    }

    pub fn choose(&mut self, frequency: Frequency, start: NaiveDate) {
        self.frequency = frequency;
        if matches!(frequency, Frequency::None | Frequency::Yearly) {
            self.interval = "1".into();
        }
        if frequency == Frequency::None {
            self.ends = Ends::Never;
        }
        if frequency != Frequency::Weekly {
            self.weekdays = only(start);
        }
    }

    /// The usual number of times.
    fn times(&self) -> u32 {
        match self.frequency {
            Frequency::Yearly => 5,
            Frequency::Monthly => 12,
            Frequency::Weekly => 13,
            _ => 30,
        }
    }

    /// `kind` is the place in the list: never, after some times, or on a day.
    pub fn end(&mut self, kind: usize, today: NaiveDate) {
        let times = self.times();
        self.ends = match (kind, &self.ends) {
            (1, Ends::After(_)) | (2, Ends::On(_)) => return,
            (1, _) => Ends::After(times.to_string()),
            (2, _) => Ends::On(match self.frequency {
                Frequency::Yearly => today + Months::new(12 * times),
                Frequency::Monthly => today + Months::new(times),
                Frequency::Weekly => today + Days::new(7 * u64::from(times)),
                _ => today + Days::new(times.into()),
            }),
            _ => Ends::Never,
        };
    }

    /// The event starts on another day now.
    pub fn follow(&mut self, start: NaiveDate) {
        if self.weekdays.iter().filter(|on| **on).count() <= 1 {
            self.weekdays = only(start);
        }
        // The last Friday may also be the fourth one, and the other way round.
        let choices = Monthly::choices(start);
        if !matches!(self.monthly, Monthly::Other(_)) && !choices.contains(&self.monthly) {
            self.monthly = match self.monthly {
                Monthly::Weekday => Monthly::LastWeekday,
                Monthly::LastWeekday => Monthly::Weekday,
                _ => Monthly::Day,
            };
        }
    }

    /// The rule, or nothing if the event does not repeat.
    pub fn rule(&self, start: NaiveDateTime, all_day: bool) -> String {
        let name = match self.frequency {
            Frequency::None | Frequency::Other => return String::new(),
            Frequency::Yearly => "YEARLY",
            Frequency::Monthly => "MONTHLY",
            Frequency::Weekly => "WEEKLY",
            Frequency::Daily => "DAILY",
        };
        let mut parts = vec![format!("FREQ={name}")];
        if self.every() > 1 {
            parts.push(format!("INTERVAL={}", self.every()));
        }
        if let Ends::After(count) = &self.ends {
            parts.push(format!("COUNT={}", number(count)));
        }
        let days: Vec<&str> = DAYS.into_iter().zip(self.weekdays).filter(|(_, on)| *on).map(|(day, _)| day).collect();
        match self.frequency {
            Frequency::Weekly if !days.is_empty() => parts.push(format!("BYDAY={}", days.join(","))),
            // The day of the month is that of the first event.
            Frequency::Monthly if self.monthly != Monthly::Day => parts.push(self.monthly.part(start.date())),
            _ => {}
        }
        if let Ends::On(day) = self.ends {
            let at = day.and_time(start.time());
            parts.push(format!("UNTIL={}", at.format(if all_day { "%Y%m%d" } else { "%Y%m%dT%H%M%S" })));
        }
        parts.join(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    #[test]
    fn reads_and_writes_rules() {
        let start = date(12, 16).and_hms_opt(10, 30, 0).unwrap();
        for rule in [
            "",
            "FREQ=YEARLY",
            "FREQ=DAILY;INTERVAL=3;COUNT=5",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;UNTIL=20270131T103000",
            "FREQ=MONTHLY;BYDAY=+3WE",
            "FREQ=MONTHLY;COUNT=2;BYMONTHDAY=-1",
        ] {
            assert_eq!(Repeat::parse(rule, start.date()).rule(start, false), rule);
        }
        let until = Repeat::parse("FREQ=DAILY;UNTIL=20270131T103000", start.date());
        assert_eq!(until.rule(start, true), "FREQ=DAILY;UNTIL=20270131");
        assert_eq!(Repeat::parse("FREQ=MONTHLY;BYDAY=3WE", start.date()).monthly, Monthly::Weekday);
        assert_eq!(Repeat::parse("FREQ=HOURLY", start.date()).frequency, Frequency::Other);
    }

    #[test]
    fn offers_days_of_the_month() {
        use Monthly::*;
        assert_eq!(Monthly::choices(date(12, 16)), [Day, Weekday]);
        assert_eq!(Monthly::choices(date(12, 28)), [Day, Weekday, LastWeekday]);
        assert_eq!(Monthly::choices(date(12, 31)), [Day, LastWeekday, LastDay]);
        let store = Store::new("en");
        assert_eq!(Weekday.label(&store, 1, date(12, 16)), "Every month on the 3 Wednesday");
        assert_eq!(LastDay.label(&store, 2, date(12, 31)), "Every 2 months on the last");
    }

    #[test]
    fn follows_the_first_day() {
        let start = date(12, 28);
        let mut repeat = Repeat::parse("", start);
        repeat.choose(Frequency::Weekly, start);
        repeat.follow(date(12, 29));
        assert_eq!(repeat.weekdays, only(date(12, 29)));
        repeat.weekdays[4] = true;
        repeat.follow(date(12, 30));
        assert!(repeat.weekdays[1] && repeat.weekdays[4] && !repeat.weekdays[2]);
        repeat.choose(Frequency::Monthly, start);
        repeat.monthly = Monthly::LastWeekday;
        repeat.follow(date(12, 16));
        assert_eq!(repeat.monthly, Monthly::Weekday);
        // The usual ends.
        repeat.end(2, date(12, 24));
        assert_eq!(repeat.ends, Ends::On(NaiveDate::from_ymd_opt(2027, 12, 24).unwrap()));
        repeat.end(1, date(12, 24));
        assert_eq!(repeat.ends, Ends::After("12".into()));
    }
}
