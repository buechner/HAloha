use super::*;
use crate::cards::View;
use crate::details::Page;
use slint::Model;

fn script(fields: Value) -> Store {
    let mut store = Store::new("en");
    store.apply_states(&json!({"a": {"script.new_name": {"s": "off", "a": {"mode": "single", "current": 0}}}}));
    store.apply_feed(Feed::Entry { entity: "script.new_name".into() }, &json!({"script.new_name": {"unique_id": "old", "options": {}}}), 0.0);
    // The fields are only known after the window has been opened.
    prepare(&mut store, Some("script.new_name"));
    assert!(show(&store, "script.new_name").feeds.contains(&Feed::Scripts));
    store.apply_feed(Feed::Scripts, &json!({"old": {"description": "Says **it**", "fields": fields}}), 0.0);
    prepare(&mut store, Some("script.new_name"));
    store
}

fn show(store: &Store, id: &str) -> View {
    Builder::new(store, 352.0, true, 0.0).details(store.get(id).unwrap(), Page::Main)
}

/// Sends a command the way the app does it.
fn send(store: &mut Store, command: Command) {
    let command = catch(command).expect("for a field");
    apply(store, &command);
    let owner = store.typed.owner.clone();
    prepare(store, owner.as_deref());
}

fn presses(view: &View) -> Vec<Command> {
    let one = view.actions.iter().flat_map(|a| a.press.iter().chain(&a.presses));
    one.filter_map(|p| if let Press::Call(command) = p { Some(command.clone()) } else { None }).collect()
}

/// What the script would get, if it may run.
fn run(store: &Store) -> Option<Value> {
    presses(&show(store, "script.new_name")).into_iter().find_map(|c| match c {
        Command::CallService { service, data, .. } if service == "old" => Some(data),
        _ => None,
    })
}

#[test]
fn starts_with_the_defaults() {
    let store = script(json!({
        "volume": {"default": 40, "selector": {"number": {"min": 0, "max": 100}}},
        "loud": {"required": true, "selector": {"boolean": null}},
        "quiet": {"selector": {"boolean": null}},
        "more": {"fields": {"voice": {"default": "b", "selector": {"select": {"options": ["a", "b"]}}}}},
        "plain": {"default": 1},
    }));
    assert_eq!(run(&store), Some(json!({"volume": 40, "loud": false, "voice": "b"})));
    // It is known by the name it was made with.
    assert_eq!(service(&store, "script.new_name"), "old");
    assert_eq!(service(&store, "script.other"), "other");
}

#[test]
fn runs_only_with_everything_that_is_required() {
    let mut store = script(json!({"text": {"required": true, "selector": {"text": null}}, "extra": {"selector": {"object": null}}}));
    assert_eq!(run(&store), None);
    send(&mut store, call("input_text.=text", "set_value", json!({"value": "Hi"})));
    assert_eq!(run(&store), Some(json!({"text": "Hi"})));
    send(&mut store, call("input_text.=text", "set_value", json!({"value": ""})));
    assert_eq!(run(&store), None);
}

#[test]
fn every_kind_of_field_can_be_changed() {
    let mut store = script(json!({
        "number": {"selector": {"number": {"min": 0, "max": 1, "step": 0.1}}},
        "one": {"selector": {"select": {"options": [{"value": "a", "label": "A"}, {"value": "b", "label": "B"}]}}},
        "many": {"selector": {"select": {"options": ["a", "b"], "multiple": true}}},
        "day": {"selector": {"date": null}},
        "time": {"selector": {"time": null}},
        "moment": {"selector": {"datetime": null}},
        "wait": {"default": "00:01:30", "selector": {"duration": null}},
    }));
    let date = |date: &str| json!({"date": date});
    for (id, service, more) in [
        ("input_number.=number", "set_value", json!({"value": 0.5})),
        ("input_select.=one", "select_option", json!({"option": "b"})),
        ("input_select.=many", "toggle_option", json!({"option": "a"})),
        ("input_select.=many", "toggle_option", json!({"option": "b"})),
        ("input_select.=many", "toggle_option", json!({"option": "a"})),
        ("input_datetime.=day", "set_datetime", date("2026-07-01")),
        ("input_datetime.=time", "set_datetime", json!({"time": "08:05:00"})),
        // A time without a day is not kept.
        ("input_datetime.=moment", "set_datetime", json!({"time": "08:05:00"})),
        ("input_datetime.=moment", "set_datetime", date("2026-07-01")),
        ("input_datetime.=moment", "set_datetime", json!({"time": "09:00:00"})),
        ("input_datetime.=moment", "set_datetime", date("2026-07-02")),
    ] {
        send(&mut store, call(id, service, more));
    }
    assert!(typed(&mut store, "duration.=wait", "m5") && !typed(&mut store, "time.a", "m5"));
    let wanted = json!({
        "number": 0.5, "one": "b", "many": ["b"], "day": "2026-07-01", "time": "08:05:00", "moment": "2026-07-02 09:00:00",
        "wait": {"hours": 0, "minutes": 5, "seconds": 30},
    });
    assert_eq!(run(&store), Some(wanted));
}

