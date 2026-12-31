//! Connects Home Assistant events, the open dashboard and the window.

use crate::date_row::{self, Part};
use crate::value_row;
use crate::action::{self, Effect};
use crate::calendar::{self, Occasion, Shown};
use crate::cards::{self, Actions, Builder};
use crate::chart_touch::{self, Probe};
use crate::zoom::{Pinch, Roam, Zoom};
use crate::client::{self, Command, Event};
use crate::details::{self, Page};
use crate::dials::Field;
use crate::energy::Turn;
use crate::config::{Display, Theme as ThemeChoice};
use crate::locale::with_digits;
use crate::activity_details::Trace;
use crate::timer_presets::{self, Change, Done};
use crate::background::{self, Background};
use crate::media_browser::{self, Browser};
use crate::picker::{self, Picker};
use crate::media_group::{Grouping, Next};
use crate::pictures::{CAMERA_STREAM, Pixels, Place, Request};
use crate::script_fields;
use crate::streams;
use crate::store::{Entity, Feed, Picture, Store, domain};
use crate::todo_card::{self, Task};
use crate::todo_edit::{Editor, Step};
use crate::day_picker::{DayPicker, Pick};
use crate::features::{self, Press, day_of, set_day};
use crate::occasion_edit::{self, Question};
use crate::{Clock, Details, EventDetails, Item, GripMove, MainWindow, MenuEntry, OccasionButton, PickerButton, Slide, Tab, TaskButton, Theme, Typing, color, condition, format, generate, keyboard, letters, links};
use chrono::{NaiveDate, Timelike};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model, ModelRc, Timer, TimerMode, VecModel};
use slint::platform::WindowEvent;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH, Instant};

/// The event whose details are open.
struct OpenOccasion {
    event: Rc<Occasion>,
    color: color::Rgb,
    /// It is being deleted.
    waiting: bool,
    error: String,
}

pub struct App {
    window: slint::Weak<MainWindow>,
    send: Rc<dyn Fn(Command)>,
    store: Store,
    dark: bool,
    hide_header: bool,
    dashboard_path: Option<String>,
    dashboard: Value,
    /// Path or index of the view to open once the dashboard has arrived.
    wanted_view: Option<String>,
    /// Views that were open before, for the way back.
    trail: Vec<String>,
    view: usize,
    items: Rc<VecModel<Item>>,
    /// Items above the page.
    above: Rc<VecModel<Item>>,
    /// Badges that scroll sideways.
    strip: Rc<VecModel<Item>>,
    /// Controls in the open details.
    detail_items: Rc<VecModel<Item>>,
    /// Of the items, of those above, of those in the strip, and then of those in the details.
    actions: Vec<Actions>,
    details: Option<String>,
    /// The card whose graph is open in the same window.
    graph: Option<Value>,
    /// What is open to choose something to play. It covers the details.
    media: Option<Browser>,
    /// The window to choose a target or an icon for a script.
    picker: Option<Picker>,
    /// How far the window with the details was scrolled before another one was opened in it.
    left_at: f32,
    /// The same for the players that play together.
    grouping: Option<Grouping>,
    /// What reaches beyond the window with the details.
    detail_above: Rc<VecModel<Item>>,
    page: Page,
    /// Whether the window for a new timer leads back to that of its list.
    nested: bool,
    /// Histories that nobody shows any more. Events may still be on their way.
    dropped: Vec<Feed>,
    question: Option<Effect>,
    /// What the entries of the open menu do.
    menu: Vec<(Effect, Option<String>)>,
    /// The command that waits for a code.
    guarded: Option<Command>,
    offline: Option<String>,
    problem: Option<String>,
    /// Dashboards to choose from while the wanted one cannot be shown.
    choices: Option<Vec<Value>>,
    toast_timer: Timer,
    /// Images that the open view shows.
    wanted: Vec<Request>,
    /// What Home Assistant has been asked for beside the feeds of the dashboard.
    feeds: Vec<Feed>,
    /// Changes to the fields of a script.
    own: Rc<RefCell<Vec<Command>>>,
    /// The event whose details are open, with its colour.
    occasion: Option<OpenOccasion>,
    /// The open window to change an event of a calendar.
    occasion_editor: Option<occasion_edit::Editor>,
    /// Asks which repetitions of an event are meant.
    range: Option<Question>,
    /// What happened to an entity.
    activity: Option<Trace>,
    /// The parts of its window.
    sheet: Rc<VecModel<Item>>,
    /// The presets of a timer that are being saved: the question, the timer, and its settings before.
    saving: Option<(u64, String, Value)>,
    /// Entities that are not on the dashboard, but in a window.
    guests: HashSet<String>,
    /// The open window to change a task of a to-do list.
    editor: Option<Editor>,
    /// The open calendar to choose the day of an entity.
    date: Option<(String, DayPicker)>,
    /// The order of a to-do list before one of its tasks was moved.
    order: Option<(String, Vec<Rc<Task>>)>,
    /// Whether the view shows the progress of something.
    ticking: bool,
    /// The background that is shown, and when its picture came.
    behind: (Option<Background>, f64),
    /// Moves hands and long lines between two updates of the view.
    beat: Timer,
    /// Images that have been asked for, by key.
    loading: HashMap<String, Request>,
    /// Entities as they were before a dial was moved. The new value is shown at
    /// once, and this one returns if Home Assistant does not confirm it.
    unconfirmed: HashMap<String, (Entity, f64)>,
    /// Collects several taps on plus or minus into one command.
    step_timer: Timer,
    /// Ends the question of the button that opens a door.
    door_timer: Timer,
    /// A tap that may still become a double tap.
    first_tap: Option<FirstTap>,
    /// A graph that was tapped, and when.
    graph_tap: Option<(Rc<str>, Instant)>,
    /// Two fingers that are on a graph.
    pinching: Option<Pinch>,
    /// The enlarged graphs of the other views.
    kept: HashMap<usize, (HashMap<Rc<str>, Zoom>, HashMap<Rc<str>, Roam>)>,
    tap_timer: Timer,
}

struct FirstTap {
    index: usize,
    part: i32,
    entity: Option<String>,
    action: Value,
}

/// How long a second tap may take, as in Home Assistant.
/// Seconds until a camera may try moving pictures again.
const STILLS: f64 = 120.0;
/// Pages of Home Assistant itself. The path of an own dashboard has a hyphen.
const BUILT_IN: [&str; 10] =
    ["app", "calendar", "config", "history", "logbook", "map", "media-browser", "profile", "todo", "marketplace"];
const ENERGY: &str = "/energy/";
const DOUBLE_TAP: Duration = Duration::from_millis(250);
/// The same for graphs, which do not wait for it.
const DOUBLE_GRAPH_TAP: Duration = Duration::from_millis(400);

pub type Shared = Rc<RefCell<App>>;

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// For the numbers that change while a finger moves.
fn show_digits(window: &MainWindow, store: &Store) {
    let zero = store.locale.digits;
    let theme = Theme::get(window);
    theme.on_in_digits(move |text| with_digits(text.into(), zero).into());
    theme.set_own_digits(zero != '0');
    theme.set_rtl(store.locale.right_to_left);
}

