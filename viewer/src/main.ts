import "./style.css";
import fixtureUrl from "../fixtures/sample-run.json?url";
import { MetricsChart, fmtNum, fmtPct, type Series } from "./chart";
import { listRuns, loadRun, loadRunFromFile, runUrl } from "./loader";
import { LiveClient, type LiveStatus } from "./live";
import { DEFAULT_LIVE_URL, LivePanel } from "./live-ui";
import { MapView, type ColorMode } from "./map";
import { describeGroup, describeMetric } from "./metrics";
import { RAMP_STOPS, TILE_COLORS, TILE_NOTES, hex, labelColor, labelName, rampColor } from "./palette";
import type { Citizen, Frame, Run } from "./types";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const SERIES_COLORS = [0x2b3a32, 0xe5484d, 0x3e63dd, 0xf2a531, 0x8e4ec6, 0x12a594, 0xff7a1a, 0xd6409f];
const GROUP = "group:";
const FIXTURE = "";          // run picker value for the bundled fixture
const DROPPED = "\u0000drop"; // run picker value for a dropped file
const MODES: ColorMode[] = ["label", "hunger", "health"];

const map = new MapView();
const mixChart = new MetricsChart($<HTMLCanvasElement>("mix-chart"), $("mix-readout"));
const chart = new MetricsChart($<HTMLCanvasElement>("chart"), $("chart-readout"));
const scrubber = $<HTMLInputElement>("year");
const metricSelect = $<HTMLSelectElement>("metric");
const runSelect = $<HTMLSelectElement>("run");
const playBtn = $<HTMLButtonElement>("play");
const speed = $<HTMLSelectElement>("speed");
const mapEl = $("map");
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

let run: Run | null = null;
let live: LivePanel | null = null; // ?live: the live-mode panel
let liveClient: LiveClient | null = null;
let liveStatus: LiveStatus | null = null;
let synthetic = false; // the bundled sample: hand-made data, not engine output
let ids: string[] = [];
let allLabels: string[] = [];
let landingShare = new Map<string, number>();
let year = 0;
let playing = false;
let frac = 0;
let last = 0;
let hover: { x: number; y: number } | null = null;

// ---------- run selection ----------

async function main(): Promise<void> {
  await map.init(mapEl);
  map.onView = () => { placeOverlay(); live?.placeRing(); };
  bindControls();
  const params = new URLSearchParams(location.search);
  const mode = params.get("color") as ColorMode | null;
  setColorMode(mode && MODES.includes(mode) ? mode : "label", false);
  if (params.has("live")) return connectLive(params.get("live") || DEFAULT_LIVE_URL);
  const wanted = params.get("run") ?? FIXTURE;
  await refreshRunList(wanted);
  await openRun(wanted);
  const startYear = Number(params.get("year"));
  if (params.has("year") && Number.isFinite(startYear)) setYear(startYear);
}

/** Live mode: follow a `planet serve` run instead of a replay file. */
function connectLive(url: string): void {
  const client = new LiveClient(url);
  liveClient = client;
  live = new LivePanel(map, url);
  live.onLayout = placeOverlay;
  live.onControl = (c) => client.control(c);
  live.onNudge = (n) => client.nudge(n);
  runSelect.replaceChildren(new Option(`Live: ${url}`, ""));
  runSelect.disabled = true;
  $("file").closest<HTMLElement>("label")!.style.display = "none"; // live mode has no file to open
  setStatus("loading", `Connecting to the live server at ${url}…`);
  client.onConnection = (c, detail) => {
    live!.setConnection(c, detail);
    if (c === "down" && !run)
      setStatus("error", `No live server at ${url}`, "Start one with planet serve (see docs/live-protocol.md). Retrying every 2 seconds.");
  };
  client.onHello = (next) => {
    setStatus(null);
    synthetic = false;
    setRun(next);
    runSelect.replaceChildren(new Option(`Live: ${next.id}`, ""));
  };
  client.onFrame = (f) => {
    if (!run) return;
    for (const c of f.citizens) if (!allLabels.includes(c.label)) allLabels.push(c.label);
    year = f.year;
    render();
  };
  client.onYear = () => { refreshCharts(); render(); };
  client.onNudge = (n) => live!.nudgeApplied(n);
  client.onStatus = (st) => {
    liveStatus = st;
    live!.setStatus(st);
    if (run) $("run-summary").innerHTML = runSummary(run);
    $("year-of").textContent = `of ${st.max_years}`;
  };
  client.connect();
}

