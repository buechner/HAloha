//! Runs the real client against a small imitation of Home Assistant.

use futures_util::{SinkExt, StreamExt};
use haloha::client::{Command, Event, Options, run};
use haloha::store::Feed;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

type Socket = WebSocketStream<TcpStream>;

async fn send(socket: &mut Socket, value: Value) {
    socket.send(Message::text(value.to_string())).await.unwrap();
}

async fn receive(socket: &mut Socket) -> Value {
    loop {
        if let Message::Text(text) = socket.next().await.unwrap().unwrap() {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

async fn login(listener: &TcpListener) -> Socket {
    let mut socket = accept_async(listener.accept().await.unwrap().0).await.unwrap();
    send(&mut socket, json!({"type": "auth_required"})).await;
    assert_eq!(receive(&mut socket).await["access_token"], "secret");
    socket
}

/// Answers requests until one of the given type arrives, and returns that one.
async fn serve_until(socket: &mut Socket, wanted: &str, last_id: &mut u64) -> Value {
    loop {
        let request = receive(socket).await;
        let id = request["id"].as_u64().unwrap();
        assert!(id > *last_id, "message IDs must increase");
        *last_id = id;
        let result = if request["type"] == "lovelace/config" {
            json!({"views": [{"cards": [{"type": "tile", "entity": "light.a"}]}]})
        } else {
            json!({})
        };
        send(socket, json!({"id": id, "type": "result", "success": true, "result": result})).await;
        if request["type"] == wanted {
            return request;
        }
    }
}

async fn wait_for(events: &mut UnboundedReceiver<Event>, matches: impl Fn(&Event) -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches(&events.recv().await.unwrap()) {}
    })
    .await
    .expect("event did not arrive");
}

fn start(port: u16) -> (UnboundedReceiver<Event>, tokio::sync::mpsc::UnboundedSender<Command>) {
    let (event_tx, events) = unbounded_channel();
    let (commands, command_rx) = unbounded_channel();
    let options = Options {
        url: format!("http://127.0.0.1:{port}"),
        token: "secret".into(),
        language: "en".into(),
        dashboard: None,
    };
    tokio::spawn(async move { run(options, move |e| drop(event_tx.send(e)), command_rx).await });
    (events, commands)
}

fn toggle() -> Command {
    Command::CallService {
        domain: "light".into(),
        service: "toggle".into(),
        data: json!({}),
        target: Some(json!({"entity_id": "light.a"})),
    }
}

#[tokio::test]
async fn reconnects_and_does_not_send_old_taps() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());

    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id = 0;
    let request = serve_until(&mut socket, "subscribe_entities", &mut last_id).await;
    let states = json!({"a": {"light.a": {"s": "on", "a": {}, "c": "", "lc": 1.0}}});
    send(&mut socket, json!({"id": request["id"], "type": "event", "event": states})).await;
    wait_for(&mut events, |e| matches!(e, Event::States(v) if v["a"]["light.a"]["s"] == "on")).await;

    commands.send(toggle()).unwrap();
    let call = serve_until(&mut socket, "call_service", &mut last_id).await;
    assert_eq!(call["target"]["entity_id"], "light.a");

    drop(socket);
    wait_for(&mut events, |e| matches!(e, Event::Disconnected(_))).await;
    commands.send(toggle()).unwrap();
    wait_for(&mut events, |e| matches!(e, Event::CallFailed(_))).await;

    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    serve_until(&mut socket, "subscribe_entities", &mut 0).await;
    wait_for(&mut events, |e| matches!(e, Event::Connected)).await;
    // The tap made while offline must not switch anything now.
    let late = tokio::time::timeout(Duration::from_secs(1), serve_until(&mut socket, "call_service", &mut 0)).await;
    assert!(late.is_err(), "an old tap was sent after reconnecting");
}

#[tokio::test]
async fn lists_only_dashboards_that_can_be_shown() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match (request["type"].as_str().unwrap(), request["url_path"].as_str()) {
                ("lovelace/dashboards/list", _) => json!([
                    {"url_path": "auto-made", "title": "Automatic"},
                    {"url_path": "wall-panel", "title": "Wall"},
                ]),
                ("lovelace/config", Some("wall-panel")) => json!({"views": []}),
                ("lovelace/config", Some(_)) => json!({"strategy": {"type": "map"}}),
                ("lovelace/config", None) => Value::Null,
                _ => json!({}),
            };
            let mut answer = json!({"id": request["id"], "type": "result", "success": !result.is_null()});
            if result.is_null() {
                answer["error"] = json!({"code": "config_not_found", "message": "No config found."});
            } else {
                answer["result"] = result;
            }
            send(&mut socket, answer).await;
        }
    });
    // The default one is not saved, so it is generated. This home has nothing.
    let generated = |e: &Event| matches!(e, Event::Dashboard { url_path: None, config } if config["generated"] == true);
    wait_for(&mut events, generated).await;
    let only_wall = |e: &Event| matches!(e, Event::Dashboards(d) if d.len() == 1 && d[0]["title"] == "Wall");
    wait_for(&mut events, only_wall).await;
    commands.send(Command::OpenDashboard(Some("wall-panel".into()))).unwrap();
    wait_for(&mut events, |e| matches!(e, Event::Dashboard { .. })).await;
}

