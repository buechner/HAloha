//! The buttons that start a timer with other durations, and changing those.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, block, rgb, text_width};
use crate::cards::{Actions, Builder};
use crate::client::{Command, ticket};
use crate::day_picker::number;
use crate::empty_state::{HaButton, Look};
use crate::features::{Entry, Press, call};
use crate::action::Effect;
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::script_fields::{TIMER_TIME, new_timer};
use crate::store::{Entity, Feed, Store};
use crate::{GripMove, Kind};
use serde_json::{Value, json};
use slint::Color;
use std::rc::Rc;

const FONT: f32 = 14.0;
const PADDING: f32 = 24.0;
const PILL: f32 = 72.0;
const HIGH: f32 = 36.0;
/// Between two pills, and between rows and round buttons.
const APART: f32 = 40.0;
const GAP: f32 = 16.0;
const WIDEST: f32 = 384.0;
/// The buttons to add one and to end the changes.
const ROUND: f32 = 40.0;
const DELETE: f32 = 20.0;
/// A finger that moves less than this still taps.
const STILL: f32 = 8.0;

/// Changes the presets of a timer, or how they are shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Starts or ends the changes.
    Edit(bool),
    /// Asks for the duration of one of them, or of a new one.
    Open(Option<usize>),
    /// Keeps these from now on.
    Save(Vec<i64>),
}

/// The presets that can be changed now, and where they are.
#[derive(Debug, PartialEq)]
pub struct Pills {
    pub entity: String,
    places: Vec<Rect>,
    presets: Vec<i64>,
    /// Of the area that takes the touch.
    pub width: f32,
}

/// A preset that is below the finger.
#[derive(Debug, Clone, PartialEq)]
pub struct Carried {
    index: usize,
    start: (f32, f32),
    by: (f32, f32),
    moves: bool,
}

/// What a finger did with a preset.
#[derive(Debug, PartialEq)]
pub enum Done {
    Tapped(usize),
    Deleted(usize),
    Moved(Vec<i64>),
}

/// Whole seconds, each of them once.
fn sorted_out(presets: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut out = vec![];
    for seconds in presets {
        if seconds > 0 && !out.contains(&seconds) {
            out.push(seconds);
        }
    }
    out
}

pub fn presets(store: &Store, id: &str) -> Vec<i64> {
    let list = store.options.get(id).and_then(|o| o["timer"]["presets"].as_array());
    let seconds = |preset: &Value| preset.as_f64().or_else(|| preset.as_str()?.trim().parse().ok()).unwrap_or(0.0) as i64;
    sorted_out(list.into_iter().flatten().map(seconds))
}

/// Home Assistant only lets administrators change them.
pub fn can_change(store: &Store, entity: &Entity) -> bool {
    entity.domain() == "timer" && store.admin && store.options.contains_key(&entity.id)
}

/// The menu at the top of the window.
pub fn menu(store: &Store, id: &str) -> Vec<Entry> {
    let on = store.typed.presets;
    let entry = |icon: &str, key: &'static str, change: Change, question: Option<&'static str>| Entry {
        label: format::text(store, key).into(),
        icon: format::glyph(icon),
        danger: question.is_some(),
        effect: Effect::Presets(id.into(), change),
        question: question.map(|key| format::text(store, key).into()),
    };
    let mut entries = vec![entry(if on { "mdi:pencil-off" } else { "mdi:pencil" }, if on { "preset.exit" } else { "preset.edit_mode" }, Change::Edit(!on), None)];
    if !presets(store, id).is_empty() {
        entries.push(entry("mdi:playlist-remove", "preset.remove_all", Change::Save(vec![]), Some("preset.remove_all_text")));
    }
    entries
}

/// The question before one of them is deleted.
pub fn question(store: &Store) -> String {
    format!("{}\n{}", format::text(store, "preset.delete"), format::text(store, "preset.delete_text"))
}

