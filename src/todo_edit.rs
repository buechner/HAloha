//! The window to change a task of a to-do list, or to add one.
//!
//! Texts and behaviour follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::action::Effect;
use crate::cards::supports;
use crate::client::Command;
use crate::day_picker::{DayPicker, Pick, TypedTime};
use crate::features::call;
use crate::format;
use crate::store::{Entity, Store};
use crate::todo_card::{CREATE, DELETE, Task, UPDATE};
use crate::{FormDay, PickerButton, TaskButton, TaskForm, TaskText};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone};
use crate::zones::Local;
use serde_json::{Value, json};

const DUE_DATE: u64 = 16;
const DUE_TIME: u64 = 32;
const DESCRIPTION: u64 = 64;

/// What can be changed.
#[derive(Debug, Clone, Default, PartialEq)]
struct Draft {
    name: String,
    description: String,
    done: bool,
    date: Option<NaiveDate>,
    time: TypedTime,
}

#[derive(Debug, Clone)]
pub struct Editor {
    pub entity: String,
    /// A new task has none.
    id: Option<String>,
    completed: Option<f64>,
    before: Draft,
    draft: Draft,
    picker: Option<DayPicker>,
    error: String,
    /// Home Assistant has not answered yet.
    waiting: bool,
}

/// What a button in the window leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Stay,
    Close,
    Send(Command),
    Ask(Effect, String),
}

fn local(seconds: f64) -> Option<DateTime<Local>> {
    Some(DateTime::from_timestamp(seconds as i64, 0)?.with_timezone(&Local))
}

impl Editor {
    pub fn change(store: &Store, entity: &str, task: &Task) -> Self {
        let mut draft = Draft {
            name: task.name.clone(),
            description: task.description.clone(),
            done: task.done == Some(true),
            ..Default::default()
        };
        if let Some(due) = &task.due {
            let at = local(due.at);
            draft.date = due.day.or(at.map(|at| at.date_naive()));
            if let Some(at) = at.filter(|_| due.day.is_none()) {
                draft.time = TypedTime::new(store, at.time());
            }
        }
        Self {
            entity: entity.into(),
            id: Some(task.id.clone()),
            completed: task.completed,
            before: draft.clone(),
            draft,
            picker: None,
            error: String::new(),
            waiting: false,
        }
    }

    pub fn add(entity: &str, name: &str) -> Self {
        let draft = Draft { name: name.into(), ..Default::default() };
        Self {
            entity: entity.into(),
            id: None,
            completed: None,
            before: Draft::default(),
            draft,
            picker: None,
            error: String::new(),
            waiting: false,
        }
    }

