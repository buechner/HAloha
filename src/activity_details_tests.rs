use super::*;
use slint::Model;

const NOW: f64 = 1_798_113_600.0;

fn store() -> Store {
    let mut store = Store::new("en");
    store.apply_states(&json!({"a": {
        "light.a": {"s": "on", "a": {"friendly_name": "Lamp"}}, "binary_sensor.door": {"s": "off", "a": {"friendly_name": "Door"}},
        "automation.n": {"s": "on", "a": {"friendly_name": "Night"}},
    }}));
    store.people.insert("u1".into(), "Ada Byron".into());
    store
}

fn raw(at: f64, more: Value) -> Value {
    let mut raw = json!({"when": NOW + at});
    raw.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    raw
}

fn open(store: &Store, entry: Value) -> (Trace, Vec<Value>) {
    let (trace, commands) = Trace::start(store, Rc::new(Entry::parse(&entry).unwrap()));
    (trace, messages(commands))
}

fn messages(commands: Vec<Command>) -> Vec<Value> {
    commands.into_iter().map(|c| if let Command::Ask { mut message, ticket } = c { message["ticket"] = ticket.into(); message } else { panic!() }).collect()
}

fn answer(trace: &mut Trace, store: &Store, question: &Value, answer: Value) -> Vec<Value> {
    messages(trace.answer(store, question["ticket"].as_u64().unwrap(), &Ok(answer)).expect("it is for this window"))
}

/// Name, second line, state, and whether there is a time.
fn links(store: &Store, trace: &Trace) -> Vec<(String, String, String, bool)> {
    let ui = Builder::new(store, 532.0, true, NOW);
    ui.chain(trace).into_iter().map(|l| (l.name, l.more, l.state, !l.time.is_empty())).collect()
}

fn link(name: &str, more: &str, state: &str, time: bool) -> (String, String, String, bool) {
    (name.into(), more.into(), state.into(), time)
}

fn texts(store: &Store, trace: &Trace) -> Vec<String> {
    let view = Builder::new(store, 532.0, true, NOW).activity_details(trace);
    view.items.iter().flat_map(|i| i.labels.iter().filter(|l| !l.icon).map(|l| l.text.to_string()).collect::<Vec<_>>()).collect()
}

#[test]
fn finds_the_run_and_what_started_it() {
    let store = store();
    let effect = raw(0.0, json!({"entity_id": "light.a", "state": "on", "context_event_type": "automation_triggered", "context_entity_id": "automation.n", "context_name": "Night"}));
    let (mut trace, asked) = open(&store, effect.clone());
    assert_eq!((asked[0]["type"].as_str(), asked[1]["entity_ids"][0].as_str()), (Some("history/history_during_period"), Some("automation.n")));
    assert_eq!((asked[0]["start_time"].as_str(), asked[0]["end_time"].as_str()), (Some("2026-12-24T11:59:59.999Z"), Some("2026-12-24T12:00:00.000Z")));
    assert!(texts(&store, &trace).contains(&"Loading…".to_string()));
    assert!(answer(&mut trace, &store, &asked[0], json!({"light.a": [{"s": "off"}]})).is_empty());

    let run = |at: f64, context: &str| raw(at, json!({"entity_id": "automation.n", "domain": "automation", "message": "triggered by state of binary_sensor.door", "source": "state of binary_sensor.door", "context_id": context}));
    // The last run is another one, and later ones cannot be it.
    let next = answer(&mut trace, &store, &asked[1], json!([run(-60.0, "c1"), run(-1.0, "c2"), run(5.0, "c3")]));
    assert_eq!((next.len(), next[0]["context_id"].as_str()), (1, Some("c2")));
    let next = answer(&mut trace, &store, &next[0], json!([run(-1.0, "c2")]));
    assert_eq!(next[0]["context_id"], "c1");
    let other = raw(-0.5, json!({"entity_id": "light.b", "state": "on"}));
    let script = raw(-0.2, json!({"entity_id": "script.s", "domain": "script", "message": "started", "name": "Scene", "context_id": "c1"}));
    let later = raw(1.0, json!({"entity_id": "script.t", "domain": "script", "message": "started", "context_id": "c1"}));
    let next = answer(&mut trace, &store, &next[0], json!([run(-60.0, "c1"), other, script, effect, later]));
    assert_eq!(next[0]["entity_ids"], json!(["binary_sensor.door"]));
    let door = |at: f64, state: &str| raw(at, json!({"entity_id": "binary_sensor.door", "state": state}));
    assert!(answer(&mut trace, &store, &next[0], json!([door(-90.0, "off"), door(-60.0, "on"), door(-59.5, "off")])).is_empty());

    // Other lights and what came later are no causes.
    assert_eq!(links(&store, &trace), [
        link("Door", "", "On", true), link("Night", "", "Triggered", true), link("Scene", "", "Ran", true), link("Lamp", "", "On", true),
    ]);
    let view = Builder::new(&store, 532.0, true, NOW).activity_details(&trace);
    assert_eq!(view.feeds, [Feed::Members { entities: ["automation.n", "binary_sensor.door", "script.s"].map(String::from).to_vec() }]);
    // The script is not known, so it leads nowhere. The light is there twice.
    assert_eq!(view.actions[0].presses.len(), 4);
    let texts = texts(&store, &trace);
    let at = texts.iter().position(|t| t == "State").unwrap();
    assert_eq!(texts[at + 1..at + 3], ["On", "Off"]);
    assert!(texts.iter().any(|t| t.contains(":00.000")), "{texts:?}");
    assert!(trace.answer(&store, 0, &Ok(Value::Null)).is_none());
}

