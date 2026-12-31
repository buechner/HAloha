//! The cards picture, picture-entity, picture-glance and picture-elements.

use crate::action::toggles_by_default;
use crate::canvas::{Align, Canvas, bar, fit, rgb, text_width};
use crate::cards::{Actions, BORDER, Builder, ROW, TITLE, as_config, flag, none, or, row_count};
use crate::color;
use crate::condition;
use crate::css::{self, Style};
use crate::format;
use crate::grid::Rect;
use crate::letters;
use crate::mirror;
use crate::pictures::{self, CAMERA_STREAM, Request};
use crate::store::{Entity, domain};
use crate::{Item, Kind};
use serde_json::{Value, json};
use slint::Color;

/// Height of a picture that is not known yet, as a share of its width.
const UNKNOWN: f32 = 0.5625;
/// Seconds between the images of a camera.
pub(crate) const CAMERA: u32 = 10;
pub(crate) const COVER: i32 = 1;
/// Like `COVER`, but what does not fit is cut off at the right and below.
pub(crate) const CORNER: i32 = 3;

/// The image that a card shows at the moment.
#[derive(Default)]
pub(crate) struct Shown {
    pub key: String,
    pub source: String,
    pub filter: String,
    pub every: u32,
    /// Whether the card needs the main colours of the image.
    pub colors: bool,
}

/// An image in a configuration: an address, or an entry of the media library.
fn media(value: &Value) -> Option<&str> {
    value.as_str().or_else(|| value["media_content_id"].as_str()).filter(|s| !s.is_empty())
}

fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn shade() -> Color {
    Color::from_argb_u8(77, 0, 0, 0)
}

pub(crate) fn silent() -> Actions {
    Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() }
}

/// Splits a text into at most two lines, as the name below a badge.
fn two_lines(text: &str, size: f32, width: f32) -> Vec<String> {
    if text_width(text, size, false) <= width {
        return vec![text.to_string()];
    }
    let mut first = String::new();
    let foreign = letters::foreign(text);
    let words: Vec<&str> = if foreign { letters::parts(text) } else { text.split(' ').collect() };
    for word in words {
        let longer = if first.is_empty() || foreign { format!("{first}{word}") } else { format!("{first} {word}") };
        if !first.is_empty() && text_width(longer.trim_end(), size, false) > width {
            break;
        }
        first = longer;
    }
    let rest = text[first.len()..].trim();
    let mut lines = vec![fit(&first, size, false, width)];
    if !rest.is_empty() {
        lines.push(fit(rest, size, false, width));
    }
    lines
}

/// Gives an image the corners of the card around it, where it reaches them.
pub(crate) fn round_like(frame: Option<Rect>, item: &mut Item, area: Rect) {
    if let Some(frame) = frame {
        item.radius = 11.0;
        item.square_top = area.y > frame.y + 2.0;
        item.square_bottom = area.y + area.h < frame.y + frame.h - 2.0;
    }
}

/// A small picture of an entity, or nothing until it has been loaded.
pub(crate) struct Portrait {
    image: Option<slint::Image>,
}

impl Portrait {
    pub fn image(self) -> Option<slint::Image> {
        self.image
    }

    /// Puts the picture in the place of the icon.
    pub fn put(portrait: Option<Self>, item: &mut Item, radius: f32) {
        let Some(portrait) = portrait else { return };
        item.portrait = true;
        item.radius = radius;
        item.picture = portrait.image.unwrap_or_default();
    }
}

/// Corners of the picture of an entity in lists and glance cards.
pub(crate) fn picture_radius(entity: &Entity, side: f32) -> f32 {
    match entity.domain() {
        "update" => 0.0,
        "media_player" => 0.08 * side,
        _ => 12.0,
    }
}

/// Logos have a variant for dark backgrounds.
pub(crate) fn dark_brand(source: &str) -> String {
    let is_brand = source.starts_with(pictures::BRANDS) || source.starts_with("https://brands.home-assistant.io/");
    let (path, query) = source.split_at(source.find(['?', '#']).unwrap_or(source.len()));
    match path.rsplit_once('/') {
        Some((folder, name @ ("icon.png" | "logo.png" | "icon@2x.png" | "logo@2x.png"))) if is_brand => format!("{folder}/dark_{name}{query}"),
        _ => source.to_string(),
    }
}

