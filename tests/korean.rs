use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::store::Feed;
use haloha::{Kind, MainWindow};
use serde_json::json;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

const SIZE: (f32, f32) = (800.0, 480.0);

/// Korean letters are put together in the field, but only where the cursor still is.
#[test]
fn writes_korean() {
    let headless = Headless::install(SIZE.0 as u32, SIZE.1 as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let config: Config =
        toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n[display]\nkeyboard = true\nlanguage = \"ko\"\n").unwrap();
    let app: Shared = app::start(&window, &config.display, move |command| {
        if let Command::CallService { data, .. } = command {
            seen.borrow_mut().push(data["item"].clone());
        }
    });
    let mut a = app.borrow_mut();
    a.handle(Event::Connected);
    a.handle(Event::Dashboard { url_path: None, config: json!({"views": [{"cards": [{"type": "todo-list", "entity": "todo.a"}]}]}) });
    a.handle(Event::StatesReset);
    a.handle(Event::States(json!({"a": {"todo.a": {"s": "0", "a": {"supported_features": 127}}}})));
    a.handle(Event::Feed(Feed::Todo { entity: "todo.a".into() }, json!({"items": []})));
    a.refresh();
    drop(a);
    headless.update();
    let entry = window.get_items().iter().find(|i| i.kind == Kind::Entry).unwrap();
    let y = SIZE.1 - window.get_view_height() + entry.y + entry.h / 2.0;
    let tap = |x: f32, y: f32| {
        headless.tap(x, y);
        headless.update();
    };
    let row = (SIZE.1 - 8.0) / 8.0;
    // Row and column of a key. The keyboard is 10 letters wide.
    let keys = |keys: &[(f32, f32)]| {
        for (line, column) in keys {
            tap(4.0 + column * (SIZE.0 - 8.0) / 10.0, SIZE.1 - 4.0 * row - 4.0 + (line + 0.5) * row);
        }
    };
    let enter = (3.0, 9.0);
    tap(entry.x + entry.w - 80.0, y);
    // "한국", where the last letter of the first syllable is deleted and written again.
    keys(&[(1.0, 5.0), (1.0, 8.0), (1.0, 2.0), (2.0, 9.0), (1.0, 2.0), (0.0, 3.5), (2.0, 7.0), (0.0, 3.5), enter]);
    assert_eq!(sent.take(), [json!("한국")]);
    // The shift key has double letters, for one time: "까가".
    keys(&[(2.0, 0.5), (0.0, 3.5), (1.0, 8.0), (0.0, 3.5), (1.0, 8.0), enter]);
    assert_eq!(sent.take(), [json!("까가")]);
    // The cursor goes to the start, so that the next vowel stands alone.
    keys(&[(0.0, 3.5)]);
    tap(entry.x + 18.0, y);
    keys(&[(1.0, 8.0), enter]);
    assert_eq!(sent.take(), [json!("ㅏㄱ")]);
}
