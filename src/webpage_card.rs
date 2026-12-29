//! The webpage card. HAloha has no web browser: it shows an address that leads
//! to a picture or to the stream of a camera, and names other pages.
//!
//! Sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, fit, wrap};
use crate::card::{Card, GridSize};
use crate::cards::{BORDER, Builder, TITLE, flag};
use crate::grid::Rect;
use crate::picture_cards::{Shown, silent};
use crate::tile_cards::filled;
use crate::{Kind, css, format};
use serde_json::Value;

const FONT: f32 = 14.0;
const LINE: f32 = 20.0;
const ICON: f32 = 36.0;
const PADDING: f32 = 16.0;

pub(crate) struct Webpage;

fn address(card: &Value) -> Result<&str, &'static str> {
    match filled(&card["url"]) {
        None => Err("URL required"),
        Some(url) if ["http://", "https://", "/"].iter().any(|start| url.starts_with(start)) => Ok(url),
        Some(_) => Err("Invalid URL"),
    }
}

/// Height of the page divided by its width.
fn ratio(card: &Value) -> f32 {
    match &card["aspect_ratio"] {
        ratio if filled(ratio).is_some() => css::aspect_ratio(ratio).unwrap_or(0.0),
        _ => 0.5,
    }
}

/// The part of an address that says whose page it is. The rest can be long or secret.
fn host(url: &str) -> &str {
    let rest = url.split_once("//").map_or("", |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.rsplit('@').next().unwrap_or("")
}

impl Card for Webpage {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        1.0 + ratio(card) * 4.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { columns: None, rows: Some(4), min_columns: 3, min_rows: 2 }
    }

    fn height(&self, _ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let title = if filled(&card["title"]).is_some() { TITLE } else { 0.0 };
        if address(card).is_err() { crate::cards::ROW } else { title + (width - BORDER) * ratio(card) + BORDER }
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let url = match address(card) {
            Ok(url) => url,
            Err(problem) => return ui.notice(area, problem),
        };
        if !flag(&card["hide_background"], false) {
            ui.passive(Kind::Surface, area, |_| {});
        }
        let title = filled(&card["title"]).is_some();
        let top = if title { TITLE } else { 0.0 };
        if title {
            ui.title(card, Rect { x: area.x + 1.0, h: TITLE, ..area }, 19.2);
        }
        let edge = BORDER / 2.0;
        let inner = Rect { x: area.x + edge, y: area.y + edge + top, w: area.w - BORDER, h: area.h - BORDER - top };
        if inner.h > 1.0 {
            ui.page(url, inner, title);
        }
    }
}

