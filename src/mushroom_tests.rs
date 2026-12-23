//! Positions and sizes here were measured in a browser with the original cards.

use super::*;
use crate::cards::View;
use crate::store::Store;
use crate::{Item, Kind};
use slint::Model;

fn store() -> Store {
    let mut store = Store::new("en");
    store.apply_states(&json!({"a": {
        "switch.a": {"s": "on", "a": {"friendly_name": "Coffee machine", "icon": "mdi:coffee"}},
        "switch.off": {"s": "off", "a": {"friendly_name": "Coffee machine", "entity_picture": "/local/a.png"}},
        "switch.gone": {"s": "unavailable", "a": {}},
        "weather.a": {"s": "sunny", "a": {"temperature": 21, "temperature_unit": "°C"}},
        "alarm_control_panel.a": {"s": "triggered", "a": {}},
        "light.a": {"s": "on", "a": {
            "friendly_name": "Sofa lamp", "brightness": 128, "rgb_color": [255, 120, 40], "hs_color": [22.3, 84.3],
            "color_temp_kelvin": 3000, "min_color_temp_kelvin": 2000, "max_color_temp_kelvin": 6500,
            "supported_color_modes": ["color_temp", "hs"], "color_mode": "hs",
        }},
        "light.off": {"s": "off", "a": {"friendly_name": "Sofa lamp", "supported_color_modes": ["brightness"]}},
    }}));
    store
}

fn show(store: &Store, kind: &str, mut card: Value, w: f32) -> View {
    card["type"] = format!("custom:mushroom-{kind}-card").into();
    let mut ui = Builder::new(store, w, true, 0.0);
    let h = ui.measure(&card, w);
    ui.place(&card, Rect { x: 0.0, y: 0.0, w, h });
    ui.finish(h)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

/// Text with its left end and its middle.
fn texts(view: &View) -> Vec<(String, f32, f32)> {
    let of = |item: &Item| item.labels.iter().filter(|l| !l.icon).map(|l| (l.text.to_string(), item.x + l.x, item.y + l.y)).collect::<Vec<_>>();
    view.items.iter().flat_map(of).collect()
}

fn slides(view: &View) -> Vec<&Item> {
    view.items.iter().filter(|i| i.kind == Kind::Slide).collect()
}

#[test]
fn entity_cards_have_the_sizes_of_the_original() {
    let store = store();
    let place = |config: Value| {
        let view = show(&store, "entity", config, 300.0);
        (view.height, texts(&view))
    };
    let two = place(json!({"entity": "switch.a"}));
    assert_eq!((two.0, two.1[0].clone(), two.1[1].clone()), (56.0, ("Coffee machine".into(), 56.0, 20.0), ("On".into(), 56.0, 38.0)));
    let tall = place(json!({"entity": "switch.a", "layout": "vertical"}));
    assert!(tall.0 == 102.0 && near(tall.1[0].1, 99.7) && tall.1[0].2 == 66.0 && near(tall.1[1].1, 142.2));
    assert_eq!(place(json!({"entity": "switch.a", "layout": "vertical", "secondary_info": "none"})).0, 86.0);
    let one = place(json!({"entity": "switch.a", "hide_name": true}));
    assert_eq!((one.0, &one.1[..]), (56.0, &[("On".to_string(), 56.0, 28.0)][..]));
    assert_eq!(place(json!({"entity": "switch.a", "icon_type": "none"})).1[0].1, 10.0);
    assert_eq!(place(json!({})).0, 0.0);
    let missing = place(json!({"entity": "switch.missing"}));
    assert_eq!([&missing.1[0].0, &missing.1[1].0], ["switch.missing", "Entity not found"]);
}

#[test]
fn icons_show_state_and_problems() {
    let store = store();
    let inks = |config: Value| {
        let view = show(&store, "entity", config, 300.0);
        view.items[0].labels.iter().filter(|l| l.icon).map(|l| l.color).collect::<Vec<_>>()
    };
    assert_eq!(inks(json!({"entity": "switch.a"})), [rgb(BLUE)]);
    assert_eq!(inks(json!({"entity": "switch.a", "icon_color": "255, 0, 1"})), [rgb(0xff0001)]);
    assert_eq!(inks(json!({"entity": "switch.off", "icon_color": "red"})), [rgb(0x6f6f6f)]);
    assert_eq!(inks(json!({"entity": "switch.gone"})), [rgb(0x6f6f6f), WHITE]);
    let view = show(&store, "entity", json!({"entity": "switch.off", "icon_type": "entity-picture"}), 300.0);
    assert_eq!((view.pictures[0].source.as_str(), view.items[1].kind, view.items[1].w), ("/local/a.png", Kind::Picture, 36.0));
}

#[test]
fn light_controls_share_the_width() {
    let mut store = store();
    let all = json!({"entity": "light.a", "show_brightness_control": true, "show_color_temp_control": true, "show_color_control": true});
    let view = show(&store, "light", all.clone(), 400.0);
    let slide = slides(&view)[0];
    assert_eq!((view.height, slide.x, slide.y, slide.w, slide.h), (110.0, 12.0, 56.0, 268.0, 42.0));
    assert_eq!((slide.slide.value, slide.slide.min, slide.slide.color), (50.0, 1.0, rgb(ORANGE)));
    let buttons: Vec<_> = view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Option).map(|(i, a)| (i.x, a.press.clone())).collect();
    assert_eq!(buttons.iter().map(|b| b.0).collect::<Vec<_>>(), [292.0, 346.0]);
    // A button shows its slider, and the brightness becomes a button.
    let Some(Press::Control { entity, control }) = buttons[1].1.clone() else { panic!("no press") };
    store.controls.insert(entity, control);
    let view = show(&store, "light", all, 400.0);
    assert_eq!((slides(&view).len(), slides(&view)[0].slide.max, slides(&view)[0].slide.colors.row_count()), (1, 360.0, 7));

    store.controls.clear();
    let small = json!({"entity": "light.a", "layout": "horizontal", "show_brightness_control": true, "show_color_control": true});
    let view = show(&store, "light", small, 400.0);
    let slide = slides(&view)[0];
    assert_eq!((view.height, slide.x, slide.y, slide.w, slide.h), (56.0, 195.0, 10.0, 149.0, 36.0));
    let bare = json!({"entity": "light.a", "icon_type": "none", "primary_info": "none", "secondary_info": "none", "show_brightness_control": true});
    assert_eq!(slides(&show(&store, "light", bare, 400.0))[0].w, 380.0);
}

