//! Cards of Mushroom: entity, light, the older template card, and title.
//! They share a round icon with two lines beside or below it, and controls.

use crate::canvas::{Canvas, Face, block, rgb, styled_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, Builder, flag, none, or};
use crate::color::{self, Rgb};
use crate::dials::{self, Field};
use crate::features::{self, Press, Spot};
use crate::grid::Rect;
use crate::letters;
use crate::picture_cards::{COVER, Shown};
use crate::store::{Entity, Feed};
use crate::{css, format};
use serde_json::{Value, json};
use slint::{Color, ModelRc, VecModel};

pub(crate) struct EntityCard;
pub(crate) struct Light;
pub(crate) struct LegacyTemplate;
pub(crate) struct Title;

pub(crate) const PAD: f32 = 10.0;
const ICON: f32 = 36.0;
const CONTROL: f32 = 42.0;
const EDGE: f32 = 12.0;
pub(crate) const BLUE: Rgb = 0x2196f3;
pub(crate) const RED: Rgb = 0xf44336;
pub(crate) const ORANGE: Rgb = 0xff9800;
pub(crate) const WHITE: Color = Color::from_rgb_u8(255, 255, 255);

pub(crate) fn text<'v>(card: &'v Value, key: &str) -> &'v str {
    card[key].as_str().unwrap_or("")
}

pub(crate) fn action(name: &str) -> Value {
    json!({"action": name})
}

/// What a tap and a long press do. Without an entity there is no default.
pub(crate) fn taps(card: &Value, tap: &str) -> Actions {
    let entity = card["entity"].as_str().map(str::to_string);
    let default = |name: &str| if entity.is_some() { action(name) } else { none() };
    Actions {
        tap: or(&card["tap_action"], default(tap)),
        hold: or(&card["hold_action"], default("more-info")),
        double: card["double_tap_action"].clone(),
        icon_tap: none(),
        icon_hold: none(),
        entity,
        ..Default::default()
    }
}

// ----- Templates -----

fn is_template(text: &str) -> bool {
    text.contains("{{") || text.contains("{%")
}

/// The template of a setting, if it has one.
fn template(card: &Value, key: &str) -> Option<Feed> {
    let content = card[key].as_str().filter(|text| is_template(text))?;
    let mut variables = json!({"config": card});
    for name in ["entity", "area"] {
        if !card[name].is_null() {
            variables[name] = card[name].clone();
        }
    }
    let card = json!({"content": content, "entity_id": card["entity_id"], "variables": variables});
    Some(Feed::Template { card: card.to_string() })
}

pub(crate) fn templates(card: &Value, keys: &[&str]) -> Vec<Feed> {
    keys.iter().filter_map(|key| template(card, key)).collect()
}

// ----- Colours -----

/// A name, `#rrggbb`, or red, green and blue as numbers.
pub(crate) fn paint(name: &str, disabled: Rgb) -> Option<Rgb> {
    color::named(name, disabled).or_else(|| {
        let mut parts = name.split(',').map(|part| part.trim().parse::<u8>().ok());
        let color = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then(|| color.iter().fold(0, |all, part| all << 8 | u32::from(*part)))
    })
}

pub(crate) fn is_active(entity: &Entity) -> bool {
    let state = entity.state.as_str();
    match entity.domain() {
        "button" | "input_button" | "scene" => state != "unavailable",
        _ if matches!(state, "unavailable" | "unknown" | "off") => false,
        "cover" | "valve" => !matches!(state, "closed" | "closing"),
        "device_tracker" | "person" => state != "not_home",
        "media_player" => state != "standby",
        "vacuum" => !matches!(state, "idle" | "docked" | "paused"),
        "plant" => state == "problem",
        _ => true,
    }
}

/// The picture for `weather-sunny` and similar.
pub(crate) fn weather(state: &str) -> Option<&'static str> {
    const KNOWN: [&str; 14] = [
        "clear-night", "cloudy", "fog", "hail", "lightning", "lightning-rainy", "partlycloudy", "pouring", "rainy", "snowy",
        "snowy-rainy", "sunny", "windy", "windy-variant",
    ];
    // The original always shows this one with the moon.
    KNOWN.into_iter().find(|name| *name == state).map(|name| if name == "partlycloudy" { "partlycloudy-night" } else { name })
}

