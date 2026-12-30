//! The language, and how numbers, dates and times are written.
//!
//! Without settings in the profile of the user, all of it follows the language. The rules
//! follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::texts;
use chrono::{Datelike, NaiveDate, Weekday};
use serde_json::Value;

/// Order of day, month and year in a date of digits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Dmy,
    Mdy,
    Ymd,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Locale {
    pub language: String,
    /// Whether a day has twice 12 hours.
    pub half_days: bool,
    /// Between groups of three digits, and before the decimals.
    pub group: &'static str,
    pub decimal: &'static str,
    /// How many digits a number has at least to be grouped.
    pub group_from: usize,
    /// Whether all digits before the last three are in groups of two, as in India.
    pub pairs: bool,
    /// The zero of the digits in numbers. The others follow it.
    pub digits: char,
    pub right_to_left: bool,
    pub minus: &'static str,
    pub first_weekday: Weekday,
    /// The file with its texts, or the English one.
    texts: &'static str,
    /// Only if it differs from that of the language.
    pub order: Option<Order>,
}

impl Default for Locale {
    fn default() -> Self {
        Self::new("en")
    }
}

impl Locale {
    /// All settings as is usual in a language.
    pub fn new(language: &str) -> Self {
        let main = language.split('-').next().unwrap_or("en");
        let is = |list: &[&str]| list.contains(&main);
        let mut out = Self {
            language: language.into(), half_days: false, group: ",", decimal: ".", group_from: 4, pairs: false, digits: '0', right_to_left: is(&["ar", "fa", "he", "ur"]), minus: "-", first_weekday: Weekday::Mon, order: None,
            texts: texts::of(language).unwrap_or(texts::english()),
        };
        if texts::of(language).is_some() {
            let find = |key| texts::find(out.texts, key).unwrap_or_default();
            (out.half_days, out.group, out.decimal, out.minus) =
                (find("half_days") == "true", find("number.group"), find("number.decimal"), find("number.minus"));
            out.group_from = find("number.from").parse().unwrap_or(4);
            out.pairs = find("number.pairs") == "true";
            out.digits = out.own_zero();
            out.first_weekday = find("first_weekday").parse().unwrap_or(Weekday::Mon);
        }
        out
    }

    /// With the settings of a profile in Home Assistant. Its language does not count, because this
    /// program has its own setting. "system" stands for the settings of a browser, which are not known here.
    pub fn with_profile(&self, profile: &Value) -> Self {
        let mut out = Self::new(&self.language);
        let setting = |key: &str| profile[key].as_str().unwrap_or("language");
        match setting("time_format") {
            "12" => out.half_days = true,
            "24" => out.half_days = false,
            _ => {}
        }
        if ["comma_decimal", "decimal_comma", "quote_decimal", "space_comma", "none"].contains(&setting("number_format")) {
            (out.group_from, out.minus, out.pairs, out.digits) = (4, "-", false, '0');
        }
        match setting("number_format") {
            "comma_decimal" => (out.group, out.decimal) = (",", "."),
            "decimal_comma" => (out.group, out.decimal) = (".", ","),
            "quote_decimal" => (out.group, out.decimal) = ("'", "."),
            "space_comma" => (out.group, out.decimal) = ("\u{202f}", ","),
            "none" => (out.group, out.decimal) = ("", "."),
            _ => {}
        }
        out.order = match setting("date_format") {
            "DMY" => Some(Order::Dmy),
            "MDY" => Some(Order::Mdy),
            "YMD" => Some(Order::Ymd),
            _ => None,
        };
        // The names are written out in English.
        if let Ok(day) = setting("first_weekday").parse() {
            out.first_weekday = day;
        }
        out
    }

