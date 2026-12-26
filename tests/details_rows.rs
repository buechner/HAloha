use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Item, Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// Uses what the window with the details has below the state.
#[test]
fn timers_and_updates_can_be_used() {
    let headless = Headless::install(700, 480, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let asked = Rc::new(RefCell::new(vec![]));
    let (seen, feeds) = (sent.clone(), asked.clone());
    let app: Shared = app::start(&window, &config.display, move |command| match command {
        Command::CallService { service, data, .. } => seen.borrow_mut().push((service, data)),
        Command::Feeds(wanted) => *feeds.borrow_mut() = wanted,
        _ => {}
    });
    let tile = |entity: &str| json!({"type": "tile", "entity": entity});
    let config = json!({"views": [{"type": "panel", "cards": [{"type": "vertical-stack", "cards": [tile("timer.a"), tile("update.a"), tile("group.a")]}]}]});
    let handle = |event| {
        let mut app = app.borrow_mut();
        app.handle(event);
        app.refresh();
        drop(app);
        headless.update();
    };
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config });
    handle(Event::States(json!({"a": {
        "timer.a": {"s": "idle", "a": {"duration": "0:05:00"}},
        "update.a": {"s": "on", "a": {"title": "A", "installed_version": "1", "latest_version": "2", "supported_features": 25}},
        "group.a": {"s": "on", "a": {"entity_id": ["light.b", "sensor.c"]}},
    }})));
    let top = 480.0 - window.get_view_height();
    let tiles: Vec<Item> = window.get_items().iter().filter(|i| i.kind == Kind::Tile).collect();
    let open = |index: usize| {
        headless.tap(300.0, top + tiles[index].y + 28.0);
        headless.update();
        assert!(window.get_details_open());
    };
    // Where something of the window is on the screen, if the window is not scrolled.
    let place = |kind: Kind| {
        let item = window.get_details_items().iter().filter(|i| i.kind == kind).last().unwrap();
        let left = (700.0 - window.get_details_width()) / 2.0;
        (item, left)
    };

    // What is typed counts at once, also if the next tap is the button.
    open(0);
    let (field, left) = place(Kind::Time);
    let start = |sent: &RefCell<Vec<(String, Value)>>| sent.take().into_iter().map(|(service, data)| (service, data["duration"].clone())).collect::<Vec<_>>();
    let height = 64.0 + 168.0 + window.get_details_height() + 12.0;
    let y = 40.0f32.min((480.0 - height) / 2.0) + 64.0 + 168.0 + field.y;
    headless.tap(left + field.x + 88.0, y + 34.0);
    headless.update();
    headless.key("7");
    headless.tap(left + field.x + 152.0, y + 34.0);
    headless.update();
    headless.key("9");
    headless.update();
    headless.tap(350.0, y + 56.0 + 24.0 + 16.0);
    headless.update();
    assert_eq!(start(&sent), [("start".to_string(), json!({"hours": 0, "minutes": 7, "seconds": 9}))]);
    window.invoke_close_details();
    headless.update();
    open(0);
    assert_eq!(place(Kind::Time).0.secondary, "05", "a new window begins with the usual duration");
    window.invoke_close_details();
    headless.update();

    // The buttons of an update are at the lower edge, however long the text is.
    open(1);
    let notes = Feed::ReleaseNotes { entity: "update.a".into() };
    assert_eq!(asked.borrow().as_slice(), std::slice::from_ref(&notes));
    handle(Event::Feed(notes, json!({"release_notes": "New\n\n".repeat(60)})));
    assert!(window.get_details_height() > 1000.0);
    let bottom = 480.0 - 8.0;
    let (switch, left) = place(Kind::Switch);
    headless.tap(left + switch.x + 24.0, bottom - 72.0 - 24.0);
    headless.update();
    assert_eq!(place(Kind::Switch).0.toggle, 2);
    headless.tap(left + window.get_details_width() - 30.0, bottom - 36.0);
    headless.update();
    assert_eq!(sent.take(), [("install".to_string(), json!({"entity_id": "update.a", "backup": true}))]);
    // The text scrolls behind them.
    headless.press(350.0, 300.0);
    for step in 1..=10 {
        headless.move_to(350.0, 300.0 - 15.0 * step as f32);
        headless.update();
    }
    headless.release(350.0, 150.0);
    headless.update();
    headless.tap(left + window.get_details_width() - 30.0, bottom - 36.0);
    headless.update();
    assert_eq!(sent.take().len(), 1);
    window.invoke_close_details();
    headless.update();
    assert!(asked.borrow().is_empty());

    // The members of a group need not be in the dashboard.
    open(2);
    let members = Feed::Members { entities: vec!["light.b".into(), "sensor.c".into()] };
    assert_eq!(asked.borrow().as_slice(), std::slice::from_ref(&members));
    let rows = || window.get_details_items().iter().filter(|i| i.kind == Kind::Row).count();
    assert_eq!(rows(), 1);
    handle(Event::Feed(members, json!({"a": {"light.b": {"s": "on", "a": {}}, "sensor.c": {"s": "3", "a": {}}}})));
    assert_eq!(rows(), 3);
}
