//! The language, and how numbers, dates and times are written.
//!
//! Without settings in the profile of the user, all of it follows the language. The rules
//! follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use chrono::{NaiveDate, Weekday};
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
    pub first_weekday: Weekday,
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
        // Languages with several scripts are written as "zh-Hant", but regions rarely matter.
        let main = language.split('-').next().unwrap_or("en");
        let is = |list: &[&str]| list.contains(&main);
        let half_days = match language {
            "en-GB" | "zh-Hans" => false,
            "es-419" => true,
            _ => is(&["ar", "el", "en", "hi", "ko", "ml", "ms", "ta", "te", "ur", "zh"]),
        };
        let first_weekday = match language {
            "en-GB" | "zh-Hans" => Weekday::Mon,
            _ if is(&["ar", "fa"]) => Weekday::Sat,
            _ if is(&["af", "bn", "en", "he", "hi", "id", "is", "ja", "ko", "ml", "pt", "ta", "te", "th", "ur", "zh"]) => Weekday::Sun,
            _ => Weekday::Mon,
        };
        let (group, decimal) = match language {
            "es-419" => (",", "."),
            // A narrow space.
            _ if is(&["fr"]) => ("\u{202f}", ","),
            _ if is(&["ca", "cy", "da", "de", "el", "eo", "es", "eu", "fy", "ga", "gl", "gsw", "hr", "hy", "id", "is", "it", "ka", "lb", "mk", "nl", "nn", "pt", "ro", "sl", "sq", "sr", "tr", "vi"]) => (".", ","),
            _ if is(&["af", "bg", "cs", "et", "fi", "hu", "lt", "lv", "nb", "pl", "ru", "sk", "sv", "uk"]) => ("\u{a0}", ","),
            _ => (",", "."),
        };
        Self { language: language.into(), half_days, group, decimal, first_weekday, order: None }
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

    pub fn german(&self) -> bool {
        self.language.starts_with("de")
    }

    /// British English writes the day before the month.
    pub fn british(&self) -> bool {
        self.language == "en-GB"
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

pub fn days_into_week(day: NaiveDate, first: Weekday) -> u32 {
    use chrono::Datelike;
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
        assert_eq!(look("fa"), (false, Weekday::Sat, ",", "."));
    }

    #[test]
    fn a_profile_changes_single_settings() {
        let german = Locale::new("de");
        let profile = json!({"language": "fr", "time_format": "12", "number_format": "none", "date_format": "YMD", "first_weekday": "wednesday"});
        let own = german.with_profile(&profile);
        assert_eq!((own.half_days, own.group, own.decimal), (true, "", "."));
        assert_eq!((own.order, own.first_weekday, own.week_start().as_str()), (Some(Order::Ymd), Weekday::Wed, "wed"));
        // Only the language of this program counts.
        assert!(own.german());
        // Back to the language, or a user who never changed anything.
        for profile in [json!({"time_format": "language", "number_format": "system", "first_weekday": "language"}), Value::Null] {
            assert_eq!(own.with_profile(&profile), german);
        }
    }
}
