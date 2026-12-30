//! The clock card, with digits or with hands, and the date card.

use crate::Kind;
use crate::canvas::{Align, Canvas, Face, arc, fit, rgb, styled_width, text_width, turned, wrap_styled};
use crate::card::{Card, GridSize};
use crate::cards::{BORDER, Builder, flag};
use crate::clock_text::{self, Moment};
use crate::grid::Rect;
use chrono::{NaiveDateTime, Timelike};
use serde_json::Value;
use slint::Color;

/// Milliseconds between two steps of what moves smoothly, and of a hand that ticks.
const SMOOTH: u64 = 200;
const TICK: u64 = 1000;
const CONDENSED: f32 = 1.2;

#[derive(Clone, Copy, PartialEq)]
enum Size {
    Small,
    Medium,
    Large,
}

impl Size {
    fn of(value: &Value) -> Self {
        match value.as_str() {
            Some("medium") => Self::Medium,
            Some("large") => Self::Large,
            _ => Self::Small,
        }
    }

    fn pick<T>(self, small: T, medium: T, large: T) -> T {
        match self {
            Self::Small => small,
            Self::Medium => medium,
            Self::Large => large,
        }
    }

    /// Padding above and beside the content, and the gap below the title.
    fn space(self) -> (f32, f32, f32) {
        self.pick((6.0, 8.0, 6.0), (16.0, 16.0, 12.0), (16.0, 16.0, 12.0))
    }

    fn title(self) -> f32 {
        self.pick(14.0, 16.0, 24.0)
    }
}

pub(crate) struct Clock;
pub(crate) struct Date;

fn is_analog(card: &Value) -> bool {
    card["clock_style"] == "analog"
}

fn has_title(card: &Value) -> bool {
    !card["title"].is_null()
}

/// Title and gap.
fn head(card: &Value, size: Size) -> f32 {
    if has_title(card) { size.title() * CONDENSED + size.space().2 } else { 0.0 }
}

fn grid_size(columns: usize, rows: usize, min_columns: usize, min_rows: usize) -> GridSize {
    GridSize { columns: Some(columns), rows: Some(rows), min_columns, min_rows }
}

impl Card for Clock {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        // Without a size it counts as higher, although it looks the same.
        if card["clock_size"] == "small" { 1.0 } else { 2.0 }
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let (size, title) = (Size::of(&card["clock_size"]), usize::from(has_title(card) && card["title"] != ""));
        if is_analog(card) {
            let rows = size.pick(2, 3, 4);
            grid_size(6, rows, size.pick(2, 5, 6), rows + title)
        } else {
            grid_size(6, size.pick(1, 2, 2), size.pick(3, 4, 6), size.pick(1, 1 + title, 2))
        }
    }

    fn height(&self, _ui: &mut Builder, card: &Value, _width: f32) -> f32 {
        let size = Size::of(&card["clock_size"]);
        let body = if is_analog(card) { dial_size(size) } else { digits_height(card, size) };
        let border = if flag(&card["no_background"], false) { 0.0 } else { BORDER };
        head(card, size) + body + 2.0 * size.space().0 + border
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let now = match clock_text::moment(card, ui.now) {
            Moment::At(at) => at,
            Moment::UnknownZone(text) => return ui.notice(area, &text),
        };
        let size = Size::of(&card["clock_size"]);
        ui.clock_surface(card, area);
        if is_analog(card) {
            let body = ui.clock_title(card, area, size, dial_size(size), 0.0);
            ui.still(body, |ui| ui.analog(card, body, size, now));
        } else {
            let body = ui.clock_title(card, area, size, digits_height(card, size), 0.0);
            ui.digital(card, body, size, now);
        }
    }
}

const DATE_SIZES: (f32, f32, f32) = (20.0, 28.0, 40.0);

