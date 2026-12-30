use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Item, Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (800.0, 600.0);

fn has(item: &Item, text: &str) -> bool {
    item.labels.iter().any(|l| l.text == text)
}

/// Starts, changes and ends the timers of a list by touch and keyboard.
#[test]
fn timers_can_be_used() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nkeyboard = true\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        assert!(!matches!(command, Command::OpenDashboard(_)), "the dashboard stays open");
        if let Command::CallService { service, mut data, .. } = command {
            assert_eq!(data.as_object_mut().unwrap().remove("entity_id"), Some(json!("timer_list.a")));
            seen.borrow_mut().push((service, data));
        }
    });
    let feed = |event: Value| {
        let mut app = app.borrow_mut();
        app.handle(Event::Feed(Feed::Timers { entity: "timer_list.a".into() }, event));
        app.refresh();
        drop(app);
        headless.update();
    };
    let paused = json!({"timer_id": "t1", "name": "Tea", "status": "paused", "created_duration": 240, "total_duration": 240, "paused_remaining": 95.2});
    {
        let card = json!({"type": "timer-list", "entity": "timer_list.a"});
        let light = json!({"type": "home-summary", "summary": "light", "tap_action": {"action": "navigate", "navigation_path": "/history?historyBack=1"}});
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card, {"type": "entity", "entity": "timer_list.a"}, light]}]}) });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {"timer_list.a": {"s": "1", "a": {"supported_features": 63, "friendly_name": "Kitchen"}}}})));
    }
    feed(json!({"type": "timers", "timers": [paused]}));
    let top = SIZE.1 - window.get_view_height();
    let tap = |x: f32, y: f32| {
        headless.tap(x, y);
        headless.update();
    };
    let keys = |text: &str| {
        for key in text.chars() {
            headless.key(&key.to_string());
        }
        headless.update();
    };
    let find = |text: &str| window.get_items().iter().find(|i| has(i, text)).unwrap_or_else(|| panic!("{text}"));
    let one = |name: &str, data: Value| [(name.to_string(), data)];

    // The buttons of a timer, from the right.
    let row = find("1:36");
    assert!(has(&row, "Tea (paused)"));
    for (at, service, data) in [
        (24.0, "cancel_timer", json!({"timer_id": "t1"})),
        (72.0, "unpause_timer", json!({"timer_id": "t1"})),
        (120.0, "add_time", json!({"timer_id": "t1", "duration": {"minutes": 1}})),
    ] {
        tap(row.x + row.w - at, top + row.y + 25.0);
        assert_eq!(sent.take(), one(service, data));
    }

    // A new timer: the name counts although the cursor is still in it.
    let small = |x: f32, y: f32| tap((SIZE.0 - 320.0) / 2.0 + 24.0 + x, 40.0 + 64.0 + y);
    let add = find("Add timer");
    tap(add.x + 100.0, top + add.y + 20.0);
    assert!(window.get_details_open() && window.get_details().name == "Add timer" && !window.get_details().back);
    assert_eq!(window.get_details_width(), 272.0);
    // The minutes.
    small(145.0, 50.0);
    keys("7");
    small(100.0, 122.0);
    keys("Egg");
    let start = window.get_details_items().iter().find(|i| has(i, "Start")).unwrap();
    // The keyboard may have moved the window.
    let lift = haloha::Typing::get(&window).get_lift();
    small(start.x + start.w / 2.0, start.y + 20.0 - lift);
    assert_eq!(sent.take(), one("create_timer", json!({"duration": {"hours": 0, "minutes": 7, "seconds": 0}, "name": "Egg"})));
    assert!(!window.get_details_open());

    // The next one starts from the beginning, and nothing is sent without a time.
    tap(add.x + 100.0, top + add.y + 20.0);
    let field = |kind: Kind| window.get_details_items().iter().find(|i| i.kind == kind).unwrap();
    assert_eq!((field(Kind::Time).secondary.as_str(), field(Kind::Input).value.as_str()), ("05", ""));
    small(145.0, 50.0);
    keys("0\n");
    small(start.x + start.w / 2.0, start.y + 20.0);
    assert!(sent.borrow().is_empty() && window.get_details_open());
    let cancel = window.get_details_items().iter().find(|i| has(i, "Cancel")).unwrap();
    small(cancel.x + 20.0, cancel.y + 20.0);
    assert!(!window.get_details_open() && sent.borrow().is_empty());

    // From the window of the list, it leads back to that.
    let card = window.get_items().iter().find(|i| has(i, "Kitchen")).unwrap();
    tap(card.x + 30.0, top + card.y + 30.0);
    assert!(window.get_details_open() && window.get_details().name == "Kitchen");
    let add = window.get_details_items().iter().find(|i| has(i, "Add timer")).unwrap();
    let left = (SIZE.0 - window.get_details_width()) / 2.0;
    tap(left + add.x + 100.0, 40.0 + 64.0 + add.y + 20.0);
    assert!(window.get_details().back && window.get_details().name == "Add timer");
    small(cancel.x + 20.0, cancel.y + 20.0);
    assert!(window.get_details_open() && window.get_details().name == "Kitchen");
    tap(5.0, 5.0);

    // Pages of Home Assistant itself do not replace the dashboard.
    let light = window.get_items().iter().find(|i| i.primary == "Lights").unwrap();
    tap(light.x + 60.0, top + light.y + 28.0);
    assert_eq!(window.get_toast(), "This page of Home Assistant cannot be opened here");

    // The list follows what happens.
    feed(json!({"type": "change", "event_type": "removed", "timer": paused}));
    find("No active timers");
}
