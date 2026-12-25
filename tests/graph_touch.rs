use haloha::app::{self, Shared};
use haloha::client::Event;
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::history;
use haloha::{Item, Kind, MainWindow};
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A tap or a finger moving sideways shows values, and the legend hides lines.
#[test]
fn shows_values_and_hides_lines() {
    let headless = Headless::install(500, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, |_| ());
    let card = json!({"type": "history-graph", "entities": ["sensor.a", "sensor.b"], "hours_to_show": 1, "title": "Power"});
    let feed = history::feed(&card);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let sensor = |state: &str, name: &str| json!({"s": state, "a": {"unit_of_measurement": "W", "friendly_name": name}, "lc": now, "lu": now});
    // The filler makes the page high enough to scroll.
    let config = json!({"views": [{"cards": [{"type": "vertical-stack", "cards": [card, {"type": "markdown", "content": "Line\n\n".repeat(40)}]}]}]});
    let handle = |event| app.borrow_mut().handle(event);
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config });
    handle(Event::States(json!({"a": {"sensor.a": sensor("30", "First"), "sensor.b": sensor("900", "Second")}})));
    let point = |state: &str, minutes: f64| json!({"s": state, "a": {}, "lu": now - minutes * 60.0});
    let states = json!({"sensor.a": [point("10", 70.0), point("20", 40.0), point("30", 10.0)], "sensor.b": [point("900", 70.0)]});
    handle(Event::Feed(feed, json!({"states": states, "start_time": now - 3600.0, "end_time": now})));
    app.borrow_mut().refresh();
    headless.update();

    let top = 600.0 - window.get_view_height();
    let items = |kind: Kind| -> Vec<Item> { window.get_items().iter().filter(|i| i.kind == kind).collect() };
    let texts = |items: Vec<Item>| -> Vec<String> { items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect() };
    let values = || texts(window.get_above_items().iter().collect());
    let axis = || texts(items(Kind::Canvas));
    let wait = |ms: u64| {
        std::thread::sleep(Duration::from_millis(ms));
        headless.update();
    };
    let chart = items(Kind::Probe)[0].clone();
    let at = |share: f32| (chart.x + 40.0 + (chart.w - 40.0) * share, top + chart.y + chart.h / 2.0);

    // 40 minutes ago is the nearest change.
    let (x, y) = at(0.4);
    headless.tap(x, y);
    headless.update();
    let shown = values();
    assert!(shown.contains(&"First: 20 W".into()) && shown.contains(&"Second: 900 W".into()), "{shown:?}");

    // Moving sideways goes on to the next change, up and down scrolls.
    headless.press(x, y);
    wait(120);
    headless.move_to(x + 20.0, y);
    headless.move_to(at(0.83).0, y + 3.0);
    headless.update();
    assert!(values().contains(&"First: 30 W".into()), "{:?}", values());
    headless.release(at(0.83).0, y + 3.0);
    headless.update();
    assert!(!values().is_empty(), "the values stay when the finger is gone");
    assert_eq!(window.get_scroll_y(), 0.0);

    // A tap beside the chart ends it.
    headless.tap(chart.x + 5.0, top + chart.y - 12.0);
    headless.update();
    assert!(values().is_empty());

    let legend = items(Kind::Legend);
    let icon = |index: usize| (legend[index].x + 11.0, top + legend[index].y + 12.0);
    assert!(axis().contains(&"800".into()), "{:?}", axis());
    let (x, y) = icon(1);
    headless.tap(x, y);
    headless.update();
    assert!(!axis().contains(&"800".into()), "the axis fits what is left: {:?}", axis());
    headless.tap(at(0.4).0, at(0.4).1);
    headless.update();
    assert!(!values().iter().any(|t| t.starts_with("Second")), "{:?}", values());

    // A long press shows only this line, and a second one all of them.
    let hold = |(x, y): (f32, f32)| {
        headless.press(x, y);
        wait(120);
        wait(550);
        headless.release(x, y);
        headless.update();
    };
    hold(icon(1));
    // Around 900 W the axis has other steps than from 0 to 900.
    assert!(axis().contains(&"1,200".into()), "{:?}", axis());
    assert!(values().is_empty());
    hold(icon(1));
    assert!(axis().contains(&"800".into()), "{:?}", axis());
    assert!(!window.get_details_open());

    // The name shows details, as it does in Home Assistant.
    headless.tap(legend[0].x + 40.0, y);
    headless.update();
    assert!(window.get_details_open());
    window.invoke_close_details();
    headless.update();

    // The arrow beside the title opens the graph in a window of its own.
    let card = items(Kind::Canvas)[0].clone();
    headless.tap(card.x + card.w - 29.0, top + card.y + 37.0);
    headless.update();
    assert!(window.get_details_open());
    assert_eq!(window.get_details().name, "Power");
    assert_eq!(window.get_details_items().iter().filter(|i| i.kind == Kind::Probe).count(), 1);
    window.invoke_close_details();
    headless.update();
    assert!(!window.get_details_open());
}
