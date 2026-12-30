//! The alarm panel card: state, buttons to arm and disarm, code and keypad.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::calendar;
use crate::canvas::{Align, Canvas, block, rgb, text_width};
use crate::cards::{Actions, BORDER, Builder, none, supports};
use crate::color;
use crate::features::{Press, call};
use crate::format;
use crate::grid::Rect;
use crate::store::{Entity, Store};
use crate::Kind;
use serde_json::Value;
use slint::Color;
use std::rc::Rc;

const HEADER: f32 = 76.0;
const BUTTON: f32 = 32.0;
const FIELD: (f32, f32) = (150.0, 56.0);
const KEY: f32 = 56.0;
const KEY_GAP: f32 = 16.0;
const WHITE: Color = Color::from_rgb_u8(255, 255, 255);
const RED: color::Rgb = 0xf44336;

/// What can be done now: arm in one of the modes, or disarm.
fn buttons<'c>(entity: &Entity, card: &'c Value) -> Vec<&'c str> {
    if entity.state != "disarmed" {
        return vec!["disarm"];
    }
    match card["states"].as_array() {
        Some(states) => states.iter().filter_map(Value::as_str).collect(),
        None => [("arm_home", 1), ("arm_away", 2)].iter().filter(|m| supports(entity, m.1)).map(|m| m.0).collect(),
    }
}

/// Rows of buttons with the width of each.
fn rows<'c>(store: &Store, buttons: Vec<&'c str>, width: f32) -> Vec<Vec<(&'c str, f32)>> {
    let mut rows: Vec<Vec<(&str, f32)>> = vec![];
    let mut used = 0.0;
    for button in buttons {
        let w = text_width(label(store, button), 14.0, true) + 26.0;
        if rows.is_empty() || used + w + 8.0 > width {
            rows.push(vec![]);
            used = 0.0;
        }
        used += w + 8.0;
        if let Some(row) = rows.last_mut() {
            row.push((button, w));
        }
    }
    rows
}

fn label(store: &Store, button: &str) -> &'static str {
    match button {
        "arm_home" => format::text(store, "arm_home"),
        "arm_away" => format::text(store, "arm_away"),
        "arm_night" => format::text(store, "arm_night"),
        "arm_vacation" => format::text(store, "arm_vacation"),
        "arm_custom_bypass" => format::text(store, "arm_custom_bypass"),
        "disarm" => format::text(store, "disarm"),
        _ => "",
    }
}

/// Whether the card asks for a code, and whether it consists of digits.
fn code(store: &Store, entity: &Entity) -> (bool, bool) {
    let has_default = store.options.get(&entity.id).is_some_and(|o| {
        !matches!(&o["alarm_control_panel"]["default_code"], Value::Null) && o["alarm_control_panel"]["default_code"] != ""
    });
    let format = entity.attr_str("code_format").filter(|_| !has_default);
    (format.is_some(), format == Some("number"))
}

