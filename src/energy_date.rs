//! The date selection of the energy cards.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::action::Effect;
use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, BORDER, Builder, flag, none};
use crate::energy::{self, PRESETS, Picker, Range, Shape, Turn, Versus};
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
        Shape::Year => return (format::year(store, range.first), String::new()),
        Shape::Day => format::short_weekday_and_day(store, range.first),
        Shape::Month => format::month_name(store, range.first),
        Shape::Quarter | Shape::TwelveMonths | Shape::Months => format!("{}–{}", month(range.first), month(range.last)),
        Shape::Other => format!("{}–{}", date(range.first), date(range.last)),
    };
    let (first, last) = (range.first.year(), range.last.year());
    let year = if first != last {
        format!("{}–{}", format::year(store, range.first), format::year(store, range.last))
    } else if first != today.year() {
        format::year(store, range.first)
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
        let arrows = [("energy.previous", store.locale.back(), Turn::Previous), ("energy.next", store.locale.forth(), Turn::Next)];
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
        if !flag(&card["disable_compare"], false) {
            let versus = store.selections.get(&key).and_then(|s| s.versus);
            let icon = if versus.is_some() { "mdi:checkbox-outline" } else { "mdi:checkbox-blank-outline" };
            let other = if versus.is_some() { None } else { Some(Versus::Before) };
            entries.push(entry("energy.compare", icon, Turn::Compare(other)));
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

/// Says which periods are compared.
pub(crate) struct Comparison;

/// Then the card that says so is hidden.
pub(crate) fn not_compared(store: &Store, card: &Value) -> bool {
    energy::key(card).is_ok_and(|key| store.selections.get(key).is_none_or(|s| s.versus.is_none()))
}

/// A word of a text in several styles, and whether it belongs to the link.
struct Word {
    text: String,
    bold: bool,
    link: bool,
}

const ALERT: u32 = 0x039be5;
const TEXT_LINE: f32 = 20.0;

impl Comparison {
    /// The words of the text, in lines.
    fn lines(ui: &Builder, card: &Value, width: f32) -> (Option<Versus>, Vec<Vec<(f32, Word)>>) {
        let store = ui.context.store;
        let Ok(key) = energy::key(card) else { return (None, vec![]) };
        let Some(versus) = store.selections.get(key).and_then(|s| s.versus) else { return (None, vec![]) };
        let range = ui.energy_range(key);
        let dates = |range: Range| {
            let day = |day| format::long_date(store, day);
            if range.first == range.last { day(range.first) } else { format!("{} - {}", day(range.first), day(range.last)) }
        };
        let (other, label) = match versus {
            Versus::Before => (Versus::LastYear, "energy.versus_year"),
            Versus::LastYear => (Versus::Before, "energy.versus_before"),
        };
        let mut words: Vec<Word> = vec![];
        let mut add = |text: &str, bold: bool, link: bool| {
            for part in crate::letters::parts(text) {
                match words.last_mut() {
                    // Without a space between them, they belong together.
                    Some(last) if !last.text.ends_with(' ') && last.bold == bold && last.link == link && !link => last.text.push_str(part),
                    _ => words.push(Word { text: part.into(), bold, link }),
                }
            }
        };
        let mut rest = format::text(store, "energy.comparing");
        while let Some(at) = rest.find('{') {
            let end = rest[at..].find('}').map_or(rest.len(), |e| at + e + 1);
            add(&rest[..at], false, false);
            add(&dates(if &rest[at..end] == "{start}" { range } else { range.versus(versus) }), true, false);
            rest = &rest[end..];
        }
        add(rest, false, false);
        add(" ", false, false);
        add(&format!("({})", format::text(store, label)), false, true);

        let mut lines: Vec<Vec<(f32, Word)>> = vec![vec![]];
        let mut x = 0.0;
        for word in words {
            let w = text_width(&word.text, 14.0, word.bold);
            if x > 0.0 && x + text_width(word.text.trim_end(), 14.0, word.bold) > width {
                lines.push(vec![]);
                x = 0.0;
            }
            if let Some(line) = lines.last_mut() {
                line.push((x, word));
            }
            x += w;
        }
        (Some(other), lines)
    }

    /// Without the icon and the button to close it.
    fn room(width: f32) -> f32 {
        (width - 40.0 - BUTTON).max(60.0)
    }
}

impl Card for Comparison {
    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        let lines = Self::lines(ui, card, Self::room(width)).1.len().max(1);
        (TEXT_LINE * lines as f32 + 16.0).max(BUTTON)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        let key = match energy::key(card) {
            Ok(key) => key.to_string(),
            Err(problem) => return ui.notice(area, problem),
        };
        let (other, lines) = Self::lines(ui, card, Self::room(area.w));
        let palette = ui.palette;
        let press = |versus| Press::Energy { key: key.clone(), turn: Turn::Compare(versus) };
        let high = TEXT_LINE * lines.len() as f32;
        let (h, middle) = ((high + 16.0).max(BUTTON), (high + 16.0).max(BUTTON) / 2.0);
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, area.w, h, 4.0, 4.0), rgb(ALERT).with_alpha(0.12));
        canvas.icon(&format::glyph("mdi:information-outline"), 20.0, middle, 24.0, rgb(ALERT));
        for (index, line) in lines.iter().enumerate() {
            let y = middle - high / 2.0 + TEXT_LINE * (index as f32 + 0.5);
            for (x, word) in line {
                let color = if word.link { palette.accent } else { palette.text };
                canvas.text(&word.text, 40.0 + x, y, 14.0, color, word.bold, Align::Left);
            }
            let link: Vec<_> = line.iter().filter(|w| w.1.link).collect();
            if let (Some(first), Some(last)) = (link.first(), link.last()) {
                let w = last.0 + text_width(&last.1.text, 14.0, false) - first.0;
                canvas.hit(Rect { x: 40.0 + first.0, y: y - TEXT_LINE / 2.0 - 4.0, w, h: TEXT_LINE + 8.0 }, 4.0, press(other));
            }
        }
        let x = area.w - BUTTON;
        canvas.icon(&format::glyph("mdi:close"), x + BUTTON / 2.0, middle, 24.0, palette.text);
        canvas.hit(Rect { x, y: middle - BUTTON / 2.0, w: BUTTON, h: BUTTON }, BUTTON / 2.0, press(None));
        ui.canvas(area, canvas, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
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
        round(&mut canvas, store.locale.back(), left - 6.0, Turn::Month(-1));
        round(&mut canvas, "mdi:calendar-today", left + 200.0, Turn::ThisMonth);
        round(&mut canvas, store.locale.forth(), left + 246.0, Turn::Month(1));
        let month = format::month(store, picker.month, true);
        canvas.text(&month, left + 171.0, head, 14.0, palette.text, true, Align::Right);
        let first = picker.month - chrono::Days::new(u64::from(store.locale.days_into_week(picker.month)));
        let today = self.clock().date_naive();
        let weeks = if low || !beside { 38.0 } else { 42.0 };
        for index in 0..42 {
            let day = first + chrono::Days::new(index);
            let (column, line) = ((index % 7) as f32, (index / 7) as f32);
            let x = left + 40.0 * column;
            if index < 7 {
                let name: String = format::weekday_letter(store, day);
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
            canvas.text(&format::day_number(store, day), x, y, 14.0, color, false, Align::Center);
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
    fn says_what_is_compared() {
        let mut store = Store::new("en");
        let card = serde_json::json!({"type": "energy-compare"});
        assert!(not_compared(&store, &card));
        let now = energy::midnight("2026-12-23".parse().unwrap()) + chrono::Duration::hours(12);
        let text = |store: &Store| -> String {
            let ui = Builder::new(store, 400.0, true, now.timestamp() as f64);
            assert!(ui.visible(&card));
            Comparison::lines(&ui, &card, 300.0).1.into_iter().flatten().map(|w| w.1.text).collect()
        };
        let compare = |store: &mut Store, versus| {
            store.selections.entry(String::new()).or_default().turn(&mut None, Turn::Compare(versus), now, chrono::Weekday::Mon);
        };
        compare(&mut store, Some(Versus::Before));
        assert_eq!(text(&store), "You are comparing the period December 23, 2026 with the period December 22, 2026 (Compare previous year)");
        compare(&mut store, Some(Versus::LastYear));
        assert!(text(&store).ends_with("December 23, 2025 (Compare previous period)"));
        compare(&mut store, None);
        assert!(not_compared(&store, &card));
    }

    #[test]
    fn titles() {
        let today: NaiveDate = "2026-12-24".parse().unwrap();
        let cases = [
            (("2026-12-23", "2026-12-23"), ("Mi., 23. Dez.", ""), ("Wed, Dec 23", "")),
            (("2026-12-01", "2026-12-31"), ("Dezember", ""), ("December", "")),
            (("2025-10-01", "2025-12-31"), ("Okt–Dez", "2025"), ("Oct–Dec", "2025")),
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