    pub fn typed(&mut self, part: TaskText, text: &str, now: f64) {
        match part {
            TaskText::Name => self.draft.name = text.into(),
            TaskText::Description => self.draft.description = text.into(),
            TaskText::Hour => self.draft.time.hour = text.into(),
            TaskText::Minute => self.draft.time.minute = text.into(),
        }
        // A time alone means today.
        if self.has_time() && self.draft.date.is_none() {
            self.draft.date = Some(crate::calendar::today(now));
        }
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

    fn has_time(&self) -> bool {
        !self.draft.time.is_empty()
    }

    fn can_change(&self, entity: &Entity) -> bool {
        supports(entity, if self.id.is_some() { UPDATE } else { CREATE })
    }

    /// The moment of a task with a time.
    fn moment(&self, store: &Store) -> Option<DateTime<Local>> {
        let day = self.draft.date.filter(|_| self.has_time())?;
        Local.from_local_datetime(&day.and_time(self.draft.time.time(store))).earliest()
    }

    fn save(&self, store: &Store, entity: &Entity) -> Command {
        let draft = &self.draft;
        let new = self.id.is_none();
        let mut data = json!({});
        let description = draft.description.trim();
        if supports(entity, DESCRIPTION) && !(new && description.is_empty()) {
            data["description"] = if description.is_empty() { Value::Null } else { description.into() };
        }
        if let Some(at) = self.moment(store).filter(|_| supports(entity, DUE_TIME)) {
            data["due_datetime"] = at.to_rfc3339().into();
        } else if supports(entity, DUE_DATE | DUE_TIME) && !(new && draft.date.is_none()) {
            data["due_date"] = draft.date.map_or(Value::Null, |day| day.to_string().into());
        }
        let name = draft.name.trim();
        let service = if let Some(id) = &self.id {
            data["item"] = id.as_str().into();
            data["rename"] = name.into();
            // A task without a status keeps none until it is checked off.
            if draft.done != self.before.done {
                data["status"] = if draft.done { "completed" } else { "needs_action" }.into();
            }
            "update_item"
        } else {
            data["item"] = name.into();
            "add_item"
        };
        saving(call(&entity.id, service, data))
    }

    pub fn press(&mut self, store: &Store, button: TaskButton, now: f64) -> Step {
        let Some(entity) = store.get(&self.entity) else { return Step::Close };
        let today = crate::calendar::today(now);
        match button {
            TaskButton::Close => return Step::Close,
            // Beside the window: what has been typed must not be lost.
            TaskButton::Beside if self.draft == self.before && !self.waiting => return Step::Close,
            TaskButton::Beside => {}
            TaskButton::Done => self.draft.done = !self.draft.done,
            TaskButton::Half => self.draft.time.afternoon = !self.draft.time.afternoon,
            TaskButton::Save if self.waiting || self.draft == self.before || !self.can_change(entity) => {}
            TaskButton::Save if self.draft.name.trim().is_empty() => {
                self.error = format::text(store, "task.required").into();
            }
            TaskButton::Save => return Step::Send(self.save(store, entity)),
            TaskButton::Delete => {
                let Some(id) = self.id.as_ref().filter(|_| !self.waiting) else { return Step::Stay };
                let command = saving(call(&entity.id, "remove_item", json!({"item": [id]})));
                return Step::Ask(Effect::Send(command), format::text(store, "task.question").into());
            }
            TaskButton::Calendar => self.picker = Some(DayPicker::open(self.draft.date, today, None, true)),
        }
        Step::Stay
    }

    /// A button of the open calendar.
    pub fn pick(&mut self, store: &Store, button: PickerButton, index: usize, now: f64) {
        let Some(picker) = &mut self.picker else { return };
        match picker.press(store, button, index, crate::calendar::today(now)) {
            Pick::Stay => return,
            Pick::Cancel => {}
            Pick::Clear => {
                self.draft.date = None;
                self.draft.time = TypedTime::default();
            }
            Pick::Day(day) => self.draft.date = Some(day),
        }
        self.picker = None;
    }

    pub fn form(&self, store: &Store, entity: &Entity, now: f64) -> TaskForm {
        let text = |key| format::text(store, key).into();
        let draft = &self.draft;
        let new = self.id.is_none();
        let can_change = self.can_change(entity);
        let times = supports(entity, DUE_TIME);
        let half = if times { draft.time.half(store) } else { "" };
        let completed = self.completed.and_then(local).map(|at| {
            let this_year = at.year() == crate::calendar::today(now).year();
            let date = if this_year { format::short_date(store, &at) } else { format::medium_date(store, at.date_naive()) };
            let both = format::text(store, "both.short").replace("{date}", &date).replace("{time}", &format::time(store, &at));
            format!("{} {both}", format::text(store, "todo_done"))
        });
        TaskForm {
            title: text(if new { "todo_add" } else { "task.edit" }),
            list: format::name(entity, &Value::Null).into(),
            error: self.error.as_str().into(),
            name_label: format!("{}*", format::text(store, "task.name")).into(),
            name: draft.name.as_str().into(),
            done: draft.done,
            can_check: !new && can_change,
            can_change,
            completed: completed.unwrap_or_default().into(),
            has_description: supports(entity, DESCRIPTION),
            description_label: text("task.description"),
            description: draft.description.as_str().into(),
            hint: text("task.markdown"),
            has_date: times || supports(entity, DUE_DATE),
            has_time: times,
            due_label: text("task.due"),
            date: draft.date.map(|day| format::numeric_date(store, day)).unwrap_or_default().into(),
            hour: draft.time.hour.as_str().into(),
            minute: draft.time.minute.as_str().into(),
            half: half.into(),
            save: text(if new { "todo_add" } else { "task.save" }),
            can_save: can_change && !self.waiting && draft != &self.before,
            delete: if !new && supports(entity, DELETE) { text("task.delete") } else { "".into() },
            picker: self.picker.as_ref().map(|p| p.view(store)).unwrap_or_default(),
        }
    }

    pub fn days(&self, store: &Store, now: f64) -> Vec<FormDay> {
        self.picker.as_ref().map(|p| p.days(store, crate::calendar::today(now))).unwrap_or_default()
    }
}

/// The window waits for the answer to this.
fn saving(command: Command) -> Command {
    match command {
        Command::CallService { domain, service, data, .. } => Command::Change {
            message: json!({"type": "call_service", "domain": domain, "service": service, "service_data": data}),
            moves: None,
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Feed;

    fn noon() -> f64 {
        Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap().timestamp() as f64
    }

    fn store(language: &str, features: u64) -> Store {
        let mut store = Store::new(language);
        store.apply_states(&json!({"a": {"todo.a": {"s": "2", "a": {"supported_features": features, "friendly_name": "List"}}}}));
        let items = json!([
            {"uid": "1", "summary": "Milk", "status": "needs_action"},
            {"uid": "2", "summary": "Call", "status": "completed", "description": "Now", "due": "2026-12-25T21:05:00", "completed": "2025-12-22T10:00:00"},
            {"uid": "3", "summary": "Bread", "status": null, "due": "2026-12-05"},
        ]);
        store.apply_feed(Feed::Todo { entity: "todo.a".into() }, &json!({"items": items}), noon());
        store
    }

    fn open(store: &Store, index: usize) -> Editor {
        Editor::change(store, "todo.a", &store.tasks["todo.a"][index])
    }

    fn form(editor: &Editor, store: &Store) -> TaskForm {
        editor.form(store, store.get("todo.a").unwrap(), noon())
    }

    fn press(editor: &mut Editor, store: &Store, button: TaskButton) -> Step {
        editor.press(store, button, noon())
    }

    /// Service and data of what is sent.
    fn sent(step: Step) -> (String, Value) {
        match step {
            Step::Send(Command::Change { message, moves: None }) | Step::Ask(Effect::Send(Command::Change { message, moves: None }), _) => {
                assert_eq!((&message["type"], &message["domain"]), (&json!("call_service"), &json!("todo")));
                (message["service"].as_str().unwrap().into(), message["service_data"].clone())
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn shows_a_task() {
        let german = store("de", 127);
        let shown = form(&open(&german, 1), &german);
        assert_eq!((shown.title.as_str(), shown.list.as_str(), shown.name.as_str()), ("Eintrag bearbeiten", "List", "Call"));
        assert_eq!((shown.date.as_str(), shown.hour.as_str(), shown.minute.as_str(), shown.half.as_str()), ("25.12.2026", "21", "05", ""));
        assert_eq!(shown.completed, "Erledigt 22. Dez. 2025, 10:00");
        assert!(shown.done && !shown.can_save && shown.can_check);
        let english = store("en", 127);
        let shown = form(&open(&english, 1), &english);
        assert_eq!((shown.date.as_str(), shown.hour.as_str(), shown.half.as_str()), ("12/25/2026", "9", "PM"));
        assert_eq!(shown.completed, "Completed Dec 22, 2025, 10:00 AM");
        let shown = form(&open(&english, 2), &english);
        assert_eq!((shown.date.as_str(), shown.hour.as_str(), shown.minute.as_str()), ("12/5/2026", "", ""));

        // Only what the list can do.
        let simple = store("en", UPDATE);
        let shown = form(&open(&simple, 0), &simple);
        assert!(!shown.has_description && !shown.has_date && !shown.has_time && shown.delete.is_empty() && shown.can_change);
        let fixed = store("en", 0);
        let mut editor = open(&fixed, 0);
        editor.typed(TaskText::Name, "x", noon());
        assert!(!form(&editor, &fixed).can_save);
        assert_eq!(press(&mut editor, &fixed, TaskButton::Save), Step::Stay);
    }

    #[test]
    fn saves_a_task() {
        let store = store("en", 127);
        let mut editor = open(&store, 1);
        assert_eq!(press(&mut editor, &store, TaskButton::Save), Step::Stay, "nothing has changed");
        editor.typed(TaskText::Name, "  ", noon());
        assert_eq!(press(&mut editor, &store, TaskButton::Beside), Step::Stay);
        assert_eq!(press(&mut editor, &store, TaskButton::Save), Step::Stay);
        assert_eq!(form(&editor, &store).error, "Not all required fields are filled in");
        editor.typed(TaskText::Name, "Call back ", noon());
        editor.typed(TaskText::Description, "", noon());
        press(&mut editor, &store, TaskButton::Done);
        let (service, data) = sent(press(&mut editor, &store, TaskButton::Save));
        let at = Local.with_ymd_and_hms(2026, 12, 25, 21, 5, 0).unwrap().to_rfc3339();
        assert_eq!(service, "update_item");
        assert_eq!(data["status"], "needs_action");
        assert_eq!((&data["item"], &data["rename"], &data["description"]), (&json!("2"), &json!("Call back"), &Value::Null));
        assert_eq!(data["due_datetime"], json!(at));
        // Midnight and noon with 12 hours.
        for (afternoon, wanted) in [(false, "T00:05:00"), (true, "T12:05:00")] {
            editor.typed(TaskText::Hour, "12", noon());
            editor.draft.time.afternoon = afternoon;
            assert!(sent(press(&mut editor, &store, TaskButton::Save)).1["due_datetime"].as_str().unwrap().contains(wanted));
        }
        editor.wait();
        assert_eq!(press(&mut editor, &store, TaskButton::Save), Step::Stay, "only once");
        editor.failed("No");
        assert!(form(&editor, &store).error == "No" && !editor.is_waiting());

        press(&mut editor, &store, TaskButton::Calendar);
        editor.pick(&store, PickerButton::Clear, 0, noon());
        let data = sent(press(&mut editor, &store, TaskButton::Save)).1;
        assert!(data["due_date"].is_null() && data.as_object().unwrap().contains_key("due_date") && data.get("due_datetime").is_none());
        // Without a status it stays so.
        let mut editor = open(&store, 2);
        editor.typed(TaskText::Name, "Rolls", noon());
        let data = sent(press(&mut editor, &store, TaskButton::Save)).1;
        assert!(data.get("status").is_none() && data["due_date"] == "2026-12-05");
        let Step::Ask(_, question) = press(&mut editor, &store, TaskButton::Delete) else { panic!() };
        assert_eq!(question, "Do you want to delete this item?");
        assert_eq!(sent(press(&mut editor, &store, TaskButton::Delete)), ("remove_item".into(), json!({"entity_id": "todo.a", "item": ["3"]})));
    }

    #[test]
    fn adds_a_task() {
        let german = store("de", 127);
        let mut editor = Editor::add("todo.a", "Tee");
        let shown = form(&editor, &german);
        assert!(shown.title == "Eintrag hinzufügen" && shown.can_save && !shown.can_check && shown.delete.is_empty());
        assert_eq!(sent(press(&mut editor, &german, TaskButton::Save)), ("add_item".into(), json!({"entity_id": "todo.a", "item": "Tee"})));
        // A time alone means today.
        editor.typed(TaskText::Hour, "7", noon());
        assert_eq!(form(&editor, &german).date, "23.12.2026");
        assert!(sent(press(&mut editor, &german, TaskButton::Save)).1["due_datetime"].as_str().unwrap().starts_with("2026-12-23T07:00:00"));
    }

    #[test]
    fn a_day_can_be_picked() {
        let store = store("de", 127);
        let mut editor = open(&store, 0);
        press(&mut editor, &store, TaskButton::Calendar);
        let shown = form(&editor, &store);
        assert_eq!((shown.picker.picked.as_str(), shown.picker.month.as_str()), ("Datum auswählen", "Dezember 2026"));
        let days = editor.days(&store, noon());
        // December 2026 starts on a Tuesday.
        assert_eq!((days[0].text.as_str(), days[7].text.as_str(), days[8].text.as_str()), ("M", "", "1"));
        assert!(days[7 + 23].today && days[7 + 32].text.is_empty());
        editor.pick(&store, PickerButton::Next, 0, noon());
        editor.pick(&store, PickerButton::Day, 0, noon());
        assert_eq!(form(&editor, &store).picker.picked, "Datum auswählen", "not a day of this month");
        // January 2027 starts on a Friday.
        editor.pick(&store, PickerButton::Day, 4, noon());
        assert_eq!((form(&editor, &store).picker.picked.as_str(), form(&editor, &store).picker.year.as_str()), ("1. Jan. 2027", "2027"));
        editor.pick(&store, PickerButton::Cancel, 0, noon());
        assert!(form(&editor, &store).date.is_empty());
        press(&mut editor, &store, TaskButton::Calendar);
        editor.pick(&store, PickerButton::Today, 0, noon());
        editor.pick(&store, PickerButton::Choose, 0, noon());
        assert_eq!(sent(press(&mut editor, &store, TaskButton::Save)).1["due_date"], "2026-12-23");
    }
}
