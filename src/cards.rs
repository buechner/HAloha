//! Turns a dashboard view into positioned items for the UI.
//!
//! Sizes, defaults and behaviour follow the Home Assistant frontend
//! (Apache-2.0), see NOTICE.md.

use crate::special_rows::{self, Edge};
use crate::date_row::DateRow;
use crate::value_row::{self, ValueRow};
use crate::canvas::{Align, Canvas, Face, Palette, rgb, styled_width, text_width, wrap};
use crate::action::{self, toggles_by_default};
use crate::area_card;
use crate::card::{self, GridSize};
use crate::entity_filter;
use crate::client::Command;
use crate::color::{self, Rgb};
use crate::condition::{self, Context};
use crate::css;
use crate::dials::{self, DialSpec, Field};
use crate::features::{self, Press};
use crate::format;
use crate::grid::{self, Cell, Rect};
use crate::media_card;
use crate::mirror;
use crate::media_row::{self, MediaRow};
use crate::picture_cards::{Portrait, picture_radius};
use crate::pictures::Request;
use crate::store::{Entity, Feed, Store, domain};
use crate::{Badge, Item, Kind};
use serde_json::{Value, json};
use slint::{ModelRc, VecModel};
use std::rc::Rc;

pub(crate) const GAP: f32 = 8.0;
pub(crate) const ROW: f32 = 56.0;
/// Space beside the columns of a masonry view.
pub(crate) const TITLE: f32 = 72.8;
/// Both borders of a card together.
pub(crate) const BORDER: f32 = 2.0;

/// What the parts of an item do when they are used.
#[derive(Debug, Clone, Default)]
pub struct Actions {
    pub entity: Option<String>,
    pub tap: Value,
    pub hold: Value,
    pub icon_tap: Value,
    pub icon_hold: Value,
    /// Double taps do nothing unless they are configured.
    pub double: Value,
    pub icon_double: Value,
    /// Switch, text button or cover buttons of a row.
    pub controls: Vec<Command>,
    pub dial: Option<DialSpec>,
    /// What a button inside of a card does.
    pub press: Option<Press>,
    /// What the parts of a drawing do.
    pub presses: Vec<Press>,
    /// What taps on areas of a chart do instead of showing values.
    pub spots: Vec<(Rect, Press)>,
    /// The alarm card whose code is entered here.
    pub code: Option<Rc<str>>,
    /// The entries of a list that can be moved.
    pub grip: Option<Rc<crate::todo_card::Grip>>,
    /// The presets of a timer that can be moved.
    pub pills: Option<Rc<crate::timer_presets::Pills>>,
}

/// Items that scroll sideways in an area of the page.
#[derive(Default)]
pub struct Strip {
    pub area: Rect,
    /// Width of the content.
    pub width: f32,
    pub items: Vec<Item>,
    pub(crate) actions: Vec<Actions>,
}

pub struct View {
    pub items: Vec<Item>,
    /// Items above the page: lists that scroll by themselves, and small windows.
    pub above: Vec<Item>,
    pub strip: Option<Strip>,
    /// Of the items, then of those above, and then of those in the strip.
    pub actions: Vec<Actions>,
    pub height: f32,
    /// Images that the view shows.
    pub pictures: Vec<Request>,
    /// Whether something in it changes every second.
    pub ticking: bool,
    /// Milliseconds after which something in it moves by itself.
    pub beat: Option<u64>,
    /// What the view needs beside the feeds of its configuration.
    pub feeds: Vec<Feed>,
    /// The energy that cards show, by collection.
    pub energies: Vec<(String, Feed)>,
}

/// Styles that a card inside of another card does not lose.
#[derive(Clone, Copy, Default)]
pub(crate) struct Keep {
    pub background: bool,
    pub border: bool,
    pub shadow: bool,
}

pub struct Builder<'a> {
    pub(crate) context: Context<'a>,
    pub(crate) palette: Palette,
    pub(crate) dark: bool,
    pub(crate) disabled: Rgb,
    pub(crate) now: f64,
    /// Whether cards are placed directly in a section, which gives them fixed heights.
    pub(crate) in_section: bool,
    pub(crate) items: Vec<Item>,
    pub(crate) actions: Vec<Actions>,
    pub(crate) above: Vec<(Item, Actions)>,
    /// Items pushed now are cut off at this area.
    pub(crate) clip: Option<Rect>,
    pub(crate) pictures: Vec<Request>,
    pub(crate) scale: f32,
    /// Whether the height of the card follows from its content only.
    pub(crate) natural: bool,
    /// Height of the visible area, which a panel view fills.
    pub(crate) height: f32,
    /// Whether cards have no border and square corners.
    pub(crate) flat: bool,
    /// Whether cards are parts of another card, without border and background.
    pub(crate) bare: bool,
    /// What such cards keep if their own styles set it.
    pub(crate) keep: Keep,
    /// Width of the borders that such cards lack. They are laid out with them.
    pub(crate) edge: f32,
    /// The card around them, if it cuts off their corners.
    pub(crate) frame: Option<Rect>,
    pub(crate) ticking: bool,
    pub(crate) beat: Option<u64>,
    pub(crate) feeds: Vec<Feed>,
    pub(crate) energies: Vec<(String, Feed)>,
    /// Whether a card is laid out for a section, where it can have a fixed number of rows.
    pub(crate) in_grid: bool,
    /// A small window above all cards, and what a tap beside it does.
    pub(crate) popover: Option<(Rect, Canvas, Press)>,
    /// Drawings with the values of a chart, above all cards.
    pub(crate) tips: Vec<(Rect, Canvas)>,
    /// Badges in one line, which can be wider than the view.
    pub(crate) strip: Option<Strip>,
    /// Alignment of texts in the heading of a view: 0 for the left, 0.5 for the middle.
    pub(crate) align: f32,
    /// Items pushed now are not turned around if the language is written from right to left.
    pub(crate) steady: Option<Rect>,
}

/// Line heights of the texts in a button card.
const NAME_LINE: f32 = 19.2;
const STATE_LINE: f32 = 15.12;

/// Sizes inside a button card.
#[derive(Default)]
struct ButtonLayout {
    padding: f32,
    /// Height for the icon, and the size it is drawn in.
    icon: f32,
    glyph: f32,
    gap: f32,
    name: Vec<String>,
    state: Vec<String>,
}

impl ButtonLayout {
    fn content(&self) -> f32 {
        self.icon + self.gap + NAME_LINE * self.name.len() as f32 + STATE_LINE * self.state.len() as f32
    }
}

pub(crate) fn none() -> Value {
    json!({"action": "none"})
}

pub(crate) fn or(value: &Value, default: Value) -> Value {
    if value.is_null() { default } else { value.clone() }
}

fn has_action(action: &Value) -> bool {
    action["action"] != "none"
}

/// The same for an action that is not there by default.
pub(crate) fn is_action(action: &Value) -> bool {
    action.is_object() && has_action(action)
}

pub(crate) fn cards(config: &Value) -> impl Iterator<Item = &Value> {
    config["cards"].as_array().into_iter().flatten()
}

pub(crate) fn kind(card: &Value) -> &str {
    match card["type"].as_str().unwrap_or("") {
        // Its old name.
        "entity-button" => "button",
        name => name,
    }
}

pub(crate) fn flag(value: &Value, default: bool) -> bool {
    value.as_bool().unwrap_or(default)
}

/// Whether a picture may take the place of the icon.
fn icon_is_free(entry: &Value) -> bool {
    let set = |key: &str| entry[key].as_str().is_some_and(|text| !text.is_empty());
    set("image") || !set("icon")
}

/// Rows and cells are written either as an entity ID or as an object.
pub(crate) fn as_config(entry: &Value) -> Value {
    if entry.is_string() { json!({"entity": entry}) } else { entry.clone() }
}

impl<'a> Builder<'a> {
    pub fn new(store: &'a Store, width: f32, dark: bool, now: f64) -> Self {
        Self {
            context: Context { store, width, now, columns: None },
            palette: Palette::new(dark),
            dark,
            disabled: if dark { 0x6f6f6f } else { 0xbdbdbd },
            now,
            in_section: false,
            items: Vec::new(),
            actions: Vec::new(),
            above: Vec::new(),
            clip: None,
            pictures: Vec::new(),
            scale: 1.0,
            natural: false,
            height: 0.0,
            flat: false,
            bare: false,
            keep: Keep::default(),
            edge: 0.0,
            frame: None,
            ticking: false,
            beat: None,
            feeds: Vec::new(),
            energies: Vec::new(),
            in_grid: false,
            popover: None,
            tips: Vec::new(),
            strip: None,
            align: 0.0,
            steady: None,
        }
    }

    /// Physical pixels per logical pixel, for the size of images.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Height of the area for the view.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(crate) fn finish(mut self, height: f32) -> View {
        // What stays at its place is in front of the lists that scroll below it.
        self.above.sort_by_key(|(item, _)| item.pinned);
        if let Some((mut area, canvas, close)) = self.popover.take() {
            let all = Rect { x: 0.0, y: 0.0, w: self.context.width, h: height.max(self.height) };
            let mut behind = Canvas::default();
            behind.hit(all, -1.0, close);
            self.canvas(all, behind, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
            self.rise();
            area.x = area.x.min(all.w - area.w).max(0.0);
            area.y = area.y.min(all.h - area.h).max(0.0);
            self.canvas(area, canvas, false, 0.0, Actions { tap: none(), hold: none(), ..Default::default() });
            self.rise();
        }
        self.raise_tips();
        let mirrored = self.mirrored();
        let (mut above, actions): (Vec<Item>, Vec<Actions>) = self.above.into_iter().unzip();
        self.actions.extend(actions);
        let mut strip = self.strip.take().map(|mut strip| {
            self.actions.append(&mut strip.actions);
            strip
        });
        if mirrored {
            let width = self.context.width;
            mirror::items(&mut self.items, width);
            mirror::items(&mut above, width);
            if let Some(strip) = &mut strip {
                strip.area.x = width - strip.area.x - strip.area.w;
                mirror::items(&mut strip.items, strip.width);
            }
        }
        View { strip, items: self.items, above, actions: self.actions, height, pictures: self.pictures, ticking: self.ticking, beat: self.beat, feeds: self.feeds, energies: self.energies }
    }

    /// Asks for something once, however many cards use it.
    pub(crate) fn need(&mut self, feed: Feed) {
        if !self.feeds.contains(&feed) {
            self.feeds.push(feed);
        }
    }

