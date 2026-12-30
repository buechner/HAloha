//! What every type of card has to provide.
//!
//! To add a card, implement [`Card`] in a file of its own and name it in
//! [`find`]. Cards that are not listed there are still handled in `cards.rs`.

use crate::cards::{Builder, ROW};
use crate::grid::Rect;
use crate::store::Feed;
use crate::energy::Kind;
use crate::energy_cards::Gauge;
use crate::energy_graph::Graph;
use crate::{activity_card, button_card, clock_card, dials, empty_state, distribution_card, energy_balance, energy_date, energy_devices, energy_flow, energy_table, entity_filter, mini_graph_card, mushroom, mushroom_chips, mushroom_devices, mushroom_template, plant_card, power_graph, sankey_cards, stack_in_card, summary_cards, tile_cards, timer_list, todo_card, weather, webpage_card};
use serde_json::Value;

/// Size of a card in a section, unless its configuration sets another one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GridSize {
    /// `None` is the full width.
    pub columns: Option<usize>,
    /// `None` is the natural height.
    pub rows: Option<usize>,
    pub min_columns: usize,
    pub min_rows: usize,
}

impl Default for GridSize {
    fn default() -> Self {
        Self { columns: Some(12), rows: None, min_columns: 1, min_rows: 1 }
    }
}

/// A type of card. `card` is always its configuration.
pub(crate) trait Card: Sync {
    /// Estimated height in units of 50 pixels, which balances the columns of a
    /// masonry view.
    fn masonry_size(&self, _ui: &Builder, _card: &Value) -> f32 {
        1.0
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        GridSize::default()
    }

    /// Natural height for a width. It has to match what `draw` needs.
    fn height(&self, _ui: &mut Builder, _card: &Value, _width: f32) -> f32 {
        ROW
    }

    /// Data that the card needs beside the states of its entities.
    fn feeds(&self, _card: &Value) -> Vec<Feed> {
        vec![]
    }

    /// Entities that the configuration does not name as plain values.
    fn entities(&self, _card: &Value) -> Vec<String> {
        vec![]
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect);
}

/// The card for a `type` of a dashboard configuration.
pub(crate) fn find(name: &str) -> Option<&'static dyn Card> {
    Some(match name {
        "custom:button-card" => &button_card::ButtonCard,
        "custom:mini-graph-card" => &mini_graph_card::MiniGraphCard,
        "custom:mushroom-alarm-control-panel-card" => &mushroom_devices::Device::Alarm,
        "custom:mushroom-chips-card" => &mushroom_chips::Chips,
        "custom:mushroom-climate-card" => &mushroom_devices::Device::Climate,
        "custom:mushroom-cover-card" => &mushroom_devices::Device::Cover,
        "custom:mushroom-empty-card" => &mushroom_devices::Empty,
        "custom:mushroom-entity-card" => &mushroom::EntityCard,
        "custom:mushroom-fan-card" => &mushroom_devices::Device::Fan,
        "custom:mushroom-humidifier-card" => &mushroom_devices::Device::Humidifier,
        "custom:mushroom-legacy-template-card" => &mushroom::LegacyTemplate,
        "custom:mushroom-light-card" => &mushroom::Light,
        "custom:mushroom-lock-card" => &mushroom_devices::Device::Lock,
        "custom:mushroom-media-player-card" => &mushroom_devices::Device::Media,
        "custom:mushroom-number-card" => &mushroom_devices::Device::Number,
        "custom:mushroom-person-card" => &mushroom_devices::Device::Person,
        "custom:mushroom-select-card" => &mushroom_devices::Device::Select,
        "custom:mushroom-template-card" => &mushroom_template::Template,
        "custom:mushroom-title-card" => &mushroom::Title,
        "custom:mushroom-update-card" => &mushroom_devices::Device::Update,
        "custom:mushroom-vacuum-card" => &mushroom_devices::Device::Vacuum,
        "custom:stack-in-card" => &stack_in_card::StackInCard::Stack,
        "custom:vertical-stack-in-card" => &stack_in_card::StackInCard::Vertical,
        "logbook" => &activity_card::Activity,
        "alert" => &tile_cards::Alert,
        "clock" => &clock_card::Clock,
        "date" => &clock_card::Date,
        "distribution" => &distribution_card::Distribution,
        "energy-carbon-consumed-gauge" => &Gauge::Carbon,
        "energy-compare" => &energy_date::Comparison,
        "energy-date-selection" => &energy_date::DateSelection,
        "energy-devices-detail-graph" => &Graph::Devices,
        "energy-devices-graph" => &energy_devices::Devices,
        "energy-distribution" => &energy_flow::Distribution,
        "energy-gas-graph" => &Graph::Gas,
        "energy-grid-balance" => &energy_balance::GridBalance,
        "energy-grid-neutrality-gauge" => &Gauge::Neutrality,
        "energy-self-sufficiency-gauge" => &Gauge::Sufficiency,
        "energy-solar-consumed-gauge" => &Gauge::Solar,
        "energy-solar-graph" => &Graph::Solar,
        "energy-sources-table" => &energy_table::Table,
        "energy-usage-graph" => &Graph::Usage,
        "energy-water-graph" => &Graph::Water,
        "power-sources-graph" => &power_graph::PowerSources,
        "energy-sankey" => &sankey_cards::Flow::Energy,
        "gas-flow-sankey" => &sankey_cards::Flow::Now(Kind::Gas),
        "gas-sankey" => &sankey_cards::Flow::Total(Kind::Gas),
        "power-sankey" => &sankey_cards::Flow::Power,
        "water-flow-sankey" => &sankey_cards::Flow::Now(Kind::Water),
        "water-sankey" => &sankey_cards::Flow::Total(Kind::Water),
        "discovered-devices" => &summary_cards::Todo::Discovered,
        "empty-state" => &empty_state::EmptyState,
        "entity-filter" => &entity_filter::EntityFilter,
        "gauge" => &dials::Gauge,
        "home-summary" => &summary_cards::HomeSummary,
        "iframe" => &webpage_card::Webpage,
        "plant-status" => &plant_card::Plant,
        "repairs" => &summary_cards::Todo::Repairs,
        "shopping-list" => &todo_card::ShoppingList,
        "shortcut" => &tile_cards::Shortcut,
        "timer-list" => &timer_list::TimerList,
        "todo-list" => &todo_card::TodoList,
        "toggle-group" => &summary_cards::ToggleGroup,
        "updates" => &summary_cards::Todo::Updates,
        "weather-forecast" => &weather::Weather,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cards_describe_their_size_and_data() {
        assert!(find("custom:unknown").is_none() && find("").is_none());
        let gauge = find("gauge").unwrap();
        assert_eq!(gauge.grid_size(&json!({})), GridSize { min_rows: 2, ..Default::default() });
        assert_eq!(gauge.feeds(&json!({"entity": "sensor.a"})), []);

        let weather = find("weather-forecast").unwrap();
        let mut card = json!({"entity": "weather.a", "forecast_type": "daily"});
        let size = GridSize { columns: Some(12), rows: Some(4), min_columns: 5, min_rows: 3 };
        assert_eq!(weather.grid_size(&card), size);
        assert_eq!(weather.feeds(&card), [Feed::Forecast { entity: "weather.a".into(), kind: "daily".into() }]);
        card["show_forecast"] = false.into();
        assert_eq!(weather.feeds(&card), []);
    }
}
