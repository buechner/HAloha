//! The to-do list card: tasks to check off, and a line to add more.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::action::Effect;
use crate::attributes::compare;
use crate::calendar;
use crate::canvas::{Align, Canvas, block, fit, rgb, wrap};
use crate::card::Card;
use crate::cards::{Actions, BORDER, Builder, TITLE, flag, none, supports};
use crate::features::{Entry, Press, call};
use crate::format;
use crate::grid::Rect;
use crate::store::{Entity, Feed, Store, domain};
use crate::{GripMove, Kind};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use crate::zones::Local;
use serde_json::{Value, json};
use slint::Color;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::rc::Rc;

pub(crate) struct TodoList;

/// The older card, which finds its list by itself.
pub(crate) struct ShoppingList;

pub(crate) const CREATE: u64 = 1;
pub(crate) const DELETE: u64 = 2;
pub(crate) const UPDATE: u64 = 4;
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
    /// When it was done.
    pub completed: Option<f64>,
}

/// The tasks of a card that can be moved, from top to bottom.
#[derive(Debug, PartialEq)]
pub struct Grip {
    pub card: Rc<str>,
    pub entity: String,
    /// ID and height.
    rows: Vec<(String, f32)>,
}

/// A task that is being moved.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub card: Rc<str>,
    pub id: String,
    start: f32,
    by: f32,
}

impl Grip {
    /// Changes what is dragged. In the end, it returns the task and the one above it.
    pub fn moved(&self, drag: &mut Option<Drag>, kind: GripMove, y: f32) -> Option<(String, Option<String>)> {
        match kind {
            GripMove::Start => {
                let mut end = 0.0;
                let row = self.rows.iter().find(|(_, h)| {
                    end += h;
                    y < end
                });
                *drag = row.map(|(id, _)| Drag { card: self.card.clone(), id: id.clone(), start: y, by: 0.0 });
            }
            GripMove::Cancel => *drag = None,
            GripMove::Move | GripMove::End => {
                let open = drag.as_mut().filter(|d| d.card == self.card)?;
                open.by = y - open.start;
                if kind == GripMove::End {
                    let Drag { id, by, .. } = drag.take()?;
                    let from = self.rows.iter().position(|(row, _)| *row == id)?;
                    let to = self.place(from, by);
                    if to != from {
                        let mut others = self.rows.iter().map(|(row, _)| row).filter(|row| **row != id);
                        let above = if to > 0 { others.nth(to - 1).cloned() } else { None };
                        return Some((id, above));
                    }
                }
            }
        }
        None
    }

    fn height(&self) -> f32 {
        self.rows.iter().map(|r| r.1).sum()
    }

    /// Where a task ends up. It changes places with another one at the middle of that one.
    fn place(&self, from: usize, by: f32) -> usize {
        let top = by + self.rows[..from].iter().map(|r| r.1).sum::<f32>();
        let bottom = top + self.rows[from].1;
        let mut y = 0.0;
        let mut place = 0;
        for (index, (_, h)) in self.rows.iter().enumerate() {
            let middle = y + h / 2.0;
            if (index < from && top > middle) || (index > from && bottom > middle) {
                place += 1;
            }
            y += h;
        }
        place
    }
}

/// Puts a task below another one, or at the beginning.
pub fn reorder(tasks: &mut Vec<Rc<Task>>, id: &str, above: Option<&str>) {
    let Some(from) = tasks.iter().position(|t| t.id == id) else { return };
    let task = tasks.remove(from);
    let to = above.and_then(|above| tasks.iter().position(|t| t.id == above)).map_or(0, |i| i + 1);
    tasks.insert(to, task);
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
    Some(Due { at: moment(text)?, day: None })
}