#[tokio::test]
async fn subscribes_to_the_entities_of_an_area() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (ids_tx, mut ids) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match request["type"].as_str().unwrap() {
                "lovelace/config" => json!({"views": [{"cards": [{"type": "area", "area": "a", "features": [{"type": "area-controls"}]}, {"type": "tile", "entity": "light.tile"}]}]}),
                "config/area_registry/list" => json!([{"area_id": "a", "name": "Attic"}, {"area_id": "b", "name": "Bath"}]),
                "config/device_registry/list" => json!([{"id": "d", "area_id": "a"}]),
                "config/entity_registry/list_for_display" => json!({"entities": [
                    {"ei": "light.own", "ai": "a"}, {"ei": "light.device", "di": "d"},
                    {"ei": "light.moved", "di": "d", "ai": "b"}, {"ei": "light.tile"},
                ]}),
                "subscribe_entities" => {
                    let _ = ids_tx.send(request["entity_ids"].clone());
                    Value::Null
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    wait_for(&mut events, |e| matches!(e, Event::Areas(a) if a.len() == 1 && a["a"].name == "Attic")).await;
    for expected in [json!(["light.tile"]), json!(["light.device", "light.own"])] {
        let next = tokio::time::timeout(Duration::from_secs(10), ids.recv()).await.expect("no subscription");
        assert_eq!(next.unwrap(), expected);
    }
}

/// A shopping list without an entity can be any to-do list, with or without areas on the dashboard.
#[tokio::test]
async fn subscribes_to_all_lists_for_a_shopping_list() {
    for area in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (mut events, _commands) = start(listener.local_addr().unwrap().port());
        let mut socket = login(&listener).await;
        send(&mut socket, json!({"type": "auth_ok"})).await;
        let (ids_tx, mut ids) = unbounded_channel();
        tokio::spawn(async move {
            while let Some(Ok(message)) = socket.next().await {
                let Message::Text(text) = message else { continue };
                let request: Value = serde_json::from_str(&text).unwrap();
                let other = if area { json!({"type": "area", "area": "a"}) } else { json!({"type": "tile", "entity": "light.a"}) };
                let result = match request["type"].as_str().unwrap() {
                    "lovelace/config" => json!({"views": [{"cards": [{"type": "vertical-stack", "cards": [{"type": "shopping-list"}]}, other]}]}),
                    "config/area_registry/list" => json!([{"area_id": "a", "name": "Attic"}]),
                    "config/device_registry/list" => json!([]),
                    "config/entity_registry/list_for_display" => json!({"entities": [{"ei": "todo.b"}, {"ei": "light.b"}, {"ei": "todo.a", "pl": "shopping_list"}]}),
                    "subscribe_entities" => {
                        let _ = ids_tx.send(request["entity_ids"].clone());
                        Value::Null
                    }
                    _ => json!({}),
                };
                send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
            }
        });
        // Its entry tells which one is the shopping list.
        wait_for(&mut events, |e| matches!(e, Event::Registry(_, ids) if ids.contains("todo.a") && ids.contains("todo.b") && !ids.contains("light.b"))).await;
        let lists = async { while ids.recv().await.unwrap() != json!(["todo.b", "todo.a"]) {} };
        tokio::time::timeout(Duration::from_secs(10), lists).await.expect("no subscription");
    }
}

/// The sensors of a plant are named only in its state. Their entries have the number of decimals.
#[tokio::test]
async fn loads_the_sensors_of_a_plant() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (asked_tx, mut asked) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let id = &request["id"];
            let result = match request["type"].as_str().unwrap() {
                "lovelace/config" => json!({"views": [{"cards": [{"type": "plant-status", "entity": "plant.a"}]}]}),
                "config/entity_registry/get_entries" => json!({
                    "sensor.wet": {"platform": "x", "icon": null, "options": {"sensor": {"suggested_display_precision": 2, "display_precision": 0}}},
                    "sensor.warm": null,
                }),
                "subscribe_entities" => {
                    let _ = asked_tx.send(request["entity_ids"].clone());
                    if request["entity_ids"] == json!(["plant.a"]) {
                        send(&mut socket, json!({"id": id, "type": "result", "success": true, "result": null})).await;
                        let sensors = json!({"moisture": "sensor.wet", "temperature": "sensor.warm"});
                        // The same sensors are asked for only once.
                        for event in [json!({"a": {"plant.a": {"s": "ok", "a": {"sensors": sensors}}}}), json!({"c": {"plant.a": {"+": {"a": {"sensors": sensors}}}}})] {
                            send(&mut socket, json!({"id": id, "type": "event", "event": event})).await;
                        }
                        continue;
                    }
                    Value::Null
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": id, "type": "result", "success": true, "result": result})).await;
        }
    });
    wait_for(&mut events, |e| {
        matches!(e, Event::Registry(r, ids) if ids.len() == 2 && r["entities"].as_array().is_some_and(|l| l.len() == 1) && r["entities"][0]["ei"] == "sensor.wet" && r["entities"][0]["dp"] == 0)
    })
    .await;
    assert_eq!(asked.try_recv().unwrap(), json!(["plant.a"]));
    assert_eq!(asked.try_recv().unwrap(), json!(["sensor.warm", "sensor.wet"]));
    assert!(asked.try_recv().is_err());
}

