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
use std::time::{Duration, Instant};

/// A long list scrolls while one of its tasks is held near the edge of the page or of the card.
#[test]
fn scrolls_while_a_task_is_moved() {
    let headless = Headless::install(400, 700, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::Change { message, .. } = command {
            seen.borrow_mut().push((message["uid"].clone(), message["previous_uid"].clone()));
        }
    });
    let show = |options: Value| {
        let mut card = json!({"type": "todo-list", "entity": "todo.a", "hide_completed": true});
        card.as_object_mut().unwrap().extend(options.as_object().unwrap().clone());
        let items: Vec<Value> = (1..=30).map(|i| json!({"uid": i.to_string(), "summary": format!("Task {i}"), "status": "needs_action"})).collect();
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"type": "sections", "sections": [{"cards": [card]}]}]}) });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {"todo.a": {"s": "30", "a": {"supported_features": 127}}}})));
        app.handle(Event::Feed(Feed::Todo { entity: "todo.a".into() }, json!({"items": items})));
        app.refresh();
        drop(app);
        headless.update();
    };
    let top = 700.0 - window.get_view_height();
    let list = || -> Item { window.get_above_items().iter().next().unwrap() };
    let reorder = || {
        let card = window.get_items().iter().chain(window.get_above_items().iter()).find(|i| i.kind == Kind::Canvas).unwrap();
        headless.tap(card.x + card.w - 41.0, top + card.y + 81.0 + 32.0);
        assert!(window.get_menu_open());
        window.invoke_choose(0);
        headless.update();
    };
    // Holds the finger still at the end until the list no longer moves.
    let hold = |from: (f32, f32), to: f32, done: &dyn Fn() -> bool| {
        headless.press(from.0, from.1);
        headless.update();
        for step in 1..=4 {
            headless.move_to(from.0, from.1 + (to - from.1) * step as f32 / 4.0);
            headless.update();
        }
        let start = Instant::now();
        while !done() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
            headless.update();
        }
        assert!(done(), "the list has not moved to its end");
        headless.update();
        headless.release(from.0, to);
        headless.update();
    };
    let wait = |ms| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            std::thread::sleep(Duration::from_millis(5));
            headless.update();
        }
    };
    let moved = |id: &str, above: Value| vec![(json!(id), above)];

    // The page scrolls.
    show(json!({}));
    reorder();
    let grip = list();
    assert_eq!(grip.kind, Kind::Grip);
    let x = grip.x + 24.0;
    let end = -(window.get_content_height() - window.get_view_height());
    assert!(end < -400.0);
    hold((x, top + grip.y + 10.0), 695.0, &|| window.get_scroll_y() <= end);
    assert_eq!(window.get_scroll_y(), end);
    assert_eq!(sent.take(), moved("1", json!("30")));
    wait(100);
    assert_eq!(window.get_scroll_y(), end, "it stops with the finger");
    hold((x, 695.0 - 60.0), top + 5.0, &|| window.get_scroll_y() >= 0.0);
    assert_eq!(sent.take()[0].1, Value::Null, "the first place");
    // In the middle, nothing scrolls.
    headless.press(x, 400.0);
    headless.move_to(x, 440.0);
    wait(100);
    headless.release(x, 440.0);
    assert_eq!(window.get_scroll_y(), 0.0);
    sent.take();

    // The list scrolls in its card, and the page stays.
    show(json!({"grid_options": {"rows": 6}}));
    reorder();
    let card = list();
    assert!(card.tall > card.h && card.grip_h > 0.0);
    let x = card.x + card.w - 37.0;
    let bottom = top + card.y + card.h;
    let shift = Instant::now();
    hold((x, top + card.y + card.grip_y + 10.0), bottom - 5.0, &|| shift.elapsed() > Duration::from_millis(3500));
    assert_eq!(sent.take(), moved("1", json!("30")));
    assert_eq!(window.get_scroll_y(), 0.0);
}