pub fn start(window: &MainWindow, display: &Display, send: impl Fn(Command) + 'static) -> Shared {
    let dark = display.theme == ThemeChoice::Dark;
    Theme::get(window).set_dark(dark);
    window.set_show_header(!display.hide_header);
    let typing = Typing::get(window);
    typing.set_enabled(display.keyboard);
    keyboard::set(&typing, &display.language);
    typing.on_moved(keyboard::moved);
    letters::prefer(&display.language);
    show_digits(window, &Store::new(&display.language));
    // Without the app, because a key can change it through the field.
    let weak = window.as_weak();
    window.on_key(move |text| {
        if let Some(window) = weak.upgrade() {
            keyboard::press(&text, |text| {
                let _ = window.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                let _ = window.window().dispatch_event(WindowEvent::KeyReleased { text });
            });
        }
    });
    let items = Rc::new(VecModel::default());
    window.set_cancel_text(format::text(&Store::new(&display.language), "cancel").into());
    window.set_items(ModelRc::from(items.clone()));
    let above = Rc::new(VecModel::default());
    window.set_above_items(ModelRc::from(above.clone()));
    let strip = Rc::new(VecModel::default());
    window.set_strip_items(ModelRc::from(strip.clone()));
    let detail_items = Rc::new(VecModel::default());
    window.set_details_items(ModelRc::from(detail_items.clone()));
    let detail_above = Rc::new(VecModel::default());
    window.set_details_above(ModelRc::from(detail_above.clone()));
    let sheet = Rc::new(VecModel::default());
    window.set_sheet_items(ModelRc::from(sheet.clone()));
    // Commands for the fields of a script stay here.
    let own: Rc<RefCell<Vec<Command>>> = Rc::default();
    let kept = own.clone();
    let send: Rc<dyn Fn(Command)> = Rc::new(move |command| match script_fields::catch(command) {
        Ok(command) => kept.borrow_mut().push(command),
        Err(command) => send(command),
    });
    let app = Rc::new(RefCell::new(App {
        window: window.as_weak(),
        send,
        own,
        store: Store::new(&display.language),
        dark,
        hide_header: display.hide_header,
        dashboard_path: display.dashboard.clone(),
        dashboard: Value::Null,
        wanted_view: display.view.clone(),
        trail: vec![],
        view: 0,
        items,
        above,
        strip,
        detail_items,
        actions: vec![],
        details: None,
        graph: None,
        media: None,
        picker: None,
        left_at: 0.0,
        grouping: None,
        detail_above,
        page: Page::Main,
        nested: false,
        dropped: vec![],
        question: None,
        menu: vec![],
        guarded: None,
        offline: Some("Connecting to Home Assistant …".into()),
        problem: None,
        choices: None,
        toast_timer: Timer::default(),
        wanted: vec![],
        feeds: vec![],
        occasion: None,
        occasion_editor: None,
        range: None,
        activity: None,
        sheet,
        saving: None,
        guests: HashSet::new(),
        editor: None,
        date: None,
        order: None,
        ticking: false,
        behind: (None, 0.0),
        beat: Timer::default(),
        loading: HashMap::new(),
        unconfirmed: HashMap::new(),
        step_timer: Timer::default(),
        door_timer: Timer::default(),
        first_tap: None,
        graph_tap: None,
        pinching: None,
        kept: HashMap::new(),
        tap_timer: Timer::default(),
    }));

    macro_rules! connect {
        ($event:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let app = app.clone();
            window.$event(move |$($arg),*| {
                let mut $app = app.borrow_mut();
                $body;
                $app.refresh();
            });
        }};
    }
    connect!(on_act, |app, index, part, hold| app.act(index as usize, part, hold));
    connect!(on_single_tap, |app| app.end_tap());
    connect!(on_control, |app, index, part| app.control(index as usize, part as usize));
    connect!(on_set_dial, |app, index, target, value| {
        app.store.probe = None;
        app.set_dial(index as usize, target, f64::from(value), false);
    });
    connect!(on_step_dial, |app, index, target, up| {
        app.store.probe = None;
        app.step_dial(index as usize, target, up);
    });
    connect!(on_probe, |app, index, x, y, share| app.probe(index as usize, x, y, share));
    connect!(on_pinch, |app, index, kind, x, y, scale| app.pinch(index as usize, kind, (x, y), scale));
    connect!(on_pan, |app, index, x, y| app.pan(index as usize, (x, y)));
    connect!(on_slide, |app, index, kind, x, width| app.slide(index as usize, kind, x, width));
    connect!(on_leave, |app| app.store.probe = None);
    connect!(on_select_view, |app, index| {
        app.remember();
        app.open_view(index as usize);
    });
    connect!(on_leave_view, |app| app.leave_view());
    connect!(on_resized, |app| ());
    connect!(on_close_details, |app| if !app.close_media() {
        app.store.probe = None;
        app.details = None;
        app.graph = None;
    });
    connect!(on_details_scrolled, |app, step| if let Some(browser) = &mut app.media {
        browser.step = step;
    } else if let Some(picker) = &mut app.picker {
        picker.step = step;
    });
    connect!(on_show_page, |app, page| if app.media.is_some() {
        app.browse(media_browser::Act::Back);
    } else if app.picker.is_some() {
        app.close_media();
    } else {
        app.store.probe = None;
        app.page = [Page::Main, Page::History, Page::Attributes].get(page as usize).copied().unwrap_or_default();
    });
    connect!(on_close_event, |app| (app.occasion, app.activity) = (None, None));
    connect!(on_grip, |app, index, kind, x, y| app.grip(index as usize, kind, (x, y)));
    connect!(on_open_more, |app| if let Some(id) = app.details.clone() {
        let menu = timer_presets::menu(&app.store, &id);
        app.press(usize::MAX, Press::More(menu));
    });
    connect!(on_task_typed, |app, part, text| if let Some(editor) = &mut app.editor {
        editor.typed(part, &text, now());
    });
    connect!(on_task_press, |app, button| app.edit(button));
    connect!(on_occasion_typed, |app, part, text| if let Some(editor) = &mut app.occasion_editor {
        editor.typed(part, &text);
    });
    connect!(on_occasion_press, |app, button, index| app.edit_occasion(button, index));
    connect!(on_pick, |app, button, index| app.pick(button, index as usize));
    connect!(on_edit_event, |app| if let Some(open) = app.occasion.take_if(|open| !open.waiting) {
        app.occasion_editor = Some(occasion_edit::Editor::change(&app.store, &open.event));
    });
    connect!(on_delete_event, |app| if let Some(open) = app.occasion.as_ref().filter(|open| !open.waiting) {
        app.range = Some(Question::delete(&open.event));
    });
    connect!(on_range_choose, |app, later| if let Some(question) = &mut app.range {
        question.later = later;
    });
    connect!(on_range_answer, |app, yes| if let Some(question) = app.range.take().filter(|_| yes) {
        app.confirm(&question);
    });
    connect!(on_typed, |app, index, text| if let Some(card) = app.actions.get(index as usize).and_then(|a| a.code.clone()) {
        // Without a text, everything is there again.
        let ended = &*card == media_browser::TEXT && text.is_empty();
        app.store.codes.insert(card, text.into());
        if ended {
            app.browse(media_browser::Act::Search);
        }
        // What is found begins at the top.
        if let Some(picker) = &mut app.picker {
            picker.step = 0;
            app.turn_details();
        }
    });
    connect!(on_typed_time, |app, id, text| if id.starts_with("timer.") {
        let store = &mut app.store;
        if let Some(timer) = store.entities.get(id.as_str()) {
            store.typed.set_duration(timer, &text);
        }
    } else if script_fields::typed(&mut app.store, &id, &text) {
    } else if let Some(part) = Part::read(&text) {
        app.set_time(&id, part);
    });
    connect!(on_entered, |app, id, text| if let Some(command) = app.store.get(&id).and_then(|e| value_row::set_text(e, &text)) {
        (app.send)(command);
    });
    connect!(on_toggle_details, |app, part| if let Some(entity) = app.details.as_deref().and_then(|id| app.store.get(id)) {
        let buttons = cards::switch_look(entity).buttons;
        if let Some(command) = action::switch_commands(&app.store, &entity.id, buttons).get(part as usize) {
            (app.send)(command.clone());
        }
    });
    connect!(on_answer, |app, yes| {
        let effect = app.question.take();
        if let (true, Some(effect)) = (yes, effect) {
            app.run(effect);
        }
    });
    connect!(on_choose, |app, index| {
        let chosen = app.menu.get(index as usize).cloned();
        app.menu.clear();
        if let Some((effect, question)) = chosen {
            app.ask(effect, question);
        }
    });
    connect!(on_enter_code, |app, code| {
        // An empty code closes the question.
        if let (Some(Command::CallService { domain, service, mut data, target }), false) = (app.guarded.take(), code.is_empty()) {
            data["code"] = code.as_str().into();
            (app.send)(Command::CallService { domain, service, data, target });
        }
    });
    app.borrow_mut().refresh();
    app
}

/// Update relative times such as "5 minutes ago".
pub fn start_clock(app: &Shared) -> Timer {
    let timer = Timer::default();
    let app = app.clone();
    let mut ticks = 0;
    let mut half_minute = 0;
    timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let mut app = app.borrow_mut();
        ticks += 1;
        // A clock changes at the full minute.
        let before = std::mem::replace(&mut half_minute, (now() / 30.0) as i64);
        if before != half_minute || app.shows_running_timer() {
            app.refresh();
        } else if ticks % 5 == 0 {
            // Cameras need new images more often than the rest changes.
            let wanted = app.wanted.clone();
            app.load_pictures(wanted, now());
        }
    });
    timer
}

impl App {
    /// Whether something on the screen changes every second.
    fn shows_running_timer(&self) -> bool {
        let timers = self.actions.iter().filter_map(|a| a.entity.as_deref()).filter(|id| id.starts_with("timer."));
        self.ticking || timers.filter_map(|id| self.store.get(id)).any(|e| e.state == "active")
    }