fn date_lines(ui: &Builder, card: &Value, size: Size, width: f32) -> Vec<String> {
    let store = ui.context.store;
    let text = match clock_text::moment(card, ui.now) {
        Moment::UnknownZone(_) => return vec![],
        Moment::At(at) if clock_text::has_date(card) => clock_text::date(store, card, at),
        Moment::At(at) => clock_text::default_date(store, at),
    };
    let font = size.pick(DATE_SIZES.0, DATE_SIZES.1, DATE_SIZES.2);
    let room = width - BORDER - 2.0 * size.space().1;
    text.split('\n')
        .flat_map(|line| {
            let lines = wrap_styled(line, font, room, Face::Medium);
            if lines.is_empty() { vec![String::new()] } else { lines }
        })
        .map(|line| fit(&line, font, true, room))
        .collect()
}

impl Card for Date {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        Size::of(&card["date_size"]).pick(1.0, 2.0, 2.0)
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        let (size, title) = (Size::of(&card["date_size"]), usize::from(has_title(card) && card["title"] != ""));
        grid_size(6, size.pick(1, 2, 2), size.pick(4, 5, 6), size.pick(1, 1 + title, 2))
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let size = Size::of(&card["date_size"]);
        let line = size.pick(DATE_SIZES.0, DATE_SIZES.1, DATE_SIZES.2) * CONDENSED;
        let border = if flag(&card["no_background"], false) { 0.0 } else { BORDER };
        let lines = date_lines(ui, card, size, width).len().max(1) as f32;
        head(card, size) + lines * line + 2.0 * size.space().0 + border
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if let Moment::UnknownZone(text) = clock_text::moment(card, ui.now) {
            return ui.notice(area, &text);
        }
        let size = Size::of(&card["date_size"]);
        let font = size.pick(DATE_SIZES.0, DATE_SIZES.1, DATE_SIZES.2);
        let lines = date_lines(ui, card, size, area.w);
        let height = lines.len() as f32 * font * CONDENSED;
        ui.clock_surface(card, area);
        let body = ui.clock_title(card, area, size, height, height);
        // Some languages have high marks, but nothing leaves the card.
        let spare = 0.3 * font;
        let end = (body.y + body.h + spare).min(area.y + area.h - BORDER / 2.0);
        let body = Rect { y: body.y - spare, h: end - body.y + spare, ..body };
        let mut canvas = Canvas::default();
        for (index, line) in lines.iter().enumerate() {
            let y = spare + (index as f32 + 0.5) * font * CONDENSED;
            canvas.text(line, body.w / 2.0, y, font, ui.palette.text, true, Align::Center);
        }
        ui.drawing(body, canvas);
    }
}

fn dial_size(size: Size) -> f32 {
    size.pick(100.0, 160.0, 220.0)
}

fn digits_height(card: &Value, size: Size) -> f32 {
    let time = 0.8 * size.pick(24.0, 48.0, 64.0);
    if !clock_text::has_date(card) {
        return time;
    }
    let breaks = card["date_format"].as_array().into_iter().flatten().filter(|p| *p == "separator-new-line").count();
    time + 4.0 + (breaks + 1) as f32 * 1.1 * size.pick(12.0, 16.0, 24.0)
}

/// A hand with round ends, from the centre outwards. Degrees start at the top.
fn hand(center: f32, degrees: f32, length: f32, width: f32) -> String {
    let (sin, cos) = degrees.to_radians().sin_cos();
    // `out` is the distance from the centre, `side` that from the middle of the hand.
    let at = |side: f32, out: f32| format!("{:.2} {:.2}", center + side * cos + out * sin, center + side * sin - out * cos);
    let r = width / 2.0;
    format!(
        "M {} L {} A {r} {r} 0 0 1 {} L {} A {r} {r} 0 0 1 {} Z",
        at(-r, r), at(-r, length - r), at(r, length - r), at(r, r), at(-r, r)
    )
}

