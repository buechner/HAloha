//! Positions and sizes here were measured in a browser with the original cards.

use super::*;
use crate::cards::View;
use crate::client::Command;
use crate::mushroom::WHITE;
use crate::store::Store;
use crate::{Item, Kind};
use slint::Model;

fn store() -> Store {
    let mut store = Store::new("en");
    store.apply_states(&json!({"a": {
        "cover.a": {"s": "open", "a": {"friendly_name": "Blinds", "current_position": 70, "current_tilt_position": 40, "supported_features": 143}},
        "cover.shut": {"s": "closed", "a": {"current_position": 0, "supported_features": 11}},
        "climate.a": {"s": "heat", "a": {
            "temperature": 21.5, "current_temperature": 20, "current_humidity": 45, "min_temp": 7, "max_temp": 30, "target_temp_step": 0.5,
            "hvac_modes": ["off", "heat", "cool", "auto"], "hvac_action": "heating", "supported_features": 1,
        }},
        "climate.range": {"s": "heat_cool", "a": {
            "target_temp_low": 19, "target_temp_high": 24, "min_temp": 7, "max_temp": 30, "target_temp_step": 1, "hvac_action": "idle", "supported_features": 2,
        }},
        "media_player.a": {"s": "playing", "a": {
            "friendly_name": "Radio", "media_title": "A song", "media_artist": "Somebody", "media_content_type": "music",
            "volume_level": 0.4, "shuffle": false, "repeat": "all", "supported_features": 449_981,
        }},
        "media_player.off": {"s": "off", "a": {"supported_features": 449_981}},
        "fan.a": {"s": "on", "a": {"percentage": 50, "percentage_step": 25, "oscillating": true, "direction": "forward", "supported_features": 7}},
        "person.a": {"s": "Work", "a": {"friendly_name": "Anna"}},
        "zone.work": {"s": "1", "a": {"friendly_name": "Work", "icon": "mdi:briefcase"}},
        "lock.a": {"s": "unlocked", "a": {"supported_features": 1}},
        "lock.code": {"s": "locked", "a": {"code_format": "^\\d+$"}},
        "lock.busy": {"s": "locking", "a": {}},
        "humidifier.a": {"s": "on", "a": {"humidity": 55, "min_humidity": 30, "max_humidity": 80, "current_humidity": 48, "action": "idle"}},
        "number.a": {"s": "30.5", "a": {"min": 0, "max": 50, "step": 0.5, "unit_of_measurement": "l"}},
        "select.a": {"s": "eco", "a": {"options": ["eco", "full"]}},
        "update.a": {"s": "on", "a": {"latest_version": "2", "supported_features": 1}},
        "update.busy": {"s": "on", "a": {"in_progress": true, "supported_features": 1}},
        "update.skipped": {"s": "off", "a": {"latest_version": "2", "skipped_version": "2", "supported_features": 1}},
        "vacuum.a": {"s": "cleaning", "a": {"supported_features": 14236}},
        "vacuum.home": {"s": "docked", "a": {"supported_features": 14236}},
        "alarm_control_panel.a": {"s": "disarmed", "a": {"code_format": "number", "code_arm_required": false}},
        "alarm_control_panel.on": {"s": "triggered", "a": {"code_format": "number"}},
    }}));
    store
}

fn show_in(store: &Store, kind: &str, mut card: Value, w: f32) -> View {
    card["type"] = format!("custom:mushroom-{kind}-card").into();
    let mut ui = Builder::new(store, w, true, 0.0);
    let h = ui.measure(&card, w);
    ui.place(&card, Rect { x: 0.0, y: 0.0, w, h });
    ui.finish(h)
}

fn show(kind: &str, card: Value) -> View {
    show_in(&store(), kind, card, 400.0)
}

/// Left ends and widths of the buttons.
fn buttons(view: &View) -> Vec<(i32, i32)> {
    view.items.iter().filter(|i| i.kind == Kind::Option).map(|i| (i.x.round() as i32, i.w.round() as i32)).collect()
}

/// What the buttons call. `-` is a button that does nothing.
fn services(view: &View) -> Vec<String> {
    let name = |press: &Option<Press>| match press {
        Some(Press::Call(Command::CallService { service, .. })) => service.clone(),
        Some(Press::Code { .. }) => "code".into(),
        Some(Press::Step { up, .. }) => if *up { "up".into() } else { "down".into() },
        Some(Press::Control { control, .. }) => format!("control {control}"),
        Some(Press::Menu(choices)) => format!("menu {}", choices.len()),
        _ => "-".into(),
    };
    view.items.iter().zip(&view.actions).filter(|(i, _)| i.kind == Kind::Option).map(|(_, a)| name(&a.press)).collect()
}

fn texts(view: &View) -> Vec<String> {
    let of = |item: &Item| item.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>();
    view.items.iter().flat_map(of).collect()
}

fn slide(view: &View) -> &Item {
    view.items.iter().find(|i| i.kind == Kind::Slide).unwrap()
}