#[test]
fn light_that_is_off_can_hide_its_controls() {
    let store = store();
    let mut card = json!({"entity": "light.off", "show_brightness_control": true, "show_color_control": true});
    let view = show(&store, "light", card.clone(), 400.0);
    // It has no colours, so there is only one control.
    assert_eq!((view.height, slides(&view).len(), slides(&view)[0].w, slides(&view)[0].slide.has_value), (110.0, 1, 376.0, false));
    card["collapsible_controls"] = true.into();
    assert_eq!(show(&store, "light", card.clone(), 400.0).height, 56.0);
    assert_eq!(Light.grid_size(&card).rows, None);
    card["collapsible_controls"] = false.into();
    assert_eq!(Light.grid_size(&card).rows, Some(2));
}

#[test]
fn templates_name_their_variables() {
    let mut store = store();
    let card = json!({"type": "custom:mushroom-template-card", "entity": "switch.a", "area": "hall", "primary": "{{ entity }}", "secondary": "plain", "icon_color": "{% if x %}red{% endif %}"});
    let feeds = crate::card::find("custom:mushroom-template-card").unwrap().feeds(&card);
    let parsed: Vec<Value> = feeds.iter().map(|f| if let Feed::Template { card } = f { serde_json::from_str(card).unwrap() } else { panic!() }).collect();
    // The colour has the name of the older card.
    assert_eq!([&parsed[0]["content"], &parsed[1]["content"]], ["{% if x %}red{% endif %}", "{{ entity }}"]);
    assert_eq!([&parsed[1]["variables"]["entity"], &parsed[1]["variables"]["area"]], ["switch.a", "hall"]);
    assert_eq!(texts(&show(&store, "template", card.clone(), 300.0)).len(), 1);
    store.apply_feed(feeds[1].clone(), &json!({"result": 42}), 0.0);
    assert_eq!(texts(&show(&store, "template", card, 300.0))[0].0, "42");

    let chips = json!({"chips": [
        {"type": "template", "content": "{{ 1 }}"},
        {"type": "conditional", "conditions": [], "chip": {"type": "template", "icon": "{{ 2 }}", "content": "a"}},
    ]});
    assert_eq!(crate::card::find("custom:mushroom-chips-card").unwrap().feeds(&chips).len(), 2);
}

#[test]
fn template_cards_look_like_tiles() {
    let store = store();
    let h = |config: Value| show(&store, "template", config, 300.0).height;
    assert_eq!(h(json!({"primary": "a", "secondary": "b", "icon": "mdi:home"})), 56.0);
    assert!(near(h(json!({"primary": "a", "secondary": "b", "icon": "mdi:home", "vertical": true})), 102.8));
    assert!(near(h(json!({"primary": "a", "secondary": "b\nc\nd", "icon": "mdi:home", "multiline_secondary": true})), 85.6));
    let brightness = json!([{"type": "light-brightness"}]);
    assert_eq!(h(json!({"primary": "a", "entity": "light.a", "features": brightness})), 110.0);
    assert_eq!(h(json!({"entity": "light.a", "features": brightness})), 66.0);

    // Only an entity that can be switched has a button around its icon.
    let icon = |entity: Value| {
        let view = show(&store, "template", json!({"icon": "mdi:home", "primary": "a", "entity": entity}), 300.0);
        (view.items.len(), view.items[0].shapes.row_count(), view.items[0].tappable)
    };
    assert_eq!([icon("switch.a".into()), icon("weather.a".into()), icon(Value::Null)], [(2, 1, true), (1, 0, true), (1, 0, false)]);
    let rows = |config: Value| crate::card::find("custom:mushroom-template-card").unwrap().grid_size(&config).rows;
    assert_eq!(rows(json!({"primary": "a", "vertical": true, "features": brightness})), Some(3));
    assert_eq!(rows(json!({"primary": "a", "multiline_secondary": true})), None);
}

