use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::{Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// Opens the calendar of a tile and chooses another day.
#[test]
fn the_day_of_an_entity_can_be_changed() {
    let headless = Headless::install(400, 900, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { domain, service, data, .. } = command {
            seen.borrow_mut().push((format!("{domain}.{service}"), data["date"].clone()));
        }
    });
    let show = |state: &str| {
        let card = json!({"type": "tile", "entity": "date.a", "features": [{"type": "date-set"}]});
        let config = json!({"views": [{"type": "sections", "sections": [{"cards": [card]}]}]});
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {"date.a": {"s": state, "a": {}}}})));
        app.refresh();
        drop(app);
        headless.update();
    };
    // The bar above the page is there when its height is known.
    show("2026-07-01");
    let button = window.get_items().iter().find(|i| i.kind == Kind::Option).expect("a button");
    let top = 900.0 - window.get_view_height();
    let (x, y) = (button.x + button.w / 2.0, top + button.y + button.h / 2.0);
    // The calendar opens below the button.
    let (left, below) = ((400.0f32 - 320.0) / 2.0, y + button.h / 2.0 + 8.0);
    let left = left.min(x - 160.0).max(8.0);
    let day = |column: f32, week: f32| headless.tap(left + 40.0 + 40.0 * column, below + 84.0 + 41.0 + 54.0 + 37.0 + 42.0 * week);

    headless.tap(x, y);
    assert!(window.get_date().open);
    assert_eq!(window.get_date().month, "July 2026");
    assert!(!window.get_date().clears);
    // Weeks begin with a Sunday, so the 9th is a Thursday in the second one.
    day(4.0, 1.0);
    assert!(window.get_date().open && sent.borrow().is_empty());
    headless.tap(left + 320.0 - 42.0, below + 84.0 + 41.0 + 54.0 + 37.0 + 5.0 * 42.0 + 99.0 - 36.0);
    assert!(!window.get_date().open);
    assert_eq!(sent.take(), [("date.set_value".to_string(), json!("2026-07-09"))]);

    // A tap beside the calendar changes nothing.
    headless.tap(x, y);
    assert!(window.get_date().open);
    headless.tap(x, below - 20.0 - button.h - 20.0);
    assert!(!window.get_date().open);
    // Nor can a day be chosen without a connection to the entity.
    show("unavailable");
    headless.tap(x, y);
    assert!(!window.get_date().open);
    assert_eq!(sent.take(), Vec::<(String, Value)>::new());
}
