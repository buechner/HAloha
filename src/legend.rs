//! Legends of graphs, and the button that shows all of a long one.
//!
//! Sizes and behaviour follow the Home Assistant frontend (Apache-2.0), see
//! NOTICE.md.

use crate::{Hit, Kind};
use crate::canvas::{Align, Canvas, block, fit, rgb, text_width};
use crate::cards::{Actions, Builder, GAP, flag};
use crate::chart_touch::{Key, quiet};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::time_axis::FONT;
use serde_json::Value;
use slint::Color;

/// Stands among the hidden entries for the button.
pub(crate) const MORE: &str = "\0more";
/// Above the first row.
const ABOVE: f32 = 12.0;
const ROW: f32 = 24.0;
/// Height of the button, and the space at its sides.
pub(crate) const BUTTON: f32 = 24.0;
const ASIDE: f32 = 8.0;
const BUTTON_FONT: f32 = 12.25;
const ICON: f32 = 18.0;
/// At both sides of an entry.
const MARGIN: f32 = 2.0;
/// Our texts are not exactly as wide as those of a browser.
const SLACK: f32 = 2.0;
/// A legend has two rows, and three if it is narrow.
const ROWS: usize = 2;
const NARROW: f32 = 450.0;
/// The most that the rows take of the height they share with a chart.
const SHARE: f32 = 0.6;

/// An entry of a legend.
pub(crate) struct Entry {
    /// What a touch hides.
    pub id: String,
    pub name: String,
    pub value: String,
    pub color: Color,
    /// Shown when the entry is touched.
    pub entity: Option<String>,
}

/// Something in a row, with its text and width.
enum Part {
    Entry(usize, String, f32),
    More(Button),
}

impl Part {
    fn width(&self) -> f32 {
        match self {
            Self::Entry(_, _, w) => *w,
            Self::More(button) => button.width() + 2.0 * MARGIN,
        }
    }
}

/// A legend as it is laid out.
pub(crate) struct Legend {
    chart: Key,
    entries: Vec<Entry>,
    rows: Vec<Vec<Part>>,
    width: f32,
    /// The height of its place, if it is higher than that.
    place: Option<f32>,
}

impl Legend {
    pub fn height(&self) -> f32 {
        self.place.unwrap_or_else(|| self.full_height())
    }

    fn full_height(&self) -> f32 {
        let rows = self.rows.len() as f32;
        if self.rows.is_empty() { 0.0 } else { ABOVE + rows * ROW + (rows - 1.0) * GAP }
    }

    /// Smallest height for this legend and its chart.
    pub fn lowest(&self) -> f32 {
        (self.height() - ABOVE).max(0.0) / SHARE
    }

    /// Lets the legend scroll if it takes too much of this height from the chart.
    pub fn within(mut self, height: f32) -> Self {
        let most = height.max(0.0) * SHARE + ABOVE;
        self.place = Some(most).filter(|most| self.full_height() > most + 0.5);
        self
    }
}

/// The button that shows all of a legend, or less of it.
pub(crate) struct Button {
    text: String,
    all: bool,
}

impl Button {
    pub fn width(&self) -> f32 {
        ASIDE + text_width(&self.text, BUTTON_FONT, true) + 4.0 + ICON + ASIDE
    }
}

/// How many entries fit in the rows, with room for the button after them unless
/// all of them fit.
fn fitting(widths: &[f32], more: f32, width: f32, gap: f32, rows: usize) -> usize {
    let fits = |end: f32, w: f32| end == 0.0 || end + gap + w <= width;
    let (mut row, mut end, mut fit) = (1, 0.0, 0);
    for (index, w) in widths.iter().enumerate() {
        if row < rows || fits(end, more) {
            fit = index;
        }
        if fits(end, *w) {
            end += if end == 0.0 { *w } else { gap + w };
        } else {
            row += 1;
            end = *w;
        }
        if row > rows {
            return fit;
        }
    }
    widths.len()
}

