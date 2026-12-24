//! What happened to an entity during the last day, and who or what caused it.
//!
//! Texts, order and sizes follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::EventDetails;
use crate::attributes::lines;
use crate::canvas::{Align, Canvas, bar, rgb, text_width};
use crate::cards::{Builder, LINE};
use crate::chart_touch::quiet;
use crate::color::Rgb;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::history::is_numeric;
use crate::store::{Entity, Feed, Store, domain};
use chrono::{DateTime, Local};
use serde_json::Value;
use std::rc::Rc;

const DAY: f64 = 86400.0;
/// More entries are not shown.
const MOST: usize = 100;
const MOST_LINES: usize = 20;
const ROW: f32 = 40.0;
/// Middle of the dots, and where the texts start.
const DOT: f32 = 14.0;
const TEXT: f32 = 36.0;
const SMALL: f32 = 12.0;
const CHEVRON: f32 = 32.0;
const BADGE: f32 = 20.0;

const AUTOMATION: Rgb = 0x03a9f4;
const INTEGRATION: Rgb = 0x009688;

/// What caused an entry, apart from the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Cause {
    Automation(Named),
    Script(Named),
    State(Named),
    /// An action of this domain.
    Action(String),
    Scheduled,
    Starting,
    Stopping,
    Event,
    Integration(String),
}

/// An entity, with the name that the logbook knows.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    entity: Option<String>,
    name: Option<String>,
}

