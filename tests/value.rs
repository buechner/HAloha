use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::{Kind, MainWindow, Typing};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// Changes numbers, selections and texts in the entities card.
#[test]
fn values_can_be_changed_in_a_list() {
    let headless = Headless::install(400, 700, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nkeyboard = true\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { domain, service, data, .. } = command {
            let value = if data["option"].is_null() { &data["value"] } else { &data["option"] };
            seen.borrow_mut().push((format!("{domain}.{service}"), value.clone()));
        }
    });
    {
        let card = json!({"type": "entities", "entities": ["number.box", "number.slide", "input_select.a", "input_text.a", "text.short"]});
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card]}, {"cards": []}]}) });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {
            "number.box": {"s": "42", "a": {"mode": "box", "min": 0, "max": 100, "step": 0.5}},
            "number.slide": {"s": "20", "a": {"mode": "slider", "min": 15, "max": 25, "step": 0.5}},
            "input_select.a": {"s": "one", "a": {"options": ["one", "two"]}},
            "input_text.a": {"s": "word", "a": {"mode": "text", "min": 0, "max": 100}},
            "text.short": {"s": "abc", "a": {"mode": "text", "min": 0, "max": 5}},
        }})));
        app.refresh();
    }
    headless.update();
    let top = 700.0 - window.get_view_height();
    let find = |kind: Kind, index: usize| {
        let item = window.get_items().iter().filter(|i| i.kind == kind).nth(index).unwrap();
        (item.x, top + item.y + 28.0, item.w)
    };
    let keys = |text: &str| {
        for key in text.chars() {
            headless.key(&key.to_string());
        }
        headless.update();
    };
    let tap = |x: f32, y: f32| {
        headless.tap(x, y);
        headless.update();
    };
    let one = |name: &str, value: Value| [(name.to_string(), value)];

    // The first tap on a number chooses all of it.
    let (x, y, w) = find(Kind::Input, 0);
    tap(x + w - 5.0, y);
    assert!(Typing::get(&window).get_focused());
    keys("7.5");
    assert!(sent.borrow().is_empty(), "not before it is complete");
    keys("\n");
    assert_eq!(sent.take(), one("number.set_value", json!(7.5)));
    assert!(!Typing::get(&window).get_focused());

    // At the end of a text. A tap beside the card ends it.
    let (x, y, w) = find(Kind::Input, 1);
    tap(x + w - 20.0, y);
    keys("s");
    tap(200.0, top + 3.0);
    assert_eq!(sent.take(), one("input_text.set_value", json!("words")));

    // No more letters than allowed.
    let (x, y, w) = find(Kind::Input, 2);
    tap(x + w - 20.0, y);
    keys("defgh\n");
    assert_eq!(sent.take(), one("text.set_value", json!("abcde")));

    // Without a change, nothing is sent.
    let (x, y, _) = find(Kind::Input, 1);
    tap(x + 100.0, y);
    keys("\n");
    assert!(sent.borrow().is_empty());

    // A menu opens below the selection.
    let (x, y, _) = find(Kind::Choice, 0);
    tap(x + 100.0, y);
    assert_eq!(window.get_menu().row_count(), 2);
    tap(x + 100.0, y + 28.0 + 5.0 + 60.0);
    assert_eq!(sent.take(), one("input_select.select_option", json!("two")));

    // The slider counts from the least number.
    let row = window.get_items().iter().filter(|i| i.kind == Kind::Row).nth(1).unwrap();
    tap(row.x + row.slider_x + row.slider_w * 0.76, top + row.y + row.h / 2.0);
    assert_eq!(sent.take(), one("number.set_value", json!(22.5)));

    // Another page does not lose what has been typed.
    let (x, y, w) = find(Kind::Input, 1);
    tap(x + w - 20.0, y);
    keys("!");
    tap(110.0, 28.0);
    assert_eq!(window.get_current_view(), 1);
    assert_eq!(sent.take(), one("input_text.set_value", json!("words!")));
}