// ----- Text -----

pub(crate) fn spaced(text: &str, size: f32, face: Face, spacing: f32) -> f32 {
    styled_width(text, size, face) + text.chars().count() as f32 * spacing
}

fn shorten(text: &str, size: f32, face: Face, spacing: f32, width: f32) -> String {
    let mut short: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if spaced(&short, size, face, spacing) <= width {
        return short;
    }
    while spaced(&short, size, face, spacing) + spaced("…", size, face, spacing) > width && letters::shorten(&mut short) {}
    format!("{}…", short.trim_end())
}

/// Lines of a text that keeps its own line breaks.
fn lines(text: &str, size: f32, face: Face, spacing: f32, width: f32) -> Vec<String> {
    let mut out = vec![];
    for part in text.trim_end_matches('\n').split('\n') {
        if letters::foreign(part) {
            out.extend(letters::wrap(part, width, |line| spaced(line, size, face, spacing)));
            continue;
        }
        let mut line = String::new();
        for word in part.split_whitespace() {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && spaced(&longer, size, face, spacing) > width {
                out.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        out.push(line);
    }
    out
}

// ----- Icon and text -----

#[derive(Default)]
pub(crate) enum Symbol {
    #[default]
    None,
    Glyph(String),
    Weather(&'static str),
    /// Key and address.
    Picture(String, String),
}

impl Symbol {
    /// From the settings `picture` and `icon`.
    pub fn new(picture: &str, icon: &str) -> Self {
        match icon.strip_prefix("weather-").and_then(weather) {
            _ if !picture.is_empty() => Self::Picture(picture.into(), picture.into()),
            Some(name) => Self::Weather(name),
            None if icon.is_empty() => Self::None,
            None => Self::Glyph(format::glyph(icon)),
        }
    }
}

pub(crate) enum Mark {
    Glyph(String, Color),
    Text(String, Color),
}

/// Heights of the two lines. Those of Home Assistant's tiles differ a little.
pub(crate) struct Lines {
    pub name: f32,
    pub detail: f32,
    pub lift: f32,
    /// Space at the sides of centred text.
    pub side: f32,
}

const MUSHROOM: Lines = Lines { name: 20.0, detail: 16.0, lift: 0.0, side: PAD };

pub(crate) struct Head {
    pub symbol: Symbol,
    pub ink: Color,
    /// Circle behind the icon.
    pub circle: Color,
    pub mark: Option<Mark>,
    pub name: String,
    pub detail: String,
    pub multiline: bool,
    pub vertical: bool,
    /// Whether the text has a fixed height, as in vertical tiles of a section.
    pub pinned: bool,
    pub lines: Lines,
    /// Whether the icon fades in and out.
    pub pulse: bool,
}

impl Head {
    fn new(vertical: bool) -> Self {
        Self {
            symbol: Symbol::None,
            ink: Color::default(),
            circle: Color::default(),
            mark: None,
            name: String::new(),
            detail: String::new(),
            multiline: false,
            vertical,
            pinned: false,
            lines: MUSHROOM,
            pulse: false,
        }
    }

    fn has_icon(&self) -> bool {
        !matches!(self.symbol, Symbol::None)
    }

    fn has_text(&self) -> bool {
        !self.name.is_empty() || !self.detail.is_empty()
    }

    fn below(&self) -> bool {
        self.vertical || !self.has_text()
    }

    fn room(&self, w: f32) -> f32 {
        let icon = if self.has_icon() { ICON + PAD } else { 0.0 };
        (if self.below() { w - 2.0 * self.lines.side } else { w - 2.0 * PAD - icon }).max(1.0)
    }

    fn detail_lines(&self, w: f32) -> Vec<String> {
        match (self.detail.is_empty(), self.multiline) {
            (true, _) => vec![],
            (_, true) => lines(&self.detail, 12.0, Face::Regular, 0.4, self.room(w)),
            _ => vec![shorten(&self.detail, 12.0, Face::Regular, 0.4, self.room(w))],
        }
    }

    fn text_height(&self, w: f32) -> f32 {
        let name = if self.name.is_empty() { 0.0 } else { self.lines.name };
        name + self.detail_lines(w).len() as f32 * self.lines.detail
    }

    /// Height of the content without space around it.
    pub fn height(&self, w: f32) -> f32 {
        let icon = if self.has_icon() { ICON } else { 0.0 };
        let text = self.text_height(w);
        if self.below() { icon + text + if icon * text > 0.0 { PAD } else { 0.0 } } else { icon.max(text) }
    }

    /// Draws into the part `area` of the card. Returns where the icon is.
    pub fn draw(&self, canvas: &mut Canvas, area: Rect, color: Color) -> (f32, f32) {
        let middle = area.x + area.w / 2.0;
        let (has_icon, below) = (self.has_icon(), self.below());
        let (mut icon_y, mut y, x);
        if self.pinned && below {
            let text = if self.has_text() { 48.0 } else { 0.0 };
            let top = area.y + (area.h - ICON - 2.0 - text) / 2.0;
            let used = 32.0 + if self.detail.is_empty() { 0.0 } else { 2.0 + self.lines.detail };
            icon_y = top;
            // Both lines are in the middle of their fixed heights.
            y = top + ICON + 2.0 + (text - used).max(0.0) / 2.0 - self.lines.lift;
            x = middle;
        } else {
            let top = area.y + (area.h - self.height(area.w)) / 2.0;
            icon_y = top;
            y = top - self.lines.lift;
            x = if below { middle } else { area.x + PAD + if has_icon { ICON + PAD } else { 0.0 } };
            if below {
                y += if has_icon { ICON + PAD } else { 0.0 };
            } else {
                icon_y = area.y + (area.h - ICON) / 2.0;
                y = area.y + (area.h - self.text_height(area.w)) / 2.0 - self.lines.lift;
            }
        }
        let icon_x = if below { middle - ICON / 2.0 } else { area.x + PAD };
        if has_icon && !self.pulse {
            self.icon(canvas, icon_x, icon_y);
        }
        let mut line = |text: &str, y: f32, size: f32, face: Face, spacing: f32| {
            let x = if below { x - spaced(text, size, face, spacing) / 2.0 } else { x };
            canvas.styled(text, x, y, size, color, face);
            canvas.space(spacing);
        };
        let (name_h, gap) = if self.pinned && below { (32.0, 2.0) } else { (self.lines.name, 0.0) };
        if !self.name.is_empty() {
            line(&shorten(&self.name, 14.0, Face::Medium, 0.1, self.room(area.w)), y + name_h / 2.0, 14.0, Face::Medium, 0.1);
            y += name_h + gap;
        }
        for text in self.detail_lines(area.w) {
            line(&text, y + self.lines.detail / 2.0, 12.0, Face::Regular, 0.4);
            y += self.lines.detail;
        }
        (icon_x, icon_y)
    }

    fn icon(&self, canvas: &mut Canvas, x: f32, y: f32) {
        let half = ICON / 2.0;
        match &self.symbol {
            Symbol::Glyph(glyph) => {
                if self.circle.alpha() > 0 {
                    canvas.fill(block(x, y, ICON, ICON, half, half), self.circle);
                }
                canvas.icon(glyph, x + half, y + half, 24.0, self.ink);
            }
            Symbol::Weather(name) => canvas.picture(name, x + half, y + half, ICON),
            Symbol::None | Symbol::Picture(..) => {}
        }
    }

    /// The small sign at the corner of the icon. It is above a picture.
    fn mark(&self, canvas: &mut Canvas, x: f32, y: f32) {
        match &self.mark {
            Some(Mark::Glyph(glyph, color)) => {
                canvas.fill(block(x + 23.0, y - 3.0, 16.0, 16.0, 8.0, 8.0), *color);
                canvas.icon(glyph, x + 31.0, y + 5.0, 12.0, WHITE);
            }
            Some(Mark::Text(text, color)) => {
                let width = styled_width(text, 11.2, Face::Bold);
                let w = (width + 6.0).max(16.0);
                canvas.fill(block(x + 39.0 - w, y - 3.0, w, 16.0, 8.0, 8.0), *color);
                canvas.styled(text, x + 39.0 - (w + width) / 2.0, y + 5.0, 11.2, WHITE, Face::Bold);
            }
            None => {}
        }
    }
}

// ----- Layout -----

/// Settings that all cards share.
pub(crate) struct Look<'v> {
    pub horizontal: bool,
    vertical: bool,
    pub icon: bool,
    picture: bool,
    name: &'v str,
    detail: &'v str,
}

impl<'v> Look<'v> {
    pub fn of(card: &'v Value) -> Self {
        let layout = if flag(&card["vertical"], false) { "vertical" } else { text(card, "layout") };
        let info = |key: &str, hide: &str, default: &'static str| {
            let default = if flag(&card[hide], false) { "none" } else { default };
            card[key].as_str().unwrap_or(default)
        };
        let icon = card["icon_type"].as_str().unwrap_or(match () {
            () if flag(&card["hide_icon"], false) => "none",
            () if flag(&card["use_entity_picture"], false) => "entity-picture",
            () => "icon",
        });
        Self {
            horizontal: layout == "horizontal",
            vertical: layout == "vertical",
            icon: icon != "none",
            picture: icon == "entity-picture",
            name: info("primary_info", "hide_name", "name"),
            detail: info("secondary_info", "hide_state", "state"),
        }
    }

    fn info(&self) -> bool {
        self.name != "none" || self.detail != "none"
    }

    pub fn grid(&self, controls: bool) -> GridSize {
        let (icon, info, controls) = (usize::from(self.icon), usize::from(self.info()), usize::from(controls));
        let (columns, min_columns, rows) = match () {
            () if self.horizontal => (12, 4, 1),
            () if icon == 1 && info + controls == 0 => (3, 2, 1),
            () if self.vertical => (6, 2, icon + info + controls),
            () => (6, 4, icon.max(info) + controls),
        };
        let rows = rows.max(1);
        GridSize { columns: Some(columns), rows: Some(rows), min_columns, min_rows: rows }
    }

    /// Whether the controls are beside the text, or alone.
    fn small(&self) -> bool {
        self.horizontal || !self.icon && !self.info()
    }

    /// `known` is whether the entity exists.
    pub fn height(&self, head: &Head, known: bool, controls: bool, width: f32) -> f32 {
        match (self.small() && known, controls) {
            (true, false) if !self.icon && !self.info() => 0.0,
            (true, true) => 2.0 * PAD + head.height(width / 2.0).max(ICON),
            _ => 2.0 * PAD + head.height(width) + if controls { CONTROL + EDGE } else { 0.0 },
        }
    }
}

/// Space between controls of this height.
pub(crate) fn gap(height: f32) -> f32 {
    if height == ICON { PAD } else { EDGE }
}

impl GridSize {
    /// If controls come and go, the height follows the content.
    pub(crate) fn changing(self, changes: bool) -> Self {
        if changes { Self { rows: None, min_rows: 1, ..self } } else { self }
    }
}

pub(crate) fn masonry(card: &Value, controls: bool) -> f32 {
    let look = Look::of(card);
    1.0 + f32::from(look.vertical) + f32::from(controls && !look.horizontal)
}

impl Builder<'_> {
    /// A setting, or the result of its template.
    pub(crate) fn templated(&self, card: &Value, key: &str) -> String {
        match template(card, key) {
            Some(Feed::Template { card }) => self.context.store.templates.get(&card).cloned().unwrap_or_default(),
            _ => match &card[key] {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            },
        }
    }

    /// The part of an entity that `primary_info` and similar name.
    pub(crate) fn info(&self, kind: &str, entity: &Entity, card: &Value, state: &str) -> String {
        let since = |at: f64| {
            let text = format::relative_time(self.context.store, at, self.now);
            let mut chars = text.chars();
            chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
        };
        match kind {
            "name" => format::name(entity, &card["name"]),
            "state" => {
                let is_time = entity.attr_str("device_class") == Some("timestamp") || matches!(entity.domain(), "button" | "input_button" | "scene");
                let at = Some(&entity.state).filter(|_| is_time && !entity.is_missing_value()).and_then(|s| format::parse_time(s));
                at.map_or_else(|| state.to_string(), since)
            }
            "last-changed" => since(entity.last_changed),
            "last-updated" => since(entity.last_updated),
            _ => String::new(),
        }
    }

    /// The card with everything but its controls. `icon` is for taps on the icon.
    pub(crate) fn head(&mut self, head: Head, card: Rect, place: Rect, actions: Actions, icon: Option<Actions>) {
        let mut canvas = Canvas::default();
        let inner = Rect { x: place.x - card.x, y: place.y - card.y, ..place };
        let (x, y) = head.draw(&mut canvas, inner, self.palette.text);
        let picture = match &head.symbol {
            Symbol::Picture(key, source) => Some(Shown { key: key.clone(), source: source.clone(), ..Default::default() }),
            _ => None,
        };
        let over = (picture.is_some() || head.pulse) && head.mark.is_some();
        if !over && head.has_icon() {
            head.mark(&mut canvas, x, y);
        }
        self.canvas(card, canvas, true, 0.0, actions);
        let spot = Rect { x: card.x + x, y: card.y + y, w: ICON, h: ICON };
        let silent = crate::picture_cards::silent;
        if picture.is_some() {
            self.image(picture, spot, COVER, false, ICON / 2.0, 1.0, silent());
        } else if head.pulse && head.has_icon() {
            let mut canvas = Canvas::default();
            head.icon(&mut canvas, 0.0, 0.0);
            self.canvas(spot, canvas, false, 0.0, silent());
            self.last_pulse();
        }
        if over {
            let mut canvas = Canvas::default();
            head.mark(&mut canvas, 6.0, 6.0);
            self.canvas(Rect { x: spot.x - 6.0, y: spot.y - 6.0, w: 48.0, h: 48.0 }, canvas, false, 0.0, silent());
        }
        if let Some(icon) = icon {
            self.canvas(spot, Canvas::default(), false, 0.0, icon);
            self.last_radius(ICON / 2.0);
        }
    }

    /// Head of a card about an entity, and the places for it and for controls.
    pub(crate) fn entity_head(&self, card: &Value, look: &Look, entity: Option<&Entity>, tint: Option<Rgb>, strength: f32, state: &str) -> Head {
        let mut head = Head::new(look.vertical);
        let grey = rgb(self.disabled);
        let (ink, strength) = tint.map_or((grey, 0.2), |tint| (rgb(tint), strength));
        head.ink = ink;
        head.circle = ink.with_alpha(strength);
        let Some(entity) = entity else {
            head.symbol = Symbol::Glyph(format::glyph("mdi:help"));
            head.mark = Some(Mark::Glyph(format::glyph("mdi:exclamation-thick"), rgb(RED)));
            head.name = text(card, "entity").into();
            head.detail = format::text(self.context.store, "not_found").into();
            return head;
        };
        if look.icon {
            let picture = look.picture.then(|| self.entity_image(&entity.id)).flatten();
            head.symbol = match picture {
                Some((key, source)) => Symbol::Picture(key, source),
                None => Symbol::Glyph(format::icon(self.context.store, entity, &card["icon"])),
            };
            if entity.state == "unavailable" {
                head.mark = Some(Mark::Glyph(format::glyph("mdi:help"), rgb(ORANGE)));
            }
        }
        head.name = self.info(look.name, entity, card, state);
        head.detail = self.info(look.detail, entity, card, state);
        head
    }

    /// Draws a card with one of its controls, and buttons for the other ones,
    /// or only for the next one. `draw` gets the entity, the control and its place.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn controlled(&mut self, card: &Value, look: &Look, head: Head, area: Rect, actions: Actions, controls: &[(u8, &str)], cycle: bool, draw: impl FnOnce(&mut Self, &Entity, u8, Rect)) {
        let mut place = area;
        let (Some(entity), Some(first)) = (self.entity(&card["entity"]), controls.first()) else {
            return self.head(head, area, area, actions, None);
        };
        let below = if look.small() {
            place.w = match (look.info(), look.icon) {
                (true, _) => (area.w - PAD) / 2.0,
                (false, true) => ICON + 2.0 * PAD,
                (false, false) => PAD,
            };
            Rect { x: area.x + place.w, y: area.y + (area.h - ICON) / 2.0, w: area.w - place.w - PAD, h: ICON }
        } else {
            place.h -= CONTROL + EDGE;
            Rect { x: area.x + EDGE, y: area.y + place.h, w: area.w - 2.0 * EDGE, h: CONTROL }
        };
        self.head(head, area, place, actions, None);
        let chosen = self.context.store.controls.get(&entity.id);
        let chosen = controls.iter().position(|c| Some(&c.0) == chosen).unwrap_or(0);
        let current = controls.get(chosen).unwrap_or(first).0;
        let others: Vec<_> = if cycle {
            controls.iter().cycle().skip(chosen + 1).take(1).filter(|c| c.0 != current).collect()
        } else {
            controls.iter().filter(|c| c.0 != current).collect()
        };
        let step = below.h + gap(below.h);
        let wide = below.w - others.len() as f32 * step;
        draw(self, entity, current, Rect { w: wide, ..below });
        let ink = self.palette.text;
        for (index, (control, icon)) in others.into_iter().enumerate() {
            let place = Rect { x: below.x + wide + step - below.h + index as f32 * step, w: below.h, ..below };
            let press = Press::Control { entity: entity.id.clone(), control: *control };
            self.press(place, ink.with_alpha(0.05), ink, &format::glyph(icon), below.h / 2.0, Canvas::default(), Some(press), None);
        }
    }
}

