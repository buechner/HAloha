use hm_small::app::{self, Shared};
use hm_small::client::{Command, Event};
use hm_small::config::Config;
use hm_small::headless::Headless;
use hm_small::store::Feed;
use hm_small::{Kind, MainWindow};
use serde_json::{Value, json};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// Checks off, adds and removes tasks by touch and keyboard.
#[test]
fn a_list_can_be_used() {
    let headless = Headless::install(400, 700, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { service, data, .. } = command {
            seen.borrow_mut().push((service, data["item"].clone()));
        }
    });
    let show = |options: Value| {
        let mut card = json!({"type": "todo-list", "entity": "todo.a"});
        card.as_object_mut().unwrap().extend(options.as_object().unwrap().clone());
        let config = json!({"views": [{"type": "sections", "sections": [{"cards": [card]}]}]});
        let items = json!([
            {"uid": "1", "summary": "Milk", "status": "needs_action", "description": "Two"},
            {"uid": "2", "summary": "Bread", "status": "completed"},
        ]);
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {"todo.a": {"s": "1", "a": {"supported_features": 127}}}})));
        app.handle(Event::Feed(Feed::Todo { entity: "todo.a".into() }, json!({"items": items})));
        app.refresh();
        drop(app);
        headless.update();
    };
    let press = |text: &str| {
        for c in text.chars() {
            window.window().dispatch_event(WindowEvent::KeyPressed { text: c.into() });
            window.window().dispatch_event(WindowEvent::KeyReleased { text: c.into() });
        }
        headless.update();
    };
    let top = 700.0 - window.get_view_height();

    show(json!({}));
    let card = window.get_items().row_data(0).unwrap();
    let field = window.get_items().iter().find(|i| i.kind == Kind::Entry).unwrap();
    let tap = |x: f32, y: f32| headless.tap(card.x + x, top + card.y + y);
    let (line, plus) = (field.y - card.y + 28.0, card.w - 49.0);

    // The line to add a task.
    tap(100.0, line);
    press("Eggs");
    press("\n");
    assert_eq!(sent.take(), [("add_item".to_string(), json!("Eggs"))]);
    press("Jam");
    tap(plus, line);
    assert_eq!(sent.take(), [("add_item".to_string(), json!("Jam"))]);
    press("  ");
    tap(plus, line);
    assert!(sent.borrow().is_empty(), "nothing to add");

    // Below the heading: the first task, and after another heading the second one.
    let (first, second) = (81.0 + 56.0 + 40.0, 81.0 + 56.0 + 81.6 + 21.0 + 48.0 + 23.0);
    tap(31.0, first);
    tap(31.0, second);
    assert_eq!(sent.take(), [("update_item".to_string(), json!("1")), ("update_item".to_string(), json!("2"))]);
    tap(150.0, first);
    assert!(window.get_event_open() && sent.borrow().is_empty());
    let event = window.get_event();
    assert_eq!((event.title.as_str(), event.lines.as_str(), event.description.as_str()), ("Milk", "Active", "Two"));
    window.invoke_close_event();
    assert!(!window.get_event_open());

    // The menus: one is not available yet, the other one asks first.
    tap(card.w - 41.0, 81.0 + 32.0);
    assert!(window.get_menu_open());
    window.invoke_choose(0);
    assert_eq!(window.get_toast(), "Items cannot be reordered here yet");
    for yes in [false, true] {
        tap(card.w - 41.0, second - 47.0);
        // The entry is below its button.
        tap(card.w - 100.0, second - 47.0 + 24.0 + 25.0);
        assert!(!window.get_menu_open() && window.get_question().contains("1 item will be"));
        assert!(sent.borrow().is_empty());
        window.invoke_answer(yes);
    }
    assert_eq!(sent.take(), [("remove_item".to_string(), json!(["2"]))]);

    // Everything works the same while the list scrolls.
    show(json!({"grid_options": {"rows": 4}}));
    assert_eq!(window.get_items().row_count(), 0);
    tap(100.0, line);
    press("Tea");
    press("\n");
    tap(100.0, line);
    press("Oil");
    tap(plus, line);
    tap(31.0, first);
    let expected = [("add_item", json!("Tea")), ("add_item", json!("Oil")), ("update_item", json!("1"))];
    assert_eq!(sent.take(), expected.map(|(name, item)| (name.to_string(), item)));

    show(json!({"item_tap_action": "toggle"}));
    tap(150.0, first);
    assert_eq!(sent.take(), [("update_item".to_string(), json!("1"))]);
}
