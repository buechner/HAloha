//! The plant status card: a plant with its picture and the values of its sensors.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::canvas::{Align, Canvas, Face, bar, rgb, styled_width, wrap_styled};
use crate::card::Card;
use crate::cards::{BORDER, Builder, ROW};
use crate::chart_touch::quiet;
use crate::color;
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::{COVER, Shown};
use crate::store::{Entity, domain};
use serde_json::Value;
use slint::Color;

const FONT: f32 = 14.0;
const LINE: f32 = 22.4;
/// The icon with the space below it.
const ICON: f32 = 32.3;
/// Height of the picture above the name, as a share of the width.
const PICTURE: f32 = 0.3;
/// Border and padding beside the name, and beside the values.
const EDGE: f32 = 17.0;
const SIDE: f32 = 33.0;

/// What a plant can measure, in the order of the card.
const READINGS: [(&str, &str); 5] = [
    ("moisture", "mdi:water-percent"),
    ("temperature", "mdi:thermometer"),
    ("brightness", "mdi:white-balance-sunny"),
    ("conductivity", "mdi:sprout"),
    ("battery", ""),
];

pub(crate) struct Plant;

/// One value with its icon.
struct Column {
    sensor: Option<String>,
    icon: String,
    color: Color,
    lines: Vec<String>,
    problem: bool,
    unit: String,
    width: f32,
}

struct Layout {
    has_picture: bool,
    name: Vec<String>,
    /// Height of the picture and the name.
    banner: f32,
    columns: Vec<Column>,
    height: f32,
}

/// The sensors that plants name in a message with states. They need not be in the dashboard.
pub(crate) fn sensors(event: &Value) -> Vec<String> {
    let new = event["a"].as_object().into_iter().flatten().map(|(id, entity)| (id, &entity["a"]));
    let changed = event["c"].as_object().into_iter().flatten().map(|(id, change)| (id, &change["+"]["a"]));
    let plants = new.chain(changed).filter(|(id, _)| domain(id) == "plant");
    let ids = plants.flat_map(|(_, attributes)| attributes["sensors"].as_object().into_iter().flatten());
    ids.filter_map(|(_, id)| id.as_str()).map(str::to_string).collect()
}

fn face(problem: bool) -> Face {
    if problem { Face::Bold } else { Face::Regular }
}

/// Divides the room among columns that do not fit. None gets narrower than its longest word.
fn shrink(widths: &mut [f32], least: &[f32], room: f32) {
    for _ in 0..widths.len() {
        let excess = widths.iter().sum::<f32>() - room;
        let flexible: f32 = widths.iter().zip(least).filter(|(w, l)| *w > *l).map(|(w, _)| w).sum();
        if excess <= 0.01 || flexible <= 0.0 {
            return;
        }
        for (width, least) in widths.iter_mut().zip(least).filter(|(w, l)| **w > **l) {
            *width = (*width - excess * *width / flexible).max(*least);
        }
    }
}

