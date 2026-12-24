//! The to-do list card: tasks to check off, and a line to add more.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::action::Effect;
use crate::calendar;
use crate::canvas::{Align, Canvas, block, fit, rgb, wrap};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, TITLE, flag, none, supports};
use crate::features::{Entry, Press, call};
use crate::format;
use crate::grid::Rect;
use crate::store::{Entity, Feed, Store, domain};
use crate::{EventDetails, Kind};
use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::{Value, json};
use slint::Color;
use std::cmp::Ordering;
use std::rc::Rc;

pub(crate) struct TodoList;

const CREATE: u64 = 1;
const DELETE: u64 = 2;
const UPDATE: u64 = 4;
const MOVE: u64 = 8;

/// The line to add a task, and the space it takes.
const FIELD: f32 = 56.0;
const FIELD_SPACE: f32 = 80.0;
const BUTTON: f32 = 48.0;
/// Of a task with only its name.
const SINGLE: f32 = 46.4;
const LINE: f32 = 22.4;
const SMALL_LINE: f32 = 19.2;
/// Left end of the texts, and what stays free at their right.
const LEFT: f32 = 65.0;
const RIGHT: f32 = 21.0;
const WARNING: Color = Color::from_rgb_u8(0xff, 0xa6, 0);

#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    /// A day ends with its last second.
    pub at: f64,
    /// Without a time of day.
    pub day: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// Lists without IDs find a task by its name.
    pub id: String,
    pub name: String,
    pub description: String,
    /// Some lists have tasks that are neither open nor done.
    pub done: Option<bool>,
    pub due: Option<Due>,
}

fn seconds(at: NaiveDateTime) -> Option<f64> {
    Local.from_local_datetime(&at).earliest().map(|at| at.timestamp() as f64)
}

fn last_second(day: NaiveDate) -> Option<f64> {
    seconds(day.and_time(NaiveTime::from_hms_opt(23, 59, 59)?))
}

fn due(text: &str) -> Option<Due> {
    if let Ok(day) = text.parse::<NaiveDate>() {
        return Some(Due { at: last_second(day)?, day: Some(day) });
    }
    let at = DateTime::parse_from_rfc3339(text).map(|at| at.timestamp() as f64).ok();
    Some(Due { at: at.or_else(|| seconds(text.parse().ok()?))?, day: None })
}

pub fn parse(event: &Value) -> Vec<Rc<Task>> {
    let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let task = |raw: &Value| {
        let name = text(&raw["summary"]);
        Rc::new(Task {
            id: raw["uid"].as_str().unwrap_or(&name).to_string(),
            description: text(&raw["description"]),
            done: raw["status"].as_str().map(|s| s == "completed"),
            due: raw["due"].as_str().and_then(due),
            name,
        })
    };
    event["items"].as_array().into_iter().flatten().map(task).collect()
}

