//! Types for the replay snapshot format (`docs/snapshot-format.md`, version 1). The engine builds them;
//! `store` writes them. Field order here is the JSON field order.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{Archetype, Axis};

pub const FORMAT: &str = "planet-replay";
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunInfo {
    pub id: String,
    pub seed: u64,
    pub start_year: u32,
    pub end_year: u32,
    pub settlers: u32,
    pub mix: BTreeMap<String, f64>,
    pub engine_version: String,
    pub axes: Vec<Axis>,
    pub archetypes: Vec<Archetype>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapInfo {
    pub width: i32,
    pub height: i32,
    pub tile_types: Vec<String>,
    pub tiles: Vec<u8>,
    pub elevation: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub year: u32,
    pub tile_changes: Vec<(u32, u8)>,
    pub citizens: Vec<CitizenView>,
    pub huts: Vec<HutView>,
    pub settlements: Vec<SettlementView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CitizenView {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub label: String,
    pub origin: String,
    pub age: u32,
    pub sex: String,
    pub home: Option<u32>,
    pub health: f64,
    pub hunger: f64,
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HutView {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub built_year: u32,
    pub settlement: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettlementView {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub huts: u32,
    pub population: u32,
    pub founded_year: u32,
}

/// Round to 3 decimals, as the format requires.
pub fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
