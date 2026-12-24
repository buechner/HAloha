use haloha::MainWindow;
use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use serde_json::{Value, json};
use slint::ComponentHandle;
use slint::platform::WindowEvent;
use std::cell::RefCell;
use std::rc::Rc;

/// Adds, changes and deletes events of a calendar by touch and keyboard.
#[test]
fn events_can_be_changed() {
    let headless = Headless::install(800, 900, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent: Rc<RefCell<Vec<Value>>> = Default::default();
    let asked: Rc<RefCell<Vec<Feed>>> = Default::default();
    let (seen, feeds) = (sent.clone(), asked.clone());
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| match command {
        Command::Change { message, moves: None } => seen.borrow_mut().push(message),
        Command::Feeds(new) => *feeds.borrow_mut() = new,
        _ => {}
    });
    let handle = |event: Event| {
        app.borrow_mut().handle(event);
        app.borrow_mut().refresh();
        headless.update();
    };
    let answer = |result: Result<(), String>| handle(Event::Change { moves: None, result });
    let write = |text: &str| {
        for c in text.chars() {
            window.window().dispatch_event(WindowEvent::KeyPressed { text: c.into() });
            window.window().dispatch_event(WindowEvent::KeyReleased { text: c.into() });
        }
        headless.update();
    };
    let card = json!({"type": "calendar", "entities": ["calendar.a"], "initial_view": "listWeek", "show_add_event": true, "add_event_style": "header"});
    app.borrow_mut().handle(Event::Connected);
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config: json!({"views": [{"type": "panel", "cards": [card]}]}) });
    app.borrow_mut().handle(Event::StatesReset);
    handle(Event::States(json!({"a": {"calendar.a": {"s": "off", "a": {"supported_features": 7}}}})));
    let today = chrono::Local::now().date_naive();
    let feed = asked.borrow()[0].clone();
    let tomorrow = today + chrono::Days::new(1);
    let event = json!({"uid": "u", "recurrence_id": "r", "summary": "Tea", "start": today.to_string(), "end": tomorrow.to_string(), "rrule": "FREQ=DAILY"});
    handle(Event::Feed(feed, json!({"events": [event]})));

    // A new event for a whole day. The title has the cursor at once.
    headless.tap(759.0, 133.0);
    assert!(window.get_occasion_open());
    write("Cake");
    assert_eq!(window.get_occasion().name, "Cake");
    headless.tap(200.0, 492.0);
    assert!(window.get_occasion().all_day);
    headless.tap(630.0, 807.0);
    let message = sent.take().remove(0);
    assert_eq!((&message["type"], &message["event"]["summary"]), (&json!("calendar/event/create"), &json!("Cake")));
    // Another tap does not add it twice, and an error can be read.
    headless.tap(630.0, 807.0);
    assert!(sent.borrow().is_empty());
    answer(Err("No space".into()));
    assert_eq!(window.get_occasion().error, "No space");
    headless.tap(630.0, 835.0);
    assert_eq!(sent.take().len(), 1);
    answer(Ok(()));
    assert!(!window.get_occasion_open());

    // The details lead to the same window, and saving asks which events are meant.
    headless.tap(400.0, 224.0);
    assert!(window.get_event_open());
    headless.tap(600.0, 542.0);
    assert!(window.get_occasion_open() && !window.get_event_open());
    write("Tee");
    window.invoke_occasion_press(haloha::OccasionButton::Save, 0);
    headless.update();
    assert!(window.get_range_open() && sent.borrow().is_empty());
    window.invoke_range_answer(false);
    window.invoke_occasion_press(haloha::OccasionButton::Close, 0);
    headless.update();
    assert!(!window.get_range_open() && !window.get_occasion_open() && sent.borrow().is_empty());

    // Deletes this and all future ones.
    headless.tap(400.0, 224.0);
    headless.tap(505.0, 542.0);
    assert!(window.get_range_open() && !window.get_range().later);
    headless.tap(330.0, 477.0);
    assert!(window.get_range().later);
    headless.tap(509.0, 554.0);
    let message = sent.take().remove(0);
    assert_eq!(message, json!({"type": "calendar/event/delete", "entity_id": "calendar.a", "uid": "u", "recurrence_id": "r", "recurrence_range": "THISANDFUTURE"}));
    assert!(window.get_event_open(), "it closes when it is done");
    answer(Err("Not allowed".into()));
    assert_eq!(window.get_event().error, "Not allowed");
}
