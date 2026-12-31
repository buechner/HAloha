//! A built-in dashboard that works without Home Assistant.

use crate::links;
use crate::areas;
use crate::client::{Command, Event};
use crate::demo_energy;
use crate::demo_media;
use crate::targets;
use crate::energy::Range;
use crate::features::hue_color;
use crate::pictures;
use crate::store::Feed;
use crate::summaries::{self, Summaries};
use chrono::{Duration, Timelike, Utc};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

const RADIO: &str = "media_player.radio";

pub struct Demo {
    states: RefCell<HashMap<String, String>>,
    /// Seconds of the song that have been played, and when that was.
    position: Cell<(f64, f64)>,
    /// The tasks of the to-do list.
    tasks: RefCell<Vec<Value>>,
    /// The events, with their calendars.
    occasions: RefCell<Vec<(String, Value)>>,
    /// The timers of the list of timers.
    timers: RefCell<Vec<Value>>,
    /// What the open view asked for.
    feeds: RefCell<Vec<Feed>>,
}

fn now() -> f64 {
    Utc::now().timestamp_millis() as f64 / 1000.0
}

impl Demo {
    pub fn start() -> (Self, Vec<Event>) {
        let mut data: Value = serde_json::from_str(include_str!("../assets/demo/demo.json")).expect("demo data");
        crate::button_templates::expand(&mut data["dashboard"]);
        for (id, power) in demo_energy::SENSORS.iter().zip(demo_energy::power(Utc::now().timestamp())) {
            data["states"][id]["s"] = format!("{power:.2}").into();
        }
        let states = data["states"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(id, s)| (id.clone(), s["s"].as_str().unwrap_or("").to_string()))
            .collect();
        let needed = areas::needed(&data["dashboard"]);
        let rooms = areas::build(&needed, &data["areas"], &Value::Null, &json!({"entities": data["entities"]}));
        let all: Vec<Value> = data["states"].as_object().into_iter().flatten().map(|(id, s)| json!({"entity_id": id, "attributes": s["a"]})).collect();
        let summed = summaries::wanted(&data["dashboard"]);
        let summaries = Summaries::find(&summed, &summaries::known(&all.into()), &json!({"entities": data["entities"]}), &data["areas"]);
        let wanted = targets::wanted(&data["dashboard"]);
        let targets = targets::resolve(&wanted, &data["areas"], &Value::Null, &json!({"entities": data["entities"]}));
        let mut links = links::wanted(&data["dashboard"]);
        let mut known = links.take_views("lovelace", &data["dashboard"]);
        known.extend(links.rooms(&data["areas"], &Value::Null, &json!({"entities": data["entities"]})));
        let mut events = vec![
            Event::Connected,
            Event::Config(json!({"currency": "EUR", "location_name": "Home"})),
            Event::Dashboard { url_path: None, config: data["dashboard"].clone() },
            Event::StatesReset,
            Event::Links(known),
            Event::User(None, true),
            Event::Summaries(summaries),
            Event::Areas(rooms),
            Event::Targets(targets),
            Event::States(json!({"a": data["states"]})),
            Event::States(json!({"c": {RADIO: {"+": {"a": {"media_position_updated_at": Utc::now().to_rfc3339()}}}}})),
        ];
        for feed in crate::client::feeds_of(&data["dashboard"]) {
            let event = feed_event(&feed);
            events.push(Event::Feed(feed, event));
        }
        let position = data["states"][RADIO]["a"]["media_position"].as_f64().unwrap_or(0.0);
        (Self { states: RefCell::new(states), position: Cell::new((position, now())), tasks: RefCell::new(tasks()), timers: RefCell::new(timers()), occasions: RefCell::new(occasions()), feeds: Default::default() }, events)
    }

