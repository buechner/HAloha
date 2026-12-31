use haloha::MainWindow;
use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Only the rows near the visible area exist, and a tap still finds the right one.
#[test]
fn opens_the_last_entry_after_scrolling() {
    let headless = Headless::install(500, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let (tickets, feeds) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(vec![])));
    let (asked, last) = (tickets.clone(), feeds.clone());
    let app: Shared = app::start(&window, &config.display, move |command| match command {
        Command::Ask { ticket, .. } => asked.borrow_mut().push(ticket),
        Command::Feeds(feeds) => *last.borrow_mut() = feeds,
        _ => {}
    });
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
        // The state is behind its name.
        let item = window.get_sheet_items().row_data(0);
        let mut texts = item.iter().flat_map(|i| i.labels.iter().collect::<Vec<_>>()).skip_while(|l| l.text != "State");
        let title = texts.nth(1).map(|l| l.text.to_string()).unwrap_or_default();
        let open = window.get_sheet_open();
        window.invoke_close_event();
        headless.update();
        open.then_some(title)
    };
    // The heading covers the rows and takes the taps.
    assert_eq!((tap(20.0), tap(38.4 + 20.0)), (None, Some("n0".into())));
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
    assert_eq!((tap(20.0), tap(list.h - 20.0), tap(list.h - 60.0)), (None, Some("n79".into()), Some("n78".into())));

    // What caused something need not be on the dashboard. A tap opens it, and it stays up to date.
    let cause = json!({"when": now + 1.0, "entity_id": "sensor.a", "state": "new", "context_state": "on", "context_entity_id": "sensor.far"});
    handle(Event::Feed(Feed::logbook("sensor.a"), json!({"events": [cause]})));
    app.borrow_mut().refresh();
    headless.update();
    window.invoke_control(window.get_items().row_count() as i32, 0);
    for _ in 0..3 {
        for ticket in tickets.take() {
            handle(Event::Answer { ticket, result: Ok(json!([])) });
        }
    }
    app.borrow_mut().refresh();
    let far = Feed::Members { entities: vec!["sensor.far".into()] };
    assert!(window.get_sheet_open() && feeds.borrow().contains(&far));
    handle(Event::Feed(far.clone(), json!({"a": {"sensor.far": {"s": "on", "a": {"friendly_name": "Far"}, "lc": now, "lu": now}}})));
    app.borrow_mut().refresh();
    // The first area is the entry itself, and the next one the start of the chain.
    window.invoke_control(window.get_details_start() + window.get_details_items().row_count() as i32, 1);
    assert!(!window.get_sheet_open() && window.get_details_open());
    assert_eq!(window.get_details().name, "Far");
    assert!(feeds.borrow().contains(&far));
}
