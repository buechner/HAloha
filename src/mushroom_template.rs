//! The template card of Mushroom, which looks like a tile of Home Assistant.

use crate::action::toggles_by_default;
use crate::canvas::rgb;
use crate::card::{Card, GridSize};
use crate::cards::{Actions, Builder, below_height, feature_rows, flag, inline, is_action, none, or, tile_features};
use crate::grid::Rect;
use crate::mushroom::{self, Head, Lines, Mark, Symbol, action, css_color, text};
use crate::store::{Entity, Feed, domain};
use crate::{features, format};
use serde_json::Value;
use slint::Color;
use std::borrow::Cow;

pub(crate) struct Template;

const TEMPLATES: [&str; 8] = ["icon", "color", "primary", "secondary", "picture", "badge_icon", "badge_color", "badge_text"];
const ROW: f32 = 56.0;

/// The settings of the older card still work.
fn current(card: &Value) -> Cow<'_, Value> {
    if card["icon_color"].is_null() && card["layout"].is_null() {
        return Cow::Borrowed(card);
    }
    let mut card = card.clone();
    if card["color"].is_null() {
        card["color"] = card["icon_color"].take();
    }
    if card["vertical"].is_null() {
        card["vertical"] = (card["layout"] == "vertical").into();
    }
    if let Some(map) = card.as_object_mut() {
        map.remove("icon_color");
        map.remove("layout");
    }
    Cow::Owned(card)
}

fn has_content(card: &Value) -> bool {
    ["icon", "picture", "primary", "secondary"].iter().any(|key| !text(card, key).is_empty())
}

fn head(ui: &Builder, card: &Value, fixed: bool) -> (Head, Color) {
    let value = |key: &str| ui.templated(card, key);
    let tint = css_color(ui, &value("color")).unwrap_or(rgb(0x9e9e9e));
    let (badge, badge_text) = (value("badge_icon"), value("badge_text"));
    let back = css_color(ui, &value("badge_color")).unwrap_or(ui.palette.secondary);
    let head = Head {
        pulse: false,
        symbol: Symbol::new(&value("picture"), &value("icon")),
        ink: tint,
        circle: if icon_actions(card).is_some() { tint.with_alpha(0.2) } else { Color::default() },
        mark: match (badge_text.is_empty(), badge.is_empty()) {
            (false, _) => Some(Mark::Text(badge_text, back)),
            (true, false) => Some(Mark::Glyph(format::glyph(&badge), back)),
            _ => None,
        },
        name: value("primary"),
        detail: value("secondary"),
        multiline: flag(&card["multiline_secondary"], false),
        vertical: flag(&card["vertical"], false),
        pinned: fixed,
        lines: Lines { name: 22.4, detail: 14.4, lift: 0.8, side: 8.0 },
    };
    (head, tint)
}

fn head_height(head: &Head, w: f32) -> f32 {
    if head.vertical || head.multiline { (head.height(w) + 20.0).max(ROW) } else { ROW }
}

fn icon_actions(card: &Value) -> Option<Actions> {
    let entity = card["entity"].as_str();
    let toggles = entity.is_some_and(|id| toggles_by_default(id) || matches!(domain(id), "button" | "input_button" | "scene"));
    let tap = or(&card["icon_tap_action"], if toggles { action("toggle") } else { none() });
    let hold = or(&card["icon_hold_action"], none());
    let used = |action: &Value| action["action"] != "none";
    let double = card["icon_double_tap_action"].clone();
    (used(&tap) || used(&hold) || is_action(&double)).then(|| Actions { entity: entity.map(str::to_string), tap, hold, double, icon_tap: none(), icon_hold: none(), ..Default::default() })
}

/// Height of the features, and the space above them if there is nothing else.
fn below(entity: Option<&Entity>, card: &Value) -> (f32, f32) {
    let h = entity.map_or(0.0, |entity| below_height(entity, card));
    (h, if h > 0.0 && !has_content(card) && !inline(card) { 12.0 } else { 0.0 })
}

impl Card for Template {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        let card = &*current(card);
        let own = has_content(card) || inline(card);
        f32::from(own) + f32::from(flag(&card["vertical"], false)) + feature_rows(card) as f32
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let card = &*current(card);
        let beside = inline(card);
        let tall = flag(&card["vertical"], false)
            && (!text(card, "primary").is_empty() || !text(card, "secondary").is_empty() && text(card, "icon").is_empty());
        let rows = usize::from(has_content(card) || beside) + feature_rows(card) + usize::from(tall);
        GridSize {
            columns: Some(if beside { 12 } else { 6 }),
            rows: (!flag(&card["multiline_secondary"], false)).then_some(rows.max(1)),
            min_columns: 1,
            min_rows: 1,
        }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let card = &*current(card);
        let (features, top) = below(ui.entity(&card["entity"]), card);
        if top > 0.0 {
            return features + top;
        }
        // Inline features take half of the width from the text.
        let width = if inline(card) { width / 2.0 } else { width };
        head_height(&head(ui, card, false).0, width) + features
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        mushroom::templates(&current(card), &TEMPLATES)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let card = &*current(card);
        let entity = ui.entity(&card["entity"]);
        let fixed = ui.in_section && crate::cards::grid_size(card).1.is_some();
        let (head, tint) = head(ui, card, fixed);
        let (features, _) = below(entity, card);
        let default = if card["entity"].is_null() { none() } else { action("more-info") };
        let actions = Actions {
            entity: card["entity"].as_str().map(str::to_string),
            tap: or(&card["tap_action"], default),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            ..Default::default()
        };
        let mut place = Rect { h: area.h - features, ..area };
        if inline(card) && entity.is_some() {
            place.w = area.w / 2.0;
        }
        let icon = icon_actions(card).filter(|_| !matches!(head.symbol, Symbol::None));
        ui.head(head, area, place, actions, icon);
        if let Some(entity) = entity.filter(|_| !features::list(card).is_empty()) {
            let color = tint.to_argb_u8();
            let color = u32::from(color.red) << 16 | u32::from(color.green) << 8 | u32::from(color.blue);
            tile_features(ui, entity, card, area, color, fixed);
        }
    }
}
