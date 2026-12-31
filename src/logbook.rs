//! What happened to entities, and who or what caused it.
//!
//! Texts, order and sizes follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::{Hit, Item, Label, Page, Picture, Shape, Stop};
use crate::attributes::lines;
use crate::canvas::{Align, Canvas, bar, fit, rgb, text_width};
use crate::cards::{Builder, LINE};
use crate::chart_touch::quiet;
use crate::color::{self, Rgb};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::history::is_numeric;
use crate::picture_cards::Portrait;
use crate::store::{Entity, Feed, Store, domain};
use crate::targets::Detail;
use chrono::DateTime;
use crate::zones::Local;
use serde_json::Value;
use slint::{Color, Model, ModelRc, VecModel};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

const DAY: f64 = 86400.0;
/// More entries are not shown.
const MOST: usize = 100;
const MOST_LINES: usize = 20;
/// Height of the parts of a list that scrolls.
const PAGE: f32 = 400.0;
const ROW: f32 = 40.0;
/// Middle of the dots, and where the texts start.
const DOT: f32 = 14.0;
const TEXT: f32 = 36.0;
const SMALL: f32 = 12.0;
const CHEVRON: f32 = 32.0;
const BADGE: f32 = 20.0;

pub(crate) const AUTOMATION: Rgb = 0x03a9f4;
const INTEGRATION: Rgb = 0x009688;

/// What caused an entry, apart from the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Cause {
    Automation(Named),
    Script(Named),
    State(Named),
    /// An action of this domain, and its name.
    Action(String, String),
    Scheduled,
    Starting,
    Stopping,
    Event,
    Integration(String),
}

/// An entity, with the name that the logbook knows.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub(crate) entity: Option<String>,
    name: Option<String>,
    /// What it changed to.
    pub(crate) state: Option<String>,
}

impl Named {
    fn show(&self, store: &Store) -> String {
        let known = self.entity.as_deref().and_then(|id| store.get(id)).map(|e| format::name(e, &Value::Null));
        known.or_else(|| self.name.clone()).or_else(|| self.entity.clone()).unwrap_or_default()
    }
}

impl Cause {
    /// Whether an automation or script was in between.
    pub(crate) fn is_run(&self) -> bool {
        matches!(self, Cause::Automation(_) | Cause::Script(_))
    }

