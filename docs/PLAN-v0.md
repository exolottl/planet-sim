# v0 plan: a village forms

Design doc (source of truth for the whole project): https://claude.ai/artifact/7NvsYgpisQck4WK6JUCJVn

v0 proves the core loop: 50 settlers with value vectors land on a generated 2D planet, survive, build huts
and have children, and every run is reproducible and measurable. It covers roadmap phases 1 and 2 plus a thin
experiment harness. There is no LLM, money, tech graph or war in v0.

## Done when

- [ ] `planet run --seed 42 --years 100 --mix communards=0.5,free_traders=0.5` finishes in under 10 s on the
      M5 Air and writes `metrics.csv`, `events.jsonl` and `run.sqlite` to `runs/<run-id>/`.
- [ ] The same seed and config produce byte-identical `metrics.csv` (checked by a test).
- [ ] A village (5 or more huts within 2 tiles of each other) forms within 20 years on at least 7 of 10 seeds,
      for the default mix.
- [ ] `planet batch --seeds 1..30 --mix ...` runs seeds in parallel and writes one summary row per run.
- [ ] Monoculture runs of at least two archetypes show a measurable difference in one metric
      (for example famine deaths or food-sharing events). This is the first philosophy result.
- [ ] The 2D viewer replays a run: map, settlers, huts, year scrubber, metrics panel.

## Decisions from the design doc's open questions

| Question | Decision | Lands in |
| --- | --- | --- |
| Are six value axes enough? | No. Add a belief dimension so philosophies such as idol worship or solipsism can exist, and religious figures can gain influence. v0 adds two axes: **Faith** (secular to devout) and **Truth** (empirical to revealed). | Axes in v0; religious figures as leaders in v2 |
| Can citizens convert outright? | Yes, as well as drift. A conversion is a jump to a new archetype vector, triggered by crisis, a charismatic figure or persuasion. | Data model in v0; triggers in v1 |
| What ends a run? | A fixed number of years. A finished run can be resumed for more years from its last snapshot. | v0 (`--years`, `planet resume`) |
| War between settlements? | Yes, together with diplomacy, borders, negotiation and bad actors. | v2, after economy and leaders |

Proposed archetypes for the new axes, to confirm with Pranav: **Idolaters** (devout, revealed truth, hierarchy,
follow a figurehead) and **Solipsists** (extreme individual, low cooperation, low trust in others' claims).

## Scope

### In v0

1. **World:** a 2D grid (default 128 x 128) from a seeded noise heightmap. Tiles: water, grassland, fertile
   land, forest, stone, mountain. Resources regrow at fixed rates.
2. **Time:** 1 tick = 1 day, 360 days a year. Metrics written once per year.
3. **Citizens:** age, sex, health, hunger, thirst, energy, inventory, home, parents, value vector (8 axes,
   -1 to +1), archetype label.
4. **Utility AI:** each tick a citizen scores and picks one action: forage, farm, fetch water, chop wood,
   build hut, rest, share food, eat, seek partner. Value axes weight the scores (see below).
5. **Life cycle:** ageing, starvation, old-age death, partnering, births. Children inherit the parents' mean
   vector plus noise (vertical spread only).
6. **Value hooks in v0** (at least these):
   - Self: probability of sharing surplus food with hungry neighbours.
   - Time: share of effort spent on farming and huts versus foraging for today.
   - Others: whether a citizen takes food from a neighbour's store when starving.
   - Nature: forest cutting versus waiting for regrowth.
   - Faith and Truth: stored and inherited only; no behaviour yet.
7. **Settlements:** detected each year by clustering huts. No buildings beyond huts and farm plots.
8. **Outputs per run** in `runs/<run-id>/`: `config.json`, `metrics.csv`, `events.jsonl`, `run.sqlite`
   (events, a snapshot every 10 years, config). `llm_cache` table created empty for later.
9. **Metrics per year:** population, births, deaths by cause, food stock, huts, settlements, wealth Gini
   (food plus huts), sharing events, thefts, archetype prevalence, mean value vector.
10. **CLI:** `planet run`, `planet batch`, `planet resume`, `planet summary`.
11. **Viewer:** web app (Vite + TypeScript + PixiJS) that loads a run's snapshots and events. A tile map,
    settler dots coloured by archetype, huts, a year scrubber and a metrics chart.

### Not in v0

Money and markets, buildings other than huts, LLM leaders, tech graph, value spread beyond inheritance,
conversion triggers, companies, war and diplomacy, god-mode nudges, 3D.

## Stack

| Part | Choice | Notes |
| --- | --- | --- |
| Engine and CLI | Rust (cargo workspace) | Not installed yet: ask `bruce` for `rustup` and stable Rust |
| Randomness | `rand_chacha` seeded per run | Never use thread or time randomness in the engine |
| Parallel batches | `rayon`, one run per thread | |
| Storage | SQLite via `rusqlite` (bundled), WAL mode, one transaction per year | |
| Viewer | Vite + TypeScript + PixiJS, pnpm | Node 24 and pnpm 12 are installed |
| Analysis | DuckDB over `runs/*/metrics.csv` | Not installed yet: ask `bruce` (`brew install duckdb`) |

## Repo layout

```
planet-sim/
  crates/engine/    world, citizens, utility AI, tick loop, metrics (no I/O)
  crates/store/     SQLite, CSV, JSONL writers and snapshot load
  crates/cli/       `planet` binary
  viewer/           2D replay viewer
  configs/          archetypes.toml, default run configs
  docs/             this plan, later plans
  runs/             run outputs (git-ignored)
```

`archetypes.toml` holds the axis definitions and archetype vectors from the design doc, plus the two new axes,
so tuning never needs a code change.

## Work split

| Step | Owner | Depends on |
| --- | --- | --- |
| 1. Install Rust toolchain and DuckDB | bruce | none |
| 2. Cargo workspace, config loading, seeded RNG, world generation | damian | 1 |
| 3. Citizens, needs, utility AI, life cycle | damian | 2 |
| 4. Store crate, CLI `run` / `resume` / `batch` / `summary`, determinism test | damian | 3 |
| 5. Snapshot JSON export format (agreed with dick before he builds on it) | damian | 2 |
| 6. Viewer: map, settlers, scrubber, metrics chart | dick | 5 |
| 7. Tuning pass: village gate on 10 seeds; first monoculture comparison | alfred with damian | 4 |
| 8. Review of engine and determinism | gordon | 4 |

## Risks for v0

- **Balance:** everyone starves or nobody does, so philosophy has no visible effect. Tune food rates on the
  default mix first, then compare monocultures.
- **Hidden non-determinism:** `HashMap` iteration order or float sums in parallel loops. Use ordered maps and
  sequential reductions in the engine.
- **Viewer scope creep:** v0 viewer is a debug tool, not the final look.