/// Keeps the presets, and returns what the entity had before and the number of the question.
pub fn save(store: &mut Store, id: &str, presets: Vec<i64>) -> (Value, u64, Command) {
    let options = store.options.entry(id.into()).or_default();
    let before = options.clone();
    let mut own = options["timer"].as_object().cloned().unwrap_or_default();
    own.remove("presets");
    let presets = sorted_out(presets.into_iter());
    if !presets.is_empty() {
        own.insert("presets".into(), json!(presets));
    }
    if !options.is_object() {
        *options = json!({});
    }
    options["timer"] = own.clone().into();
    let ticket = ticket();
    let message = json!({"type": "config/entity_registry/update", "entity_id": id, "options_domain": "timer", "options": own});
    (before, ticket, Command::Ask { message, ticket })
}

impl Pills {
    /// The place that is closest to the middle of the one that is carried.
    fn target(&self, carried: &Carried) -> usize {
        let middle = |r: &Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (x, y) = middle(&self.places[carried.index]);
        let (x, y) = (x + carried.by.0, y + carried.by.1);
        let far = |r: &Rect| {
            let (a, b) = middle(r);
            // Another row is further away than it looks.
            (a - x).powi(2) + (2.0 * (b - y)).powi(2)
        };
        let all = self.places.iter().enumerate();
        all.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map_or(carried.index, |(index, _)| index)
    }

    pub fn moved(&self, carried: &mut Option<Carried>, kind: GripMove, (x, y): (f32, f32)) -> Option<Done> {
        match kind {
            GripMove::Start => {
                let within = |r: &Rect| x >= r.x - 12.0 && x < r.x + r.w + DELETE && y >= r.y - 12.0 && y < r.y + r.h + 8.0;
                *carried = self.places.iter().position(within).map(|index| Carried { index, start: (x, y), by: (0.0, 0.0), moves: false });
            }
            GripMove::Cancel => *carried = None,
            GripMove::Move | GripMove::End => {
                let open = carried.as_mut().filter(|c| c.index < self.places.len())?;
                open.by = (x - open.start.0, y - open.start.1);
                open.moves |= open.by.0.hypot(open.by.1) > STILL;
                if kind == GripMove::End {
                    let open = carried.take()?;
                    let place = &self.places[open.index];
                    if !open.moves {
                        let deletes = open.start.0 > place.x + place.w - 8.0 && open.start.1 < place.y + DELETE;
                        return Some(if deletes { Done::Deleted(open.index) } else { Done::Tapped(open.index) });
                    }
                    let to = self.target(&open);
                    if to != open.index {
                        let mut presets = self.presets.clone();
                        let one = presets.remove(open.index);
                        presets.insert(to, one);
                        return Some(Done::Moved(presets));
                    }
                }
            }
        }
        None
    }
}

/// Puts things of these widths into rows, in the middle. The first `pills` are pills.
fn flow(widths: &[f32], pills: usize, w: f32) -> Vec<Rect> {
    let gap = |index: usize| match index {
        0 => 0.0,
        i if i < pills => APART,
        i if i == pills => (APART + GAP) / 2.0,
        _ => GAP,
    };
    let mut rows: Vec<(f32, Vec<usize>)> = vec![];
    for (index, wide) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some((used, row)) if *used + gap(index) + wide <= w.min(WIDEST) => {
                *used += gap(index) + wide;
                row.push(index);
            }
            _ => rows.push((*wide, vec![index])),
        }
    }
    let mut out = vec![];
    let mut y = 0.0;
    for (used, row) in rows {
        let mut x = (w - used) / 2.0;
        let high = if row.iter().any(|i| *i >= pills) { ROUND } else { HIGH };
        for (nth, index) in row.into_iter().enumerate() {
            let h = if index < pills { HIGH } else { ROUND };
            x += if nth > 0 { gap(index) } else { 0.0 };
            out.push(Rect { x, y: y + (high - h) / 2.0, w: widths[index], h });
            x += widths[index];
        }
        y += high + GAP;
    }
    out
}

