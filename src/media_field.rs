//! The field of a script for something to play, or for a picture.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::canvas::{Align, Canvas, block, fit, wrap};
use crate::cards::{Actions, Builder};
use crate::features::{Choice, Press, call};
use crate::format;
use crate::grid::Rect;
use crate::media_browser::{Act, Pick, class_icon, thumbnail};
use crate::picture_cards::silent;
use crate::store::{Entity, Store, domain};
use serde_json::{Map, Value, json};

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const HIGH: f32 = 56.0;
const GAP: f32 = 16.0;
const CARD: f32 = 58.0;
const BETWEEN: f32 = 8.0;
/// The feature of players that can show what they have.
const BROWSE: u64 = 131_072;
/// What can be typed if they cannot.
const PARTS: [(&str, &str); 2] = [("media_content_id", "media.id"), ("media_content_type", "media.type")];

/// The media in a value, each with its place in the list if there can be several. The last one is empty then.
fn parts<'v>(more: &Value, value: &'v Value) -> Vec<(Option<usize>, &'v Value)> {
    let known: Vec<&Value> = match value {
        Value::Array(all) => all.iter().collect(),
        Value::Null => vec![],
        one => vec![one],
    };
    if more["multiple"] == true {
        known.into_iter().chain([&Value::Null]).enumerate().map(|(index, value)| (Some(index), value)).collect()
    } else {
        vec![(None, known.first().copied().unwrap_or(&Value::Null))]
    }
}

