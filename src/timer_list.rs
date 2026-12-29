//! The timers of a list that Home Assistant keeps, such as those of a voice assistant.
//!
//! Rules and sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::canvas::{Align, Canvas, Face, block, fit, rgb, styled_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, BORDER, Builder, flag, TITLE};
use crate::day_picker::number;
use crate::empty_state::{HIGH, HaButton, Look};
use crate::features::{Press, call};
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::script_fields::{TIMER_NAME, TIMER_TIME, new_timer};
use crate::store::{Entity, Feed, Store, domain};
use crate::tile_cards::filled;
use crate::format;
use serde_json::{Value, json};
use std::collections::HashMap;

// What a list supports.
const CREATE: u64 = 1;
const PAUSE: u64 = 2;
const CANCEL: u64 = 4;
const ADD: u64 = 8;
const REMOVE: u64 = 16;

const PADDING: f32 = 16.0;
const LINE: f32 = 22.4;
/// Of the time that remains, and its line.
const LARGE: f32 = 24.0;
const LARGE_LINE: f32 = 28.8;
const BUTTON: f32 = 48.0;
const BAR: f32 = 4.0;
/// Finished timers are shown for so many seconds.
const FINISHED: f64 = 300.0;

pub(crate) struct TimerList;

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
enum Status {
    Finished,
    Active,
    Paused,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListedTimer {
    id: String,
    name: Option<String>,
    status: Status,
    /// Seconds, when it was created and with the time that has been added.
    created: f64,
    total: f64,
    /// When it ends, how long it still runs after a pause, or when it has ended.
    at: f64,
}

impl ListedTimer {
    fn parse(raw: &Value) -> Option<Self> {
        let status = match raw["status"].as_str()? {
            "active" => Status::Active,
            "paused" => Status::Paused,
            "finished" => Status::Finished,
            _ => Status::Other,
        };
        let time = |key: &str| raw[key].as_str().and_then(format::parse_time).unwrap_or(0.0);
        Some(Self {
            id: raw["timer_id"].as_str()?.into(),
            name: raw["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string),
            status,
            created: raw["created_duration"].as_f64().unwrap_or(0.0),
            total: raw["total_duration"].as_f64().unwrap_or(0.0),
            at: match status {
                Status::Active => time("finishes_at"),
                Status::Paused => raw["paused_remaining"].as_f64().unwrap_or(0.0),
                _ => time("ended_at"),
            },
        })
    }

    fn remaining(&self, now: f64) -> f64 {
        match self.status {
            Status::Active => (self.at - now).max(0.0),
            Status::Paused => self.at.max(0.0),
            _ => 0.0,
        }
    }

    fn is_shown(&self, now: f64) -> bool {
        match self.status {
            Status::Finished => now - self.at < FINISHED,
            status => status != Status::Other,
        }
    }
}

/// Applies an event of the subscription of a list. Without one, the timers are not known any more.
pub fn apply(timers: &mut HashMap<String, Vec<ListedTimer>>, list: &str, event: &Value) {
    if event["type"] == "timers" {
        let all = event["timers"].as_array().into_iter().flatten().filter_map(ListedTimer::parse).collect();
        timers.insert(list.into(), all);
    } else if let Some(timer) = ListedTimer::parse(&event["timer"]) {
        let known = timers.entry(list.into()).or_default();
        let at = known.iter().position(|t| t.id == timer.id);
        match (at, event["event_type"] == "removed") {
            (Some(at), true) => _ = known.remove(at),
            (Some(at), false) => known[at] = timer,
            (None, true) => {}
            (None, false) => known.push(timer),
        }
    } else {
        timers.remove(list);
    }
}

/// The lists that a change of states is about, and whether they can be used now.
pub fn changed(event: &Value) -> Vec<(String, bool)> {
    let is_list = |id: &str| domain(id) == "timer_list";
    let of = |part: &str| event[part].as_object().into_iter().flatten().filter(|(id, _)| is_list(id));
    let added = of("a").map(|(id, state)| (id, &state["s"]));
    let states = added.chain(of("c").map(|(id, diff)| (id, &diff["+"]["s"]))).filter_map(|(id, state)| Some((id.clone(), state.as_str()? != "unavailable")));
    let gone = event["r"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|id| is_list(id));
    states.chain(gone.map(|id| (id.to_string(), false))).collect()
}

/// "0:35", "9:53" or "1:02:05".
fn clock(seconds: f64) -> String {
    let all = seconds.ceil().max(0.0) as u64;
    let (h, m, s) = (all / 3600, all / 60 % 60, all % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Such as "1 hour, 2 minutes, 5 seconds".
fn long_duration(store: &Store, seconds: f64) -> String {
    let all = seconds.max(0.0).round() as i64;
    let parts = [("unit.hour", all / 3600), ("unit.minute", all / 60 % 60), ("unit.second", all % 60)];
    let parts: Vec<String> = parts.into_iter().filter(|p| p.1 > 0).map(|(key, count)| format::numbered(store, key, count)).collect();
    let text = match parts.len() {
        2 => format::text(store, "units.2"),
        3 => format::text(store, "units.3"),
        _ => return parts.into_iter().next().unwrap_or_default(),
    };
    parts.iter().enumerate().fold(text.to_string(), |text, (index, part)| text.replace(&format!("{{{}}}", index + 1), part))
}

fn problem(card: &Value) -> Option<&'static str> {
    (!card["entity"].as_str().is_some_and(|id| domain(id) == "timer_list")).then_some("Specify an entity from within the timer_list domain")
}

fn shown(store: &Store, entity: &Entity, now: f64) -> Option<Vec<ListedTimer>> {
    let mut list: Vec<ListedTimer> = store.timers.get(&entity.id)?.iter().filter(|t| t.is_shown(now)).cloned().collect();
    list.sort_by(|a, b| a.status.partial_cmp(&b.status).unwrap().then(a.remaining(now).total_cmp(&b.remaining(now))));
    Some(list)
}

/// Height of a timer without its bar.
fn row_height(line: f32) -> f32 {
    (LARGE_LINE + line).max(BUTTON)
}

fn supports(entity: &Entity, feature: u64) -> bool {
    entity.attr("supported_features").and_then(Value::as_u64).unwrap_or(0) & feature > 0
}

fn list_height(store: &Store, entity: &Entity, now: f64, line: f32) -> f32 {
    match shown(store, entity, now) {
        None => 0.0,
        Some(list) if list.is_empty() => line + 2.0 * PADDING,
        Some(list) => list.len() as f32 * (row_height(line) + 2.0 * BAR + PADDING) - PADDING,
    }
}

impl Card for TimerList {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        if filled(&card["title"]).is_some() { 4.0 } else { 3.0 }
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { min_columns: 6, ..Default::default() }
    }

    fn height(&self, ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        let store = ui.context.store;
        let Some(entity) = ui.entity(&card["entity"]).filter(|_| problem(card).is_none()) else { return crate::cards::ROW };
        let title = if filled(&card["title"]).is_some() { TITLE } else { 0.0 };
        let content = if entity.state == "unavailable" {
            LINE
        } else {
            let create = supports(entity, CREATE) && !flag(&card["hide_create"], false);
            let list = list_height(store, entity, ui.now, LINE);
            (if create { HIGH + if list > 0.0 { PADDING } else { 0.0 } } else { 0.0 }) + list
        };
        title + content + 2.0 * PADDING + BORDER
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        card["entity"].as_str().filter(|_| problem(card).is_none()).map(|id| Feed::Timers { entity: id.into() }).into_iter().collect()
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if let Some(problem) = problem(card) {
            return ui.notice(area, problem);
        }
        let Some(entity) = ui.entity(&card["entity"]) else { return ui.missing(area, &card["entity"]) };
        ui.passive(Kind::Surface, area, |_| {});
        let mut y = area.y + BORDER / 2.0 + PADDING;
        if filled(&card["title"]).is_some() {
            ui.title(card, Rect { x: area.x + 1.0, h: TITLE, ..area }, 19.2);
            y += TITLE;
        }
        let (x, w) = (area.x + BORDER / 2.0 + PADDING, area.w - BORDER - 2.0 * PADDING);
        if entity.state == "unavailable" {
            return ui.timer_note(&format::state(ui.context.store, entity), Rect { x, y, w, h: LINE });
        }
        if supports(entity, CREATE) && !flag(&card["hide_create"], false) {
            ui.create_button(entity, x, y, w);
            y += HIGH + PADDING;
        }
        ui.timers(entity, x, y, w, LINE);
    }
}

impl Builder<'_> {
    fn timer_note(&mut self, text: &str, area: Rect) {
        let mut canvas = Canvas::default();
        canvas.text(&fit(text, 14.0, false, area.w), area.w / 2.0, area.h / 2.0, 14.0, self.palette.secondary, false, Align::Center);
        self.canvas(area, canvas, false, 0.0, silent());
    }

