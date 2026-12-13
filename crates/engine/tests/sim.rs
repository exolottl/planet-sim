//! Engine-level checks: determinism, snapshot round trip, and replay-format invariants.

use std::collections::BTreeMap;

use engine::config::{RunConfig, SimParams, ValueSpace};
use engine::rng::SimRng;
use engine::sim::YearOutput;
use engine::world::World;
use engine::{FullConfig, Sim};

fn config(seed: u64, years: u32) -> FullConfig {
    let params: SimParams = toml::from_str(include_str!("../../../configs/default.toml")).unwrap();
    let space: ValueSpace =
        toml::from_str(include_str!("../../../configs/archetypes.toml")).unwrap();
    let mix = BTreeMap::from([
        ("communards".to_string(), 0.5),
        ("free_traders".to_string(), 0.5),
    ]);
    FullConfig {
        run: RunConfig {
            seed,
            years,
            mix,
            nudges: Vec::new(),
        },
        params,
        space,
    }
}

fn year_json(y: &YearOutput) -> String {
    serde_json::to_string(&(&y.metrics, &y.frame, &y.events)).unwrap()
}

fn snapshot_json(sim: &Sim) -> String {
    serde_json::to_string(&sim.snapshot()).unwrap()
}

/// Every year's output, then the full final state (snapshot) as the last entry, so a difference in any
/// state bit fails the comparison, not only differences that survive rounding.
fn run(cfg: FullConfig, years: u32) -> Vec<String> {
    let (mut sim, first) = Sim::new(cfg).unwrap();
    let mut out = vec![year_json(&first)];
    for _ in 0..years {
        out.push(year_json(&sim.run_year()));
    }
    out.push(snapshot_json(&sim));
    out
}

#[test]
fn configs_are_valid() {
    let cfg = config(1, 1);
    cfg.validate().unwrap();
    assert_eq!(cfg.space.axes.len(), 8);
    assert_eq!(cfg.space.archetypes.len(), 8);
}

#[test]
fn same_seed_same_history() {
    assert_eq!(run(config(42, 15), 15), run(config(42, 15), 15));
}

#[test]
fn different_seed_different_history() {
    assert_ne!(run(config(1, 5), 5), run(config(2, 5), 5));
}

#[test]
fn snapshot_resume_matches_straight_run() {
    let straight = run(config(7, 12), 12);
    let (mut sim, first) = Sim::new(config(7, 12)).unwrap();
    let mut resumed = vec![year_json(&first)];
    for _ in 0..6 {
        resumed.push(year_json(&sim.run_year()));
    }
    // Round-trip the snapshot through JSON, as `planet resume` does via SQLite.
    let snap = serde_json::from_str(&snapshot_json(&sim)).unwrap();
    let mut sim = Sim::from_snapshot(snap).unwrap();
    for _ in 0..6 {
        resumed.push(year_json(&sim.run_year()));
    }
    resumed.push(snapshot_json(&sim));
    assert_eq!(straight, resumed);
}

/// snapshot -> JSON -> from_snapshot -> snapshot must give the identical JSON string. Shortest-form f64
/// strings are equal only when the bits are equal, so this catches lossy float parsing.
#[test]
fn snapshot_json_round_trip_is_exact() {
    for seed in [1, 2, 3, 7, 9, 42] {
        let (mut sim, _) = Sim::new(config(seed, 10)).unwrap();
        for _ in 0..10 {
            sim.run_year();
        }
        let json = snapshot_json(&sim);
        let back = Sim::from_snapshot(serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!(snapshot_json(&back), json, "seed {seed}");
    }
}

/// Snapshots store tiles as changes from the generated map and rebuild it from a fresh stream, which only
/// works while map generation is the first draw from the run's stream.
#[test]
fn map_generation_is_the_first_draw() {
    let cfg = config(11, 1);
    let p = cfg.params.clone();
    let (sim, _) = Sim::new(cfg).unwrap();
    let fresh = World::generate(&p.world, &p.resources, &mut SimRng::new(11));
    assert!(fresh.tiles == sim.state.world.tiles);
    assert!(
        sim.snapshot().tile_changes.is_empty(),
        "landing changes no tile"
    );
}

#[test]
fn frames_follow_the_format() {
    let cfg = config(3, 10);
    let ids: Vec<String> = cfg.space.archetypes.iter().map(|a| a.id.clone()).collect();
    let axes = cfg.space.axes.len();
    let (mut sim, first) = Sim::new(cfg).unwrap();
    assert_eq!(first.frame.year, 0);
    assert_eq!(first.frame.citizens.len(), 50);
    assert!(first.frame.tile_changes.is_empty());
    for year in 1..=10 {
        let y = sim.run_year();
        assert_eq!(y.frame.year, year);
        assert_eq!(y.metrics.year, year);
        let f = &y.frame;
        assert!(
            f.citizens.windows(2).all(|w| w[0].id < w[1].id),
            "citizens sorted by id"
        );
        assert!(
            f.huts.windows(2).all(|w| w[0].id < w[1].id),
            "huts sorted by id"
        );
        assert!(
            f.settlements.windows(2).all(|w| w[0].id < w[1].id),
            "settlements sorted by id"
        );
        for c in &f.citizens {
            assert_eq!(c.values.len(), axes);
            assert!(!c.label.is_empty() && !c.origin.is_empty());
            assert!((0.0..=1.0).contains(&c.health) && (0.0..=1.0).contains(&c.hunger));
            assert!(c.sex == "f" || c.sex == "m");
        }
        for id in &ids {
            assert!(
                y.metrics.prevalence.contains_key(id),
                "prevalence has every archetype id"
            );
        }
        if y.metrics.population > 0 {
            let total: f64 = y.metrics.prevalence.values().sum();
            assert!(
                (total - 1.0).abs() < 0.01,
                "prevalence sums to 1, got {total}"
            );
        }
        assert!(y.events.iter().all(|e| e.year == year));
    }
}
