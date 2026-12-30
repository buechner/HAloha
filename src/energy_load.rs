//! Collects what the energy cards show for a period.
//!
//! Home Assistant answers this in several steps: which meters there are, their
//! units, and then their statistics. Only the requests and answers are handled
//! here, and not the connection.

use crate::energy::{self, Range};
use crate::store::Feed;
use chrono::Timelike;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;
use tokio::time::Instant;

const VOLUMES: [&str; 6] = ["L", "gal", "ft³", "m³", "CCF", "MCF"];
const ENERGIES: [&str; 15] =
    ["J", "kJ", "MJ", "GJ", "mWh", "Wh", "kWh", "MWh", "GWh", "TWh", "cal", "kcal", "Mcal", "Gcal", "thm"];
/// Kinds of devices, and where they are in the preferences.
const DEVICES: [(&str, &str); 3] =
    [("device", "device_consumption"), ("water device", "device_consumption_water"), ("gas device", "device_consumption_gas")];
/// Everything with a meter.
const ALL: [&str; 9] = ["grid", "solar", "home", "battery", "gas", "water", "device", "water device", "gas device"];
/// After an error.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Preferences,
    Costs,
    Registry,
    Devices,
    Areas,
    Floors,
    Units,
    Statistics,
    /// The power by the hour, for what has no finer values.
    Hours,
    Fossil,
    Forecast,
}

/// Tells to which question an answer belongs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ticket {
    run: u64,
    part: Part,
}

pub type Requests = Vec<(Value, Ticket)>;

/// What follows from an answer.
#[derive(Debug, Default)]
pub struct Reply {
    pub requests: Requests,
    /// Entities whose states the cards need.
    pub entities: Vec<String>,
    /// Everything for a feed, or an error.
    pub event: Option<(Feed, Value)>,
}

/// The few facts from the registries. They are asked for once.
#[derive(Debug, Default, Clone)]
struct Known {
    /// Entities that tell how much of the electricity is from fossil fuels.
    signals: Vec<String>,
    precision: Map<String, Value>,
    /// Entities with the IDs of their devices, until these have names.
    owners: HashMap<String, String>,
    /// Names of the devices of entities.
    names: Map<String, Value>,
    /// The IDs of the areas and devices of entities that measure a device.
    places: HashMap<String, (Option<String>, Option<String>)>,
    /// Names of the areas, and the IDs of their floors.
    areas: HashMap<String, (String, Option<String>)>,
    /// Names and levels of the floors.
    floors: HashMap<String, (String, Value)>,
}

struct Job {
    feed: Feed,
    range: Range,
    run: u64,
    /// Whether this is about the power and not about the energy.
    power: bool,
    /// Answers that are still missing.
    open: usize,
    stage: u8,
    preferences: Value,
    costs: Value,
    registry: Value,
    units: Value,
    gas: String,
    water: String,
    statistics: Map<String, Value>,
    hours: Map<String, Value>,
    fossil: Value,
    forecast: Value,
    due: Option<Instant>,
}

#[derive(Default)]
pub struct Loader {
    jobs: Vec<Job>,
    known: Option<Known>,
    runs: u64,
    /// Whether lengths are in kilometres.
    pub metric: bool,
}

/// The statistics can be there twenty minutes after each hour.
fn next_hour(minute: u32, second: u32) -> Duration {
    let minutes = if minute >= 20 { 80 - minute } else { 20 - minute };
    Duration::from_secs(u64::from(minutes * 60).saturating_sub(second.into()).max(1))
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|t| !t.is_empty())
}

fn list(value: &Value) -> impl Iterator<Item = &Value> + Clone {
    value.as_array().into_iter().flatten()
}

