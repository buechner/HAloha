use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Item, Kind, MainWindow};
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The details load a history while they show it, and values of it can be touched.
#[test]
fn shows_the_history_in_the_details() {
    let headless = Headless::install(500, 480, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let asked = Rc::new(RefCell::new(vec![]));
    let seen = asked.clone();
    let questions = Rc::new(RefCell::new(vec![]));
    let tickets = questions.clone();
    let app: Shared = app::start(&window, &config.display, move |command| {
        match command {
            Command::Feeds(feeds) => seen.borrow_mut().push(feeds),
            Command::Ask { ticket, .. } => tickets.borrow_mut().push(ticket),
            _ => {}
        }
    });
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let card = |entity: &str| json!({"type": "entity", "entity": entity});
    let other = json!({"type": "history-graph", "entities": ["sensor.known", "sensor.b"]});
    let config = json!({"views": [
        {"cards": [{"type": "vertical-stack", "cards": [card("sensor.a"), card("light.a"), card("sensor.known")]}]}, {"cards": [other]},
    ]});
    let handle = |event| app.borrow_mut().handle(event);
    let state = |state: &str, unit: &str| json!({"s": state, "a": {"unit_of_measurement": unit, "friendly_name": "Power"}, "lc": now, "lu": now});
    handle(Event::Connected);
    handle(Event::Dashboard { url_path: None, config });
    handle(Event::States(json!({"a": {"sensor.a": state("30", "W"), "sensor.known": state("1", "W"), "light.a": {"s": "on", "a": {}, "lc": now, "lu": now}}})));
    app.borrow_mut().refresh();
    headless.update();
    let top = 480.0 - window.get_view_height();
    let cards: Vec<Item> = window.get_items().iter().filter(|i| i.x < 20.0 && i.w > 300.0).collect();
    let open = |y: f32| {
        headless.tap(250.0, top + y);
        headless.update();
        assert!(window.get_details_open());
    };
    let history = |entity: &str| Feed::History { entities: vec![entity.into()], hours: "24".into() };
    let kinds = || -> Vec<Kind> { window.get_details_items().iter().map(|i| i.kind).collect() };
    asked.borrow_mut().clear();

    open(cards[0].y + 30.0);
    assert_eq!(asked.take(), [vec![history("sensor.a")]]);
    assert!(!kinds().contains(&Kind::Probe), "nothing has been loaded yet");
    let states = json!({"states": {"sensor.a": [{"s": "10", "a": {}, "lu": now - 36000.0}, {"s": "20", "a": {}, "lu": now - 18000.0}]}});
    handle(Event::Feed(history("sensor.a"), states.clone()));
    app.borrow_mut().refresh();
    headless.update();
    assert!(kinds().contains(&Kind::Probe));
    let chart = window.get_details_items().iter().find(|i| i.kind == Kind::Probe).unwrap();
    // The window is higher than the screen allows, so that it can be scrolled.
    let y = 8.0 + 64.0 + chart.y;
    headless.press(250.0, y + 60.0);
    std::thread::sleep(Duration::from_millis(120));
    headless.update();
    headless.move_to(275.0, y + 60.0);
    headless.release(275.0, y + 60.0);
    headless.update();
    let above = window.get_details_above();
    let texts: Vec<String> = above.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect();
    assert!(texts.contains(&"Power: 20 W".into()), "{texts:?}");

    // Closed again, what was loaded is gone, also if more of it arrives.
    window.invoke_close_details();
    assert_eq!(asked.take(), [vec![]]);
    handle(Event::Feed(history("sensor.a"), states));
    open(cards[0].y + 30.0);
    assert!(!kinds().contains(&Kind::Probe));
    assert_eq!(asked.take().len(), 1);
    window.invoke_close_details();
    asked.borrow_mut().clear();

    // A light shows it after a tap on the button at the top.
    open(cards[1].y + 30.0);
    assert!(asked.borrow().is_empty() && window.get_details().chart && !window.get_details_wide());
    window.invoke_show_page(1);
    let logbook = Feed::logbook("light.a");
    assert_eq!(asked.take(), [vec![history("light.a"), logbook.clone()]]);
    assert!(window.get_details().back && window.get_details_wide());

    // Below it is what happened, and a tap tells why.
    let event = json!({"events": [
        {"when": now - 1.0, "entity_id": "light.a", "state": "on", "context_event_type": "automation_triggered", "context_name": "Night", "context_user_id": "u1"},
    ]});
    handle(Event::People(vec![("u1".into(), "Ada".into()), ("u1".into(), "admin".into())]));
    handle(Event::Feed(logbook.clone(), event.clone()));
    app.borrow_mut().refresh();
    headless.update();
    let row = || window.get_details_items().iter().find_map(|i| Some((i.y + i.hits.iter().next()?.y, i.hits.row_count())));
    let (y, count) = row().unwrap();
    assert_eq!(count, 1);
    let dialog = (480.0 - (64.0 + window.get_details_height()).min(480.0 - 16.0)) / 2.0;
    headless.tap(250.0, dialog.min(40.0) + 64.0 + y + 20.0);
    headless.update();
    assert!(window.get_sheet_open());
    // Without the first answers, it is still loading.
    let texts = || window.get_sheet_items().iter().flat_map(|i| i.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(window.get_sheet_title(), "Activity details");
    assert!(texts().contains(&"Loading…".to_string()));
    for ticket in questions.take() {
        handle(Event::Answer { ticket, result: Ok(json!([])) });
    }
    app.borrow_mut().refresh();
    headless.update();
    let shown = texts();
    let [ada, night] = ["Ada", "Night"].map(|name| shown.iter().position(|t| t == name).unwrap());
    assert!(ada < night, "{shown:?}");
    window.invoke_close_event();
    assert!(!window.get_sheet_open() && window.get_details_open());
    window.invoke_show_page(0);
    assert_eq!(asked.take(), [vec![]]);
    // What arrives late is not kept.
    handle(Event::Feed(logbook, event));
    window.invoke_show_page(1);
    assert!(row().is_none());
    window.invoke_show_page(0);
    asked.borrow_mut().clear();
    window.invoke_close_details();

    // The attributes are behind the other button, and need nothing from the server.
    open(cards[1].y + 30.0);
    let (dialog_right, dialog_top) = (250.0 + window.get_details_width() / 2.0 + 24.0, 40.0);
    headless.tap(dialog_right - 32.0, dialog_top + 32.0);
    headless.update();
    assert!(window.get_details_wide() && window.get_details().page == "Details" && asked.borrow().is_empty());
    let texts: Vec<String> = window.get_details_items().iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect();
    assert!(texts.contains(&"light.a".into()), "{texts:?}");
    // The arrow leads back, and does not close the window.
    headless.tap(250.0 - window.get_details_width() / 2.0 + 8.0, dialog_top + 32.0);
    headless.update();
    assert!(window.get_details_open() && !window.get_details().back);
    window.invoke_close_details();

    // What the dashboard has loaded is not asked for a second time.
    open(cards[2].y + 30.0);
    assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
}
