//! What the player of the demo offers, and the speakers that can join it.

use serde_json::{Value, json};

/// Titles, artists and songs of made-up albums.
const ALBUMS: [(&str, &str, &[&str]); 7] = [
    ("Lakeside", "The Demo Band", &["Evening by the lake", "First boat", "Reeds", "Night swim"]),
    ("Slow Trains", "Mara Lind", &["Platform nine", "Window seat", "The long bridge"]),
    ("Paper Moon", "Quiet Hours", &["Lantern", "Half past two", "Paper moon", "Curtains"]),
    ("Northern Garden", "Mara Lind", &["Moss", "Snowdrops", "Greenhouse"]),
    ("City Rain", "The Demo Band", &["Umbrellas", "Tram line 4", "Puddles"]),
    ("Kitchen Table", "Oskar and Friends", &["Coffee first", "Sunday bread", "Crumbs"]),
    ("Small Hours", "Quiet Hours", &["Fridge light", "Slippers", "Before the birds"]),
];
const STATIONS: [&str; 12] = [
    "Radio Harbour", "Classic Corner", "Jazz at Night", "News Today", "Forest FM", "Retro Wave", "Radio Sunrise", "Folk and Friends", "City Beats",
    "Quiet Piano", "Sports Live", "World Music",
];
const SPEAKERS: [(&str, &str, &str); 3] =
    [("radio", "Kitchen radio", "Kitchen"), ("living_room", "Living room speaker", "Living room"), ("bathroom", "Bathroom speaker", "Bathroom")];

fn item(title: &str, id: &str, class: &str, plays: bool, expands: bool) -> Value {
    json!({"title": title, "media_content_id": id, "media_content_type": class, "media_class": class, "can_play": plays, "can_expand": expands})
}

fn album(index: usize) -> Value {
    let mut album = item(ALBUMS[index].0, &format!("album/{index}"), "album", true, true);
    album["thumbnail"] = if index == 0 { "/demo/cover".into() } else { Value::Null };
    album
}

fn songs() -> Vec<Value> {
    let all = ALBUMS.iter().enumerate().flat_map(|(a, (_, _, songs))| songs.iter().enumerate().map(move |(s, song)| (a, s, song)));
    all.map(|(a, s, song)| item(song, &format!("track/{a}/{s}"), "track", true, false)).collect()
}

fn folder(id: &str) -> Value {
    let with = |mut parent: Value, class: &str, children: Vec<Value>| {
        parent["children_media_class"] = class.into();
        parent["children"] = children.into();
        parent
    };
    let root = || item("Media", "", "directory", false, true);
    match id.split_once('/').unwrap_or((id, "")) {
        ("album", index) => {
            let index = index.parse().unwrap_or(0).min(ALBUMS.len() - 1);
            let own = format!("track/{index}/");
            with(album(index), "track", songs().into_iter().filter(|s| s["media_content_id"].as_str().is_some_and(|id| id.starts_with(&own))).collect())
        }
        ("albums", _) => {
            let mut all = item("Albums", "albums", "directory", false, true);
            all["can_search"] = true.into();
            all["search_media_classes"] = json!(["album", "track"]);
            with(all, "album", (0..ALBUMS.len()).map(album).collect())
        }
        ("stations", _) => with(item("Radio stations", "stations", "directory", false, true), "music", STATIONS.iter().map(|s| item(s, &format!("station/{s}"), "music", true, false)).collect()),
        _ => with(root(), "directory", vec![
            json!({"title": "Albums", "media_content_id": "albums", "media_content_type": "directory", "media_class": "directory", "children_media_class": "album", "can_play": false, "can_expand": true}),
            json!({"title": "Radio stations", "media_content_id": "stations", "media_content_type": "directory", "media_class": "directory", "children_media_class": "music", "can_play": false, "can_expand": true}),
        ]),
    }
}

/// The new title, artist and picture of the player.
pub fn played(id: &str) -> Value {
    let mut parts = id.split('/');
    let kind = parts.next();
    if kind == Some("station") {
        return json!({"media_title": parts.next(), "media_artist": null, "entity_picture": null, "media_duration": null});
    }
    let mut number = || parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let (index, song) = (number().min(ALBUMS.len() - 1), number());
    let (_, artist, songs) = ALBUMS[index];
    let picture = (index == 0).then_some("/demo/cover");
    json!({"media_title": songs[song.min(songs.len() - 1)], "media_artist": artist, "entity_picture": picture, "media_duration": 254})
}

/// Answers a question of the windows for media.
pub fn answer(message: &Value) -> Value {
    match message["type"].as_str().unwrap_or("") {
        "media_player/browse_media" => folder(message["media_content_id"].as_str().unwrap_or("")),
        "media_player/search_media" => {
            let query = message["search_query"].as_str().unwrap_or("").to_lowercase();
            let classes = message["media_filter_classes"].as_array();
            let all = (0..ALBUMS.len()).map(album).chain(songs());
            let fits = |m: &Value| m["title"].as_str().is_some_and(|t| t.to_lowercase().contains(&query)) && classes.is_none_or(|c| c.contains(&m["media_class"]));
            json!({"result": all.filter(fits).collect::<Vec<_>>()})
        }
        "get_states" => SPEAKERS.iter().map(|(id, name, _)| {
            json!({"entity_id": format!("media_player.{id}"), "state": if *id == "radio" { "playing" } else { "idle" }, "attributes": {"friendly_name": name, "supported_features": 524_288}})
        }).collect(),
        "config/entity_registry/list_for_display" => {
            json!({"entities": SPEAKERS.iter().map(|(id, name, area)| json!({"ei": format!("media_player.{id}"), "pl": "demo", "en": name, "ai": area})).collect::<Vec<_>>()})
        }
        "config/area_registry/list" => SPEAKERS.iter().map(|(_, _, area)| json!({"area_id": area, "name": area})).collect(),
        _ => json!([]),
    }
}