async function refreshRunList(selected: string): Promise<void> {
  const runs = await listRuns();
  runSelect.replaceChildren(new Option("Sample run (synthetic)", FIXTURE));
  for (const r of runs) runSelect.add(new Option(r.id, r.id));
  if (selected !== FIXTURE && !runs.some((r) => r.id === selected)) runSelect.add(new Option(`${selected} (not in runs/)`, selected));
  runSelect.value = selected;
  runSelect.title = runs.length
    ? `${runs.length} run${runs.length === 1 ? "" : "s"} found in runs/, newest first`
    : "No runs found in runs/ (or this is a static build). Run the engine, or open a replay.json.";
}

async function openRun(id: string): Promise<void> {
  const url = new URL(location.href);
  if (id === FIXTURE) url.searchParams.delete("run"); else url.searchParams.set("run", id);
  url.searchParams.delete("year");
  history.replaceState(null, "", url);
  await show(() => loadRun(id === FIXTURE ? fixtureUrl : runUrl(id)), id === FIXTURE ? "the sample run" : `runs/${id}/replay.json`, id === FIXTURE);
}

async function openFile(file: File): Promise<void> {
  const url = new URL(location.href);
  url.searchParams.delete("run");
  url.searchParams.delete("year");
  history.replaceState(null, "", url);
  let opt = [...runSelect.options].find((o) => o.value === DROPPED);
  if (!opt) { opt = new Option("", DROPPED); runSelect.add(opt); }
  opt.text = `File: ${file.name}`;
  runSelect.value = DROPPED;
  await show(() => loadRunFromFile(file), file.name);
}

async function show(load: () => Promise<Run>, source: string, isSample = false): Promise<void> {
  setStatus("loading", `Loading ${source}…`);
  try {
    const next = await load();
    synthetic = isSample;
    setStatus(null);
    setRun(next);
  } catch (e) {
    setStatus("error", `Could not open ${source}`, `${e instanceof Error ? e.message : String(e)}. Pick another run above, or drop a replay.json on the page.`);
    console.error(e);
  }
}

function setStatus(kind: "loading" | "error" | null, title = "", detail = ""): void {
  const el = $("status");
  el.hidden = kind === null;
  el.className = kind ?? "";
  el.innerHTML = kind ? `<b>${esc(title)}</b>${detail ? `<span>${esc(detail)}</span>` : ""}` : "";
  // With nothing loaded yet, panels say so instead of showing empty axes.
  document.body.classList.toggle("no-run", run === null && kind !== null);
  if (run === null && kind !== null) $("year-title").textContent = "Year";
}

function setRun(next: Run): void {
  if (playing) stop();
  run = next;
  ids = run.archetypes.map((a) => a.id);
  const extra = new Set<string>();
  for (const f of run.frames) for (const c of f.citizens) if (!ids.includes(c.label)) extra.add(c.label);
  for (const n of run.metricNames) if (n.startsWith("prevalence.") && !ids.includes(n.slice(11))) extra.add(n.slice(11));
  allLabels = [...ids, ...[...extra].sort()];
  landingShare = landingShares(run);
  map.setRun(run);
  live?.setArchetypes(run.archetypes);
  document.title = `${run.id} · Planet viewer`;
  $("run-summary").innerHTML = runSummary(run);

  refreshCharts();

  scrubber.min = String(run.frames[0]?.year ?? 0);
  scrubber.max = String(run.frames[run.frames.length - 1]?.year ?? 0);
  $("year-of").textContent = `of ${scrubber.min}–${scrubber.max}`;
  year = Number(scrubber.min);
  frac = 0;
  if (!run.frames.length) setStatus("error", "This run has no frames", "The file loaded but holds no years to show.");
  render();
}

