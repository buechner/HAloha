//! The window to change an event of a calendar, or to add one.
//!
//! Texts and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::calendar::{self, Occasion};
use crate::cards::supports;
use crate::client::Command;
use crate::day_picker::{DayPicker, Pick, TypedTime, number};
use crate::format;
use crate::repeat::{Ends, FREQUENCIES, Frequency, Monthly, Repeat};
use crate::store::Store;
use crate::{FormDay, MenuEntry, OccasionButton, OccasionForm, OccasionText, PickerButton, RangeForm};
use chrono::{DateTime, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike};
use crate::zones::Local;
use serde_json::{Value, json};
use std::rc::Rc;

pub const CREATE: u64 = 1;
pub const DELETE: u64 = 2;
pub const UPDATE: u64 = 4;

/// The end of an event of whole days is its last day.
#[derive(Debug, Clone, PartialEq)]
struct Draft {
    calendar: String,
    name: String,
    location: String,
    description: String,
    all_day: bool,
    days: [NaiveDate; 2],
    times: [TypedTime; 2],
    repeat: Repeat,
}

/// An open list.
#[derive(Debug, Clone, Copy, PartialEq)]
enum List {
    Calendars,
    Frequencies,
    Monthly,
    Ends,
}

/// The date that the open calendar is for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Start,
    End,
    Until,
}

#[derive(Debug, Clone)]
pub struct Editor {
    /// A new event has none.
    event: Option<Rc<Occasion>>,
    before: Draft,
    draft: Draft,
    /// Start and end when they were last complete.
    settled: [NaiveDateTime; 2],
    list: Option<List>,
    picker: Option<(Target, DayPicker)>,
    error: String,
    info: String,
    /// Home Assistant has not answered yet.
    waiting: bool,
}

/// What a button in the window leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Stay,
    Close,
    Send(Command),
    Ask(Question),
}

/// Which repetitions of an event are meant, or only whether to delete it.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub event: Rc<Occasion>,
    pub delete: bool,
    /// Also all future ones.
    pub later: bool,
}

impl Question {
    pub fn delete(event: &Rc<Occasion>) -> Self {
        Self { event: event.clone(), delete: true, later: false }
    }

    pub fn form(&self, store: &Store) -> RangeForm {
        let text = |key| format::text(store, key).into();
        let repeats = !self.event.repetition.is_empty();
        RangeForm {
            title: text(if self.delete { "event.delete" } else { "event.update" }),
            text: text(match (self.delete, repeats) {
                (true, false) => "event.delete_one",
                (true, true) => "event.delete_which",
                (false, _) => "event.update_which",
            }),
            first: if repeats { text("event.this") } else { "".into() },
            second: text("event.future"),
            later: self.later,
            confirm: text(if self.delete { "delete" } else { "event.confirm" }),
            danger: self.delete,
        }
    }

    /// The message to delete the event.
    pub fn command(&self) -> Command {
        change(json!({
            "type": "calendar/event/delete",
            "entity_id": self.event.calendar,
            "uid": self.event.id,
            "recurrence_id": self.event.repetition,
            "recurrence_range": range(self.later),
        }))
    }
}

fn range(later: bool) -> &'static str {
    if later { "THISANDFUTURE" } else { "" }
}

fn change(message: Value) -> Command {
    Command::Change { message, moves: None }
}

/// Whether an event can be changed or deleted.
pub fn allows(store: &Store, event: &Occasion, feature: u64) -> bool {
    !event.id.is_empty() && store.get(&event.calendar).is_some_and(|entity| supports(entity, feature))
}

fn hour() -> Duration {
    Duration::hours(1)
}

fn moment(at: NaiveDateTime) -> Option<DateTime<Local>> {
    // A time that a clock change skips is an hour later.
    Local.from_local_datetime(&at).earliest().or_else(|| Local.from_local_datetime(&(at + hour())).earliest())
}