#[test]
fn tells_who_did_it() {
    let store = store();
    let used = json!({"entity_id": "light.a", "state": "on", "context_event_type": "call_service", "context_domain": "light", "context_service": "turn_on", "context_user_id": "u1"});
    let (mut trace, asked) = open(&store, raw(0.0, used));
    assert_eq!((asked.len(), asked[1]["integration"].clone()), (2, json!(["light"])));
    answer(&mut trace, &store, &asked[0], json!({}));
    assert_eq!(links(&store, &trace), [link("Ada Byron", "Action used: light.turn_on", "", false), link("Lamp", "", "On", true)]);
    answer(&mut trace, &store, &asked[1], json!({"resources": {"component.light.services.turn_on.name": "Turn on", "component.light.services.turn_on.description": "x"}}));
    assert_eq!(links(&store, &trace)[0].1, "Action used: Turn on");

    // A user has started the automation, whose own entry does not say so.
    let effect = raw(0.0, json!({"entity_id": "light.a", "state": "on", "context_event_type": "automation_triggered", "context_entity_id": "automation.n", "context_name": "Night", "context_user_id": "u1", "context_source": "time pattern"}));
    let (mut trace, asked) = open(&store, effect.clone());
    answer(&mut trace, &store, &asked[0], json!({}));
    let run = raw(-1.0, json!({"entity_id": "automation.n", "domain": "automation", "message": "triggered", "context_id": "c"}));
    let next = answer(&mut trace, &store, &asked[1], json!([run]));
    assert!(answer(&mut trace, &store, &next[0], json!([run, effect])).is_empty());
    assert_eq!(links(&store, &trace), [link("Ada Byron", "", "", false), link("Night", "", "Triggered", true), link("Lamp", "", "On", true)]);

    // If the run is not found, the entry still names it.
    let (mut trace, asked) = open(&store, effect);
    answer(&mut trace, &store, &asked[0], json!({}));
    assert!(answer(&mut trace, &store, &asked[1], json!([])).is_empty());
    assert_eq!(links(&store, &trace), [link("Ada Byron", "", "", false), link("Night", "time pattern", "", false), link("Lamp", "", "On", true)]);
    assert!(!texts(&store, &trace).contains(&"Could not load activity".to_string()));
}

#[test]
fn says_when_nothing_is_known() {
    let store = store();
    let (mut trace, asked) = open(&store, raw(0.0, json!({"entity_id": "light.a", "state": "on"})));
    assert_eq!(asked.len(), 1);
    let lost = Err((String::new(), "gone".to_string()));
    trace.answer(&store, asked[0]["ticket"].as_u64().unwrap(), &lost).unwrap();
    let shown = texts(&store, &trace);
    assert!(shown.contains(&"No cause was recorded for this activity.".to_string()) && !shown.contains(&"Off".to_string()), "{shown:?}");

    let (mut trace, asked) = open(&store, raw(0.0, json!({"entity_id": "automation.n", "domain": "automation", "message": "triggered", "source": "time", "context_id": "c"})));
    trace.answer(&store, asked[0]["ticket"].as_u64().unwrap(), &lost).unwrap();
    assert!(texts(&store, &trace).contains(&"Could not load activity".to_string()));
    assert_eq!(links(&store, &trace), [link("Scheduled", "", "", false), link("Night", "", "Triggered", true)]);
    assert!(texts(&store, &trace).contains(&"Event".to_string()));
}
