//! Ticks and labels of a time axis, by the rules of Apache ECharts.

use crate::canvas::text_width;
use crate::format;
use crate::store::Store;
use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use crate::zones::Local;

pub const FONT: f32 = 12.0;
const MINUTE: f64 = 60.0;
const HOUR: f64 = 3600.0;
pub const DAY: f64 = 86400.0;
/// Space that a label keeps free on both sides.
pub const MARGIN: f32 = 3.0;

#[derive(Debug, Clone)]
pub struct Tick {
    pub at: f64,
    pub text: String,
    pub bold: bool,
    /// Higher for the start of a month between days, and so on.
    level: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
}

const UNITS: [Unit; 6] = [Unit::Year, Unit::Month, Unit::Day, Unit::Hour, Unit::Minute, Unit::Second];

fn local(at: f64) -> NaiveDateTime {
    DateTime::from_timestamp(at.floor() as i64, 0).unwrap_or_default().with_timezone(&Local).naive_local()
}

fn timestamp(at: NaiveDateTime) -> f64 {
    // An hour that is skipped when the clocks change is taken as the next one.
    let found = Local.from_local_datetime(&at).earliest();
    let found = found.or_else(|| Local.from_local_datetime(&(at + Duration::hours(1))).earliest());
    found.map_or(0.0, |t| t.timestamp() as f64)
}

/// The start of the year, month, day and so on.
fn round(at: NaiveDateTime, unit: Unit) -> NaiveDateTime {
    let day = at.date();
    let first = |month| NaiveDate::from_ymd_opt(at.year(), month, 1).unwrap_or(day);
    let (day, hour, minute, second) = match unit {
        Unit::Year => (first(1), 0, 0, 0),
        Unit::Month => (first(at.month()), 0, 0, 0),
        Unit::Day => (day, 0, 0, 0),
        Unit::Hour => (day, at.hour(), 0, 0),
        Unit::Minute => (day, at.hour(), at.minute(), 0),
        Unit::Second => (day, at.hour(), at.minute(), at.second()),
    };
    day.and_hms_opt(hour, minute, second).unwrap_or(at)
}

fn advance(at: NaiveDateTime, unit: Unit, count: u32) -> NaiveDateTime {
    let n = i64::from(count);
    match unit {
        Unit::Year => at.checked_add_months(Months::new(12 * count)).unwrap_or(at),
        Unit::Month => at.checked_add_months(Months::new(count)).unwrap_or(at),
        Unit::Day => at + Duration::days(n),
        Unit::Hour => at + Duration::hours(n),
        Unit::Minute => at + Duration::minutes(n),
        Unit::Second => at + Duration::seconds(n),
    }
}

/// How many units are between two ticks for a wanted distance in seconds.
fn interval(unit: Unit, wanted: f64) -> u32 {
    let pick = |value: f64, steps: &[(f64, u32)]| steps.iter().find(|s| value > s.0).map_or(1, |s| s.1);
    let small = [(30.0, 30), (20.0, 20), (15.0, 15), (10.0, 10), (5.0, 5), (2.0, 2)];
    match unit {
        Unit::Year => (wanted / DAY / 365.0).round().max(1.0) as u32,
        Unit::Month => pick(wanted / DAY / 30.0, &[(6.0, 6), (3.0, 3), (2.0, 2)]),
        Unit::Day => pick(wanted / DAY, &[(16.0, 16), (7.5, 7), (3.5, 4), (1.5, 2)]),
        Unit::Hour => pick(wanted / HOUR, &[(12.0, 12), (6.0, 6), (3.5, 4), (2.0, 2)]),
        Unit::Minute => pick(wanted / MINUTE, &small),
        Unit::Second => pick(wanted, &small),
    }
}

/// The smallest unit that gets ticks. In between, ticks are only limited by
/// their number.
fn lowest(wanted: f64) -> Option<Unit> {
    let units = [
        (1.0, Some(Unit::Second)),
        (MINUTE, Some(Unit::Minute)),
        (HOUR, Some(Unit::Hour)),
        (6.0 * HOUR, None),
        (12.0 * HOUR, None),
        (1.2 * DAY, Some(Unit::Day)),
        (3.5 * DAY, None),
        (7.0 * DAY, None),
        (31.0 * DAY, Some(Unit::Month)),
        (95.0 * DAY, None),
        (380.0 * DAY / 2.0, None),
        (380.0 * DAY, Some(Unit::Year)),
    ];
    let index = units.iter().position(|u| u.0 >= wanted).unwrap_or(units.len() - 1);
    units[index.saturating_sub(1)].1
}

