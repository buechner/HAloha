use haloha::app::{self, Shared};
use haloha::client::{Command, Event};
use haloha::config::Config;
use haloha::headless::Headless;
use haloha::{Item, Kind, MainWindow};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::Rc;

struct Test {
    headless: Headless,
    window: MainWindow,
    app: Shared,
    sent: Rc<RefCell<Vec<Command>>>,
}

const HEIGHT: f32 = 800.0;
/// Where the content of the high window begins.
const LEFT: f32 = 152.0;
const TOP: f32 = 104.0;

impl Test {
    fn settle(&self) {
        for _ in 0..3 {
            self.headless.update();
            self.app.borrow_mut().refresh();
        }
        self.headless.update();
    }

    fn tap(&self, x: f32, y: f32) {
        self.headless.tap(x, y);
        self.settle();
    }

    fn write(&self, text: &str) {
        text.chars().for_each(|c| self.headless.key(&c.to_string()));
        self.settle();
    }

    /// The questions since the last time, with their numbers.
    fn asked(&self) -> Vec<(Value, u64)> {
        self.sent.take().into_iter().filter_map(|c| if let Command::Ask { message, ticket } = c { Some((message, ticket)) } else { None }).collect()
    }

    fn played(&self) -> Vec<Value> {
        let calls = self.sent.take().into_iter();
        calls.filter_map(|c| if let Command::CallService { service, data, .. } = c { Some(json!([service, data["entity_id"], data["media_content_id"], data["media_content_type"]])) } else { None }).collect()
    }

    fn answer(&self, ticket: u64, result: Result<Value, (&str, &str)>) {
        let result = result.map_err(|(code, text)| (code.to_string(), text.to_string()));
        self.app.borrow_mut().handle(Event::Answer { ticket, result });
        self.settle();
    }

    fn items(&self) -> Vec<Item> {
        self.window.get_details_items().iter().collect()
    }

    fn texts(&self) -> Vec<String> {
        self.items().iter().flat_map(|i| i.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
    }

    fn open(&self, dialog: &str) -> Vec<(Value, u64)> {
        let card = self.window.get_items().iter().filter(|i| i.tappable).nth(usize::from(dialog == "join")).expect("the button");
        let top = HEIGHT - self.window.get_view_height();
        self.tap(card.x + card.w / 2.0, top + card.y + card.h / 2.0);
        self.asked()
    }
}

fn media(title: &str, id: &str, class: &str, plays: bool, expands: bool) -> Value {
    json!({"title": title, "media_content_id": id, "media_content_type": class, "media_class": class, "can_play": plays, "can_expand": expands})
}

fn folder(title: &str, class: &str, more: Value, children: Vec<Value>) -> Value {
    let mut folder = media(title, "id", "directory", false, true);
    folder["children_media_class"] = class.into();
    folder["children"] = children.into();
    folder.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    folder
}

#[test]
fn chooses_media_and_groups_players() {
    let headless = Headless::install(1280, HEIGHT as u32, 1).unwrap();
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    let config: Config = toml::from_str("[home_assistant]\nurl = \"http://localhost\"\n").unwrap();
    let sent = Rc::new(RefCell::new(vec![]));
    let seen = sent.clone();
    let app: Shared = app::start(&window, &config.display, move |command| seen.borrow_mut().push(command));
    let button = |action: &str| json!({"type": "button", "name": action, "tap_action": {"action": action, "entity": "media_player.a"}});
    let config = json!({"views": [{"cards": [button("browse-media"), button("join")]}]});
    let player = json!({"s": "playing", "a": {"friendly_name": "A", "supported_features": 524_288 | 131_072, "group_members": ["media_player.a", "media_player.b"]}});
    for event in [Event::Connected, Event::Dashboard { url_path: None, config }, Event::States(json!({"a": {"media_player.a": player}}))] {
        app.borrow_mut().handle(event);
    }
    let test = Test { headless, window, app, sent };
    test.settle();

    // The root, and a folder with many songs.
    let asked = test.open("browse-media");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, json!({"type": "media_player/browse_media", "entity_id": "media_player.a"}));
    assert!(test.window.get_details_open());
    assert_eq!(test.window.get_details().name, "Media");
    test.answer(asked[0].1, Ok(folder("Sources", "directory", json!({}), vec![media("Songs", "songs", "directory", false, true), media("Speech", "media-source://tts/demo", "app", false, true)])));
    assert_eq!(test.window.get_details().name, "Sources");
    assert!(!test.window.get_details().back);
    assert_eq!(test.texts(), ["Songs", "Speech"]);
    test.tap(LEFT + 50.0, TOP + 100.0);
    let asked = test.asked();
    assert_eq!(asked[0].0["media_content_id"], "songs");
    assert_eq!(asked[0].0["media_content_type"], "directory");
    let mut songs: Vec<Value> = (1..=2000).map(|n| media(&format!("Song {n}"), &format!("song/{n}"), "track", true, false)).collect();
    songs[1700]["title"] = "Ștefan".into();
    test.answer(asked[0].1, Ok(folder("Songs", "track", json!({"not_shown": 1}), songs)));
    assert!(test.window.get_details().back);
    let shown = test.texts();
    assert_eq!(shown[0], "Song 1");
    assert!(shown.len() < 40, "only what is near the visible part: {}", shown.len());
    assert!(test.window.get_details_height() > 2000.0 * 48.0);

