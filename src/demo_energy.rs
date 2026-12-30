//! Made-up meters of a house with solar panels and a battery, for the demo.

use crate::energy::{Period, Range, midnight, month_start};
use chrono::{Datelike, NaiveDate, TimeZone, Timelike};
use crate::zones::Local;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const IDS: [&str; 14] = [
    "grid_in", "grid_out", "cost", "pay", "roof", "garage", "battery_in", "battery_out", "gas", "water", "heat_pump", "car", "dishwasher", "fridge",
];
/// How much fits into the battery, and how much of it goes in or out in an hour.
const BATTERY: f64 = 7.0;
const POWER: f64 = 2.5;

/// What the meters count in each hour of a day. The same day always has the
/// same values.
fn day(date: NaiveDate) -> [[f64; 14]; 24] {
    let number = f64::from(date.num_days_from_ce());
    // From -1 in the middle of the winter to 1 in the summer.
    let season = -(f64::from(date.ordinal() + 10) / 365.0 * std::f64::consts::TAU).cos();
    let weather = 0.65 + 0.35 * (number * 1.7).sin();
    let mut charge = 1.5;
    let mut out = [[0.0; 14]; 24];
    for (hour, row) in out.iter_mut().enumerate() {
        let at = hour as f64;
        let noise = 1.0 + 0.25 * (number * 3.1 + at * 2.3).sin();
        let peak = |middle: f64, width: f64| (-((at - middle) / width).powi(2)).exp();
        let light = (((at + 0.5 - 13.0) / (5.0 + 2.5 * season)).powi(2) * -2.0).exp();
        let sun = if (at + 0.5 - 13.0).abs() < 5.0 + 2.5 * season { (2.6 + 1.6 * season) * weather * light } else { 0.0 };
        let pump = (0.55 - 0.4 * season) * noise;
        let car = if date.num_days_from_ce() % 3 == 0 && (19..22).contains(&hour) { 2.4 } else { 0.0 };
        let dishes = if hour == 20 { 0.9 } else { 0.0 };
        let used = 0.25 * noise + 0.6 * peak(7.0, 1.5) + 1.1 * peak(18.5, 2.0) + pump + car + dishes;
        let into = (sun - used).clamp(0.0, POWER).min(BATTERY - charge);
        let from = (used - sun).clamp(0.0, POWER).min(charge);
        charge += into - from;
        let rest = used - sun + into - from;
        let (bought, sold) = (rest.max(0.0), (-rest).max(0.0));
        let gas = 0.12 * (1.0 - season) * (peak(6.5, 2.0) + peak(19.0, 3.0)) * noise;
        let water = 28.0 * (peak(7.0, 1.2) + 0.8 * peak(19.0, 2.0)) * noise;
        *row = [
            bought, sold, bought * 0.31, sold * 0.08, sun * 0.7, sun * 0.3, into, from, gas, if water < 0.5 { 0.0 } else { water }, pump, car, dishes, 0.05 * noise,
        ];
    }
    out
}

/// The sensors of the solar panels, the grid and the battery.
pub const SENSORS: [&str; 3] = ["sensor.solar_power", "sensor.grid_power", "sensor.battery_power"];

/// The power at a time in kW. It is on a line between the hours, with some noise.
pub fn power(at: i64) -> [f64; 3] {
    let hour = |at: i64| {
        let time = Local.timestamp_opt(at, 0).single().unwrap_or_else(Local::now);
        let [bought, sold, _, _, roof, garage, into, from, ..] = day(time.date_naive())[time.hour() as usize];
        [roof + garage, bought - sold, from - into]
    };
    let (before, after) = (hour(at - 1800), hour(at + 1800));
    let part = (at - 1800).rem_euclid(3600) as f64 / 3600.0;
    let noise = 1.0 + 0.12 * (at as f64 / 300.0 * 2.1).sin() * (at as f64 / 1900.0).cos();
    std::array::from_fn(|i| (before[i] + (after[i] - before[i]) * part) * noise)
}

