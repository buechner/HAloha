//! The media control card.
//!
//! Sizes, colours and rules follow the Home Assistant frontend (Apache-2.0),
//! see NOTICE.md.

use crate::canvas::{Align, Canvas, block, fit, rgb, text_width, wrap};
use crate::cards::{Actions, BORDER, Builder, supports};
use crate::color;
use crate::dials::{DialSpec, Field};
use crate::features::{Choice, Press, call, texts};
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::{Shown, silent};
use crate::pictures;
use crate::store::{Entity, Store};
use crate::{Kind, Slide};
use serde_json::{Value, json};
use slint::Color;

const PRIMARY: color::Rgb = 0x009ac7;
const ACCENT: color::Rgb = 0xff9800;
/// Height of the state icon in its line.
const TOP: f32 = 24.3;
const LINE: f32 = 22.4;
/// Title with the space below it.
const TITLE: f32 = 24.16;

/// What the card shows, and how high its parts are.
struct Layout {
    name: Vec<String>,
    title: String,
    details: String,
    controls: Vec<(&'static str, &'static str)>,
    narrow: bool,
    progress: bool,
    /// Without anything to play or switch on.
    dead: bool,
    off: bool,
    picture: bool,
}

impl Layout {
    fn top(&self) -> f32 {
        TOP.max(LINE * self.name.len() as f32)
    }
    fn info(&self) -> f32 {
        match (self.title.is_empty(), self.details.is_empty()) {
            (true, true) => 0.0,
            (_, true) | (true, _) => TITLE,
            _ => TITLE + LINE,
        }
    }
    fn button(&self, service: &str) -> (f32, f32) {
        match (matches!(service, "media_play" | "media_pause" | "media_stop"), self.narrow) {
            (true, false) => (56.0, 40.0),
            (true, true) => (50.0, 36.0),
            (false, false) => (44.0, 30.0),
            (false, true) => (40.0, 28.0),
        }
    }
    fn row(&self) -> f32 {
        self.controls.iter().map(|(_, service)| self.button(service).0).fold(0.0, f32::max)
    }
    /// Space above and below the buttons.
    fn margins(&self) -> (f32, f32) {
        match self.controls.is_empty() || !self.picture {
            true => (0.0, 0.0),
            false => (8.0, if self.progress { 8.0 } else { 0.0 }),
        }
    }
    /// Height of everything below the name.
    fn lower(&self) -> f32 {
        if self.dead || self.info() == 0.0 && self.controls.is_empty() {
            return 0.0;
        }
        let (above, below) = self.margins();
        16.0 + self.info() + above + self.row() + below + if self.progress { 8.0 } else { 0.0 }
    }
    fn bottom(&self) -> f32 {
        if self.progress || self.controls.is_empty() { 16.0 } else { 0.0 }
    }
    fn height(&self) -> f32 {
        BORDER + 16.0 + self.top() + self.lower() + self.bottom()
    }
}

/// Icons and services of the buttons.
fn controls(entity: &Entity) -> Vec<(&'static str, &'static str)> {
    let can = |feature: u64| supports(entity, feature);
    let state = entity.state.as_str();
    let assumed = entity.attr("assumed_state") == Some(&Value::Bool(true));
    if state == "unavailable" {
        return vec![];
    }
    if !color::is_active(entity) && !assumed {
        return if can(128) { vec![("mdi:power-standby", "turn_on")] } else { vec![] };
    }
    let is = |states: &[&str]| assumed || states.contains(&state);
    let track = is(&["playing", "paused"]);
    // Stop is only offered where nothing else can end the playback.
    let plays = !assumed && state == "on" && can(16384 | 1)
        || is(&["paused", "idle"]) && can(16384)
        || is(&["playing"]) && can(1);
    [
        (assumed && can(128), "mdi:power-on", "turn_on"),
        (can(256), if assumed { "mdi:power-off" } else { "mdi:power-standby" }, "turn_off"),
        (track && can(16), "mdi:skip-previous", "media_previous_track"),
        (!assumed && state == "on" && can(16384 | 1), "mdi:play-pause", "media_play"),
        (is(&["paused", "idle"]) && can(16384), "mdi:play", "media_play"),
        (is(&["playing"]) && can(1), "mdi:pause", "media_pause"),
        (track && can(4096) && (assumed || !plays), "mdi:stop", "media_stop"),
        (track && can(32), "mdi:skip-next", "media_next_track"),
    ]
    .into_iter()
    .filter(|c| c.0)
    .map(|(_, icon, service)| (icon, service))
    .collect()
}