    // The rest comes when the window is scrolled.
    for _ in 0..4 {
        test.headless.press(500.0, 700.0);
        for step in 1..=6 {
            test.headless.move_to(500.0, 700.0 - 90.0 * step as f32);
            test.headless.update();
        }
        test.headless.release(500.0, 160.0);
        test.settle();
    }
    assert!(!test.texts().contains(&"Song 1".to_string()));
    assert!(test.texts().len() < 45);

    // Filtering ignores accents, and shows the list from its beginning.
    test.sent.take();
    test.tap(LEFT + 300.0, TOP + 33.0);
    test.write("stef");
    assert_eq!(test.texts(), ["Ștefan", "1 item incompatible with the currently selected player is hidden"]);
    test.tap(LEFT + 300.0, TOP + 62.0 + 10.0 + 32.0);
    assert_eq!(test.played(), [json!(["play_media", "media_player.a", "song/1701", "track"])]);
    assert!(test.window.get_details_open(), "the window stays for more");

    // Back does not ask again.
    test.tap(LEFT + 8.0, TOP - 30.0);
    assert!(test.asked().is_empty());
    assert_eq!(test.texts(), ["Songs", "Speech"]);

    // Text to be spoken.
    test.tap(LEFT + 250.0, TOP + 100.0);
    let asked = test.asked();
    test.answer(asked[0].1, Ok({
        let mut speech = media("Speech", "media-source://tts/demo", "app", false, true);
        speech["children"] = json!([]);
        speech
    }));
    test.tap(640.0, TOP + 5.0 + 16.0 + 41.0);
    test.write("Hi & bye");
    test.tap(640.0 + 216.0 - 30.0, TOP + 5.0 + 16.0 + 108.0);
    assert_eq!(test.played(), [json!(["play_media", "media_player.a", "media-source://tts/demo?message=Hi%20%26%20bye", "audio/mp3"])]);
    test.tap(LEFT + 8.0, TOP - 30.0);

    // Searching in a folder that can do it.
    test.tap(LEFT + 50.0, TOP + 100.0);
    let asked = test.asked();
    let late = asked[0].1;
    test.answer(late, Ok(folder("Songs", "album", json!({"can_search": true, "search_media_classes": ["track", "album"]}), vec![media("Album", "album/1", "album", true, true)])));
    test.tap(LEFT + 300.0, TOP + 25.0);
    test.write("moon\n");
    let asked = test.asked();
    assert_eq!(asked[0].0, json!({"type": "media_player/search_media", "entity_id": "media_player.a", "media_content_id": "songs", "media_content_type": "directory", "search_query": "moon"}));
    test.answer(late, Err(("", "too late")));
    assert_eq!(test.window.get_toast(), "");
    test.answer(asked[0].1, Ok(json!({"result": [media("Moon", "song/moon", "track", true, false)]})));
    assert_eq!(test.texts(), ["Moon"]);
    // Limited to one class, it searches again.
    let menu = 1280.0 - 128.0 - 16.0 - 80.0 - 8.0 - 20.0;
    test.tap(menu, TOP + 33.0);
    assert!(test.window.get_menu_open());
    test.window.invoke_choose(0);
    test.settle();
    let asked = test.asked();
    assert_eq!(asked[0].0["media_filter_classes"], json!(["album"]));
    test.answer(asked[0].1, Ok(json!({"result": []})));
    assert_eq!(test.texts(), ["No results found"]);
    // The cross shows the folder again.
    test.tap(menu - 28.0 - 22.0, TOP + 33.0);
    assert_eq!(test.texts(), ["Album"]);
    // The small button plays what a tap beside it opens.
    test.tap(LEFT - 8.0 + 186.0 - 33.0, TOP + 62.0 + 16.0 + 184.0 - 31.0);
    assert_eq!(test.played(), [json!(["play_media", "media_player.a", "album/1", "album"])]);

