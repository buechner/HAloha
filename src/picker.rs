//! The window to choose a part of a target or an icon for a field of a script.
//!
//! There can be thousands of entries, so only those near the visible part exist, as in the window for media.
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::cards::{Builder, View};
use crate::client::Command;
use crate::features::{Press, call};
use crate::format;
use crate::grid::Rect;
use crate::media_browser::{Page, TEXT, folded};
use crate::picture_cards::silent;
use crate::script_choices::{self, Place, Source, entries};
use crate::script_fields::{self, Candidate};
use crate::store::Store;
use crate::target_field::{area_name, area_of, areas_of, entity_icon, floor_name, label_icon, place_icon, without};
use serde_json::{Value, json};
use std::collections::HashMap;

const FONT: f32 = 14.0;
const SMALL: f32 = 12.0;
const EDGE: f32 = 16.0;
const FIELD: f32 = 40.0;
const TITLE: f32 = 32.0;
const ROW: f32 = 48.0;
const CHIP: f32 = 32.0;
/// How far areas are moved below their floor.
const NESTED: f32 = 32.0;

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// With the part that the new one replaces.
    Target(Option<(String, String)>),
    Icon,
    /// An entity, a device, an area, a floor or a label.
    One,
    /// One more of them, or another one instead of this one.
    Several(Option<String>),
    /// Only shows what a part of a target contains, by its kind and ID.
    Inside(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
    field: String,
    what: What,
    section: Option<&'static str>,
    /// How far the window is scrolled.
    pub step: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Open(Picker),
    /// Shows only one kind, or everything again.
    Section(&'static str),
    /// Takes an entry, which closes the window.
    Take(Command),
}

impl Picker {
    pub fn new(field: &str, what: What) -> Self {
        // What is replaced most likely gets something of its kind.
        let section = match &what {
            What::Target(Some((kind, _))) => SECTIONS.iter().map(|s| s.0).find(|s| s == kind || kind == "floor" && *s == "area"),
            _ => None,
        };
        Self { field: field.into(), what, section, step: 0 }
    }

    pub fn turn(&mut self, section: &'static str) {
        self.section = if self.section == Some(section) { None } else { Some(section) };
        self.step = 0;
    }

    pub fn title(&self, store: &Store) -> String {
        match self.what {
            What::Target(_) => format::text(store, "target.add").into(),
            What::Inside(..) => format::text(store, "target.details").into(),
            _ => script_fields::named_field(store, &self.field).map_or_else(String::new, |f| f.0.to_string()),
        }
    }
}

const SECTIONS: [(&str, &str); 4] =
    [("entity", "target.type.entity"), ("device", "target.type.device"), ("area", "target.type.area"), ("label", "target.type.label")];

enum Entry<'s> {
    Title(&'static str),
    Entity(&'s Candidate),
    Device(String, String),
    Place(Place<'s>),
    Label(&'s Value),
    Icon(&'static str),
    /// An icon that is not in the list, as typed.
    Own(&'s str),
}

impl Entry<'_> {
    fn height(&self) -> f32 {
        if matches!(self, Self::Title(_)) { TITLE } else { ROW }
    }
}

/// Whether all words of a search are somewhere in the texts.
fn finds(words: &[String], texts: &[&str]) -> bool {
    words.is_empty() || {
        let texts: Vec<String> = texts.iter().map(|t| folded(t)).collect();
        words.iter().all(|word| texts.iter().any(|t| t.contains(word.as_str())))
    }
}

/// Icons with the text as one of their words come before the others.
fn icons(typed: &str) -> Vec<Entry<'_>> {
    let typed = typed.trim();
    let wanted = typed.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    let wanted = wanted.strip_prefix("mdi:").unwrap_or(&wanted);
    let (mut first, mut rest) = (vec![], vec![]);
    for name in format::icons().filter(|name| name.contains(wanted)) {
        if name == wanted || name.split('-').any(|part| part == wanted) { first.push(Entry::Icon(name)) } else { rest.push(Entry::Icon(name)) }
    }
    first.append(&mut rest);
    // Other collections of icons can only be known by those who use them.
    if first.is_empty() && typed.split_once(':').is_some_and(|(set, name)| !set.is_empty() && !name.is_empty()) {
        first.push(Entry::Own(typed));
    }
    first
}

/// `None` until everything is loaded.
fn targets<'s>(store: &'s Store, picker: &Picker, typed: &str, more: &Value, value: &Value) -> Option<Vec<Entry<'s>>> {
    let all = script_choices::targets(store, more, value)?;
    let words: Vec<String> = folded(typed).split_whitespace().map(str::to_string).collect();
    let areas = if words.is_empty() { HashMap::new() } else { areas_of(store) };
    let text = |entry: &'s Value, key: &str| entry[key].as_str().unwrap_or("");
    let mut out = vec![];
    let mut add = |section: &'static str, title: &'static str, entries: Vec<Entry<'s>>| {
        if picker.section.is_none_or(|s| s == section) && !entries.is_empty() {
            if picker.section.is_none() {
                out.push(Entry::Title(title));
            }
            out.extend(entries);
        }
    };
    let [entity, device, area, label] = SECTIONS;
    add(entity.0, entity.1, all.entities.into_iter().filter(|c| finds(&words, &[&c.name, &c.id, areas.get(c.id.as_str()).unwrap_or(&"")])).map(Entry::Entity).collect());
    add(device.0, device.1, all.devices.into_iter().filter(|d| finds(&words, &[&d.1])).map(|d| Entry::Device(d.0, d.1)).collect());
    let mut places: Vec<Place> = all.places.into_iter().filter(|p| finds(&words, &[text(p.entry, "name")])).collect();
    // A search can leave areas without their floor.
    let mut below = false;
    for place in &mut places {
        below = place.floor || below && place.nested;
        place.nested = place.nested && below;
    }
    for index in 0..places.len() {
        places[index].last = places[index].nested && places.get(index + 1).is_none_or(|next| !next.nested);
    }
    add(area.0, area.1, places.into_iter().map(Entry::Place).collect());
    add(label.0, label.1, all.labels.into_iter().filter(|l| finds(&words, &[text(l, "name")])).map(Entry::Label).collect());
    Some(out)
}

/// Everything of one kind but what is in `chosen`. `None` until it is loaded.
fn single<'s>(store: &'s Store, kind: &str, typed: &str, more: &Value, chosen: &[&str]) -> Option<Vec<Entry<'s>>> {
    if script_choices::registries(kind, more).iter().any(|r| !store.registries.contains_key(r)) {
        return None;
    }
    let words: Vec<String> = folded(typed).split_whitespace().map(str::to_string).collect();
    if kind == "entity" {
        store.candidates.as_ref()?;
        let areas = if words.is_empty() { HashMap::new() } else { areas_of(store) };
        let fits = |c: &&Candidate| !chosen.contains(&c.id.as_str()) && finds(&words, &[&c.name, &c.id, areas.get(c.id.as_str()).unwrap_or(&"")]);
        return Some(script_choices::entities(store, more).into_iter().filter(fits).map(Entry::Entity).collect());
    }
    let options = script_choices::options(store, kind, more).into_iter().filter(|(id, name)| !chosen.contains(&id.as_str()) && finds(&words, &[name]));
    let (source, key) = match kind {
        "device" => return Some(options.map(|(id, name)| Entry::Device(id, name)).collect()),
        "label" => (Source::Labels, "label_id"),
        "floor" => (Source::Floors, "floor_id"),
        _ => (Source::Areas, "area_id"),
    };
    let find = |id: String| entries(store, source).find(|e| e[key] == id.as_str());
    let entry = |entry| if kind == "label" { Entry::Label(entry) } else { Entry::Place(Place { entry, floor: kind == "floor", nested: false, last: false }) };
    Some(options.filter_map(|(id, _)| find(id)).map(entry).collect())
}

