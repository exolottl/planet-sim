// Live mode UI (opened with ?live): run controls in the footer and the nudge panel on the map, for
// `planet serve`. It holds no protocol knowledge: main.ts feeds it the connection state and Status, and
// passes its actions to the LiveClient through `onControl` / `onNudge`.
import type { Connection, LiveNudge, LiveStatus } from "./live";
import type { MapView } from "./map";
import type { Archetype } from "./types";

export type NudgeType = "bounty" | "drought" | "plague" | "culture";
export type Nudge =
  | { type: "bounty"; x: number; y: number; radius: number }
  | { type: "drought"; days: number }
  | { type: "plague"; share: number }
  | { type: "culture"; x: number; y: number; radius: number; archetype: string; strength: number };
export type Control =
  | { cmd: "play" } | { cmd: "pause" } | { cmd: "step"; days: number }
  | { cmd: "speed"; days_per_second: number; frame_every_days: number } | { cmd: "stop" };

interface NudgeSpec { label: string; what: string; placed: boolean }

const NUDGES: Record<NudgeType, NudgeSpec> = {
  bounty: { label: "Bounty", what: "Refills wild food to its cap on grass, fertile land and forest inside the square.", placed: true },
  drought: { label: "Drought", what: "Wild food and wood stop regrowing for a while. Farms still ripen.", placed: false },
  plague: { label: "Plague", what: "Each living person dies with this chance (cause: other).", placed: false },
  culture: { label: "Culture", what: "Moves everyone inside the square part of the way toward an archetype's values; their labels update at once.", placed: true },
};

const SPEEDS: [number, string][] = [[90, "¼ year/s"], [180, "½ year/s"], [360, "1 year/s"], [1800, "5 years/s"], [3600, "10 years/s"], [18000, "50 years/s"]];

export const DEFAULT_LIVE_URL = "http://127.0.0.1:8787";

export class LivePanel {
  /** Set by main.ts to the live client. They may reject with a message the panel shows. */
  onControl: (c: Control) => Promise<void> = async () => {};
  onNudge: (n: Nudge) => Promise<{ id: number; t: number }> = async () => ({ id: 0, t: 0 });
  /** Called when the panel opens or closes, so map callouts can move clear of it. */
  onLayout: () => void = () => {};

  private conn: Connection = "connecting";
  private status: LiveStatus | null = null;
  private message = "";
  private log: { id: number; text: string; done: boolean }[] = [];
  private type: NudgeType = "bounty";
  private target: { x: number; y: number } | null = null;
  private radiusValue = 6;
  /** Last values of the other fields, so a re-render (status, log) never resets what was typed. */
  private vals: Record<string, string> = { days: "360", share: "20", strength: "30", archetype: "" };
  private collapsed = readCollapsed();
  private root: HTMLElement;
  private archetypes: Archetype[] = [];

  constructor(private map: MapView, private url: string) {
    this.root = document.getElementById("nudge")!;
    this.root.hidden = false;
    document.body.classList.add("live");
    this.renderControls();
    this.render();
    this.bindMap();
    this.updateInset();
  }

  /** Keep the map's fit clear of the open panel, so it never covers the people. */
  private updateInset(): void {
    this.map.insetLeft = this.collapsed ? 0 : this.root.getBoundingClientRect().width + 20;
  }

  setArchetypes(a: Archetype[]): void {
    this.archetypes = a;
    this.render();
  }

  setConnection(c: Connection, detail?: string): void {
    this.conn = c;
    if (c === "down") this.message = detail === "closed" ? "The stream closed." : "";
    this.renderControls();
    this.render();
  }

  setStatus(s: LiveStatus): void {
    const was = this.status;
    this.status = s;
    // Re-render the panel only when something it shows changed, so sliders aren't reset mid-drag.
    if (!was || was.ended !== s.ended || was.treated !== s.treated || was.playing !== s.playing) this.render();
    this.renderControls();
  }

