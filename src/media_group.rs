//! The window to let several media players play the same.
//!
//! Rules and sizes follow the Home Assistant frontend (Apache-2.0), see NOTICE.md.

use crate::Kind;
use crate::canvas::{Align, Canvas, block, fit, wrap};
use crate::cards::{Actions, Builder, View};
use crate::client::{Command, ticket};
use crate::empty_state::{HIGH, HaButton, Look};
use crate::features::Press;
use crate::format;
use crate::grid::Rect;
use crate::picture_cards::silent;
use crate::store::{Store, domain};
use serde_json::{Value, json};

/// Feature of players that can be grouped.
const GROUPING: u64 = 524_288;
const TOP: f32 = 5.0;
const EDGE: f32 = 24.0;
const GAP: f32 = 16.0;
const LINE: f32 = 22.4;
const FOOTER: f32 = 56.0;

/// What can be done in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Toggle(String),
    All,
    Apply,
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
struct Player {
    id: String,
    name: String,
    /// Where it is.
    place: String,
    state: String,
}

/// What Home Assistant is asked for when the window opens.
const QUESTIONS: [&str; 4] = ["get_states", "config/entity_registry/list_for_display", "config/device_registry/list", "config/area_registry/list"];

#[derive(Debug)]
pub struct Grouping {
    entity: String,
    /// Who was in the group before.
    before: Vec<String>,
    chosen: Vec<String>,
    /// The player itself comes first.
    players: Vec<Player>,
    /// Answers that are still missing, and those that are there.
    questions: [u64; 4],
    answers: [Option<Value>; 4],
    /// Commands without an answer.
    waiting: Vec<u64>,
    /// What follows when the players have been joined.
    then: Vec<Command>,
    error: String,
}

pub enum Next {
    Stay,
    Send(Vec<Command>),
    Close,
}

fn service(name: &str, entity: &str, data: Value) -> (u64, Command) {
    let ticket = ticket();
    let message = json!({"type": "call_service", "domain": "media_player", "service": name, "service_data": data, "target": {"entity_id": entity}});
    (ticket, Command::Ask { message, ticket })
}

impl Grouping {
    pub fn start(store: &Store, entity: String) -> (Self, Vec<Command>) {
        let known = store.get(&entity);
        let members = known.and_then(|e| e.attr("group_members")).and_then(Value::as_array);
        let before: Vec<String> = members.into_iter().flatten().filter_map(Value::as_str).filter(|id| *id != entity).map(str::to_string).collect();
        let me = Player {
            id: entity.clone(),
            name: known.map_or_else(|| entity.clone(), |e| format::name(e, &Value::Null)),
            place: String::new(),
            state: known.map(|e| e.state.clone()).unwrap_or_default(),
        };
        let questions = [(); 4].map(|()| ticket());
        let commands = QUESTIONS.iter().zip(questions).map(|(kind, ticket)| Command::Ask { message: json!({"type": kind}), ticket }).collect();
        let grouping = Self {
            entity, chosen: before.clone(), before, players: vec![me], questions, answers: Default::default(), waiting: vec![], then: vec![], error: String::new(),
        };
        (grouping, commands)
    }

    pub fn answer(&mut self, ticket: u64, answer: Result<Value, (String, String)>) -> Next {
        if let Some(index) = self.questions.iter().position(|t| *t == ticket) {
            // Without the names of areas, everything else is still useful.
            self.answers[index] = Some(needed(index, answer.unwrap_or(Value::Null)));
            if self.answers.iter().all(Option::is_some) {
                self.find();
            }
            return Next::Stay;
        }
        let Some(at) = self.waiting.iter().position(|t| *t == ticket) else { return Next::Stay };
        self.waiting.remove(at);
        if let Err((_, message)) = answer {
            self.error = message;
            self.then.clear();
        }
        if !self.waiting.is_empty() {
            return Next::Stay;
        }
        let then = std::mem::take(&mut self.then);
        if !then.is_empty() {
            self.waiting = then.iter().filter_map(|c| if let Command::Ask { ticket, .. } = c { Some(*ticket) } else { None }).collect();
            return Next::Send(then);
        }
        if self.error.is_empty() { Next::Close } else { Next::Stay }
    }

    /// The connection is lost, and with it what was on its way.
    pub fn lost(&mut self, reason: &str) {
        self.then.clear();
        if !self.waiting.is_empty() {
            self.waiting.clear();
            self.error = reason.into();
        }
    }