    /// Apply an event. The caller refreshes afterwards, once per batch.
    pub fn handle(&mut self, event: Event) {
        match event {
            Event::Connected => {
                self.offline = None;
                // What was on its way is lost, and failed images may work now.
                self.loading.clear();
                self.store.pictures.retain(|_, p| p.image.is_some());
            }
            Event::Image(request, result) => self.show_picture(request, result),
            Event::Disconnected(reason) => {
                // The answer will not arrive any more.
                self.refused(&reason);
                self.order = None;
                if self.media.as_mut().is_some_and(Browser::lost) {
                    self.close_media();
                }
                if let Some(grouping) = &mut self.grouping {
                    grouping.lost(&reason);
                }
                self.offline = Some(format!("Not connected, values may be outdated: {reason}"));
            }
            Event::AuthFailed(reason) => {
                self.offline = Some(format!("Login failed: {reason}. Check the access token and restart."));
            }
            Event::Config(config) => {
                if let Some(unit) = config["unit_system"]["temperature"].as_str() {
                    self.store.temperature_unit = unit.into();
                }
                let text = |key: &str| config[key].as_str().unwrap_or("").to_string();
                (self.store.currency, self.store.home_name) = (text("currency"), text("location_name"));
                self.store.imperial = config["unit_system"]["length"] == "mi";
                crate::zones::set_server(&text("time_zone"));
            }
            Event::Profile(profile) => {
                self.store.locale = self.store.locale.with_profile(&profile);
                crate::zones::set_profile(&profile);
                if let Some(window) = self.window.upgrade() {
                    show_digits(&window, &self.store);
                }
            }
            Event::Registry(result, ids) => self.store.set_registry(&result, &ids),
            Event::Areas(areas) => self.store.areas = Some(areas),
            Event::Targets(targets) => self.store.targets = targets,
            Event::User(id, admin) => (self.store.user, self.store.admin) = (id, admin),
            Event::Summaries(summaries) => self.store.summaries = summaries,
            Event::Zones(zones) => self.store.zones = zones,
            // The persons come first, and their names count.
            Event::People(people) => {
                for (id, name) in people {
                    self.store.people.entry(id).or_insert(name);
                }
            }
            Event::Links(more) => links::merge(&mut self.store.links, more),
            Event::Options(result) => {
                self.store.options = result
                    .as_object()
                    .into_iter()
                    .flatten()
                    // An entity that is not registered has no entry.
                    .filter(|(_, entry)| entry.is_object())
                    .map(|(id, entry)| (id.clone(), entry["options"].clone()))
                    .collect();
            }
            Event::Translations(result) => self.store.add_translations(&result),
            Event::ComponentIcons(icons) => self.store.add_component_icons(icons),
            Event::EntityIcons(icons) => self.store.entity_icons = icons,
            Event::Dashboard { url_path, mut config } => {
                if self.dashboard_path == url_path && self.dashboard["generated"] == true && config["generated"] == true {
                    // It was generated again and may have more views than before.
                    let list = self.dashboard["views"].as_array().and_then(|views| views.iter().find(|v| v["path"] == "dashboards"));
                    if let (Some(list), Some(views)) = (list, config["views"].as_array_mut()) {
                        views.push(list.clone());
                    }
                    if self.wanted_view.is_none() {
                        self.wanted_view = self.dashboard["views"][self.view]["path"].as_str().map(str::to_string);
                    }
                }
                let page = url_path.as_deref().is_none_or(|path| generate::PAGES.contains(&path));
                if self.choices.take().is_some() && !page {
                    self.explain_start(url_path.as_deref());
                }
                if self.dashboard_path != url_path {
                    // Without a name, a collection belongs to its dashboard.
                    self.store.selections.remove("");
                }
                if self.dashboard_path != url_path || self.dashboard != config {
                    self.kept.clear();
                }
                self.dashboard_path = url_path;
                self.problem = None;
                self.dashboard = config;
                if let Some(wanted) = self.wanted_view.take() {
                    self.view = self.find_view(&wanted).unwrap_or(0);
                } else if self.view == 0 {
                    let user = self.store.user.as_deref();
                    let first = self.dashboard["views"].as_array().and_then(|views| views.iter().position(|v| condition::has_tab(v, user)));
                    self.view = first.unwrap_or(0);
                }
                let views = self.dashboard["views"].as_array().map_or(0, Vec::len);
                self.view = self.view.min(views.saturating_sub(1));
            }
            Event::DashboardError { url_path, reason } => {
                self.dashboard_path = url_path;
                self.view = 0;
                self.problem = Some(reason.unwrap_or_else(|| format::text(&self.store, "not_saved").into()));
                self.dashboard = self.chooser();
            }
            Event::Dashboards(list) => {
                // A dashboard may have been opened in the meantime.
                if self.problem.is_some() {
                    if list.is_empty() {
                        self.problem = Some(format::text(&self.store, "no_dashboards").into());
                    }
                    self.choices = Some(list);
                    self.dashboard = self.chooser();
                } else if self.dashboard["generated"] == true && self.dashboard_path.is_none() {
                    // The overview stands for a dashboard that is not saved, but others can be.
                    self.choices = Some(list);
                    let list = self.chooser().pointer_mut("/views/0").map(Value::take);
                    if let Some(views) = self.dashboard["views"].as_array_mut() {
                        views.retain(|view| view["path"] != "dashboards");
                        views.extend(list);
                    }
                }
            }
            Event::StatesReset => {
                self.store.entities.clear();
                self.store.registry.clear();
                self.store.forecasts.clear();
                self.store.history.clear();
                self.store.templates.clear();
                self.store.conditions.clear();
                self.store.tasks.clear();
                self.store.logbook.clear();
                self.store.targets = Default::default();
                self.store.areas = None;
                self.store.summaries = Default::default();
                (self.store.repairs, self.store.discovered) = (None, None);
                self.store.timers.clear();
                self.store.links.clear();
                self.store.zones.clear();
                // The connection is new or has dropped them.
                self.feeds.clear();
                self.store.energy.clear();
                self.unconfirmed.clear();
            }
            Event::Feed(feed, _) if self.dropped.contains(&feed) => {}
            Event::Feed(feed @ Feed::Members { .. }, event) => {
                let ids = event["a"].as_object().into_iter().flatten().map(|(id, _)| id);
                self.guests.extend(ids.filter(|id| !self.store.entities.contains_key(*id)).cloned());
                self.store.apply_feed(feed, &event, now());
            }
            Event::Feed(feed, event) => self.store.apply_feed(feed, &event, now()),
            Event::States(event) => {
                // The dashboard has them itself now.
                for id in event["a"].as_object().into_iter().flatten().map(|(id, _)| id) {
                    self.guests.remove(id);
                }
                self.store.apply_states(&event);
            }
            Event::CallFailed(error) => {
                for (id, (entity, _)) in self.unconfirmed.drain() {
                    self.store.entities.insert(id, entity);
                }
                self.toast(&error, 4);
            }
            Event::Answer { ticket, result } => {
                if let Some(commands) = self.activity.as_mut().and_then(|a| a.answer(&self.store, ticket, &result)) {
                    commands.into_iter().for_each(|c| (self.send)(c));
                    return;
                }
                if let Some((_, id, before)) = self.saving.take_if(|s| s.0 == ticket) {
                    self.saved(id, before, result);
                    return;
                }
                if let Some(grouping) = &mut self.grouping {
                    let next = grouping.answer(ticket, result);
                    self.regroup(next);
                } else if let Some(browser) = &mut self.media
                    && let Err((message, ended)) = browser.answer(&self.store, ticket, result)
                {
                    if ended {
                        self.close_media();
                    }
                    self.toast(&message, 6);
                }
            }
            Event::Change { moves: None, result: Ok(()) } => {
                self.editor.take_if(|e| e.is_waiting());
                self.occasion_editor.take_if(|e| e.is_waiting());
                self.occasion.take_if(|open| open.waiting);
            }
            Event::Change { moves: None, result: Err(error) } => {
                if !self.refused(&error) {
                    self.toast(&error, 4);
                }
            }
            Event::Change { moves: Some(entity), result } => {
                let before = self.order.take_if(|(id, _)| *id == entity);
                if let Err(error) = result {
                    if let Some((_, tasks)) = before {
                        self.store.tasks.insert(entity, tasks);
                    }
                    self.toast(&error, 4);
                }
            }
        }
    }

    /// The names on a to-do list, in their order.
    pub fn tasks(&self, entity: &str) -> Vec<String> {
        self.store.tasks.get(entity).into_iter().flatten().map(|t| t.name.clone()).collect()
    }

    /// Shows an error in the window that waits for an answer, if there is one.
    fn refused(&mut self, error: &str) -> bool {
        if let Some(editor) = self.editor.as_mut().filter(|e| e.is_waiting()) {
            editor.failed(error);
        } else if let Some(editor) = self.occasion_editor.as_mut().filter(|e| e.is_waiting()) {
            editor.failed(error);
        } else if let Some(open) = self.occasion.as_mut().filter(|open| open.waiting) {
            (open.waiting, open.error) = (false, error.into());
        } else {
            return false;
        }
        true
    }

    /// A button of the calendar in one of the windows.
    fn pick(&mut self, button: PickerButton, index: usize) {
        if let Some((id, picker)) = &mut self.date {
            let command = match picker.press(&self.store, button, index, calendar::today(now())) {
                Pick::Stay => return,
                Pick::Cancel | Pick::Clear => None,
                Pick::Day(day) => self.store.get(id).map(|entity| set_day(entity, day)),
            };
            self.date = None;
            if let Some(command) = command {
                (self.send)(command);
            }
        } else if let Some(editor) = &mut self.occasion_editor {
            editor.pick(&self.store, button, index, now());
        } else if let Some(editor) = &mut self.editor {
            editor.pick(&self.store, button, index, now());
        }
    }

    /// A button of the window to change an event.
    fn edit_occasion(&mut self, button: OccasionButton, index: i32) {
        let Some(editor) = &mut self.occasion_editor else { return };
        match editor.press(&self.store, button, index, now()) {
            occasion_edit::Step::Stay => {}
            occasion_edit::Step::Close => self.occasion_editor = None,
            occasion_edit::Step::Send(command) => {
                editor.wait();
                (self.send)(command);
            }
            occasion_edit::Step::Ask(question) => self.range = Some(question),
        }
    }

    /// Deletes or saves an event after the question about it.
    fn confirm(&mut self, question: &Question) {
        let command = match &self.occasion_editor {
            Some(editor) if !question.delete => editor.save(&self.store, question.later),
            _ => question.command(),
        };
        if let Some(editor) = &mut self.occasion_editor {
            editor.wait();
        } else if let Some(open) = &mut self.occasion {
            (open.waiting, open.error) = (true, String::new());
        }
        (self.send)(command);
    }

    /// A button of the window to change a task.
    fn edit(&mut self, button: TaskButton) {
        let Some(editor) = &mut self.editor else { return };
        match editor.press(&self.store, button, now()) {
            Step::Stay => {}
            Step::Close => self.editor = None,
            Step::Send(command) => self.run(Effect::Send(command)),
            Step::Ask(effect, question) => self.ask(effect, Some(question)),
        }
    }

    /// Home Assistant has kept the presets of a timer, or not.
    fn saved(&mut self, id: String, before: Value, result: Result<Value, (String, String)>) {
        let options = match result {
            Ok(answer) => answer["entity_entry"]["options"].clone(),
            Err((_, message)) => {
                self.toast(&message, 6);
                before
            }
        };
        if options.is_object() {
            self.store.options.insert(id, options);
        }
    }