/// The entities of an activity card come from the registries, and their states are needed too.
#[tokio::test]
async fn finds_the_entities_of_an_activity_card() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (asked_tx, mut asked) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match request["type"].as_str().unwrap() {
                "lovelace/config" => json!({"views": [{"cards": [{"type": "logbook", "target": {"area_id": "a"}}, {"type": "tile", "entity": "light.tile"}]}]}),
                "config/area_registry/list" => json!([{"area_id": "a", "name": "Attic"}]),
                "config/device_registry/list" => json!([{"id": "d", "area_id": "a"}]),
                "config/entity_registry/list_for_display" => json!({"entities": [
                    {"ei": "light.own", "en": "Own", "ai": "a"}, {"ei": "light.device", "di": "d"}, {"ei": "light.tile"},
                ]}),
                "subscribe_entities" | "logbook/event_stream" => {
                    let _ = asked_tx.send(request["entity_ids"].clone());
                    Value::Null
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    let both = ["light.device".to_string(), "light.own".to_string()];
    let found = both.clone();
    wait_for(&mut events, move |e| {
        matches!(e, Event::Targets(t) if t.names["light.own"].area == "Attic" && t.targets.values().next().is_some_and(|t| t.entities == found))
    })
    .await;
    commands.send(Command::Feeds(vec![Feed::Logbook { entities: both.to_vec(), hours: "48".into(), states: vec![] }])).unwrap();
    for expected in [json!(["light.tile"]), json!(both), json!(both)] {
        let next = tokio::time::timeout(Duration::from_secs(10), asked.recv()).await.expect("not asked");
        assert_eq!(next.unwrap(), expected);
    }
}

/// The user, and the persons and zones for location conditions.
#[tokio::test]
async fn finds_where_the_user_is() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (tell, mut subscribed) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match request["type"].as_str().unwrap() {
                "auth/current_user" => json!({"id": "u1", "name": "Me"}),
                "lovelace/config" => json!({"views": [{"cards": [
                    {"type": "tile", "entity": "light.a", "visibility": [{"condition": "location", "target": {"floor_id": "far"}}]},
                ]}]}),
                "config/area_registry/list" => json!([{"area_id": "city", "floor_id": "far"}]),
                "config/entity_registry/list_for_display" => json!({"entities": [{"ei": "zone.work", "ai": "city"}, {"ei": "person.me"}, {"ei": "light.b"}]}),
                "subscribe_entities" => {
                    tell.send(request["entity_ids"].clone()).unwrap();
                    json!({})
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    tokio::time::timeout(Duration::from_secs(10), async {
        assert_eq!(subscribed.recv().await.unwrap(), json!(["light.a"]));
        assert_eq!(subscribed.recv().await.unwrap(), json!(["person.me", "zone.home", "zone.work"]));
        let mut user = None;
        loop {
            match events.recv().await.unwrap() {
                Event::User(id, _) => user = id,
                Event::Zones(zones) => {
                    assert_eq!(zones.into_iter().collect::<Vec<_>>(), [(json!({"floor_id": "far"}).to_string(), vec!["zone.work".to_string()])]);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(user.as_deref(), Some("u1"));
    })
    .await
    .expect("the zones did not arrive");
}

/// What the summaries of a home count, and what only administrators may ask for.
#[tokio::test]
async fn finds_what_summaries_count() {
    for admin in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (mut events, _commands) = start(listener.local_addr().unwrap().port());
        let mut socket = login(&listener).await;
        send(&mut socket, json!({"type": "auth_ok"})).await;
        let (asked_tx, mut asked) = unbounded_channel();
        tokio::spawn(async move {
            let (mut problems, mut tries, mut states) = (1, 0, Value::Null);
            while let Some(Ok(message)) = socket.next().await {
                let Message::Text(text) = message else { continue };
                let request: Value = serde_json::from_str(&text).unwrap();
                let id = request["id"].clone();
                let kind = request["type"].as_str().unwrap().to_string();
                let result = match kind.as_str() {
                    "auth/current_user" => json!({"id": "u1", "is_admin": admin}),
                    "lovelace/config" => json!({"views": [{"cards": [
                        {"type": "home-summary", "summary": "light"}, {"type": "repairs"}, {"type": "discovered-devices"}, {"type": "timer-list", "entity": "timer_list.a"},
                    ]}]}),
                    "get_states" => json!([{"entity_id": "light.a", "attributes": {}}, {"entity_id": "light.hidden", "attributes": {}}, {"entity_id": "lock.a", "attributes": {}}]),
                    "config/entity_registry/list_for_display" => json!({"entities": [{"ei": "light.hidden", "hb": true}]}),
                    "repairs/list_issues" => json!({"issues": vec![json!({"ignored": false}); problems]}),
                    _ => json!({}),
                };
                if kind == "timer_list/item/subscribe" {
                    tries += 1;
                    if tries == 1 {
                        send(&mut socket, json!({"id": id, "type": "result", "success": false, "error": {"code": "not_found", "message": "no"}})).await;
                        // The list is there a moment later.
                        send(&mut socket, json!({"id": states, "type": "event", "event": {"c": {"timer_list.a": {"+": {"s": "0"}}}}})).await;
                        continue;
                    }
                }
                send(&mut socket, json!({"id": id, "type": "result", "success": true, "result": result})).await;
                match kind.as_str() {
                    "subscribe_entities" if request["entity_ids"] == json!(["timer_list.a"]) => {
                        send(&mut socket, json!({"id": id, "type": "event", "event": {"a": {"timer_list.a": {"s": "unavailable", "a": {}}}}})).await;
                        states = id.clone();
                    }
                    "subscribe_events" if request["event_type"] == "repairs_issue_registry_updated" => {
                        problems = 2;
                        send(&mut socket, json!({"id": id, "type": "event", "event": {}})).await;
                    }
                    _ => {}
                }
                let _ = asked_tx.send((kind, request["entity_ids"].clone()));
            }
        });
        let repairs = |count: u64| move |e: &Event| matches!(e, Event::Feed(Feed::Repairs, value) if value["count"] == count);
        if admin {
            wait_for(&mut events, repairs(1)).await;
            wait_for(&mut events, repairs(2)).await;
        }
        let mut seen = vec![];
        // The list of timers is only answered the second time.
        let end = |seen: &Vec<(String, Value)>| {
            seen.iter().any(|(kind, ids)| kind == "subscribe_entities" && *ids == json!(["light.a"])) && seen.iter().any(|(kind, _)| kind == "timer_list/item/subscribe")
        };
        while !end(&seen) {
            seen.push(tokio::time::timeout(Duration::from_secs(10), asked.recv()).await.expect("not asked").unwrap());
        }
        let asks = |kind: &str| seen.iter().any(|(k, _)| k == kind);
        assert_eq!((asks("repairs/list_issues"), asks("config_entries/flow/subscribe")), (admin, admin));
        assert!(asks("get_states"));
    }
}

/// Names of other dashboards, areas and actions for shortcuts and alerts.
#[tokio::test]
async fn finds_what_cards_point_to() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let go = |path: &str| json!({"type": "shortcut", "tap_action": {"action": "navigate", "navigation_path": path}});
            let result = match (request["type"].as_str().unwrap(), request["category"].as_str()) {
                ("lovelace/config", _) if request["url_path"] == "other-one" => json!({"views": [{"path": "attic", "title": "Up there"}]}),
                ("lovelace/config", _) => json!({"views": [{"title": "Here", "cards": [
                    go("/lovelace/0"), go("/other-one/attic"), go("/other-one"), {"type": "alert", "entity": "lock.a"},
                    {"type": "shortcut", "tap_action": {"action": "perform-action", "perform_action": "light.turn_on"}},
                ]}]}),
                ("get_panels", _) => json!({"other-one": {"component_name": "lovelace", "title": "Other", "icon": null}}),
                ("frontend/get_translations", Some("services")) => {
                    assert_eq!(request["integration"], json!(["light"]));
                    json!({"resources": {"component.light.services.turn_on.name": "Turn on"}})
                }
                ("frontend/get_icons", Some("services")) => json!({"resources": {"light": {"turn_on": {"service": "mdi:lamp"}}}}),
                ("config/area_registry/list", _) => json!([{"area_id": "a", "name": "Hall"}]),
                ("config/entity_registry/list_for_display", _) => json!({"entities": [{"ei": "lock.a", "ai": "a"}]}),
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    let mut missing = vec![
        ("/lovelace/0", "Here", "mdi:view-compact"), ("/other-one", "Other", "mdi:view-dashboard"), ("/other-one/attic", "Up there", "mdi:view-compact"),
        ("lock.a", "Hall", ""), ("light.turn_on", "Turn on", ""), ("light.turn_on", "", "mdi:lamp"),
    ];
    tokio::time::timeout(Duration::from_secs(10), async {
        while !missing.is_empty() {
            if let Event::Links(links) = events.recv().await.unwrap() {
                let part = |text: &Option<String>| text.clone().unwrap_or_default();
                missing.retain(|(key, label, icon)| links.get(*key).is_none_or(|l| part(&l.label) != *label || part(&l.icon) != *icon));
            }
        }
    })
    .await
    .expect("a link did not arrive");
}

#[tokio::test]
async fn loads_statistics_in_one_unit() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (asked_tx, mut asked) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match request["type"].as_str().unwrap() {
                "lovelace/config" => json!({"views": [{"cards": [
                    {"type": "statistics-graph", "entities": ["sensor.a", "x:b"], "period": "day", "stat_types": "change"},
                ]}]}),
                "recorder/get_statistics_metadata" => json!([
                    {"statistic_id": "sensor.a", "unit_class": "energy", "display_unit_of_measurement": "kWh"},
                    {"statistic_id": "x:b", "unit_class": "energy", "display_unit_of_measurement": "Wh"},
                ]),
                "recorder/statistics_during_period" => {
                    let _ = asked_tx.send(request.clone());
                    json!({"sensor.a": [{"start": 0, "end": 1, "change": 2.5}]})
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    wait_for(&mut events, |e| matches!(e, Event::Feed(_, v) if v["unit"] == "kWh" && v["statistics"]["sensor.a"][0]["change"] == 2.5)).await;
    let request = asked.recv().await.unwrap();
    assert_eq!(request["units"], json!({"energy": "kWh"}));
    assert_eq!(request["period"], "day");
    assert_eq!(request["types"], json!(["change"]));
    assert_eq!(request["statistic_ids"], json!(["sensor.a", "x:b"]));
}

/// Only templates in use count, and the cards arrive complete.
#[tokio::test]
async fn merges_button_templates() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (asked_tx, mut asked) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match request["type"].as_str().unwrap() {
                "lovelace/config" => json!({
                    "button_card_templates": {
                        "used": {"variables": {"other": "sensor.a"}, "label": "[[[ return states['sensor.b'].state ]]]"},
                        "unused": {"entity": "sensor.c"},
                    },
                    "views": [{"cards": [{"type": "custom:button-card", "template": "used", "entity": "light.a"}]}],
                }),
                "subscribe_entities" => {
                    let _ = asked_tx.send(request["entity_ids"].clone());
                    json!({})
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    wait_for(&mut events, |e| matches!(e, Event::Dashboard { config, .. } if config["views"][0]["cards"][0]["variables"]["other"] == "sensor.a")).await;
    let ids = tokio::time::timeout(Duration::from_secs(10), asked.recv()).await.unwrap().unwrap();
    assert_eq!(ids, json!(["light.a", "sensor.a", "sensor.b"]));
}

/// A single value, and the reason if there is none.
#[tokio::test]
async fn loads_single_statistics() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let card = |id: &str| json!({"type": "statistic", "entity": id, "stat_type": "change", "period": {"calendar": {"period": "week"}}});
            let result = match request["type"].as_str().unwrap() {
                "lovelace/config" => json!({"views": [{"cards": [card("x:a"), card("x:b")]}]}),
                "recorder/get_statistics_metadata" => json!([{"statistic_id": request["statistic_ids"][0], "name": "Gas"}]),
                "recorder/statistic_during_period" => {
                    assert_eq!(request["calendar"], json!({"period": "week", "first_weekday": "sun"}));
                    if request["statistic_id"] == "x:b" {
                        let error = json!({"code": "unknown_error", "message": "Broken"});
                        send(&mut socket, json!({"id": request["id"], "type": "result", "success": false, "error": error})).await;
                        continue;
                    }
                    json!({"change": 2.5})
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    wait_for(&mut events, |e| matches!(e, Event::Feed(_, v) if v["statistics"]["change"] == 2.5 && v["info"][0]["name"] == "Gas")).await;
    wait_for(&mut events, |e| matches!(e, Event::Feed(_, v) if v["error"] == "Broken")).await;
}

#[tokio::test]
async fn stops_after_a_rejected_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_invalid", "message": "Invalid"})).await;
    wait_for(&mut events, |e| matches!(e, Event::AuthFailed(_))).await;
    let again = tokio::time::timeout(Duration::from_secs(3), listener.accept()).await;
    assert!(again.is_err(), "retrying could get the device banned");
}

/// A calendar card asks for other days while it is used.
#[tokio::test]
async fn follows_the_days_of_calendars() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id = 0;
    serve_until(&mut socket, "config/entity_registry/list_for_display", &mut last_id).await;
    let feed = |start: &str| Feed::Calendar { entity: "calendar.a".into(), start: start.into(), end: "x".into() };

    commands.send(Command::Feeds(vec![feed("a"), feed("b")])).unwrap();
    let first = serve_until(&mut socket, "calendar/event/subscribe", &mut last_id).await;
    assert_eq!((&first["entity_id"], &first["start"], &first["end"]), (&json!("calendar.a"), &json!("a"), &json!("x")));
    serve_until(&mut socket, "calendar/event/subscribe", &mut last_id).await;
    send(&mut socket, json!({"id": first["id"], "type": "event", "event": {"events": []}})).await;
    wait_for(&mut events, |e| matches!(e, Event::Feed(f, _) if *f == feed("a"))).await;

    // What is still shown stays, what is not shown ends.
    commands.send(Command::Feeds(vec![feed("b"), feed("c")])).unwrap();
    let old = serve_until(&mut socket, "unsubscribe_events", &mut last_id).await;
    assert_eq!(old["subscription"], first["id"]);
    let new = receive(&mut socket).await;
    assert_eq!((&new["type"], &new["start"]), (&json!("calendar/event/subscribe"), &json!("c")));
}

#[tokio::test]
async fn asks_for_conditions() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let sun = json!({"condition": "sun", "after": "sunset"});
    let wrong = json!({"condition": "template"});
    let cards = json!([
        {"type": "markdown", "content": "a", "visibility": [{"condition": "not", "conditions": [sun]}]},
        {"type": "conditional", "conditions": [sun, wrong], "card": {"type": "markdown", "content": "b"}},
    ]);
    let mut asked = vec![];
    while asked.len() < 2 {
        let request = receive(&mut socket).await;
        let result = match request["type"].as_str().unwrap() {
            "lovelace/config" => json!({"views": [{"cards": cards}]}),
            _ => json!({}),
        };
        if request["type"] == "subscribe_condition" {
            asked.push(request["condition"].clone());
            if request["condition"] == wrong {
                send(&mut socket, json!({"id": request["id"], "type": "result", "success": false, "error": {"code": "invalid_format", "message": "x"}})).await;
                continue;
            }
        }
        send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        if request["type"] == "subscribe_condition" {
            send(&mut socket, json!({"id": request["id"], "type": "event", "event": {"result": true}})).await;
        }
    }
    // The same condition is asked for only once.
    assert!(asked.contains(&sun) && asked.contains(&wrong));
    wait_for(&mut events, |e| matches!(e, Event::Feed(Feed::Condition { .. }, v) if v["result"] == true)).await;
    wait_for(&mut events, |e| matches!(e, Event::Feed(Feed::Condition { .. }, Value::Null))).await;
}

/// Home Assistant fills in the templates of cards, each with its own variables.
#[tokio::test]
async fn renders_templates_of_cards() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let markdown = json!({"type": "markdown", "content": "{{ config.type }}"});
    let mushroom = json!({"type": "custom:mushroom-template-card", "entity": "light.a", "primary": "{{ entity }}", "secondary": "plain"});
    let cards = json!([markdown, mushroom]);
    let mut wanted = vec![
        ("{{ config.type }}", json!({"config": markdown, "user": "Anna"})),
        ("{{ entity }}", json!({"config": mushroom, "entity": "light.a", "user": "Anna"})),
    ];
    while !wanted.is_empty() {
        let request = receive(&mut socket).await;
        let result = match request["type"].as_str().unwrap() {
            "auth/current_user" => json!({"name": "Anna"}),
            "lovelace/config" => json!({"views": [{"cards": cards}]}),
            _ => json!({}),
        };
        send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        if request["type"] == "render_template" {
            let index = wanted.iter().position(|w| request["template"] == w.0).expect("unknown template");
            assert_eq!(request["variables"], wanted.remove(index).1);
            send(&mut socket, json!({"id": request["id"], "type": "event", "event": {"result": "done"}})).await;
        }
    }
    wait_for(&mut events, |e| matches!(e, Event::Feed(Feed::Template { .. }, v) if v["result"] == "done")).await;
}

#[tokio::test]
async fn loads_the_energy_of_a_day() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let feed = Feed::Energy { start: "2026-12-22".into(), end: "2026-12-22".into() };
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else { continue };
            let request: Value = serde_json::from_str(&text).unwrap();
            let result = match request["type"].as_str().unwrap() {
                "energy/get_prefs" => json!({"energy_sources": [{"type": "solar", "stat_energy_from": "x:sun"}], "device_consumption": []}),
                "energy/info" => json!({"cost_sensors": {}, "solar_forecast_domains": []}),
                "recorder/get_statistics_metadata" => json!([
                    {"statistic_id": "x:sun", "name": "Roof", "unit_class": "energy", "display_unit_of_measurement": "kWh"},
                ]),
                "recorder/statistics_during_period" => {
                    assert_eq!((&request["period"], &request["types"]), (&json!("hour"), &json!(["change"])));
                    json!({"x:sun": [{"start": 1_797_937_200_000_i64, "end": 1_797_940_800_000_i64, "change": 2.5}]})
                }
                _ => json!({}),
            };
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
        }
    });
    // Whatever is wanted before that is asked again.
    wait_for(&mut events, |e| matches!(e, Event::StatesReset)).await;
    commands.send(Command::Feeds(vec![feed.clone()])).unwrap();
    wait_for(&mut events, |e| {
        matches!(e, Event::Feed(f, v) if *f == feed && v["statistics"]["x:sun"][0]["change"] == 2.5 && v["names"]["x:sun"] == "Roof")
    })
    .await;
}