    // An error leads back, and at the root it closes the window.
    test.tap(LEFT + 50.0, TOP + 62.0 + 60.0);
    let asked = test.asked();
    test.answer(asked[0].1, Err(("home_assistant_error", "It is broken")));
    assert_eq!(test.window.get_toast(), "Media browsing error: It is broken");
    assert_eq!(test.texts(), ["Album"]);
    test.tap(1280.0 - 128.0 - 32.0, TOP - 30.0);
    assert!(!test.window.get_details_open());
    let asked = test.open("browse-media");
    test.answer(asked[0].1, Err(("home_assistant_error", "It is broken")));
    assert!(!test.window.get_details_open());

    // The window to group players asks for all of them.
    let asked = test.open("join");
    assert_eq!(asked.len(), 4);
    let state = |id: &str, features: u64| json!({"entity_id": id, "state": "idle", "attributes": {"friendly_name": id, "supported_features": features}});
    let entry = |id: &str, platform: &str, device: &str| json!({"ei": id, "pl": platform, "di": device});
    let players = ["media_player.a", "media_player.b", "media_player.c", "media_player.d"];
    let answers = [
        json!([state(players[0], 524_288), state(players[1], 524_288), state(players[2], 524_288), state(players[3], 1), state("media_player.e", 524_288), state("light.a", 524_288)]),
        json!({"entities": [entry(players[0], "x", "1"), entry(players[1], "x", "2"), entry(players[2], "x", "3"), entry(players[3], "x", "4"), entry("media_player.e", "y", "5"), entry("light.a", "x", "6")]}),
        json!([{"id": "1", "name": "Kitchen", "area_id": "k"}, {"id": "2", "name": "Bath"}, {"id": "3", "name": "Hall", "name_by_user": "Entry"}]),
        json!([{"area_id": "k", "name": "Ground floor"}]),
    ];
    for ((_, ticket), answer) in asked.iter().zip(answers) {
        test.answer(*ticket, Ok(answer));
    }
    assert_eq!(test.texts(), ["Kitchen", "Ground floor", "Bath", "Entry", "Apply", "Cancel"]);
    let switches = || test.items().iter().filter(|i| i.kind == Kind::Switch).map(|i| (i.toggle, i.disabled)).collect::<Vec<_>>();
    assert_eq!(switches(), [(2, true), (2, false), (1, false)]);
    let place = |index: usize| {
        let item = test.items().into_iter().filter(|i| i.kind == Kind::Switch).nth(index).unwrap();
        (374.0 + item.x + 24.0, item.y + 20.0)
    };
    let top = (HEIGHT - (64.0 + test.window.get_details_height())).min(80.0) / 2.0 + 64.0;
    for index in 0..3 {
        let (x, y) = place(index);
        test.tap(x, top + y);
    }
    assert_eq!(switches(), [(2, true), (1, false), (2, false)], "the player itself stays");
    // First all of them are joined, and then the others leave.
    let apply = (350.0 + 580.0 - 50.0, top + test.window.get_details_height() - 36.0);
    test.tap(apply.0, apply.1);
    let asked = test.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, json!({"type": "call_service", "domain": "media_player", "service": "join", "service_data": {"group_members": [players[2]]}, "target": {"entity_id": players[0]}}));
    test.answer(asked[0].1, Err(("", "Out of reach")));
    assert!(test.texts().contains(&"Out of reach".to_string()));
    assert!(test.window.get_details_open());
    test.tap(apply.0, (HEIGHT - 64.0 - test.window.get_details_height()).min(80.0) / 2.0 + 64.0 + test.window.get_details_height() - 36.0);
    let asked = test.asked();
    test.answer(asked[0].1, Ok(Value::Null));
    let asked = test.asked();
    assert_eq!((&asked[0].0["service"], &asked[0].0["target"]["entity_id"]), (&json!("unjoin"), &json!(players[1])));
    test.answer(asked[0].1, Ok(Value::Null));
    assert!(!test.window.get_details_open());

    // Without a connection there is nothing to wait for.
    test.open("browse-media");
    test.app.borrow_mut().handle(Event::Disconnected("gone".into()));
    test.settle();
    assert!(!test.window.get_details_open());
}