    fn change_presets(&mut self, id: String, change: Change) {
        self.store.typed.carried = None;
        match change {
            Change::Edit(on) => self.store.typed.presets = on,
            Change::Open(index) => {
                let seconds = index.and_then(|i| timer_presets::presets(&self.store, &id).get(i).copied()).unwrap_or(0);
                self.store.typed.fields = script_fields::with_duration(seconds);
                (self.page, self.nested) = (Page::Preset(index), true);
            }
            Change::Save(presets) => {
                let (before, ticket, command) = timer_presets::save(&mut self.store, &id, presets);
                self.saving = Some((ticket, id, before));
                self.page = Page::Main;
                (self.send)(command);
            }
        }
    }

    /// Moves a task of a to-do list, or a preset of a timer.
    fn grip(&mut self, index: usize, kind: GripMove, (x, y): (f32, f32)) {
        if let Some(pills) = self.actions.get(index).and_then(|a| a.pills.clone()) {
            let x = if self.store.locale.right_to_left { pills.width - x } else { x };
            match pills.moved(&mut self.store.typed.carried, kind, (x, y)) {
                None => {}
                Some(Done::Tapped(index)) => self.change_presets(pills.entity.clone(), Change::Open(Some(index))),
                Some(Done::Moved(presets)) => self.change_presets(pills.entity.clone(), Change::Save(presets)),
                Some(Done::Deleted(index)) => {
                    let mut presets = timer_presets::presets(&self.store, &pills.entity);
                    presets.remove(index);
                    self.ask(Effect::Presets(pills.entity.clone(), Change::Save(presets)), Some(timer_presets::question(&self.store)));
                }
            }
            return;
        }
        let Some(grip) = self.actions.get(index).and_then(|a| a.grip.clone()) else { return };
        let Some((id, above)) = grip.moved(&mut self.store.drag, kind, y) else { return };
        let mut message = json!({"type": "todo/item/move", "entity_id": grip.entity, "uid": id});
        if let Some(above) = &above {
            message["previous_uid"] = above.as_str().into();
        }
        // Shown at once. Home Assistant sends the new order later.
        if let Some(tasks) = self.store.tasks.get_mut(&grip.entity) {
            if self.order.is_none() {
                self.order = Some((grip.entity.clone(), tasks.clone()));
            }
            todo_card::reorder(tasks, &id, above.as_deref());
        }
        (self.send)(Command::Change { message, moves: Some(grip.entity.clone()) });
    }

    /// A view with one button for every dashboard that can be shown.
    fn chooser(&self) -> Value {
        let Some(choices) = self.choices.as_ref().filter(|c| !c.is_empty()) else {
            return Value::Null;
        };
        let title = format::text(&self.store, "choose_dashboard");
        let mut cards = vec![];
        if self.hide_header {
            cards.push(json!({"type": "heading", "heading": title}));
        }
        cards.extend(choices.iter().map(|dashboard| {
            let path = dashboard["url_path"].as_str().unwrap_or("lovelace");
            let fallback = if path == "lovelace" { format::text(&self.store, "overview") } else { path };
            json!({
                "type": "button",
                "name": dashboard["title"].as_str().unwrap_or(fallback),
                "icon": dashboard["icon"].as_str().unwrap_or("mdi:view-dashboard"),
                "tap_action": {"action": "navigate", "navigation_path": format!("/{path}")},
                "hold_action": {"action": "none"},
                "grid_options": {"rows": 3},
            })
        }));
        json!({"views": [{"title": title, "path": "dashboards", "icon": "mdi:view-dashboard", "sections": [{"column_span": 2, "cards": cards}]}]})
    }

    /// The choice is not saved, so tell how to make it permanent.
    fn explain_start(&mut self, path: Option<&str>) {
        let hint = format::text(&self.store, "open_at_start");
        self.toast(&format!("{hint} dashboard = \"{}\"", path.unwrap_or("lovelace")), 12);
    }

    /// Keeps the open view for the way back.
    fn remember(&mut self) {
        let path = format!("/{}/{}", self.dashboard_path.as_deref().unwrap_or("lovelace"), self.view);
        if self.trail.last() != Some(&path) {
            self.trail.push(path);
        }
        if self.trail.len() > 50 {
            self.trail.remove(0);
        }
    }

    /// Opens the view that was open before.
    fn go_back(&mut self) -> bool {
        let path = self.trail.pop();
        if let Some(path) = &path {
            self.navigate(path);
        }
        path.is_some()
    }

    fn is_sub_view(&self) -> bool {
        self.dashboard["views"][self.view]["subview"] == true
    }

    /// Whether an arrow leads back. The page for energy has several views, but there is no menu to leave it.
    fn leads_back(&self) -> bool {
        self.is_sub_view() || self.on_energy_page() && self.trail.iter().any(|path| !path.starts_with(ENERGY))
    }

    fn on_energy_page(&self) -> bool {
        self.dashboard_path.as_deref() == Some("energy")
    }

    /// From a view that belongs to another one. It may have been the first one that was open.
    fn leave_view(&mut self) {
        if self.on_energy_page() {
            let last = self.trail.iter().rposition(|path| !path.starts_with(ENERGY));
            self.trail.truncate(last.map_or(0, |index| index + 1));
        }
        if let Some(path) = self.dashboard["views"][self.view]["back_path"].as_str().map(str::to_string) {
            self.navigate(&path);
        } else if !self.go_back() {
            let first = cards::tabs(&self.dashboard, self.store.user.as_deref()).first().map(|tab| tab.0);
            match first {
                Some(index) => self.open_view(index),
                None => self.navigate("/lovelace"),
            }
        }
    }

    fn find_view(&self, wanted: &str) -> Option<usize> {
        let views = self.dashboard["views"].as_array()?;
        views
            .iter()
            .position(|v| v["path"] == wanted)
            .or_else(|| wanted.parse().ok().filter(|i| *i < views.len()))
    }

    fn open_view(&mut self, index: usize) {
        self.menu.clear();
        self.store.codes.clear();
        self.store.picker = None;
        self.store.probe = None;
        // As in the original, a view stays as it was left.
        self.kept.insert(self.view, (std::mem::take(&mut self.store.zooms), std::mem::take(&mut self.store.roams)));
        (self.store.zooms, self.store.roams) = self.kept.remove(&index).unwrap_or_default();
        self.store.side = false;
        self.store.reordering.clear();
        self.store.drag = None;
        self.view = index;
        if let Some(window) = self.window.upgrade() {
            window.set_scroll_y(0.0);
        }
    }

    /// Closes the window for media, if it is open.
    fn close_media(&mut self) -> bool {
        self.store.codes.remove(media_browser::TEXT);
        self.turn_details();
        let closed = self.media.take().is_some() | self.grouping.take().is_some() | self.picker.take().is_some();
        if let (true, Some(window)) = (closed, self.window.upgrade()) {
            window.set_details_from(std::mem::take(&mut self.left_at));
        }
        closed
    }

    /// Remembers where the window with the details is, for when it comes back.
    fn leave_details(&mut self) {
        self.close_media();
        if let Some(window) = self.window.upgrade().filter(|_| self.details.is_some()) {
            self.left_at = window.get_details_y();
        }
    }

    fn pick_entry(&mut self, act: picker::Act) {
        match act {
            picker::Act::Open(picker) => {
                self.leave_details();
                self.picker = Some(picker);
            }
            picker::Act::Section(section) => {
                if let Some(picker) = &mut self.picker {
                    picker.turn(section);
                    self.turn_details();
                }
            }
            picker::Act::Take(command) => {
                (self.send)(command);
                self.close_media();
            }
        }
    }

    /// The window with the details shows something else, from its beginning.
    fn turn_details(&self) {
        if let Some(window) = self.window.upgrade() {
            window.set_details_from(0.0);
            window.set_details_turn(window.get_details_turn().wrapping_add(1));
        }
    }

    fn browse(&mut self, act: media_browser::Act) {
        use media_browser::Act;
        if let Act::Start(entity, pick) = act {
            self.leave_details();
            let (browser, command) = Browser::start(entity, pick);
            self.media = Some(browser);
            return (self.send)(command);
        }
        let Some(browser) = &mut self.media else { return };
        let leaves = matches!(&act, Act::Back | Act::Open(_));
        let text = self.store.codes.get(media_browser::TEXT).cloned().unwrap_or_default();
        let (command, turned) = browser.act(act, &text);
        let ends = command.as_ref().is_some_and(|c| browser.chooses(c));
        if turned {
            if leaves {
                self.store.codes.remove(media_browser::TEXT);
            }
            self.turn_details();
        }
        if let Some(command) = command {
            (self.send)(command);
            if ends {
                self.close_media();
            }
        }
    }

    fn regroup(&mut self, next: Next) {
        match next {
            Next::Stay => {}
            Next::Send(commands) => commands.into_iter().for_each(|c| (self.send)(c)),
            Next::Close => _ = self.close_media(),
        }
    }

    fn toast(&mut self, message: &str, seconds: u64) {
        let Some(window) = self.window.upgrade() else { return };
        window.set_toast(message.into());
        let window = window.as_weak();
        self.toast_timer.start(TimerMode::SingleShot, Duration::from_secs(seconds), move || {
            if let Some(window) = window.upgrade() {
                window.set_toast("".into());
            }
        });
    }

    /// `share` is where a graph was tapped, as a part of its width.
    fn probe(&mut self, index: usize, x: f32, y: f32, share: f32) {
        if share >= 0.0 {
            let within = |area: &crate::grid::Rect| (area.x..area.x + area.w).contains(&x) && (area.y..area.y + area.h).contains(&y);
            let spot = self.actions.get(index).and_then(|a| a.spots.iter().rev().find(|s| within(&s.0)));
            if let Some((_, press)) = spot {
                let press = press.clone();
                (self.store.probe, self.graph_tap) = (None, None);
                return self.press(index, press);
            }
            if self.zooms(index, share) {
                return;
            }
        }
        if let Some(Press::Probe(chart)) = self.actions.get(index).and_then(|a| a.press.clone()) {
            self.store.probe = Some(Probe { chart, x, y });
        }
    }

