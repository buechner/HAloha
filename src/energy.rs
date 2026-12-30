//! What the energy cards share: the selected period, and the energy of it.
//!
//! The rules for periods and for the way of the energy through the house follow
//! the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::locale::days_into_week;
use crate::format;
use crate::store::{Feed, Store};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, TimeZone, Timelike, Weekday};
use crate::zones::Local;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Where the statistic of a meter can be in a source.
pub(crate) const METERS: [&str; 6] =
    ["stat_energy_from", "stat_energy_to", "stat_energy_from_grid", "stat_energy_from_solar", "stat_energy_to_home", "stat_energy_to_grid"];

/// Where the sensors for the power of a battery are that knows its ways.
pub(crate) const RATES: [&str; 4] = ["stat_rate_from_grid", "stat_rate_from_solar", "stat_rate_to_home", "stat_rate_to_grid"];

/// Whole days, with the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub first: NaiveDate,
    pub last: NaiveDate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Hour,
    Day,
    Month,
}

impl Period {
    pub fn name(self) -> &'static str {
        match self {
            Period::Hour => "hour",
            Period::Day => "day",
            Period::Month => "month",
        }
    }
}

/// What a range is in the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Day,
    Month,
    Quarter,
    Year,
    TwelveMonths,
    Months,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Today,
    Yesterday,
    Week,
    Month,
    Quarter,
    Year,
    Last7,
    Last30,
    Last365,
    Last12Months,
}

pub const PRESETS: [(Preset, &str); 10] = [
    (Preset::Today, "today"),
    (Preset::Yesterday, "energy.yesterday"),
    (Preset::Week, "energy.this_week"),
    (Preset::Month, "energy.this_month"),
    (Preset::Quarter, "energy.this_quarter"),
    (Preset::Year, "energy.this_year"),
    (Preset::Last7, "energy.last_7"),
    (Preset::Last30, "energy.last_30"),
    (Preset::Last365, "energy.last_365"),
    (Preset::Last12Months, "energy.last_12_months"),
];

fn add(day: NaiveDate, days: i64) -> NaiveDate {
    let count = Days::new(days.unsigned_abs());
    if days < 0 { day.checked_sub_days(count) } else { day.checked_add_days(count) }.unwrap_or(day)
}

/// The first day of a month that is so many months away.
pub fn month_start(day: NaiveDate, months: i32) -> NaiveDate {
    let first = day.with_day(1).unwrap_or(day);
    let count = Months::new(months.unsigned_abs());
    if months < 0 { first.checked_sub_months(count) } else { first.checked_add_months(count) }.unwrap_or(first)
}

fn month_end(day: NaiveDate) -> NaiveDate {
    add(month_start(day, 1), -1)
}

pub fn midnight(day: NaiveDate) -> DateTime<Local> {
    let at = day.and_time(NaiveTime::MIN);
    // Some places have no midnight when summer time begins.
    let later = || Local.from_local_datetime(&(at + chrono::Duration::hours(1))).earliest();
    Local.from_local_datetime(&at).earliest().or_else(later).unwrap_or_else(|| at.and_utc().with_timezone(&Local))
}

/// The period that another one is compared with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Versus {
    /// The one before, which is as long.
    Before,
    LastYear,
}

impl Range {
    /// What this period is compared with.
    pub fn versus(self, versus: Versus) -> Self {
        let year = chrono::Months::new(12);
        match versus {
            Versus::LastYear => Self { first: self.first - year, last: self.last - year },
            Versus::Before => {
                let first = if self.whole_months() { month_start(self.first, -self.months() - 1) } else { add(self.first, -self.days() - 1) };
                Self { first, last: add(self.first, -1) }
            }
        }
    }

    /// The day of this period next to which a day of an earlier one is shown.
    pub fn beside(self, earlier: Self, day: NaiveDate) -> NaiveDate {
        let days = (self.first - earlier.first).num_days();
        let months = (self.first.year() - earlier.first.year()) * 12 + self.first.month0() as i32 - earlier.first.month0() as i32;
        let whole = self.first.day() == 1 && earlier.first.day() == 1;
        // The end of a longer month goes on after a shorter one.
        let same = |day: NaiveDate| month_start(day, months).with_day(day.day());
        if whole { same(day) } else { None }.unwrap_or_else(|| add(day, days))
    }

    pub fn day(day: NaiveDate) -> Self {
        Self { first: day, last: day }
    }

    pub fn parse(first: &str, last: &str) -> Option<Self> {
        Some(Self { first: first.parse().ok()?, last: last.parse().ok()? })
    }

    pub fn feed(self) -> Feed {
        Feed::Energy { start: self.first.to_string(), end: self.last.to_string() }
    }

    pub fn power_feed(self) -> Feed {
        Feed::Power { start: self.first.to_string(), end: self.last.to_string() }
    }