/// What a panel in the demo knows about the power in a period.
pub fn power_event(range: Range) -> Value {
    let step = match range.fine_period() {
        "5minute" => 300,
        "hour" => 3600,
        _ => 86400,
    };
    let (start, end) = range.instants();
    let times = (start.timestamp()..end.timestamp().min(Local::now().timestamp() - step)).step_by(step as usize);
    let values: Vec<_> = times.map(|at| (at, power(at + step / 2))).collect();
    let rows = |index: usize| -> Value { values.iter().map(|(at, v)| json!({"start": at * 1000, "end": (at + step) * 1000, "mean": v[index]})).collect() };
    json!({
        "preferences": {"energy_sources": [
            {"type": "solar", "stat_energy_from": "demo:roof", "stat_rate": SENSORS[0]},
            {"type": "grid", "stat_energy_from": "demo:grid_in", "stat_energy_to": "demo:grid_out", "stat_rate": SENSORS[1]},
            {"type": "battery", "stat_energy_from": "demo:battery_out", "stat_energy_to": "demo:battery_in", "stat_rate": SENSORS[2]},
        ]},
        "power": {SENSORS[0]: rows(0), SENSORS[1]: rows(1), SENSORS[2]: rows(2)},
    })
}

/// What a panel in the demo knows about a period.
pub fn event(range: Range) -> Value {
    let now = Local::now();
    let period = range.period();
    let mut sums: BTreeMap<i64, [f64; 14]> = BTreeMap::new();
    for date in range.first.iter_days().take_while(|d| *d <= range.last && *d <= now.date_naive()) {
        let start = midnight(date).timestamp();
        for (hour, row) in day(date).iter().enumerate() {
            let at = start + hour as i64 * 3600;
            if at + 3600 > now.timestamp() {
                break;
            }
            let key = match period {
                Period::Hour => at,
                Period::Day => start,
                Period::Month => midnight(month_start(date, 0)).timestamp(),
            };
            for (sum, value) in sums.entry(key).or_insert([0.0; 14]).iter_mut().zip(row) {
                *sum += value;
            }
        }
    }
    let statistics: Map<String, Value> = IDS
        .iter()
        .enumerate()
        .map(|(index, id)| (format!("demo:{id}"), sums.iter().map(|(at, row)| json!({"start": at * 1000, "change": row[index]})).collect()))
        .collect();
    json!({
        "preferences": {
            "energy_sources": [
                {"type": "grid", "stat_energy_from": "demo:grid_in", "stat_energy_to": "demo:grid_out", "stat_rate": SENSORS[1], "stat_cost": "demo:cost", "stat_compensation": "demo:pay"},
                {"type": "solar", "stat_energy_from": "demo:roof", "stat_rate": SENSORS[0]},
                {"type": "solar", "stat_energy_from": "demo:garage"},
                {"type": "battery", "stat_energy_from": "demo:battery_out", "stat_energy_to": "demo:battery_in", "stat_rate": SENSORS[2]},
                {"type": "gas", "stat_energy_from": "demo:gas"},
                {"type": "water", "stat_energy_from": "demo:water"},
            ],
            "device_consumption": [
                {"stat_consumption": "demo:heat_pump", "name": "Heat pump"},
                {"stat_consumption": "demo:car", "name": "Car"},
                {"stat_consumption": "demo:dishwasher", "name": "Dishwasher", "stat_rate": "sensor.power_washer"},
                {"stat_consumption": "demo:fridge", "name": "Fridge", "stat_rate": "sensor.power_fridge"},
            ],
        },
        "names": {
            "demo:grid_in": "Grid import", "demo:grid_out": "Grid export", "demo:roof": "Roof", "demo:garage": "Garage", "demo:gas": "Gas meter",
            "demo:battery_in": "Battery charge", "demo:battery_out": "Battery discharge", "demo:water": "Water meter",
        },
        "gas": "m³",
        "water": "L",
        "statistics": statistics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meters_agree_with_each_other() {
        for text in ["2026-01-15", "2026-07-15"] {
            for row in day(text.parse().unwrap()) {
                let [bought, sold, _, _, roof, garage, into, from, _, _, pump, car, dishes, _] = row;
                let used = bought + roof + garage + from - sold - into;
                assert!(used >= pump + car + dishes - 1e-9 && row.iter().all(|v| *v >= 0.0));
                assert!(bought == 0.0 || sold == 0.0);
            }
        }
    }
}