    fn create_button(&mut self, entity: &Entity, x: f32, y: f32, w: f32) {
        let mut canvas = Canvas::default();
        let text = format::text(self.context.store, "timers.add");
        HaButton { text, icon: Some("mdi:plus"), variant: "brand", look: Look::Filled, press: Some(Press::NewTimer(entity.id.clone())) }
            .draw(&mut canvas, Rect { x: 0.0, y: 0.0, w, h: HIGH }, self.dark);
        self.canvas(Rect { x, y, w, h: HIGH }, canvas, false, 0.0, silent());
    }

    /// The timers below each other. Every one is a drawing of its own, because only the active ones change.
    fn timers(&mut self, entity: &Entity, x: f32, y: f32, w: f32, line: f32) -> f32 {
        let store = self.context.store;
        let Some(list) = shown(store, entity, self.now) else { return y };
        if list.is_empty() {
            let h = line + 2.0 * PADDING;
            self.timer_note(format::text(store, "timers.none"), Rect { x, y, w, h });
            return y + h;
        }
        // Finished ones disappear after a while.
        self.ticking |= list.iter().any(|t| t.status != Status::Paused);
        let row = row_height(line);
        let mut y = y;
        for timer in &list {
            let canvas = self.listed_timer(entity, timer, w, line);
            self.canvas(Rect { x, y, w, h: row + 2.0 * BAR }, canvas, false, 0.0, silent());
            y += row + 2.0 * BAR + PADDING;
        }
        y - PADDING
    }

