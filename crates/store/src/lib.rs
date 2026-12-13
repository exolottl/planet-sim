//! Run outputs. Everything the engine produces lands in `runs/<run-id>/run.sqlite` first, one
//! transaction per year. `finish` then writes the flat files from it: `metrics.csv`, `events.jsonl`,
//! `replay.json` (docs/snapshot-format.md) and `summary.json`. `config.json` is written at creation.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use engine::config::{RunConfig, SimParams, ValueSpace};
use engine::metrics::{csv_header, csv_row, YearMetrics};
use engine::replay::{MapInfo, RunInfo, FORMAT, VERSION};
use engine::{FullConfig, Sim, Snapshot, YearOutput};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Read a run's full config as written to `runs/<id>/config.json` (nudges included), to replay it.
pub fn load_full_config(path: &Path) -> Result<FullConfig> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let cfg: FullConfig =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    cfg.validate().map_err(|e| anyhow!("invalid config: {e}"))?;
    Ok(cfg)
}

/// Read an archetypes file (`configs/archetypes.toml`).
pub fn load_space(path: &Path) -> Result<ValueSpace> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let space: ValueSpace =
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    space
        .validate()
        .map_err(|e| anyhow!("invalid {}: {e}", path.display()))?;
    Ok(space)
}

/// Read `configs/default.toml`-style params and `configs/archetypes.toml`, and combine with the run.
pub fn load_config(
    params_path: &Path,
    archetypes_path: &Path,
    run: RunConfig,
) -> Result<FullConfig> {
    let params: SimParams = toml::from_str(
        &fs::read_to_string(params_path)
            .with_context(|| format!("reading {}", params_path.display()))?,
    )
    .with_context(|| format!("parsing {}", params_path.display()))?;
    let space = load_space(archetypes_path)?;
    let cfg = FullConfig { run, params, space };
    cfg.validate().map_err(|e| anyhow!("invalid config: {e}"))?;
    Ok(cfg)
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS config (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS metrics (year INTEGER PRIMARY KEY, json TEXT NOT NULL);
-- frames and snapshots hold zlib-compressed JSON (see `pack` / `unpack`).
CREATE TABLE IF NOT EXISTS frames (year INTEGER PRIMARY KEY, zjson BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    year INTEGER NOT NULL,
    day INTEGER NOT NULL,
    kind TEXT NOT NULL,
    json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_year ON events (year);
CREATE TABLE IF NOT EXISTS snapshots (year INTEGER PRIMARY KEY, zjson BLOB NOT NULL);
-- Filled by LLM leaders in a later version: every prompt and response, so a run replays exactly.
CREATE TABLE IF NOT EXISTS llm_cache (
    prompt_hash TEXT PRIMARY KEY,
    model TEXT NOT NULL,
    prompt TEXT NOT NULL,
    response TEXT NOT NULL
);
";

/// One run's output folder.
pub struct RunStore {
    pub id: String,
    pub dir: PathBuf,
    conn: Connection,
}

/// One row per run, for `summary.json` and batch `summary.csv`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub run_id: String,
    pub seed: u64,
    pub mix: String,
    pub years: u32,
    pub final_population: u32,
    pub peak_population: u32,
    pub extinction_year: Option<u32>,
    pub births: u32,
    pub deaths_starvation: u32,
    pub deaths_thirst: u32,
    pub deaths_old_age: u32,
    pub deaths_other: u32,
    pub sharing_events: u32,
    pub thefts: u32,
    pub final_huts: u32,
    pub max_settlements: u32,
    /// First year with a settlement (5+ huts within 2 tiles), if any.
    pub first_village_year: Option<u32>,
    pub final_wealth_gini: f64,
    pub final_farms: u32,
    pub final_forest_tiles: u32,
    /// True if any god-mode nudge was applied. Treated runs must not be mixed with controlled runs.
    pub treated: bool,
}

impl Summary {
    pub const CSV_HEADER: &'static str = "run_id,seed,mix,years,final_population,peak_population,\
extinction_year,births,deaths_starvation,deaths_thirst,deaths_old_age,deaths_other,sharing_events,thefts,\
final_huts,max_settlements,first_village_year,final_wealth_gini,final_farms,final_forest_tiles,treated";

    pub fn csv_row(&self) -> String {
        let opt = |v: Option<u32>| v.map_or(String::new(), |v| v.to_string());
        format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.4},{},{},{}",
            self.run_id,
            self.seed,
            self.mix,
            self.years,
            self.final_population,
            self.peak_population,
            opt(self.extinction_year),
            self.births,
            self.deaths_starvation,
            self.deaths_thirst,
            self.deaths_old_age,
            self.deaths_other,
            self.sharing_events,
            self.thefts,
            self.final_huts,
            self.max_settlements,
            opt(self.first_village_year),
            self.final_wealth_gini,
            self.final_farms,
            self.final_forest_tiles,
            self.treated
        )
    }
}

