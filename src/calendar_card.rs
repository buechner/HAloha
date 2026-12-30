//! The calendar card: a month, a day, or the list of the next seven days.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0) and
//! FullCalendar (MIT), see NOTICE.md.

use crate::calendar::{self, Mode, Occasion, Shown, Turn};
use crate::calendar_layout::{self, Slice, Span};
use crate::canvas::{Align, Canvas, Face, block, fit, rgb, styled_width, text_width, wrap};
use crate::cards::{Actions, Builder, none, supports};
use crate::color::{self, Rgb};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::history::{COLORS, luminance};
use crate::occasion_edit::CREATE;
use crate::store::{Feed, Store};
use crate::Stop;
use chrono::{Datelike, Days, NaiveDate};
use serde_json::Value;
use slint::{Color, ModelRc, VecModel};
use std::fmt::Write;
use std::rc::Rc;

const TITLE: f32 = 44.8;
const SMALL_HEADER: f32 = 106.0;
const WIDE_HEADER: f32 = 69.0;
/// Below this width of the card, the calendar is simpler.
const NARROW: f32 = 870.0;
/// Up to this width, a day shows little text.
const TIGHT: f32 = 80.0;
const LEAST: f32 = 400.0;
const NOTICE: f32 = 56.0;
const EVENT: f32 = 24.2;
const DOT: f32 = 8.0;
const POPOVER: f32 = 220.0;
/// The filled buttons.
const BRAND: Rgb = 0x009ac7;

type Entry = (Rc<Occasion>, Rgb);

/// The button to add an event.
#[derive(Clone, Copy, PartialEq)]
enum Add {
    /// Below the days, with its height.
    Below(f32),
    /// Over the lower right corner of the days.
    OnTop(f32),
    Header,
}

/// What a card shows, and what is known about it.
struct Content {
    key: Rc<str>,
    shown: Shown,
    today: NaiveDate,
    first: NaiveDate,
    days: usize,
    feeds: Vec<Feed>,
    events: Vec<Entry>,
    failed: bool,
    loaded: bool,
}

impl Content {
    fn day(&self, index: usize) -> NaiveDate {
        after(self.first, index)
    }
    fn turn(&self, turn: Turn) -> Press {
        Press::Calendar { card: self.key.clone(), turn }
    }
    /// The first column of an event and the one after its last, if it is in these days.
    fn columns(&self, event: &Occasion, from: usize, count: usize) -> Option<(usize, usize)> {
        let (first, last) = event.days();
        let place = |day: NaiveDate| (day - self.day(from)).num_days().clamp(0, count as i64) as usize;
        let (start, end) = (place(first), place(last));
        (start < end).then_some((start, end))
    }
}

fn after(day: NaiveDate, days: usize) -> NaiveDate {
    day.checked_add_days(Days::new(days as u64)).unwrap_or(day)
}

fn mix(a: Color, b: Color, share: f32) -> Color {
    a.mix(&b, share)
}

/// Black or white, whichever is easier to read.
fn contrast(color: Rgb) -> Color {
    let light = luminance(color) + 0.05;
    if light / 0.05 >= 1.05 / light as f64 { Color::from_rgb_u8(0, 0, 0) } else { Color::from_rgb_u8(255, 255, 255) }
}

/// Diagonal stripes inside of a convex shape. Their middle lines are where x - y is a multiple of `every`.
fn stripes(shape: &[(f32, f32)], origin: (f32, f32), every: f32, half: f32) -> String {
    let along = |(x, y): (f32, f32)| (x - origin.0) - (y - origin.1);
    let cut = |shape: &[(f32, f32)], limit: f32, below: bool| -> Vec<(f32, f32)> {
        let rest = |p| if below { limit - along(p) } else { along(p) - limit };
        let mut out = vec![];
        for (i, &a) in shape.iter().enumerate() {
            let b = shape[(i + 1) % shape.len()];
            let (da, db) = (rest(a), rest(b));
            if da >= 0.0 {
                out.push(a);
            }
            if da * db < 0.0 {
                let share = da / (da - db);
                out.push((a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share));
            }
        }
        out
    };
    let (low, high) = shape.iter().map(|p| along(*p)).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
    let mut path = String::new();
    for n in (low / every).floor() as i32..=(high / every).ceil() as i32 {
        let middle = n as f32 * every;
        let part = cut(&cut(shape, middle - half, false), middle + half, true);
        for (i, (x, y)) in part.iter().enumerate() {
            let _ = write!(path, "{} {x:.2} {y:.2} ", if i == 0 { "M" } else { "L" });
        }
        if !part.is_empty() {
            path.push_str("Z ");
        }
    }
    path
}

/// Shapes of one colour become one path, which needs less memory.
#[derive(Default)]
struct Fills(Vec<(Color, String)>);

impl Fills {
    fn add(&mut self, color: Color, path: &str) {
        match self.0.iter_mut().find(|(c, _)| *c == color) {
            Some((_, all)) => {
                all.push(' ');
                all.push_str(path);
            }
            None => self.0.push((color, path.to_string())),
        }
    }
}

/// How the events of a day grid are drawn.
struct Style {
    tight: bool,
    /// Short events are only dots.
    dots: bool,
    with_end: bool,
}

/// One event on its way into the drawing.
struct Piece<'e> {
    entry: &'e Entry,
    /// The days that it covers here.
    days: (NaiveDate, NaiveDate),
    /// Whether the event starts and ends here, and not before or after.
    ends: (bool, bool),
    area: Rect,
    faded: bool,
}