/// Colours of the icon and of the sign at its corner.
fn inks(view: &View) -> Vec<Color> {
    view.items.iter().filter(|i| i.kind != Kind::Option).flat_map(|i| i.labels.iter().collect::<Vec<_>>()).filter(|l| l.icon).map(|l| l.color).collect()
}

#[test]
fn covers_show_one_control_after_the_other() {
    let mut store = store();
    let card = json!({"entity": "cover.a", "show_buttons_control": true, "show_position_control": true, "show_tilt_position_control": true});
    let view = show_in(&store, "cover", card.clone(), 400.0);
    assert_eq!((view.height, buttons(&view)), (110.0, vec![(12, 101), (123, 101), (233, 101), (346, 42)]));
    assert_eq!(services(&view), ["open_cover", "stop_cover", "close_cover", "control 1"]);
    assert_eq!(texts(&view), ["Blinds", "Open · 70%"]);
    store.controls.insert("cover.a".into(), 1);
    let view = show_in(&store, "cover", card.clone(), 400.0);
    assert_eq!((slide(&view).w, slide(&view).slide.value, services(&view)), (322.0, 70.0, vec!["control 2".to_string()]));
    store.controls.insert("cover.a".into(), 2);
    let view = show_in(&store, "cover", card, 400.0);
    assert_eq!((slide(&view).slide.slats.row_count(), services(&view)), (24, vec!["control 0".to_string()]));

    let view = show("cover", json!({"entity": "cover.shut", "layout": "horizontal", "show_buttons_control": true}));
    assert_eq!((view.height, buttons(&view)), (56.0, vec![(262, 36), (308, 36), (354, 36)]));
    assert_eq!((services(&view), texts(&view)), (vec!["open_cover".into(), "stop_cover".into(), "-".into()], vec!["shut".into(), "Closed".into()]));
}

#[test]
fn climate_has_fields_and_modes() {
    let view = show("climate", json!({"entity": "climate.a", "show_temperature_control": true, "hvac_modes": ["heat", "off", "auto"]}));
    assert_eq!((view.height, buttons(&view)[0], services(&view)), (110.0, (12, 322), vec!["-".into(), "down".into(), "up".into(), "control 1".into()]));
    assert_eq!(texts(&view)[2], "21.5");
    assert_eq!(inks(&view), [rgb(DEEP_ORANGE), WHITE]);
    let view = show("climate", json!({"entity": "climate.range", "show_temperature_control": true}));
    assert_eq!((texts(&view)[2..].to_vec(), buttons(&view)[0], buttons(&view)[3]), (vec!["19".to_string(), "24".into()], (12, 183), (205, 183)));
    let view = show("climate", json!({"entity": "climate.a", "layout": "horizontal", "show_temperature_control": true}));
    assert_eq!(buttons(&view)[0], (282, 108));
    // In the order of Home Assistant, and the current one is coloured.
    let view = show("climate", json!({"entity": "climate.a", "hvac_modes": ["heat", "off", "auto", "dry"]}));
    let colors: Vec<_> = view.items.iter().filter(|i| i.kind == Kind::Option).map(|i| i.ink).collect();
    assert!(colors.len() == 3 && colors[1] == rgb(DEEP_ORANGE) && colors[0] != colors[1]);
}

#[test]
fn players_show_media_and_volume() {
    let all = json!(["on_off", "shuffle", "previous", "play_pause_stop", "next", "repeat"]);
    let volume = json!(["volume_set", "volume_mute", "volume_buttons"]);
    let view = show("media-player", json!({"entity": "media_player.a", "use_media_info": true, "show_volume_level": true, "media_controls": all, "volume_controls": volume}));
    assert_eq!(texts(&view), ["A song", "Somebody · 40%"]);
    assert_eq!(services(&view), ["turn_off", "shuffle_set", "media_previous_track", "media_pause", "media_next_track", "repeat_set", "control 1"]);
    let view = show("media-player", json!({"entity": "media_player.a", "volume_controls": volume}));
    assert_eq!((slide(&view).w, buttons(&view)), (220.0, vec![(242, 42), (294, 42), (346, 42)]));
    let view = show("media-player", json!({"entity": "media_player.a", "volume_controls": ["volume_mute", "volume_buttons"]}));
    assert_eq!(buttons(&view), [(12, 119), (141, 119), (269, 119)]);
    let mut off = json!({"entity": "media_player.off", "layout": "vertical", "media_controls": all, "volume_controls": volume});
    assert_eq!((show("media-player", off.clone()).height, services(&show("media-player", off.clone()))), (156.0, vec!["turn_on".into(), "control 1".into()]));
    off["collapsible_controls"] = true.into();
    assert_eq!((show("media-player", off.clone()).height, Device::Media.grid_size(&off).rows), (102.0, None));
}