    /// Answers a command the way Home Assistant would, with a state change.
    pub fn answer(&self, command: &Command) -> Vec<Event> {
        if let Command::Feeds(feeds) = command {
            self.feeds.replace(feeds.clone());
            return feeds.iter().map(|feed| self.feed(feed)).collect();
        }
        if let Command::Change { message, moves } = command {
            if let Some(kind) = message["type"].as_str().and_then(|t| t.strip_prefix("calendar/event/")) {
                self.change_occasions(kind, message);
                let feeds = self.feeds.borrow();
                let changed = feeds.iter().filter(|f| matches!(f, Feed::Calendar { .. })).map(|f| self.feed(f));
                return changed.chain([Event::Change { moves: None, result: Ok(()) }]).collect();
            }
            let (service, data) = match message["service"].as_str() {
                Some(service) => (service, &message["service_data"]),
                None => ("move", message),
            };
            let entity = data["entity_id"].as_str().unwrap_or("").to_string();
            let change = Event::Feed(Feed::Todo { entity }, self.change_tasks(service, data));
            return vec![change, Event::Change { moves: moves.clone(), result: Ok(()) }];
        }
        if let Command::Ask { message, ticket } = command {
            if message["type"] != "call_service" {
                return vec![Event::Answer { ticket: *ticket, result: Ok(demo_media::answer(message)) }];
            }
            let mut events = vec![Event::Answer { ticket: *ticket, result: Ok(Value::Null) }];
            if message["service"] == "join" {
                let mut group = message["service_data"]["group_members"].clone();
                if let Some(group) = group.as_array_mut().filter(|g| !g.is_empty()) {
                    group.insert(0, message["target"]["entity_id"].clone());
                }
                events.push(Event::States(json!({"c": {RADIO: {"+": {"a": {"group_members": group}}}}})));
            }
            return events;
        }
        vec![self.answer_one(command)]
    }

    fn feed(&self, feed: &Feed) -> Event {
        let event = match feed {
            Feed::Calendar { entity, .. } => occasions_of(&self.occasions.borrow(), entity),
            Feed::Timers { .. } => json!({"type": "timers", "timers": *self.timers.borrow()}),
            _ => feed_event(feed),
        };
        Event::Feed(feed.clone(), event)
    }

    fn change_timers(&self, service: &str, data: &Value) {
        let mut timers = self.timers.borrow_mut();
        let now = now();
        if service == "create_timer" {
            let part = |key: &str| data["duration"][key].as_f64().unwrap_or(0.0);
            let seconds = part("hours") * 3600.0 + part("minutes") * 60.0 + part("seconds");
            let id = format!("{now}");
            timers.push(timer(&id, data["name"].as_str(), seconds, seconds, true));
            return;
        }
        let end = |timer: &Value| timer["finishes_at"].as_str().and_then(crate::format::parse_time).unwrap_or(now);
        timers.retain_mut(|timer| {
            if timer["timer_id"] != data["timer_id"] {
                return true;
            }
            match service {
                "pause_timer" => {
                    timer["paused_remaining"] = (end(timer) - now).max(0.0).into();
                    timer["status"] = "paused".into();
                }
                "unpause_timer" => {
                    timer["finishes_at"] = moment(now + timer["paused_remaining"].as_f64().unwrap_or(0.0));
                    timer["status"] = "active".into();
                }
                "add_time" => {
                    timer["finishes_at"] = moment(end(timer) + 60.0);
                    timer["paused_remaining"] = (timer["paused_remaining"].as_f64().unwrap_or(0.0) + 60.0).into();
                    timer["total_duration"] = (timer["total_duration"].as_f64().unwrap_or(0.0) + 60.0).into();
                }
                _ => return false,
            }
            true
        });
    }

    /// The demo shows an event that repeats only once.
    fn change_occasions(&self, kind: &str, message: &Value) {
        let mut occasions = self.occasions.borrow_mut();
        if kind != "create" {
            occasions.retain(|(_, event)| event["uid"] != message["uid"]);
        }
        if kind != "delete" {
            let mut event = message["event"].clone();
            event["start"] = event["dtstart"].take();
            event["end"] = event["dtend"].take();
            event["uid"] = format!("{}", now()).into();
            occasions.push((message["entity_id"].as_str().unwrap_or("").into(), event));
        }
    }

    fn change_tasks(&self, service: &str, data: &Value) -> Value {
        let mut tasks = self.tasks.borrow_mut();
        match service {
            "add_item" => {
                let id = format!("{}", now());
                let due = data.get("due_datetime").unwrap_or(&data["due_date"]);
                tasks.push(json!({
                    "uid": id, "summary": data["item"], "status": "needs_action", "description": data["description"], "due": due,
                }));
            }
            "update_item" => {
                for task in tasks.iter_mut().filter(|t| t["uid"] == data["item"]) {
                    let names = [("status", "status"), ("rename", "summary"), ("description", "description"), ("due_date", "due"), ("due_datetime", "due")];
                    for (name, field) in names {
                        if let Some(value) = data.get(name) {
                            task[field] = value.clone();
                        }
                    }
                }
            }
            "move" => {
                if let Some(from) = tasks.iter().position(|t| t["uid"] == data["uid"]) {
                    let task = tasks.remove(from);
                    let to = tasks.iter().position(|t| t["uid"] == data["previous_uid"]).map_or(0, |i| i + 1);
                    tasks.insert(to, task);
                }
            }
            "remove_item" => tasks.retain(|t| !data["item"].as_array().is_some_and(|ids| ids.contains(&t["uid"]))),
            _ => {}
        }
        json!({"items": *tasks})
    }

