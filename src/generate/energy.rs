//! The energy dashboard: an overview, electricity, gas, water, and what flows right now.

use super::{Home, empty, go_wide, items, kind, text, wide, with};
use serde_json::{Value, json};

pub(super) const VIEWS: [&str; 5] = ["energy-overview", "energy", "gas", "water", "power"];

/// The cards share the period that is selected, apart from those of what flows right now.
const KEY: &str = "energy_dashboard";
const NOW: &str = crate::energy::LIVE_KEY;

/// What is set up in the energy settings of Home Assistant.
struct Has<'a>(&'a Value);

impl<'a> Has<'a> {
    fn sources(&self, kind: &'a str) -> impl Iterator<Item = &'a Value> {
        items(&self.0["energy_sources"]).filter(move |s| s["type"] == kind)
    }

    fn any(&self, kind: &'a str) -> bool {
        self.sources(kind).next().is_some()
    }

    fn measured(&self, kind: &'a str, key: &str) -> bool {
        self.sources(kind).any(|s| text(&s[key]).is_some())
    }

    fn grid(&self) -> bool {
        self.measured("grid", "stat_energy_from") || self.exports()
    }

    fn exports(&self) -> bool {
        self.measured("grid", "stat_energy_to")
    }

    /// Any source of electricity.
    fn electricity(&self) -> bool {
        self.grid() || ["solar", "battery", "home"].into_iter().any(|kind| self.any(kind))
    }

    fn devices(&self, list: &str) -> bool {
        items(&self.0[list]).next().is_some()
    }

    /// Devices of which the current use is known.
    fn live_devices(&self, list: &str) -> bool {
        items(&self.0[list]).any(|d| text(&d["stat_rate"]).is_some())
    }

    fn power(&self) -> bool {
        ["home", "solar", "battery", "grid"].into_iter().any(|kind| self.measured(kind, "stat_rate")) || self.sources("grid").any(|s| s["power_config"].is_object())
    }

    fn anything_live(&self) -> bool {
        self.power()
            || self.measured("water", "stat_rate")
            || self.measured("gas", "stat_rate")
            || [DEVICES, WATER_DEVICES, GAS_DEVICES].into_iter().any(|list| self.live_devices(list))
    }

    /// Whether one of these kinds is there more than once.
    fn repeats(&self, kinds: &[&'a str]) -> bool {
        kinds.iter().any(|kind| self.sources(kind).nth(1).is_some())
    }

    fn nothing(&self) -> bool {
        !["energy_sources", DEVICES, WATER_DEVICES, GAS_DEVICES].into_iter().any(|list| self.devices(list))
    }

    /// Whether a card makes sense, as `<view>.<card>`. These names are also those of hidden cards.
    fn fits(&self, card: &str) -> bool {
        match card {
            "overview.energy-distribution" | "electricity.energy-distribution" => self.grid() || self.any("battery") || self.any("solar"),
            "overview.energy-sources-table" => self.devices("energy_sources"),
            "overview.power-sources-graph" | "now.power-sources-graph" => self.power(),
            "overview.energy-usage-graph" | "electricity.energy-usage-graph" => self.grid() || self.any("battery") || self.any("home"),
            "overview.energy-gas-graph" => self.any("gas") || self.devices(GAS_DEVICES),
            "overview.energy-water-graph" => self.any("water") || self.devices(WATER_DEVICES),
            "electricity.energy-grid-balance" | "electricity.energy-grid-neutrality-gauge" => self.exports(),
            "electricity.energy-solar-consumed-gauge" => self.any("solar") && self.exports(),
            "electricity.energy-self-sufficiency-gauge" => self.any("solar") && self.grid(),
            "electricity.energy-carbon-consumed-gauge" => self.grid(),
            "electricity.energy-solar-graph" => self.any("solar"),
            "electricity.energy-sources-table" => self.electricity(),
            "electricity.energy-devices-detail-graph" | "electricity.energy-devices-graph" | "electricity.energy-sankey" => self.devices(DEVICES),
            "gas.energy-gas-graph" | "gas.energy-sources-table" => self.any("gas"),
            "gas.gas-sankey" => self.devices(GAS_DEVICES),
            "water.energy-water-graph" | "water.energy-sources-table" => self.any("water"),
            "water.water-sankey" => self.devices(WATER_DEVICES),
            "now.power-sankey" => self.live_devices(DEVICES),
            "now.water-flow-sankey" => self.live_devices(WATER_DEVICES),
            "now.gas-flow-sankey" => self.live_devices(GAS_DEVICES),
            _ => false,
        }
    }
}

const DEVICES: &str = "device_consumption";
const WATER_DEVICES: &str = "device_consumption_water";
const GAS_DEVICES: &str = "device_consumption_gas";

/// All cards by their view.
const CARDS: [(&str, &[&str]); 5] = [
    (
        "overview",
        &["energy-distribution", "energy-sources-table", "power-sources-graph", "energy-usage-graph", "energy-gas-graph", "energy-water-graph"],
    ),
    (
        "electricity",
        &[
            "energy-distribution", "energy-grid-balance", "energy-grid-neutrality-gauge", "energy-solar-consumed-gauge", "energy-self-sufficiency-gauge",
            "energy-carbon-consumed-gauge", "energy-usage-graph", "energy-solar-graph", "energy-sources-table", "energy-devices-detail-graph",
            "energy-devices-graph", "energy-sankey",
        ],
    ),
    ("gas", &["energy-gas-graph", "energy-sources-table", "gas-sankey"]),
    ("water", &["energy-water-graph", "energy-sources-table", "water-sankey"]),
    ("now", &["power-sources-graph", "power-sankey", "water-flow-sankey", "gas-flow-sankey"]),
];

fn title(card: &str) -> &'static str {
    match card {
        "energy-distribution" => "energy.title.distribution",
        "energy-sources-table" => "energy.title.sources",
        "energy-usage-graph" => "energy.title.usage",
        "energy-solar-graph" => "energy.title.solar",
        "energy-gas-graph" => "energy.title.gas",
        "energy-water-graph" => "energy.title.water",
        "energy-devices-detail-graph" => "energy.title.devices_detail",
        "energy-devices-graph" => "energy.title.devices",
        "energy-sankey" => "energy.title.flow",
        "gas-sankey" => "energy.title.gas_flow",
        "water-sankey" => "energy.title.water_flow",
        "power-sources-graph" => "energy.title.power",
        "power-sankey" => "energy.title.power_now",
        "water-flow-sankey" => "energy.title.water_now",
        _ => "energy.title.gas_now",
    }
}

fn sized(card: Value, columns: u8) -> Value {
    with(card, json!({"grid_options": {"columns": columns}}))
}

/// The cards of one view that are wanted and make sense.
struct Page<'a> {
    home: &'a Home,
    has: Has<'a>,
    name: &'static str,
    key: &'a str,
    hidden: Vec<&'a str>,
}