impl Builder<'_> {
    fn plant_columns(&self, plant: &Entity, room: f32) -> Vec<Column> {
        let store = self.context.store;
        let problems = plant.attr_str("problem").unwrap_or("");
        let mut columns = vec![];
        let (mut widths, mut least) = (vec![], vec![]);
        for (key, icon) in READINGS {
            // A reading that is not known yet has its icon, too.
            let Some(raw) = plant.attributes.get(key) else { continue };
            let sensor = plant.attr("sensors").and_then(|s| s[key].as_str());
            let value = match sensor.and_then(|id| store.get(id)) {
                Some(entity) => format::state_parts(store, entity).0,
                None => match (raw.as_f64(), raw.as_str()) {
                    (Some(number), _) => number.to_string(),
                    (_, text) => text.unwrap_or("").to_string(),
                },
            };
            let (icon, tint) = if key == "battery" {
                // An unknown level counts as empty.
                let level = if raw.is_null() { Some(0.0) } else { raw.as_f64().or_else(|| raw.as_str()?.parse().ok()) };
                (format::battery_icon(level), level.map_or(color::STATE_ICON, color::battery))
            } else {
                (icon.to_string(), color::STATE_ICON)
            };
            let problem = problems.contains(key);
            let unit = plant.attr("unit_of_measurement_dict").and_then(|u| u[key].as_str()).unwrap_or("").to_string();
            let wide = |text: &str| styled_width(text, FONT, face(problem));
            let unit_width = styled_width(&unit, FONT, Face::Regular).max(24.0);
            widths.push(wide(&value).max(unit_width));
            least.push(value.split_whitespace().map(wide).fold(unit_width, f32::max));
            columns.push(Column {
                sensor: sensor.map(str::to_string),
                icon: format::glyph(&icon),
                color: rgb(tint),
                lines: vec![value],
                problem,
                unit,
                width: 0.0,
            });
        }
        shrink(&mut widths, &least, room);
        for (column, width) in columns.iter_mut().zip(widths) {
            // A little more, so that rounding does not break a line that fits.
            column.lines = wrap_styled(&column.lines[0], FONT, width + 0.1, face(column.problem));
            column.width = width;
        }
        columns
    }

    fn plant_layout(&self, card: &Value, plant: &Entity, width: f32) -> Layout {
        let has_picture = plant.attr_str("entity_picture").is_some_and(|p| !p.is_empty());
        let name = format::name(plant, &card["name"]);
        let room = (width - 2.0 * EDGE).max(1.0);
        let (name, banner, bottom) = if has_picture {
            let lines = wrap_styled(&name, 16.0, room, Face::Medium);
            let height = (width - BORDER) * PICTURE + 32.0 + 16.0 * lines.len() as f32;
            (lines, height, 16.0)
        } else {
            let lines = wrap_styled(&name, 24.0, room, Face::Regular);
            let height = 28.0 + 38.4 * lines.len() as f32;
            (lines, height, 24.0)
        };
        let columns = self.plant_columns(plant, (width - 2.0 * SIDE).max(1.0));
        let texts = |c: &Column| ICON + LINE * (c.lines.len() + usize::from(!c.unit.is_empty())) as f32;
        let content = columns.iter().map(texts).fold(0.0, f32::max);
        Layout { has_picture, name, banner, columns, height: BORDER + banner + 16.0 + content + bottom }
    }
}

impl Card for Plant {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        3.0
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let id = card["entity"].as_str().filter(|id| domain(id) == "plant");
        match id.and_then(|id| ui.context.store.get(id)) {
            Some(plant) => ui.plant_layout(card, plant, width).height,
            None => ROW,
        }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let store = ui.context.store;
        let Some(id) = card["entity"].as_str().filter(|id| domain(id) == "plant") else {
            return ui.notice(area, "Specify an entity from within the plant domain");
        };
        let Some(plant) = store.get(id) else { return ui.missing(area, &card["entity"]) };
        let layout = ui.plant_layout(card, plant, area.w);
        let palette = ui.palette;

        let mut canvas = Canvas::default();
        let used: f32 = layout.columns.iter().map(|c| c.width).sum();
        let gap = (area.w - 2.0 * SIDE - used).max(0.0) / layout.columns.len().saturating_sub(1).max(1) as f32;
        let top = 1.0 + layout.banner + 16.0;
        // A finger needs more room than the text, but neighbours keep their own.
        let reach = (gap / 2.0).min(8.0);
        let mut x = SIDE;
        for column in &layout.columns {
            let center = x + column.width / 2.0;
            canvas.icon(&column.icon, center, top + 12.3, 24.0, column.color);
            let mut y = top + ICON;
            let tint = if column.problem { rgb(0xdb4437) } else { palette.text };
            for line in &column.lines {
                let face = face(column.problem);
                let left = center - styled_width(line, FONT, face) / 2.0;
                canvas.styled(line, left, y + LINE / 2.0, FONT, tint, face);
                y += LINE;
            }
            if !column.unit.is_empty() {
                canvas.text(&column.unit, center, y + LINE / 2.0, FONT, palette.secondary, false, Align::Center);
                y += LINE;
            }
            if let Some(sensor) = column.sensor.as_ref().filter(|id| store.get(id).is_some()) {
                let place = Rect { x: x - reach, y: top - 4.0, w: column.width + 2.0 * reach, h: y - top + 8.0 };
                canvas.hit(place, 12.0, Press::Details(sensor.clone()));
            }
            x += column.width + gap;
        }
        if !layout.has_picture {
            for (i, line) in layout.name.iter().enumerate() {
                canvas.text(line, EDGE, 21.0 + 38.4 * (i as f32 + 0.5), 24.0, palette.text, false, Align::Left);
            }
            return ui.canvas(area, canvas, true, 0.0, quiet());
        }
        ui.canvas(area, canvas, true, 0.0, quiet());

