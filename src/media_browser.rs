//! The window to choose something to play from what a media player or Home Assistant offers.
//!
//! Rules, icons and sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::action::Effect;
use crate::canvas::{Align, Canvas, Face, block, fit, fit_styled, rgb, wrap_styled};
use crate::cards::{Actions, Builder, View};
use crate::client::{Command, ticket};
use crate::empty_state::{HaButton, Look};
use crate::features::{Entry, Press, call};
use crate::format;
use crate::grid::Rect;
use crate::pictures::{self, SIGNED};
use crate::picture_cards::{Shown, dark_brand, silent};
use crate::store::Store;
use serde_json::{Value, json};
use std::rc::Rc;

/// The key of the text in the field for searching or speaking.
pub(crate) const TEXT: &str = "=media";
const SPEECH: &str = "media-source://tts/";
/// Below the title. The window has less room for that than the original.
const TOP: f32 = 5.0;
/// The window is wider than the place for its content, by this at each side.
const EDGE: f32 = 24.0;
const PADDING: f32 = 16.0;
const GAP: f32 = 16.0;
const ITEM: f32 = 175.0;
const FIELD: f32 = 40.0;
const LINE: f32 = 25.6;
/// Folders with so many entries get a field to filter them, if they cannot be searched.
const MANY: usize = 10;
/// The window tells how far it is scrolled in these steps.
pub const STEP: f32 = 300.0;

/// Something that can be played, or opened to see what is in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Media {
    title: String,
    id: String,
    kind: String,
    class: String,
    children_class: String,
    plays: bool,
    expands: bool,
    searches: bool,
    /// What a search can be limited to.
    classes: Vec<String>,
    thumbnail: String,
    children: Vec<Rc<Media>>,
    not_shown: usize,
}

impl Media {
    fn parse(raw: &Value) -> Self {
        let text = |key: &str| raw[key].as_str().unwrap_or("").to_string();
        Self {
            title: text("title"),
            id: text("media_content_id"),
            kind: text("media_content_type"),
            class: text("media_class"),
            children_class: text("children_media_class"),
            plays: raw["can_play"] == true,
            expands: raw["can_expand"] == true,
            searches: raw["can_search"] == true,
            classes: raw["search_media_classes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
            thumbnail: text("thumbnail"),
            children: parse_all(&raw["children"]),
            not_shown: raw["not_shown"].as_u64().unwrap_or(0) as usize,
        }
    }

    fn is_speech(&self) -> bool {
        self.id.starts_with(SPEECH)
    }

    fn icon(&self) -> &'static str {
        class_icon(&self.class, &self.children_class)
    }
}

fn parse_all(list: &Value) -> Vec<Rc<Media>> {
    list.as_array().into_iter().flatten().map(|m| Rc::new(Media::parse(m))).collect()
}

/// How the entries of a class are shown.
struct Class {
    icon: &'static str,
    grid: bool,
    portrait: bool,
    /// Whether a list shows their pictures.
    images: bool,
}

fn look(class: &str) -> Class {
    let (icon, grid, portrait, images) = match class {
        "album" => ("mdi:album", true, false, false),
        "app" => ("mdi:application", true, false, true),
        "artist" | "contributing_artist" => ("mdi:account-music", true, false, true),
        "channel" | "episode" | "season" => ("mdi:television-classic", true, true, true),
        "composer" => ("mdi:account-music-outline", true, false, true),
        "game" => ("mdi:gamepad-variant", true, true, false),
        "genre" => ("mdi:drama-masks", true, false, true),
        "image" => ("mdi:image", true, false, true),
        "movie" => ("mdi:movie", true, true, true),
        "music" => ("mdi:music", false, false, true),
        "playlist" => ("mdi:playlist-music", true, false, true),
        "podcast" => ("mdi:podcast", true, false, false),
        "track" => ("mdi:file-music", false, false, false),
        "tv_show" => ("mdi:television-classic", true, true, false),
        "url" => ("mdi:web", false, false, false),
        "video" => ("mdi:video", true, false, true),
        _ => ("mdi:folder", true, false, true),
    };
    Class { icon, grid, portrait, images }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Layout {
    #[default]
    Auto,
    Grid,
    List,
}

/// What can be done in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Opens it for a player, or for a field of a script, which can also be about no player.
    Start(String, Option<Pick>),
    Open(Rc<Media>),
    Back,
    Play(Rc<Media>),
    Search,
    /// Limits a search to a class, or not any more.
    Class(String),
    Layout(Layout),
    /// Lets the player read the text aloud.
    Say,
}