    /// The period of the statistics of power, which are finer.
    pub fn fine_period(self) -> &'static str {
        match self.days() {
            65.. => "day",
            9.. => "hour",
            _ => "5minute",
        }
    }

    /// The start, and the last millisecond.
    pub fn instants(self) -> (DateTime<Local>, DateTime<Local>) {
        (midnight(self.first), midnight(add(self.last, 1)) - chrono::Duration::milliseconds(1))
    }

    /// How many days there are after the first one.
    fn days(self) -> i64 {
        (self.last - self.first).num_days()
    }

    fn months(self) -> i32 {
        (self.last.year() - self.first.year()) * 12 + self.last.month0() as i32 - self.first.month0() as i32
    }

    fn whole_months(self) -> bool {
        self.first.day() == 1 && self.last == month_end(self.last)
    }

    pub fn period(self) -> Period {
        match self.days() {
            36.. if self.whole_months() => Period::Month,
            3.. => Period::Day,
            _ => Period::Hour,
        }
    }

    pub fn shape(self) -> Shape {
        if self.days() == 0 {
            return Shape::Day;
        }
        if !self.whole_months() {
            return Shape::Other;
        }
        match self.months() {
            0 => Shape::Month,
            2 if self.first.month0() % 3 == 0 => Shape::Quarter,
            11 if self.first.year() == self.last.year() => Shape::Year,
            11 => Shape::TwelveMonths,
            _ => Shape::Months,
        }
    }

    /// The range of the same length before or after this one.
    pub fn shifted(self, forward: bool) -> Self {
        let sign = if forward { 1 } else { -1 };
        if self.whole_months() {
            let months = (self.months() + 1) * sign;
            return Self { first: month_start(self.first, months), last: month_end(month_start(self.last, months)) };
        }
        let days = (self.days() + 1) * i64::from(sign);
        Self { first: add(self.first, days), last: add(self.last, days) }
    }

    pub fn preset(preset: Preset, today: NaiveDate, week: Weekday) -> Self {
        let back = |days: i64| Self { first: add(today, -days), last: today };
        let months = |first: NaiveDate, count| Self { first, last: month_end(month_start(first, count - 1)) };
        match preset {
            Preset::Today => Self::day(today),
            Preset::Yesterday => Self::day(add(today, -1)),
            Preset::Week => {
                let first = add(today, -i64::from(days_into_week(today, week)));
                Self { first, last: add(first, 6) }
            }
            Preset::Month => months(month_start(today, 0), 1),
            Preset::Quarter => months(month_start(today, -(today.month0() as i32 % 3)), 3),
            Preset::Year => months(month_start(today, -(today.month0() as i32)), 12),
            // As in Home Assistant, today comes on top.
            Preset::Last7 => back(7),
            Preset::Last30 => back(30),
            Preset::Last365 => back(365),
            Preset::Last12Months => months(month_start(today, -11), 12),
        }
    }

    /// The same kind of range around today.
    pub fn current(self, today: NaiveDate, week: Weekday) -> Self {
        let preset = match self.shape() {
            Shape::Month => Preset::Month,
            Shape::Quarter => Preset::Quarter,
            Shape::Year => Preset::Year,
            Shape::TwelveMonths => Preset::Last12Months,
            Shape::Months => return Self { first: month_start(today, -self.months()), last: month_end(today) },
            _ if self.days() == 6 && days_into_week(self.first, week) == 0 => Preset::Week,
            _ => return Self { first: add(today, -self.days()), last: today },
        };
        Self::preset(preset, today, week)
    }

    pub fn contains(self, day: NaiveDate) -> bool {
        self.first <= day && day <= self.last
    }
}

/// What has been selected for the cards that belong together.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    range: Option<Range>,
    /// Always shows today, also on the days after.
    live: bool,
    /// Whether sources of the same kind are shown as one.
    pub combine: Option<bool>,
    /// What the period is compared with.
    pub versus: Option<Versus>,
    /// Cards that show the other kind of chart.
    pub turned: HashSet<String>,
}

/// The calendar of a date selection while it is open.
#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
    pub card: String,
    pub month: NaiveDate,
    /// The days that have been tapped.
    pub range: Option<Range>,
    /// The next tap sets the other end.
    pub half: bool,
}

/// What a tap in a date selection does.
#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    Previous,
    Next,
    Now,
    Preset(Preset),
    Combine(bool),
    Compare(Option<Versus>),
    /// Opens the calendar of this card.
    Open(String),
    Close,
    Month(i32),
    ThisMonth,
    Day(NaiveDate),
    Apply,
    /// Changes between bars and a ring in this card.
    Ring(String),
    /// Only keeps the tap from what is below.
    Nothing,
}

impl Selection {
    /// The period that is shown now. The day has no statistics in its first
    /// hour, so the day before stays until then.
    pub fn range(&self, now: DateTime<Local>) -> Range {
        let today = now.date_naive();
        match self.range {
            Some(range) if !self.live => range,
            chosen => {
                let early = now.hour() == 0 && chosen.is_none_or(|c| c.first != today);
                Range::day(if early { add(today, -1) } else { today })
            }
        }
    }

    fn set(&mut self, range: Range, today: NaiveDate) {
        self.live = range == Range::day(today);
        self.range = Some(range);
    }

    pub fn turn(&mut self, picker: &mut Option<Picker>, turn: Turn, now: DateTime<Local>, week: Weekday) {
        let today = now.date_naive();
        let range = self.range(now);
        match (turn, picker.as_mut()) {
            (Turn::Previous, _) => self.set(range.shifted(false), today),
            (Turn::Next, _) => self.set(range.shifted(true), today),
            (Turn::Now, _) => self.set(range.current(today, week), today),
            (Turn::Preset(preset), _) => {
                self.set(Range::preset(preset, today, week), today);
                *picker = None;
            }
            (Turn::Combine(combine), _) => self.combine = Some(combine),
            (Turn::Compare(versus), _) => self.versus = versus,
            (Turn::Open(card), _) => *picker = Some(Picker { card, month: month_start(range.last, 0), range: Some(range), half: false }),
            (Turn::Close, _) => *picker = None,
            (Turn::Ring(card), _) => {
                if !self.turned.remove(&card) {
                    self.turned.insert(card);
                }
            }
            (Turn::Month(by), Some(open)) => open.month = month_start(open.month, by),
            (Turn::ThisMonth, Some(open)) => open.month = month_start(today, 0),
            (Turn::Day(day), Some(open)) => match open.range.filter(|_| open.half) {
                Some(range) => {
                    open.range = Some(Range { first: range.first.min(day), last: range.first.max(day) });
                    open.half = false;
                }
                None => (open.range, open.half) = (Some(Range::day(day)), true),
            },
            (Turn::Apply, Some(open)) => {
                if let Some(range) = open.range.filter(|_| !open.half) {
                    self.set(range, today);
                    *picker = None;
                }
            }
            _ => {}
        }
    }
}

