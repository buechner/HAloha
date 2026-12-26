#![deny(unsafe_code)]
//! A native viewer for Home Assistant dashboards. It shows and controls
//! dashboards; it never changes them.

#[allow(unsafe_code, clippy::all)]
mod ui {
    slint::include_modules!();
}
pub use ui::*;

pub mod action;
pub mod alarm_card;
pub mod app;
pub mod area_card;
mod attributes;
pub mod background;
pub mod areas;
mod badges;
mod button_card;
mod button_templates;
pub mod calendar;
pub mod calendar_card;
pub mod calendar_layout;
pub mod canvas;
mod card;
mod clock_card;
mod clock_text;
mod entity_filter;
pub mod cards;
pub mod chart_touch;
pub mod client;
pub mod color;
pub mod condition;
pub mod config;
pub mod css;
mod date_row;
mod value_row;
mod day_picker;
pub mod demo;
mod demo_energy;
mod detail_rows;
pub mod details;
pub mod dials;
mod distribution_card;
pub mod energy;
pub mod energy_cards;
pub mod energy_date;
pub mod energy_devices;
pub mod energy_flow;
pub mod energy_graph;
pub mod energy_load;
pub mod energy_table;
pub mod features;
mod forecast;
pub mod format;
pub mod grid;
pub mod headless;
pub mod history;
pub mod image_colors;
pub mod markdown;
pub mod links;
pub mod locale;
mod activity_card;
pub mod logbook;
pub mod targets;
mod media_card;
mod media_row;
mod mini_graph_card;
mod mushroom;
mod mushroom_chips;
mod mushroom_devices;
mod mushroom_template;
mod occasion_edit;
pub mod picture_cards;
pub mod pictures;
mod repeat;
mod script;
pub mod sparkline;
mod special_rows;
mod stack_in_card;
pub mod statistic_card;
mod tile_cards;
pub mod todo_card;
pub mod todo_edit;
pub mod statistics;
pub mod store;
pub mod time_axis;
mod views;
pub mod weather;
