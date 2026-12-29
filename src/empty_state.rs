//! A card with a large icon, a text and buttons, and the buttons of Home Assistant.
//!
//! Colours and sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, Face, block, fit, rgb, styled_width, wrap, wrap_styled};
use crate::card::{Card, GridSize};
use crate::cards::{BORDER, Builder, flag, is_action};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::tile_cards::filled;
use serde_json::Value;
use slint::Color;

const FONT: f32 = 14.0;
const LINE: f32 = 22.4;
const TITLE: f32 = 20.0;
const TITLE_LINE: f32 = 32.0;
const ICON: f32 = 64.0;
const GAP: f32 = 16.0;
const TOP: f32 = 32.0;
const WIDEST: f32 = 640.0;
/// Between two buttons.
const APART: f32 = 8.0;
pub(crate) const HIGH: f32 = 40.0;
/// Room that an icon takes in a button.
const START: f32 = 20.3;

pub(crate) struct EmptyState;

/// How a button looks.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Look {
    Accent,
    Filled,
    Outlined,
    Plain,
}

/// Colours of a full button, of a pale one, of the text on that, and of a line, in the dark and the light theme.
type Tones = [(u32, u32); 4];

const BRAND: Tones = [(0x009ac7, 0x009ac7), (0x002e3e, 0xdff3fc), (0x37c8fd, 0x009ac7), (0x009ac7, 0x009ac7)];

fn tones(variant: &str) -> Tones {
    match variant {
        "neutral" => [(0x989898, 0x5e5e5e), (0x202020, 0xe6e6e6), (0x989898, 0x5e5e5e), (0xb1b1b1, 0x5e5e5e)],
        "danger" => [(0xb30532, 0xdc3146), (0x3e0913, 0xffdedc), (0xf3676c, 0xb30532), (0xdc3146, 0xb30532)],
        "warning" => [(0x9d3800, 0xff9342), (0x3b0f00, 0xffe0c8), (0xff9342, 0xc94e00), (0xc94e00, 0x9d3800)],
        "success" => [(0x036730, 0x00883c), (0x052310, 0xc2f2c1), (0x00ac49, 0x036730), (0x036730, 0x036730)],
        _ => BRAND,
    }
}

/// A button without its place.
pub(crate) struct HaButton<'t> {
    pub text: &'t str,
    pub icon: Option<&'t str>,
    pub variant: &'t str,
    pub look: Look,
    /// `None` if it cannot be used now.
    pub press: Option<Press>,
}

impl HaButton<'_> {
    pub fn width(&self) -> f32 {
        styled_width(self.text, FONT, Face::Medium) + 34.2 + if self.icon.is_some() { START } else { 0.0 }
    }

    /// The text is in the middle of `area`.
    pub fn draw(self, canvas: &mut Canvas, area: Rect, dark: bool) {
        let [full, pale, ink, line] = tones(self.variant).map(|(a, b)| rgb(if dark { a } else { b }));
        let r = area.h / 2.0;
        let shape = || block(area.x, area.y, area.w, area.h, r, r);
        let enabled = self.press.is_some();
        let grey = |a: u32, b: u32| rgb(if dark { a } else { b });
        let ink: Color = match self.look {
            _ if !enabled => grey(0x7a7a7a, 0x989898),
            Look::Accent => rgb(0xffffff),
            _ => ink,
        };
        match self.look {
            Look::Accent | Look::Filled if !enabled => canvas.fill(shape(), grey(0x363636, 0xe6e6e6)),
            Look::Accent => canvas.fill(shape(), full),
            Look::Filled => canvas.fill(shape(), pale),
            Look::Outlined => canvas.stroke(block(area.x + 0.5, area.y + 0.5, area.w - 1.0, area.h - 1.0, r, r), line, 1.0),
            Look::Plain => {}
        }
        let middle = area.y + r;
        let start = if self.icon.is_some() { START } else { 0.0 };
        let text = fit(self.text, FONT, true, area.w - 24.0 - start);
        let x = area.x + (area.w - start - styled_width(&text, FONT, Face::Medium)) / 2.0;
        if let Some(icon) = self.icon {
            canvas.icon(&format::glyph(icon), x + 3.6, middle, 24.0, ink);
        }
        canvas.text(&text, x + start, middle, FONT, ink, true, Align::Left);
        if let Some(press) = self.press {
            canvas.hit(area, r, press);
        }
    }
}

fn buttons(card: &Value) -> Vec<HaButton<'_>> {
    let button = |button: &'_ Value| {
        let action = &button["tap_action"];
        (action.clone(), is_action(action))
    };
    card["buttons"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| {
            let (action, works) = button(b);
            HaButton {
                text: b["text"].as_str().unwrap_or(""),
                icon: filled(&b["icon"]),
                variant: b["variant"].as_str().unwrap_or("brand"),
                look: match b["appearance"].as_str() {
                    Some("filled") => Look::Filled,
                    Some("outlined") => Look::Outlined,
                    Some("plain") => Look::Plain,
                    _ => Look::Accent,
                },
                press: Some(if works { Press::Act(action) } else { Press::Nothing }),
            }
        })
        .collect()
}