impl Editor {
    pub fn change(store: &Store, event: &Rc<Occasion>) -> Self {
        let last = if event.all_day { event.end.date() - Days::new(1) } else { event.end.date() };
        let days = [event.start.date(), last.max(event.start.date())];
        let draft = Draft {
            calendar: event.calendar.clone(),
            name: event.title.clone(),
            location: event.location.clone(),
            description: event.description.clone(),
            all_day: event.all_day,
            days,
            times: [event.start, event.end].map(|at| TypedTime::new(store, at.time())),
            repeat: Repeat::parse(&event.rule, days[0]),
        };
        Self::open(store, Some(event.clone()), draft)
    }

    /// A new event on a day, or else in this hour.
    pub fn add(store: &Store, calendar: &str, day: Option<NaiveDate>, now: f64) -> Self {
        let now = DateTime::from_timestamp(now as i64, 0).unwrap_or_default().with_timezone(&Local).naive_local();
        let start = match day {
            Some(day) => day.and_time(NaiveTime::MIN),
            None => now.date().and_hms_opt(now.hour(), 0, 0).unwrap_or(now),
        };
        let end = start + hour();
        let draft = Draft {
            calendar: calendar.into(),
            name: String::new(),
            location: String::new(),
            description: String::new(),
            all_day: false,
            days: [start.date(), end.date()],
            times: [start, end].map(|at| TypedTime::new(store, at.time())),
            repeat: Repeat::parse("", start.date()),
        };
        Self::open(store, None, draft)
    }

    fn open(store: &Store, event: Option<Rc<Occasion>>, draft: Draft) -> Self {
        let mut editor = Self {
            event,
            before: draft.clone(),
            draft,
            settled: Default::default(),
            list: None,
            picker: None,
            error: String::new(),
            info: String::new(),
            waiting: false,
        };
        editor.settled = editor.span(store);
        editor
    }

    /// Start and end as they are typed. Whole days have no time.
    fn span(&self, store: &Store) -> [NaiveDateTime; 2] {
        let draft = &self.draft;
        std::array::from_fn(|i| draft.days[i].and_time(if draft.all_day { NaiveTime::MIN } else { draft.times[i].time(store) }))
    }

    pub fn typed(&mut self, part: OccasionText, text: &str) {
        let draft = &mut self.draft;
        let field = match part {
            OccasionText::Name => &mut draft.name,
            OccasionText::Location => &mut draft.location,
            OccasionText::Description => &mut draft.description,
            OccasionText::StartHour => &mut draft.times[0].hour,
            OccasionText::StartMinute => &mut draft.times[0].minute,
            OccasionText::EndHour => &mut draft.times[1].hour,
            OccasionText::EndMinute => &mut draft.times[1].minute,
            OccasionText::Interval => &mut draft.repeat.interval,
            OccasionText::Count => match &mut draft.repeat.ends {
                Ends::After(count) => count,
                _ => return,
            },
        };
        *field = text.into();
    }

    /// When the start has moved behind the end, the end moves too.
    fn settle(&mut self, store: &Store) {
        let [start, end] = self.span(store);
        let length = self.settled[1] - self.settled[0];
        if start != self.settled[0] && end <= start && end != start + length {
            let end = start + length;
            self.draft.days[1] = end.date();
            if !self.draft.all_day {
                self.draft.times[1] = TypedTime::new(store, end.time());
            }
            self.info = format::text(store, "event.adjusted").into();
        }
        if start.date() != self.settled[0].date() {
            self.draft.repeat.follow(start.date());
        }
        self.settled = self.span(store);
    }

    pub fn wait(&mut self) {
        self.waiting = true;
        self.error.clear();
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting
    }

    pub fn failed(&mut self, error: &str) {
        self.waiting = false;
        self.error = error.into();
    }

