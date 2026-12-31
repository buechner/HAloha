//! The window that tells the whole story of an entry in the activity: what happened, when, and the
//! chain of causes before it.
//!
//! Home Assistant only sends the last cause with an entry. The others are searched for when the window
//! opens. Texts, order and sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::attributes::lines;
use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::cards::{Builder, LINE, View};
use crate::client::{Command, ticket};
use crate::color;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::logbook::{AUTOMATION, Cause, Entry, Face, What, badge_of, capital, circle, local};
use crate::picture_cards::silent;
use crate::store::{Entity, Feed, Store, domain};
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};
use slint::Color;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// A script can wait for hours before it does something.
const BEFORE: f64 = 86400.0;
const EPSILON: f64 = 0.001;
/// So many runs are looked at to find the one that caused an entry.
const RUNS: usize = 3;

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const SMALL_LINE: f32 = 19.2;
const PADDING: f32 = 12.0;
const ROW: f32 = 56.0;
const FACT: f32 = 40.0;
const SIGN: f32 = 32.0;
/// Where the texts start.
const TEXT: f32 = 57.0;
const CHEVRON: f32 = 36.0;
const LOADING: f32 = 114.0;

/// What is being asked for.
#[derive(Debug, PartialEq)]
enum Step {
    /// All that has the same context.
    Context(u64),
    /// The last runs of what caused the entry, to find that context.
    Runs(u64),
    /// Whether the entry belongs to this run. Others may follow.
    Run(u64, Vec<Box<str>>),
    /// The change that started a run.
    Trigger(u64),
    Done,
}

/// Something at the top of a chain.
#[derive(Debug, Clone, PartialEq)]
enum Origin {
    User(String),
    Cause(Cause),
}

/// An entry whose window is open, and what is known about its causes.
#[derive(Debug)]
pub struct Trace {
    entry: Rc<Entry>,
    step: Step,
    /// What belongs to the same context, in its order.
    rows: Vec<Rc<Entry>>,
    trigger: Option<Entry>,
    failed: bool,
    /// The state before, and the question for it.
    before: Option<String>,
    asks_before: Option<u64>,
    /// Names of actions, and the questions for them.
    names: HashMap<String, String>,
    asks_names: Vec<u64>,
}