  /** A nudge the server applied: mark it done in the log. */
  nudgeApplied(n: LiveNudge): void {
    const what = String(n.nudge.type ?? "nudge");
    const text = `#${n.id} ${what}, year ${n.year} day ${n.day}${n.died !== undefined ? `: ${n.died} died` : ""}`;
    const row = this.log.find((r) => r.id === n.id);
    if (row) { row.text = text; row.done = true; } else this.log.unshift({ id: n.id, text, done: true });
    this.log = this.log.slice(0, 4);
    this.render();
  }

  private get usable(): boolean {
    return this.conn === "open" && !!this.status && !this.status.ended;
  }

  /** Redraw the target square after a pan or zoom. */
  placeRing(): void {
    const ring = document.getElementById("nudge-ring");
    if (!ring) return;
    if (!NUDGES[this.type].placed || !this.target || this.collapsed) { ring.hidden = true; return; }
    // Radius is Chebyshev (a square of tiles), so the mark is a square.
    const tp = this.map.tilePx();
    const a = this.map.toScreen(this.target.x, this.target.y);
    const half = (this.radiusValue + 0.5) * tp;
    Object.assign(ring.style, { left: `${a.x - half}px`, top: `${a.y - half}px`, width: `${half * 2}px`, height: `${half * 2}px` });
    ring.hidden = false;
  }

  private act(p: Promise<unknown>): void {
    this.message = "";
    p.catch((e: unknown) => { this.message = e instanceof Error ? e.message : String(e); this.render(); });
  }

  private renderControls(): void {
    const el = document.getElementById("live-controls")!;
    el.hidden = false;
    const s = this.status;
    const off = this.usable ? "" : " disabled";
    let state: string;
    if (this.conn !== "open") state = `<span class="live-state off" title="Start the server with: planet serve … (see docs/live-protocol.md). The viewer retries every 2 s."><i></i>${this.conn === "connecting" ? "Connecting" : "Not connected"} · <span class="dim">${esc(this.url)}</span></span>`;
    else if (s?.ended) state = `<span class="live-state ended" title="The run is over; the server keeps showing its final state"><i></i>Run ended · replay in <code>runs/${esc(s.run_id)}/</code></span>`;
    else state = `<span class="live-state on" title="Connected to ${esc(this.url)}"><i></i>Live · ${s?.playing ? "playing" : "paused"}</span>`;
    const dps = s?.days_per_second ?? 360;
    const speeds = SPEEDS.some(([v]) => v === dps) ? SPEEDS : [...SPEEDS, [dps, `${+(dps / 360).toFixed(2)} years/s`] as [number, string]].sort((a, b) => a[0] - b[0]);
    el.innerHTML = `${state}
      <button class="btn primary" type="button" data-cmd="play"${off}>${s?.playing ? "Pause" : "Play"}</button>
      <button class="btn" type="button" data-cmd="step"${s?.playing ? " disabled" : off} title="While paused: run 30 simulated days, then show them">Step 30 days</button>
      <select data-cmd="speed" aria-label="Live speed"${off} title="How fast the simulation runs (frames on screen are capped at ${s?.max_frames_per_second ?? 30} a second)">
        ${speeds.map(([v, l]) => `<option value="${v}"${v === dps ? " selected" : ""}>${l}</option>`).join("")}</select>
      <button class="btn danger" type="button" data-cmd="stop"${off} title="End the run and write its replay files">End run</button>`;
    el.querySelector<HTMLButtonElement>("[data-cmd=play]")!.onclick = () => this.act(this.onControl({ cmd: s?.playing ? "pause" : "play" }));
    el.querySelector<HTMLButtonElement>("[data-cmd=step]")!.onclick = () => this.act(this.onControl({ cmd: "step", days: 30 }));
    el.querySelector<HTMLSelectElement>("[data-cmd=speed]")!.onchange = (e) =>
      this.act(this.onControl({ cmd: "speed", days_per_second: Number((e.target as HTMLSelectElement).value), frame_every_days: s?.frame_every_days ?? 30 }));
    el.querySelector<HTMLButtonElement>("[data-cmd=stop]")!.onclick = () => {
      if (confirm("End this run? The server stops simulating and writes the replay files. This cannot be undone.")) this.act(this.onControl({ cmd: "stop" }));
    };
  }