/// `communards=0.5,free_traders=0.5` style text for a mix.
pub fn mix_string(mix: &BTreeMap<String, f64>) -> String {
    mix.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// A readable, deterministic run id: `s42_communards50-free_traders50_100y`.
pub fn default_run_id(run: &RunConfig) -> String {
    let sum: f64 = run.mix.values().sum();
    let mix: Vec<String> = run
        .mix
        .iter()
        .map(|(k, v)| format!("{k}{}", (v / sum * 100.0).round() as u32))
        .collect();
    format!("s{}_{}_{}y", run.seed, mix.join("-"), run.years)
}

impl RunStore {
    /// Create `dir` (which must not exist unless `force`) and its database.
    pub fn create(dir: &Path, id: &str, cfg: &FullConfig, force: bool) -> Result<RunStore> {
        if dir.exists() {
            if !force {
                bail!(
                    "{} already exists (pass --force to overwrite)",
                    dir.display()
                );
            }
            fs::remove_dir_all(dir).with_context(|| format!("removing {}", dir.display()))?;
        }
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let conn = open_db(&dir.join("run.sqlite"))?;
        let cfg_json = serde_json::to_string_pretty(cfg)?;
        conn.execute(
            "INSERT INTO config (key, value) VALUES ('full_config', ?1)",
            params![cfg_json],
        )?;
        conn.execute(
            "INSERT INTO config (key, value) VALUES ('run_id', ?1)",
            params![id],
        )?;
        fs::write(dir.join("config.json"), format!("{cfg_json}\n"))?;
        Ok(RunStore {
            id: id.to_string(),
            dir: dir.to_path_buf(),
            conn,
        })
    }

    pub fn open(dir: &Path) -> Result<RunStore> {
        let path = dir.join("run.sqlite");
        if !path.exists() {
            bail!("no run at {} (missing run.sqlite)", dir.display());
        }
        let conn = open_db(&path)?;
        let id: String =
            conn.query_row("SELECT value FROM config WHERE key = 'run_id'", [], |r| {
                r.get(0)
            })?;
        Ok(RunStore {
            id,
            dir: dir.to_path_buf(),
            conn,
        })
    }

    pub fn config(&self) -> Result<FullConfig> {
        let json: String = self.conn.query_row(
            "SELECT value FROM config WHERE key = 'full_config'",
            [],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Replace the stored config (and config.json), for example after a live nudge was added.
    pub fn set_config(&self, cfg: &FullConfig) -> Result<()> {
        let json = serde_json::to_string_pretty(cfg)?;
        self.conn.execute(
            "UPDATE config SET value = ?1 WHERE key = 'full_config'",
            params![json],
        )?;
        fs::write(self.dir.join("config.json"), format!("{json}\n"))?;
        Ok(())
    }

    /// Store one year in a single transaction, with a full snapshot when given.
    pub fn write_year(&mut self, out: &YearOutput, snapshot: Option<&Snapshot>) -> Result<()> {
        let tx = self.conn.transaction()?;
        let year = out.metrics.year;
        tx.execute(
            "INSERT OR REPLACE INTO metrics (year, json) VALUES (?1, ?2)",
            params![year, serde_json::to_string(&out.metrics)?],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO frames (year, zjson) VALUES (?1, ?2)",
            params![year, pack(&serde_json::to_string(&out.frame)?)?],
        )?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO events (year, day, kind, json) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for e in &out.events {
                let json = serde_json::to_string(e)?;
                let kind = serde_json::to_value(&e.kind)?["kind"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                stmt.execute(params![e.year, e.day, kind, json])?;
            }
        }
        if let Some(s) = snapshot {
            tx.execute(
                "INSERT OR REPLACE INTO snapshots (year, zjson) VALUES (?1, ?2)",
                params![year, pack(&serde_json::to_string(s)?)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The latest snapshot and its year. Read-only.
    pub fn latest_snapshot(&self) -> Result<(u32, Snapshot)> {
        let row: Option<(u32, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT year, zjson FROM snapshots ORDER BY year DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (year, z) = row.ok_or_else(|| anyhow!("run {} has no snapshot", self.id))?;
        Ok((year, serde_json::from_str(&unpack(&z)?)?))
    }

    /// The final snapshot row as stored, for byte comparisons in tests.
    pub fn latest_snapshot_json(&self) -> Result<String> {
        let z: Vec<u8> = self.conn.query_row(
            "SELECT zjson FROM snapshots ORDER BY year DESC LIMIT 1",
            [],
            |r| r.get(0),
        )?;
        unpack(&z)
    }

    /// The latest snapshot, with everything after its year removed so the run can continue from it.
    /// Only `resume` calls this.
    pub fn resume_point(&mut self) -> Result<Snapshot> {
        let (year, snap) = self.latest_snapshot()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM metrics WHERE year > ?1", params![year])?;
        tx.execute("DELETE FROM frames WHERE year > ?1", params![year])?;
        tx.execute("DELETE FROM events WHERE year > ?1", params![year])?;
        tx.commit()?;
        Ok(snap)
    }

    /// Record the new total length after a resume.
    pub fn set_years(&self, years: u32) -> Result<()> {
        let mut cfg = self.config()?;
        cfg.run.years = years;
        self.set_config(&cfg)
    }

    fn metrics(&self) -> Result<Vec<YearMetrics>> {
        let mut stmt = self
            .conn
            .prepare("SELECT json FROM metrics ORDER BY year")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(serde_json::from_str(&r?)?);
        }
        Ok(out)
    }

    fn json_column(&self, sql: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Write metrics.csv, events.jsonl, replay.json and summary.json from the database.
    pub fn finish(&self, run: &RunInfo, map: &MapInfo) -> Result<Summary> {
        let cfg = self.config()?;
        let archetypes: Vec<String> = cfg.space.archetypes.iter().map(|a| a.id.clone()).collect();
        let axes: Vec<String> = cfg.space.axes.iter().map(|a| a.id.clone()).collect();
        let metrics = self.metrics()?;

        let mut csv = BufWriter::new(fs::File::create(self.dir.join("metrics.csv"))?);
        writeln!(csv, "{}", csv_header(&archetypes, &axes).join(","))?;
        for m in &metrics {
            writeln!(csv, "{}", csv_row(m, &archetypes).join(","))?;
        }
        csv.flush()?;

        let events = self.json_column("SELECT json FROM events ORDER BY seq")?;
        let mut jsonl = BufWriter::new(fs::File::create(self.dir.join("events.jsonl"))?);
        for e in &events {
            writeln!(jsonl, "{e}")?;
        }
        jsonl.flush()?;

        let frames = {
            let mut stmt = self
                .conn
                .prepare("SELECT zjson FROM frames ORDER BY year")?;
            let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
            let mut out = Vec::new();
            for z in rows {
                out.push(unpack(&z?)?);
            }
            out
        };
        let metrics_json = self.json_column("SELECT json FROM metrics ORDER BY year")?;
        let mut replay = BufWriter::new(fs::File::create(self.dir.join("replay.json"))?);
        write!(
            replay,
            "{{\"format\":{},\"version\":{},\"run\":{},\"map\":{},\"frames\":[{}],\"metrics\":[{}],\"events\":[{}]}}",
            serde_json::to_string(FORMAT)?,
            VERSION,
            serde_json::to_string(run)?,
            serde_json::to_string(map)?,
            frames.join(","),
            metrics_json.join(","),
            events.join(",")
        )?;
        writeln!(replay)?;
        replay.flush()?;

        let summary = summarise(&self.id, &cfg, &metrics);
        fs::write(
            self.dir.join("summary.json"),
            format!("{}\n", serde_json::to_string_pretty(&summary)?),
        )?;
        Ok(summary)
    }

    /// Rebuild the flat files from the database, using the last snapshot for run and map info.
    pub fn export(&self) -> Result<Summary> {
        let first_year: u32 = self
            .conn
            .query_row("SELECT MIN(year) FROM metrics", [], |r| r.get(0))?;
        let last_year: u32 = self
            .conn
            .query_row("SELECT MAX(year) FROM metrics", [], |r| r.get(0))?;
        // Read-only: the snapshot only supplies run and map info; frames and metrics come from the tables,
        // which may run past the last snapshot (for example after a crash).
        let (_, snap) = self.latest_snapshot()?;
        let sim = Sim::from_snapshot(snap).map_err(|e| anyhow!(e))?;
        let mut info = sim.run_info(&self.id, first_year);
        info.end_year = last_year;
        self.finish(&info, &sim.map_info())
    }
}

/// zlib-compress a JSON string for storage.
fn pack(json: &str) -> Result<Vec<u8>> {
    use flate2::write::ZlibEncoder;
    let mut enc = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(json.as_bytes())?;
    Ok(enc.finish()?)
}

fn unpack(z: &[u8]) -> Result<String> {
    use std::io::Read;
    let mut s = String::new();
    flate2::read::ZlibDecoder::new(z).read_to_string(&mut s)?;
    Ok(s)
}

fn open_db(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

pub fn summarise(id: &str, cfg: &FullConfig, metrics: &[YearMetrics]) -> Summary {
    let last = metrics.last().cloned().unwrap_or_default();
    let sum = |f: &dyn Fn(&YearMetrics) -> u32| metrics.iter().map(f).sum::<u32>();
    Summary {
        run_id: id.to_string(),
        seed: cfg.run.seed,
        mix: mix_string(&cfg.run.mix),
        years: last.year,
        final_population: last.population,
        peak_population: metrics.iter().map(|m| m.population).max().unwrap_or(0),
        extinction_year: metrics.iter().find(|m| m.population == 0).map(|m| m.year),
        births: sum(&|m| m.births),
        deaths_starvation: sum(&|m| m.deaths.starvation),
        deaths_thirst: sum(&|m| m.deaths.thirst),
        deaths_old_age: sum(&|m| m.deaths.old_age),
        deaths_other: sum(&|m| m.deaths.other),
        sharing_events: sum(&|m| m.sharing_events),
        thefts: sum(&|m| m.thefts),
        final_huts: last.huts,
        max_settlements: metrics.iter().map(|m| m.settlements).max().unwrap_or(0),
        first_village_year: metrics.iter().find(|m| m.settlements > 0).map(|m| m.year),
        final_wealth_gini: last.wealth_gini,
        final_farms: last.farms,
        final_forest_tiles: last.forest_tiles,
        treated: cfg.run.treated(),
    }
}

/// Run a new simulation for `cfg.run.years` years into `dir`.
pub fn run(dir: &Path, id: &str, cfg: FullConfig, force: bool) -> Result<Summary> {
    let years = cfg.run.years;
    let snap_every = cfg.params.output.snapshot_years.max(1);
    let mut store = RunStore::create(dir, id, &cfg, force)?;
    let (mut sim, landing) = Sim::new(cfg).map_err(|e| anyhow!(e))?;
    store.write_year(&landing, Some(&sim.snapshot()))?;
    for year in 1..=years {
        let out = sim.run_year();
        let snap = (year % snap_every == 0 || year == years).then(|| sim.snapshot());
        store.write_year(&out, snap.as_ref())?;
    }
    store.finish(&sim.run_info(id, 0), &sim.map_info())
}

/// Continue a run from its last snapshot for `more_years` years.
pub fn resume(dir: &Path, more_years: u32) -> Result<Summary> {
    let mut store = RunStore::open(dir)?;
    let snap = store.resume_point()?;
    let snap_every = snap.state.cfg.params.output.snapshot_years.max(1);
    let mut sim = Sim::from_snapshot(snap).map_err(|e| anyhow!(e))?;
    let start = sim.year();
    let end = start + more_years;
    // The run is now `end` years long; keep the snapshot's copy of the config in step with that.
    sim.state.cfg.run.years = end;
    for _ in 0..more_years {
        let out = sim.run_year();
        let year = sim.year();
        let snap = (year % snap_every == 0 || year == end).then(|| sim.snapshot());
        store.write_year(&out, snap.as_ref())?;
    }
    store.set_years(end)?;
    let id = store.id.clone();
    store.finish(&sim.run_info(&id, 0), &sim.map_info())
}

/// Run one seed per entry of `seeds` in parallel (one run per rayon task, no shared state), each into
/// `dir/<run-id>`, and return the summaries in `seeds` order.
pub fn batch(dir: &Path, base: &FullConfig, seeds: &[u64]) -> Result<Vec<Summary>> {
    use rayon::prelude::*;
    seeds
        .par_iter()
        .map(|&seed| {
            let mut cfg = base.clone();
            cfg.run.seed = seed;
            let id = default_run_id(&cfg.run);
            run(&dir.join(&id), &id, cfg, true)
        })
        .collect()
}
