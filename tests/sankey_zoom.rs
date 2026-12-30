use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Item, Kind, MainWindow};
use i_slint_core::input::TouchPhase;
use i_slint_core::lengths::LogicalPoint;
use i_slint_core::platform::{InternalEvent, WindowEvent};
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Two fingers or a double tap enlarge the flows of energy, and then one finger moves them.
#[test]
fn flows_can_be_enlarged_and_moved() {
    let headless = Headless::install(500, 700, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let feeds = Rc::new(RefCell::new(vec![]));
    let asked = feeds.clone();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::Feeds(list) = command {
            *asked.borrow_mut() = list;
        }
    });
    let flow = json!({"type": "energy-sankey", "layout": "horizontal", "grid_options": {"rows": 6}});
    let filler = json!({"type": "markdown", "content": "Line\n\n".repeat(40)});
    let view = |cards: serde_json::Value| json!({"type": "sections", "max_columns": 1, "sections": [{"cards": cards}]});
    let row = |v: f64| json!([{"start": 0, "change": v}]);
    let energy = json!({
        "preferences": {
            "energy_sources": [{"type": "grid", "stat_energy_from": "t:in"}, {"type": "solar", "stat_energy_from": "t:sun"}],
            "device_consumption": [{"stat_consumption": "sensor.heat", "name": "Heating"}, {"stat_consumption": "sensor.oven", "name": "Oven"}],
        },
        "statistics": {"t:in": row(4.0), "t:sun": row(3.0), "sensor.heat": row(3.0), "sensor.oven": row(1.0)},
    });
    {
        let mut app = app.borrow_mut();
        app.handle(Event::Connected);
        app.handle(Event::Dashboard { url_path: None, config: json!({"views": [view(json!([flow, filler])), view(json!([filler]))]}) });
        let state = json!({"s": "3", "a": {"unit_of_measurement": "kWh"}});
        app.handle(Event::States(json!({"a": {"sensor.heat": state, "sensor.oven": state}})));
        app.refresh();
    }
    let answer = || {
        let feed = feeds.borrow().iter().find(|f| matches!(f, Feed::Energy { .. })).cloned().unwrap();
        app.borrow_mut().handle(Event::Feed(feed, energy.clone()));
        app.borrow_mut().refresh();
        headless.update();
    };
    answer();

    let top = 700.0 - window.get_view_height();
    let items = || -> Vec<Item> { window.get_items().iter().chain(window.get_above_items().iter()).collect() };
    let chart = items().into_iter().find(|i| i.kind == Kind::Probe).unwrap();
    // The bars, whose areas are rounded. They are as wide as the drawing is enlarged, with their places.
    let bars = || -> Vec<(f32, f32, f32, f32)> {
        let drawing = items().into_iter().find(|i| i.kind == Kind::Canvas && i.w == chart.w && i.h == chart.h).unwrap();
        drawing.shapes.iter().filter(|s| s.commands.contains(" h ") && s.commands.ends_with('Z')).map(|s| (s.x + 1.0, s.y + 1.0, s.w - 2.0, s.h - 2.0)).collect()
    };
    let has_button = || items().iter().any(|i| i.kind == Kind::Canvas && (i.w, i.h) == (32.0, 32.0));
    let touch = |id: i32, phase, x: f32, y: f32| {
        let position = LogicalPoint::new(chart.x + x, top + chart.y + y);
        window.window().dispatch_event(WindowEvent::internal(InternalEvent::Touch { id, position, phase, event_time: None, history: Default::default() }));
        headless.update();
    };
    let wait = |ms| {
        std::thread::sleep(Duration::from_millis(ms));
        headless.update();
    };
    let tap = |x: f32, y: f32| {
        touch(0, TouchPhase::Started, x, y);
        wait(110);
        touch(0, TouchPhase::Ended, x, y);
    };
    let near = |a: f32, b: f32| (a - b).abs() < 2.5;
    let pinch = |(x, y): (f32, f32), from: f32, to: f32| {
        touch(0, TouchPhase::Started, x - from, y);
        wait(120);
        touch(1, TouchPhase::Started, x + from, y);
        for step in 1..=40 {
            let apart = from + (to - from) * step as f32 / 40.0;
            touch(0, TouchPhase::Moved, x - apart, y);
            touch(1, TouchPhase::Moved, x + apart, y);
        }
        touch(1, TouchPhase::Ended, x + to, y);
        touch(0, TouchPhase::Ended, x - to, y);
        wait(200);
    };
    let whole = bars();
    assert!(whole.iter().all(|b| near(b.2, 15.0)) && !has_button(), "{whole:?}");
    let shot = |name: &str| {
        if let Some(folder) = std::env::var_os("SANKEY_SHOTS") {
            headless.save(&std::path::Path::new(&folder).join(name)).unwrap();
        }
    };

    // The place between the fingers stays there.
    let middle = (chart.w * 0.5, chart.h * 0.5);
    pinch(middle, 40.0, 80.0);
    let large = bars();
    // More exact than the width of a bar.
    let across = |list: &[(f32, f32, f32, f32)]| list.last().unwrap().0 - list[0].0;
    let scale = across(&large) / across(&whole);
    assert!((1.5..3.0).contains(&scale) && has_button(), "{scale}");
    let expected = middle.0 + (whole[0].0 - middle.0) * scale;
    assert!((large[0].0 - expected).abs() < 4.0, "{} {expected}", large[0].0);
    assert!(!items().iter().any(|i| i.kind == Kind::Probe && !i.roams));
    shot("pinched.png");

    // One finger moves it at once, also up and down, and the page stays. It ends at the edge.
    touch(0, TouchPhase::Started, middle.0, middle.1);
    touch(0, TouchPhase::Moved, middle.0 + 10.0, middle.1 + 20.0);
    touch(0, TouchPhase::Moved, middle.0 + 20.0, middle.1 + 40.0);
    let moved = bars();
    assert!(near(moved[0].0, large[0].0 + 20.0) && near(moved[0].1, large[0].1 + 40.0), "{moved:?} {large:?}");
    touch(0, TouchPhase::Moved, middle.0 + 2000.0, middle.1);
    touch(0, TouchPhase::Ended, middle.0 + 2000.0, middle.1);
    assert!(near(bars()[0].0, whole[0].0) && window.get_scroll_y() == 0.0);

    // Another view, and back: it is as it was left.
    let left = bars();
    window.invoke_select_view(1);
    headless.update();
    assert!(!items().iter().any(|i| i.kind == Kind::Probe));
    window.invoke_select_view(0);
    // Its data is loaded again.
    answer();
    assert_eq!(bars(), left);

    // Smaller than the whole is not possible, and then the page scrolls again.
    pinch(middle, 150.0, 20.0);
    assert!(bars() == whole && !has_button() && window.get_above_items().row_count() == 0);

    // A double tap beside the bars enlarges it from the middle. The button shows all again.
    let free = (chart.w * 0.5, 1.0);
    tap(free.0, free.1);
    tap(free.0, free.1);
    let double = bars();
    assert!(near(double[0].2, 30.0) && near(double[0].0, whole[0].0 * 2.0 - chart.w * 0.5), "{double:?}");
    shot("double.png");
    tap(chart.w - 20.0, 32.0);
    headless.update();
    assert_eq!(bars(), whole);

    // A bar of an entity opens its details, also in the large drawing.
    let oven = |list: Vec<(f32, f32, f32, f32)>| {
        let last = list.iter().map(|b| b.0).fold(0.0, f32::max);
        *list.iter().filter(|b| b.0 == last).min_by(|a, b| a.3.total_cmp(&b.3)).unwrap()
    };
    tap(free.0, free.1);
    tap(free.0, free.1);
    let (x, y, w, h) = oven(bars());
    tap(x + w / 2.0, (y + h / 2.0).clamp(60.0, chart.h - 10.0));
    headless.update();
    assert!(window.get_details_open() && window.get_details().name == "oven", "{}", window.get_details().name);
}