/// The cards for what flows right now. They show today from its first minute.
pub const LIVE_KEY: &str = "energy_dashboard_now";

/// The collection that a card belongs to, or why it cannot belong to one.
pub fn key(card: &Value) -> Result<&str, &'static str> {
    match card["collection_key"].as_str() {
        None | Some("") => Ok(""),
        Some(key) if key.starts_with("energy_") => Ok(key),
        Some(_) => Err("Collection keys must start with energy_."),
    }
}

/// Start in seconds and change of a statistic.
type Changes = Vec<(f64, f64)>;

/// Start and end in seconds, and the mean between them.
pub type Means = Vec<(f64, f64, f64)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Home,
    Solar,
    Battery,
    Grid,
    Gas,
    Water,
}

/// A meter or a pair of meters.
#[derive(Debug, Clone)]
pub struct Source {
    pub kind: Kind,
    pub name: Option<String>,
    /// Statistics of what comes in, and of what goes out or into a battery.
    pub from: Vec<String>,
    pub to: Vec<String>,
    /// Statistics of what it costs, and of what it brings.
    pub cost: Option<String>,
    pub pay: Option<String>,
    /// For a battery that knows where its energy comes from and goes to: grid to
    /// battery, solar to battery, battery to home, and battery to grid.
    pub ways: Option<[Option<String>; 4]>,
    /// The statistic of the power. What comes in is positive.
    pub rate: Option<String>,
    /// The sensors for the power on the ways of such a battery.
    pub way_rates: [Option<String>; 4],
    /// The sensor with the state of charge.
    pub charge: Option<String>,
    /// How much fits into a battery.
    pub capacity: Option<f64>,
    /// The sensor that says it, instead of the number.
    pub capacity_sensor: Option<String>,
    pub forecasts: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Device {
    pub id: String,
    pub name: Option<String>,
    pub parent: Option<String>,
    /// The sensor for what flows right now.
    pub rate: Option<String>,
}

/// What goes through the meters in one period. A meter that does not exist is
/// not the same as one that has counted nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Meters {
    pub from_grid: Option<f64>,
    pub to_grid: Option<f64>,
    pub solar: Option<f64>,
    pub to_battery: Option<f64>,
    pub from_battery: Option<f64>,
    pub home: Option<f64>,
}

/// Where the energy goes in one period.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Flows {
    pub grid_to_battery: f64,
    pub battery_to_grid: f64,
    pub solar_to_battery: f64,
    pub solar_to_grid: f64,
    pub used_solar: f64,
    pub used_grid: f64,
    pub used_battery: f64,
    pub used_total: f64,
}

impl Flows {
    /// Estimates the ways from what the meters have counted.
    fn estimate(meters: &Meters, used: Option<f64>) -> Self {
        let some = |v: Option<f64>| v.unwrap_or(0.0).max(0.0);
        let (mut to_grid, mut to_battery, mut solar) = (some(meters.to_grid), some(meters.to_battery), some(meters.solar));
        let (mut from_grid, mut from_battery) = (some(meters.from_grid), some(meters.from_battery));
        let used_total = used.unwrap_or(from_grid + solar + from_battery - to_grid - to_battery);
        let mut rest = used_total.max(0.0);

        // More from the grid than the house needs goes into the battery.
        let excess = to_battery.min(from_grid - rest).max(0.0);
        to_battery -= excess;
        from_grid -= excess;
        let solar_to_battery = solar.min(to_battery);
        to_battery -= solar_to_battery;
        solar -= solar_to_battery;
        let solar_to_grid = solar.min(to_grid);
        to_grid -= solar_to_grid;
        solar -= solar_to_grid;
        let battery_to_grid = from_battery.min(to_grid);
        from_battery -= battery_to_grid;
        let more = from_grid.min(to_battery);
        from_grid -= more;

        let used_solar = rest.min(solar);
        rest -= used_solar;
        let used_battery = from_battery.min(rest);
        rest -= used_battery;
        Self {
            grid_to_battery: excess + more,
            battery_to_grid,
            solar_to_battery,
            solar_to_grid,
            used_solar,
            used_grid: rest.min(from_grid),
            used_battery,
            used_total,
        }
    }

    /// Keeps the ways that are measured, and estimates only the rest. The meters
    /// of the batteries are then only of those that do not measure them.
    pub fn of(meters: &Meters, ways: Option<[f64; 4]>, used: Option<f64>) -> Self {
        let Some(ways) = ways else { return Self::estimate(meters, used) };
        let [grid_in, solar_in, home_out, grid_out] = ways.map(|v| v.max(0.0));
        let some = |v: Option<f64>| v.unwrap_or(0.0).max(0.0);
        let metered = |meter: Option<f64>, way: f64| if meter.is_some() { way } else { 0.0 };
        let (from_grid, to_grid, solar) = (some(meters.from_grid), some(meters.to_grid), some(meters.solar));
        let to_battery = some(meters.to_battery) + metered(meters.from_grid, grid_in) + metered(meters.solar, solar_in);
        let from_battery = some(meters.from_battery) + home_out + metered(meters.to_grid, grid_out);
        let used_total = used.unwrap_or(from_grid + solar + from_battery - to_grid - to_battery);
        let rest = Meters {
            from_grid: Some((from_grid - grid_in).max(0.0)),
            to_grid: Some((to_grid - grid_out).max(0.0)),
            solar: Some((solar - solar_in).max(0.0)),
            ..*meters
        };
        let flows = Self::estimate(&rest, Some((used_total - home_out).max(0.0)));
        Self {
            grid_to_battery: flows.grid_to_battery + grid_in,
            solar_to_battery: flows.solar_to_battery + solar_in,
            battery_to_grid: flows.battery_to_grid + grid_out,
            used_battery: flows.used_battery + home_out,
            used_total,
            ..flows
        }
    }