impl Builder<'_> {
    /// Returns where the buttons end.
    pub(crate) fn presets(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        self.need(Feed::Entry { entity: entity.id.clone() });
        let presets = presets(store, &entity.id);
        let changes = store.typed.presets && can_change(store, entity);
        if presets.is_empty() && !changes {
            return y;
        }
        let top = y + PADDING;
        let label = |seconds: i64| if seconds < 60 { format::numbered(store, "unit.second", seconds) } else { format::clock(seconds as f64) };
        let labels: Vec<String> = presets.iter().map(|p| label(*p)).collect();
        let wide = |label: &String| PILL.max(text_width(label, FONT, true) + 16.0);
        let widths = |order: &[usize]| order.iter().map(|i| wide(&labels[*i])).chain([ROUND, ROUND].into_iter().take(if changes { 2 } else { 0 })).collect::<Vec<f32>>();
        let count = labels.len();
        let mut order: Vec<usize> = (0..count).collect();
        let mut places = flow(&widths(&order), count, w);
        let end = places.iter().map(|p| top + p.y + p.h).fold(y, f32::max);
        if !changes {
            let enabled = entity.state != "unavailable";
            for (place, (seconds, text)) in places.into_iter().zip(presets.iter().zip(&labels)) {
                let start = Press::Call(call(&entity.id, "start", json!({"duration": seconds})));
                self.pill(Rect { y: top + place.y, ..place }, text, enabled, enabled.then_some(start));
            }
            return end;
        }
        let pills = Pills { entity: entity.id.clone(), places: places[..count].to_vec(), presets, width: w };
        let carried = store.typed.carried.as_ref().filter(|c| c.moves && c.index < count);
        let mut floating = None;
        if let Some(carried) = carried {
            let own = &pills.places[carried.index];
            floating = Some(Rect { x: own.x + carried.by.0, y: own.y + carried.by.1, ..own.clone() });
            order.remove(carried.index);
            order.insert(pills.target(carried), carried.index);
            places = flow(&widths(&order), count, w);
        }
        // The number of items stays the same, so that the finger keeps what it holds. The carried one is in front.
        let is_carried = |index: usize| carried.is_some_and(|c| c.index == index);
        let mut shown: Vec<(usize, Rect)> = order.iter().zip(&places).filter(|(i, _)| !is_carried(**i)).map(|(i, p)| (*i, p.clone())).collect();
        shown.extend(carried.map(|c| c.index).zip(floating));
        for (index, place) in &shown {
            self.pill(Rect { y: top + place.y, ..place.clone() }, &labels[*index], true, None);
        }
        let mut canvas = Canvas::default();
        for (_, place) in &shown {
            let (x, y) = (place.x + place.w - 2.0, place.y + 6.0);
            canvas.fill(block(x, y, DELETE, DELETE, 8.0, 8.0), rgb(if self.dark { 0x202020 } else { 0xe5e5e5 }));
            canvas.icon(&format::glyph("mdi:minus"), x + DELETE / 2.0, y + DELETE / 2.0, 12.0, self.palette.text);
        }
        let area = Rect { x: 0.0, y: top - 12.0, w, h: end - top + 24.0 };
        self.canvas(area.clone(), canvas, false, 0.0, silent());
        let height = pills.places.iter().map(|p| p.y + p.h).fold(0.0, f32::max);
        self.push(Kind::Grip, Rect { y: top, h: height, ..area }, |_| {}, Actions { pills: Some(Rc::new(pills)), ..silent() });
        for (place, (icon, change)) in places[count..].iter().zip([("mdi:plus", Change::Open(None)), ("mdi:check", Change::Edit(false))]) {
            let ink = self.palette.secondary;
            let mut canvas = Canvas::default();
            canvas.stroke(block(0.5, 0.5, ROUND - 1.0, ROUND - 1.0, 19.5, 19.5), ink, 1.0);
            canvas.icon(&format::glyph(icon), ROUND / 2.0, ROUND / 2.0, 24.0, ink);
            canvas.hit(Rect { x: 0.0, y: 0.0, w: ROUND, h: ROUND }, ROUND / 2.0, Press::Presets(entity.id.clone(), change));
            self.canvas(Rect { y: top + place.y, ..place.clone() }, canvas, false, 0.0, silent());
        }
        end
    }

    fn pill(&mut self, place: Rect, text: &str, enabled: bool, press: Option<Press>) {
        let ink = if enabled { self.palette.text } else { self.palette.disabled };
        let mut labels = Canvas::default();
        labels.text(text, place.w / 2.0, HIGH / 2.0, FONT, ink, true, Align::Center);
        let back: Color = self.track();
        self.press(place, back, ink, "", 0.0, labels, press, None);
        if let Some(pill) = self.last_item() {
            pill.offset = HIGH / 2.0;
        }
    }

    /// The window that asks for a duration. Returns its height.
    pub(crate) fn preset_page(&mut self, entity: &Entity, index: Option<usize>, w: f32) -> f32 {
        let store = self.context.store;
        let parts = new_timer(store).0;
        let [hours, minutes, seconds] = parts.each_ref().map(|part| i64::from(number(part)));
        self.duration_field(parts, w);
        let duration = hours * 3600 + minutes * 60 + seconds;
        let mut list = presets(store, &entity.id);
        match index {
            Some(index) if index < list.len() => list[index] = duration,
            _ => list.push(duration),
        }
        let press = |change: Change| Press::Presets(entity.id.clone(), change);
        let buttons = [
            HaButton { text: format::text(store, "preset.save"), icon: None, variant: "brand", look: Look::Accent, press: (duration > 0).then(|| press(Change::Save(list))) },
            HaButton { text: format::text(store, "cancel"), icon: None, variant: "brand", look: Look::Plain, press: Some(Press::Done(None)) },
        ];
        self.end_buttons(buttons, 108.4, w);
        164.4
    }

    /// Hours, minutes and seconds with their name above them.
    pub(crate) fn duration_field(&mut self, [h, m, s]: [String; 3], w: f32) {
        let mut canvas = Canvas::default();
        canvas.text(&format!("{} *", format::text(self.context.store, "timers.duration")), 4.0, 8.0, 12.0, self.palette.text, false, Align::Left);
        self.canvas(Rect { x: 0.0, y: 4.0, w, h: 16.0 }, canvas, false, 0.0, silent());
        self.push(Kind::Time, Rect { x: 0.0, y: 20.4, w: w.min(269.0), h: 56.0 }, |item| {
            item.key = TIMER_TIME.into();
            (item.value, item.secondary, item.primary) = (h.into(), m.into(), s.into());
            item.vertical = true;
        }, Actions { entity: Some(TIMER_TIME.into()), ..silent() });
    }

    /// The buttons that close a window, the first one at its edge.
    pub(crate) fn end_buttons(&mut self, buttons: [HaButton; 2], y: f32, w: f32) {
        // They are closer to the edge than the fields.
        let mut end = w + 8.0;
        for button in buttons {
            let wide = button.width();
            end -= wide;
            let mut canvas = Canvas::default();
            button.draw(&mut canvas, Rect { x: 0.0, y: 0.0, w: wide, h: ROUND }, self.dark);
            self.canvas(Rect { x: end, y, w: wide, h: ROUND }, canvas, false, 0.0, silent());
            end -= 12.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::details::Page;
    use slint::Model;

    fn store(presets: Value) -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {"timer.a": {"s": "idle", "a": {"duration": "0:05:00"}}}}));
        store.apply_feed(Feed::Entry { entity: "timer.a".into() }, &json!({"timer.a": {"options": {"timer": {"presets": presets, "other": 1}, "x": 2}}}), 0.0);
        store.admin = true;
        store
    }

    fn pills(store: &Store) -> (Vec<String>, Option<Rc<Pills>>, usize) {
        let view = Builder::new(store, 532.0, true, 0.0).details(store.get("timer.a").unwrap(), Page::Main);
        let texts = view.items.iter().filter(|i| i.kind == Kind::Option && i.h == HIGH).filter_map(|i| Some(i.labels.iter().next()?.text.to_string())).collect();
        (texts, view.actions.iter().find_map(|a| a.pills.clone()), view.items.len())
    }

    #[test]
    fn a_finger_moves_changes_and_deletes() {
        let mut store = store(json!([30, 300, 480, 600, 900]));
        assert!(pills(&store).1.is_none());
        store.typed.presets = true;
        let (texts, shown, count) = pills(&store);
        let shown = shown.unwrap();
        assert_eq!(texts, ["30 seconds", "5:00", "8:00", "10:00", "15:00"]);
        assert!(shown.places[4].y > shown.places[0].y, "there are two rows");
        let middle = |i: usize| (shown.places[i].x + 20.0, shown.places[i].y + 20.0);
        let mut carried = None;
        assert_eq!(shown.moved(&mut carried, GripMove::Start, middle(1)), None);
        assert_eq!(shown.moved(&mut carried, GripMove::End, middle(1)), Some(Done::Tapped(1)));
        let corner = (shown.places[1].x + shown.places[1].w + 8.0, shown.places[1].y + 2.0);
        shown.moved(&mut carried, GripMove::Start, corner);
        assert_eq!(shown.moved(&mut carried, GripMove::End, corner), Some(Done::Deleted(1)));
        // While it moves, the others make room, and there are as many items as before.
        shown.moved(&mut store.typed.carried, GripMove::Start, middle(0));
        shown.moved(&mut store.typed.carried, GripMove::Move, middle(2));
        let (texts, _, now) = pills(&store);
        assert_eq!((texts, now), (["5:00", "8:00", "10:00", "15:00", "30 seconds"].map(String::from).to_vec(), count));
        let end = shown.moved(&mut store.typed.carried, GripMove::End, middle(2));
        assert_eq!(end, Some(Done::Moved(vec![300, 480, 30, 600, 900])));
        assert_eq!(shown.moved(&mut store.typed.carried, GripMove::Move, middle(2)), None);
        // Between the pills is nothing to hold.
        shown.moved(&mut carried, GripMove::Start, (0.0, 0.0));
        assert_eq!(carried, None);
    }

    #[test]
    fn saves_what_home_assistant_expects() {
        let mut store = store(json!([30]));
        let (before, _, command) = save(&mut store, "timer.a", vec![300, 30, 300]);
        let Command::Ask { message, .. } = command else { panic!() };
        let wanted = json!({"type": "config/entity_registry/update", "entity_id": "timer.a", "options_domain": "timer", "options": {"presets": [300, 30], "other": 1}});
        assert_eq!((message, presets(&store, "timer.a")), (wanted, vec![300, 30]));
        assert_eq!(before["timer"]["presets"], json!([30]));
        assert_eq!(store.options["timer.a"]["x"], 2);
        assert_eq!(menu(&store, "timer.a").len(), 2);
        let Command::Ask { message, .. } = save(&mut store, "timer.a", vec![]).2 else { panic!() };
        assert_eq!((message["options"].clone(), menu(&store, "timer.a").len()), (json!({"other": 1}), 1));
        // Without any, there are still the buttons to add one and to end.
        store.typed.presets = true;
        assert!(pills(&store).1.is_some());
        store.admin = false;
        assert!(pills(&store).1.is_none() && !can_change(&store, store.get("timer.a").unwrap()));
    }
}