impl Builder<'_> {
    fn page(&mut self, url: &str, area: Rect, title: bool) {
        let store = self.context.store;
        let shown = Shown { key: url.into(), source: url.into(), ..Default::default() };
        let known = store.pictures.get(url);
        if let Some(known) = known.filter(|p| p.image.is_none()) {
            // Still ask for it, so that it appears once it can be loaded.
            self.want(&shown, area.w);
            let (icon, text) = if known.page { ("mdi:web-off", "no_webpage") } else { ("mdi:image-broken-variant", "image_failed") };
            return self.page_note(icon, format::text(store, text), host(url), area);
        }
        let Some(((w, aspect), image)) = self.image_size(url).zip(store.picture(url, "")) else { return self.want(&shown, area.w) };
        // A browser shows small pictures in the corner. Larger ones get smaller here instead of scrolling.
        let small = w <= area.w && w * aspect <= area.h;
        let width = if small { w } else { area.w.min(area.h / aspect) };
        self.want(&shown, width);
        let place = if small { Rect { w, h: w * aspect, ..area } } else { area };
        let radius = self.corner();
        self.push(Kind::Picture, place, |item| {
            item.radius = radius;
            item.opacity = 1.0;
            item.fit = 2;
            item.picture_height = place.h;
            item.square_top = title;
            item.square_bottom = place.h < area.h - radius;
            item.picture = image;
        }, silent());
    }

    fn page_note(&mut self, icon: &str, text: &str, host: &str, area: Rect) {
        let width = area.w - 2.0 * PADDING;
        let mut lines = wrap(text, FONT, width);
        if !host.is_empty() {
            lines.push(fit(host, FONT, false, width));
        }
        // Without enough room, the text is worth more than the icon.
        let icon_room = if area.h >= lines.len() as f32 * LINE + ICON + 2.0 * PADDING { ICON + 8.0 } else { 0.0 };
        let height = icon_room + lines.len() as f32 * LINE;
        let mut y = (area.h - height) / 2.0;
        let mut canvas = Canvas::default();
        if icon_room > 0.0 {
            canvas.icon(&format::glyph(icon), area.w / 2.0, y + ICON / 2.0, ICON, self.palette.secondary);
        }
        y += icon_room + LINE / 2.0;
        for line in lines {
            canvas.text(&line, area.w / 2.0, y, FONT, self.palette.secondary, false, Align::Center);
            y += LINE;
        }
        self.canvas(area, canvas, false, 0.0, silent());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::pictures::{Place, Request};
    use crate::store::{Picture, Store};
    use serde_json::json;
    use slint::Model;

    const URL: &str = "http://me:secret@cam.local:81/stream?token=1";

    fn view(store: &Store, mut card: Value) -> View {
        card["type"] = "iframe".into();
        Builder::new(store, 440.0, true, 0.0).view(&json!({"cards": [card]}))
    }

    /// The width of the card, without its borders, is 422 pixels.
    fn store(size: Option<(u32, u32)>, page: bool) -> Store {
        let mut store = Store::new("en");
        let request = Request { key: URL.into(), source: URL.into(), width: 422, every: 0, colors: false, fit: None };
        let image = size.map(|(w, h)| slint::Image::from_rgb8(slint::SharedPixelBuffer::new(w, h)));
        let picture = Picture { request, image, natural: size.map_or(0, |s| s.0), colors: None, place: Place::default(), at: 1.0, live: false, page };
        store.pictures.insert(URL.into(), picture);
        store
    }

    #[test]
    fn has_the_size_of_the_original() {
        let store = Store::new("en");
        let height = |card: Value| view(&store, card).items[0].h;
        assert_eq!(height(json!({"url": URL})), 213.0);
        assert_eq!(height(json!({"url": URL, "aspect_ratio": "100%"})), 424.0);
        assert_eq!(height(json!({"url": URL, "aspect_ratio": "2x1", "title": "Cam"})), 213.0 + TITLE);
        assert_eq!(Webpage.grid_size(&json!({})).rows, Some(4));
        assert_eq!(view(&store, json!({})).items[0].primary, "URL required");
        for url in ["javascript:alert(1)", "file:///etc/passwd", "page.html"] {
            assert_eq!(view(&store, json!({"url": url})).items[0].primary, "Invalid URL");
        }
        // Until the answer is there, the card is empty.
        let empty = view(&store, json!({"url": URL}));
        assert_eq!((empty.items.len(), empty.pictures[0].source.as_str(), empty.pictures[0].width), (1, URL, 422));
        assert!(view(&store, json!({"url": URL, "hide_background": true})).items.is_empty());
    }

    #[test]
    fn small_pictures_stay_small() {
        let place = |size, card: Value| {
            let view = view(&store(Some(size), false), card);
            let item = view.items.iter().find(|i| i.kind == Kind::Picture).unwrap();
            (item.x, item.y, item.w, item.h, view.pictures[0].width)
        };
        assert_eq!(place((60, 40), json!({"url": URL})), (9.0, 9.0, 60.0, 40.0, 60));
        assert_eq!(place((1920, 1080), json!({"url": URL})), (9.0, 9.0, 422.0, 211.0, 375));
        assert_eq!(place((1920, 1080), json!({"url": URL, "title": "Cam"})).1, 9.0 + TITLE);
    }

    #[test]
    fn says_what_cannot_be_shown() {
        let texts = |page| {
            let view = view(&store(None, page), json!({"url": URL}));
            view.items[1].labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>()
        };
        // The address itself may be secret.
        assert_eq!(texts(true), ["Web pages cannot be shown here", "cam.local:81"]);
        assert_eq!(texts(false), ["The image cannot be loaded", "cam.local:81"]);
        assert_eq!((host("/local/a.html"), host("https://a.b")), ("", "a.b"));
    }
}