/** Charts and the metric menu, from run.metrics. Called on load and, live, after every finished year. */
function refreshCharts(): void {
  if (!run) return;
  // Philosophy mix: stacked shares, archetypes in file order, then other labels.
  const mixSeries: Series[] = allLabels
    .filter((l) => run!.metricNames.includes(`prevalence.${l}`))
    .map((l) => ({ name: `prevalence.${l}`, color: labelColor(l, ids), label: labelName(l, run!.archetypes) }));
  mixChart.setData(run.metrics, mixSeries, { stacked: true, format: fmtPct });

  const prevMetric = metricSelect.value;
  metricSelect.replaceChildren();
  for (const n of run.metricNames) if (!n.startsWith("prevalence.")) metricSelect.add(new Option(describeMetric(n, run).title, n));
  const groups = [...new Set(run.metricNames.filter((n) => n.includes(".")).map((n) => n.split(".")[0]))];
  for (const g of groups) metricSelect.add(new Option(describeGroup(g, run).title, GROUP + g));
  const values = [...metricSelect.options].map((o) => o.value);
  metricSelect.value = values.includes(prevMetric) ? prevMetric : values.includes("population") ? "population" : values[0] ?? "";
  updateChart();
  drawTicks();
}

/** Share of each label in the landing year: from the year-0 metrics when present, else the first frame. */
function landingShares(r: Run): Map<string, number> {
  const row = r.metrics.find((m) => m.year === r.startYear);
  if (!row) return shares(r.frames[0]);
  const m = new Map<string, number>();
  for (const [k, v] of Object.entries(row.values)) if (k.startsWith("prevalence.") && v > 0) m.set(k.slice(11), v);
  return m;
}

function runSummary(r: Run): string {
  const mixParts = Object.entries(r.mix)
    .filter(([, v]) => v > 0)
    .map(([k, v]) => `<span class="chip"><i style="background:${hex(labelColor(k, ids))}"></i>${Math.round(v * 100)}% ${esc(labelName(k, r.archetypes))}</span>`);
  const landed = r.settlers !== null ? `${r.settlers} settlers landed` : "Landing mix";
  const sample = synthetic ? `<span class="chip synthetic" title="Hand-made by scripts/make-fixture.mjs to exercise the viewer; not engine output">synthetic</span>`
    : liveStatus?.treated ? `<span class="chip treated" title="Someone nudged this run, so it is not a clean experiment: don't compare it with untouched runs">treated</span>` : "";
  return `${sample}<span class="dim" title="Same seed and settings give the same run">seed ${r.seed}</span>${landed}${mixParts.length ? `: ${mixParts.join("")}` : ""}`;
}

// ---------- drawing ----------

function seriesFor(choice: string): Series[] {
  if (!run) return [];
  if (!choice.startsWith(GROUP)) return [{ name: choice, color: SERIES_COLORS[0], label: describeMetric(choice, run).title }];
  const g = choice.slice(GROUP.length);
  return run.metricNames.filter((n) => n.startsWith(g + ".")).map((name, i) => {
    const key = name.slice(g.length + 1);
    const label = g === "prevalence" ? labelName(key, run!.archetypes) : g === "mean" ? run!.axes.find((a) => a.id === key)?.name ?? key : key.replace(/_/g, " ");
    return { name, label, color: g === "prevalence" ? labelColor(key, ids) : SERIES_COLORS[i % SERIES_COLORS.length] };
  });
}

function updateChart(): void {
  if (!run) return;
  const choice = metricSelect.value;
  const info = choice.startsWith(GROUP) ? describeGroup(choice.slice(GROUP.length), run) : describeMetric(choice, run);
  const series = seriesFor(choice);
  $("metric-note").textContent = run.metrics.length ? info.note : "This run file has no per-year metrics.";
  $("metric-unit").textContent = info.unit;
  chart.setData(run.metrics, series, { format: info.format ?? fmtNum, unit: info.unit });
  $("chart-legend").innerHTML = series.length > 1
    ? series.map((s) => `<span><i style="background:${hex(s.color)}"></i>${esc(s.label ?? s.name)}</span>`).join("")
    : "";
}