#[tokio::test]
async fn logos_get_a_token_of_their_own() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id = 0;
    serve_until(&mut socket, "subscribe_entities", &mut last_id).await;
    commands.send(Command::LoadImage(haloha::pictures::Request {
        key: "update.a".into(),
        source: "/api/brands/integration/demo/icon.png".into(),
        width: 40,
        every: 0,
        colors: false, fit: None,
    })).unwrap();
    let id = loop {
        let request = receive(&mut socket).await;
        if request["type"] == "brands/access_token" {
            break request["id"].clone();
        }
        send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": {}})).await;
    };
    send(&mut socket, json!({"id": id, "type": "result", "success": true, "result": {"token": "logo"}})).await;
    let (mut http, _) = listener.accept().await.unwrap();
    let mut buffer = vec![0; 4096];
    let length = http.read(&mut buffer).await.unwrap();
    let request = String::from_utf8_lossy(&buffer[..length]).to_string();
    assert!(request.starts_with("GET /api/brands/integration/demo/icon.png?token=logo "), "{request}");
    // The token of the user stays out of it.
    assert!(!request.contains("secret"));
    http.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n").await.unwrap();
    wait_for(&mut events, |e| matches!(e, Event::Image(request, Err(_)) if !request.source.contains("token"))).await;
}

