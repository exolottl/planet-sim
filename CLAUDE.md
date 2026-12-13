# planet-sim

A 2D planet simulation that tests how the starting mix of philosophies in a settler population shapes its
civilization over centuries. Plain code runs the world; LLM leaders come later and only advise.

- Design doc: https://claude.ai/artifact/7NvsYgpisQck4WK6JUCJVn
- Current plan: `docs/PLAN-v0.md`

## Rules

- The engine is deterministic: all randomness comes from the run's seeded `rand_chacha` stream. No time,
  thread or `HashMap`-order dependence in `crates/engine`. A test checks same seed = identical `metrics.csv`.
- `crates/engine` does no I/O. Writing files and SQLite belongs in `crates/store`.
- Tunable numbers (value axes, archetypes, rates) live in `configs/`, not in code.
- Run outputs go to `runs/` (git-ignored).

## Run and check (once the workspace exists)

    cargo build --release
    cargo test
    cargo clippy -- -D warnings
    cargo run --release -p cli -- run --seed 42 --years 100
    cd viewer && pnpm install && pnpm dev     # start in a herdr tab with hc-team serve, never in the background
