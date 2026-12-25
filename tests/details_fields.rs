use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::{Kind, MainWindow, Typing};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (800.0, 480.0);

/// Changes values in the window with the details.
#[test]
fn values_can_be_changed_in_the_details() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nkeyboard = true\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { service, mut data, .. } = command {
            data.as_object_mut().unwrap().remove("entity_id");
            seen.borrow_mut().push((service, data));
        }
    });
    let ids = ["number.box", "number.slide", "select.a", "input_text.a", "input_datetime.a", "time.a"];
    {
        let cards: Vec<Value> = ids.iter().map(|id| json!({"type": "entity", "entity": id})).collect();
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "grid", "columns": 3, "square": false, "cards": cards}]}]}) });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {
            "number.box": {"s": "42", "a": {"mode": "box", "min": 0, "max": 100, "step": 0.5}},
            "number.slide": {"s": "20", "a": {"mode": "slider", "min": 0, "max": 100, "step": 1}},
            "select.a": {"s": "one", "a": {"options": ["one", "two"]}},
            "input_text.a": {"s": "word", "a": {"mode": "text", "min": 0, "max": 100}},
            "input_datetime.a": {"s": "2026-07-01 08:30:00", "a": {"has_date": true, "has_time": true}},
            "time.a": {"s": "12:00:00", "a": {}},
        }})));
        app.refresh();
    }
    headless.update();
    let top = SIZE.1 - window.get_view_height();
    let tap = |x: f32, y: f32| {
        headless.tap(x, y);
        headless.update();
    };
    let keys = |text: &str| {
        for key in text.chars() {
            headless.key(&key.to_string());
        }
        headless.update();
    };
    let cards: Vec<_> = window.get_items().iter().filter(|i| i.kind == Kind::Canvas && i.h > 60.0).collect();
    assert_eq!(cards.len(), ids.len());
    let open = |id: &str| {
        let card = &cards[ids.iter().position(|i| *i == id).unwrap()];
        tap(card.x + 30.0, top + card.y + 30.0);
        assert!(window.get_details_open(), "{id}");
    };
    // The middle of a field, and its width.
    let field = |kind: Kind| {
        let item = window.get_details_items().iter().find(|i| i.kind == kind).unwrap_or_else(|| panic!("{kind:?}"));
        let height = (64.0 + window.get_details_height()).min(SIZE.1 - 16.0);
        let y = 40.0f32.min((SIZE.1 - height) / 2.0) + 64.0;
        let x = (SIZE.0 - window.get_details_width()) / 2.0;
        (x + item.x + item.w / 2.0, y + item.y + item.h / 2.0, item.w)
    };
    let one = |name: &str, data: Value| [(name.to_string(), data)];

    open("number.box");
    let (x, y, _) = field(Kind::Input);
    tap(x, y);
    assert!(Typing::get(&window).get_open(), "the keyboard opens");
    keys("7.5\n");
    assert_eq!(sent.take(), one("set_value", json!({"value": 7.5})));
    // What has been typed also counts if the window is closed.
    tap(x, y);
    keys("8");
    tap(5.0, 5.0);
    assert!(!window.get_details_open());
    assert_eq!(sent.take(), one("set_value", json!({"value": 8.0})));
    assert!(!Typing::get(&window).get_open());

    open("input_text.a");
    let (x, y, w) = field(Kind::Input);
    tap(x + w / 2.0 - 10.0, y);
    keys("s");
    // Beside the field.
    tap(x - w, y);
    assert!(window.get_details_open());
    assert_eq!(sent.take(), one("set_value", json!({"value": "words"})));
    window.invoke_close_details();

    open("number.slide");
    let row = window.get_details_items().iter().find(|i| i.kind == Kind::Row).unwrap();
    let (x, y, w) = field(Kind::Row);
    tap(x - w / 2.0 + row.slider_x + row.slider_w * 0.75, y);
    let value = sent.take().pop().unwrap().1["value"].as_f64().unwrap();
    assert!((value - 75.0).abs() <= 2.0, "{value}");
    window.invoke_close_details();

    // The menu is above the window and below its field.
    open("select.a");
    let (x, y, _) = field(Kind::Option);
    tap(x, y);
    assert_eq!(window.get_menu().row_count(), 2);
    tap(x, y + 24.0 + 65.0);
    assert_eq!(sent.take(), one("select_option", json!({"option": "two"})));
    assert!(window.get_details_open());
    window.invoke_close_details();

    open("input_datetime.a");
    let (x, y, _) = field(Kind::Day);
    tap(x, y);
    assert!(window.get_date().open);
    window.invoke_pick(haloha::PickerButton::Next, 0);
    window.invoke_pick(haloha::PickerButton::Day, 14);
    window.invoke_pick(haloha::PickerButton::Choose, 0);
    let (service, data) = sent.take().pop().unwrap();
    assert_eq!(service, "set_datetime");
    assert!(data["date"].as_str().unwrap().starts_with("2026-08-"), "{data}");
    window.invoke_close_details();

    open("time.a");
    let (x, y, w) = field(Kind::Time);
    tap(x - w / 2.0 + 30.0, y);
    keys("7\n");
    // It is still in the afternoon.
    assert_eq!(sent.take(), one("set_value", json!({"time": "19:00:00"})));
}
