//! Configuration types. The engine parses nothing from disk: `store` reads the TOML files in `configs/`
//! and hands these structs over.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// One value axis, from `configs/archetypes.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    pub id: String,
    pub name: String,
    pub neg: String,
    pub pos: String,
}

/// A named philosophy: a seed vector settlers start near.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archetype {
    pub id: String,
    pub name: String,
    pub values: Vec<f64>,
}

/// The value space: axes, archetypes and the noise used when creating vectors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueSpace {
    pub noise_sd: f64,
    pub inherit_noise_sd: f64,
    pub axes: Vec<Axis>,
    pub archetypes: Vec<Archetype>,
}

impl ValueSpace {
    pub fn validate(&self) -> Result<(), String> {
        if self.axes.is_empty() {
            return Err("no axes defined".into());
        }
        if self.archetypes.is_empty() {
            return Err("no archetypes defined".into());
        }
        for a in &self.archetypes {
            if a.values.len() != self.axes.len() {
                return Err(format!(
                    "archetype {} has {} values, expected {} (one per axis)",
                    a.id,
                    a.values.len(),
                    self.axes.len()
                ));
            }
            if a.values.iter().any(|v| !(-1.0..=1.0).contains(v)) {
                return Err(format!("archetype {} has a value outside -1..+1", a.id));
            }
        }
        let mut ids: Vec<&str> = self.archetypes.iter().map(|a| a.id.as_str()).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err("duplicate archetype id".into());
        }
        Ok(())
    }

    pub fn axis_index(&self, id: &str) -> Option<usize> {
        self.axes.iter().position(|a| a.id == id)
    }

    pub fn archetype(&self, id: &str) -> Option<&Archetype> {
        self.archetypes.iter().find(|a| a.id == id)
    }

    /// The label for a value vector. In v0 this is the id of the nearest archetype (Euclidean distance;
    /// ties go to the archetype listed first). Labels are open strings so that a later step can cluster
    /// citizens in value space and name new philosophies without a format change.
    pub fn label(&self, values: &[f64]) -> String {
        let mut best = 0;
        let mut best_d = f64::INFINITY;
        for (i, a) in self.archetypes.iter().enumerate() {
            let mut d = 0.0;
            for (x, y) in a.values.iter().zip(values) {
                d += (x - y) * (x - y);
            }
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        self.archetypes[best].id.clone()
    }
}

/// Everything about one run that is not a tunable rate: seed, length and the starting mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunConfig {
    pub seed: u64,
    pub years: u32,
    /// Archetype id to share of settlers. Shares are normalised to sum to 1.
    pub mix: BTreeMap<String, f64>,
    /// God-mode interventions, applied at the start of day `t + 1` (see `ScheduledNudge`). Empty for a
    /// controlled run. Recorded here so a nudged run replays exactly from its config.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nudges: Vec<ScheduledNudge>,
}

impl RunConfig {
    /// A run with any nudge is a treated run and must not be mixed with controlled runs.
    pub fn treated(&self) -> bool {
        !self.nudges.is_empty()
    }
}

/// A nudge and when it applies: at the start of the day after day `t` (days counted since landing), before
/// anything else happens that day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScheduledNudge {
    pub t: u64,
    pub nudge: Nudge,
}

/// A god-mode intervention (docs/live-protocol.md).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Nudge {
    /// Wild food on grassland, fertile and forest tiles within `radius` of (x, y) refills to its cap.
    Bounty { x: i32, y: i32, radius: i32 },
    /// Wild food and forest wood stop regrowing for `days` days.
    Drought { days: u32 },
    /// Each living citizen dies with probability `share`.
    Plague { share: f64 },
    /// Citizens within `radius` of (x, y) move `strength` of the way toward the archetype's values.
    Culture {
        x: i32,
        y: i32,
        radius: i32,
        archetype: String,
        strength: f64,
    },
}

