use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::{Kind, MainWindow, Typing};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// Changes dates and times in the entities card.
#[test]
fn times_can_be_typed_in_a_list() {
    let headless = Headless::install(400, 700, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nkeyboard = true\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { domain, service, data, .. } = command {
            let value = if data["date"].is_null() { &data["time"] } else { &data["date"] };
            seen.borrow_mut().push((format!("{domain}.{service}"), value.clone()));
        }
    });
    let show = |state: &str, clock: &str| {
        let card = json!({"type": "entities", "entities": ["input_datetime.a", "time.b", "light.c"]});
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card]}]}) });
        app.handle(Event::Profile(json!({"time_format": clock})));
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {
            "input_datetime.a": {"s": format!("2026-07-01 {state}"), "a": {"has_date": true, "has_time": true}},
            "time.b": {"s": state, "a": {}},
            "light.c": {"s": "off", "a": {}},
        }})));
        app.refresh();
        drop(app);
        headless.update();
    };
    show("08:30:00", "24");
    let top = 700.0 - window.get_view_height();
    let find = |kind: Kind, index: usize| {
        let item = window.get_items().iter().filter(|i| i.kind == kind).nth(index).unwrap();
        (item.x, top + item.y + item.h / 2.0, item.w)
    };
    let keys = |text: &str| {
        for key in text.chars() {
            headless.key(&key.to_string());
        }
        headless.update();
    };
    let service = |name: &str, value: &str| [(name.to_string(), json!(value))];
    let none = Vec::<(String, Value)>::new();

    // A tap on the hour chooses all of it. Another field ends it.
    let (x, y, _) = find(Kind::Time, 1);
    headless.tap(x + 36.0, y + 6.0);
    headless.update();
    assert!(Typing::get(&window).get_focused());
    keys("7");
    assert_eq!(sent.borrow().as_slice(), none, "not before it is complete");
    headless.tap(x + 88.0, y + 6.0);
    headless.update();
    assert_eq!(sent.take(), service("time.set_value", "07:30:00"));
    keys("5\n");
    assert_eq!(sent.take(), service("time.set_value", "08:05:00"));
    assert!(!Typing::get(&window).get_focused());

    // A tap beside the fields ends it as well. It opens nothing.
    let (x, y, _) = find(Kind::Time, 0);
    headless.tap(x + 36.0, y + 6.0);
    keys("23");
    headless.tap(200.0, 690.0);
    headless.update();
    // The keyboard is there now.
    headless.tap(200.0, top + 4.0);
    headless.update();
    assert_eq!(sent.take(), service("input_datetime.set_datetime", "23:30:00"));
    assert!(!Typing::get(&window).get_focused());
    headless.tap(x + 62.0, y);
    assert!(!window.get_details_open());

    // The date opens a calendar.
    let (x, y, w) = find(Kind::Day, 0);
    headless.tap(x + w / 2.0, y);
    assert_eq!(window.get_date().month, "July 2026");
    headless.tap(2.0, 698.0);
    assert!(!window.get_date().open);

    // What has been typed is not for the entity that comes to this place.
    let (x, y, _) = find(Kind::Time, 1);
    headless.tap(x + 36.0, y + 6.0);
    keys("9");
    let card = json!({"type": "entities", "entities": ["light.c", "time.b", "input_datetime.a"]});
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card]}]}) });
    app.borrow_mut().refresh();
    headless.update();
    headless.tap(200.0, top + 4.0);
    headless.update();
    assert!(sent.take().iter().all(|(service, _)| service == "time.set_value"));

    // Before and after noon.
    show("08:30:00", "12");
    let (x, y, _) = find(Kind::Time, 1);
    headless.tap(x + 150.0, y);
    assert_eq!(sent.take(), service("time.set_value", "20:30:00"));

    // The name still opens the details.
    let (x, y, _) = find(Kind::Row, 1);
    headless.tap(x + 70.0, y);
    assert!(window.get_details_open());
    assert_eq!(sent.take(), none);
}
