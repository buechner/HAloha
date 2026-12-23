use hm_small::app::{self, Shared};
use hm_small::client::{Command, Event};
use hm_small::config::Config;
use hm_small::headless::Headless;
use hm_small::{Item, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// A card with an action for a double tap waits for the second tap. All
/// others react at once.
#[test]
fn tells_double_taps_from_single_ones() {
    let headless = Headless::install(800, 600, 1).unwrap();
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
    let tile = |more: Value| {
        let mut card = json!({"type": "tile", "entity": "light.a", "tap_action": call("tap"), "icon_tap_action": call("icon")});
        card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        card
    };
    let cards = json!([
        tile(json!({"double_tap_action": call("double"), "hold_action": call("hold")})),
        tile(json!({})),
        tile(json!({"icon_double_tap_action": call("icon_double")})),
        tile(json!({"double_tap_action": {"action": "none"}})),
        {"type": "shortcut", "label": "Only double", "double_tap_action": call("only")},
    ]);
    let config = json!({"views": [{"cards": [{"type": "vertical-stack", "cards": cards}]}]});
    // Without a connection, a message moves the page down.
    app.borrow_mut().handle(Event::Connected);
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config });
    app.borrow_mut().handle(Event::States(json!({"a": {"light.a": {"s": "on", "a": {}}}})));
    app.borrow_mut().refresh();
    headless.update();

    let items: Vec<Item> = window.get_items().iter().collect();
    let top = 600.0 - window.get_view_height();
    let text = |index: usize| (items[index].x + items[index].w - 30.0, top + items[index].y + 28.0);
    let icon = |index: usize| (items[index].x + 28.0, top + items[index].y + 28.0);
    let tap = |(x, y): (f32, f32)| headless.tap(x, y);
    let wait = |ms: u64| {
        std::thread::sleep(Duration::from_millis(ms));
        headless.update();
    };

    tap(text(0));
    assert!(sent.borrow().is_empty(), "a second tap may follow");
    wait(300);
    assert_eq!(sent.take(), ["tap"]);
    tap(text(0));
    wait(100);
    tap(text(0));
    assert_eq!(sent.take(), ["double"]);
    wait(300);
    assert!(sent.borrow().is_empty(), "the first tap is part of the double tap");

    // Too slow, and then three in a row.
    tap(text(0));
    wait(300);
    tap(text(0));
    wait(300);
    assert_eq!(sent.take(), ["tap", "tap"]);
    (0..3).for_each(|_| tap(text(0)));
    wait(300);
    assert_eq!(sent.take(), ["double", "tap"]);

    // The icon and the rest of the tile are different targets.
    tap(icon(0));
    assert_eq!(sent.take(), ["icon"]);
    tap(icon(2));
    tap(icon(2));
    assert_eq!(sent.take(), ["icon_double"]);
    tap(text(0));
    tap(icon(2));
    assert_eq!(sent.take(), ["tap"]);
    wait(300);
    assert_eq!(sent.take(), ["icon"]);

    // Nothing to wait for.
    for index in [1, 3] {
        tap(text(index));
        tap(text(index));
        assert_eq!(sent.take(), ["tap", "tap"]);
    }
    tap(text(4));
    wait(300);
    assert!(sent.borrow().is_empty());
    tap(text(4));
    tap(text(4));
    assert_eq!(sent.take(), ["only"]);

    let (x, y) = text(0);
    headless.press(x, y);
    wait(600);
    headless.release(x, y);
    wait(300);
    assert_eq!(sent.take(), ["hold"]);
}
