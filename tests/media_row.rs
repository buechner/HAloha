use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::{Item, Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// The buttons and the slider of a media player in the entities card send commands.
#[test]
fn controls_a_media_player() {
    let headless = Headless::install(500, 480, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { domain, service, data, target } = command {
            assert_eq!(domain, "media_player");
            seen.borrow_mut().push((service, data, target));
        }
    });
    let config = json!({"views": [{"cards": [{"type": "entities", "entities": ["media_player.a"]}]}]});
    let attributes = json!({"supported_features": 1 | 4 | 8 | 16 | 32 | 256, "volume_level": 0.2});
    for event in [
        Event::Connected,
        Event::Dashboard { url_path: None, config },
        Event::States(json!({"a": {"media_player.a": {"s": "playing", "a": attributes}}})),
    ] {
        app.borrow_mut().handle(event);
    }
    app.borrow_mut().refresh();
    headless.update();
    let top = 480.0 - window.get_view_height();
    let items: Vec<Item> = window.get_items().iter().collect();
    let middle = |item: &Item| (item.x + item.w / 2.0, top + item.y + item.h / 2.0);
    let mut services: Vec<(String, Value)> = vec![];
    let sliders = items.iter().filter(|i| i.kind == Kind::Row && i.slider_w > 0.0);
    for item in items.iter().filter(|i| i.kind == Kind::IconButton).chain(sliders) {
        let (x, y) = middle(item);
        headless.tap(x, y);
        headless.update();
        let calls = sent.take();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(calls[0].1["entity_id"], "media_player.a");
        services.push((calls[0].0.clone(), calls[0].1.clone()));
    }
    let names: Vec<&str> = services.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, ["turn_off", "volume_mute", "media_previous_track", "media_pause", "media_next_track", "volume_set"]);
    assert_eq!(services[1].1["is_volume_muted"], true);
    assert!((services[5].1["volume_level"].as_f64().unwrap() - 0.5).abs() < 0.02);
    assert!(!window.get_details_open());
}