function render(): void {
  if (!run) return;
  const i = frameIndex(run, year);
  if (i < 0) return;
  const frame = run.frames[i];
  // People glide between years during playback, unless the viewer asked for reduced motion.
  map.show(frame, run.frames[i + 1] ?? null, playing && !reducedMotion.matches ? frac : 0);
  scrubber.value = String(year);
  $("year-label").textContent = String(year);
  $("year-title").textContent = liveClient ? `Year ${year} · day ${liveClient.day}` : year === run.frames[0].year ? `Year ${year}: landing` : `Year ${year}`;
  mixChart.setYear(year);
  chart.setYear(year);
  renderStats(run, frame);
  renderLegend(run, frame);
  renderKey();
  renderHover(frame);
}

function renderStats(run: Run, frame: Frame): void {
  const homeless = frame.citizens.filter((c) => c.home === null).length;
  const hungry = frame.citizens.filter((c) => c.hunger >= 0.5).length;
  $("stats").innerHTML = [
    ["people", frame.citizens.length, "alive at year end"],
    ["homeless", homeless, "no hut yet"],
    ["hungry", hungry, "hunger 0.5 or more"],
    ["huts", frame.huts.length, "standing"],
    ["settlements", frame.settlements.length, "5+ huts close together"],
  ].map(([k, v, t]) => `<div title="${t}"><b>${v}</b><small>${k}</small></div>`).join("");
  // Live, this year's events arrive when it ends, so show the last finished year's.
  $("year-events").innerHTML = liveClient ? eventLine(run, run.endYear, `Year ${run.endYear}`) : eventLine(run, frame.year);
}

function eventLine(run: Run, y: number, lead = "This year"): string {
  const evs = run.events.filter((e) => e.year === y);
  if (y === run.frames[0].year) {
    const landing = evs.find((e) => e.kind === "landing");
    const n = Array.isArray(landing?.data.citizens) ? landing!.data.citizens.length : run.frames[0].citizens.length;
    return `${lead}: ${n} settlers landed.`;
  }
  if (!evs.length) return `${lead}: nothing notable happened.`;
  const count = (k: string) => evs.filter((e) => e.kind === k).length;
  const parts: string[] = [];
  const births = count("birth");
  if (births) parts.push(`${births} born`);
  const deaths = evs.filter((e) => e.kind === "death");
  if (deaths.length) {
    const by = new Map<string, number>();
    for (const d of deaths) { const c = String(d.data.cause ?? "other").replace(/_/g, " "); by.set(c, (by.get(c) ?? 0) + 1); }
    parts.push(`${deaths.length} died (${[...by].map(([c, n]) => `${n} ${c}`).join(", ")})`);
  }
  const pairs = count("partnered");
  if (pairs) parts.push(`${pairs} new couple${pairs > 1 ? "s" : ""}`);
  const built = count("hut_built"), lost = count("hut_abandoned");
  if (built) parts.push(`${built} hut${built > 1 ? "s" : ""} built`);
  if (lost) parts.push(`${lost} hut${lost > 1 ? "s" : ""} abandoned`);
  const nudges = count("nudge");
  if (nudges) parts.push(`<em class="lost">${nudges} nudge${nudges > 1 ? "s" : ""}</em>`);
  const sf = count("settlement_founded"), sa = count("settlement_abandoned");
  if (sf) parts.push(`<em class="found">${sf} settlement${sf > 1 ? "s" : ""} founded</em>`);
  if (sa) parts.push(`<em class="lost">${sa} settlement${sa > 1 ? "s" : ""} abandoned</em>`);
  return `${lead}: ${parts.join(" · ")}.`;
}

function shares(frame: Frame | undefined): Map<string, number> {
  const m = new Map<string, number>();
  if (!frame?.citizens.length) return m;
  for (const c of frame.citizens) m.set(c.label, (m.get(c.label) ?? 0) + 1);
  for (const [k, v] of m) m.set(k, v / frame.citizens.length);
  return m;
}

