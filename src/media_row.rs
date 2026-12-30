//! Media players in the entities card: power and playback, and a second line
//! with the volume.
//!
//! Sizes and rules follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::cards::{Actions, Builder, LINE, supports};
use crate::color;
use crate::dials::{DialSpec, Field};
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::store::Entity;
use crate::Kind;
use serde_json::{Value, json};

const BUTTON: f32 = 48.0;
/// The browser leaves a space between the buttons for power and playback.
const SPACE: f32 = 3.5;
/// The least width of the slider, and the margin at both of its sides.
const SLIDER: f32 = 80.0;
const MARGIN: f32 = 8.0;

type Control = (&'static str, &'static str);

/// What a row shows, and where.
pub(crate) struct MediaRow {
    /// Beside the name.
    pub top: Vec<Control>,
    playback: Vec<Control>,
    /// Whether the player is muted, if that can be changed.
    muted: Option<bool>,
    slider: bool,
    steps: bool,
    /// The playback has a line of its own.
    wrapped: bool,
    pub first: f32,
    second: f32,
}

pub(crate) fn width(controls: &[Control]) -> f32 {
    let count = controls.len() as f32;
    if controls.is_empty() { 0.0 } else { count * BUTTON + (count - 1.0) * SPACE }
}

/// The action of a button.
fn perform(id: &str, service: &str, mut data: Value) -> Value {
    data["entity_id"] = id.into();
    json!({"action": "perform-action", "perform_action": format!("media_player.{service}"), "data": data})
}