#[test]
fn a_box_decides_about_optional_fields() {
    let mut store = script(json!({
        "level": {"selector": {"number": {"min": 5, "max": 10}}},
        "text": {"selector": {"text": null}},
        "on": {"default": true, "selector": {"boolean": null}},
    }));
    let tick = |store: &Store, key: &str| {
        presses(&show(store, "script.new_name")).into_iter().find(|c| matches!(c, Command::CallService { service, data, .. }
            if service == "use" && data["entity_id"].as_str().unwrap().ends_with(&format!(".={key}"))))
    };
    assert!(tick(&store, "on").is_none(), "a switch that is on needs no box");
    let disabled = |store: &Store| show(store, "script.new_name").items.iter().filter(|i| i.kind == Kind::Input && i.disabled).count();
    assert_eq!(disabled(&store), 2);
    let (level, text) = (tick(&store, "level").unwrap(), tick(&store, "text").unwrap());
    send(&mut store, level);
    send(&mut store, text);
    assert_eq!((run(&store), disabled(&store)), (Some(json!({"on": true, "level": 5})), 0));
    let level = tick(&store, "level").unwrap();
    send(&mut store, level);
    assert_eq!((run(&store), disabled(&store)), (Some(json!({"on": true})), 1));
}

#[test]
fn entities_are_chosen_by_their_filter() {
    let raw = json!({"selector": {"entity": {"filter": [{"domain": "light"}, {"domain": ["sensor"], "device_class": "battery"}], "exclude_entities": ["light.c"]}}});
    let old = json!({"selector": {"entity": {"domain": "light"}}});
    let mut store = Store::new("en");
    store.candidates = Some(candidates(&json!([
        {"entity_id": "light.b", "attributes": {"friendly_name": "Zoo"}}, {"entity_id": "light.a", "attributes": {"friendly_name": "attic"}},
        {"entity_id": "light.c", "attributes": {}}, {"entity_id": "sensor.a", "attributes": {"device_class": "battery"}}, {"entity_id": "sensor.b", "attributes": {}},
    ])));
    let ids = |raw: &Value| Field::new("x", raw).unwrap().options(&store).into_iter().map(|o| o.0).collect::<Vec<_>>();
    assert_eq!(ids(&raw), ["light.a", "sensor.a", "light.b"]);
    assert_eq!(ids(&old), ["light.a", "light.c", "light.b"]);
}