    /// The graph that an item can zoom.
    fn zoomed(&self, index: usize) -> Option<Rc<str>> {
        self.actions.get(index)?.presses.iter().find_map(|p| if let Press::Zoom(chart) = p { Some(chart.clone()) } else { None })
    }

    /// The drawing that an item can enlarge.
    fn roamed(&self, index: usize) -> Option<Rc<str>> {
        self.actions.get(index)?.presses.iter().find_map(|p| if let Press::Roam(chart) = p { Some(chart.clone()) } else { None })
    }

    /// Moves an enlarged drawing by a part of its size.
    fn pan(&mut self, index: usize, by: (f32, f32)) {
        self.store.probe = None;
        if let Some(roam) = self.roamed(index).and_then(|chart| self.store.roams.get_mut(&chart)) {
            roam.shift(by);
        }
    }

    /// A tap on a graph or on its slider. The second one zooms it, or shows all of it again.
    fn zooms(&mut self, index: usize, share: f32) -> bool {
        let before = self.graph_tap.take();
        let Some(chart) = self.zoomed(index).or_else(|| self.roamed(index)) else { return false };
        if before.is_none_or(|(tapped, at)| tapped != chart || at.elapsed() >= DOUBLE_GRAPH_TAP) {
            self.graph_tap = Some((chart, Instant::now()));
            return false;
        }
        self.store.probe = None;
        if self.roamed(index).is_some() {
            if self.store.roams.remove(&chart).is_none() {
                self.store.roams.insert(chart, Roam::double());
            }
        } else if self.store.zooms.remove(&chart).is_none() {
            self.store.zooms.insert(chart, Zoom::around(share));
        }
        true
    }

    /// Two fingers on a graph, with their middle as a part of its size.
    fn pinch(&mut self, index: usize, kind: GripMove, share: (f32, f32), scale: f32) {
        if kind == GripMove::Start {
            (self.store.probe, self.graph_tap) = (None, None);
            self.pinching = Some(Pinch::start());
        }
        // Only a Mac tells about gestures on a trackpad, and it has no touchscreen.
        let by = self.pinching.as_mut().map_or(1.0, |pinch| pinch.step(scale, cfg!(target_os = "macos")));
        if matches!(kind, GripMove::End | GripMove::Cancel) {
            self.pinching = None;
            if let Some(chart) = self.roamed(index) {
                self.store.roams.retain(|key, roam| *key != chart || !roam.is_over());
                self.store.roams.get_mut(&chart).into_iter().for_each(|roam| roam.above = true);
            }
            return;
        }
        if let Some(chart) = self.roamed(index) {
            return self.store.roams.entry(chart).or_insert_with(Roam::all).stretch(share, by);
        }
        let Some(chart) = self.zoomed(index) else { return };
        let mut zoom = self.store.zooms.remove(&chart).unwrap_or_else(Zoom::all);
        zoom.stretch(share.0, by);
        if !zoom.is_over() {
            self.store.zooms.insert(chart, zoom);
        }
    }

    fn slide(&mut self, index: usize, kind: GripMove, x: f32, width: f32) {
        self.store.probe = None;
        let Some(chart) = self.zoomed(index) else { return };
        let Some(zoom) = self.store.zooms.get_mut(&chart) else { return };
        let mut tapped = false;
        match kind {
            GripMove::Start => zoom.grab(x, width),
            GripMove::Move => zoom.pull(x, width),
            GripMove::End => tapped = zoom.release(x),
            GripMove::Cancel => _ = zoom.release(x),
        }
        if tapped && self.zooms(index, 0.5) {
            return;
        }
        if self.store.zooms.get(&chart).is_some_and(Zoom::is_over) {
            self.store.zooms.remove(&chart);
        }
    }

    fn act(&mut self, index: usize, part: i32, hold: bool) {
        self.store.probe = None;
        let Some(actions) = self.actions.get(index) else { return };
        let action = match (part, hold) {
            (0, false) => &actions.tap,
            (0, true) => &actions.hold,
            (_, false) => &actions.icon_tap,
            (_, true) => &actions.icon_hold,
        };
        let double = if part == 0 { &actions.double } else { &actions.icon_double };
        let entity = actions.entity.clone();
        if hold || !cards::is_action(double) {
            let action = action.clone();
            return self.perform(entity.as_deref(), &action);
        }
        if self.first_tap.take_if(|tap| (tap.index, tap.part) == (index, part)).is_some() {
            self.tap_timer.stop();
            let action = double.clone();
            return self.perform(entity.as_deref(), &action);
        }
        let tap = FirstTap { index, part, entity, action: action.clone() };
        // A tap on something else is not the second one.
        self.end_tap();
        self.first_tap = Some(tap);
        let window = self.window.clone();
        self.tap_timer.start(TimerMode::SingleShot, DOUBLE_TAP, move || {
            if let Some(window) = window.upgrade() {
                window.invoke_single_tap();
            }
        });
    }

    fn end_tap(&mut self) {
        if let Some(tap) = self.first_tap.take() {
            self.perform(tap.entity.as_deref(), &tap.action);
        }
    }

    fn perform(&mut self, entity: Option<&str>, action: &Value) {
        let effect = action::effect(&self.store, entity, action);
        self.ask(effect, action::confirmation(&self.store, action));
    }

    fn ask(&mut self, effect: Effect, question: Option<String>) {
        match question {
            Some(question) if effect != Effect::None => {
                self.question = Some(effect);
                if let Some(window) = self.window.upgrade() {
                    window.set_question(question.into());
                }
            }
            _ => self.run(effect),
        }
    }

    fn control(&mut self, index: usize, part: usize) {
        self.store.probe = None;
        let Some(actions) = self.actions.get(index) else { return };
        if let Some(press) = actions.press.clone().or_else(|| actions.presses.get(part).cloned()) {
            self.press(index, press);
        } else if let Some(command) = actions.controls.get(part) {
            (self.send)(command.clone());
        }
    }

    fn set_time(&self, id: &str, part: Part) {
        if let Some(command) = self.store.get(id).and_then(|entity| date_row::set_part(&self.store, entity, part, now())) {
            (self.send)(command);
        }
    }

    /// Remembers the place of an item on the page, for what opens beside it.
    fn anchor(&self, window: &MainWindow, index: usize) {
        // In the window with the details, the page itself knows where it was touched.
        let inside = index as i32 >= window.get_details_start();
        window.set_menu_inside(inside);
        if inside {
            return;
        }
        let above = || self.above.row_data(index - self.items.row_count());
        let Some(item) = self.items.row_data(index).or_else(above) else { return };
        window.set_menu_x(item.x);
        window.set_menu_y(if item.pinned { item.y - window.get_scroll_y() } else { item.y });
        window.set_menu_w(item.w);
        window.set_menu_h(item.h);
    }

    /// Opens a menu below the item, or a small one next to it.
    fn choose(&mut self, window: &MainWindow, index: usize, choices: Vec<features::Choice>, small: bool) {
        let entries: Vec<MenuEntry> = choices
            .iter()
            .map(|c| MenuEntry { label: c.label.as_str().into(), icon: c.icon.as_str().into(), selected: c.selected, danger: false })
            .collect();
        window.set_menu(ModelRc::new(VecModel::from(entries)));
        self.anchor(window, index);
        window.set_menu_small(small);
        // In the small one, what is selected stays as it is.
        let effect = |c: features::Choice| if small && c.selected { Effect::None } else { Effect::Send(c.command) };
        self.menu = choices.into_iter().map(|c| (effect(c), None)).collect();
    }

