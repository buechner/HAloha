//! The field of a script for a target: entities, devices, areas, floors and labels together.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::cards::Builder;
use crate::features::{Press, call};
use crate::format;
use crate::grid::Rect;
use crate::picker::{Act, Picker, What};
use crate::picture_cards::silent;
use crate::script_choices::{self, Source, entries};
use crate::store::{Entity, Feed, Store};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};

/// The kinds of targets. Areas and floors share a group.
const GROUPS: [(&str, &str, &[&str]); 4] = [
    ("entity", "target.type.entity", &["entity"]),
    ("device", "target.type.device", &["device"]),
    ("area", "target.type.area", &["floor", "area"]),
    ("label", "target.type.label", &["label"]),
];

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const HEAD: f32 = 29.0;
const ROW: f32 = 48.0;
const CLOSE: f32 = 32.0;
const ADD: f32 = 32.0;
const GAP: f32 = 12.0;

/// The IDs of one kind in a target, which can also be a single text.
pub(crate) fn chosen<'v>(value: &'v Value, kind: &str) -> Vec<&'v str> {
    match &value[format!("{kind}_id")] {
        Value::String(id) => vec![id],
        Value::Array(ids) => ids.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    }
}

/// The target without one of its parts. Nothing is left of an empty one.
pub(crate) fn without(value: &Value, kind: &str, id: &str) -> Value {
    let mut all = value.as_object().cloned().unwrap_or_default();
    let rest: Vec<&str> = chosen(value, kind).into_iter().filter(|i| *i != id).collect();
    let key = format!("{kind}_id");
    if rest.is_empty() {
        all.remove(&key);
    } else {
        all.insert(key, json!(rest));
    }
    if all.is_empty() { Value::Null } else { all.into() }
}

pub(crate) fn with(value: &Value, kind: &str, id: &str) -> Value {
    let mut ids = chosen(value, kind);
    if ids.contains(&id) {
        return value.clone();
    }
    ids.push(id);
    let mut all: Map<String, Value> = value.as_object().cloned().unwrap_or_default();
    all.insert(format!("{kind}_id"), if ids.len() == 1 { json!(id) } else { json!(ids) });
    all.into()
}

/// What one part of a target looks like.
#[derive(Default)]
pub(crate) struct Look {
    pub icon: String,
    pub name: String,
    /// Where it is.
    pub about: String,
    /// Whether there is no such thing any more.
    pub missing: bool,
}

/// The icon of an entity that can be chosen.
pub(crate) fn entity_icon(store: &Store, id: &str) -> String {
    if let Some(entity) = store.get(id) {
        return format::icon(store, entity, &Value::Null);
    }
    let class = store.candidates.iter().flatten().find(|c| c.id == id).and_then(|c| c.class.clone());
    let attributes = class.map(|c| ("device_class".to_string(), Value::from(c))).into_iter().collect();
    format::icon(store, &Entity { id: id.into(), state: "unknown".into(), attributes, ..Default::default() }, &Value::Null)
}

pub(crate) fn place_icon(entry: &Value, floor: bool) -> String {
    let usual = match entry["level"].as_i64() {
        _ if !floor => "mdi:texture-box",
        Some(0) => "mdi:home-floor-0",
        Some(1) => "mdi:home-floor-1",
        Some(2) => "mdi:home-floor-2",
        Some(3) => "mdi:home-floor-3",
        Some(-1) => "mdi:home-floor-negative-1",
        _ => "mdi:home",
    };
    format::glyph(entry["icon"].as_str().unwrap_or(usual))
}

pub(crate) fn label_icon(entry: &Value) -> String {
    format::glyph(entry["icon"].as_str().unwrap_or("mdi:label"))
}

/// The name of an area.
pub(crate) fn area_name<'s>(store: &'s Store, id: &Value) -> &'s str {
    if id.is_null() {
        return "";
    }
    entries(store, Source::Areas).find(|a| a["area_id"] == *id).and_then(|a| a["name"].as_str()).unwrap_or("")
}