impl Page<'_> {
    fn shows(&self, card: &str) -> bool {
        let name = format!("{}.{card}", self.name);
        self.has.fits(&name) && !self.hidden.contains(&name.as_str())
    }

    fn plain(&self, card: &str) -> Value {
        json!({"type": card, "collection_key": self.key})
    }

    fn titled(&self, card: &str, more: Value) -> Value {
        with(with(self.plain(card), json!({"title": self.home.text(title(card))})), more)
    }

    fn flow(&self, card: &str, devices: &str, sensor: &str) -> Value {
        let grouped = self.home.groups_devices(&self.has.0[devices], sensor);
        self.titled(card, json!({"group_by_floor": grouped, "group_by_area": grouped}))
    }

    fn footer(&self, combines: &[&'static str]) -> Value {
        let mut card = self.plain("energy-date-selection");
        if self.has.repeats(combines) {
            card["show_combine_sources"] = true.into();
        }
        json!({"card": card})
    }

    fn overview(&self) -> Value {
        let mut sections = vec![json!({"type": "grid", "column_span": 3, "cards": [with(self.plain("energy-compare"), json!({"grid_options": {"columns": "full"}}))]})];
        for card in CARDS[0].1.iter().filter(|card| self.shows(card)) {
            let more = match *card {
                "energy-sources-table" => json!({"show_only_totals": true}),
                "power-sources-graph" => json!({"combine_sources": true, "show_legend": false}),
                "energy-distribution" => json!({}),
                _ => json!({"combine_sources": true}),
            };
            let card = match *card {
                "energy-gas-graph" if !self.has.any("gas") => self.titled("gas-sankey", json!({})),
                "energy-water-graph" if !self.has.any("water") => self.titled("water-sankey", json!({})),
                card => self.titled(card, more),
            };
            sections.push(json!({"type": "grid", "cards": [card]}));
        }
        json!({"type": "sections", "sections": sections, "dense_section_placement": true, "max_columns": 3, "footer": self.footer(&[])})
    }

    fn electricity(&self) -> Value {
        const KINDS: [&str; 3] = ["grid", "solar", "battery"];
        let (mut side, mut sections) = (vec![], vec![]);
        // Beside the graphs, or above them on a small screen.
        let mut add = |beside: Value, above: Vec<Value>| {
            side.push(beside);
            sections.push(json!({"type": "grid", "cards": above, "visibility": [wide(false)]}));
        };
        if self.shows("energy-distribution") {
            let card = self.titled("energy-distribution", json!({}));
            add(card.clone(), vec![card]);
        }
        if self.shows("energy-grid-balance") {
            let card = self.plain("energy-grid-balance");
            add(card.clone(), vec![card]);
        }
        let gauges: Vec<Value> = CARDS[1].1.iter().filter(|card| card.ends_with("-gauge") && self.shows(card)).map(|card| self.plain(card)).collect();
        match &gauges[..] {
            [] => {}
            [one] => add(json!({"type": "grid", "columns": 1, "cards": [one]}), gauges.clone()),
            _ => add(json!({"type": "grid", "columns": 2, "cards": gauges}), gauges.iter().map(|card| sized(card.clone(), 6)).collect()),
        }

        let mut main = vec![self.plain("energy-compare")];
        for card in &CARDS[1].1[6..] {
            if !self.shows(card) {
                continue;
            }
            main.push(match *card {
                "energy-sources-table" => self.titled(card, json!({"types": ["grid", "solar", "battery", "home"]})),
                "energy-sankey" => {
                    // On this page, sources of one kind are apart until they are combined.
                    let combine = !self.has.repeats(&KINDS);
                    with(self.flow(card, DEVICES, "stat_consumption"), json!({"combine_default": combine}))
                }
                card => self.titled(card, json!({})),
            });
        }
        let main: Vec<Value> = main.into_iter().map(|card| sized(card, 36)).collect();
        sections.push(json!({"type": "grid", "column_span": 3, "cards": main}));
        json!({
            "type": "sections", "sections": sections, "footer": self.footer(&KINDS),
            "sidebar": {"sections": [{"cards": side}], "visibility": [wide(true)]},
        })
    }

    /// The pages for gas and for water.
    fn supply(&self, kind: &'static str, devices: &str) -> Value {
        let mut cards = vec![];
        if self.has.any(kind) || self.has.devices(devices) {
            cards.push(sized(self.plain("energy-compare"), 36));
            let (graph, flow) = (format!("energy-{kind}-graph"), format!("{kind}-sankey"));
            if self.shows(&graph) {
                cards.push(sized(self.titled(&graph, json!({})), 24));
            }
            if self.shows("energy-sources-table") {
                cards.push(sized(self.titled("energy-sources-table", json!({"types": [kind]})), 12));
            }
            if self.shows(&flow) {
                cards.push(sized(self.flow(&flow, devices, "stat_consumption"), 24));
            }
        }
        json!({"type": "sections", "max_columns": 3, "sections": [{"type": "grid", "cards": cards, "column_span": 3}], "footer": self.footer(&[kind])})
    }

    fn now(&self) -> Value {
        let mut badges = vec![];
        for (there, badge) in
            [(self.has.power(), "power-total"), (self.has.measured("gas", "stat_rate"), "gas-total"), (self.has.measured("water", "stat_rate"), "water-total")]
        {
            if there {
                badges.push(self.plain(badge));
            }
        }
        let batteries: Vec<_> = self.has.sources("battery").filter_map(|s| Some((text(&s["stat_soc"])?, &s["name"]))).collect();
        for (charge, name) in &batteries {
            let badge = json!({"type": "entity", "entity": charge});
            badges.push(if batteries.len() > 1 { with(badge, json!({"name": name, "show_name": true})) } else { badge });
        }
        let mut cards = vec![];
        for card in CARDS[4].1.iter().filter(|card| self.shows(card)) {
            cards.push(match *card {
                "power-sankey" => self.flow(card, DEVICES, "stat_rate"),
                "water-flow-sankey" => self.flow(card, WATER_DEVICES, "stat_rate"),
                "gas-flow-sankey" => self.flow(card, GAS_DEVICES, "stat_rate"),
                card => self.titled(card, json!({})),
            });
        }
        let cards: Vec<Value> = cards.into_iter().map(|card| sized(card, 36)).collect();
        json!({"type": "sections", "sections": [{"type": "grid", "cards": cards}], "badges": badges})
    }
}