/// Letters in the order of a dictionary, where "Ä" is next to "A".
fn letters(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        match c {
            'ä' | 'á' | 'à' | 'â' | 'å' | 'ã' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ö' | 'ó' | 'ò' | 'ô' | 'õ' | 'ø' => out.push('o'),
            'ü' | 'ú' | 'ù' | 'û' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

/// The end of the last day whose tasks are shown.
fn limit(store: &Store, card: &Value, now: f64) -> Option<f64> {
    let period = &card["due_date_period"]["calendar"];
    let offset = period["offset"].as_i64().unwrap_or(0) as i32;
    let today = calendar::today(now);
    let months = |day: NaiveDate, count: i32| {
        let by = Months::new(count.unsigned_abs());
        if count < 0 { day.checked_sub_months(by) } else { day.checked_add_months(by) }
    };
    let month_end = |year: i32, month: u32| months(NaiveDate::from_ymd_opt(year, month, 1)?, 1)?.pred_opt();
    let days = |day: NaiveDate, count: i32| day.checked_add_signed(chrono::Duration::days(count.into()));
    let day = match period["period"].as_str()? {
        "day" => days(today, offset),
        "week" => {
            let past = format::weekday_index(store, today);
            days(today.checked_add_days(Days::new(6 - past))?, offset.checked_mul(7)?)
        }
        "month" => months(month_end(today.year(), today.month())?, offset),
        "year" => months(month_end(today.year(), 12)?, offset.checked_mul(12)?),
        _ => None,
    };
    last_second(day?)
}

fn sorted(card: &Value, tasks: &mut [&Rc<Task>]) {
    let at = |task: &Task| task.due.as_ref().map_or(f64::INFINITY, |d| d.at);
    match card["display_order"].as_str() {
        Some("alpha_asc") => tasks.sort_by_cached_key(|t| letters(&t.name)),
        Some("alpha_desc") => tasks.sort_by(|a, b| letters(&b.name).cmp(&letters(&a.name))),
        Some("duedate_asc") => tasks.sort_by(|a, b| at(a).partial_cmp(&at(b)).unwrap_or(Ordering::Equal)),
        Some("duedate_desc") => tasks.sort_by(|a, b| at(b).partial_cmp(&at(a)).unwrap_or(Ordering::Equal)),
        _ => {}
    }
}

/// `None` changes a task without a status to done, like the original.
fn toggle(entity: &str, task: &Task) -> Press {
    let status = if task.done == Some(false) || task.done.is_none() { "completed" } else { "needs_action" };
    Press::Call(call(entity, "update_item", json!({"item": task.id, "status": status})))
}

/// What the window with all of a task shows.
pub fn details(store: &Store, entity: &str, task: &Task, now: f64) -> EventDetails {
    let status = match task.done {
        Some(true) => "todo_done",
        Some(false) => "todo_open",
        None => "todo_no_status",
    };
    let mut lines = vec![format::text(store, status).to_string()];
    if let Some(due) = &task.due
        && let Some(at) = DateTime::from_timestamp(due.at as i64, 0)
    {
        let at = at.with_timezone(&Local);
        let date = format::long_date(store, at.date_naive());
        lines.push(if due.day.is_some() { date } else { format!("{date}, {}", format::time(store, &at)) });
    }
    let entity = store.get(entity);
    EventDetails {
        title: task.name.as_str().into(),
        mark: format::glyph("mdi:calendar-clock").into(),
        lines: lines.join("\n").into(),
        description: task.description.as_str().into(),
        calendar: entity.map(|e| format::name(e, &Value::Null)).unwrap_or_default().into(),
        changed: entity.map(|e| format::relative_time(store, e.last_changed, now)).unwrap_or_default().into(),
        icon: entity.map(|e| format::icon(store, e, &Value::Null)).unwrap_or_default().into(),
        color: rgb(0x009ac7),
    }
}

/// Draws the card from top to bottom.
struct Page<'a, 'b> {
    ui: &'a Builder<'b>,
    card: &'a Value,
    entity: &'a Entity,
    canvas: Canvas,
    w: f32,
    y: f32,
}

impl Page<'_, '_> {
    fn store(&self) -> &Store {
        self.ui.context.store
    }

    fn unavailable(&self) -> bool {
        matches!(self.entity.state.as_str(), "unavailable" | "unknown")
    }

    fn divider(&mut self) {
        let line = Rect { x: 1.0, y: self.y + 10.0, w: self.w - BORDER, h: 1.0 };
        self.canvas.fill(block(line.x, line.y, line.w, line.h, 0.0, 0.0), self.ui.palette.divider);
        self.y += 11.0;
    }

    /// Heading with a button that opens a menu. `gap` is the space above it.
    fn header(&mut self, name: &'static str, menu: Option<Entry>, gap: f32) {
        self.y += gap;
        let h = if menu.is_some() { BUTTON } else { LINE + 2.0 * 0.83 * 14.0 };
        let middle = self.y + h / 2.0;
        let (name, color) = (format::text(self.store(), name), self.ui.palette.text);
        self.canvas.text(name, 17.0, middle, 14.0, color, true, Align::Left);
        if let Some(entry) = menu {
            let x = self.w - 17.0 - BUTTON;
            self.canvas.icon(&format::glyph("mdi:dots-vertical"), x + BUTTON / 2.0, middle, 24.0, color);
            self.canvas.hit(Rect { x, y: self.y, w: BUTTON, h: BUTTON }, BUTTON / 2.0, Press::More(vec![entry]));
        }
        self.y += h;
    }

    fn checkbox(&mut self, x: f32, y: f32, done: Option<bool>, enabled: bool) {
        let shade = |color: Color| if enabled { color } else { color.with_alpha(0.5) };
        if done == Some(false) {
            let line = shade(rgb(if self.ui.dark { 0x7a7a7a } else { 0x989898 }));
            self.canvas.stroke(block(x + 1.0, y + 1.0, 18.0, 18.0, 3.0, 3.0), line, 2.0);
            return;
        }
        self.canvas.fill(block(x, y, 20.0, 20.0, 4.0, 4.0), shade(rgb(0x009ac7)));
        let mark = if done.is_some() { [(5.0, 11.3), (8.4, 14.6), (14.8, 5.9)] } else { [(5.0, 10.0), (10.0, 10.0), (15.0, 10.0)] };
        let [a, b, c] = mark.map(|(dx, dy)| format!("{:.1} {:.1}", x + dx, y + dy));
        self.canvas.stroke(format!("M {a} L {b} L {c}"), rgb(0xffffff), 1.8);
    }

    fn task(&mut self, task: &Rc<Task>) {
        let palette = self.ui.palette;
        let enabled = !self.unavailable();
        let can_update = supports(self.entity, UPDATE);
        let deletes = supports(self.entity, DELETE) && !can_update;
        let done = task.done == Some(true);
        let ink = if enabled { palette.text } else { palette.disabled };
        let small = if enabled { palette.secondary } else { palette.disabled };
        let room = (self.w - LEFT - RIGHT - if deletes { BUTTON } else { 0.0 }).max(20.0);
        let several = !task.description.is_empty() || task.due.is_some();
        let names = if several { wrap(&task.name, 14.0, room) } else { vec![task.name.replace('\n', " ")] };
        // Above the texts, a task with several lines has 20 pixels.
        let below = self.y + 20.0 + names.len() as f32 * LINE;
        let description = (!task.description.is_empty())
            .then(|| self.ui.brief_text(&task.description, Rect { x: LEFT, y: below, w: room, h: 0.0 }, 12.0, 3, small));

        let texts = names.len() as f32 * LINE
            + description.as_ref().map_or(0.0, |d| d.1)
            + if task.due.is_some() { SMALL_LINE } else { 0.0 };
        let h = if several { texts + 40.0 } else { SINGLE };
        let (top, middle) = (self.y, self.y + h / 2.0);
        if enabled {
            let row = Rect { x: 1.0, y: top, w: self.w - BORDER, h };
            let toggles = self.card["item_tap_action"] == "toggle" && can_update;
            let press = if toggles { toggle(&self.entity.id, task) } else { Press::Task(task.clone(), self.entity.id.clone()) };
            self.canvas.hit(row, 4.0, press);
            if can_update {
                self.canvas.hit(Rect { x: 1.0, w: LEFT - 9.0, ..row }, -1.0, toggle(&self.entity.id, task));
            }
        }
        self.checkbox(21.0, middle - 10.0, task.done, enabled && can_update);

        let mut y = middle - texts / 2.0;
        for name in names {
            let width = self.canvas.text(&name, LEFT, y + LINE / 2.0, 14.0, ink, false, Align::Left).min(room);
            self.canvas.cut(room);
            if done {
                self.canvas.fill(block(LEFT, y + LINE / 2.0, width, 1.0, 0.0, 0.0), ink);
            }
            y += LINE;
        }
        if let Some((description, height)) = description {
            self.canvas.add(description);
            y += height;
        }
        if let Some(due) = &task.due {
            let now = self.ui.context.now;
            let color = if due.at < now && !done && enabled { WARNING } else { small };
            let text = if due.day == Some(calendar::today(now)) {
                format::text(self.store(), "today").to_string()
            } else {
                format::due_time(self.store(), due.at, now)
            };
            self.canvas.icon(&format::glyph("mdi:clock"), LEFT + 7.0, y + SMALL_LINE / 2.0, 14.0, color);
            self.canvas.text(&fit(&text, 12.0, false, room - 18.0), LEFT + 18.0, y + SMALL_LINE / 2.0, 12.0, color, false, Align::Left);
        }
        if deletes && enabled {
            let x = self.w - RIGHT + 8.0 - BUTTON;
            self.canvas.icon(&format::glyph("mdi:delete"), x + BUTTON / 2.0, middle, 24.0, ink);
            let command = call(&self.entity.id, "remove_item", json!({"item": [task.id]}));
            self.canvas.hit(Rect { x, y: middle - BUTTON / 2.0, w: BUTTON, h: BUTTON }, BUTTON / 2.0, Press::Call(command));
        }
        self.y += h;
    }

    fn list(&mut self, tasks: &[Rc<Task>]) {
        let store = self.ui.context.store;
        let end = limit(store, self.card, self.ui.context.now);
        let of = |done: Option<bool>| {
            let in_time = |t: &Task| end.is_none_or(|end| t.due.as_ref().is_some_and(|d| d.at <= end));
            let mut found: Vec<&Rc<Task>> = tasks.iter().filter(|t| t.done == done && in_time(t)).collect();
            sorted(self.card, &mut found);
            found
        };
        let (open, other, done) = (of(Some(false)), of(None), of(Some(true)));
        let headers = !flag(&self.card["hide_section_headers"], false);
        let entry = |name: &'static str, icon: &str| Entry {
            label: format::text(store, name).into(),
            icon: format::glyph(icon),
            danger: false,
            question: None,
            effect: Effect::None,
        };

        if open.is_empty() && other.is_empty() {
            let lines = wrap(format::text(store, "todo_empty"), 14.0, self.w - BORDER - 64.0);
            self.y += 14.0 + 16.0;
            for line in lines {
                self.canvas.text(&line, 33.0, self.y + LINE / 2.0, 14.0, self.ui.palette.text, false, Align::Left);
                self.y += LINE;
            }
            self.y += 16.0 + 14.0;
        }
        if !open.is_empty() {
            if headers {
                let by_hand = matches!(self.card["display_order"].as_str(), None | Some("none"));
                let menu = (by_hand && supports(self.entity, MOVE)).then(|| Entry {
                    effect: Effect::Message(format::text(store, "no_reorder").into()),
                    ..entry("todo_reorder", "mdi:sort")
                });
                self.header("todo_open", menu, 8.0);
            }
            open.iter().for_each(|t| self.task(t));
        }
        if !other.is_empty() {
            if !open.is_empty() {
                self.divider();
            }
            self.header("todo_no_status", None, if open.is_empty() { 8.0 } else { 10.0 });
            other.iter().for_each(|t| self.task(t));
        }
        if !done.is_empty() && !flag(&self.card["hide_completed"], false) {
            self.divider();
            if headers {
                let menu = (supports(self.entity, DELETE) && !self.unavailable()).then(|| {
                    // All of them, even if the card does not show some.
                    let ids: Vec<&str> = tasks.iter().filter(|t| t.done == Some(true)).map(|t| t.id.as_str()).collect();
                    Entry {
                        danger: true,
                        question: Some(format::remove_question(store, ids.len())),
                        effect: Effect::Send(call(&self.entity.id, "remove_item", json!({"item": ids}))),
                        ..entry("todo_clear", "mdi:delete-sweep")
                    }
                });
                self.header("todo_done", menu, 10.0);
            } else {
                self.y += 10.0;
            }
            done.iter().for_each(|t| self.task(t));
        }
    }
}

/// The drawing, its height, and where the line to add a task is.
fn page(ui: &Builder, card: &Value, entity: &Entity, w: f32) -> (Canvas, f32, Option<f32>) {
    let mut page = Page { ui, card, entity, canvas: Canvas::default(), w, y: 1.0 };
    if card["title"].is_string() {
        page.y += TITLE;
    }
    let adds = !flag(&card["hide_create"], false) && supports(entity, CREATE);
    let field = adds.then_some(page.y + 16.0);
    if adds {
        page.y += FIELD_SPACE;
    }
    if let Some(tasks) = ui.context.store.tasks.get(&entity.id) {
        page.list(tasks);
    }
    (page.canvas, page.y + 1.0, field)
}

fn is_list(card: &Value) -> bool {
    card["entity"].as_str().is_some_and(|id| domain(id) == "todo")
}

impl Card for TodoList {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        if card["title"].is_string() { 5.0 } else { 3.0 }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        match ui.entity(&card["entity"]).filter(|_| is_list(card)) {
            Some(entity) => page(ui, card, entity, width).1,
            None => crate::cards::ROW,
        }
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        card["entity"].as_str().filter(|_| is_list(card)).map(|id| Feed::Todo { entity: id.into() }).into_iter().collect()
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if !is_list(card) {
            return ui.notice(area, "Specify an entity from within the todo domain");
        }
        let Some(entity) = ui.entity(&card["entity"]) else { return ui.missing(area, &card["entity"]) };
        let (mut canvas, height, field) = page(ui, card, entity, area.w);
        let key = calendar::key(card);
        let typed = ui.context.store.codes.get(&key).cloned().unwrap_or_default();
        let hint = format::text(ui.context.store, "todo_add");
        let add = Press::Add { card: key.clone(), entity: entity.id.clone() };
        let quiet = || Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        let titled = card["title"].is_string();
        if height > area.h + 0.5 {
            // Title and line scroll with the list. The button to add follows the other touch areas.
            canvas.presses.push(add);
            ui.canvas(area, canvas, true, 0.0, Actions { code: field.map(|_| key), ..quiet() });
            if let Some(item) = ui.last_item() {
                item.primary = card["title"].as_str().unwrap_or("").into();
                item.head = field.unwrap_or(0.0);
                item.secondary = hint.into();
                item.value = typed.into();
            }
            return ui.scrolls(height);
        }
        ui.canvas(area, canvas, true, 0.0, quiet());
        if titled {
            ui.title(card, Rect { h: TITLE, ..area }, 20.0);
        }
        if let Some(y) = field {
            let place = Rect { x: area.x + 17.0, y: area.y + y, w: area.w - 34.0, h: FIELD };
            ui.push(Kind::Entry, place, |item| {
                item.secondary = hint.into();
                item.value = typed.into();
            }, Actions { code: Some(key), press: Some(add), ..quiet() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;

    /// Wednesday, 23 December 2026, at noon.
    fn noon() -> f64 {
        Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap().timestamp() as f64
    }

    fn store(features: u64, items: Value) -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {"todo.a": {"s": "2", "a": {"supported_features": features}}}}));
        store.apply_feed(Feed::Todo { entity: "todo.a".into() }, &json!({"items": items}), noon());
        store
    }

    fn view(store: &Store, more: Value) -> View {
        let mut card = json!({"type": "todo-list", "entity": "todo.a"});
        card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Builder::new(store, 400.0, true, noon()).view(&json!({"cards": [card]}))
    }

    fn labels(view: &View) -> Vec<String> {
        use slint::Model;
        let all = view.items.iter().chain(&view.above).flat_map(|i| i.labels.iter().collect::<Vec<_>>());
        all.filter(|l| !l.icon).map(|l| l.text.to_string()).collect()
    }

    fn task(name: &str, due: &str, status: &str) -> Value {
        json!({"uid": name, "summary": name, "due": if due.is_empty() { Value::Null } else { due.into() }, "status": status})
    }

    fn some() -> Value {
        json!([
            task("b", "", "needs_action"), task("Ä", "2026-12-23", "needs_action"), task("c", "2026-12-20", "needs_action"),
            task("d", "2026-12-28T10:00:00", "needs_action"), task("e", "2026-12-22", "completed"),
        ])
    }

    #[test]
    fn shows_open_and_done_tasks() {
        let store = store(127, some());
        let all = labels(&view(&store, json!({})));
        assert_eq!(all, ["Active", "b", "Ä", "Today", "c", "3 days ago", "d", "Next week", "Completed", "e", "12 hours ago"]);
        let few = labels(&view(&store, json!({"hide_section_headers": true, "hide_completed": true})));
        assert_eq!(few, ["b", "Ä", "Today", "c", "3 days ago", "d", "Next week"]);
        let none = super::tests::store(127, json!([]));
        assert_eq!(labels(&view(&none, json!({}))), ["You have no to-do items!"]);
        let open = super::tests::store(127, json!([{"uid": "1", "summary": "x", "status": null}]));
        assert_eq!(labels(&view(&open, json!({}))), ["No status", "x"]);
        assert!(view(&store, json!({"entity": "light.a"})).items[0].primary.starts_with("Specify an entity"));
        assert!(view(&store, json!({"entity": "todo.gone"})).items[0].primary.starts_with("Entity not found"));
    }

    #[test]
    fn sorts_and_filters() {
        let store = store(127, some());
        let names = |more: Value| {
            let mut all = labels(&view(&store, more));
            all.retain(|l| l.chars().count() == 1);
            all.concat()
        };
        assert_eq!(names(json!({"display_order": "alpha_asc"})), "Äbcde");
        assert_eq!(names(json!({"display_order": "alpha_desc"})), "dcbÄe");
        assert_eq!(names(json!({"display_order": "duedate_asc"})), "cÄdbe");
        assert_eq!(names(json!({"display_order": "duedate_desc"})), "bdÄce");
        let until = |period: &str, offset: i32| names(json!({"due_date_period": {"calendar": {"period": period, "offset": offset}}}));
        assert_eq!([until("day", 0), until("day", -1), until("week", 0), until("week", 1)], ["Äce", "ce", "Äce", "Äcde"]);
        assert_eq!([until("month", 0), until("month", -1), until("year", 0), until("year", -1)], ["Äcde", "", "Äcde", ""]);
    }

    #[test]
    fn shows_only_what_the_list_can_do() {
        let presses = |features: u64, more: Value| {
            let view = view(&store(features, some()), more);
            (view.items.iter().any(|i| i.kind == Kind::Entry), view.actions[0].presses.clone())
        };
        let (adds, all) = presses(127, json!({}));
        let menus: Vec<&Entry> = all.iter().filter_map(|p| if let Press::More(m) = p { m.first() } else { None }).collect();
        assert!(adds && menus.len() == 2 && menus[1].danger);
        assert!(menus[1].question.as_ref().unwrap().contains("1 item will be"));
        assert_eq!(menus[1].effect, Effect::Send(call("todo.a", "remove_item", json!({"item": ["e"]}))));
        // Five check boxes on top of five rows.
        assert_eq!(all.len(), 12);
        assert!(!presses(127, json!({"hide_create": true})).0);

        let (adds, all) = presses(0, json!({"item_tap_action": "toggle"}));
        assert!(!adds && all.len() == 5 && all.iter().all(|p| matches!(p, Press::Task(..))));
        // Without a way to check them off, tasks can be deleted.
        let (_, all) = presses(DELETE, json!({"hide_completed": true}));
        assert_eq!(all[1], Press::Call(call("todo.a", "remove_item", json!({"item": ["b"]}))));
        let (_, all) = presses(UPDATE, json!({"item_tap_action": "toggle"}));
        assert_eq!(all[0], Press::Call(call("todo.a", "update_item", json!({"item": "b", "status": "completed"}))));
        assert_eq!(all[0], all[1]);
        assert_eq!(all[8], Press::Call(call("todo.a", "update_item", json!({"item": "e", "status": "needs_action"}))));
    }

    #[test]
    fn long_descriptions_are_cut_and_long_lists_scroll() {
        let text = "One\ntwo **three** and many more words that need another line\n\n- a point\n- another one";
        let long = store(127, json!([{"uid": "1", "summary": "x", "status": "needs_action", "description": text}]));
        let all = labels(&view(&long, json!({})));
        assert!(all.last().unwrap() == "a point…" && !all.contains(&"another one".into()), "{all:?}");

        let items: Vec<Value> = (0..20).map(|i| task(&format!("t{i}"), "", "needs_action")).collect();
        let store = store(127, items.into());
        let section = |rows: Value| {
            let card = json!({"type": "todo-list", "entity": "todo.a", "title": "T", "grid_options": {"rows": rows}});
            Builder::new(&store, 500.0, true, noon()).view(&json!({"sections": [{"cards": [card]}]}))
        };
        let fixed = section(json!(5));
        assert!(fixed.items.is_empty() && fixed.above[0].tall > fixed.above[0].h && fixed.above[0].head > 0.0);
        assert!(matches!(fixed.actions[0].presses.last(), Some(Press::Add { .. })));
        assert!(section(json!("auto")).above.is_empty());
    }
}