/// The meters of some kinds of sources, and what they cost.
fn meters(preferences: &Value, costs: &Value, kinds: &[&str]) -> Vec<String> {
    let mut ids: Vec<String> = vec![];
    let mut add = |id: Option<&str>| {
        if let Some(id) = id.filter(|id| !ids.iter().any(|known| known == id)) {
            ids.push(id.to_string());
        }
    };
    for source in list(&preferences["energy_sources"]).filter(|s| s["type"].as_str().is_some_and(|t| kinds.contains(&t))) {
        for key in energy::METERS {
            let Some(id) = text(&source[key]) else { continue };
            add(Some(id));
            add(text(&costs[id]));
        }
        add(text(&source["stat_cost"]));
        add(text(&source["stat_compensation"]));
    }
    for (_, key) in DEVICES.iter().filter(|(kind, _)| kinds.contains(kind)) {
        list(&preferences[*key]).for_each(|d| add(text(&d["stat_consumption"])));
    }
    ids
}

/// The devices for electricity, water and gas.
fn devices(preferences: &Value) -> impl Iterator<Item = &Value> {
    DEVICES.iter().flat_map(|(_, key)| list(&preferences[*key]))
}

/// The sensors for what flows right now.
fn rates(preferences: &Value) -> impl Iterator<Item = &str> {
    let sources = list(&preferences["energy_sources"]);
    let ways = sources.clone().flat_map(|s| energy::RATES.iter().map(|key| &s["power_config"][*key]));
    sources.map(|s| &s["stat_rate"]).chain(ways).chain(devices(preferences).map(|d| &d["stat_rate"])).filter_map(text)
}

/// Puts the values by the hour before the first finer one. Home Assistant keeps
/// the finer ones only for some days, and not all statistics have them.
fn fill_up(fine: &mut Map<String, Value>, hours: Map<String, Value>) {
    for (id, rows) in hours {
        let Value::Array(mut rows) = rows else { continue };
        let own = fine.remove(&id).and_then(|v| if let Value::Array(own) = v { Some(own) } else { None }).unwrap_or_default();
        if let Some(first) = own.first().and_then(|r| r["start"].as_f64()) {
            let before = rows.iter().position(|r| r["end"].as_f64().is_none_or(|end| end > first)).unwrap_or(rows.len());
            rows.truncate(before);
        }
        rows.extend(own);
        fine.insert(id, rows.into());
    }
}

impl Job {
    fn request(&mut self, out: &mut Requests, message: Value, part: Part) {
        self.open += 1;
        out.push((message, Ticket { run: self.run, part }));
    }

    fn start(&mut self, out: &mut Requests, run: u64, known: bool) {
        (self.run, self.open, self.stage) = (run, 0, 0);
        self.statistics.clear();
        (self.fossil, self.forecast) = (Value::Null, Value::Null);
        self.due = None;
        self.request(out, json!({"type": "energy/get_prefs"}), Part::Preferences);
        if self.power {
            return;
        }
        self.request(out, json!({"type": "energy/info"}), Part::Costs);
        if !known {
            self.request(out, json!({"type": "config/entity_registry/list_for_display"}), Part::Registry);
        }
    }

    fn unit(&self, id: &str, key: &str) -> Option<&str> {
        list(&self.units).find(|m| m["statistic_id"] == id).and_then(|m| m[key].as_str())
    }

    /// The unit of the sources of one kind if they all have the same.
    fn common_unit(&self, kind: &str, allowed: &[&str]) -> Option<String> {
        let ids = list(&self.preferences["energy_sources"]).filter(|s| s["type"] == kind).filter_map(|s| s["stat_energy_from"].as_str());
        let mut units = ids.map(|id| self.unit(id, "display_unit_of_measurement"));
        let first = units.next()??;
        (allowed.contains(&first) && units.all(|u| u == Some(first))).then(|| first.to_string())
    }

    fn set_units(&mut self, metric: bool) {
        let gas = meters(&self.preferences, &Value::Null, &["gas"]);
        let class = gas.iter().filter_map(|id| self.unit(id, "unit_class")).find(|c| matches!(*c, "volume" | "energy"));
        self.gas = if class == Some("energy") {
            let electric = meters(&self.preferences, &Value::Null, &["grid", "solar", "home", "battery", "device"]);
            let shared = gas.iter().any(|id| electric.contains(id));
            self.common_unit("gas", &ENERGIES).filter(|_| !shared).unwrap_or_else(|| "kWh".into())
        } else {
            self.common_unit("gas", &VOLUMES).unwrap_or_else(|| if metric { "m³" } else { "ft³" }.into())
        };
        self.water = self.common_unit("water", &VOLUMES).unwrap_or_else(|| if metric { "L" } else { "gal" }.into());
    }