/// A camera sends pictures as long as somebody asks for them.
#[tokio::test]
async fn streams_go_on_while_they_are_asked() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id = 0;
    serve_until(&mut socket, "subscribe_entities", &mut last_id).await;
    let web = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/", web.local_addr().unwrap());
    let (ended_tx, mut ended) = unbounded_channel();
    let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = connections.clone();
    tokio::spawn(async move {
        while let Ok((mut http, _)) = web.accept().await {
            let (ended, count) = (ended_tx.clone(), count.clone());
            tokio::spawn(async move {
                let mut buffer = vec![0; 4096];
                let length = http.read(&mut buffer).await.unwrap();
                let request = String::from_utf8_lossy(&buffer[..length]).to_string();
                assert!(!request.contains("secret"));
                if request.starts_with("GET /page ") {
                    // It is not read.
                    let _ = http.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: 99999\r\n\r\n<html>").await;
                    return;
                }
                let number = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                http.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: multipart/x-mixed-replace; boundary=f\r\n\r\n").await.unwrap();
                for frame in 0.. {
                    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"5\"/>", 10 + frame);
                    let part = format!("--f\r\ncontent-type: image/svg+xml\r\ncontent-length: {}\r\n\r\n{svg}\r\n", svg.len());
                    // The first connection breaks.
                    if (number == 0 && frame == 10) || http.write_all(part.as_bytes()).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                let _ = ended.send(());
            });
        }
    });
    let request = |path: &str| haloha::pictures::Request { key: path.into(), source: format!("{address}{path}"), width: 40, every: 0, colors: false, fit: None };
    commands.send(Command::LoadImage(request("page"))).unwrap();
    wait_for(&mut events, |e| matches!(e, Event::Image(r, Err(error)) if r.key == "page" && error == haloha::streams::PAGE)).await;
    let begin = std::time::Instant::now();
    for _ in 0..8 {
        commands.send(Command::LoadImage(request("live"))).unwrap();
        wait_for(&mut events, |e| matches!(e, Event::Image(r, Ok(pixels)) if r.key == "live" && pixels.live)).await;
    }
    // Not faster than five a second, over two connections.
    assert!(begin.elapsed() > Duration::from_millis(1300), "{:?}", begin.elapsed());
    assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 2);
    ended.recv().await;
    // Nobody asks any more, so it ends.
    tokio::time::timeout(Duration::from_secs(9), ended.recv()).await.expect("the stream goes on");
}

