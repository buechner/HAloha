//! What a part of a target contains: the areas of a floor, their devices, and the entities of these.
//!
//! Rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, fit, text_width};
use crate::cards::{Builder, View};
use crate::format;
use crate::grid::Rect;
use crate::media_browser::Page;
use crate::picture_cards::silent;
use crate::script_choices::{Source, entries, list};
use crate::store::{Feed, Store};
use crate::target_field::{look, reach, usable};
use serde_json::Value;
use std::collections::HashMap;

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const EDGE: f32 = 16.0;
const ROW: f32 = 48.0;
/// How far each level is moved.
const LEVEL: f32 = 32.0;

#[derive(Debug, PartialEq)]
struct Row {
    depth: usize,
    kind: &'static str,
    id: String,
    /// The number of entities in it.
    count: usize,
}

/// Where entities belong.
struct Known<'s> {
    store: &'s Store,
    devices: HashMap<&'s str, &'s Value>,
    entities: HashMap<&'s str, &'s Value>,
}

impl<'s> Known<'s> {
    fn new(store: &'s Store) -> Self {
        let by = |source: Source, key: &str| entries(store, source).filter_map(|e| Some((e[key].as_str()?, e))).collect();
        Self { store, devices: by(Source::Devices, "id"), entities: by(Source::Places, "ei") }
    }

    fn device(&self, entity: &str) -> Option<&'s Value> {
        self.devices.get(self.entities.get(entity)?["di"].as_str()?).copied()
    }

    /// Its own area comes before that of its device.
    fn area(&self, entity: &str) -> Option<&'s str> {
        self.entities.get(entity)?["ai"].as_str().or_else(|| self.device(entity)?["area_id"].as_str())
    }

    fn add(&self, out: &mut Vec<Row>, kind: &'static str, id: &str, depth: usize, mut inside: Vec<&str>) {
        out.push(Row { depth, kind, id: id.into(), count: inside.len() });
        let labelled = |entry: &Value| list(&entry["labels"]).iter().any(|l| **l == id);
        if matches!(kind, "floor" | "label") {
            for area in entries(self.store, Source::Areas).filter(|a| if kind == "floor" { a["floor_id"] == id } else { labelled(a) }) {
                let area = area["area_id"].as_str().unwrap_or("");
                self.split(out, "area", area, depth, &mut inside, |entity| self.area(entity) == Some(area));
            }
        }
        if matches!(kind, "area" | "label") {
            let mut devices: Vec<&Value> = self.devices.values().copied().filter(|d| if kind == "area" { d["area_id"] == id } else { labelled(d) }).collect();
            devices.sort_by_cached_key(|d| d["name_by_user"].as_str().or(d["name"].as_str()).unwrap_or("").to_lowercase());
            for device in devices {
                let device = device["id"].as_str().unwrap_or("");
                self.split(out, "device", device, depth, &mut inside, |entity| self.entities.get(entity).is_some_and(|e| e["di"] == device));
            }
        }
        out.extend(inside.into_iter().map(|entity| Row { depth: depth + 1, kind: "entity", id: entity.into(), count: 1 }));
    }

    /// Moves the entities that belong to something below it.
    fn split(&self, out: &mut Vec<Row>, kind: &'static str, id: &str, depth: usize, inside: &mut Vec<&str>, belongs: impl Fn(&str) -> bool) {
        let (own, rest): (Vec<&str>, Vec<&str>) = inside.iter().partition(|e| belongs(e));
        *inside = rest;
        if !own.is_empty() {
            self.add(out, kind, id, depth + 1, own);
        }
    }
}

/// `None` until everything is loaded.
fn rows(store: &Store, more: &Value, kind: &str, id: &str) -> Option<Vec<Row>> {
    let all = store.reach.get(&reach(more, kind, id))?.as_ref()?;
    let usable = usable(store, more);
    // They are sorted by name, and without those that are switched off.
    let known: std::collections::HashSet<&str> = all.iter().map(String::as_str).filter(|e| usable.as_ref().is_none_or(|u| u.contains(e))).collect();
    let inside = store.candidates.as_ref()?.iter().map(|c| c.id.as_str()).filter(|e| known.contains(e)).collect();
    let kind = ["floor", "area", "device", "label"].into_iter().find(|k| *k == kind)?;
    let mut out = vec![];
    Known::new(store).add(&mut out, kind, id, 0, inside);
    Some(out)
}

