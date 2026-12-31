use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Item, Kind, MainWindow, Typing};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (800.0, 1400.0);

/// Runs scripts from a list, and fills in texts and a colour.
/// With `SHOTS`, pictures of the windows are kept there.
#[test]
fn scripts_ask_for_their_fields() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { service, data, .. } = &command {
            seen.borrow_mut().push((service.clone(), data.clone()));
        }
    });
    let handle = |event: Event| app.borrow_mut().handle(event);
    let refresh = || {
        app.borrow_mut().refresh();
        headless.update();
    };
    let shot = |name: &str| if let Ok(folder) = std::env::var("SHOTS") {
        headless.save(&std::path::Path::new(&folder).join(name)).unwrap();
    };
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "entities", "entities": ["script.plain", "script.wake"]}]}]}) });
    handle(Event::StatesReset);
    let script = |name: &str| json!({"s": "off", "a": {"friendly_name": name, "mode": "single", "current": 0}});
    handle(Event::States(json!({"a": {"script.plain": script("Plain"), "script.wake": script("Wake")}})));
    refresh();
    let run = |index: usize| {
        let row = window.get_items().iter().filter(|i| i.kind == Kind::Row).nth(index).unwrap();
        headless.tap(row.x + row.w - 20.0, SIZE.1 - window.get_view_height() + row.y + row.h / 2.0);
        refresh();
    };
    handle(Event::Feed(Feed::Forms, json!({"wake": []})));
    run(0);
    assert_eq!(sent.take(), [("turn_on".to_string(), json!({"entity_id": "script.plain"}))]);
    assert!(!window.get_details_open());
    // The other one has fields, so its window opens instead.
    run(1);
    assert!(window.get_details_open() && sent.borrow().is_empty());
    assert_eq!(window.get_details().name, "Wake");

    handle(Event::Feed(Feed::Entry { entity: "script.wake".into() }, json!({"script.wake": {"unique_id": "wake", "options": {}}})));
    handle(Event::Feed(Feed::Scripts, json!({"wake": {"fields": {
        "letter": {"required": true, "selector": {"text": {"multiline": true}}},
        "names": {"required": true, "default": ["Ada"], "selector": {"text": {"multiple": true}}},
        "color": {"required": true, "default": [255, 160, 0], "selector": {"color_rgb": null}},
        "white": {"default": 370, "selector": {"color_temp": null}},
    }}})));
    refresh();
    refresh();
    shot("fields.png");
    let items = |kind: Kind| window.get_details_items().iter().filter(|i| i.kind == kind).collect::<Vec<Item>>();
    // Where something in the window is. The controls are below the state.
    let place = |item: &Item, x: f32| ((SIZE.0 - window.get_details_width()) / 2.0 + item.x + x, 40.0 + 64.0 + 168.0 + item.y + item.h / 2.0);
    let tap = |item: &Item, x: f32| {
        let (x, y) = place(item, x);
        headless.tap(x, y);
        // What is typed is sent a moment later.
        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_millis(40));
            refresh();
        }
    };
    let keys = |text: &str| {
        for key in text.chars() {
            headless.key(&key.to_string());
        }
        refresh();
    };

    // A new line does not end the text.
    let area = &items(Kind::TextArea)[0];
    tap(area, 60.0);
    assert!(Typing::get(&window).get_focused());
    keys("one\ntwo\nthree\nfour\nfive");
    assert!(Typing::get(&window).get_focused());

    // The button for another text counts at once, and the cursor is in the new one.
    let add = |items: &[Item]| items.iter().find(|i| i.w < 120.0 && i.h == 32.0).unwrap().clone();
    tap(&add(&items(Kind::Option)), 20.0);
    assert_eq!(items(Kind::TextArea)[0].value, "one\ntwo\nthree\nfour\nfive");
    assert!(items(Kind::TextArea)[0].h > area.h);
    assert_eq!(items(Kind::Input).len(), 2);
    assert!(Typing::get(&window).get_focused(), "ready to type");
    keys("Bob");
    tap(&add(&items(Kind::Option)), 20.0);
    keys("Cyd");
    // What is being typed is not lost if another text goes away.
    let remove = items(Kind::Option).into_iter().find(|i| i.w == 44.0).unwrap();
    tap(&remove, 22.0);
    assert_eq!(items(Kind::Input).iter().map(|i| i.value.to_string()).collect::<Vec<_>>(), ["Bob", "Cyd"]);

    // A tap in the middle of the first slider is cyan.
    let hue = &items(Kind::Slide)[0];
    tap(hue, hue.w / 2.0);
    shot("filled.png");
    let last = window.get_details_items().iter().last().unwrap();
    tap(&last, last.w / 2.0);
    let (service, data) = sent.take().pop().expect("it runs");
    assert_eq!(service, "wake");
    let color: Vec<Value> = data["color"].as_array().unwrap().clone();
    assert!(color[0] == 0 && color[1].as_u64() > Some(200) && color[2].as_u64() > Some(200), "{color:?}");
    assert_eq!((&data["letter"], &data["names"], &data["white"]), (&json!("one\ntwo\nthree\nfour\nfive"), &json!(["Bob", "Cyd"]), &json!(370)));
}
