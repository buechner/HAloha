//! What the window with the details shows below the state of an entity that is neither a value with a
//! history nor a device with controls of its own: automations, counters, groups, updates and others.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::attributes;
use crate::canvas::{Align, Canvas, Face, block, fit, rgb, styled_width, text_width};
use crate::cards::{Actions, Builder, IN_WINDOW, as_config, supports, tile_height};
use crate::color;
use crate::day_picker::number;
use crate::features::{Choice, Press, call, supported, texts};
use crate::format;
use crate::grid::Rect;
use crate::markdown::AS_WRITTEN;
use crate::picture_cards::{Shown, silent};
use crate::script_fields::{self, Filled};
use crate::store::{Entity, Feed, Store, domain};
use serde_json::{Value, json};
use slint::Color;

const FONT: f32 = 14.0;
const LINE: f32 = 16.0;
const GAP: f32 = 8.0;
/// From the row with the state to what is below it.
const BELOW: f32 = 84.0;
const PADDING: f32 = 24.0;
const MEMBER: f32 = 40.0;
/// Small buttons, and those at the end of the window.
const SMALL: f32 = 32.0;
const LARGE: f32 = 40.0;
const FIELD: f32 = 56.0;
const DURATION: f32 = 191.0;
const PICTURE: f32 = 200.0;
/// The buttons for other durations of a timer.
const PILL: f32 = 72.0;
const HIGH: f32 = 36.0;
const APART: f32 = 40.0;
const WIDEST: f32 = 384.0;
/// The filled buttons.
const BRAND: color::Rgb = 0x009ac7;

const INSTALL: u64 = 1;
const SPECIFIC_VERSION: u64 = 2;
const PROGRESS: u64 = 4;
const BACKUP: u64 = 8;
const RELEASE_NOTES: u64 = 16;
const ACTIVITY: u64 = 4;

/// What has been changed in the open window, but not sent yet.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Typed {
    /// Hours, minutes and seconds for a timer.
    pub duration: Option<[String; 3]>,
    /// Whether there is a backup before an update.
    pub backup: Option<bool>,
    /// The fields of a script.
    pub fields: Filled,
    /// What the controls of a group belong to, as it was last known.
    pub stand_in: Option<Entity>,
    /// The entity whose window this is.
    pub owner: Option<String>,
}

impl Typed {
    /// `text` begins with the part that has been changed.
    pub fn set_duration(&mut self, timer: &Entity, text: &str) {
        let mut parts = self.duration.take().unwrap_or_else(|| duration(timer));
        if let Some(index) = text.chars().next().and_then(|part| "hms".find(part)) {
            parts[index] = text[1..].to_string();
        }
        self.duration = Some(parts);
    }
}

/// How long a timer is set to run.
fn duration(timer: &Entity) -> [String; 3] {
    let mut parts = timer.attr_str("duration").unwrap_or("0:00:00").split(':').map(|part| part.split('.').next().unwrap_or("0"));
    let mut next = || parts.next().map_or(0, number);
    [next().to_string(), format!("{:02}", next()), format!("{:02}", next())]
}

/// The entities of a group, or those that a scene changes.
pub(crate) fn members(entity: &Entity) -> Vec<&str> {
    let list = ["group_entities", "entity_id"].iter().find_map(|key| entity.attr(key)?.as_array());
    list.into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The domain that all entities of a group have.
pub(crate) fn common_domain(group: &Entity) -> Option<&str> {
    let members = members(group);
    let first = domain(members.first()?);
    members.iter().all(|id| domain(id) == first).then_some(first)
}

/// Whether the state is in the first row of the window instead of its middle.
pub(crate) fn has_row(entity: &Entity) -> bool {
    match entity.domain() {
        "automation" | "calendar" | "counter" | "image" | "person" | "remote" | "scene" | "sun" | "timer_list" | "update" => true,
        "group" => !common_domain(entity).is_some_and(|domain| {
            matches!(
                domain,
                "alarm_control_panel" | "climate" | "conversation" | "cover" | "fan" | "humidifier" | "input_boolean" | "lawn_mower" | "light"
                    | "lock" | "media_player" | "script" | "siren" | "switch" | "timer" | "vacuum" | "valve" | "water_heater" | "weather"
            )
        }),
        _ => false,
    }
}

/// Whether the picture is all that the window has.
pub(crate) fn only_picture(entity: &Entity) -> bool {
    entity.domain() == "camera"
}

/// The state and its time as the window shows them, if they are not the usual ones.
pub(crate) fn headline(store: &Store, entity: &Entity, now: f64) -> Option<(String, String)> {
    if entity.domain() != "script" {
        return None;
    }
    let current = entity.attr_f64("current").unwrap_or(0.0);
    let state = if current > 1.0 && entity.attr_str("mode") == Some("parallel") {
        format::text(store, "script.parallel").replace("{active}", &current.to_string())
    } else {
        format::text(store, if current > 0.0 { "script.running" } else { "script.idle" }).into()
    };
    Some((state, last_triggered(store, entity, now)))
}

fn last_triggered(store: &Store, entity: &Entity, now: f64) -> String {
    let at = entity.attr_str("last_triggered").and_then(format::parse_time);
    at.map_or_else(|| format::text(store, "never").into(), |at| format::relative_time(store, at, now))
}

/// A text that something happens at.
struct Button {
    text: &'static str,
    press: Press,
    enabled: bool,
}

impl Button {
    fn width(&self, h: f32) -> f32 {
        styled_width(self.text, FONT, Face::Medium) + if h > SMALL { 32.0 } else { 24.0 }
    }
}

/// Whether an update is on its way.
fn installs(entity: &Entity) -> bool {
    entity.attr("in_progress").is_some_and(|p| *p != Value::Bool(false))
}

/// Who installs an update, if it is part of the system: Home Assistant itself, or an app.
fn managed(store: &Store, entity: &Entity) -> Option<&'static str> {
    store.registry.get(&entity.id).filter(|r| r.platform == "hassio")?;
    match entity.attr_str("title").unwrap_or("") {
        "Home Assistant Core" | "Home Assistant Operating System" => Some("core"),
        "Home Assistant Supervisor" => None,
        _ => Some("app"),
    }
}

