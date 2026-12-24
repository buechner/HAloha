use haloha::MainWindow;
use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Badges in one line, the footer and the buttons for the sidebar are not
/// items of the page. Each of them has to do what belongs to it.
#[test]
fn parts_outside_of_the_page_react() {
    let headless = Headless::install(400, 700, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { service, .. } = command {
            seen.borrow_mut().push(service);
        }
    });
    let call = |name: &str| json!({"action": "perform-action", "perform_action": format!("test.{name}")});
    let badges: Vec<Value> = (0..9).map(|i| json!({"type": "entity", "entity": "light.a", "show_name": true, "tap_action": call(&format!("badge{i}"))})).collect();
    let tile = |name: &str| json!({"type": "tile", "entity": "light.a", "tap_action": call(name), "grid_options": {"columns": 12}});
    // Cards behind the footer must not notice the touches.
    let many: Vec<Value> = (0..20).map(|_| tile("page")).collect();
    let view = json!({
        "badges": badges, "header": {"badges_wrap": "scroll"},
        "sections": [{"cards": many}],
        "footer": {"card": {"type": "entities", "entities": [{"type": "section"}, "light.a"]}},
    });
    let named = json!({"sections": [{"cards": [tile("main")]}], "sidebar": {"content_label": "Main", "sidebar_label": "Side", "sections": [{"cards": [tile("side")]}]}});
    app.borrow_mut().handle(Event::Connected);
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config: json!({"views": [view, named]}) });
    app.borrow_mut().handle(Event::States(json!({"a": {"light.a": {"s": "on", "a": {"friendly_name": "Lamp"}}}})));
    app.borrow_mut().refresh();
    headless.update();

    let top = 700.0 - window.get_view_height();
    let badge = |index: usize| {
        let item = window.get_strip_items().row_data(index).unwrap();
        (window.get_strip_x() + item.x + item.w / 2.0, top + window.get_strip_y() + 18.0)
    };
    let (x, y) = badge(1);
    headless.tap(x, y);
    assert_eq!(sent.take(), ["badge1"]);
    // Dragged to the left, a later badge is there.
    headless.press(300.0, y);
    for step in 1..=10 {
        std::thread::sleep(Duration::from_millis(20));
        headless.move_to(300.0 - 20.0 * step as f32, y);
        headless.update();
    }
    headless.release(100.0, y);
    // It rolls on for a while.
    std::thread::sleep(Duration::from_millis(1500));
    headless.update();
    headless.tap(x, y);
    let later = sent.take();
    assert!(later.len() == 1 && later[0] > "badge1".to_string(), "{later:?}");

    // The footer stays where it is while the page scrolls.
    let footer = window.get_above_items().iter().last().unwrap();
    assert!(footer.pinned);
    let left = (footer.x + 12.0, top + footer.y + 4.0);
    headless.tap(left.0, left.1);
    assert!(sent.take().is_empty(), "the footer lies above the cards");
    window.set_scroll_y(-200.0);
    headless.update();
    headless.tap(left.0, left.1);
    assert!(sent.take().is_empty());
    headless.tap(200.0, 300.0);
    assert_eq!(sent.take(), ["page"]);

    // The buttons at the bottom show the sidebar and the sections.
    window.invoke_select_view(1);
    headless.update();
    let tile = || {
        let item = window.get_items().iter().last().unwrap();
        headless.tap(item.x + 200.0, top + item.y + 28.0);
        sent.take()
    };
    assert_eq!(tile(), ["main"]);
    headless.tap(270.0, 660.0);
    headless.update();
    assert_eq!(tile(), ["side"]);
    headless.tap(130.0, 660.0);
    headless.update();
    assert_eq!(tile(), ["main"]);
}