function renderLegend(run: Run, frame: Frame): void {
  const counts = new Map<string, number>();
  for (const c of frame.citizens) counts.set(c.label, (counts.get(c.label) ?? 0) + 1);
  const total = frame.citizens.length;
  const el = $("legend");
  // Labels nobody holds now or held at landing collapse into one grey line, to keep the list short.
  const shown = allLabels.filter((l) => (counts.get(l) ?? 0) > 0 || (landingShare.get(l) ?? 0) > 0);
  const empty = allLabels.filter((l) => !shown.includes(l));
  el.innerHTML = shown.map((l) => {
    const n = counts.get(l) ?? 0;
    const share = total ? n / total : 0;
    const d = Math.round((share - (landingShare.get(l) ?? 0)) * 100);
    const delta = !n && !landingShare.get(l) ? "" : d === 0 ? "±0" : `${d > 0 ? "+" : "−"}${Math.abs(d)} pts`;
    const known = ids.includes(l);
    const focus = map.focusLabel === l ? " focus" : "";
    return `<li class="${n ? "" : "zero"}${focus}" data-label="${esc(l)}">${figure(labelColor(l, ids))}<span>${esc(labelName(l, run.archetypes))}${known ? "" : ` <small title="Not an archetype: a label the engine named itself">new label</small>`}</span><b>${n}</b><small>${Math.round(share * 100)}%</small><small class="delta ${d > 0 ? "up" : d < 0 ? "down" : ""}">${delta}</small></li>`;
  }).join("") + (empty.length
    ? `<li class="nobody">Nobody holds: ${empty.map((l) => `<span>${figure(labelColor(l, ids), true)}${esc(labelName(l, run.archetypes))}</span>`).join(" ")}</li>`
    : "");
}

function renderKey(): void {
  const mode = map.colorMode;
  let people: string;
  if (mode === "label") people = `<div class="key-row">${figure(0x1fb6d9)}<span>a person; colour = philosophy label</span></div>`;
  else {
    const [a, b] = mode === "hunger" ? ["fed", "starving"] : ["healthy", "near death"];
    const scale = mode === "hunger" ? ["0", "1"] : ["1", "0"];
    people = `<div class="key-row"><span class="ramp" style="background:linear-gradient(90deg,${RAMP_STOPS.map(hex).join(",")})"></span></div>
      <div class="key-row ramp-ends"><span>${a} (${scale[0]})</span><span>${mode} of each person</span><span>${b} (${scale[1]})</span></div>`;
  }
  const types = run?.map.tileTypes ?? Object.keys(TILE_COLORS);
  $("map-key").innerHTML = `${people}
    <div class="key-row">${figure(0x8a8f87, true)}<span>small = child (under 16)</span>${figure(0x8a8f87, false, true)}<span>hollow = no home</span></div>
    <div class="key-row"><i class="hut"></i><span>hut</span><i class="ring"></i><span>settlement (5+ huts within 2 tiles)</span></div>
    <div class="key-row terrain">${types.map((t) => `<span><i style="background:${hex(TILE_COLORS[t] ?? 0xff00ff)}"></i>${esc(TILE_NOTES[t] ?? t)}</span>`).join("")}</div>`;
}

function renderHover(frame: Frame): void {
  const el = $("hover");
  const c = hover && run ? map.citizenAt(frame, hover.x, hover.y) : null;
  if (!c || !run || !hover) { el.hidden = true; return; }
  el.innerHTML = hoverCard(run, c);
  el.hidden = false;
  const wrap = $("map-wrap").getBoundingClientRect();
  const w = el.offsetWidth, h = el.offsetHeight;
  el.style.left = `${Math.min(hover.x + 16, wrap.width - w - 12)}px`;
  el.style.top = `${Math.min(hover.y + 16, wrap.height - h - 12)}px`;
}