    fn press(&mut self, index: usize, press: Press) {
        let Some(window) = self.window.upgrade() else { return };
        match press {
            Press::Call(command) => (self.send)(command),
            Press::Nothing | Press::Probe(_) => {}
            Press::Media(act) => self.browse(act),
            Press::Group(act) => {
                if let Some(grouping) = &mut self.grouping {
                    let next = grouping.act(act);
                    self.regroup(next);
                }
            }
            Press::Zoom(chart) => _ = self.store.zooms.remove(&chart),
            Press::Roam(chart) => _ = self.store.roams.remove(&chart),
            Press::Hide { chart, id } => chart_touch::toggle(self.store.hidden.entry(chart).or_default(), &id),
            Press::Solo { chart, id, all } => chart_touch::solo(self.store.hidden.entry(chart).or_default(), &id, &all),
            Press::Side(side) => {
                self.store.side = side;
                window.set_scroll_y(0.0);
            }
            Press::Menu(choices) => self.choose(&window, index, choices, false),
            Press::Pick(choices) => self.choose(&window, index, choices, true),
            Press::More(entries) => {
                let lines: Vec<MenuEntry> = entries
                    .iter()
                    .map(|e| MenuEntry { label: e.label.as_str().into(), icon: e.icon.as_str().into(), selected: false, danger: e.danger })
                    .collect();
                window.set_menu(ModelRc::new(VecModel::from(lines)));
                window.set_menu_small(true);
                self.menu = entries.into_iter().map(|e| (e.effect, e.question)).collect();
            }
            Press::Task(task, entity) => self.editor = Some(Editor::change(&self.store, &entity, &task)),
            Press::Add { card, entity, asks } => {
                let text = self.store.codes.remove(&card).unwrap_or_default();
                if asks && !text.trim().is_empty() {
                    self.editor = Some(Editor::add(&entity, text.trim()));
                } else if !text.trim().is_empty() {
                    (self.send)(features::call(&entity, "add_item", json!({"item": text.trim()})));
                }
            }
            Press::Run { script, strict, given, command } => {
                if script_fields::asks(&self.store, &script, strict, &given) {
                    self.store.given = Some(given);
                    self.press(index, Press::Details(script));
                } else {
                    (self.send)(command);
                }
            }
            Press::Presets(id, change) => self.change_presets(id, change),
            Press::Choose(act) => self.pick_entry(act),
            Press::Details(entity) => {
                (self.graph, self.activity) = (None, None);
                self.open_details(entity);
            }
            Press::Graph(card) => {
                self.store.probe = None;
                (self.details, self.graph) = (None, serde_json::from_str(&card).ok());
            }
            Press::Digit { card, digit: Some(digit) } => self.store.codes.entry(card).or_default().push(digit),
            Press::Digit { card, digit: None } => {
                self.store.codes.remove(&card);
            }
            Press::Arm { card, mut command } => {
                if let (Some(code), Command::CallService { data, .. }) = (self.store.codes.remove(&card), &mut command)
                    && !code.is_empty()
                {
                    data["code"] = code.into();
                }
                (self.send)(command);
            }
            Press::Calendar { card, turn } => {
                let start = || Shown::start(&serde_json::from_str(&card).unwrap_or_default());
                let today = calendar::today(now());
                self.store.shown.entry(card.clone()).or_insert_with(start).turn(turn, today);
            }
            Press::Act(action) => self.perform(None, &action),
            Press::NewTimer(list) => {
                self.nested = self.details.is_some();
                self.graph = None;
                self.open_details(list);
                self.page = Page::NewTimer;
            }
            Press::Done(command) => {
                command.into_iter().for_each(|c| (self.send)(c));
                self.page = Page::Main;
                if !self.nested {
                    self.details = None;
                }
            }
            Press::Note(text) => self.toast(text, 10),
            Press::Tell(text) => self.toast(&text, 10),
            Press::Backup(on) => self.store.typed.backup = Some(on),
            Press::Energy { key, turn } => self.select_energy(key, turn),
            Press::Occasion(event, color) => self.occasion = Some(OpenOccasion { event, color, waiting: false, error: String::new() }),
            Press::Date(id) => {
                self.anchor(&window, index);
                let day = self.store.get(&id).and_then(day_of);
                self.date = Some((id, DayPicker::open(day, calendar::today(now()), NaiveDate::from_ymd_opt(1970, 1, 1), false)));
            }
            Press::Time(id) => self.set_time(&id, Part::Half),
            Press::NewOccasion(calendar, day) => {
                self.occasion_editor = Some(occasion_edit::Editor::add(&self.store, &calendar, day, now()));
            }
            Press::Activity(_, entry) => {
                let (trace, commands) = Trace::start(&self.store, entry);
                self.activity = Some(trace);
                commands.into_iter().for_each(|c| (self.send)(c));
            }
            Press::Expand(entity) => {
                if !self.store.expanded.remove(&entity) {
                    self.store.expanded.insert(entity);
                }
            }
            Press::Control { entity, control } => {
                self.store.controls.insert(entity, control);
            }
            Press::Step { target, up } => self.step_dial(index, target, up),
            Press::Code { title, numeric, command } => {
                window.set_code_title(title.into());
                window.set_code_numeric(numeric);
                self.guarded = Some(command);
            }
            Press::Twice { entity, then } => {
                let now = now();
                let asked = self.store.doors.get(&entity).is_some_and(|(done, until)| !done && *until > now);
                let seconds = if asked { 2 } else { 5 };
                self.store.doors.insert(entity, (asked, now + f64::from(seconds)));
                // The text changes back by itself.
                let weak = self.window.clone();
                self.door_timer.start(TimerMode::SingleShot, Duration::from_millis(u64::from(seconds as u32) * 1000 + 50), move || {
                    if let Some(window) = weak.upgrade() {
                        window.invoke_resized();
                    }
                });
                if asked {
                    self.press(index, *then);
                }
            }
        }
    }

    /// `target` is 1 for a single value, 2 for the low and 3 for the high end.
    fn step_dial(&mut self, index: usize, target: i32, up: bool) {
        let Some(spec) = self.actions.get(index).and_then(|a| a.dial.clone()) else { return };
        let Some(entity) = self.store.get(&spec.entity) else { return };
        let fallback = if target == 3 { spec.max } else { spec.min };
        let value = spec.field.read(entity, target).unwrap_or(fallback) + if up { spec.step } else { -spec.step };
        // Temperatures wait for more taps, because some devices are slow.
        self.set_dial(index, target, value, spec.field == Field::Temperature);
    }

    fn set_dial(&mut self, index: usize, target: i32, value: f64, later: bool) {
        let Some(spec) = self.actions.get(index).and_then(|a| a.dial.clone()) else { return };
        let Some(entity) = self.store.entities.get_mut(&spec.entity) else { return };
        // The window calculates with less precision; remove the error.
        let base = if spec.field == Field::Number { spec.min } else { 0.0 };
        let value = ((base + ((value - base) / spec.step).round() * spec.step) * 1e6).round() / 1e6;
        let value = value.clamp(spec.min, spec.max);
        if matches!(spec.field, Field::Percentage | Field::Number) && spec.field.read(entity, 1) == Some(value) {
            return;
        }
        let before = entity.clone();
        let (service, mut data) = spec.field.write(entity, &spec, target, value);
        data["entity_id"] = spec.entity.as_str().into();
        let domain = domain(&spec.entity).to_string();
        let first = self.unconfirmed.remove(&spec.entity).map_or(before, |u| u.0);
        self.unconfirmed.insert(spec.entity.clone(), (first, now()));
        let command = Command::CallService { domain, service: service.into(), data, target: None };
        self.step_timer.stop();
        if later {
            let send = self.send.clone();
            self.step_timer.start(TimerMode::SingleShot, Duration::from_secs(1), move || send(command.clone()));
        } else {
            (self.send)(command);
        }
    }

    /// Shows the next picture of a camera without building the page again.
    /// Hands back what needs more than that.
    pub fn show_frame(&mut self, event: Event) -> Option<Event> {
        let Event::Image(request, Ok(pixels)) = event else { return Some(event) };
        let known = self.store.pictures.get(&request.key).filter(|p| p.live && p.request == request).and_then(|p| p.image.clone());
        let Some(old) = known.filter(|_| pixels.live && !self.store.is_filtered(&request.key)) else { return Some(Event::Image(request, Ok(pixels))) };
        let key = request.key.clone();
        self.show_picture(request, Ok(pixels));
        let picture = self.store.pictures.get(&key)?;
        let new = picture.image.clone()?;
        let same = new.size() == old.size();
        let mut found = false;
        for model in [&self.items, &self.above, &self.strip, &self.detail_items, &self.detail_above] {
            for index in 0..model.row_count() {
                if let Some(item) = model.row_data(index).filter(|item| item.picture == old) {
                    model.set_row_data(index, Item { picture: new.clone(), ..item });
                    found = true;
                }
            }
        }
        if !found || !same {
            self.refresh();
        }
        None
    }

    fn show_picture(&mut self, request: Request, result: Result<Pixels, String>) {
        self.loading.remove(&request.key);
        let natural = result.as_ref().map_or(0, |pixels| pixels.natural);
        let colors = result.as_ref().ok().and_then(|pixels| pixels.colors);
        let live = result.as_ref().is_ok_and(|pixels| pixels.live);
        let page = result.as_ref().is_err_and(|error| error == streams::PAGE);
        let place = result.as_ref().map_or_else(|_| Place::default(), |pixels| pixels.place);
        if result.is_err() && request.source.starts_with(CAMERA_STREAM) {
            self.store.stills.insert(request.key.clone(), now() + STILLS);
        }
        let image = result.ok().map(|pixels| pixels.buffer.into_image());
        // An entity keeps its last image if a newer one cannot be loaded.
        let image = image.or_else(|| self.store.pictures.get(&request.key).filter(|_| request.source.starts_with("/api/"))?.image.clone());
        let key = request.key.clone();
        self.store.pictures.insert(key.clone(), Picture { request, image, natural, colors, place, at: now(), live, page });
        if live && let Some(next) = self.wanted.iter().find(|w| w.key == key).cloned() {
            // The stream answers when it is time for another one.
            self.loading.insert(key, next.clone());
            (self.send)(Command::LoadImage(next));
        }
    }

    /// Ask for images that are missing, outdated or of the wrong size.
    fn load_pictures(&mut self, wanted: Vec<Request>, now: f64) {
        for request in wanted {
            let known = self.store.pictures.get(&request.key).is_some_and(|p| {
                let near = f64::from(p.request.width) / f64::from(request.width);
                p.request.source == request.source
                    && p.request.fit == request.fit
                    && (p.request.colors || !request.colors)
                    && (p.image.is_none() || (0.95..1.5).contains(&near))
                    && match (p.image.is_some(), request.every) {
                        _ if p.page => true,
                        (true, _) if p.live => now - p.at < 2.0,
                        (true, 0) => true,
                        (false, 0) => now - p.at < 60.0,
                        (_, every) => now - p.at < f64::from(every) - 0.5,
                    }
            });
            if !known && !self.loading.contains_key(&request.key) {
                self.loading.insert(request.key.clone(), request.clone());
                (self.send)(Command::LoadImage(request));
            }
        }
    }

    /// Drop values that Home Assistant has not confirmed in time.
    fn check_unconfirmed(&mut self, now: f64) {
        let store = &mut self.store;
        self.unconfirmed.retain(|id, (before, at)| {
            let confirmed = store.get(id).is_none_or(|e| e.last_updated != before.last_updated);
            if !confirmed && now - *at > 10.0 {
                store.entities.insert(id.clone(), before.clone());
                return false;
            }
            !confirmed
        });
    }