#[test]
fn an_old_group_has_the_slider_of_its_members() {
    let mut store = Store::new("en");
    let lamp = |state: &str, level: u32| json!({"s": state, "a": {"brightness": level, "supported_color_modes": ["brightness"]}, "lu": 1.0});
    store.apply_states(&json!({"a": {
        "group.lamps": {"s": "on", "a": {"entity_id": ["light.a", "light.b"], "friendly_name": "Lamps"}}, "light.a": lamp("off", 0), "light.b": lamp("on", 128),
    }}));
    prepare(&mut store, Some("group.lamps"));
    let view = show(&store, "group.lamps");
    let (item, actions) = view.items.iter().zip(&view.actions).find(|(i, _)| i.kind == Kind::Slide).unwrap();
    assert_eq!((item.slide.value, actions.dial.as_ref().unwrap().entity.as_str()), (50.0, "light.>group.lamps"));
    // Home Assistant only knows the group.
    match catch(call("light.>group.lamps", "turn_on", json!({"brightness_pct": 20}))) {
        Err(Command::CallService { domain, data, .. }) => assert_eq!((domain.as_str(), &data["entity_id"]), ("light", &json!("group.lamps"))),
        other => panic!("{other:?}"),
    }
    // A slider that has been moved stays until there is news.
    store.entities.get_mut("light.>group.lamps").unwrap().attributes.insert("brightness".into(), 51.into());
    prepare(&mut store, Some("group.lamps"));
    assert_eq!(store.get("light.>group.lamps").unwrap().attr_f64("brightness"), Some(51.0));
    store.apply_states(&json!({"a": {"light.b": lamp("on", 200)}}));
    prepare(&mut store, Some("group.lamps"));
    assert_eq!(store.get("light.>group.lamps").unwrap().attr_f64("brightness"), Some(200.0));
    // Nothing stays when the window closes.
    prepare(&mut store, None);
    assert_eq!(store.entities.len(), 3);
}

#[test]
fn times_have_seconds_unless_configured() {
    let mut store = script(json!({
        "exact": {"required": true, "default": "08:05:07", "selector": {"time": null}},
        "short": {"required": true, "default": "08:05", "selector": {"time": {"no_second": true}}},
        "moment": {"required": true, "default": "2026-07-01 09:10:11", "selector": {"datetime": null}},
    }));
    for (half_days, width, wide) in [(false, 500.0, [191.0, 124.0, 191.0]), (true, 500.0, [271.0, 204.0, 271.0]), // The boxes in front of the fields need some of it.
        (true, 260.0, [226.0, 204.0, 226.0])] {
        store.locale.half_days = half_days;
        let mut ui = Builder::new(&store, width, true, 0.0);
        let end = ui.script_fields(store.get("script.new_name").unwrap(), 0.0, width);
        let items = ui.finish(end).items;
        let times: Vec<_> = items.iter().filter(|i| i.kind == Kind::Time).collect();
        assert_eq!(times.iter().map(|t| (t.toggle, t.primary.as_str())).collect::<Vec<_>>(), [(1, "07"), (0, ""), (1, "11")]);
        assert_eq!((times[1].value.as_str(), times[1].secondary.as_str()), ("8", "05"));
        assert_eq!([times[0].w, times[1].w, times[2].w], wide);
        assert!(times.iter().all(|t| t.x + t.w <= width));
    }
}

#[test]
fn texts_can_be_added_changed_and_removed() {
    let mut store = script(json!({
        "names": {"required": true, "default": ["a", "b"], "selector": {"text": {"multiple": true}}},
        "more": {"selector": {"text": {"multiple": true}}},
        "letter": {"default": "one\ntwo", "selector": {"text": {"multiline": true}}},
    }));
    let inputs = |store: &Store| {
        let view = show(store, "script.new_name");
        view.items.iter().filter(|i| i.kind == Kind::Input).map(|i| (i.key.to_string(), i.value.to_string(), i.fixed)).collect::<Vec<_>>()
    };
    let text = |number: usize| format!("input_text.=names.={number}");
    assert_eq!(inputs(&store), [(text(1), "a".into(), false), (text(2), "b".into(), false)]);
    // What is typed is for its text, even if the one before has gone.
    send(&mut store, call(&text(1), "remove_item", json!({})));
    let typed = crate::value_row::set_text(store.get(&text(2)).unwrap(), "c").unwrap();
    send(&mut store, typed);
    send(&mut store, call(&text(1), "set_value", json!({"value": "x"})));
    assert_eq!(run(&store).unwrap()["names"], json!(["c"]));
    assert!(store.get(&text(1)).is_none());
    send(&mut store, call("input_text.=names", "add_item", json!({})));
    assert_eq!(inputs(&store), [(text(2), "c".into(), false), (text(3), "".into(), true)]);
    seen(&mut store);
    assert!(inputs(&store).iter().all(|i| !i.2), "the cursor goes there only once");
    assert_eq!(run(&store), Some(json!({"names": ["c", ""], "letter": "one\ntwo"})));
    for number in [2, 3] {
        send(&mut store, call(&text(number), "remove_item", json!({})));
    }
    assert_eq!(run(&store), None, "it is required");
    let area = show(&store, "script.new_name").items.into_iter().find(|i| i.kind == Kind::TextArea).unwrap();
    assert_eq!((area.value.as_str(), area.h), ("one\ntwo", 94.0));
    send(&mut store, call("input_text.=letter", "set_value", json!({"value": "1\n2\n3\n4\n5"})));
    let area = show(&store, "script.new_name").items.into_iter().find(|i| i.kind == Kind::TextArea).unwrap();
    assert_eq!(area.h, 112.5);
}

