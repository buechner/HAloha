//! The window with the details of an entity: its state, controls and history.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas};
use crate::cards::{Builder, IN_WINDOW, View, as_config};
use crate::chart_touch::quiet;
use crate::date_row::DateRow;
use crate::detail_rows;
use crate::features::{detail_controls, supported, total_height};
use crate::grid::Rect;
use crate::logbook::has_logbook;
use crate::store::{Entity, Feed, Store, domain};
use crate::value_row::ValueRow;
use crate::{color, format, history, script_fields, statistics};
use serde_json::{Value, json};

/// What the window shows.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Page {
    #[default]
    Main,
    History,
    Attributes,
    /// Asks for a new timer in a list.
    NewTimer,
    /// Asks for the duration of a preset of a timer, or of a new one.
    Preset(Option<usize>),
}

impl Page {
    /// Whether it is a small window that asks for something.
    pub fn asks(self) -> bool {
        matches!(self, Page::NewTimer | Page::Preset(_))
    }
}

/// Height of the row with the state, and the room around it.
const ROW: f32 = 48.0;
const PADDING: f32 = 24.0;
/// Room beside a graph in a card, which the window has itself.
const CARD: f32 = 17.0;

/// Whether the window shows the state in the middle, and the history only on request.
pub fn is_large(id: &str) -> bool {
    matches!(
        domain(id),
        "alarm_control_panel" | "automation" | "calendar" | "camera" | "climate" | "configurator" | "conversation" | "counter"
            | "cover" | "date" | "datetime" | "fan" | "group" | "humidifier" | "image" | "input_boolean" | "input_datetime"
            | "lawn_mower" | "light" | "lock" | "media_player" | "person" | "remote" | "script" | "scene" | "siren" | "sun"
            | "switch" | "time" | "timer" | "timer_list" | "update" | "vacuum" | "valve" | "water_heater" | "weather"
    )
}

/// These also show the state in a row, and fields to change it below.
fn has_dates(id: &str) -> bool {
    matches!(domain(id), "date" | "datetime" | "input_datetime" | "time")
}

/// Whether the window begins with a row instead of a large icon.
pub fn has_row(entity: &Entity) -> bool {
    !is_large(&entity.id) || has_dates(&entity.id) || detail_rows::has_row(entity) || detail_rows::only_picture(entity)
}

pub(crate) use crate::detail_rows::headline;

pub fn has_history(id: &str) -> bool {
    !matches!(domain(id), "camera" | "configurator")
}

/// The graph of an entity: the card that draws it, and what that needs.
fn graph(store: &Store, entity: &Entity) -> (Value, Feed) {
    if entity.domain() == "sensor" && entity.attr("state_class").is_some() {
        let card = json!({
            "type": "statistics-graph", "entities": [{"entity": entity.id, "name": ""}], "period": "5minute", "days_to_show": 1,
            "stat_types": ["state", "min", "mean", "max"], "hide_legend": true,
        });
        let feed = statistics::feed(&card);
        // Not everything that could have statistics has some.
        if store.statistics.get(&feed).is_none_or(|s| !s.list.is_empty()) {
            return (card, feed);
        }
    }
    let card = json!({"type": "history-graph", "entities": [entity.id], "hours_to_show": 24, "show_names": false, "start_with_data": true});
    let feed = history::feed(&card);
    (card, feed)
}

