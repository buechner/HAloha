//! One WebSocket connection to Home Assistant.

use crate::locale::Locale;
use crate::condition::{self, Places, Zones};
use crate::links::{self, Links, Wanted};
use crate::areas::{self, Area};
use crate::calendar;
use crate::card;
use crate::config::websocket_url;
use crate::energy::Range;
use crate::energy_load::{Loader, Requests, Ticket};
use crate::features;
use crate::generate::{self, Home};
use crate::history;
use crate::markdown;
use crate::background;
use crate::pictures::{self, Pixels, Request};
use crate::sparkline::Footer;
use crate::statistic_card;
use crate::statistics;
use crate::summaries::{self, Summaries, Summary};
use crate::timer_list;
use crate::targets::{self, Targets};
use crate::{plant_card, todo_card};
use crate::store::{Feed, domain};
use crate::script_choices;
use crate::streams;
use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

const PING_EVERY: Duration = Duration::from_secs(20);
/// Without any message for this long, the connection is considered dead.
const SILENCE_LIMIT: Duration = Duration::from_secs(45);
const STEP_TIMEOUT: Duration = Duration::from_secs(10);
/// After a change to the areas or devices, a generated dashboard waits this long for more.
const SETTLED: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub enum Event {
    Connected,
    Disconnected(String),
    /// The token was rejected. Retrying could get the device banned.
    AuthFailed(String),
    Config(Value),
    /// The settings of the user for dates, times and numbers, or null. They can come again.
    Profile(Value),
    /// The registry, and the entities of the dashboard.
    Registry(Value, BTreeSet<String>),
    /// What the targets of activity cards stand for.
    Targets(Targets),
    /// The areas of the dashboard, by their ID.
    Areas(HashMap<String, Area>),
    /// ID of the user who is logged in, and whether this is an administrator.
    User(Option<String>, bool),
    /// What the summaries of the home count.
    Summaries(Summaries),
    /// Zones that location conditions ask for.
    Zones(Zones),
    /// Names of users by their ID.
    People(Vec<(String, String)>),
    /// Names and icons of what cards point to. More can follow.
    Links(Links),
    /// Entries of the registry with all their settings, by entity.
    Options(Value),
    Translations(Value),
    ComponentIcons(Value),
    EntityIcons(Value),
    Dashboard {
        url_path: Option<String>,
        config: Value,
    },
    /// The dashboard cannot be shown. Without a reason, Home Assistant has no
    /// saved configuration for it. `Dashboards` follows.
    DashboardError {
        url_path: Option<String>,
        reason: Option<String>,
    },
    /// The dashboards that can be shown, as Home Assistant describes them.
    Dashboards(Vec<Value>),
    /// A new subscription starts; the next `States` event is complete.
    StatesReset,
    States(Value),
    Feed(Feed, Value),
    Image(Request, Result<Pixels, String>),
    CallFailed(String),
    /// The answer to `Command::Ask`. An error has its code and its text.
    Answer { ticket: u64, result: Result<Value, (String, String)> },
    /// The answer to `Command::Change`.
    Change { moves: Option<String>, result: Result<(), String> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    CallService {
        domain: String,
        service: String,
        data: Value,
        target: Option<Value>,
    },
    OpenDashboard(Option<String>),
    /// Changes a to-do list, which is answered by `Event::Change`. `moves` is the
    /// list whose order changes.
    Change { message: Value, moves: Option<String> },
    /// Asks for something once, which is answered by `Event::Answer`.
    Ask { message: Value, ticket: u64 },
    /// Answered by `Event::Image`, or not at all if the connection is lost.
    LoadImage(Request),
    /// What the open view shows beside the feeds of its configuration, such as
    /// the days of a calendar. Earlier ones are no longer needed.
    Feeds(Vec<Feed>),
}

/// A number for a question, to find its answer.
pub fn ticket() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

#[derive(Debug)]
pub struct Options {
    pub url: String,
    pub token: String,
    pub language: String,
    pub dashboard: Option<String>,
}

enum Pending {
    Config,
    /// Changes of the settings of the user. Older versions only have the settings themselves.
    Profiles,
    Profile,
    Registry(BTreeSet<String>),
    /// The entries of entities that were found later.
    Entries(BTreeSet<String>),
    Options,
    Areas,
    Devices,
    /// All states, to find what summaries count.
    States,
    Repairs,
    Panels,
    /// The views of another dashboard.
    Views(String),
    ActionNames,
    ActionIcons,
    Translations,
    ComponentIcons,
    EntityIcons,
    Dashboard(Option<String>),
    /// Something that is needed to generate the dashboard.
    Part(&'static str),
    DashboardList,
    /// A look at a listed dashboard, to see whether it can be shown.
    Probe(Value),
    Subscribe,
    Feed(Feed),
    /// What is known about statistics, before they are requested.
    StatisticsInfo(Feed),
    /// The statistics, with the event that they complete.
    Statistics(Feed, Value),
    Energy(Ticket),
    /// Persons or users, for the logbook.
    People,
    Media(Request),
    /// The address of a picture that needs a login.
    Signed(Request),
    Ask(u64),
    /// A change of a to-do list.
    Change(Option<String>),
    /// The token for the logo of an integration.
    Brand(Request),
    Service,
    Ignore,
}

enum End {
    Lost(anyhow::Error),
    Auth(String),
    Closed,
}

impl<E: Into<anyhow::Error>> From<E> for End {
    fn from(error: E) -> Self {
        End::Lost(error.into())
    }
}

type Connected = tokio_tungstenite::tungstenite::Result<(WebSocketStream<MaybeTlsStream<TcpStream>>, tokio_tungstenite::tungstenite::handshake::client::Response)>;

#[cfg(not(target_os = "android"))]
async fn connect(url: &str) -> Connected {
    tokio_tungstenite::connect_async(url).await
}

#[cfg(target_os = "android")]
async fn connect(url: &str) -> Connected {
    let connector = tokio_tungstenite::Connector::Rustls(crate::trust::client());
    tokio_tungstenite::connect_async_tls_with_config(url, None, false, Some(connector)).await
}

pub async fn run(
    mut options: Options,
    emit: impl Fn(Event),
    mut commands: UnboundedReceiver<Command>,
) {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    // "lovelace" is the address of the default dashboard in the browser.
    options.dashboard = options.dashboard.filter(|path| path != "lovelace");
    let mut delay = Duration::from_secs(1);
    loop {
        let started = Instant::now();
        match session(&mut options, &emit, &mut commands).await {
            Ok(()) | Err(End::Closed) => return,
            Err(End::Auth(message)) => {
                emit(Event::AuthFailed(message));
                return;
            }
            Err(End::Lost(error)) => emit(Event::Disconnected(format!("{error:#}"))),
        }
        if started.elapsed() > Duration::from_secs(60) {
            delay = Duration::from_secs(1);
        }
        // A tap made while offline must not run later, when nobody expects it.
        let wake = sleep(delay);
        tokio::pin!(wake);
        loop {
            tokio::select! {
                () = &mut wake => break,
                command = commands.recv() => match command {
                    Some(Command::OpenDashboard(path)) => options.dashboard = path,
                    // The window asks again once the connection is back.
                    Some(Command::LoadImage(_) | Command::Feeds(_)) => {}
                    Some(Command::CallService { .. }) => {
                        emit(Event::CallFailed("Not connected to Home Assistant".into()));
                    }
                    Some(Command::Change { moves, .. }) => {
                        emit(Event::Change { moves, result: Err("Not connected to Home Assistant".into()) });
                    }
                    Some(Command::Ask { ticket, .. }) => {
                        emit(Event::Answer { ticket, result: Err((String::new(), "Not connected to Home Assistant".into())) });
                    }
                    None => return,
                },
            }
        }
        delay = (delay * 2).min(Duration::from_secs(30));
    }
}

struct Socket {
    stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
    last_id: u64,
    pending: HashMap<u64, Pending>,
    /// Name of the user, which templates can use.
    user: Value,
    locale: Locale,
    admin: bool,
    asked_people: bool,
    /// Domains whose texts and icons are there.
    known: BTreeSet<String>,
    language: String,
    making: Option<Making>,
    /// The subscriptions that tell when the areas and devices change.
    home_events: Vec<u64>,
}

impl Socket {
    async fn send(&mut self, message: &Value) -> Result<()> {
        timeout(
            STEP_TIMEOUT,
            self.stream.send(Message::text(message.to_string())),
        )
        .await
        .context("send timed out")??;
        Ok(())
    }

    /// IDs are assigned here, at the moment of sending, because Home Assistant
    /// rejects a message whose ID is not higher than the previous one.
    async fn request(&mut self, mut message: Value, pending: Pending) -> Result<u64> {
        self.last_id += 1;
        let id = self.last_id;
        message["id"] = id.into();
        self.pending.insert(id, pending);
        self.send(&message).await?;
        Ok(id)
    }

    async fn receive(&mut self) -> Result<Option<Value>> {
        match self.stream.next().await {
            Some(Ok(Message::Text(text))) => Ok(Some(serde_json::from_str(&text)?)),
            Some(Ok(Message::Close(_))) | None => bail!("connection closed"),
            Some(Ok(_)) => Ok(None),
            Some(Err(error)) => Err(error.into()),
        }
    }

    async fn receive_json(&mut self) -> Result<Value> {
        timeout(STEP_TIMEOUT, async {
            loop {
                if let Some(value) = self.receive().await? {
                    return Ok(value);
                }
            }
        })
        .await
        .context("no answer from Home Assistant")?
    }

    /// Statistics are answered once, and not kept current.
    async fn request_statistics_info(&mut self, feed: Feed) -> Result<()> {
        let ids = match &feed {
            Feed::Statistics { ids, .. } => json!(ids),
            Feed::Statistic { id, .. } => json!([id]),
            _ => return Ok(()),
        };
        let message = json!({"type": "recorder/get_statistics_metadata", "statistic_ids": ids});
        self.request(message, Pending::StatisticsInfo(feed)).await?;
        Ok(())
    }

    /// Returns whether times are now in another zone.
    fn set_profile(&mut self, profile: &Value, periodic: &mut [(Feed, Instant)], emit: &impl Fn(Event)) -> bool {
        let first = self.locale.first_weekday;
        self.locale = self.locale.with_profile(profile);
        if self.locale.first_weekday != first {
            // Statistics of this week begin with another day.
            periodic.iter_mut().filter(|(feed, _)| matches!(feed, Feed::Statistic { .. })).for_each(|(_, due)| *due = Instant::now());
        }
        emit(Event::Profile(profile.clone()));
        crate::zones::set_profile(profile)
    }

    async fn request_statistics(&mut self, feed: Feed, info: Value) -> Result<()> {
        if let Feed::Statistic { id, period } = &feed {
            let message = statistic_card::request(id, period, &self.locale);
            self.request(message, Pending::Statistics(feed, json!({"info": info}))).await?;
            return Ok(());
        }
        let Feed::Statistics { ids, days, period, types, unit } = &feed else { return Ok(()) };
        let selected = days.split_once('/').and_then(|(first, last)| Range::parse(first, last)).map(Range::instants);
        let hours = days.parse::<f64>().unwrap_or(30.0) * 24.0 + 1.0;
        let recent = || crate::zones::Local::now() - chrono::Duration::seconds((hours * 3600.0) as i64);
        let start = selected.map_or_else(recent, |s| s.0);
        let unit = statistics::unit(&info, ids, unit.as_deref());
        let mut message = json!({
            "type": "recorder/statistics_during_period",
            "start_time": start.to_rfc3339(),
            "statistic_ids": ids,
            "period": if period == "auto" { "hour" } else { period },
            "types": types,
        });
        if let Some((_, end)) = selected {
            message["end_time"] = end.to_rfc3339().into();
        }
        if let Some((class, unit)) = &unit {
            message["units"] = json!({class: unit});
        }
        let event = json!({"info": info, "unit": unit.map(|u| u.1)});
        self.request(message, Pending::Statistics(feed, event)).await?;
        Ok(())
    }

    /// The logbook only has the IDs of users.
    async fn ask_for_people(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.asked_people, true) {
            self.request(json!({"type": "person/list"}), Pending::People).await?;
            // Others may not see the list of users.
            if self.admin {
                self.request(json!({"type": "config/auth/list"}), Pending::People).await?;
            }
        }
        Ok(())
    }

    async fn ask_for_repairs(&mut self) -> Result<()> {
        self.request(json!({"type": "repairs/list_issues"}), Pending::Repairs).await?;
        Ok(())
    }

    async fn subscribe_feed(&mut self, feed: Feed) -> Result<u64> {
        let message = match &feed {
            Feed::Forecast { entity, kind } => {
                json!({"type": "weather/subscribe_forecast", "forecast_type": kind, "entity_id": entity})
            }
            Feed::Template { card } => {
                let card: Value = serde_json::from_str(card)?;
                // Other cards name their variables, a markdown card has none.
                let own = card["type"].is_null() && card["variables"].is_object();
                let mut variables = if own { card["variables"].clone() } else { json!({"config": card}) };
                variables["user"] = json!(self.user);
                let mut message = json!({
                    "type": "render_template",
                    "template": card["content"],
                    "variables": variables,
                    "strict": true,
                });
                if !card["entity_id"].is_null() {
                    message["entity_ids"] = card["entity_id"].clone();
                }
                message
            }
            Feed::Condition { condition } => {
                json!({"type": "subscribe_condition", "condition": serde_json::from_str::<Value>(condition)?})
            }
            Feed::Attribute { entity, hours, .. } => {
                let seconds = hours.parse::<f64>().unwrap_or(24.0) * 3600.0;
                let start = chrono::Utc::now() - chrono::Duration::seconds(seconds as i64);
                json!({
                    "type": "history/stream",
                    "entity_ids": [entity],
                    "start_time": start.to_rfc3339(),
                    "minimal_response": false,
                    "significant_changes_only": false,
                    "no_attributes": false,
                })
            }
            Feed::Calendar { entity, start, end } => {
                json!({"type": "calendar/event/subscribe", "entity_id": entity, "start": start, "end": end})
            }
            Feed::Todo { entity } => json!({"type": "todo/item/subscribe", "entity_id": entity}),
            Feed::Members { entities } => {
                let new: BTreeSet<String> = entities.iter().filter(|id| !self.known.contains(domain(id))).cloned().collect();
                if !new.is_empty() {
                    let language = self.language.clone();
                    self.load_texts(&language, &Value::Null, &new).await?;
                }
                json!({"type": "subscribe_entities", "entity_ids": entities})
            }
            Feed::ReleaseNotes { entity } => json!({"type": "update/release_notes", "entity_id": entity}),
            Feed::BackupSettings => json!({"type": "hassio/update/config/info"}),
            Feed::Entry { entity } => json!({"type": "config/entity_registry/get_entries", "entity_ids": [entity]}),
            Feed::Scripts | Feed::Forms => json!({"type": "get_services"}),
            Feed::Candidates { .. } => json!({"type": "get_states"}),
            Feed::Source(registry) => registry.question(),
            Feed::Reach { kind, id, main } => json!({"type": "extract_from_target", "target": {format!("{kind}_id"): [id]}, "expand_group": false, "primary_entities_only": main}),
            Feed::Timers { entity } => json!({"type": "timer_list/item/subscribe", "entity_id": entity}),
            Feed::Repairs => {
                // The event only says that something has changed.
                self.ask_for_repairs().await?;
                json!({"type": "subscribe_events", "event_type": "repairs_issue_registry_updated"})
            }
            Feed::Discovered => json!({"type": "config_entries/flow/subscribe"}),
            Feed::Logbook { entities, hours, .. } => {
                self.ask_for_people().await?;
                let seconds = hours.parse::<f64>().unwrap_or(24.0) * 3600.0;
                let start = chrono::Utc::now() - chrono::Duration::seconds(seconds as i64);
                json!({"type": "logbook/event_stream", "entity_ids": entities, "start_time": start.to_rfc3339()})
            }
            Feed::Statistics { .. } | Feed::Statistic { .. } | Feed::Energy { .. } | Feed::Power { .. } => bail!("statistics have no subscription"),
            Feed::History { entities, hours } => {
                let seconds = hours.parse::<f64>().unwrap_or(24.0) * 3600.0;
                let start = chrono::Utc::now() - chrono::Duration::seconds(seconds as i64);
                let with_attributes =
                    entities.iter().any(|e| matches!(domain(e), "climate" | "water_heater" | "humidifier"));
                json!({
                    "type": "history/stream",
                    "entity_ids": entities,
                    "start_time": start.to_rfc3339(),
                    "minimal_response": true,
                    "significant_changes_only": true,
                    "no_attributes": !with_attributes,
                })
            }
        };
        self.request(message, Pending::Feed(feed)).await
    }

    /// Texts and icons for the entities of the dashboard. Those of all
    /// integrations would be many times more.
    async fn load_texts(&mut self, language: &str, registry: &Value, ids: &BTreeSet<String>) -> Result<()> {
        let domains: BTreeSet<&str> = ids.iter().map(|id| domain(id)).collect();
        self.known.extend(domains.iter().map(ToString::to_string));
        let entries = registry["entities"].as_array().into_iter().flatten();
        let platforms: BTreeSet<&str> = entries
            .filter(|e| e["ei"].as_str().is_some_and(|id| ids.contains(id)))
            .filter_map(|e| e["pl"].as_str())
            .collect();
        for (category, integrations) in [("entity_component", domains), ("entity", platforms)] {
            if integrations.is_empty() {
                continue;
            }
            let texts = json!({
                "type": "frontend/get_translations", "language": language, "category": category, "integration": integrations,
            });
            self.request(texts, Pending::Translations).await?;
            let icons = json!({"type": "frontend/get_icons", "category": category, "integration": integrations});
            let pending = if category == "entity" { Pending::EntityIcons } else { Pending::ComponentIcons };
            self.request(icons, pending).await?;
        }
        Ok(())
    }

    async fn request_energy(&mut self, requests: Requests) -> Result<()> {
        for (message, ticket) in requests {
            self.request(message, Pending::Energy(ticket)).await?;
        }
        Ok(())
    }

    async fn list_dashboards(&mut self) -> Result<()> {
        self.request(json!({"type": "lovelace/dashboards/list"}), Pending::DashboardList).await?;
        Ok(())
    }

    /// Asks for everything that is needed to generate a dashboard.
    async fn make_dashboard(&mut self, config: Value, path: Option<String>, instead: bool) -> Result<()> {
        self.making = Some(Making { config, path, instead, answers: HashMap::new() });
        for (name, request) in generate::requests(&self.language) {
            self.request(request, Pending::Part(name)).await?;
        }
        Ok(())
    }

    async fn watch_home(&mut self) -> Result<()> {
        if self.home_events.is_empty() {
            for event in generate::EVENTS {
                let id = self.request(json!({"type": "subscribe_events", "event_type": event}), Pending::Ignore).await?;
                self.home_events.push(id);
            }
        }
        Ok(())
    }

    async fn load_dashboard(&mut self, path: Option<String>) -> Result<()> {
        // Answers for the last one no longer count.
        self.making = None;
        self.pending.retain(|_, p| !matches!(p, Pending::Part(_)));
        if let Some(page) = path.as_deref().filter(|p| generate::PAGES.contains(p)) {
            return self.make_dashboard(generate::page(page), path.clone(), false).await;
        }
        self.request(
            json!({"type": "lovelace/config", "url_path": path, "force": false}),
            Pending::Dashboard(path),
        )
        .await?;
        Ok(())
    }
}

/// A dashboard that is being generated.
struct Making {
    config: Value,
    path: Option<String>,
    /// Whether it stands for one that is not saved.
    instead: bool,
    answers: HashMap<&'static str, Value>,
}

/// What is known about the areas of a dashboard until the last answer arrives.
struct Rooms {
    needed: HashMap<String, BTreeSet<&'static str>>,
    targets: Vec<Value>,
    areas: Option<Value>,
    devices: Option<Value>,
    entities: Option<(Value, BTreeSet<String>)>,
    summaries: BTreeSet<Summary>,
    states: Option<Vec<summaries::Known>>,
}

/// Loads images without holding up the connection.
struct Images {
    base: String,
    done: UnboundedSender<Event>,
    /// Streams go on when they are asked again. For other images, this is closed.
    open: HashMap<String, (String, UnboundedSender<Request>)>,
}

impl Images {
    fn fetch(&mut self, source: &str, request: Request) {
        let address = match pictures::address(&self.base, source) {
            Ok(address) => address,
            Err(error) => {
                let _ = self.done.send(Event::Image(request, Err(error.to_string())));
                return;
            }
        };
        self.open.retain(|_, (_, more)| !more.is_closed());
        let request = match self.open.get(&request.key).filter(|(known, _)| *known == address) {
            Some((_, more)) => match more.send(request) {
                Ok(()) => return,
                Err(unsent) => unsent.0,
            },
            None => request,
        };
        let (more, next) = unbounded_channel();
        self.open.insert(request.key.clone(), (address.clone(), more));
        let done = self.done.clone();
        tokio::task::spawn_blocking(move || {
            streams::load(&address, request, next, |request, result| {
                let _ = done.send(Event::Image(request, result.map_err(|e| e.to_string())));
            });
        });
    }
}

async fn session(
    options: &mut Options,
    emit: &impl Fn(Event),
    commands: &mut UnboundedReceiver<Command>,
) -> Result<(), End> {
    let url = websocket_url(&options.url)?;
    let (stream, _) = timeout(STEP_TIMEOUT, connect(url.as_str()))
        .await
        .context("connection timed out")??;
    let mut socket = Socket {
        stream,
        last_id: 0,
        pending: HashMap::new(),
        user: Value::Null,
        locale: Locale::new(&options.language),
        admin: false,
        asked_people: false,
        known: BTreeSet::new(),
        language: options.language.clone(),
        making: None,
        home_events: vec![],
    };

    if socket.receive_json().await?["type"] != "auth_required" {
        return Err(anyhow!("the server is not Home Assistant").into());
    }
    socket
        .send(&json!({"type": "auth", "access_token": options.token}))
        .await?;
    let answer = socket.receive_json().await?;
    match answer["type"].as_str() {
        Some("auth_ok") => {}
        Some("auth_invalid") => {
            let message = answer["message"].as_str().unwrap_or("invalid token");
            return Err(End::Auth(message.to_string()));
        }
        _ => return Err(anyhow!("unexpected answer to the login").into()),
    }
    emit(Event::Connected);

    let id = socket.request(json!({"type": "auth/current_user"}), Pending::Ignore).await?;
    loop {
        let answer = socket.receive_json().await?;
        if answer["id"] == id {
            socket.user = answer["result"]["name"].clone();
            socket.admin = answer["result"]["is_admin"] == true;
            emit(Event::User(answer["result"]["id"].as_str().map(str::to_string), socket.admin));
            break;
        }
    }
    socket.pending.remove(&id);

    socket.request(json!({"type": "get_config"}), Pending::Config).await?;
    let profile = socket.request(json!({"type": "frontend/subscribe_user_data", "key": "language"}), Pending::Profiles).await?;
    let updates = socket
        .request(
            json!({"type": "subscribe_events", "event_type": "lovelace_updated"}),
            Pending::Ignore,
        )
        .await?;
    socket.load_dashboard(options.dashboard.clone()).await?;

    let mut subscriptions: Vec<u64> = vec![];
    let mut rooms: Option<Rooms> = None;
    let mut links = Wanted::default();
    let mut places = Places::default();
    // Whether a card has to find a to-do list by itself.
    let mut finds_lists = false;
    let (done, mut loaded) = unbounded_channel();
    let mut images = Images { base: options.url.clone(), done, open: HashMap::new() };
    let mut feeds: HashMap<u64, Feed> = HashMap::new();
    // Weather services may start later than Home Assistant itself.
    let mut retry: Vec<Feed> = Vec::new();
    // Statistics with the time when they are loaded again.
    let mut periodic: Vec<(Feed, Instant)> = Vec::new();
    // What the open view has asked for beside the feeds of the dashboard.
    let mut extra: Vec<Feed> = Vec::new();
    let mut energy = Loader::default();
    // Meters and devices whose states have been asked for.
    let mut metered: BTreeSet<String> = BTreeSet::new();
    // The same for the sensors of plants.
    let mut planted: BTreeSet<String> = BTreeSet::new();
    // While no dashboard can be shown, the list of the others is kept current.
    let mut choosing = false;
    let mut found: Vec<Value> = Vec::new();
    // The dashboard that was generated, and when it is time to do that again.
    let mut made: Option<(Option<String>, Value)> = None;
    let mut again: Option<Instant> = None;
    let mut last_message = Instant::now();
    let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
    loop {
        tokio::select! {
            message = socket.receive() => {
                let message = message?;
                last_message = Instant::now();
                let Some(message) = message else { continue };
                let id = message["id"].as_u64().unwrap_or(0);
                if message["type"] == "event" {
                    if subscriptions.contains(&id) {
                        let more: BTreeSet<String> =
                            plant_card::sensors(&message["event"]).into_iter().filter(|id| planted.insert(id.clone())).collect();
                        emit(Event::States(message["event"].clone()));
                        if !more.is_empty() {
                            let states = json!({"type": "subscribe_entities", "entity_ids": &more});
                            subscriptions.push(socket.request(states, Pending::Subscribe).await?);
                            let entries = json!({"type": "config/entity_registry/get_entries", "entity_ids": &more});
                            socket.request(entries, Pending::Entries(more)).await?;
                        }
                        for (entity, there) in timer_list::changed(&message["event"]) {
                            let feed = Feed::Timers { entity };
                            let known = feeds.iter().find(|(_, f)| **f == feed).map(|(id, _)| *id);
                            if let (false, Some(id)) = (there, known) {
                                // Home Assistant has already forgotten it.
                                feeds.remove(&id);
                                retry.push(feed);
                            } else if there && retry.contains(&feed) {
                                retry.retain(|f| *f != feed);
                                feeds.insert(socket.subscribe_feed(feed.clone()).await?, feed);
                            }
                        }
                    } else if let Some(Feed::Repairs) = feeds.get(&id) {
                        socket.ask_for_repairs().await?;
                    } else if let Some(feed) = feeds.get(&id) {
                        emit(Event::Feed(feed.clone(), message["event"].clone()));
                    } else if id == profile {
                        let moved = socket.set_profile(&message["event"]["value"], &mut periodic, emit);
                        if moved && !(feeds.is_empty() && extra.is_empty()) {
                            // Days begin at another time, so everything is loaded again.
                            return Err(anyhow!("the time zone has changed").into());
                        }
                    } else if socket.home_events.contains(&id) {
                        // Many changes can come at once, above all when Home Assistant starts.
                        if made.is_some() {
                            again = Some(Instant::now() + SETTLED);
                        }
                    } else if id == updates && choosing {
                        socket.load_dashboard(options.dashboard.clone()).await?;
                    } else if id == updates
                        && message["event"]["data"]["url_path"].as_str() == options.dashboard.as_deref()
                    {
                        socket.load_dashboard(options.dashboard.clone()).await?;
                    }
                    continue;
                }
                if message["type"] != "result" {
                    continue;
                }
                let result = if message["success"] == true {
                    Ok(message["result"].clone())
                } else {
                    Err(message["error"].clone())
                };
                let mut pending = socket.pending.remove(&id);
                let mut result = result;
                let mut instead = false;
                if let Some(Pending::Part(name)) = pending {
                    let Some(making) = socket.making.as_mut() else { continue };
                    // What Home Assistant does not have, or not for this user, stays empty.
                    making.answers.insert(name, result.unwrap_or(Value::Null));
                    if socket.pending.values().any(|p| matches!(p, Pending::Part(_))) {
                        continue;
                    }
                    let Some(making) = socket.making.take() else { continue };
                    let old = !making.answers["panels"]["home"].is_object();
                    let home = Home::new(making.answers, &options.language);
                    // Before there was a page for the home, the default was the one with all entities.
                    let config = if making.instead && old { json!({"strategy": {"type": "original-states"}}) } else { making.config };
                    let config = home.expand(config);
                    socket.watch_home().await?;
                    if made.as_ref() == Some(&(making.path.clone(), config.clone())) {
                        // It was only generated again after a change that does not matter.
                        if making.instead {
                            socket.list_dashboards().await?;
                        }
                        continue;
                    }
                    made = Some((making.path.clone(), config.clone()));
                    instead = making.instead;
                    pending = Some(Pending::Dashboard(making.path));
                    result = Ok(config);
                } else if let Some(Pending::Dashboard(path)) = &pending
                    && *path == options.dashboard
                {
                    let missing = path.is_none() && result.as_ref().is_err_and(|error| error["code"] == "config_not_found");
                    let config = if missing { generate::page("home") } else { result.as_ref().map(Value::clone).unwrap_or_default() };
                    if generate::needed(&config) {
                        socket.make_dashboard(config, path.clone(), missing).await?;
                        continue;
                    }
                    made = None;
                }
                match (pending, result) {
                    (Some(Pending::Config), Ok(r)) => {
                        energy.metric = r["unit_system"]["length"] == "km";
                        crate::zones::set_server(r["time_zone"].as_str().unwrap_or(""));
                        emit(Event::Config(r));
                    }
                    (Some(Pending::Profiles), Err(_)) => {
                        socket.request(json!({"type": "frontend/get_user_data", "key": "language"}), Pending::Profile).await?;
                    }
                    (Some(Pending::Profile), Ok(r)) => _ = socket.set_profile(&r["value"], &mut periodic, emit),
                    // Areas come from three registries, and also decide which states are needed.
                    (Some(Pending::Registry(mut ids)), Ok(r)) if rooms.is_some() => {
                        if finds_lists {
                            find_lists(&r, &mut ids, &mut socket, &mut subscriptions).await?;
                        }
                        rooms.iter_mut().for_each(|w| w.entities = Some((r.clone(), ids.clone())));
                        finish_rooms(&mut rooms, &links, &places, &mut socket, &mut subscriptions, &options.language, emit).await?;
                    }
                    (Some(Pending::States), r) => {
                        let states = summaries::known(&r.unwrap_or(Value::Null));
                        rooms.iter_mut().for_each(|w| w.states = Some(states.clone()));
                        finish_rooms(&mut rooms, &links, &places, &mut socket, &mut subscriptions, &options.language, emit).await?;
                    }
                    (Some(Pending::Repairs), Ok(r)) if feeds.values().any(|f| *f == Feed::Repairs) => {
                        emit(Event::Feed(Feed::Repairs, json!({"count": summaries::problems(&r)})));
                    }
                    // Without the right to see them, the areas stay empty.
                    (Some(Pending::Areas), r) => {
                        let r = r.unwrap_or(Value::Null);
                        rooms.iter_mut().for_each(|w| w.areas = Some(r.clone()));
                        finish_rooms(&mut rooms, &links, &places, &mut socket, &mut subscriptions, &options.language, emit).await?;
                    }
                    (Some(Pending::Devices), r) => {
                        let r = r.unwrap_or(Value::Null);
                        rooms.iter_mut().for_each(|w| w.devices = Some(r.clone()));
                        finish_rooms(&mut rooms, &links, &places, &mut socket, &mut subscriptions, &options.language, emit).await?;
                    }
                    (Some(Pending::Registry(mut ids)), Ok(r)) => {
                        if finds_lists {
                            find_lists(&r, &mut ids, &mut socket, &mut subscriptions).await?;
                        }
                        find_places(&places, &r, &Value::Null, &ids, &mut socket, &mut subscriptions, emit).await?;
                        socket.load_texts(&options.language, &r, &ids).await?;
                        emit(Event::Registry(r, ids));
                    }
                    (Some(Pending::Entries(ids)), Ok(r)) => {
                        let entries = for_display(&r);
                        socket.load_texts(&options.language, &entries, &ids).await?;
                        emit(Event::Registry(entries, ids));
                    }
                    (Some(Pending::Panels), r) => {
                        let (found, dashboards) = links.panels(&r.unwrap_or_default(), &options.language);
                        emit(Event::Links(found));
                        for name in dashboards {
                            let path = (name != "lovelace").then_some(&name);
                            let request = json!({"type": "lovelace/config", "url_path": path, "force": false});
                            socket.request(request, Pending::Views(name)).await?;
                        }
                    }
                    (Some(Pending::Views(name)), Ok(r)) => emit(Event::Links(links.views(&name, &r))),
                    (Some(Pending::ActionNames), Ok(r)) => emit(Event::Links(links.service_names(&r))),
                    (Some(Pending::ActionIcons), Ok(r)) => emit(Event::Links(links.service_icons(&r))),
                    (Some(Pending::Options), Ok(r)) => emit(Event::Options(r)),
                    (Some(Pending::Translations), Ok(r)) => emit(Event::Translations(r)),
                    (Some(Pending::ComponentIcons), Ok(r)) => emit(Event::ComponentIcons(r["resources"].clone())),
                    (Some(Pending::EntityIcons), Ok(r)) => emit(Event::EntityIcons(r["resources"].clone())),
                    // An answer for a dashboard that is no longer open is dropped.
                    (Some(Pending::Dashboard(path)), Ok(mut config)) if path == options.dashboard => {
                        if config.get("strategy").is_some() {
                            choosing = true;
                            emit(Event::DashboardError { url_path: path, reason: None });
                            socket.list_dashboards().await?;
                            continue;
                        }
                        choosing = false;
                        crate::button_templates::expand(&mut config);
                        let ids = entity_ids(&config);
                        let wanted = feeds_of(&config);
                        let with_options = entities_with_options(&config);
                        let needed = areas::needed(&config);
                        let targets = targets::wanted(&config);
                        let summed = summaries::wanted(&config);
                        links = links::wanted(&config);
                        places = Places::of(&config);
                        finds_lists = needs_lists(&config);
                        let mut known = links.take_views(options.dashboard.as_deref().unwrap_or("lovelace"), &config);
                        known.extend(links.fixed(&options.language));
                        emit(Event::Dashboard { url_path: path, config });
                        if instead {
                            // There may be others that somebody has made.
                            choosing = true;
                            socket.list_dashboards().await?;
                        }
                        for old in std::mem::take(&mut subscriptions) {
                            socket.request(json!({"type": "unsubscribe_events", "subscription": old}), Pending::Ignore).await?;
                        }
                        for (old, _) in feeds.drain() {
                            socket.request(json!({"type": "unsubscribe_events", "subscription": old}), Pending::Ignore).await?;
                        }
                        retry.clear();
                        periodic.clear();
                        extra.clear();
                        energy.retain(|_| false);
                        metered.clear();
                        planted.clear();
                        emit(Event::StatesReset);
                        emit(Event::Links(known));
                        // Without IDs, Home Assistant would send every entity.
                        if !ids.is_empty() {
                            subscriptions.push(
                                socket.request(json!({"type": "subscribe_entities", "entity_ids": &ids}), Pending::Subscribe).await?,
                            );
                        }
                        // Answers for the areas of the last dashboard no longer count.
                        socket.pending.retain(|_, p| !matches!(p, Pending::Registry(_) | Pending::Entries(_) | Pending::Areas | Pending::Devices | Pending::States | Pending::Panels | Pending::Views(_)));
                        rooms = (!needed.is_empty() || !targets.is_empty() || links.needs_rooms() || places.needs_areas() || !summed.is_empty()).then_some(Rooms {
                            needed,
                            targets,
                            areas: None,
                            devices: None,
                            entities: None,
                            states: summaries::needs_states(&summed).then_some(None).unwrap_or(Some(vec![])),
                            summaries: summed,
                        });
                        if rooms.as_ref().is_some_and(|r| r.states.is_none()) {
                            socket.request(json!({"type": "get_states"}), Pending::States).await?;
                        }
                        if rooms.is_some() {
                            socket.request(json!({"type": "config/area_registry/list"}), Pending::Areas).await?;
                            socket.request(json!({"type": "config/device_registry/list"}), Pending::Devices).await?;
                        }
                        if links.needs_panels() {
                            socket.request(json!({"type": "get_panels"}), Pending::Panels).await?;
                        }
                        let domains = links.domains();
                        if !domains.is_empty() {
                            let texts = json!({
                                "type": "frontend/get_translations", "language": options.language, "category": "services", "integration": domains,
                            });
                            socket.request(texts, Pending::ActionNames).await?;
                            // One integration that does not exist would spoil the answer for all.
                            for domain in domains {
                                let icons = json!({"type": "frontend/get_icons", "category": "services", "integration": domain});
                                socket.request(icons, Pending::ActionIcons).await?;
                            }
                        }
                        socket
                            .request(json!({"type": "config/entity_registry/list_for_display"}), Pending::Registry(ids))
                            .await?;
                        if !with_options.is_empty() {
                            socket
                                .request(json!({"type": "config/entity_registry/get_entries", "entity_ids": with_options}), Pending::Options)
                                .await?;
                        }
                        let allowed = |feed: &Feed| socket.admin || !matches!(feed, Feed::Repairs | Feed::Discovered);
                        for feed in wanted.into_iter().filter(allowed).collect::<Vec<_>>() {
                            if let Some(after) = refresh_after(&feed) {
                                periodic.push((feed.clone(), Instant::now() + after));
                                socket.request_statistics_info(feed).await?;
                                continue;
                            }
                            feeds.insert(socket.subscribe_feed(feed.clone()).await?, feed);
                        }
                    }
                    (Some(Pending::Dashboard(path)), Err(error)) if path == options.dashboard => {
                        choosing = true;
                        let missing = error["code"] == "config_not_found";
                        let reason = (!missing).then(|| error_text(&error));
                        emit(Event::DashboardError { url_path: path, reason });
                        socket.list_dashboards().await?;
                    }
                    (Some(Pending::DashboardList), result) => {
                        let mut list = result.ok().and_then(|r| r.as_array().cloned()).unwrap_or_default();
                        // The default dashboard is only listed in some setups.
                        if !list.iter().any(|d| d["url_path"] == "lovelace") {
                            list.insert(0, json!({"url_path": "lovelace"}));
                        }
                        // Answers to an older list no longer count.
                        socket.pending.retain(|_, p| !matches!(p, Pending::Probe(_)));
                        found.clear();
                        for dashboard in list {
                            let path = dashboard["url_path"].as_str().filter(|p| *p != "lovelace");
                            let request = json!({"type": "lovelace/config", "url_path": path, "force": false});
                            socket.request(request, Pending::Probe(dashboard)).await?;
                        }
                    }
                    (Some(Pending::Probe(dashboard)), result) => {
                        if result.is_ok_and(|config| generate::can(&config)) {
                            found.push(dashboard);
                        }
                        if !socket.pending.values().any(|p| matches!(p, Pending::Probe(_))) {
                            emit(Event::Dashboards(std::mem::take(&mut found)));
                        }
                    }
                    (Some(Pending::Subscribe), Err(error)) => {
                        return Err(anyhow!("cannot subscribe to entities: {}", error_text(&error)).into());
                    }
                    // These are answered once.
                    (Some(Pending::Feed(feed)), result) if answered_once(&feed) && feeds.contains_key(&id) => {
                        let result = needed_part(&feed, result.unwrap_or(Value::Null));
                        emit(Event::Feed(feed, result));
                    }
                    (Some(Pending::Feed(feed)), Err(error)) => {
                        // Only if this is not left over from an earlier dashboard.
                        if feeds.remove(&id).is_some() {
                            let waits = matches!(feed, Feed::Timers { .. }) && error["code"] != "unknown_command";
                            if waits || error["code"] == "invalid_entity_id" {
                                retry.push(feed.clone());
                            }
                            // An empty result ends the loading message.
                            emit(Event::Feed(feed, Value::Null));
                        }
                    }
                    (Some(Pending::StatisticsInfo(feed)), result) if periodic.iter().any(|p| p.0 == feed) => {
                        // Without the information, only names and units are missing.
                        socket.request_statistics(feed, result.unwrap_or(Value::Null)).await?;
                    }
                    (Some(Pending::Statistics(feed, mut event)), result) => {
                        if let Some(entry) = periodic.iter_mut().find(|p| p.0 == feed) {
                            match result {
                                Ok(statistics) => event["statistics"] = statistics,
                                // The recorder may start later than Home Assistant itself.
                                Err(error) => {
                                    event["error"] = error_text(&error).into();
                                    entry.1 = entry.1.min(Instant::now() + Duration::from_secs(60));
                                }
                            }
                            emit(Event::Feed(feed, event));
                        }
                    }
                    (Some(Pending::Energy(ticket)), result) => {
                        let reply = energy.answer(ticket, result, Instant::now());
                        let more: Vec<String> = reply.entities.into_iter().filter(|id| metered.insert(id.clone())).collect();
                        if !more.is_empty() {
                            let message = json!({"type": "subscribe_entities", "entity_ids": more});
                            subscriptions.push(socket.request(message, Pending::Subscribe).await?);
                        }
                        socket.request_energy(reply.requests).await?;
                        if let Some((feed, event)) = reply.event {
                            emit(Event::Feed(feed, event));
                        }
                    }
                    (Some(Pending::People), Ok(list)) => emit(Event::People(people(&list))),
                    (Some(Pending::Media(request)), Ok(media)) => {
                        images.fetch(media["url"].as_str().unwrap_or(""), request);
                    }
                    (Some(Pending::Brand(request)), Ok(answer)) => {
                        let mark = if request.source.contains('?') { '&' } else { '?' };
                        let source = format!("{}{mark}token={}", request.source, answer["token"].as_str().unwrap_or(""));
                        images.fetch(&source, request);
                    }
                    (Some(Pending::Signed(request)), Ok(answer)) => {
                        images.fetch(answer["path"].as_str().unwrap_or(""), request);
                    }
                    (Some(Pending::Ask(ticket)), result) => {
                        let text = |error: Value| (error["code"].as_str().unwrap_or("").to_string(), error_text(&error));
                        emit(Event::Answer { ticket, result: result.map_err(text) });
                    }
                    (Some(Pending::Media(request) | Pending::Brand(request) | Pending::Signed(request)), Err(error)) => {
                        emit(Event::Image(request, Err(error_text(&error))));
                    }
                    (Some(Pending::Change(moves)), result) => {
                        emit(Event::Change { moves, result: result.map(|_| ()).map_err(|e| error_text(&e)) });
                    }
                    (Some(Pending::Service), Err(error)) => emit(Event::CallFailed(error_text(&error))),
                    _ => {}
                }
            }
            Some(event) = loaded.recv() => emit(event),
            command = commands.recv() => match command {
                None => return Err(End::Closed),
                Some(Command::LoadImage(request)) => {
                    if request.source.starts_with("media-source://") {
                        let message = json!({"type": "media_source/resolve_media", "media_content_id": request.source});
                        socket.request(message, Pending::Media(request)).await?;
                    } else if let Some(path) = request.source.strip_prefix(pictures::SIGNED) {
                        let message = json!({"type": "auth/sign_path", "path": path});
                        socket.request(message, Pending::Signed(request)).await?;
                    } else if request.source.starts_with(pictures::BRANDS) {
                        socket.request(json!({"type": "brands/access_token"}), Pending::Brand(request)).await?;
                    } else {
                        let source = request.source.clone();
                        images.fetch(&source, request);
                    }
                }
                Some(Command::Ask { message, ticket }) => _ = socket.request(message, Pending::Ask(ticket)).await?,
                Some(Command::Feeds(wanted)) => {
                    let old = |feed: &Feed| extra.contains(feed) && !wanted.contains(feed);
                    periodic.retain(|(feed, _)| !old(feed));
                    energy.retain(|feed| wanted.contains(feed));
                    retry.retain(|feed| !old(feed));
                    let gone: Vec<u64> = feeds.iter().filter(|(_, feed)| old(feed)).map(|(id, _)| *id).collect();
                    for id in gone {
                        feeds.remove(&id);
                        socket.request(json!({"type": "unsubscribe_events", "subscription": id}), Pending::Ignore).await?;
                    }
                    for feed in &wanted {
                        if matches!(feed, Feed::Energy { .. } | Feed::Power { .. }) {
                            socket.request_energy(energy.want(feed)).await?;
                        } else if let Some(after) = refresh_after(feed) {
                            if !periodic.iter().any(|(f, _)| f == feed) {
                                periodic.push((feed.clone(), Instant::now() + after));
                                socket.request_statistics_info(feed.clone()).await?;
                            }
                        } else if !retry.contains(feed) && !feeds.values().any(|f| f == feed) {
                            feeds.insert(socket.subscribe_feed(feed.clone()).await?, feed.clone());
                        }
                    }
                    extra = wanted;
                }
                Some(Command::OpenDashboard(path)) => {
                    (made, again) = (None, None);
                    options.dashboard = path.clone();
                    socket.load_dashboard(path).await?;
                }
                Some(Command::Change { message, moves }) => {
                    socket.request(message, Pending::Change(moves)).await?;
                }
                Some(Command::CallService { domain, service, data, target }) => {
                    let mut message = json!({
                        "type": "call_service", "domain": domain, "service": service, "service_data": data,
                    });
                    if let Some(target) = target {
                        message["target"] = target;
                    }
                    socket.request(message, Pending::Service).await?;
                }
            },
            _ = ping.tick() => {
                if last_message.elapsed() > SILENCE_LIMIT {
                    return Err(anyhow!("Home Assistant stopped answering").into());
                }
                socket.request(json!({"type": "ping"}), Pending::Ignore).await?;
                for (feed, due) in &mut periodic {
                    if *due <= Instant::now()
                        && let Some(after) = refresh_after(feed)
                    {
                        *due = Instant::now() + after;
                        socket.request_statistics_info(feed.clone()).await?;
                    }
                }
                socket.request_energy(energy.refresh(Instant::now())).await?;
                if again.take_if(|due| *due <= Instant::now()).is_some() {
                    socket.load_dashboard(options.dashboard.clone()).await?;
                }
                for feed in std::mem::take(&mut retry) {
                    feeds.insert(socket.subscribe_feed(feed.clone()).await?, feed);
                }
            }
        }
    }
}

/// Once all registries are there, shows the areas and subscribes to their entities.
async fn finish_rooms(
    rooms: &mut Option<Rooms>,
    links: &Wanted,
    places: &Places,
    socket: &mut Socket,
    subscriptions: &mut Vec<u64>,
    language: &str,
    emit: &impl Fn(Event),
) -> Result<()> {
    let Some(Rooms { needed, targets, areas: Some(list), devices: Some(devices), entities: Some(_), summaries, states: Some(states) }) = rooms.as_ref() else {
        return Ok(());
    };
    let Some((registry, mut ids)) = rooms.as_ref().and_then(|r| r.entities.clone()) else { return Ok(()) };
    let areas = areas::build(needed, list, devices, &registry);
    let targets = targets::resolve(targets, list, devices, &registry);
    emit(Event::Links(links.rooms(list, devices, &registry)));
    find_places(places, &registry, list, &ids, socket, subscriptions, emit).await?;
    if !summaries.is_empty() {
        let found = Summaries::find(summaries, states, &registry, list);
        // They are only counted, so they need no names and icons.
        let more: Vec<String> = found.entities().into_iter().filter(|id| !ids.contains(id)).collect();
        if !more.is_empty() {
            subscriptions.push(socket.request(json!({"type": "subscribe_entities", "entity_ids": more}), Pending::Subscribe).await?);
        }
        emit(Event::Summaries(found));
    }
    *rooms = None;
    let mut more = areas::entities(&areas);
    more.extend(targets.targets.values().flat_map(|t| t.entities.iter().cloned()));
    more.retain(|id| !ids.contains(id));
    emit(Event::Areas(areas));
    if !targets.targets.is_empty() {
        emit(Event::Targets(targets));
    }
    if !more.is_empty() {
        let message = json!({"type": "subscribe_entities", "entity_ids": &more});
        subscriptions.push(socket.request(message, Pending::Subscribe).await?);
        ids.extend(more);
    }
    socket.load_texts(language, &registry, &ids).await?;
    emit(Event::Registry(registry, ids));
    Ok(())
}

/// Looks up what location conditions need. The persons and zones are not part of
/// the dashboard, so they do not count as its entities.
async fn find_places(
    places: &Places,
    registry: &Value,
    areas: &Value,
    known: &BTreeSet<String>,
    socket: &mut Socket,
    subscriptions: &mut Vec<u64>,
    emit: &impl Fn(Event),
) -> Result<()> {
    let more: Vec<String> = places.entities(registry).difference(known).cloned().collect();
    if !more.is_empty() {
        subscriptions.push(socket.request(json!({"type": "subscribe_entities", "entity_ids": more}), Pending::Subscribe).await?);
    }
    emit(Event::Zones(places.zones(registry, areas)));
    Ok(())
}

/// Full entries of the registry in the short form of the list of all entities.
fn for_display(entries: &Value) -> Value {
    let short = |(id, entry): (&String, &Value)| {
        let sensor = &entry["options"]["sensor"];
        let precision = sensor["display_precision"].as_u64().or_else(|| sensor["suggested_display_precision"].as_u64());
        json!({"ei": id, "ic": entry["icon"], "pl": entry["platform"], "tk": entry["translation_key"], "dp": precision})
    };
    let all = entries.as_object().into_iter().flatten().filter(|(_, entry)| entry.is_object());
    json!({"entities": all.map(short).collect::<Vec<_>>()})
}

fn needs_lists(config: &Value) -> bool {
    todo_card::finds_list(config)
        || match config {
            Value::Array(items) => items.iter().any(needs_lists),
            Value::Object(map) => map.values().any(needs_lists),
            _ => false,
        }
}

/// Adds all to-do lists to the entities of the dashboard.
async fn find_lists(registry: &Value, ids: &mut BTreeSet<String>, socket: &mut Socket, subscriptions: &mut Vec<u64>) -> Result<()> {
    let all = registry["entities"].as_array().into_iter().flatten().filter_map(|e| e["ei"].as_str());
    let more: Vec<String> = all.filter(|id| id.starts_with("todo.") && !ids.contains(*id)).map(str::to_string).collect();
    if !more.is_empty() {
        subscriptions.push(socket.request(json!({"type": "subscribe_entities", "entity_ids": &more}), Pending::Subscribe).await?);
        ids.extend(more);
    }
    Ok(())
}

/// Names of users, from a list of persons or of users.
fn people(list: &Value) -> Vec<(String, String)> {
    let named = |entry: &Value, id: &str| Some((entry[id].as_str()?.to_string(), entry["name"].as_str()?.to_string()));
    let persons = ["storage", "config"].iter().flat_map(|part| list[part].as_array().into_iter().flatten()).filter_map(|p| named(p, "user_id"));
    persons.chain(list.as_array().into_iter().flatten().filter_map(|u| named(u, "id"))).collect()
}

fn error_text(error: &Value) -> String {
    error["message"].as_str().unwrap_or("unknown error").to_string()
}

/// Whether a feed is a question instead of a subscription.
fn answered_once(feed: &Feed) -> bool {
    matches!(feed, Feed::ReleaseNotes { .. } | Feed::BackupSettings | Feed::Entry { .. } | Feed::Scripts | Feed::Candidates { .. } | Feed::Source(_) | Feed::Forms | Feed::Reach { .. })
}

/// Some answers are about the whole system, so the rest is dropped at once.
fn needed_part(feed: &Feed, mut answer: Value) -> Value {
    match feed {
        Feed::Scripts => answer["script"].take(),
        Feed::Forms => script_choices::forms(&answer["script"]),
        Feed::Source(registry) => registry.needed(answer),
        Feed::Reach { .. } => answer["referenced_entities"].take(),
        Feed::Candidates { domains } if !domains.is_empty() => {
            if let Some(states) = answer.as_array_mut() {
                states.retain(|s| s["entity_id"].as_str().is_some_and(|id| domains.iter().any(|d| d == domain(id))));
            }
            answer
        }
        _ => answer,
    }
}

/// Entities whose features need more than their state.
fn entities_with_options(config: &Value) -> BTreeSet<String> {
    fn walk(value: &Value, out: &mut BTreeSet<String>) {
        if let Some(entity) = value["entity"].as_str()
            && features::list(value).iter().any(|f| f["type"].as_str().is_some_and(features::needs_options))
        {
            out.insert(entity.to_string());
        }
        match value["type"].as_str() {
            // The default code, and the colours.
            Some("alarm-panel") => out.extend(value["entity"].as_str().map(str::to_string)),
            Some("calendar") => out.extend(calendar::entities(value).map(str::to_string)),
            _ => {}
        }
        match value {
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(config, &mut out);
    out
}

/// When statistics are loaded again. Other feeds are kept current by themselves.
fn refresh_after(feed: &Feed) -> Option<Duration> {
    match feed {
        Feed::Statistics { period, .. } if period != "5minute" => Some(Duration::from_secs(3600)),
        Feed::Statistics { .. } | Feed::Statistic { .. } => Some(Duration::from_secs(300)),
        _ => None,
    }
}

/// Forecasts, histories, statistics and conditions that the cards of a dashboard need.
pub fn feeds_of(config: &Value) -> Vec<Feed> {
    fn walk(value: &Value, out: &mut Vec<Feed>) {
        if let Some(entity) = value["entity"].as_str() {
            for feature in features::list(value).iter().filter(|f| f["type"] == "trend-graph") {
                let feed = Footer::trend(entity, feature).feed();
                if !out.contains(&feed) {
                    out.push(feed);
                }
            }
        }
        let name = value["type"].as_str();
        let own = name.and_then(card::find).map(|c| c.feeds(value)).unwrap_or_default();
        for feed in own.into_iter().chain(condition::feeds(value)) {
            if !out.contains(&feed) {
                out.push(feed);
            }
        }
        let feed = match name {
            Some("history-graph") => Some(history::feed(value)),
            // Only the open view knows which period is selected.
            Some("statistics-graph" | "statistic") if statistic_card::follows_energy(value) => Footer::of(value).map(|f| f.feed()),
            Some("statistics-graph") => Some(statistics::feed(value)),
            Some("markdown") => markdown::feed(value),
            Some("statistic") => {
                out.extend(Footer::of(value).map(|f| f.feed()).filter(|f| !out.contains(f)));
                statistic_card::feed(value)
            }
            _ => Footer::of(value).map(|f| f.feed()),
        };
        if let Some(feed) = feed.filter(|f| !matches!(f, Feed::History { entities: ids, .. } | Feed::Statistics { ids, .. } if ids.is_empty()))
            && !out.contains(&feed)
        {
            out.push(feed);
        }
        match value {
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(config, &mut out);
    out
}

/// Every entity a dashboard mentions, wherever the card configuration has it.
pub fn entity_ids(config: &Value) -> BTreeSet<String> {
    fn walk(value: &Value, out: &mut BTreeSet<String>) {
        match value {
            Value::String(text) => {
                let id = text.strip_prefix(background::IMAGE_SOURCE).unwrap_or(text);
                if is_entity_id(id) {
                    out.insert(id.to_string());
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => {
                out.extend(value["type"].as_str().and_then(card::find).map(|c| c.entities(value)).unwrap_or_default());
                map.iter()
                    .filter(|(key, _)| !matches!(key.as_str(), "perform_action" | "service"))
                    .for_each(|(_, v)| walk(v, out));
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(config, &mut out);
    out
}

pub(crate) fn is_entity_id(text: &str) -> bool {
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with('_')
            && !part.ends_with('_')
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    text.split_once('.').is_some_and(|(domain, object)| {
        valid(domain) && valid(object) && domain.bytes().any(|b| b.is_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_feeds_once() {
        let weather = json!({"type": "weather-forecast", "entity": "weather.a", "forecast_type": "daily"});
        let graph = json!({"type": "history-graph", "entities": ["sensor.a", {"entity": "sensor.b"}], "hours_to_show": 6});
        let config = json!({"views": [{"cards": [weather, {"type": "grid", "cards": [graph, weather]}]}]});
        assert_eq!(
            feeds_of(&config),
            [
                Feed::Forecast { entity: "weather.a".into(), kind: "daily".into() },
                Feed::History { entities: vec!["sensor.a".into(), "sensor.b".into()], hours: "6".into() },
            ]
        );
    }

    #[test]
    fn finds_what_features_need() {
        let config = json!({"cards": [
            {"type": "tile", "entity": "sensor.a", "features": [{"type": "trend-graph"}]},
            {"type": "tile", "entity": "cover.a", "features": [{"type": "cover-position-favorite"}]},
            {"type": "tile", "entity": "cover.b", "features": [{"type": "cover-position"}]},
        ]});
        assert_eq!(feeds_of(&config), [Feed::History { entities: vec!["sensor.a".into()], hours: "24".into() }]);
        assert_eq!(entities_with_options(&config).into_iter().collect::<Vec<_>>(), ["cover.a"]);
    }

    #[test]
    fn finds_entities_but_not_actions() {
        let ids = entity_ids(&json!({"cards": [
            {"type": "entities", "entities": ["light.a", {"entity": "sensor.b_2"}]},
            {"tap_action": {"perform_action": "light.turn_on", "target": {"entity_id": "light.c"}}},
            {"name": "Hello. World", "value": "12.5"},
        ]}));
        assert_eq!(
            ids.into_iter().collect::<Vec<_>>(),
            ["light.a", "light.c", "sensor.b_2"]
        );
    }
}
