// Per-year chart on a 2D canvas: lines, or stacked bands that fill to 100% (for shares). A cursor marks the
// current year; hovering shows the values under the pointer. Click or drag to scrub.
import { hex } from "./palette";
import type { MetricRow } from "./types";

export interface Series {
  name: string;
  color: number;
  /** Shown in the hover readout. Defaults to name. */
  label?: string;
}

export interface ChartOptions {
  /** Stack series as bands; values are shares that sum to 1. */
  stacked?: boolean;
  /** Formats a value for ticks and the readout. */
  format?: (v: number) => string;
  /** Unit after a value in the readout, e.g. "people". */
  unit?: string;
}

export class MetricsChart {
  private ctx: CanvasRenderingContext2D;
  private rows: MetricRow[] = [];
  private series: Series[] = [];
  private opts: ChartOptions = {};
  private year = 0;
  private hoverX: number | null = null;
  private pad = { l: 40, r: 8, t: 8, b: 20 };
  onScrub: (year: number) => void = () => {};

  constructor(private canvas: HTMLCanvasElement, private readout?: HTMLElement) {
    this.ctx = canvas.getContext("2d")!;
    new ResizeObserver(() => this.draw()).observe(canvas);
    let down = false;
    const yearAt = (e: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      const w = rect.width - this.pad.l - this.pad.r;
      const f = Math.min(1, Math.max(0, (e.clientX - rect.left - this.pad.l) / w));
      const y0 = this.rows[0].year, y1 = this.rows[this.rows.length - 1].year;
      return Math.round(y0 + f * (y1 - y0));
    };
    canvas.addEventListener("pointerdown", (e) => { if (!this.rows.length) return; down = true; canvas.setPointerCapture(e.pointerId); this.onScrub(yearAt(e)); });
    canvas.addEventListener("pointermove", (e) => {
      if (!this.rows.length) return;
      if (down) this.onScrub(yearAt(e));
      this.hoverX = yearAt(e);
      this.draw();
    });
    canvas.addEventListener("pointerup", () => { down = false; });
    canvas.addEventListener("pointerleave", () => { this.hoverX = null; this.draw(); });
  }

  setData(rows: MetricRow[], series: Series[], opts: ChartOptions = {}): void {
    this.rows = rows;
    this.series = series;
    this.opts = opts;
    this.draw();
  }

  setYear(year: number): void {
    this.year = year;
    this.draw();
  }

  private fmt(v: number): string {
    return (this.opts.format ?? fmtNum)(v);
  }