pub(crate) fn floor_name<'s>(store: &'s Store, id: &Value) -> &'s str {
    if id.is_null() {
        return "";
    }
    entries(store, Source::Floors).find(|f| f["floor_id"] == *id).and_then(|f| f["name"].as_str()).unwrap_or("")
}

/// The area of an entity, which can be that of its device.
pub(crate) fn area_of<'s>(store: &'s Store, entity: &str) -> &'s str {
    let Some(entry) = entries(store, Source::Places).find(|e| e["ei"] == entity) else { return "" };
    if !entry["ai"].is_null() {
        return area_name(store, &entry["ai"]);
    }
    if entry["di"].is_null() {
        return "";
    }
    entries(store, Source::Devices).find(|d| d["id"] == entry["di"]).map_or("", |d| area_name(store, &d["area_id"]))
}

pub(crate) fn look(store: &Store, kind: &str, id: &str) -> Look {
    let (source, key) = match kind {
        "entity" => {
            let known = store.candidates.iter().flatten().find(|c| c.id == id);
            let name = known.map(|c| c.name.clone()).or_else(|| store.get(id).map(|e| format::name(e, &Value::Null)));
            let missing = store.candidates.is_some() && name.is_none() && !matches!(id, "all" | "none");
            return Look { icon: entity_icon(store, id), about: area_of(store, id).into(), name: name.unwrap_or_else(|| id.into()), missing };
        }
        "device" => (Source::Devices, "id"),
        "area" => (Source::Areas, "area_id"),
        "floor" => (Source::Floors, "floor_id"),
        _ => (Source::Labels, "label_id"),
    };
    let entry = entries(store, source).find(|e| e[key] == id);
    let known = entry.unwrap_or(&Value::Null);
    let icon = match kind {
        "device" => format::glyph("mdi:devices"),
        "label" => label_icon(known),
        _ => place_icon(known, kind == "floor"),
    };
    let about = match kind {
        "device" => area_name(store, &known["area_id"]),
        "area" => floor_name(store, &known["floor_id"]),
        _ => "",
    };
    let name = if entry.is_some() && kind == "device" { script_choices::device_name(store, known) } else { known["name"].as_str().unwrap_or(id) };
    Look { icon, name: name.into(), about: about.into(), missing: entry.is_none() && store.registries.contains_key(&source) }
}

/// The question for what a part of the target contains.
pub(crate) fn reach(more: &Value, kind: &str, id: &str) -> Feed {
    Feed::Reach { kind: kind.into(), id: id.into(), main: more["primary_entities_only"] != false }
}

/// What has to be asked for a target.
pub(crate) fn feeds(more: &Value, value: &Value) -> Vec<Feed> {
    ["device", "area", "floor", "label"].iter().flat_map(|kind| chosen(value, kind).into_iter().map(|id| reach(more, kind, id))).collect()
}

/// A name, the key of its title, and its parts with their kinds.
type Group<'v> = (&'static str, &'static str, Vec<(&'v str, &'v str)>);

/// The groups that have something, each with its parts.
fn groups(value: &Value) -> Vec<Group<'_>> {
    let all = GROUPS.iter().map(|(group, title, kinds)| (*group, *title, kinds.iter().flat_map(|kind| chosen(value, kind).into_iter().map(|id| (*kind, id))).collect::<Vec<_>>()));
    all.filter(|(.., parts)| !parts.is_empty()).collect()
}

pub(crate) fn height(value: &Value, folded: &BTreeSet<String>, field: &str) -> f32 {
    let groups = groups(value);
    let rows: usize = groups.iter().filter(|(group, ..)| !folded.contains(&format!("{field}/{group}"))).map(|(.., parts)| parts.len()).sum();
    let list = groups.len() as f32 * HEAD + rows as f32 * ROW;
    list + if groups.is_empty() { 0.0 } else { 2.0 + GAP } + ADD + 8.0
}

