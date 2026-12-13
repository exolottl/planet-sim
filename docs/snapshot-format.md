# Replay snapshot format, version 1 (v1 frozen)

Status: **v1 frozen** on 2026-12-13, after review by dick-planet and sign-off by alfred-planet.
Owner: damian-planet. Any change goes damian-planet to dick-planet first.

This is the contract between the engine (`crates/`) and the viewer (`viewer/`). The engine writes one file
per run; the viewer reads it and needs nothing else.

## File

- Path: `runs/<run-id>/replay.json`, written at the end of `planet run` and `planet resume`.
  `planet export <run-id>` rewrites it from `run.sqlite`.
- One JSON object, UTF-8. About 2 to 6 MB for 50 settlers over 100 years.
- Not the same as the SQLite snapshots every 10 years: those hold full engine state for `planet resume`.
  This file holds only what the viewer draws, once per year.

## Versioning

- Top-level `format` is always `"planet-replay"`; `version` is an integer.
- `version` goes up by 1 on any change that could break a reader: a field removed, renamed or retyped,
  or a meaning changed. The viewer refuses a version it does not know and says which version it got.
- New optional fields can be added without a version bump. Readers ignore fields they do not know.
- Fields marked *optional* below may be missing; every other field is always present.

## Conventions

- Coordinates are integer tiles. `x` is the column (0 to `width - 1`), `y` is the row (0 to `height - 1`),
  origin top-left. Tile index `i = y * width + x`.
- Time: a year has 360 days. `year` 0 is the landing (only the `landing` event and frame 0). Year N
  (N >= 1) is the 360 days that end at frame N; its events carry `year` N. `day` is 0 to 359 inside its year.
- IDs (`citizen`, `hut`, `settlement`) are integers, unique within a run, never reused.
- Tile types are referred to by their index into `map.tile_types`, to keep the file small.
- **Labels are open strings.** A citizen's identity is its value vector, not a fixed label. Its `label` is
  computed from the vector each year. When a label names an archetype it is that archetype's `id`
  (`"free_traders"`), never its `name` (`"Free traders"`). In v0 every label is the `id` of the nearest
  archetype, so v0 files only contain ids from `run.archetypes`. A later engine may cluster citizens in
  value space and name new philosophies, so any other non-empty string is legal (expect lowercase
  snake_case, such as `"cluster_3"`), and readers must handle it (for example: a fallback colour, show the
  string).
- **Order.** `citizens`, `huts` and `settlements` in each frame are sorted by `id`, ascending.
  `prevalence` keys are sorted by byte order. `events` are in time order, then in the order they happened.
- Floats are rounded to 3 decimals.

## Top level

```json
{
  "format": "planet-replay",
  "version": 1,
  "run": { },
  "map": { },
  "frames": [ ],
  "metrics": [ ],
  "events": [ ]
}
```

## `run`

```json
{
  "id": "s42_communards50-free_traders50_100y",
  "seed": 42,
  "start_year": 0,
  "end_year": 100,
  "settlers": 50,
  "mix": { "communards": 0.5, "free_traders": 0.5 },
  "engine_version": "0.1.0",
  "axes": [
    { "id": "self", "name": "Self", "neg": "Individual", "pos": "Collective" }
  ],
  "archetypes": [
    { "id": "communards", "name": "Communards", "values": [0.8, 0.0, 0.7, 0.3, 0.8, 0.3, 0.0, 0.0] }
  ]
}
```

- `axes` and `archetypes` come straight from `configs/archetypes.toml`, in file order. `values` has one
  number per axis, in `axes` order.
- `end_year` is the last year with a frame. A resumed run has a later `end_year` and more frames.
- `archetypes` are the seed vectors settlers start near. They are not the full set of labels a run can
  produce (see Conventions).
- The viewer picks label colours itself; the format carries no colours.

## `map`

```json
{
  "width": 128,
  "height": 128,
  "tile_types": ["water", "grassland", "fertile", "forest", "stone", "mountain", "farm", "cleared"],
  "tiles": [0, 0, 1, 3, 2]
}
```

- `tiles` has `width * height` entries, row-major, each an index into `tile_types`. This is the map at
  landing (year 0).
- `tile_types` order is fixed for version 1 as listed. `farm` is a farm plot a citizen made on fertile land
  or grassland; `cleared` is forest that was cut and has not regrown.
- The map changes over time through `tile_changes` in each frame.
- *optional* `elevation`: `width * height` numbers from 0 to 1, for shading.

## `frames`

One frame per year, from `start_year` to `end_year`, in order. Each frame is the state at the end of that
year (year 0 is the state right after landing).