    fn rule(&self, start: NaiveDateTime) -> String {
        let (draft, before) = (&self.draft, &self.before);
        // What this window cannot show stays as long as nothing else changes.
        let kept = self.event.as_ref().filter(|event| {
            let same_start = draft.all_day == before.all_day && start == event.start;
            draft.repeat == before.repeat && (same_start || draft.repeat.frequency == Frequency::Other)
        });
        kept.map_or_else(|| draft.repeat.rule(start, draft.all_day), |event| event.rule.clone())
    }

    /// The message for Home Assistant. `later` is for this event and all future ones.
    pub fn save(&self, store: &Store, later: bool) -> Command {
        let draft = &self.draft;
        let [start, end] = self.span(store);
        let mut data = json!({"summary": draft.name.trim(), "description": draft.description.trim()});
        let location = draft.location.trim();
        if !location.is_empty() || !self.before.location.is_empty() {
            data["location"] = location.into();
        }
        if draft.all_day {
            data["dtstart"] = start.date().to_string().into();
            data["dtend"] = (end.date() + Days::new(1)).to_string().into();
        } else if let (Some(start), Some(end)) = (moment(start), moment(end)) {
            // Both need the same time zone, also when the clocks change in between.
            data["dtstart"] = start.to_rfc3339().into();
            data["dtend"] = end.with_timezone(start.offset()).to_rfc3339().into();
        }
        let rule = self.rule(start);
        // One of several events cannot have another rule than the rest.
        let single = self.event.as_ref().is_some_and(|event| !event.rule.is_empty() && !later);
        if !rule.is_empty() && !single {
            data["rrule"] = rule.into();
        }
        let mut message = json!({"type": "calendar/event/create", "entity_id": draft.calendar, "event": data});
        if let Some(event) = &self.event {
            message["type"] = "calendar/event/update".into();
            message["uid"] = event.id.as_str().into();
            message["recurrence_id"] = event.repetition.as_str().into();
            message["recurrence_range"] = range(later).into();
        }
        change(message)
    }

