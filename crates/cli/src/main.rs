//! `planet`: run, resume, batch, summarise and export simulation runs.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use engine::config::RunConfig;
use store::{default_run_id, Summary};

mod serve;

#[derive(Parser)]
#[command(
    name = "planet",
    about = "Planet sim: how philosophies shape a civilization",
    version
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone)]
struct Common {
    /// Simulation parameters.
    #[arg(long, default_value = "configs/default.toml")]
    config: PathBuf,
    /// Value axes and archetypes.
    #[arg(long, default_value = "configs/archetypes.toml")]
    archetypes: PathBuf,
    /// Folder for run outputs.
    #[arg(long, default_value = "runs")]
    runs: PathBuf,
    /// Years to simulate.
    #[arg(long, default_value_t = 100)]
    years: u32,
    /// Starting mix, e.g. communards=0.5,free_traders=0.5. Default: every archetype in equal shares.
    #[arg(long)]
    mix: Option<String>,
    /// Overwrite an existing run folder.
    #[arg(long)]
    force: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run one simulation.
    Run {
        #[arg(long, required_unless_present = "from")]
        seed: Option<u64>,
        /// Replay a run from its config.json (for example a served run, nudges included). The other
        /// config flags are ignored; the run's seed, mix and years come from the file.
        #[arg(long)]
        from: Option<PathBuf>,
        /// Run id (folder name under --runs). Default: built from seed, mix and years.
        #[arg(long)]
        id: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Run one simulation live for browser viewers: play, pause, speed, step and nudges over HTTP on
    /// 127.0.0.1 (docs/live-protocol.md). Start it in a herdr tab with hc-team serve, not in the background.
    Serve {
        #[arg(long)]
        seed: u64,
        /// Run id (folder name under --runs). Default: built from seed, mix and years, plus "_live".
        #[arg(long)]
        id: Option<String>,
        #[arg(long, default_value_t = 8787)]
        port: u16,
        /// Another browser origin allowed to call the server (localhost and 127.0.0.1 always are).
        #[arg(long)]
        allow_origin: Vec<String>,
        /// --years is the length of the run: it ends there.
        #[command(flatten)]
        common: Common,
    },
    /// Continue a finished run for more years from its last snapshot.
    Resume {
        /// Run id or path to the run folder.
        run: String,
        #[arg(long)]
        years: u32,
        #[arg(long, default_value = "runs")]
        runs: PathBuf,
    },
    /// Run many seeds in parallel and write one summary row per run.
    Batch {
        /// Seed range, e.g. 1..30 (inclusive) or a list 1,2,5.
        #[arg(long)]
        seeds: String,
        /// Batch name (folder under --runs). Default: built from mix and years.
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Print a run's summary.
    Summary {
        run: String,
        #[arg(long, default_value = "runs")]
        runs: PathBuf,
    },
    /// Rewrite a run's metrics.csv, events.jsonl, replay.json and summary.json from run.sqlite.
    Export {
        run: String,
        #[arg(long, default_value = "runs")]
        runs: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Run {
            seed,
            from,
            id,
            common,
        } => {
            let cfg = match from {
                Some(path) => store::load_full_config(&path)?,
                None => load(&common, seed.expect("clap requires seed without --from"))?,
            };
            let id = id.unwrap_or_else(|| default_run_id(&cfg.run));
            let dir = common.runs.join(&id);
            let start = Instant::now();
            let summary = store::run(&dir, &id, cfg, common.force)?;
            print_summary(&summary);
            eprintln!(
                "wrote {} in {:.2}s",
                dir.display(),
                start.elapsed().as_secs_f64()
            );
        }
        Cmd::Serve {
            seed,
            id,
            port,
            allow_origin,
            common,
        } => {
            let cfg = load(&common, seed)?;
            let id = id.unwrap_or_else(|| format!("{}_live", default_run_id(&cfg.run)));
            let dir = common.runs.join(&id);
            serve::serve(serve::ServeOpts {
                max_years: cfg.run.years,
                cfg,
                id,
                dir,
                force: common.force,
                port,
                allow_origins: allow_origin,
            })?;
        }
        Cmd::Resume { run, years, runs } => {
            let dir = run_dir(&runs, &run);
            let start = Instant::now();
            let summary = store::resume(&dir, years)?;
            print_summary(&summary);
            eprintln!(
                "resumed {} in {:.2}s",
                dir.display(),
                start.elapsed().as_secs_f64()
            );
        }
        Cmd::Batch {
            seeds,
            name,
            common,
        } => batch(&seeds, name, &common)?,
        Cmd::Summary { run, runs } => {
            let path = run_dir(&runs, &run).join("summary.json");
            let text =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            print!("{text}");
        }
        Cmd::Export { run, runs } => {
            let dir = run_dir(&runs, &run);
            let summary = store::RunStore::open(&dir)?.export()?;
            print_summary(&summary);
            eprintln!("exported {}", dir.display());
        }
    }
    Ok(())
}

fn run_dir(runs: &Path, run: &str) -> PathBuf {
    let p = PathBuf::from(run);
    if p.join("run.sqlite").exists() {
        p
    } else {
        runs.join(run)
    }
}

fn load(common: &Common, seed: u64) -> Result<engine::FullConfig> {
    let mix = match &common.mix {
        Some(text) => parse_mix(text)?,
        None => store::load_space(&common.archetypes)?
            .archetypes
            .iter()
            .map(|a| (a.id.clone(), 1.0))
            .collect(),
    };
    store::load_config(
        &common.config,
        &common.archetypes,
        RunConfig {
            seed,
            years: common.years,
            mix,
            nudges: Vec::new(),
        },
    )
}

fn parse_mix(text: &str) -> Result<BTreeMap<String, f64>> {
    let mut mix = BTreeMap::new();
    for part in text.split(',').filter(|p| !p.trim().is_empty()) {
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| anyhow!("bad mix entry {part:?}, expected id=share"))?;
        let v: f64 = v
            .trim()
            .parse()
            .with_context(|| format!("bad share in {part:?}"))?;
        if mix.insert(k.trim().to_string(), v).is_some() {
            bail!("archetype {k:?} listed twice in mix");
        }
    }
    Ok(mix)
}

fn parse_seeds(text: &str) -> Result<Vec<u64>> {
    if let Some((a, b)) = text.split_once("..") {
        let a: u64 = a.trim().parse()?;
        let b: u64 = b.trim().trim_start_matches('=').parse()?;
        if b < a {
            bail!("empty seed range {text}");
        }
        return Ok((a..=b).collect());
    }
    text.split(',')
        .map(|s| s.trim().parse::<u64>().map_err(Into::into))
        .collect()
}

fn batch(seeds: &str, name: Option<String>, common: &Common) -> Result<()> {
    let seeds = parse_seeds(seeds)?;
    let first = load(common, seeds[0])?;
    let name = name.unwrap_or_else(|| {
        let id = default_run_id(&first.run);
        format!(
            "batch_{}",
            id.split_once('_').map_or(id.as_str(), |(_, rest)| rest)
        )
    });
    let dir = common.runs.join(&name);
    if dir.exists() && !common.force {
        bail!(
            "{} already exists (pass --force to overwrite)",
            dir.display()
        );
    }
    fs::create_dir_all(&dir)?;
    let start = Instant::now();
    let results = store::batch(&dir, &first, &seeds)?;
    let mut rows = vec![Summary::CSV_HEADER.to_string()];
    for r in &results {
        rows.push(r.csv_row());
    }
    let path = dir.join("summary.csv");
    fs::write(&path, rows.join("\n") + "\n")?;
    println!("{}", rows.join("\n"));
    eprintln!(
        "{} runs in {:.2}s, wrote {}",
        seeds.len(),
        start.elapsed().as_secs_f64(),
        path.display()
    );
    Ok(())
}

fn print_summary(s: &Summary) {
    println!("{}", serde_json::to_string_pretty(s).unwrap_or_default());
}