pub(crate) fn list_height(rows: usize) -> f32 {
    ADD + 8.0 + if rows > 0 { rows as f32 * ROW + 2.0 + GAP } else { 0.0 }
}

/// The entities that count in a target, or nothing if all of them do.
pub(crate) fn usable<'s>(store: &'s Store, more: &Value) -> Option<BTreeSet<&'s str>> {
    let filters = script_choices::list(&more["entity"]);
    (!filters.is_empty()).then(|| script_choices::reachable(store, &filters).into_iter().flatten().map(|c| c.id.as_str()).collect())
}

/// The areas of all entities.
pub(crate) fn areas_of(store: &Store) -> HashMap<&str, &str> {
    let areas: HashMap<&str, &str> = entries(store, Source::Areas).filter_map(|a| Some((a["area_id"].as_str()?, a["name"].as_str()?))).collect();
    let devices: HashMap<&str, &str> = entries(store, Source::Devices).filter_map(|d| Some((d["id"].as_str()?, *areas.get(d["area_id"].as_str()?)?))).collect();
    let place = |e: &Value| match e["ai"].as_str() {
        Some(area) => areas.get(area).copied(),
        None => devices.get(e["di"].as_str()?).copied(),
    };
    entries(store, Source::Places).filter_map(|e| Some((e["ei"].as_str()?, place(e)?))).collect()
}

