// The viewer's own model of a run. Only src/loader.ts knows the on-disk replay format
// (docs/snapshot-format.md); everything else reads these types, so a format change touches the loader alone.

export interface Axis {
  id: string;
  name: string;
  neg: string;
  pos: string;
}

export interface Archetype {
  id: string;
  name: string;
  values: number[];
}

export interface Citizen {
  id: number;
  x: number;
  y: number;
  /** Open string: usually an archetype id, but any label may appear. */
  label: string;
  /** Archetype id the citizen started near. */
  origin: string;
  age: number;
  sex: string;
  home: number | null;
  /** 0 (dead) to 1 (full health). */
  health: number;
  /** 0 (fed) to 1 (starving). */
  hunger: number;
  /** Value vector in run.axes order. */
  values: number[];
}

export interface Hut {
  id: number;
  x: number;
  y: number;
  builtYear: number;
  settlement: number | null;
}

export interface Settlement {
  id: number;
  x: number;
  y: number;
  huts: number;
  population: number;
  foundedYear: number;
}

export interface Frame {
  year: number;
  /** Full tile state at the end of this year (tile_changes already applied). */
  tiles: Uint8Array;
  citizens: Citizen[];
  huts: Hut[];
  settlements: Settlement[];
}

/** One row of per-year metrics. Numeric columns only; nested values are flattened by the loader. */
export interface MetricRow {
  year: number;
  values: Record<string, number>;
}

export interface RunEvent {
  year: number;
  day: number;
  kind: string;
  /** Everything else on the event, untouched. */
  data: Record<string, unknown>;
}

export interface WorldMap {
  width: number;
  height: number;
  tileTypes: string[];
  /** Optional 0..1 height per tile (row-major), for hill shading. Null when the file has none. */
  elevation: Float32Array | null;
}

export interface Run {
  id: string;
  seed: number;
  /** Settlers at landing, when the file says. */
  settlers: number | null;
  /** Starting mix: archetype id to share of settlers. Empty when the file has none. */
  mix: Record<string, number>;
  startYear: number;
  endYear: number;
  axes: Axis[];
  archetypes: Archetype[];
  map: WorldMap;
  /** One per year, sorted ascending. */
  frames: Frame[];
  /** Sorted by year ascending. */
  metrics: MetricRow[];
  /** Numeric metric columns, in first-seen order. */
  metricNames: string[];
  events: RunEvent[];
}