    fn run(&mut self, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::MoreInfo(entity) => self.open_details(entity),
            Effect::Send(command) => {
                if let (Command::Change { moves: None, .. }, Some(editor)) = (&command, &mut self.editor) {
                    editor.wait();
                }
                (self.send)(command);
            }
            Effect::Reorder(card) => {
                if !self.store.reordering.remove(&card) {
                    self.store.reordering.insert(card);
                }
            }
            Effect::Energy(key, turn) => self.select_energy(key, turn),
            Effect::Presets(id, change) => self.change_presets(id, change),
            Effect::Media(act) => self.browse(act),
            Effect::Group(entity) => {
                self.close_media();
                let (grouping, commands) = Grouping::start(&self.store, entity);
                self.grouping = Some(grouping);
                self.regroup(Next::Send(commands));
            }
            Effect::Message(message) => self.toast(&message, 4),
            Effect::Navigate(path) => {
                self.remember();
                self.navigate(&path);
            }
            Effect::Back => _ = self.go_back(),
        }
    }

    fn open_details(&mut self, entity: String) {
        (self.details, self.page) = (Some(entity), Page::Main);
        self.picker = None;
        self.store.typed = Default::default();
    }

    fn select_energy(&mut self, key: String, turn: Turn) {
        let store = &mut self.store;
        let week = store.locale.first_weekday;
        store.selections.entry(key).or_default().turn(&mut store.picker, turn, crate::zones::Local::now(), week);
    }

    /// `/dashboard/view`, or a view of the open dashboard.
    fn navigate(&mut self, path: &str) {
        let path = path.split(['?', '#']).next().unwrap_or("");
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        if path.starts_with('/') && parts.first().is_some_and(|p| BUILT_IN.contains(p)) {
            // Trying it would only close the dashboard.
            return self.toast(format::text(&self.store, "no_page"), 4);
        }
        let (dashboard, view) = match (path.starts_with('/'), parts.as_slice()) {
            (true, [dashboard, view @ ..]) => {
                (Some(*dashboard).filter(|d| *d != "lovelace").map(str::to_string), view.first().copied())
            }
            (false, [view, ..]) => (self.dashboard_path.clone(), Some(*view)),
            _ => return,
        };
        if dashboard == self.dashboard_path {
            match self.find_view(view.unwrap_or("0")) {
                Some(index) => self.open_view(index),
                None => self.toast(&format!("There is no view at {path}"), 4),
            }
        } else {
            self.wanted_view = Some(view.unwrap_or("0").to_string());
            (self.send)(Command::OpenDashboard(dashboard));
        }
    }

    fn event_details(&self, open: &OpenOccasion, now: f64) -> EventDetails {
        let store = &self.store;
        let event = &open.event;
        let button = |feature, key| if occasion_edit::allows(store, event, feature) { format::text(store, key) } else { "" };
        let entity = store.get(&event.calendar);
        let mut lines = vec![event.when(store), calendar::rule_text(store, &event.rule)];
        if event.tentative {
            lines.push(format::text(store, "tentative").into());
        }
        lines.push(event.location.clone());
        lines.retain(|line| !line.is_empty());
        EventDetails {
            title: event.title.as_str().into(),
            mark: format::glyph("mdi:calendar-clock").into(),
            lines: lines.join("\n").into(),
            description: event.description.as_str().into(),
            calendar: entity.map(|e| format::name(e, &Value::Null)).unwrap_or_default().into(),
            changed: entity.map(|e| format::relative_time(store, e.last_changed, now)).unwrap_or_default().into(),
            icon: entity.map(|e| format::icon(store, e, &Value::Null)).unwrap_or_default().into(),
            color: slint::Color::from_argb_encoded(0xff00_0000 | open.color),
            error: open.error.as_str().into(),
            edit: button(occasion_edit::UPDATE, "event.edit").into(),
            delete: button(occasion_edit::DELETE, "event.delete").into(),
        }
    }

    fn set_beat(&self, window: &MainWindow, beat: Option<u64>) {
        let Some(beat) = beat.map(Duration::from_millis) else { return self.beat.stop() };
        fn show(window: &MainWindow) {
            let now = crate::zones::Local::now().time();
            let seconds = now.num_seconds_from_midnight() as f32 + now.nanosecond() as f32 / 1e9;
            window.global::<Clock>().set_seconds(seconds);
        }
        show(window);
        if !self.beat.running() || self.beat.interval() != beat {
            let window = self.window.clone();
            self.beat.start(TimerMode::Repeated, beat, move || {
                if let Some(window) = window.upgrade() {
                    show(&window);
                }
            });
        }
    }

    fn background(&self, window: &MainWindow, width: f32, content: f32, now: f64) -> Option<Background> {
        const HEADER: f32 = 56.0;
        let config = background::of(&self.dashboard, self.view);
        let scale = window.window().scale_factor();
        let height = window.window().size().height as f32 / scale;
        let header = if self.hide_header { 0.0 } else { HEADER };
        // It begins behind the header, as in the browser.
        let page = (width, (header + content).max(height));
        Builder::new(&self.store, width, self.dark, now).scale(scale).background(config, (width, height), page)
    }

    /// Images are large, so they are only compared by the time when they came.
    fn show_background(&mut self, window: &MainWindow, background: Option<Background>) {
        let picture = background.as_ref().and_then(|b| self.store.pictures.get(&b.picture.as_ref()?.key));
        let shown = (background.clone(), picture.map_or(0.0, |p| p.at));
        if self.behind == shown {
            return;
        }
        let mut backdrop = background.map(|b| b.backdrop()).unwrap_or_default();
        if let Some((picture, image)) = picture.and_then(|p| Some((p, p.image.clone()?))) {
            backdrop.picture = image;
            [backdrop.x, backdrop.y, backdrop.w, backdrop.h] = picture.place.area;
            [backdrop.tiled_x, backdrop.tiled_y] = picture.place.tiled;
        }
        window.set_backdrop(backdrop);
        self.behind = shown;
    }

    pub fn refresh(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let now = now();
        script_fields::seen(&mut self.store);
        for command in std::mem::take(&mut *self.own.borrow_mut()) {
            script_fields::apply(&mut self.store, &command);
            // Nobody has to confirm these.
            self.unconfirmed.retain(|id, _| !script_fields::is_field(id));
        }
        self.check_unconfirmed(now);
        // Nothing shows them any more.
        if self.details.is_none() && self.activity.is_none() {
            for id in self.guests.drain() {
                self.store.entities.remove(&id);
            }
        }
        script_fields::prepare(&mut self.store, self.details.as_deref());
        let width = window.get_view_width();
        let scale = window.window().scale_factor();
        let entity = self.details.as_deref().and_then(|id| self.store.get(id));
        let large = entity.is_some_and(|e| details::is_large(&e.id));
        // It belongs to its script.
        if entity.is_none() {
            self.picker = None;
        }
        let media = self.media.is_some() || self.grouping.is_some() || self.picker.is_some();
        window.set_details_tall(self.media.is_some() || self.picker.is_some());
        window.set_details_wide(media || self.graph.is_some() || entity.is_some_and(|e| details::has_row(e) || self.page != Page::Main));
        window.set_details_full(self.graph.is_some() && !media);
        let asks = self.page.asks() && self.graph.is_none() && !media;
        window.set_details_small(asks);
        let mut controls =
            entity.map(|entity| Builder::new(&self.store, window.get_details_width(), self.dark, now).scale(scale).details(entity, self.page));
        if let Some(card) = &self.graph {
            controls = Some(Builder::new(&self.store, window.get_details_width(), self.dark, now).scale(scale).graph_page(card));
        }
        if media {
            let builder = Builder::new(&self.store, window.get_details_width(), self.dark, now).scale(scale).height(window.window().size().height as f32 / scale);
            controls = match (&self.media, &self.grouping) {
                (Some(browser), _) => Some(builder.media_page(browser)),
                (_, Some(grouping)) => Some(builder.group_page(grouping)),
                _ => self.picker.as_ref().map(|picker| builder.picker_page(picker)),
            };
            // The fields behind it still need theirs.
            if let (Some(controls), Some(script)) = (&mut controls, entity.filter(|e| e.domain() == "script")) {
                controls.feeds.extend(script_fields::feeds(&self.store, &script.id));
            }
        }
        // What a window shows beside the dashboard has to stay up to date.
        if let (Some(controls), Some(id)) = (&mut controls, self.details.as_ref().filter(|id| self.guests.contains(*id))) {
            controls.feeds.push(Feed::Members { entities: vec![id.clone()] });
        }
        let mut sheet = self.activity.as_ref().map(|trace| Builder::new(&self.store, window.get_sheet_width(), self.dark, now).scale(scale).activity_details(trace));
        let mut view = Builder::new(&self.store, width, self.dark, now).height(window.get_view_height()).scale(scale).view(&self.dashboard["views"][self.view]);
        let background = self.background(&window, width, view.height, now);
        view.pictures.extend(background.as_ref().and_then(|b| b.picture.clone()));
        for controls in [&mut controls, &mut sheet].into_iter().flatten() {
            for more in std::mem::take(&mut controls.pictures) {
                match view.pictures.iter_mut().find(|p| p.key == more.key) {
                    Some(known) => known.join(&more),
                    None => view.pictures.push(more),
                }
            }
        }
        // What the dashboard loads anyway is not asked for again.
        for controls in [&mut controls, &mut sheet].into_iter().flatten().filter(|c| !c.feeds.is_empty()) {
            let own = client::feeds_of(&self.dashboard);
            let more = std::mem::take(&mut controls.feeds).into_iter().filter(|f| !own.iter().any(|o| o.covers(f)));
            view.feeds.extend(more.filter(|f| !view.feeds.contains(f)).collect::<Vec<_>>());
        }
        self.actions = view.actions;
        self.ticking = view.ticking;
        self.set_beat(&window, view.beat);
        self.store.keep_pictures(&view.pictures);
        self.show_background(&window, background);
        self.wanted = view.pictures.clone();
        self.load_pictures(view.pictures, now);
        // Closing this view must not end what a card needs in another one.
        let shared = |f: &Feed| matches!(f, Feed::Forecast { .. } | Feed::Todo { .. } | Feed::Timers { .. });
        if view.feeds.iter().any(shared) {
            let own = crate::client::feeds_of(&self.dashboard);
            view.feeds.retain(|f| !shared(f) || !own.contains(f));
        }
        self.store.calendars.retain(|feed, _| view.feeds.contains(feed));
        self.store.keep_energy(&view.energies);
        if view.feeds != self.feeds {
            // Figures that are not part of the dashboard.
            for feed in self.feeds.iter().filter(|f| !view.feeds.contains(f)) {
                self.store.figures.remove(feed);
                self.store.statistics.remove(feed);
                if matches!(feed, Feed::History { .. }) && self.store.history.remove(feed).is_some() {
                    self.dropped.push(feed.clone());
                }
                if let Feed::ReleaseNotes { entity } = feed {
                    self.store.notes.remove(entity);
                }
                if let Feed::Logbook { .. } = feed {
                    self.store.logbook.remove(feed);
                    self.dropped.push(feed.clone());
                }
            }
            self.dropped.retain(|f| !view.feeds.contains(f));
            self.feeds = view.feeds.clone();
            (self.send)(Command::Feeds(view.feeds));
        }
        if self.pinching.is_some() {
            resize(&self.items, &view.items);
        }
        update(&self.items, view.items);
        if self.pinching.is_some() {
            resize(&self.above, &view.above);
        }
        update(&self.above, view.above);
        let strip = view.strip.unwrap_or_default();
        window.set_strip_x(strip.area.x);
        window.set_strip_y(strip.area.y);
        window.set_strip_w(strip.area.w);
        window.set_strip_h(strip.area.h);
        window.set_strip_content(strip.width);
        update(&self.strip, strip.items);
        window.set_content_height(view.height);
        window.set_probing(self.store.probe.is_some());

        let tabs = cards::tabs(&self.dashboard, self.store.user.as_deref());
        let current = &self.dashboard["views"][self.view];
        let title = tabs.first().map(|t| t.1.clone()).unwrap_or_default();
        window.set_dashboard_title(current["title"].as_str().unwrap_or(&title).into());
        let mut tabs: Vec<Tab> = tabs
            .into_iter()
            .map(|(index, title, icon)| Tab { index: index as i32, title: title.into(), icon: icon.into() })
            .collect();
        if self.store.locale.right_to_left {
            tabs.reverse();
        }
        if window.get_tabs().iter().ne(tabs.iter().cloned()) {
            window.set_tabs(ModelRc::new(VecModel::from(tabs)));
        }
        window.set_current_view(self.view as i32);
        let back = self.leads_back();
        window.set_sub_view(self.is_sub_view());
        window.set_leads_back(back);
        // Without the button, there would be no way back.
        window.set_show_header((!self.hide_header || back) && !self.dashboard.is_null());
        window.set_banner(self.offline.as_ref().or(self.problem.as_ref()).cloned().unwrap_or_default().into());

        window.set_menu_open(!self.menu.is_empty());
        window.set_code_open(self.guarded.is_some());
        if self.question.is_none() {
            window.set_question("".into());
        }
        window.set_event_open(self.occasion.is_some());
        let editor = self.editor.as_ref().and_then(|editor| Some((editor, self.store.get(&editor.entity)?)));
        if let Some((editor, entity)) = editor {
            window.set_task(editor.form(&self.store, entity, now));
        }
        window.set_task_open(editor.is_some());
        if let Some(open) = &self.occasion {
            window.set_event(self.event_details(open, now));
        }
        if let Some(editor) = &self.occasion_editor {
            window.set_occasion(editor.form(&self.store));
            // Unchanged parts keep their touch.
            let weekdays = editor.weekdays(&self.store);
            if window.get_occasion_weekdays().iter().ne(weekdays.iter().cloned()) {
                window.set_occasion_weekdays(ModelRc::new(VecModel::from(weekdays)));
            }
            let entries = editor.entries(&self.store);
            if window.get_occasion_entries().iter().ne(entries.iter().cloned()) {
                window.set_occasion_entries(ModelRc::new(VecModel::from(entries)));
            }
        }
        window.set_occasion_open(self.occasion_editor.is_some());
        let tasks = || self.editor.as_ref().map(|e| e.days(&self.store, now)).unwrap_or_default();
        let days = || self.occasion_editor.as_ref().map_or_else(tasks, |e| e.days(&self.store, now));
        let days = self.date.as_ref().map_or_else(days, |(_, picker)| picker.days(&self.store, calendar::today(now)));
        window.set_date(self.date.as_ref().map(|(_, picker)| picker.view(&self.store)).unwrap_or_default());
        if window.get_picker_days().iter().ne(days.iter().cloned()) {
            window.set_picker_days(ModelRc::new(VecModel::from(days)));
        }
        if let Some(question) = &self.range {
            window.set_range(question.form(&self.store));
        }
        window.set_range_open(self.range.is_some());
        let entity = self.details.as_deref().and_then(|id| self.store.get(id));
        window.set_details_open(entity.is_some() || self.graph.is_some() || media);
        if let Some(card) = &self.graph {
            window.set_details(Details { name: card["title"].as_str().unwrap_or("").into(), graph: true, ..Default::default() });
        }
        window.set_details_height(controls.as_ref().map_or(0.0, |c| c.height));
        let (items, above, actions) = controls.map(|c| (c.items, c.above, c.actions)).unwrap_or_default();
        update(&self.detail_above, above);
        self.actions.extend(actions);
        if self.pinching.is_some() {
            resize(&self.detail_items, &items);
        }
        update(&self.detail_items, items);
        window.set_sheet_open(sheet.is_some());
        window.set_sheet_title(format::text(&self.store, "log.title").into());
        window.set_sheet_height(sheet.as_ref().map_or(0.0, |s| s.height));
        let (items, actions) = sheet.map(|s| (s.items, s.actions)).unwrap_or_default();
        self.actions.extend(actions);
        update(&self.sheet, items);
        if let Some(browser) = &self.media {
            let name = browser.title(&self.store).into();
            window.set_details(Details { name, back: browser.is_nested(), graph: true, browse: true, ..Default::default() });
        } else if self.grouping.is_some() {
            window.set_details(Details { name: format::text(&self.store, "group.title").into(), graph: true, ..Default::default() });
        } else if let Some(picker) = &self.picker {
            window.set_details(Details { name: picker.title(&self.store).into(), back: true, graph: true, ..Default::default() });
        } else if let Some(entity) = entity {
            let switch = if cards::can_switch(entity) { cards::switch_look(entity) } else { Default::default() };
            let rgb = color::icon_color(entity, None, 0x9e9e9e);
            let own = details::headline(&self.store, entity, now);
            let (state, changed) = own.clone().unwrap_or_else(|| {
                (format::state_content(&self.store, entity, &Value::Null, now), format::relative_time(&self.store, entity.last_changed, now))
            });
            window.set_details(Details {
                name: if let Some(key) = asks.then(|| match self.page { Page::Preset(Some(_)) => "preset.edit", Page::Preset(None) => "preset.add", _ => "timers.add" }) { format::text(&self.store, key).into() } else { format::name(entity, &Value::Null).into() },
                state: state.into(),
                icon: format::icon(&self.store, entity, &Value::Null).into(),
                color: slint::Color::from_argb_encoded(0xff00_0000 | rgb),
                changed: changed.into(),
                // A script has buttons of its own.
                toggle: if own.is_some() { 0 } else { switch.toggle },
                two_buttons: switch.buttons,
                chart: large && self.page == Page::Main && details::has_history(&entity.id),
                back: self.page != Page::Main && (!asks || self.nested),
                // Nothing else is known about a new timer.
                graph: asks,
                page: if self.page == Page::Attributes { format::text(&self.store, "more.details") } else { "" }.into(),
                browse: false,
                more: self.page == Page::Main && timer_presets::can_change(&self.store, entity),
            });
        }
    }
}

