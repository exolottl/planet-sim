// Writes fixtures/sample-run.json: a small hand-made run in the replay format, docs/snapshot-format.md
// version 1 (frozen 2026-12-13).
// Reads configs/archetypes.toml for run.axes and run.archetypes. If the format changes, change this script and src/loader.ts together.
// Deterministic: uses its own tiny seeded PRNG.
import { readFileSync, writeFileSync } from "node:fs";

let s = 42;
const rand = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 2 ** 32);
const r3 = (v) => Math.round(v * 1000) / 1000;

const W = 48, H = 32, YEARS = 60;
const TILE_TYPES = ["water", "grassland", "fertile", "forest", "stone", "mountain", "farm", "cleared"];
// Axes and archetypes come from configs/archetypes.toml, like a real run's `run.axes` / `run.archetypes`.
// Tiny reader for that file's shape only ([[axes]] / [[archetypes]] tables of strings and number arrays),
// so the viewer needs no TOML dependency.
function readArchetypesToml(text) {
  const out = { axes: [], archetypes: [] };
  let cur = null;
  for (const raw of text.split("\n")) {
    const line = raw.replace(/#.*$/, "").trim();
    if (!line) continue;
    const table = /^\[\[(\w+)\]\]$/.exec(line);
    if (table) { cur = {}; (out[table[1]] ??= []).push(cur); continue; }
    const kv = /^(\w+)\s*=\s*(.+)$/.exec(line);
    if (!kv || !cur) continue;
    const v = kv[2].trim();
    cur[kv[1]] = v.startsWith('"') ? JSON.parse(v) : v.startsWith("[") ? JSON.parse(v) : Number(v);
  }
  return out;
}
const cfg = readArchetypesToml(readFileSync(new URL("../../configs/archetypes.toml", import.meta.url), "utf8"));
const AXES = cfg.axes.map(({ id, name, neg, pos }) => ({ id, name, neg, pos }));
const ARCHETYPES = cfg.archetypes.map(({ id, name, values }) => ({ id, name, values }));
if (!AXES.length || ARCHETYPES.some((a) => a.values.length !== AXES.length)) throw new Error("configs/archetypes.toml: bad axes/archetypes");
const MIX = ["communards", "free_traders"];

// Heightmap from a few radial bumps.
const bumps = Array.from({ length: 7 }, () => [rand() * W, rand() * H, 6 + rand() * 10, 0.5 + rand() * 0.6]);
const tiles = [];
for (let y = 0; y < H; y++)
  for (let x = 0; x < W; x++) {
    let h = -0.35;
    for (const [bx, by, r, a] of bumps) h += a * Math.exp(-((x - bx) ** 2 + (y - by) ** 2) / (r * r));
    h += (rand() - 0.5) * 0.12;
    tiles.push(h < 0 ? 0 : h < 0.25 ? (rand() < 0.3 ? 2 : 1) : h < 0.5 ? 3 : h < 0.7 ? 4 : 5);
  }
const cur = tiles.slice();
const walkable = (x, y) => x >= 0 && y >= 0 && x < W && y < H && cur[y * W + x] !== 0 && cur[y * W + x] !== 5;

let cx, cy;
do { cx = Math.floor(rand() * W); cy = Math.floor(rand() * H); } while (cur[cy * W + cx] !== 1 && cur[cy * W + cx] !== 2);

const nearest = (v) => {
  let best = ARCHETYPES[0].id, bd = Infinity;
  for (const a of ARCHETYPES) { const d = a.values.reduce((s, x, i) => s + (x - v[i]) ** 2, 0); if (d < bd) { bd = d; best = a.id; } }
  return best;
};
const near = (id) => ARCHETYPES.find((a) => a.id === id).values.map((x) => r3(Math.max(-1, Math.min(1, x + (rand() - 0.5) * 0.3))));

let nextId = 1;
let citizens = Array.from({ length: 50 }, (_, i) => {
  const values = near(MIX[i % 2]);
  return { id: nextId++, x: cx, y: cy, age: 16 + Math.floor(rand() * 20), sex: i % 2 ? "m" : "f", home: null, origin: MIX[i % 2], values, health: 1, hunger: 0.2 };
});
let huts = [];
let nextHut = 1;
const frames = [], metrics = [], events = [];
events.push({ year: 0, day: 0, kind: "landing", citizens: citizens.map((c) => c.id), x: cx, y: cy });

for (let year = 0; year <= YEARS; year++) {
  const tileChanges = [];
  const setTile = (i, t) => { if (cur[i] !== t) { cur[i] = t; tileChanges.push([i, t]); } };
  let births = 0, sharing = 0, thefts = 0;
  const deaths = { starvation: 0, thirst: 0, old_age: 0, other: 0 };
  for (const c of citizens) {
    if (year > 0) for (let k = 0; k < 3; k++) {
      const nx = c.x + Math.round((rand() - 0.5) * 2), ny = c.y + Math.round((rand() - 0.5) * 2);
      if (walkable(nx, ny) && Math.abs(nx - cx) < 10 && Math.abs(ny - cy) < 8) { c.x = nx; c.y = ny; }
    }
    const i = c.y * W + c.x;
    if (cur[i] === 3 && rand() < 0.1) setTile(i, 7);
    else if ((cur[i] === 1 || cur[i] === 2) && c.values[3] > 0.2 && rand() < 0.05) setTile(i, 6);
    if (c.home === null && c.age > 18 && rand() < 0.08 && !huts.some((h) => h.x === c.x && h.y === c.y)) {
      const h = { id: nextHut++, x: c.x, y: c.y, built_year: year, settlement: null };
      huts.push(h); c.home = h.id;
      events.push({ year, day: Math.floor(rand() * 360), kind: "hut_built", hut: h.id, builder: c.id, x: c.x, y: c.y });
    }
    if (year > 0) {
      c.age++;
      c.hunger = r3(Math.max(0, Math.min(1, c.hunger + (rand() - 0.5) * 0.4 - (c.home !== null ? 0.05 : 0))));
      c.health = r3(Math.max(0.05, Math.min(1, 1 - c.hunger * 0.5 - Math.max(0, c.age - 45) * 0.02 + (rand() - 0.5) * 0.1)));
    }
    sharing += c.values[0] > 0 ? Math.floor(rand() * 4) : Math.floor(rand() * 1.5);
    thefts += rand() < (c.values[4] < 0 ? 0.05 : 0.01) ? 1 : 0;
  }
  if (year > 0) {
    citizens = citizens.filter((c) => {
      const cause = c.age > 55 && rand() < 0.08 ? "old_age" : year > 2 && rand() < 0.012 ? "starvation" : null;
      if (!cause) return true;
      deaths[cause]++;
      events.push({ year, day: Math.floor(rand() * 360), kind: "death", citizen: c.id, cause, age: c.age, x: c.x, y: c.y });
      return false;
    });
    const mothers = citizens.filter((c) => c.sex === "f" && c.age >= 18 && c.age <= 40);
    const fathers = citizens.filter((c) => c.sex === "m" && c.age >= 18);
    for (const m of mothers) if (fathers.length && rand() < 0.12) {
      const f = fathers[Math.floor(rand() * fathers.length)];
      const values = m.values.map((v, i) => r3(Math.max(-1, Math.min(1, (v + f.values[i]) / 2 + (rand() - 0.5) * 0.2))));
      const kid = { id: nextId++, x: m.x, y: m.y, age: 0, sex: rand() < 0.5 ? "f" : "m", home: m.home, origin: nearest(values), values, health: 1, hunger: 0.2 };
      citizens.push(kid); births++;
      events.push({ year, day: Math.floor(rand() * 360), kind: "birth", citizen: kid.id, parents: [m.id, f.id], x: m.x, y: m.y });
    }
  }
  // Huts whose owners all died stay; settlement = one cluster when 5+ huts exist (good enough for a fixture).
  const settlements = [];
  if (huts.length >= 5) {
    const sx = Math.round(huts.reduce((a, h) => a + h.x, 0) / huts.length), sy = Math.round(huts.reduce((a, h) => a + h.y, 0) / huts.length);
    const founded = frames.find((f) => f.settlements.length)?.year ?? year;
    if (founded === year) events.push({ year, day: 359, kind: "settlement_founded", settlement: 1, x: sx, y: sy });
    settlements.push({ id: 1, x: sx, y: sy, huts: huts.length, population: citizens.length, founded_year: founded });
    for (const h of huts) h.settlement = 1;
  }

  // Values drift a little every year (a small random walk), so some citizens' labels change over their lives.
  if (year > 0) for (const c of citizens) c.values = c.values.map((v) => r3(Math.max(-1, Math.min(1, v + (rand() - 0.5) * 0.08))));
  for (const c of citizens) c.label = nearest(c.values);
  const prevalence = {};
  for (const id of [...ARCHETYPES.map((a) => a.id)].sort()) prevalence[id] = r3(citizens.filter((c) => c.label === id).length / Math.max(1, citizens.length));
  const mean = AXES.map((_, i) => r3(citizens.reduce((a, c) => a + c.values[i], 0) / Math.max(1, citizens.length)));

  frames.push({
    year, tile_changes: tileChanges,
    citizens: citizens.slice().sort((a, b) => a.id - b.id).map((c) => ({ id: c.id, x: c.x, y: c.y, label: c.label, origin: c.origin, age: c.age, sex: c.sex, home: c.home, health: c.health, hunger: c.hunger, values: c.values })),
    huts: huts.map((h) => ({ ...h })), settlements,
  });
  metrics.push({
    year, population: citizens.length, births, deaths,
    food_stock: r3(citizens.length * (8 + rand() * 6)),
    huts: huts.length, settlements: settlements.length,
    wealth_gini: r3(0.25 + rand() * 0.15), sharing_events: sharing, thefts,
    prevalence, mean_values: mean,
  });
}
events.sort((a, b) => a.year - b.year || a.day - b.day);

const replay = {
  format: "planet-replay", version: 1,
  run: { id: "s42_communards50-free_traders50_60y", seed: 42, start_year: 0, end_year: YEARS, settlers: 50, mix: { communards: 0.5, free_traders: 0.5 }, engine_version: "fixture", axes: AXES, archetypes: ARCHETYPES },
  map: { width: W, height: H, tile_types: TILE_TYPES, tiles },
  frames, metrics, events,
};
writeFileSync(new URL("../fixtures/sample-run.json", import.meta.url), JSON.stringify(replay) + "\n");
console.log(`wrote fixtures/sample-run.json: ${frames.length} frames, ${events.length} events, final pop ${citizens.length}, huts ${huts.length}`);
