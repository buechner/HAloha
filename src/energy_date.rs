//! The date selection of the energy cards.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::action::Effect;
use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, BORDER, Builder, flag, none};
use crate::energy::{self, PRESETS, Picker, Range, Shape, Turn};
use crate::features::{Entry, Press};
use crate::format;
use crate::grid::Rect;
use crate::store::Store;
use chrono::{Datelike, NaiveDate};
use serde_json::Value;

pub(crate) const PRIMARY: u32 = 0x009ac7;
const PADDING: f32 = 17.0;
/// Below these widths, the card is simpler.
const NARROW: f32 = 425.0;
const TINY: f32 = 275.0;
const BUTTON: f32 = 48.0;
/// Width of the list and of the calendar in the small window.
const LIST: f32 = 140.0;
const CALENDAR: f32 = 326.0;
const FOOTER: f32 = 57.0;

pub(crate) struct DateSelection;

/// What a period is called, and its year if that is not clear.
fn title(store: &Store, range: Range, today: NaiveDate) -> (String, String) {
    let date = |day| format::short_date(store, &energy::midnight(day));
    let month = |day| format::short_month(store, day);
    let title = match range.shape() {
        Shape::Year => return (range.first.year().to_string(), String::new()),
        Shape::Day => {
            let comma = if format::is_german(store) { ".," } else { "," };
            format!("{}{comma} {}", format::weekday(store, range.first.weekday()), date(range.first))
        }
        Shape::Month => format::month_name(store, range.first),
        Shape::Quarter | Shape::TwelveMonths | Shape::Months => format!("{}–{}", month(range.first), month(range.last)),
        Shape::Other => format!("{}–{}", date(range.first), date(range.last)),
    };
    let (first, last) = (range.first.year(), range.last.year());
    let year = if first != last {
        format!("{first}–{last}")
    } else if first != today.year() {
        first.to_string()
    } else {
        String::new()
    };
    (title, year)
}

impl Card for DateSelection {
    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize { rows: Some(1), ..Default::default() }
    }

    fn height(&self, _ui: &mut Builder, _card: &Value, _width: f32) -> f32 {
        BUTTON + 2.0 * PADDING
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let key = match energy::key(card) {
            Ok(key) => key.to_string(),
            Err(problem) => return ui.notice(area, problem),
        };
        let energy = ui.energy_now(card);
        let store = ui.context.store;
        let (range, today) = (ui.energy_range(&key), ui.clock().date_naive());
        let press = |turn| Press::Energy { key: key.clone(), turn };
        let (palette, cy) = (ui.palette, area.h / 2.0);
        let inner = area.w - 2.0 * PADDING;
        let (narrow, tiny) = (inner < NARROW, inner < TINY);
        let mut canvas = Canvas::default();

        // The buttons, from the right.
        let mut right = area.w - PADDING;
        let mut entries = vec![];
        let entry = |label, icon: &str, turn| Entry {
            label: format::text(store, label).into(),
            icon: format::glyph(icon),
            danger: false,
            question: None,
            effect: Effect::Energy(key.clone(), turn),
        };
        let arrows = [("energy.previous", "mdi:chevron-left", Turn::Previous), ("energy.next", "mdi:chevron-right", Turn::Next)];
        if tiny {
            entries.extend(arrows.iter().map(|(label, icon, turn)| entry(label, icon, turn.clone())));
        }
        if narrow {
            entries.push(entry("energy.now", "mdi:home-clock", Turn::Now));
        }
        if flag(&card["show_combine_sources"], false) && energy.is_some_and(|e| e.can_combine()) {
            let combine = store.selections.get(&key).and_then(|s| s.combine).unwrap_or(false);
            let icon = if combine { "mdi:checkbox-outline" } else { "mdi:checkbox-blank-outline" };
            entries.push(entry("energy.combine", icon, Turn::Combine(!combine)));
        }
        let mut button = |canvas: &mut Canvas, icon: &str, press: Press| {
            right -= BUTTON;
            canvas.icon(&format::glyph(icon), right + BUTTON / 2.0, cy, 24.0, palette.text);
            canvas.hit(Rect { x: right, y: cy - BUTTON / 2.0, w: BUTTON, h: BUTTON }, BUTTON / 2.0, press);
        };
        if !entries.is_empty() {
            button(&mut canvas, "mdi:dots-vertical", Press::More(entries));
        }
        if !tiny {
            for (_, icon, turn) in arrows.into_iter().rev() {
                button(&mut canvas, icon, press(turn));
            }
        }
        if !narrow {
            let label = format::text(store, "energy.now");
            let w = text_width(label, 14.0, true) + 26.0;
            right -= w;
            canvas.fill(block(right, cy - 16.0, w, 32.0, 16.0, 16.0), palette.accent_back);
            canvas.text(label, right + w / 2.0, cy, 14.0, palette.accent, true, Align::Center);
            canvas.hit(Rect { x: right, y: cy - 16.0, w, h: 32.0 }, 16.0, press(Turn::Now));
        }

        // The period opens the calendar.
        let (icon, size, small, x) = if narrow { (16.0, 14.0, 12.0, PADDING + 24.0) } else { (24.0, 20.0, 14.0, PADDING + 48.0) };
        canvas.icon(&format::glyph("mdi:calendar"), (PADDING + x) / 2.0, cy, icon, palette.text);
        let (title, year) = title(store, range, today);
        let room = right - x;
        if room > 0.0 {
            let up = if year.is_empty() { 0.0 } else { small * 0.6 };
            canvas.text(&fit(&title, size, true, room), x, cy - up, size, palette.text, true, Align::Left);
            canvas.text(&fit(&year, small, false, room), x, cy + size * 0.6, small, palette.secondary, false, Align::Left);
        }
        let own = card.to_string();
        canvas.hit(Rect { x: PADDING - 8.0, y: cy - 22.0, w: (right - PADDING + 4.0).max(32.0), h: 44.0 }, 12.0, press(Turn::Open(own.clone())));
        ui.canvas(area, canvas, true, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
        if let Some(picker) = store.picker.as_ref().filter(|p| p.card == own) {
            ui.period_picker(picker, &key, Rect { x: area.x + PADDING, y: area.y + cy + if narrow { 12.0 } else { 24.0 }, w: 0.0, h: 0.0 });
        }
    }
}