impl Nudge {
    pub fn validate(&self, space: &ValueSpace, width: i32, height: i32) -> Result<(), String> {
        let on_map = |x: i32, y: i32| {
            if x < 0 || y < 0 || x >= width || y >= height {
                Err(format!("({x}, {y}) is off the {width} x {height} map"))
            } else {
                Ok(())
            }
        };
        let radius_ok = |r: i32| {
            if (1..=64).contains(&r) {
                Ok(())
            } else {
                Err(format!("radius {r} must be 1 to 64"))
            }
        };
        match self {
            Nudge::Bounty { x, y, radius } => {
                on_map(*x, *y)?;
                radius_ok(*radius)
            }
            Nudge::Drought { days } => {
                if (1..=3600).contains(days) {
                    Ok(())
                } else {
                    Err(format!("days {days} must be 1 to 3600"))
                }
            }
            Nudge::Plague { share } => {
                if (0.0..=1.0).contains(share) {
                    Ok(())
                } else {
                    Err(format!("share {share} must be 0 to 1"))
                }
            }
            Nudge::Culture {
                x,
                y,
                radius,
                archetype,
                strength,
            } => {
                on_map(*x, *y)?;
                radius_ok(*radius)?;
                if space.archetype(archetype).is_none() {
                    return Err(format!("unknown archetype {archetype:?}"));
                }
                if (0.0..=1.0).contains(strength) {
                    Ok(())
                } else {
                    Err(format!("strength {strength} must be 0 to 1"))
                }
            }
        }
    }
}