    /// Asks for the statistics, now that their units are known.
    fn ask_statistics(&mut self, out: &mut Requests, known: &Known) {
        let (start, end) = self.range.instants();
        let period = self.range.period().name();
        let message = |ids: &[String], units: Value| {
            json!({
                "type": "recorder/statistics_during_period",
                "start_time": start.to_rfc3339(), "end_time": end.to_rfc3339(),
                "statistic_ids": ids, "period": period, "types": ["change"], "units": units,
            })
        };
        let mut main = meters(&self.preferences, &self.costs, &["grid", "solar", "home", "battery", "gas", "device", "gas device"]);
        let mut units = json!({"energy": "kWh"});
        if VOLUMES.contains(&self.gas.as_str()) {
            units["volume"] = self.gas.as_str().into();
        } else if self.gas != "kWh" {
            let mut gas = meters(&self.preferences, &Value::Null, &["gas device"]);
            gas.extend(list(&self.preferences["energy_sources"]).filter(|s| s["type"] == "gas").filter_map(|s| s["stat_energy_from"].as_str()).map(str::to_string));
            main.retain(|id| !gas.contains(id));
            let own = json!({"energy": self.gas});
            self.request(out, message(&gas, own), Part::Statistics);
        }
        if !main.is_empty() {
            self.request(out, message(&main, units), Part::Statistics);
        }
        let water = meters(&self.preferences, &self.costs, &["water", "water device"]);
        if !water.is_empty() {
            let units = json!({"volume": self.water});
            self.request(out, message(&water, units), Part::Statistics);
        }
        let signal = known.signals.iter().find(|id| self.unit(id, "display_unit_of_measurement") == Some("%"));
        if let Some(signal) = signal {
            let grid: Vec<&str> =
                list(&self.preferences["energy_sources"]).filter(|s| s["type"] == "grid").filter_map(|s| text(&s["stat_energy_from"])).collect();
            let message = json!({
                "type": "energy/fossil_energy_consumption",
                "start_time": start.to_rfc3339(), "end_time": end.to_rfc3339(),
                "energy_statistic_ids": grid, "co2_statistic_id": signal, "period": period,
            });
            self.request(out, message, Part::Fossil);
        }
        if list(&self.preferences["energy_sources"]).any(|s| list(&s["config_entry_solar_forecast"]).next().is_some()) {
            self.request(out, json!({"type": "energy/solar_forecast"}), Part::Forecast);
        }
    }

    /// Asks for the power of the sources.
    fn ask_power(&mut self, reply: &mut Reply) {
        let rates: BTreeSet<&str> = list(&self.preferences["energy_sources"]).filter_map(|s| text(&s["stat_rate"])).collect();
        let ids: Vec<String> = rates.into_iter().map(str::to_string).collect();
        if ids.is_empty() {
            return;
        }
        let (start, end) = self.range.instants();
        let message = |period: &str| {
            json!({
                "type": "recorder/statistics_during_period",
                "start_time": start.to_rfc3339(), "end_time": end.to_rfc3339(),
                "statistic_ids": ids, "period": period, "types": ["mean"], "units": {"power": "kW"},
            })
        };
        let out = &mut reply.requests;
        self.request(out, json!({"type": "recorder/get_statistics_metadata", "statistic_ids": ids}), Part::Units);
        let period = self.range.fine_period();
        self.request(out, message(period), Part::Statistics);
        if period == "5minute" {
            self.request(out, message("hour"), Part::Hours);
        }
        reply.entities = ids.iter().filter(|id| !id.contains(':')).cloned().collect();
    }