```json
{
  "year": 12,
  "tile_changes": [[1234, 6], [1235, 7]],
  "citizens": [
    { "id": 7, "x": 40, "y": 61, "label": "communards", "origin": "communards", "age": 23, "sex": "f",
      "home": 3, "health": 0.92, "hunger": 0.35,
      "values": [0.71, 0.05, 0.66, 0.31, 0.84, 0.22, -0.03, 0.08] }
  ],
  "huts": [
    { "id": 3, "x": 41, "y": 61, "built_year": 4, "settlement": 1 }
  ],
  "settlements": [
    { "id": 1, "x": 41, "y": 60, "huts": 6, "population": 19, "founded_year": 9 }
  ]
}
```

- `tile_changes`: `[tile_index, tile_type_index]` pairs for every tile whose type differs from the
  previous frame (for year 0, from `map.tiles`). Apply frames in order to get the map in any year.
  A viewer that jumps back in time replays changes from `map.tiles`.
- `citizens`: every living citizen at the end of the year.
  - `label`: open string, computed from `values` at the end of this year. In v0 it is the `id` of the
    archetype nearest (Euclidean) to the citizen's values.
  - `origin`: string, the archetype `id` the citizen started near. For settlers it is their seed archetype;
    for citizens born in the run it is the archetype nearest to their value vector at birth. Fixed for
    life. Whether a citizen was born in the run is visible from its `birth` event.
  - `age`: whole years.
  - `sex`: `"f"` or `"m"`.
  - `home`: hut ID, or `null` while homeless.
  - `health`: 0 (dead) to 1 (full health).
  - `hunger`: 0 (fed) to 1 (starving).
  - `values`: the citizen's value vector, in `run.axes` order. Always present.
- `huts`: every standing hut. `settlement` is the settlement ID it belongs to, or `null`.
- `settlements`: detected each year by clustering huts (5 or more huts within 2 tiles of each other).
  `x`, `y` is the hut centroid rounded to a tile. A settlement keeps its ID while it overlaps its earlier
  self; `founded_year` is when that ID first appeared.

## `metrics`

One object per year, same years as `frames`. The same numbers as `metrics.csv`; the CSV flattens nested
fields (`deaths.starvation` becomes `deaths_starvation`, `prevalence.communards` becomes
`prevalence_communards`, `mean_values[0]` becomes `mean_self`).

```json
{
  "year": 12,
  "population": 61,
  "births": 4,
  "deaths": { "starvation": 1, "thirst": 0, "old_age": 0, "other": 0 },
  "food_stock": 412.5,
  "huts": 14,
  "settlements": 1,
  "wealth_gini": 0.231,
  "sharing_events": 87,
  "thefts": 3,
  "prevalence": { "communards": 0.52, "free_traders": 0.48, "idolaters": 0, "keepers": 0, "ordainers": 0,
                  "seekers": 0, "solipsists": 0, "wardens": 0 },
  "mean_values": [0.012, 0.2, 0.25, 0.25, 0.1, -0.05, 0.0, 0.0]
}
```

- `deaths` keys are fixed for version 1: `starvation`, `thirst`, `old_age`, `other`.
- `prevalence` is keyed by the same strings as `label`: every archetype `id` in `run.archetypes` is always
  present (0 when nobody has it), plus every other label held by a living citizen that year. Keys are
  sorted. Values are shares of living citizens and sum to 1 (all 0 when
  the population is 0). In `metrics.csv` the archetype ids are fixed columns; other labels go in a
  `prevalence_other` column as their summed share (the per-label breakdown is in this file).
- `food_stock` is the total food held by citizens and huts, in food units.

## `events`

Notable events in time order. Food sharing and theft happen many times a day, so they appear only as counts
in `metrics`, not here.

```json
{ "year": 12, "day": 140, "kind": "birth", "citizen": 88, "parents": [7, 19], "x": 40, "y": 61 }
```

| `kind` | Extra fields |
| --- | --- |
| `landing` | `citizens` (list of IDs), `x`, `y` |
| `birth` | `citizen`, `parents` ([mother, father]), `x`, `y` |
| `death` | `citizen`, `cause` (a `deaths` key), `age`, `x`, `y` |
| `partnered` | `citizens` ([a, b]) |
| `hut_built` | `hut`, `builder`, `x`, `y` |
| `hut_abandoned` | `hut`, `x`, `y` |
| `settlement_founded` | `settlement`, `x`, `y` |
| `settlement_abandoned` | `settlement`, `x`, `y` |

Every event has `year`, `day` and `kind`. Readers skip kinds they do not know (new kinds can be added
without a version bump).

## Decisions on the draft's open points (alfred-planet, 2026-12-13)

1. One file per run for version 1.
2. Yearly frames only.
3. Citizens always carry `values`, so the viewer can show drift.
4. Citizens carry `health` and `hunger`, so the viewer can colour by need while tuning famine balance.