// ----- Entity -----

impl EntityCard {
    fn head(ui: &Builder, card: &Value) -> Head {
        let look = Look::of(card);
        let entity = ui.entity(&card["entity"]);
        let state = entity.map(|e| format::state(ui.context.store, e)).unwrap_or_default();
        let color = paint(text(card, "icon_color"), ui.disabled).unwrap_or(BLUE);
        ui.entity_head(card, &look, entity, entity.filter(|e| is_active(e)).map(|_| color), 0.2, &state)
    }
}

impl Card for EntityCard {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card, false)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        Look::of(card).grid(false)
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        if card["entity"].is_null() { 0.0 } else { Self::head(ui, card).height(width) + 2.0 * PAD }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if !card["entity"].is_null() {
            let head = Self::head(ui, card);
            ui.head(head, area, area, taps(card, "more-info"), None);
        }
    }
}

// ----- Light -----

const BRIGHTNESS: u8 = 0;
const TEMPERATURE: u8 = 1;
const COLOR: u8 = 2;

/// The brightness in percent, or the state.
fn light_state(ui: &Builder, entity: &Entity) -> String {
    let store = ui.context.store;
    match entity.attr_f64("brightness") {
        Some(brightness) => format::with_unit(format::rounded(brightness * 100.0 / 255.0, 0, 0, &store.locale), "%", &store.locale),
        None => format::state(store, entity),
    }
}