impl Builder<'_> {
    pub(crate) fn picker_page(mut self, picker: &Picker) -> View {
        let store = self.context.store;
        let page = Page::new(self.context.width, self.height, picker.step);
        let typed = store.codes.get(TEXT).map_or("", String::as_str);
        let Some((_, id, (kind, more))) = script_fields::named_field(store, &picker.field) else { return self.finish(0.0) };
        let value = script_fields::value(store, &picker.field);
        let (entries, replace) = match &picker.what {
            What::Inside(kind, part) => return self.contents_page(&page, more, kind, part),
            What::Icon => (Some(icons(typed)), None),
            What::One => (single(store, kind, typed, more, &[]), None),
            What::Several(replace) => {
                let chosen = script_choices::list(value).into_iter().filter_map(Value::as_str).filter(|v| replace.as_deref() != Some(v));
                (single(store, kind, typed, more, &chosen.collect::<Vec<_>>()), None)
            }
            What::Target(replace) => {
                // What is replaced can be chosen again.
                let rest = replace.as_ref().map_or_else(|| value.clone(), |(kind, id)| without(value, kind, id));
                (targets(store, picker, typed, more, &rest), replace.as_ref())
            }
        };
        let top = 8.0 + FIELD + 12.0 + if matches!(picker.what, What::Target(_)) { CHIP + 12.0 } else { 0.0 };
        self.picker_head(picker, &page, top, typed);
        let Some(found) = entries else {
            let end = self.media_wait(top);
            return self.finish(end);
        };
        let mut y = top;
        if found.is_empty() {
            let mut canvas = Canvas::default();
            let text = format::text(store, if typed.is_empty() && matches!(picker.what, What::Target(_)) { "target.none" } else { "pick.none" });
            canvas.text(&fit(text, FONT, false, page.w - 2.0 * EDGE), page.w / 2.0, ROW / 2.0, FONT, self.palette.text, false, Align::Center);
            self.canvas(Rect { x: page.x, y, w: page.w, h: ROW }, canvas, false, 0.0, silent());
            y += ROW;
        }
        for entry in &found {
            let h = entry.height();
            if page.shows(y, h) {
                self.picker_row(entry, &id, value, (&picker.what, replace), Rect { x: page.x, y, w: page.w, h });
            }
            y += h;
        }
        self.finish(y + EDGE)
    }

    /// The field for searching and the buttons for the kinds, which stay while the rest scrolls.
    fn picker_head(&mut self, picker: &Picker, page: &Page, h: f32, typed: &str) {
        let store = self.context.store;
        let palette = self.palette;
        let area = Rect { x: page.x, y: 0.0, w: page.w, h };
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, page.w, h, 0.0, 0.0), palette.card);
        canvas.fill(block(0.0, h - 1.0, page.w, 1.0, 0.0, 0.0), palette.divider);
        canvas.hit(Rect { x: 0.0, y: 0.0, w: page.w, h }, 0.0, Press::Nothing);
        if matches!(picker.what, What::Target(_)) {
            let y = 8.0 + FIELD + 12.0;
            // In a narrow window, they share the room.
            let texts = SECTIONS.map(|(_, title)| format::text(store, title));
            let gaps = 4.0 * 8.0 + 2.0;
            let wanted = texts.map(|t| text_width(t, FONT, true) + 24.0);
            let shrink = ((page.w - 2.0 * EDGE - gaps) / wanted.iter().sum::<f32>()).min(1.0);
            let mut x = EDGE;
            for (index, ((section, _), text)) in SECTIONS.into_iter().zip(texts).enumerate() {
                if index == 3 {
                    canvas.fill(block(x, y, 2.0, CHIP, 1.0, 1.0), palette.divider);
                    x += 10.0;
                }
                let w = wanted[index] * shrink;
                let on = picker.section == Some(section);
                if on {
                    canvas.fill(block(x, y, w, CHIP, 8.0, 8.0), rgb(if self.dark { 0x002e3e } else { 0xdff3fc }));
                } else {
                    canvas.stroke(block(x + 0.5, y + 0.5, w - 1.0, CHIP - 1.0, 7.5, 7.5), palette.divider, 1.0);
                }
                canvas.text(&fit(text, FONT, true, w - 12.0), x + w / 2.0, y + CHIP / 2.0, FONT, if on { palette.accent } else { palette.text }, true, Align::Center);
                canvas.hit(Rect { x, y, w, h: CHIP }, 8.0, Press::Choose(Act::Section(section)));
                x += w + 8.0;
            }
        }
        self.canvas(area, canvas, false, 0.0, silent());
        self.fix();
        self.media_field(Rect { x: page.x + EDGE, y: 8.0, w: page.w - 2.0 * EDGE, h: FIELD }, format::text(store, "media.search"), typed, "mdi:magnify", Press::Nothing);
        self.fix();
    }

    fn picker_row(&mut self, entry: &Entry, id: &str, value: &Value, (what, replace): (&What, Option<&(String, String)>), area: Rect) {
        let store = self.context.store;
        let palette = self.palette;
        let mut canvas = Canvas::default();
        let middle = area.h / 2.0;
        let add = |kind: &str, part: &str| {
            let replace = match what {
                What::One => return call(id, "select_option", json!({"option": part})),
                What::Several(replace) => return call(id, "add_option", json!({"option": part, "replace": replace})),
                _ => replace.map(|(kind, id)| json!([kind, id])),
            };
            call(id, "add_target", json!({"kind": kind, "id": part, "replace": replace}))
        };
        let of = |entry: &Value, key: &str| entry[key].as_str().unwrap_or("").to_string();
        let pick = |icon: String| call(id, "select_option", json!({"option": icon}));
        let (icon, name, about, command, left) = match entry {
            Entry::Title(title) => {
                canvas.fill(block(0.0, 0.0, area.w, area.h, 0.0, 0.0), rgb(if self.dark { 0x202020 } else { 0xf3f3f3 }));
                canvas.text(format::text(store, title), EDGE, middle, FONT, palette.secondary, true, Align::Left);
                return self.canvas(area, canvas, false, 0.0, silent());
            }
            Entry::Entity(c) => (entity_icon(store, &c.id), c.name.clone(), area_of(store, &c.id).to_string(), add("entity", &c.id), 0.0),
            Entry::Device(device, name) => {
                let about = entries(store, Source::Devices).find(|d| d["id"] == device.as_str()).map_or("", |d| area_name(store, &d["area_id"]));
                (format::glyph("mdi:devices"), name.clone(), about.to_string(), add("device", device), 0.0)
            }
            Entry::Place(place) => {
                let (kind, key) = if place.floor { ("floor", "floor_id") } else { ("area", "area_id") };
                // Below its floor, an area need not name it.
                let about = if place.floor || place.nested { "" } else { floor_name(store, &place.entry["floor_id"]) };
                if place.nested {
                    let line = palette.divider;
                    canvas.fill(block(EDGE + 11.0, 0.0, 2.0, if place.last { middle + 1.0 } else { area.h }, 0.0, 0.0), line);
                    canvas.fill(block(EDGE + 11.0, middle - 1.0, 16.0, 2.0, 0.0, 0.0), line);
                }
                (place_icon(place.entry, place.floor), of(place.entry, "name"), about.to_string(), add(kind, &of(place.entry, key)), if place.nested { NESTED } else { 0.0 })
            }
            Entry::Label(label) => (label_icon(label), of(label, "name"), String::new(), add("label", &of(label, "label_id")), 0.0),
            Entry::Icon(name) => (format::glyph(&format!("mdi:{name}")), format!("mdi:{name}"), String::new(), pick(format!("mdi:{name}")), 0.0),
            Entry::Own(typed) => (format::glyph("mdi:plus"), typed.to_string(), String::new(), pick(typed.to_string()), 0.0),
        };
        let current = match (value.as_str(), entry) {
            (Some(value), Entry::Icon(name)) => value.strip_prefix("mdi:") == Some(name),
            (Some(value), Entry::Entity(c)) => value == c.id,
            (Some(value), Entry::Device(device, _)) => value == device,
            (Some(value), Entry::Place(place)) => place.entry[if place.floor { "floor_id" } else { "area_id" }] == value,
            (Some(value), Entry::Label(label)) => label["label_id"] == value,
            _ => false,
        };
        if current {
            canvas.fill(block(0.0, 0.0, area.w, area.h, 0.0, 0.0), rgb(if self.dark { 0x001721 } else { 0xeff9fe }));
        }
        canvas.icon(&icon, EDGE + left + 12.0, middle, 24.0, palette.secondary);
        let x = EDGE + left + 40.0;
        let line = if about.is_empty() { middle } else { middle - 9.0 };
        canvas.text(&fit(&name, FONT, false, area.w - x - EDGE), x, line, FONT, if current { palette.accent } else { palette.text }, false, Align::Left);
        canvas.text(&fit(&about, SMALL, false, area.w - x - EDGE), x, middle + 10.0, SMALL, palette.secondary, false, Align::Left);
        canvas.hit(Rect { x: 0.0, y: 0.0, w: area.w, h: area.h }, 0.0, Press::Choose(Act::Take(command)));
        self.canvas(area, canvas, false, 0.0, silent());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Feed;

    fn names(entries: &[Entry]) -> Vec<String> {
        let text = |v: &Value| v["name"].as_str().unwrap().to_string();
        entries.iter().map(|entry| match entry {
            Entry::Title(title) => format!("# {title}"),
            Entry::Entity(c) => c.name.clone(),
            Entry::Device(_, name) => name.clone(),
            Entry::Place(p) => format!("{}{}{}", if p.nested { "- " } else { "" }, text(p.entry), if p.last { "." } else { "" }),
            Entry::Label(l) => text(l),
            Entry::Icon(name) => name.to_string(),
            Entry::Own(typed) => format!("+{typed}"),
        }).collect()
    }

    #[test]
    fn icons_are_found_by_their_words() {
        assert_eq!(icons("").len(), format::icons().count());
        let sofa = names(&icons("Sofa"));
        assert_eq!(sofa[..2], ["sofa", "sofa-outline"]);
        assert_eq!(names(&icons("mdi:sofa outline")), ["sofa-outline"]);
        // Words count more than parts of them.
        let cat = names(&icons("cat"));
        assert!(cat[0] == "cat" && cat.iter().position(|n| n == "certificate").unwrap() > 0);
        assert_eq!(names(&icons("hue:bulb")), ["+hue:bulb"]);
        assert!(icons("nothing like this").is_empty() && icons("hue:").is_empty());
    }

    #[test]
    fn only_what_has_fitting_entities_is_offered() {
        let mut store = Store::new("en");
        let picker = |section| Picker { field: "x".into(), what: What::Target(None), section, step: 0 };
        let more = json!({"entity": {"domain": "light"}});
        assert!(targets(&store, &picker(None), "", &more, &Value::Null).is_none());
        for (source, answer) in [
            (Source::Entities, json!({"entities": []})),
            (Source::Places, json!({"entities": [{"ei": "light.a", "di": "d", "pl": "hue"}, {"ei": "light.b", "ai": "attic", "lb": ["x"], "pl": "zha"}, {"ei": "switch.c", "di": "e", "ai": "cellar", "lb": []}]})),
            (Source::Devices, json!([{"id": "d", "name": "Lamp", "area_id": "bath", "labels": ["y"]}, {"id": "e", "name": "Plug", "area_id": "cellar"}, {"id": "f", "name": "Empty"}])),
            (Source::Areas, json!([{"area_id": "attic", "name": "Attic"}, {"area_id": "bath", "name": "Bath", "floor_id": "up", "labels": ["z"]}, {"area_id": "cellar", "name": "Cellar", "floor_id": "down"}])),
            (Source::Floors, json!([{"floor_id": "down", "name": "Down"}, {"floor_id": "up", "name": "Up", "level": 1}])),
            (Source::Labels, json!([{"label_id": "z", "name": "Zed"}, {"label_id": "x", "name": "Ex"}, {"label_id": "y", "name": "Why"}, {"label_id": "n", "name": "None"}])),
        ] {
            store.apply_feed(Feed::Source(source), &source.needed(answer), 0.0);
        }
        store.apply_feed(Feed::Candidates { domains: vec![] }, &json!([
            {"entity_id": "light.a", "attributes": {"friendly_name": "Ceiling"}}, {"entity_id": "light.b", "attributes": {"friendly_name": "Áttic lamp"}}, {"entity_id": "switch.c", "attributes": {}},
        ]), 0.0);
        let shown = |section, typed: &str, more: &Value, chosen: Value| names(&targets(&store, &picker(section), typed, more, &chosen).unwrap());
        let all = shown(None, "", &more, Value::Null);
        assert_eq!(all, ["# target.type.entity", "Ceiling", "Áttic lamp", "# target.type.device", "Lamp", "# target.type.area", "Up", "- Bath.", "Attic", "# target.type.label", "Ex", "Why", "Zed"]);
        assert_eq!(shown(Some("area"), "", &Value::Null, Value::Null), ["Down", "- Cellar.", "Up", "- Bath.", "Attic"]);
        // The same lists are for fields that take only one thing.
        let one = |kind: &str, typed: &str, more: Value, chosen: &[&str]| names(&single(&store, kind, typed, &more, chosen).unwrap());
        assert_eq!(one("entity", "", json!({"filter": {"domain": "light"}, "exclude_entities": ["light.b"]}), &[]), ["Ceiling"]);
        // What is in an area is found by its name, too.
        assert_eq!(one("entity", "bath", Value::Null, &[]), ["Ceiling"]);
        assert_eq!(one("entity", "", json!({"integration": "zha"}), &[]), ["Áttic lamp"]);
        assert_eq!(one("area", "", Value::Null, &["bath"]), ["Attic", "Cellar"]);
        assert_eq!(one("area", "", json!({"entity": {"domain": "switch"}}), &[]), ["Cellar"]);
        assert_eq!(one("floor", "", json!({"entity": {"domain": "light"}}), &[]), ["Up"]);
        assert_eq!(one("label", "e", Value::Null, &["x"]), ["None", "Zed"]);
        assert_eq!(one("device", "", Value::Null, &["d"]), ["Empty", "Plug"]);
        // A search does not need accents, and can leave out a floor.
        assert_eq!(shown(None, "lamp attic", &more, Value::Null), ["# target.type.entity", "Áttic lamp"]);
        assert_eq!(shown(Some("area"), "bath", &more, Value::Null), ["Bath"]);
        // What is chosen is not offered again, and a floor contains its areas.
        assert_eq!(shown(Some("area"), "", &more, json!({"floor_id": "up"})), ["Attic"]);
        assert_eq!(shown(Some("entity"), "", &more, json!({"entity_id": ["light.a"]})), ["Áttic lamp"]);
        assert_eq!(shown(Some("entity"), "", &json!({"entity": [{"integration": "hue"}]}), Value::Null), ["Ceiling"]);
        assert_eq!((area_of(&store, "light.a"), area_of(&store, "light.b"), area_of(&store, "sun.sun")), ("Bath", "Attic", ""));
    }
}