impl Builder<'_> {
    fn clock_surface(&mut self, card: &Value, area: Rect) {
        if !flag(&card["no_background"], false) {
            self.passive(Kind::Surface, area, |_| ());
        }
    }

    fn drawing(&mut self, area: Rect, canvas: Canvas) {
        self.passive(Kind::Canvas, area, |_| ());
        self.fill_last(canvas);
    }

    /// Draws the title and returns the area for the rest. Without enough space
    /// the title gets lower, and so does the part `soft` of the body.
    fn clock_title(&mut self, card: &Value, area: Rect, size: Size, body: f32, soft: f32) -> Rect {
        let edge = if flag(&card["no_background"], false) { 0.0 } else { BORDER / 2.0 };
        let (above, beside, gap) = size.space();
        let title = if has_title(card) { size.title() * CONDENSED } else { 0.0 };
        let gap = if has_title(card) { gap } else { 0.0 };
        let room = area.h - 2.0 * (edge + above);
        let missing = (title + gap + body - room).max(0.0);
        let part = if title + soft > 0.0 { (1.0 - missing / (title + soft)).max(0.0) } else { 1.0 };
        let (title_h, body_h) = (title * part, body - soft + soft * part);
        let (x, w) = (area.x + edge + beside, (area.w - 2.0 * (edge + beside)).max(1.0));
        let top = area.y + edge + above + (room - title_h - gap - body_h) / 2.0;
        if title_h > 0.5 {
            let text = card["title"].as_str().map_or_else(|| card["title"].to_string(), str::to_string);
            let mut canvas = Canvas::default();
            let text = fit(&text, size.title(), false, w);
            canvas.text(&text, w / 2.0, title / 2.0, size.title(), self.palette.text, false, Align::Center);
            self.drawing(Rect { x, y: top, w, h: title_h }, canvas);
        }
        Rect { x, y: top + title_h + gap, w, h: body_h }
    }

    /// Something in the view moves, and needs an update after this time.
    pub(crate) fn beats(&mut self, milliseconds: u64) {
        self.beat = Some(self.beat.map_or(milliseconds, |b| b.min(milliseconds)));
    }

    /// A line that moves to and fro if it is too long, at so many pixels per second.
    fn marquee(&mut self, text: &str, area: Rect, font: f32, color: Color, face: Face, speed: f32) {
        let long = styled_width(text, font, face) > area.w + 0.5;
        // Some letters reach below their line.
        let area = Rect { y: area.y - 0.1 * font, h: area.h + 0.2 * font, ..area };
        self.passive(Kind::Marquee, area, |item| {
            item.primary = text.into();
            item.icon_size = font;
            item.color = color;
            item.vertical = face == Face::Medium;
            item.offset = if long { speed } else { 0.0 };
        });
        if long {
            self.beats(SMOOTH);
        }
    }

    fn digital(&mut self, card: &Value, area: Rect, size: Size, now: NaiveDateTime) {
        let store = self.context.store;
        let color = self.palette.text;
        let (hour, minute, second, half) = clock_text::time(store, card, now);
        let second = Some(second).filter(|_| flag(&card["show_seconds"], false));
        self.ticking |= second.is_some();
        let font = size.pick(24.0, 48.0, 64.0);
        let small = size.pick(10.0, 16.0, 24.0);
        let margin = size.pick(4.0, 6.0, 8.0);
        let wide = |text: &str, font: f32| text_width(text, font, true);
        let side = [second.as_deref(), half].into_iter().flatten().map(|t| margin + wide(t, small)).fold(0.0, f32::max);
        let colon = wide(":", font);
        let width = wide(&hour, font) + 4.0 + colon + wide(&minute, font) + side;

        let mut canvas = Canvas::default();
        let height = 0.8 * font;
        // A time that is too long sticks out at both sides.
        let room = area.w.max(width);
        let mut x = (room - width) / 2.0;
        x += canvas.text(&hour, x, height / 2.0, font, color, true, Align::Left) + 2.0;
        x += canvas.text(":", x, height / 2.0, font, color, true, Align::Left) + 2.0;
        x += canvas.text(&minute, x, height / 2.0, font, color, true, Align::Left) + margin;
        // Two rows beside the time. What is left of its height is for an empty
        // row, or else for both.
        let rows = [second.is_some(), half.is_some()].map(|used| if used { 0.9 * small } else { 0.0 });
        let spare = if second.is_some() && half.is_some() { (height - rows[0] - rows[1]) / 2.0 } else { 0.0 };
        if let Some(second) = second {
            canvas.text(&second, x, (rows[0] + spare) / 2.0, small, color.with_alpha(0.4), true, Align::Left);
        }
        if let Some(half) = half {
            canvas.text(half, x, height - (rows[1] + spare) / 2.0, small, color.with_alpha(0.6), true, Align::Left);
        }
        self.still(area, |ui| ui.drawing(Rect { x: area.x - (room - area.w) / 2.0, w: room, h: height, ..area }, canvas));

        if clock_text::has_date(card) {
            let font = size.pick(12.0, 16.0, 24.0);
            for (index, line) in clock_text::date(store, card, now).split('\n').enumerate() {
                // The marks of Thai letters need more than the line.
                let place = Rect { y: area.y + height + 4.0 + index as f32 * 1.1 * font - 0.3 * font, h: 1.7 * font, ..area };
                self.marquee(line, place, font, color.with_alpha(0.8), Face::Regular, 10.0);
            }
        }
    }

    fn analog(&mut self, card: &Value, area: Rect, size: Size, now: NaiveDateTime) {
        let store = self.context.store;
        let color = self.palette.text;
        let full = dial_size(size);
        let center = full / 2.0;
        let area = Rect { x: area.x + (area.w - full) / 2.0, w: full, h: full, ..area };
        let mut canvas = Canvas::default();
        let mut radius = center;
        if flag(&card["border"], false) {
            canvas.stroke(arc(center, center, center - 1.0, 0.0, 360.0), self.palette.divider, 2.0);
            radius -= 2.0;
        }
        let style: Vec<&str> = card["face_style"].as_str().unwrap_or("").split('_').collect();
        let (roman, digits) = (style.contains(&"roman"), style.contains(&"numbers"));
        let step = match card["ticks"].as_str() {
            None | Some("" | "hour") => 5,
            Some("quarter") => 15,
            Some("minute") => 1,
            _ => 60,
        };
        // Few shapes, because all are drawn again below a moving hand.
        let (mut long, mut short, mut letters) = (String::new(), String::new(), String::new());
        for minute in (0..60).step_by(step).take_while(|_| step < 60) {
            let degrees = minute as f32 * 6.0;
            let (sin, cos) = degrees.to_radians().sin_cos();
            let hour = minute % 5 == 0;
            let length = full * match (hour, roman || digits) {
                (true, true) => 0.03,
                (true, false) => 0.07,
                (false, true) => 0.015,
                (false, false) => 0.04,
            };
            let at = |r: f32| format!("{:.2} {:.2}", center + r * sin, center - r * cos);
            let ticks = if hour { &mut long } else { &mut short };
            *ticks += &format!("M {} L {} ", at(radius), at(radius - length));
            if hour && (roman || digits) {
                const ROMAN: [&str; 12] = ["XII", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI"];
                let index = minute / 5;
                let text = if roman { ROMAN[index].to_string() } else { if index == 0 { 12 } else { index }.to_string() };
                let font = match card["clock_size"].as_str() {
                    Some("small") => 12.0,
                    Some("large") => 16.0,
                    _ => 14.0,
                };
                let r = radius - 0.85 * CONDENSED * font;
                let (x, y) = (center + r * sin, center - r * cos);
                if style.contains(&"upright") || index == 0 {
                    canvas.text(&text, x, y, font, color.with_alpha(0.8), true, Align::Center);
                } else {
                    letters += &turned(&text, x, y, font, Face::Medium, degrees);
                }
            }
        }
        for (ticks, width, opacity) in [(long, 2.0, 0.8), (short, 1.0, 0.5)] {
            if !ticks.is_empty() {
                canvas.stroke(ticks, color.with_alpha(opacity), width);
            }
        }
        if !letters.is_empty() {
            canvas.fill(letters, color.with_alpha(0.8));
        }
        let seconds = now.second() as f32 + now.nanosecond() as f32 / 1e9;
        let minutes = now.minute() as f32 + seconds / 60.0;
        let hours = (now.hour() % 12) as f32 + minutes / 60.0;
        let shadow = |canvas: &mut Canvas, degrees: f32, length: f32, width: f32, blur: f32| {
            for (more, alpha) in [(blur, 0.035), (2.0 * blur, 0.02)] {
                canvas.fill(hand(center, degrees, length + more / 2.0, width + more), Color::from_argb_f32(alpha, 0.0, 0.0, 0.0));
            }
        };
        self.drawing(area, canvas);

        if clock_text::has_date(card) {
            let small = size == Size::Small && clock_text::is_long(card);
            let font = if small { 10.0 } else { size.pick(12.0, 16.0, 20.0) };
            let line = if small { font } else { font * CONDENSED };
            let inner = 2.0 * radius;
            let width = if small { 0.45 * inner } else { inner };
            let middle = area.y + center - radius + if small { 0.66 } else { 0.68 } * inner;
            let text = clock_text::date(store, card, now);
            let top = middle - text.split('\n').count() as f32 * line / 2.0;
            for (index, text) in text.split('\n').enumerate() {
                let place = Rect { x: area.x + center - width / 2.0, y: top + index as f32 * line, w: width, h: line };
                self.marquee(text, place, font, color.with_alpha(0.8), Face::Medium, 5.0);
            }
        }

        let mut canvas = Canvas::default();
        shadow(&mut canvas, hours * 30.0, full * 0.25, 4.0, 6.0);
        canvas.fill(hand(center, hours * 30.0, full * 0.25, 4.0), color);
        self.drawing(area, canvas);
        if flag(&card["show_seconds"], false) {
            let ticks = card["seconds_motion"] == "tick";
            let red = rgb(if self.dark { 0xdc3146 } else { 0xfd8f90 }).with_alpha(0.8);
            self.passive(Kind::Hand, area, |item| {
                item.tail = full * 0.42;
                item.color = red;
                item.vertical = ticks;
            });
            self.beats(if ticks { TICK } else { SMOOTH });
        }
        let mut canvas = Canvas::default();
        canvas.fill(arc(center, center, 4.0, 0.0, 360.0) + " Z", color);
        shadow(&mut canvas, minutes * 6.0, full * 0.35, 3.0, 4.0);
        canvas.fill(hand(center, minutes * 6.0, full * 0.35, 3.0), color.with_alpha(0.9));
        self.drawing(area, canvas);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::find;
    use crate::cards::View;
    use crate::store::Store;
    use serde_json::json;
    use slint::Model;

    /// The 5th of January 2026, 12:04:09 in UTC.
    const NOW: f64 = 1_767_614_649.0;

    fn view(language: &str, width: f32, mut card: Value) -> View {
        card["time_zone"] = or_utc(&card["time_zone"]);
        Builder::new(&Store::new(language), width, true, NOW).view(&json!({"cards": [card]}))
    }

    fn or_utc(zone: &Value) -> Value {
        if zone.is_null() { "UTC".into() } else { zone.clone() }
    }

    fn texts(view: &View) -> Vec<String> {
        let labels = |i: &crate::Item| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>();
        view.items.iter().flat_map(|i| if i.kind == Kind::Marquee { vec![i.primary.to_string()] } else { labels(i) }).collect()
    }

    #[test]
    fn digits_only_tick_with_seconds() {
        let clock = view("de", 400.0, json!({"type": "clock", "title": "Berlin", "date_format": "short"}));
        assert_eq!(texts(&clock), ["Berlin", "12", ":", "04", "05.01.26"]);
        assert!(!clock.ticking && clock.beat.is_none());
        let clock = view("en", 400.0, json!({"type": "clock", "show_seconds": true, "no_background": true}));
        assert_eq!(texts(&clock), ["12", ":", "04", "09", "PM"]);
        assert!(clock.ticking && clock.items.iter().all(|i| i.kind != Kind::Surface));
        let wrong = view("en", 400.0, json!({"type": "clock", "time_zone": "Mars/Base"}));
        assert_eq!(wrong.items[0].primary, "Invalid time zone: Mars/Base");
    }

    #[test]
    fn hands_move_without_new_views() {
        let clock = |more: Value| {
            let mut card = json!({"type": "clock", "clock_style": "analog"});
            card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            view("de", 400.0, card)
        };
        assert_eq!(clock(json!({})).beat, None);
        let smooth = clock(json!({"show_seconds": true}));
        assert_eq!((smooth.beat, smooth.ticking), (Some(SMOOTH), false));
        assert_eq!(clock(json!({"show_seconds": true, "seconds_motion": "tick"})).beat, Some(TICK));
        // A long date moves in a small clock.
        assert_eq!(clock(json!({"date_format": "full"})).beat, Some(SMOOTH));
        assert_eq!(clock(json!({"date_format": "short"})).beat, None);
        let shapes = |ticks: &str| clock(json!({"ticks": ticks})).items[1].shapes.iter().map(|s| s.commands.matches('M').count()).sum::<usize>();
        assert_eq!(["none", "quarter", "hour", "minute"].map(shapes), [0, 4, 12, 60]);
        let numbers = clock(json!({"face_style": "numbers_upright"}));
        assert_eq!(texts(&numbers)[..3], ["12", "1", "2"]);
    }

    #[test]
    fn dates_wrap_and_stay_in_their_card() {
        let card = |size: &str| json!({"type": "date", "date_size": size, "title": "Today"});
        let wide = view("de", 480.0, card("small"));
        assert_eq!(texts(&wide), ["Today", "Montag, 5. Januar"]);
        let narrow = view("de", 200.0, card("large"));
        assert_eq!(texts(&narrow), ["Today", "Montag,", "5.", "Januar"]);
        assert!(narrow.items.iter().all(|i| i.y >= 0.0 && i.y + i.h <= narrow.height));
        // In too low a card, the title and the date get lower together.
        let section = json!({"sections": [{"cards": [{"type": "date", "title": "A", "date_format": ["day-numeric", "separator-new-line", "year-numeric"], "time_zone": "UTC"}]}]});
        let view = Builder::new(&Store::new("de"), 400.0, true, NOW).view(&section);
        let (surface, title, body) = (&view.items[0], &view.items[1], &view.items[2]);
        assert_eq!(surface.h, 56.0);
        // The date has some space above it for high marks.
        let date = body.h - 6.0;
        assert!(title.h < 16.8 && date < 48.0 && body.y + body.h <= surface.y + surface.h);
        assert!(((body.y + 6.0) - (title.y + title.h) - 6.0).abs() < 0.1);
    }

    #[test]
    fn sizes_are_those_of_the_original() {
        let size = |card: Value| {
            let size = find(card["type"].as_str().unwrap()).unwrap().grid_size(&card);
            (size.columns.unwrap(), size.rows.unwrap(), size.min_columns, size.min_rows)
        };
        assert_eq!(size(json!({"type": "clock"})), (6, 1, 3, 1));
        assert_eq!(size(json!({"type": "clock", "clock_size": "medium", "title": "A"})), (6, 2, 4, 2));
        assert_eq!(size(json!({"type": "clock", "clock_style": "analog", "clock_size": "large", "title": "A"})), (6, 4, 6, 5));
        assert_eq!(size(json!({"type": "date"})), (6, 1, 4, 1));
        assert_eq!(size(json!({"type": "date", "date_size": "large"})), (6, 2, 6, 2));
    }
}
