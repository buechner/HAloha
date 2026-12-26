use haloha::app::{self, Shared};
use haloha::client::Event;
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::history;
use haloha::{Item, Kind, MainWindow};
use serde_json::{Map, Value, json};
use slint::{ComponentHandle, Model};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A long legend has a button that shows all of it, and less of it again.
#[test]
fn opens_and_closes_a_long_legend() {
    let headless = Headless::install(500, 900, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, |_| ());
    let ids: Vec<String> = (0..15).map(|i| format!("sensor.s{i}")).collect();
    let card = json!({"type": "history-graph", "entities": ids, "hours_to_show": 1});
    let feed = history::feed(&card);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let handle = |event| app.borrow_mut().handle(event);
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card]}]}) });
    let all = |value: &dyn Fn(usize) -> Value| -> Value { ids.iter().enumerate().map(|(i, id)| (id.clone(), value(i))).collect::<Map<_, _>>().into() };
    handle(Event::States(json!({"a": all(&|i| {
        json!({"s": "5", "a": {"unit_of_measurement": "W", "friendly_name": format!("Number {i}")}, "lc": now, "lu": now})
    })})));
    let states = all(&|i| json!([{"s": i.to_string(), "a": {}, "lu": now - 4000.0}]));
    handle(Event::Feed(feed, json!({"states": states, "start_time": now - 3600.0, "end_time": now})));
    app.borrow_mut().refresh();
    headless.update();

    let top = 900.0 - window.get_view_height();
    let items = |kind: Kind| -> Vec<Item> { window.get_items().iter().filter(|i| i.kind == kind).collect() };
    let count = || items(Kind::Legend).len();
    let height = || items(Kind::Canvas)[0].h;
    let button = || -> (Item, String) {
        let item = items(Kind::Canvas).pop().unwrap();
        let text = item.labels.iter().next().map(|l| l.text.to_string()).unwrap_or_default();
        (item, text)
    };
    let press = || {
        let (item, _) = button();
        headless.tap(item.x + item.w / 2.0, top + item.y + item.h / 2.0);
        headless.update();
    };
    let (few, low) = (count(), height());
    assert!((4..15).contains(&few), "{few}");
    assert_eq!(button().1, format!("More ({})", 15 - few));

    press();
    assert_eq!((count(), button().1.as_str()), (15, "Less"));
    assert!(height() > low, "the card grows with its legend");

    // A long press that shows only one line does not close it.
    let first = items(Kind::Legend)[0].clone();
    let (x, y) = (first.x + 11.0, top + first.y + 12.0);
    headless.press(x, y);
    for ms in [120, 550] {
        std::thread::sleep(Duration::from_millis(ms));
        headless.update();
    }
    headless.release(x, y);
    headless.update();
    assert_eq!((count(), button().1.as_str()), (15, "Less"));

    press();
    assert_eq!((count(), height()), (few, low));
}