        let banner = Rect { x: area.x + 1.0, y: area.y + 1.0, w: area.w - BORDER, h: layout.banner };
        if let Some((key, source)) = ui.entity_image(id) {
            let shown = Shown { key, source, ..Default::default() };
            // A picture that cannot be loaded leaves its place empty.
            if store.pictures.get(&shown.key).is_some_and(|p| p.image.is_none()) {
                ui.want(&shown, banner.w);
            } else {
                let radius = ui.corner();
                ui.image(Some(shown), banner, COVER, false, radius, 1.0, quiet());
                ui.square_bottom();
            }
        }
        let mut canvas = Canvas::default();
        let height = 32.0 + 16.0 * layout.name.len() as f32;
        let start = banner.h - height;
        canvas.fill(bar(0.0, start, banner.w, height, [0.0; 2]), Color::from_argb_u8(138, 0, 0, 0));
        for (i, line) in layout.name.iter().enumerate() {
            canvas.text(line, 16.0, start + 24.0 + 16.0 * i as f32, 16.0, rgb(0xffffff), true, Align::Left);
        }
        ui.canvas(banner, canvas, false, 0.0, quiet());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use crate::{Kind, cards::View};
    use serde_json::json;
    use slint::Model;

    fn store(plant: Value) -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "plant.a": {"s": "ok", "a": plant},
            "sensor.wet": {"s": "12.0", "a": {"unit_of_measurement": "%"}},
        }}));
        store
    }

    fn view(store: &Store, card: Value) -> View {
        let mut card = card;
        card["type"] = "plant-status".into();
        Builder::new(store, 400.0, true, 0.0).view(&json!({"cards": [card]}))
    }

    fn texts(view: &View) -> Vec<String> {
        view.items.iter().flat_map(|i| i.labels.iter().collect::<Vec<_>>()).filter(|l| !l.icon).map(|l| l.text.to_string()).collect()
    }

    #[test]
    fn shows_values_of_sensors_before_those_of_the_plant() {
        let store = store(json!({
            "friendly_name": "Fern", "problem": "moisture low", "battery": 45.0, "temperature": 3.25, "moisture": 99,
            "sensors": {"moisture": "sensor.wet", "battery": "sensor.gone"}, "unit_of_measurement_dict": {"moisture": "%"},
        }));
        let view = view(&store, json!({"entity": "plant.a"}));
        assert_eq!(texts(&view), ["12.0", "%", "3.25", "45", "Fern"]);
        // Only a sensor that exists has details.
        let presses: Vec<_> = view.actions.iter().flat_map(|a| &a.presses).collect();
        assert!(matches!(presses[..], [Press::Details(id)] if id == "sensor.wet"));
    }

    #[test]
    fn has_a_place_for_the_picture() {
        let plain = store(json!({"friendly_name": "Fern", "moisture": null}));
        let pictured = store(json!({"friendly_name": "Fern", "moisture": null, "entity_picture": "/a.png"}));
        let height = |store: &Store| view(store, json!({"entity": "plant.a"})).items[0].h;
        let width = view(&plain, json!({"entity": "plant.a"})).items[0].w;
        assert!((height(&plain) - (2.0 + 66.4 + 16.0 + 32.3 + 24.0)).abs() < 0.2);
        assert!((height(&pictured) - (2.0 + (width - 2.0) * 0.3 + 48.0 + 16.0 + 32.3 + 16.0)).abs() < 0.2);
        assert!(view(&pictured, json!({"entity": "plant.a"})).items.iter().any(|i| i.kind == Kind::Picture));
    }

    #[test]
    fn reports_wrong_entities() {
        let store = store(json!({}));
        assert!(view(&store, json!({"entity": "sensor.wet"})).items[0].primary.starts_with("Specify an entity"));
        assert!(view(&store, json!({"entity": "plant.gone"})).items[0].primary.starts_with("Entity not found"));
    }

    #[test]
    fn narrow_columns_keep_their_words() {
        let mut widths = [100.0, 30.0, 70.0];
        shrink(&mut widths, &[60.0, 30.0, 40.0], 150.0);
        assert!((widths.iter().sum::<f32>() - 150.0).abs() < 0.1 && widths[1] == 30.0);
        shrink(&mut widths, &[60.0, 30.0, 40.0], 10.0);
        assert_eq!(widths, [60.0, 30.0, 40.0]);
    }

    #[test]
    fn finds_the_sensors_of_plants() {
        let event = json!({
            "a": {"plant.a": {"a": {"sensors": {"moisture": "sensor.a"}}}, "light.b": {"a": {"sensors": {"x": "sensor.x"}}}},
            "c": {"plant.c": {"+": {"a": {"sensors": {"battery": "sensor.c"}}}}, "plant.d": {"+": {"s": "ok"}}},
        });
        assert_eq!(sensors(&event), ["sensor.a", "sensor.c"]);
    }
}