/// The field of a script that gets what is chosen, instead of a player that plays it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub field: String,
    /// The place in a list.
    pub index: Option<usize>,
    /// The types that can be chosen, such as `image/*`, or all of them.
    pub accept: Vec<String>,
    /// What the field has now.
    pub known: Value,
}

impl Pick {
    fn takes(&self, kind: &str) -> bool {
        let kind = kind.to_lowercase();
        let fits = |accept: &String| accept == "*" || accept.strip_suffix('*').filter(|a| a.ends_with('/')).map_or(kind == *accept, |start| kind.starts_with(start));
        self.accept.is_empty() || !kind.is_empty() && self.accept.iter().any(fits)
    }
}

#[derive(Debug)]
struct Level {
    id: String,
    kind: String,
    /// `None` until Home Assistant has answered.
    media: Option<Rc<Media>>,
}

#[derive(Debug)]
pub struct Browser {
    entity: String,
    pick: Option<Pick>,
    levels: Vec<Level>,
    layout: Layout,
    classes: Vec<String>,
    found: Option<Vec<Rc<Media>>>,
    searching: bool,
    /// Number of the last question. Answers to earlier ones are too late.
    ticket: u64,
    /// How far the window is scrolled.
    pub step: i32,
}

/// Whether the window has another content now, which starts at the top.
pub type Turned = bool;

impl Browser {
    /// Opens the window.
    pub fn start(entity: String, pick: Option<Pick>) -> (Self, Command) {
        let level = Level { id: String::new(), kind: String::new(), media: None };
        let mut browser = Self { entity, pick, levels: vec![level], layout: Layout::Auto, classes: vec![], found: None, searching: false, ticket: 0, step: 0 };
        let command = browser.ask("browse_media", None);
        (browser, command)
    }

    fn current(&self) -> Option<&Rc<Media>> {
        self.levels.last()?.media.as_ref()
    }

    pub fn is_nested(&self) -> bool {
        self.levels.len() > 1
    }

    /// Whether an answer is still missing.
    fn waits(&self) -> bool {
        self.searching || self.current().is_none()
    }

    /// The connection is lost, and with it what was on its way. Whether there is nothing to show any more.
    pub fn lost(&mut self) -> bool {
        if self.waits() && !std::mem::take(&mut self.searching) {
            self.levels.pop();
        }
        self.levels.is_empty()
    }

    pub fn title(&self, store: &Store) -> String {
        self.current().map_or_else(|| format::text(store, "media.title").into(), |m| m.title.clone())
    }

    fn ask(&mut self, what: &str, query: Option<&str>) -> Command {
        self.ticket = ticket();
        let level = self.levels.last().expect("a level");
        let mut message = json!({"type": format!("media_player/{what}"), "entity_id": self.entity});
        if !level.id.is_empty() {
            message["media_content_id"] = level.id.as_str().into();
            message["media_content_type"] = level.kind.as_str().into();
        }
        if self.entity.is_empty() {
            // What Home Assistant itself has.
            message["type"] = format!("media_source/{what}").into();
            let message = message.as_object_mut().unwrap();
            message.remove("entity_id");
            message.remove("media_content_type");
        }
        if let Some(query) = query {
            message["search_query"] = query.into();
            if !self.classes.is_empty() {
                message["media_filter_classes"] = json!(self.classes);
            }
            // The sources of Home Assistant search by themselves, whatever the player can do.
            if level.id.starts_with("media-source://") {
                message["type"] = "media_source/search_media".into();
                let message = message.as_object_mut().unwrap();
                message.remove("entity_id");
                message.remove("media_content_type");
            }
        }
        Command::Ask { message, ticket: self.ticket }
    }

    fn reset(&mut self) {
        (self.found, self.searching, self.step) = (None, false, 0);
        self.classes.clear();
        // What is on its way is about something else.
        self.ticket = 0;
    }