/// Which types are wanted. Without them, a player has to be chosen first.
pub(crate) fn accepts(more: &Value) -> Vec<String> {
    more["accept"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

fn player(value: &Value) -> &str {
    value["entity_id"].as_str().unwrap_or("")
}

/// Whether the player of an entry cannot show what it has.
fn must_type(store: &Store, more: &Value, value: &Value) -> bool {
    let id = player(value);
    accepts(more).is_empty() && !id.is_empty() && store.candidates.as_ref().is_some_and(|all| all.iter().find(|c| c.id == id).is_none_or(|c| c.features & BROWSE == 0))
}

/// Changes an entry of a field. `None` removes it.
pub(crate) fn set(known: &Value, index: Option<usize>, new: Value) -> Value {
    let Some(index) = index else { return new };
    let mut all = known.as_array().cloned().unwrap_or_default();
    if new.is_null() {
        if index < all.len() {
            all.remove(index);
        }
    } else if index < all.len() {
        all[index] = new;
    } else {
        all.push(new);
    }
    if all.is_empty() { Value::Null } else { all.into() }
}

/// Changes a text of an entry. `part` is the name of it, with the place in the list before it.
pub(crate) fn set_text(known: &Value, part: &str, text: &str) -> Value {
    let (index, key) = part.split_once(':').map_or((None, part), |(index, key)| (index.parse::<usize>().ok(), key));
    let mut new = index.map_or(known, |i| &known[i]).clone();
    if !new.is_object() {
        return known.clone();
    }
    new[key] = text.into();
    set(known, index, new)
}

fn text_id(id: &str, index: Option<usize>, key: &str) -> String {
    let field = id.split_once('.').map_or(id, |(_, field)| field);
    let index = index.map_or_else(String::new, |i| format!("{i}:"));
    format!("input_text.{field}.={index}{key}")
}

/// The entities behind the fields for typing.
pub(crate) fn texts(store: &Store, id: &str, more: &Value, value: &Value) -> Vec<Entity> {
    let typed = parts(more, value).into_iter().filter(|(_, v)| must_type(store, more, v));
    let all = typed.flat_map(|(index, value)| PARTS.map(|(key, _)| (text_id(id, index, key), value[key].as_str().unwrap_or("").to_string())));
    all.map(|(id, state)| Entity { id, state, attributes: Map::from_iter([("mode".to_string(), json!("text"))]), ..Default::default() }).collect()
}

fn hint_lines(store: &Store, w: f32) -> Vec<String> {
    wrap(format::text(store, "media.no_browsing"), SMALL, w)
}

pub(crate) fn height(store: &Store, more: &Value, value: &Value, w: f32) -> f32 {
    let head = if accepts(more).is_empty() { HIGH + GAP } else { 0.0 };
    let one = |value: &Value| head + if must_type(store, more, value) { hint_lines(store, w).len() as f32 * 16.0 + 2.0 * (HIGH + BETWEEN) } else { CARD };
    parts(more, value).into_iter().map(|(_, v)| one(v) + BETWEEN).sum()
}

impl Builder<'_> {
    pub(crate) fn media_picker(&mut self, id: &str, more: &Value, value: &Value, enabled: bool, area: Rect) {
        let store = self.context.store;
        let accept = accepts(more);
        let mut y = area.y;
        for (index, value) in parts(more, value) {
            let chosen = player(value);
            let set = |value: Value| call(id, "set_media", json!({"index": index, "value": value}));
            if accept.is_empty() {
                let players = store.candidates.iter().flatten().filter(|c| domain(&c.id) == "media_player");
                let choices: Vec<Choice> = players
                    .map(|c| Choice {
                        label: c.name.clone(),
                        icon: String::new(),
                        selected: c.id == chosen,
                        command: set(json!({"entity_id": c.id, "media_content_id": "", "media_content_type": ""})),
                    })
                    .collect();
                let shown = choices.iter().find(|c| c.selected).map_or(chosen, |c| c.label.as_str()).to_string();
                let press = if enabled && !choices.is_empty() { Press::Menu(choices) } else { Press::Nothing };
                self.push(Kind::Choice, Rect { y, h: HIGH, ..area }, |item| {
                    item.primary = format::text(store, "media.player").into();
                    item.value = shown.into();
                    item.disabled = !enabled;
                }, Actions { press: Some(press), ..silent() });
                y += HIGH + GAP;
            }
            if must_type(store, more, value) {
                y = self.media_texts(id, index, value, enabled, Rect { y, ..area }) + BETWEEN;
                continue;
            }
            let ready = enabled && !(accept.is_empty() && chosen.is_empty());
            let pick = Pick { field: id.into(), index, accept: accept.clone(), known: value.clone() };
            let press = ready.then(|| Press::Media(Act::Start(chosen.into(), Some(pick))));
            // An entry of a list can be removed.
            let remove = (index.is_some() && !value.is_null()).then(|| enabled.then(|| Press::Call(set(Value::Null))));
            self.media_card(value, ready, press, remove, Rect { y, h: CARD, ..area });
            y += CARD + BETWEEN;
        }
    }

    fn media_card(&mut self, value: &Value, ready: bool, press: Option<Press>, remove: Option<Option<Press>>, area: Rect) {
        let store = self.context.store;
        let ink = if ready { self.palette.text } else { self.palette.disabled };
        let about = &value["metadata"];
        let id = value["media_content_id"].as_str().filter(|id| !id.is_empty());
        let picture = about["thumbnail"].as_str().filter(|t| !t.is_empty() && id.is_some());
        let mut canvas = Canvas::default();
        canvas.stroke(block(0.5, 0.5, area.w - 1.0, area.h - 1.0, 11.5, 11.5), self.palette.divider, 1.0);
        let middle = area.h / 2.0;
        if picture.is_none() {
            let icon = match (id, about["media_class"].as_str()) {
                (None, _) => "mdi:plus",
                (_, None) => "mdi:play-box",
                (_, Some(class)) => class_icon(class, about["children_media_class"].as_str().unwrap_or("")),
            };
            canvas.icon(&format::glyph(icon), 29.0, middle, 24.0, ink);
        }
        let title = id.map_or(format::text(store, "media.choose"), |id| about["title"].as_str().unwrap_or(id));
        let end = area.w - if remove.is_some() { 56.0 } else { 12.0 };
        canvas.text(&fit(title, FONT, false, end - 61.0), 61.0, middle, FONT, ink, false, Align::Left);
        if let Some(press) = press {
            canvas.hit(Rect { x: 0.0, y: 0.0, w: area.w, h: area.h }, 12.0, press);
        }
        if let Some(remove) = remove {
            canvas.icon(&format::glyph("mdi:delete"), area.w - 32.0, middle, 24.0, if remove.is_some() { self.palette.secondary } else { self.palette.disabled });
            if let Some(press) = remove {
                canvas.hit(Rect { x: area.w - 54.0, y: middle - 22.0, w: 44.0, h: 44.0 }, 22.0, press);
            }
        }
        let at = Rect { x: area.x + 9.0, y: area.y + 9.0, w: 40.0, h: 40.0 };
        self.canvas(area, canvas, false, 0.0, silent());
        if let Some(url) = picture {
            let whole = matches!(about["media_class"].as_str(), Some("app" | "directory"));
            self.image(Some(thumbnail(url, self.dark)), at, if whole { 2 } else { 1 }, false, 8.0, if ready { 1.0 } else { 0.5 }, silent());
        }
    }

    /// What can be typed for a player that shows nothing. Returns where it ends.
    fn media_texts(&mut self, id: &str, index: Option<usize>, value: &Value, enabled: bool, area: Rect) -> f32 {
        let store = self.context.store;
        let lines = hint_lines(store, area.w);
        let mut canvas = Canvas::default();
        for (nth, line) in lines.iter().enumerate() {
            canvas.text(line, 0.0, 6.0 + 16.0 * nth as f32, SMALL, self.palette.secondary, false, Align::Left);
        }
        let h = lines.len() as f32 * 16.0;
        self.canvas(Rect { h, ..area }, canvas, false, 0.0, silent());
        let mut y = area.y + h;
        for (key, name) in PARTS {
            self.push(Kind::Input, Rect { y, h: HIGH, ..area }, |item| {
                item.key = text_id(id, index, key).into();
                item.value = value[key].as_str().unwrap_or("").into();
                item.primary = format::text(store, name).into();
                item.vertical = true;
                item.disabled = !enabled;
            }, silent());
            y += HIGH + BETWEEN;
        }
        y - BETWEEN
    }
}