impl Builder<'_> {
    pub(crate) fn alarm_height(&self, card: &Value, w: f32) -> f32 {
        let Some(entity) = self.entity(&card["entity"]) else { return 0.0 };
        let store = self.context.store;
        let (asks, numeric) = code(store, entity);
        let rows = rows(store, buttons(entity, card), w - BORDER).len() as f32;
        let field = if asks { FIELD.1 + 16.0 } else { 0.0 };
        let keys = if numeric { 24.0 + 4.0 * KEY + 3.0 * KEY_GAP } else { 0.0 };
        BORDER + HEADER + rows * (BUTTON + 8.0) + field + keys + 16.0
    }

    pub(crate) fn alarm_panel(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let key = calendar::key(card);
        let passive = || Actions { tap: none(), hold: none(), ..Default::default() };
        let mut canvas = Canvas::default();

        let state = format::state(store, entity);
        let chip = 34.0 + text_width(&state, 12.25, false) + 16.0;
        let chip_x = area.w - 17.0 - chip;

        let mut y = 1.0 + HEADER;
        for row in rows(store, buttons(entity, card), area.w - BORDER) {
            let width: f32 = row.iter().map(|b| b.1 + 8.0).sum();
            let mut x = (area.w - width) / 2.0;
            for (button, w) in row {
                let place = Rect { x: x + 4.0, y: y + 4.0, w, h: BUTTON };
                let (ink, back) = match button {
                    "disarm" => (self.palette.danger, self.palette.danger_back),
                    _ => (self.palette.accent, self.palette.accent_back),
                };
                canvas.fill(block(place.x, place.y, w, BUTTON, BUTTON / 2.0, BUTTON / 2.0), back);
                canvas.text(label(store, button), place.x + w / 2.0, place.y + BUTTON / 2.0, 14.0, ink, true, Align::Center);
                let command = call(&entity.id, &format!("alarm_{button}"), Value::Null);
                canvas.hit(place, BUTTON / 2.0, Press::Arm { card: key.clone(), command });
                x += w + 8.0;
            }
            y += BUTTON + 8.0;
        }

        let (asks, numeric) = code(store, entity);
        let field = asks.then(|| Rect { x: area.x + (area.w - FIELD.0) / 2.0, y: area.y + y + 8.0, w: FIELD.0, h: FIELD.1 });
        if asks {
            y += FIELD.1 + 16.0;
        }
        let entered = store.codes.get(&key).cloned().unwrap_or_default();
        if numeric {
            let start = canvas.mark();
            self.keypad(&mut canvas, (area.w - 3.0 * KEY - 2.0 * KEY_GAP) / 2.0, y + 12.0, &key, entered.is_empty());
            canvas.keep(start, Rect { x: 0.0, ..area });
        }
        self.canvas(area, canvas, true, 0.0, passive());
        // A title keeps 64 pixels at its right free.
        self.passive(Kind::Title, Rect { x: area.x + 1.0, y: area.y, w: chip_x - 17.0 - 8.0 + 80.0, h: HEADER }, |item| {
            item.primary = format::name(entity, &card["name"]).into();
            item.offset = 22.4;
        });

        // On its own, because it fades in and out while something happens.
        let mut canvas = Canvas::default();
        let color = color::state_color(entity, self.disabled).unwrap_or(0x9e9e9e);
        canvas.fill(block(0.0, 0.0, chip, 32.0, 16.0, 16.0), rgb(color));
        canvas.icon(&format::icon(store, entity, &Value::Null), 8.0 + 9.0, 16.0, 18.0, WHITE);
        canvas.text(&state, 34.0, 15.5, 12.25, WHITE, false, Align::Left);
        canvas.hit(Rect { x: 0.0, y: 0.0, w: chip, h: 32.0 }, 16.0, Press::Details(entity.id.clone()));
        self.canvas(Rect { x: area.x + chip_x, y: area.y + 21.0, w: chip, h: 32.0 }, canvas, false, 0.0, passive());
        if matches!(entity.state.as_str(), "arming" | "pending" | "triggered") {
            self.pulse();
        }

        if let Some(field) = field {
            let actions = Actions { code: Some(key), ..passive() };
            self.push(Kind::Code, field, |item| {
                item.primary = format::text(store, "code").into();
                item.value = entered.into();
                // The keypad is enough for digits.
                item.fixed = numeric;
            }, actions);
        }
    }

    fn keypad(&self, canvas: &mut Canvas, left: f32, top: f32, card: &Rc<str>, empty: bool) {
        let faint = |value: color::Rgb| rgb(value).with_alpha(0.2);
        for (index, digit) in "123456789x0".chars().enumerate() {
            let x = left + (index % 3) as f32 * (KEY + KEY_GAP);
            let y = top + (index / 3) as f32 * (KEY + KEY_GAP);
            let place = Rect { x, y, w: KEY, h: KEY };
            let clear = digit == 'x';
            let back = if clear && !empty { faint(RED) } else { self.palette.disabled.with_alpha(0.2) };
            canvas.fill(block(x, y, KEY, KEY, KEY / 2.0, KEY / 2.0), back);
            let (cx, cy) = (x + KEY / 2.0, y + KEY / 2.0);
            if clear {
                let ink = if empty { rgb(self.disabled) } else { rgb(RED) };
                canvas.icon(&format::glyph("mdi:close"), cx, cy, 24.0, ink);
                if !empty {
                    canvas.hit(place, KEY / 2.0, Press::Digit { card: card.clone(), digit: None });
                }
            } else {
                canvas.text(&digit.to_string(), cx, cy, 24.0, self.palette.text.mix(&self.palette.card, 0.85), true, Align::Center);
                canvas.hit(place, KEY / 2.0, Press::Digit { card: card.clone(), digit: Some(digit) });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Command;
    use serde_json::json;

    fn build(state: &str, attributes: Value, card: Value, options: Value) -> (Vec<String>, f32) {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {"alarm_control_panel.a": {"s": state, "a": attributes}}}));
        store.options.insert("alarm_control_panel.a".into(), options);
        let view = Builder::new(&store, 500.0, true, 1000.0).view(&json!({"cards": [card]}));
        let presses = view.actions.iter().flat_map(|a| &a.presses).map(|p| match p {
            Press::Arm { command: Command::CallService { service, .. }, .. } => service.clone(),
            Press::Digit { digit, .. } => digit.map_or("clear".into(), |d| d.to_string()),
            Press::Details(_) => "details".into(),
            other => format!("{other:?}"),
        });
        (presses.collect(), view.items[0].h)
    }

    #[test]
    fn offers_what_the_state_allows() {
        let card = json!({"type": "alarm-panel", "entity": "alarm_control_panel.a"});
        let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
        let numeric = json!({"code_format": "number", "supported_features": 3});
        let (presses, height) = build("disarmed", numeric.clone(), card.clone(), Value::Null);
        // Without a code there is nothing to clear.
        assert_eq!(presses, [&["alarm_arm_home", "alarm_arm_away"], &keys[..], &["details"]].concat());
        assert_eq!(height, 502.0);
        assert_eq!(build("armed_away", numeric.clone(), card.clone(), Value::Null).0[0], "alarm_disarm");
        // With a default code, nobody has to enter one.
        let default = json!({"alarm_control_panel": {"default_code": "1234"}});
        assert_eq!(build("disarmed", numeric, card, default).0, ["alarm_arm_home", "alarm_arm_away", "details"]);
        // Configured states are shown as they are.
        let card = json!({"type": "alarm-panel", "entity": "alarm_control_panel.a", "states": ["arm_night"]});
        assert_eq!(build("disarmed", json!({"supported_features": 1}), card, Value::Null).0, ["alarm_arm_night", "details"]);
    }
}