/// Adds or removes only the items that make the difference, such as the slider of a graph.
/// The others stay the same areas for fingers that are on them.
fn resize(model: &VecModel<Item>, items: &[Item]) {
    let (before, now) = (model.row_count(), items.len());
    let least = before.min(now);
    let same = (0..least).take_while(|i| model.row_data(*i).is_some_and(|old| old.kind == items[*i].kind)).count();
    (now..before).for_each(|_| _ = model.remove(same));
    (before..now).for_each(|i| model.insert(same + i - before, items[same + i - before].clone()));
}

/// Replace only the items that changed, so the renderer repaints less.
fn update(model: &VecModel<Item>, items: Vec<Item>) {
    // Models are compared by address; `key` holds their content.
    let plain = |item: &Item| Item {
        badges: ModelRc::default(),
        shapes: ModelRc::default(),
        hits: ModelRc::default(),
        labels: ModelRc::default(),
        pictures: ModelRc::default(),
        stops: ModelRc::default(),
        pages: ModelRc::default(),
        slide: Slide { colors: ModelRc::default(), slats: ModelRc::default(), ..item.slide.clone() },
        ..item.clone()
    };
    if model.row_count() != items.len() {
        model.set_vec(items);
        return;
    }
    for (index, item) in items.into_iter().enumerate() {
        if model.row_data(index).is_none_or(|old| plain(&old) != plain(&item)) {
            model.set_row_data(index, item);
        }
    }
}