impl Builder<'_> {
    // ----- Which image, and how large -----

    /// Key and address of the image of an entity.
    pub(crate) fn entity_image(&self, id: &str) -> Option<(String, String)> {
        let entity = self.context.store.get(id)?;
        let source = match entity.domain() {
            // The state is the time of the image, so a new one has a new address.
            "image" => {
                let token = entity.attr_str("access_token")?;
                format!("/api/image_proxy/{id}?token={token}&state={}", entity.state.replace('+', "%2B"))
            }
            "camera" => format!("/api/camera_proxy/{id}?token={}", entity.attr_str("access_token")?),
            _ => {
                let own = entity.attr_str("entity_picture_local").or_else(|| entity.attr_str("entity_picture"))?;
                if self.dark { dark_brand(own) } else { own.to_string() }
            }
        };
        Some((id.to_string(), source))
    }

    /// The picture of a camera, which moves with `camera_view: live`.
    pub(crate) fn camera(&self, id: &str, live: bool) -> Option<Shown> {
        let store = self.context.store;
        let (key, mut source) = self.entity_image(id)?;
        // Not every camera can do that. Then it shows a new still image from time to time.
        if live && store.stills.get(id).is_none_or(|until| self.now > *until) {
            source = source.replacen("/api/camera_proxy/", CAMERA_STREAM, 1);
        }
        Some(Shown { key, source, every: CAMERA, ..Default::default() })
    }

    /// The image of the card before states are considered.
    fn base_image(&self, card: &Value) -> Option<(String, String)> {
        let own = media(&card["image"]).map(|i| (i.to_string(), i.to_string()));
        let entity = card["entity"].as_str();
        if card["type"] == "picture-entity" {
            let picture = entity.filter(|_| flag(&card["show_entity_picture"], false)).and_then(|id| self.entity_image(id));
            let implied = entity.filter(|id| matches!(domain(id), "image" | "person"));
            return picture.or(own).or_else(|| self.entity_image(implied?));
        }
        match card["image_entity"].as_str() {
            // A person without a picture shows the image of the card.
            Some(id) => self.entity_image(id).or(own),
            None => own,
        }
    }

    fn shown(&self, card: &Value) -> Option<Shown> {
        let entity = card["entity"].as_str();
        let current = entity.and_then(|id| self.context.store.get(id));
        let state = current.map_or("unavailable", |e| e.state.as_str());
        let camera = match (card["type"].as_str(), entity) {
            (Some("picture-entity"), Some(id)) if domain(id) == "camera" => Some(id),
            _ => card["camera_image"].as_str(),
        };
        let fixed = |image: &str| (image.to_string(), image.to_string());
        let by_state = media(&card["state_image"][state]);
        let mut fallback = !card["state_image"].is_object();
        let mut every = 0;
        let (key, source) = if let Some(camera) = camera {
            let shown = self.camera(camera, card["camera_view"] == "live")?;
            every = shown.every;
            (shown.key, shown.source)
        } else if let Some(image) = by_state {
            fixed(image)
        } else if card["state_image"].is_object() {
            fallback = true;
            self.base_image(card)?
        } else if let Some(image) = media(&card["dark_mode_image"]).filter(|_| self.dark) {
            fixed(image)
        } else if let Some(id) = entity.filter(|id| domain(id) == "image") {
            self.entity_image(id)?
        } else {
            self.base_image(card)?
        };
        let mut filter = plain(&card["filter"]);
        if self.dark {
            filter += &plain(&card["dark_mode_filter"]);
        }
        filter += &plain(&card["state_filter"][state]);
        let off = matches!(state, "closed" | "locked" | "off") || current.is_none();
        if filter.is_empty() && entity.is_some() && off && fallback {
            filter = "grayscale(100%)".into();
        }
        Some(Shown { key, source, filter, every, colors: false })
    }

    /// Height of an image divided by its width, once it has been loaded.
    pub(crate) fn aspect(&self, key: &str) -> Option<f32> {
        let size = self.context.store.pictures.get(key)?.image.as_ref()?.size();
        Some(size.height as f32 / size.width.max(1) as f32)
    }

    pub(crate) fn picture_height(&self, card: &Value, w: f32) -> f32 {
        let aspect = self.base_image(card).and_then(|(key, _)| self.aspect(&key));
        aspect.map_or(ROW, |a| (w - BORDER) * a + BORDER)
    }

    pub(crate) fn shown_height(&self, card: &Value, w: f32) -> f32 {
        let ratio = css::aspect_ratio(&card["aspect_ratio"]);
        w * ratio.or_else(|| self.aspect(&self.shown(card)?.key)).unwrap_or(UNKNOWN)
    }

    /// Notes that the view needs this image in the given width.
    pub(crate) fn want(&mut self, shown: &Shown, width: f32) {
        let width = (width * self.scale).round().max(1.0) as u32;
        let request = Request { key: shown.key.clone(), source: shown.source.clone(), width, every: shown.every, colors: shown.colors, fit: None };
        match self.pictures.iter_mut().find(|p| p.key == shown.key) {
            Some(known) => known.join(&request),
            None => self.pictures.push(request),
        }
    }

    /// Radius of the lower corners of a card at the left and right, which can be
    /// those of the card around it.
    pub(crate) fn lower_corners(&self, area: Rect) -> [f32; 2] {
        match self.frame {
            Some(frame) if area.y + area.h > frame.y + frame.h - 2.0 => {
                [area.x < frame.x + 2.0, area.x + area.w > frame.x + frame.w - 2.0].map(|at_edge| if at_edge { 11.0 } else { 0.0 })
            }
            Some(_) => [0.0; 2],
            None => [self.corner(); 2],
        }
    }

    /// Radius of the corners inside the border of a card.
    pub(crate) fn corner(&self) -> f32 {
        if self.flat { 0.0 } else { 11.0 }
    }

    /// Shows an image in an area. The card stays usable if it cannot be loaded.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn image(&mut self, shown: Option<Shown>, area: Rect, mode: i32, surface: bool, radius: f32, opacity: f32, actions: Actions) {
        let store = self.context.store;
        let edge = if surface { BORDER } else { 0.0 };
        let (w, h) = (area.w - edge, area.h - edge);
        let frame = self.frame;
        let mut image = None;
        let mut failed = shown.is_none();
        let camera = actions.entity.as_deref().is_some_and(|id| domain(id) == "camera") || shown.as_ref().is_some_and(|s| s.every > 0);
        if let Some(shown) = &shown {
            // An image that covers a high area has to be wider than the area.
            let cover = self.aspect(&shown.key).filter(|_| matches!(mode, COVER | CORNER)).map_or(w, |a| w.max(h / a));
            self.want(shown, cover);
            image = store.picture(&shown.key, &shown.filter);
            failed = store.pictures.get(&shown.key).is_some_and(|p| p.image.is_none());
        }
        self.push(Kind::Picture, area, |item| {
            item.surface = surface;
            item.radius = radius;
            item.opacity = opacity;
            item.fit = mode;
            item.picture_height = h;
            round_like(frame, item, area);
            if let Some(image) = image {
                if mode == 0 {
                    let size = image.size();
                    item.picture_height = w * size.height as f32 / size.width.max(1) as f32;
                }
                item.picture = image;
            }
        }, actions);
        if failed {
            let mut canvas = Canvas::default();
            let (icon, size) = if camera { ("mdi:video-off-outline", 40.0f32) } else { ("mdi:image-broken-variant", 36.0) };
            canvas.icon(&format::glyph(icon), area.w / 2.0, area.h / 2.0, size.min(area.h), self.palette.secondary);
            self.canvas(area, canvas, false, 0.0, silent());
        }
    }

    /// The picture that an entity shows instead of its icon: that of the
    /// configuration, or its own. Not every entity has one.
    pub(crate) fn portrait(&mut self, entity: &Entity, configured: &Value, side: f32) -> Option<Portrait> {
        let (key, source) = match configured.as_str().filter(|source| !source.is_empty()) {
            Some(source) if self.dark => (source.to_string(), dark_brand(source)),
            Some(source) => (source.to_string(), source.to_string()),
            None => {
                let has_own = ["entity_picture_local", "entity_picture"].iter().any(|key| entity.attr_str(key).is_some_and(|p| !p.is_empty()));
                self.entity_image(&entity.id).filter(|_| has_own)?
            }
        };
        let store = self.context.store;
        // The icon is a better sign for the entity than an empty place.
        if store.pictures.get(&key).is_some_and(|p| p.image.is_none()) {
            self.want(&Shown { key, source, ..Default::default() }, side);
            return None;
        }
        // A wide picture has to be wider than its place to cover it.
        let width = self.aspect(&key).map_or(side, |a| side.max(side / a));
        let image = store.picture(&key, "");
        self.want(&Shown { key, source, ..Default::default() }, width);
        Some(Portrait { image })
    }

    /// Width of an image in pixels, and its height divided by its width.
    pub(crate) fn image_size(&self, source: &str) -> Option<(f32, f32)> {
        let natural = self.context.store.pictures.get(source)?.natural as f32;
        Some((natural, self.aspect(source)?))
    }

    /// An image in a text. It gets its place once its size is known.
    pub(crate) fn inline_image(&mut self, source: &str, place: Rect, actions: Actions) {
        let shown = Shown { key: source.to_string(), source: source.to_string(), ..Default::default() };
        if place.w < 1.0 || place.h < 1.0 {
            self.want(&shown, place.w.max(300.0));
        } else {
            self.image(Some(shown), place, 3, false, 0.0, 1.0, actions);
        }
    }

    // ----- picture -----

    pub(crate) fn picture(&mut self, card: &Value, area: Rect) {
        let entity = card["image_entity"].as_str();
        if entity.is_some() && self.entity(&card["image_entity"]).is_none() {
            return self.missing(area, &card["image_entity"]);
        }
        let store = self.context.store;
        let shown = self.base_image(card).map(|(key, source)| Shown { key, source, ..Default::default() });
        let failed = shown.as_ref().is_none_or(|s| store.pictures.get(&s.key).is_some_and(|p| p.image.is_none()));
        if failed {
            // Still ask for it, so that it appears once it can be loaded.
            if let Some(shown) = &shown {
                self.want(shown, area.w - BORDER);
            }
            return self.notice(area, format::text(store, "image_failed"));
        }
        let actions = Actions {
            entity: entity.map(str::to_string),
            tap: or(&card["tap_action"], json!({"action": if entity.is_some() { "more-info" } else { "none" }})),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            ..silent()
        };
        self.image(shown, area, 0, true, self.corner(), 1.0, actions);
    }

    /// Image of a card, and the area that it covers.
    fn card_image(&mut self, card: &Value, area: Rect, actions: Actions) {
        let ratio = css::aspect_ratio(&card["aspect_ratio"]).filter(|_| row_count(card).is_none());
        let mode = match card["fit_mode"].as_str() {
            Some("contain") => 2,
            Some("fill") => 3,
            _ => COVER,
        };
        let shown = self.shown(card);
        let height = ratio.map_or(area.h, |r| ((area.w - BORDER) * r + BORDER).min(area.h));
        if height < area.h - 0.5 {
            // The card is higher than its picture.
            self.passive(Kind::Surface, area, |_| {});
        }
        self.image(shown, Rect { h: height, ..area }, mode, true, self.corner(), 1.0, actions);
    }

    // ----- picture-entity -----

    pub(crate) fn picture_entity(&mut self, card: &Value, area: Rect) {
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let actions = Actions {
            entity: Some(entity.id.clone()),
            tap: card["tap_action"].clone(),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            ..silent()
        };
        self.card_image(card, area, actions);

        let name = Some(format::name(entity, &card["name"])).filter(|_| flag(&card["show_name"], true));
        let state = Some(format::state(store, entity)).filter(|_| flag(&card["show_state"], true));
        let (first, second) = match (name, state) {
            (None, None) => return,
            (Some(name), Some(state)) => (name, Some(state)),
            (one, other) => (one.or(other).unwrap_or_default(), None),
        };
        let mut canvas = Canvas::default();
        let (w, top) = (area.w - BORDER, area.h - 49.0);
        canvas.fill(bar(1.0, top, w, 48.0, self.lower_corners(area)), shade());
        let white = rgb(0xffffff);
        let room = w - 32.0;
        match second {
            Some(state) => {
                let state = fit(&state, 16.0, false, room);
                let left = (room - text_width(&state, 16.0, false) - 8.0).max(0.0);
                canvas.text(&fit(&first, 16.0, false, left), 17.0, top + 24.0, 16.0, white, false, Align::Left);
                canvas.text(&state, area.w - 17.0, top + 24.0, 16.0, white, false, Align::Right);
            }
            None => _ = canvas.text(&fit(&first, 16.0, false, room), area.w / 2.0, top + 24.0, 16.0, white, false, Align::Center),
        }
        self.canvas(area, canvas, false, 0.0, silent());
    }

    // ----- picture-glance -----

    pub(crate) fn picture_glance(&mut self, card: &Value, area: Rect) {
        let store = self.context.store;
        let entity = ["entity", "camera_image", "image_entity"].iter().find_map(|k| card[*k].as_str());
        let actions = Actions {
            entity: entity.map(str::to_string),
            tap: or(&card["tap_action"], json!({"action": if entity.is_some() { "more-info" } else { "none" }})),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            ..silent()
        };
        self.card_image(card, area, actions);

        let entries: Vec<Value> = card["entities"].as_array().into_iter().flatten().map(as_config).collect();
        let dialog = |e: &Value| flag(&card["force_dialog"], false) || !toggles_by_default(e["entity"].as_str().unwrap_or(""));
        let with_state = |e: &Value| card["show_state"] == true || e["show_state"] == true;
        let row = if entries.is_empty() {
            0.0
        } else if entries.iter().any(|e| with_state(e) && self.entity(&e["entity"]).is_some()) {
            52.0
        } else {
            40.0
        };
        let title = card["title"].as_str().filter(|t| !t.is_empty());
        let h = 8.0 + f32::max(row, if title.is_some() { 32.0 } else { 0.0 });
        let place = Rect { x: area.x + 1.0, y: area.y + area.h - 1.0 - h, w: area.w - BORDER, h };
        let mut canvas = Canvas::default();
        canvas.fill(bar(0.0, 0.0, place.w, h, self.lower_corners(place)), shade());
        let white = rgb(0xffffff);

        // Title, entities with a dialog and switches share the free space.
        let groups: [Vec<&Value>; 2] = [entries.iter().filter(|e| dialog(e)).collect(), entries.iter().filter(|e| !dialog(e)).collect()];
        let widths = groups.each_ref().map(|g| g.len() as f32 * 40.0);
        let room = place.w - 16.0 - widths[0] - widths[1];
        let title = title.map(|t| fit(t, 16.0, true, (room - 8.0).max(0.0)));
        let title_width = title.as_ref().map_or(0.0, |t| 8.0 + text_width(t, 16.0, true));
        if let Some(title) = &title {
            canvas.text(title, 16.0, h / 2.0 + 0.5, 16.0, white, true, Align::Left);
        }
        self.passive(Kind::Pill, place, |_| {});
        self.canvas(place, canvas, false, 0.0, silent());
        let right = place.x + place.w - 8.0 - widths[1];
        let middle = if title.is_some() {
            place.x + 8.0 + title_width + (room - title_width).max(0.0) / 2.0
        } else {
            place.x + 8.0
        };
        for (group, left) in groups.iter().zip([middle, right]) {
            for (index, entry) in group.iter().enumerate() {
                let spot = Rect { x: left + index as f32 * 40.0, y: place.y + 4.0, w: 40.0, h: row };
                let mut canvas = Canvas::default();
                let Some(entity) = self.entity(&entry["entity"]) else {
                    canvas.icon(&format::glyph("mdi:alert-outline"), 20.0, 12.0, 24.0, rgb(0xffa600));
                    self.canvas(spot, canvas, false, 0.0, silent());
                    continue;
                };
                let ink = if color::is_active(entity) { white } else { rgb(0xa9a9a9) };
                canvas.icon(&format::icon(store, entity, &entry["icon"]), 20.0, 20.0, 24.0, ink);
                if with_state(entry) {
                    let text = match entry["attribute"].as_str() {
                        Some(key) => {
                            let value = entity.attr(key).map(plain).unwrap_or_default();
                            format!("{}{value}{}", plain(&entry["prefix"]), plain(&entry["suffix"]))
                        }
                        None => format::state(store, entity),
                    };
                    canvas.text(&fit(&text, 12.0, false, 40.0), 20.0, 46.5, 12.0, white, false, Align::Center);
                }
                let default = if dialog(entry) { "more-info" } else { "toggle" };
                let actions = Actions {
                    entity: Some(entity.id.clone()),
                    tap: or(&entry["tap_action"], json!({"action": default})),
                    hold: entry["hold_action"].clone(),
                    double: entry["double_tap_action"].clone(),
                    ..silent()
                };
                self.canvas(spot, canvas, false, 0.0, actions);
            }
        }
    }

    // ----- picture-elements -----

    pub(crate) fn picture_elements(&mut self, card: &Value, area: Rect) {
        let title = if card["title"].is_string() { TITLE } else { 0.0 };
        self.passive(Kind::Surface, area, |_| {});
        if title > 0.0 {
            self.title(card, Rect { h: TITLE, ..area }, 20.0);
        }
        let picture = Rect {
            x: area.x + 1.0,
            y: area.y + 1.0 + title,
            w: area.w - BORDER,
            h: self.shown_height(card, area.w - BORDER),
        };
        let inside = Rect { h: (area.h - BORDER - title).max(0.0), ..picture };
        let outer = self.clip;
        self.clip = Some(inside);
        let shown = self.shown(card);
        // A card with fewer rows than the picture needs cuts it off.
        self.image(shown, Rect { h: picture.h.min(inside.h), ..picture }, 0, false, self.corner(), 1.0, silent());
        if title > 0.0 {
            self.square_top();
        }
        self.still(picture, |ui| ui.elements(&card["elements"], picture));
        self.clip = outer;
    }

    fn elements(&mut self, list: &Value, picture: Rect) {
        for config in list.as_array().into_iter().flatten() {
            if config["type"] == "conditional" {
                if condition::all(&self.context, &config["conditions"]) {
                    self.elements(&config["elements"], picture);
                }
                continue;
            }
            let style = Style::new(&config["style"], (picture.w, picture.h), &self.palette);
            if !style.hidden {
                self.element(config, &style, picture);
            }
        }
    }

    /// Area of an element of the given size.
    fn spot(style: &Style, picture: Rect, w: f32, h: f32) -> Rect {
        let (x, y) = style.place((w, h), (picture.w, picture.h));
        // Scaling keeps the centre in place.
        let (sw, sh) = (w * style.scale, h * style.scale);
        Rect { x: picture.x + x - (sw - w) / 2.0, y: picture.y + y - (sh - h) / 2.0, w: sw, h: sh }
    }

    fn element(&mut self, config: &Value, style: &Style, picture: Rect) {
        let store = self.context.store;
        let kind = config["type"].as_str().unwrap_or("");
        let entity = self.entity(&config["entity"]);
        let fade = |c: Color| c.with_alpha(c.alpha() as f32 / 255.0 * style.opacity);
        let k = style.scale;
        let mut actions = Actions {
            entity: ["entity", "camera_image", "image_entity"].iter().find_map(|n| config[*n].as_str()).map(str::to_string),
            tap: config["tap_action"].clone(),
            hold: config["hold_action"].clone(),
            double: config["double_tap_action"].clone(),
            ..silent()
        };
        // Without an entity there are no details to open.
        if actions.entity.is_none() {
            actions.tap = or(&actions.tap, none());
            actions.hold = or(&actions.hold, none());
        }
        let needs_entity = matches!(kind, "state-icon" | "state-label" | "state-badge");
        let supported = needs_entity || matches!(kind, "icon" | "image" | "service-button" | "action-button");
        let attribute = config["attribute"].as_str();
        let broken = !supported
            || needs_entity && entity.is_none()
            || kind == "state-label" && attribute.is_some_and(|a| entity.is_some_and(|e| !e.attributes.contains_key(a)));
        if broken {
            let mut canvas = Canvas::default();
            canvas.icon(&format::glyph("mdi:alert-outline"), 12.0, 12.0, 24.0, rgb(0xffa600));
            return self.canvas(Self::spot(style, picture, 24.0, 24.0), canvas, false, 0.0, silent());
        }
        match (kind, entity) {
            ("state-icon", Some(entity)) => {
                let spot = Self::spot(style, picture, 40.0, 40.0);
                if config["icon"].is_null()
                    && let Some((key, source)) = self.entity_image(&entity.id).filter(|_| entity.attr("entity_picture").is_some())
                {
                    let shown = Shown { key, source, ..Default::default() };
                    return self.image(Some(shown), spot, CORNER, false, picture_radius(entity, 40.0) * k, style.opacity, actions);
                }
                let configured = (config["state_color"] == false).then_some("none");
                let ink = color::icon_color(entity, configured, self.disabled);
                self.icon_element(&format::icon(store, entity, &config["icon"]), rgb(ink), style, spot, actions);
            }
            ("icon", _) => {
                let size = style.icon.unwrap_or(24.0);
                let spot = Self::spot(style, picture, size, size);
                let glyph = config["icon"].as_str().map(format::glyph).unwrap_or_default();
                self.icon_element(&glyph, style.color.unwrap_or(self.palette.text), style, spot, actions);
            }
            ("state-label", Some(entity)) => {
                let value = match attribute {
                    Some(key) => entity.attributes.get(key).map(plain).unwrap_or_default(),
                    None => format::state(store, entity),
                };
                let text = format!("{}{value}{}", plain(&config["prefix"]), plain(&config["suffix"]));
                let text = if self.mirrored() { mirror::directed(&text).unwrap_or(text) } else { text };
                self.text_element(&text, style.color.unwrap_or(self.palette.text), style, picture, actions);
            }
            ("state-badge", Some(entity)) => self.badge_element(config, entity, style, picture, actions),
            ("image", _) => {
                let shown = self.shown(config);
                let key = shown.as_ref().map(|s| s.key.clone()).unwrap_or_default();
                // Without a width an image has its own size.
                let natural = store.pictures.get(&key).map_or(0.0, |p| p.natural as f32);
                let w = style.width.unwrap_or(natural).max(1.0);
                let ratio = css::aspect_ratio(&config["aspect_ratio"]).or_else(|| self.aspect(&key)).unwrap_or(UNKNOWN);
                let h = style.height.unwrap_or(w * ratio);
                let spot = Self::spot(style, picture, w, h);
                let shown = shown.map(|s| Shown { filter: s.filter + &style.filter, ..s });
                self.image(shown, spot, COVER, false, style.radius, style.opacity, actions);
            }
            _ => {
                let name = config["action"].as_str().or_else(|| config["service"].as_str()).unwrap_or("");
                let Some((domain, service)) = name.split_once('.') else { return };
                let data = [&config["data"], &config["service_data"]].into_iter().find(|d| d.is_object());
                actions.tap = json!({
                    "action": "perform-action",
                    "perform_action": format!("{domain}.{service}"),
                    "data": data.cloned().unwrap_or_else(|| json!({})),
                    "target": config["target"],
                });
                actions.hold = none();
                actions.double = none();
                let ink = style.color.unwrap_or(rgb(if self.dark { 0x37c8fd } else { 0x009ac7 }));
                let style = Style { bold: true, ..style.clone() };
                self.text_element(config["title"].as_str().unwrap_or(""), fade(ink), &style, picture, actions);
            }
        }
    }

    fn icon_element(&mut self, glyph: &str, ink: Color, style: &Style, spot: Rect, actions: Actions) {
        // Small icons can be hit in a larger area around them.
        let more = ((40.0 - spot.w) / 2.0).max(0.0);
        let area = Rect { x: spot.x - more, y: spot.y - more, w: spot.w + 2.0 * more, h: spot.h + 2.0 * more };
        let mut canvas = Canvas::default();
        if let Some(back) = style.background {
            canvas.fill(format!("M {more:.1} {more:.1} h {0:.1} v {1:.1} h -{0:.1} Z", spot.w, spot.h), back);
        }
        let ink = ink.with_alpha(ink.alpha() as f32 / 255.0 * style.opacity);
        let size = style.icon.unwrap_or(24.0) * style.scale;
        canvas.icon(glyph, area.w / 2.0, area.h / 2.0, size, ink);
        self.canvas(area, canvas, false, 0.0, actions);
    }

    fn text_element(&mut self, text: &str, ink: Color, style: &Style, picture: Rect, actions: Actions) {
        let pad = 8.0 + style.padding.unwrap_or(0.0);
        // Text without an explicit line height is 1.6 times as high as its font.
        let (w, h) = (
            style.width.unwrap_or(text_width(text, style.font, style.bold) + 2.0 * pad),
            style.height.unwrap_or(style.font * 1.6 + 2.0 * pad),
        );
        let spot = Self::spot(style, picture, w, h);
        let mut canvas = Canvas::default();
        if let Some(back) = style.background {
            canvas.fill(rounded(spot.w, spot.h, style.radius * style.scale), back);
        }
        let ink = ink.with_alpha(ink.alpha() as f32 / 255.0 * style.opacity);
        canvas.text(text, pad * style.scale, spot.h / 2.0, style.font * style.scale, ink, style.bold, Align::Left);
        self.canvas(spot, canvas, false, 0.0, actions);
    }

    /// The round badge of older dashboards: value or icon, with a label at its edge.
    fn badge_element(&mut self, config: &Value, entity: &Entity, style: &Style, picture: Rect, actions: Actions) {
        const SIZE: f32 = 56.7;
        let store = self.context.store;
        let state = entity.state.as_str();
        let domain = entity.domain();
        let name = match &config["name"] {
            Value::Null if config.get("name").is_some() => String::new(),
            name => format::name(entity, name),
        };
        let lines = if name.is_empty() { vec![] } else { two_lines(&name, 12.6, 63.0) };
        let (w, h) = (63.0, SIZE + if lines.is_empty() { 0.0 } else { 12.6 + 14.8 * lines.len() as f32 });
        let spot = Self::spot(style, picture, w, h);
        let k = style.scale;
        let ring = if domain == "binary_sensor" { 0x039be5 } else { 0xdb4437 };
        let (value, unit) = format::state_parts(store, entity);
        let label = match (domain, state) {
            (_, "unavailable") => format::text(store, "badge.unavailable").to_string(),
            (_, "unknown") => format::text(store, "badge.unknown").to_string(),
            ("person" | "device_tracker", "home") => format::text(store, "badge.home").to_string(),
            ("person" | "device_tracker", "not_home") => format::text(store, "badge.not_home").to_string(),
            ("person" | "device_tracker", zone) => zone.to_string(),
            ("alarm_control_panel", "disarmed") => format::text(store, "badge.disarmed").to_string(),
            ("alarm_control_panel", "pending") => format::text(store, "badge.pending").to_string(),
            ("alarm_control_panel", "arming") => format::text(store, "badge.arming").to_string(),
            ("alarm_control_panel", "disarming") => format::text(store, "badge.disarming").to_string(),
            ("alarm_control_panel", "triggered") => format::text(store, "badge.triggered").to_string(),
            ("alarm_control_panel", _) => format::text(store, "badge.armed").to_string(),
            _ => unit,
        };
        // Units keep their case.
        let label = if entity.attr("unit_of_measurement").is_some() { label } else { label.to_uppercase() };
        let (cx, cy) = (w / 2.0 * k, SIZE / 2.0 * k);
        let circle = |r: f32| {
            let r = r * k;
            format!("M {:.2} {cy:.2} A {r:.2} {r:.2} 0 0 1 {:.2} {cy:.2} A {r:.2} {r:.2} 0 0 1 {0:.2} {cy:.2} Z", cx - r, cx + r)
        };
        let picture_of = self.entity_image(&entity.id).filter(|_| entity.attr("entity_picture").is_some());
        let mut canvas = Canvas::default();
        canvas.fill(circle(SIZE / 2.0), rgb(ring));
        canvas.fill(circle(SIZE / 2.0 - 2.1), self.palette.card);
        let ink = self.palette.text.with_alpha(0.8);
        let shows_icon = state != "unavailable"
            && matches!(domain, "alarm_control_panel" | "binary_sensor" | "device_tracker" | "person" | "scene" | "sun" | "timer");
        if picture_of.is_some() {
            // The picture follows as an item of its own.
        } else if shows_icon {
            canvas.icon(&format::icon(store, entity, &Value::Null), cx, cy, 24.0 * k, ink);
        } else {
            let value = if entity.is_missing_value() { "—".to_string() } else { value };
            let size = if value.chars().count() > 4 { 10.0 } else { 18.9 };
            canvas.text(&fit(&value, size, false, 52.5), cx, cy, size * k, ink, false, Align::Center);
        }
        for (index, line) in lines.iter().enumerate() {
            let y = (SIZE + 12.6 + 14.8 * (index as f32 + 0.5)) * k;
            let ink = style.color.unwrap_or(self.palette.text);
            canvas.text(line, cx, y + 0.5, 12.6 * k, ink, false, Align::Center);
        }
        self.canvas(spot, canvas, false, 0.0, actions);
        if let Some((key, source)) = picture_of {
            let r = (SIZE / 2.0 - 2.1) * k;
            let shown = Shown { key, source, ..Default::default() };
            let place = Rect { x: spot.x + cx - r, y: spot.y + cy - r, w: 2.0 * r, h: 2.0 * r };
            // A portrait shows its upper part.
            let mode = if self.aspect(&shown.key).is_some_and(|a| a > 1.0) { 0 } else { COVER };
            self.image(Some(shown), place, mode, false, r, style.opacity, silent());
        }
        if !label.is_empty() {
            let size = if label.chars().count() > 5 { 9.45 } else { 10.5 };
            let pad = if label.chars().count() > 5 { 6.8 } else { 9.0 };
            let label = fit(&label, size, true, SIZE - 2.0 * pad);
            let w = text_width(&label, size, true) + 2.0 * pad;
            let h = 19.8;
            let mut canvas = Canvas::default();
            canvas.fill(rounded(w * k, h * k, h / 2.0 * k), rgb(ring));
            canvas.text(&label, w / 2.0 * k, h / 2.0 * k, size * k, rgb(0xffffff), true, Align::Center);
            let place = Rect { x: spot.x + cx - w / 2.0 * k, y: spot.y + cy + (24.2 - h / 2.0) * k, w: w * k, h: h * k };
            self.canvas(place, canvas, false, 0.0, silent());
        }
    }
}

