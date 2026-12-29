use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::pictures::{self, Request};
use haloha::{Kind, MainWindow};
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

/// Pictures of a stream replace each other as long as their page is open.
#[test]
fn a_stream_moves_while_it_is_visible() {
    let headless = Headless::install(800, 600, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let asked: Rc<RefCell<Vec<Request>>> = Rc::default();
    let seen = asked.clone();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::LoadImage(request) = command {
            seen.borrow_mut().push(request);
        }
    });
    let card = json!({"type": "iframe", "url": "http://cam/stream"});
    app.borrow_mut().handle(Event::Connected);
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card, {"type": "picture", "image": "http://cam/stream"}]}, {"title": "Other"}]}) });
    app.borrow_mut().handle(Event::StatesReset);
    app.borrow_mut().refresh();
    headless.update();
    let frame = |request: Request, color: &str| {
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360"><rect width="640" height="360" fill="{color}"/></svg>"##);
        let mut pixels = pictures::decode(svg.into_bytes(), request.width, false, None).unwrap();
        pixels.live = true;
        Event::Image(request, Ok(pixels))
    };
    // Whether both cards show this colour.
    let shows = |red: u8| {
        let pictures: Vec<_> = window.get_items().iter().filter(|i| i.kind == Kind::Picture).collect();
        assert_eq!(pictures.len(), 2);
        pictures.iter().all(|i| i.picture.to_rgba8().unwrap().as_slice()[0].r == red)
    };
    let next = || {
        let mut asked = asked.take();
        assert_eq!(asked.len(), 1, "one question at a time");
        asked.remove(0)
    };
    let show = |event: Event| {
        let more = app.borrow_mut().show_frame(event);
        if let Some(event) = more {
            app.borrow_mut().handle(event);
            app.borrow_mut().refresh();
            return false;
        }
        true
    };
    // The first ones build the page, as their size was not known.
    for red in [1, 2] {
        show(frame(next(), &format!("rgb({red},0,0)")));
        assert!(shows(red));
    }
    for red in [3, 4, 5] {
        assert!(show(frame(next(), &format!("rgb({red},0,0)"))), "without building the page again");
        assert!(shows(red));
    }
    // On another page, nobody asks again.
    let last = next();
    window.invoke_select_view(1);
    show(frame(last, "red"));
    assert!(asked.borrow().is_empty());

    // A camera of Home Assistant whose stream does not work shows still images.
    let states = json!({"a": {"camera.a": {"s": "idle", "a": {"access_token": "t"}}}});
    let card = json!({"type": "picture-entity", "entity": "camera.a", "camera_view": "live"});
    app.borrow_mut().handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [card]}]}) });
    app.borrow_mut().handle(Event::States(states));
    window.invoke_select_view(0);
    app.borrow_mut().refresh();
    let live = next();
    assert_eq!(live.source, "/api/camera_proxy_stream/camera.a?token=t");
    show(Event::Image(live, Err("the server answered 502".into())));
    let still = next();
    assert_eq!(still.source, "/api/camera_proxy/camera.a?token=t");
    let picture = pictures::decode(b"<svg xmlns='http://www.w3.org/2000/svg' width='64' height='36'/>".to_vec(), still.width, false, None);
    show(Event::Image(still, Ok(picture.unwrap())));
    // It does not ask again and again.
    app.borrow_mut().refresh();
    assert!(asked.borrow().is_empty());
}
