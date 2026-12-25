//! The activity card (`logbook`): what happened to its entities, as a list that scrolls.
//!
//! Sizes and texts follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::attributes::lines;
use crate::canvas::{Align, Canvas, block, fit, rgb};
use crate::card::{Card, GridSize};
use crate::cards::{BORDER, Builder};
use crate::chart_touch::quiet;
use crate::format;
use crate::grid::Rect;
use crate::logbook::{Entry, Look};
use crate::store::{Feed, Store};
use crate::targets::{self, Target};
use serde_json::Value;
use std::borrow::Cow;
use std::rc::Rc;

/// Height of the list, unless a section decides it.
const LIST: f32 = 385.0;
const HEADER: f32 = 48.8;
const PADDING: f32 = 16.0;
const NOTE_LINE: f32 = 16.0;

pub(crate) struct Activity;

/// What a card shows.
struct Shown<'s> {
    target: Cow<'s, Target>,
    detail: targets::Detail,
    feed: Feed,
}

/// `None` until the registries are there.
fn shown<'s>(store: &'s Store, card: &Value, target: &Value) -> Option<Shown<'s>> {
    let target = match targets::plain(card, target) {
        Some(target) => Cow::Owned(target),
        None => Cow::Borrowed(store.targets.targets.get(&target.to_string())?),
    };
    let states = match &card["state_filter"] {
        Value::String(state) => vec![state.clone()],
        states => states.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
    };
    let hours = card["hours_to_show"].as_f64().unwrap_or(24.0).to_string();
    let feed = Feed::Logbook { entities: target.entities.clone(), hours, states };
    Some(Shown { detail: targets::detail(card).unwrap_or(target.detail), target, feed })
}

/// The warning about devices that are gone, in lines.
fn warning(store: &Store, shown: Option<&Shown>, width: f32) -> Vec<String> {
    match shown.map_or(0, |s| s.target.missing) {
        0 => vec![],
        1 => lines(format::text(store, "log.device_gone"), width - 90.0),
        count => lines(&format::text(store, "log.devices_gone").replace("{count}", &count.to_string()), width - 90.0),
    }
}

fn warning_height(lines: &[String]) -> f32 {
    if lines.is_empty() { 0.0 } else { (lines.len() as f32 * NOTE_LINE).max(24.0) + 16.0 }
}

/// Space above the list, inside of the border.
fn top(card: &Value, warning: &[String]) -> f32 {
    let warning = if warning.is_empty() { 0.0 } else { 8.0 + warning_height(warning) };
    warning + if card["title"].is_string() { HEADER } else { PADDING }
}

impl Builder<'_> {
    /// The entries of a card, their height, and where the days start.
    fn activity(&mut self, card: &Value, width: f32) -> (Canvas, f32, Vec<(f32, String)>) {
        let (store, now) = (self.context.store, self.now);
        let found = targets::of(card).and_then(|target| shown(store, card, &target));
        let mut canvas = Canvas::default();
        let mut entries: Vec<&Rc<Entry>> = vec![];
        let mut loading = found.is_none();
        let mut look = Look { pad: PADDING, detail: targets::Detail::None, graph: None };
        if let Some(Shown { target, detail, feed }) = found {
            look.detail = detail;
            // Home Assistant would send everything if there is no entity.
            if !target.entities.is_empty() {
                let known = store.logbook.get(&feed);
                loading = known.is_none();
                let hours = card["hours_to_show"].as_f64().unwrap_or(24.0);
                entries = known.iter().flat_map(|k| k.iter().flatten()).filter(|e| e.at > now - hours * 3600.0).collect();
                self.feeds.push(feed);
            }
        }
        if entries.is_empty() {
            let end = self.no_entries(&mut canvas, loading, 0.0, width);
            return (canvas, end, vec![]);
        }
        let (end, days) = self.log_rows(&mut canvas, &entries, &look, 0.0, width);
        (canvas, end, days)
    }

    /// The list alone, for the large window. Returns its height.
    pub(crate) fn activity_page(&mut self, card: &Value, area: Rect) -> f32 {
        let (canvas, height, _) = self.activity(card, area.w);
        self.canvas(Rect { h: height, ..area }, canvas, false, 0.0, quiet());
        height
    }
}