  private render(): void {
    this.root.classList.toggle("collapsed", this.collapsed);
    if (this.collapsed) {
      this.root.innerHTML = `<button class="btn" type="button" data-toggle title="Open the nudge panel">Nudge the run</button>`;
      this.root.querySelector<HTMLButtonElement>("[data-toggle]")!.onclick = () => this.setCollapsed(false);
      return;
    }
    const spec = NUDGES[this.type];
    const tabs = (Object.keys(NUDGES) as NudgeType[]).map((t) =>
      `<button type="button" role="radio" aria-checked="${t === this.type}" data-type="${t}">${NUDGES[t].label}</button>`).join("");
    let fields = "";
    if (spec.placed) fields += `
      <label class="nf"><span>Radius</span><input name="radius" type="range" min="1" max="64" value="${this.radiusValue}"><b data-out="radius">${this.radiusValue} tiles</b></label>
      <p class="note">${this.target ? `Centre: tile ${this.target.x}, ${this.target.y}. Click the map to move it.` : "Click the map to place the square."}</p>`;
    if (this.type === "drought") fields += `
      <label class="nf"><span>Length</span><input name="days" type="range" min="30" max="3600" step="30" value="${this.vals.days}"><b data-out="days">${fmtVal("days", +this.vals.days)}</b></label>`;
    if (this.type === "plague") fields += `
      <label class="nf"><span>Chance</span><input name="share" type="range" min="1" max="100" value="${this.vals.share}"><b data-out="share">${fmtVal("share", +this.vals.share)}</b></label>`;
    if (this.type === "culture") fields += `
      <label class="nf"><span>Toward</span><select name="archetype">${this.archetypes.map((a) => `<option value="${esc(a.id)}"${a.id === this.vals.archetype ? " selected" : ""}>${esc(a.name)}</option>`).join("")}</select></label>
      <label class="nf"><span>Strength</span><input name="strength" type="range" min="1" max="100" value="${this.vals.strength}"><b data-out="strength">${fmtVal("strength", +this.vals.strength)}</b></label>`;
    const ready = this.usable && (!spec.placed || this.target !== null);
    const s = this.status;
    const when = s && !s.playing ? "It applies on the next step or play." : "It applies at the start of the next simulated day.";
    let foot: string;
    if (this.conn !== "open") foot = "Not connected to a live server, so nudges are off. Start one with <code>planet serve</code>.";
    else if (s?.ended) foot = "The run has ended; nudges are off.";
    else if (s?.treated) foot = `<b class="treated">This run is treated</b>: it has nudges, so don't compare it with untouched experiment runs. ${when}`;
    else foot = `Any nudge marks the run <b>treated</b>: don't compare it with untouched experiment runs. ${when}`;
    this.root.innerHTML = `
      <div class="card-head"><h2>Nudge the run</h2>
        <span class="head-actions"><button class="info" type="button" popovertarget="tip-nudge" aria-label="About nudges">${INFO_SVG}</button>
        <button class="link" type="button" data-toggle title="Fold the panel away to see the map">Hide</button></span></div>
      <div class="seg" role="radiogroup" aria-label="Nudge type">${tabs}</div>
      <p class="note">${spec.what}</p>
      ${fields}
      <button class="btn primary apply" type="button"${ready ? "" : " disabled"}>Apply ${spec.label.toLowerCase()}</button>
      ${this.message ? `<p class="note error" role="status">Refused: ${esc(this.message)}</p>` : ""}
      ${this.log.length ? `<ul class="nudge-log" aria-label="Recent nudges">${this.log.map((r) => `<li class="${r.done ? "" : "pending"}">${esc(r.text)}${r.done ? "" : " · sent, waiting"}</li>`).join("")}</ul>` : ""}
      <p class="note warn">${foot}</p>
      <div id="tip-nudge" popover class="tip">A nudge is a hand-made event, applied at the start of the next simulated day. It is saved in the run's config, so the run can be replayed exactly. Runs with any nudge are marked <b>treated</b>. Radius counts tiles out from the centre in a square.</div>`;
    this.root.querySelector<HTMLButtonElement>("[data-toggle]")!.onclick = () => this.setCollapsed(true);
    for (const b of this.root.querySelectorAll<HTMLButtonElement>("[data-type]"))
      b.onclick = () => { this.type = b.dataset.type as NudgeType; this.message = ""; this.render(); this.placeRing(); };
    for (const input of this.root.querySelectorAll<HTMLInputElement>("input[type=range]"))
      input.oninput = () => {
        this.showValue(input);
        if (input.name === "radius") { this.radiusValue = Number(input.value); this.placeRing(); } else this.vals[input.name] = input.value;
      };
    const arch = this.root.querySelector<HTMLSelectElement>("[name=archetype]");
    if (arch) arch.onchange = () => { this.vals.archetype = arch.value; };
    this.root.querySelector<HTMLButtonElement>(".apply")!.onclick = () => this.apply();
  }