    fn answer_one(&self, command: &Command) -> Event {
        if let Command::LoadImage(request) = command {
            let picture: &[u8] = match request.source.trim_start_matches(pictures::SIGNED) {
                "/demo/cover" => include_bytes!("../assets/demo/cover.svg"),
                "/demo/anna" => include_bytes!("../assets/demo/anna.svg"),
                "/demo/plant" => include_bytes!("../assets/demo/plant.svg"),
                _ => include_bytes!("../assets/demo/floor.svg"),
            };
            let picture = pictures::decode(picture.to_vec(), request.width, request.colors, request.fit.as_ref()).map_err(|e| e.to_string());
            return Event::Image(request.clone(), picture);
        }
        let Command::CallService { service, data, target, .. } = command else {
            return Event::CallFailed("The demo has only one dashboard".into());
        };
        if let Some(entity) = data["entity_id"].as_str().filter(|id| id.starts_with("todo.")) {
            return Event::Feed(Feed::Todo { entity: entity.into() }, self.change_tasks(service, data));
        }
        if let Some(entity) = data["entity_id"].as_str().filter(|id| id.starts_with("timer_list.")) {
            self.change_timers(service, data);
            return self.feed(&Feed::Timers { entity: entity.into() });
        }
        let ids = target.as_ref().map_or(&data["entity_id"], |t| &t["entity_id"]);
        let ids: Vec<&str> = match ids {
            Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
            id => id.as_str().into_iter().collect(),
        };
        let mut changes = serde_json::Map::new();
        for id in ids {
            let mut states = self.states.borrow_mut();
            let Some(state) = states.get_mut(id) else { continue };
            // A dial also sends a value, which becomes an attribute.
            let mut value = json!({});
            if let Some(temperature) = data.get("temperature") {
                value["temperature"] = temperature.clone();
            }
            if let Some(humidity) = data.get("humidity") {
                value["humidity"] = humidity.clone();
            }
            if let Some(percent) = data["brightness_pct"].as_f64() {
                value["brightness"] = (percent * 2.55).round().into();
            }
            if let Some(position) = data["position"].as_f64() {
                *state = if position > 0.0 { "open" } else { "closed" }.to_string();
                value["current_position"] = position.into();
            }
            if let (Some(hue), Some(saturation)) = (data["hs_color"][0].as_f64(), data["hs_color"][1].as_f64()) {
                value["hs_color"] = data["hs_color"].clone();
                value["rgb_color"] = json!(hue_color(hue, saturation));
            }
            if let Some(percent) = data["percentage"].as_f64() {
                *state = if percent > 0.0 { "on" } else { "off" }.to_string();
                value["percentage"] = percent.into();
            }
            if let Some(day) = data["date"].as_str() {
                *state = day.to_string();
            }
            if let Some(mode) = data["hvac_mode"].as_str() {
                *state = mode.to_string();
                value["hvac_action"] = if mode == "off" { "off" } else { "heating" }.into();
            }
            if let Some(volume) = data.get("volume_level") {
                value["volume_level"] = volume.clone();
            }
            for key in ["source", "sound_mode"] {
                if let Some(chosen) = data.get(key) {
                    value[key] = chosen.clone();
                }
            }
            if let Some(muted) = data.get("is_volume_muted") {
                value["is_volume_muted"] = muted.clone();
            }
            if id == RADIO && service == "play_media" {
                value = demo_media::played(data["media_content_id"].as_str().unwrap_or(""));
            }
            if id == RADIO {
                let (position, at) = self.position.get();
                let position = match service.as_str() {
                    "media_seek" => data["seek_position"].as_f64().unwrap_or(position),
                    "media_previous_track" | "media_next_track" | "turn_on" | "play_media" => 0.0,
                    _ if state == "playing" => position + now() - at,
                    _ => position,
                };
                self.position.set((position, now()));
                value["media_position"] = position.into();
                value["media_position_updated_at"] = Utc::now().to_rfc3339().into();
            }
            if id.starts_with("timer.") {
                let length = &data["duration"];
                let part = |key: &str| length[key].as_i64().unwrap_or(0);
                let seconds = length.as_i64().unwrap_or_else(|| part("hours") * 3600 + part("minutes") * 60 + part("seconds"));
                if service == "start" {
                    let text = format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
                    value = json!({"duration": text, "remaining": text, "finishes_at": (Utc::now() + Duration::seconds(seconds)).to_rfc3339()});
                }
            }
            // A lamp that is off has no brightness.
            if id.starts_with("light.") && value.as_object().is_none_or(|v| v.is_empty()) {
                let on = service == "turn_on" || service == "toggle" && state == "off";
                value = if on { json!({"brightness": 181}) } else { json!({"brightness": null}) };
            }
            match service.as_str() {
                "install" => value = json!({"installed_version": "2.1", "skipped_version": null}),
                "skip" => value["skipped_version"] = "2.1".into(),
                "clear_skipped" => value["skipped_version"] = Value::Null,
                _ => {}
            }
            *state = match (service.as_str(), state.as_str()) {
                ("install" | "skip", _) => "off",
                ("clear_skipped", _) => "on",
                ("media_play" | "turn_on" | "play_media", _) if id == RADIO => "playing",
                ("media_pause", _) => "paused",
                ("media_seek" | "media_next_track" | "media_previous_track" | "volume_set" | "volume_mute" | "select_source" | "select_sound_mode", state) => state,
                ("set_temperature" | "set_humidity" | "set_hvac_mode" | "set_percentage" | "set_cover_position" | "set_value", state) => state,
                ("turn_on", _) | ("toggle", "off") => "on",
                ("turn_off", _) | ("toggle", "on") => "off",
                ("open_cover", _) | ("toggle", "closed") => "open",
                ("close_cover", _) | ("toggle", "open") => "closed",
                ("open", _) => "open",
                ("alarm_arm_home", _) => "armed_home",
                ("alarm_arm_away", _) => "armed_away",
                ("alarm_disarm", _) => "disarmed",
                ("lock", _) => "locked",
                ("start", _) => "active",
                ("cancel" | "finish", _) => "idle",
                ("unlock", _) => "unlocked",
                _ => continue,
            }
            .to_string();
            match state.as_str() {
                "open" if service != "set_cover_position" => value["current_position"] = 100.into(),
                "closed" => value["current_position"] = 0.into(),
                _ => {}
            }
            if id.starts_with("humidifier.") {
                value["action"] = if state == "on" { "humidifying" } else { "off" }.into();
            }
            changes.insert(id.into(), json!({"+": {"s": state.as_str(), "a": value, "lu": now()}}));
        }
        Event::States(json!({"c": changes}))
    }
}