#[tokio::test]
async fn changes_of_a_list_are_answered() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id = 0;
    serve_until(&mut socket, "subscribe_entities", &mut last_id).await;
    let message = json!({"type": "todo/item/move", "entity_id": "todo.a", "uid": "1"});
    for good in [true, false] {
        commands.send(Command::Change { message: message.clone(), moves: Some("todo.a".into()) }).unwrap();
        let request = loop {
            let request = receive(&mut socket).await;
            if request["type"] == "todo/item/move" {
                break request;
            }
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": {}})).await;
        };
        assert_eq!((&request["entity_id"], &request["uid"]), (&json!("todo.a"), &json!("1")));
        if !good {
            let error = json!({"code": "failed", "message": "No such item"});
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": false, "error": error})).await;
        } else {
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": null})).await;
        }
        wait_for(&mut events, |e| {
            matches!(e, Event::Change { moves: Some(list), result } if list == "todo.a" && result.is_ok() == good
                && result.as_ref().err().is_none_or(|e| e.contains("No such item")))
        })
        .await;
    }
}

#[tokio::test]
async fn the_logbook_asks_once_for_the_names_of_users() {
    for admin in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (mut events, commands) = start(listener.local_addr().unwrap().port());
        let mut socket = login(&listener).await;
        send(&mut socket, json!({"type": "auth_ok"})).await;
        let feed = |entity: &str| Feed::logbook(entity);
        let mut asked: Vec<String> = vec![];
        let mut opened = 0;
        while opened < 2 {
            let request = receive(&mut socket).await;
            let kind = request["type"].as_str().unwrap();
            let result = match kind {
                "auth/current_user" => json!({"name": "Me", "is_admin": admin}),
                "lovelace/config" => json!({"views": []}),
                "person/list" => json!({"storage": [{"name": "Ada", "user_id": "u1"}, {"name": "Guest", "user_id": null}], "config": []}),
                "config/auth/list" => json!([{"id": "u1", "name": "admin"}, {"id": "u2", "name": "Tool"}]),
                _ => json!({}),
            };
            if matches!(kind, "person/list" | "config/auth/list") {
                asked.push(kind.into());
            }
            send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
            if kind == "lovelace/config" {
                // The cards are built once the dashboard is there.
                wait_for(&mut events, |e| matches!(e, Event::Dashboard { .. })).await;
                commands.send(Command::Feeds(vec![feed("light.a")])).unwrap();
            }
            if kind == "logbook/event_stream" {
                opened += 1;
                let entity = ["light.a", "light.b"][opened - 1];
                assert!(request["entity_ids"] == json!([entity]) && request["start_time"].is_string());
                send(&mut socket, json!({"id": request["id"], "type": "event", "event": {"events": []}})).await;
                if opened == 1 {
                    wait_for(&mut events, |e| matches!(e, Event::People(p) if *p == [("u1".to_string(), "Ada".to_string())])).await;
                    if admin {
                        wait_for(&mut events, |e| matches!(e, Event::People(p) if p.len() == 2)).await;
                    }
                    commands.send(Command::Feeds(vec![feed("light.b")])).unwrap();
                }
            }
        }
        wait_for(&mut events, |e| matches!(e, Event::Feed(Feed::Logbook { entities, .. }, _) if *entities == ["light.b"])).await;
        assert_eq!(asked.len(), if admin { 2 } else { 1 });
    }
}