impl Builder<'_> {
    fn calendar_content(&self, card: &Value) -> Content {
        let store = self.context.store;
        let key = calendar::key(card);
        let shown = store.shown.get(&key).cloned().unwrap_or_else(|| Shown::start(card));
        let today = calendar::today(self.now);
        let (first, days) = shown.range(store, today);
        let feeds: Vec<Feed> = calendar::entities(card).map(|id| calendar::feed(id, first, days)).collect();
        let known: Vec<_> = feeds.iter().map(|feed| store.calendars.get(feed)).collect();
        let mut events: Vec<Entry> = vec![];
        for (index, (id, list)) in calendar::entities(card).zip(&known).enumerate() {
            let configured = store.options.get(id).and_then(|o| o["calendar"]["color"].as_str());
            let color = configured.and_then(|c| color::named(c, self.disabled)).unwrap_or(COLORS[index % COLORS.len()]);
            events.extend(list.iter().flat_map(|l| l.iter().flatten()).map(|event| (event.clone(), color)));
        }
        let failed = known.iter().any(|list| matches!(list, Some(None)));
        let loaded = known.iter().all(Option::is_some);
        let mut content = Content { key, shown, today, first, days, feeds, events: vec![], failed, loaded };
        events.retain(|(event, _)| content.columns(event, 0, days).is_some());
        events.sort_by(|a, b| a.0.order(&b.0));
        content.events = events;
        content
    }

    /// Whether the card is as high as its content.
    fn calendar_grows(&self, card: &Value) -> bool {
        self.in_grid && crate::cards::grid_size(card).1.is_none()
    }

    /// The button that the card wants, and the calendar that it adds to.
    fn calendar_add(&self, card: &Value) -> Option<(Add, String)> {
        if card["show_add_event"].as_bool() != Some(true) {
            return None;
        }
        let store = self.context.store;
        let calendar = calendar::entities(card).find(|id| store.get(id).is_some_and(|e| supports(e, CREATE)))?;
        let size = match card["add_event_size"].as_str() {
            Some("medium") => 40.0,
            Some("large") => 48.0,
            _ => 32.0,
        };
        let add = match card["add_event_style"].as_str() {
            Some("header") => Add::Header,
            Some("on_top") => Add::OnTop(size),
            _ => Add::Below(size),
        };
        Some((add, calendar.into()))
    }

    /// Height of the button and its distance, below the days.
    fn calendar_foot(&self, card: &Value) -> f32 {
        match self.calendar_add(card) {
            Some((Add::Below(size), _)) => size + 8.0,
            _ => 0.0,
        }
    }

    pub(crate) fn calendar_height(&self, card: &Value, w: f32) -> f32 {
        let content = self.calendar_content(card);
        let body = if self.calendar_grows(card) {
            let inner = w - 18.0;
            match content.shown.mode {
                Mode::List => match self.list(&content, inner, w < NARROW, false).1 {
                    0.0 => 140.0,
                    height => height,
                },
                _ => self.day_grid(&content, Rect { x: 0.0, y: 0.0, w: inner, h: 0.0 }, w < NARROW, true).1,
            }
        } else {
            LEAST
        };
        10.0 + self.calendar_head(card, &content, w) + body + self.calendar_foot(card)
    }

    /// Height above the days, inside of the border.
    fn calendar_head(&self, card: &Value, content: &Content, w: f32) -> f32 {
        let title = if card["title"].as_str().is_some_and(|t| !t.is_empty()) { TITLE } else { 0.0 };
        title + if content.failed { NOTICE } else { 0.0 } + if w < NARROW { SMALL_HEADER } else { WIDE_HEADER }
    }

    pub(crate) fn calendar(&mut self, card: &Value, area: Rect) {
        if calendar::entities(card).next().is_none() {
            return self.notice(area, "Entities must be specified");
        }
        let content = self.calendar_content(card);
        for feed in &content.feeds {
            if !self.feeds.contains(feed) {
                self.feeds.push(feed.clone());
            }
        }
        let narrow = area.w < NARROW;
        let head = self.calendar_head(card, &content, area.w);
        let header = if narrow { SMALL_HEADER } else { WIDE_HEADER };
        let body = Rect { x: 9.0, y: 1.0 + head, w: area.w - 18.0, h: (area.h - 10.0 - head - self.calendar_foot(card)).max(0.0) };
        let grows = self.calendar_grows(card);
        let add = self.calendar_add(card);
        let list = (content.shown.mode == Mode::List).then(|| self.list(&content, body.w, narrow, false));
        let mut canvas = match list {
            Some(_) => Canvas::default(),
            None => self.day_grid(&content, body, narrow, grows).0,
        };
        if let Some(title) = card["title"].as_str() {
            canvas.text(title, 17.0, 1.0 + 16.0 + 14.4, 24.0, self.palette.text, false, Align::Left);
            canvas.cut(area.w - 34.0);
        }
        let press = add.as_ref().map(|(_, calendar)| Press::NewOccasion(calendar.clone(), content.shown.new_day(content.today)));
        let in_header = press.clone().filter(|_| matches!(add, Some((Add::Header, _))));
        self.calendar_header(&mut canvas, &content, area.w, body.y - header, narrow, in_header);
        let passive = || Actions { tap: none(), hold: none(), ..Default::default() };
        self.canvas(area, canvas, true, 0.0, passive());
        if content.failed {
            let y = area.y + body.y - header - NOTICE;
            let text = format::text(self.context.store, "events_failed");
            self.notice(Rect { x: area.x + 9.0, y, w: body.w, h: NOTICE }, text);
        }
        if let Some((mut canvas, height, days)) = list {
            let place = Rect { x: area.x + body.x, y: area.y + body.y, ..body };
            if height == 0.0 && content.loaded {
                let text = self.palette.text;
                canvas.fill(block(0.0, 0.0, body.w, body.h, 4.0, 4.0), text.with_alpha(0.076));
                let message = format::text(self.context.store, "no_events");
                canvas.text(message, body.w / 2.0, body.h / 2.0, 14.0, text, false, Align::Center);
            }
            self.canvas(place, canvas, false, 0.0, passive());
            if height > body.h + 0.5 {
                if let Some(item) = self.last_item() {
                    item.stops = ModelRc::new(VecModel::from(days));
                }
                self.scrolls(height);
            }
        }
        if let (Some((Add::Below(size) | Add::OnTop(size), _)), Some(press)) = (&add, press) {
            let below = matches!(add, Some((Add::Below(_), _)));
            self.add_button(area, *size, below, press);
            // A list that scrolls is above the page.
            if !below && content.shown.mode == Mode::List {
                self.rise();
            }
        }
        if let Some(day) = content.shown.all_of {
            self.all_events(&content, day, area, body, narrow, grows);
        }
    }

    fn calendar_header(&self, canvas: &mut Canvas, content: &Content, w: f32, top: f32, narrow: bool, add: Option<Press>) {
        let store = self.context.store;
        let palette = self.palette;
        let title = content.shown.title(store, content.today);
        let today = format::text(store, "today");
        let today_w = text_width(today, 14.0, true) + 26.0;
        let toggles = 140.0;
        let (left, mut right) = if narrow { (17.0, w - 17.0) } else { (9.0, w - 9.0) };
        let arrows = right;
        let middle = top + 30.5;
        if let Some(press) = add {
            let y = if narrow { top + 61.0 } else { middle - 16.0 };
            canvas.fill(block(right - 50.0, y, 50.0, 32.0, 16.0, 16.0), rgb(BRAND));
            canvas.icon(&format::glyph("mdi:plus"), right - 25.0, y + 16.0, 24.0, Color::from_rgb_u8(255, 255, 255));
            canvas.hit(Rect { x: right - 50.0, y, w: 50.0, h: 32.0 }, 16.0, press);
            right -= 53.0;
        }
        let (today_at, previous, next, toggle_y);
        if narrow {
            (today_at, previous, next, toggle_y) = ((left, top + 61.0), arrows - 67.5, arrows - 32.0, top + 61.0);
            canvas.text(&title, left, middle, 24.0, palette.text, false, Align::Left);
            canvas.cut(previous - left);
        } else {
            (today_at, previous, next, toggle_y) = ((left, middle - 16.0), left + today_w + 20.0, left + today_w + 52.0, middle - 16.0);
            canvas.fill(block(left, today_at.1, today_w, 32.0, 16.0, 16.0), palette.accent_back);
            let start = next + 32.0;
            canvas.text(&title, (start + right - toggles) / 2.0, middle, 24.0, palette.text, false, Align::Center);
        }
        canvas.text(today, today_at.0 + today_w / 2.0, today_at.1 + 16.0, 14.0, palette.accent, true, Align::Center);
        canvas.hit(Rect { x: today_at.0, y: today_at.1, w: today_w, h: 32.0 }, 16.0, content.turn(Turn::Today));
        for (x, icon, turn) in [(previous, store.locale.back(), Turn::Previous), (next, store.locale.forth(), Turn::Next)] {
            canvas.icon(&format::glyph(icon), x + 16.0, middle, 24.0, palette.text);
            canvas.hit(Rect { x, y: middle - 16.0, w: 32.0, h: 32.0 }, 16.0, content.turn(turn));
        }
        let modes = [(Mode::Month, "mdi:view-module"), (Mode::Day, "mdi:view-day"), (Mode::List, "mdi:view-agenda")];
        for (index, (mode, icon)) in modes.into_iter().enumerate() {
            let x = right - toggles + 47.0 * index as f32;
            let active = content.shown.mode == mode;
            let (back, ink) = if active { (rgb(BRAND), Color::from_rgb_u8(255, 255, 255)) } else { (palette.accent_back, palette.accent) };
            let round = |at| if index == at { 16.0 } else { 0.0 };
            canvas.fill(block(x, toggle_y, 46.0, 32.0, round(0), round(2)), back);
            canvas.icon(&format::glyph(icon), x + 23.0, toggle_y + 16.0, 20.0, ink);
            canvas.hit(Rect { x, y: toggle_y, w: 46.0, h: 32.0 }, 0.0, content.turn(Turn::Mode(mode)));
        }
    }

    /// The button to add an event, at the lower right.
    fn add_button(&mut self, card: Rect, size: f32, below: bool, press: Press) {
        const SHADOW: f32 = 8.0;
        let text = format::text(self.context.store, "event.add");
        let font = if size > 40.0 { 16.0 } else { 14.0 };
        let left = 12.0 + 24.0 + 1.0;
        let w = left + text_width(text, font, true) + if size > 32.0 { 16.0 } else { 13.0 };
        let gap = if below { 9.0 } else { 25.0 };
        let area = Rect { x: card.x + card.w - gap - w - SHADOW, y: card.y + card.h - gap - size - SHADOW, w: w + 2.0 * SHADOW, h: size + 2.0 * SHADOW };
        let mut canvas = Canvas::default();
        if !below {
            for step in 1..=4 {
                let edge = step as f32 * 1.5;
                let around = block(SHADOW - edge, SHADOW + 2.0 - edge, w + 2.0 * edge, size + 2.0 * edge, size / 2.0 + edge, size / 2.0 + edge);
                canvas.fill(around, Color::from_argb_u8(18, 0, 0, 0));
            }
        }
        let white = Color::from_rgb_u8(255, 255, 255);
        let middle = SHADOW + size / 2.0;
        canvas.fill(block(SHADOW, SHADOW, w, size, size / 2.0, size / 2.0), rgb(BRAND));
        canvas.icon(&format::glyph("mdi:plus"), SHADOW + 20.5, middle, 24.0, white);
        canvas.text(text, SHADOW + left, middle, font, white, true, Align::Left);
        canvas.hit(Rect { x: SHADOW, y: SHADOW, w, h: size }, size / 2.0, press);
        self.canvas(area, canvas, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
    }

    /// The month or a single day. Also returns the height that it needs.
    fn day_grid(&self, content: &Content, body: Rect, narrow: bool, grows: bool) -> (Canvas, f32) {
        let store = self.context.store;
        let palette = self.palette;
        let month = content.shown.mode == Mode::Month;
        let columns = if month { 7 } else { 1 };
        let rows = content.days / columns;
        let inner = Rect { x: body.x + 1.0, y: body.y + 1.0, w: body.w - 2.0, h: body.h - 2.0 };
        // Every column but the first has a line at its left.
        let cell = (inner.w - (columns - 1) as f32) / columns as f32;
        let left = |column: usize| inner.x + (cell + 1.0) * column as f32;
        let tight = cell <= TIGHT;
        let style = Style { tight, dots: narrow && month, with_end: !month };
        let bar = if tight { 22.6 } else { EVENT };
        let head = if tight { 15.9 } else { 19.3 };
        let link = if tight { 16.0 } else { 20.0 } + if style.dots { 6.0 } else { 0.0 };
        let mut canvas = Canvas::default();
        let (mut fills, mut texts) = (Fills::default(), Canvas::default());

        canvas.fill(block(body.x, body.y, body.w, head + 1.0, 4.0, 4.0), palette.head);
        for column in 0..columns {
            let day = content.day(column);
            let name = match (month, tight) {
                (false, _) => format!("{} {}", format::long_weekday(store, day), format::day_number(store, day)),
                (_, true) => format::weekday_letter(store, day),
                _ => format::weekday(store, day.weekday()),
            };
            let name = name.to_uppercase();
            let x = left(column) + (cell - styled_width(&name, 10.0, Face::Bold)) / 2.0;
            texts.styled(&name, x, inner.y + (head - 1.0) / 2.0, 10.0, palette.text, Face::Bold);
        }

        let mut lines = String::new();
        let mut line = |x: f32, y: f32, w: f32, h: f32| {
            let snap = |v: f32| (v * self.scale).round() / self.scale;
            let (x, y) = (snap(x), snap(y));
            let _ = write!(lines, "M {x:.2} {y:.2} h {w:.2} v {h:.2} h -{w:.2} Z ");
        };
        line(inner.x, inner.y + head - 1.0, inner.w, 1.0);
        let least = inner.w / 1.35 / 6.0;
        let mut y = inner.y + head;
        for row in 0..rows {
            let from = row * columns;
            let last_row = row + 1 == rows;
            let border = if last_row { 0.0 } else { 1.0 };
            // The highest day number of the row decides where the events start.
            let days = content.day(from)..content.day(from + columns);
            let top = match (month, days.contains(&content.today)) {
                (false, _) => 4.0,
                (true, today) => (if today { 30.0 } else { 29.2 }) + if row == 0 { 0.0 } else { 5.0 },
            };

            let is_dot = |entry: &Entry| entry.0.is_short();
            let mut events: Vec<(&Entry, usize, usize)> = content
                .events
                .iter()
                .filter_map(|entry| content.columns(&entry.0, from, columns).map(|(start, end)| (entry, start, end)))
                .collect();
            if style.dots {
                events.sort_by_key(|(entry, ..)| is_dot(entry));
            }
            let mut spans: Vec<Span> = events.iter().map(|&(_, start, end)| Span { start, end, height: bar }).collect();
            if style.dots {
                for column in 0..columns {
                    let dots: Vec<usize> = (0..events.len()).filter(|i| is_dot(events[*i].0) && events[*i].1 == column).collect();
                    for index in &dots {
                        // Four dots share a line of 12 pixels.
                        spans[*index].height = if Some(index) == dots.last() { 9.0 } else { 3.0 };
                    }
                }
            }
            let fixed = (!grows).then(|| ((inner.h - head) / rows as f32).max(0.0));
            let layout = calendar_layout::place(&spans, style.dots, fixed.map(|h| h - border - top - 1.0), link);
            let bottom = |column: usize| {
                let on = layout.visible.iter().filter(|(s, _)| s.start <= column && column < s.end);
                on.map(|(s, y)| y + spans[s.source].height).fold(0.0f32, f32::max)
            };
            let deepest = (0..columns).map(bottom).fold(0.0, f32::max);
            let height = fixed.unwrap_or_else(|| least.max(top + deepest + 1.0 + border));

            for column in 0..columns {
                let day = content.day(from + column);
                let place = Rect { x: left(column), y, w: cell, h: height - border };
                if month {
                    self.day_number(store, content, day, place, if row == 0 { 0.0 } else { 5.0 }, &mut fills, &mut texts);
                    texts.hit(place, -1.0, content.turn(Turn::Day(day)));
                }
            }
            let faded = |column: usize| content.day(from + column) < content.today;
            for column in 0..columns {
                let dots: Vec<(Slice, f32)> = layout.visible.iter().filter(|(s, _)| style.dots && s.start == column && is_dot(events[s.source].0)).copied().collect();
                let Some(start) = dots.iter().map(|d| d.1).reduce(f32::min) else { continue };
                for (index, (slice, _)) in dots.iter().enumerate() {
                    let on_line = (dots.len() - index / 4 * 4).min(4) as f32;
                    let quarter = cell / 4.0;
                    let x = left(column) + (cell - on_line * quarter) / 2.0 + (index % 4) as f32 * quarter;
                    let place = Rect { x, y: y + top + start + (index / 4) as f32 * 12.0, w: quarter, h: 9.0 };
                    let (event, color) = events[slice.source].0;
                    self.dot(&mut fills, event, *color, (place.x + quarter / 2.0, place.y + 4.5), faded(column));
                    texts.hit(place, 4.0, Press::Occasion(event.clone(), *color));
                }
            }
            for (slice, at) in &layout.visible {
                let (entry, start, end) = events[slice.source];
                if style.dots && is_dot(entry) {
                    continue;
                }
                let (first, last) = entry.0.days();
                let days = (content.day(from + slice.start), content.day(from + slice.end));
                let piece = Piece {
                    entry,
                    days,
                    ends: (slice.start == start && days.0 == first, slice.end == end && days.1 == last),
                    area: Rect { x: left(slice.start), y: y + top + at, w: left(slice.end) - 1.0 - left(slice.start), h: bar },
                    faded: faded(slice.start),
                };
                self.event(&mut fills, &mut texts, &piece, &style);
            }
            for column in 0..columns {
                let hidden: std::collections::BTreeSet<usize> =
                    layout.hidden.iter().filter(|s| s.start <= column && column < s.end).map(|s| s.source).collect();
                if hidden.is_empty() {
                    continue;
                }
                let text = if tight {
                    format!("+{}", hidden.len())
                } else {
                    format::text(store, "calendar.more").replace("{count}", &format::number(&hidden.len().to_string(), None, &store.locale))
                };
                let size = if tight { 11.0 } else { 12.0 };
                let ink = if faded(column) { mix(palette.text, palette.card, 0.5) } else { palette.text };
                let place = Rect { x: left(column) + if tight { 1.0 } else { 2.0 }, y: y + top + bottom(column), w: cell - 3.0, h: link };
                let middle = place.y + link - if tight { 8.0 } else { 10.0 };
                if style.dots {
                    texts.text(&text, left(column) + cell / 2.0, middle, size, ink, false, Align::Center);
                } else {
                    texts.text(&text, place.x + 2.0, middle, size, ink, false, Align::Left);
                }
                texts.hit(place, 4.0, content.turn(Turn::All(Some(content.day(from + column)))));
            }
            y += height;
            if !last_row {
                line(inner.x, y - 1.0, inner.w, 1.0);
            }
        }
        let height = y + 1.0 - body.y;
        for column in 1..columns {
            line(left(column) - 1.0, inner.y, 1.0, y - inner.y);
        }
        canvas.fill(lines, palette.divider);
        canvas.stroke(block(body.x + 0.5, body.y + 0.5, body.w - 1.0, height - 1.0, 4.0, 4.0), palette.divider, 1.0);
        self.finish_fills(&mut canvas, fills);
        canvas.labels = texts.labels;
        canvas.shapes.extend(texts.shapes);
        canvas.hits = texts.hits;
        canvas.presses = texts.presses;
        (canvas, height)
    }

    fn finish_fills(&self, canvas: &mut Canvas, fills: Fills) {
        for (color, path) in fills.0 {
            canvas.fill(path, color);
        }
    }

    fn day_number(&self, store: &Store, content: &Content, day: NaiveDate, cell: Rect, top: f32, fills: &mut Fills, texts: &mut Canvas) {
        let shown = content.shown.day.unwrap_or(content.today);
        let x = cell.x + cell.w / 2.0;
        let mut y = cell.y + top + 12.6;
        let ink = if day == content.today {
            y = cell.y + top + 13.0;
            fills.add(rgb(0x009ac7), &block(x - 12.0, y - 13.0, 24.0, 26.0, 12.0, 12.0));
            Color::from_rgb_u8(255, 255, 255)
        } else if day.month() != shown.month() {
            rgb(self.disabled)
        } else {
            self.palette.text
        };
        texts.text(&format::day_number(store, day), x, y, 12.0, ink, false, Align::Center);
    }

    fn dot(&self, fills: &mut Fills, event: &Occasion, color: Rgb, (x, y): (f32, f32), faded: bool) {
        self.sized_dot(fills, event, color, (x, y), DOT, faded);
    }

    fn sized_dot(&self, fills: &mut Fills, event: &Occasion, color: Rgb, (x, y): (f32, f32), size: f32, faded: bool) {
        let strength = if faded { 0.5 } else { 1.0 };
        let r = size / 2.0;
        fills.add(rgb(color).with_alpha(strength), &block(x - r, y - r, size, size, r, r));
        if event.tentative {
            let circle: Vec<(f32, f32)> = (0..24)
                .map(|i| (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos())
                .map(|(sin, cos)| (x + r * cos, y + r * sin))
                .collect();
            fills.add(contrast(color).with_alpha(0.8 * strength), &stripes(&circle, (x - r + 2.0, y - r), 4.0, 0.75));
        }
    }

    /// A bar, or a line of text after a dot.
    fn event(&self, fills: &mut Fills, texts: &mut Canvas, piece: &Piece, style: &Style) {
        let store = self.context.store;
        let (event, color) = piece.entry;
        let size = if style.tight { 11.0 } else { 12.0 };
        let inset = if style.tight { 1.0 } else { 2.0 };
        let fade = |ink: Color| if piece.faded { mix(ink, self.palette.card, 0.5) } else { ink };
        let strength = if piece.faded { 0.5 } else { 1.0 };
        let (x, y) = (piece.area.x, piece.area.y);
        let right = x + piece.area.w;
        let middle = y + (piece.area.h - 1.0) / 2.0;
        let time = event.time(store, piece.days, style.with_end);
        let dot = event.is_short();
        let (start, end) = if dot { (x + inset, right - inset) } else {
            (x + if piece.ends.0 { inset } else { 0.0 }, right - if piece.ends.1 { inset } else { 0.0 })
        };
        let area = Rect { x: start, y, w: (end - start).max(1.0), h: piece.area.h - 1.0 };
        texts.hit(area, 4.0, Press::Occasion(event.clone(), *color));
        let mut at;
        let (ink, time_face, title_face, gap);
        if dot {
            self.dot(fills, event, *color, (x + 11.0, middle), piece.faded);
            at = x + 20.0;
            (ink, time_face, title_face, gap) = (fade(self.palette.text), Face::Regular, Face::Bold, 4.0);
        } else {
            let round = |on| if on { 4.0 } else { 0.0 };
            let shape = |by: f32| block(area.x + by, area.y + by, area.w - 2.0 * by, area.h - 2.0 * by, round(piece.ends.0), round(piece.ends.1));
            if event.tentative {
                fills.add(rgb(*color).with_alpha(0.25 * strength), &shape(0.0));
                let corners = [(area.x + 1.0, area.y + 1.0), (end - 1.0, area.y + 1.0), (end - 1.0, area.y + area.h - 1.0), (area.x + 1.0, area.y + area.h - 1.0)];
                fills.add(self.palette.text.with_alpha(0.12 * strength), &stripes(&corners, corners[0], 14.0, 1.4));
                texts.stroke(shape(0.5), rgb(*color).with_alpha(strength), 1.0);
            } else {
                fills.add(rgb(*color).with_alpha(strength), &shape(0.0));
            }
            at = start + if piece.ends.0 { 2.0 } else { 1.0 };
            let on_bar = if event.tentative { self.palette.text } else { contrast(*color) };
            (ink, time_face, title_face, gap) = (fade(on_bar), Face::Bold, Face::Regular, 3.0);
        }
        if !time.is_empty() && !(style.tight && !style.with_end) {
            texts.styled(&time, at, middle, size, ink, time_face);
            texts.cut(end - at - 1.0);
            at += styled_width(&time, size, time_face) + gap;
        }
        if at < end - 2.0 {
            texts.styled(&event.title, at, middle, size, ink, title_face);
            texts.cut(end - at - 1.0);
        }
    }

    /// The next seven days of one calendar without a card around them. Returns the height.
    pub(crate) fn next_days(&mut self, calendar: &str, area: Rect) -> f32 {
        let store = self.context.store;
        let content = self.calendar_content(&serde_json::json!({"type": "calendar", "entities": [calendar], "initial_view": "listWeek"}));
        self.feeds.extend(content.feeds.iter().cloned());
        let (mut canvas, mut height, _) = self.list(&content, area.w, true, true);
        if height == 0.0 {
            height = NOTICE;
            if content.loaded {
                let text = format::text(store, if content.failed { "calendar.failed" } else { "calendar.none" });
                canvas.fill(block(0.0, 0.0, area.w, height, 4.0, 4.0), self.palette.text.with_alpha(0.076));
                canvas.text(&fit(text, 14.0, false, area.w - 16.0), area.w / 2.0, height / 2.0, 14.0, self.palette.text, false, Align::Center);
            }
        }
        self.canvas(Rect { h: height, ..area }, canvas, false, 0.0, crate::picture_cards::silent());
        height
    }

    /// The events of seven days below each other. Also returns the height and the headings.
    fn list(&self, content: &Content, w: f32, narrow: bool, brief: bool) -> (Canvas, f32, Vec<Stop>) {
        let store = self.context.store;
        let palette = self.palette;
        let mut canvas = Canvas::default();
        let mut fills = Fills::default();
        let time_w = if narrow { (w - 24.0) / 4.0 } else { 200.0 };
        let title_x = 12.0 + time_w + 34.0;
        let mut y = 0.0;
        let mut days = vec![];
        for index in 0..content.days {
            let day = content.day(index);
            let mut events = content.events.iter().filter(|e| content.columns(&e.0, index, 1).is_some()).peekable();
            if events.peek().is_none() {
                continue;
            }
            fills.add(palette.divider, &format!("M 0 {y:.2} h {w:.2} v 1 h -{w:.2} Z"));
            let title = match (day - content.today).num_days() {
                _ if !brief => format::long_weekday(store, day),
                0 => format::text(store, "today").into(),
                1 => format::text(store, "tomorrow").into(),
                _ => format::weekday_and_day(store, day),
            };
            canvas.text(&title, 12.0, y + 20.4, 16.0, palette.text, false, Align::Left);
            if !brief {
                let date = format::long_date(store, day);
                canvas.text(&date, w - 12.0, y + 20.4, 16.0, palette.text, false, Align::Right);
                days.push(Stop { y, text: title.as_str().into(), end: date.into() });
            }
            y += 39.8;
            for (event, color) in events {
                let mut time = event.time(store, (day, after(day, 1)), !brief);
                if time.is_empty() {
                    time = format::text(store, "all_day").into();
                }
                let (times, titles) = if narrow {
                    (wrap(&time, 14.0, time_w + 0.5), wrap(&event.title, 14.0, w - 12.0 - title_x))
                } else {
                    (vec![time], vec![event.title.clone()])
                };
                let lines = times.len().max(titles.len()).max(1) as f32;
                let h = lines * 20.0 + 24.0;
                for (texts, x) in [(times, 12.0), (titles, title_x)] {
                    let top = y + (h - texts.len() as f32 * 20.0) / 2.0;
                    for (index, text) in texts.iter().enumerate() {
                        canvas.text(text, x, top + 10.0 + 20.0 * index as f32, 14.0, palette.text, false, Align::Left);
                        canvas.cut(if x > 12.0 { w - 12.0 - x } else { time_w + 8.0 });
                    }
                }
                self.sized_dot(&mut fills, event, *color, (12.0 + time_w + 17.0, y + h / 2.0), 10.0, false);
                canvas.hit(Rect { x: 0.0, y, w, h }, 0.0, Press::Occasion(event.clone(), *color));
                y += h;
            }
        }
        self.finish_fills(&mut canvas, fills);
        (canvas, y, days)
    }

    /// A small window with all events of one day.
    fn all_events(&mut self, content: &Content, day: NaiveDate, card: Rect, body: Rect, narrow: bool, grows: bool) {
        let index = (day - content.first).num_days();
        if !(0..content.days as i64).contains(&index) {
            return;
        }
        let events: Vec<&Entry> = content.events.iter().filter(|e| content.columns(&e.0, index as usize, 1).is_some()).collect();
        let h = 2.0 + 25.0 + 16.0 + EVENT * events.len() as f32;
        // It covers the day that it belongs to.
        let grid = self.day_grid(content, body, narrow, grows).0;
        let own = content.turn(Turn::Day(day));
        let cell = grid.hits.iter().zip(&grid.presses).find(|(_, press)| **press == own).map(|(hit, _)| (hit.x, hit.y));
        let (x, y) = cell.unwrap_or((body.x, body.y));
        let area = Rect { x: card.x + (x - 1.0).min(card.w - POPOVER), y: card.y + y, w: POPOVER, h };

        let palette = self.palette;
        let mut canvas = Canvas::default();
        let (mut fills, mut texts) = (Fills::default(), Canvas::default());
        canvas.fill(block(0.0, 0.0, POPOVER, h, 0.0, 0.0), palette.background);
        canvas.fill(block(1.0, 1.0, POPOVER - 2.0, 25.0, 0.0, 0.0), palette.popover_head);
        canvas.stroke(block(0.5, 0.5, POPOVER - 1.0, h - 1.0, 0.0, 0.0), palette.divider, 1.0);
        let close = content.turn(Turn::All(None));
        // Keeps taps from what is below.
        texts.hit(Rect { x: 0.0, y: 0.0, w: POPOVER, h }, -1.0, content.turn(Turn::All(Some(day))));
        texts.text(&format::long_date(self.context.store, day), 5.0, 13.0, 14.0, palette.text, false, Align::Left);
        texts.icon(&format::glyph("mdi:close"), POPOVER - 13.0, 13.0, 18.0, palette.text);
        texts.hit(Rect { x: POPOVER - 26.0, y: 0.0, w: 26.0, h: 26.0 }, 4.0, close.clone());
        let style = Style { tight: false, dots: false, with_end: false };
        for (row, entry) in events.into_iter().enumerate() {
            let (first, last) = entry.0.days();
            let piece = Piece {
                entry,
                days: (day, after(day, 1)),
                ends: (first == day, last == after(day, 1)),
                area: Rect { x: 9.0, y: 34.0 + EVENT * row as f32, w: POPOVER - 18.0, h: EVENT },
                faded: false,
            };
            self.event(&mut fills, &mut texts, &piece, &style);
        }
        self.finish_fills(&mut canvas, fills);
        canvas.shapes.extend(texts.shapes);
        canvas.labels = texts.labels;
        canvas.hits = texts.hits;
        canvas.presses = texts.presses;
        self.popover = Some((area, canvas, close));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;
    use crate::cards::View;
    use crate::store::Store;
    use chrono::{NaiveTime, TimeZone};
    use crate::zones::Local;
    use serde_json::json;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    /// The 23rd of December 2026 at noon.
    fn noon() -> f64 {
        Local.from_local_datetime(&date(23).and_time(NaiveTime::from_hms_opt(12, 0, 0).unwrap())).unwrap().timestamp() as f64
    }

    fn view(store: &Store, card: &Value, width: f32) -> View {
        Builder::new(store, width, true, noon()).view(&json!({"cards": [card]}))
    }

    fn labels(view: &View) -> Vec<String> {
        use slint::Model;
        view.items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
    }

    fn titles(view: &View) -> Vec<String> {
        view.actions.iter().flat_map(|a| &a.presses).filter_map(|p| match p {
            Press::Occasion(event, _) => Some(event.title.clone()),
            _ => None,
        }).collect()
    }

    #[test]
    fn shows_the_events_of_its_days() {
        let card = json!({"type": "calendar", "entities": ["calendar.a", "calendar.b"]});
        let mut store = Store::new("de");
        let empty = view(&store, &card, 500.0);
        // Both calendars are asked for the six weeks of the month.
        assert_eq!(empty.feeds.len(), 2);
        assert_eq!(empty.feeds[0], calendar::feed("calendar.a", NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(), 42));
        // The size of the original.
        assert_eq!(empty.items[0].h, 516.0);

        let events = json!({"events": [
            {"summary": "Trip", "start": "2026-12-21", "end": "2026-12-24"},
            {"summary": "Old", "start": "2026-11-01", "end": "2026-11-02"},
            {"summary": "Short", "start": "2026-12-23T08:00:00", "end": "2026-12-23T09:00:00"},
            {"summary": "Early", "start": "2026-12-10T08:00:00", "end": "2026-12-10T09:00:00"},
        ]});
        store.apply_feed(empty.feeds[0].clone(), &events, noon());
        // Where both do not fit, the longer event is cut and "+2" is shown.
        let shown = view(&store, &card, 500.0);
        assert_eq!(titles(&shown), ["Early", "Trip"]);
        assert!(labels(&shown).contains(&"+2".to_string()));
        // Nothing arrived for the other calendar, and then it fails.
        store.apply_feed(empty.feeds[1].clone(), &Value::Null, noon());
        let failed = view(&store, &card, 500.0);
        assert!(failed.items.iter().any(|i| i.kind == crate::Kind::Notice));

        // A day has times with their ends.
        let card = json!({"type": "calendar", "entities": ["calendar.a"], "initial_view": "dayGridDay"});
        let feed = view(&store, &card, 500.0).feeds[0].clone();
        store.apply_feed(feed, &events, noon());
        let day = labels(&view(&store, &card, 500.0));
        assert!(day.contains(&"MITTWOCH 23".to_string()) && day.contains(&"08:00 - 09:00".to_string()), "{day:?}");
    }

    #[test]
    fn lists_seven_days_and_scrolls() {
        let card = json!({"type": "calendar", "entities": ["calendar.a"], "initial_view": "listWeek"});
        let mut store = Store::new("de");
        let feed = view(&store, &card, 500.0).feeds[0].clone();
        store.apply_feed(feed.clone(), &json!({"events": []}), noon());
        assert!(labels(&view(&store, &card, 500.0)).contains(&"Keine Ereignisse anzuzeigen".to_string()));
        let events: Vec<Value> = (24..30).map(|d| json!({"summary": "Work", "start": format!("2026-12-{d}"), "end": "2026-12-31"})).collect();
        store.apply_feed(feed, &json!({"events": events}), noon());
        let view = view(&store, &card, 500.0);
        // An event is listed on each of its days.
        assert_eq!(titles(&view).len(), 1 + 2 + 3 + 4 + 5 + 6);
        let list = view.above.iter().find(|i| i.tall > i.h).unwrap();
        let days: Vec<_> = list.stops.iter().map(|s| (s.y, s.text.to_string(), s.end.to_string())).collect();
        assert_eq!((days.len(), days[0].clone()), (6, (0.0, "Donnerstag".into(), "24. Dezember 2026".into())));
        assert!((days[1].0 - 39.8 - 44.0).abs() < 0.01, "{days:?}");
    }

    #[test]
    fn opens_a_window_with_all_events_of_a_day() {
        let card = json!({"type": "calendar", "entities": ["calendar.a"]});
        let mut store = Store::new("en");
        let feed = view(&store, &card, 500.0).feeds[0].clone();
        let events: Vec<Value> = (0..5).map(|n| json!({"summary": format!("E{n}"), "start": "2026-12-10", "end": "2026-12-11"})).collect();
        store.apply_feed(feed, &json!({"events": events}), noon());
        let closed = view(&store, &card, 500.0);
        let more = closed.actions.iter().flat_map(|a| &a.presses).find_map(|p| match p {
            Press::Calendar { card, turn: Turn::All(Some(day)) } => Some((card.clone(), *day)),
            _ => None,
        });
        let (key, day) = more.unwrap();
        assert_eq!(day, date(10));
        let mut shown = Shown::start(&card);
        shown.turn(Turn::All(Some(day)), date(23));
        store.shown.insert(key, shown);
        let open = view(&store, &card, 500.0);
        assert_eq!((open.items.len(), open.above.len()), (closed.items.len(), 2));
        assert_eq!(titles(&open).len() - titles(&closed).len(), 5);
        let window = open.above.last().unwrap();
        assert!(window.x >= 0.0 && window.x + window.w <= 500.0);
    }

    #[test]
    fn has_a_button_to_add_events() {
        let mut store = Store::new("de");
        let look = |store: &Store, options: Value| {
            let mut card = json!({"type": "calendar", "entities": ["calendar.a", "calendar.b"]});
            card.as_object_mut().unwrap().extend(options.as_object().unwrap().clone());
            let view = view(store, &card, 500.0);
            let adds: Vec<_> = view.actions.iter().flat_map(|a| &a.presses).filter(|p| matches!(p, Press::NewOccasion(..))).cloned().collect();
            (view.items[0].h, labels(&view).contains(&"Termin hinzufügen".to_string()), adds)
        };
        let on = json!({"show_add_event": true});
        // Not every calendar takes new events.
        store.apply_states(&json!({"a": {"calendar.a": {"s": "off", "a": {}}, "calendar.b": {"s": "off", "a": {}}}}));
        assert_eq!(look(&store, on.clone()), (516.0, false, vec![]));
        store.apply_states(&json!({"a": {"calendar.b": {"s": "off", "a": {"supported_features": 1}}}}));
        assert_eq!(look(&store, json!({})).2, []);
        let add = vec![Press::NewOccasion("calendar.b".into(), None)];
        assert_eq!(look(&store, on), (556.0, true, add.clone()));
        assert_eq!(look(&store, json!({"show_add_event": true, "add_event_size": "large"})).0, 572.0);
        assert_eq!(look(&store, json!({"show_add_event": true, "add_event_style": "on_top"})), (516.0, true, add.clone()));
        assert_eq!(look(&store, json!({"show_add_event": true, "add_event_style": "header"})), (516.0, false, add));
        // A day that is shown is the day of the new event.
        let day = Press::NewOccasion("calendar.b".into(), Some(date(23)));
        assert_eq!(look(&store, json!({"show_add_event": true, "initial_view": "dayGridDay"})).2, [day]);
    }

    #[test]
    fn stripes_stay_inside() {
        let path = stripes(&[(0.0, 0.0), (28.0, 0.0), (28.0, 14.0), (0.0, 14.0)], (0.0, 0.0), 14.0, 1.4);
        let numbers: Vec<f32> = path.split(' ').filter_map(|p| p.parse().ok()).collect();
        assert!(numbers.chunks(2).all(|p| (0.0..=28.0).contains(&p[0]) && (0.0..=14.0).contains(&p[1])));
        assert_eq!(path.matches('Z').count(), 4);
    }
}