/// Made-up tasks around today.
fn tasks() -> Vec<Value> {
    let day = |days: i64| (crate::zones::Local::now().date_naive() + Duration::days(days)).to_string();
    let list = json!([
        {"summary": "Water the plants", "due": day(0)},
        {"summary": "Pay the bill", "due": day(-2), "description": "Electricity and **water**"},
        {"summary": "Take the car to the garage", "due": day(3)},
        {"summary": "Buy light bulbs"},
        {"summary": "Call the landlord", "status": "completed"},
    ]);
    let mut list = list.as_array().cloned().unwrap_or_default();
    for (index, task) in list.iter_mut().enumerate() {
        task["uid"] = index.to_string().into();
        if task["status"].is_null() {
            task["status"] = "needs_action".into();
        }
    }
    list
}

/// The events of both calendars.
fn occasions() -> Vec<(String, Value)> {
    let today = crate::zones::Local::now().date_naive();
    let day = |days: i64| (today + Duration::days(days)).to_string();
    let at = |days: i64, time: &str| {
        let at = (today + Duration::days(days)).and_time(time.parse().unwrap_or_default());
        at.and_local_timezone(crate::zones::Local).earliest().map(|at| at.to_rfc3339())
    };
    let family = [
        json!({"summary": "Paper bin", "start": day(-6), "end": day(-5), "rrule": "FREQ=WEEKLY;INTERVAL=2", "recurrence_id": "1"}),
        json!({"summary": "Weekend trip", "start": day(3), "end": day(6), "status": "TENTATIVE"}),
        json!({"summary": "Dentist", "start": at(1, "09:00:00"), "end": at(1, "09:45:00"), "location": "12 Market Street", "description": "Bring the card"}),
        json!({"summary": "Cinema", "start": at(0, "20:00:00"), "end": at(0, "22:30:00")}),
        json!({"summary": "Birthday", "start": day(9), "end": day(10)}),
    ];
    let work = [
        json!({"summary": "Team meeting", "start": at(0, "10:00:00"), "end": at(0, "11:00:00")}),
        json!({"summary": "Trade fair", "start": day(-4), "end": day(-1)}),
        json!({"summary": "Review", "start": at(1, "14:00:00"), "end": at(1, "15:00:00")}),
    ];
    let family = family.into_iter().map(|event| ("calendar.family", event));
    let all = family.chain(work.into_iter().map(|event| ("calendar.work", event)));
    all.enumerate().map(|(index, (calendar, mut event))| {
        event["uid"] = index.to_string().into();
        (calendar.into(), event)
    }).collect()
}