impl Light {
    fn controls(card: &Value, entity: &Entity) -> Vec<(u8, &'static str)> {
        if flag(&card["collapsible_controls"], false) && !is_active(entity) {
            return vec![];
        }
        let on = |key: &str, supported: bool| supported && flag(&card[key], false);
        [
            (BRIGHTNESS, "mdi:brightness-4", on("show_brightness_control", dials::dims(entity))),
            (TEMPERATURE, "mdi:thermometer", on("show_color_temp_control", features::shows_temperatures(entity))),
            (COLOR, "mdi:palette", on("show_color_control", features::shows_colors(entity))),
        ]
        .into_iter()
        .filter_map(|(control, icon, shown)| shown.then_some((control, icon)))
        .collect()
    }

    fn has_controls(card: &Value) -> bool {
        ["show_brightness_control", "show_color_temp_control", "show_color_control"].iter().any(|key| flag(&card[*key], false))
    }

    /// Colour while it is on, and how strong the circle is.
    fn color(card: &Value, entity: &Entity, disabled: Rgb) -> (Rgb, f32) {
        let own = Some(entity).filter(|_| flag(&card["use_light_color"], false)).and_then(color::light_color);
        match own {
            Some(color) => (color, 0.25),
            None => (paint(text(card, "icon_color"), disabled).unwrap_or(ORANGE), 0.2),
        }
    }

