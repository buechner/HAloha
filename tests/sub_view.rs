use haloha::MainWindow;
use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// A view that belongs to another one has a button to go back, also without the header.
#[test]
fn leads_back() {
    let headless = Headless::install(800, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let opened = Rc::new(RefCell::new(vec![]));
    let seen = opened.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nhide_header = true\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::OpenDashboard(path) = command {
            seen.borrow_mut().push(path);
        }
    });
    let show = |path: Option<&str>, config| {
        let mut app = app.borrow_mut();
        app.handle(Event::Dashboard { url_path: path.map(str::to_string), config });
        app.refresh();
        drop(app);
        headless.update();
    };
    let tap = |x: f32, y: f32| {
        headless.tap(x, y);
        for _ in 0..4 {
            headless.update();
        }
        app.borrow_mut().refresh();
        headless.update();
    };
    let go = |path: &str| json!({"type": "button", "name": path, "tap_action": {"action": "navigate", "navigation_path": path}});
    let home = json!({"generated": true, "views": [{"title": "Home", "cards": [go("room"), go("/light")]}, {"title": "Room", "path": "room", "subview": true, "cards": []}]});
    show(None, home.clone());
    assert!(!window.get_show_header() && !window.get_sub_view());
    let place = |name: &str| {
        let item = window.get_items().iter().find(|i| i.labels.iter().any(|l| l.text == name)).unwrap();
        (item.x + item.w / 2.0, 600.0 - window.get_view_height() + item.y + 20.0)
    };
    let (x, y) = place("room");
    tap(x, y);
    assert!(window.get_show_header() && window.get_sub_view());
    assert_eq!(window.get_dashboard_title(), "Room");
    tap(28.0, 28.0);
    assert!(!window.get_show_header() && !window.get_sub_view());

    // Pages of Home Assistant are dashboards of their own.
    let (x, y) = place("/light");
    tap(x, y);
    assert_eq!(opened.take(), [Some("light".to_string())]);
    show(Some("light"), json!({"generated": true, "views": [{"title": "Lights", "path": "light", "subview": true, "cards": []}]}));
    assert!(window.get_sub_view() && window.get_toast().is_empty());
    tap(28.0, 28.0);
    assert_eq!(opened.take(), [None]);

    // The page for energy has tabs beside the button, which leaves all of them.
    show(None, home.clone());
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config: json!({"generated": true, "views": [{"cards": [go("/energy?historyBack=1")]}]}) });
    app.borrow_mut().refresh();
    headless.update();
    let (x, y) = place("/energy?historyBack=1");
    tap(x, y);
    assert_eq!(opened.take(), [Some("energy".to_string())]);
    show(Some("energy"), json!({"generated": true, "views": [{"title": "Summary", "path": "overview"}, {"title": "Gas", "path": "gas"}]}));
    assert!(window.get_show_header() && window.get_leads_back() && !window.get_sub_view());
    tap(48.0 + 12.0 + 64.0 + 40.0, 28.0);
    assert_eq!((window.get_current_view(), opened.take().len()), (1, 0));
    tap(28.0, 28.0);
    assert_eq!(opened.take(), [None]);

    // Without a saved dashboard, there is no tab for them.
    show(None, home.clone());
    app.borrow_mut().handle(Event::Dashboards(vec![]));
    app.borrow_mut().refresh();
    assert_eq!(window.get_tabs().row_count(), 1);

    // It can also be the first one that is open. Saved dashboards get a tab.
    show(None, home);
    app.borrow_mut().handle(Event::Dashboards(vec![json!({"url_path": "wall", "title": "Wall"})]));
    app.borrow_mut().refresh();
    assert_eq!(window.get_tabs().row_count(), 2);

    // An area that is added does not lead to another view.
    let (x, y) = place("room");
    tap(x, y);
    let more = json!({"generated": true, "views": [{"title": "Home", "cards": []}, {"title": "New", "path": "new", "subview": true}, {"title": "Room", "path": "room", "subview": true}]});
    show(None, more);
    assert_eq!(window.get_dashboard_title(), "Room");
    assert_eq!(window.get_tabs().row_count(), 2);
}