impl RunConfig {
    pub fn validate(&self, space: &ValueSpace) -> Result<(), String> {
        if self.nudges.windows(2).any(|w| w[1].t < w[0].t) {
            return Err("nudges must be in time order".into());
        }
        if self.mix.is_empty() {
            return Err("mix is empty".into());
        }
        for (id, share) in &self.mix {
            if space.archetype(id).is_none() {
                let known: Vec<&str> = space.archetypes.iter().map(|a| a.id.as_str()).collect();
                return Err(format!(
                    "unknown archetype {id:?} in mix; known: {}",
                    known.join(", ")
                ));
            }
            if !(share.is_finite() && *share >= 0.0) {
                return Err(format!("mix share for {id} must be >= 0"));
            }
        }
        if self.mix.values().sum::<f64>() <= 0.0 {
            return Err("mix shares sum to 0".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldParams {
    pub width: u32,
    pub height: u32,
    pub noise_scale: f64,
    pub octaves: u32,
    pub water_level: f64,
    pub stone_level: f64,
    pub mountain_level: f64,
    pub forest_moisture: f64,
    pub fertile_moisture: f64,
    /// Moisture noise cell size as a share of `noise_scale`.
    pub moisture_scale: f64,
    /// Amplitude kept from one noise octave to the next.
    pub persistence: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResourceParams {
    pub grass_food_cap: f64,
    pub fertile_food_cap: f64,
    pub forest_food_cap: f64,
    pub wild_food_regrow: f64,
    pub forest_wood_cap: f64,
    pub forest_wood_regrow: f64,
    pub cleared_regrow_days: u32,
    pub farm_yield_per_work: f64,
    pub farm_ripen_rate: f64,
    /// Wood a regrown forest starts with, as a share of the cap.
    pub regrown_wood_share: f64,
    /// A forest tile with less wood than this is cleared.
    pub cleared_below: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CitizenParams {
    pub settlers: u32,
    pub landing_radius: i32,
    pub start_age_min: u32,
    pub start_age_max: u32,
    pub start_food: f64,
    pub start_water: f64,
    pub adult_age: u32,
    /// From this age children fend for themselves (fetch water, forage) instead of following a parent.
    pub independent_age: u32,
    pub fertile_age_min: u32,
    pub fertile_age_max: u32,
    pub partner_age_max: u32,
    pub move_tiles_per_day: i32,
    pub search_radius: i32,
    pub water_search_radius: i32,
    pub partner_radius: i32,
    pub neighbour_radius: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeedParams {
    pub hunger_per_day: f64,
    pub thirst_per_day: f64,
    pub meal_satiation: f64,
    pub eat_at: f64,
    pub max_meals_per_day: u32,
    pub drink_at: f64,
    pub water_carry: f64,
    pub water_low: f64,
    pub child_meal_share: f64,
    pub starve_damage: f64,
    pub thirst_damage: f64,
    pub health_regen: f64,
    pub regen_below: f64,
    pub energy_per_work: f64,
    pub energy_rest_home: f64,
    pub energy_rest_away: f64,
    pub rest_below: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkParams {
    pub forage_per_day: f64,
    pub forage_min_food: f64,
    pub chop_per_day: f64,
    pub hut_wood: f64,
    pub hut_build_days: u32,
    pub carry_keep: f64,
    pub reserve_days_present: f64,
    pub reserve_days_future: f64,
    pub hut_cluster_weight: f64,
    pub hut_water_weight: f64,
    pub hut_crowd_max: u32,
    pub hut_search_radius: i32,
    pub hut_cluster_radius: i32,
    pub hut_water_search: i32,
    pub hut_distance_weight: f64,
    pub hut_coop_base: f64,
    pub carry_refill: f64,
    pub hut_min_surplus: f64,
    pub hut_water_haul: f64,
    pub hut_water_cap: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueParams {
    pub share_max_prob: f64,
    pub share_surplus: f64,
    pub share_amount: f64,
    pub share_hungry_at: f64,
    pub theft_max_prob: f64,
    pub theft_starving_at: f64,
    pub theft_amount: f64,
    pub theft_radius: i32,
    pub adopt_max_prob: f64,
    pub steward_floor: f64,
    pub farm_base: f64,
    pub farm_time: f64,
    pub forage_base: f64,
    pub forage_time: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LifeParams {
    pub fertility_per_year: f64,
    pub birth_gap_days: u32,
    pub homeless_fertility: f64,
    pub partner_prob_per_day: f64,
    pub gompertz_a: f64,
    pub gompertz_b: f64,
    pub other_death_per_year: f64,
    pub birth_max_hunger: f64,
    pub newborn_hunger: f64,
    pub female_share: f64,
}

/// Utility AI score terms (see `Sim::decide`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiParams {
    pub water_base: f64,
    pub water_thirst: f64,
    pub forage_hunger: f64,
    pub forage_floor: f64,
    pub farm_hunger_damp: f64,
    pub chop_base: f64,
    pub chop_time: f64,
    pub chop_need_damp: f64,
    pub chop_hunger_damp: f64,
    pub build_base: f64,
    pub build_hunger_damp: f64,
    /// A task is dropped when the citizen has no water and thirst reaches this (or has children to
    /// water), or has no food and hunger reaches interrupt_hunger, or energy falls below rest_below.
    pub interrupt_thirst: f64,
    pub interrupt_hunger: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LandingParams {
    pub tries: u32,
    pub radius: i32,
    pub fertile_weight: f64,
    pub grass_weight: f64,
    pub water_within: i32,
    pub forest_cap: u32,
    pub spot_tries: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettlementParams {
    pub link_gap: i32,
    pub min_huts: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputParams {
    pub snapshot_years: u32,
}

/// All tunable rates, from `configs/default.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimParams {
    pub world: WorldParams,
    pub resources: ResourceParams,
    pub citizens: CitizenParams,
    pub needs: NeedParams,
    pub work: WorkParams,
    pub values: ValueParams,
    pub life: LifeParams,
    pub ai: AiParams,
    pub landing: LandingParams,
    pub settlements: SettlementParams,
    pub output: OutputParams,
}

/// Everything needed to start a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FullConfig {
    pub run: RunConfig,
    pub params: SimParams,
    pub space: ValueSpace,
}

impl FullConfig {
    pub fn validate(&self) -> Result<(), String> {
        self.space.validate()?;
        self.run.validate(&self.space)?;
        for axis in ["self", "time", "others", "nature"] {
            if self.space.axis_index(axis).is_none() {
                return Err(format!(
                    "axis {axis:?} is required by the engine but not defined"
                ));
            }
        }
        let w = &self.params.world;
        if w.width < 16 || w.height < 16 {
            return Err("world must be at least 16 x 16".into());
        }
        if self.params.citizens.settlers == 0 {
            return Err("settlers must be > 0".into());
        }
        for n in &self.run.nudges {
            n.nudge
                .validate(&self.space, w.width as i32, w.height as i32)?;
        }
        Ok(())
    }
}