impl Builder<'_> {
    /// The window for an entity, below its title. Its pages
    /// are shown alone.
    pub fn details(mut self, entity: &Entity, page: Page) -> View {
        // A group has the controls of what is in it.
        let store = self.context.store;
        let shown = script_fields::controls_of(store, entity).unwrap_or(entity);
        let controls: Vec<Value> = detail_controls(shown.domain())
            .iter()
            .filter(|c| supported(shown, c) == Some(true))
            .map(|c| json!({"type": c}))
            .collect();
        let color = color::tile_color(shown, None, self.disabled);
        let area = Rect { x: 0.0, y: 0.0, w: self.context.width, h: 0.0 };
        if page == Page::NewTimer {
            let end = self.new_timer(entity, area.w);
            return self.finish(end);
        }
        if let Page::Preset(index) = page {
            let end = self.preset_page(entity, index, area.w);
            return self.finish(end);
        }
        if page == Page::Attributes {
            let end = self.attributes(entity, area.w);
            return self.finish(end + PADDING);
        }
        let large = is_large(&entity.id);
        let dates = has_dates(&entity.id) && page == Page::Main;
        let listed = detail_rows::has_row(entity) && page == Page::Main;
        if page == Page::Main && detail_rows::only_picture(entity) {
            let end = self.whole_picture(entity, 0.0, area.w);
            return self.finish(end + PADDING);
        }
        if large && page == Page::Main && !dates && !listed {
            self.features(shown, &controls, area, 1, color, None, 1.0);
            let end = self.below_controls(entity, total_height(shown, &controls), area.w);
            return self.finish(end);
        }
        let mut y = 16.0;
        if !large || dates || listed {
            let row = as_config(&json!({
                "entity": entity.id, IN_WINDOW: true, "type": if dates { json!("simple-entity") } else { Value::Null }, "secondary_info": "last-changed", "tap_action": {"action": "none"}, "hold_action": {"action": "none"},
            }));
            // Most fields are higher than the state.
            let place = match entity.domain() {
                "text" => Rect { y: PADDING + 4.0, h: 60.0, ..area },
                _ => match ValueRow::in_window(entity, area.w) {
                    Some(field) => Rect { y: PADDING + 4.0, h: field.height, ..area },
                    None => Rect { y: PADDING, h: ROW, ..area },
                },
            };
            let first = self.items.len();
            self.row(&Value::Null, &row, place, true);
            if let Some(item) = self.items.get_mut(first) {
                // The name is closer to the icon than in a card.
                item.vertical = true;
            }
            if listed {
                let end = self.below_row(entity, area.w);
                return self.finish(end);
            }
            y = PADDING + ROW;
            if let Some(field) = ValueRow::in_window(entity, area.w) {
                y = PADDING + 8.0 + field.height;
            }
            if dates {
                y += 12.0;
                // A helper keeps its fields, but does not allow to use them.
                let shown = entity.state != "unavailable" || entity.domain() == "input_datetime";
                if let Some(fields) = DateRow::in_window(self.context.store, entity, area.w).filter(|_| shown) {
                    self.date_fields(entity, "", &fields, Rect { y, ..area });
                    y += fields.window_height(entity);
                }
                return self.finish(y + PADDING);
            }
            if !controls.is_empty() {
                y += 16.0;
                self.features(entity, &controls, Rect { y, ..area }, 1, color, None, 1.0);
                y += total_height(entity, &controls);
            }
            y += 16.0;
        }
        if has_history(&entity.id) {
            y = self.details_graph(entity, y, area.w);
            if has_logbook(entity) {
                let (_, graph) = graph(self.context.store, entity);
                let end = self.logbook(entity, &graph, y - 5.0, area.w);
                if end > y {
                    return self.finish(end + if large { PADDING } else { PADDING + 16.0 });
                }
            }
        }
        self.finish(y + if large { 0.0 } else { 18.0 })
    }

    /// The graph of a card alone.
    pub fn graph_page(mut self, card: &Value) -> View {
        let mut card = card.clone();
        if let Some(card) = card.as_object_mut() {
            card.remove("title");
            card.remove("grid_options");
        }
        let place = |w: f32, h: f32| Rect { x: -CARD, y: 0.0, w: w + 2.0 * CARD, h };
        self.bare = true;
        let outer = self.context.width + 2.0 * CARD;
        let height = if card["type"] == "logbook" {
            self.activity_page(&card, place(self.context.width, 0.0)) + 8.0
        } else if card["type"] == "statistics-graph" {
            let height = self.statistics_height(&card, outer);
            self.statistics_graph(&card, place(self.context.width, height));
            height
        } else {
            let height = self.history_height(&card, outer);
            self.history(&card, place(self.context.width, height));
            height
        };
        self.finish(height + 8.0)
    }

    /// The history of the last day. Returns where it ends.
    fn details_graph(&mut self, entity: &Entity, y: f32, width: f32) -> f32 {
        let palette = self.palette;
        let store = self.context.store;
        let (card, feed) = graph(store, entity);
        let statistics = card["type"] == "statistics-graph";
        let loaded = if statistics { store.statistics.contains_key(&feed) } else { store.history_of(&feed).is_some() };
        self.feeds.push(feed);
        let mut canvas = Canvas::default();
        canvas.text(format::text(store, "more.history"), 0.0, 12.0, 20.0, palette.text, true, Align::Left);
        if statistics && loaded {
            canvas.text(format::text(store, "more.aggregate"), 0.0, 36.5, 12.0, palette.secondary, false, Align::Left);
        }
        self.canvas(Rect { x: 0.0, y, w: width, h: 48.0 }, canvas, false, 0.0, quiet());
        self.bare = true;
        let outer = width + 2.0 * CARD;
        let place = |y: f32, h: f32| Rect { x: -CARD, y, w: outer, h };
        let height = if statistics {
            let height = self.statistics_height(&card, outer);
            let top = y + 37.0;
            self.statistics_graph(&card, place(top, height));
            top + height + 5.0
        } else {
            let height = self.history_height(&card, outer);
            let bars = self.has_bars(&card);
            let top = y + if bars { 19.0 } else { 34.0 };
            self.history(&card, place(top, height));
            top + height + if bars { 12.0 } else { 15.0 }
        };
        self.bare = false;
        height
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use slint::Model;

    fn store(id: &str, state: &str, attributes: Value) -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {id: {"s": state, "a": attributes, "lc": 900.0}}}));
        store
    }

    fn show(store: &Store, id: &str, page: Page) -> View {
        let view = Builder::new(store, 532.0, true, 1000.0).details(store.get(id).unwrap(), page);
        assert_eq!(view.items.len() + view.above.len(), view.actions.len());
        assert!(view.items.iter().all(|i| i.y >= 0.0 && i.y + i.h <= view.height));
        view
    }

    fn texts(view: &View) -> Vec<String> {
        view.items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
    }

    #[test]
    fn sensors_show_their_history() {
        let mut store = store("sensor.a", "20", json!({"unit_of_measurement": "°C", "state_class": "measurement"}));
        let view = show(&store, "sensor.a", Page::Main);
        assert_eq!((view.items[0].kind, view.items[0].value.as_str()), (Kind::Row, "20 °C"));
        let [statistics] = &view.feeds[..] else { panic!("{:?}", view.feeds) };
        assert!(matches!(statistics, Feed::Statistics { period, .. } if period == "5minute"));
        // Without statistics it is what the recorder has.
        store.statistics.insert(statistics.clone(), Default::default());
        assert!(matches!(&show(&store, "sensor.a", Page::Main).feeds[..], [Feed::History { hours, .. }] if hours == "24"));
    }

    #[test]
    fn attributes_have_their_own_page() {
        let store = store("light.a", "on", json!({"brightness": 128, "friendly_name": "Lamp"}));
        let view = show(&store, "light.a", Page::Attributes);
        assert!(view.feeds.is_empty());
        let texts = texts(&view);
        for text in ["Entity", "light.a", "Last updated", "Attributes", "Brightness", "50%", "Friendly name", "Lamp"] {
            assert!(texts.contains(&text.into()), "{text} is not in {texts:?}");
        }
        let store = self::store("light.a", "on", json!({}));
        assert!(self::texts(&show(&store, "light.a", Page::Attributes)).contains(&"None".into()));
    }

    #[test]
    fn others_show_it_on_request() {
        let store = store("light.a", "on", json!({"brightness": 128, "supported_color_modes": ["brightness"]}));
        let view = show(&store, "light.a", Page::Main);
        assert!(view.feeds.is_empty() && view.items.iter().any(|i| i.kind == Kind::Slide));
        let view = show(&store, "light.a", Page::History);
        assert_eq!(view.feeds.len(), 2);
        assert_eq!(texts(&view)[0], "History");
        assert!(!view.items.iter().any(|i| i.kind == Kind::Slide));
    }

    #[test]
    fn dates_and_times_have_fields() {
        let show = |id: &str, state: &str, attributes: Value, half_days: bool, w: f32| {
            let mut store = store(id, state, attributes);
            store.locale.half_days = half_days;
            let view = Builder::new(&store, w, true, 1000.0).details(store.get(id).unwrap(), Page::Main);
            assert!(view.items.iter().all(|i| i.x >= 0.0 && i.x + i.w <= w && i.y + i.h <= view.height), "{id}");
            assert!(view.feeds.is_empty() && view.items[0].kind == Kind::Row);
            let fields: Vec<_> = view.items[1..].iter().map(|i| (i.kind, i.x, i.y, i.w)).collect();
            (view.height, fields)
        };
        let both = json!({"has_date": true, "has_time": true});
        let state = "2026-07-01 08:30:00";
        assert_eq!(show("date.a", "2026-07-01", json!({}), false, 521.0), (172.0, vec![(Kind::Day, 319.0, 84.0, 202.0)]));
        assert_eq!(show("time.a", "08:30:00", json!({}), false, 521.0), (164.0, vec![(Kind::Time, 394.0, 84.0, 124.0)]));
        let (height, fields) = show("datetime.a", "2026-07-01T08:30:00+00:00", json!({}), false, 521.0);
        assert_eq!((height, fields), (172.0, vec![(Kind::Day, 188.0, 84.0, 202.0), (Kind::Time, 394.0, 88.0, 124.0)]));
        let (height, fields) = show("input_datetime.a", state, both.clone(), false, 521.0);
        assert_eq!((height, fields), (164.0, vec![(Kind::Day, 0.0, 84.0, 390.0), (Kind::Time, 394.0, 84.0, 124.0)]));
        // Below each other in a small window.
        let (height, fields) = show("input_datetime.a", state, both.clone(), true, 320.0);
        assert_eq!((height, fields), (220.0, vec![(Kind::Day, 0.0, 84.0, 320.0), (Kind::Time, 116.0, 140.0, 204.0)]));
        // Without a value, only a helper has fields.
        assert!(show("date.a", "unavailable", json!({}), false, 521.0).1.is_empty());
        assert_eq!(show("input_datetime.a", "unavailable", both, false, 521.0).1.len(), 2);
    }

    #[test]
    fn values_have_fields_above_the_history() {
        let show = |id: &str, attributes: Value| {
            let store = store(id, "1", attributes);
            let view = show(&store, id, Page::Main);
            let row = &view.items[0];
            assert_eq!(row.kind, Kind::Row);
            let field = view.items.iter().find(|i| matches!(i.kind, Kind::Input | Kind::Option));
            (field.map(|f| (f.kind, f.x.round(), f.w.round())), !row.primary.is_empty(), texts(&view).contains(&"History".into()))
        };
        assert_eq!(show("number.a", json!({"mode": "slider"})), (None, true, true));
        assert_eq!(show("number.a", json!({"mode": "box", "min": 0, "max": 10})), (Some((Kind::Input, 465.0, 67.0)), true, true));
        assert_eq!(show("select.a", json!({"options": ["1", "2"]})), (Some((Kind::Option, 45.0, 487.0)), false, true));
        assert_eq!(show("text.a", json!({})), (Some((Kind::Input, 37.0, 495.0)), false, true));
        assert_eq!(show("input_text.a", json!({})), (Some((Kind::Input, 354.0, 178.0)), true, true));
    }
}