#[tokio::test]
async fn follows_the_profile_of_the_user() {
    /// Answers until the request for the profile, and returns its ID.
    async fn asked(socket: &mut Socket, wanted: &str) -> Value {
        loop {
            let request = receive(socket).await;
            if request["type"] == wanted {
                assert_eq!(request["key"], "language");
                return request["id"].clone();
            }
            send(socket, json!({"id": request["id"], "type": "result", "success": true, "result": {}})).await;
        }
    }
    let shows = |format: &'static str| move |e: &Event| matches!(e, Event::Profile(p) if p["time_format"] == format);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());

    // The settings come before the answer, and again after every change.
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let id = asked(&mut socket, "frontend/subscribe_user_data").await;
    send(&mut socket, json!({"id": id, "type": "event", "event": {"value": null}})).await;
    send(&mut socket, json!({"id": id, "type": "result", "success": true, "result": null})).await;
    wait_for(&mut events, |e| matches!(e, Event::Profile(Value::Null))).await;
    send(&mut socket, json!({"id": id, "type": "event", "event": {"value": {"time_format": "24"}}})).await;
    wait_for(&mut events, shows("24")).await;

    // An older version does not know the subscription.
    drop(socket);
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let id = asked(&mut socket, "frontend/subscribe_user_data").await;
    send(&mut socket, json!({"id": id, "type": "result", "success": false, "error": {"code": "unknown_command"}})).await;
    let id = asked(&mut socket, "frontend/get_user_data").await;
    send(&mut socket, json!({"id": id, "type": "result", "success": true, "result": {"value": {"time_format": "12"}}})).await;
    wait_for(&mut events, shows("12")).await;
}