impl Builder<'_> {
    /// What is below the row of an entity. Returns the height of the window.
    pub(crate) fn below_row(&mut self, entity: &Entity, w: f32) -> f32 {
        let end = match entity.domain() {
            "automation" => self.automation(entity, w),
            "calendar" => self.upcoming(entity, w),
            "counter" => self.counter(entity, w),
            "group" => self.member_rows(entity, BELOW, w),
            "image" => self.whole_picture(entity, BELOW, w),
            "remote" => self.activities(entity, w),
            "sun" => self.sun(entity, w),
            "timer_list" => self.timer_window(entity, BELOW, w),
            "update" => return self.update(entity, w),
            _ => self.member_tiles(entity, BELOW, w),
        };
        end + PADDING
    }

    /// What is below the controls of an entity whose state is in the middle. Returns where it ends.
    pub(crate) fn below_controls(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        match entity.domain() {
            "group" => self.member_rows(entity, y, w) + PADDING / 2.0,
            "script" => self.run_script(entity, y, w),
            "timer" => self.timer(entity, y, w),
            "media_player" => self.media_buttons(entity, y, w),
            _ => {
                let end = self.member_tiles(entity, y, w);
                if end > y { end + PADDING / 2.0 } else { y }
            }
        }
    }

    // ----- Parts -----

    fn line_across(&self, canvas: &mut Canvas, y: f32, w: f32) {
        canvas.fill(format!("M 0 {y:.1} H {w:.1} v 1 H 0 Z"), self.palette.divider);
    }

    /// A name at the left and its value at the right.
    fn pair(&self, canvas: &mut Canvas, middle: f32, w: f32, name: &str, value: &str) {
        let used = canvas.text(&fit(value, FONT, false, w * 0.6), w, middle, FONT, self.palette.text, false, Align::Right);
        canvas.text(&fit(name, FONT, false, w - used - GAP), 0.0, middle, FONT, self.palette.text, false, Align::Left);
    }

    /// Texts in the middle that something happens at, in several lines if there is no room.
    fn small_buttons(&mut self, buttons: Vec<Button>, y: f32, w: f32, gap: f32) -> f32 {
        let widths: Vec<f32> = buttons.iter().map(|b| b.width(SMALL)).collect();
        let mut lines: Vec<(f32, usize)> = vec![];
        for width in &widths {
            // A little more than the room is still inside of the window.
            match lines.last_mut() {
                Some((used, count)) if *used + gap + width <= w + 16.0 => (*used, *count) = (*used + gap + width, *count + 1),
                _ => lines.push((*width, 1)),
            }
        }
        let mut canvas = Canvas::default();
        let mut buttons = buttons.into_iter().zip(widths);
        // Drawings are cut off at their edge.
        let edge = 8.0;
        let mut top = 0.0;
        for (used, count) in lines {
            let mut x = edge + (w - used) / 2.0;
            for (button, width) in buttons.by_ref().take(count) {
                self.text_button(&mut canvas, button, Rect { x, y: top, w: width, h: SMALL }, false);
                x += width + gap;
            }
            top += SMALL + GAP;
        }
        let h = (top - GAP).max(0.0);
        self.canvas(Rect { x: -edge, y, w: w + 2.0 * edge, h }, canvas, false, 0.0, silent());
        y + h
    }

    fn text_button(&self, canvas: &mut Canvas, button: Button, area: Rect, filled: bool) {
        let palette = self.palette;
        let round = area.h / 2.0;
        let ink = match (filled, button.enabled) {
            (true, true) => Color::from_rgb_u8(255, 255, 255),
            (false, true) => palette.accent,
            (_, false) => palette.disabled,
        };
        if filled {
            let back = if button.enabled { rgb(BRAND) } else { palette.disabled.with_alpha(0.25) };
            canvas.fill(block(area.x, area.y, area.w, area.h, round, round), back);
        }
        canvas.text(button.text, area.x + area.w / 2.0, area.y + round, FONT, ink, true, Align::Center);
        if button.enabled {
            canvas.hit(area, round, button.press);
        }
    }

    // ----- Kinds of entities -----

    fn automation(&mut self, entity: &Entity, w: f32) -> f32 {
        let store = self.context.store;
        let mut canvas = Canvas::default();
        self.line_across(&mut canvas, LINE, w);
        let name = format!("{}:", format::text(store, "last_triggered"));
        self.pair(&mut canvas, 41.0, w, &name, &last_triggered(store, entity, self.now));
        self.canvas(Rect { x: 0.0, y: BELOW, w, h: 49.0 }, canvas, false, 0.0, silent());
        let run = Button {
            text: format::text(store, "automation.trigger"),
            press: Press::Call(call(&entity.id, "trigger", json!({"skip_condition": true}))),
            enabled: entity.state != "unavailable",
        };
        self.small_buttons(vec![run], BELOW + 57.0, w, 0.0) + GAP
    }

    fn counter(&mut self, entity: &Entity, w: f32) -> f32 {
        let store = self.context.store;
        let gone = entity.state == "unavailable";
        let at = |limit: &str| entity.attr_f64(limit).is_some_and(|limit| entity.state.parse() == Ok(limit));
        let button = |text: &'static str, service: &str, enabled: bool| Button {
            text: format::text(store, text),
            press: Press::Call(call(&entity.id, service, Value::Null)),
            enabled: enabled && !gone,
        };
        let buttons = vec![
            button("counter.increment", "increment", !at("maximum")),
            button("counter.decrement", "decrement", !at("minimum")),
            button("counter.reset", "reset", true),
        ];
        self.small_buttons(buttons, BELOW + GAP, w, 0.0) + GAP
    }

    fn sun(&mut self, entity: &Entity, w: f32) -> f32 {
        let store = self.context.store;
        let mut canvas = Canvas::default();
        self.line_across(&mut canvas, LINE, w);
        let mut middle = 41.0;
        let mut turns: Vec<(f64, &'static str)> = [("next_rising", "sun.rising"), ("next_setting", "sun.setting")]
            .into_iter()
            .filter_map(|(key, name)| Some((entity.attr_str(key).and_then(format::parse_time)?, name)))
            .collect();
        turns.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (at, name) in turns {
            let when = format::due_time(store, at, self.now);
            let when = when.chars().take(1).flat_map(char::to_lowercase).chain(when.chars().skip(1)).collect::<String>();
            let time = chrono::DateTime::from_timestamp(at as i64, 0).map(|t| format::time(store, &t.with_timezone(&crate::zones::Local)));
            self.pair(&mut canvas, middle, w, &format!("{} {when}", format::text(store, name)), &time.unwrap_or_default());
            middle += LINE;
        }
        for (key, name) in [("elevation", "sun.elevation"), ("azimuth", "sun.azimuth")] {
            let value = entity.attr(key).map(|v| attributes::value(store, entity, key, v).concat()).unwrap_or_default();
            self.pair(&mut canvas, middle, w, format::text(store, name), &value);
            middle += LINE;
        }
        let h = middle - LINE / 2.0;
        self.canvas(Rect { x: 0.0, y: BELOW, w, h }, canvas, false, 0.0, silent());
        BELOW + h
    }

    /// What a remote control is used for.
    fn activities(&mut self, entity: &Entity, w: f32) -> f32 {
        if !supports(entity, ACTIVITY) {
            return BELOW;
        }
        let store = self.context.store;
        let current = entity.attr_str("current_activity").unwrap_or("");
        let label = |activity: &str| format::attribute_value(store, entity, "activity", activity);
        let choices: Vec<Choice> = texts(entity, "activity_list")
            .into_iter()
            .map(|activity| Choice {
                label: label(activity),
                icon: String::new(),
                selected: activity == current,
                command: call(&entity.id, "turn_on", json!({"activity": activity})),
            })
            .collect();
        let gone = entity.state == "unavailable" || choices.is_empty();
        let press = if gone { Press::Nothing } else { Press::Menu(choices) };
        self.push(Kind::Choice, Rect { x: 0.0, y: BELOW, w, h: FIELD }, |item| {
            item.primary = format::text(store, "remote.activity").into();
            item.value = if current.is_empty() { String::new() } else { label(current) }.into();
            item.disabled = gone;
        }, Actions { press: Some(press), ..silent() });
        BELOW + FIELD
    }

    /// The events of the next seven days.
    fn upcoming(&mut self, entity: &Entity, w: f32) -> f32 {
        let store = self.context.store;
        let mut canvas = Canvas::default();
        canvas.text(format::text(store, "calendar.upcoming"), 0.0, 16.0, 20.0, self.palette.text, true, Align::Left);
        self.canvas(Rect { x: 0.0, y: BELOW, w, h: 32.0 }, canvas, false, 0.0, silent());
        let y = BELOW + 40.0;
        y + self.next_days(&entity.id, Rect { x: 0.0, y, w, h: 0.0 })
    }

    /// The picture of an image or a camera, in its own size if there is room.
    pub(crate) fn whole_picture(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let Some((key, source)) = self.entity_image(&entity.id) else { return y };
        let camera = entity.domain() == "camera";
        let (natural, ratio) = self.image_size(&key).unwrap_or((w, PICTURE / w));
        let wide = if camera { w } else { w.min(natural.max(1.0)) };
        let place = Rect { x: (w - wide) / 2.0, y, w: wide, h: wide * ratio };
        let shown = if camera { self.camera(&entity.id, true) } else { Some(Shown { key, source, ..Default::default() }) };
        self.image(shown, place, 0, false, 0.0, 1.0, silent());
        y + place.h
    }

    // ----- Members -----

    /// Asks for the states of the members, which need not be in the dashboard.
    fn ask_for_members(&mut self, entity: &Entity) -> Vec<Entity> {
        let ids = members(entity);
        if ids.is_empty() {
            return vec![];
        }
        self.feeds.push(Feed::Members { entities: ids.iter().map(ToString::to_string).collect() });
        ids.into_iter().filter_map(|id| self.context.store.get(id)).cloned().collect()
    }

    /// The members of a group that is not from an integration.
    fn member_rows(&mut self, entity: &Entity, mut y: f32, w: f32) -> f32 {
        for member in self.ask_for_members(entity) {
            let row = as_config(&json!({
                "entity": member.id, IN_WINDOW: true, "tap_action": {"action": "none"}, "hold_action": {"action": "none"},
            }));
            let first = self.items.len();
            self.row(&Value::Null, &row, Rect { x: 0.0, y: y + GAP, w, h: MEMBER }, true);
            if let Some(item) = self.items.get_mut(first) {
                item.vertical = true;
            }
            y += GAP + MEMBER;
        }
        y
    }

    /// Other members have tiles.
    fn member_tiles(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let mut end = y;
        for member in self.ask_for_members(entity) {
            let feature = ["cover-position", "light-brightness"].into_iter().find(|f| supported(&member, f) == Some(true));
            let features: Vec<Value> = feature.into_iter().map(|f| json!({"type": f})).collect();
            let card = json!({"type": "tile", "entity": member.id, "state_content": ["state"], "features": features, "features_position": "inline"});
            let h = tile_height(&card, false);
            end += if end == y { LINE } else { GAP };
            self.place(&card, Rect { x: 0.0, y: end, w, h });
            end += h;
        }
        end
    }

    // ----- Scripts and timers -----

    fn run_script(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        let current = entity.attr_f64("current").unwrap_or(0.0);
        let mode = entity.attr_str("mode").unwrap_or("");
        let mut y = y;
        if mode == "queued" && current > 1.0 {
            let mut canvas = Canvas::default();
            let text = format::text(store, "script.queued").replace("{queued}", &(current - 1.0).to_string());
            canvas.text(&text, w / 2.0, 10.5, FONT, self.palette.secondary, false, Align::Center);
            self.canvas(Rect { x: 0.0, y, w, h: 21.0 }, canvas, false, 0.0, silent());
            y += 21.0 + LINE;
        }
        let several = matches!(mode, "queued" | "parallel") && current > 1.0;
        y = self.script_fields(entity, y, w);
        let object = script_fields::service(store, &entity.id);
        // A new run also has to work while another one goes on, unlike with `turn_on`.
        let run = crate::client::Command::CallService { domain: "script".into(), service: object.into(), data: script_fields::data(store), target: None };
        let buttons = [
            ("mdi:stop", if several { "cancel_all" } else { "cancel" }, call(&entity.id, "turn_off", Value::Null), current > 0.0),
            ("mdi:play", "run", run, entity.state != "unavailable" && script_fields::ready(store, entity)),
        ];
        let wide = (w - 12.0) / 2.0;
        for (index, (icon, text, command, enabled)) in buttons.into_iter().enumerate() {
            let ink = if enabled { self.palette.text } else { self.palette.disabled };
            let text = fit(format::text(store, text), FONT, true, wide - 40.0);
            let used = 24.0 + text_width(&text, FONT, true);
            let x = (wide - used) / 2.0;
            let mut labels = Canvas::default();
            labels.icon(&format::glyph(icon), x + 10.0, 20.0, 20.0, ink);
            labels.text(&text, x + 24.0, 20.0, FONT, ink, true, Align::Left);
            let place = Rect { x: index as f32 * (wide + 12.0), y, w: wide, h: LARGE };
            self.press(place, self.track(), ink, "", 0.0, labels, enabled.then_some(Press::Call(command)), None);
        }
        y + LARGE
    }

    fn timer(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        let parts = store.typed.duration.clone().unwrap_or_else(|| duration(entity));
        let [hours, minutes, seconds] = parts.each_ref().map(|part| number(part));
        let place = Rect { x: (w - DURATION) / 2.0, y, w: DURATION, h: FIELD };
        let [h, m, s] = parts;
        self.push(Kind::Time, place, |item| {
            item.key = entity.id.as_str().into();
            (item.value, item.secondary, item.primary) = (h.into(), m.into(), s.into());
            item.vertical = true;
        }, Actions { entity: Some(entity.id.clone()), ..silent() });
        let start = json!({"duration": {"hours": hours, "minutes": minutes, "seconds": seconds}});
        let button = |text: &'static str, service: &str, more: Value| Button {
            text: format::text(store, text),
            press: Press::Call(call(&entity.id, service, more)),
            enabled: true,
        };
        let ends = || [button("cancel", "cancel", Value::Null), button("timer.finish", "finish", Value::Null)];
        let buttons: Vec<Button> = match entity.state.as_str() {
            "idle" => vec![button("timer.start", "start", start)],
            "active" => [button("timer.set", "start", start), button("timer.pause", "pause", Value::Null)].into_iter().chain(ends()).collect(),
            "paused" => [button("timer.set", "start", start), button("timer.start", "start", Value::Null)].into_iter().chain(ends()).collect(),
            _ => vec![],
        };
        let end = self.small_buttons(buttons, y + FIELD + PADDING, w, GAP);
        self.presets(entity, end, w)
    }

    /// Buttons that start a timer with other durations.
    fn presets(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        self.feeds.push(Feed::Entry { entity: entity.id.clone() });
        let mut presets: Vec<i64> = vec![];
        for preset in store.options.get(&entity.id).and_then(|o| o["timer"]["presets"].as_array()).into_iter().flatten() {
            let seconds = preset.as_f64().or_else(|| preset.as_str()?.trim().parse().ok()).unwrap_or(0.0) as i64;
            if seconds > 0 && !presets.contains(&seconds) {
                presets.push(seconds);
            }
        }
        if presets.is_empty() {
            return y;
        }
        let enabled = entity.state != "unavailable";
        let label = |seconds: i64| if seconds < 60 { format::numbered(store, "unit.second", seconds) } else { format::clock(seconds as f64) };
        let pills: Vec<(i64, String, f32)> = presets.into_iter().map(|p| (p, label(p))).map(|(p, l)| (p, l.clone(), PILL.max(text_width(&l, FONT, true) + LINE))).collect();
        let mut lines: Vec<(f32, Vec<(i64, String, f32)>)> = vec![];
        for pill in pills {
            match lines.last_mut() {
                Some((used, line)) if *used + APART + pill.2 <= w.min(WIDEST) => {
                    *used += APART + pill.2;
                    line.push(pill);
                }
                _ => lines.push((pill.2, vec![pill])),
            }
        }
        let ink = if enabled { self.palette.text } else { self.palette.disabled };
        let mut y = y + PADDING;
        for (used, line) in lines {
            let mut x = (w - used) / 2.0;
            for (seconds, text, wide) in line {
                let mut labels = Canvas::default();
                labels.text(&text, wide / 2.0, HIGH / 2.0, FONT, ink, true, Align::Center);
                let start = Press::Call(call(&entity.id, "start", json!({"duration": seconds})));
                self.press(Rect { x, y, w: wide, h: HIGH }, self.track(), ink, "", 0.0, labels, enabled.then_some(start), None);
                if let Some(pill) = self.items.last_mut() {
                    pill.offset = HIGH / 2.0;
                }
                x += wide + APART;
            }
            y += HIGH + LINE;
        }
        y - LINE
    }

    // ----- Updates -----

    fn update(&mut self, entity: &Entity, w: f32) -> f32 {
        if entity.is_missing_value() {
            return BELOW + PADDING;
        }
        let store = self.context.store;
        let palette = self.palette;
        let mut y = BELOW;
        if installs(entity) {
            let share = entity.attr_f64("update_percentage").filter(|_| supports(entity, PROGRESS)).map(|p| (p / 100.0).clamp(0.0, 1.0) as f32);
            let mut canvas = Canvas::default();
            canvas.fill(block(0.0, 0.0, w, 12.0, 6.0, 6.0), rgb(if self.dark { 0x363636 } else { 0xcccccc }));
            if let Some(share) = share.filter(|s| *s > 0.0) {
                canvas.fill(block(0.0, 0.0, (w * share).max(12.0), 12.0, 6.0, 6.0), rgb(BRAND));
            }
            self.canvas(Rect { x: 0.0, y, w, h: 12.0 }, canvas, false, 0.0, silent());
            if share.is_none() {
                let mut canvas = Canvas::default();
                canvas.fill(block(0.0, 0.0, w, 12.0, 6.0, 6.0), rgb(BRAND));
                self.canvas(Rect { x: 0.0, y, w, h: 12.0 }, canvas, false, 0.0, silent());
                self.last_pulse();
            }
            y += 12.0;
        }
        let mut canvas = Canvas::default();
        let title = entity.attr_str("title").unwrap_or("");
        canvas.styled(&crate::canvas::fit_styled(title, 16.38, Face::Bold, w), 0.0, 26.0, 16.38, palette.text, Face::Bold);
        // Without a title its line stays empty.
        let mut middle = if title.is_empty() { 40.8 } else { 59.8 };
        for key in ["installed_version", "latest_version"] {
            let value = entity.attr_str(key).unwrap_or_else(|| format::text(store, "unavailable"));
            self.pair(&mut canvas, middle, w, &attributes::label(store, entity, key), value);
            middle += LINE;
        }
        if let Some(url) = entity.attr_str("release_url").filter(|url| url.starts_with("http")) {
            let ink = rgb(color::PRIMARY);
            let text = format::text(store, "update.announcement");
            let used = canvas.text(text, 0.0, middle, FONT, ink, false, Align::Left);
            canvas.fill(format!("M 0 {0:.1} h {used:.1} v 1 h -{used:.1} Z", middle + 6.5), ink);
            let address = format!("{}: {url}", format::text(store, "no_websites"));
            canvas.hit(Rect { x: 0.0, y: middle - 12.0, w: used, h: 24.0 }, 4.0, Press::Tell(address));
            middle += LINE;
        }
        let h = middle - LINE / 2.0;
        self.canvas(Rect { x: 0.0, y, w, h }, canvas, false, 0.0, silent());
        y = self.release_notes(entity, y + h, w);
        self.update_foot(entity, y + LINE, w)
    }

    /// What is new, from Home Assistant or in short from the entity.
    fn release_notes(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let asks = supports(entity, RELEASE_NOTES);
        let known = asks.then(|| {
            let feed = Feed::ReleaseNotes { entity: entity.id.clone() };
            self.feeds.push(feed);
            self.context.store.notes.get(&entity.id).cloned()
        });
        let text = match &known {
            Some(None) => return y,
            Some(Some(text)) if !text.is_empty() => text.as_str(),
            // Only administrators get the whole text.
            _ => entity.attr_str("release_summary").unwrap_or(""),
        };
        if text.trim().is_empty() {
            return y;
        }
        let mut canvas = Canvas::default();
        self.line_across(&mut canvas, 0.0, w);
        self.canvas(Rect { x: 0.0, y: y + LINE, w, h: 1.0 }, canvas, false, 0.0, silent());
        let card = json!({"type": "markdown", "content": text, "text_only": true, AS_WRITTEN: true});
        // The card has some room around its text.
        let outer = w + 8.0;
        let h = self.markdown_height(&card, outer);
        self.markdown(&card, Rect { x: -4.0, y: y + 31.0, w: outer, h });
        y + 31.0 + h - 2.0
    }

    /// The buttons at the lower edge, which stay there while the text scrolls. Returns the height of the window.
    fn update_foot(&mut self, entity: &Entity, y: f32, w: f32) -> f32 {
        let store = self.context.store;
        let first = self.items.len();
        let installs = installs(entity);
        let backs_up = supports(entity, BACKUP);
        let managed = managed(store, entity).filter(|_| backs_up);
        // Whether there should be one is a setting of the system.
        let usual = match managed {
            Some(who) => {
                self.feeds.push(Feed::BackupSettings);
                store.backups.map(|(core, app)| if who == "core" { core } else { app })
            }
            None => Some(false),
        };
        let backup = store.typed.backup.or(usual);
        let app = managed == Some("app");
        let row = match (backs_up, app) {
            (false, _) => 0.0,
            (true, false) => 48.0,
            (true, true) => 56.0,
        };
        let h = 1.0 + row + LINE + LARGE + LINE;
        let mut canvas = Canvas::default();
        let (outer, round) = (w + 2.0 * PADDING, PADDING);
        canvas.fill(
            format!("M 0 0 H {outer:.1} V {:.1} A {round} {round} 0 0 1 {:.1} {h:.1} H {round} A {round} {round} 0 0 1 0 {:.1} Z", h - round, outer - round, h - round),
            self.palette.card,
        );
        self.line_across(&mut canvas, 0.0, outer);
        // The text behind it does not get its taps.
        canvas.hit(Rect { x: 0.0, y: 0.0, w: outer, h }, -1.0, Press::Nothing);
        if backs_up {
            let middle = 1.0 + row / 2.0;
            let text = |key: &'static str| format::text(store, key);
            let title = if app { "update.keep_backup" } else { "update.backup" };
            let lift = if app { 9.0 } else { 0.0 };
            canvas.text(&fit(text(title), FONT, false, w - 64.0), PADDING, middle - lift, FONT, self.palette.text, false, Align::Left);
            if app {
                let version = entity.attr_str("installed_version").unwrap_or("");
                let line = text("update.restore").replace("{version}", version);
                canvas.text(&fit(&line, 12.0, false, w - 64.0), PADDING, middle + 9.0, 12.0, self.palette.secondary, false, Align::Left);
            }
        }
        let mut x = outer - LINE;
        let skipped = entity.attr_str("skipped_version");
        let is_skipped = skipped.is_some() && skipped == entity.attr_str("latest_version");
        let off = entity.state == "off";
        let top = 1.0 + row + LINE;
        if supports(entity, INSTALL) {
            let mut data = json!({});
            if backup == Some(true) && backs_up {
                data["backup"] = true.into();
            }
            if let Some(version) = entity.attr_str("latest_version").filter(|_| supports(entity, SPECIFIC_VERSION)) {
                data["version"] = version.into();
            }
            let button = Button {
                text: format::text(store, "update.install"),
                press: Press::Call(call(&entity.id, "install", data)),
                // Before the setting is known, there could be an update without a backup.
                enabled: !installs && (!off || is_skipped) && backup.is_some(),
            };
            let wide = button.width(LARGE);
            x -= wide;
            if installs {
                canvas.fill(block(x, top, wide, LARGE, LARGE / 2.0, LARGE / 2.0), rgb(BRAND));
                canvas.icon(&format::glyph("mdi:loading"), x + wide / 2.0, top + LARGE / 2.0, 20.0, Color::from_rgb_u8(255, 255, 255));
            } else {
                self.text_button(&mut canvas, button, Rect { x, y: top, w: wide, h: LARGE }, true);
            }
            x -= GAP;
        }
        let skip = if off && skipped.is_some_and(|v| !v.is_empty()) {
            Button { text: format::text(store, "update.clear"), press: Press::Call(call(&entity.id, "clear_skipped", Value::Null)), enabled: true }
        } else {
            let press = if entity.attr("auto_update") == Some(&Value::Bool(true)) {
                Press::Note(format::text(store, "update.automatic"))
            } else {
                Press::Call(call(&entity.id, "skip", Value::Null))
            };
            Button { text: format::text(store, "update.skip"), press, enabled: !(off || is_skipped || installs) }
        };
        let wide = skip.width(LARGE);
        self.text_button(&mut canvas, skip, Rect { x: x - wide, y: top, w: wide, h: LARGE }, false);
        self.canvas(Rect { x: -PADDING, y, w: outer, h }, canvas, false, 0.0, silent());
        if let Some(on) = backup.filter(|_| backs_up) {
            let place = Rect { x: w - 48.0, y: y + 1.0 + (row - 24.0) / 2.0, w: 48.0, h: 24.0 };
            let press = if installs { Press::Nothing } else { Press::Backup(!on) };
            self.push(Kind::Switch, place, |item| {
                item.toggle = if on { 2 } else { 1 };
                item.vertical = true;
                item.disabled = installs;
            }, Actions { press: Some(press), ..silent() });
        }
        for item in &mut self.items[first..] {
            item.pinned = true;
        }
        y + h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar;
    use crate::cards::View;
    use crate::client::Command;
    use crate::details::Page;
    use crate::store::Registry;
    use slint::Model;

    fn store(id: &str, state: &str, attributes: Value) -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {id: {"s": state, "a": attributes, "lc": 900.0}}}));
        store
    }

    fn show(store: &Store, id: &str) -> View {
        let view = Builder::new(store, 532.0, true, 1000.0).details(store.get(id).unwrap(), Page::Main);
        assert_eq!(view.items.len() + view.above.len(), view.actions.len());
        assert!(view.items.iter().all(|i| i.y >= 0.0 && i.y + i.h <= view.height + 0.1), "{id}");
        view
    }

    fn texts(view: &View) -> Vec<String> {
        view.items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
    }

    /// Services with their data, without the entity.
    fn sent(view: &View) -> Vec<(String, Value)> {
        let presses = view.actions.iter().flat_map(|a| a.presses.iter().chain(&a.press));
        let calls = presses.filter_map(|press| match press {
            Press::Call(Command::CallService { service, data, .. }) => {
                let mut data = data.clone();
                data.as_object_mut().unwrap().remove("entity_id");
                Some((service.clone(), data))
            }
            _ => None,
        });
        calls.collect()
    }

    fn services(view: &View) -> Vec<String> {
        sent(view).into_iter().map(|s| s.0).collect()
    }

    #[test]
    fn begins_with_the_state() {
        for (id, height) in [("person.a", 108.0), ("scene.a", 108.0), ("remote.a", 108.0), ("automation.a", 205.0), ("counter.a", 156.0)] {
            let store = store(id, "on", json!({}));
            let view = show(&store, id);
            assert_eq!((view.items[0].kind, view.height), (Kind::Row, height), "{id}");
            assert_eq!(view.items[0].secondary, "2 minutes ago");
            assert!(view.feeds.is_empty());
        }
    }

    #[test]
    fn automations_can_be_triggered() {
        let shown = |state: &str, attributes: Value| {
            let store = store("automation.a", state, attributes);
            let view = show(&store, "automation.a");
            (texts(&view), sent(&view))
        };
        let (texts, calls) = shown("on", json!({"last_triggered": "1970-01-01T00:10:00+00:00"}));
        assert_eq!(texts, ["7 minutes ago", "Last triggered:", "Run actions"]);
        assert_eq!(calls, [("trigger".to_string(), json!({"skip_condition": true}))]);
        let (texts, calls) = shown("unavailable", json!({"last_triggered": null}));
        assert_eq!((texts[0].as_str(), calls.len()), ("Never", 0));
    }

    #[test]
    fn counters_stop_at_their_limits() {
        let shown = |state: &str| {
            let store = store("counter.a", state, json!({"minimum": 0, "maximum": 5}));
            services(&show(&store, "counter.a"))
        };
        assert_eq!(shown("3"), ["increment", "decrement", "reset"]);
        assert_eq!(shown("5"), ["decrement", "reset"]);
        assert_eq!(shown("0"), ["increment", "reset"]);
        assert!(shown("unavailable").is_empty());
    }

    #[test]
    fn the_sun_shows_what_comes_next_first() {
        let store = store("sun.sun", "above_horizon", json!({
            "next_rising": "1970-01-01T12:00:00+00:00", "next_setting": "1970-01-01T03:00:00+00:00", "elevation": 12.5, "azimuth": 90,
        }));
        let texts = texts(&show(&store, "sun.sun"));
        let names: Vec<&str> = texts.iter().skip(1).step_by(2).map(String::as_str).collect();
        assert_eq!(names, ["Setting in 3 hours", "Rising in 12 hours", "Elevation", "Azimuth"]);
        assert_eq!((texts[4].as_str(), texts[6].as_str()), ("12.5°", "90°"));
    }

    #[test]
    fn groups_show_their_members() {
        let mut store = store("group.a", "on", json!({"entity_id": ["light.a", "sensor.b", "light.gone"]}));
        store.apply_states(&json!({"a": {"light.a": {"s": "on", "a": {}}, "sensor.b": {"s": "7", "a": {}}}}));
        let view = show(&store, "group.a");
        let rows: Vec<_> = view.items.iter().map(|i| (i.kind, i.y, i.value.to_string())).collect();
        assert_eq!(rows[1..], [(Kind::Row, 92.0, String::new()), (Kind::Row, 140.0, "7".into())]);
        assert_eq!(view.feeds, [Feed::Members { entities: ["light.a", "sensor.b", "light.gone"].map(String::from).to_vec() }]);
        // A group of lights is switched in the middle of the window.
        let entity = |ids: &[&str]| Entity { id: "group.a".into(), attributes: json!({"entity_id": ids}).as_object().unwrap().clone(), ..Default::default() };
        assert!(!has_row(&entity(&["light.a", "light.b"])));
        assert!(has_row(&entity(&["light.a", "switch.b"])) && has_row(&entity(&["person.a"])) && has_row(&entity(&[])));
    }

    #[test]
    fn scenes_show_what_they_change() {
        let mut store = store("scene.a", "unknown", json!({"entity_id": ["light.a"]}));
        store.apply_states(&json!({"a": {"light.a": {"s": "on", "a": {"brightness": 128, "supported_color_modes": ["brightness"]}}}}));
        let view = show(&store, "scene.a");
        assert_eq!((view.items[0].button.as_str(), view.height), ("Activate", 180.0));
        assert!(view.items.iter().any(|i| i.kind == Kind::Tile) && view.items.iter().any(|i| i.kind == Kind::Slide));
    }

    #[test]
    fn remotes_choose_an_activity() {
        let attributes = json!({"supported_features": 4, "activity_list": ["TV", "Music"], "current_activity": "TV"});
        let store = store("remote.a", "on", attributes);
        let view = show(&store, "remote.a");
        assert_eq!((view.items[1].kind, view.items[1].value.as_str()), (Kind::Choice, "TV"));
        let Some(Press::Menu(choices)) = &view.actions[1].press else { panic!() };
        assert_eq!(choices[1].command, call("remote.a", "turn_on", json!({"activity": "Music"})));
    }

    #[test]
    fn scripts_can_be_run_and_stopped() {
        let shown = |attributes: Value| {
            let store = store("script.a", "on", attributes);
            let view = show(&store, "script.a");
            (headline(&store, store.get("script.a").unwrap(), 1000.0).unwrap().0, texts(&view).concat(), services(&view))
        };
        let (state, _, calls) = shown(json!({"current": 0, "mode": "single"}));
        assert_eq!((state.as_str(), calls), ("Idle", vec!["a".to_string()]));
        let (state, texts, calls) = shown(json!({"current": 3, "mode": "queued"}));
        assert_eq!((state.as_str(), calls), ("Running…", vec!["turn_off".to_string(), "a".into()]));
        assert!(texts.starts_with("2 queued") && texts.contains("Cancel all"), "{texts}");
        assert_eq!(shown(json!({"current": 2, "mode": "parallel"})).0, "2 running…");
    }

    #[test]
    fn timers_start_with_what_is_typed() {
        let mut store = store("timer.a", "idle", json!({"duration": "0:05:00"}));
        let start = |store: &Store| sent(&show(store, "timer.a"));
        assert_eq!(start(&store), [("start".to_string(), json!({"duration": {"hours": 0, "minutes": 5, "seconds": 0}}))]);
        let timer = store.get("timer.a").unwrap().clone();
        for text in ["h1", "m", "s30"] {
            store.typed.set_duration(&timer, text);
        }
        assert_eq!(start(&store)[0].1, json!({"duration": {"hours": 1, "minutes": 0, "seconds": 30}}));
        let services = |state: &str| {
            let store = self::store("timer.a", state, json!({"duration": "0:05:00"}));
            self::services(&show(&store, "timer.a"))
        };
        assert_eq!(services("active"), ["start", "pause", "cancel", "finish"]);
        assert_eq!(services("paused"), ["start", "start", "cancel", "finish"]);
    }

    #[test]
    fn timers_have_buttons_for_other_durations() {
        let mut store = store("timer.a", "idle", json!({"duration": "0:05:00"}));
        let feed = Feed::Entry { entity: "timer.a".into() };
        assert!(show(&store, "timer.a").feeds.contains(&feed));
        assert_eq!(sent(&show(&store, "timer.a")).len(), 1);
        store.apply_feed(feed, &json!({"timer.a": {"options": {"timer": {"presets": [30, 300.7, 3723, 300, 0]}}}}), 0.0);
        let view = show(&store, "timer.a");
        let durations: Vec<Value> = sent(&view).into_iter().skip(1).map(|(service, data)| {
            assert_eq!(service, "start");
            data["duration"].clone()
        }).collect();
        assert_eq!(durations, [json!(30), json!(300), json!(3723)]);
        let labels = texts(&view).join(" ");
        assert!(["30 seconds", "5:00", "1:02:03"].iter().all(|l| labels.contains(l)), "{labels}");
    }

    fn update(state: &str, more: Value) -> Store {
        let mut attributes = json!({"title": "Router", "installed_version": "1", "latest_version": "2", "supported_features": 1});
        attributes.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        store("update.a", state, attributes)
    }

    #[test]
    fn updates_can_be_installed_or_skipped() {
        let calls = |state: &str, more: Value| sent(&show(&update(state, more), "update.a"));
        let named = |calls: Vec<(String, Value)>| calls.into_iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(calls("on", json!({})), [("install".to_string(), json!({})), ("skip".into(), json!({}))]);
        assert_eq!(calls("on", json!({"supported_features": 3}))[0].1, json!({"version": "2"}));
        assert_eq!(named(calls("on", json!({"supported_features": 0}))), ["skip"]);
        assert_eq!(named(calls("on", json!({"auto_update": true}))), ["install"], "tells why it cannot be skipped");
        assert_eq!(named(calls("off", json!({"skipped_version": "2"}))), ["install", "clear_skipped"]);
        assert!(calls("off", json!({"latest_version": "1"})).is_empty());
        assert!(calls("on", json!({"in_progress": true})).is_empty());
        assert_eq!(show(&update("unavailable", json!({})), "update.a").items.len(), 1);
    }

    #[test]
    fn backups_follow_the_settings_of_the_system() {
        let mut store = update("on", json!({"supported_features": 9}));
        let install = |store: &Store| sent(&show(store, "update.a")).into_iter().find(|c| c.0 == "install").map(|c| c.1);
        assert_eq!(install(&store), Some(json!({})));
        store.typed.backup = Some(true);
        assert_eq!(install(&store), Some(json!({"backup": true})));
        // An app of the system waits until the setting is known.
        store.typed.backup = None;
        store.registry.insert("update.a".into(), Registry { platform: "hassio".into(), ..Default::default() });
        assert_eq!(install(&store), None);
        assert!(show(&store, "update.a").feeds.contains(&Feed::BackupSettings));
        store.apply_feed(Feed::BackupSettings, &json!({"core_backup_before_update": false, "add_on_backup_before_update": true}), 0.0);
        assert_eq!(install(&store), Some(json!({"backup": true})));
        store.typed.backup = Some(false);
        assert_eq!(install(&store), Some(json!({})));
    }

    #[test]
    fn updates_tell_what_is_new() {
        let mut store = update("on", json!({"supported_features": 17, "release_summary": "Short"}));
        let feed = Feed::ReleaseNotes { entity: "update.a".into() };
        let view = show(&store, "update.a");
        assert_eq!(view.feeds, [feed.clone()]);
        assert!(!texts(&view).contains(&"Short".into()), "the whole text is on its way");
        // It is not a template, whatever is in it.
        store.apply_feed(feed.clone(), &json!({"release_notes": "Use {{ now() }}", "messages": [{"severity": "warning", "message": "Careful"}]}), 0.0);
        let shown = texts(&show(&store, "update.a")).concat();
        assert!(shown.contains("Careful") && shown.contains("{{ now() }}"), "{shown}");
        // Without the permission there is the short text.
        store.apply_feed(feed, &Value::Null, 0.0);
        assert!(texts(&show(&store, "update.a")).contains(&"Short".into()));
    }

    #[test]
    fn the_buttons_of_an_update_stay_at_the_lower_edge() {
        let view = show(&update("on", json!({"supported_features": 9})), "update.a");
        let pinned: Vec<_> = view.items.iter().filter(|i| i.pinned).map(|i| (i.kind, i.y + i.h)).collect();
        assert_eq!(pinned[0], (Kind::Canvas, view.height));
        assert_eq!((pinned.len(), pinned[1].0), (2, Kind::Switch));
        assert!(view.items.iter().rev().take(2).all(|i| i.pinned), "they are in front of the text");
    }

    #[test]
    fn calendars_list_the_next_days() {
        let mut store = store("calendar.a", "off", json!({}));
        let view = show(&store, "calendar.a");
        let [feed] = &view.feeds[..] else { panic!("{:?}", view.feeds) };
        assert!(!texts(&view).contains(&"No events in the next 7 days".into()), "not known yet");
        store.apply_feed(feed.clone(), &json!({"events": []}), 0.0);
        assert!(texts(&show(&store, "calendar.a")).contains(&"No events in the next 7 days".into()));
        let today = calendar::today(1000.0);
        let days: Vec<Value> = [0, 1, 3].iter().map(|n| {
            let day = today + chrono::Days::new(*n);
            json!({"summary": "Walk", "start": day.to_string(), "end": (day + chrono::Days::new(1)).to_string()})
        }).collect();
        store.apply_feed(feed.clone(), &json!({"events": days}), 0.0);
        let texts = texts(&show(&store, "calendar.a"));
        let third = format::weekday_and_day(&store, today + chrono::Days::new(3));
        assert!(["Today", "Tomorrow", &third].iter().all(|t| texts.contains(&t.to_string())), "{texts:?}");
    }
}
