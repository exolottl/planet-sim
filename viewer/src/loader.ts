// The one module that knows the replay JSON format: docs/snapshot-format.md, version 1, frozen 2026-12-13,
// owned by damian-planet. When it changes, change parseRun (and scripts/make-fixture.mjs) only.
import type { Archetype, Axis, Citizen, Frame, Hut, MetricRow, Run, RunEvent, Settlement } from "./types";

export const FORMAT = "planet-replay";
export const SUPPORTED_VERSIONS = [1];

export class RunFormatError extends Error {}

export async function loadRun(url: string): Promise<Run> {
  const res = await fetch(url);
  if (!res.ok) throw new RunFormatError(`HTTP ${res.status} ${(await res.text()).slice(0, 200)}`);
  return parseRun(await res.json());
}

/** Parse a replay.json the user dropped or picked. */
export async function loadRunFromFile(file: Blob): Promise<Run> {
  let raw: unknown;
  try {
    raw = JSON.parse(await file.text());
  } catch (e) {
    throw new RunFormatError(`not valid JSON: ${e instanceof Error ? e.message : String(e)}`);
  }
  return parseRun(raw);
}

export interface RunListing {
  id: string;
  mtime: string;
  size: number;
}

/** Runs the dev server can serve from ../runs. Empty when the listing is unavailable (e.g. a static build). */
export async function listRuns(): Promise<RunListing[]> {
  try {
    const res = await fetch("/runs/index.json");
    if (!res.ok || !res.headers.get("content-type")?.includes("json")) return [];
    const list: unknown = await res.json();
    return Array.isArray(list) ? list.filter((r): r is RunListing => typeof r?.id === "string") : [];
  } catch {
    return [];
  }
}

export function runUrl(id: string): string {
  return `/runs/${id.split("/").map(encodeURIComponent).join("/")}/replay.json`;
}

type Obj = Record<string, unknown>;

const obj = (v: unknown, at: string): Obj => {
  if (typeof v !== "object" || v === null || Array.isArray(v)) throw new RunFormatError(`${at}: expected object`);
  return v as Obj;
};
const arr = (v: unknown, at: string): unknown[] => {
  if (!Array.isArray(v)) throw new RunFormatError(`${at}: expected array`);
  return v;
};
const num = (v: unknown, at: string): number => {
  if (typeof v !== "number" || !Number.isFinite(v)) throw new RunFormatError(`${at}: expected number`);
  return v;
};
const str = (v: unknown, at: string): string => {
  if (typeof v !== "string") throw new RunFormatError(`${at}: expected string`);
  return v;
};
const optNum = (v: unknown): number | null => (typeof v === "number" ? v : null);
const nums = (v: unknown, at: string): number[] => arr(v, at).map((x, i) => num(x, `${at}[${i}]`));

export function parseRun(raw: unknown): Run {
  const top = obj(raw, "file");
  if (top.format !== FORMAT) throw new RunFormatError(`not a replay file: format is ${JSON.stringify(top.format)}, expected "${FORMAT}"`);
  const version = num(top.version, "version");
  if (!SUPPORTED_VERSIONS.includes(version))
    throw new RunFormatError(`replay format version ${version} is not supported (viewer reads ${SUPPORTED_VERSIONS.join(", ")})`);

  const r = obj(top.run, "run");
  const axes: Axis[] = arr(r.axes, "run.axes").map((v, i) => {
    const a = obj(v, `run.axes[${i}]`);
    return { id: str(a.id, "axis.id"), name: str(a.name, "axis.name"), neg: str(a.neg, "axis.neg"), pos: str(a.pos, "axis.pos") };
  });
  const archetypes: Archetype[] = arr(r.archetypes, "run.archetypes").map((v, i) => {
    const a = obj(v, `run.archetypes[${i}]`);
    return { id: str(a.id, "archetype.id"), name: str(a.name, "archetype.name"), values: nums(a.values, `run.archetypes[${i}].values`) };
  });

  const m = obj(top.map, "map");
  const width = num(m.width, "map.width");
  const height = num(m.height, "map.height");
  const tileTypes = arr(m.tile_types, "map.tile_types").map((t, i) => str(t, `map.tile_types[${i}]`));
  const base = nums(m.tiles, "map.tiles");
  if (base.length !== width * height) throw new RunFormatError(`map.tiles: length ${base.length}, expected ${width * height}`);
  // Optional elevation: ignored (not an error) when missing or the wrong length, since it only shades.
  const elevation = Array.isArray(m.elevation) && m.elevation.length === width * height
    ? Float32Array.from(m.elevation, (v) => (typeof v === "number" ? v : 0)) : null;

  // Apply tile_changes cumulatively so every frame carries its full tile state (cheap at 128x128).
  let tiles: Uint8Array = Uint8Array.from(base);
  const frames: Frame[] = arr(top.frames, "frames").map((fv, i) => {
    const f = parseFrame(fv, tiles, `frames[${i}]`);
    tiles = f.tiles;
    return f;
  });
  for (let i = 1; i < frames.length; i++)
    if (frames[i].year <= frames[i - 1].year) throw new RunFormatError(`frames: year ${frames[i].year} after ${frames[i - 1].year}, expected ascending`);

  const metricNames: string[] = [];
  const metrics: MetricRow[] = arr(top.metrics, "metrics").map((rv, i) => parseMetricRow(rv, axes, metricNames, `metrics[${i}]`));
  metrics.sort((a, b) => a.year - b.year);

  const events: RunEvent[] = Array.isArray(top.events) ? top.events.map((v, i) => parseEvent(v, `events[${i}]`)) : [];

  return {
    id: str(r.id, "run.id"), seed: num(r.seed, "run.seed"),
    settlers: optNum(r.settlers),
    mix: typeof r.mix === "object" && r.mix !== null && !Array.isArray(r.mix)
      ? Object.fromEntries(Object.entries(r.mix).filter((e): e is [string, number] => typeof e[1] === "number")) : {},
    startYear: num(r.start_year, "run.start_year"), endYear: num(r.end_year, "run.end_year"),
    axes, archetypes, map: { width, height, tileTypes, elevation }, frames, metrics, metricNames, events,
  };
}