#[test]
fn colours_have_sliders() {
    let mut store = script(json!({
        "color": {"required": true, "default": [255, 0, 0], "selector": {"color_rgb": null}},
        "free": {"selector": {"color_rgb": {}}},
        "white": {"selector": {"color_temp": {"unit": "kelvin", "min": 2000}}},
        "old": {"default": 200, "selector": {"color_temp": null}},
    }));
    let slides = |store: &Store| show(store, "script.new_name").items.into_iter().filter(|i| i.kind == Kind::Slide).map(|i| i.slide).collect::<Vec<_>>();
    let all = slides(&store);
    assert_eq!(all.iter().map(|s| (s.min, s.max, s.has_value, s.value)).collect::<Vec<_>>(), [
        (0.0, 360.0, true, 0.0), (0.0, 100.0, true, 100.0), (0.0, 100.0, true, 100.0),
        (0.0, 360.0, false, 0.0), (0.0, 100.0, false, 0.0), (0.0, 100.0, false, 0.0),
        (2000.0, 6500.0, false, 2000.0), (153.0, 500.0, true, 200.0),
    ]);
    // The way the app changes something with a slider.
    let slide = |store: &mut Store, id: &str, field: Changes, value: f64| {
        let spec = DialSpec { entity: id.into(), field, min: 0.0, max: 1000.0, step: 1.0 };
        let entity = store.entities.get_mut(id).unwrap();
        let (service, data) = field.write(entity, &spec, 1, value);
        send(store, call(id, service, data));
    };
    slide(&mut store, "color.=color", Changes::Hue, 240.0);
    assert_eq!(run(&store).unwrap()["color"], json!([0, 0, 255]));
    slide(&mut store, "color.=color", Changes::Brightness, 0.0);
    assert_eq!(run(&store).unwrap()["color"], json!([0, 0, 0]));
    // Black still knows its colour.
    slide(&mut store, "color.=color", Changes::Brightness, 100.0);
    slide(&mut store, "color.=color", Changes::Saturation, 50.0);
    assert_eq!(run(&store).unwrap()["color"], json!([128, 128, 255]));
    slide(&mut store, "input_number.=white", Changes::Number, 3000.0);
    let sent = run(&store).unwrap();
    assert_eq!((&sent["white"], &sent["old"], sent.get("free")), (&json!(3000), &json!(200), None));
    // The first value of a colour that has none yet.
    send(&mut store, call("color.=free", "use", json!({"on": true, "value": null})));
    assert!(store.get("color.=free").is_some());
    slide(&mut store, "color.=free", Changes::Hue, 120.0);
    assert_eq!(run(&store).unwrap()["free"], json!([0, 255, 0]));
}