fn moment(at: f64) -> Value {
    chrono::DateTime::from_timestamp_millis((at * 1000.0) as i64).unwrap_or_default().to_rfc3339().into()
}

fn timer(id: &str, name: Option<&str>, total: f64, left: f64, active: bool) -> Value {
    json!({
        "timer_id": id, "name": name, "status": if active { "active" } else { "paused" }, "created_duration": total, "total_duration": total,
        "finishes_at": moment(now() + left), "paused_remaining": left,
    })
}

fn timers() -> Vec<Value> {
    vec![timer("a", Some("Pasta"), 600.0, 420.0, true), timer("b", None, 3725.0, 2900.0, true), timer("c", Some("Tea"), 240.0, 90.0, false)]
}

fn occasions_of(all: &[(String, Value)], calendar: &str) -> Value {
    json!({"events": all.iter().filter(|(id, _)| id == calendar).map(|(_, event)| event).collect::<Vec<_>>()})
}

/// Made-up forecasts and histories that end now.
fn feed_event(feed: &Feed) -> Value {
    let now = Utc::now();
    match feed {
        Feed::Condition { .. } => json!({"result": true}),
        Feed::Timers { .. } => json!({"type": "timers", "timers": timers()}),
        Feed::Repairs => json!({"count": 2}),
        Feed::Discovered => json!([{"type": null, "flow_id": "a", "flow": {"flow_id": "a", "context": {"source": "zeroconf"}}}]),
        Feed::Forecast { kind, .. } if kind == "hourly" => {
            let forecast: Vec<Value> = (0..36)
                .map(|hour| {
                    let at = now + Duration::hours(hour);
                    let day = f64::from(at.with_timezone(&crate::zones::Local).hour()) / 24.0 * std::f64::consts::TAU;
                    let rain = (4.0 * (hour as f64 / 3.0).sin() - 1.0).max(0.0);
                    json!({"datetime": at.to_rfc3339(), "condition": "cloudy", "temperature": 7.0 - 5.0 * (day - 0.8).cos(), "precipitation": rain})
                })
                .collect();
            json!({"type": kind, "forecast": forecast})
        }
        Feed::Forecast { kind, .. } => {
            let days = ["partlycloudy", "rainy", "cloudy", "snowy", "sunny"];
            let forecast: Vec<Value> = days
                .iter()
                .enumerate()
                .map(|(i, condition)| {
                    let at = now + Duration::days(i as i64);
                    json!({"datetime": at.to_rfc3339(), "condition": condition, "temperature": 5 - i as i64, "templow": -(i as i64), "precipitation": ([0, 6, 1, 4, 0][i])})
                })
                .collect();
            json!({"type": kind, "forecast": forecast})
        }
        Feed::Statistics { ids, days, period, .. } => {
            let step = if period == "day" { 24 } else { 1 };
            let hours = days.parse::<f64>().unwrap_or(30.0) as i64 * 24;
            let last = now.timestamp() / 3600;
            let mut statistics = serde_json::Map::new();
            for id in ids {
                let energy = id.contains("energy");
                // Days start at midnight.
                let midnight = crate::zones::Local::now().time().hour() as i64;
                let end = if step == 24 { last - midnight } else { last - 1 };
                let rows: Vec<Value> = (0..=hours / step)
                    .map(|i| {
                        let hour = end - hours + i * step;
                        let wave = (hour as f64 / 24.0 * std::f64::consts::TAU).cos();
                        let slow = (hour as f64 / 77.0).sin();
                        let mut row = json!({"start": hour * 3_600_000, "end": (hour + step) * 3_600_000});
                        if energy {
                            row["change"] = (7.0 + 3.0 * slow).into();
                        } else {
                            let mean = 20.8 + wave + slow;
                            row["mean"] = mean.into();
                            row["min"] = (mean - 0.6).into();
                            row["max"] = (mean + 0.7).into();
                        }
                        row
                    })
                    .collect();
                statistics.insert(id.clone(), rows.into());
            }
            let unit = if ids.iter().any(|id| id.contains("energy")) { "kWh" } else { "°C" };
            json!({"unit": unit, "statistics": statistics})
        }
        Feed::Statistic { id, .. } => {
            let values = if id.contains("energy") {
                json!({"max": null, "mean": null, "min": null, "change": 186.42})
            } else {
                json!({"max": 23.1, "mean": 20.84, "min": 18.2, "change": null})
            };
            let info = json!([{"name": "Energy", "statistics_unit_of_measurement": "kWh"}]);
            json!({"info": info, "statistics": values})
        }
        Feed::Calendar { entity, .. } => occasions_of(&occasions(), entity),
        Feed::Attribute { entity, path, .. } => {
            let now = now.timestamp() as f64;
            let list = (0..=24).map(|i| json!({"s": "", "a": {path: 20 + i % 5}, "lu": now - f64::from(24 - i) * 3600.0}));
            json!({"states": {entity: list.collect::<Vec<_>>()}})
        }
        Feed::Energy { start, end } => Range::parse(start, end).map_or_else(|| json!({}), demo_energy::event),
        Feed::Power { start, end } => Range::parse(start, end).map_or_else(|| json!({}), demo_energy::power_event),
        Feed::Todo { .. } => json!({"items": tasks()}),
        // All states are there from the start.
        Feed::Members { .. } | Feed::BackupSettings => json!({}),
        Feed::Entry { .. } => json!({"timer.eggs": {"options": {"timer": {"presets": [30, 300, 480]}}}}),
        Feed::Scripts => json!({"announce": {
            "name": "Announcement", "description": "Says something in the **whole** house.", "fields": {
                "message": {"name": "Message", "description": "What to say", "required": true, "selector": {"text": null}},
                "volume": {"name": "Volume", "default": 40, "selector": {"number": {"min": 0, "max": 100, "unit_of_measurement": "%"}}},
                "voice": {"name": "Voice", "required": true, "default": "Anna", "selector": {"select": {"options": ["Anna", "Ben"], "mode": "dropdown"}}},
                "chime": {"name": "Chime", "description": "Play a sound first", "default": true, "selector": {"boolean": null}},
                "at": {"name": "At", "selector": {"time": null}},
            },
        }}),
        Feed::Forms => json!({"announce": ["message", "voice"]}),
        Feed::Candidates { .. } | Feed::Source(_) | Feed::Reach { .. } => json!([]),
        Feed::ReleaseNotes { .. } => json!({"release_notes": "**Faster and safer**\n\n- Better range\n- Fixes for the guest network", "messages": []}),
        Feed::Logbook { entities, hours, .. } => {
            let step = hours.parse().unwrap_or(24.0) * 3600.0 / 12.5;
            let now = now.timestamp() as f64;
            let events = (0..12).map(|i| {
                let mut entry = json!({"entity_id": entities[i as usize % entities.len()], "state": if i % 2 == 0 { "off" } else { "on" }, "when": now - f64::from(12 - i) * step});
                if i % 3 != 0 {
                    entry["context_event_type"] = "automation_triggered".into();
                    entry["context_name"] = if i % 3 == 1 { "Good morning" } else { "Good night" }.into();
                }
                entry
            });
            json!({"events": events.collect::<Vec<_>>()})
        }
        Feed::Template { .. } => json!({"result": ""}),
        Feed::History { entities, .. } => {
            let now = now.timestamp() as f64;
            let mut states = serde_json::Map::new();
            for id in entities {
                let list: Vec<Value> = (0..=144)
                    .map(|i| {
                        let state = if id.starts_with("sensor.") {
                            let wave = (f64::from(i) / 144.0 * std::f64::consts::TAU).cos();
                            format!("{:.1}", 20.4 + wave)
                        } else {
                            if (30..60).contains(&i) || i > 110 { "on" } else { "off" }.to_string()
                        };
                        json!({"s": state, "lu": now - f64::from(144 - i) * 600.0})
                    })
                    .collect();
                states.insert(id.clone(), list.into());
            }
            json!({"states": states})
        }
    }
}