    fn problem(&self, store: &Store) -> Option<&'static str> {
        let draft = &self.draft;
        let no_count = matches!(&draft.repeat.ends, Ends::After(count) if number(count) == 0);
        if draft.name.trim().is_empty() || draft.calendar.is_empty() || no_count {
            return Some("task.required");
        }
        let [start, end] = self.span(store);
        (end < start || end == start && !draft.all_day).then_some("event.duration")
    }

    pub fn press(&mut self, store: &Store, button: OccasionButton, index: i32, now: f64) -> Step {
        self.settle(store);
        let today = calendar::today(now);
        let start = self.draft.days[0];
        let mut pick = |target, day, least| self.picker = Some((target, DayPicker::open(Some(day), today, least, false)));
        match button {
            OccasionButton::Close => return Step::Close,
            // Beside the window: what has been typed must not be lost.
            OccasionButton::Beside if self.draft == self.before && !self.waiting => return Step::Close,
            OccasionButton::Beside | OccasionButton::Settle => {}
            OccasionButton::Info => self.info.clear(),
            OccasionButton::AllDay => {
                self.draft.all_day = !self.draft.all_day;
                // An event of whole days has no times yet.
                let [start, end] = self.span(store);
                if !self.draft.all_day && start == end {
                    let end = start + hour();
                    self.draft.days[1] = end.date();
                    self.draft.times[1] = TypedTime::new(store, end.time());
                }
                self.settled = self.span(store);
            }
            OccasionButton::StartDay => pick(Target::Start, start, None),
            OccasionButton::EndDay => pick(Target::End, self.draft.days[1], Some(start)),
            OccasionButton::UntilDay => {
                if let Ends::On(day) = self.draft.repeat.ends {
                    pick(Target::Until, day, Some(start));
                }
            }
            OccasionButton::StartHalf | OccasionButton::EndHalf => {
                let time = &mut self.draft.times[usize::from(button == OccasionButton::EndHalf)];
                time.afternoon = !time.afternoon;
                self.settle(store);
            }
            OccasionButton::Calendar => self.list = Some(List::Calendars),
            OccasionButton::Repeat => self.list = Some(List::Frequencies),
            OccasionButton::Monthly => self.list = Some(List::Monthly),
            OccasionButton::Ends => self.list = Some(List::Ends),
            OccasionButton::Choose => self.choose(store, index, today),
            OccasionButton::Weekday => {
                self.draft.repeat.weekdays[weekday(store, index as usize)] ^= true;
            }
            OccasionButton::Save if self.waiting || self.draft == self.before => {}
            OccasionButton::Save => {
                if let Some(problem) = self.problem(store) {
                    self.error = format::text(store, problem).into();
                    return Step::Stay;
                }
                return match &self.event {
                    Some(event) if !event.repetition.is_empty() => Step::Ask(Question { event: event.clone(), delete: false, later: false }),
                    _ => Step::Send(self.save(store, false)),
                };
            }
            OccasionButton::Delete => {
                if let Some(event) = self.event.as_ref().filter(|_| !self.waiting) {
                    return Step::Ask(Question::delete(event));
                }
            }
        }
        Step::Stay
    }

    /// An entry of the open list, or a tap beside it.
    fn choose(&mut self, store: &Store, index: i32, today: NaiveDate) {
        let start = self.draft.days[0];
        let list = self.list.take();
        let (Some(list), Ok(index)) = (list, usize::try_from(index)) else { return };
        let repeat = &mut self.draft.repeat;
        match list {
            List::Calendars => {
                if let Some((id, _)) = calendars(store).get(index) {
                    self.draft.calendar.clone_from(id);
                }
            }
            List::Frequencies => {
                if let Some(frequency) = FREQUENCIES.get(index) {
                    repeat.choose(*frequency, start);
                }
            }
            List::Monthly => {
                if let Some(choice) = Monthly::choices(start).get(index) {
                    repeat.monthly = choice.clone();
                }
            }
            List::Ends => repeat.end(index, today),
        }
    }

    /// A button of the open calendar.
    pub fn pick(&mut self, store: &Store, button: PickerButton, index: usize, now: f64) {
        let Some((target, picker)) = &mut self.picker else { return };
        let target = *target;
        match picker.press(store, button, index, calendar::today(now)) {
            Pick::Stay => return,
            Pick::Cancel | Pick::Clear => {}
            Pick::Day(day) => match target {
                Target::Start => self.draft.days[0] = day,
                Target::End => self.draft.days[1] = day,
                Target::Until => self.draft.repeat.ends = Ends::On(day),
            },
        }
        self.picker = None;
        self.settle(store);
    }

    /// The entries of the open list.
    pub fn entries(&self, store: &Store) -> Vec<MenuEntry> {
        let entry = |label: String, selected| MenuEntry { label: label.into(), selected, ..Default::default() };
        let text = |key| format::text(store, key).to_string();
        let (repeat, start) = (&self.draft.repeat, self.draft.days[0]);
        match self.list {
            None => vec![],
            Some(List::Calendars) => calendars(store).into_iter().map(|(id, name)| {
                let icon = store.get(&id).map(|e| format::icon(store, e, &Value::Null)).unwrap_or_default();
                MenuEntry { icon: icon.into(), ..entry(name, id == self.draft.calendar) }
            }).collect(),
            Some(List::Frequencies) => FREQUENCIES.iter().map(|f| entry(text(frequency_name(*f)), *f == repeat.frequency)).collect(),
            Some(List::Monthly) => Monthly::choices(start).into_iter().map(|m| entry(m.label(store, repeat.every(), start), m == repeat.monthly)).collect(),
            Some(List::Ends) => ENDS.iter().enumerate().map(|(i, key)| entry(text(key), i == end_index(&repeat.ends))).collect(),
        }
    }

    /// The weekdays of an event that repeats every week.
    pub fn weekdays(&self, store: &Store) -> Vec<FormDay> {
        let repeat = &self.draft.repeat;
        if repeat.frequency != Frequency::Weekly {
            return vec![];
        }
        (0..7).map(|i| {
            let day = weekday(store, i);
            let name = format::weekday(store, chrono::Weekday::try_from(day as u8).unwrap_or(chrono::Weekday::Mon));
            FormDay { text: name.into(), chosen: repeat.weekdays[day], ..Default::default() }
        }).collect()
    }

    pub fn days(&self, store: &Store, now: f64) -> Vec<FormDay> {
        self.picker.as_ref().map(|(_, p)| p.days(store, calendar::today(now))).unwrap_or_default()
    }

    pub fn form(&self, store: &Store) -> OccasionForm {
        let text = |key| slint::SharedString::from(format::text(store, key));
        let some = |shown: bool, key| if shown { text(key) } else { Default::default() };
        let date = |day| format::numeric_date(store, day).into();
        let draft = &self.draft;
        let repeat = &draft.repeat;
        let new = self.event.is_none();
        let entity = store.get(&draft.calendar);
        let [start, end] = &draft.times;
        let repeats = !matches!(repeat.frequency, Frequency::None | Frequency::Other);
        let (count, until) = match &repeat.ends {
            Ends::After(count) if repeats => (Some(count.as_str()), None),
            Ends::On(day) if repeats => (None, Some(*day)),
            _ => (None, None),
        };
        let can_delete = self.event.as_ref().is_some_and(|event| allows(store, event, DELETE));
        OccasionForm {
            title: text(if new { "event.add" } else { "event.edit" }),
            error: self.error.as_str().into(),
            info: self.info.as_str().into(),
            name_label: format!("{}*", format::text(store, "event.title")).into(),
            name: draft.name.as_str().into(),
            location_label: text("event.location"),
            location: draft.location.as_str().into(),
            description_label: text("task.description"),
            description: draft.description.as_str().into(),
            calendar_label: text("event.calendar"),
            calendar: entity.map(|e| format::name(e, &Value::Null)).unwrap_or_default().into(),
            calendar_icon: entity.map(|e| format::icon(store, e, &Value::Null)).unwrap_or_default().into(),
            new,
            all_day_label: text("event.all_day"),
            all_day: draft.all_day,
            start_label: text("event.start"),
            start_date: date(draft.days[0]),
            start_hour: start.hour.as_str().into(),
            start_minute: start.minute.as_str().into(),
            start_half: start.half(store).into(),
            end_label: text("event.end"),
            end_date: date(draft.days[1]),
            end_hour: end.hour.as_str().into(),
            end_minute: end.minute.as_str().into(),
            end_half: end.half(store).into(),
            repeat_label: text("repeat"),
            // A rule that has no entry in the list is described.
            repeat: match (&self.event, repeat.frequency) {
                (Some(event), Frequency::Other) => calendar::rule_text(store, &event.rule).into(),
                (_, frequency) => text(frequency_name(frequency)),
            },
            interval_label: text("repeat.interval"),
            interval: repeat.interval.as_str().into(),
            interval_unit: match repeat.frequency {
                Frequency::Monthly => text("repeat.months"),
                Frequency::Weekly => text("repeat.weeks"),
                Frequency::Daily => text("repeat.days"),
                _ => Default::default(),
            },
            monthly_label: text("repeat.on"),
            monthly: if repeat.frequency == Frequency::Monthly { repeat.monthly.label(store, repeat.every(), draft.days[0]) } else { String::new() }.into(),
            ends_label: text("repeat.end"),
            ends: some(repeats, ENDS[end_index(&repeat.ends)]),
            count_label: text("repeat.count"),
            count: count.unwrap_or_default().into(),
            count_unit: some(count.is_some(), "repeat.times"),
            until_label: text("repeat.last"),
            until: until.map(date).unwrap_or_default(),
            save: text(if new { "event.add" } else { "event.save" }),
            can_save: !self.waiting && self.draft != self.before,
            delete: some(can_delete, "event.delete"),
            picker: self.picker.as_ref().map(|(_, p)| p.view(store)).unwrap_or_default(),
        }
    }
}