#[test]
fn fans_have_their_buttons_beside_the_speed() {
    let mut card = json!({"entity": "fan.a", "show_percentage_control": true, "show_oscillate_control": true, "show_direction_control": true});
    let view = show("fan", card.clone());
    assert_eq!((slide(&view).w, slide(&view).slide.step, buttons(&view)), (268.0, 25.0, vec![(292, 42), (346, 42)]));
    assert_eq!((services(&view), texts(&view)[1].as_str()), (vec!["oscillate".into(), "set_direction".into()], "50%"));
    card["show_percentage_control"] = false.into();
    assert_eq!(buttons(&show("fan", card.clone())), [(12, 42), (66, 42)]);
    card["layout"] = "horizontal".into();
    assert_eq!(buttons(&show("fan", card))[0], (195, 36));
}

#[test]
fn people_have_a_sign_for_their_zone() {
    let view = show("person", json!({"entity": "person.a"}));
    let icons: Vec<_> = view.items[0].labels.iter().filter(|l| l.icon).map(|l| l.text.to_string()).collect();
    assert_eq!((view.height, icons[1].as_str()), (56.0, format::glyph("mdi:briefcase").as_str()));
    // The original has no long press here.
    assert_eq!(view.actions[0].hold["action"], "none");
}

#[test]
fn locks_and_alarms_ask_for_their_code() {
    let lock = |entity: &str| show("lock", json!({"entity": entity}));
    assert_eq!((services(&lock("lock.a")), buttons(&lock("lock.a"))), (vec!["lock".into(), "open".into()], vec![(12, 183), (205, 183)]));
    assert_eq!([services(&lock("lock.code")), services(&lock("lock.busy"))], [["code"], ["-"]]);
    let alarm = |entity: &str| show("alarm-control-panel", json!({"entity": entity, "states": ["armed_home", "armed_away"]}));
    assert_eq!(services(&alarm("alarm_control_panel.a")), ["alarm_arm_home", "alarm_arm_away"]);
    let view = alarm("alarm_control_panel.on");
    assert_eq!((services(&view), view.items.iter().filter(|i| i.pulse).count()), (vec!["code".to_string()], 1));
}

#[test]
fn numbers_and_choices_can_be_changed() {
    let view = show("humidifier", json!({"entity": "humidifier.a", "show_target_humidity_control": true}));
    assert_eq!((slide(&view).slide.min, slide(&view).slide.max, slide(&view).slide.value, texts(&view)[1].as_str()), (30.0, 80.0, 55.0, "On · 48%"));
    let view = show("number", json!({"entity": "number.a", "icon_color": "red"}));
    assert_eq!((slide(&view).w, slide(&view).slide.value, slide(&view).slide.color), (376.0, 30.5, rgb(RED)));
    let view = show("number", json!({"entity": "number.a", "display_mode": "buttons", "layout": "horizontal"}));
    assert_eq!((buttons(&view)[0], texts(&view)[2].as_str(), services(&view).len()), ((195, 195), "30.5", 3));
    let view = show("select", json!({"entity": "select.a"}));
    assert_eq!((view.height, services(&view), buttons(&view)), (110.0, vec!["menu 2".to_string()], vec![(12, 376)]));
}

#[test]
fn updates_and_robots_offer_what_makes_sense() {
    let update = |entity: &str| services(&show("update", json!({"entity": entity, "show_buttons_control": true})));
    assert_eq!([update("update.a"), update("update.busy"), update("update.skipped")], [["skip", "install"], ["-", "-"], ["-", "install"]]);
    let robot = |entity: &str| services(&show("vacuum", json!({"entity": entity, "commands": ["start_pause", "stop", "locate", "return_home"]})));
    assert_eq!(robot("vacuum.a"), ["pause", "stop", "locate", "return_to_base"]);
    assert_eq!(robot("vacuum.home"), ["start", "-", "locate", "return_to_base"]);
}

#[test]
fn every_card_survives_a_missing_or_unavailable_entity() {
    let mut store = store();
    let kinds = ["alarm-control-panel", "climate", "cover", "fan", "humidifier", "lock", "media-player", "number", "person", "select", "update", "vacuum"];
    for kind in kinds {
        let domain = kind.replace('-', "_");
        let id = format!("{domain}.gone");
        store.apply_states(&json!({"a": {id.as_str(): {"s": "unavailable", "a": {"supported_features": 0xfffff}}}}));
        let more = json!({
            "show_buttons_control": true, "show_position_control": true, "show_temperature_control": true, "show_percentage_control": true,
            "show_oscillate_control": true, "show_target_humidity_control": true, "states": ["armed_home"], "commands": ["stop", "locate"],
            "media_controls": ["on_off"], "volume_controls": ["volume_set", "volume_mute"],
        });
        for entity in [Value::Null, json!("light.missing"), json!(id)] {
            let mut card = more.clone();
            card["entity"] = entity.clone();
            let view = show_in(&store, kind, card, 300.0);
            assert_eq!(view.height > 0.0, !entity.is_null(), "{kind}");
        }
    }
    assert!(show("empty", json!({})).items.is_empty());
}