#[test]
fn chooses_floors_labels_and_devices() {
    let mut store = script(json!({
        "floor": {"selector": {"floor": null}},
        "labels": {"selector": {"label": {"multiple": true}}},
        "device": {"selector": {"device": {"filter": {"integration": "hue"}}}},
    }));
    use crate::script_choices::Source;
    let feeds = show(&store, "script.new_name").feeds;
    for source in [Source::Floors, Source::Labels, Source::Devices, Source::Areas, Source::Entities, Source::Integrations] {
        assert_eq!(feeds.iter().filter(|f| **f == Feed::Source(source)).count(), 1, "{source:?}");
    }
    store.apply_feed(Feed::Source(Source::Floors), &json!([{"floor_id": "up", "name": "Upstairs"}, {"floor_id": "g", "name": "Ground"}]), 0.0);
    store.apply_feed(Feed::Source(Source::Labels), &json!([{"label_id": "x", "name": "Xmas"}, {"label_id": "e", "name": "evening"}]), 0.0);
    for key in ["input_select.=floor", "input_select.=labels", "input_select.=device"] {
        send(&mut store, call(key, "use", json!({"on": true, "value": null})));
    }
    // Each opens a list of its own with a search.
    let lists = |store: &Store| {
        let view = show(store, "script.new_name");
        view.actions.iter().flat_map(|a| a.press.iter().chain(&a.presses)).filter(|p| matches!(p, Press::Choose(Act::Open(_)))).cloned().collect::<Vec<_>>()
    };
    let wanted = [("floor", What::One), ("labels", What::Several(None)), ("device", What::One)].map(|(key, what)| Press::Choose(Act::Open(Picker::new(key, what))));
    assert_eq!(lists(&store), wanted);
    send(&mut store, call("input_select.=floor", "select_option", json!({"option": "g"})));
    let add = |option: &str, replace: Value| call("input_select.=labels", "add_option", json!({"option": option, "replace": replace}));
    let empty = show(&store, "script.new_name").height;
    for command in [add("e", Value::Null), add("x", Value::Null), add("x", Value::Null)] {
        send(&mut store, command);
    }
    assert_eq!(run(&store), Some(json!({"floor": "g", "labels": ["e", "x"]})));
    assert_eq!(show(&store, "script.new_name").height - empty, 2.0 * 48.0 + 14.0);
    let texts: Vec<String> = show(&store, "script.new_name").items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string()).collect::<Vec<_>>()).collect();
    assert!(texts.contains(&"evening".into()) && texts.contains(&"Xmas".into()));
    // Another one takes the place of the first.
    send(&mut store, add("new", json!("e")));
    assert_eq!(run(&store).unwrap()["labels"], json!(["new", "x"]));
    for gone in ["new", "x"] {
        send(&mut store, call("input_select.=labels", "toggle_option", json!({"option": gone})));
    }
    assert_eq!(run(&store), Some(json!({"floor": "g"})));
}

#[test]
fn a_list_knows_which_scripts_ask_for_something() {
    let mut store = Store::new("en");
    assert!(asks(&store, "script.a", false, &Value::Null), "not known yet");
    store.apply_feed(Feed::Forms, &json!({"a": ["text"], "b": []}), 0.0);
    let any = |id: &str| asks(&store, id, false, &Value::Null);
    assert_eq!([any("script.a"), any("script.b"), any("script.c")], [true, true, false]);
    // The button of a card only needs what is required.
    let strict = |id: &str, given: Value| asks(&store, id, true, &given);
    assert_eq!([strict("script.a", json!({"other": 1})), strict("script.a", json!({"text": "x"})), strict("script.b", Value::Null)], [true, false, false]);
    // What the button knows is filled in.
    store.apply_states(&json!({"a": {"script.a": {"s": "off", "a": {}}}}));
    store.given = Some(json!({"other": 1}));
    prepare(&mut store, Some("script.a"));
    let field = |default: Value| json!({"default": default, "selector": {"number": {"min": 0, "max": 9}}});
    store.apply_feed(Feed::Scripts, &json!({"a": {"fields": {"other": field(json!(5)), "text": field(json!(6))}}}), 0.0);
    prepare(&mut store, Some("script.a"));
    assert_eq!(data(&store), json!({"other": 1, "text": 6}));
}

