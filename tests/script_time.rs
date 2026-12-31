use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::pictures;
use haloha::store::Feed;
use haloha::{Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Global, Model};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (800.0, 900.0);

/// Types the seconds of a time for a script, and shows the picture of who used it.
/// With `SHOTS`, pictures of the windows are kept there.
#[test]
fn seconds_reach_the_script_and_users_have_pictures() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { domain, data, .. } = &command
            && domain == "script"
        {
            seen.borrow_mut().push(data.clone());
        }
    });
    let handle = |event: Event| app.borrow_mut().handle(event);
    let refresh = || {
        app.borrow_mut().refresh();
        headless.update();
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let shot = |name: &str| if let Ok(folder) = std::env::var("SHOTS") {
        headless.save(&std::path::Path::new(&folder).join(name)).unwrap();
    };
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [
        {"type": "entity", "entity": "script.wake"}, {"type": "logbook", "entities": ["light.a"]},
    ]}]}) });
    handle(Event::StatesReset);
    handle(Event::States(json!({"a": {
        "script.wake": {"s": "off", "a": {"friendly_name": "Wake", "mode": "single", "current": 0}},
        "light.a": {"s": "on", "a": {"friendly_name": "Lamp"}},
        "person.ada": {"s": "home", "a": {"user_id": "u1", "entity_picture": "/ada.png"}},
    }})));
    handle(Event::People(vec![("u1".into(), "Ada".into()), ("u2".into(), "Bob".into())]));
    refresh();
    let entries: Vec<Value> = (0..30).map(|i| json!({
        "when": now - f64::from(i), "entity_id": "light.a", "state": if i % 2 == 0 { "on" } else { "off" }, "context_user_id": if i % 3 == 0 { "u2" } else { "u1" },
    })).collect();
    handle(Event::Feed(Feed::logbook("light.a"), json!({"events": entries})));
    refresh();
    let list = || window.get_items().iter().chain(window.get_above_items().iter()).find(|i| i.pages.row_count() > 0).expect("a list that scrolls");
    let faces = || list().pages.iter().map(|p| p.pictures.row_count()).sum::<usize>();
    let initials = |letter: &str| list().pages.iter().flat_map(|p| p.labels.iter().collect::<Vec<_>>()).filter(|l| l.text == letter).count();
    assert_eq!((faces(), initials("A"), initials("B")), (0, 20, 10));
    let request = pictures::Request { key: "person.ada".into(), source: "/ada.png".into(), width: 20, every: 0, colors: false, fit: None };
    let pixels = pictures::decode(include_bytes!("../assets/ha/media-player.png").to_vec(), 20, false, None).unwrap();
    handle(Event::Image(request, Ok(pixels)));
    refresh();
    assert_eq!((faces(), initials("A"), initials("B")), (20, 0, 10));
    shot("faces.png");

    let card = window.get_items().iter().find(|i| i.kind == Kind::Canvas && i.h > 60.0).unwrap();
    headless.tap(card.x + 30.0, SIZE.1 - window.get_view_height() + card.y + 30.0);
    refresh();
    assert!(window.get_details_open());
    handle(Event::Feed(Feed::Entry { entity: "script.wake".into() }, json!({"script.wake": {"unique_id": "wake", "options": {}}})));
    handle(Event::Feed(Feed::Scripts, json!({"wake": {"fields": {
        "at": {"required": true, "default": "08:05:07", "selector": {"time": null}},
        "from": {"required": true, "default": "2026-07-01 21:10:11", "selector": {"datetime": null}},
    }}})));
    refresh();
    refresh();
    shot("fields.png");
    let field = |index: usize| {
        let item = window.get_details_items().iter().filter(|i| i.kind == Kind::Time).nth(index).unwrap();
        // The controls are below the state.
        let y = 40.0 + 64.0 + 168.0;
        ((SIZE.0 - window.get_details_width()) / 2.0 + item.x, y + item.y + item.h / 2.0, item)
    };
    assert_eq!(field(0).2.primary, "07");
    let (x, y, _) = field(0);
    headless.tap(x + 152.0, y);
    headless.update();
    assert!(haloha::Typing::get(&window).get_focused());
    for key in ["4", "2", "\n"] {
        headless.key(key);
    }
    refresh();
    assert_eq!((field(0).2.primary.as_str(), field(0).2.value.as_str(), field(1).2.primary.as_str()), ("42", "8", "11"));
    shot("typed.png");

    // With 12 hours, the half of the day is behind the seconds.
    handle(Event::Profile(json!({"language": "en", "number_format": "language", "time_format": "12"})));
    refresh();
    let (x, y, item) = field(1);
    assert_eq!((item.value.as_str(), item.primary.as_str(), item.button.as_str()), ("9", "11", "PM"));
    headless.tap(x + 230.0, y);
    refresh();
    assert_eq!((field(1).2.button.as_str(), field(1).2.primary.as_str()), ("AM", "11"));
    shot("half.png");

    // The script gets both. The button is the last one at the right.
    let last = window.get_details_items().iter().last().unwrap();
    headless.tap((SIZE.0 + window.get_details_width()) / 2.0 - 40.0, 40.0 + 64.0 + 168.0 + last.y + last.h / 2.0);
    assert_eq!(sent.take(), [json!({"at": "08:05:42", "from": "2026-07-01 09:10:11"})]);
}