    /// A text or format. What has no translation is in English.
    pub fn text(&self, key: &str) -> Option<&'static str> {
        self.own(key).or_else(|| texts::find(texts::english(), key))
    }

    /// The same without the English one.
    pub fn own(&self, key: &str) -> Option<&'static str> {
        texts::find(self.texts, key)
    }

    /// Icons that point to what comes next, and to what was before.
    pub fn forth(&self) -> &'static str {
        if self.right_to_left { "mdi:chevron-left" } else { "mdi:chevron-right" }
    }

    pub fn back(&self) -> &'static str {
        if self.right_to_left { "mdi:chevron-right" } else { "mdi:chevron-left" }
    }

    /// A value that is written from left to right, also on a page that is not.
    pub fn isolated(&self, text: String) -> String {
        if self.right_to_left && !text.is_empty() { format!("{}{text}", crate::mirror::ALL_LEFT_TO_RIGHT) } else { text }
    }

    /// The same, unless there are words that are written from right to left.
    pub fn isolated_value(&self, text: String) -> String {
        if crate::mirror::has_own_letters(&text) { text } else { self.isolated(text) }
    }

    fn own_zero(&self) -> char {
        self.own("digits").and_then(|d| d.chars().next()).unwrap_or('0')
    }

    /// Digits of a date or time, which are always those of the language.
    pub fn in_digits(&self, text: String) -> String {
        with_digits(text, self.own_zero())
    }

    /// Year, month and day in the calendar of the language.
    pub fn date(&self, day: NaiveDate) -> (i32, u32, u32) {
        if self.own("calendar") == Some("persian") {
            return persian(day);
        }
        let shift = self.own("year.shift").and_then(|y| y.parse().ok()).unwrap_or(0);
        (day.year() + shift, day.month(), day.day())
    }

    /// The text for a number of things.
    pub fn counted(&self, key: &str, count: u64) -> Option<&'static str> {
        texts::counted(self.texts, key, count).or_else(|| texts::counted(texts::english(), key, count))
    }

    /// Days since the start of the week.
    pub fn days_into_week(&self, day: NaiveDate) -> u32 {
        days_into_week(day, self.first_weekday)
    }

    /// The first day of the week as Home Assistant expects it, such as "mon".
    pub fn week_start(&self) -> String {
        self.first_weekday.to_string().to_lowercase()
    }
}

/// The calendar of Iran, whose years start in spring. The leap years are those of ICU.
fn persian(day: NaiveDate) -> (i32, u32, u32) {
    // Days since the start of the first year.
    let days = day.num_days_from_ce() - 226_895;
    let year = 1 + (33 * days + 3).div_euclid(12_053);
    let left = (days - 365 * (year - 1) - (8 * year + 21).div_euclid(33)) as u32;
    // The first six months have 31 days, the others 30.
    let month = if left < 186 { left / 31 } else { 6 + (left - 186) / 30 };
    (year, month + 1, left - 30 * month - month.min(6) + 1)
}

pub fn with_digits(text: String, zero: char) -> String {
    if zero == '0' {
        return text;
    }
    let digit = |c: char| c.to_digit(10).and_then(|d| char::from_u32(zero as u32 + d)).unwrap_or(c);
    text.chars().map(digit).collect()
}

pub fn days_into_week(day: NaiveDate, first: Weekday) -> u32 {
    day.weekday().days_since(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_language_has_its_settings() {
        let look = |language: &str| {
            let l = Locale::new(language);
            (l.half_days, l.first_weekday, l.group, l.decimal)
        };
        assert_eq!(look("en"), (true, Weekday::Sun, ",", "."));
        assert_eq!(look("en-GB"), (false, Weekday::Mon, ",", "."));
        assert_eq!(look("de"), (false, Weekday::Mon, ".", ","));
        assert_eq!(look("pt-BR"), (false, Weekday::Sun, ".", ","));
        assert_eq!(look("fr"), (false, Weekday::Mon, "\u{202f}", ","));
        assert_eq!(look("ja"), (false, Weekday::Sun, ",", "."));
        assert_eq!(look("ko"), (true, Weekday::Sun, ",", "."));
        assert_eq!(look("fa"), (false, Weekday::Sat, "٬", "٫"));
        assert_eq!(look("ar"), (true, Weekday::Sat, ",", "."));
    }

    /// The dates of `Intl.DateTimeFormat`.
    #[test]
    fn a_language_has_its_calendar() {
        let date = |language, y, m, d| Locale::new(language).date(NaiveDate::from_ymd_opt(y, m, d).unwrap());
        assert_eq!((date("en", 2026, 12, 30), date("th", 2026, 12, 30)), ((2026, 12, 30), (2569, 12, 30)));
        assert_eq!((date("fa", 2026, 12, 30), date("fa", 2026, 3, 21), date("fa", 2025, 3, 20)), ((1405, 10, 9), (1405, 1, 1), (1403, 12, 30)));
        assert_eq!((date("fa", 2026, 9, 22), date("fa", 2026, 9, 23), date("fa", 2027, 3, 20)), ((1405, 6, 31), (1405, 7, 1), (1405, 12, 29)));
    }

    #[test]
    fn a_profile_changes_single_settings() {
        let german = Locale::new("de");
        let profile = json!({"language": "fr", "time_format": "12", "number_format": "none", "date_format": "YMD", "first_weekday": "wednesday"});
        let own = german.with_profile(&profile);
        assert_eq!((own.half_days, own.group, own.decimal), (true, "", "."));
        assert_eq!((own.order, own.first_weekday, own.week_start().as_str()), (Some(Order::Ymd), Weekday::Wed, "wed"));
        // Only the language of this program counts.
        assert_eq!(own.text("cancel"), Some("Abbrechen"));
        // Back to the language, or a user who never changed anything.
        for profile in [json!({"time_format": "language", "number_format": "system", "first_weekday": "language"}), Value::Null] {
            assert_eq!(own.with_profile(&profile), german);
        }
    }
}
