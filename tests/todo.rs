use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Kind, MainWindow, TaskButton};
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
        match command {
            Command::CallService { service, data, .. } => seen.borrow_mut().push((service, data["item"].clone())),
            Command::Change { message, .. } => {
                let name = message["service"].as_str().unwrap_or("move").to_string();
                let data = message.get("service_data").unwrap_or(&message).clone();
                seen.borrow_mut().push((name, data));
            }
            _ => {}
        }
    });
    let show = |options: Value| {
        let mut card = json!({"type": "todo-list", "entity": "todo.a"});
        card.as_object_mut().unwrap().extend(options.as_object().unwrap().clone());
        let config = json!({"views": [{"type": "sections", "sections": [{"cards": [card]}]}]});
        let items = json!([
            {"uid": "1", "summary": "Milk", "status": "needs_action", "description": "Two"},
            {"uid": "2", "summary": "Bread", "status": "completed"},
            {"uid": "3", "summary": "Salt", "status": "needs_action"},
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
    let (first, second) = (81.0 + 56.0 + 40.0, 81.0 + 56.0 + 81.6 + 46.4 + 21.0 + 48.0 + 23.0);
    tap(31.0, first);
    tap(31.0, second);
    assert_eq!(sent.take(), [("update_item".to_string(), json!("1")), ("update_item".to_string(), json!("2"))]);

    // The window of a task is 456 pixels high and in the middle.
    let form = |x: f32, y: f32| {
        headless.tap(16.0 + x, 122.0 + y);
        headless.update();
    };
    let (save, delete) = ((300.0, 420.0), (190.0, 420.0));
    let answer = |moves: Option<&str>, result: Result<(), &str>| {
        let mut app = app.borrow_mut();
        app.handle(Event::Change { moves: moves.map(String::from), result: result.map_err(String::from) });
        app.refresh();
        drop(app);
        headless.update();
    };
    tap(150.0, first);
    headless.update();
    assert!(window.get_task_open() && sent.borrow().is_empty());
    assert_eq!((window.get_task().name.as_str(), window.get_task().description.as_str()), ("Milk", "Two"));
    form(save.0, save.1);
    assert!(sent.borrow().is_empty(), "nothing has changed");
    // The name is selected, so typing replaces it.
    press("Cream");
    headless.tap(5.0, 5.0);
    assert!(window.get_task_open(), "what has been typed is not lost");
    form(34.0, 96.0);
    form(150.0, 220.0);
    press("\nThree");
    // Hours and minutes; letters and numbers that are too high are not taken.
    form(170.0, 340.0);
    press("x7");
    assert_eq!(window.get_task().hour, "7");
    form(238.0, 340.0);
    press("95");
    assert_eq!((window.get_task().minute.as_str(), window.get_task().half.as_str()), ("9", "AM"));
    form(300.0, 340.0);
    assert_eq!(window.get_task().half, "PM");
    // The calendar, where today is chosen.
    form(40.0, 340.0);
    assert!(window.get_task().picker.open);
    let bottom = 350.0 + 525.0 / 2.0;
    headless.tap(40.0 + 248.0, 350.0 - 525.0 / 2.0 + 125.0);
    headless.tap(40.0 + 278.0, bottom - 36.0);
    headless.update();
    assert!(!window.get_task().picker.open);
    form(save.0, save.1);
    form(save.0, save.1);
    let all = sent.take();
    assert_eq!(all.len(), 1, "sent only once");
    let (service, data) = &all[0];
    let today = chrono::Local::now().date_naive();
    assert_eq!((service.as_str(), &data["rename"], &data["status"]), ("update_item", &json!("Cream"), &json!("completed")));
    assert_eq!(data["description"], "Two\nThree");
    assert!(data["due_datetime"].as_str().unwrap().starts_with(&format!("{today}T19:09:00")), "{data}");
    // An error keeps the window open.
    answer(None, Err("List is locked"));
    assert!(window.get_task_open() && window.get_task().error == "List is locked");
    window.invoke_task_press(TaskButton::Save);
    answer(None, Ok(()));
    assert!(!window.get_task_open());
    sent.take();

    tap(150.0, first);
    headless.update();
    form(delete.0, delete.1);
    assert!(window.get_question().contains("delete this item") && sent.borrow().is_empty());
    window.invoke_answer(true);
    assert_eq!(sent.take(), [("remove_item".to_string(), json!({"entity_id": "todo.a", "item": ["1"]}))]);
    answer(None, Ok(()));
    assert!(!window.get_task_open());
    // Without changes, a tap beside the window closes it.
    tap(150.0, first);
    headless.tap(5.0, 5.0);
    assert!(!window.get_task_open());

    // Tasks can be moved after this has been chosen in the menu.
    let reorder = || {
        tap(card.w - 41.0, 81.0 + 32.0);
        assert!(window.get_menu_open());
        window.invoke_choose(0);
        headless.update();
    };
    let drag = |from: f32, to: f32| {
        let x = card.x + card.w - 37.0;
        headless.press(x, top + card.y + from);
        for step in 1..=4 {
            headless.move_to(x, top + card.y + from + (to - from) * step as f32 / 4.0);
            headless.update();
        }
        headless.release(x, top + card.y + to);
        headless.update();
    };
    let order = || app.borrow().tasks("todo.a").join(" ");
    let third = first + 40.8 + 23.2;
    drag(first, third + 20.0);
    assert!(sent.borrow().is_empty(), "there are no handles yet");
    reorder();
    drag(first, third + 20.0);
    assert_eq!(sent.take(), [("move".to_string(), json!({"type": "todo/item/move", "entity_id": "todo.a", "uid": "1", "previous_uid": "3"}))]);
    assert_eq!(order(), "Bread Salt Milk");
    answer(Some("todo.a"), Err("No"));
    assert_eq!((order().as_str(), window.get_toast().as_str()), ("Milk Bread Salt", "No"));
    drag(third, first - 30.0);
    assert_eq!(sent.take(), [("move".to_string(), json!({"type": "todo/item/move", "entity_id": "todo.a", "uid": "3"}))]);
    answer(Some("todo.a"), Ok(()));
    assert_eq!(order(), "Salt Milk Bread");
    reorder();
    assert!(window.get_above_items().row_count() == 0);
    show(json!({}));

    // The other menu asks first.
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

    // Also moving tasks, after the list has been scrolled.
    reorder();
    headless.press(card.x + 150.0, top + card.y + 200.0);
    for y in [180.0, 160.0, 140.0] {
        std::thread::sleep(std::time::Duration::from_millis(60));
        headless.move_to(card.x + 150.0, top + card.y + y);
        headless.update();
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    headless.release(card.x + 150.0, top + card.y + 140.0);
    headless.update();
    sent.take();
    drag(third - 60.0, first - 100.0);
    assert_eq!(sent.take(), [("move".to_string(), json!({"type": "todo/item/move", "entity_id": "todo.a", "uid": "3"}))]);

    // A card for some days asks for the date of a new task.
    show(json!({"due_date_period": {"calendar": {"period": "week"}}}));
    tap(100.0, line);
    press("Tea");
    tap(plus, line);
    headless.update();
    assert!(window.get_task_open() && window.get_task().name == "Tea" && sent.borrow().is_empty());
    form(save.0, save.1);
    assert_eq!(sent.take(), [("add_item".to_string(), json!({"entity_id": "todo.a", "item": "Tea"}))]);
    answer(None, Ok(()));

    show(json!({"item_tap_action": "toggle"}));
    tap(150.0, first);
    assert_eq!(sent.take(), [("update_item".to_string(), json!("1"))]);
}