/// A rectangle with four round corners, at the origin.
fn rounded(w: f32, h: f32, r: f32) -> String {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r < 0.1 {
        return format!("M 0 0 H {w:.2} V {h:.2} H 0 Z");
    }
    let (x, y) = (w - r, h - r);
    format!(
        "M {r:.2} 0 H {x:.2} A {r:.2} {r:.2} 0 0 1 {w:.2} {r:.2} V {y:.2} A {r:.2} {r:.2} 0 0 1 {x:.2} {h:.2} \
         H {r:.2} A {r:.2} {r:.2} 0 0 1 0 {y:.2} V {r:.2} A {r:.2} {r:.2} 0 0 1 {r:.2} 0 Z"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "light.on": {"s": "on", "a": {"friendly_name": "Lamp"}},
            "light.off": {"s": "off", "a": {}},
            "sensor.t": {"s": "20.5", "a": {"unit_of_measurement": "°C", "friendly_name": "Outside temperature sensor"}},
            "camera.c": {"s": "idle", "a": {"access_token": "tok"}},
            "person.p": {"s": "home", "a": {"entity_picture": "/p.png"}},
        }}));
        store
    }

    fn build(cards: Value) -> View {
        Builder::new(&store(), 408.0, true, 0.0).view(&json!({"cards": cards}))
    }

    fn shown(config: Value) -> (String, String, u32) {
        let store = store();
        let s = Builder::new(&store, 400.0, true, 0.0).shown(&config).unwrap();
        (s.source, s.filter, s.every)
    }

    #[test]
    fn picks_image_and_filter_by_state() {
        let grey = "grayscale(100%)".to_string();
        let base = |more: Value| {
            let mut config = json!({"type": "picture-entity", "entity": "light.off", "image": "/a.png"});
            config.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            shown(config)
        };
        assert_eq!(base(json!({})), ("/a.png".into(), grey.clone(), 0));
        assert_eq!(base(json!({"entity": "light.on"})), ("/a.png".into(), String::new(), 0));
        // An image made for the state is not greyed out, a fallback is.
        assert_eq!(base(json!({"state_image": {"off": "/off.png"}})), ("/off.png".into(), String::new(), 0));
        assert_eq!(base(json!({"state_image": {"on": "/on.png"}})), ("/a.png".into(), grey, 0));
        assert_eq!(base(json!({"state_filter": {"off": "brightness(50%)"}})).1, "brightness(50%)");
        assert_eq!(base(json!({"image": {"media_content_id": "media-source://x"}})).0, "media-source://x");
        let camera = shown(json!({"type": "picture-entity", "entity": "camera.c"}));
        assert_eq!(camera, ("/api/camera_proxy/camera.c?token=tok".into(), String::new(), 10));
        let live = json!({"type": "picture-entity", "entity": "camera.c", "camera_view": "live"});
        assert_eq!(shown(live.clone()), ("/api/camera_proxy_stream/camera.c?token=tok".into(), String::new(), 10));
        // A camera that cannot do that gets still images for a while.
        let mut store = store();
        store.stills.insert("camera.c".into(), 100.0);
        for (now, path) in [(50.0, "camera_proxy"), (150.0, "camera_proxy_stream")] {
            let ui = Builder::new(&store, 800.0, true, now);
            assert_eq!(ui.shown(&live).unwrap().source, format!("/api/{path}/camera.c?token=tok"));
        }
        let dark = shown(json!({"image": "/a.png", "dark_mode_image": "/d.png", "dark_mode_filter": "invert(1)"}));
        assert_eq!(dark, ("/d.png".into(), "invert(1)".into(), 0));
    }

    /// Two cards show the same camera, and only one of them live.
    #[test]
    fn one_connection_is_enough_for_a_camera() {
        for views in [["live", "auto"], ["auto", "live"]] {
            let cards = views.map(|view| json!({"type": "picture-glance", "camera_image": "camera.c", "camera_view": view, "entities": []}));
            let view = build(json!(cards));
            assert_eq!(view.pictures.len(), 1);
            assert!(view.pictures[0].source.starts_with(CAMERA_STREAM));
        }
    }

    #[test]
    fn entities_show_their_picture() {
        let person = |more: Value| {
            let mut config = json!({"entity": "person.p"});
            config.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            config
        };
        let tile = |more: Value| {
            let mut config = person(more);
            config["type"] = "tile".into();
            build(json!([config]))
        };
        // Tiles only on request, lists always unless they have an icon of their own.
        assert!(!tile(json!({})).items[0].portrait);
        let view = tile(json!({"show_entity_picture": true}));
        assert!(view.items[0].portrait && view.items[0].radius == 12.0);
        assert_eq!(view.pictures[0].source, "/p.png");
        for list in ["entities", "glance"] {
            let view = build(json!([{"type": list, "entities": [
                "person.p", person(json!({"icon": "mdi:account"})), person(json!({"icon": "mdi:account", "image": "/other.png"})), "light.on",
            ]}]));
            let shown: Vec<_> = view.items.iter().filter(|i| matches!(i.kind, Kind::Row | Kind::Glance)).map(|i| i.portrait).collect();
            assert_eq!(shown, [true, false, true, false], "{list}");
            let sources: Vec<_> = view.pictures.iter().map(|p| p.source.as_str()).collect();
            assert_eq!(sources, ["/p.png", "/other.png"], "{list}");
        }
    }

    #[test]
    fn a_picture_that_fails_leaves_the_icon() {
        let mut store = store();
        let config = json!({"cards": [{"type": "entities", "entities": ["person.p"]}]});
        let request = Builder::new(&store, 408.0, true, 0.0).view(&config).pictures[0].clone();
        let failed = crate::store::Picture { image: None, request, natural: 0, at: 0.0, colors: None, place: Default::default(), live: false, page: false };
        store.pictures.insert("person.p".into(), failed);
        let view = Builder::new(&store, 408.0, true, 0.0).view(&config);
        assert!(view.items.iter().all(|i| !i.portrait));
        // It is still wanted, so that it is tried again.
        assert_eq!(view.pictures.len(), 1);
    }

    #[test]
    fn logos_have_a_dark_variant() {
        assert_eq!(dark_brand("/api/brands/integration/demo/icon.png?x=1"), "/api/brands/integration/demo/dark_icon.png?x=1");
        assert_eq!(dark_brand("https://brands.home-assistant.io/_/demo/logo@2x.png"), "https://brands.home-assistant.io/_/demo/dark_logo@2x.png");
        for other in ["/local/icon.png", "/api/brands/integration/demo/dark_icon.png"] {
            assert_eq!(dark_brand(other), other);
        }
    }

    #[test]
    fn glance_separates_switches_from_details() {
        let view = build(json!([{"type": "picture-glance", "image": "/a.png", "title": "Room",
            "entities": ["light.on", "sensor.t", {"entity": "light.off", "tap_action": {"action": "none"}}, "light.gone"]}]));
        let icons: Vec<_> = view.items.iter().zip(&view.actions).filter(|(i, _)| i.w == 40.0).collect();
        // Sensors come first and open their details. Lights are at the right end.
        let taps: Vec<_> = icons.iter().map(|(i, a)| (a.entity.as_deref(), a.tap["action"].as_str().unwrap(), i.tappable)).collect();
        assert_eq!(taps[0], (Some("sensor.t"), "more-info", true));
        assert_eq!(taps[1], (Some("light.on"), "toggle", true));
        assert_eq!(taps[2].1, "none");
        assert_eq!(taps[3], (None, "none", false));
        assert!(icons.windows(2).all(|w| w[1].0.x >= w[0].0.x + 40.0));
        // The picture itself has nothing to open without an entity.
        assert!(!view.items[0].tappable);
    }

    #[test]
    fn elements_are_placed_on_the_picture() {
        let at = |x: &str, y: &str| json!({"left": x, "top": y});
        let view = build(json!([{"type": "picture-elements", "image": "/a.png", "elements": [
            {"type": "state-icon", "entity": "light.on", "style": at("50%", "50%")},
            {"type": "icon", "icon": "mdi:home", "style": at("0%", "0%")},
            {"type": "state-label", "entity": "sensor.t", "prefix": "Now ", "style": at("25%", "50%")},
            {"type": "conditional", "conditions": [{"entity": "light.off", "state": "on"}], "elements": [{"type": "icon", "icon": "mdi:x"}]},
            {"type": "conditional", "conditions": [{"entity": "light.off", "state": "off"}],
                "elements": [{"type": "service-button", "title": "Go", "service": "light.turn_on", "data": {"entity_id": "light.off"}, "style": at("75%", "50%")}]},
            {"type": "custom:thing", "style": at("10%", "90%")},
        ]}]));
        let picture = view.items.iter().find(|i| i.kind == Kind::Picture).unwrap();
        let elements: Vec<_> = view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Canvas).collect();
        assert_eq!(elements.len(), 5);
        let middle = |i: &crate::Item| (i.x + i.w / 2.0 - picture.x, i.y + i.h / 2.0 - picture.y);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1;
        assert!(near(middle(elements[0].0), (picture.w / 2.0, picture.h / 2.0)));
        assert!(near(middle(elements[1].0), (0.0, 0.0)));
        // Everything is cut off at the edge of the picture.
        assert!(elements.iter().all(|(i, _)| i.clipped && i.clip_x == picture.x && i.clip_w == picture.w));
        // An icon without an entity does nothing, and can be hit well otherwise.
        assert!(!elements[1].0.tappable && elements[1].0.w == 40.0);
        assert_eq!(elements[3].1.tap["perform_action"], "light.turn_on");
        assert_eq!(elements[3].1.tap["data"]["entity_id"], "light.off");
        assert!(!elements[4].0.tappable);
    }

    #[test]
    fn long_names_get_two_lines() {
        assert_eq!(two_lines("Lamp", 12.6, 63.0), ["Lamp"]);
        let lines = two_lines("Outside temperature sensor", 12.6, 63.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "Outside");
        assert!(lines[1].ends_with('…'));
    }
}
