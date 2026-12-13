//! Same seed and config give byte-identical outputs and final state; resume, batch and export keep that.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use engine::config::RunConfig;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cfg(seed: u64, years: u32) -> engine::FullConfig {
    let mix = BTreeMap::from([
        ("communards".to_string(), 0.5),
        ("free_traders".to_string(), 0.5),
    ]);
    store::load_config(
        &repo().join("configs/default.toml"),
        &repo().join("configs/archetypes.toml"),
        RunConfig {
            seed,
            years,
            mix,
            nudges: Vec::new(),
        },
    )
    .unwrap()
}

fn tmp(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn read(dir: &Path, file: &str) -> Vec<u8> {
    fs::read(dir.join(file)).unwrap()
}

/// The final snapshots row, as stored in run.sqlite.
fn final_snapshot(dir: &Path) -> String {
    store::RunStore::open(dir)
        .unwrap()
        .latest_snapshot_json()
        .unwrap()
}

#[test]
fn same_seed_identical_metrics_csv() {
    let (a, b) = (tmp("det_a"), tmp("det_b"));
    store::run(&a, "a", cfg(42, 20), true).unwrap();
    store::run(&b, "b", cfg(42, 20), true).unwrap();
    assert!(!read(&a, "metrics.csv").is_empty());
    assert_eq!(read(&a, "metrics.csv"), read(&b, "metrics.csv"));
    assert_eq!(read(&a, "events.jsonl"), read(&b, "events.jsonl"));
    assert_eq!(
        final_snapshot(&a),
        final_snapshot(&b),
        "final state identical"
    );
    for f in [
        "config.json",
        "events.jsonl",
        "replay.json",
        "run.sqlite",
        "summary.json",
    ] {
        assert!(a.join(f).exists(), "{f} written");
    }
}

#[test]
fn resume_equals_straight_run() {
    let (straight, resumed) = (tmp("straight"), tmp("resumed"));
    store::run(&straight, "s", cfg(9, 20), true).unwrap();
    store::run(&resumed, "r", cfg(9, 10), true).unwrap();
    store::resume(&resumed, 10).unwrap();
    assert_eq!(
        read(&straight, "metrics.csv"),
        read(&resumed, "metrics.csv")
    );
    assert_eq!(
        read(&straight, "events.jsonl"),
        read(&resumed, "events.jsonl")
    );
    assert_eq!(
        final_snapshot(&straight),
        final_snapshot(&resumed),
        "final state identical"
    );
}

#[test]
fn batch_run_equals_single_run() {
    let (single, batch) = (tmp("single"), tmp("batch"));
    let base = cfg(4, 15);
    let mut alone = store::run(&single, "alone", base.clone(), true).unwrap();
    let rows = store::batch(&batch, &base, &[3, 4, 5]).unwrap();
    let id = store::default_run_id(&base.run);
    let in_batch = batch.join(&id);
    assert_eq!(read(&single, "metrics.csv"), read(&in_batch, "metrics.csv"));
    assert_eq!(final_snapshot(&single), final_snapshot(&in_batch));
    alone.run_id = id;
    assert_eq!(alone, rows[1]);
}

#[test]
fn export_keeps_years_after_last_snapshot() {
    let dir = tmp("export");
    store::run(&dir, "export", cfg(6, 14), true).unwrap();
    // As after a crash: the last snapshot is year 10, but metrics run to year 14.
    rusqlite::Connection::open(dir.join("run.sqlite"))
        .unwrap()
        .execute("DELETE FROM snapshots WHERE year > 10", [])
        .unwrap();
    let before = read(&dir, "metrics.csv");
    store::RunStore::open(&dir).unwrap().export().unwrap();
    assert_eq!(before, read(&dir, "metrics.csv"));
}

#[test]
fn replay_json_has_format_header() {
    let dir = tmp("replay");
    store::run(&dir, "replay", cfg(5, 3), true).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&read(&dir, "replay.json")).unwrap();
    assert_eq!(v["format"], "planet-replay");
    assert_eq!(v["version"], 1);
    assert_eq!(v["frames"].as_array().unwrap().len(), 4);
    assert_eq!(v["metrics"].as_array().unwrap().len(), 4);
    let map = &v["map"];
    let n = map["width"].as_u64().unwrap() * map["height"].as_u64().unwrap();
    assert_eq!(map["tiles"].as_array().unwrap().len() as u64, n);
    assert_eq!(v["events"][0]["kind"], "landing");
}