/// Buttons in lines, each with its width.
fn lines(buttons: Vec<HaButton<'_>>, w: f32) -> Vec<(f32, Vec<HaButton<'_>>)> {
    let mut lines: Vec<(f32, Vec<HaButton>)> = vec![];
    for button in buttons {
        let width = button.width().min(w);
        match lines.last_mut() {
            Some((used, line)) if *used + APART + width <= w => {
                *used += APART + width;
                line.push(button);
            }
            _ => lines.push((width, vec![button])),
        }
    }
    lines
}

fn is_bare(card: &Value) -> bool {
    flag(&card["content_only"], false)
}

/// The parts of the card from the top, and their height.
fn content(ui: &Builder, card: &Value, area: Rect) -> (Canvas, f32) {
    let palette = &ui.palette;
    let mut canvas = Canvas::default();
    let w = (area.w - BORDER).min(WIDEST) - 32.0;
    let middle = area.x + area.w / 2.0;
    let mut y = area.y;
    if let Some(icon) = filled(&card["icon"]) {
        let color = filled(&card["icon_color"]).and_then(|name| ui.any_color(name)).unwrap_or(palette.secondary);
        canvas.icon(&format::glyph(icon), middle, y + ICON / 2.0, ICON, color);
        y += ICON + GAP;
    }
    if let Some(title) = filled(&card["title"]) {
        for line in wrap_styled(title, TITLE, w, Face::Medium) {
            canvas.text(&line, middle, y + TITLE_LINE / 2.0, TITLE, palette.text, true, Align::Center);
            y += TITLE_LINE;
        }
        y += GAP;
    }
    if let Some(text) = filled(&card["content"]) {
        for line in wrap(text, FONT, w) {
            canvas.text(&line, middle, y + LINE / 2.0, FONT, palette.secondary, false, Align::Center);
            y += LINE;
        }
        y += GAP;
    }
    let lines = lines(buttons(card), w);
    let any = !lines.is_empty();
    for (used, line) in lines {
        let mut x = middle - used / 2.0;
        for button in line {
            let width = button.width().min(w);
            button.draw(&mut canvas, Rect { x, y, w: width, h: HIGH }, ui.dark);
            x += width + APART;
        }
        y += HIGH + APART;
    }
    let end = if any { APART } else if y > area.y { GAP } else { 0.0 };
    (canvas, y - end - area.y)
}

impl Card for EmptyState {
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        2.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize::default()
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let border = if is_bare(card) { 0.0 } else { BORDER };
        content(ui, card, Rect { w: width, ..Default::default() }).1 + 2.0 * TOP + border
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let height = content(ui, card, Rect { w: area.w, ..Default::default() }).1;
        // In more room, it stays in the middle.
        let y = ((area.h - height) / 2.0).max(TOP);
        let (canvas, _) = content(ui, card, Rect { x: 0.0, y, ..area });
        ui.canvas(area, canvas, !is_bare(card), 0.0, silent());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;
    use serde_json::json;
    use slint::Model;

    fn view(card: Value, w: f32) -> View {
        Builder::new(&Store::new("en"), w, true, 0.0).view(&json!({"type": "sections", "max_columns": 1, "sections": [{"cards": [card]}]}))
    }

    #[test]
    fn has_the_size_of_the_original() {
        let card = json!({"type": "empty-state", "icon": "mdi:home", "title": "Welcome", "content": "This is an empty state card with a text that is long enough for two lines.", "buttons": [
            {"text": "Go", "icon": "mdi:plus", "tap_action": {"action": "navigate", "navigation_path": "/a"}},
            {"text": "Filled", "appearance": "filled", "variant": "danger", "tap_action": {"action": "none"}},
            {"text": "Plain", "appearance": "plain"}, {"text": "Outlined", "appearance": "outlined"}, {"text": "Success", "variant": "success"},
        ]});
        let store = Store::new("en");
        let mut ui = Builder::new(&store, 424.0, true, 0.0);
        assert!((EmptyState.height(&mut ui, &card, 424.0) - 342.8).abs() < 0.1);
        assert_eq!(EmptyState.height(&mut ui, &json!({"title": "A", "content_only": true}), 424.0), 96.0);
        assert_eq!(EmptyState.height(&mut ui, &json!({}), 424.0), 66.0);
        let shown = view(card, 440.0);
        let item = &shown.items[0];
        assert!(item.surface && item.hits.row_count() == 5);
        assert!(matches!(&shown.actions[0].presses[0], Press::Act(action) if action["action"] == "navigate"));
        assert_eq!(shown.actions[0].presses[1], Press::Nothing);
        assert!(!view(json!({"type": "empty-state", "title": "A", "content_only": true}), 440.0).items[0].surface);
    }
}