    fn head(ui: &Builder, card: &Value, look: &Look) -> Head {
        let entity = ui.entity(&card["entity"]);
        let state = entity.map(|e| light_state(ui, e)).unwrap_or_default();
        let (color, strength) = entity.map_or((ORANGE, 0.2), |e| Self::color(card, e, ui.disabled));
        ui.entity_head(card, look, entity, entity.filter(|e| is_active(e)).map(|_| color), strength, &state)
    }

    fn slider(ui: &mut Builder, card: &Value, entity: &Entity, control: u8, area: Rect) {
        let active = is_active(entity);
        let color = if active { Self::color(card, entity, ui.disabled).0 } else { ui.disabled };
        let spot = Spot { entity, config: card, area, color, unavailable: entity.state == "unavailable", turn: 1.0 };
        let back = rgb(ui.disabled).with_alpha(0.2);
        let picture = |colors: Vec<[f64; 3]>| {
            let colors = if active { features::gradient(colors, false) } else { vec![] };
            ModelRc::new(VecModel::from(colors))
        };
        match control {
            BRIGHTNESS => {
                let value = entity.attr_f64("brightness").map(|b| (b * 100.0 / 255.0).round().max(1.0));
                ui.slider(&spot, Field::Brightness, 1, (1.0, 100.0, 1.0), value, color, |slide| slide.mode = 5);
            }
            TEMPERATURE => {
                let limit = |key: &str, other: f64| entity.attr_f64(key).unwrap_or(other);
                let (min, max) = (limit("min_color_temp_kelvin", 2700.0), limit("max_color_temp_kelvin", 6500.0));
                let colors = (0..=10).map(|i| features::kelvin(min + (max - min) * f64::from(i) / 10.0)).collect();
                ui.slider(&spot, Field::ColorTemp, 1, (min, max, 1.0), entity.attr_f64("color_temp_kelvin"), color, |slide| {
                    slide.mode = 6;
                    slide.unit = " K".into();
                    slide.colors = picture(colors);
                    slide.track = back;
                });
            }
            _ => {
                let hue = entity.attr("hs_color").and_then(|c| c.get(0)).and_then(Value::as_f64);
                let colors = (0..=6).map(|i| features::hue_color(f64::from(i % 6) * 60.0, 100.0)).collect();
                ui.slider(&spot, Field::PureHue, 1, (0.0, 360.0, 1.0), Some(hue.unwrap_or(0.0)), color, |slide| {
                    slide.mode = 6;
                    slide.unit = "°".into();
                    slide.colors = picture(colors);
                    slide.track = back;
                });
            }
        }
    }
}