    /// Puts the answers together. Only players of the same integration can play together.
    fn find(&mut self) {
        let [states, entities, devices, areas] = std::mem::take(&mut self.answers).map(Option::unwrap_or_default);
        let entries = || entities.as_array().into_iter().flatten();
        let by = |list: &'_ Value, key: &str, id: &Value| list.as_array().into_iter().flatten().find(|e| !id.is_null() && e[key] == *id).cloned().unwrap_or_default();
        let player = |entry: &Value| {
            let state = by(&states, "entity_id", &entry["ei"]);
            let id = entry["ei"].as_str()?.to_string();
            state["entity_id"].as_str()?;
            let device = by(&devices, "id", &entry["di"]);
            let unit = device["name_by_user"].as_str().or_else(|| device["name"].as_str()).unwrap_or("").trim();
            let own = entry["en"].as_str().unwrap_or("").trim();
            // Older integrations repeat the name of the device.
            let own = own.strip_prefix(unit).map_or(own, str::trim);
            let area = by(&areas, "area_id", if entry["ai"].is_null() { &device["area_id"] } else { &entry["ai"] });
            let friendly = state["attributes"]["friendly_name"].as_str().unwrap_or(&id);
            let name = [own, unit, friendly].into_iter().find(|n| !n.is_empty()).unwrap_or(&id).to_string();
            let place: Vec<&str> = [area["name"].as_str().unwrap_or(""), if own.is_empty() { "" } else { unit }].into_iter().filter(|p| !p.is_empty()).collect();
            Some((state["attributes"]["supported_features"].as_u64().unwrap_or(0), Player { name, place: place.join(" ▸ "), state: state["state"].as_str().unwrap_or("").into(), id }))
        };
        let Some(me) = entries().find(|e| e["ei"] == self.entity.as_str()) else { return };
        if let Some((_, me)) = player(me) {
            self.players[0] = me;
        }
        let platform = me["pl"].as_str().filter(|p| !p.is_empty());
        let others = entries().filter(|e| platform.is_some() && e["pl"].as_str() == platform && e["ei"] != self.entity.as_str());
        self.players.extend(others.filter_map(player).filter(|(features, _)| features & GROUPING != 0).map(|(_, player)| player));
    }

    pub fn act(&mut self, act: Act) -> Next {
        match act {
            Act::Toggle(id) => match self.chosen.iter().position(|c| *c == id) {
                Some(at) => _ = self.chosen.remove(at),
                None => self.chosen.push(id),
            },
            Act::All => self.chosen = self.players[1..].iter().map(|p| p.id.clone()).collect(),
            Act::Cancel => return Next::Close,
            Act::Apply if self.waiting.is_empty() => {
                self.error.clear();
                let (ticket, join) = service("join", &self.entity, json!({"group_members": self.chosen}));
                self.waiting = vec![ticket];
                let gone = self.before.iter().filter(|id| !self.chosen.contains(id));
                self.then = gone.map(|id| service("unjoin", id, json!({})).1).collect();
                return Next::Send(vec![join]);
            }
            Act::Apply => {}
        }
        Next::Stay
    }
}

/// A home can have thousands of entities, and only the players count.
fn needed(index: usize, mut answer: Value) -> Value {
    let mut list = if index == 1 { answer["entities"].take() } else { answer };
    let key = ["entity_id", "ei"].get(index);
    if let (Some(key), Some(list)) = (key, list.as_array_mut()) {
        list.retain(|e| e[key].as_str().is_some_and(|id| domain(id) == "media_player"));
        list.shrink_to_fit();
    }
    list
}

fn press(act: Act) -> Press {
    Press::Group(act)
}