impl Named {
    fn show(&self, store: &Store) -> String {
        let known = self.entity.as_deref().and_then(|id| store.get(id)).map(|e| format::name(e, &Value::Null));
        known.or_else(|| self.name.clone()).or_else(|| self.entity.clone()).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum What {
    /// The entity got this state. Events also have a type.
    State(String, Option<String>),
    /// An automation was triggered.
    Triggered,
    /// A script was started.
    Ran,
    Message(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub at: f64,
    what: What,
    /// Written by an automation or script.
    run: bool,
    user: Option<String>,
    cause: Option<Cause>,
}

/// Reads the English description of a trigger.
fn trigger(source: &str) -> Option<Cause> {
    let entity = |rest: &str| {
        let rest = rest.trim();
        let valid = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        let known = rest.split_once('.').is_some_and(|(domain, name)| valid(domain) && valid(name));
        Some(Cause::State(Named { entity: known.then(|| rest.to_string()), name: None }))
    };
    if let Some(rest) = source.strip_prefix("numeric state of").or_else(|| source.strip_prefix("state of")) {
        return entity(rest);
    }
    [
        ("event", Cause::Event), ("time", Cause::Scheduled), ("Home Assistant stopping", Cause::Stopping),
        ("Home Assistant starting", Cause::Starting),
    ]
    .into_iter()
    .find(|(start, _)| source.starts_with(start))
    .map(|(_, cause)| cause)
}

impl Entry {
    fn parse(raw: &Value) -> Option<Self> {
        let text = |key: &str| raw[key].as_str().filter(|t| !t.is_empty()).map(str::to_string);
        let of = raw["entity_id"].as_str().map(domain).or(raw["domain"].as_str()).unwrap_or("");
        let run = raw["state"].is_null() && matches!(raw["domain"].as_str(), Some("automation" | "script"));
        let context = ["context_event_type", "context_state", "context_message"].iter().any(|key| text(key).is_some());
        let message = text("message");
        let what = match (text("state"), message.as_deref()) {
            (Some(state), _) => What::State(state, raw["attributes"]["event_type"].as_str().map(str::to_string)),
            (None, None | Some("started")) if of == "script" => What::Ran,
            (None, None | Some("triggered")) if of == "automation" => What::Triggered,
            (None, Some(message)) if of == "automation" && message.starts_with("triggered by ") => What::Triggered,
            (None, Some(message)) => What::Message(match text("context_entity_id") {
                Some(id) if context => message.replacen(&id, " ", 1),
                _ => message.to_string(),
            }),
            (None, None) => What::Message(String::new()),
        };
        let named = |name: &str| Named { entity: text("context_entity_id"), name: text(name) };
        let cause = match raw["context_event_type"].as_str() {
            Some("automation_triggered") => Some(Cause::Automation(named("context_name"))),
            Some("script_started") => Some(Cause::Script(named("context_name"))),
            Some("call_service") => text("context_domain").map(Cause::Action),
            _ => None,
        };
        let changed = || (text("context_state").is_some() && text("context_entity_id").is_some()).then(|| Cause::State(named("context_entity_id_name")));
        let triggered = || if run && !context { trigger(raw["source"].as_str()?) } else { None };
        let cause = cause.or_else(changed).or_else(triggered).or_else(|| text("context_name").map(Cause::Integration));
        Some(Entry { at: raw["when"].as_f64()?, what, run, user: text("context_user_id"), cause })
    }

    /// What the row shows, starting with a capital letter.
    fn text(&self, store: &Store, entity: &Entity) -> String {
        let text = match &self.what {
            What::Triggered => format::text(store, "log.triggered").to_string(),
            What::Ran => format::text(store, "log.ran").to_string(),
            What::State(state, event) => self.state_text(store, entity, state, event.as_deref()),
            What::Message(message) => {
                let word = |word: &str| match store.get(word) {
                    Some(e) if word.contains('.') => format::name(e, &Value::Null),
                    _ => word.to_string(),
                };
                message.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
            }
        };
        capital(&text)
    }

    fn state_text(&self, store: &Store, entity: &Entity, state: &str, event: Option<&str>) -> String {
        let at_that_time = || DateTime::parse_from_rfc3339(state).is_ok_and(|at| (at.timestamp_millis() as f64 / 1000.0 - self.at).abs() < 1.0);
        let action = match entity.domain() {
            _ if matches!(state, "unknown" | "unavailable") => None,
            "event" => match event {
                Some(event) => return format::attribute_value(store, entity, "event_type", event),
                None => Some("log.event_detected"),
            },
            // Other states come from a restart.
            "button" | "input_button" => at_that_time().then_some("log.pressed"),
            "scene" => Some("log.activated"),
            "tag" => Some("log.scanned"),
            "image" => Some("log.updated"),
            "notify" => Some("log.sent"),
            "wake_word" => Some("log.detected"),
            "stt" => Some("log.transcribed"),
            "tts" => Some("log.spoke"),
            "conversation" => Some("log.responded"),
            "ai_task" => Some("log.ran"),
            "infrared" | "radio_frequency" => Some("log.command_sent"),
            _ => None,
        };
        match action {
            Some(key) => format::text(store, key).into(),
            None => format::state(store, &Entity { state: state.to_string(), ..entity.clone() }),
        }
    }

    fn user<'s>(&self, store: &'s Store) -> Option<&'s String> {
        store.people.get(self.user.as_ref()?)
    }

    /// The user, unless an automation or script was in between.
    fn row_user<'s>(&self, store: &'s Store) -> Option<&'s String> {
        let run = matches!(self.cause, Some(Cause::Automation(_) | Cause::Script(_)));
        self.user(store).filter(|_| !run)
    }

    /// Who or what caused it, in words.
    fn causes(&self, store: &Store) -> Vec<String> {
        let by = |key: &'static str, name: &str| format::text(store, key).replace("{name}", name);
        let user = self.user(store);
        let cause = self.cause.as_ref().and_then(|cause| {
            Some(match cause {
                Cause::Automation(named) => by("log.by_automation", &named.show(store)),
                Cause::Script(named) => by("log.by_script", &named.show(store)),
                Cause::State(named) if named.entity.is_none() && named.name.is_none() => {
                    by("log.by_state", format::text(store, "more.state"))
                }
                Cause::State(named) => by("log.by_state", &named.show(store)),
                Cause::Action(_) if user.is_some() => return None,
                Cause::Action(domain) => {
                    let title = store.translations.get(&format!("component.{domain}.title"));
                    by("log.via", &title.cloned().unwrap_or_else(|| capital(&domain.replace('_', " "))))
                }
                Cause::Scheduled => format::text(store, "log.scheduled").into(),
                Cause::Starting => format::text(store, "log.starting").into(),
                Cause::Stopping => format::text(store, "log.stopping").into(),
                Cause::Event => by("log.via", format::text(store, "log.manual_event")),
                Cause::Integration(name) => by("log.via", name),
            })
        });
        cause.into_iter().chain(user.map(|name| by("log.by", name))).collect()
    }

    fn icon(&self) -> Option<&'static str> {
        Some(match self.cause.as_ref()? {
            Cause::Automation(_) => "mdi:robot",
            Cause::Script(_) => "mdi:script-text",
            Cause::State(_) => "mdi:state-machine",
            Cause::Scheduled => "mdi:clock-outline",
            Cause::Starting | Cause::Stopping => "mdi:home-assistant",
            Cause::Action(_) | Cause::Event | Cause::Integration(_) => "mdi:puzzle",
        })
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn initials(name: &str) -> String {
    name.split_whitespace().take(3).filter_map(|word| word.chars().next()).collect()
}