#[test]
fn a_target_has_parts_of_several_kinds() {
    let mut store = script(json!({"who": {"required": true, "selector": {"target": {"entity": {"domain": "light"}}}}}));
    let id = "input_text.=who";
    let add = |kind: &str, part: &str| call(id, "add_target", json!({"kind": kind, "id": part, "replace": null}));
    assert_eq!(run(&store), None);
    let ends = |store: &Store| show(store, "script.new_name").height;
    let empty = ends(&store);
    send(&mut store, add("entity", "light.a"));
    assert_eq!(run(&store), Some(json!({"who": {"entity_id": "light.a"}})));
    for (kind, part) in [("entity", "light.b"), ("entity", "light.b"), ("floor", "up"), ("area", "bath")] {
        send(&mut store, add(kind, part));
    }
    assert_eq!(run(&store), Some(json!({"who": {"entity_id": ["light.a", "light.b"], "floor_id": "up", "area_id": "bath"}})));
    let feeds = show(&store, "script.new_name").feeds;
    assert!(feeds.contains(&Feed::Reach { kind: "floor".into(), id: "up".into(), main: true }) && feeds.contains(&Feed::Candidates { domains: vec!["light".into()] }));
    // Two groups with four rows, or one of them folded.
    let open = ends(&store);
    assert_eq!(open - empty, 2.0 * 29.0 + 4.0 * 48.0 + 14.0);
    send(&mut store, call(id, "fold", json!({"group": "area"})));
    assert_eq!(open - ends(&store), 2.0 * 48.0);
    send(&mut store, call(id, "add_target", json!({"kind": "floor", "id": "down", "replace": ["area", "bath"]})));
    assert_eq!((ends(&store), run(&store)), (open, Some(json!({"who": {"entity_id": ["light.a", "light.b"], "floor_id": ["up", "down"]}}))));
    for (kind, part) in [("floor", "up"), ("floor", "down"), ("entity", "light.a"), ("entity", "light.b")] {
        send(&mut store, call(id, "remove_target", json!({"kind": kind, "id": part})));
    }
    assert_eq!((run(&store), ends(&store)), (None, empty));
}

#[test]
fn media_need_a_player_or_types() {
    let mut store = script(json!({"song": {"selector": {"media": null}}, "photos": {"selector": {"media": {"accept": ["image/*"], "multiple": true}}}}));
    let feeds = show(&store, "script.new_name").feeds;
    assert!(feeds.contains(&Feed::Candidates { domains: vec!["media_player".into()] }));
    store.candidates = Some(candidates(&json!([
        {"entity_id": "media_player.tv", "attributes": {"supported_features": 131072}}, {"entity_id": "media_player.old", "attributes": {}},
    ])));
    send(&mut store, call("input_text.=song", "use", json!({"on": true, "value": null})));
    let starts = |store: &Store| {
        let view = show(store, "script.new_name");
        view.actions.iter().flat_map(|a| a.presses.clone()).filter(|p| matches!(p, Press::Media(crate::media_browser::Act::Start(..)))).count()
    };
    assert_eq!(starts(&store), 0, "there is no player yet");
    let player = |id: &str| call("input_text.=song", "set_media", json!({"index": null, "value": {"entity_id": id, "media_content_id": "", "media_content_type": ""}}));
    send(&mut store, player("media_player.tv"));
    assert_eq!((starts(&store), show(&store, "script.new_name").items.iter().filter(|i| i.kind == Kind::Input).count()), (1, 0));
    // One that shows nothing gets what is typed.
    send(&mut store, player("media_player.old"));
    let view = show(&store, "script.new_name");
    let keys: Vec<_> = view.items.iter().filter(|i| i.kind == Kind::Input).map(|i| i.key.to_string()).collect();
    assert_eq!((starts(&store), keys.len()), (0, 2));
    let typed = crate::value_row::set_text(store.get(&keys[0]).unwrap(), "abc").unwrap();
    send(&mut store, typed);
    assert_eq!(run(&store).unwrap()["song"], json!({"entity_id": "media_player.old", "media_content_id": "abc", "media_content_type": ""}));
    // Several have a place for one more.
    let photo = |index: usize, value: Value| call("input_text.=photos", "set_media", json!({"index": index, "value": value}));
    send(&mut store, photo(0, json!({"media_content_id": "a"})));
    assert_eq!(starts(&store), 2);
    send(&mut store, photo(1, json!({"media_content_id": "b"})));
    send(&mut store, photo(0, Value::Null));
    assert_eq!(run(&store).unwrap()["photos"], json!([{"media_content_id": "b"}]));
    send(&mut store, photo(0, Value::Null));
    assert_eq!(run(&store).unwrap().get("photos"), None);
}
