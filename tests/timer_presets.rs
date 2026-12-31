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

const SIZE: (f32, f32) = (800.0, 700.0);

/// Changes, moves, adds and deletes the presets of a timer.
/// With `SHOTS`, pictures of the windows are kept there.
#[test]
fn changes_the_presets_of_a_timer() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::Ask { message, ticket } = command {
            seen.borrow_mut().push((message, ticket));
        }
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
    handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "entity", "entity": "timer.eggs"}]}]}) });
    handle(Event::States(json!({"a": {"timer.eggs": {"s": "idle", "a": {"friendly_name": "Eggs", "duration": "0:05:00"}}}})));
    refresh();
    headless.tap(400.0, 100.0);
    refresh();
    let options = |presets: Value| json!({"options": {"timer": {"presets": presets}}});
    handle(Event::Feed(Feed::Entry { entity: "timer.eggs".into() }, json!({"timer.eggs": options(json!([30, 300, 480]))})));
    refresh();
    assert!(window.get_details_open() && !window.get_details().more, "only administrators can change them");
    handle(Event::User(Some("u".into()), true));
    refresh();
    assert!(window.get_details().more);

    // The place of the window, which is in the middle if it is high.
    let left = || (SIZE.0 - window.get_details_width() - 48.0) / 2.0;
    let top = || {
        let above = if window.get_details_wide() { 0.0 } else { 168.0 + 12.0 };
        let height = (64.0 + above + window.get_details_height()).min(SIZE.1 - 16.0);
        (((SIZE.1 - height) / 2.0).min(40.0), if window.get_details_wide() { 0.0 } else { 168.0 })
    };
    let place = |item: &Item, x: f32, y: f32| {
        let (top, controls) = top();
        (left() + 24.0 + item.x + x, top + 64.0 + controls + item.y + y)
    };
    let tap = |(x, y): (f32, f32)| {
        headless.tap(x, y);
        refresh();
    };
    let items = |kind: Kind| window.get_details_items().iter().filter(|i| i.kind == kind).collect::<Vec<Item>>();
    let pills = || items(Kind::Option).into_iter().filter(|i| i.h == 36.0).collect::<Vec<Item>>();
    let names = || {
        let mut all = pills();
        all.sort_by(|a, b| a.x.total_cmp(&b.x));
        all.iter().map(|p| p.labels.iter().next().unwrap().text.to_string()).collect::<Vec<_>>()
    };
    let saved = || {
        let (message, ticket) = sent.borrow_mut().pop().expect("it is saved");
        assert_eq!((&message["type"], &message["options_domain"]), (&json!("config/entity_registry/update"), &json!("timer")));
        (message["options"]["presets"].clone(), ticket)
    };
    shot("timer.png");

    // The menu at the top starts the changes.
    tap((left() + window.get_details_width() + 48.0 - 32.0, top().0 + 33.0));
    assert!(window.get_menu_open());
    assert_eq!(window.get_menu().iter().map(|e| e.label.to_string()).collect::<Vec<_>>(), ["Edit presets", "Remove all presets"]);
    shot("menu.png");
    window.invoke_choose(0);
    refresh();
    assert_eq!((items(Kind::Grip).len(), names()), (1, vec!["30 seconds".into(), "5:00".into(), "8:00".into()]));
    shot("edit.png");

    // Moving the first one behind the second.
    let (from, to) = (place(&pills()[0], 40.0, 18.0), place(&pills()[1], 40.0, 18.0));
    headless.press(from.0, from.1);
    for step in 1..=8 {
        headless.move_to(from.0 + (to.0 - from.0) * step as f32 / 8.0, from.1 + 2.0);
        refresh();
    }
    shot("moving.png");
    // The others make room for it, and it follows the finger.
    let held = pills().pop().unwrap();
    let (x, _) = place(&held, 40.0, 0.0);
    assert!((x - to.0).abs() < 4.0, "{x} {}", to.0);
    headless.release(to.0, to.1 + 2.0);
    refresh();
    let (list, ticket) = saved();
    assert_eq!((list, names()), (json!([300, 30, 480]), vec!["5:00".into(), "30 seconds".into(), "8:00".into()]));
    // If Home Assistant refuses it, the old order returns.
    handle(Event::Answer { ticket, result: Err(("x".into(), "Not allowed".into())) });
    refresh();
    assert_eq!((names()[0].as_str(), window.get_toast().as_str()), ("30 seconds", "Not allowed"));

    // A tap opens the window for one of them.
    tap(place(&pills()[1], 30.0, 18.0));
    assert_eq!(window.get_details().name, "Edit preset");
    let time = &items(Kind::Time)[0];
    assert_eq!((time.value.as_str(), time.secondary.as_str(), time.primary.as_str()), ("0", "05", "00"));
    tap(place(time, 105.0, 30.0));
    headless.key("7");
    refresh();
    shot("duration.png");
    let button = |nth: usize| items(Kind::Canvas).into_iter().filter(|i| i.hits.row_count() == 1).nth(nth).unwrap();
    tap(place(&button(0), 20.0, 20.0));
    let (list, ticket) = saved();
    let minutes = list[1].as_i64().unwrap() / 60;
    assert!(minutes == 7 || minutes == 57, "{list}");
    handle(Event::Answer { ticket, result: Ok(json!({"entity_entry": options(json!([30, 420, 480]))})) });
    refresh();
    assert_eq!((names()[1].as_str(), items(Kind::Grip).len()), ("7:00", 1));

    // The button at the corner deletes one after a question.
    tap(place(&pills()[2], pills()[2].w + 8.0, 4.0));
    assert!(window.get_question().contains("Delete preset?") && sent.borrow().is_empty());
    window.invoke_answer(true);
    refresh();
    assert_eq!((saved().0, names().len()), (json!([30, 420]), 2));

    // Plus asks for a new one, and Cancel leads back. The other button ends it.
    let round = |nth: usize| items(Kind::Canvas).into_iter().filter(|i| i.hits.row_count() == 1 && i.w == 40.0).nth(nth).unwrap();
    tap(place(&round(0), 20.0, 20.0));
    assert_eq!(window.get_details().name, "Add preset");
    assert_eq!(items(Kind::Canvas).iter().filter(|i| i.hits.row_count() == 1).count(), 1, "nothing to save yet");
    tap(place(&button(0), 20.0, 20.0));
    assert_eq!((window.get_details().name.as_str(), items(Kind::Grip).len()), ("Eggs", 1));
    tap(place(&round(1), 20.0, 20.0));
    assert!(items(Kind::Grip).is_empty() && window.get_details_open() && sent.borrow().is_empty());
}