impl Builder<'_> {
    /// The small window with well-known periods and a calendar.
    fn period_picker(&mut self, picker: &Picker, key: &str, corner: Rect) {
        let store = self.context.store;
        let palette = self.palette;
        let press = |turn| Press::Energy { key: key.to_string(), turn };
        let beside = self.context.width >= LIST + CALENDAR + BORDER;
        // On a low screen, everything has to come closer together.
        let low = self.height > 0.0 && self.height < 540.0;
        let row = if beside && !low { 48.0 } else { 40.0 };
        let (calendar_x, top, body) = if beside { (1.0 + LIST + 1.0, 1.0, 10.0 * row) } else { (1.0, 1.0 + 5.0 * row, 5.0 * row + 340.0) };
        let w = if beside { LIST + CALENDAR } else { CALENDAR } + BORDER;
        let h = body + FOOTER + BORDER;

        let mut canvas = Canvas::default();
        canvas.hit(Rect { x: 0.0, y: 0.0, w, h }, -1.0, press(Turn::Nothing));
        canvas.fill(block(0.0, 0.0, w, h, 24.0, 24.0), palette.card);
        canvas.stroke(block(0.5, 0.5, w - 1.0, h - 1.0, 23.5, 23.5), palette.line, 1.0);
        for (index, (preset, label)) in PRESETS.iter().enumerate() {
            let place = if beside { (0.0, index as f32) } else { ((index % 2) as f32 * CALENDAR / 2.0, (index / 2) as f32) };
            let room = if beside { LIST } else { CALENDAR / 2.0 };
            let (x, y) = (1.0 + place.0, 1.0 + place.1 * row);
            canvas.text(&fit(format::text(store, label), 14.0, false, room - 24.0), x + 16.0, y + row / 2.0, 14.0, palette.text, false, Align::Left);
            canvas.hit(Rect { x: x + 4.0, y: y + 2.0, w: room - 8.0, h: row - 4.0 }, 12.0, press(Turn::Preset(*preset)));
        }
        if beside {
            canvas.fill(block(1.0 + LIST, 1.0, 1.0, body, 0.0, 0.0), palette.divider);
        } else {
            canvas.fill(block(1.0, top, w - 2.0, 1.0, 0.0, 0.0), palette.divider);
        }

        // The month.
        let head = top + 36.0;
        let left = calendar_x + 42.0;
        let round = |canvas: &mut Canvas, icon: &str, x: f32, turn| {
            canvas.icon(&format::glyph(icon), x, head, 24.0, palette.text);
            canvas.hit(Rect { x: x - 22.0, y: head - 22.0, w: 44.0, h: 44.0 }, 22.0, press(turn));
        };
        round(&mut canvas, "mdi:chevron-left", left - 6.0, Turn::Month(-1));
        round(&mut canvas, "mdi:calendar-today", left + 200.0, Turn::ThisMonth);
        round(&mut canvas, "mdi:chevron-right", left + 246.0, Turn::Month(1));
        let month = format!("{} {}", format::month_name(store, picker.month), picker.month.year());
        canvas.text(&month, left + 171.0, head, 14.0, palette.text, true, Align::Right);
        let sunday_first = format::sunday_first(&store.language);
        let first = picker.month - chrono::Days::new(u64::from(energy::weekday(picker.month, sunday_first)));
        let today = self.clock().date_naive();
        let weeks = if low || !beside { 38.0 } else { 42.0 };
        for index in 0..42 {
            let day = first + chrono::Days::new(index);
            let (column, line) = ((index % 7) as f32, (index / 7) as f32);
            let x = left + 40.0 * column;
            if index < 7 {
                let name: String = format::weekday(store, day.weekday()).chars().take(1).collect();
                canvas.text(&name, x, top + 90.0 - if weeks < 42.0 { 8.0 } else { 0.0 }, 14.0, palette.secondary, true, Align::Center);
            }
            let y = top + if weeks < 42.0 { 116.0 } else { 126.0 } + weeks * line;
            // A last week that is only of the next month is not shown.
            if index >= 7 && (day - chrono::Days::new(index % 7)) >= energy::month_start(picker.month, 1) {
                break;
            }
            let chosen = picker.range.filter(|r| r.contains(day));
            let end = chosen.is_some_and(|r| day == r.first || day == r.last);
            if let Some(range) = chosen.filter(|r| r.first != r.last) {
                let (from, to) = (if day == range.first { x } else { x - 20.0 }, if day == range.last { x } else { x + 20.0 });
                canvas.fill(block(from, y - 18.0, to - from, 36.0, 0.0, 0.0), rgb(PRIMARY).with_alpha(0.2));
            }
            if end {
                canvas.fill(block(x - 18.0, y - 18.0, 36.0, 36.0, 18.0, 18.0), rgb(PRIMARY));
            }
            let color = match day {
                _ if end => rgb(0xffffff),
                day if day == today => rgb(PRIMARY),
                day if day.month() != picker.month.month() => palette.disabled,
                _ => palette.text,
            };
            canvas.text(&day.day().to_string(), x, y, 14.0, color, false, Align::Center);
            canvas.hit(Rect { x: x - 18.0, y: y - 18.0, w: 36.0, h: 36.0 }, 18.0, press(Turn::Day(day)));
        }

        // Cancel and select.
        let line = 1.0 + body;
        canvas.fill(block(1.0, line, w - 2.0, 1.0, 0.0, 0.0), palette.divider);
        let mut right = w - 9.0;
        let ready = !picker.half;
        for (label, main, turn) in [("energy.select", true, Turn::Apply), ("cancel", false, Turn::Close)] {
            let label = format::text(store, label);
            let bw = text_width(label, 14.0, true) + 32.0;
            let y = line + FOOTER / 2.0;
            if main {
                canvas.fill(block(right - bw, y - 20.0, bw, 40.0, 20.0, 20.0), if ready { rgb(PRIMARY) } else { palette.divider });
            }
            let color = match (main, ready) {
                (true, true) => rgb(0xffffff),
                (true, false) => palette.secondary,
                _ => palette.accent,
            };
            canvas.text(label, right - bw / 2.0, y, 14.0, color, true, Align::Center);
            canvas.hit(Rect { x: right - bw, y: y - 20.0, w: bw, h: 40.0 }, 20.0, press(turn));
            right -= bw + 2.0;
        }
        self.popover = Some((Rect { w, h, ..corner }, canvas, press(Turn::Close)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        let today: NaiveDate = "2026-12-24".parse().unwrap();
        let cases = [
            (("2026-12-23", "2026-12-23"), ("Mi., 23. Dez.", ""), ("Wed, Dec 23", "")),
            (("2026-12-01", "2026-12-31"), ("Dezember", ""), ("December", "")),
            (("2025-10-01", "2025-12-31"), ("Okt.–Dez.", "2025"), ("Oct–Dec", "2025")),
            (("2026-01-01", "2026-12-31"), ("2026", ""), ("2026", "")),
            (("2025-12-30", "2026-01-02"), ("30. Dez.–2. Jan.", "2025–2026"), ("Dec 30–Jan 2", "2025–2026")),
        ];
        for ((first, last), de, en) in cases {
            let range = Range::parse(first, last).unwrap();
            for (language, wanted) in [("de", de), ("en", en)] {
                let (title, year) = title(&Store::new(language), range, today);
                assert_eq!((title.as_str(), year.as_str()), wanted);
            }
        }
    }
}
