//! Per-year metrics, one row of `metrics.csv` and one entry of the replay's `metrics` list.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Deaths {
    pub starvation: u32,
    pub thirst: u32,
    pub old_age: u32,
    pub other: u32,
}

impl Deaths {
    pub fn total(&self) -> u32 {
        self.starvation + self.thirst + self.old_age + self.other
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct YearMetrics {
    pub year: u32,
    pub population: u32,
    pub births: u32,
    pub deaths: Deaths,
    pub food_stock: f64,
    pub huts: u32,
    pub settlements: u32,
    pub wealth_gini: f64,
    pub sharing_events: u32,
    pub thefts: u32,
    /// Share of living citizens per label. Every archetype id is present; other labels when held.
    pub prevalence: BTreeMap<String, f64>,
    pub mean_values: Vec<f64>,
    pub farms: u32,
    pub forest_tiles: u32,
}

/// Counters that accumulate during a year and reset at its end.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct YearCounters {
    pub births: u32,
    pub deaths: Deaths,
    pub sharing_events: u32,
    pub thefts: u32,
}

/// Gini coefficient of non-negative values, 0 (equal) to 1. Sequential, so it is deterministic.
pub fn gini(values: &[f64]) -> f64 {
    let n = values.len();
    if n == 0 {
        return 0.0;
    }
    let mut v: Vec<f64> = values.iter().map(|x| x.max(0.0)).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    let sum: f64 = v.iter().sum();
    if sum <= 0.0 {
        return 0.0;
    }
    let mut weighted = 0.0;
    for (i, x) in v.iter().enumerate() {
        weighted += (i as f64 + 1.0) * x;
    }
    let n = n as f64;
    (2.0 * weighted) / (n * sum) - (n + 1.0) / n
}

/// The CSV header for `metrics.csv`, given the archetype ids and axis ids in config order.
pub fn csv_header(archetypes: &[String], axes: &[String]) -> Vec<String> {
    let mut h: Vec<String> = [
        "year",
        "population",
        "births",
        "deaths_starvation",
        "deaths_thirst",
        "deaths_old_age",
        "deaths_other",
        "food_stock",
        "huts",
        "settlements",
        "wealth_gini",
        "sharing_events",
        "thefts",
        "farms",
        "forest_tiles",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for a in archetypes {
        h.push(format!("prevalence_{a}"));
    }
    h.push("prevalence_other".into());
    for a in axes {
        h.push(format!("mean_{a}"));
    }
    h
}

/// One CSV row matching `csv_header`. Floats use fixed decimals so output is byte-stable.
pub fn csv_row(m: &YearMetrics, archetypes: &[String]) -> Vec<String> {
    let mut r = vec![
        m.year.to_string(),
        m.population.to_string(),
        m.births.to_string(),
        m.deaths.starvation.to_string(),
        m.deaths.thirst.to_string(),
        m.deaths.old_age.to_string(),
        m.deaths.other.to_string(),
        format!("{:.3}", m.food_stock),
        m.huts.to_string(),
        m.settlements.to_string(),
        format!("{:.4}", m.wealth_gini),
        m.sharing_events.to_string(),
        m.thefts.to_string(),
        m.farms.to_string(),
        m.forest_tiles.to_string(),
    ];
    let mut other = 0.0;
    for (label, share) in &m.prevalence {
        if !archetypes.contains(label) {
            other += share;
        }
    }
    for a in archetypes {
        r.push(format!(
            "{:.4}",
            m.prevalence.get(a).copied().unwrap_or(0.0)
        ));
    }
    r.push(format!("{:.4}", other));
    for v in &m.mean_values {
        r.push(format!("{:.4}", v));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gini_bounds() {
        assert_eq!(gini(&[1.0, 1.0, 1.0]), 0.0);
        let g = gini(&[0.0, 0.0, 0.0, 10.0]);
        assert!((g - 0.75).abs() < 1e-9, "{g}");
        assert_eq!(gini(&[]), 0.0);
    }
}
