use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Item, Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const SIZE: (f32, f32) = (900.0, 900.0);

/// Fills in a target, an icon and pictures for a script.
/// With `SHOTS`, pictures of the windows are kept there.
#[test]
fn a_script_gets_targets_icons_and_media() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let asked = Rc::new(RefCell::new(vec![]));
    let feeds: Rc<RefCell<Vec<Feed>>> = Default::default();
    let (seen, questions, last) = (sent.clone(), asked.clone(), feeds.clone());
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| match command {
        Command::CallService { service, data, .. } => seen.borrow_mut().push((service, data)),
        Command::Ask { message, ticket } => questions.borrow_mut().push((message, ticket)),
        Command::Feeds(feeds) => *last.borrow_mut() = feeds,
        _ => {}
    });
    let handle = |event: Event| app.borrow_mut().handle(event);
    let refresh = || {
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(30));
            app.borrow_mut().refresh();
            headless.update();
        }
    };
    let shot = |name: &str| if let Ok(folder) = std::env::var("SHOTS") {
        headless.save(&std::path::Path::new(&folder).join(name)).unwrap();
    };
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "entity", "entity": "script.wake"}]}]}) });
    handle(Event::States(json!({"a": {"script.wake": {"s": "off", "a": {"friendly_name": "Wake", "mode": "single", "current": 0}}}})));
    refresh();
    headless.tap(450.0, 100.0);
    refresh();
    handle(Event::Feed(Feed::Entry { entity: "script.wake".into() }, json!({"script.wake": {"unique_id": "wake", "options": {}}})));
    handle(Event::Feed(Feed::Scripts, json!({"wake": {"fields": {
        "lamp": {"name": "Main lamp", "required": true, "selector": {"entity": {"filter": {"domain": "light"}}}},
        "more": {"name": "More lamps", "required": true, "selector": {"entity": {"multiple": true, "filter": {"domain": "light"}}}},
        "note": {"name": "Note", "selector": {"text": {"multiline": true}}},
        "who": {"name": "Lights", "required": true, "selector": {"target": {"entity": {"domain": "light"}}}},
        "sign": {"name": "Sign", "required": true, "selector": {"icon": null}},
        "photo": {"name": "Photo", "required": true, "selector": {"media": {"accept": ["image/*"]}}},
    }}})));
    refresh();
    for feed in feeds.borrow().clone() {
        let Feed::Source(source) = &feed else { continue };
        let answer = match format!("{source:?}").as_str() {
            "Places" => json!({"entities": (0..300).map(|i| json!({"ei": format!("light.l{i}"), "di": format!("d{}", i % 40), "pl": "hue"})).collect::<Vec<_>>()}),
            "Devices" => (0..40).map(|i| json!({"id": format!("d{i}"), "name": format!("Lamp {i}"), "area_id": if i % 2 == 0 { "bath" } else { "hall" }, "labels": ["party"]})).collect(),
            "Areas" => json!([{"area_id": "bath", "name": "Bath", "floor_id": "up", "icon": "mdi:shower"}, {"area_id": "hall", "name": "Hall", "floor_id": "up"}]),
            "Floors" => json!([{"floor_id": "up", "name": "Upstairs", "level": 1}]),
            _ => json!([{"label_id": "party", "name": "Party"}]),
        };
        handle(Event::Feed(feed.clone(), source.needed(answer)));
    }
    handle(Event::Feed(Feed::Candidates { domains: vec!["light".into()] }, (0..300).map(|i| json!({"entity_id": format!("light.l{i}"), "attributes": {"friendly_name": format!("Light {i:03}")}})).collect()));
    refresh();
    let items = || window.get_details_items().iter().collect::<Vec<Item>>();
    let above = || window.get_details_above().iter().collect::<Vec<Item>>();
    let label = |item: &Item, text: &str| item.labels.iter().any(|l| l.text == text);
    // Presses something with this text, through the window's own numbers for what can be pressed.
    let press = |text: &str, part: usize| {
        let start = window.get_details_start() as usize;
        let count = items().len();
        let index = items().iter().chain(&above()).position(|i| label(i, text)).unwrap_or_else(|| panic!("no {text}"));
        assert!(index < count + above().len());
        window.invoke_control((start + index) as i32, part as i32);
        refresh();
    };
    let touch = |item: &Item, x: f32, y: f32, scrolled: f32| {
        let left = (SIZE.0 - window.get_details_width()) / 2.0;
        // The list has the window up to its edges, and the script the controls below the state.
        let top = if window.get_details_tall() { 40.0 + 64.0 } else { 8.0 + 64.0 + 168.0 };
        headless.tap(left + item.x + x, top + item.y + y + scrolled);
        refresh();
    };
    shot("form.png");
    let before = window.get_details_height();

    // The window of the script comes back where it was left.
    window.invoke_details_scrolled(0);
    headless.scroll(450.0, 600.0, -200.0);
    refresh();
    let scrolled = window.get_details_y();
    assert!(scrolled < -20.0, "{scrolled}");
    let add = items().into_iter().find(|i| label(i, "Add target")).expect("a button to add");
    touch(&add, 20.0, 16.0, scrolled);
    assert!(window.get_details_tall() && window.get_details().back);
    assert_eq!(window.get_details_y(), 0.0);
    shot("targets.png");
    // Of the hundreds of entries, only those near the visible part exist.
    assert!(items().len() < 60 && window.get_details_height() > 300.0 * 48.0, "{}", items().len());
    assert!(items().iter().any(|i| label(i, "Light 000")) && !items().iter().any(|i| label(i, "Light 200")));
    headless.scroll(450.0, 600.0, -9600.0);
    refresh();
    refresh();
    assert!(items().iter().any(|i| label(i, "Light 200")) && !items().iter().any(|i| label(i, "Light 000")));
    shot("far.png");

    // Typing starts at the top again.
    let field = above().into_iter().find(|i| i.kind == Kind::Entry).unwrap();
    touch(&field, 100.0, 20.0, 0.0);
    for letter in ["2", "9", "9"] {
        headless.key(letter);
    }
    refresh();
    assert_eq!(window.get_details_y(), 0.0);
    shot("found.png");
    press("Light 299", 0);
    assert!(!window.get_details_tall());
    assert_eq!(window.get_details_y(), scrolled);
    assert_eq!(window.get_details_height() - before, 29.0 + 48.0 + 14.0);
    // Only areas, by the third button.
    let add = items().into_iter().find(|i| label(i, "Add target")).unwrap();
    touch(&add, 20.0, 16.0, scrolled);
    let head = above().into_iter().find(|i| i.kind == Kind::Canvas).unwrap();
    let start = window.get_details_start() as usize + items().len() + above().iter().position(|i| *i == head).unwrap();
    window.invoke_control(start as i32, 3);
    refresh();
    assert_eq!(items().len(), 3);
    shot("areas.png");
    press("Bath", 0);
    let reach = Feed::Reach { kind: "area".into(), id: "bath".into(), main: true };
    assert!(feeds.borrow().contains(&reach));
    handle(Event::Feed(reach, (0..150).map(|i| json!(format!("light.l{}", i * 2))).chain([json!("switch.x")]).collect()));
    refresh();
    let list = items().into_iter().find(|i| label(i, "Bath")).unwrap();
    assert!(list.labels.iter().any(|l| l.text.contains("150")), "only lights count");

    // An icon.
    // The button with their number shows what is in the area.
    let index = window.get_details_start() as usize + items().iter().position(|i| *i == list).unwrap();
    let part = list.hits.iter().position(|h| h.h == 26.0).unwrap();
    window.invoke_control(index as i32, part as i32);
    refresh();
    assert_eq!(window.get_details().name, "Target details");
    let members = feeds.borrow().iter().find_map(|f| if let Feed::Members { entities } = f { Some(entities.clone()) } else { None }).unwrap();
    assert_eq!((members.len(), window.get_details_height()), (150, 171.0 * 48.0 + 16.0));
    handle(Event::Feed(Feed::Members { entities: members }, json!({"a": {"light.l0": {"s": "on", "a": {"brightness": 128}}}})));
    refresh();
    shot("inside.png");
    assert!(items().iter().any(|i| label(i, "Lamp 0")) && items().iter().any(|i| label(i, "50%")) && items().len() < 60);
    window.invoke_show_page(0);
    refresh();
    assert_eq!(window.get_details().name, "Wake");

    // One entity, and a list of them.
    let choices = || items().into_iter().filter(|i| i.kind == Kind::Choice).collect::<Vec<Item>>();
    let open = |item: &Item, part: i32| {
        let index = window.get_details_start() as usize + items().iter().position(|i| i == item).unwrap();
        window.invoke_control(index as i32, part);
        refresh();
    };
    open(&choices()[0], 0);
    assert_eq!((window.get_details().name.as_str(), window.get_details_height()), ("Main lamp", 60.0 + 300.0 * 48.0 + 16.0));
    press("Light 001", 0);
    assert_eq!(choices()[0].value, "Light 001");
    let plus = || items().into_iter().find(|i| label(i, "Add")).unwrap();
    open(&plus(), 0);
    press("Light 002", 0);
    open(&plus(), 0);
    assert!(!items().iter().any(|i| label(i, "Light 002")));
    press("Light 003", 0);
    window.set_details_from(0.0);
    window.set_details_turn(window.get_details_turn() + 1);
    refresh();
    shot("lists.png");

    let sign = choices().remove(1);
    open(&sign, 0);
    assert_eq!(window.get_details().name, "Sign");
    let field = above().into_iter().find(|i| i.kind == Kind::Entry).unwrap();
    touch(&field, 100.0, 20.0, 0.0);
    for letter in "sofa".chars() {
        headless.key(&letter.to_string());
    }
    refresh();
    shot("icons.png");
    press("mdi:sofa", 0);
    assert_eq!(choices()[1].value, "mdi:sofa");

    // Media of Home Assistant itself, of which only pictures can be chosen.
    let card = items().into_iter().rfind(|i| i.kind == Kind::Canvas && i.h == 58.0).unwrap();
    let index = window.get_details_start() as usize + items().iter().position(|i| *i == card).unwrap();
    window.invoke_control(index as i32, 0);
    refresh();
    let (message, ticket) = asked.borrow_mut().pop().unwrap();
    assert_eq!(message, json!({"type": "media_source/browse_media"}));
    let child = |title: &str, kind: &str, opens: bool| json!({"title": title, "media_content_id": format!("media-source://{title}"), "media_content_type": kind, "media_class": if opens { "directory" } else { "image" }, "can_play": !opens, "can_expand": opens});
    let page = |title: &str, children: Value| json!({"title": title, "media_content_id": "x", "media_content_type": "", "media_class": "directory", "children_media_class": "directory", "can_expand": true, "children": children});
    handle(Event::Answer { ticket, result: Ok(page("Media", json!([child("Photos", "", true)]))) });
    refresh();
    press("Photos", 0);
    let (message, ticket) = asked.borrow_mut().pop().unwrap();
    assert_eq!(message["media_content_id"], "media-source://Photos");
    handle(Event::Answer { ticket, result: Ok(page("Photos", json!([child("Cat", "image/png", false), child("Song", "audio/mp3", false)]))) });
    refresh();
    shot("media.png");
    assert!(!items().iter().any(|i| label(i, "Song")));
    press("Cat", 0);
    assert!(!window.get_details_tall() && window.get_details_open());
    shot("filled.png");

    // All of it is sent.
    let run = items().iter().position(|i| label(i, "Run")).expect("a button to run it");
    window.invoke_control((window.get_details_start() as usize + run) as i32, 0);
    refresh();
    let (service, data) = sent.borrow_mut().pop().unwrap();
    assert_eq!((&data["lamp"], &data["more"]), (&json!("light.l1"), &json!(["light.l2", "light.l3"])));
    assert_eq!((service.as_str(), &data["who"], &data["sign"]), ("wake", &json!({"entity_id": "light.l299", "area_id": "bath"}), &json!("mdi:sofa")));
    assert_eq!((&data["photo"]["media_content_id"], &data["photo"]["metadata"]["title"]), (&json!("media-source://Cat"), &json!("Cat")));
    assert_eq!(data["photo"]["metadata"]["navigateIds"][1]["media_content_id"], "media-source://Photos");
}