fn local(at: f64) -> DateTime<Local> {
    DateTime::from_timestamp_millis((at * 1000.0) as i64).unwrap_or_default().with_timezone(&Local)
}

/// Adds the entries of an event, newest first. `None` if there is no logbook.
pub fn merge(before: Option<&mut Option<Vec<Rc<Entry>>>>, event: &Value, now: f64) -> Option<Vec<Rc<Entry>>> {
    let events = event["events"].as_array()?;
    let mut list = before.and_then(Option::take).unwrap_or_default();
    for entry in events.iter().filter_map(Entry::parse) {
        if !list.iter().any(|known| **known == entry) {
            // Of the same time, the later one is on top.
            let place = list.partition_point(|known| known.at > entry.at);
            list.insert(place, Rc::new(entry));
        }
    }
    list.retain(|entry| entry.at > now - DAY);
    list.truncate(MOST);
    list.shrink_to_fit();
    Some(list)
}

/// Numbers change all the time, which the logbook leaves out.
pub fn has_logbook(entity: &Entity) -> bool {
    match entity.domain() {
        "camera" | "configurator" | "counter" | "proximity" => false,
        "sensor" => !is_numeric(entity),
        _ => true,
    }
}

/// The small window with all that is known about an entry.
pub fn details(store: &Store, entity: &Entity, entry: &Entry, now: f64) -> EventDetails {
    let mut lines = vec![format::exact_date_time(store, &local(entry.at))];
    lines.extend(entry.causes(store));
    if lines.len() == 1 {
        lines.push(format::text(store, "log.no_cause").into());
    }
    EventDetails {
        title: entry.text(store, entity).into(),
        mark: format::glyph("mdi:clock-outline").into(),
        lines: lines.join("\n").into(),
        calendar: format::name(entity, &Value::Null).into(),
        changed: format::relative_time(store, entry.at, now).into(),
        icon: format::icon(store, entity, &Value::Null).into(),
        color: rgb(0x009ac7),
        ..Default::default()
    }
}