function hoverCard(run: Run, c: Citizen): string {
  const arch = run.archetypes.find((a) => a.id === c.label);
  const drifted = c.origin !== c.label;
  const origin = labelName(c.origin, run.archetypes);
  // Meters use the map's need ramp at their value, so the card and the Hunger/Health colours agree.
  const bar = (v: number, need: number) => `<span class="meter"><span style="width:${Math.round(v * 100)}%;background:${hex(rampColor(need))}"></span></span>`;
  const axes = run.axes.map((a, k) => {
    const v = c.values[k] ?? 0, t = arch?.values[k];
    const pos = (x: number) => `${((x + 1) / 2) * 100}%`;
    return `<div class="axis-row"><span class="ax-name">${esc(a.name)}</span><span class="ax-end">${esc(a.neg)}</span><span class="ax-track">${t !== undefined ? `<span class="ax-arch" style="left:${pos(t)}"></span>` : ""}<span class="ax-dot" style="left:${pos(v)};background:${hex(labelColor(c.label, ids))}"></span></span><span class="ax-end">${esc(a.pos)}</span></div>`;
  }).join("");
  return `<div class="hv-head">${figure(labelColor(c.label, ids), false, c.home === null)}<b>${esc(labelName(c.label, run.archetypes))}</b><span class="dim">person #${c.id}</span></div>
    <p class="dim">${drifted ? `Started as ${esc(origin)}; values have since drifted closest to ${esc(labelName(c.label, run.archetypes))}.` : `Still nearest to ${esc(origin)}, the label they started with.`}</p>
    <div class="hv-facts"><span>age ${c.age}</span><span>${c.sex === "f" ? "female" : c.sex === "m" ? "male" : esc(c.sex)}</span><span>${c.home === null ? "no home" : `lives in hut ${c.home}`}</span></div>
    <div class="hv-need"><span>health</span>${bar(c.health, 1 - c.health)}<b>${c.health.toFixed(2)}</b><span>hunger</span>${bar(c.hunger, c.hunger)}<b>${c.hunger.toFixed(2)}</b></div>
    <div class="hv-values"><div class="dim">Values, −1 to +1. Dot = this person${arch ? `; line = ${esc(arch.name)} archetype` : ""}.</div>${axes}</div>`;
}

/** Settlement labels, placed over the map in screen space so they stay readable at any zoom. */
function placeOverlay(): void {
  const el = $("overlay");
  const i = run ? frameIndex(run, year) : -1;
  if (!run || i < 0) { el.innerHTML = ""; return; }
  const sets = run.frames[i].settlements;
  const W = el.clientWidth;
  // Floating panels over the map (the live nudge panel), in overlay coordinates.
  const host = el.getBoundingClientRect();
  const blocked = [...document.querySelectorAll<HTMLElement>("#nudge:not([hidden])")].map((n) => {
    const b = n.getBoundingClientRect();
    return { left: b.left - host.left, right: b.right - host.left, top: b.top - host.top, bottom: b.bottom - host.top };
  });
  const brief = sets.length > 8;
  el.innerHTML = sets.map((s) => {
    const p = map.toScreen(s.x, s.y);
    const r = map.ringRadius(s.huts);
    const isNew = s.foundedYear === run!.frames[i].year;
    const text = brief ? `${s.id}` : `<b>Settlement ${s.id}</b> · ${s.huts} huts · ${s.population} people${isNew ? " · <em>new this year</em>" : ""}`;
    // Beside the ring, never over it, so the callout hides no one: on the side with room, joined to the
    // ring's edge by a short leader. Width is estimated at about 6px per character.
    const w = brief ? 24 : 16 + text.replace(/<[^>]+>/g, "").length * 6;
    const H = el.clientHeight;
    const y = Math.min(H - 14, Math.max(14, p.y));
    // Pick a side with room that doesn't run under a floating panel (the live nudge panel); else go below.
    const fits = (x0: number, top: number) => x0 >= 4 && x0 + w <= W - 4 && !blocked.some((b) => x0 < b.right && x0 + w > b.left && top - 12 < b.bottom && top + 12 > b.top);
    const sides = [{ right: true, x0: p.x + r + 12 }, { right: false, x0: p.x - r - 12 - w }];
    const pick = sides.find((o) => fits(o.x0, y));
    if (!pick) {
      const top = Math.min(H - 14, p.y + r + 16);
      return `<div class="callout${isNew ? " new" : ""}" style="left:${Math.max(4, Math.min(W - w - 4, p.x - w / 2))}px;top:${top}px">${text}</div>`;
    }
    const right = pick.right;
    const edge = right ? p.x + r : p.x - r;
    const box = pick.x0;
    return `<div class="leader" style="left:${Math.min(edge, edge + (right ? 0 : -12))}px;top:${y}px;width:12px"></div>`
      + `<div class="callout${isNew ? " new" : ""}" style="left:${Math.max(4, Math.min(W - w - 4, box))}px;top:${y}px">${text}</div>`;
  }).join("");
}