    pub(crate) fn entity(&self) -> Option<&String> {
        match self {
            Cause::Automation(named) | Cause::Script(named) | Cause::State(named) => named.entity.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn name(&self, store: &Store) -> String {
        match self {
            Cause::Automation(named) | Cause::Script(named) => named.show(store),
            Cause::State(named) if named.entity.is_none() && named.name.is_none() => format::text(store, "more.state").into(),
            Cause::State(named) => named.show(store),
            Cause::Action(domain, _) => {
                let title = store.translations.get(&format!("component.{domain}.title"));
                title.cloned().unwrap_or_else(|| capital(&domain.replace('_', " ")))
            }
            Cause::Scheduled => format::text(store, "log.scheduled").into(),
            Cause::Starting => format::text(store, "log.starting").into(),
            Cause::Stopping => format::text(store, "log.stopping").into(),
            Cause::Event => format::text(store, "log.manual_event").into(),
            Cause::Integration(name) => name.clone(),
        }
    }

    pub(crate) fn icon(&self) -> &'static str {
        match self {
            Cause::Automation(_) => "mdi:robot",
            Cause::Script(_) => "mdi:script-text",
            Cause::State(_) => "mdi:state-machine",
            Cause::Scheduled => "mdi:clock-outline",
            Cause::Starting | Cause::Stopping => "mdi:home-assistant",
            Cause::Action(..) | Cause::Event | Cause::Integration(_) => "mdi:puzzle",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum What {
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
    pub entity: String,
    /// What Home Assistant called it at that time.
    pub(crate) name: Option<String>,
    pub(crate) what: What,
    /// Written by an automation or script.
    pub(crate) run: bool,
    pub(crate) user: Option<String>,
    pub(crate) cause: Option<Cause>,
    /// Shared by all that followed from the same start. Often only what was run has it.
    pub(crate) context: Option<Box<str>>,
    /// The English description of what triggered the run that caused this.
    pub(crate) source: Option<Box<str>>,
}

/// Reads the English description of a trigger.
fn trigger(source: &str) -> Option<Cause> {
    let entity = |rest: &str| {
        let rest = rest.trim();
        let valid = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        let known = rest.split_once('.').is_some_and(|(domain, name)| valid(domain) && valid(name));
        Some(Cause::State(Named { entity: known.then(|| rest.to_string()), name: None, state: None }))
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
    pub(crate) fn parse(raw: &Value) -> Option<Self> {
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
        let named = |name: &str| Named { entity: text("context_entity_id"), name: text(name), state: text("context_state") };
        let cause = match raw["context_event_type"].as_str() {
            Some("automation_triggered") => Some(Cause::Automation(named("context_name"))),
            Some("script_started") => Some(Cause::Script(named("context_name"))),
            Some("call_service") => text("context_domain").map(|domain| Cause::Action(domain, text("context_service").unwrap_or_default())),
            _ => None,
        };
        let changed = || (text("context_state").is_some() && text("context_entity_id").is_some()).then(|| Cause::State(named("context_entity_id_name")));
        let triggered = || if run && !context { trigger(raw["source"].as_str()?) } else { None };
        let cause = cause.or_else(changed).or_else(triggered).or_else(|| text("context_name").map(Cause::Integration));
        Some(Entry { at: raw["when"].as_f64()?, entity: text("entity_id").unwrap_or_default(), name: text("name"), what, run, user: text("context_user_id"), cause, context: text("context_id").map(Into::into), source: text("context_source").map(Into::into) })
    }

    /// Whether both are the same, although one of them may not know its cause.
    pub(crate) fn is(&self, other: &Entry) -> bool {
        self.at == other.at && self.entity == other.entity && self.what == other.what && self.name == other.name
    }

    /// What the row shows.
    pub(crate) fn text(&self, store: &Store, entity: &Entity) -> String {
        match &self.what {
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
        }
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

    pub(crate) fn user<'s>(&self, store: &'s Store) -> Option<&'s String> {
        store.people.get(self.user.as_ref()?)
    }

    /// The user, unless an automation or script was in between.
    fn row_user<'s>(&self, store: &'s Store) -> Option<&'s String> {
        let run = self.cause.as_ref().is_some_and(Cause::is_run);
        self.user(store).filter(|_| !run)
    }
}

pub(crate) fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// What a picture is called, and the picture.
pub(crate) type Face = (String, slint::Image);

/// The picture of a user, or else the initials.
pub(crate) fn badge_of(canvas: &mut Canvas, name: &str, face: Option<&Face>, (x, y): (f32, f32), size: f32) {
    if let Some((name, picture)) = face {
        canvas.face(name.clone(), picture.clone(), x, y, size);
    } else {
        canvas.fill(circle(x, y, size / 2.0), rgb(0xb3e5fc));
        canvas.text(&initials(name), x, y, if size > BADGE { 14.0 } else { 9.0 }, rgb(0x212121), false, Align::Center);
    }
}

fn initials(name: &str) -> String {
    name.split_whitespace().take(3).filter_map(|word| word.chars().next()).collect()
}

pub(crate) fn local(at: f64) -> DateTime<Local> {
    DateTime::from_timestamp_millis((at * 1000.0) as i64).unwrap_or_default().with_timezone(&Local)
}

/// Adds the entries of an event, newest first. `None` if there is no logbook.
/// If `states` are given, others do not count.
pub fn merge(before: Option<&mut Option<Vec<Rc<Entry>>>>, event: &Value, now: f64, hours: f64, states: &[String]) -> Option<Vec<Rc<Entry>>> {
    let events = event["events"].as_array()?;
    let mut list = before.and_then(Option::take).unwrap_or_default();
    let wanted = |raw: &&Value| states.is_empty() || raw["state"].as_str().is_some_and(|state| states.iter().any(|s| s == state));
    for entry in events.iter().filter(wanted).filter_map(Entry::parse) {
        if !list.iter().any(|known| **known == entry) {
            // Of the same time, the later one is on top.
            let place = list.partition_point(|known| known.at > entry.at);
            list.insert(place, Rc::new(entry));
        }
    }
    list.retain(|entry| entry.at > now - hours * 3600.0);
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

/// How a list of entries looks.
pub(crate) struct Look<'a> {
    /// Space at both sides.
    pub pad: f32,
    pub detail: Detail,
    /// Where the colours of the dots come from, for the only entity of the list.
    pub graph: Option<&'a Feed>,
}

enum Dot {
    Ring,
    Full(Color),
}

impl Builder<'_> {
    /// Heading and entries, whose dots have the colours of the graph. Returns the end.
    pub(crate) fn logbook(&mut self, entity: &Entity, graph: &Feed, y: f32, width: f32) -> f32 {
        let (store, palette, now) = (self.context.store, self.palette, self.now);
        let feed = Feed::logbook(&entity.id);
        let known = store.logbook.get(&feed);
        self.feeds.push(feed);
        if let Some(None) = known {
            return y;
        }
        let mut canvas = Canvas::default();
        canvas.text(format::text(store, "more.logbook"), 0.0, 16.0, 20.0, palette.text, true, Align::Left);
        let entries: Vec<&Rc<Entry>> = known.iter().flat_map(|k| k.iter().flatten()).filter(|e| e.at > now - DAY).collect();
        let end = if entries.is_empty() {
            self.no_entries(&mut canvas, known.is_none(), 40.0, width)
        } else {
            let look = Look { pad: 0.0, detail: Detail::None, graph: Some(graph) };
            self.log_rows(&mut canvas, &entries, &look, 40.0, width).0
        };
        self.canvas(Rect { x: 0.0, y, w: width, h: end }, canvas, false, 0.0, quiet());
        y + end
    }

    /// Says that there is nothing, or not yet. Returns the end.
    pub(crate) fn no_entries(&self, canvas: &mut Canvas, loading: bool, y: f32, width: f32) -> f32 {
        let text = format::text(self.context.store, if loading { "energy.loading" } else { "log.empty" });
        canvas.text(text, width / 2.0, y + 16.0 + LINE / 2.0, 14.0, self.palette.secondary, false, Align::Center);
        y + 32.0 + LINE
    }

    /// The dots of the entries, in the colours of their states.
    fn dots(&self, entries: &[&Rc<Entry>], entities: &[Cow<Entity>], look: &Look) -> Vec<Dot> {
        let state = |entry: &Entry| if let What::State(state, _) = &entry.what { Some(state.clone()) } else { None };
        let mut dots: Vec<Dot> = entries.iter().zip(entities).map(|(entry, entity)| {
            let Some(state) = state(entry) else { return Dot::Full(rgb(if entry.run { AUTOMATION } else { INTEGRATION })) };
            if state == "unavailable" {
                return Dot::Ring;
            }
            let then = Entity { state, ..entity.as_ref().clone() };
            Dot::Full(color::state_color(&then, 0).map_or(self.palette.secondary, rgb))
        }).collect();
        if look.detail != Detail::None {
            return dots;
        }
        // Rows without a name have the colours of a graph, except for lists of options.
        let mut done: HashSet<&str> = HashSet::new();
        for entity in entities {
            let listed = matches!(entity.domain(), "select" | "input_select") || (entity.domain() == "sensor" && entity.attr_str("device_class") == Some("enum"));
            if !done.insert(&entity.id) || (listed && look.graph.is_none()) {
                continue;
            }
            let own: Vec<(usize, String)> = (0..entries.len()).filter(|i| entities[*i].id == entity.id).filter_map(|i| Some((i, state(entries[i])?))).collect();
            let states: Vec<&str> = own.iter().map(|(_, state)| state.as_str()).collect();
            let feed = Feed::History { entities: vec![entity.id.clone()], hours: "24".into() };
            for ((index, _), color) in own.iter().zip(self.shades(entity, look.graph.unwrap_or(&feed), &states)) {
                dots[*index] = color.map_or(Dot::Ring, |color| Dot::Full(rgb(color)));
            }
        }
        dots
    }

    /// Headings of the days and entries. Returns the end, and where each day starts.
    pub(crate) fn log_rows(&mut self, canvas: &mut Canvas, entries: &[&Rc<Entry>], look: &Look, y: f32, width: f32) -> (f32, Vec<(f32, String)>) {
        let (store, palette, now) = (self.context.store, self.palette, self.now);
        let unknown = |id: &str| Entity { id: id.to_string(), ..Default::default() };
        let entities: Vec<Cow<Entity>> = entries.iter().map(|e| store.get(&e.entity).map_or_else(|| Cow::Owned(unknown(&e.entity)), Cow::Borrowed)).collect();
        let dots = self.dots(entries, &entities, look);
        let named = look.detail != Detail::None;
        let (left, axis, edge) = (look.pad + TEXT, look.pad + DOT, width - look.pad);
        let right = edge - CHEVRON;
        let today = local(now).date_naive();
        let day = |entry: &Entry| local(entry.at).date_naive();
        let users = entries.iter().filter(|e| e.row_user(store).is_some()).filter_map(|e| e.user.as_deref()).collect();
        let faces = self.faces(&users, BADGE);
        let mut days = vec![];
        let mut end = y;
        // The dot before, on the same day.
        let mut above: Option<f32> = None;
        for (index, entry) in entries.iter().enumerate() {
            let entity = &entities[index];
            if index == 0 || day(entries[index - 1]) != day(entry) {
                let date = format::long_date(store, day(entry));
                let title = match (today - day(entry)).num_days() {
                    0 => format!("{} · {date}", format::text(store, "today")),
                    1 => format!("{} · {date}", format::text(store, "yesterday")),
                    _ => date,
                };
                // In a card, the first one stands where the heading stays while the list scrolls.
                let gap = if index == 0 && look.graph.is_none() { 8.0 } else { 16.0 };
                canvas.text(&title, look.pad, end + gap + LINE / 2.0, 14.0, palette.text, true, Align::Left);
                days.push((end, title));
                end += 16.0 + LINE;
                above = None;
            }
            let last = entries.get(index + 1).is_none_or(|next| day(next) != day(entry));
            let line = if last { 0.0 } else { 1.0 };
            let time = format::exact_time(store, &local(entry.at));
            let least = if store.locale.half_days { 72.0 } else { 54.0 };
            let badge = right - text_width(&time, SMALL, false).max(least) - 8.0 - BADGE / 2.0;
            let user = entry.row_user(store);
            let icon = entry.cause.as_ref().filter(|_| user.is_none()).map(Cause::icon);
            // Where the texts beside time and badge end.
            let room = if user.is_some() || icon.is_some() { badge - BADGE / 2.0 } else { badge + BADGE / 2.0 + 8.0 } - 8.0 - left;

            let what = entry.text(store, entity);
            let mut text = if named { lines(&what, (right - left) * 0.6) } else { lines(&capital(&what), room) };
            text.truncate(MOST_LINES);
            let block = text.len() as f32 * LINE;
            // Middle of the dot, and of what caused the entry.
            let (height, middle, center) = if named {
                let height = (block + 40.0 + line).max(60.0);
                (height, end + 20.0, end + 8.0 + block + 14.0)
            } else {
                let height = ROW.max(block + line);
                (height, end + height / 2.0, end + (height - line) / 2.0)
            };
            let first = if named { end + 8.0 } else { center - block / 2.0 };
            for (number, part) in text.iter().enumerate() {
                let (x, align) = if named { (right, Align::Right) } else { (left, Align::Left) };
                canvas.text(part, x, first + LINE * (number as f32 + 0.5), 14.0, palette.text, false, align);
            }
            if named {
                let names = store.targets.names.get(&entry.entity);
                let name = names.map(|n| n.name.clone()).filter(|n| !n.is_empty()).or_else(|| entry.name.clone());
                let name = name.unwrap_or_else(|| format::name(entity, &Value::Null));
                let used = text.iter().map(|part| text_width(part, 14.0, false)).fold(0.0, f32::max);
                canvas.text(&fit(&name, 14.0, true, right - left - used - 8.0), left, first + LINE / 2.0, 14.0, palette.text, true, Align::Left);
                let area = names.map(|n| n.area.as_str()).filter(|_| look.detail == Detail::Area);
                let device = names.map(|n| n.device.as_str()).filter(|_| look.detail != Detail::Entity);
                let place = area.into_iter().chain(device).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ▸ ");
                if !place.is_empty() {
                    canvas.text(&fit(&place, SMALL, false, room), left, center, SMALL, palette.secondary, false, Align::Left);
                }
            }
            canvas.text(&time, right, center, SMALL, palette.secondary, false, Align::Right);
            canvas.icon(&format::glyph(self.context.store.locale.forth()), edge - 12.0, end + (height - line) / 2.0, 24.0, palette.secondary);
            if let Some(name) = user {
                let face = entry.user.as_ref().and_then(|user| faces.get(user));
                badge_of(canvas, name, face, (badge, center), BADGE);
            } else if let Some(icon) = icon {
                canvas.icon(&format::glyph(icon), badge, center, BADGE, palette.secondary);
            }

            match dots[index] {
                Dot::Ring => canvas.stroke(circle(axis, middle, 4.0), rgb(if self.dark { 0x464646 } else { 0xbdbdbd }), 2.0),
                Dot::Full(color) => canvas.fill(circle(axis, middle, 5.0), color),
            }
            if let Some(above) = above {
                canvas.fill(bar(axis - 1.0, above + 9.0, 2.0, middle - above - 18.0, [0.0; 2]), palette.divider);
            }
            above = Some(middle);
            // The window needs the entity.
            if let Cow::Borrowed(_) = entity {
                canvas.hit(Rect { x: 0.0, y: end, w: width, h: height }, 0.0, Press::Activity(entry.entity.clone(), (*entry).clone()));
            }
            end += height;
            if !last {
                canvas.fill(bar(left, end - 1.0, edge - left, 1.0, [0.0; 2]), palette.divider);
            }
        }
        (end, days)
    }

    /// The pictures of those users that have a person with one, and what they are called.
    /// Until they are there, and if they cannot be loaded, the list shows initials.
    pub(crate) fn faces(&mut self, users: &HashSet<&str>, size: f32) -> HashMap<String, Face> {
        let store = self.context.store;
        if users.is_empty() {
            return HashMap::new();
        }
        let mut persons: Vec<_> = store.entities.values().filter(|e| e.domain() == "person").collect();
        persons.sort_by(|a, b| a.id.cmp(&b.id));
        let mut faces = HashMap::new();
        for person in persons {
            let Some(user) = person.attr_str("user_id").filter(|user| users.contains(user) && !faces.contains_key(*user)) else { continue };
            if let Some(image) = self.portrait(person, &Value::Null, size).and_then(Portrait::image) {
                let at = store.pictures.get(&person.id).map_or(0.0, |p| p.at);
                faces.insert(user.to_string(), (format!("{} {at}", person.id), image));
            }
        }
        faces
    }

    /// Turns the last item into a list that scrolls, below the heading of the day.
    pub(crate) fn scroll_days(&mut self, days: Vec<(f32, String)>, height: f32) {
        if let Some(item) = self.last_item() {
            let stops: Vec<Stop> = days.into_iter().map(|(y, text)| Stop { y, text: text.into(), ..Default::default() }).collect();
            item.stops = ModelRc::new(VecModel::from(stops));
            item.pages = ModelRc::new(VecModel::from(pages(item, height)));
            (item.shapes, item.labels, item.pictures, item.hits) = Default::default();
        }
        self.scrolls(height);
    }
}

/// Splits a drawing with rows from top to bottom, because a hundred of them need some megabytes.
fn pages(item: &Item, height: f32) -> Vec<Page> {
    let count = (height / PAGE) as usize + 1;
    let mut parts: Vec<(Vec<Shape>, Vec<Label>, Vec<Picture>, Vec<Hit>)> = (0..count).map(|_| Default::default()).collect();
    let mut ends = vec![0.0f32; count];
    let mut part = |y: f32, end: f32| {
        let index = ((y / PAGE).max(0.0) as usize).min(count - 1);
        ends[index] = ends[index].max(end);
        index
    };
    item.shapes.iter().for_each(|s| parts[part(s.y, s.y + s.h)].0.push(s));
    item.labels.iter().for_each(|l| parts[part(l.y - l.size, l.y + l.size)].1.push(l));
    item.pictures.iter().for_each(|p| parts[part(p.y, p.y + p.size)].2.push(p));
    item.hits.iter().for_each(|h| parts[part(h.y, h.y + h.h)].3.push(h));
    let mut first = 0;
    let pages = parts.into_iter().zip(ends).enumerate().map(|(index, ((shapes, labels, pictures, hits), end))| {
        let own = first;
        first += hits.len() as i32;
        let (shapes, labels, pictures, hits) = (VecModel::from(shapes), VecModel::from(labels), VecModel::from(pictures), VecModel::from(hits));
        Page { y: index as f32 * PAGE, end, first: own, shapes: ModelRc::new(shapes), labels: ModelRc::new(labels), pictures: ModelRc::new(pictures), hits: ModelRc::new(hits) }
    });
    pages.collect()
}

pub(crate) fn circle(x: f32, y: f32, r: f32) -> String {
    format!("M {} {y} A {r} {r} 0 1 1 {} {y} A {r} {r} 0 1 1 {} {y} Z", x - r, x + r, x - r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        (capital(&entry.text(store, store.get(id).unwrap())), entry.cause.iter().map(|c| c.name(store)).chain(entry.user(store).cloned()).collect::<Vec<_>>().join("|"))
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
        assert_eq!(door(own("a", call.clone())).1, "Input boolean|Ada Byron");
        let mut stranger = call;
        stranger["context_user_id"] = "u2".into();
        assert_eq!(door(own("a", stranger)).1, "Input boolean");
        // The automation, although a user started it.
        let run = json!({"context_event_type": "automation_triggered", "context_name": "Night", "context_entity_id": "automation.n", "context_user_id": "u1"});
        assert_eq!(door(own("a", run.clone())).1, "Night|Ada Byron");
        assert_eq!(entry(own("a", run)).row_user(&store), None);
        let change = json!({"context_state": "on", "context_entity_id": "sensor.word", "context_entity_id_name": "Other"});
        assert_eq!(door(own("a", change)).1, "Word");
        let message = json!({"domain": "binary_sensor", "entity_id": "binary_sensor.door", "message": "was checked because of sensor.word", "context_name": "Tool"});
        assert_eq!(door(message), ("Was checked because of Word".into(), "Tool".into()));
    }

    #[test]
    fn reads_what_triggered_an_automation() {
        let store = store();
        let run = |source: &str| {
            let raw = json!({"entity_id": "automation.n", "domain": "automation", "message": format!("triggered by {source}"), "source": source});
            show(&store, "sensor.word", raw)
        };
        for (source, cause) in [
            ("state of sensor.word", "Word"), ("numeric state of sensor.other", "sensor.other"), ("state of", "State"),
            ("time pattern", "Scheduled"), ("time", "Scheduled"), ("Home Assistant starting", "Home Assistant starting"),
            ("event 'x'", "Manual event received"), ("something", ""),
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
        let mut list = merge(None, &event(&[NOW - 90000.0, NOW - 50.0, NOW - 10.0]), NOW, 24.0, &[]);
        assert_eq!(ats(&list), [-10.0, -50.0]);
        // Older ones can follow, and known ones can come again.
        list = merge(Some(&mut list), &event(&[NOW - 30.0, NOW - 10.0, NOW]), NOW, 24.0, &[]);
        assert_eq!(ats(&list), [0.0, -10.0, -30.0, -50.0]);
        let many: Vec<f64> = (0..300).map(|i| NOW - 300.0 + f64::from(i)).collect();
        list = merge(Some(&mut list), &event(&many), NOW, 24.0, &[]);
        assert_eq!((ats(&list).len(), ats(&list)[0]), (MOST, 0.0));
        assert_eq!(merge(Some(&mut list), &Value::Null, NOW, 24.0, &[]), None);
    }

    #[test]
    fn draws_a_row_for_each_entry() {
        let mut store = store();
        let feed = Feed::logbook("binary_sensor.door");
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
        // The picture of the person takes the place of the initials once it is there.
        store.apply_states(&json!({"a": {"person.ada": {"s": "home", "a": {"user_id": "u1", "entity_picture": "/ada.png"}}, "person.bob": {"s": "home", "a": {"user_id": "u2", "entity_picture": "/bob.png"}}}}));
        let faces = |store: &Store| {
            let mut ui = Builder::new(store, 532.0, true, NOW);
            let end = ui.logbook(store.get("binary_sensor.door").unwrap(), &graph, 10.0, 532.0);
            let view = ui.finish(end);
            let faces: Vec<Picture> = view.items.iter().flat_map(|i| i.pictures.iter().collect::<Vec<_>>()).collect();
            (view.pictures, faces, view.items.iter().map(|i| i.key.to_string()).collect::<String>())
        };
        let (wanted, none, before) = faces(&store);
        assert_eq!((wanted.len(), wanted[0].source.as_str(), wanted[0].width, none.len()), (1, "/ada.png", 20, 0));
        assert_eq!(draw(&store).0.iter().filter(|t| *t == "AB").count(), 3);
        let mut loaded = |at: f64, image: Option<slint::Image>| {
            let known = crate::store::Picture { request: wanted[0].clone(), image, natural: 9, colors: None, place: Default::default(), at, live: false, page: false };
            store.pictures.insert("person.ada".into(), known);
            (faces(&store), draw(&store).0.iter().filter(|t| *t == "AB").count())
        };
        let image = || Some(slint::Image::from_rgb8(slint::SharedPixelBuffer::new(20, 20)));
        let ((_, shown, first), initials) = loaded(1.0, image());
        assert_eq!((shown.len(), shown[0].size, shown[0].face, initials), (3, 20.0, true, 0));
        let ((.., second), _) = loaded(2.0, image());
        assert!(before != first && first != second, "a new picture is drawn");
        assert_eq!(loaded(3.0, None).1, 3);
        // Without the integration there is nothing to show.
        store.apply_feed(feed, &Value::Null, NOW);
        assert_eq!(draw(&store), (vec![], 10.0, 0));
        assert!(!has_logbook(store.get("sensor.power").unwrap()) && has_logbook(store.get("sensor.word").unwrap()));
    }
}