    /// Whether this can be played or chosen here.
    fn takes(&self, media: &Media) -> bool {
        media.plays && self.pick.as_ref().is_none_or(|p| p.takes(&media.kind))
    }

    /// The same for what is open, which can be a folder.
    fn takes_open(&self, media: &Media) -> bool {
        self.takes(media) || self.pick.as_ref().is_some_and(|p| p.accept.iter().any(|a| a == "directory"))
    }

    /// Whether an entry is shown at all.
    fn lists(&self, media: &Media) -> bool {
        media.kind.is_empty() || media.expands || self.pick.as_ref().is_none_or(|p| p.takes(&media.kind))
    }

    /// Whether a command chooses something, which closes the window.
    pub fn chooses(&self, command: &Command) -> bool {
        self.pick.is_some() && matches!(command, Command::CallService { .. })
    }

    /// Plays something, or gives it to the field.
    fn take(&self, media: &Media) -> Command {
        let Some(pick) = &self.pick else { return self.play(&media.id, &media.kind) };
        let text = |text: &str| if text.is_empty() { Value::Null } else { text.into() };
        let mut value = if pick.known.is_object() { pick.known.clone() } else { json!({}) };
        value["media_content_id"] = media.id.as_str().into();
        value["media_content_type"] = media.kind.as_str().into();
        // Where it was found, beginning with the first page, which has no ID.
        let path: Vec<Value> = self.levels.iter().map(|l| if l.id.is_empty() { json!({}) } else { json!({"media_content_id": l.id, "media_content_type": l.kind}) }).collect();
        value["metadata"] = json!({
            "title": media.title, "thumbnail": text(&media.thumbnail), "media_class": text(&media.class),
            "children_media_class": text(&media.children_class), "navigateIds": path,
        });
        call(&pick.field, "set_media", json!({"index": pick.index, "value": value}))
    }

    fn play(&self, id: &str, kind: &str) -> Command {
        call(&self.entity, "play_media", json!({"media_content_id": id, "media_content_type": kind}))
    }

    fn search(&mut self, text: &str) -> Option<Command> {
        let text = text.trim();
        if text.is_empty() {
            self.found = None;
            self.searching = false;
            self.ticket = 0;
            return None;
        }
        (self.found, self.searching, self.step) = (None, true, 0);
        Some(self.ask("search_media", Some(text)))
    }

    /// `text` is what has been typed.
    pub fn act(&mut self, act: Act, text: &str) -> (Option<Command>, Turned) {
        match act {
            Act::Start(..) => (None, false),
            Act::Open(media) if !media.expands => (Some(self.take(&media)), false),
            Act::Open(media) => {
                self.reset();
                self.levels.push(Level { id: media.id.clone(), kind: media.kind.clone(), media: None });
                (Some(self.ask("browse_media", None)), true)
            }
            Act::Back => {
                self.reset();
                if self.is_nested() {
                    self.levels.pop();
                }
                let known = self.current().is_some();
                ((!known).then(|| self.ask("browse_media", None)), true)
            }
            Act::Play(media) => (Some(self.take(&media)), false),
            Act::Search => (self.search(text), true),
            Act::Class(class) => {
                match self.classes.iter().position(|c| *c == class) {
                    Some(at) => _ = self.classes.remove(at),
                    None => self.classes.push(class),
                }
                // Without a search, this only counts for the next one.
                if self.found.is_some() || self.searching { (self.search(text), true) } else { (None, false) }
            }
            Act::Layout(layout) => {
                self.layout = layout;
                (None, true)
            }
            Act::Say => {
                let engine = self.levels.last().map_or("", |l| l.id.split('?').next().unwrap_or(""));
                let spoken = Media { title: text.trim().into(), id: format!("{engine}?message={}", encoded(text.trim())), kind: "audio/mp3".into(), class: "music".into(), ..Default::default() };
                (Some(self.take(&spoken)), false)
            }
        }
    }