    fn names(&self) -> Map<String, Value> {
        list(&self.units).filter_map(|m| Some((m["statistic_id"].as_str()?.to_string(), text(&m["name"])?.into()))).collect()
    }

    fn power_event(&mut self) -> Value {
        let mut power = std::mem::take(&mut self.statistics);
        fill_up(&mut power, std::mem::take(&mut self.hours));
        json!({"preferences": self.preferences, "names": self.names(), "power": power})
    }

    /// When it is worth to load this again.
    fn plan(&mut self, now: Instant) {
        let clock = crate::zones::Local::now();
        if self.range.instants().1 > clock {
            self.due = Some(now + next_hour(clock.minute(), clock.second()));
        }
    }

    fn event(&mut self, known: &Known) -> Value {
        json!({
            "preferences": self.preferences,
            "costs": self.costs,
            "names": self.names(),
            "devices": known.names,
            "rooms": known.rooms(),
            "floors": known.levels(),
            "precision": known.precision,
            "gas": self.gas,
            "water": self.water,
            "statistics": std::mem::take(&mut self.statistics),
            "fossil": self.fossil.take(),
            "forecast": self.forecast.take(),
        })
    }
}

impl Known {
    fn learn(&mut self, registry: &Value, preferences: &Value) {
        let ids: BTreeSet<String> = meters(preferences, &Value::Null, &ALL).into_iter().collect();
        let unnamed: BTreeSet<&str> =
            devices(preferences).filter(|d| text(&d["name"]).is_none()).flat_map(|d| [&d["stat_consumption"], &d["stat_rate"]]).filter_map(text).collect();
        let devices: BTreeSet<&str> = devices(preferences).flat_map(|d| [&d["stat_consumption"], &d["stat_rate"]]).filter_map(text).collect();
        for entry in list(&registry["entities"]) {
            let Some(id) = entry["ei"].as_str() else { continue };
            if entry["pl"] == "co2signal" {
                self.signals.push(id.to_string());
            }
            if ids.contains(id) && entry["dp"].is_number() {
                self.precision.insert(id.to_string(), entry["dp"].clone());
            }
            if let Some(device) = text(&entry["di"]).filter(|_| unnamed.contains(id)) {
                self.owners.insert(id.to_string(), device.to_string());
            }
            let place = [&entry["ai"], &entry["di"]].map(|v| text(v).map(str::to_string));
            if devices.contains(id) && place.iter().any(Option::is_some) {
                let [area, device] = place;
                self.places.insert(id.to_string(), (area, device));
            }
        }
    }

    fn name(&mut self, devices: &Value) {
        for (entity, id) in std::mem::take(&mut self.owners) {
            let device = list(devices).find(|d| d["id"] == *id).unwrap_or(&Value::Null);
            if let Some(name) = text(&device["name_by_user"]).or(text(&device["name"])) {
                self.names.insert(entity, name.into());
            }
        }
        // An entity is where its device is, unless it has an area of its own.
        for (area, id) in self.places.values_mut().filter(|p| p.0.is_none()) {
            let device = list(devices).find(|d| d["id"].as_str() == id.as_deref());
            *area = device.and_then(|d| text(&d["area_id"])).map(str::to_string);
        }
    }

    /// Names of the areas of entities.
    fn rooms(&self) -> Map<String, Value> {
        let rooms = self.places.iter().filter_map(|(entity, (area, _))| Some((entity.clone(), self.areas.get(area.as_ref()?)?.0.as_str().into())));
        rooms.collect()
    }

    /// Names and levels of the floors, by the names of the areas on them.
    fn levels(&self) -> Map<String, Value> {
        let used = |id: &String| self.places.values().any(|p| p.0.as_ref() == Some(id));
        let areas = self.areas.iter().filter(|(id, _)| used(id));
        areas.filter_map(|(_, (name, floor))| Some((name.clone(), json!(self.floors.get(floor.as_ref()?)?)))).collect()
    }
}