fn time(at: f64) -> String {
    DateTime::from_timestamp_micros((at * 1e6) as i64).unwrap_or_default().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn ask(message: Value) -> (u64, Command) {
    let ticket = ticket();
    (ticket, Command::Ask { message, ticket })
}

fn entries(answer: &Value) -> Vec<Entry> {
    answer.as_array().into_iter().flatten().filter_map(Entry::parse).collect()
}

impl Trace {
    /// Also returns the first questions.
    pub fn start(store: &Store, entry: Rc<Entry>) -> (Self, Vec<Command>) {
        let mut trace = Trace {
            entry, step: Step::Done, rows: vec![], trigger: None, failed: false, before: None, asks_before: None, names: HashMap::new(), asks_names: vec![],
        };
        let entry = trace.entry.clone();
        let mut commands = vec![];
        if let What::State(..) = entry.what {
            let start = time(entry.at - 0.001);
            let (ticket, command) = ask(json!({
                "type": "history/history_during_period", "start_time": start, "end_time": time(entry.at), "minimal_response": true,
                "no_attributes": true, "entity_ids": [entry.entity],
            }));
            trace.asks_before = Some(ticket);
            commands.push(command);
        }
        if let Some(context) = &entry.context {
            let (ticket, command) = trace.ask_context(context);
            trace.step = Step::Context(ticket);
            commands.push(command);
        } else if let Some(entity) = entry.cause.as_ref().and_then(Cause::entity) {
            let (ticket, command) = trace.ask_entity(entity, entry.at);
            trace.step = Step::Runs(ticket);
            commands.push(command);
        } else {
            commands.extend(trace.settle(store, vec![]));
        }
        (trace, commands)
    }

    fn ask_context(&self, context: &str) -> (u64, Command) {
        ask(json!({"type": "logbook/get_events", "start_time": time(self.entry.at - BEFORE), "context_id": context}))
    }

    /// What happened to an entity until then.
    fn ask_entity(&self, entity: &str, at: f64) -> (u64, Command) {
        ask(json!({"type": "logbook/get_events", "start_time": time(at - BEFORE), "end_time": time(at + 1.0), "entity_ids": [entity]}))
    }

    /// Takes an answer, and returns more questions. `None` if it is not for this window.
    pub fn answer(&mut self, store: &Store, ticket: u64, result: &Result<Value, (String, String)>) -> Option<Vec<Command>> {
        if self.asks_before == Some(ticket) {
            self.asks_before = None;
            // Without it, the window only shows the new state.
            self.before = result.as_ref().ok().and_then(|r| r[&self.entry.entity][0]["s"].as_str()).map(str::to_string);
            return Some(vec![]);
        }
        if self.asks_names.contains(&ticket) {
            let texts = result.as_ref().ok().and_then(|r| r["resources"].as_object());
            let texts = texts.into_iter().flatten().filter(|(key, _)| key.ends_with(".name"));
            self.names.extend(texts.filter_map(|(key, name)| Some((key.clone(), name.as_str()?.to_string()))));
            return Some(vec![]);
        }
        let waits = match &self.step {
            Step::Context(t) | Step::Runs(t) | Step::Run(t, _) | Step::Trigger(t) => *t == ticket,
            Step::Done => false,
        };
        if !waits {
            return None;
        }
        let step = std::mem::replace(&mut self.step, Step::Done);
        let Ok(answer) = result else {
            // The entry itself still tells something.
            self.trigger = None;
            let _ = self.settle(store, vec![]);
            (self.step, self.failed) = (Step::Done, true);
            return Some(vec![]);
        };
        let found = entries(answer);
        Some(match step {
            Step::Context(_) => self.settle(store, found),
            Step::Runs(_) => {
                let mut runs: Vec<(f64, Box<str>)> = found.into_iter().filter(|e| e.at <= self.entry.at + EPSILON).filter_map(|e| Some((e.at, e.context?))).collect();
                runs.sort_by(|a, b| b.0.total_cmp(&a.0));
                runs.truncate(RUNS);
                self.try_runs(store, runs.into_iter().map(|run| run.1).collect())
            }
            Step::Run(_, _) if found.iter().any(|e| e.is(&self.entry)) => self.settle(store, found),
            Step::Run(_, others) => self.try_runs(store, others),
            Step::Trigger(_) => {
                let start = self.start_of_run().at;
                self.trigger = found.into_iter().rev().find(|e| matches!(e.what, What::State(..)) && e.at <= start + EPSILON);
                vec![]
            }
            Step::Done => vec![],
        })
    }

    fn try_runs(&mut self, store: &Store, mut runs: Vec<Box<str>>) -> Vec<Command> {
        if runs.is_empty() {
            return self.settle(store, vec![]);
        }
        let run = runs.remove(0);
        let (ticket, command) = self.ask_context(&run);
        self.step = Step::Run(ticket, runs);
        vec![command]
    }

    /// Keeps what belongs to the entry, and asks for what is still missing.
    fn settle(&mut self, store: &Store, found: Vec<Entry>) -> Vec<Command> {
        self.rows = found.into_iter().map(Rc::new).collect();
        if self.rows.is_empty() {
            self.rows.push(self.entry.clone());
        }
        // The entry in the list knows more about its own cause.
        if let Some(run) = self.rows.iter_mut().find(|row| row.run)
            && run.is(&self.entry)
        {
            *run = self.entry.clone();
        }
        let mut commands = vec![];
        if let Some(Cause::Action(domain, _)) = &self.start_of_run().cause {
            let (ticket, command) = ask(json!({
                "type": "frontend/get_translations", "language": store.locale.language, "category": "services", "integration": [domain],
            }));
            self.asks_names.push(ticket);
            commands.push(command);
        }
        let (origins, _) = self.origins(store);
        let changed = origins.iter().find_map(|origin| if let Origin::Cause(Cause::State(named)) = origin { named.entity.clone() } else { None });
        if let Some(entity) = changed {
            let (ticket, command) = self.ask_entity(&entity, self.start_of_run().at);
            self.step = Step::Trigger(ticket);
            commands.push(command);
        }
        commands
    }

    fn run(&self) -> Option<&Rc<Entry>> {
        self.rows.iter().find(|row| row.run)
    }

    fn start_of_run(&self) -> &Entry {
        self.run().unwrap_or(&self.entry)
    }

    /// Who or what comes first, and the automation or script whose own entry was not found.
    fn origins(&self, store: &Store) -> (Vec<Origin>, Option<Cause>) {
        let user = |entry: &Entry| entry.user(store).and(entry.user.clone()).map(Origin::User);
        let own = user(&self.entry);
        let Some(run) = self.run() else {
            let cause = self.entry.cause.clone();
            if cause.as_ref().is_some_and(Cause::is_run) {
                return (own.into_iter().collect(), cause);
            }
            return (own.or(cause.map(Origin::Cause)).into_iter().collect(), None);
        };
        let by_user = user(run);
        // The run does not name the user who started it, but what it did does.
        let more = own.filter(|_| by_user.is_none() && !run.is(&self.entry));
        let first = by_user.or_else(|| run.cause.clone().map(Origin::Cause));
        (more.into_iter().chain(first).collect(), None)
    }

    fn is_loading(&self) -> bool {
        self.step != Step::Done || self.asks_before.is_some()
    }

    /// The name of the action that a user or an integration has used.
    fn action(&self, store: &Store) -> String {
        let Some(Cause::Action(domain, service)) = &self.start_of_run().cause else { return String::new() };
        if service.is_empty() {
            return String::new();
        }
        let name = self.names.get(&format!("component.{domain}.services.{service}.name")).cloned();
        format::text(store, "log.action_used").replace("{name}", &name.unwrap_or_else(|| format!("{domain}.{service}")))
    }
}

/// The description of a trigger in the language of the user.
fn phrase(store: &Store, source: &str) -> String {
    let phrases = [
        ("numeric state of", "log.from_number"), ("state of", "log.from_state"), ("event", "log.from_event"), ("time pattern", "log.from_pattern"),
        ("time", "log.from_time"), ("Home Assistant stopping", "log.stopping"), ("Home Assistant starting", "log.starting"),
    ];
    let known = phrases.iter().find_map(|(english, key)| Some(format!("{}{}", format::text(store, key), source.strip_prefix(english)?)));
    known.unwrap_or_else(|| source.into())
}

/// The name of an entity, and where it is.
fn called(store: &Store, id: &str, fallback: Option<&str>) -> (String, String) {
    let names = store.targets.names.get(id);
    let own = names.map(|n| n.name.clone()).filter(|n| !n.is_empty());
    let name = own.or_else(|| store.get(id).map(|e| format::name(e, &Value::Null))).or_else(|| fallback.map(str::to_string)).unwrap_or_else(|| id.into());
    let place = names.map(|n| [n.area.as_str(), n.device.as_str()]).into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>();
    (name, place.join(" ▸ "))
}

fn at_that_time(store: &Store, id: &str, state: &str) -> Option<Entity> {
    store.get(id).map(|entity| Entity { state: state.into(), ..entity.clone() })
}

enum Sign {
    User { id: String, name: String },
    Icon(String, Color),
}

/// A row of the chain.
struct Link {
    sign: Sign,
    /// Automations and scripts have a sign with corners.
    run: bool,
    entity: Option<String>,
    name: String,
    more: String,
    state: String,
    time: String,
}

impl Builder<'_> {
    fn sign_of(&self, entity: &Entity) -> Sign {
        Sign::Icon(format::icon(self.context.store, entity, &Value::Null), color::state_color(entity, 0).map_or(self.palette.secondary, rgb))
    }

    fn origin(&self, trace: &Trace, origin: Origin) -> Link {
        let store = self.context.store;
        let grey = |icon: &str| Sign::Icon(format::glyph(icon), self.palette.secondary);
        let mut link = Link { sign: grey("mdi:puzzle"), run: false, entity: None, name: String::new(), more: trace.action(store), state: String::new(), time: String::new() };
        match origin {
            Origin::User(id) => {
                link.name = store.people.get(&id).cloned().unwrap_or_default();
                link.sign = Sign::User { id, name: link.name.clone() };
            }
            Origin::Cause(Cause::State(named)) => {
                link.name = Cause::State(named.clone()).name(store);
                link.more = String::new();
                link.sign = grey("mdi:state-machine");
                let Some(id) = named.entity else { return link };
                (link.name, link.more) = called(store, &id, Some(&link.name));
                let known = trace.trigger.as_ref().and_then(|e| if let What::State(state, _) = &e.what { Some(state.clone()) } else { None });
                if let Some(state) = known.or(named.state) {
                    let then = at_that_time(store, &id, &state);
                    link.sign = then.as_ref().map_or(link.sign, |entity| self.sign_of(entity));
                    link.state = then.map_or(state, |entity| format::state(store, &entity));
                    link.time = trace.trigger.as_ref().map(|e| format::precise_time(store, &local(e.at))).unwrap_or_default();
                }
                link.entity = Some(id);
            }
            Origin::Cause(cause) => {
                link.name = cause.name(store);
                link.sign = grey(cause.icon());
            }
        }
        link
    }

    /// An automation or script that is only known from what it did.
    fn missing_run(&self, trace: &Trace, cause: &Cause) -> Link {
        let store = self.context.store;
        let usual = if let Cause::Script(_) = cause { "log.ran" } else { "log.triggered" };
        Link {
            sign: Sign::Icon(format::glyph(cause.icon()), rgb(AUTOMATION)),
            run: true,
            entity: cause.entity().cloned(),
            name: cause.name(store),
            more: trace.entry.source.as_ref().map_or_else(|| format::text(store, usual).into(), |source| phrase(store, source)),
            state: String::new(),
            time: String::new(),
        }
    }

    fn row_of(&self, entry: &Entry) -> Link {
        let store = self.context.store;
        let unknown = Entity { id: entry.entity.clone(), ..Default::default() };
        let known = store.get(&entry.entity);
        let state = if let What::State(state, _) = &entry.what { Some(state) } else { None };
        let (name, more) = match entry.entity.as_str() {
            "" => (entry.name.clone().unwrap_or_default(), String::new()),
            id => called(store, id, entry.name.as_deref()),
        };
        let sign = match (known, state) {
            _ if entry.run => Sign::Icon(format::glyph(if domain(&entry.entity) == "script" { "mdi:script-text" } else { "mdi:robot" }), rgb(AUTOMATION)),
            (Some(entity), Some(state)) => self.sign_of(&Entity { state: state.clone(), ..entity.clone() }),
            (Some(entity), None) => Sign::Icon(format::icon(store, entity, &Value::Null), self.palette.secondary),
            (None, Some(_)) => Sign::Icon(format::icon(store, &unknown, &Value::Null), self.palette.secondary),
            (None, None) => Sign::Icon(format::glyph("mdi:puzzle"), self.palette.secondary),
        };
        Link {
            sign,
            run: entry.run,
            entity: Some(entry.entity.clone()).filter(|id| !id.is_empty()),
            name,
            // As in the original, only for what a run has changed.
            more: if entry.run { String::new() } else { more },
            state: entry.text(store, known.unwrap_or(&unknown)),
            time: format::precise_time(store, &local(entry.at)),
        }
    }

    /// From the first cause to the entry.
    fn chain(&self, trace: &Trace) -> Vec<Link> {
        let (origins, missing) = trace.origins(self.context.store);
        if origins.is_empty() && missing.is_none() && trace.run().is_none() && trace.rows.len() <= 1 {
            return vec![];
        }
        let own = |row: &Entry| if trace.entry.entity.is_empty() { row.is(&trace.entry) } else { row.entity == trace.entry.entity };
        let first = trace.rows.iter().position(|row| own(row)).unwrap_or(trace.rows.len());
        // What else the run did is no cause.
        let rows = trace.rows.iter().enumerate().filter(|(index, row)| own(row) || row.run && *index < first);
        let origins = origins.into_iter().map(|origin| self.origin(trace, origin));
        origins.chain(missing.map(|cause| self.missing_run(trace, &cause))).chain(rows.map(|(_, row)| self.row_of(row))).collect()
    }

    /// The window for an entry in the activity, below its title.
    pub fn activity_details(mut self, trace: &Trace) -> View {
        let store = self.context.store;
        let mut canvas = Canvas::default();
        let mut y = self.happened(&mut canvas, trace) + 16.0;
        let palette = self.palette;
        let w = self.context.width;
        if trace.failed {
            canvas.fill(block(0.0, y, w, 48.0, 8.0, 8.0), rgb(0xffa600).with_alpha(0.12));
            canvas.icon(&format::glyph("mdi:alert-outline"), 24.0, y + 24.0, 24.0, rgb(0xffa600));
            canvas.text(&fit(format::text(store, "log.failed"), FONT, false, w - 60.0), 48.0, y + 24.0, FONT, palette.text, false, Align::Left);
            y += 64.0;
        }
        canvas.text(format::text(store, "log.happened"), PADDING + 1.0, y + LINE / 2.0, FONT, palette.secondary, true, Align::Left);
        y += LINE + 4.0;
        let top = y;
        if trace.is_loading() {
            canvas.text(format::text(store, "energy.loading"), w / 2.0, y + LOADING / 2.0, FONT, palette.secondary, false, Align::Center);
            y += LOADING;
        } else {
            let links = self.chain(trace);
            if links.is_empty() {
                let text = lines(format::text(store, "log.no_cause"), w - 2.0 * PADDING);
                for (index, line) in text.iter().enumerate() {
                    canvas.text(line, PADDING + 1.0, y + PADDING + LINE * (index as f32 + 0.5), FONT, palette.secondary, false, Align::Left);
                }
                y += 2.0 * PADDING + LINE * text.len() as f32;
            }
            let users: HashSet<&str> = links.iter().filter_map(|l| if let Sign::User { id, .. } = &l.sign { Some(id.as_str()) } else { None }).collect();
            let faces = self.faces(&users, SIGN);
            for (index, link) in links.iter().enumerate() {
                let height = self.link(&mut canvas, link, &faces, y);
                if index > 0 {
                    // Points from the cause to what followed.
                    canvas.fill(format!("M 24 {0:.1} h 10 l -5 6 Z", y - 3.0), palette.divider);
                }
                y += height;
            }
            // They need not be on the dashboard. The entry itself is there already.
            let ids: BTreeSet<String> = links.iter().filter_map(|l| l.entity.clone()).filter(|id| *id != trace.entry.entity).collect();
            let more: Vec<String> = ids.into_iter().collect();
            if !more.is_empty() {
                self.need(Feed::Members { entities: more });
            }
        }
        self.frame(&mut canvas, top, y);
        self.canvas(Rect { x: 0.0, y: 0.0, w, h: y + 1.0 }, canvas, false, 0.0, silent());
        self.finish(y + 1.0)
    }

    fn frame(&self, canvas: &mut Canvas, top: f32, end: f32) {
        canvas.stroke(block(0.5, top + 0.5, self.context.width - 1.0, end - top, 12.0, 12.0), self.palette.divider, 1.0);
    }

    /// What, when, and which state it was before. Returns the end.
    fn happened(&self, canvas: &mut Canvas, trace: &Trace) -> f32 {
        let (store, palette, w) = (self.context.store, self.palette, self.context.width);
        let entry = &trace.entry;
        let link = self.row_of(entry);
        let right = w - PADDING - 1.0;
        let places = called(store, &entry.entity, None).1;
        self.names(canvas, &link.name, &places, right - if store.get(&entry.entity).is_some() { CHEVRON } else { 0.0 }, 0.0, ROW);
        if let Sign::Icon(icon, _) = &link.sign {
            canvas.icon(icon, PADDING + 1.0 + SIGN / 2.0, ROW / 2.0, 24.0, palette.secondary);
        }
        self.leads_to(canvas, link.entity.as_ref(), 0.0, ROW);
        let mut y = ROW;
        let fact = |canvas: &mut Canvas, y: f32, key: &'static str, height: f32| {
            canvas.fill(format!("M 0 {y:.1} h {w:.1} v 1 h -{w:.1} Z"), palette.divider);
            canvas.text(format::text(store, key), PADDING + 1.0, y + height / 2.0, FONT, palette.secondary, false, Align::Left);
        };
        let shown = |state: &str| at_that_time(store, &entry.entity, state).map_or_else(|| state.to_string(), |entity| format::state(store, &entity));
        let room = (w - 2.0 * PADDING) * 0.6;
        let (key, before, now) = match &entry.what {
            What::State(state, _) => ("log.state", trace.before.as_ref().filter(|b| *b != state).map(|b| shown(b)), shown(state)),
            _ => ("log.event", None, link.state.clone()),
        };
        let bold = key == "log.state";
        let arrow = if store.locale.right_to_left { "←" } else { "→" };
        let after = text_width(&now, FONT, bold);
        let middle = FONT + 8.0;
        let first = before.as_ref().map_or(0.0, |b| text_width(b, FONT, false) + middle);
        if first + after <= room {
            fact(canvas, y, key, FACT);
            let line = y + FACT / 2.0;
            canvas.text(&now, right, line, FONT, palette.text, bold, Align::Right);
            if let Some(before) = &before {
                let icon = if store.locale.right_to_left { "mdi:arrow-left" } else { "mdi:arrow-right" };
                canvas.icon(&format::glyph(icon), right - after - middle / 2.0, line, FONT, self.palette.disabled);
                canvas.text(before, right - after - middle, line, FONT, palette.secondary, false, Align::Right);
            }
            y += FACT;
        } else {
            let mut text = lines(&before.map_or(now.clone(), |b| format!("{b} {arrow} {now}")), room);
            text.truncate(8);
            let height = text.len() as f32 * LINE + 17.0;
            fact(canvas, y, key, height);
            for (index, line) in text.iter().enumerate() {
                canvas.text(line, right, y + 8.5 + LINE * (index as f32 + 0.5), FONT, palette.text, false, Align::Right);
            }
            y += height;
        }
        let height = 17.0 + LINE + SMALL_LINE;
        fact(canvas, y, "log.time", height);
        canvas.text(&format::exact_date_time(store, &local(entry.at)), right, y + 8.5 + LINE / 2.0, FONT, palette.text, false, Align::Right);
        let ago = capital(&format::relative_time(store, entry.at, self.now));
        canvas.text(&ago, right, y + 8.5 + LINE + SMALL_LINE / 2.0, SMALL, palette.secondary, false, Align::Right);
        y += height;
        self.frame(canvas, 0.0, y);
        y
    }

    /// Two lines, or one in the middle.
    fn names(&self, canvas: &mut Canvas, name: &str, more: &str, end: f32, y: f32, height: f32) {
        let room = end - TEXT;
        let block = LINE + if more.is_empty() { 0.0 } else { SMALL_LINE };
        let first = y + (height - block) / 2.0;
        canvas.text(&fit(name, FONT, true, room), TEXT, first + LINE / 2.0, FONT, self.palette.text, true, Align::Left);
        if !more.is_empty() {
            canvas.text(&fit(more, SMALL, false, room), TEXT, first + LINE + SMALL_LINE / 2.0, SMALL, self.palette.secondary, false, Align::Left);
        }
    }

    /// The arrow and the tap for the details of an entity, if they can be shown.
    fn leads_to(&self, canvas: &mut Canvas, entity: Option<&String>, y: f32, height: f32) {
        let store = self.context.store;
        if let Some(id) = entity.filter(|id| store.get(id).is_some()) {
            let w = self.context.width;
            canvas.icon(&format::glyph(store.locale.forth()), w - PADDING - 13.0, y + height / 2.0, 24.0, self.palette.secondary);
            canvas.hit(Rect { x: 0.0, y, w, h: height }, 0.0, Press::Details(id.clone()));
        }
    }

    /// Returns the height.
    fn link(&self, canvas: &mut Canvas, link: &Link, faces: &HashMap<String, Face>, y: f32) -> f32 {
        let palette = self.palette;
        let left = LINE + if link.more.is_empty() { 0.0 } else { SMALL_LINE };
        let beside = [(&link.state, LINE), (&link.time, SMALL_LINE)].iter().map(|(text, h)| if text.is_empty() { 0.0 } else { *h }).sum::<f32>();
        let height = ROW.max(16.0 + left.max(beside));
        let (x, center) = (PADDING + 1.0 + SIGN / 2.0, y + height / 2.0);
        match &link.sign {
            Sign::User { id, name } => badge_of(canvas, name, faces.get(id), (x, center), SIGN),
            Sign::Icon(icon, ink) => {
                let half = SIGN / 2.0;
                let shape = if link.run { block(x - half, center - half, SIGN, SIGN, 8.0, 8.0) } else { circle(x, center, half) };
                canvas.fill(shape, ink.with_alpha(0.15));
                canvas.icon(icon, x, center, 18.0, *ink);
            }
        }
        let known = link.entity.as_ref().is_some_and(|id| self.context.store.get(id).is_some());
        let right = self.context.width - PADDING - 1.0 - if known { CHEVRON } else { 0.0 };
        let state = fit(&link.state, FONT, false, (right - TEXT) * 0.6);
        let mut line = center - beside / 2.0;
        if !state.is_empty() {
            canvas.text(&state, right, line + LINE / 2.0, FONT, palette.text, false, Align::Right);
            line += LINE;
        }
        canvas.text(&link.time, right, line + SMALL_LINE / 2.0, SMALL, palette.secondary, false, Align::Right);
        let used = text_width(&state, FONT, false).max(text_width(&link.time, SMALL, false));
        self.names(canvas, &link.name, &link.more, right - if used > 0.0 { used + PADDING } else { 0.0 }, y, height);
        self.leads_to(canvas, link.entity.as_ref(), y, height);
        height
    }
}

#[cfg(test)]
#[path = "activity_details_tests.rs"]
mod tests;