    fn add(&mut self, other: &Self) {
        self.grid_to_battery += other.grid_to_battery;
        self.battery_to_grid += other.battery_to_grid;
        self.solar_to_battery += other.solar_to_battery;
        self.solar_to_grid += other.solar_to_grid;
        self.used_solar += other.used_solar;
        self.used_grid += other.used_grid;
        self.used_battery += other.used_battery;
        self.used_total += other.used_total;
    }
}

/// Everything about one period.
#[derive(Debug, Clone)]
pub struct Energy {
    pub range: Range,
    /// Nothing has been configured, so there are no meters.
    pub empty: bool,
    pub sources: Vec<Source>,
    pub devices: Vec<Device>,
    /// Devices that use water and gas.
    pub water_devices: Vec<Device>,
    pub gas_devices: Vec<Device>,
    changes: HashMap<String, Changes>,
    /// The power in kW, if it is what was asked for.
    means: HashMap<String, Means>,
    /// Names of statistics that are no entities.
    names: HashMap<String, String>,
    /// Names of the devices that entities belong to.
    device_names: HashMap<String, String>,
    /// Names of the areas of these entities.
    pub rooms: HashMap<String, String>,
    /// Names and levels of the floors of these areas.
    pub floors: HashMap<String, (String, Option<i64>)>,
    precision: HashMap<String, usize>,
    pub gas_unit: String,
    pub water_unit: String,
    /// The part from the grid that was made of fossil fuels.
    pub fossil: Option<f64>,
    /// Expected solar energy by forecast.
    pub forecasts: HashMap<String, Changes>,
    /// Start, meters and ways of each period.
    pub steps: Vec<(f64, Meters, Flows)>,
    pub total: Meters,
    pub flows: Flows,
}

fn texts(value: &Value) -> HashMap<String, String> {
    value.as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()
}

fn means(power: &Value) -> HashMap<String, Means> {
    let row = |r: &Value| Some((r["start"].as_f64()? / 1000.0, r["end"].as_f64()? / 1000.0, r["mean"].as_f64()?));
    let lists = power.as_object().into_iter().flatten();
    lists.map(|(id, rows)| (id.clone(), rows.as_array().into_iter().flatten().filter_map(row).collect())).collect()
}