impl Home {
    fn energy_page<'a>(&'a self, name: &'static str, strategy: &'a Value) -> Page<'a> {
        let key = strategy["collection_key"].as_str().filter(|key| !key.is_empty()).unwrap_or(KEY);
        Page { home: self, has: Has(self.answer("energy")), name, key, hidden: super::ids(&strategy["hidden_cards"]) }
    }

    pub(super) fn energy_dashboard(&self, strategy: &Value) -> Value {
        let has = Has(self.answer("energy"));
        if has.nothing() {
            let title = self.text("panel.energy");
            return json!({"views": [with(empty("mdi:lightning-bolt", title, self.text("energy.no_data")), json!({"title": title, "path": "setup"}))]});
        }
        let own = strategy["panel"] == true;
        let hidden = if own { &self.answer("energy_settings")["value"]["hidden_cards"] } else { &strategy["hidden_cards"] };
        let gas = has.any("gas") || has.devices(GAS_DEVICES);
        let water = has.any("water") || has.devices(WATER_DEVICES);
        let kinds = [has.electricity(), gas, water].into_iter().filter(|there| *there).count();
        let views = [
            ("overview", "energy-overview", "energy.overview", has.power() || kinds > 1),
            ("electricity", "energy", "energy.electricity", has.electricity() || has.devices(DEVICES)),
            ("gas", "gas", "energy.gas_page", gas),
            ("water", "water", "energy.water_page", water),
            ("now", "power", "energy.now_page", has.anything_live()),
        ];
        let views: Vec<_> = views.into_iter().filter(|view| view.3).collect();
        // A page without any card is left out, unless there is no other.
        let filled = |name: &str| {
            let hidden = super::ids(hidden);
            let mut cards = CARDS.iter().filter(|c| c.0 == name).flat_map(|c| c.1).map(|card| format!("{name}.{card}")).filter(|card| has.fits(card)).peekable();
            cards.peek().is_none() || cards.any(|card| !hidden.contains(&card.as_str()))
        };
        let any = views.iter().any(|view| filled(view.0));
        let views: Vec<Value> = views
            .into_iter()
            .filter(|view| !any || filled(view.0))
            .map(|(path, kind, title, _)| {
                let key = if path == "now" { NOW } else { KEY };
                let view = json!({"path": path, "title": self.text(title), "strategy": {"type": kind, "collection_key": key, "hidden_cards": hidden}});
                if own { go_wide(view) } else { view }
            })
            .collect();
        json!({"views": views})
    }

    pub(super) fn energy_view(&self, strategy: &Value) -> Value {
        match kind(strategy) {
            "energy-overview" => self.energy_page("overview", strategy).overview(),
            "energy" => self.energy_page("electricity", strategy).electricity(),
            "gas" => self.energy_page("gas", strategy).supply("gas", GAS_DEVICES),
            "water" => self.energy_page("water", strategy).supply("water", WATER_DEVICES),
            _ => self.energy_page("now", strategy).now(),
        }
    }

    /// Whether devices can be grouped by their rooms. They cannot if one is behind another in a different room.
    fn groups_devices(&self, devices: &Value, sensor: &str) -> bool {
        let room = |device: &Value| self.get(device[sensor].as_str()?)?.area.as_deref();
        !items(devices).any(|device| {
            let parent = text(&device["included_in_stat"]).and_then(|id| items(devices).find(|d| d["stat_consumption"] == id.as_str()));
            parent.and_then(|parent| Some(room(parent)? != room(device)?)).unwrap_or(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::page;
    use super::super::tests::home;
    use super::*;
    use crate::cards::Builder;
    use crate::energy::Range;
    use crate::store::Store;
    use slint::Model;

    fn made(energy: Value, settings: Value) -> Value {
        home(json!({"energy": energy, "energy_settings": {"value": settings}})).expand(page("energy"))
    }

    fn paths(config: &Value) -> Vec<&str> {
        items(&config["views"]).filter_map(|v| v["path"].as_str()).collect()
    }

    /// The kinds of all cards in the sections, without the date selection.
    fn cards<'a>(config: &'a Value, path: &str) -> Vec<&'a str> {
        let view = items(&config["views"]).find(|v| v["path"] == path).unwrap();
        items(&view["sections"]).flat_map(|s| items(&s["cards"])).filter_map(|c| c["type"].as_str()).filter(|t| *t != "energy-compare").collect()
    }

    fn full() -> Value {
        json!({
            "energy_sources": [
                {"type": "grid", "stat_energy_from": "t:in", "stat_energy_to": "t:out", "stat_rate": "sensor.grid"},
                {"type": "solar", "stat_energy_from": "t:a", "stat_rate": "sensor.sun"}, {"type": "solar", "stat_energy_from": "t:b"},
                {"type": "battery", "stat_energy_from": "t:bo", "stat_energy_to": "t:bi", "stat_rate": "sensor.store", "stat_soc": "sensor.soc"},
                {"type": "gas", "stat_energy_from": "t:gas", "stat_rate": "sensor.gas"}, {"type": "gas", "stat_energy_from": "t:gas2", "stat_rate": "sensor.gas2"},
            ],
            "device_consumption": [{"stat_consumption": "light.a", "stat_rate": "light.a"}, {"stat_consumption": "camera.yard", "included_in_stat": "light.a"}],
            "device_consumption_water": [{"stat_consumption": "t:shower"}],
        })
    }

    #[test]
    fn shows_what_is_set_up() {
        let config = made(full(), json!({}));
        assert_eq!(paths(&config), ["overview", "electricity", "gas", "water", "now"]);
        assert!(items(&config["views"]).all(|v| v["full_width"] == true && v["title"].is_string()));
        let all = ["energy-distribution", "energy-sources-table", "power-sources-graph", "energy-usage-graph", "energy-gas-graph", "water-sankey"];
        assert_eq!(cards(&config, "overview"), all);
        let gauges = ["energy-grid-neutrality-gauge", "energy-solar-consumed-gauge", "energy-self-sufficiency-gauge", "energy-carbon-consumed-gauge"];
        let graphs = [
            "energy-usage-graph", "energy-solar-graph", "energy-sources-table", "energy-devices-detail-graph", "energy-devices-graph", "energy-sankey",
        ];
        assert_eq!(cards(&config, "electricity"), [&["energy-distribution", "energy-grid-balance"][..], &gauges, &graphs].concat());
        assert_eq!(cards(&config, "gas"), ["energy-gas-graph", "energy-sources-table"]);
        assert_eq!(cards(&config, "water"), ["water-sankey"]);
        assert_eq!(cards(&config, "now"), ["power-sources-graph", "power-sankey"]);
        let badges: Vec<_> = items(&config["views"][4]["badges"]).filter_map(|b| b["type"].as_str()).collect();
        assert_eq!(badges, ["power-total", "gas-total", "entity"]);
        // There are two roofs, and a device behind another one in a different room.
        let electricity = &config["views"][1];
        assert_eq!(electricity["footer"]["card"]["show_combine_sources"], true);
        assert!(config["views"][3]["footer"]["card"]["show_combine_sources"].is_null());
        let flow = items(&electricity["sections"][3]["cards"]).last().unwrap();
        assert_eq!((&flow["combine_default"], &flow["group_by_area"]), (&json!(false), &json!(false)));
        assert_eq!(config["views"][4]["sections"][0]["cards"][1]["group_by_area"], true);
    }

    #[test]
    fn leaves_out_what_is_not_there() {
        let plain = made(json!({"energy_sources": [{"type": "grid", "stat_energy_from": "t:in"}]}), json!(null));
        assert_eq!(paths(&plain), ["electricity"]);
        assert_eq!(cards(&plain, "electricity"), ["energy-distribution", "energy-carbon-consumed-gauge", "energy-usage-graph", "energy-sources-table"]);
        assert_eq!(plain["views"][0]["sidebar"]["sections"][0]["cards"][1]["columns"], 1);
        for energy in [json!(null), json!({"energy_sources": [], "device_consumption": []})] {
            assert_eq!(made(energy, json!({}))["views"][0]["cards"][0]["type"], "empty-state");
        }
    }

    #[test]
    fn respects_hidden_cards() {
        let hidden = json!(["gas.energy-gas-graph", "gas.energy-sources-table", "electricity.energy-solar-graph"]);
        let config = made(full(), json!({"hidden_cards": hidden}));
        assert_eq!(paths(&config), ["overview", "electricity", "water", "now"]);
        assert!(!cards(&config, "electricity").contains(&"energy-solar-graph"));
        // If all are hidden, the page stays.
        let all: Vec<String> = CARDS.iter().flat_map(|c| c.1.iter().map(|card| format!("{}.{card}", c.0))).collect();
        assert_eq!(paths(&made(full(), json!({"hidden_cards": all}))).len(), 5);
    }

    #[test]
    fn badges_add_up_what_flows_now() {
        let mut store = Store::new("en");
        let state = |value: &str, unit: &str| json!({"s": value, "a": {"unit_of_measurement": unit}});
        store.apply_states(&json!({"a": {
            "sensor.grid": state("-0.5", "kW"), "sensor.sun": state("2000", "W"), "sensor.store": state("-300", "W"),
            "sensor.gas": state("1.2", "m³/h"), "sensor.gas2": state("10", "L/min"), "sensor.home": state("740", "W"),
        }}));
        let day = Range::day(chrono::DateTime::from_timestamp(1e9 as i64, 0).unwrap().with_timezone(&crate::zones::Local).date_naive());
        let mut texts = |energy: Value| {
            let badges = ["power-total", "gas-total", "water-total"].map(|kind| json!({"type": kind, "collection_key": NOW}));
            let view = json!({"badges": badges, "cards": []});
            assert_eq!(Builder::new(&store, 800.0, true, 1e9).view(&view).feeds, [day.feed()]);
            store.apply_feed(day.feed(), &json!({"preferences": energy, "statistics": {}}), 1e9);
            let view = Builder::new(&store, 800.0, true, 1e9).view(&view);
            view.items.iter().flat_map(|i| i.labels.iter().map(|l| l.text.to_string())).filter(|t| t.chars().any(|c| c.is_ascii_digit())).collect::<Vec<_>>()
        };
        assert_eq!(texts(full()), ["1.2 kW", "1.8 m³/h", "0"]);
        let mut energy = full();
        energy["energy_sources"].as_array_mut().unwrap().push(json!({"type": "home", "stat_rate": "sensor.home"}));
        assert_eq!(texts(energy)[0], "740 W");
    }
}