    pub(crate) fn entity(&self, id: &Value) -> Option<&'a Entity> {
        self.context.store.get(id.as_str()?)
    }

    pub(crate) fn visible(&self, config: &Value) -> bool {
        condition::all(&self.context, &config["visibility"])
            && (kind(config) != "conditional" || condition::all(&self.context, &config["conditions"]))
            && config["disabled"] != true
            && !(kind(config) == "markdown" && self.markdown_hidden(config))
            && !(kind(config) == "entity-filter" && entity_filter::hidden(self, config))
            && !(kind(config) == "energy-compare" && crate::energy_date::not_compared(self.context.store, config))
            && !crate::summary_cards::hidden(self.context.store, config)
    }

    /// Estimated size in units of 50 pixels, used to balance masonry columns.
    pub(crate) fn card_size(&self, card: &Value) -> f32 {
        if let Some(found) = card::find(kind(card)) {
            return found.masonry_size(self, card);
        }
        let list = |key: &str| card[key].as_array().map_or(0, Vec::len);
        match kind(card) {
            "tile" => tile_rows(card) as f32,
            "button" => 4.0 * f32::from(flag(&card["show_icon"], true)) + f32::from(flag(&card["show_name"], true)),
            "entities" => {
                let edges = ["header", "footer"].iter().filter(|k| !card[**k].is_null()).count();
                list("entities").max(1) as f32 + if self.has_header(card) { 2.0 } else { 0.0 } + 3.0 * edges as f32
            }
            "glance" => {
                let per_row = ["show_icon", "show_name", "show_state"].iter().filter(|k| flag(&card[**k], true)).count();
                let rows = list("entities").div_ceil(card["columns"].as_u64().unwrap_or(5).max(1) as usize);
                (rows * per_row) as f32 + if card["title"].is_string() { 2.0 } else { 0.0 }
            }
            "horizontal-stack" => cards(card).map(|c| self.card_size(c)).fold(0.0, f32::max),
            "vertical-stack" => cards(card).map(|c| self.card_size(c)).sum(),
            "grid" => {
                let columns = grid_columns(card);
                let rows = cards(card).count().div_ceil(columns).max(1) as f32;
                let title = f32::from(card["title"].is_string());
                if flag(&card["square"], true) {
                    rows * match columns { 1 => 5.0, 2 => 3.0, 3 => 2.0, _ => 1.0 } + title
                } else {
                    cards(card).map(|c| self.card_size(c)).fold(0.0, f32::max) * rows + title
                }
            }
            "conditional" => self.card_size(&card["card"]),
            "area" => area_card::card_size(card),
            "media-control" => 3.0,
            "calendar" => 12.0,
            "alarm-panel" => {
                let numeric = self.entity(&card["entity"]).is_some_and(|e| e.attr_str("code_format") == Some("number"));
                if numeric { 10.0 } else { 4.0 }
            }
            "entity" | "sensor" | "statistic" => 2.0 + if crate::sparkline::Footer::of(card).is_some() || !card["footer"].is_null() { 3.0 } else { 0.0 },
            "picture" => 5.0,
            "markdown" => card["card_size"].as_f64().map_or_else(
                || {
                    let lines = card["content"].as_str().unwrap_or("").split('\n').count();
                    (lines as f32 / 2.0).round() + f32::from(card["title"].is_string())
                },
                |size| size as f32,
            ),
            "picture-entity" | "picture-glance" => 3.0,
            "picture-elements" => 4.0,
            "light" => 5.0,
            "thermostat" | "humidifier" => 7.0,
            "statistics-graph" => {
                let legend = if flag(&card["hide_legend"], false) { 0 } else { list("entities") };
                5.0 + if card["title"].is_string() { 2.0 } else { 0.0 } + legend as f32
            }
            "history-graph" if card["title"].is_string() => 2.0,
            "history-graph" => 2.0 * list("entities").max(1) as f32,
            _ => 1.0,
        }
    }

    // ----- Cards -----

    /// The part of `edge` that applies to a card. Those without a border of
    /// their own have none, and a `button-card` knows whether it has one.
    fn outside(&self, card: &Value) -> f32 {
        let without = ["heading", "vertical-stack", "horizontal-stack", "grid", "conditional", "entity-filter", "toggle-group", "custom:button-card", "custom:mushroom-chips-card", "custom:mushroom-title-card"];
        if without.contains(&kind(card)) { 0.0 } else { self.edge }
    }

    /// Natural height of a card for the given width.
    pub(crate) fn measure(&mut self, card: &Value, w: f32) -> f32 {
        let edge = self.outside(card);
        self.card_height(card, w + edge) - edge
    }

    fn card_height(&mut self, card: &Value, w: f32) -> f32 {
        if let Some(found) = card::find(kind(card)) {
            return found.height(self, card, w);
        }
        match kind(card) {
            "tile" => {
                let head = tile_height(card, !flag(&card["hide_state"], false));
                head + self.entity(&card["entity"]).map_or(0.0, |entity| below_height(entity, card))
            }
            "heading" if card["heading_style"] == "subtitle" => 24.0,
            "heading" => 26.0,
            "button" => {
                let layout = self.button_layout(card, w, None);
                (layout.padding + layout.content() + BORDER).max(24.0)
            }
            "entities" => {
                let rows = self.rows(card);
                let on_top = self.starts_with_rows(card);
                let heights: f32 = rows.iter().enumerate().map(|(i, r)| self.row_height(r, on_top && i == 0, w - BORDER - 32.0)).sum();
                let title = if self.has_header(card) { TITLE - 8.0 } else { 16.0 };
                let edges = self.edge_height(&card["header"], Edge::Header, w - BORDER) + self.edge_height(&card["footer"], Edge::Footer, w - BORDER);
                title + heights + GAP * rows.len().saturating_sub(1) as f32 + edges + BORDER
            }
            "glance" => {
                let (_, rows, cell) = glance_grid(card);
                let top = if card["title"].is_string() { TITLE } else { 16.0 };
                top + rows as f32 * cell + 4.0 + BORDER
            }
            "vertical-stack" => {
                let heights: Vec<f32> = self.children(card).iter().map(|c| self.measure(c, w)).collect();
                stack_title(card) + heights.iter().sum::<f32>() + GAP * heights.len().saturating_sub(1) as f32
            }
            "horizontal-stack" => {
                let children = self.children(card);
                let w = (w - GAP * children.len().saturating_sub(1) as f32) / children.len().max(1) as f32;
                stack_title(card) + children.iter().map(|c| self.measure(c, w)).fold(0.0, f32::max)
            }
            "grid" => {
                let children = self.children(card);
                let (cells, columns) = self.grid_cells(card, &children, w);
                stack_title(card) + grid::place(&cells, columns, w, GAP, GAP).1
            }
            "conditional" => self.measure(&card["card"], w),
            // A message instead of the card has a fixed height.
            "alarm-panel" | "entity" | "sensor" | "picture-entity" | "light" | "thermostat" | "humidifier" if self.entity(&card["entity"]).is_none() => ROW,
            "area" => self.area_height(card, w),
            "media-control" => self.media_height(card, w),
            "alarm-panel" => self.alarm_height(card, w),
            "calendar" => self.calendar_height(card, w),
            "entity" | "sensor" => self.entity_height(card, w),
            "picture" => self.picture_height(card, w),
            "markdown" => self.markdown_height(card, w),
            "picture-entity" => (self.shown_height(card, w - BORDER) + BORDER).max(75.0),
            "picture-glance" => (self.shown_height(card, w - BORDER) + BORDER).max(48.0),
            "picture-elements" => {
                let title = if card["title"].is_string() { TITLE } else { 0.0 };
                title + self.shown_height(card, w - BORDER) + BORDER
            }
            "light" => self.light_height(w),
            "thermostat" | "humidifier" => self.thermostat_height(card, w),
            "statistic" => self.statistic_height(card, w),
            "statistics-graph" => self.statistics_height(card, w),
            "history-graph" => self.history_height(card, w),
            _ => ROW,
        }
    }

    pub(crate) fn children<'c>(&self, card: &'c Value) -> Vec<&'c Value> {
        cards(card).filter(|c| self.visible(c)).collect()
    }

    fn grid_cells(&mut self, card: &Value, children: &[&Value], w: f32) -> (Vec<Cell>, usize) {
        let columns = grid_columns(card);
        let track = (w - GAP * (columns - 1) as f32) / columns as f32;
        let square = flag(&card["square"], true);
        let mut heights: Vec<f32> = children.iter().map(|c| self.measure(c, track)).collect();
        if square {
            // Every row is as high as the highest card, and at least square.
            let height = heights.iter().copied().fold(track, f32::max);
            heights.fill(height);
        }
        let cells = heights.into_iter().map(|height| Cell { columns: 1, rows: 1, height }).collect();
        (cells, columns)
    }

    pub(crate) fn place(&mut self, card: &Value, area: Rect) {
        let edge = self.outside(card);
        self.draw_card(card, Rect { x: area.x - edge / 2.0, y: area.y - edge / 2.0, w: area.w + edge, h: area.h + edge });
    }

    fn draw_card(&mut self, card: &Value, area: Rect) {
        if let Some(found) = card::find(kind(card)) {
            return found.draw(self, card, area);
        }
        match kind(card) {
            "tile" => self.tile(card, area),
            "heading" => self.heading(card, area),
            "button" => self.button(card, area),
            "entities" => self.entities(card, area),
            "glance" => self.glance(card, area),
            "conditional" => self.place(&card["card"], area),
            "area" => self.area_card(card, area),
            "media-control" => self.media_control(card, area),
            "alarm-panel" => self.alarm_panel(card, area),
            "calendar" => self.calendar(card, area),
            "entity" | "sensor" => self.entity_card(card, area),
            "picture" => self.picture(card, area),
            "markdown" => self.markdown(card, area),
            "picture-entity" => self.picture_entity(card, area),
            "picture-glance" => self.picture_glance(card, area),
            "picture-elements" => self.picture_elements(card, area),
            "light" => self.light(card, area),
            "thermostat" => self.thermostat(card, area),
            "humidifier" => self.humidifier(card, area),
            "statistic" => self.statistic(card, area),
            "statistics-graph" => self.statistics_graph(card, area),
            "history-graph" => self.history(card, area),
            "vertical-stack" | "horizontal-stack" | "grid" => self.stack(card, area),
            "" => self.notice(area, "This card has no type"),
            other => self.notice(area, &format!("Card type \"{other}\" is not supported yet")),
        }
    }

    fn stack(&mut self, card: &Value, area: Rect) {
        let top = stack_title(card);
        if top > 0.0 {
            self.title(card, Rect { h: top, ..area }, 24.0);
        }
        let children = self.children(card);
        let (cells, columns) = match kind(card) {
            "vertical-stack" => {
                let cells = children.iter().map(|c| Cell { columns: 1, rows: 1, height: self.measure(c, area.w) });
                (cells.collect(), 1)
            }
            "horizontal-stack" => {
                let cells = children.iter().map(|_| Cell { columns: 1, rows: 1, height: area.h - top });
                (cells.collect(), children.len())
            }
            _ => self.grid_cells(card, &children, area.w),
        };
        let (mut rects, height) = grid::place(&cells, columns, area.w, GAP, GAP);
        if kind(card) == "grid" {
            // The rows share the space that is left.
            let rows = children.len().div_ceil(columns.max(1)).max(1);
            let extra = (area.h - top - height).max(0.0) / rows as f32;
            for (i, rect) in rects.iter_mut().enumerate() {
                rect.y += extra * (i / columns.max(1)) as f32;
                rect.h += extra;
            }
        }
        let outer = self.natural;
        for (child, rect) in children.iter().zip(rects) {
            if kind(card) != "vertical-stack" {
                // Rows stretch their cards, but not those in a vertical stack.
                self.natural = outer && kind(child) == "vertical-stack";
            }
            self.place(child, Rect { x: area.x + rect.x, y: area.y + top + rect.y, ..rect });
        }
        self.natural = outer;
    }

    /// Taps of a card that opens the details by default.
    pub(crate) fn entity_actions(&self, entity: &Entity, card: &Value) -> Actions {
        Actions {
            entity: Some(entity.id.clone()),
            tap: card["tap_action"].clone(),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            ..Default::default()
        }
    }

    /// `scroll` is the width of the content when it is wider than the area.
    pub(crate) fn canvas(&mut self, area: Rect, mut canvas: Canvas, surface: bool, scroll: f32, mut actions: Actions) {
        actions.presses = canvas.presses.clone();
        self.push(Kind::Canvas, area, |item| {
            item.surface = surface;
            item.scroll = scroll;
        }, actions);
        let window = canvas.window.take();
        self.fill_last(canvas);
        if let Some((seen, inner)) = window.map(|w| *w) {
            let seen = if self.mirrored() && self.steady.is_none() { inner.window_in(seen) } else { seen };
            let mut clip = Rect { x: area.x + seen.x, y: area.y + seen.y, ..seen };
            let outer = self.clip;
            if let Some(o) = outer {
                let (right, bottom) = ((clip.x + clip.w).min(o.x + o.w), (clip.y + clip.h).min(o.y + o.h));
                (clip.x, clip.y) = (clip.x.max(o.x), clip.y.max(o.y));
                (clip.w, clip.h) = ((right - clip.x).max(0.0), (bottom - clip.y).max(0.0));
            }
            self.clip = Some(clip);
            self.canvas(area, inner, false, 0.0, crate::chart_touch::quiet());
            self.clip = outer;
        }
    }

    /// Puts a drawing into the last item.
    pub(crate) fn fill_last(&mut self, mut canvas: Canvas) {
        let width = self.items.last().map_or(0.0, |item| if item.scroll > 0.0 { item.scroll } else { item.w });
        self.turn(&mut canvas, width);
        if let Some(item) = self.items.last_mut() {
            item.key = canvas.key().into();
            item.shapes = ModelRc::new(VecModel::from(canvas.shapes));
            item.labels = ModelRc::new(VecModel::from(canvas.labels));
            item.hits = ModelRc::new(VecModel::from(canvas.hits));
            item.pictures = ModelRc::new(VecModel::from(canvas.pictures));
        }
    }

    pub(crate) fn push(&mut self, kind: Kind, area: Rect, fill: impl FnOnce(&mut Item), actions: Actions) {
        let mut item = Item {
            kind,
            x: area.x,
            y: area.y,
            w: area.w,
            h: area.h,
            flat: self.flat,
            bare: self.bare,
            tappable: has_action(&actions.tap) || has_action(&actions.hold) || is_action(&actions.double),
            icon_tappable: has_action(&actions.icon_tap) || has_action(&actions.icon_hold) || is_action(&actions.icon_double),
            ..Default::default()
        };
        if let Some(clip) = self.clip {
            item.clipped = true;
            (item.clip_x, item.clip_y, item.clip_w, item.clip_h) = (clip.x, clip.y, clip.w, clip.h);
        }
        fill(&mut item);
        // This is turned around once more with the rest of the view.
        if let Some(area) = self.steady.filter(|_| self.mirrored()) {
            item.x = 2.0 * area.x + area.w - item.x - item.w;
            item.clip_x = 2.0 * area.x + area.w - item.clip_x - item.clip_w;
        }
        self.items.push(item);
        self.actions.push(actions);
    }

    /// Lets the last item fade in and out.
    pub(crate) fn last_pulse(&mut self) {
        if let Some(item) = self.items.last_mut() {
            item.pulse = true;
        }
    }

    /// Corners of the last item, for what lights up while it is pressed.
    pub(crate) fn last_radius(&mut self, radius: f32) {
        if let Some(item) = self.items.last_mut() {
            item.radius = radius;
        }
    }

    /// The last item fades in and out.
    pub(crate) fn pulse(&mut self) {
        if let Some(item) = self.items.last_mut() {
            item.pulse = true;
        }
    }

    /// The content of the last item is higher than the item.
    pub(crate) fn scrolls(&mut self, height: f32) {
        if let Some(item) = self.items.last_mut() {
            item.tall = height;
        }
        self.rise();
    }

    /// Moves the last item above the page, which would otherwise take its drags.
    pub(crate) fn rise(&mut self) {
        self.above.extend(self.items.pop().zip(self.actions.pop()));
    }

    /// The last one that has been moved above the page.
    pub(crate) fn above_item(&mut self) -> Option<&mut Item> {
        self.above.last_mut().map(|(item, _)| item)
    }

    pub(crate) fn last_item(&mut self) -> Option<&mut Item> {
        self.items.last_mut()
    }

    pub(crate) fn last_picture(&mut self) -> Option<&mut Item> {
        self.items.iter_mut().rev().find(|i| i.kind == Kind::Picture)
    }

    /// Below a title, the upper corners of a picture are not round.
    pub(crate) fn square_top(&mut self) {
        if let Some(item) = self.last_picture() {
            item.square_top = true;
        }
    }

    /// An item that only shows something.
    pub(crate) fn passive(&mut self, kind: Kind, area: Rect, fill: impl FnOnce(&mut Item)) {
        let actions = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() };
        self.push(kind, area, fill, actions);
    }

    pub(crate) fn notice(&mut self, area: Rect, message: &str) {
        self.passive(Kind::Notice, area, |item| {
            item.icon = format::glyph("mdi:alert-outline").into();
            item.primary = message.into();
        });
    }

    pub(crate) fn missing(&mut self, area: Rect, id: &Value) {
        let text = format::text(self.context.store, "not_found");
        self.notice(area, &format!("{text}: {}", id.as_str().unwrap_or("?")));
    }

    pub(crate) fn title(&mut self, card: &Value, area: Rect, top: f32) {
        let icon = card["icon"].as_str().map(format::glyph).unwrap_or_default();
        self.passive(Kind::Title, area, |item| {
            item.primary = card["title"].as_str().unwrap_or("").into();
            item.icon = icon.into();
            item.offset = top;
        });
    }

    fn tile(&mut self, card: &Value, area: Rect) {
        let fixed = self.in_section && grid_size(card).1.is_some();
        let Some(entity) = self.entity(&card["entity"]) else {
            return self.missing(area, &card["entity"]);
        };
        let store = self.context.store;
        let color = color::tile_color(entity, card["color"].as_str(), self.disabled);
        let hidden = flag(&card["hide_state"], false);
        let secondary = if hidden { String::new() } else { format::state_content(store, entity, &card["state_content"], self.now) };
        let toggles = toggles_by_default(&entity.id) || matches!(entity.domain(), "button" | "input_button" | "scene");
        let actions = Actions {
            entity: Some(entity.id.clone()),
            tap: card["tap_action"].clone(),
            hold: card["hold_action"].clone(),
            double: card["double_tap_action"].clone(),
            icon_tap: or(&card["icon_tap_action"], if toggles { json!({"action": "toggle"}) } else { none() }),
            icon_hold: or(&card["icon_hold_action"], none()),
            icon_double: card["icon_double_tap_action"].clone(),
            ..Default::default()
        };
        let badge = self.tile_badge(entity);
        let portrait = flag(&card["show_entity_picture"], false).then(|| self.portrait(entity, &Value::Null, 36.0)).flatten();
        let radius = match entity.domain() {
            "update" => 0.0,
            "media_player" => 4.0,
            _ => 12.0,
        };
        let below = below_height(entity, card);
        let beside = if inline(card) { inline_width(self, area) + 12.0 } else { 0.0 };
        self.push(Kind::Tile, area, |item| {
            item.icon = format::icon(store, entity, &card["icon"]).into();
            item.has_color = true;
            item.color = rgb(color);
            item.primary = format::name(entity, &card["name"]).into();
            item.secondary = store.locale.isolated_value(secondary).into();
            item.vertical = flag(&card["vertical"], false);
            item.fixed = fixed;
            item.offset = below;
            item.tail = beside;
            Portrait::put(portrait, item, radius);
            if let Some((icon, color)) = badge {
                item.mark = icon.into();
                item.ink = rgb(color);
            }
        }, actions);
        tile_features(self, entity, card, area, color, fixed);
    }

    /// The small icon at the corner of a tile's icon, with its background.
    fn tile_badge(&self, entity: &Entity) -> Option<(String, color::Rgb)> {
        let store = self.context.store;
        let action = |key: &str, mode: fn(&str) -> &'static str| {
            let action = entity.attr_str(key).filter(|a| *a != "off")?;
            let color = match mode(action) {
                "off" => 0x9e9e9e,
                mode => color::color_for(entity, mode, self.disabled)?,
            };
            Some((format::attribute_icon(store, entity, key, action), color))
        };
        match (entity.state.as_str(), entity.domain()) {
            ("unknown", _) => None,
            ("unavailable", _) => Some((format::glyph("mdi:exclamation-thick"), 0xff9800)),
            (_, "climate") => action("hvac_action", |a| color::action_mode(a).unwrap_or("off")),
            (_, "humidifier") => action("action", |a| if a == "idle" { "off" } else { "on" }),
            (state, "person" | "device_tracker") => {
                let zone = store.entities.values().filter(|e| e.domain() == "zone").find(|z| z.attr_str("friendly_name") == Some(state));
                let icon = zone.filter(|_| !matches!(state, "home" | "not_home")).and_then(|z| z.attr_str("icon"));
                let icon = icon.unwrap_or(if state == "not_home" { "mdi:home-export-outline" } else { "mdi:home" });
                Some((format::glyph(icon), color::state_color(entity, self.disabled)?))
            }
            _ => None,
        }
    }

    fn heading(&mut self, card: &Value, area: Rect) {
        // In a higher area it stands at the bottom.
        let h = self.measure(card, area.w);
        let area = Rect { y: area.y + (area.h - h).max(0.0), h, ..area };
        let store = self.context.store;
        let badges: Vec<Badge> = card["badges"]
            .as_array()
            .into_iter()
            .flatten()
            .map(as_config)
            .filter(|b| self.visible(b))
            .filter_map(|badge| {
                let entity = self.entity(&badge["entity"])?;
                let color = match badge["color"].as_str() {
                    Some("state") => color::state_color(entity, self.disabled),
                    Some(name) => color::is_active(entity).then(|| color::named(name, self.disabled)).flatten(),
                    None => None,
                };
                Some(Badge {
                    icon: if flag(&badge["show_icon"], true) { format::icon(store, entity, &badge["icon"]).into() } else { "".into() },
                    text: if flag(&badge["show_state"], true) { format::state(store, entity).into() } else { "".into() },
                    has_color: color.is_some(),
                    color: rgb(color.unwrap_or(0)),
                })
            })
            .collect();
        let actions = Actions {
            tap: or(&card["tap_action"], none()),
            hold: none(),
            icon_tap: none(),
            icon_hold: none(),
            ..Default::default()
        };
        let next = has_action(&actions.tap);
        self.push(Kind::Heading, area, |item| {
            item.primary = card["heading"].as_str().unwrap_or("").into();
            item.icon = card["icon"].as_str().map(format::glyph).unwrap_or_default().into();
            item.vertical = card["heading_style"] == "subtitle";
            item.button = if next { format::glyph(store.locale.forth()).into() } else { "".into() };
            item.key = badges.iter().map(|b| format!("{b:?}")).collect::<String>().into();
            item.badges = ModelRc::new(VecModel::from(badges));
        }, actions);
    }

    /// Sizes inside a button card. `fixed` is the height of the card if it does
    /// not follow from the content; the icon then takes 80 % of the space at most.
    fn button_layout(&self, card: &Value, w: f32, fixed: Option<f32>) -> ButtonLayout {
        let store = self.context.store;
        let entity = self.entity(&card["entity"]);
        let inner = w - BORDER;
        let padding = 0.08 * w;
        let space = fixed.map(|h| (h - BORDER - padding).max(0.0));
        let mut layout = ButtonLayout { padding, ..Default::default() };
        if flag(&card["show_icon"], true) {
            let width = 0.4 * inner;
            let configured = card["icon_height"].as_str().filter(|t| space.is_some() || !t.contains('%'));
            let height = configured.and_then(|t| css::length(t, space.unwrap_or(0.0), 16.0)).unwrap_or(width);
            layout.icon = space.map_or(height, |s| height.min(0.8 * s)).max(0.0);
            layout.glyph = layout.icon.min(width);
        }
        if flag(&card["show_name"], true) {
            let name = match entity {
                Some(entity) => format::name(entity, &card["name"]),
                None => card["name"].as_str().unwrap_or("").to_string(),
            };
            layout.name = wrap(&name, 16.0, inner);
        }
        if flag(&card["show_state"], false) && let Some(entity) = entity {
            layout.state = wrap(&format::state(store, entity), 12.6, inner);
        }
        layout.gap = if layout.icon > 0.0 && layout.name.len() + layout.state.len() > 0 { 8.0 } else { 0.0 };
        layout
    }

    fn button(&mut self, card: &Value, area: Rect) {
        let entity = self.entity(&card["entity"]);
        if card["type"] == "entity-button" && card["entity"].as_str().is_none_or(str::is_empty) {
            return self.notice(area, "Entity must be specified");
        }
        if card["entity"].is_string() && entity.is_none() {
            return self.missing(area, &card["entity"]);
        }
        let store = self.context.store;
        let id = entity.map(|e| e.id.clone());
        let toggles = id.as_deref().is_some_and(toggles_by_default);
        let configured = card["color"].as_str().or((card["state_color"] == false).then_some("none"));
        let icon_color = match entity {
            Some(entity) => color::icon_color(entity, configured, self.disabled),
            None => configured.and_then(|c| color::named(c, self.disabled)).unwrap_or(color::STATE_ICON),
        };
        let layout = self.button_layout(card, area.w, (!self.natural).then_some(area.h));
        // Content that is too high sticks out at both ends, as in the original.
        let top = (area.h - layout.content()) / 2.0;
        let mut texts = Canvas::default();
        let mut y = top + layout.icon + layout.gap;
        for (lines, size, height, color) in
            [(&layout.name, 16.0, NAME_LINE, self.palette.text), (&layout.state, 12.6, STATE_LINE, self.palette.secondary)]
        {
            for line in lines {
                texts.text(line, area.w / 2.0, y + height / 2.0, size, color, false, Align::Center);
                y += height;
            }
        }
        let actions = Actions {
            entity: id,
            tap: or(&card["tap_action"], json!({"action": if toggles { "toggle" } else { "more-info" }})),
            hold: card["hold_action"].clone(),
            double: card["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            ..Default::default()
        };
        self.push(Kind::Button, area, |item| {
            if flag(&card["show_icon"], true) {
                item.icon = match entity {
                    Some(entity) => format::icon(store, entity, &card["icon"]),
                    None => card["icon"].as_str().map(format::glyph).unwrap_or_default(),
                }.into();
            }
            item.icon_size = layout.glyph;
            item.offset = top + (layout.icon - layout.glyph) / 2.0;
            item.has_color = true;
            item.color = rgb(icon_color);
            item.key = texts.key().into();
            item.labels = ModelRc::new(VecModel::from(texts.labels));
        }, actions);
    }

    fn glance(&mut self, card: &Value, area: Rect) {
        self.passive(Kind::Surface, area, |_| {});
        let area = inside(area);
        let mut top = area.y + 16.0;
        if card["title"].is_string() {
            self.title(card, Rect { h: TITLE, ..area }, 20.0);
            top = area.y + TITLE;
        }
        let (columns, _, height) = glance_grid(card);
        let width = (area.w - 32.0) / columns as f32;
        let store = self.context.store;
        for (index, entry) in card["entities"].as_array().into_iter().flatten().enumerate() {
            let entry = as_config(entry);
            let cell = Rect {
                x: area.x + 16.0 + (index % columns) as f32 * width,
                y: top + (index / columns) as f32 * height,
                w: width,
                h: height - 12.0,
            };
            let Some(entity) = self.entity(&entry["entity"]) else {
                self.missing(cell, &entry["entity"]);
                continue;
            };
            let configured = entry["color"].as_str().or(card["color"].as_str())
                .or((card["state_color"] == false).then_some("none"));
            let color = color::icon_color(entity, configured, self.disabled);
            let actions = Actions {
                entity: Some(entity.id.clone()),
                tap: entry["tap_action"].clone(),
                hold: entry["hold_action"].clone(),
                double: entry["double_tap_action"].clone(),
                icon_tap: none(),
                icon_hold: none(),
                ..Default::default()
            };
            let portrait = (flag(&card["show_icon"], true) && icon_is_free(&entry)).then(|| self.portrait(entity, &entry["image"], 40.0)).flatten();
            self.push(Kind::Glance, cell, |item| {
                Portrait::put(portrait, item, picture_radius(entity, 40.0));
                if flag(&card["show_name"], true) {
                    item.primary = format::name(entity, &entry["name"]).into();
                }
                if flag(&card["show_icon"], true) {
                    item.icon = format::icon(store, entity, &entry["icon"]).into();
                }
                item.has_color = true;
                item.color = rgb(color);
                if flag(&card["show_state"], true) && flag(&entry["show_state"], true) {
                    item.secondary = format::state(store, entity).into();
                }
            }, actions);
        }
    }

    // ----- Entities card -----

    fn header_toggle(&self, card: &Value) -> Vec<String> {
        let toggles: Vec<String> = card["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e.as_str().or_else(|| e["entity"].as_str()))
            .filter(|id| toggles_by_default(id))
            .map(str::to_string)
            .collect();
        let show = card["show_header_toggle"]
            .as_bool()
            .unwrap_or(card["title"].is_string() && toggles.len() >= 2);
        if show { toggles } else { vec![] }
    }

    fn has_header(&self, card: &Value) -> bool {
        card["title"].is_string() || card["icon"].is_string() || !self.header_toggle(card).is_empty()
    }

    /// Whether nothing is above the rows. Then a section at their start has no line.
    fn starts_with_rows(&self, card: &Value) -> bool {
        !self.has_header(card) && card["header"].is_null()
    }

    fn rows(&self, card: &Value) -> Vec<Value> {
        card["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .map(as_config)
            .filter_map(|row| {
                let shown = kind(&row) == "conditional" || self.visible(&row);
                special_rows::resolve(self, row).filter(|_| shown)
            })
            .collect()
    }

    /// The media player of a row that shows its controls.
    fn media_player(&self, row: &Value) -> Option<&Entity> {
        let other = matches!(kind(row), "divider" | "section" | "attribute" | "simple-entity");
        self.entity(&row["entity"]).filter(|e| !other && e.domain() == "media_player")
    }

    fn row_height(&self, row: &Value, first: bool, w: f32) -> f32 {
        if special_rows::is_special(row) {
            return self.special_height(row, w);
        }
        if let Some(entity) = self.media_player(row) {
            return MediaRow::new(entity, w).height();
        }
        let shown = kind(row) == "";
        let store = self.context.store;
        if let Some(dates) = self.entity(&row["entity"]).filter(|_| shown).and_then(|e| DateRow::new(store, e, w)) {
            return dates.height();
        }
        if let Some(value) = self.entity(&row["entity"]).filter(|_| shown).and_then(|e| ValueRow::new(e, w)) {
            return value.height;
        }
        // Two lines of text are higher than the icon.
        let two_lines = has_secondary(row)
            || self.entity(&row["entity"]).filter(|_| shown).is_some_and(|e| match e.domain() {
                "humidifier" | "climate" | "water_heater" => climate_texts(store, e).2.is_some(),
                "fan" if has_slider(e) => FanSlider::new(w, &format::state(store, e)).state.len() > 1,
                _ if value_row::has_slider(e) => FanSlider::new(w, &number_state(store, e)).state.len() > 1,
                _ => false,
            });
        if let Some(entity) = self.entity(&row["entity"]).filter(|e| shown && e.domain() == "weather") {
            let least = if two_lines { 2.0 * LINE } else { ROW_ICON };
            return self.weather_lines(entity).max(least);
        }
        let covers = self.entity(&row["entity"]).is_some_and(|e| e.domain() == "cover" && !e.is_missing_value());
        // The icon buttons of covers are higher than other rows.
        match kind(row) {
            "" if covers => 48.0,
            "divider" | "section" => row_height(row, first),
            _ if two_lines && self.entity(&row["entity"]).is_some() => 2.0 * LINE,
            _ => row_height(row, first),
        }
    }

    fn entities(&mut self, card: &Value, area: Rect) {
        self.passive(Kind::Surface, area, |_| {});
        let area = inside(area);
        let footer = self.edge_height(&card["footer"], Edge::Footer, area.w);
        self.edge(&card["footer"], Edge::Footer, Rect { y: area.y + area.h - footer, h: footer, ..area });
        let header = self.edge_height(&card["header"], Edge::Header, area.w);
        self.edge(&card["header"], Edge::Header, Rect { h: header, ..area });
        let area = Rect { y: area.y + header, h: area.h - header, ..area };
        let on_top = self.starts_with_rows(card);
        let mut y = area.y + 16.0;
        if self.has_header(card) {
            self.title(card, Rect { h: TITLE, ..area }, 20.0);
            y = area.y + TITLE - 8.0;
            let toggles = self.header_toggle(card);
            if !toggles.is_empty() {
                let on = toggles.iter().any(|id| self.context.store.get(id).is_some_and(|e| e.state == "on"));
                let control = Command::CallService {
                    domain: "homeassistant".into(),
                    service: if on { "turn_off" } else { "turn_on" }.into(),
                    data: json!({"entity_id": toggles}),
                    target: None,
                };
                let actions = Actions { tap: none(), hold: none(), icon_tap: none(), icon_hold: none(), controls: vec![control], ..Default::default() };
                let place = Rect { x: area.x + area.w - 54.0, y: area.y + 14.0, w: 38.0, h: 40.0 };
                self.push(Kind::Switch, place, |item| item.toggle = if on { 2 } else { 1 }, actions);
            }
        }
        for (index, row) in self.rows(card).iter().enumerate() {
            let first = on_top && index == 0;
            let h = self.row_height(row, first, area.w - 32.0);
            self.row(card, row, Rect { x: area.x + 16.0, y, w: area.w - 32.0, h }, first);
            y += h + GAP;
        }
    }

    pub(crate) fn row(&mut self, card: &Value, row: &Value, area: Rect, first: bool) {
        match kind(row) {
            "divider" => return self.passive(Kind::Divider, area, |_| {}),
            "section" => {
                return self.passive(Kind::Section, area, |item| {
                    item.primary = row["label"].as_str().unwrap_or("").into();
                    item.vertical = !first;
                });
            }
            _ if special_rows::is_special(row) => return self.special_row(row, area),
            "" | "attribute" | "simple-entity" => {}
            // An explicit row type such as "toggle" still has an entity to show.
            _ if row["entity"].is_string() => {}
            other => return self.notice(area, &format!("Row type \"{other}\" is not supported yet")),
        }
        let Some(entity) = self.entity(&row["entity"]) else {
            return self.missing(area, &row["entity"]);
        };
        let store = self.context.store;
        let id = entity.id.as_str();
        let configured = row["color"].as_str().or(card["color"].as_str())
            .or((row["state_color"] == false || card["state_color"] == false).then_some("none"));
        let color = color::icon_color(entity, configured, self.disabled);
        let mut secondary = match row["secondary_info"].as_str() {
            _ if !has_secondary(row) => String::new(),
            Some("entity-id") => id.to_string(),
            Some("last-changed") => format::relative_time(store, entity.last_changed, self.now),
            Some("last-updated") => format::relative_time(store, entity.last_updated, self.now),
            Some("position") => format::state_content(store, entity, &json!("current_position"), self.now),
            // The state, any attribute, or a list of them.
            _ => format::state_content(store, entity, &row["secondary_info"], self.now),
        };

        let mut switch = SwitchLook::default();
        // Texts and a slider with their own place at the right end.
        let mut texts = Canvas::default();
        let mut tail = 0.0;
        let mut slider = None;
        let mut dial = None;
        let mut button = "";
        let mut value = String::new();
        let mut covers = [0; 3];
        let mut controls = vec![];
        let mut presses = vec![];
        let mut player = None;
        let window = row[IN_WINDOW] == true;
        let dates = Some(entity).filter(|_| kind(row) == "").and_then(|e| DateRow::new(store, e, area.w));
        let field = Some(entity).filter(|_| kind(row) == "").and_then(|e| if window { ValueRow::in_window(e, area.w) } else { ValueRow::new(e, area.w) });
        let state = entity.state.as_str();
        match entity.domain() {
            _ if kind(row) == "attribute" => {
                let key = row["attribute"].as_str().unwrap_or("");
                let around = |key: &str| row[key].as_str().unwrap_or("").to_string();
                let (prefix, suffix) = (around("prefix"), around("suffix"));
                let moment = || entity.attr_str(key).filter(|_| !row["time_format"].is_null()).and_then(|t| format::moment(store, t, &row["time_format"], self.now));
                let text = moment().or_else(|| match suffix.as_str() {
                    "" => format::attribute(store, entity, key),
                    // It takes the place of the unit.
                    _ => format::attribute_parts(store, entity, key).map(|p| p.0),
                });
                value = format!("{prefix} {} {suffix}", text.unwrap_or_else(|| "—".into())).trim().to_string();
            }
            _ if kind(row) == "simple-entity" => value = format::state(store, entity),
            _ if value_row::has_slider(entity) || entity.domain() == "fan" && has_slider(entity) => {
                let number = entity.domain() != "fan";
                let words = if number { number_state(store, entity) } else { format::state(store, entity) };
                let mut layout = FanSlider::new(area.w, &words);
                layout.state = std::mem::take(&mut layout.state).into_iter().map(|line| store.locale.isolated(line)).collect();
                if window {
                    layout.x += 8.0;
                }
                tail = layout.tail;
                let top = (area.h - LINE * layout.state.len() as f32) / 2.0;
                for (i, line) in layout.state.iter().enumerate() {
                    texts.text(line, area.w, top + LINE * (i as f32 + 0.5), 14.0, self.palette.text, false, Align::Right);
                }
                switch.disabled = state == "unavailable";
                let (field, value, (min, max, step)) = if number {
                    (Field::Number, state.parse().ok(), value_row::limits(entity))
                } else {
                    let step = entity.attr_f64("percentage_step").filter(|s| *s > 0.0).unwrap_or(1.0);
                    (Field::Percentage, entity.attr_f64("percentage"), (0.0, 100.0, step))
                };
                dial = Some(DialSpec { entity: id.to_string(), field, min, max, step });
                slider = Some((layout, value, (min, max, step)));
            }
            _ if dates.is_some() => tail = dates.as_ref().map_or(0.0, |d| d.tail(area.w)),
            _ if field.is_some() => tail = field.as_ref().map_or(0.0, |f| f.w),
            "media_player" => {
                let layout = MediaRow::new(entity, area.w);
                tail = media_row::width(&layout.top).min(area.w - ROW_ICON - ROW_PADDING);
                secondary = Some(media_card::description(entity)).filter(|d| !d.is_empty()).unwrap_or_else(|| format::state(store, entity));
                player = Some(layout);
            }
            "weather" => {
                let missing = self.weather_forecast(entity).filter(|f| !self.feeds.contains(f));
                self.feeds.extend(missing);
                tail = self.weather_row(entity, &mut texts, area);
            }
            "timer" => value = format::remaining_time(store, entity, self.now),
            // Also shows how far it is.
            "update" if window => value = format::state_content(store, entity, &Value::Null, self.now),
            "sensor" if matches!(entity.attr_str("device_class"), Some("timestamp" | "uptime")) && !entity.is_missing_value() => {
                let total = json!("total");
                let usual = if entity.attr_str("device_class") == Some("uptime") { &total } else { &Value::Null };
                let wanted = if row["time_format"].is_null() { usual } else { &row["time_format"] };
                value = format::moment(store, state, wanted, self.now).unwrap_or_else(|| format::state(store, entity));
            }
            "humidifier" | "climate" | "water_heater" if !entity.is_missing_value() => {
                let (label, target, current) = climate_texts(store, entity);
                let (target, current) = (store.locale.isolated(target), current.map(|c| store.locale.isolated(c)));
                let label_w = styled_width(&label, 14.0, Face::Bold);
                let first_w = label_w + text_width(&target, 14.0, false);
                let second_w = current.as_ref().map_or(0.0, |c| text_width(c, 14.0, false));
                // The name gives way, but keeps its padding.
                let left = (area.w - first_w.max(second_w)).max(ROW_ICON + ROW_PADDING);
                tail = area.w - left;
                let right = left + first_w.max(second_w);
                let mut y = area.h / 2.0 - if current.is_some() { LINE / 2.0 } else { 0.0 };
                texts.styled(&label, right - first_w, y, 14.0, self.palette.text, Face::Bold);
                texts.text(&target, right, y, 14.0, self.palette.text, false, Align::Right);
                if let Some(current) = current {
                    y += LINE;
                    texts.text(&current, right, y, 14.0, self.palette.secondary, false, Align::Right);
                }
            }
            _ if has_switch(entity) => {
                switch = switch_look(entity);
                if !switch.disabled {
                    controls = action::switch_commands(store, id, switch.buttons);
                }
            }
            "button" | "input_button" if state != "unavailable" => {
                button = format::text(store, "press");
                controls.push(action::toggle(store, id));
            }
            "scene" if state != "unavailable" => {
                button = format::text(store, "activate");
                controls.push(action::toggle(store, id));
            }
            "script" if state == "off" => {
                button = format::text(store, "run");
                self.need(Feed::Forms);
                presses.push(Press::Run { script: id.to_string(), strict: false, given: Value::Null, command: action::service("script", "turn_on", id) });
            }
            "lock" if matches!(state, "locked" | "unlocked") => {
                button = format::text(store, if state == "locked" { "unlock" } else { "lock" });
                controls.push(action::toggle(store, id));
            }
            "cover" if !entity.is_missing_value() => {
                let features = entity.attr("supported_features").and_then(Value::as_u64).unwrap_or(0);
                let position = entity.attr_f64("current_position");
                let assumed = entity.attr("assumed_state") == Some(&Value::Bool(true));
                let open = position.map_or(state == "open", |p| p == 100.0) || state == "opening";
                let closed = position.map_or(state == "closed", |p| p == 0.0) || state == "closing";
                // 0 is hidden, 1 disabled, 2 enabled.
                let button = |feature: u64, enabled: bool| match (features & feature != 0, enabled) {
                    (false, _) => 0,
                    (true, false) => 1,
                    (true, true) => 2,
                };
                covers = [button(1, assumed || !open), button(8, true), button(2, assumed || !closed)];
                controls = ["open_cover", "stop_cover", "close_cover"].map(|s| action::service("cover", s, id)).to_vec();
            }
            _ => value = format::state(store, entity),
        }
        let actions = Actions {
            entity: Some(id.to_string()),
            tap: row["tap_action"].clone(),
            hold: row["hold_action"].clone(),
            double: row["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            controls,
            presses,
            dial,
            press: None,
            ..Default::default()
        };
        let portrait = icon_is_free(row).then(|| self.portrait(entity, &row["image"], 40.0)).flatten();
        let name = format::name(entity, &row["name"]);
        let both = dates.as_ref().is_some_and(DateRow::both) || field.as_ref().is_some_and(|f| f.names);
        if both {
            secondary.clear();
        }
        let place = Rect { h: player.as_ref().map_or(area.h, |p| p.first), ..area };
        // Too long texts reach to the edge of the card.
        self.turn(&mut texts, area.w + 15.0);
        self.push(Kind::Row, place, |item| {
            Portrait::put(portrait, item, picture_radius(entity, 40.0));
            // The weather is drawn with the texts.
            let drawn = kind(row) == "" && entity.domain() == "weather";
            item.icon = if drawn { String::new() } else { format::icon(store, entity, &row["icon"]) }.into();
            item.has_color = true;
            item.color = rgb(color);
            item.primary = if both { "" } else { name.as_str() }.into();
            item.secondary = secondary.into();
            item.value = store.locale.isolated(value).into();
            item.toggle = switch.toggle;
            item.two_buttons = switch.buttons;
            item.disabled = switch.disabled;
            item.tail = tail;
            if tail > 0.0 {
                item.key = texts.key().into();
                item.labels = ModelRc::new(VecModel::from(texts.labels));
                item.pictures = ModelRc::new(VecModel::from(texts.pictures));
            }
            if let Some((layout, value, (least, most, step))) = slider {
                item.slider_x = layout.x;
                item.slider_w = layout.w;
                (item.slider_least, item.slider_most) = (least as f32, most as f32);
                item.slider_value = value.unwrap_or(least - 1.0) as f32;
                item.slider_step = step as f32;
            }
            item.button = button.into();
            [item.cover_open, item.cover_stop, item.cover_close] = covers;
        }, actions);
        if let Some(player) = player {
            self.media_row(entity, &player, area);
        }
        if let Some(dates) = dates {
            self.date_fields(entity, &name, &dates, area);
        }
        if let Some(field) = field {
            self.value_field(entity, &name, &field, area);
        }
    }
}

/// Set for the row in the window with the details, whose fields have other places.
pub(crate) const IN_WINDOW: &str = "in window";

fn inside(area: Rect) -> Rect {
    let half = BORDER / 2.0;
    Rect { x: area.x + half, y: area.y + half, w: area.w - BORDER, h: area.h - BORDER }
}

fn row_height(row: &Value, first: bool) -> f32 {
    match kind(row) {
        "divider" => 1.0,
        "section" => {
            let label = if row["label"].is_string() { 22.4 + 8.0 } else { 0.0 };
            label + if first { 0.0 } else if label > 0.0 { 25.0 } else { 9.0 }
        }
        _ => 40.0,
    }
}

/// The number of rows, if the card sets one itself.
pub(crate) fn row_count(card: &Value) -> Option<u64> {
    card["grid_options"]["rows"].as_u64()
}

fn stack_title(card: &Value) -> f32 {
    if card["title"].is_string() { 68.8 } else { 0.0 }
}

fn grid_columns(card: &Value) -> usize {
    card["columns"].as_u64().unwrap_or(3).max(1) as usize
}

/// Columns, rows and cell height of a glance card.
fn glance_grid(card: &Value) -> (usize, usize, f32) {
    let count = card["entities"].as_array().map_or(0, Vec::len);
    let columns = card["columns"].as_u64().map_or(count.min(5), |c| c as usize).max(1);
    let line = |key: &str, height: f32| if flag(&card[key], true) { height } else { 0.0 };
    let height = line("show_name", 22.4) + line("show_icon", 56.0) + line("show_state", 22.4) + 12.0;
    (columns, count.div_ceil(columns), height)
}

/// Columns (`None` is the full width) and rows (`None` is the natural height)
/// of a card in a section, from its defaults, limits and `grid_options`.
/// Whether the first feature of a tile is beside its text.
pub(crate) fn inline(card: &Value) -> bool {
    let vertical = if kind(card) == "area" { area_card::vertical(card) } else { flag(&card["vertical"], false) };
    card["features_position"] == "inline" && !vertical && !features::list(card).is_empty()
}

/// Rows of features below the text of a tile.
pub(crate) fn feature_rows(card: &Value) -> usize {
    let count = features::list(card).len();
    if inline(card) { (count - 1).div_ceil(2) } else { count }
}

/// Natural height of a tile without features.
pub(crate) fn tile_height(card: &Value, two_lines: bool) -> f32 {
    match (flag(&card["vertical"], false), two_lines) {
        (true, true) => 102.8,
        (true, false) => 88.4,
        _ => ROW,
    }
}

fn tile_rows(card: &Value) -> usize {
    1 + usize::from(flag(&card["vertical"], false)) + feature_rows(card)
}

fn inline_width(ui: &Builder, area: Rect) -> f32 {
    area.w / 2.0 - ui.column_gap() / 2.0 - 24.0
}

/// The features of a tile, beside its text and below it.
pub(crate) fn tile_features(ui: &mut Builder, entity: &Entity, card: &Value, area: Rect, color: color::Rgb, fixed: bool) {
    let list = features::list(card);
    let below = below_height(entity, card);
    let side = inline_width(ui, area);
    let configured = card["color"].as_str();
    // The colour circle is as wide as a card in all 12 columns.
    let turn = match grid_size(card).0 {
        Some(columns) if ui.in_section => 12.0 / columns.min(12) as f32,
        _ => 1.0,
    };
    let mut rest = list;
    if inline(card) {
        let h = if below > 0.0 && fixed { features::HEIGHT } else { 36.0 };
        let place = Rect { x: area.x + area.w - 12.0 - side, y: area.y + (area.h - below - h) / 2.0, w: side, h };
        ui.feature(entity, &list[0], place, color, configured, turn * 2.0);
        rest = &list[1..];
    }
    if !rest.is_empty() {
        let place = Rect { x: area.x + 12.0, y: area.y + area.h - below, w: area.w - 24.0, h: below };
        ui.features(entity, rest, place, if inline(card) { 2 } else { 1 }, color, configured, turn);
    }
}

/// Height of the features below the text of a tile.
pub(crate) fn below_height(entity: &Entity, card: &Value) -> f32 {
    if inline(card) {
        feature_rows(card) as f32 * (features::HEIGHT + features::GAP)
    } else {
        features::total_height(entity, features::list(card))
    }
}

pub(crate) fn grid_size(card: &Value) -> (Option<usize>, Option<usize>) {
    let vertical = flag(&card["vertical"], false);
    let (mut columns, mut rows, mut min_columns, mut min_rows) = match kind(card) {
        "tile" => {
            let rows = tile_rows(card);
            let columns = if vertical { 3 } else if inline(card) { 12 } else { 6 };
            (Some(6), Some(rows), columns, rows)
        }
        "area" => {
            let rows = area_card::rows(card);
            let columns = if area_card::vertical(card) { 3 } else if inline(card) { 12 } else { 6 };
            (Some(if columns == 12 { 12 } else { 6 }), Some(rows), columns, rows)
        }
        "heading" => (None, None, 3, 1),
        "button" => {
            let icon = flag(&card["show_icon"], true);
            if icon && (flag(&card["show_name"], true) || flag(&card["show_state"], false)) {
                (Some(6), Some(2), 2, 2)
            } else {
                (Some(3), Some(1), 2, 1)
            }
        }
        "calendar" => (Some(12), Some(6), 4, 4),
        "entity" | "sensor" | "statistic" => (Some(6), Some(2), 6, 2),
        "thermostat" | "humidifier" => {
            let more = dials::thermostat_rows(card);
            (Some(12), Some(5 + more), 6, 2 + more)
        }
        "history-graph" => (Some(12), None, 6, 2),
        "statistics-graph" => (Some(12), None, 6, 3),
        other => {
            let size = card::find(other).map_or_else(GridSize::default, |found| found.grid_size(card));
            (size.columns, size.rows, size.min_columns, size.min_rows)
        }
    };
    let options = &card["grid_options"];
    let legacy = &card["layout_options"];
    if let Some(n) = options["min_columns"].as_u64() {
        min_columns = n as usize;
    }
    if let Some(n) = options["min_rows"].as_u64() {
        min_rows = n as usize;
    }
    if options["columns"] == "full" || legacy["grid_columns"] == "full" {
        columns = None;
    } else if let Some(n) = options["columns"].as_u64().or_else(|| legacy["grid_columns"].as_u64().map(|n| n * 3)) {
        columns = Some(n as usize);
    }
    if options["rows"] == "auto" || legacy["grid_rows"] == "auto" {
        rows = None;
    } else if let Some(n) = options["rows"].as_u64().or_else(|| legacy["grid_rows"].as_u64()) {
        rows = Some(n as usize);
    }
    (columns.map(|c| c.max(min_columns).max(1)), rows.map(|r| r.max(min_rows).max(1)))
}

/// Title and icon of the views that get a tab, with their index.
pub fn tabs(dashboard: &Value, user: Option<&str>) -> Vec<(usize, String, String)> {
    dashboard["views"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, v)| v["subview"] != true && condition::has_tab(v, user))
        .map(|(i, v)| {
            let title = v["title"].as_str().or(v["path"].as_str()).map_or_else(|| i.to_string(), str::to_string);
            (i, title, v["icon"].as_str().map(format::glyph).unwrap_or_default())
        })
        .collect()
}

/// Height of a line of text in a row, and the width in front of its name.
pub(crate) const LINE: f32 = 22.4;
pub(crate) const ROW_ICON: f32 = 40.0;
/// Padding of the name at both sides together.
pub(crate) const ROW_PADDING: f32 = 24.0;

fn has_secondary(row: &Value) -> bool {
    let info = &row["secondary_info"];
    !info.is_null() && info != "" && *info != false
}

/// State, target and measured value of a thermostat, water heater or humidifier.
fn climate_texts(store: &Store, entity: &Entity) -> (String, String, Option<String>) {
    if entity.is_missing_value() {
        return (format::state(store, entity), String::new(), None);
    }
    let text = |key: &str| entity.attr(key).filter(|v| !v.is_null()).and_then(|_| format::attribute(store, entity, key));
    let mut label = format::state(store, entity);
    let humidifier = entity.domain() == "humidifier";
    if let Some(action) = text(if humidifier { "action" } else { "hvac_action" }).filter(|_| entity.state != "off") {
        label = format!("{action} ({label})");
    }
    let preset = || text("preset_mode").filter(|_| entity.attr_str("preset_mode") != Some("none"));
    if let Some(mode) = if humidifier { text("mode") } else { preset() } {
        label = format!("{label} - {mode}");
    }
    let range = |low: &str, high: &str| Some(format!("{}-{}", text(low)?, text(high)?));
    let current = match (text("current_temperature"), text("current_humidity")) {
        (Some(temperature), Some(humidity)) => Some(format!("{temperature}/ {humidity}")),
        (temperature, humidity) => temperature.or(humidity),
    };
    let current = current.map(|c| format!("{}: {c}", format::text(store, "currently")));
    let target = range("target_temp_low", "target_temp_high")
        .or_else(|| text("temperature"))
        .or_else(|| range("target_humidity_low", "target_humidity_high"))
        .or_else(|| text("humidity"));
    (label + " ", target.unwrap_or_default(), current)
}

pub(crate) fn supports(entity: &Entity, features: u64) -> bool {
    entity.attr("supported_features").and_then(Value::as_u64).unwrap_or(0) & features != 0
}

/// Fans with more than five speeds that cannot be turned on or off.
fn has_slider(entity: &Entity) -> bool {
    let step = entity.attr_f64("percentage_step").filter(|s| *s > 0.0).unwrap_or(1.0);
    entity.domain() == "fan" && supports(entity, 1) && !supports(entity, 48) && (100.0 / step).round() + 1.0 > 6.0
}

/// The state beside a slider.
fn number_state(store: &Store, entity: &Entity) -> String {
    if entity.domain() == "number" && entity.is_missing_value() { "—".into() } else { format::state(store, entity) }
}

/// Places of the slider and the state in the row of a fan or a number.
struct FanSlider {
    tail: f32,
    x: f32,
    w: f32,
    state: Vec<String>,
}

impl FanSlider {
    /// The original lets the browser share the width between name, slider and
    /// state; these are the same rules.
    fn new(w: f32, state: &str) -> Self {
        const MARGINS: f32 = 16.0;
        const SLIDER: std::ops::Range<f32> = 100.0..200.0;
        let shown = w > 300.0;
        let widest = |lines: &[String]| lines.iter().map(|l| text_width(l, 14.0, false)).fold(45.0, f32::max);
        let words: Vec<String> = state.split_whitespace().map(str::to_string).collect();
        let (full, least) = if shown { (widest(&[state.to_string()]), widest(&words)) } else { (0.0, 0.0) };
        let name = 0.3 * w;
        let wanted = SLIDER.start + MARGINS + full;
        let free = w - ROW_ICON - ROW_PADDING - name - wanted;
        let share = if free > 0.0 { 2.0 / 3.0 } else { wanted / (wanted + name) };
        let tail = (wanted + free * share).max(SLIDER.start + MARGINS + least);
        let room = tail - MARGINS;
        let state_w = if SLIDER.end + full <= room {
            full
        } else {
            (full - (tail + full - room) * full / (tail + full)).max(least)
        };
        let slider = (room - state_w).clamp(SLIDER.start, SLIDER.end);
        Self {
            tail,
            x: w - state_w - MARGINS / 2.0 - slider,
            w: slider,
            state: if shown { wrap(state, 14.0, state_w + 0.5) } else { vec![] },
        }
    }
}

/// How the switch of an entity looks.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SwitchLook {
    /// 0 is none, 1 off, 2 on, and 3 not known.
    pub toggle: i32,
    /// One button for on and one for off, because the state is not certain.
    pub buttons: bool,
    pub disabled: bool,
}

pub fn switch_look(entity: &Entity) -> SwitchLook {
    let toggle = match entity.state.as_str() {
        "unknown" => 3,
        "off" | "closed" | "unavailable" => 1,
        _ => 2,
    };
    SwitchLook {
        toggle,
        buttons: toggle == 3 || entity.attr("assumed_state") == Some(&Value::Bool(true)),
        disabled: entity.state == "unavailable",
    }
}

/// Whether a row of the entities card has a switch.
fn has_switch(entity: &Entity) -> bool {
    let state = entity.state.as_str();
    match entity.domain() {
        "alert" | "automation" | "input_boolean" | "light" | "remote" | "siren" | "switch" | "vacuum" => {
            matches!(state, "on" | "off") || entity.is_missing_value()
        }
        "group" => {
            let members = entity.attr("entity_id").and_then(Value::as_array).into_iter().flatten();
            let switches = members.filter_map(Value::as_str).any(toggles_by_default);
            matches!(state, "on" | "off") || (switches && entity.is_missing_value())
        }
        // Turning off is 16 and turning on is 32.
        "fan" => supports(entity, 48) && (matches!(state, "on" | "off") || entity.is_missing_value()),
        "valve" => matches!(state, "open" | "closed") || entity.is_missing_value(),
        _ => false,
    }
}

/// Whether the entity can be switched from the details dialog.
pub fn can_switch(entity: &Entity) -> bool {
    if entity.state == "unknown" {
        return matches!(entity.domain(), "fan" | "input_boolean" | "light" | "siren" | "switch");
    }
    matches!(entity.state.as_str(), "on" | "off") && !matches!(domain(&entity.id), "binary_sensor" | "sensor" | "update" | "calendar" | "schedule")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "light.a": {"s": "on", "a": {"friendly_name": "Lamp", "brightness": 180}},
            "switch.b": {"s": "off", "a": {}},
            "sensor.c": {"s": "20", "a": {"unit_of_measurement": "°C"}},
            "cover.d": {"s": "open", "a": {"supported_features": 15}},
        }}));
        store
    }

    fn build(view: Value, width: f32) -> View {
        Builder::new(&store(), width, true, 0.0).view(&view)
    }

    /// Everything changes sides, except for what the original leaves where it is.
    #[test]
    fn a_language_from_right_to_left_mirrors_the_page() {
        let page = json!({"sections": [{"cards": [
            {"type": "tile", "entity": "light.a"},
            {"type": "tile", "entity": "switch.b"},
            {"type": "picture-elements", "image": "/a.png", "elements": [
                {"type": "icon", "icon": "mdi:home", "style": {"left": "10%", "top": "50%"}},
            ]},
        ]}]});
        let shown = |language: &str| {
            let mut store = store();
            store.locale = crate::locale::Locale::new(language);
            Builder::new(&store, 500.0, true, 0.0).view(&page).items
        };
        let (left, right) = (shown("en"), shown("he"));
        assert_eq!(left.len(), right.len());
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        for (a, b) in left.iter().zip(&right).filter(|(a, _)| a.kind != Kind::Canvas) {
            assert!(near(b.x, 500.0 - a.x - a.w) && b.y == a.y && b.w == a.w);
        }
        // An icon stays at its place on a plan.
        let icons = [&left, &right].map(|items| items.iter().find(|i| i.kind == Kind::Canvas).unwrap().x);
        let plans = [&left, &right].map(|items| items.iter().find(|i| i.kind == Kind::Picture).unwrap().x);
        assert!(near(icons[0] - plans[0], icons[1] - plans[1]));
    }

    #[test]
    fn sections_use_the_home_assistant_grid() {
        let view = build(json!({"sections": [{"cards": [
            {"type": "heading", "heading": "Room"},
            {"type": "tile", "entity": "light.a"},
            {"type": "tile", "entity": "switch.b"},
        ]}]}), 500.0);
        let kinds: Vec<Kind> = view.items.iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [Kind::Heading, Kind::Tile, Kind::Tile]);
        let (a, b) = (&view.items[1], &view.items[2]);
        assert_eq!((a.x, a.h), (8.0, 56.0));
        assert_eq!(a.y, b.y);
        assert!((b.x - a.x - a.w - 8.0).abs() < 0.01);
        assert_eq!(a.primary, "Lamp");
        assert_eq!(a.secondary, "71%");
    }

    #[test]
    fn tile_taps_follow_the_defaults() {
        let view = build(json!({"cards": [
            {"type": "tile", "entity": "light.a"}, {"type": "tile", "entity": "sensor.c"}, {"type": "button", "entity": "light.a"},
        ]}), 400.0);
        assert!(view.actions[0].tap.is_null(), "a tile opens the details");
        assert_eq!(view.actions[0].icon_tap["action"], "toggle");
        assert_eq!(view.actions[1].icon_tap["action"], "none");
        assert!(!view.items[1].icon_tappable);
        assert_eq!(view.actions[2].tap["action"], "toggle");
    }

    #[test]
    fn hidden_and_unsupported_cards() {
        let view = build(json!({"cards": [
            {"type": "tile", "entity": "light.a", "visibility": [{"entity": "switch.b", "state": "on"}]},
            {"type": "conditional", "conditions": [{"entity": "switch.b", "state": "off"}], "card": {"type": "tile", "entity": "switch.b"}},
            {"type": "custom:fancy"},
            {"type": "tile", "entity": "light.gone"},
        ]}), 400.0);
        let kinds: Vec<Kind> = view.items.iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [Kind::Tile, Kind::Notice, Kind::Notice]);
        assert!(view.items[1].primary.contains("custom:fancy"));
        assert!(view.items[2].primary.contains("light.gone"));
    }

    #[test]
    fn entities_rows_have_the_right_controls() {
        let view = build(json!({"cards": [{"type": "entities", "title": "All", "entities": [
            "light.a", {"entity": "switch.b", "name": "Plug"}, "sensor.c", {"type": "divider"}, "cover.d",
        ]}]}), 400.0);
        let rows: Vec<(&Item, &Actions)> =
            view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Row).collect();
        assert_eq!(rows.iter().map(|(i, _)| i.toggle).collect::<Vec<_>>(), [2, 1, 0, 0]);
        assert_eq!(rows[1].0.primary, "Plug");
        assert_eq!(rows[2].0.value, "20 °C");
        assert_eq!(rows[3].1.controls.len(), 3);
        // An open cover without a position can only be stopped or closed.
        assert_eq!((rows[3].0.cover_open, rows[3].0.cover_stop, rows[3].0.cover_close), (1, 2, 2));
        // Two switchable entities and a title give a switch in the header.
        assert!(view.items.iter().any(|i| i.kind == Kind::Switch));
        let card = view.items.iter().find(|i| i.kind == Kind::Surface).unwrap();
        let last = rows[3].0;
        assert!((card.y + card.h - last.y - last.h - 17.0).abs() < 0.01, "content fills the card");
    }

    #[test]
    fn asks_for_each_picture_once() {
        let mut store = store();
        store.apply_states(&json!({"a": {
            "image.door": {"s": "2026-12-23T10:00:00+00:00", "a": {"access_token": "abc"}},
            "person.p": {"s": "home", "a": {}},
        }}));
        let view = json!({"cards": [
            {"type": "horizontal-stack", "cards": [{"type": "picture", "image": "/local/a.png"}, {"type": "picture", "image": "/local/b.png"}]},
            {"type": "picture", "image": "/local/a.png"},
            {"type": "picture", "image_entity": "image.door"},
            {"type": "picture", "image_entity": "person.p"},
        ]});
        let view = Builder::new(&store, 402.0, true, 0.0).scale(2.0).view(&view);
        let wanted: Vec<(&str, u32)> = view.pictures.iter().map(|p| (p.key.as_str(), p.width)).collect();
        assert_eq!(wanted, [("/local/a.png", 768), ("/local/b.png", 374), ("image.door", 768)]);
        assert_eq!(view.pictures[2].source, "/api/image_proxy/image.door?token=abc&state=2026-12-23T10:00:00%2B00:00");
        // A person without a picture has nothing to show.
        assert_eq!(view.items.last().unwrap().kind, Kind::Notice);
        // Only pictures of entities open something by default.
        assert_eq!(view.items.iter().map(|i| i.tappable).collect::<Vec<_>>(), [false, false, false, true, false]);
    }

    #[test]
    fn new_cards_fill_their_area() {
        let mut store = store();
        store.apply_states(&json!({"a": {
            "climate.t": {"s": "heat", "a": {"supported_features": 1, "temperature": 20, "current_temperature": 19.5,
                "min_temp": 7, "max_temp": 30, "hvac_modes": ["off", "heat"], "hvac_action": "heating"}},
            "weather.w": {"s": "sunny", "a": {"temperature": 3.5}},
            "light.off": {"s": "unavailable", "a": {}},
        }}));
        let modes = json!([{"type": "climate-hvac-modes"}, {"type": "target-temperature"}]);
        let cards = json!([
            {"type": "gauge", "entity": "sensor.c"}, {"type": "gauge", "entity": "light.a"},
            {"type": "entity", "entity": "sensor.c"}, {"type": "light", "entity": "light.a"}, {"type": "light", "entity": "light.off"},
            {"type": "thermostat", "entity": "climate.t", "features": modes},
            {"type": "weather-forecast", "entity": "weather.w", "forecast_type": "daily"},
            {"type": "history-graph", "entities": ["sensor.c", "light.a", "light.gone"]},
            {"type": "sensor", "entity": "sensor.c", "graph": "line"}, {"type": "picture", "image": "/local/a.png"},
        ]);
        for width in [150.0, 320.0, 700.0, 1400.0] {
            for view in [json!({"cards": cards}), json!({"sections": [{"cards": cards}]})] {
                let view = Builder::new(&store, width, true, 1e9).view(&view);
                assert!(view.items.iter().all(|i| i.w >= 0.0 && i.h > 0.0 && i.x.is_finite() && i.y.is_finite()));
                let lowest = view.items.iter().map(|i| i.y + i.h).fold(0.0, f32::max);
                assert!(lowest <= view.height + 17.0, "{lowest} is below the end of the view at {}", view.height);
                let dial = view.items.iter().zip(&view.actions).find(|(i, _)| i.kind == Kind::Dial && !i.dial.light).unwrap();
                assert_eq!((dial.0.dial.value, dial.0.dial.has_value), (20.0, true));
                assert_eq!(dial.1.dial.as_ref().unwrap().step, 0.5);
                // Two modes, and minus and plus.
                assert_eq!(view.items.iter().filter(|i| i.kind == Kind::Option).count(), 4);
            }
        }
    }

    #[test]
    fn conditional_cards_have_their_own_size() {
        let button = json!({"type": "button", "entity": "light.a"});
        assert_eq!(grid_size(&json!({"type": "conditional", "card": button})), (Some(12), None));
        let sized = json!({"type": "conditional", "card": button, "grid_options": {"columns": 6, "rows": 2}});
        assert_eq!(grid_size(&sized), (Some(6), Some(2)));
    }

    /// Sizes measured in the original frontend.
    #[test]
    fn button_sizes_match_the_original() {
        let button = |more: Value| {
            let mut card = json!({"type": "button", "entity": "light.a", "name": "Bed Light"});
            card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            card
        };
        let store = store();
        let builder = Builder::new(&store, 1280.0, true, 0.0);
        let check = |more: Value, w: f32, h: f32, icon: f32, icon_y: f32, text_y: f32| {
            let layout = builder.button_layout(&button(more.clone()), w, Some(h));
            let top = (h - layout.content()) / 2.0;
            let found = [layout.icon, top, top + layout.icon + layout.gap];
            for (found, expected) in found.into_iter().zip([icon, icon_y, text_y]) {
                assert!((found - expected).abs() < 0.2, "{more} {w}x{h}: {found} instead of {expected}");
            }
        };
        check(json!({}), 188.0, 120.0, 74.4, 9.2, 91.6);
        check(json!({"show_state": true}), 188.0, 120.0, 74.4, 1.7, 84.0);
        check(json!({}), 384.0, 120.0, 69.8, 11.5, 89.3);
        check(json!({"show_state": true}), 384.0, 184.0, 121.0, 10.3, 139.4);
        check(json!({"show_state": true, "show_name": false}), 188.0, 120.0, 74.4, 11.3, 93.6);
        check(json!({"icon_height": "40px"}), 188.0, 120.0, 40.0, 26.4, 74.4);
        check(json!({"icon_height": "200px"}), 246.0, 120.0, 78.7, 7.1, 93.8);
        check(json!({"name": "A very long name that needs more than one line"}), 151.0, 139.2, 59.6, 7.0, 74.6);
        for (more, w, h) in [
            (json!({}), 310.0, 177.2),
            (json!({"show_state": true}), 310.0, 192.3),
            (json!({"show_name": false}), 310.0, 150.0),
            (json!({"show_icon": false}), 310.0, 46.0),
            (json!({"icon_height": "50px"}), 310.0, 104.0),
        ] {
            let layout = builder.button_layout(&button(more.clone()), w, None);
            let found = layout.padding + layout.content() + BORDER;
            assert!((found - h).abs() < 0.2, "{more}: {found} instead of {h}");
        }
    }

    /// Places measured in the original frontend: slider, its width and the lines of the state.
    #[test]
    fn fan_sliders_match_the_original() {
        for (w, state, x, width, lines) in [
            (382.0, "Ein", 200.7, 128.3, 1),
            (382.0, "Nicht verfügbar", 183.6, 130.0, 2),
            (208.0, "Ein", 100.0, 100.0, 0),
        ] {
            let layout = FanSlider::new(w, state);
            assert!((layout.x - x).abs() < 0.5 && (layout.w - width).abs() < 0.5, "{w} {state}: {} {}", layout.x, layout.w);
            assert_eq!(layout.state.len(), lines);
        }
        assert_eq!(FanSlider::new(900.0, "Ein").w, 200.0);
    }

    #[test]
    fn thermostats_tell_their_temperatures() {
        let show = |id: &str, state: &str, attributes: Value| {
            let mut store = Store::new("en");
            store.temperature_unit = "°C".into();
            store.apply_states(&json!({"a": {id: {"s": state, "a": attributes}}}));
            let (label, target, current) = climate_texts(&store, store.get(id).unwrap());
            (format!("{label}{target}"), current.unwrap_or_default())
        };
        let words = |a: &str, b: &str| (a.to_string(), b.to_string());
        let both = json!({"hvac_action": "heating", "preset_mode": "home", "target_temp_low": 21, "target_temp_high": 24, "temperature": null, "current_temperature": 23});
        assert_eq!(show("climate.a", "heat_cool", both), words("Heating (Heat/Cool) - Home 21 °C-24 °C", "Currently: 23 °C"));
        let off = json!({"hvac_action": "off", "preset_mode": "none", "temperature": 21, "current_temperature": 19.5, "current_humidity": 54});
        assert_eq!(show("climate.a", "off", off), words("Off 21 °C", "Currently: 19.5 °C/ 54%"));
        assert_eq!(show("climate.a", "dry", json!({"humidity": 50, "current_humidity": 55})), words("Dry 50%", "Currently: 55%"));
        assert_eq!(show("climate.a", "heat", json!({})), words("Heat ", ""));
        assert_eq!(show("water_heater.a", "eco", json!({"temperature": 48.3})), words("Eco 48.3 °C", ""));
        assert_eq!(show("climate.a", "unknown", json!({"temperature": 20})), words("Unknown", ""));
    }

    #[test]
    fn weather_and_timers_have_rows_of_their_own() {
        use slint::Model;
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "weather.a": {"s": "rainy", "a": {"temperature": 7.5, "temperature_unit": "°C", "supported_features": 1}},
            "weather.b": {"s": "strange", "a": {"humidity": 81}},
            "weather.c": {"s": "unavailable", "a": {}},
            "timer.a": {"s": "active", "a": {"remaining": "0:05:00", "finishes_at": "1970-01-01T00:20:00+00:00"}},
        }}));
        let feed = Feed::Forecast { entity: "weather.a".into(), kind: "daily".into() };
        let day = |hours: i64| chrono::DateTime::from_timestamp(900 + hours * 3600, 0).unwrap().to_rfc3339();
        let forecast = json!({"type": "daily", "forecast": [{"datetime": day(0), "temperature": 9, "templow": 3}, {"datetime": day(48), "temperature": 30, "templow": -30}]});
        store.apply_feed(feed.clone(), &forecast, 900.0);
        let card = json!({"type": "entities", "entities": ["weather.a", "weather.b", "weather.c", "timer.a"]});
        let view = Builder::new(&store, 400.0, true, 900.0).view(&json!({"cards": [card]}));
        assert!(view.feeds.contains(&feed));
        let rows: Vec<_> = view.items.iter().filter(|i| i.kind == Kind::Row).collect();
        let texts = |row: &Item| row.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>();
        assert_eq!(texts(rows[0]), ["7.5 °C", "9 °C / 3 °C"]);
        assert_eq!((rows[0].pictures.row_count(), rows[1].pictures.row_count()), (1, 0));
        assert_eq!(texts(rows[1]), ["strange", "81%"]);
        assert_eq!(texts(rows[2]), ["Unavailable"]);
        assert!(rows[0].h > 40.0 && rows[1].h > rows[0].h && rows[2].h == 40.0);
        assert_eq!(rows[3].value, "5:00");
    }

    #[test]
    fn rows_with_two_lines_are_higher() {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "light.a": {"s": "off", "a": {}},
            "cover.c": {"s": "open", "a": {"supported_features": 3}},
            "fan.f": {"s": "on", "a": {"supported_features": 1, "percentage": 40}},
            "fan.few": {"s": "on", "a": {"supported_features": 1, "percentage_step": 25}},
            "humidifier.h": {"s": "on", "a": {"humidity": 50, "current_humidity": 43, "action": "drying", "mode": "eco"}},
        }}));
        let entities = json!([
            "light.a", {"entity": "light.a", "secondary_info": "entity-id"}, {"entity": "cover.c", "secondary_info": "entity-id"},
            {"entity": "light.a", "secondary_info": ["state", "entity-id"]}, "fan.f", "fan.few", "humidifier.h",
        ]);
        let view = Builder::new(&store, 416.0, true, 0.0).view(&json!({"cards": [{"type": "entities", "entities": entities}]}));
        let rows: Vec<_> = view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Row).collect();
        assert_eq!(rows.iter().map(|(i, _)| i.h).collect::<Vec<_>>(), [40.0, 44.8, 48.0, 44.8, 40.0, 40.0, 44.8]);
        assert_eq!((rows[4].0.slider_value, rows[4].1.dial.as_ref().unwrap().max), (40.0, 100.0));
        assert_eq!((rows[5].0.slider_w, rows[5].0.value.as_str()), (0.0, "On"));
        let (label, target, current) = climate_texts(&store, store.get("humidifier.h").unwrap());
        assert!(label.ends_with("(On) - Eco ") && target == "50%" && current.as_deref() == Some("Currently: 43%"), "{label}{target}{current:?}");
    }

    #[test]
    fn uncertain_states_have_two_buttons() {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "switch.real": {"s": "on", "a": {}},
            "switch.guess": {"s": "on", "a": {"assumed_state": true}},
            "group.unknown": {"s": "unknown", "a": {"entity_id": ["light.a"]}},
            "switch.gone": {"s": "unavailable", "a": {}},
            "fan.speed_only": {"s": "on", "a": {"supported_features": 1}},
        }}));
        let entities = ["switch.real", "switch.guess", "group.unknown", "switch.gone", "fan.speed_only"];
        let view = Builder::new(&store, 400.0, true, 0.0).view(&json!({"cards": [{"type": "entities", "entities": entities}]}));
        let rows: Vec<_> = view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Row).collect();
        let looks: Vec<_> = rows.iter().map(|(i, _)| (i.toggle, i.two_buttons, i.disabled)).collect();
        assert_eq!(looks, [(2, false, false), (2, true, false), (3, true, false), (1, false, true), (0, false, false)]);
        // Each button sends its own command, whatever the state is.
        assert_eq!(rows[0].1.controls, [action::service("switch", "toggle", "switch.real")]);
        assert_eq!(rows[1].1.controls, ["turn_off", "turn_on"].map(|s| action::service("switch", s, "switch.guess")));
        assert_eq!(rows[2].1.controls, ["turn_off", "turn_on"].map(|s| action::service("homeassistant", s, "group.unknown")));
        assert!(rows[3].1.controls.is_empty());
    }

    #[test]
    fn the_old_name_of_the_button_card() {
        let store = store();
        let build = |card: Value| {
            let mut card = card;
            card["show_state"] = true.into();
            Builder::new(&store, 1280.0, true, 0.0).view(&json!({"type": "sections", "sections": [{"cards": [card]}]}))
        };
        let (old, new) = (build(json!({"type": "entity-button", "entity": "light.a"})), build(json!({"type": "button", "entity": "light.a"})));
        assert_eq!((old.items[0].kind, old.items[0].w, old.items[0].h), (Kind::Button, new.items[0].w, new.items[0].h));
        assert_eq!(old.actions[0].tap, new.actions[0].tap);
        // Only the old one needs an entity.
        assert_eq!(build(json!({"type": "entity-button"})).items[0].primary, "Entity must be specified");
        assert_eq!(build(json!({"type": "button", "name": "A"})).items[0].kind, Kind::Button);
    }

    /// Sizes measured in the original frontend.
    #[test]
    fn a_panel_fills_the_view() {
        let store = store();
        let build = |card: Value| Builder::new(&store, 1280.0, true, 0.0).height(1044.0).view(&json!({"type": "panel", "cards": [card]}));
        let button = json!({"type": "button", "entity": "light.a"});
        let near = |found: &[f32], expected: &[f32]| {
            assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.2), "{found:?} instead of {expected:?}");
        };
        for card in [button.clone(), json!({"type": "conditional", "conditions": [], "card": button})] {
            let view = build(card);
            let i = &view.items[0];
            assert!(i.flat);
            near(&[view.height, i.x, i.y, i.w, i.h], &[1044.0, -1.0, -1.0, 1282.0, 1046.0]);
        }
        // Rows of a grid share the height.
        let view = build(json!({"type": "grid", "columns": 4, "cards": [button, button, button, button, button]}));
        assert!(!view.items[0].flat);
        near(&[view.items[0].h, view.items[4].y, view.items[4].h], &[518.0, 526.0, 518.0]);
        // Content that is higher than the view scrolls.
        let view = build(json!({"type": "grid", "columns": 2, "cards": [button, button, button, button]}));
        near(&[view.height], &[1280.0]);
        // The height is for the cards of a row, but not for those in a column.
        let column = json!({"type": "vertical-stack", "cards": [button, button]});
        let view = build(json!({"type": "horizontal-stack", "cards": [button, column]}));
        near(&[view.items[0].h, view.items[1].h], &[1044.0, 333.7]);
    }

    #[test]
    fn grid_cards_are_square() {
        let button = json!({"type": "button", "entity": "light.a"});
        let view = build(json!({"cards": [{"type": "grid", "columns": 2, "cards": [button, button, button]}]}), 424.0);
        assert_eq!(view.items.len(), 3);
        assert_eq!(view.items[0].w, view.items[0].h);
        assert_eq!(view.items[2].x, view.items[0].x);
    }

    #[test]
    fn cards_take_double_taps() {
        let mut store = Store::new("en");
        let light = json!({"s": "on", "a": {"friendly_name": "A", "brightness": 100}});
        store.apply_states(&json!({"a": {"light.a": light, "sensor.t": {"s": "21", "a": {"unit_of_measurement": "°C"}}, "lock.a": {"s": "locked", "a": {}},
            "weather.a": {"s": "sunny", "a": {"temperature": 20}}}}));
        let double = json!({"action": "toggle"});
        let own = |kind: &str, entity: &str| json!({"type": kind, "entity": entity, "double_tap_action": double, "content": "Text", "image": "/a.png"});
        let entry = |kind: &str| json!({"type": kind, "image": "/a.png", "entities": [{"entity": "light.a", "double_tap_action": double}]});
        let mut configs = vec![entry("glance"), entry("entities"), entry("picture-glance")];
        configs.push(json!({"type": "picture-elements", "image": "/a.png", "elements": [{"type": "state-icon", "entity": "light.a", "double_tap_action": double, "style": {}}]}));
        configs.extend(["tile", "button", "light", "picture-entity", "picture", "picture-glance", "markdown", "shortcut", "custom:button-card"].map(|k| own(k, "light.a")));
        configs.extend(["entity", "sensor", "gauge"].map(|k| own(k, "sensor.t")));
        configs.extend([own("alert", "lock.a"), own("weather-forecast", "weather.a")]);
        for config in configs {
            let view = Builder::new(&store, 400.0, true, 0.0).view(&json!({"cards": [config]}));
            let found = view.actions.iter().zip(&view.items).any(|(a, i)| a.double == double && i.tappable);
            assert!(found, "{config}");
        }
    }
}