fn sources(preferences: &Value, costs: &Value) -> Vec<Source> {
    let list = preferences["energy_sources"].as_array().into_iter().flatten();
    list.filter_map(|raw| {
        let text = |key: &str| raw[key].as_str().filter(|t| !t.is_empty()).map(str::to_string);
        let kind = match raw["type"].as_str()? {
            "home" => Kind::Home,
            "solar" => Kind::Solar,
            "battery" => Kind::Battery,
            "grid" => Kind::Grid,
            "gas" => Kind::Gas,
            "water" => Kind::Water,
            _ => return None,
        };
        let ways = ["stat_energy_from_grid", "stat_energy_from_solar", "stat_energy_to_home", "stat_energy_to_grid"].map(text);
        let ways = (kind == Kind::Battery && ways.iter().any(Option::is_some)).then_some(ways);
        let known = ways.is_some();
        let (from, to) = match &ways {
            Some([grid_in, solar_in, home_out, grid_out]) => {
                let both = |a: &Option<String>, b: &Option<String>| a.iter().chain(b).cloned().collect();
                (both(home_out, grid_out), both(grid_in, solar_in))
            }
            None => (text("stat_energy_from").into_iter().collect(), text("stat_energy_to").into_iter().collect()),
        };
        let price = |own: &str, ids: &Vec<String>| text(own).or_else(|| costs[ids.first()?].as_str().map(str::to_string));
        Some(Source {
            kind,
            name: text("name"),
            cost: price("stat_cost", &from),
            pay: price("stat_compensation", &to).filter(|_| kind == Kind::Grid),
            from,
            to,
            ways,
            rate: text("stat_rate"),
            way_rates: RATES.map(|key| raw["power_config"][key].as_str().filter(|t| known && !t.is_empty()).map(str::to_string)),
            charge: text("stat_soc"),
            capacity: raw["capacity"].as_f64().filter(|c| *c > 0.0),
            capacity_sensor: text("entity_capacity"),
            forecasts: raw["config_entry_solar_forecast"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
        })
    })
    .collect()
}

impl Energy {
    pub fn parse(range: Range, event: &Value) -> Self {
        let preferences = &event["preferences"];
        let statistics = event["statistics"].as_object().into_iter().flatten();
        let changes: HashMap<String, Changes> = statistics
            .map(|(id, rows)| {
                let mut list: Changes = vec![];
                for row in rows.as_array().into_iter().flatten() {
                    let (Some(start), Some(change)) = (row["start"].as_f64(), row["change"].as_f64()) else { continue };
                    if list.last().is_none_or(|l| l.0 != start / 1000.0) {
                        list.push((start / 1000.0, change));
                    }
                }
                list.shrink_to_fit();
                (id.clone(), list)
            })
            .collect();
        let text = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_string);
        let devices = |key: &str| -> Vec<Device> {
            let all = preferences[key].as_array().into_iter().flatten();
            let device = |d: &Value| Some(Device { id: text(&d["stat_consumption"])?, name: text(&d["name"]), parent: text(&d["included_in_stat"]), rate: text(&d["stat_rate"]) });
            all.filter_map(device).collect()
        };
        let forecasts = event["forecast"].as_object().into_iter().flatten().map(|(id, one)| {
            let hours = one["wh_hours"].as_object().into_iter().flatten();
            let mut list: Changes =
                hours.filter_map(|(at, value)| Some((DateTime::parse_from_rfc3339(at).ok()?.timestamp() as f64, value.as_f64()?))).collect();
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            (id.clone(), list)
        });
        let mut energy = Self {
            range,
            empty: preferences["energy_sources"].as_array().is_none_or(Vec::is_empty),
            sources: sources(preferences, &event["costs"]),
            devices: devices("device_consumption"),
            water_devices: devices("device_consumption_water"),
            gas_devices: devices("device_consumption_gas"),
            changes,
            means: means(&event["power"]),
            names: texts(&event["names"]),
            device_names: texts(&event["devices"]),
            rooms: texts(&event["rooms"]),
            floors: event["floors"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), (v[0].as_str()?.into(), v[1].as_i64())))).collect(),
            precision: event["precision"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_u64()? as usize))).collect(),
            gas_unit: event["gas"].as_str().unwrap_or("m³").into(),
            water_unit: event["water"].as_str().unwrap_or("L").into(),
            fossil: event["fossil"].as_object().map(|all| all.values().filter_map(Value::as_f64).sum()),
            forecasts: forecasts.collect(),
            steps: vec![],
            total: Meters::default(),
            flows: Flows::default(),
        };
        energy.sum_up();
        energy
    }

    fn sum_up(&mut self) {
        let ids = |kind: Kind, outward: bool, without_ways: bool| -> Vec<&str> {
            let sources = self.sources.iter().filter(|s| s.kind == kind && !(without_ways && s.ways.is_some()));
            sources.flat_map(|s| if outward { &s.to } else { &s.from }).map(String::as_str).collect()
        };
        let has = |kind: Kind| self.sources.iter().any(|s| s.kind == kind);
        let measured = self.sources.iter().any(|s| s.ways.is_some());
        let (from_grid, to_grid, solar) = (ids(Kind::Grid, false, false), ids(Kind::Grid, true, false), ids(Kind::Solar, false, false));
        let (from_battery, to_battery) = (ids(Kind::Battery, false, false), ids(Kind::Battery, true, false));
        let (rest_from, rest_to) = (ids(Kind::Battery, false, true), ids(Kind::Battery, true, true));
        let home: Vec<&str> = ids(Kind::Home, true, false).into_iter().rev().take(1).collect();
        let ways: Vec<Vec<&str>> =
            (0..4).map(|way| self.sources.iter().filter_map(|s| s.ways.as_ref()?[way].as_deref()).collect()).collect();

        let all = [&from_grid, &to_grid, &solar, &from_battery, &to_battery, &home];
        let mut times: Vec<f64> = all.into_iter().flatten().flat_map(|id| self.changes.get(*id)).flatten().map(|c| c.0).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let sums = |ids: &[&str]| -> Vec<Option<f64>> {
            let mut out = vec![None; times.len()];
            for change in ids.iter().filter_map(|id| self.changes.get(*id)).flatten() {
                if let Ok(index) = times.binary_search_by(|t| t.total_cmp(&change.0)) {
                    *out[index].get_or_insert(0.0) += change.1;
                }
            }
            out
        };
        let series = [&from_grid, &to_grid, &solar, &to_battery, &from_battery, &home, &rest_to, &rest_from].map(|ids| sums(ids));
        let ways: Vec<_> = ways.iter().map(|ids| sums(ids)).collect();
        let there = [!from_grid.is_empty(), !to_grid.is_empty(), !solar.is_empty(), has(Kind::Battery), has(Kind::Battery)];
        let mut flows = Flows::default();
        let steps = times
            .iter()
            .enumerate()
            .map(|(i, at)| {
                let value = |index: usize| there[index].then(|| series[index][i].unwrap_or(0.0));
                let meters = Meters {
                    from_grid: value(0),
                    to_grid: value(1),
                    solar: value(2),
                    to_battery: value(3),
                    from_battery: value(4),
                    home: series[5][i],
                };
                let mut step = if measured {
                    let ways = [0, 1, 2, 3].map(|way| ways[way][i].unwrap_or(0.0));
                    let rest = Meters { to_battery: Some(series[6][i].unwrap_or(0.0)), from_battery: Some(series[7][i].unwrap_or(0.0)), ..meters };
                    Flows::of(&rest, Some(ways), None)
                } else {
                    Flows::of(&meters, None, None)
                };
                if let Some(home) = meters.home {
                    step.used_total = home.max(0.0);
                }
                flows.add(&step);
                (*at, meters, step)
            })
            .collect();
        let sum = |index: usize| there[index].then(|| series[index].iter().flatten().sum());
        let total = Meters {
            from_grid: sum(0),
            to_grid: sum(1),
            solar: sum(2),
            to_battery: sum(3),
            from_battery: sum(4),
            home: (!home.is_empty()).then(|| series[5].iter().flatten().sum()),
        };
        (self.steps, self.total, self.flows) = (steps, total, flows);
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Source> {
        self.sources.iter().filter(move |s| s.kind == kind)
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.of(kind).next().is_some()
    }

    pub fn changes(&self, id: &str) -> &[(f64, f64)] {
        self.changes.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn means(&self, id: &str) -> &[(f64, f64, f64)] {
        self.means.get(id).map_or(&[], Vec::as_slice)
    }

    /// The sum of a statistic, if it has any value.
    pub fn growth(&self, id: &str) -> Option<f64> {
        let changes = self.changes(id);
        (!changes.is_empty()).then(|| changes.iter().map(|c| c.1).sum())
    }

    pub fn sum(&self, ids: &[String]) -> f64 {
        ids.iter().filter_map(|id| self.growth(id)).sum()
    }

    /// Several statistics as if they were one.
    pub fn joined(&self, ids: &[&str]) -> Changes {
        let mut all: Changes = ids.iter().flat_map(|id| self.changes(id)).copied().collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.dedup_by(|next, kept| next.0 == kept.0 && {
            kept.1 += next.1;
            true
        });
        all
    }

    /// Whether a kind of source is there more than once.
    pub fn can_combine(&self) -> bool {
        self.sources.iter().enumerate().any(|(i, s)| self.sources[..i].iter().any(|o| o.kind == s.kind))
    }

    pub fn label(&self, store: &Store, id: &str) -> String {
        match store.get(id) {
            Some(entity) => format::name(entity, &Value::Null),
            None => self.names.get(id).cloned().unwrap_or_else(|| id.to_string()),
        }
    }

    /// A device without a name of its own has that of the device its sensor
    /// belongs to, unless another one is called the same.
    pub fn device_label(&self, store: &Store, device: &Device) -> String {
        self.label_among(store, &self.devices, device, |d| Some(&d.id))
    }

    /// The same for one of these devices, with the sensor that is shown.
    pub fn label_among(&self, store: &Store, devices: &[Device], device: &Device, sensor: impl Fn(&Device) -> Option<&String>) -> String {
        if let Some(name) = &device.name {
            return name.clone();
        }
        let Some(id) = sensor(device) else { return String::new() };
        let name = |device: &Device| device.name.clone().or_else(|| self.device_names.get(sensor(device)?).cloned());
        match name(device) {
            Some(own) if !devices.iter().any(|d| d.id != device.id && name(d).as_ref() == Some(&own)) => own,
            _ => self.label(store, id),
        }
    }

    /// Costs without what the grid pays, if there are any.
    pub fn net_cost(&self) -> Option<f64> {
        let mut total = None;
        for source in self.of(Kind::Grid) {
            for (energy, money, sign) in [(&source.from, &source.cost, 1.0), (&source.to, &source.pay, -1.0)] {
                let (Some(energy), Some(money)) = (energy.first(), money) else { continue };
                let cost = self.growth(money);
                if self.growth(energy).is_some() || cost.is_some_and(|c| c != 0.0) {
                    total = Some(total.unwrap_or(0.0) + sign * cost.unwrap_or(0.0));
                }
            }
        }
        total
    }

    /// The part of the solar energy that is used in the house, in percent. What
    /// comes out of a battery counts as what was put into it last.
    pub fn solar_share(&self) -> Option<f64> {
        let solar = self.total.solar.filter(|s| *s != 0.0)?;
        if !self.has(Kind::Battery) {
            return Some(self.flows.used_solar / solar * 100.0);
        }
        let (mut used, mut returned) = (0.0, 0.0);
        let mut battery: Vec<(bool, f64)> = vec![];
        let drain = |battery: &mut Vec<(bool, f64)>, mut amount: f64| {
            let mut from_solar = 0.0;
            while let Some((solar, value)) = battery.last_mut().filter(|_| amount > 0.0) {
                let part = amount.min(*value);
                if *solar {
                    from_solar += part;
                }
                if amount >= *value {
                    battery.pop();
                } else {
                    *value -= amount;
                }
                amount -= part;
            }
            from_solar
        };
        for (_, _, flows) in &self.steps {
            used += flows.used_solar;
            returned += flows.solar_to_grid;
            battery.extend([(false, flows.grid_to_battery), (true, flows.solar_to_battery)].into_iter().filter(|b| b.1 != 0.0));
            used += drain(&mut battery, flows.used_battery);
            returned += drain(&mut battery, flows.battery_to_grid);
        }
        (used + returned != 0.0).then(|| used / (used + returned) * 100.0)
    }

    /// The decimals that are set for the gas meters with the unit in use.
    pub fn gas_precision(&self, store: &Store) -> Option<usize> {
        let ids = self.of(Kind::Gas).flat_map(|s| &s.from);
        let same = ids.filter(|id| store.get(id).and_then(|e| e.attr_str("unit_of_measurement")) == Some(&self.gas_unit));
        same.filter_map(|id| self.precision.get(id)).copied().max()
    }
}

/// What is known for a collection.
#[derive(Debug)]
pub enum Known<'s> {
    Loading,
    Failed(&'s str),
    There(&'s Energy),
}

const UNITS: [&str; 5] = ["Wh", "kWh", "MWh", "GWh", "TWh"];

/// The unit in which a number is easy to read.
pub fn short_unit(value: f64, unit: &str) -> &str {
    let Some(mut index) = UNITS.iter().position(|u| *u == unit) else { return unit };
    let mut value = value.abs();
    while value < 1.0 && index > 0 {
        value *= 1000.0;
        index -= 1;
    }
    while value >= 1000.0 && index + 1 < UNITS.len() {
        value /= 1000.0;
        index += 1;
    }
    UNITS[index]
}

/// A number with few digits, in the wanted or in a fitting unit.
pub fn short(store: &Store, value: f64, unit: &str, wanted: Option<&str>, precision: Option<usize>) -> String {
    let picked = match wanted.filter(|w| UNITS.contains(w)) {
        Some(wanted) if UNITS.contains(&unit) => wanted,
        _ => short_unit(value, unit),
    };
    let place = |unit: &str| UNITS.iter().position(|u| *u == unit).unwrap_or(0) as i32;
    let value = value * 1000f64.powi(place(unit) - place(picked));
    let digits = match value.abs() {
        ..10.0 => 2,
        ..100.0 => 1,
        _ => 0,
    };
    let (min, max) = precision.filter(|_| picked == unit).map_or((0, digits), |p| (p, p));
    format::with_unit(format::rounded(value, min, max, &store.locale), picked, &store.locale)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }
    fn range(first: &str, last: &str) -> Range {
        Range { first: date(first), last: date(last) }
    }
    fn at(text: &str) -> DateTime<Local> {
        Local.from_local_datetime(&text.parse().unwrap()).unwrap()
    }

    #[test]
    fn ranges_move_by_their_own_length() {
        let cases = [
            (("2026-12-23", "2026-12-23"), Shape::Day, Period::Hour, ("2026-12-22", "2026-12-22")),
            (("2026-12-21", "2026-12-27"), Shape::Other, Period::Day, ("2026-12-14", "2026-12-20")),
            (("2026-03-01", "2026-03-31"), Shape::Month, Period::Day, ("2026-02-01", "2026-02-28")),
            (("2026-10-01", "2026-12-31"), Shape::Quarter, Period::Month, ("2026-07-01", "2026-09-30")),
            (("2026-11-01", "2026-12-31"), Shape::Months, Period::Month, ("2026-09-01", "2026-10-31")),
            (("2026-01-01", "2026-12-31"), Shape::Year, Period::Month, ("2025-01-01", "2025-12-31")),
            (("2026-02-01", "2027-01-31"), Shape::TwelveMonths, Period::Month, ("2025-02-01", "2026-01-31")),
            (("2026-12-20", "2026-12-22"), Shape::Other, Period::Hour, ("2026-12-17", "2026-12-19")),
        ];
        for ((first, last), shape, period, (before, until)) in cases {
            let one = range(first, last);
            assert_eq!((one.shape(), one.period()), (shape, period), "{first}");
            assert_eq!(one.shifted(false), range(before, until));
            assert_eq!(range(before, until).shifted(true), one);
        }
    }

    #[test]
    fn periods_have_one_to_compare_with() {
        let cases = [
            (("2026-12-23", "2026-12-23"), ("2026-12-22", "2026-12-22"), ("2025-12-23", "2025-12-23")),
            (("2026-12-21", "2026-12-27"), ("2026-12-14", "2026-12-20"), ("2025-12-21", "2025-12-27")),
            (("2026-03-01", "2026-03-31"), ("2026-02-01", "2026-02-28"), ("2025-03-01", "2025-03-31")),
            (("2026-10-01", "2026-12-31"), ("2026-07-01", "2026-09-30"), ("2025-10-01", "2025-12-31")),
            (("2024-02-29", "2024-02-29"), ("2024-02-28", "2024-02-28"), ("2023-02-28", "2023-02-28")),
        ];
        for ((first, last), before, year) in cases {
            let one = range(first, last);
            assert_eq!(one.versus(Versus::Before), range(before.0, before.1));
            assert_eq!(one.versus(Versus::LastYear), range(year.0, year.1));
        }
        let beside = |one: Range, versus, day| one.beside(one.versus(versus), date(day));
        let february = range("2026-02-01", "2026-02-28");
        assert_eq!(beside(february, Versus::Before, "2026-01-28"), date("2026-02-28"));
        // January is longer.
        assert_eq!(beside(february, Versus::Before, "2026-01-31"), date("2026-03-03"));
        assert_eq!(beside(range("2026-12-21", "2026-12-27"), Versus::Before, "2026-12-15"), date("2026-12-22"));
        assert_eq!(beside(range("2026-01-01", "2026-12-31"), Versus::Before, "2025-07-01"), date("2026-07-01"));
        assert_eq!(beside(range("2026-12-23", "2026-12-23"), Versus::LastYear, "2025-12-23"), date("2026-12-23"));
    }

    #[test]
    fn presets_and_now() {
        let today = date("2026-12-24");
        let preset = |p| Range::preset(p, today, Weekday::Mon);
        assert_eq!(preset(Preset::Week), range("2026-12-21", "2026-12-27"));
        assert_eq!(Range::preset(Preset::Week, today, Weekday::Sun), range("2026-12-20", "2026-12-26"));
        assert_eq!(preset(Preset::Quarter), range("2026-10-01", "2026-12-31"));
        assert_eq!(preset(Preset::Last7), range("2026-12-17", "2026-12-24"));
        assert_eq!(preset(Preset::Last12Months), range("2026-01-01", "2026-12-31"));
        for (preset, _) in PRESETS.iter().filter(|p| p.0 != Preset::Yesterday) {
            let shown = Range::preset(*preset, today, Weekday::Mon);
            assert_eq!(shown.shifted(false).current(today, Weekday::Mon), shown, "{preset:?}");
        }
    }

    #[test]
    fn today_starts_at_one() {
        let mut selection = Selection::default();
        assert_eq!(selection.range(at("2026-12-24T00:59:00")), range("2026-12-23", "2026-12-23"));
        assert_eq!(selection.range(at("2026-12-24T01:00:00")), range("2026-12-24", "2026-12-24"));
        // Unless somebody wants to see it earlier.
        let mut picker = None;
        selection.turn(&mut picker, Turn::Preset(Preset::Today), at("2026-12-24T00:10:00"), Weekday::Mon);
        assert_eq!(selection.range(at("2026-12-24T00:11:00")), range("2026-12-24", "2026-12-24"));
        assert_eq!(selection.range(at("2026-12-25T00:11:00")), range("2026-12-24", "2026-12-24"));
        assert_eq!(selection.range(at("2026-12-26T09:00:00")), range("2026-12-26", "2026-12-26"));
        selection.turn(&mut picker, Turn::Previous, at("2026-12-26T09:00:00"), Weekday::Mon);
        assert_eq!(selection.range(at("2026-12-28T09:00:00")), range("2026-12-25", "2026-12-25"));
    }

    #[test]
    fn two_taps_choose_a_range() {
        let now = at("2026-12-24T12:00:00");
        let (mut selection, mut picker) = (Selection::default(), None);
        let mut turn = |turn| selection.turn(&mut picker, turn, now, Weekday::Mon);
        turn(Turn::Open("a".into()));
        turn(Turn::Month(-1));
        turn(Turn::Day(date("2026-11-20")));
        // Not complete yet.
        turn(Turn::Apply);
        turn(Turn::Day(date("2026-11-10")));
        turn(Turn::Apply);
        assert_eq!(picker, None);
        assert_eq!(selection.range(now), range("2026-11-10", "2026-11-20"));
    }

    #[test]
    fn energy_finds_its_way() {
        let meters = Meters { from_grid: Some(5.0), to_grid: Some(1.0), solar: Some(4.0), to_battery: Some(2.0), from_battery: Some(0.0), home: None };
        let flows = Flows::of(&meters, None, None);
        assert_eq!((flows.solar_to_battery, flows.solar_to_grid, flows.used_solar, flows.used_grid, flows.used_total), (2.0, 1.0, 1.0, 5.0, 6.0));
        // More from the grid than is used.
        let flows = Flows::of(&Meters { from_grid: Some(5.0), to_battery: Some(3.0), from_battery: Some(0.0), ..Default::default() }, None, None);
        assert_eq!((flows.grid_to_battery, flows.used_grid, flows.used_total), (3.0, 2.0, 2.0));
        // Measured ways stay as they are.
        let meters = Meters { from_grid: Some(5.0), to_grid: Some(1.0), solar: Some(4.0), to_battery: Some(0.0), from_battery: Some(0.0), home: None };
        let flows = Flows::of(&meters, Some([1.0, 1.0, 2.0, 0.5]), None);
        assert_eq!((flows.grid_to_battery, flows.solar_to_battery, flows.used_battery, flows.battery_to_grid), (1.0, 1.0, 2.0, 0.5));
        assert_eq!((flows.solar_to_grid, flows.used_solar, flows.used_grid, flows.used_total), (0.5, 2.5, 4.0, 8.5));
    }

    /// Two hours with all kinds of sources.
    pub(crate) fn sample() -> Energy {
        sample_of("2026-12-23")
    }

    pub(crate) fn sample_of(day: &str) -> Energy {
        let start = midnight(date(day)).timestamp_millis();
        let rows = |values: [f64; 2]| {
            let row = |(i, v): (usize, &f64)| json!({"start": start + (11 + i as i64) * 3_600_000, "end": start + (12 + i as i64) * 3_600_000, "change": v});
            values.iter().enumerate().map(row).collect::<Value>()
        };
        Energy::parse(range(day, day), &json!({
            "preferences": {
                "energy_sources": [
                    {"type": "grid", "stat_energy_from": "t:in", "stat_energy_to": "t:out", "stat_compensation": "t:pay"},
                    {"type": "solar", "stat_energy_from": "t:sun"},
                    {"type": "solar", "stat_energy_from": "t:sun2", "name": "Garage"},
                    {"type": "battery", "stat_energy_from": "t:bat_out", "stat_energy_to": "t:bat_in", "stat_soc": "sensor.charge"},
                    {"type": "gas", "stat_energy_from": "t:gas"},
                    {"type": "water", "stat_energy_from": "t:water"},
                ],
                "device_consumption": [
                    {"stat_consumption": "t:pump", "name": "Heat pump"},
                    {"stat_consumption": "t:heater", "included_in_stat": "t:pump"},
                ],
            },
            "costs": {"t:in": "t:cost"},
            "names": {"t:sun": "Roof", "t:heater": "Heater"},
            "rooms": {"t:heater": "Cellar"},
            "gas": "m³", "water": "L",
            "statistics": {
                "t:in": rows([2.0, 1.0]), "t:out": rows([0.0, 0.5]), "t:sun": rows([1.0, 3.0]), "t:sun2": rows([0.5, 0.5]),
                "t:bat_in": rows([1.0, 1.0]), "t:bat_out": rows([0.0, 0.5]), "t:gas": rows([1.25, 0.5]), "t:water": rows([80.0, 40.0]),
                "t:cost": rows([0.6, 0.3]), "t:pay": rows([0.0, 0.04]), "t:pump": rows([1.0, 1.5]), "t:heater": rows([0.0, 0.5]),
            },
        }))
    }

    #[test]
    fn sums_up_all_sources() {
        let energy = sample();
        assert_eq!((energy.total.from_grid, energy.total.solar, energy.total.home), (Some(3.0), Some(5.0), None));
        assert_eq!((energy.steps.len(), energy.flows.used_total, energy.flows.solar_to_battery), (2, 6.0, 2.0));
        assert!((energy.net_cost().unwrap() - 0.86).abs() < 1e-9);
        assert_eq!(energy.solar_share().map(f64::round), Some(86.0));
        assert_eq!(energy.joined(&["t:sun", "t:sun2"]).iter().map(|c| c.1).collect::<Vec<_>>(), [1.5, 3.5]);
        assert!(energy.can_combine());
        let store = Store::new("en");
        assert_eq!((energy.label(&store, "t:sun"), energy.label(&store, "t:x")), ("Roof".into(), "t:x".into()));
        assert_eq!(energy.device_label(&store, &energy.devices[0]), "Heat pump");
    }

    #[test]
    fn short_numbers() {
        let store = Store::new("en");
        let show = |value, unit| short(&store, value, unit, None, None);
        assert_eq!([show(0.05, "kWh"), show(9.876, "kWh"), show(24.22, "kWh"), show(1234.0, "kWh")], ["50 Wh", "9.88 kWh", "24.2 kWh", "1.23 MWh"]);
        assert_eq!([show(0.0, "kWh"), show(280.5, "L"), show(4.774, "m³")], ["0 Wh", "281 L", "4.77 m³"]);
        assert_eq!(short(&store, 0.05, "kWh", Some("kWh"), None), "0.05 kWh");
        assert_eq!(short(&store, 4.0, "m³", None, Some(3)), "4.000 m³");
    }
}