    /// Takes an answer. `Err` has a text to show, and whether the window has to close.
    pub fn answer(&mut self, store: &Store, ticket: u64, answer: Result<Value, (String, String)>) -> Result<(), (String, bool)> {
        if ticket != self.ticket {
            return Ok(());
        }
        let searching = std::mem::take(&mut self.searching);
        match answer {
            Ok(answer) if searching => self.found = Some(parse_all(&answer["result"])),
            Ok(answer) => {
                if let Some(level) = self.levels.last_mut() {
                    level.media = Some(Rc::new(Media::parse(&answer)));
                }
            }
            Err((code, message)) => {
                let gone = !self.entity.is_empty() && store.get(&self.entity).is_none_or(|e| e.state == "unavailable");
                let message = match (code.as_str(), message.as_str()) {
                    ("entity_not_found", _) if gone => format::text(store, "media.unavailable").to_string(),
                    (_, "Media directory does not exist.") => format::text(store, "media.no_folder").to_string(),
                    _ => message,
                };
                if !searching {
                    self.levels.pop();
                    self.reset();
                }
                return Err((format!("{}: {message}", format::text(store, "media.error")), self.levels.is_empty()));
            }
        }
        Ok(())
    }
}

/// For a part of an address.
fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Without accents and upper case, so that "stefan" finds "Ștefan".
pub(crate) fn folded(text: &str) -> String {
    use icu_normalizer::DecomposingNormalizerBorrowed;
    let parts = DecomposingNormalizerBorrowed::new_nfd().normalize(text.trim());
    parts.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase).collect()
}

/// The picture of an entry. Those of Home Assistant itself need its permission.
pub(crate) fn thumbnail(url: &str, dark: bool) -> Shown {
    let source = if url.starts_with(pictures::BRANDS) {
        let icon = url.replace("/dark_logo.png", "/icon.png").replace("/logo.png", "/icon.png");
        if dark { dark_brand(&icon) } else { icon }
    } else if url.starts_with('/') {
        format!("{SIGNED}{url}")
    } else {
        url.to_string()
    };
    Shown { key: source.clone(), source, ..Default::default() }
}

fn press(act: Act) -> Press {
    Press::Media(act)
}

/// The icon for what has no picture.
pub(crate) fn class_icon(class: &str, children: &str) -> &'static str {
    look(if class == "directory" && !children.is_empty() { children } else { class }).icon
}

/// What the entries need for their places.
pub(crate) struct Page {
    /// Left end and width of the window.
    pub x: f32,
    pub w: f32,
    /// Only this part of it is drawn.
    from: f32,
    to: f32,
    /// The icon and the text of the button that takes something.
    take: (&'static str, &'static str),
}

impl Page {
    pub fn new(width: f32, height: f32, step: i32) -> Self {
        let start = step as f32 * STEP;
        Page { x: -EDGE, w: width + 2.0 * EDGE, from: start - STEP, to: start + height + 2.0 * STEP, take: ("mdi:play", "media.play") }
    }

    pub fn shows(&self, y: f32, h: f32) -> bool {
        y + h > self.from && y < self.to
    }
}