impl Builder<'_> {
    /// How many entries of these widths are shown, and the button after them if
    /// there are too many. `margin` is what the button has at its sides.
    pub(crate) fn shorten(&self, card: &Value, chart: &Key, widths: &[f32], width: f32, gap: f32, margin: f32) -> (usize, Option<Button>) {
        let store = self.context.store;
        let more = |count: usize| Button { text: format!("{} ({count})", format::text(store, "legend.more")), all: false };
        let rows = if width < NARROW { ROWS + 1 } else { ROWS };
        let count = widths.len();
        let fit = |hidden: usize| fitting(widths, more(hidden).width() + 2.0 * margin, width, gap, rows);
        // The button is as wide as it will be.
        let fit = fit(count - fit(count));
        if fit == count {
            return (count, None);
        }
        if flag(&card["expand_legend"], false) != self.is_hidden(chart, MORE) {
            return (count, Some(Button { text: format::text(store, "legend.less").into(), all: true }));
        }
        (fit, Some(more(count - fit)))
    }

    /// Draws the button from its upper left corner.
    pub(crate) fn legend_button(&self, canvas: &mut Canvas, button: &Button, chart: &Key, x: f32, y: f32) {
        let (w, middle, ink) = (button.width(), y + BUTTON / 2.0, self.palette.text);
        canvas.fill(block(x, y, w, BUTTON, BUTTON / 2.0, BUTTON / 2.0), rgb(if self.dark { 0x393939 } else { 0xdedede }));
        canvas.text(&button.text, x + ASIDE, middle, BUTTON_FONT, ink, true, Align::Left);
        let icon = if button.all { "mdi:chevron-up" } else { "mdi:chevron-down" };
        canvas.icon(&format::glyph(icon), x + w - ASIDE - ICON / 2.0, middle, ICON, ink);
        canvas.hit(Rect { x, y: y - 4.0, w, h: BUTTON + 8.0 }, 12.0, Press::Hide { chart: chart.clone(), id: MORE.into() });
    }

    /// Lays out the legend of a chart of this card.
    pub(crate) fn legend(&self, card: &Value, chart: &Key, entries: Vec<Entry>, width: f32) -> Legend {
        let texts: Vec<(String, f32)> = entries
            .iter()
            .map(|entry| {
                let value = if entry.value.is_empty() { 0.0 } else { 4.0 + text_width(&entry.value, FONT, false) };
                let extra = MARGIN + ICON + 4.0 + value + MARGIN;
                let limit = match entries.len() {
                    1 => width,
                    _ if entry.value.is_empty() => width.min(220.0),
                    _ => width.min(300.0),
                };
                let name = fit(&entry.name, FONT, false, limit - extra);
                let w = extra + text_width(&name, FONT, false);
                (name, w)
            })
            .collect();
        let widths: Vec<f32> = texts.iter().map(|t| t.1).collect();
        let (shown, more) = self.shorten(card, chart, &widths, width + SLACK, GAP, MARGIN);

        let parts = texts.into_iter().take(shown).enumerate().map(|(index, (name, w))| Part::Entry(index, name, w));
        let mut rows: Vec<Vec<Part>> = vec![];
        let mut end = 0.0;
        for part in parts.chain(more.map(Part::More)) {
            let w = part.width();
            match rows.last_mut() {
                Some(row) if end + GAP + w <= width + SLACK => {
                    row.push(part);
                    end += GAP + w;
                }
                _ => {
                    rows.push(vec![part]);
                    end = w;
                }
            }
        }
        Legend { chart: chart.clone(), entries, rows, width, place: None }
    }

    /// Draws a legend below a chart that ends at the given place, on top of the
    /// card. The icons hide what is in the chart. The names do the same, or
    /// show details if there are any.
    pub(crate) fn draw_legend(&mut self, legend: &Legend, x: f32, y: f32) {
        if let Some(height) = legend.place {
            return self.scrolled_legend(legend, Rect { x, y, w: legend.width, h: height });
        }
        let Legend { chart, entries, rows, width, .. } = legend;
        let all: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        for (index, row) in rows.iter().enumerate() {
            let total: f32 = row.iter().map(Part::width).sum::<f32>() + GAP * (row.len() - 1) as f32;
            let mut at = x + (width - total) / 2.0;
            for part in row {
                let place = Rect { x: at, y: y + ABOVE + index as f32 * (ROW + GAP), w: part.width(), h: ROW };
                at += place.w + GAP;
                let mut canvas = Canvas::default();
                let (entry, name) = match part {
                    Part::Entry(index, name, _) => (&entries[*index], name),
                    Part::More(button) => {
                        self.legend_button(&mut canvas, button, chart, MARGIN, 4.0);
                        self.canvas(Rect { y: place.y - 4.0, h: ROW + 8.0, ..place }, canvas, false, 0.0, quiet());
                        continue;
                    }
                };
                let presses = self.legend_entry(&mut canvas, chart, entry, name, &all, 0.0, 0.0);
                self.push(Kind::Legend, place, |_| {}, Actions { presses, ..quiet() });
                self.fill_last(canvas);
            }
        }
    }

    /// Draws an entry, and returns what its icon, its name and a long touch do.
    #[allow(clippy::too_many_arguments)]
    fn legend_entry(&self, canvas: &mut Canvas, chart: &Key, entry: &Entry, name: &str, all: &[String], x: f32, y: f32) -> Vec<Press> {
        let palette = self.palette;
        let (icon, color, ink) = if self.is_hidden(chart, &entry.id) {
            ("mdi:circle-outline", palette.secondary, palette.secondary)
        } else {
            ("mdi:check-circle", entry.color, palette.text)
        };
        canvas.icon(&format::glyph(icon), x + 11.0, y + 12.0, ICON, color);
        let used = canvas.text(name, x + 24.0, y + 12.0, FONT, ink, false, Align::Left);
        canvas.text(&entry.value, x + 28.0 + used, y + 12.0, FONT, palette.secondary, false, Align::Left);
        let hide = Press::Hide { chart: chart.clone(), id: entry.id.clone() };
        let name = entry.entity.clone().map_or_else(|| hide.clone(), Press::Details);
        vec![hide, name, Press::Solo { chart: chart.clone(), id: entry.id.clone(), all: all.to_vec() }]
    }

    /// Draws a legend that is higher than its place.
    fn scrolled_legend(&mut self, legend: &Legend, area: Rect) {
        let all: Vec<String> = legend.entries.iter().map(|e| e.id.clone()).collect();
        let mut canvas = Canvas::default();
        let (mut hits, mut presses) = (vec![], vec![]);
        for (index, row) in legend.rows.iter().enumerate() {
            let total: f32 = row.iter().map(Part::width).sum::<f32>() + GAP * (row.len() - 1) as f32;
            let mut at = (legend.width - total) / 2.0;
            let y = ABOVE + index as f32 * (ROW + GAP);
            let hit = |x: f32, w: f32| Hit { x, y: y - 4.0, w, h: ROW + 8.0, radius: -1.0 };
            for part in row {
                match part {
                    Part::Entry(entry, name, w) => {
                        presses.extend(self.legend_entry(&mut canvas, &legend.chart, &legend.entries[*entry], name, &all, at, y));
                        hits.extend([hit(at - 6.0, 29.0), hit(at + 23.0, w - 21.0)]);
                    }
                    Part::More(button) => {
                        self.legend_button(&mut canvas, button, &legend.chart, at + MARGIN, y);
                        // It is the last one.
                        hits.push(hit(at, part.width()));
                        presses.append(&mut canvas.presses);
                    }
                }
                at += part.width() + GAP;
            }
        }
        canvas.hits = hits;
        self.push(Kind::Legends, area, |_| {}, Actions { presses, ..quiet() });
        self.fill_last(canvas);
        self.scrolls(legend.full_height());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart_touch::{key, toggle};
    use crate::store::Store;
    use serde_json::json;
    use slint::Model;

    #[test]
    fn fits_entries_like_the_original() {
        assert_eq!(fitting(&[100.0; 4], 50.0, 212.0, 12.0, 2), 4);
        assert_eq!(fitting(&[100.0; 5], 50.0, 212.0, 12.0, 2), 3);
        assert_eq!(fitting(&[100.0; 5], 50.0, 100.0, 12.0, 3), 2);
        assert_eq!(fitting(&[], 50.0, 100.0, 12.0, 3), 0);
    }

    fn legend(store: &Store, card: &Value, count: usize, value: &str, width: f32) -> (Vec<usize>, String, f32) {
        let ui = Builder::new(store, width, true, 0.0);
        let entry = |i| Entry { id: format!("{i}"), name: format!("Entry number {i}"), value: value.into(), color: rgb(0), entity: None };
        let legend = ui.legend(card, &key(card, 0), (0..count).map(entry).collect(), width);
        let text = legend.rows.iter().flatten().find_map(|p| if let Part::More(b) = p { Some(b.text.clone()) } else { None });
        (legend.rows.iter().map(Vec::len).collect(), text.unwrap_or_default(), legend.height())
    }

    #[test]
    fn a_long_legend_has_two_rows_until_it_is_opened() {
        let mut store = Store::new("en");
        let card = json!({"type": "history-graph"});
        let (rows, text, height) = legend(&store, &card, 20, "", 500.0);
        assert_eq!((rows.len(), height), (2, 68.0));
        assert_eq!(text, format!("More ({})", 20 - (rows[0] + rows[1] - 1)));
        // A narrow one has three.
        assert_eq!(legend(&store, &card, 20, "", 300.0).0.len(), 3);
        // There is no button if all of it fits.
        assert_eq!(legend(&store, &card, 2, "", 500.0), (vec![2], String::new(), 36.0));
        assert_eq!(legend(&store, &card, 0, "", 500.0), (vec![], String::new(), 0.0));

        toggle(store.hidden.entry(key(&card, 0)).or_default(), MORE);
        let (rows, text, _) = legend(&store, &card, 20, "", 500.0);
        assert_eq!((rows.iter().sum::<usize>(), text.as_str()), (21, "Less"));
        // Only this chart was opened.
        let other = json!({"type": "history-graph", "title": "Other"});
        assert_eq!(legend(&store, &other, 20, "", 500.0).0.len(), 2);
        let open = json!({"type": "history-graph", "expand_legend": true});
        assert_eq!(legend(&store, &open, 20, "", 500.0).1, "Less");
        toggle(store.hidden.entry(key(&open, 0)).or_default(), MORE);
        assert!(legend(&store, &open, 20, "", 500.0).1.starts_with("More"));
    }

    #[test]
    fn leaves_room_for_the_chart() {
        let store = Store::new("en");
        let ui = Builder::new(&store, 500.0, true, 0.0);
        let card = json!({"expand_legend": true});
        let entry = |i| Entry { id: format!("{i}"), name: format!("Entry number {i}"), value: String::new(), color: rgb(0), entity: None };
        let legend = |height| ui.legend(&card, &key(&card, 0), (0..40).map(entry).collect(), 300.0).within(height);
        assert_eq!(legend(9000.0).rows.iter().map(Vec::len).sum::<usize>(), 41);
        let low = legend(200.0);
        // All of it is still there, but it scrolls.
        assert_eq!((low.height(), low.rows.iter().map(Vec::len).sum::<usize>()), (132.0, 41));
        assert!((legend(9000.0).lowest() * SHARE + ABOVE - legend(9000.0).height()).abs() < 0.01);
        assert_eq!(legend(10.0).height(), 18.0);

        let mut ui = Builder::new(&store, 500.0, true, 0.0);
        ui.draw_legend(&low, 10.0, 20.0);
        let view = ui.finish(500.0);
        let (item, presses) = (&view.above[0], &view.actions[0].presses);
        assert!(item.kind == Kind::Legends && item.h == 132.0 && item.tall == low.full_height());
        // Two areas and three functions for each entry, and the button.
        assert_eq!((item.hits.row_count(), presses.len()), (81, 121));
        assert!(matches!(&presses[5], Press::Solo { id, .. } if id == "1"));
        assert!(matches!(&presses[120], Press::Hide { id, .. } if id == MORE));
    }

    #[test]
    fn long_names_are_cut() {
        let store = Store::new("en");
        let ui = Builder::new(&store, 1000.0, true, 0.0);
        let widest = |count: usize, value: &str| {
            let entry = |_| Entry { id: String::new(), name: "A long name ".repeat(9), value: value.into(), color: rgb(0), entity: None };
            let legend = ui.legend(&json!({}), &key(&json!({}), 0), (0..count).map(entry).collect(), 1000.0);
            legend.rows.iter().flatten().map(Part::width).fold(0.0, f32::max)
        };
        assert!((190.0..=220.0).contains(&widest(2, "")));
        assert!((270.0..=300.0).contains(&widest(2, "5 W")));
        assert!(widest(1, "") > 300.0);
    }
}