impl Loader {
    /// Starts to load a feed.
    pub fn want(&mut self, feed: &Feed) -> Requests {
        let (Feed::Energy { start, end } | Feed::Power { start, end }) = feed else { return vec![] };
        let Some(range) = Range::parse(start, end) else { return vec![] };
        if self.jobs.iter().any(|job| job.feed == *feed) {
            return vec![];
        }
        self.runs += 1;
        let mut job = Job {
            feed: feed.clone(),
            range,
            run: 0,
            power: matches!(feed, Feed::Power { .. }),
            open: 0,
            stage: 0,
            preferences: Value::Null,
            costs: Value::Null,
            registry: Value::Null,
            units: Value::Null,
            gas: String::new(),
            water: String::new(),
            statistics: Map::new(),
            hours: Map::new(),
            fossil: Value::Null,
            forecast: Value::Null,
            due: None,
        };
        let mut out = vec![];
        job.start(&mut out, self.runs, self.known.is_some());
        self.jobs.push(job);
        out
    }

    pub fn retain(&mut self, keep: impl Fn(&Feed) -> bool) {
        self.jobs.retain(|job| keep(&job.feed));
    }

    /// Loads again what is due.
    pub fn refresh(&mut self, now: Instant) -> Requests {
        let mut out = vec![];
        for job in self.jobs.iter_mut().filter(|job| job.due.is_some_and(|due| due <= now)) {
            self.runs += 1;
            job.start(&mut out, self.runs, self.known.is_some());
        }
        out
    }