impl Builder<'_> {
    pub(crate) fn contents_page(mut self, page: &Page, more: &Value, kind: &str, id: &str) -> View {
        let store = self.context.store;
        let Some(rows) = rows(store, more, kind, id) else {
            let end = self.media_wait(0.0);
            return self.finish(end);
        };
        let entities: Vec<String> = rows.iter().filter(|r| r.kind == "entity").map(|r| r.id.clone()).collect();
        if !entities.is_empty() {
            self.need(Feed::Members { entities });
        }
        let palette = self.palette;
        for (index, row) in rows.iter().enumerate() {
            let y = index as f32 * ROW;
            if !page.shows(y, ROW) {
                continue;
            }
            let look = look(store, row.kind, &row.id);
            let left = EDGE + row.depth as f32 * LEVEL;
            let middle = ROW / 2.0;
            let mut canvas = Canvas::default();
            let mut end = page.w - EDGE;
            // An entity has its state below its name, and the others tell how many there are.
            let about = if row.kind == "entity" {
                store.get(&row.id).map(|e| format::state_content(store, e, &Value::Null, self.context.now)).unwrap_or_default()
            } else {
                let count = format::counted(store, "target.entities", row.count);
                canvas.text(&count, end, middle, SMALL, palette.secondary, false, Align::Right);
                end -= text_width(&count, SMALL, false) + 8.0;
                if row.depth == 0 { look.about } else { String::new() }
            };
            canvas.icon(&look.icon, left + 12.0, middle, 24.0, palette.secondary);
            let x = left + 40.0;
            let line = if about.is_empty() { middle } else { middle - 9.0 };
            canvas.text(&fit(&look.name, FONT, false, end - x), x, line, FONT, palette.text, row.kind != "entity", Align::Left);
            canvas.text(&fit(&about, SMALL, false, end - x), x, middle + 10.0, SMALL, palette.secondary, false, Align::Left);
            self.canvas(Rect { x: page.x, y, w: page.w, h: ROW }, canvas, false, 0.0, silent());
        }
        self.finish(rows.len() as f32 * ROW + EDGE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn entities_are_below_what_contains_them() {
        let mut store = Store::new("en");
        for (source, answer) in [
            (Source::Places, json!({"entities": [{"ei": "light.a", "di": "d"}, {"ei": "light.b", "ai": "bath"}, {"ei": "light.c", "di": "d", "ai": "hall"}, {"ei": "switch.d", "di": "e"}, {"ei": "light.e", "di": "f", "lb": ["x"]}]})),
            (Source::Devices, json!([{"id": "d", "name": "Lamp", "area_id": "bath"}, {"id": "e", "name": "Plug", "area_id": "hall", "labels": ["x"]}, {"id": "f", "name": "Free"}])),
            (Source::Areas, json!([{"area_id": "bath", "name": "Bath", "floor_id": "up", "labels": ["x"]}, {"area_id": "hall", "name": "Hall", "floor_id": "up"}])),
        ] {
            store.apply_feed(Feed::Source(source), &source.needed(answer), 0.0);
        }
        let ids = ["light.a", "light.b", "light.c", "switch.d", "light.e"];
        store.apply_feed(Feed::Candidates { domains: vec![] }, &ids.iter().map(|id| json!({"entity_id": id, "attributes": {}})).collect(), 0.0);
        let mut tree = |more: Value, kind: &str, id: &str, inside: &[&str]| {
            assert!(rows(&store, &more, kind, id).is_none());
            store.apply_feed(reach(&more, kind, id), &json!(inside), 0.0);
            let rows = rows(&store, &more, kind, id).unwrap();
            store.reach.clear();
            rows.iter().map(|r| format!("{}{} {}", "-".repeat(r.depth), r.id, r.count)).collect::<Vec<_>>()
        };
        let up = tree(Value::Null, "floor", "up", &["light.c", "light.a", "light.b", "switch.d", "light.off"]);
        // An entity with an area of its own is there, wherever its device is.
        assert_eq!(up, ["up 4", "-bath 2", "--d 1", "---light.a 1", "--light.b 1", "-hall 2", "--e 1", "---switch.d 1", "--light.c 1"]);
        assert_eq!(tree(json!({"entity": {"domain": "switch"}}), "floor", "up", &["light.a", "switch.d"]), ["up 1", "-hall 1", "--e 1", "---switch.d 1"]);
        assert_eq!(tree(Value::Null, "label", "x", &["light.b", "switch.d", "light.e"]), ["x 3", "-bath 1", "--light.b 1", "-e 1", "--switch.d 1", "-light.e 1"]);
        assert_eq!(tree(Value::Null, "device", "d", &["light.a", "light.c"]), ["d 2", "-light.a 1", "-light.c 1"]);
    }
}