/// The days of statistics and calendars begin with those of the server if the user wants this.
#[tokio::test]
async fn follows_the_time_zone_of_the_server() {
    async fn profile(socket: &mut Socket, last_id: &mut u64) -> Value {
        serve_until(socket, "frontend/subscribe_user_data", last_id).await["id"].clone()
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id;
    let config = loop {
        let request = receive(&mut socket).await;
        last_id = request["id"].as_u64().unwrap();
        if request["type"] == "get_config" {
            break request["id"].clone();
        }
        send(&mut socket, json!({"id": last_id, "type": "result", "success": true, "result": {}})).await;
    };
    send(&mut socket, json!({"id": config, "type": "result", "success": true, "result": {"time_zone": "Asia/Kathmandu"}})).await;
    let id = profile(&mut socket, &mut last_id).await;
    send(&mut socket, json!({"id": id, "type": "event", "event": {"value": {"time_zone": "server"}}})).await;
    serve_until(&mut socket, "config/entity_registry/list_for_display", &mut last_id).await;
    let feed = Feed::Energy { start: "2026-07-01".into(), end: "2026-07-01".into() };
    commands.send(Command::Feeds(vec![feed])).unwrap();
    let request = loop {
        let request = receive(&mut socket).await;
        if !request["start_time"].is_null() {
            break request;
        }
        let result = match request["type"].as_str().unwrap() {
            "energy/get_prefs" => json!({"energy_sources": [{"type": "solar", "stat_energy_from": "sensor.a"}], "device_consumption": []}),
            _ => json!({}),
        };
        send(&mut socket, json!({"id": request["id"], "type": "result", "success": true, "result": result})).await;
    };
    assert!(request["start_time"].as_str().unwrap().contains("T00:00:00+05:45"), "{request}");

    // After a change, all of it is loaded again.
    while events.try_recv().is_ok() {}
    send(&mut socket, json!({"id": id, "type": "event", "event": {"value": {"time_zone": "local"}}})).await;
    wait_for(&mut events, |e| matches!(e, Event::Disconnected(_))).await;
    login(&listener).await;
}

/// The window with the details asks for what is not in the dashboard.
#[tokio::test]
async fn asks_for_members_and_release_notes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let mut last_id = 0;
    serve_until(&mut socket, "config/entity_registry/list_for_display", &mut last_id).await;
    wait_for(&mut events, |e| matches!(e, Event::Registry(..))).await;

    // Texts are only loaded for kinds of entities that are new.
    let members = Feed::Members { entities: vec!["light.b".into(), "sensor.c".into()] };
    commands.send(Command::Feeds(vec![members.clone()])).unwrap();
    let texts = serve_until(&mut socket, "frontend/get_translations", &mut last_id).await;
    let texts = if texts["integration"] == json!(["sensor"]) { texts } else { serve_until(&mut socket, "frontend/get_translations", &mut last_id).await };
    assert_eq!((&texts["category"], &texts["integration"]), (&json!("entity_component"), &json!(["sensor"])));
    let states = serve_until(&mut socket, "subscribe_entities", &mut last_id).await;
    assert_eq!(states["entity_ids"], json!(["light.b", "sensor.c"]));
    send(&mut socket, json!({"id": states["id"], "type": "event", "event": {"a": {}}})).await;
    wait_for(&mut events, |e| matches!(e, Event::Feed(f, _) if *f == members)).await;

    let notes = Feed::ReleaseNotes { entity: "update.a".into() };
    commands.send(Command::Feeds(vec![notes.clone(), Feed::BackupSettings])).unwrap();
    let request = serve_until(&mut socket, "update/release_notes", &mut last_id).await;
    assert_eq!(request["entity_id"], "update.a");
    wait_for(&mut events, |e| matches!(e, Event::Feed(f, answer) if *f == notes && answer.is_object())).await;
    serve_until(&mut socket, "hassio/update/config/info", &mut last_id).await;
    wait_for(&mut events, |e| matches!(e, Event::Feed(Feed::BackupSettings, _))).await;
}

/// Areas can be added while the dashboard is open.
#[tokio::test]
#[ignore = "takes a minute, because the client waits for more changes"]
async fn generates_the_dashboard_again_after_changes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut events, _commands) = start(listener.local_addr().unwrap().port());
    let mut socket = login(&listener).await;
    send(&mut socket, json!({"type": "auth_ok"})).await;
    let (change, mut changes) = unbounded_channel::<Option<&str>>();
    tokio::spawn(async move {
        let mut areas = vec![json!({"area_id": "a", "name": "Attic"})];
        let mut registry = Value::Null;
        loop {
            tokio::select! {
                Some(name) = changes.recv() => {
                    areas.extend(name.map(|name| json!({"area_id": "b", "name": name})));
                    send(&mut socket, json!({"id": registry, "type": "event", "event": {}})).await;
                }
                request = receive(&mut socket) => {
                    let mut answer = json!({"id": request["id"], "type": "result", "success": true, "result": {}});
                    match request["type"].as_str().unwrap() {
                        "lovelace/config" => {
                            answer["success"] = json!(false);
                            answer["error"] = json!({"code": "config_not_found"});
                        }
                        "config/area_registry/list" => answer["result"] = json!(areas),
                        "get_panels" => answer["result"] = json!({"home": {}}),
                        "ping" => answer = json!({"id": request["id"], "type": "pong"}),
                        _ => {}
                    }
                    if request["event_type"] == "area_registry_updated" {
                        registry = request["id"].clone();
                    }
                    send(&mut socket, answer).await;
                }
            }
        }
    });
    let has = |e: &Event, name: &str| matches!(e, Event::Dashboard { config, .. } if config.to_string().contains(name));
    wait_for(&mut events, |e| has(e, "Attic")).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut dashboards = async |time| {
        let mut found = vec![];
        let end = tokio::time::Instant::now() + Duration::from_secs(time);
        while let Ok(Some(event)) = tokio::time::timeout_at(end, events.recv()).await {
            if matches!(event, Event::Dashboard { .. }) {
                found.push(event);
            }
        }
        found
    };
    // Not every change matters.
    change.send(None).unwrap();
    assert!(dashboards(22).await.is_empty());
    change.send(Some("Cellar")).unwrap();
    let found = dashboards(32).await;
    assert!(found.len() == 1 && has(&found[0], "Cellar"));
}