impl MediaRow {
    pub fn new(entity: &Entity, w: f32) -> Self {
        let can = |feature: u64| supports(entity, feature);
        let state = entity.state.as_str();
        let assumed = entity.attr("assumed_state") == Some(&Value::Bool(true));
        let active = color::is_active(entity);
        let (narrow, very_narrow) = (w < 300.0, w < 225.0);
        let (set, step) = (can(4), can(1024));
        let playing = state == "playing";
        let main = match state {
            "on" => (can(16384) || can(1)).then_some(("mdi:play-pause", "media_play")),
            "playing" if can(1) => Some(("mdi:pause", "media_pause")),
            "playing" if can(4096) => Some(("mdi:stop", "media_stop")),
            "paused" | "idle" if can(16384) => Some(("mdi:play", "media_play")),
            _ => None,
        };
        let playback: Vec<Control> = [
            (!narrow && (playing || assumed) && can(16)).then_some(("mdi:skip-previous", "media_previous_track")),
            main.filter(|_| !assumed),
            (assumed && can(16384)).then_some(("mdi:play", "media_play")),
            (assumed && can(1)).then_some(("mdi:pause", "media_pause")),
            (assumed && can(4096) && !set).then_some(("mdi:stop", "media_stop")),
            ((playing || assumed && !set) && can(32)).then_some(("mdi:skip-next", "media_next_track")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let volume = (set || step) && active;
        let beside = !set && !step && (active || assumed || !can(128) || state == "unavailable");
        let mut top = vec![];
        if can(128) && (!active || assumed) && state != "unavailable" {
            top.push((if assumed { "mdi:power-on" } else { "mdi:power-standby" }, "turn_on"));
        }
        let playback = if beside {
            top.extend(playback);
            vec![]
        } else if volume {
            playback
        } else {
            vec![]
        };
        if can(256) && (active || assumed) {
            top.push((if assumed { "mdi:power-off" } else { "mdi:power-standby" }, "turn_off"));
        }
        let muted = (volume && can(8)).then(|| entity.attr("is_volume_muted") == Some(&Value::Bool(true)));
        let slider = volume && set && !very_narrow;
        let steps = volume && !set && !very_narrow;
        let least = if muted.is_some() { BUTTON } else { 0.0 }
            + if slider { SLIDER + 2.0 * MARGIN } else { 0.0 }
            + if steps { 2.0 * BUTTON } else { 0.0 };
        let wrapped = least > 0.0 && !playback.is_empty() && least + width(&playback) > w;
        let second = if muted.is_some() || steps || !playback.is_empty() && !wrapped {
            BUTTON
        } else if slider {
            // Only as high as its track, with a margin.
            6.0
        } else {
            0.0
        };
        Self { first: if top.is_empty() { 2.0 * LINE } else { BUTTON }, top, playback, muted, slider, steps, wrapped, second }
    }

    pub fn height(&self) -> f32 {
        self.first + self.second + if self.wrapped { BUTTON } else { 0.0 }
    }
}

impl Builder<'_> {
    /// The buttons and the volume of a row, whose name is already there.
    pub(crate) fn media_row(&mut self, entity: &Entity, row: &MediaRow, area: Rect) {
        let id = entity.id.as_str();
        // The name gives way, but then the buttons reach beyond the card.
        let left = (area.w - width(&row.top)).max(crate::cards::ROW_ICON + crate::cards::ROW_PADDING);
        self.media_row_buttons(id, &row.top, left, Rect { h: row.first, ..area });
        if row.second == 0.0 {
            return;
        }
        let line = Rect { y: area.y + row.first, h: row.second, ..area };
        let mut x = 0.0;
        if let Some(muted) = row.muted {
            let icon = if muted { "mdi:volume-off" } else { "mdi:volume-high" };
            self.media_row_button(icon, perform(id, "volume_mute", json!({"is_volume_muted": !muted})), x, line);
            x += BUTTON;
        }
        let playback = width(&row.playback);
        if row.steps {
            for (icon, service) in [("mdi:volume-minus", "volume_down"), ("mdi:volume-plus", "volume_up")] {
                self.media_row_button(icon, perform(id, service, json!({})), x, line);
                x += BUTTON;
            }
        }
        if row.slider {
            let end = area.w - if row.wrapped { 0.0 } else { playback };
            // Fingers need more room than the track has.
            let place = Rect { x: area.x + x + MARGIN, y: line.y + line.h / 2.0 - 16.0, w: end - x - 2.0 * MARGIN, h: 32.0 };
            let dial = DialSpec { entity: id.to_string(), field: Field::Volume, min: 0.0, max: 100.0, step: 1.0 };
            self.push(Kind::Row, place, |item| {
                item.slider_w = place.w;
                item.slider_most = 100.0;
                item.slider_value = Field::Volume.read(entity, 1).unwrap_or(-1.0) as f32;
                item.slider_step = 1.0;
            }, Actions { entity: Some(id.to_string()), dial: Some(dial), ..silent() });
        }
        let line = if row.wrapped { Rect { y: line.y + row.second, h: BUTTON, ..line } } else { line };
        self.media_row_buttons(id, &row.playback, (area.w - playback).max(0.0), line);
    }

    fn media_row_buttons(&mut self, id: &str, controls: &[Control], left: f32, line: Rect) {
        let group = Rect { x: line.x + left, w: width(controls), ..line };
        self.still(group, |ui| {
            for (index, (icon, service)) in controls.iter().enumerate() {
                let x = left + index as f32 * (BUTTON + SPACE);
                // The card cuts off what does not fit.
                if x + BUTTON / 2.0 < line.w {
                    ui.media_row_button(icon, perform(id, service, json!({})), x, line);
                }
            }
        });
    }

    fn media_row_button(&mut self, icon: &str, tap: Value, x: f32, line: Rect) {
        let place = Rect { x: line.x + x, y: line.y + (line.h - BUTTON) / 2.0, w: BUTTON, h: BUTTON };
        let color = self.palette.text;
        self.push(Kind::IconButton, place, |item| {
            item.icon = crate::format::glyph(icon).into();
            item.color = color;
        }, Actions { tap, ..silent() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    const ALL: u64 = 1 | 4 | 8 | 16 | 32 | 128 | 256 | 1024 | 4096 | 16384;

    fn row(state: &str, features: u64, more: Value, w: f32) -> MediaRow {
        let mut entity = Entity { id: "media_player.a".into(), state: state.into(), ..Default::default() };
        entity.attributes = more.as_object().cloned().unwrap_or_default();
        entity.attributes.insert("supported_features".into(), features.into());
        MediaRow::new(&entity, w)
    }

    fn names(controls: &[Control]) -> Vec<&'static str> {
        controls.iter().map(|c| c.1).collect()
    }

    #[test]
    fn offers_what_the_player_can_do() {
        let playing = row("playing", ALL, json!({}), 600.0);
        assert_eq!(names(&playing.top), ["turn_off"]);
        assert_eq!(names(&playing.playback), ["media_previous_track", "media_pause", "media_next_track"]);
        assert!(playing.slider && !playing.steps && playing.muted == Some(false));
        assert_eq!(names(&row("paused", ALL, json!({}), 600.0).playback), ["media_play"]);
        // Without a volume, everything is in one line.
        let plain = row("playing", ALL & !(4 | 1024), json!({}), 600.0);
        assert_eq!(names(&plain.top), ["media_previous_track", "media_pause", "media_next_track", "turn_off"]);
        assert_eq!(plain.height(), 48.0);
        // An uncertain state offers all.
        let unsure = row("off", ALL & !(4 | 1024), json!({"assumed_state": true}), 600.0);
        assert_eq!(unsure.top.len(), 7);
        let off = row("off", ALL, json!({}), 600.0);
        assert_eq!((names(&off.top), off.height()), (vec!["turn_on"], 48.0));
        assert_eq!(row("unavailable", ALL, json!({}), 600.0).height(), 44.8);
    }

    /// Sizes measured in the original frontend.
    #[test]
    fn narrow_rows_wrap() {
        let height = |state, features, more, w| row(state, features, more, w).height();
        let assumed = || json!({"assumed_state": true});
        assert_eq!(height("playing", ALL, json!({}), 279.5), 96.0);
        assert_eq!(height("playing", ALL, assumed(), 602.0), 96.0);
        assert_eq!(height("playing", ALL, assumed(), 279.5), 144.0);
        assert_eq!(height("playing", ALL, assumed(), 215.0), 96.0);
        assert_eq!(height("idle", 4, json!({}), 460.0), 50.8);
        assert_eq!(height("idle", 4, json!({}), 215.0), 44.8);
    }

    #[test]
    fn shows_the_volume_below_the_name() {
        let mut store = Store::new("en");
        let attributes = json!({"supported_features": ALL, "volume_level": 0.4, "media_content_type": "music", "media_artist": "Someone"});
        store.apply_states(&json!({"a": {"media_player.a": {"s": "playing", "a": attributes}, "light.a": {"s": "on", "a": {}}}}));
        let config = json!({"cards": [{"type": "entities", "entities": ["media_player.a", "light.a"]}]});
        let view = Builder::new(&store, 400.0, true, 0.0).view(&config);
        let rows: Vec<_> = view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Row).collect();
        assert_eq!((rows[0].0.secondary.as_str(), rows[0].0.value.as_str()), ("Someone", ""));
        assert_eq!((rows[1].0.slider_value, rows[1].1.dial.as_ref().unwrap().field), (40.0, Field::Volume));
        assert!(!rows[1].0.tappable);
        assert!((rows[2].0.y - rows[0].0.y - 104.0).abs() < 0.01);
        let buttons = view.items.iter().filter(|i| i.kind == Kind::IconButton && i.tappable);
        assert_eq!(buttons.count(), 5);
    }
}