  private draw(): void {
    const { canvas, ctx, pad, rows } = this;
    const dpr = window.devicePixelRatio || 1;
    const W = canvas.clientWidth, H = canvas.clientHeight;
    if (canvas.width !== Math.round(W * dpr) || canvas.height !== Math.round(H * dpr)) {
      canvas.width = Math.round(W * dpr);
      canvas.height = Math.round(H * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    if (rows.length < 1 || !this.series.length) { this.showReadout(null); return; }

    const css = getComputedStyle(document.documentElement);
    const grid = css.getPropertyValue("--hair").trim() || "#e1dccf";
    const muted = css.getPropertyValue("--muted").trim() || "#5f675f";
    const accent = css.getPropertyValue("--accent").trim() || "#1f6f4a";
    const stacked = !!this.opts.stacked;
    const y0 = rows[0].year, y1 = Math.max(y0 + 1, rows[rows.length - 1].year);
    let max = stacked ? 1 : 0, min = 0;
    if (!stacked)
      for (const r of rows) for (const s of this.series) {
        const v = r.values[s.name];
        if (v !== undefined) { max = Math.max(max, v); min = Math.min(min, v); }
      }
    if (max === min) max = min + 1;
    const pw = W - pad.l - pad.r, ph = H - pad.t - pad.b;
    // Round the range out to a nice step so ticks land on round numbers.
    const want = stacked ? (ph >= 56 ? 4 : 2) : Math.max(1, Math.min(4, Math.floor(ph / 18)));
    const tick = stacked ? 1 / want : niceAny((max - min) / want);
    if (!stacked) { max = Math.ceil(max / tick - 1e-9) * tick; min = Math.floor(min / tick + 1e-9) * tick; }
    const nTicks = Math.round((max - min) / tick);
    const X = (yr: number) => pad.l + ((yr - y0) / (y1 - y0)) * pw;
    const Y = (v: number) => pad.t + (1 - (v - min) / (max - min)) * ph;

    ctx.font = "11px system-ui, sans-serif";
    ctx.lineWidth = 1;
    ctx.strokeStyle = grid;
    ctx.fillStyle = muted;
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    for (let i = 0; i <= nTicks; i++) {
      const v = min + ((max - min) * i) / nTicks;
      const y = Math.round(Y(v)) + 0.5;
      ctx.beginPath(); ctx.moveTo(pad.l, y); ctx.lineTo(W - pad.r, y); ctx.stroke();
      ctx.fillText(this.fmt(v), pad.l - 6, y);
    }
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    const step = niceStep((y1 - y0) / 6);
    for (let yr = Math.ceil(y0 / step) * step; yr <= y1; yr += step) ctx.fillText(String(yr), X(yr), H - pad.b + 5);

    if (stacked) {
      // Bands from the bottom up, in series order.
      const acc = rows.map(() => 0);
      for (const s of this.series) {
        ctx.beginPath();
        rows.forEach((r, i) => { const v = acc[i] + (r.values[s.name] ?? 0); i ? ctx.lineTo(X(r.year), Y(v)) : ctx.moveTo(X(r.year), Y(v)); });
        for (let i = rows.length - 1; i >= 0; i--) ctx.lineTo(X(rows[i].year), Y(acc[i]));
        ctx.closePath();
        ctx.fillStyle = hex(s.color);
        ctx.fill();
        rows.forEach((r, i) => { acc[i] += r.values[s.name] ?? 0; });
      }
    } else {
      ctx.lineWidth = 2;
      ctx.lineJoin = "round";
      for (const s of this.series) {
        ctx.strokeStyle = hex(s.color);
        ctx.beginPath();
        let started = false;
        for (const r of rows) {
          const v = r.values[s.name];
          if (v === undefined) { started = false; continue; }
          if (started) ctx.lineTo(X(r.year), Y(v));
          else { ctx.moveTo(X(r.year), Y(v)); started = true; }
        }
        ctx.stroke();
      }
    }

    // Current year: the one thing in accent colour.
    const cx = Math.round(X(this.year)) + 0.5;
    ctx.strokeStyle = accent;
    ctx.lineWidth = 2;
    ctx.beginPath(); ctx.moveTo(cx, pad.t); ctx.lineTo(cx, pad.t + ph); ctx.stroke();

    if (this.hoverX !== null) {
      const hx = Math.round(X(this.hoverX)) + 0.5;
      ctx.strokeStyle = muted;
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath(); ctx.moveTo(hx, pad.t); ctx.lineTo(hx, pad.t + ph); ctx.stroke();
      ctx.setLineDash([]);
    }
    this.showReadout(this.hoverX);
  }

  private showReadout(year: number | null): void {
    if (!this.readout) return;
    const row = year === null ? undefined : this.rows.find((r) => r.year === year);
    if (!row) { this.readout.textContent = ""; this.readout.hidden = true; return; }
    const unit = this.opts.unit ? ` ${this.opts.unit}` : "";
    const parts = this.series
      .map((s) => ({ s, v: row.values[s.name] }))
      .filter((p) => p.v !== undefined && (!this.opts.stacked || p.v > 0))
      .map((p) => `<span><i style="background:${hex(p.s.color)}"></i>${esc(p.s.label ?? p.s.name)} <b>${this.fmt(p.v!)}</b></span>`);
    this.readout.innerHTML = `<b>Year ${row.year}</b>${parts.join("")}${parts.length === 1 ? unit : ""}`;
    this.readout.hidden = false;
  }
}

export function fmtNum(v: number): string {
  const a = Math.abs(v);
  if (a >= 1000) return `${(v / 1000).toFixed(1)}k`;
  if (a >= 10 || v === 0 || Number.isInteger(v)) return v.toFixed(0);
  return v.toFixed(2);
}

export function fmtPct(v: number): string {
  return `${Math.round(v * 100)}%`;
}

/** 1, 2 or 5 times a power of ten, at least `raw` (works below 1 too). */
function niceAny(raw: number): number {
  const p = 10 ** Math.floor(Math.log10(raw));
  for (const m of [1, 2, 5, 10]) if (m * p >= raw - 1e-12) return m * p;
  return 10 * p;
}

function niceStep(raw: number): number {
  const p = 10 ** Math.floor(Math.log10(Math.max(raw, 1)));
  for (const m of [1, 2, 5, 10]) if (m * p >= raw) return m * p;
  return 10 * p;
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}