const ENDS: [&str; 3] = ["repeat.never", "repeat.after", "repeat.until"];

fn end_index(ends: &Ends) -> usize {
    match ends {
        Ends::Never => 0,
        Ends::After(_) => 1,
        Ends::On(_) => 2,
    }
}

fn frequency_name(frequency: Frequency) -> &'static str {
    match frequency {
        Frequency::None | Frequency::Other => "repeat.none",
        Frequency::Yearly => "repeat.yearly",
        Frequency::Monthly => "repeat.monthly",
        Frequency::Weekly => "repeat.weekly",
        Frequency::Daily => "repeat.daily",
    }
}

/// The weekday at a place in the week. Both are counted from 0, and the weekday from Monday.
fn weekday(store: &Store, place: usize) -> usize {
    (place + store.locale.first_weekday.num_days_from_monday() as usize) % 7
}

/// The calendars that take new events, with their names.
fn calendars(store: &Store) -> Vec<(String, String)> {
    let all = store.entities.values().filter(|e| e.id.starts_with("calendar.") && supports(e, CREATE));
    let mut all: Vec<_> = all.map(|e| (e.id.clone(), format::name(e, &Value::Null))).collect();
    all.sort_by_key(|(id, name)| (name.to_lowercase(), id.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::parse;

    fn date(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    /// The 24th of December 2026 at 13:20.
    fn now() -> f64 {
        moment(date(12, 24).and_hms_opt(13, 20, 0).unwrap()).unwrap().timestamp() as f64
    }

    fn store(language: &str) -> Store {
        let mut store = Store::new(language);
        store.apply_states(&json!({"a": {
            "calendar.home": {"s": "off", "a": {"friendly_name": "Home", "supported_features": 7}},
            "calendar.work": {"s": "off", "a": {"friendly_name": "Work", "supported_features": 1}},
            "calendar.moon": {"s": "off", "a": {"friendly_name": "Moon"}},
        }}));
        store
    }

    fn event(raw: Value) -> Rc<Occasion> {
        parse("calendar.home", &json!({"events": [raw]})).unwrap().remove(0)
    }

    fn message(step: Step) -> Value {
        match step {
            Step::Send(Command::Change { message, moves: None }) => message,
            other => panic!("{other:?}"),
        }
    }

    fn at(day: u32, hour: u32) -> String {
        moment(date(12, day).and_hms_opt(hour, 0, 0).unwrap()).unwrap().to_rfc3339()
    }

    #[test]
    fn adds_an_event() {
        let store = store("de");
        let mut editor = Editor::add(&store, "calendar.home", None, now());
        let form = editor.form(&store);
        assert_eq!((form.start_date.as_str(), form.start_hour.as_str(), form.end_hour.as_str()), ("24.12.2026", "13", "14"));
        assert!(!form.can_save && form.delete.is_empty() && form.ends.is_empty());
        editor.typed(OccasionText::Location, "Garten");
        assert_eq!(editor.press(&store, OccasionButton::Save, 0, now()), Step::Stay);
        assert_eq!(editor.form(&store).error, "Nicht alle Pflichtfelder sind ausgefüllt");
        editor.typed(OccasionText::Name, " Grillen ");
        let sent = message(editor.press(&store, OccasionButton::Save, 0, now()));
        let data = json!({"summary": "Grillen", "description": "", "location": "Garten", "dtstart": at(24, 13), "dtend": at(24, 14)});
        assert_eq!(sent, json!({"type": "calendar/event/create", "entity_id": "calendar.home", "event": data}));
        // Another calendar, for whole days. Its last day is not the end.
        editor.press(&store, OccasionButton::Calendar, 0, now());
        assert_eq!(editor.entries(&store).iter().map(|e| e.label.to_string()).collect::<Vec<_>>(), ["Home", "Work"]);
        editor.press(&store, OccasionButton::Choose, 1, now());
        assert!(editor.entries(&store).is_empty());
        editor.press(&store, OccasionButton::AllDay, 0, now());
        let sent = message(editor.press(&store, OccasionButton::Save, 0, now()));
        assert_eq!((&sent["entity_id"], &sent["event"]["dtstart"], &sent["event"]["dtend"]), (&json!("calendar.work"), &json!("2026-12-24"), &json!("2026-12-25")));
        // A day that the card shows, instead of now.
        let form = Editor::add(&store, "calendar.home", Some(date(12, 30)), now()).form(&store);
        assert_eq!((form.start_date.as_str(), form.start_hour.as_str(), form.start_minute.as_str()), ("30.12.2026", "0", "00"));
    }

    #[test]
    fn moves_the_end_with_the_start() {
        let store = store("en");
        let mut editor = Editor::add(&store, "calendar.home", None, now());
        // While a time is typed, nothing else moves.
        editor.typed(OccasionText::StartHour, "3");
        assert_eq!((editor.form(&store).end_hour.as_str(), editor.form(&store).info.as_str()), ("2", ""));
        editor.press(&store, OccasionButton::Settle, 0, now());
        let form = editor.form(&store);
        assert_eq!((form.end_hour.as_str(), form.end_half.as_str()), ("4", "PM"));
        assert!(form.info.contains("adjusted"));
        editor.press(&store, OccasionButton::Info, 0, now());
        assert_eq!(editor.form(&store).info, "");
        // Another day. The first of this December is in the third column.
        editor.press(&store, OccasionButton::StartDay, 0, now());
        editor.pick(&store, PickerButton::Day, 2 + 27, now());
        editor.pick(&store, PickerButton::Choose, 0, now());
        assert_eq!((editor.form(&store).start_date.as_str(), editor.form(&store).end_date.as_str()), ("12/28/2026", "12/28/2026"));
        // The end stays where it is put, which may be wrong.
        editor.typed(OccasionText::Name, "A");
        editor.typed(OccasionText::EndHour, "1");
        assert_eq!(editor.press(&store, OccasionButton::Save, 0, now()), Step::Stay);
        assert!(editor.form(&store).error.starts_with("The duration"));
        // An event of a whole day gets an hour when it has times again.
        let mut editor = Editor::change(&store, &event(json!({"uid": "1", "summary": "A", "start": "2026-12-24", "end": "2026-12-25"})));
        assert_eq!(editor.form(&store).end_date, "12/24/2026");
        editor.press(&store, OccasionButton::AllDay, 0, now());
        assert_eq!((editor.form(&store).start_hour.as_str(), editor.form(&store).end_hour.as_str()), ("12", "1"));
    }

    #[test]
    fn changes_one_or_all_of_several_events() {
        let store = store("de");
        let raw = json!({"uid": "u", "recurrence_id": "20261215T100000", "summary": "A", "location": "B", "rrule": "FREQ=WEEKLY;BYDAY=TU;WKST=MO", "start": at(15, 10), "end": at(15, 11)});
        let mut editor = Editor::change(&store, &event(raw));
        assert!(!editor.form(&store).can_save);
        editor.typed(OccasionText::Location, "");
        let step = editor.press(&store, OccasionButton::Save, 0, now());
        assert!(matches!(&step, Step::Ask(question) if !question.delete && question.form(&store).first == "Nur diesen Termin"));
        let one = message(Step::Send(editor.save(&store, false)));
        assert_eq!((&one["uid"], &one["recurrence_id"], &one["recurrence_range"]), (&json!("u"), &json!("20261215T100000"), &json!("")));
        assert_eq!((&one["event"]["location"], &one["event"]["rrule"]), (&json!(""), &Value::Null));
        // The rule stays as it is until it, or the start, is changed.
        let all = message(Step::Send(editor.save(&store, true)));
        assert_eq!((&all["recurrence_range"], &all["event"]["rrule"]), (&json!("THISANDFUTURE"), &json!("FREQ=WEEKLY;BYDAY=TU;WKST=MO")));
        assert_eq!(editor.weekdays(&store).iter().map(|d| d.chosen).collect::<Vec<_>>(), [false, true, false, false, false, false, false]);
        editor.press(&store, OccasionButton::Weekday, 6, now());
        editor.typed(OccasionText::Interval, "2");
        let all = message(Step::Send(editor.save(&store, true)));
        assert_eq!(all["event"]["rrule"], "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU");
        let Step::Ask(mut question) = editor.press(&store, OccasionButton::Delete, 0, now()) else { panic!() };
        question.later = true;
        let sent = json!({"type": "calendar/event/delete", "entity_id": "calendar.home", "uid": "u", "recurrence_id": "20261215T100000", "recurrence_range": "THISANDFUTURE"});
        assert_eq!(message(Step::Send(question.command())), sent);
    }

    #[test]
    fn repeats_until_a_day_or_some_times() {
        let store = store("en");
        let mut editor = Editor::add(&store, "calendar.home", None, now());
        editor.typed(OccasionText::Name, "A");
        let choose = |editor: &mut Editor, button, index| {
            editor.press(&store, button, 0, now());
            editor.press(&store, OccasionButton::Choose, index, now());
        };
        choose(&mut editor, OccasionButton::Repeat, 2);
        choose(&mut editor, OccasionButton::Monthly, 1);
        choose(&mut editor, OccasionButton::Ends, 2);
        let form = editor.form(&store);
        assert_eq!((form.monthly.as_str(), form.until.as_str(), form.interval_unit.as_str()), ("Every month on the 4 Thursday", "12/24/2027", "months"));
        let sent = message(editor.press(&store, OccasionButton::Save, 0, now()));
        assert_eq!(sent["event"]["rrule"], "FREQ=MONTHLY;BYDAY=+4TH;UNTIL=20271224T130000");
        choose(&mut editor, OccasionButton::Ends, 1);
        assert_eq!((editor.form(&store).count.as_str(), editor.form(&store).until.as_str()), ("12", ""));
        editor.typed(OccasionText::Count, "");
        assert_eq!(editor.press(&store, OccasionButton::Save, 0, now()), Step::Stay);
        // English weeks start with Sunday.
        choose(&mut editor, OccasionButton::Repeat, 3);
        let days = editor.weekdays(&store);
        assert_eq!((days[0].text.as_str(), days[4].chosen), ("Sun", true));
        editor.press(&store, OccasionButton::Weekday, 0, now());
        assert!(editor.weekdays(&store)[0].chosen);
        // No repetition, no end.
        choose(&mut editor, OccasionButton::Repeat, 0);
        let sent = message(editor.press(&store, OccasionButton::Save, 0, now()));
        assert_eq!(sent["event"]["rrule"], Value::Null);
    }

    #[test]
    fn respects_what_a_calendar_can_do() {
        let store = store("en");
        let own = event(json!({"uid": "1", "summary": "A", "start": "2026-12-24", "end": "2026-12-25"}));
        assert!(allows(&store, &own, UPDATE) && allows(&store, &own, DELETE));
        let nameless = event(json!({"summary": "A", "start": "2026-12-24", "end": "2026-12-25"}));
        assert!(!allows(&store, &nameless, UPDATE));
        let work = Occasion { calendar: "calendar.work".into(), ..(*own).clone() };
        assert!(!allows(&store, &work, UPDATE) && !allows(&store, &work, DELETE));
        assert_eq!(Question::delete(&own).form(&store).first, "");
    }
}