impl Builder<'_> {
    /// The window without its title.
    pub fn group_page(mut self, grouping: &Grouping) -> View {
        let store = self.context.store;
        let palette = self.palette;
        let w = self.context.width;
        let mut line = Canvas::default();
        line.fill(block(0.0, 0.0, w + 2.0 * EDGE, 1.0, 0.0, 0.0), palette.divider);
        self.canvas(Rect { x: -EDGE, y: TOP - 1.0, w: w + 2.0 * EDGE, h: 1.0 }, line, false, 0.0, silent());
        let all = HaButton { text: format::text(store, "group.all"), icon: None, variant: "brand", look: Look::Plain, press: Some(press(Act::All)) };
        let wide = all.width();
        let mut canvas = Canvas::default();
        all.draw(&mut canvas, Rect { x: 0.0, y: 0.0, w: wide, h: HIGH }, self.dark);
        self.canvas(Rect { x: w + EDGE - 14.0 - wide, y: -50.5, w: wide, h: HIGH }, canvas, false, 0.0, silent());
        self.rise();
        if let Some(item) = self.above_item() {
            item.pinned = true;
        }

        let mut y = TOP + EDGE;
        if !grouping.error.is_empty() {
            y = self.group_error(&grouping.error, y - 8.0, w) + GAP;
        }
        for (index, player) in grouping.players.iter().enumerate() {
            let itself = index == 0;
            let high = if player.place.is_empty() { 24.0 } else { 2.0 * LINE };
            let middle = high / 2.0;
            let mut canvas = Canvas::default();
            let icon = match player.state.as_str() {
                "playing" => "mdi:speaker-play",
                "paused" => "mdi:speaker-pause",
                _ => "mdi:speaker",
            };
            canvas.icon(&format::glyph(icon), 12.0, middle, 24.0, palette.text);
            let room = w - 40.0 - 64.0;
            let at = if player.place.is_empty() { middle } else { LINE / 2.0 };
            canvas.text(&fit(&player.name, 14.0, false, room), 40.0, at, 14.0, palette.text, false, Align::Left);
            if !player.place.is_empty() {
                canvas.text(&fit(&player.place, 14.0, false, room), 40.0, at + LINE, 14.0, palette.secondary, false, Align::Left);
            }
            self.canvas(Rect { x: 0.0, y, w, h: high }, canvas, false, 0.0, silent());
            let on = itself || grouping.chosen.contains(&player.id);
            self.push(Kind::Switch, Rect { x: w - 48.0, y: y + middle - 20.0, w: 48.0, h: 40.0 }, |item| {
                item.toggle = if on { 2 } else { 1 };
                item.vertical = true;
                item.disabled = itself;
            }, Actions { press: Some(press(Act::Toggle(player.id.clone()))), ..silent() });
            y += high + GAP;
        }
        // The buttons stay at the lower edge, above a long list.
        y += 20.0 - (FOOTER - HIGH) / 2.0;
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, w + 2.0 * EDGE, FOOTER + 8.0, 0.0, 0.0), palette.card);
        canvas.hit(Rect { x: 0.0, y: 0.0, w: w + 2.0 * EDGE, h: FOOTER + 8.0 }, 0.0, Press::Nothing);
        let ready = grouping.waiting.is_empty();
        let buttons = [
            HaButton { text: format::text(store, "group.apply"), icon: None, variant: "brand", look: Look::Accent, press: ready.then(|| press(Act::Apply)) },
            HaButton { text: format::text(store, "cancel"), icon: None, variant: "brand", look: Look::Plain, press: Some(press(Act::Cancel)) },
        ];
        let mut end = w + 2.0 * EDGE - 16.0;
        for button in buttons {
            let wide = button.width();
            end -= wide;
            button.draw(&mut canvas, Rect { x: end, y: (FOOTER - HIGH) / 2.0, w: wide, h: HIGH }, self.dark);
            end -= 12.0;
        }
        self.canvas(Rect { x: -EDGE, y, w: w + 2.0 * EDGE, h: FOOTER + 8.0 }, canvas, false, 0.0, silent());
        if let Some(item) = self.last_item() {
            item.pinned = true;
        }
        self.finish(y + FOOTER + 8.0)
    }

    fn group_error(&mut self, error: &str, y: f32, w: f32) -> f32 {
        let red = crate::canvas::rgb(0xdb4437);
        let lines = wrap(error, 14.0, w - 56.0);
        let high = lines.len() as f32 * LINE + 16.0;
        let mut canvas = Canvas::default();
        canvas.fill(block(0.0, 0.0, w, high, 4.0, 4.0), red.with_alpha(0.12));
        canvas.icon(&format::glyph("mdi:alert-circle-outline"), 20.0, 8.0 + LINE / 2.0, 24.0, red);
        for (index, line) in lines.iter().enumerate() {
            canvas.text(line, 44.0, 8.0 + (index as f32 + 0.5) * LINE, 14.0, self.palette.text, false, Align::Left);
        }
        self.canvas(Rect { x: 0.0, y, w, h: high }, canvas, false, 0.0, silent());
        y + high
    }
}
