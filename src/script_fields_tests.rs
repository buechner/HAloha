use super::*;
use crate::cards::View;
use crate::details::Page;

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
