use hm_small::app::{self, Shared};
use hm_small::client::{Command, Event};
use hm_small::config::Config;
use hm_small::headless::Headless;
use hm_small::store::Feed;
use hm_small::{Kind, MainWindow, Typing};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const SIZE: (f32, f32) = (800.0, 480.0);

/// Fields can be used with nothing but a touchscreen.
#[test]
fn types_on_the_screen() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config =
        toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nkeyboard = true\nlanguage = \"de\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { service, data, .. } = command {
            seen.borrow_mut().push((service, if data["item"].is_null() { data["code"].clone() } else { data["item"].clone() }));
        }
    });
    let show = |cards: Value| {
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "vertical-stack", "cards": cards}]}]}) });
        app.handle(Event::StatesReset);
        app.handle(Event::States(json!({"a": {
            "todo.a": {"s": "0", "a": {"supported_features": 127}},
            "lock.b": {"s": "locked", "a": {"code_format": "^\\w+$"}},
            "alarm_control_panel.a": {"s": "disarmed", "a": {"code_format": "number", "code_arm_required": true, "supported_features": 3}},
        }})));
        app.handle(Event::Feed(Feed::Todo { entity: "todo.a".into() }, json!({"items": []})));
        app.refresh();
        drop(app);
        headless.update();
    };
    let typing = || Typing::get(&window);
    let top = SIZE.1 - window.get_view_height();
    let field = |kind: Kind| {
        let item = window.get_items().iter().find(|i| i.kind == kind).unwrap();
        (item.x + 40.0, top + item.y + item.h / 2.0, top + item.y + item.h)
    };
    let row = 56.0f32.min((SIZE.1 - 8.0) / 8.0);
    // Row and column of a key, in units of a letter. The keyboard is 11 letters wide.
    let key = |line: usize, column: f32| {
        let unit = (SIZE.0 - 8.0) / 11.0;
        headless.tap(4.0 + column * unit, SIZE.1 - 4.0 * row - 4.0 + (line as f32 + 0.5) * row);
        headless.update();
    };

    // The field is at the lower end of the window, where the keyboard will be.
    let button = json!({"type": "button", "name": "A", "show_icon": false});
    show(json!([button, button, button, button, {"type": "todo-list", "entity": "todo.a"}]));
    let (x, y, end) = field(Kind::Entry);
    assert!(end > SIZE.1 - 4.0 * row && end < SIZE.1, "{end}");
    let height = window.get_view_height();
    headless.tap(x, y);
    headless.update();
    assert!(typing().get_open());
    assert_eq!(end - typing().get_lift(), SIZE.1 - typing().get_height() - 12.0);
    assert_eq!(window.get_view_height(), height, "cards keep their size");

    // "Öl", where only the first letter is upper case.
    key(1, 9.5);
    key(1, 8.5);
    key(3, 10.0);
    assert_eq!(sent.take(), [("add_item".to_string(), json!("Öl"))]);
    // "Tee 2", with a wrong letter that is removed.
    [(0, 4.5), (0, 2.5), (0, 3.5), (2, 10.0), (0, 2.5), (3, 6.0), (3, 0.5)].iter().for_each(|k| key(k.0, k.1));
    let digit = 4.0 + 1.5 * (SIZE.0 - 8.0) / 10.0;
    headless.tap(digit, SIZE.1 - 3.5 * row - 4.0);
    // The other characters have 10 columns.
    key(3, 10.5);
    assert_eq!(sent.take(), [("add_item".to_string(), json!("Tee 2"))]);

    // Between the keys nothing reaches the page, and one key closes the keyboard.
    key(3, 2.0);
    assert!(!typing().get_open() && typing().get_lift() == 0.0);
    // The field can be used again, and a new page closes the keyboard.
    headless.tap(x, y);
    headless.update();
    assert!(typing().get_open());
    show(json!([button]));
    headless.save(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("keyboard.png")).unwrap();
    assert!(!typing().get_open());

    // Fields with their own keypad need no keyboard.
    show(json!([{"type": "alarm-panel", "entity": "alarm_control_panel.a"}]));
    let (x, y, _) = field(Kind::Code);
    headless.tap(x, y);
    headless.update();
    assert!(!typing().get_open());

    // A window that asks for a code has a keypad for digits, too.
    let modes = json!({"type": "alarm-modes", "modes": ["armed_home"]});
    for (id, feature, opens) in [("alarm_control_panel.a", modes, false), ("lock.b", json!({"type": "lock-commands"}), true)] {
        show(json!([{"type": "tile", "entity": id, "features": [feature]}]));
        let commands = window.get_items().iter().last().unwrap();
        headless.tap(commands.x + commands.w * 0.75, top + commands.y + commands.h / 2.0);
        headless.update();
        assert!(window.get_code_open(), "{id}");
        assert_eq!(typing().get_open(), opens, "{id}");
        if opens {
            // Lower case at first, then two upper case letters.
            key(1, 0.5);
            key(2, 0.5);
            key(2, 0.5);
            key(1, 0.5);
            key(1, 1.5);
            key(3, 10.0);
            let (service, code) = sent.take().pop().unwrap();
            assert_eq!((service.as_str(), code), ("unlock", json!("aAS")));
        } else {
            window.invoke_enter_code("".into());
        }
        headless.save(&std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("keyboard.png")).unwrap();
        assert!(!window.get_code_open() && !typing().get_open());
    }

    // Deleting repeats while the key is held.
    show(json!([{"type": "todo-list", "entity": "todo.a"}]));
    let (x, y, _) = field(Kind::Entry);
    headless.tap(x, y);
    headless.update();
    (0..6).for_each(|_| key(0, 0.5));
    let (x, y) = (SIZE.0 - 30.0, SIZE.1 - 1.5 * row - 4.0);
    headless.press(x, y);
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(100));
        headless.update();
    }
    headless.release(x, y);
    key(3, 10.0);
    assert!(sent.borrow().is_empty(), "everything is deleted: {:?}", sent.borrow());
}