impl Card for Light {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card, Self::has_controls(card) && !flag(&card["collapsible_controls"], false))
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let controls = Self::has_controls(card);
        Look::of(card).grid(controls).changing(controls && flag(&card["collapsible_controls"], false))
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        if card["entity"].is_null() {
            return 0.0;
        }
        let look = Look::of(card);
        let entity = ui.entity(&card["entity"]);
        let controls = entity.is_some_and(|e| !Self::controls(card, e).is_empty());
        look.height(&Self::head(ui, card, &look), entity.is_some(), controls, width)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if card["entity"].is_null() || area.h <= 0.0 {
            return;
        }
        let look = Look::of(card);
        let controls = ui.entity(&card["entity"]).map_or(vec![], |e| Self::controls(card, e));
        let head = Self::head(ui, card, &look);
        ui.controlled(card, &look, head, area, taps(card, "toggle"), &controls, false, |ui, entity, control, area| {
            Self::slider(ui, card, entity, control, area);
        });
    }
}

// ----- Older template card -----

const LEGACY: [&str; 7] = ["icon", "icon_color", "badge_color", "badge_icon", "primary", "secondary", "picture"];

impl LegacyTemplate {
    fn head(ui: &Builder, card: &Value) -> Head {
        let value = |key: &str| ui.templated(card, key);
        let mut head = Head::new(Look::of(card).vertical);
        head.symbol = Symbol::new(&value("picture"), &value("icon"));
        head.ink = rgb(paint(&value("icon_color"), ui.disabled).unwrap_or(ui.disabled));
        head.circle = head.ink.with_alpha(0.2);
        let badge = value("badge_icon");
        if !badge.is_empty() {
            head.mark = Some(Mark::Glyph(format::glyph(&badge), rgb(paint(&value("badge_color"), ui.disabled).unwrap_or(ui.disabled))));
        }
        head.name = value("primary");
        head.detail = value("secondary");
        head.multiline = flag(&card["multiline_secondary"], false);
        head
    }
}