/// Times with their level.
fn times(start: f64, end: f64, least: f64, parts: f64) -> Vec<(f64, usize)> {
    let span = end - start;
    if span <= 0.0 {
        return vec![];
    }
    let wanted = (span / parts).max(least);
    let target = span / wanted;
    let bottom = lowest(wanted);
    let inside = |at: f64| at >= start && at <= end;
    let mut levels: Vec<Vec<f64>> = vec![];
    let mut count = 0;
    for (index, unit) in UNITS.into_iter().enumerate() {
        if round(local(start), unit) == round(local(end), unit) {
            continue;
        }
        let borders = match levels.last() {
            Some(last) if !last.is_empty() => last.clone(),
            _ => vec![timestamp(round(local(start), UNITS[index.saturating_sub(1)])), end],
        };
        let step = interval(unit, wanted);
        let mut ticks = vec![];
        for pair in borders.windows(2) {
            if pair[0] == pair[1] || pair[1] < start || pair[0] > end {
                continue;
            }
            let mut date = local(pair[0]);
            let mut at = pair[0];
            while at < pair[1] && at <= end && ticks.len() < 3000 {
                ticks.push(at);
                date = advance(date, unit, step);
                at = timestamp(date);
            }
            ticks.push(at);
        }
        ticks.sort_by(f64::total_cmp);
        ticks.dedup();
        let before = count;
        count += ticks.iter().filter(|t| inside(**t)).count();
        if count as f64 > target * 1.5 && before as f64 > target / 1.5 {
            break;
        }
        levels.push(ticks);
        if count as f64 > target || bottom == Some(unit) {
            break;
        }
    }
    let levels: Vec<Vec<f64>> =
        levels.into_iter().map(|l| l.into_iter().filter(|t| inside(*t)).collect::<Vec<_>>()).filter(|l| !l.is_empty()).collect();
    let mut out: Vec<(f64, usize)> = vec![];
    for (index, level) in levels.iter().enumerate() {
        for at in level {
            if !out.iter().any(|o| o.0 == *at) {
                out.push((*at, levels.len() - 1 - index));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Ticks between two times. The kind of label depends on `days`, the time that
/// the chart shows, and their distance on `whole`, what it covers without zooming.
pub fn ticks(store: &Store, start: f64, end: f64, days: f64, whole: f64) -> Vec<Tick> {
    parted_ticks(store, start, end, days, whole, "", 6.0)
}

/// The same with a wanted number of parts. With the period `month` or `year`, only these get a label.
pub fn parted_ticks(store: &Store, start: f64, end: f64, days: f64, whole: f64, period: &str, parts: f64) -> Vec<Tick> {
    let months = period == "month";
    let least = if period == "year" { 365.0 * DAY } else if months || whole >= 89.0 { 28.0 * DAY } else if whole > 2.0 { DAY } else { 0.0 };
    times(start, end, least, parts)
        .into_iter()
        .filter_map(|(at, level)| {
            let time = DateTime::from_timestamp(at as i64, 0)?.with_timezone(&Local);
            let (text, bold) = if period == "year" {
                (format::year(store, time.date_naive()), false)
            } else if months || days > 88.0 {
                let first = time.month() == 1;
                (format::month(store, time.date_naive(), first), first)
            } else if days > 7.0 {
                (format::short_date(store, &time), time.day() == 1)
            } else if days > 2.0 {
                (format::weekday(store, time.weekday()), false)
            } else if (1.0..5.0).contains(&(days * DAY / MINUTE).floor()) {
                (format::time_with_seconds(store, &time), false)
            } else if time.hour() == 0 && time.minute() == 0 && time.second() == 0 {
                (format::short_date(store, &time), true)
            } else {
                (format::time(store, &time), false)
            };
            Some(Tick { at, text, bold, level })
        })
        .collect()
}

/// The ticks whose labels have enough room, with the position of the middle.
///
/// ECharts looks for them twice, before and after it makes room for the last label (`full`
/// and `x`). At first those of a higher level win, but then all those that lost before.
pub fn visible<'t>(ticks: &'t [Tick], window: (f64, f64), full: impl Fn(f64) -> f32, x: impl Fn(f64) -> f32) -> Vec<(&'t Tick, f32)> {
    let first: Vec<f64> = pass(ticks, window, &[], full).iter().map(|t| t.0.at).collect();
    pass(ticks, window, &first, x)
}

fn pass<'t>(ticks: &'t [Tick], (start, end): (f64, f64), seen: &[f64], x: impl Fn(f64) -> f32) -> Vec<(&'t Tick, f32)> {
    let half = |t: &Tick| text_width(&t.text, FONT, t.bold) / 2.0 + MARGIN;
    let apart = |a: &Tick, b: &Tick| (x(a.at) - x(b.at)).abs() >= half(a) + half(b);
    let mut from = 0;
    let mut to = ticks.len();
    // Labels right at the ends give way to their neighbours.
    if ticks.len() > 1 {
        from += usize::from(ticks[0].at == start && !apart(&ticks[0], &ticks[1]));
        to -= usize::from(ticks[to - 1].at == end && !apart(&ticks[to - 2], &ticks[to - 1]));
    }
    let mut order: Vec<&Tick> = ticks[from.min(to)..to].iter().collect();
    order.sort_by_key(|t| (seen.contains(&t.at), std::cmp::Reverse(t.level)));
    let mut out: Vec<(&Tick, f32)> = vec![];
    for tick in order {
        if out.iter().all(|(other, _)| apart(tick, other)) {
            out.push((tick, x(tick.at)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(month: u32, day: u32, hour: u32) -> f64 {
        timestamp(NaiveDate::from_ymd_opt(2026, month, day).unwrap().and_hms_opt(hour, 10, 0).unwrap())
    }

    fn texts(start: f64, end: f64) -> Vec<String> {
        let store = Store::new("en");
        ticks(&store, start, end, (end - start) / DAY, (end - start) / DAY).into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn a_day_is_labelled_every_four_hours() {
        let store = Store::new("en");
        let list = ticks(&store, at(12, 22, 13), at(12, 23, 13), 1.0, 1.0);
        assert_eq!(list.len(), 6);
        assert_eq!((list[2].text.as_str(), list[2].bold), ("Dec 23", true));
    }

    #[test]
    fn days_start_again_with_each_month() {
        // The same as ECharts 6.1.0 for this range.
        assert_eq!(
            texts(at(11, 23, 18), at(12, 23, 19)),
            ["Nov 25", "Nov 29", "Dec 1", "Dec 3", "Dec 5", "Dec 9", "Dec 13", "Dec 17", "Dec 21"]
        );
        assert_eq!(texts(at(9, 14, 0), at(12, 23, 0)), ["October", "November", "December"]);
    }

    #[test]
    fn years_have_their_own_labels() {
        let store = Store::new("en");
        let start = timestamp(NaiveDate::from_ymd_opt(2022, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap());
        let labels = |period| -> Vec<String> { parted_ticks(&store, start, at(12, 1, 0), 1800.0, 1800.0, period, 6.0).into_iter().map(|t| t.text).collect() };
        assert_eq!(labels("year"), ["2022", "2023", "2024", "2025", "2026"]);
        assert!(labels("month").len() >= 5 && labels("month")[0].ends_with("2022"));
    }

    #[test]
    fn a_part_of_a_month_has_fewer_hours() {
        let store = Store::new("en");
        let (start, end) = (at(12, 10, 0), at(12, 11, 12));
        let texts = |whole| -> Vec<String> { ticks(&store, start, end, 1.5, whole).into_iter().map(|t| t.text).collect() };
        assert_eq!(texts(30.0), ["12:00 PM", "Dec 11", "12:00 PM"]);
        assert!(texts(1.5).len() > 3);
    }

    #[test]
    fn labels_do_not_overlap() {
        let store = Store::new("de");
        let (start, end) = (at(11, 23, 18), at(12, 23, 19));
        let list = ticks(&store, start, end, 30.0, 30.0);
        let x = |t: f64| ((t - start) / (end - start)) as f32 * 326.0;
        let mut shown: Vec<_> = visible(&list, (start, end), x, x).into_iter().collect();
        shown.sort_by(|a, b| a.1.total_cmp(&b.1));
        let shown: Vec<_> = shown.iter().map(|t| t.0.text.as_str()).collect();
        assert_eq!(shown, ["29. Nov.", "5. Dez.", "13. Dez.", "21. Dez."]);
    }

    /// Both are what the frontend shows in a chart of this width.
    #[test]
    fn labels_that_lost_at_first_win() {
        let store = Store::new("de");
        let shown = |start: f64, end: f64, width: f32| {
            let list = ticks(&store, start, end, (end - start) / DAY, (end - start) / DAY);
            let x = |t: f64| ((t - start) / (end - start)) as f32 * width;
            let mut shown: Vec<_> = visible(&list, (start, end), x, x).into_iter().map(|t| (t.0.at, t.0.text.clone())).collect();
            shown.sort_by(|a, b| a.0.total_cmp(&b.0));
            shown.into_iter().map(|t| t.1).collect::<Vec<_>>()
        };
        let end = at(12, 25, 19);
        assert_eq!(shown(end - 20.0 * DAY, end, 431.0), ["7. Dez.", "11. Dez.", "15. Dez.", "19. Dez.", "23. Dez."]);
        let end = at(12, 25, 19) + 22.0 * MINUTE + 11.0;
        assert_eq!(shown(end - 180.0, end, 440.0), ["19:29:40", "19:30:20", "19:31:20", "19:32:00"]);
    }
}