impl Card for Activity {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        9.0 + f32::from(card["title"].is_string())
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        GridSize { columns: Some(12), rows: Some(6), min_columns: 6, min_rows: if card["title"].is_string() { 4 } else { 3 } }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let store = ui.context.store;
        let Some(target) = targets::of(card) else { return crate::cards::ROW };
        let warning = warning(store, shown(store, card, &target).as_ref(), width);
        top(card, &warning) + LIST + PADDING + BORDER
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let (store, palette) = (ui.context.store, ui.palette);
        let Some(target) = targets::of(card) else {
            return ui.notice(area, format::text(store, "log.no_target"));
        };
        let found = shown(store, card, &target);
        if let Some(Shown { feed, .. }) = &found
            && let Some(None) = store.logbook.get(feed)
        {
            // It is asked for again as long as the card is there.
            ui.feeds.push(feed.clone());
            return ui.notice(area, format::text(store, "log.not_loaded"));
        }
        let warning = warning(store, found.as_ref(), area.w);
        let mut canvas = Canvas::default();
        if let Some(title) = card["title"].as_str() {
            canvas.text(&fit(title, 24.0, false, area.w - 74.0), 17.0, 34.4, 24.0, palette.text, false, Align::Left);
            ui.opener(&mut canvas, card, area.w);
        }
        let top = top(card, &warning);
        if !warning.is_empty() {
            let height = warning_height(&warning);
            let title = if card["title"].is_string() { HEADER } else { 0.0 };
            let (y, orange) = (1.0 + title + 8.0, rgb(0xffa600));
            canvas.fill(block(17.0, y, area.w - 34.0, height, 4.0, 4.0), orange.with_alpha(0.12));
            canvas.icon(&format::glyph("mdi:alert-outline"), 37.0, y + height / 2.0, 24.0, orange);
            let first = y + (height - warning.len() as f32 * NOTE_LINE) / 2.0;
            for (index, line) in warning.iter().enumerate() {
                canvas.text(line, 57.0, first + (index as f32 + 0.5) * NOTE_LINE, 14.0, palette.text, false, Align::Left);
            }
        }
        ui.canvas(area, canvas, true, 0.0, quiet());