/** Year ticks above the scrubber: settlements founded / abandoned, and starvation deaths per year. */
function drawTicks(): void {
  const canvas = $<HTMLCanvasElement>("ticks");
  const ctx = canvas.getContext("2d")!;
  const dpr = window.devicePixelRatio || 1;
  const W = canvas.clientWidth, H = canvas.clientHeight;
  canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, W, H);
  if (!run || run.frames.length < 2) return;
  const y0 = run.frames[0].year, y1 = run.frames[run.frames.length - 1].year;
  const thumb = 8; // range inputs inset the track by about half a thumb
  const X = (y: number) => thumb + ((y - y0) / Math.max(1, y1 - y0)) * (W - thumb * 2);
  let maxStarve = 0;
  for (const m of run.metrics) maxStarve = Math.max(maxStarve, m.values["deaths.starvation"] ?? 0);
  ctx.fillStyle = "#b4232c";
  if (maxStarve > 0)
    for (const m of run.metrics) {
      const v = m.values["deaths.starvation"] ?? 0;
      if (v > 0) { const h = 2 + (v / maxStarve) * (H - 4); ctx.fillRect(X(m.year) - 1.5, H - h, 3, h); }
    }
  for (const e of run.events) {
    if (e.kind !== "settlement_founded" && e.kind !== "settlement_abandoned") continue;
    const x = X(e.year);
    ctx.fillStyle = e.kind === "settlement_founded" ? "#1f2a24" : "#a3a79f";
    ctx.beginPath(); ctx.moveTo(x, 1); ctx.lineTo(x + 4, 8); ctx.lineTo(x - 4, 8); ctx.closePath(); ctx.fill();
  }
}

// ---------- controls ----------

function setColorMode(mode: ColorMode, sync = true): void {
  map.colorMode = mode;
  for (const b of document.querySelectorAll<HTMLButtonElement>(".seg button")) b.setAttribute("aria-checked", String(b.dataset.mode === mode));
  if (sync) {
    const url = new URL(location.href);
    if (mode === "label") url.searchParams.delete("color"); else url.searchParams.set("color", mode);
    history.replaceState(null, "", url);
  }
  render();
}

function setYear(y: number): void {
  if (liveClient) return; // live mode follows the server's clock
  year = Math.min(Number(scrubber.max), Math.max(Number(scrubber.min), y));
  frac = 0;
  render();
  syncYearParam();
}

/** Keep ?year= in the address bar so a view can be linked or screenshotted. */
function syncYearParam(): void {
  const url = new URL(location.href);
  if (year === Number(scrubber.min)) url.searchParams.delete("year"); else url.searchParams.set("year", String(year));
  history.replaceState(null, "", url);
}

function tick(now: number): void {
  if (!playing) return;
  const dt = last ? (now - last) / 1000 : 0;
  last = now;
  frac += dt * Number(speed.value);
  while (frac >= 1) {
    frac -= 1;
    if (year >= Number(scrubber.max)) { stop(); return; }
    year++;
  }
  render();
  requestAnimationFrame(tick);
}

function setPlayLabel(): void {
  $("play-text").textContent = playing ? "Pause" : "Play";
  $("play-icon").setAttribute("d", playing ? "M3.5 2.5h3.2v11H3.5zM9.3 2.5h3.2v11H9.3z" : "M4 2.5v11l9-5.5z");
}

function stop(): void {
  playing = false;
  setPlayLabel();
  frac = 0;
  render();
  syncYearParam();
}

function toggle(): void {
  if (!run || liveClient) return;
  if (playing) return stop();
  if (year >= Number(scrubber.max)) year = Number(scrubber.min);
  playing = true;
  last = 0;
  setPlayLabel();
  requestAnimationFrame(tick);
}