impl Card for LegacyTemplate {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        masonry(card, false)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let look = Look::of(card);
        let rows = if look.vertical { 2 } else { 1 };
        let fixed = !flag(&card["multiline_secondary"], false);
        GridSize {
            columns: Some(if look.horizontal { 12 } else { 6 }),
            rows: fixed.then_some(rows),
            min_columns: 2,
            min_rows: rows,
        }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        Self::head(ui, card).height(width) + 2.0 * PAD
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        templates(card, &LEGACY)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let head = Self::head(ui, card);
        ui.head(head, area, area, taps(card, "toggle"), None);
    }
}

// ----- Title -----

/// One of the two texts of a title card.
struct Part {
    /// Width of what follows the text: a space, and an arrow if it can be tapped.
    tail: f32,
    arrow: bool,
    lines: Vec<String>,
    key: &'static str,
    size: f32,
    line: f32,
    spacing: f32,
}

impl Title {
    fn parts(ui: &Builder, card: &Value, width: f32) -> Vec<Part> {
        [("title", "title_tap_action", 24.0, 32.0, -0.288), ("subtitle", "subtitle_tap_action", 16.0, 24.0, 0.0)]
            .into_iter()
            .filter_map(|(key, action, size, line, spacing)| {
                let text = Some(ui.templated(card, key)).filter(|text| !text.is_empty())?;
                let arrow = card[action]["action"].as_str().is_some_and(|name| name != "none");
                let tail = spaced(" ", size, Face::Regular, spacing) + if arrow { 4.0 + size } else { 0.0 };
                let room = width - 2.0 * EDGE - if arrow { tail } else { 0.0 };
                Some(Part { lines: lines(&text, size, Face::Regular, spacing, room), key: action, size, line, spacing, tail, arrow })
            })
            .collect()
    }
}