fn plain(entity: &Entity, key: &str) -> String {
    match entity.attr(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// The artist, series or app.
pub(crate) fn description(entity: &Entity) -> String {
    match entity.attr_str("media_content_type").unwrap_or("") {
        "music" | "image" => plain(entity, "media_artist"),
        "playlist" => Some(plain(entity, "media_playlist")).filter(|p| !p.is_empty()).unwrap_or_else(|| plain(entity, "media_artist")),
        "tvshow" => {
            let mut out = plain(entity, "media_series_title");
            let (season, episode) = (plain(entity, "media_season"), plain(entity, "media_episode"));
            if !season.is_empty() {
                out += &format!(" S{season}");
                if !episode.is_empty() {
                    out += &format!("E{episode}");
                }
            }
            out
        }
        "channel" => plain(entity, "media_channel"),
        _ => plain(entity, "app_name"),
    }
}

/// Players without a title send the address, which may contain a signature.
pub(crate) fn title(entity: &Entity) -> String {
    let title = plain(entity, "media_title");
    let title = title.split_once("?authSig=").filter(|(start, _)| !start.is_empty()).map_or(title.as_str(), |(start, _)| start);
    if title.starts_with("http") { unescape(title.rsplit('/').next().unwrap_or("")) } else { title.to_string() }
}

/// Decodes `%20` and similar.
fn unescape(text: &str) -> String {
    let mut out = vec![];
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail.get(..2).filter(|_| *first == b'%').and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Whether the card shows how far the playback is.
fn has_progress(entity: &Entity) -> bool {
    let known = |key: &str| entity.attr_f64(key).is_some();
    matches!(entity.state.as_str(), "playing" | "paused") && known("media_duration") && known("media_position")
}

/// Seconds that have been played.
fn progress(entity: &Entity, now: f64) -> f64 {
    let position = entity.attr_f64("media_position").unwrap_or(0.0);
    let since = entity.attr_str("media_position_updated_at").and_then(format::parse_time);
    match since {
        Some(at) if entity.state == "playing" => (position + now - at).max(0.0),
        _ => position,
    }
}

thread_local! {
    /// The picture of a note for players without an image. It is white and translucent.
    static NOTE: slint::Image = pictures::decode(include_bytes!("../assets/ha/media-player.png").to_vec(), 62, false, None)
        .map(|p| p.buffer.into_image())
        .unwrap_or_default();
}

/// Buttons that open a window: the feature for each, its icon and its action.
const DIALOGS: [(u64, &str, &str); 2] = [(524_288, "mdi:speaker-multiple", "join"), (131_072, "mdi:play-box-multiple", "browse-media")];

/// What can be chosen for `source` or `sound_mode`.
fn choices(store: &Store, entity: &Entity, key: &str) -> Vec<Choice> {
    let choice = |value: &str| Choice {
        label: format::attribute_value(store, entity, key, value),
        icon: String::new(),
        selected: entity.attr_str(key) == Some(value),
        command: call(&entity.id, &format!("select_{key}"), json!({key: value})),
    };
    texts(entity, &format!("{key}_list")).into_iter().map(choice).collect()
}

impl Builder<'_> {
    /// How many players play together, at the corner of a button that ends at `right`.
    fn members_badge(&mut self, entity: &Entity, right: f32, y: f32) {
        let members = entity.attr("group_members").and_then(Value::as_array).map_or(0, Vec::len);
        if members < 2 {
            return;
        }
        let text = members.to_string();
        let w = (text_width(&text, 10.0, false) + 8.0).max(16.0);
        let mut badge = Canvas::default();
        badge.fill(format!("M 8 0 H {:.1} A 8 8 0 0 1 {:.1} 16 H 8 A 8 8 0 0 1 8 0 Z", w - 8.0, w - 8.0), rgb(ACCENT));
        badge.text(&text, w / 2.0, 8.0, 10.0, rgb(0xffffff), false, Align::Center);
        self.canvas(Rect { x: right - w, y, w, h: 16.0 }, badge, false, 0.0, silent());
    }

    /// The buttons in the window with the details of a player. Returns where they end.
    pub(crate) fn media_buttons(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        const SIZE: f32 = 48.0;
        const ROW: f32 = 320.0;
        if entity.state == "unavailable" {
            return y;
        }
        let dialogs = DIALOGS.iter().rev().filter(|(feature, ..)| supports(entity, *feature));
        let mut shown: Vec<_> = dialogs.map(|(_, icon, dialog)| (*icon, Press::Act(json!({"action": dialog, "entity": entity.id})), *dialog == "join")).collect();
        for (feature, icon, key) in [(2048, "mdi:login-variant", "source"), (65536, "mdi:music-note-eighth", "sound_mode")] {
            let choices = choices(self.context.store, entity, key);
            if supports(entity, feature) && !choices.is_empty() {
                shown.push((icon, Press::Pick(choices), false));
            }
        }
        if shown.is_empty() {
            return y;
        }
        let y = y + 24.0;
        let row = w.min(ROW);
        let part = row / shown.len() as f32;
        for (index, (icon, press, joins)) in shown.into_iter().enumerate() {
            let mut canvas = Canvas::default();
            canvas.fill(block(0.0, 0.0, SIZE, SIZE, SIZE / 2.0, SIZE / 2.0), rgb(if self.dark { 0x202020 } else { 0xf3f3f3 }));
            canvas.icon(&format::glyph(icon), SIZE / 2.0, SIZE / 2.0, 24.0, self.palette.secondary);
            canvas.hit(Rect { x: 0.0, y: 0.0, w: SIZE, h: SIZE }, SIZE / 2.0, press);
            let x = (w - row) / 2.0 + part * (index as f32 + 0.5) - SIZE / 2.0;
            self.canvas(Rect { x, y, w: SIZE, h: SIZE }, canvas, false, 0.0, silent());
            if joins {
                self.members_badge(entity, x + SIZE, y - 2.0);
            }
        }
        y + SIZE + 24.0
    }

    fn media_layout(&self, card: &Value, entity: &Entity, w: f32) -> Layout {
        let state = entity.state.as_str();
        let off = !color::is_active(entity) && !entity.is_missing_value();
        let dead = state == "unavailable" || off && !supports(entity, 128);
        let tiny = w < 300.0;
        let mut controls = controls(entity);
        // Hardly any space, so only what starts something.
        if dead || tiny && !off && !matches!(state, "idle" | "on") {
            controls.clear();
        }
        Layout {
            name: wrap(&format::name(entity, &card["name"]), 14.0, w - BORDER - 64.0),
            title: title(entity),
            details: description(entity),
            controls,
            narrow: w < 350.0 && !tiny,
            progress: w >= 350.0 && has_progress(entity),
            dead,
            off: off || dead,
            picture: self.entity_image(&entity.id).is_some(),
        }
    }

    pub(crate) fn media_height(&self, card: &Value, w: f32) -> f32 {
        self.entity(&card["entity"]).map_or(crate::cards::ROW, |entity| self.media_layout(card, entity, w).height())
    }

    pub(crate) fn media_control(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let layout = self.media_layout(card, entity, area.w);

        // The picture is a square at the right end that fades into the colour.
        let shown = self.entity_image(&entity.id).map(|(key, source)| Shown { key, source, colors: true, ..Default::default() });
        let mut colors = None;
        let mut image = None;
        if let Some(shown) = &shown {
            let ratio = store.pictures.get(&shown.key).and_then(|p| p.image.as_ref()).map(|i| i.size());
            let cover = ratio.map_or(1.0, |s| (s.width as f32 / s.height.max(1) as f32).max(1.0));
            self.want(shown, area.h * cover);
            colors = store.pictures.get(&shown.key).and_then(|p| p.colors);
            image = store.picture(&shown.key, "");
        }
        let mut back = colors.map_or(PRIMARY, |c| c.back);
        let ink = rgb(colors.map_or(0xffffff, |c| c.ink));
        if layout.off {
            let [r, g, b] = [16, 8, 0].map(|s| f64::from((back >> s) & 0xff));
            back = (0.2126 * r + 0.7152 * g + 0.0722 * b).round() as u32 * 0x01_0101;
            image = None;
        }
        let photo = image.is_some();
        let note = !layout.dead && (layout.off || shown.is_none());
        let frame = self.frame;
        self.passive(Kind::Media, area, |item| {
            crate::picture_cards::round_like(frame, item, area);
            item.color = rgb(back);
            item.tail = area.h;
            item.fit = if photo { 1 } else if note { 2 } else { 0 };
            if let Some(image) = image {
                item.picture = image;
            } else if note {
                item.picture = NOTE.with(Clone::clone);
            }
        });

        let left = 17.0;
        let room = area.w - 2.0 * left;
        let mut canvas = Canvas::default();
        let top = left + layout.top() / 2.0;
        canvas.icon(&format::icon(store, entity, &Value::Null), left + 12.0, top, 24.0, ink);
        for (i, line) in layout.name.iter().enumerate() {
            let middle = top + LINE * (i as f32 - (layout.name.len() - 1) as f32 / 2.0);
            canvas.text(line, left + 32.0, middle, 14.0, ink, false, Align::Left);
        }
        let mut y = area.h - 1.0 - layout.bottom() - layout.lower() + 16.0;
        if layout.lower() > 0.0 {
            let (first, second) = if layout.title.is_empty() { (&layout.details, "") } else { (&layout.title, layout.details.as_str()) };
            canvas.text(&fit(first, 16.8, false, room), left, y + 10.08, 16.8, ink, false, Align::Left);
            canvas.text(&fit(second, 14.0, false, room), left, y + TITLE + LINE / 2.0, 14.0, ink, false, Align::Left);
        }
        self.canvas(area, canvas, false, 0.0, silent());

        let info = Actions { entity: Some(entity.id.clone()), tap: json!({"action": "more-info"}), ..silent() };
        self.media_button(Rect { x: area.x + area.w - 53.0, y: area.y + 5.0, w: 48.0, h: 48.0 }, "mdi:dots-vertical", 24.0, ink, info);
        if layout.lower() == 0.0 {
            return;
        }
        y += layout.info();
        if !layout.controls.is_empty() {
            let (above, below) = layout.margins();
            let middle = area.y + y + above + layout.row() / 2.0;
            let mut x = area.x + left - 12.0;
            let outer = self.steady.replace(area);
            for (icon, service) in &layout.controls {
                let (size, glyph) = layout.button(service);
                let call = json!({
                    "action": "perform-action", "perform_action": format!("media_player.{service}"), "data": {"entity_id": entity.id},
                });
                let place = Rect { x, y: middle - size / 2.0, w: size, h: size };
                self.media_button(place, icon, glyph, ink, Actions { tap: call, ..silent() });
                x += size;
            }
            let (size, _) = layout.button("");
            let mut x = area.x + area.w - left - if layout.picture { 8.0 } else { 0.0 };
            for (feature, icon, dialog) in DIALOGS {
                if !supports(entity, feature) {
                    continue;
                }
                x -= size;
                let place = Rect { x, y: middle - size / 2.0, w: size, h: size };
                self.media_button(place, icon, 24.0, ink, Actions { tap: json!({"action": dialog, "entity": entity.id}), ..silent() });
                if dialog == "join" {
                    self.members_badge(entity, x + size, place.y);
                }
            }
            self.steady = outer;
            y += above + layout.row() + below;
        }
        if layout.progress {
            let duration = entity.attr_f64("media_duration").unwrap_or(0.0);
            let slide = Slide {
                mode: 4,
                max: duration as f32,
                step: 1.0,
                target: 1,
                has_value: true,
                value: progress(entity, self.now).clamp(0.0, duration.max(0.0)).floor() as f32,
                disabled: !supports(entity, 2),
                color: if colors.is_some() { ink } else { rgb(ACCENT) },
                track: Color::from_argb_u8(128, 200, 200, 200),
                ..Default::default()
            };
            let actions = Actions {
                entity: Some(entity.id.clone()),
                dial: Some(DialSpec { entity: entity.id.clone(), field: Field::Seek, min: 0.0, max: duration, step: 1.0 }),
                ..silent()
            };
            self.ticking |= entity.state == "playing";
            self.push(Kind::Slide, Rect { x: area.x + left, y: area.y + y, w: room, h: 8.0 }, |item| item.slide = slide, actions);
        }
    }

    fn media_button(&mut self, area: Rect, icon: &str, size: f32, ink: Color, actions: Actions) {
        self.push(Kind::IconButton, area, |item| {
            item.icon = format::glyph(icon).into();
            item.icon_size = size;
            item.color = ink;
        }, actions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u64 = 1 | 2 | 16 | 32 | 128 | 256 | 4096 | 16384;

    fn player(state: &str, more: Value) -> Entity {
        let mut entity = Entity { id: "media_player.a".into(), state: state.into(), ..Default::default() };
        entity.attributes = more.as_object().cloned().unwrap_or_default();
        entity.attributes.entry("supported_features").or_insert(ALL.into());
        entity
    }

    #[test]
    fn chooses_source_and_sound_mode_in_the_details() {
        let store = Store::new("en");
        let show = |state: &str, more: Value| {
            let mut ui = Builder::new(&store, 352.0, true, 0.0);
            let end = ui.media_buttons(&player(state, more), 100.0, 352.0);
            let view = ui.finish(end);
            let menus: Vec<Vec<Choice>> = view.actions.iter().flat_map(|a| &a.presses).filter_map(|p| if let Press::Pick(c) = p { Some(c.clone()) } else { None }).collect();
            (view.items.len(), end, menus)
        };
        let lists = json!({
            "supported_features": 2048 | 65536 | 131_072, "source": "Radio", "source_list": ["TV", "Radio"], "sound_mode": "Movie", "sound_mode_list": ["Music", "Movie"],
        });
        let (buttons, end, menus) = show("playing", lists.clone());
        assert_eq!((buttons, end), (3, 196.0));
        let named: Vec<Vec<_>> = menus.iter().map(|m| m.iter().map(|c| (c.label.as_str(), c.selected)).collect()).collect();
        assert_eq!(named, [[("TV", false), ("Radio", true)], [("Music", false), ("Movie", true)]]);
        assert_eq!(menus[0][0].command, call("media_player.a", "select_source", json!({"source": "TV"})));
        assert_eq!(menus[1][0].command, call("media_player.a", "select_sound_mode", json!({"sound_mode": "Music"})));
        // Without a list, there is nothing to choose, and without the player neither.
        assert_eq!(show("playing", json!({"supported_features": 2048 | 65536})).0, 0);
        assert_eq!(show("unavailable", lists), (0, 100.0, vec![]));
    }

    #[test]
    fn offers_what_the_state_allows() {
        let services = |state: &str, more: Value| controls(&player(state, more)).into_iter().map(|c| c.1).collect::<Vec<_>>();
        assert_eq!(services("off", json!({})), ["turn_on"]);
        assert_eq!(services("playing", json!({})), ["turn_off", "media_previous_track", "media_pause", "media_next_track"]);
        assert_eq!(services("idle", json!({})), ["turn_off", "media_play"]);
        // Without pause, stop is the only way to end it.
        assert_eq!(services("playing", json!({"supported_features": 4096})), ["media_stop"]);
        assert_eq!(services("on", json!({"assumed_state": true})).len(), 7);
        assert!(services("unavailable", json!({})).is_empty());
    }

    #[test]
    fn describes_what_is_playing() {
        let show = json!({"media_content_type": "tvshow", "media_series_title": "House", "media_season": "1", "media_episode": 2});
        assert_eq!(description(&player("playing", show)), "House S1E2");
        assert_eq!(description(&player("playing", json!({"app_name": "Radio"}))), "Radio");
        assert_eq!(title(&player("playing", json!({"media_title": "http://a/b/My%20song.mp3?authSig=secret"}))), "My song.mp3");
        assert_eq!(title(&player("playing", json!({"media_title": "100% %zz ü"}))), "100% %zz ü");
    }

    #[test]
    fn progress_continues_while_playing() {
        let times = json!({"media_position": 10, "media_position_updated_at": "1970-01-01T00:01:40+00:00", "media_duration": 60});
        assert_eq!(progress(&player("playing", times.clone()), 105.0), 15.0);
        assert_eq!(progress(&player("paused", times.clone()), 105.0), 10.0);
        // The clock of the server may be ahead.
        assert_eq!(progress(&player("playing", times), 50.0), 0.0);
    }

    #[test]
    fn has_the_height_of_the_original() {
        let height = |w: f32, state: &str, more: Value| {
            let mut store = Store::new("en");
            store.entities.insert("media_player.a".into(), player(state, more));
            let card = json!({"entity": "media_player.a", "name": "Player"});
            (Builder::new(&store, w, true, 0.0).media_height(&card, w) * 10.0).round() / 10.0
        };
        let song = json!({
            "media_title": "Song", "media_artist": "Band", "media_content_type": "music",
            "media_duration": 60, "media_position": 5, "entity_picture": "/a.jpg",
        });
        assert_eq!(height(384.0, "paused", song.clone()), 200.9);
        assert_eq!(height(310.0, "paused", song.clone()), 162.9);
        assert_eq!(height(151.0, "paused", song), 120.9);
        assert_eq!(height(384.0, "off", json!({})), 102.3);
        assert_eq!(height(384.0, "idle", json!({})), 114.3);
        assert_eq!(height(384.0, "unavailable", json!({})), 58.3);
    }
}