/** One replay frame object. `prev` is the full tile state before it; its `tile_changes` apply on a copy. */
export function parseFrame(fv: unknown, prev: Uint8Array, at: string): Frame {
  const f = obj(fv, at);
  const tiles = prev.slice();
  for (const [j, cv] of arr(f.tile_changes, `${at}.tile_changes`).entries()) {
    const [idx, t] = nums(cv, `${at}.tile_changes[${j}]`);
    if (idx < 0 || idx >= tiles.length) throw new RunFormatError(`${at}.tile_changes[${j}]: tile ${idx} out of range`);
    tiles[idx] = t;
  }
  const citizens: Citizen[] = arr(f.citizens, `${at}.citizens`).map((v, j) => {
    const c = obj(v, `${at}.citizens[${j}]`);
    return {
      id: num(c.id, "citizen.id"), x: num(c.x, "citizen.x"), y: num(c.y, "citizen.y"),
      label: str(c.label, `${at}.citizens[${j}].label`), origin: str(c.origin, `${at}.citizens[${j}].origin`),
      age: num(c.age, "citizen.age"), sex: str(c.sex, "citizen.sex"), home: optNum(c.home),
      health: num(c.health, `${at}.citizens[${j}].health`), hunger: num(c.hunger, `${at}.citizens[${j}].hunger`),
      values: nums(c.values, `${at}.citizens[${j}].values`),
    };
  });
  const huts: Hut[] = arr(f.huts, `${at}.huts`).map((v, j) => {
    const h = obj(v, `${at}.huts[${j}]`);
    return { id: num(h.id, "hut.id"), x: num(h.x, "hut.x"), y: num(h.y, "hut.y"), builtYear: num(h.built_year, "hut.built_year"), settlement: optNum(h.settlement) };
  });
  const settlements: Settlement[] = arr(f.settlements, `${at}.settlements`).map((v, j) => {
    const s = obj(v, `${at}.settlements[${j}]`);
    return { id: num(s.id, "settlement.id"), x: num(s.x, "settlement.x"), y: num(s.y, "settlement.y"), huts: num(s.huts, "settlement.huts"), population: num(s.population, "settlement.population"), foundedYear: num(s.founded_year, "settlement.founded_year") };
  });
  return { year: num(f.year, `${at}.year`), tiles, citizens, huts, settlements };
}

/** One metrics object. Keeps numeric columns: nested objects flatten to "parent.child", mean_values maps to
 *  axis ids. New column names are appended to `names` (first-seen order). */
export function parseMetricRow(rv: unknown, axes: Axis[], names: string[], at: string): MetricRow {
  const row = obj(rv, at);
  const values: Record<string, number> = {};
  const put = (k: string, v: unknown) => {
    if (typeof v !== "number" || !Number.isFinite(v)) return;
    values[k] = v;
    if (!names.includes(k)) names.push(k);
  };
  for (const [k, v] of Object.entries(row)) {
    if (k === "year") continue;
    if (k === "mean_values" && Array.isArray(v)) v.forEach((x, j) => put(`mean.${axes[j]?.id ?? j}`, x));
    else if (typeof v === "object" && v !== null && !Array.isArray(v)) for (const [k2, v2] of Object.entries(v)) put(`${k}.${k2}`, v2);
    else put(k, v);
  }
  return { year: num(row.year, `${at}.year`), values };
}

/** One event object: year, day and kind, with everything else kept as data. */
export function parseEvent(v: unknown, at: string): RunEvent {
  const { year, day, kind, ...data } = obj(v, at);
  return { year: num(year, `${at}.year`), day: num(day, `${at}.day`), kind: str(kind, `${at}.kind`), data };
}