#[test]
fn legacy_templates_grow_with_their_text() {
    let store = store();
    let text = "This is a longer text that needs several lines\nand a new one";
    let card = json!({"primary": "Hello", "secondary": text, "multiline_secondary": true, "icon": "mdi:home"});
    let view = show(&store, "legacy-template", card, 200.0);
    assert_eq!((view.height, texts(&view).len(), view.items[0].tappable), (104.0, 5, false));
}

#[test]
fn titles_align_their_text() {
    let store = store();
    let view = show(&store, "title", json!({"title": "Living room", "subtitle": "Two lamps are on"}), 300.0);
    assert_eq!((view.height, texts(&view)[0].1, texts(&view)[0].2), (96.0, 12.0, 40.0));
    let card = json!({"title": "Living room", "alignment": "center", "title_tap_action": {"action": "navigate"}});
    let view = show(&store, "title", card, 300.0);
    assert!(view.items[0].tappable && near(texts(&view)[0].1, 72.2));
    let view = show(&store, "title", json!({"subtitle": "A subtitle that is long enough for two lines", "alignment": "end"}), 180.0);
    assert_eq!((view.height, texts(&view).len()), (80.0, 2));
}

#[test]
fn chips_stand_in_rows() {
    let store = store();
    let places = |card: Value| show(&store, "chips", card, 400.0).items.iter().map(|i| (i.x, i.w)).collect::<Vec<_>>();
    let found = places(json!({"chips": [
        {"type": "entity", "entity": "switch.a"}, {"type": "entity", "entity": "switch.off", "content_info": "none"},
        {"type": "template", "content": "Text only"}, {"type": "template", "icon": "mdi:home", "content": "Both"},
    ]}));
    for (found, wanted) in found.iter().zip([(0.0, 56.9), (64.9, 38.0), (110.9, 64.3), (183.2, 66.1)]) {
        assert!(near(found.0, wanted.0) && near(found.1, wanted.1), "{found:?} is not {wanted:?}");
    }
    let xs = |card: Value| places(card).iter().map(|p| p.0).collect::<Vec<_>>();
    let three = json!([{"type": "menu"}, {"type": "back"}, {"type": "action"}]);
    assert_eq!(xs(json!({"alignment": "center", "chips": three})), [135.0, 181.0, 227.0]);
    assert_eq!(xs(json!({"alignment": "justify", "chips": three})), [0.0, 181.0, 362.0]);
    // Without its entity a chip is not shown, but the gap stays.
    assert_eq!(xs(json!({"alignment": "end", "chips": [{"type": "menu"}, {"type": "entity", "entity": "switch.missing"}, {"type": "back"}]})), [308.0, 362.0]);
    assert_eq!(xs(json!({"chips": [{"type": "menu"}, {"type": "spacer"}, {"type": "action"}, {"type": "back"}]})), [0.0, 316.0, 362.0]);
    let many: Vec<Value> = (0..12).map(|_| json!({"type": "menu"})).collect();
    assert_eq!(show(&store, "chips", json!({"chips": many}), 400.0).height, 84.0);
}

#[test]
fn chips_show_their_entities() {
    let store = store();
    let view = show(&store, "chips", json!({"chips": [
        {"type": "weather", "entity": "weather.a", "show_conditions": true, "show_temperature": true},
        {"type": "light", "entity": "light.a", "use_light_color": true},
        {"type": "alarm-control-panel", "entity": "alarm_control_panel.a"},
        {"type": "conditional", "conditions": [{"entity": "switch.a", "state": "off"}], "chip": {"type": "menu"}},
        {"type": "back"},
    ]}), 600.0);
    assert_eq!(view.items[0].pictures.row_data(0).unwrap().name, "sunny");
    assert_eq!(texts(&view)[0].0, "Sunny · 21 °C");
    assert_eq!(view.items[1].labels.row_data(0).unwrap().color, rgb(0xff7828));
    assert_eq!((view.actions[1].tap["action"].as_str(), view.actions[1].hold["action"].as_str()), (Some("toggle"), Some("more-info")));
    // Only the icon of an alarm fades, in an item of its own.
    assert!(view.items[3].pulse && !view.items[2].pulse && view.items.len() == 5);
    assert_eq!(view.actions[4].tap["action"], "back");
}