impl Builder<'_> {
    /// Heading and entries, whose dots have the colours of the graph. Returns the end.
    pub(crate) fn logbook(&mut self, entity: &Entity, graph: &Feed, y: f32, width: f32) -> f32 {
        let (store, palette, now) = (self.context.store, self.palette, self.now);
        let known = store.logbook.get(&entity.id);
        self.feeds.push(Feed::Logbook { entity: entity.id.clone() });
        if let Some(None) = known {
            return y;
        }
        let mut canvas = Canvas::default();
        canvas.text(format::text(store, "more.logbook"), 0.0, 16.0, 20.0, palette.text, true, Align::Left);
        let mut end = 40.0;
        let entries: Vec<&Rc<Entry>> = known.iter().flat_map(|k| k.iter().flatten()).filter(|e| e.at > now - DAY).collect();
        if entries.is_empty() {
            let text = if known.is_some() { "log.empty" } else { "energy.loading" };
            canvas.text(format::text(store, text), width / 2.0, end + 16.0 + LINE / 2.0, 14.0, palette.secondary, false, Align::Center);
            end += 32.0 + LINE;
        }
        let states: Vec<&str> = entries.iter().map(|e| if let What::State(state, _) = &e.what { state } else { "" }).collect();
        let colors = self.shades(entity, graph, &states);
        let today = local(now).date_naive();
        let day = |entry: &Entry| local(entry.at).date_naive();
        // The dot before, on the same day.
        let mut above: Option<f32> = None;
        for (index, entry) in entries.iter().enumerate() {
            if index == 0 || day(entries[index - 1]) != day(entry) {
                let date = format::long_date(store, day(entry));
                let title = match (today - day(entry)).num_days() {
                    0 => format!("{} · {date}", format::text(store, "today")),
                    1 => format!("{} · {date}", format::text(store, "yesterday")),
                    _ => date,
                };
                canvas.text(&title, 0.0, end + 16.0 + LINE / 2.0, 14.0, palette.text, true, Align::Left);
                end += 16.0 + LINE;
                above = None;
            }
            let time = format::exact_time(store, &local(entry.at));
            let right = width - CHEVRON;
            let least = if format::is_german(store) { 54.0 } else { 72.0 };
            let badge = right - text_width(&time, SMALL, false).max(least) - 8.0 - BADGE / 2.0;
            let user = entry.row_user(store);
            let icon = entry.icon().filter(|_| user.is_none());
            let room = if user.is_some() || icon.is_some() { badge - BADGE / 2.0 } else { badge + BADGE / 2.0 + 8.0 } - 8.0 - TEXT;

            let mut text = lines(&entry.text(store, entity), room);
            text.truncate(MOST_LINES);
            let last = entries.get(index + 1).is_none_or(|next| day(next) != day(entry));
            let line = if last { 0.0 } else { 1.0 };
            let height = ROW.max(text.len() as f32 * LINE + line);
            let middle = end + height / 2.0;
            let first = end + (height - line - text.len() as f32 * LINE) / 2.0;
            for (number, part) in text.iter().enumerate() {
                canvas.text(part, TEXT, first + LINE * (number as f32 + 0.5), 14.0, palette.text, false, Align::Left);
            }
            let center = end + (height - line) / 2.0;
            canvas.text(&time, right, center, SMALL, palette.secondary, false, Align::Right);
            canvas.icon(&format::glyph("mdi:chevron-right"), width - 12.0, center, 24.0, palette.secondary);
            if let Some(name) = user {
                canvas.fill(circle(badge, center, BADGE / 2.0), rgb(0xb3e5fc));
                canvas.text(&initials(name), badge, center, 9.0, rgb(0x212121), false, Align::Center);
            } else if let Some(icon) = icon {
                canvas.icon(&format::glyph(icon), badge, center, BADGE, palette.secondary);
            }

            match (&entry.what, colors[index]) {
                (What::State(..), None) => canvas.stroke(circle(DOT, middle, 4.0), rgb(if self.dark { 0x464646 } else { 0xbdbdbd }), 2.0),
                (What::State(..), Some(color)) => canvas.fill(circle(DOT, middle, 5.0), rgb(color)),
                _ => canvas.fill(circle(DOT, middle, 5.0), rgb(if entry.run { AUTOMATION } else { INTEGRATION })),
            }
            if let Some(above) = above {
                canvas.fill(bar(DOT - 1.0, above + 9.0, 2.0, middle - above - 18.0, [0.0; 2]), palette.divider);
            }
            above = Some(middle);
            canvas.hit(Rect { x: 0.0, y: end, w: width, h: height }, 0.0, Press::Activity(entity.id.clone(), (*entry).clone()));
            end += height;
            if !last {
                canvas.fill(bar(TEXT, end - 1.0, width - TEXT, 1.0, [0.0; 2]), palette.divider);
            }
        }
        self.canvas(Rect { x: 0.0, y, w: width, h: end }, canvas, false, 0.0, quiet());
        y + end
    }
}