    fn listed_timer(&self, entity: &Entity, timer: &ListedTimer, w: f32, line: f32) -> Canvas {
        let store = self.context.store;
        let palette = &self.palette;
        let remaining = timer.remaining(self.now);
        let row = row_height(line);
        let middle = row / 2.0;
        let mut canvas = Canvas::default();
        let mut end = w;
        let press = |service: &str, more: Value| {
            let mut data = json!({"timer_id": timer.id});
            data.as_object_mut().unwrap().extend(more.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
            Press::Call(call(&entity.id, service, data))
        };
        let icon = |canvas: &mut Canvas, end: &mut f32, icon: &str, press: Press| {
            *end -= BUTTON;
            canvas.icon(&format::glyph(icon), *end + BUTTON / 2.0, middle, 24.0, palette.text);
            canvas.hit(Rect { x: *end, y: middle - BUTTON / 2.0, w: BUTTON, h: BUTTON }, BUTTON / 2.0, press);
        };
        let finished = timer.status == Status::Finished;
        if finished && supports(entity, REMOVE) {
            icon(&mut canvas, &mut end, "mdi:close", press("remove_timer", Value::Null));
        } else if !finished {
            if supports(entity, CANCEL) {
                icon(&mut canvas, &mut end, "mdi:close", press("cancel_timer", Value::Null));
            }
            if supports(entity, PAUSE) {
                let (name, service) = if timer.status == Status::Paused { ("mdi:play", "unpause_timer") } else { ("mdi:pause", "pause_timer") };
                icon(&mut canvas, &mut end, name, press(service, Value::Null));
            }
            if supports(entity, ADD) {
                let text = "+1:00";
                let wide = styled_width(text, 14.0, Face::Medium) + 24.0;
                end -= wide;
                canvas.text(text, end + wide / 2.0, middle, 14.0, palette.accent, true, Align::Center);
                canvas.hit(Rect { x: end, y: middle - 16.0, w: wide, h: 32.0 }, 16.0, press("add_time", json!({"duration": {"minutes": 1}})));
            }
        }
        let ink = match timer.status {
            Status::Finished => rgb(0xdb4437),
            Status::Paused => palette.secondary,
            _ => palette.text,
        };
        let top = (row - LARGE_LINE - line) / 2.0;
        canvas.text(&clock(remaining), 0.0, top + LARGE_LINE / 2.0, LARGE, ink, false, Align::Left);
        let name = timer.name.clone().unwrap_or_else(|| long_duration(store, timer.created));
        let name = match timer.status {
            Status::Finished => format::text(store, "timers.finished").replace("{name}", &name),
            Status::Paused => format::text(store, "timers.paused").replace("{name}", &name),
            _ => name,
        };
        canvas.text(&fit(&name, 14.0, false, end), 0.0, top + LARGE_LINE + line / 2.0, 14.0, palette.secondary, false, Align::Left);
        let share = if timer.total > 0.0 { (remaining / timer.total).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let bar = |w: f32| block(0.0, row + BAR, w, BAR, BAR / 2.0, BAR / 2.0);
        canvas.fill(bar(w), rgb(if self.dark { 0x363636 } else { 0xcccccc }));
        // Less than a pixel of the bar cannot be seen.
        if w * share >= 1.0 {
            canvas.fill(bar(w * share), palette.accent);
        }
        canvas
    }

    /// The window with the details of a list. Returns where it ends.
    pub(crate) fn timer_window(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        if entity.state == "unavailable" {
            return y;
        }
        self.feeds.push(Feed::Timers { entity: entity.id.clone() });
        let y = self.timers(entity, 0.0, y, w, 16.0);
        if !supports(entity, CREATE) {
            return y;
        }
        self.create_button(entity, 0.0, y + PADDING, w);
        y + PADDING + HIGH
    }

    /// The window that asks for a new timer.
    pub(crate) fn new_timer(&mut self, entity: &Entity, w: f32) -> f32 {
        const FIELD: f32 = 56.0;
        let store = self.context.store;
        self.feeds.push(Feed::Timers { entity: entity.id.clone() });
        let (parts, name) = new_timer(store);
        let [hours, minutes, seconds] = parts.each_ref().map(|part| number(part));
        let mut canvas = Canvas::default();
        canvas.text(&format!("{} *", format::text(store, "timers.duration")), 4.0, 8.0, 12.0, self.palette.text, false, Align::Left);
        self.canvas(Rect { x: 0.0, y: 4.0, w, h: 16.0 }, canvas, false, 0.0, silent());
        let [h, m, s] = parts;
        self.push(Kind::Time, Rect { x: 0.0, y: 20.4, w: w.min(269.0), h: FIELD }, |item| {
            item.key = TIMER_TIME.into();
            (item.value, item.secondary, item.primary) = (h.into(), m.into(), s.into());
            item.vertical = true;
        }, Actions { entity: Some(TIMER_TIME.into()), ..silent() });
        self.push(Kind::Input, Rect { x: 0.0, y: 92.4, w, h: FIELD }, |item| {
            item.key = TIMER_NAME.into();
            item.primary = format::text(store, "timers.name").into();
            item.value = name.as_str().into();
            item.vertical = true;
        }, silent());
        let mut data = json!({"duration": {"hours": hours, "minutes": minutes, "seconds": seconds}});
        if !name.trim().is_empty() {
            data["name"] = name.trim().into();
        }
        let ready = hours + minutes + seconds > 0;
        let start = ready.then(|| Press::Done(Some(call(&entity.id, "create_timer", data))));
        let buttons = [
            HaButton { text: format::text(store, "timers.start"), icon: None, variant: "brand", look: Look::Accent, press: start },
            HaButton { text: format::text(store, "cancel"), icon: None, variant: "brand", look: Look::Plain, press: Some(Press::Done(None)) },
        ];
        // They are closer to the edge than the fields.
        let mut end = w + 8.0;
        for button in buttons {
            let wide = button.width();
            end -= wide;
            let mut canvas = Canvas::default();
            button.draw(&mut canvas, Rect { x: 0.0, y: 0.0, w: wide, h: HIGH }, self.dark);
            self.canvas(Rect { x: end, y: 192.4, w: wide, h: HIGH }, canvas, false, 0.0, silent());
            end -= 12.0;
        }
        248.4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    const NOW: f64 = 1_767_614_400.0;

    fn raw(id: &str, status: &str, more: Value) -> Value {
        let mut timer = json!({"timer_id": id, "status": status, "created_duration": 600.0, "total_duration": 600.0});
        timer.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        timer
    }

    fn at(seconds: f64) -> String {
        chrono::DateTime::from_timestamp((NOW + seconds) as i64, 0).unwrap().to_rfc3339()
    }

    fn store(language: &str, features: u64) -> Store {
        let mut store = Store::new(language);
        store.apply_states(&json!({"a": {"timer_list.a": {"s": "4", "a": {"supported_features": features}}, "timer_list.off": {"s": "unavailable", "a": {}}}}));
        let timers = json!([
            raw("run", "active", json!({"finishes_at": at(300.0), "name": "Pasta"})),
            raw("hold", "paused", json!({"paused_remaining": 45.0})),
            raw("soon", "active", json!({"finishes_at": at(34.2), "created_duration": 3725.0})),
            raw("done", "finished", json!({"ended_at": at(-10.0)})), raw("old", "finished", json!({"ended_at": at(-400.0)})), raw("no", "cancelled", json!({})),
        ]);
        store.apply_feed(Feed::Timers { entity: "timer_list.a".into() }, &json!({"type": "timers", "timers": timers}), NOW);
        store
    }

    fn view(store: &Store, card: Value) -> crate::cards::View {
        Builder::new(store, 440.0, true, NOW).view(&json!({"type": "sections", "max_columns": 1, "sections": [{"cards": [card]}]}))
    }

    fn texts(view: &crate::cards::View) -> Vec<String> {
        let icon = |c: char| ('\u{e000}'..='\u{f8ff}').contains(&c) || c > '\u{f0000}';
        view.items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).filter(|t| !t.chars().all(icon)).collect()
    }

    #[test]
    fn shows_timers_in_the_order_of_the_original() {
        let view = view(&store("en", 63), json!({"type": "timer-list", "entity": "timer_list.a", "title": "Kitchen"}));
        assert_eq!(texts(&view), [
            "Add timer", "0:00", "10 minutes (finished)", "+1:00", "0:34", "1 hour, 2 minutes, 5 seconds", "+1:00", "5:00", "Pasta", "+1:00", "0:45", "10 minutes (paused)",
        ]);
        assert!(view.ticking);
        // The same height as the original, with four timers.
        assert!((view.items[0].h - 447.5).abs() < 0.2, "{}", view.items[0].h);
        assert_eq!(TimerList.feeds(&json!({"entity": "timer_list.a"})), [Feed::Timers { entity: "timer_list.a".into() }]);
        assert!(TimerList.feeds(&json!({"entity": "light.a"})).is_empty());
    }

    #[test]
    fn only_offers_what_a_list_supports() {
        let card = json!({"type": "timer-list", "entity": "timer_list.a"});
        let presses = |features: u64, card: &Value| view(&store("de", features), card.clone()).actions.iter().map(|a| a.presses.len()).sum::<usize>();
        // One to add, one of the finished timer, and three of each other one.
        assert_eq!(presses(63, &card), 11);
        assert_eq!(presses(0, &card), 0);
        assert_eq!(presses(CREATE | CANCEL, &card), 4);
        assert_eq!(presses(63, &json!({"type": "timer-list", "entity": "timer_list.a", "hide_create": true})), 10);
        let off = view(&store("en", 63), json!({"type": "timer-list", "entity": "timer_list.off"}));
        assert_eq!(texts(&off), ["Unavailable"]);
        let wrong = view(&store("en", 63), json!({"type": "timer-list", "entity": "light.a"}));
        assert!(wrong.items[0].primary.starts_with("Specify an entity"));
    }

    #[test]
    fn follows_the_events_of_the_list() {
        let mut timers = HashMap::new();
        let mut event = |event: Value| {
            apply(&mut timers, "a", &event);
            timers.get("a").map(|l| l.iter().map(|t| (t.id.clone(), t.status)).collect::<Vec<_>>())
        };
        assert_eq!(event(json!({"type": "timers", "timers": []})), Some(vec![]));
        let change = |kind: &str, status: &str| json!({"type": "change", "event_type": kind, "timer": raw("x", status, json!({}))});
        assert_eq!(event(change("created", "active")), Some(vec![("x".into(), Status::Active)]));
        assert_eq!(event(change("paused", "paused")), Some(vec![("x".into(), Status::Paused)]));
        assert_eq!(event(change("removed", "finished")), Some(vec![]));
        assert_eq!(event(Value::Null), None);
    }

    #[test]
    fn knows_when_a_list_comes_and_goes() {
        let event = json!({"a": {"timer_list.a": {"s": "1"}, "light.a": {"s": "on"}}, "c": {"timer_list.b": {"+": {"s": "unavailable"}}, "timer_list.c": {"+": {"a": {}}}}, "r": ["timer_list.d", "light.b"]});
        assert_eq!(changed(&event), [("timer_list.a".to_string(), true), ("timer_list.b".to_string(), false), ("timer_list.d".to_string(), false)]);
        assert_eq!(long_duration(&Store::new("de"), 3725.0), "1 Stunde, 2 Minuten und 5 Sekunden");
        assert_eq!((clock(0.0), clock(59.1), clock(3725.0)), ("0:00".into(), "1:00".into(), "1:02:05".into()));
    }
}
