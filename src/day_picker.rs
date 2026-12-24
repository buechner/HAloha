//! The parts of a form for dates and times: the calendar where a day is chosen, and the typed time.
//!
//! Behaviour follows the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::energy::month_start;
use crate::format;
use crate::store::Store;
use crate::{FormDay, PickerButton, PickerView};
use chrono::{Datelike, Days, NaiveDate, NaiveTime, Timelike};

/// A time of day as it is typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TypedTime {
    pub hour: String,
    pub minute: String,
    /// Only with 12 hours.
    pub afternoon: bool,
}

/// The digits of a text as a number.
pub fn number(text: &str) -> u32 {
    text.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)
}

impl TypedTime {
    pub fn new(store: &Store, time: NaiveTime) -> Self {
        let (afternoon, hour) = time.hour12();
        let hour = if format::is_german(store) { time.hour() } else { hour };
        Self { hour: hour.to_string(), minute: format!("{:02}", time.minute()), afternoon }
    }

    pub fn is_empty(&self) -> bool {
        self.hour.is_empty() && self.minute.is_empty()
    }

    pub fn time(&self, store: &Store) -> NaiveTime {
        let mut hour = number(&self.hour);
        if !format::is_german(store) && hour <= 12 {
            hour = hour % 12 + if self.afternoon { 12 } else { 0 };
        }
        NaiveTime::from_hms_opt(hour.min(23), number(&self.minute).min(59), 0).unwrap_or_default()
    }

    /// Before or after noon, or nothing with 24 hours.
    pub fn half(&self, store: &Store) -> &'static str {
        if format::is_german(store) { "" } else if self.afternoon { "PM" } else { "AM" }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayPicker {
    month: NaiveDate,
    day: Option<NaiveDate>,
    /// Earlier days cannot be chosen.
    least: Option<NaiveDate>,
    /// Whether it can also be left without a day.
    clears: bool,
}

/// What a button of the calendar leads to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Stay,
    Cancel,
    Clear,
    Day(NaiveDate),
}

impl DayPicker {
    pub fn open(day: Option<NaiveDate>, today: NaiveDate, least: Option<NaiveDate>, clears: bool) -> Self {
        Self { month: month_start(day.unwrap_or(today), 0), day, least, clears }
    }

    fn allows(&self, day: NaiveDate) -> bool {
        self.least.is_none_or(|least| day >= least)
    }

    /// The day at the upper left.
    fn first(&self, store: &Store) -> NaiveDate {
        self.month - Days::new(format::weekday_index(store, self.month))
    }

    pub fn press(&mut self, store: &Store, button: PickerButton, index: usize, today: NaiveDate) -> Pick {
        match button {
            PickerButton::Cancel => return Pick::Cancel,
            PickerButton::Clear => return Pick::Clear,
            PickerButton::Choose => return self.day.map_or(Pick::Cancel, Pick::Day),
            PickerButton::Previous => self.month = month_start(self.month, -1),
            PickerButton::Next => self.month = month_start(self.month, 1),
            PickerButton::Today => {
                self.month = month_start(today, 0);
                self.day = Some(today).filter(|d| self.allows(*d)).or(self.day);
            }
            PickerButton::Day => {
                let day = self.first(store) + Days::new(index as u64);
                self.day = Some(day).filter(|d| d.month() == self.month.month() && self.allows(*d)).or(self.day);
            }
        }
        Pick::Stay
    }

    pub fn view(&self, store: &Store) -> PickerView {
        PickerView {
            open: true,
            picked: self.day.map_or_else(|| format::text(store, "task.pick").into(), |day| format::medium_date(store, day)).into(),
            year: self.day.map(|d| d.year().to_string()).unwrap_or_default().into(),
            month: format!("{} {}", format::month_name(store, self.month), self.month.year()).into(),
            clears: self.clears,
        }
    }

    /// The first letters of the weekdays, and then the days of the month.
    pub fn days(&self, store: &Store, today: NaiveDate) -> Vec<FormDay> {
        let first = self.first(store);
        let cell = |index| first + Days::new(index);
        let names = (0..7).map(|i| format::weekday(store, cell(i).weekday()).chars().take(1).collect::<String>());
        let names = names.map(|name| FormDay { text: name.into(), ..Default::default() });
        let days = (0..42).map(|i| {
            let day = cell(i);
            if day.month() != self.month.month() {
                return FormDay::default();
            }
            FormDay { text: day.day().to_string().into(), today: day == today, chosen: self.day == Some(day), off: !self.allows(day) }
        });
        names.chain(days).collect()
    }
}
