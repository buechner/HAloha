use haloha::app::{self, Shared};
use haloha::client::Event;
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::history;
use haloha::{Item, Kind, MainWindow};
use i_slint_core::input::TouchPhase;
use i_slint_core::lengths::LogicalPoint;
use i_slint_core::platform::{InternalEvent, WindowEvent};
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Two fingers zoom a graph, without a tap before or after that.
#[test]
fn two_fingers_zoom_a_graph() {
    let headless = Headless::install(500, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, |_| ());
    let card = json!({"type": "history-graph", "entities": ["sensor.a"], "hours_to_show": 1, "title": "Power"});
    let feed = history::feed(&card);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    // The filler makes the page high enough to scroll.
    let config = json!({"views": [{"cards": [{"type": "vertical-stack", "cards": [card, {"type": "markdown", "content": "Line\n\n".repeat(40)}]}]}]});
    let handle = |event| app.borrow_mut().handle(event);
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config });
    handle(Event::States(json!({"a": {"sensor.a": {"s": "30", "a": {"unit_of_measurement": "W"}, "lc": now, "lu": now}}})));
    let point = |state: &str, minutes: f64| json!({"s": state, "a": {}, "lu": now - minutes * 60.0});
    let states = json!({"sensor.a": [point("10", 70.0), point("20", 40.0), point("30", 10.0)]});
    handle(Event::Feed(feed, json!({"states": states, "start_time": now - 3600.0, "end_time": now})));
    app.borrow_mut().refresh();
    headless.update();

    let top = 600.0 - window.get_view_height();
    let items = |kind: Kind| -> Vec<Item> { window.get_items().iter().filter(|i| i.kind == kind).collect() };
    let part = || items(Kind::Zoom).first().map(|i| (i.slider_least, i.slider_most));
    let touch = |id: i32, phase, x: f32, y: f32| {
        let event = InternalEvent::Touch { id, position: LogicalPoint::new(x, y), phase, event_time: None, history: Default::default() };
        window.window().dispatch_event(WindowEvent::internal(event));
        headless.update();
    };
    let wait = |ms| {
        std::thread::sleep(Duration::from_millis(ms));
        headless.update();
    };
    let quiet = || window.get_above_items().row_count() == 0 && window.get_scroll_y() == 0.0;
    let chart = items(Kind::Probe)[0].clone();
    let y = top + chart.y + 40.0;
    // Both fingers move at once, in small steps.
    let pinch = |middle: f32, from: f32, to: f32| {
        let x = chart.x + chart.w * middle;
        touch(0, TouchPhase::Started, x - from, y);
        // The page has passed the first finger on by then.
        wait(120);
        touch(1, TouchPhase::Started, x + from, y);
        assert!(quiet(), "the second finger ends no tap");
        for step in 1..=50 {
            let apart = from + (to - from) * step as f32 / 50.0;
            touch(0, TouchPhase::Moved, x - apart, y);
            touch(1, TouchPhase::Moved, x + apart, y);
        }
        touch(1, TouchPhase::Ended, x + to, y);
        wait(120);
        touch(0, TouchPhase::Ended, x - to, y);
        wait(200);
        assert!(quiet(), "the last finger is no tap");
    };
    assert_eq!(part(), None);

    // In the middle of the graph, and then at a quarter of what is shown.
    pinch(0.5, 40.0, 100.0);
    let (start, end) = part().unwrap();
    // On a Mac, steps are those of a trackpad, which add up to more.
    let expected = if cfg!(target_os = "macos") { 25.0..33.0 } else { 40.0..48.0 };
    assert!((start + end - 100.0).abs() < 0.5 && expected.contains(&(end - start)), "{start} {end}");
    if let Some(path) = std::env::var_os("PINCH_SHOT") {
        headless.save(path.as_ref()).unwrap();
    }
    pinch(0.25, 40.0, 80.0);
    let (first, last) = part().unwrap();
    let kept = |start: f32, end: f32| start + (end - start) * 0.25;
    assert!(last - first < (end - start) * 0.7 && (kept(first, last) - kept(start, end)).abs() < 0.5, "{first} {last}");

    // All of it again, and the page is not blocked.
    for _ in 0..3 {
        pinch(0.5, 120.0, 10.0);
    }
    assert_eq!(part(), None);
    let x = chart.x + chart.w * 0.6;
    touch(0, TouchPhase::Started, x, y);
    wait(120);
    touch(0, TouchPhase::Ended, x, y);
    assert!(window.get_above_items().row_count() > 0, "a tap shows values as before");
}