fn circle(x: f32, y: f32, r: f32) -> String {
    format!("M {} {y} A {r} {r} 0 1 1 {} {y} A {r} {r} 0 1 1 {} {y} Z", x - r, x + r, x - r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use slint::Model;

    const NOW: f64 = 1_798_113_600.0;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "binary_sensor.door": {"s": "off", "a": {"friendly_name": "Door"}}, "sensor.word": {"s": "x", "a": {"friendly_name": "Word"}},
            "input_button.bell": {"s": "x", "a": {}}, "sensor.power": {"s": "1", "a": {"unit_of_measurement": "W"}},
        }}));
        store.people.insert("u1".into(), "Ada Byron".into());
        store
    }

    fn entry(raw: Value) -> Entry {
        let mut raw = raw;
        raw["when"] = NOW.into();
        Entry::parse(&raw).unwrap()
    }

    fn show(store: &Store, id: &str, raw: Value) -> (String, String) {
        let entry = entry(raw);
        (entry.text(store, store.get(id).unwrap()), entry.causes(store).join("|"))
    }

    #[test]
    fn tells_what_happened_and_why() {
        let store = store();
        let door = |raw| show(&store, "binary_sensor.door", raw);
        let own = |state: &str, more: Value| {
            let mut raw = json!({"entity_id": "binary_sensor.door", "state": state});
            raw.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            raw
        };
        assert_eq!(door(own("open wide", json!({}))), ("Open wide".into(), String::new()));
        let call = json!({"context_event_type": "call_service", "context_domain": "input_boolean", "context_user_id": "u1"});
        assert_eq!(door(own("a", call.clone())).1, "By Ada Byron");
        let mut stranger = call;
        stranger["context_user_id"] = "u2".into();
        assert_eq!(door(own("a", stranger)).1, "Via Input boolean");
        // The automation, although a user started it.
        let run = json!({"context_event_type": "automation_triggered", "context_name": "Night", "context_entity_id": "automation.n", "context_user_id": "u1"});
        assert_eq!(door(own("a", run.clone())).1, "By automation: Night|By Ada Byron");
        assert_eq!(entry(own("a", run)).row_user(&store), None);
        let change = json!({"context_state": "on", "context_entity_id": "sensor.word", "context_entity_id_name": "Other"});
        assert_eq!(door(own("a", change)).1, "By state change: Word");
        let message = json!({"domain": "binary_sensor", "entity_id": "binary_sensor.door", "message": "was checked because of sensor.word", "context_name": "Tool"});
        assert_eq!(door(message), ("Was checked because of Word".into(), "Via Tool".into()));
    }

    #[test]
    fn reads_what_triggered_an_automation() {
        let store = store();
        let run = |source: &str| {
            let raw = json!({"entity_id": "automation.n", "domain": "automation", "message": format!("triggered by {source}"), "source": source});
            show(&store, "sensor.word", raw)
        };
        for (source, cause) in [
            ("state of sensor.word", "By state change: Word"), ("numeric state of sensor.other", "By state change: sensor.other"),
            ("time pattern", "Scheduled"), ("time", "Scheduled"), ("Home Assistant starting", "Home Assistant starting"),
            ("event 'x'", "Via Manual event received"), ("something", ""),
        ] {
            assert_eq!(run(source), ("Triggered".into(), cause.into()));
        }
        assert_eq!(show(&store, "sensor.word", json!({"entity_id": "script.a", "domain": "script", "message": "started"})).0, "Ran");
        // A text of its own stays.
        assert_eq!(show(&store, "sensor.word", json!({"entity_id": "script.a", "domain": "script", "message": "own"})).0, "Own");
    }

    #[test]
    fn a_button_is_pressed_only_at_its_time() {
        let store = store();
        let at = |seconds: i64| DateTime::from_timestamp(NOW as i64 + seconds, 0).unwrap().to_rfc3339();
        let bell = |state: String| show(&store, "input_button.bell", json!({"entity_id": "input_button.bell", "state": state})).0;
        assert_eq!(bell(at(0)), "Pressed");
        assert_ne!(bell(at(-500)), "Pressed");
        assert_eq!(bell("unknown".into()), "Unknown");
    }

    #[test]
    fn keeps_the_last_hundred_of_a_day() {
        let event = |ats: &[f64]| json!({"events": ats.iter().map(|at| json!({"when": at, "entity_id": "a.b", "state": at.to_string()})).collect::<Vec<_>>()});
        let ats = |list: &Option<Vec<Rc<Entry>>>| -> Vec<f64> { list.iter().flatten().map(|e| e.at - NOW).collect() };
        let mut list = merge(None, &event(&[NOW - 90000.0, NOW - 50.0, NOW - 10.0]), NOW);
        assert_eq!(ats(&list), [-10.0, -50.0]);
        // Older ones can follow, and known ones can come again.
        list = merge(Some(&mut list), &event(&[NOW - 30.0, NOW - 10.0, NOW]), NOW);
        assert_eq!(ats(&list), [0.0, -10.0, -30.0, -50.0]);
        let many: Vec<f64> = (0..300).map(|i| NOW - 300.0 + f64::from(i)).collect();
        list = merge(Some(&mut list), &event(&many), NOW);
        assert_eq!((ats(&list).len(), ats(&list)[0]), (MOST, 0.0));
        assert_eq!(merge(Some(&mut list), &Value::Null, NOW), None);
    }

    #[test]
    fn draws_a_row_for_each_entry() {
        let mut store = store();
        let feed = Feed::Logbook { entity: "binary_sensor.door".into() };
        let graph = Feed::History { entities: vec!["binary_sensor.door".into()], hours: "24".into() };
        let draw = |store: &Store| {
            let mut ui = Builder::new(store, 532.0, true, NOW);
            let end = ui.logbook(store.get("binary_sensor.door").unwrap(), &graph, 10.0, 532.0);
            let view = ui.finish(end);
            let texts: Vec<String> = view.items.iter().flat_map(|i| i.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>()).collect();
            (texts, end, view.actions.iter().map(|a| a.presses.len()).sum::<usize>())
        };
        assert_eq!(draw(&store).0, ["Activity", "Loading…"]);
        store.apply_feed(feed.clone(), &json!({"events": []}), NOW);
        assert_eq!(draw(&store).0, ["Activity", "No activity found."]);
        let long = "word ".repeat(40);
        let raw = |ago: f64, state: &str| json!({"when": NOW - ago, "entity_id": "binary_sensor.door", "state": state, "context_user_id": "u1"});
        store.apply_feed(feed.clone(), &json!({"events": [raw(80000.0, "on"), raw(20.0, &long), raw(10.0, "off")]}), NOW);
        let (texts, end, presses) = draw(&store);
        assert!(texts[1].starts_with("Today · ") && texts.iter().any(|t| t.starts_with("Yesterday · ")), "{texts:?}");
        assert_eq!((texts.iter().filter(|t| *t == "AB").count(), presses), (3, 3));
        assert!(end > 10.0 + 40.0 + 2.0 * 38.4 + 3.0 * ROW, "the long one needs more room");
        // Without the integration there is nothing to show.
        store.apply_feed(feed, &Value::Null, NOW);
        assert_eq!(draw(&store), (vec![], 10.0, 0));
        assert!(!has_logbook(store.get("sensor.power").unwrap()) && has_logbook(store.get("sensor.word").unwrap()));
    }
}