impl Builder<'_> {
    pub(crate) fn target_field(&mut self, field: &str, id: &str, more: &Value, value: &Value, enabled: bool, area: Rect) {
        let y = self.parts(field, id, groups(value), Some(more), enabled, &area);
        let open = Press::Choose(Act::Open(Picker::new(field, What::Target(None))));
        self.plus_button(format::text(self.context.store, "target.add"), area.x, y, area.w, enabled.then_some(open));
    }

    /// Several of one kind.
    pub(crate) fn parts_field(&mut self, field: &str, id: &str, kind: &str, value: &Value, enabled: bool, area: Rect) {
        let parts: Vec<(&str, &str)> = script_choices::list(value).into_iter().filter_map(|v| Some((kind, v.as_str()?))).collect();
        let groups = if parts.is_empty() { vec![] } else { vec![("", "", parts)] };
        let y = self.parts(field, id, groups, None, enabled, &area);
        let open = Press::Choose(Act::Open(Picker::new(field, What::Several(None))));
        self.plus_button(format::text(self.context.store, "field.add"), area.x, y, area.w, enabled.then_some(open));
    }

    /// What has been chosen. Returns where it ends. Without `target`, it is a list without titles.
    fn parts(&mut self, field: &str, id: &str, groups: Vec<Group>, target: Option<&Value>, enabled: bool, area: &Rect) -> f32 {
        let store = self.context.store;
        let palette = self.palette;
        let mut y = area.y;
        if !groups.is_empty() {
            let mut canvas = Canvas::default();
            // Only what the target may have counts.
            let usable = target.and_then(|more| usable(store, more));
            let ink = if enabled { palette.text } else { palette.disabled };
            let faint = if enabled { palette.secondary } else { palette.disabled };
            let mut top = 1.0;
            for (group, title, parts) in groups {
                let folded = store.typed.fields.folded.contains(&format!("{field}/{group}"));
                if target.is_some() {
                    canvas.fill(block(1.0, top, area.w - 2.0, HEAD, if top == 1.0 { 11.0 } else { 0.0 }, 0.0), rgb(if self.dark { 0x202020 } else { 0xf3f3f3 }));
                    let icon = if folded { "mdi:chevron-right" } else { "mdi:chevron-down" };
                    canvas.icon(&format::glyph(icon), 20.0, top + HEAD / 2.0, 20.0, faint);
                    let mut title = format::text(store, title).to_string();
                    if folded {
                        title = format!("{title} ({})", parts.len());
                    }
                    canvas.text(&title, 38.0, top + HEAD / 2.0, FONT, faint, true, Align::Left);
                    canvas.hit(Rect { x: 1.0, y: top, w: area.w - 2.0, h: HEAD }, 0.0, Press::Call(call(id, "fold", json!({"group": group}))));
                    top += HEAD;
                }
                for (kind, part) in if folded { vec![] } else { parts } {
                    let look = look(store, kind, part);
                    let middle = top + ROW / 2.0;
                    let (what, remove) = match target {
                        Some(_) => (What::Target(Some((kind.into(), part.into()))), call(id, "remove_target", json!({"kind": kind, "id": part}))),
                        None => (What::Several(Some(part.into())), call(id, "toggle_option", json!({"option": part}))),
                    };
                    if enabled {
                        canvas.hit(Rect { x: 1.0, y: top, w: area.w - 2.0, h: ROW }, 0.0, Press::Choose(Act::Open(Picker::new(field, what))));
                        let close = Rect { x: area.w - 8.0 - CLOSE, y: middle - CLOSE / 2.0, w: CLOSE, h: CLOSE };
                        canvas.hit(close, CLOSE / 2.0, Press::Call(remove));
                    }
                    canvas.icon(&format::glyph("mdi:close"), area.w - 8.0 - CLOSE / 2.0, middle, 20.0, faint);
                    canvas.icon(&look.icon, 28.0, middle, 24.0, faint);
                    let mut end = area.w - 8.0 - CLOSE - 8.0;
                    let inside = target.filter(|_| !look.missing).and_then(|more| store.reach.get(&reach(more, kind, part))?.as_ref());
                    if let Some(inside) = inside {
                        let count = inside.iter().filter(|e| usable.as_ref().is_none_or(|u| u.contains(e.as_str()))).count();
                        let text = format::counted(store, "target.entities", count);
                        if count == 0 {
                            canvas.text(&text, end, middle, SMALL, faint, true, Align::Right);
                            end -= text_width(&text, SMALL, true) + 8.0;
                        } else {
                            // The button shows them.
                            let w = text_width(&text, SMALL, true) + 20.0;
                            let place = Rect { x: end - w, y: middle - 13.0, w, h: 26.0 };
                            canvas.fill(block(place.x, place.y, w, 26.0, 13.0, 13.0), palette.accent.with_alpha(0.2));
                            canvas.text(&text, end - w / 2.0, middle, SMALL, palette.accent, true, Align::Center);
                            canvas.hit(place, 13.0, Press::Choose(Act::Open(Picker::new(field, What::Inside(kind.into(), part.into())))));
                            end -= w + 8.0;
                        }
                    }
                    let room = end - 56.0;
                    let missing = match kind {
                        "entity" => "target.missing.entity",
                        "device" => "target.missing.device",
                        "area" => "target.missing.area",
                        "floor" => "target.missing.floor",
                        _ => "target.missing.label",
                    };
                    let (about, tint) = if look.missing { (format::text(store, missing), rgb(if self.dark { 0xffb74d } else { 0xb45f00 })) } else { (look.about.as_str(), faint) };
                    let line = if about.is_empty() { middle } else { middle - 9.0 };
                    canvas.text(&fit(&look.name, FONT, false, room), 56.0, line, FONT, ink, false, Align::Left);
                    canvas.text(&fit(about, SMALL, false, room), 56.0, middle + 10.0, SMALL, tint, false, Align::Left);
                    top += ROW;
                }
            }
            canvas.stroke(block(0.5, 0.5, area.w - 1.0, top, 12.0, 12.0), palette.divider, 1.0);
            self.canvas(Rect { y, h: top + 1.0, ..area.clone() }, canvas, false, 0.0, silent());
            y += top + 1.0 + GAP;
        }
        y
    }
}