        let list = Rect { x: area.x + 1.0, y: area.y + 1.0 + top, w: area.w - BORDER, h: (area.h - BORDER - top - PADDING).max(0.0) };
        let (canvas, height, days) = ui.activity(card, list.w);
        ui.canvas(list, canvas, false, 0.0, quiet());
        if height > list.h + 0.5 {
            ui.scroll_days(days, height);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use serde_json::json;
    use slint::Model;

    const NOW: f64 = 1_798_113_600.0;

    fn store(card: &Value) -> Store {
        let mut store = Store::new("en");
        let light = |name: &str| json!({"s": "off", "a": {"friendly_name": name}});
        store.apply_states(&json!({"a": {"light.a": light("Lamp A"), "light.b": light("Lamp B"), "select.c": {"s": "x", "a": {}}}}));
        let areas = json!([{"area_id": "r", "name": "Room"}]);
        let devices = json!([{"id": "d", "name": "Box", "area_id": "r"}]);
        let entities = json!({"entities": [{"ei": "light.a", "en": "Lamp", "di": "d", "np": "device"}, {"ei": "light.b", "ai": "r"}]});
        store.targets = targets::resolve(&targets::wanted(card), &areas, &devices, &entities);
        store
    }

    fn draw(store: &Store, card: &Value) -> View {
        let mut ui = Builder::new(store, 400.0, true, NOW);
        let h = Activity.height(&mut ui, card, 400.0);
        Activity.draw(&mut ui, card, Rect { x: 0.0, y: 0.0, w: 400.0, h });
        ui.finish(h)
    }

    fn texts(view: &View) -> Vec<String> {
        view.items.iter().chain(&view.above).flat_map(|i| i.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
    }

    fn event(ago: f64, entity: &str, state: &str) -> Value {
        json!({"when": NOW - ago, "entity_id": entity, "state": state})
    }

    #[test]
    fn names_what_the_entities_do_not_share() {
        let events = json!({"events": [event(20.0, "light.b", "off"), event(10.0, "light.a", "on")]});
        let shown = |more: Value| {
            let mut card = json!({"type": "logbook", "entities": ["light.a", "light.b"]});
            card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let mut store = store(&card);
            assert_eq!(texts(&draw(&store, &card)), ["Loading…"]);
            let feed = draw(&store, &card).feeds.remove(0);
            store.apply_feed(feed, &events, NOW);
            let view = draw(&store, &card);
            // Without the heading and the times.
            texts(&view).into_iter().skip(1).filter(|t| !t.contains(':')).collect::<Vec<_>>()
        };
        // Both are in the same room.
        assert_eq!(shown(json!({})), ["On", "Lamp", "Box", "Off", "Lamp B"]);
        assert_eq!(shown(json!({"name_detail": "area"})), ["On", "Lamp", "Room ▸ Box", "Off", "Lamp B", "Room"]);
        assert_eq!(shown(json!({"name_detail": "entity"})), ["On", "Lamp", "Off", "Lamp B"]);
        assert_eq!(shown(json!({"name_detail": "none"})), ["On", "Off"]);
        assert_eq!(shown(json!({"state_filter": "on"})), ["On", "Lamp", "Box"]);
        assert_eq!(shown(json!({"state_filter": ["on", "off"], "hours_to_show": 0.004})), ["On", "Lamp", "Box"]);
    }

    #[test]
    fn keeps_the_day_at_the_top_while_it_scrolls() {
        let card = json!({"type": "logbook", "title": "Two days", "entities": ["light.a"]});
        let mut store = store(&card);
        let feed = draw(&store, &card).feeds.remove(0);
        assert_eq!(feed, Feed::logbook("light.a"));
        let events: Vec<Value> = (0..20).map(|i| event(f64::from(20 - i) * 4000.0, "light.a", if i % 2 == 0 { "on" } else { "off" })).collect();
        store.apply_feed(feed.clone(), &json!({"events": events}), NOW);
        let view = draw(&store, &card);
        assert_eq!(view.items[0].h, 451.8);
        let list = &view.above[0];
        assert!((list.h, list.tall) == (385.0, 2.0 * 38.4 + 20.0 * 40.0), "{} {}", list.h, list.tall);
        let stops: Vec<_> = list.stops.iter().map(|s| (s.y, s.text.to_string())).collect();
        assert_eq!((stops.len(), stops[0].0), (2, 0.0));
        assert!(stops[0].1.starts_with("Today · ") && stops[1].1.starts_with("Yesterday · ") && (stops[1].0 - 38.4) % 40.0 < 0.01, "{stops:?}");
        // All rows are there, each once, and the parts know which touch areas are theirs.
        let pages: Vec<_> = list.pages.iter().collect();
        assert_eq!((list.labels.row_count(), pages.len()), (0, 3));
        assert_eq!(pages.iter().map(|p| p.hits.row_count()).sum::<usize>(), 20);
        for (page, next) in pages.iter().zip(&pages[1..]) {
            assert!(page.end >= next.y && next.first == page.first + page.hits.row_count() as i32);
        }
        let hits: Vec<f32> = pages.iter().flat_map(|p| p.hits.iter().map(|h| h.y).collect::<Vec<_>>()).collect();
        assert!(hits.is_sorted() && view.actions.last().unwrap().presses.len() == 20);
        // A footer is in front of it.
        let view = json!({"type": "sections", "sections": [{"cards": [card]}], "footer": {"card": {"type": "tile", "entity": "light.a"}}});
        let view = Builder::new(&store, 1000.0, true, NOW).height(600.0).view(&view);
        assert!(view.above[0].tall > 0.0 && view.above.last().unwrap().pinned);
        // A short one has no need for it.
        store.logbook.clear();
        store.apply_feed(feed, &json!({"events": [event(5.0, "light.a", "on")]}), NOW);
        let view = draw(&store, &card);
        assert!(view.above.is_empty() && view.items[1].stops.row_count() == 0);
    }

    #[test]
    fn explains_what_is_missing() {
        let show = |card: Value| {
            let view = draw(&store(&card), &card);
            (texts(&view), view.items[0].primary.to_string(), view.feeds.len())
        };
        let gone = "A device used by this card no longer exists.";
        // Asking for no entity would bring those of the whole house.
        assert_eq!(show(json!({"type": "logbook", "target": {"device_id": "x"}})), (vec![gone.into(), "No activity found.".into()], String::new(), 0));
        assert_eq!(show(json!({"type": "logbook", "target": {"device_id": ["x", "y", "d"]}})).0[0], "2 devices used by this card no longer exist.");
        assert_eq!(show(json!({"type": "logbook", "entities": []})).1, "This card has no entities");
        let card = json!({"type": "logbook", "entities": ["light.a"]});
        let mut store = store(&card);
        store.apply_feed(Feed::logbook("light.a"), &Value::Null, NOW);
        let view = draw(&store, &card);
        assert_eq!((view.items[0].primary.as_str(), view.feeds.len()), ("The logbook integration is not loaded", 1));
    }
}