impl Builder<'_> {
    /// The window without its title. Long lists only exist near the visible part.
    pub fn media_page(mut self, browser: &Browser) -> View {
        let mut page = Page::new(self.context.width, self.height, browser.step);
        if browser.pick.is_some() {
            page.take = ("mdi:plus", "media.pick");
        }
        // The original does not turn this around in other languages.
        let area = Rect { x: page.x, y: 0.0, w: page.w, h: 0.0 };
        self.media_menu(browser, &page);
        let end = self.still(area, |ui| ui.media_content(browser, &page));
        self.finish(end)
    }

    fn media_menu(&mut self, browser: &Browser, page: &Page) {
        let store = self.context.store;
        let entry = |layout, icon: &str, key| Entry {
            label: format::text(store, key).into(),
            icon: format::glyph(if browser.layout == layout { "mdi:check" } else { icon }),
            danger: false,
            question: None,
            effect: Effect::Media(Act::Layout(layout)),
        };
        let menu = Press::More(vec![
            entry(Layout::Auto, "mdi:alpha-a-box-outline", "media.auto"),
            entry(Layout::Grid, "mdi:grid", "media.grid"),
            entry(Layout::List, "mdi:list-box-outline", "media.list"),
        ]);
        let ink = self.palette.text;
        self.media_icon(Rect { x: page.x + page.w - 104.0, y: -54.5, w: 48.0, h: 48.0 }, "mdi:dots-vertical", ink, menu);
    }

    fn media_icon(&mut self, area: Rect, icon: &str, ink: slint::Color, press: Press) {
        let mut canvas = Canvas::default();
        canvas.icon(&format::glyph(icon), area.w / 2.0, area.h / 2.0, 24.0, ink);
        canvas.hit(Rect { x: 0.0, y: 0.0, ..area }, area.w / 2.0, press);
        self.canvas(area, canvas, false, 0.0, silent());
        self.fix();
    }

    /// Returns where it ends.
    fn media_content(&mut self, browser: &Browser, page: &Page) -> f32 {
        let store = self.context.store;
        let typed = store.codes.get(TEXT).map_or("", String::as_str);
        let media = browser.current();
        let speech = media.is_some_and(|m| m.is_speech());
        let searches = media.is_some_and(|m| m.searches && !speech);
        let filters = media.is_some_and(|m| !speech && !m.searches && m.children.len() >= MANY);
        let head = TOP + if searches || filters { FIELD + 17.0 } else { 0.0 };
        self.media_head(browser, page, head, typed, searches, filters);
        let Some(media) = media else { return self.media_wait(head) };
        if speech {
            return self.media_speech(page, head, typed);
        }
        let mut y = head;
        if browser.takes_open(media) {
            y = self.media_about(media, page, y);
        }
        if browser.searching {
            return self.media_wait(y);
        }
        let wanted = if filters { folded(typed) } else { String::new() };
        let all = browser.found.as_ref().unwrap_or(&media.children);
        let shown: Vec<&Rc<Media>> = all.iter().filter(|m| browser.lists(m) && (wanted.is_empty() || folded(&m.title).contains(&wanted))).collect();
        let hidden = if browser.found.is_some() { 0 } else { media.not_shown };
        if shown.is_empty() && (hidden == 0 || !wanted.is_empty()) {
            let key = if browser.found.is_some() { "media.no_results" } else if wanted.is_empty() { "media.empty" } else { "media.no_matches" };
            let mut canvas = Canvas::default();
            canvas.text(&fit(format::text(store, key), 14.0, false, page.w - 48.0), 32.0, 28.0, 14.0, self.palette.text, false, Align::Left);
            self.canvas(Rect { x: page.x, y, w: page.w, h: 56.0 }, canvas, false, 0.0, silent());
            return y + 56.0;
        }
        let children = look(&media.children_class);
        y = match browser.layout {
            Layout::List => self.media_list(browser, &shown, look(&media.class).images, page, y),
            Layout::Auto if !children.grid => self.media_list(browser, &shown, look(&media.class).images, page, y),
            _ => self.media_grid(browser, &shown, children.portrait, page, y),
        };
        if hidden > 0 {
            let text = format::counted(store, "media.not_shown", hidden);
            for line in wrap_styled(&text, 14.0, page.w - 48.0, Face::Italic) {
                let mut canvas = Canvas::default();
                canvas.styled(&line, 0.0, 14.0, 14.0, self.palette.secondary, Face::Italic);
                self.canvas(Rect { x: page.x + PADDING, y, w: page.w - 32.0, h: 22.4 }, canvas, false, 0.0, silent());
                y += 22.4;
            }
        }
        y + PADDING
    }

    /// The line below the title, and what stays there while the rest scrolls.
    fn media_head(&mut self, browser: &Browser, page: &Page, head: f32, typed: &str, searches: bool, filters: bool) {
        let store = self.context.store;
        let palette = self.palette;
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, page.w, head, 0.0, 0.0), palette.card);
        canvas.fill(block(0.0, TOP - 1.0, page.w, 1.0, 0.0, 0.0), palette.divider);
        if head > TOP {
            canvas.fill(block(0.0, head - 1.0, page.w, 1.0, 0.0, 0.0), palette.divider);
        }
        // Touches must not reach what scrolls below it.
        canvas.hit(Rect { x: 0.0, y: 0.0, w: page.w, h: head }, 0.0, Press::Nothing);
        self.canvas(Rect { x: page.x, y: 0.0, w: page.w, h: head }, canvas, false, 0.0, silent());
        self.fix();
        let Some(media) = browser.current().filter(|_| searches || filters) else { return };
        let y = TOP + 8.0;
        let mut end = page.x + page.w - PADDING;
        if searches {
            let ready = !typed.trim().is_empty();
            let button = HaButton { text: format::text(store, "media.search"), icon: None, variant: "brand", look: Look::Filled, press: ready.then(|| press(Act::Search)) };
            let w = button.width();
            let mut canvas = Canvas::default();
            button.draw(&mut canvas, Rect { x: 0.0, y: 0.0, w, h: FIELD }, self.dark);
            if !ready {
                // Fainter than other buttons.
                canvas.shapes.iter_mut().for_each(|s| s.fill = s.fill.with_alpha(0.5));
                canvas.labels.iter_mut().for_each(|l| l.color = l.color.with_alpha(0.5));
            }
            end -= w;
            self.canvas(Rect { x: end, y, w, h: FIELD }, canvas, false, 0.0, silent());
            self.fix();
            end -= 8.0;
            if !media.classes.is_empty() {
                let mut entries: Vec<Entry> = media.classes.iter().map(|class| Entry {
                    label: class_name(store, class),
                    icon: format::glyph(if browser.classes.contains(class) { "mdi:checkbox-marked" } else { "mdi:checkbox-blank-outline" }),
                    danger: false,
                    question: None,
                    effect: Effect::Media(Act::Class(class.clone())),
                }).collect();
                entries.sort_by_cached_key(|e| e.label.to_lowercase());
                end -= FIELD;
                let ink = if browser.classes.is_empty() { palette.secondary } else { rgb(0x009ac7) };
                self.media_icon(Rect { x: end, y, w: FIELD, h: FIELD }, "mdi:filter-variant", ink, Press::More(entries));
                end -= 8.0;
            }
        }
        let hint = format::text(store, if searches { "media.search_in" } else { "media.filter_in" }).replace("{name}", &media.title);
        let x = page.x + PADDING;
        self.media_field(Rect { x, y, w: end - x, h: FIELD }, &hint, typed, "mdi:magnify", if searches { press(Act::Search) } else { Press::Nothing });
        self.fix();
    }

    /// The last item stays where it is, above everything that scrolls.
    pub(crate) fn fix(&mut self) {
        if let Some(item) = self.last_item() {
            item.pinned = true;
        }
        self.rise();
    }

    pub(crate) fn media_field(&mut self, area: Rect, hint: &str, typed: &str, icon: &str, press: Press) {
        self.push(Kind::Entry, area, |item| {
            item.secondary = hint.into();
            item.value = typed.into();
            item.icon = format::glyph(icon).into();
            // The look of a field for searching.
            item.vertical = true;
        }, Actions { code: Some(TEXT.into()), press: Some(press), ..silent() });
    }

    pub(crate) fn media_wait(&mut self, y: f32) -> f32 {
        let mut canvas = Canvas::default();
        canvas.icon(&format::glyph("mdi:loading"), 24.0, 24.0, 48.0, rgb(0x009ac7));
        let x = (self.context.width - 48.0) / 2.0;
        self.canvas(Rect { x, y: y + 40.0, w: 48.0, h: 48.0 }, canvas, false, 0.0, silent());
        self.pulse();
        y + 128.0
    }

    /// Something to be read aloud.
    fn media_speech(&mut self, page: &Page, y: f32, typed: &str) -> f32 {
        let store = self.context.store;
        let w = (page.w - 16.0).min(432.0);
        let x = page.x + (page.w - w) / 2.0;
        let ready = !typed.trim().is_empty();
        let button = HaButton { text: format::text(store, "media.say"), icon: None, variant: "brand", look: Look::Plain, press: ready.then(|| press(Act::Say)) };
        let wide = button.width();
        self.passive(Kind::Surface, Rect { x, y: y + PADDING, w, h: 137.0 }, |_| {});
        let field = Rect { x: x + 17.0, y: y + PADDING + 17.0, w: w - 34.0, h: 48.0 };
        let send = if ready { press(Act::Say) } else { Press::Nothing };
        self.media_field(field, format::text(store, "media.message"), typed, "mdi:message-text-outline", send);
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, w - 2.0, 1.0, 0.0, 0.0), self.palette.divider);
        button.draw(&mut canvas, Rect { x: w - wide - 10.0, y: 8.0, w: wide, h: FIELD }, self.dark);
        self.canvas(Rect { x: x + 1.0, y: y + PADDING + 80.0, w: w - 2.0, h: 56.0 }, canvas, false, 0.0, silent());
        y + 2.0 * PADDING + 137.0
    }

    /// What is open, if all of it can be played.
    fn media_about(&mut self, media: &Rc<Media>, page: &Page, y: f32) -> f32 {
        let store = self.context.store;
        let side = if page.w < 450.0 { 100.0 } else { ITEM };
        let mut left = PADDING;
        let mut height = 0.0;
        if !media.thumbnail.is_empty() {
            self.image(Some(thumbnail(&media.thumbnail, self.dark)), Rect { x: page.x + PADDING, y: y + PADDING, w: side, h: side }, 1, false, 2.0, 1.0, silent());
            left += side + PADDING;
            height = side;
        }
        let w = page.w - left - PADDING;
        let mut canvas = Canvas::default();
        let mut line = 0.0;
        let size = if page.w < 450.0 { 24.0 } else { 32.0 };
        let mut lines = wrap_styled(&media.title, size, w, Face::Bold);
        if lines.len() > 2 {
            let rest = lines.split_off(1).join(" ");
            lines.push(rest);
        }
        for text in lines {
            canvas.styled(&fit_styled(&text, size, Face::Bold, w), 0.0, line + size * 0.6, size, self.palette.text, Face::Bold);
            line += size * 1.2;
        }
        canvas.text(&class_name(store, &media.class), 0.0, line + LINE / 2.0, 16.0, self.palette.text, false, Align::Left);
        let button = HaButton { text: format::text(store, page.take.1), icon: Some(page.take.0), variant: "brand", look: Look::Accent, press: Some(press(Act::Play(media.clone()))) };
        let wide = button.width();
        height = height.max(line + LINE + PADDING + FIELD);
        button.draw(&mut canvas, Rect { x: 0.0, y: height - FIELD, w: wide, h: FIELD }, self.dark);
        self.canvas(Rect { x: page.x + left, y: y + PADDING, w, h: height }, canvas, false, 0.0, silent());
        let mut line = Canvas::default();
        line.fill(block(0.0, 0.0, page.w, 1.0, 0.0, 0.0), self.palette.divider);
        let end = y + height + 2.0 * PADDING;
        self.canvas(Rect { x: page.x, y: end, w: page.w, h: 1.0 }, line, false, 0.0, silent());
        end + 1.0
    }

    fn media_list(&mut self, browser: &Browser, list: &[&Rc<Media>], images: bool, page: &Page, y: f32) -> f32 {
        let (high, side) = if images { (64.0, 56.0) } else { (48.0, 40.0) };
        let y = y + 10.0;
        // Lists can have thousands of entries, so only the visible ones are looked at.
        let first = ((page.from - y) / high).floor().max(0.0) as usize;
        for (index, media) in list.iter().enumerate().skip(first) {
            let top = y + index as f32 * high;
            if !page.shows(top, high) {
                break;
            }
            let picture = images && !media.thumbnail.is_empty();
            let mut canvas = Canvas::default();
            let left = PADDING + side + PADDING;
            canvas.hit(Rect { x: 0.0, y: 0.0, w: page.w, h: high }, 0.0, press(Act::Open((*media).clone())));
            let middle = PADDING + side / 2.0;
            if browser.takes(media) && !picture {
                canvas.icon(&format::glyph(page.take.0), middle, high / 2.0, 24.0, self.palette.text);
            } else if !picture {
                canvas.icon(&format::glyph(media.icon()), middle, high / 2.0, 24.0, self.palette.secondary);
            }
            canvas.text(&fit(&media.title, 14.0, false, page.w - left - PADDING), left, high / 2.0, 14.0, self.palette.text, false, Align::Left);
            self.canvas(Rect { x: page.x, y: top, w: page.w, h: high }, canvas, false, 0.0, silent());
            if picture {
                let brand = media.thumbnail.starts_with(pictures::BRANDS);
                self.media_picture(media, Rect { x: page.x + PADDING, y: top + (high - side) / 2.0, w: side, h: side }, brand, 2);
            }
            // Something that can also be opened has a button of its own for playing.
            if browser.takes(media) && media.expands {
                self.media_play(page.take.0, media, Rect { x: page.x + middle - 20.0, y: top + high / 2.0 - 20.0, w: 40.0, h: 40.0 }, picture);
            }
        }
        y + list.len() as f32 * high
    }

    fn media_grid(&mut self, browser: &Browser, list: &[&Rc<Media>], portrait: bool, page: &Page, y: f32) -> f32 {
        let room = page.w - 2.0 * PADDING;
        let fitting = ((room + GAP) / (ITEM + GAP)).floor().max(1.0);
        let columns = if page.w < 450.0 { 2.0 } else { fitting };
        let w = (room - (columns - 1.0) * GAP) / columns;
        let photo = (w - 2.0) * if portrait { 1.5 } else { 1.0 };
        let tall = photo + 2.0 + PADDING + LINE + PADDING;
        let high = (w * if portrait { 312.0 } else { 225.0 } / ITEM + GAP).max(tall + GAP / 2.0);
        let y = y + PADDING;
        let columns = columns as usize;
        let first = ((page.from - y) / high).floor().max(0.0) as usize * columns;
        for (index, media) in list.iter().enumerate().skip(first) {
            let top = y + (index / columns) as f32 * high;
            if !page.shows(top, high) {
                break;
            }
            let x = page.x + PADDING + (index % columns) as f32 * (w + GAP);
            let card = Rect { x, y: top, w, h: tall };
            self.passive(Kind::Surface, card, |_| {});
            let mut canvas = Canvas::default();
            if media.thumbnail.is_empty() {
                canvas.icon(&format::glyph(media.icon()), w / 2.0, 1.0 + photo / 2.0, 70.0f32.min(w * 0.4), self.palette.secondary);
            }
            canvas.text(&fit(&media.title, 16.0, false, w - 2.0 - PADDING), 1.0 + PADDING, photo + 1.0 + PADDING + LINE / 2.0, 16.0, self.palette.text, false, Align::Left);
            canvas.hit(Rect { x: 0.0, y: 0.0, w, h: card.h }, 12.0, press(Act::Open((*media).clone())));
            if !media.thumbnail.is_empty() {
                let brand = media.thumbnail.starts_with(pictures::BRANDS);
                let whole = ["app", "directory"].contains(&media.class.as_str());
                let side = if whole { 8.0 } else { 0.0 };
                // It has the round corners of its card.
                self.frame = (!whole && !brand).then_some(card);
                self.media_picture(media, Rect { x: x + 1.0 + side, y: top + 1.0, w: w - 2.0 - 2.0 * side, h: photo }, brand, if whole { 2 } else { 1 });
                self.frame = None;
            }
            self.canvas(Rect { x, y: top, w, h: card.h }, canvas, false, 0.0, silent());
            if browser.takes(media) && media.expands {
                self.media_play(page.take.0, media, Rect { x: x + w - 57.0, y: top + photo - 55.0, w: 48.0, h: 48.0 }, true);
            }
        }
        y + list.len().div_ceil(columns) as f32 * high
    }

    /// Logos of integrations are smaller than their place.
    fn media_picture(&mut self, media: &Media, area: Rect, brand: bool, mode: i32) {
        let shown = thumbnail(&media.thumbnail, self.dark);
        let area = if brand {
            let side = area.w * 0.4;
            Rect { x: area.x + (area.w - side) / 2.0, y: area.y + (area.h - side) / 2.0, w: side, h: side }
        } else {
            area
        };
        self.image(Some(shown), area, if brand { 2 } else { mode }, false, if brand { 0.0 } else { 4.0 }, 1.0, silent());
    }

    fn media_play(&mut self, icon: &str, media: &Rc<Media>, area: Rect, backed: bool) {
        let mut canvas = Canvas::default();
        let r = area.w / 2.0;
        if backed {
            canvas.fill(block(0.0, 0.0, area.w, area.h, r, r), self.palette.card.with_alpha(0.5));
        }
        if backed || area.w > 40.0 {
            canvas.icon(&format::glyph(icon), r, r, 24.0, self.palette.text);
        }
        canvas.hit(Rect { x: 0.0, y: 0.0, ..area }, r, press(Act::Play(media.clone())));
        self.canvas(area, canvas, false, 0.0, silent());
    }
}

fn class_name(store: &Store, class: &str) -> String {
    store.locale.text(&format!("media.class.{class}")).map_or_else(|| class.to_string(), str::to_string)
}
