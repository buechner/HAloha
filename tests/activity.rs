use haloha::MainWindow;
use haloha::app::{self, Shared};
use haloha::client::Event;
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Only the rows near the visible area exist, and a tap still finds the right one.
#[test]
fn opens_the_last_entry_after_scrolling() {
    let headless = Headless::install(500, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, |_| {});
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let handle = |event| app.borrow_mut().handle(event);
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "logbook", "entities": ["sensor.a"]}]}]}) });
    handle(Event::States(json!({"a": {"sensor.a": {"s": "x", "a": {}, "lc": now, "lu": now}}})));
    let events: Vec<Value> = (0..80).map(|i| json!({"when": now - f64::from(i), "entity_id": "sensor.a", "state": format!("n{i}")})).collect();
    handle(Event::Feed(Feed::logbook("sensor.a"), json!({"events": events})));
    app.borrow_mut().refresh();
    headless.update();

    let list = window.get_above_items().row_data(0).unwrap();
    let top = 600.0 - window.get_view_height() + list.y;
    let tap = |y: f32| {
        headless.tap(250.0, top + y);
        headless.update();
        let title = window.get_event().title.to_string();
        let open = window.get_event_open();
        window.invoke_close_event();
        headless.update();
        open.then_some(title)
    };
    // The heading covers the rows and takes the taps.
    assert_eq!((tap(20.0), tap(38.4 + 20.0)), (None, Some("N0".into())));
    for _ in 0..30 {
        headless.press(250.0, top + 350.0);
        for step in 1..=10 {
            headless.move_to(250.0, top + 350.0 - 30.0 * step as f32);
            headless.update();
        }
        headless.release(250.0, top + 50.0);
        std::thread::sleep(Duration::from_millis(20));
        headless.update();
    }
    std::thread::sleep(Duration::from_millis(600));
    headless.update();
    assert_eq!((tap(20.0), tap(list.h - 20.0), tap(list.h - 60.0)), (None, Some("N79".into()), Some("N78".into())));
}