    pub fn answer(&mut self, ticket: Ticket, result: Result<Value, Value>, now: Instant) -> Reply {
        let mut reply = Reply::default();
        // An answer for a period that is no longer shown is dropped.
        let Some(job) = self.jobs.iter_mut().find(|job| job.run == ticket.run && job.open > 0) else { return reply };
        job.open -= 1;
        match (ticket.part, result) {
            (Part::Preferences, Ok(answer)) => job.preferences = answer,
            (Part::Preferences, Err(error)) if error["code"] == "not_found" => {
                (job.preferences, job.open) = (json!({}), 0);
                let event = job.event(&Known::default());
                reply.event = Some((job.feed.clone(), event));
                return reply;
            }
            (Part::Hours, answer) => {
                if let Ok(Value::Object(hours)) = answer {
                    job.hours = hours;
                }
            }
            (Part::Preferences | Part::Units | Part::Statistics, Err(error)) => {
                job.open = 0;
                job.due = Some(now + AGAIN);
                let text = error["message"].as_str().unwrap_or("unknown error");
                reply.event = Some((job.feed.clone(), json!({"error": text})));
                return reply;
            }
            (Part::Costs, answer) => job.costs = answer.unwrap_or_default()["cost_sensors"].take(),
            (Part::Registry, answer) => job.registry = answer.unwrap_or_default(),
            (Part::Devices, answer) => {
                self.known.get_or_insert_default().name(&answer.unwrap_or_default());
            }
            (Part::Areas, answer) => {
                let answer = answer.unwrap_or_default();
                let named = list(&answer).filter_map(|a| Some((text(&a["area_id"])?.to_string(), (text(&a["name"])?.to_string(), text(&a["floor_id"]).map(str::to_string)))));
                self.known.get_or_insert_default().areas = named.collect();
            }
            (Part::Floors, answer) => {
                let answer = answer.unwrap_or_default();
                let named = list(&answer).filter_map(|f| Some((text(&f["floor_id"])?.to_string(), (text(&f["name"])?.to_string(), f["level"].clone()))));
                self.known.get_or_insert_default().floors = named.collect();
            }
            (Part::Units, Ok(answer)) => job.units = answer,
            (Part::Statistics, Ok(answer)) => {
                if let Value::Object(more) = answer {
                    job.statistics.extend(more);
                }
            }
            (Part::Fossil, answer) => job.fossil = answer.unwrap_or_default(),
            (Part::Forecast, answer) => job.forecast = answer.unwrap_or_default(),
        }
        if job.open > 0 {
            return reply;
        }
        if job.power {
            if job.stage == 0 {
                job.stage = 1;
                job.ask_power(&mut reply);
            }
            if job.open == 0 {
                job.plan(now);
                reply.event = Some((job.feed.clone(), job.power_event()));
            }
            return reply;
        }
        if job.stage == 0 {
            let registry = job.registry.take();
            let preferences = &job.preferences;
            let known = self.known.get_or_insert_with(|| {
                let mut known = Known::default();
                known.learn(&registry, preferences);
                known
            });
            let mut ids = meters(preferences, &job.costs, &ALL);
            let charge = list(&preferences["energy_sources"]).flat_map(|s| [text(&s["stat_soc"]), text(&s["entity_capacity"])]).flatten().map(str::to_string);
            reply.entities = ids.iter().cloned().chain(charge).chain(rates(preferences).map(str::to_string)).filter(|id| !id.contains(':')).collect();
            ids.extend(known.signals.iter().cloned());
            job.stage = 1;
            if !ids.is_empty() {
                let message = json!({"type": "recorder/get_statistics_metadata", "statistic_ids": ids});
                job.request(&mut reply.requests, message, Part::Units);
                if !known.owners.is_empty() || known.places.values().any(|p| p.0.is_none()) {
                    job.request(&mut reply.requests, json!({"type": "config/device_registry/list"}), Part::Devices);
                }
                if !known.places.is_empty() && known.areas.is_empty() {
                    job.request(&mut reply.requests, json!({"type": "config/area_registry/list"}), Part::Areas);
                    job.request(&mut reply.requests, json!({"type": "config/floor_registry/list"}), Part::Floors);
                }
                return reply;
            }
        }
        let known = self.known.get_or_insert_default();
        if job.stage == 1 {
            job.stage = 2;
            job.set_units(self.metric);
            job.ask_statistics(&mut reply.requests, known);
            if job.open > 0 {
                return reply;
            }
        }
        job.plan(now);
        reply.event = Some((job.feed.clone(), job.event(known)));
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(day: &str) -> Feed {
        Feed::Energy { start: day.into(), end: day.into() }
    }

    fn preferences() -> Value {
        json!({
            "energy_sources": [
                {"type": "grid", "stat_energy_from": "sensor.in", "stat_energy_to": null, "stat_cost": null},
                {"type": "gas", "stat_energy_from": "sensor.gas", "stat_cost": "test:gas_cost"},
                {"type": "battery", "stat_energy_from": "sensor.out", "stat_energy_to": "sensor.in2", "stat_soc": "sensor.charge", "entity_capacity": "sensor.size"},
                {"type": "water", "stat_energy_from": "sensor.water"},
            ],
            "device_consumption": [{"stat_consumption": "sensor.pump"}, {"stat_consumption": "test:oven", "name": "Oven"}],
            "device_consumption_water": [{"stat_consumption": "sensor.shower", "stat_rate": "sensor.flow"}],
            "device_consumption_gas": [{"stat_consumption": "sensor.stove"}],
        })
    }

    /// Answers all requests, and returns the types that were asked for.
    fn run(loader: &mut Loader, mut open: Requests, answer: impl Fn(&Value) -> Result<Value, Value>) -> (Vec<Value>, Vec<String>, Option<(Feed, Value)>) {
        let (mut asked, mut entities) = (vec![], vec![]);
        while !open.is_empty() {
            let (message, ticket) = open.remove(0);
            let reply = loader.answer(ticket, answer(&message), Instant::now());
            asked.push(message);
            open.extend(reply.requests);
            entities.extend(reply.entities);
            if reply.event.is_some() {
                return (asked, entities, reply.event);
            }
        }
        (asked, entities, None)
    }

    fn answer(message: &Value) -> Result<Value, Value> {
        let unit = |id: &str, class: &str, unit: &str| json!({"statistic_id": id, "unit_class": class, "display_unit_of_measurement": unit, "name": null});
        Ok(match message["type"].as_str().unwrap() {
            "energy/get_prefs" => preferences(),
            "energy/info" => json!({"cost_sensors": {"sensor.in": "sensor.in_cost"}}),
            "config/entity_registry/list_for_display" => json!({"entities": [
                {"ei": "sensor.pump", "di": "d1"}, {"ei": "sensor.gas", "dp": 1}, {"ei": "sensor.co2", "pl": "co2signal"}, {"ei": "sensor.x", "dp": 2},
            ]}),
            "config/device_registry/list" => json!([{"id": "d1", "name": "Pump", "name_by_user": "Heat pump", "area_id": "cellar"}]),
            "config/area_registry/list" => json!([{"area_id": "cellar", "name": "Cellar", "floor_id": "low"}, {"area_id": "attic", "name": "Attic"}]),
            "config/floor_registry/list" => json!([{"floor_id": "low", "name": "Basement", "level": -1}, {"floor_id": "up", "name": "Upstairs", "level": 1}]),
            "recorder/get_statistics_metadata" => json!([
                unit("sensor.gas", "volume", "ft³"), unit("sensor.water", "volume", "m³"), unit("sensor.co2", "", "%"),
            ]),
            "recorder/statistics_during_period" => {
                let id = message["statistic_ids"][0].as_str().unwrap();
                json!({id: [{"start": 0, "end": 1, "change": 1.5}]})
            }
            "energy/fossil_energy_consumption" => json!({"a": 2.0}),
            other => panic!("{other}"),
        })
    }

    #[test]
    fn loads_in_steps() {
        let mut loader = Loader { metric: true, ..Default::default() };
        let first = loader.want(&feed("2026-12-01"));
        assert!(loader.want(&feed("2026-12-01")).is_empty());
        let (asked, entities, event) = run(&mut loader, first, answer);
        let types: Vec<&str> = asked.iter().map(|m| m["type"].as_str().unwrap()).collect();
        assert_eq!(types[3..], [
            "recorder/get_statistics_metadata", "config/device_registry/list", "config/area_registry/list", "config/floor_registry/list", "recorder/statistics_during_period",
            "recorder/statistics_during_period", "energy/fossil_energy_consumption",
        ]);
        assert_eq!(asked[7]["units"], json!({"energy": "kWh", "volume": "ft³"}));
        assert_eq!(asked[7]["statistic_ids"], json!(["sensor.in", "sensor.in_cost", "sensor.gas", "test:gas_cost", "sensor.out", "sensor.in2", "sensor.pump", "test:oven", "sensor.stove"]));
        assert_eq!((&asked[8]["units"], &asked[8]["statistic_ids"]), (&json!({"volume": "m³"}), &json!(["sensor.water", "sensor.shower"])));
        assert_eq!(asked[9]["energy_statistic_ids"], json!(["sensor.in"]));
        assert!(entities.contains(&"sensor.size".into()) && entities.contains(&"sensor.charge".into()) && !entities.contains(&"test:oven".into()));
        let event = event.unwrap().1;
        assert_eq!(event["devices"], json!({"sensor.pump": "Heat pump"}));
        assert_eq!((&event["rooms"], &event["floors"]), (&json!({"sensor.pump": "Cellar"}), &json!({"Cellar": ["Basement", -1]})));
        assert!(entities.contains(&"sensor.flow".into()));
        assert_eq!(event["precision"], json!({"sensor.gas": 1}));
        assert_eq!(event["statistics"].as_object().unwrap().len(), 2);
        // The registries are asked for only once, and a past day only once at all.
        let second = loader.want(&feed("2026-12-02"));
        assert_eq!(second.len(), 2);
        assert!(loader.refresh(Instant::now() + Duration::from_secs(9000)).is_empty());
        loader.retain(|f| *f == feed("2026-12-01"));
        assert!(run(&mut loader, second, answer).2.is_none());
    }

    #[test]
    fn today_is_loaded_again() {
        let mut loader = Loader::default();
        let requests = loader.want(&feed(&crate::zones::Local::now().date_naive().to_string()));
        assert!(run(&mut loader, requests, answer).2.is_some());
        assert!(loader.refresh(Instant::now()).is_empty());
        assert_eq!(loader.refresh(Instant::now() + Duration::from_secs(3700)).len(), 2);
        assert_eq!([(5, 0), (19, 30), (20, 0), (59, 59)].map(|(m, s)| next_hour(m, s).as_secs()), [900, 30, 3600, 1201]);
    }

    #[test]
    fn without_preferences_and_with_errors() {
        let mut loader = Loader::default();
        let requests = loader.want(&feed("2026-12-01"));
        let event = run(&mut loader, requests, |_| Err(json!({"code": "not_found"}))).2.unwrap().1;
        assert_eq!((&event["preferences"], event.get("error")), (&json!({}), None));
        let requests = loader.want(&feed("2026-12-02"));
        let event = run(&mut loader, requests, |_| Err(json!({"message": "no"}))).2.unwrap().1;
        assert_eq!(event, json!({"error": "no"}));
        assert!(!loader.refresh(Instant::now() + Duration::from_secs(61)).is_empty());
    }

    #[test]
    fn power_has_finer_values() {
        let mut loader = Loader::default();
        let day = |first: &str| Feed::Power { start: first.into(), end: "2026-12-01".into() };
        let requests = loader.want(&day("2026-12-01"));
        let (asked, entities, event) = run(&mut loader, requests, |m| {
            let row = |start: i64, end: i64, mean: f64| json!({"start": start, "end": end, "mean": mean});
            Ok(match (m["type"].as_str().unwrap(), m["period"].as_str()) {
                ("energy/get_prefs", _) => json!({"energy_sources": [
                    {"type": "grid", "stat_energy_from": "test:in", "stat_rate": "sensor.grid"}, {"type": "solar", "stat_energy_from": "test:sun", "stat_rate": "test:sun_power"},
                ]}),
                (_, Some("5minute")) => json!({"sensor.grid": [row(65, 70, 3.0)]}),
                (_, Some("hour")) => json!({"sensor.grid": [row(0, 60, 1.0), row(60, 120, 2.0)], "test:sun_power": [row(0, 60, 4.0)]}),
                _ => json!([{"statistic_id": "test:sun_power", "name": "Roof"}]),
            })
        });
        assert_eq!((asked.len(), &asked[2]["units"], entities), (4, &json!({"power": "kW"}), vec!["sensor.grid".to_string()]));
        let event = event.unwrap().1;
        let means = |id: &str| event["power"][id].as_array().unwrap().iter().map(|r| r["mean"].as_f64().unwrap()).collect::<Vec<_>>();
        // The second hour would overlap the finer value.
        assert_eq!((means("sensor.grid"), means("test:sun_power"), &event["names"]["test:sun_power"]), (vec![1.0, 3.0], vec![4.0], &json!("Roof")));
        // Nothing is asked twice, and long periods have no finer values.
        let requests = loader.want(&day("2026-10-01"));
        let (asked, ..) = run(&mut loader, requests, |m| Ok(if m["type"] == "energy/get_prefs" { json!({"energy_sources": [{"type": "home", "stat_rate": "sensor.home"}]}) } else { json!({}) }));
        assert_eq!((asked.len(), &asked[2]["period"]), (3, &json!("hour")));
    }

    #[test]
    fn gas_as_energy() {
        let mut loader = Loader::default();
        let requests = loader.want(&feed("2026-12-01"));
        let (asked, ..) = run(&mut loader, requests, |m| {
            if m["type"] == "recorder/get_statistics_metadata" {
                return Ok(json!([{"statistic_id": "sensor.gas", "unit_class": "energy", "display_unit_of_measurement": "MJ"}]));
            }
            answer(m)
        });
        let statistics: Vec<&Value> = asked.iter().filter(|m| m["type"] == "recorder/statistics_during_period").collect();
        assert_eq!((&statistics[0]["units"], &statistics[0]["statistic_ids"]), (&json!({"energy": "MJ"}), &json!(["sensor.stove", "sensor.gas"])));
        assert_eq!(statistics[2]["units"], json!({"volume": "gal"}));
    }
}