impl Card for Title {
    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        24.0 + Self::parts(ui, card, width).iter().map(|part| part.lines.len() as f32 * part.line + 8.0).sum::<f32>()
    }

    fn feeds(&self, card: &Value) -> Vec<Feed> {
        templates(card, &["title", "subtitle"])
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let mut y = area.y + 24.0;
        for part in Self::parts(ui, card, area.w) {
            let color = if part.size > 20.0 { ui.palette.text } else { ui.palette.secondary };
            let mut canvas = Canvas::default();
            let last = part.lines.len() - 1;
            for (index, text) in part.lines.iter().enumerate() {
                let tail = if index == last { part.tail } else { 0.0 };
                let width = spaced(text, part.size, Face::Regular, part.spacing);
                let free = area.w - 2.0 * EDGE - width - tail;
                let x = match text_align(card) {
                    1 => free / 2.0,
                    2 => free,
                    _ => 0.0,
                };
                let middle = (index as f32 + 0.5) * part.line;
                canvas.styled(text, x, middle, part.size, color, Face::Regular);
                canvas.space(part.spacing);
                if part.arrow && index == last {
                    canvas.icon(&format::glyph(ui.context.store.locale.forth()), x + width + tail - part.size / 2.0, middle + 0.07 * part.size, part.size, color);
                }
            }
            let h = part.lines.len() as f32 * part.line;
            let actions = Actions { tap: or(&card[part.key], none()), ..crate::picture_cards::silent() };
            ui.canvas(Rect { x: area.x + EDGE, y, w: area.w - 2.0 * EDGE, h }, canvas, false, 0.0, actions);
            y += h + 8.0;
        }
    }
}

/// 0 is the start, 1 the middle, 2 the end, and 3 both ends.
pub(crate) fn text_align(card: &Value) -> u8 {
    match text(card, "alignment") {
        "center" => 1,
        "end" => 2,
        "justify" => 3,
        _ => 0,
    }
}

/// Any colour that Home Assistant's own cards take.
pub(crate) fn css_color(ui: &Builder, name: &str) -> Option<Color> {
    match name {
        "" => None,
        "primary-text" => Some(ui.palette.text),
        "secondary-text" => Some(ui.palette.secondary),
        "disabled-text" => Some(ui.palette.disabled),
        _ => paint(name, ui.disabled).map(rgb).or_else(|| css::color(name, &ui.palette)),
    }
}

#[cfg(test)]
#[path = "mushroom_tests.rs"]
mod tests;