function bindControls(): void {
  runSelect.addEventListener("change", () => { if (runSelect.value !== DROPPED) void openRun(runSelect.value); });
  runSelect.addEventListener("focus", () => { if (runSelect.value !== DROPPED) void refreshRunList(runSelect.value); });
  metricSelect.addEventListener("change", updateChart);
  for (const b of document.querySelectorAll<HTMLButtonElement>(".seg button"))
    b.addEventListener("click", () => setColorMode(b.dataset.mode as ColorMode));
  scrubber.addEventListener("input", () => setYear(Number(scrubber.value)));
  chart.onScrub = setYear;
  mixChart.onScrub = setYear;
  playBtn.addEventListener("click", toggle);
  new ResizeObserver(drawTicks).observe($("ticks"));

  const legend = $("legend");
  legend.addEventListener("pointerover", (e) => {
    const li = (e.target as HTMLElement).closest<HTMLElement>("li[data-label]");
    const l = li?.dataset.label ?? null;
    if (l !== map.focusLabel) { map.focusLabel = l; render(); }
  });
  legend.addEventListener("pointerleave", () => { map.focusLabel = null; render(); });

  mapEl.addEventListener("pointermove", (e) => {
    const r = mapEl.getBoundingClientRect();
    hover = { x: e.clientX - r.left, y: e.clientY - r.top };
    if (run) { const i = frameIndex(run, year); if (i >= 0) renderHover(run.frames[i]); }
  });
  mapEl.addEventListener("pointerleave", () => { hover = null; $("hover").hidden = true; });

  // Info tips open next to their button.
  for (const tip of document.querySelectorAll<HTMLElement>("[popover]")) {
    tip.addEventListener("beforetoggle", (e) => {
      if ((e as ToggleEvent).newState !== "open") return;
      const btn = document.querySelector<HTMLElement>(`[popovertarget="${tip.id}"]`);
      if (!btn) return;
      const r = btn.getBoundingClientRect();
      tip.style.top = `${r.bottom + 6}px`;
      tip.style.left = `${Math.max(12, r.right - 300)}px`;
    });
  }

  window.addEventListener("keydown", (e) => {
    if (e.target instanceof HTMLSelectElement || e.target instanceof HTMLInputElement) return;
    if (e.key === " ") { e.preventDefault(); toggle(); }
    else if (e.key === "ArrowRight") setYear(year + 1);
    else if (e.key === "ArrowLeft") setYear(year - 1);
  });

  // Drag and drop a replay.json anywhere on the page.
  const drop = $("drop");
  let depth = 0;
  const hasFiles = (e: DragEvent) => e.dataTransfer?.types.includes("Files") ?? false;
  window.addEventListener("dragenter", (e) => { if (hasFiles(e)) { depth++; drop.hidden = false; } });
  window.addEventListener("dragleave", () => { if (--depth <= 0) { depth = 0; drop.hidden = true; } });
  window.addEventListener("dragover", (e) => { if (hasFiles(e)) e.preventDefault(); });
  window.addEventListener("drop", (e) => {
    e.preventDefault();
    depth = 0;
    drop.hidden = true;
    const file = e.dataTransfer?.files[0];
    if (file) void openFile(file);
  });
  $<HTMLInputElement>("file").addEventListener("change", (e) => {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file) void openFile(file);
    input.value = "";
  });
}

// ---------- helpers ----------

/** Index of the last frame at or before `year`, or -1. */
function frameIndex(run: Run, year: number): number {
  let lo = 0, hi = run.frames.length - 1, ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (run.frames[mid].year <= year) { ans = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return ans;
}

/** The person glyph used on the map, as inline SVG for keys and rows. */
function figure(color: number, small = false, hollow = false): string {
  const s = small ? 0.72 : 1;
  const fill = hollow ? "#fffbf0" : hex(color);
  const pale = (0.2126 * ((color >> 16) & 255) + 0.7152 * ((color >> 8) & 255) + 0.0722 * (color & 255)) / 255 > 0.8;
  const stroke = hollow && !pale ? hex(color) : "#1f2a24";
  const sw = hollow ? 1.8 : 1;
  return `<svg class="fig" viewBox="0 0 12 16" width="${12 * s}" height="${16 * s}" aria-hidden="true"><circle cx="6" cy="4" r="3" fill="${fill}" stroke="${stroke}" stroke-width="${sw}"/><rect x="1.8" y="7.6" width="8.4" height="7.4" rx="3.6" fill="${fill}" stroke="${stroke}" stroke-width="${sw}"/></svg>`;
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

main().catch((err: unknown) => {
  setStatus("error", "The viewer failed to start", err instanceof Error ? err.message : String(err));
  console.error(err);
});