  private apply(): void {
    const n = this.build();
    if (!n) return;
    this.message = "";
    this.onNudge(n).then(
      ({ id }) => {
        if (!this.log.some((r) => r.id === id)) this.log.unshift({ id, text: `#${id} ${n.type}`, done: false });
        this.log = this.log.slice(0, 4);
        this.render();
      },
      (e: unknown) => { this.message = e instanceof Error ? e.message : String(e); this.render(); },
    );
  }

  private setCollapsed(v: boolean): void {
    this.collapsed = v;
    try { localStorage.setItem("planet.nudgeCollapsed", v ? "1" : "0"); } catch { /* storage may be blocked */ }
    this.render();
    this.updateInset();
    this.map.fit();
    this.placeRing();
    this.onLayout();
  }

  private showValue(input: HTMLInputElement): void {
    const out = this.root.querySelector(`[data-out=${input.name}]`);
    if (!out) return;
    out.textContent = fmtVal(input.name, Number(input.value));
  }

  private build(): Nudge | null {
    const val = (n: string) => this.root.querySelector<HTMLInputElement | HTMLSelectElement>(`[name=${n}]`)?.value ?? "";
    switch (this.type) {
      case "bounty": return this.target ? { type: "bounty", ...this.target, radius: this.radiusValue } : null;
      case "drought": return { type: "drought", days: Number(val("days")) };
      case "plague": return { type: "plague", share: Number(val("share")) / 100 };
      case "culture": return this.target ? { type: "culture", ...this.target, radius: this.radiusValue, archetype: val("archetype"), strength: Number(val("strength")) / 100 } : null;
    }
  }

  /** A click on the map (not a drag) places the square for bounty and culture. */
  private bindMap(): void {
    const mapEl = document.getElementById("map")!;
    let down: { x: number; y: number } | null = null;
    mapEl.addEventListener("pointerdown", (e) => { down = { x: e.clientX, y: e.clientY }; });
    mapEl.addEventListener("pointerup", (e) => {
      if (!down || Math.hypot(e.clientX - down.x, e.clientY - down.y) > 4 || !NUDGES[this.type].placed || this.collapsed) return;
      const r = mapEl.getBoundingClientRect();
      const t = this.map.toTile(e.clientX - r.left, e.clientY - r.top);
      if (t) { this.target = t; this.render(); this.placeRing(); }
    });
  }
}

/** Readout next to a slider. */
function fmtVal(name: string, v: number): string {
  return name === "radius" ? `${v} tiles`
    : name === "days" ? (v % 360 === 0 ? `${v / 360} year${v === 360 ? "" : "s"}` : `${v} days`)
    : name === "share" ? `${v}% die` : `${v}% of the way`;
}

function readCollapsed(): boolean {
  try { return localStorage.getItem("planet.nudgeCollapsed") === "1"; } catch { return false; }
}

const INFO_SVG = '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><circle cx="8" cy="8" r="6.6" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8 7.2v4" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><circle cx="8" cy="4.9" r="1" fill="currentColor"/></svg>';

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}