fn moment(text: &str) -> Option<f64> {
    let at = DateTime::parse_from_rfc3339(text).map(|at| at.timestamp() as f64).ok();
    at.or_else(|| seconds(text.parse().ok()?))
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
            completed: raw["completed"].as_str().and_then(moment),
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

/// Draws the card from top to bottom.
struct Page<'a, 'b> {
    ui: &'a Builder<'b>,
    card: &'a Value,
    entity: &'a Entity,
    canvas: Canvas,
    w: f32,
    y: f32,
    key: Rc<str>,
    /// The tasks that can be moved, and where they start.
    grip: Option<(Rc<Grip>, f32)>,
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

    /// All tasks that are not done, with handles to move them.
    fn movable(&mut self, tasks: &[&Rc<Task>]) {
        // Drawn once more, because their heights are needed first.
        let (canvas, top) = (std::mem::take(&mut self.canvas), self.y);
        let mut rows = vec![];
        for task in tasks {
            let start = self.y;
            self.task(task, true);
            rows.push((task.id.clone(), self.y - start));
        }
        (self.canvas, self.y) = (canvas, top);
        let grip = Grip { card: self.key.clone(), entity: self.entity.id.clone(), rows };

        let store = self.ui.context.store;
        let drag = store.drag.as_ref().filter(|d| d.card == self.key);
        let dragged = drag.and_then(|d| Some((grip.rows.iter().position(|(id, _)| *id == d.id)?, d.by)));
        let mut order: Vec<usize> = (0..tasks.len()).collect();
        if let Some((from, by)) = dragged {
            order.remove(from);
            order.insert(grip.place(from, by), from);
        }
        for index in order {
            if dragged.is_some_and(|(from, _)| from == index) {
                self.y += grip.rows[index].1;
            } else {
                self.task(tasks[index], true);
            }
        }
        let end = self.y;
        if let Some((from, by)) = dragged {
            // Above the others, and not outside of the list.
            let height = grip.rows[from].1;
            let start = top + grip.rows[..from].iter().map(|r| r.1).sum::<f32>();
            self.y = (start + by).min(end - height).max(top);
            let place = block(4.0, self.y, self.w - 8.0, height, 8.0, 8.0);
            self.canvas.fill(place.clone(), self.ui.palette.card);
            self.canvas.fill(place, self.ui.palette.divider);
            self.task(tasks[from], true);
        }
        self.y = end;
        self.grip = Some((Rc::new(grip), top));
    }

    fn task(&mut self, task: &Rc<Task>, moves: bool) {
        let palette = self.ui.palette;
        let enabled = !self.unavailable();
        let can_update = supports(self.entity, UPDATE);
        let deletes = supports(self.entity, DELETE) && !can_update && !moves;
        let done = task.done == Some(true);
        let ink = if enabled { palette.text } else { palette.disabled };
        let small = if enabled { palette.secondary } else { palette.disabled };
        let room = (self.w - LEFT - RIGHT - if deletes || moves { BUTTON } else { 0.0 }).max(20.0);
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
        if moves {
            let x = self.w - RIGHT + 8.0 - BUTTON / 2.0;
            self.canvas.icon(&format::glyph("mdi:drag-horizontal-variant"), x, middle, 24.0, ink);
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
        let by_hand = matches!(self.card["display_order"].as_str(), None | Some("none")) && supports(self.entity, MOVE);
        let moving = by_hand && store.reordering.contains(&self.key);
        let key = self.key.clone();
        let menu = || by_hand.then(|| Entry {
            effect: Effect::Reorder(key.clone()),
            ..entry(if moving { "todo_reorder_end" } else { "todo_reorder" }, "mdi:sort")
        });
        if moving {
            if !(open.is_empty() && other.is_empty()) {
                self.header("todo_reorder", menu(), 8.0);
                let in_time = |t: &&Rc<Task>| open.iter().chain(&other).any(|o| Rc::ptr_eq(o, t));
                self.movable(&tasks.iter().filter(in_time).collect::<Vec<_>>());
            }
        } else {
            if !open.is_empty() {
                if headers {
                    self.header("todo_open", menu(), 8.0);
                }
                open.iter().for_each(|t| self.task(t, false));
            }
            if !other.is_empty() {
                if !open.is_empty() {
                    self.divider();
                }
                let menu = if open.is_empty() { menu() } else { None };
                self.header("todo_no_status", menu, if open.is_empty() { 8.0 } else { 10.0 });
                other.iter().for_each(|t| self.task(t, false));
            }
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
            done.iter().for_each(|t| self.task(t, false));
        }
    }
}

/// The drawing, which ends at `y`, and where the line to add a task is.
fn page<'a, 'b>(ui: &'a Builder<'b>, card: &'a Value, entity: &'a Entity, w: f32) -> (Page<'a, 'b>, Option<f32>) {
    let mut page = Page { ui, card, entity, canvas: Canvas::default(), w, y: 1.0, key: calendar::key(card), grip: None };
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
    page.y += 1.0;
    (page, field)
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
            Some(entity) => page(ui, card, entity, width).0.y,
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
        let (Page { mut canvas, y: height, key, grip, .. }, field) = page(ui, card, entity, area.w);
        let typed = ui.context.store.codes.get(&key).cloned().unwrap_or_default();
        let hint = format::text(ui.context.store, "todo_add");
        // A task without a date would not be shown there.
        let add = Press::Add { card: key.clone(), entity: entity.id.clone(), asks: !card["due_date_period"].is_null() };
        let quiet = || Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        let titled = card["title"].is_string();
        if height > area.h + 0.5 {
            // Title and line scroll with the list. The button to add follows the other touch areas.
            canvas.presses.push(add);
            ui.canvas(area, canvas, true, 0.0, Actions { code: field.map(|_| key), grip: grip.as_ref().map(|g| g.0.clone()), ..quiet() });
            if let Some(item) = ui.last_item() {
                if let Some((grip, top)) = &grip {
                    (item.grip_y, item.grip_h) = (*top, grip.height());
                }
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
        if let Some((grip, y)) = grip {
            let place = Rect { x: area.x + area.w - 61.0, y: area.y + y, w: BUTTON, h: grip.height() };
            ui.push(Kind::Grip, place, |_| {}, Actions { grip: Some(grip), ..quiet() });
            ui.rise();
        }
    }
}

/// Whether a card has to find a to-do list by itself.
pub(crate) fn finds_list(card: &Value) -> bool {
    card["type"] == "shopping-list" && card["entity"].as_str().is_none_or(str::is_empty)
}

/// The card with its list, if there is one: that of the integration for
/// shopping lists, or else the first one by name.
fn with_list<'c>(ui: &Builder, card: &'c Value) -> Option<Cow<'c, Value>> {
    if !finds_list(card) {
        return Some(Cow::Borrowed(card));
    }
    let store = ui.context.store;
    // It stays the same while it is unavailable. Nothing may end up on another list.
    let shopping = |e: &&Entity| store.registry.get(&e.id).is_some_and(|r| r.platform == "shopping_list");
    let lists = || {
        let mut all: Vec<(String, &Entity)> = store.entities.values().filter(|e| e.domain() == "todo").map(|e| (format::name(e, &Value::Null), e)).collect();
        all.sort_by(|a, b| compare(&a.0, &b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        all.into_iter().map(|(_, e)| e)
    };
    let list = lists().find(shopping).or_else(|| lists().find(|e| e.state != "unavailable"))?;
    let mut card = card.clone();
    card["entity"] = list.id.as_str().into();
    Some(Cow::Owned(card))
}

impl Card for ShoppingList {
    fn masonry_size(&self, ui: &Builder, card: &Value) -> f32 {
        TodoList.masonry_size(ui, card)
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        with_list(ui, card).map_or(0.0, |card| TodoList.height(ui, &card, width))
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        TodoList.feeds(card)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        // Without any list there is nothing to see.
        let Some(found) = with_list(ui, card) else { return };
        if matches!(found, Cow::Owned(_)) {
            let feeds = TodoList.feeds(&found).into_iter().filter(|f| !ui.feeds.contains(f)).collect::<Vec<_>>();
            ui.feeds.extend(feeds);
        }
        TodoList.draw(ui, &found, area);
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
    fn tasks_can_be_moved() {
        let grip = Grip { card: "c".into(), entity: "todo.a".into(), rows: vec![("a".into(), 40.0), ("b".into(), 100.0), ("c".into(), 40.0)] };
        let to = |from: f32, to: f32| {
            let mut drag = None;
            assert_eq!(grip.moved(&mut drag, GripMove::Start, from), None);
            assert_eq!(grip.moved(&mut drag, GripMove::Move, to), None);
            let end = grip.moved(&mut drag, GripMove::End, to);
            assert_eq!(drag, None);
            end.map(|(id, above)| format!("{id}<{}", above.unwrap_or_default()))
        };
        assert_eq!([to(20.0, 60.0), to(90.0, 95.0), to(90.0, 75.0), to(160.0, 130.0)], [None, None, None, None]);
        assert_eq!(to(20.0, 75.0).unwrap(), "a<b");
        assert_eq!(to(20.0, 500.0).unwrap(), "a<c");
        assert_eq!(to(90.0, 55.0).unwrap(), "b<");
        assert_eq!(to(90.0, 105.0), None);
        assert_eq!(to(90.0, 115.0).unwrap(), "b<c");
        assert_eq!(to(160.0, 105.0).unwrap(), "c<a");
        assert_eq!(to(160.0, -50.0).unwrap(), "c<");
        assert_eq!(to(500.0, 0.0), None, "nothing is there");

        let mut store = store(127, some());
        let ids = |store: &Store| store.tasks["todo.a"].iter().map(|t| t.id.clone()).collect::<String>();
        reorder(store.tasks.get_mut("todo.a").unwrap(), "d", Some("b"));
        assert_eq!(ids(&store), "bdÄce");
        reorder(store.tasks.get_mut("todo.a").unwrap(), "c", None);
        assert_eq!(ids(&store), "cbdÄe");

        // The view shows where the task will be, and draws it above the others.
        let card = json!({"type": "todo-list", "entity": "todo.a"});
        store.reordering.insert(calendar::key(&card));
        let shown = view(&store, json!({}));
        assert_eq!(labels(&shown)[..3], ["Reorder items", "c", "3 days ago"]);
        let grip = shown.actions.iter().find_map(|a| a.grip.clone()).unwrap();
        grip.moved(&mut store.drag, GripMove::Start, 5.0);
        grip.moved(&mut store.drag, GripMove::Move, 5.0 + SINGLE);
        let shown = labels(&view(&store, json!({})));
        assert_eq!(shown[..8], ["Reorder items", "b", "d", "Next week", "Ä", "Today", "c", "3 days ago"]);
        assert!(view(&store, json!({"display_order": "alpha_asc"})).actions.iter().all(|a| a.grip.is_none()));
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

    #[test]
    fn a_shopping_list_finds_its_list() {
        let mut store = Store::new("en");
        let list = |name: &str, state: &str| json!({"s": state, "a": {"friendly_name": name, "supported_features": 15}});
        let show = |store: &Store, card: Value| Builder::new(store, 400.0, true, noon()).view(&json!({"cards": [card]}));
        let old = || json!({"type": "shopping-list", "title": "Buy"});
        let asked = |view: &View| view.feeds.iter().map(|f| if let Feed::Todo { entity } = f { entity.clone() } else { String::new() }).collect::<Vec<_>>();
        // The states may not be there yet, or there is no list.
        assert!(labels(&show(&store, old())).is_empty());

        store.apply_states(&json!({"a": {"todo.z": list("Alpha", "1"), "todo.a": list("Beta", "1"), "todo.gone": list("Aaa", "unavailable"), "light.a": {"s": "on", "a": {}}}}));
        assert_eq!(asked(&show(&store, old())), ["todo.z"]);
        let registry = json!({"entities": [{"ei": "todo.a", "pl": "shopping_list"}, {"ei": "todo.z", "pl": "local_todo"}]});
        store.set_registry(&registry, &["todo.a", "todo.z"].map(String::from).into());
        assert_eq!(asked(&show(&store, old())), ["todo.a"]);
        store.apply_feed(Feed::Todo { entity: "todo.a".into() }, &json!({"items": [task("Milk", "", "needs_action")]}), noon());
        assert!(labels(&show(&store, old())).contains(&"Milk".into()));
        // It does not turn to another list for a while.
        store.apply_states(&json!({"c": {"todo.a": {"+": {"s": "unavailable"}}}}));
        assert_eq!(asked(&show(&store, old())), ["todo.a"]);

        // A list that is named is one of the dashboard.
        let named = json!({"type": "shopping-list", "entity": "todo.z"});
        assert_eq!(ShoppingList.feeds(&named), [Feed::Todo { entity: "todo.z".into() }]);
        assert!(asked(&show(&store, named)).is_empty());
        assert!(ShoppingList.feeds(&old()).is_empty());
    }
}
