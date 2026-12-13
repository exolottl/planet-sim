// Client for `planet serve`: the live protocol, docs/live-protocol.md, version 1 (frozen 2026-12-13, owned
// by damian-planet). Like loader.ts for the replay file, this is the one module that knows the live wire
// format; it turns messages into the viewer's own Run / Frame types using the replay parsers.
import { parseEvent, parseFrame, parseMetricRow, parseRun, RunFormatError } from "./loader";
import type { Frame, Run } from "./types";

export const LIVE_FORMAT = "planet-live";
export const LIVE_VERSIONS = [1];

export interface LiveStatus {
  playing: boolean;
  t: number;
  year: number;
  day: number;
  days_per_second: number;
  frame_every_days: number;
  max_frames_per_second: number;
  max_years: number;
  ended: boolean;
  treated: boolean;
  run_id: string;
}

/** A nudge as applied by the server (the replay `nudge` event plus `t`). */
export interface LiveNudge {
  id: number;
  t: number;
  year: number;
  day: number;
  nudge: Record<string, unknown>;
  /** Plague only: how many died. */
  died?: number;
}

export type Connection = "connecting" | "open" | "down";

type Obj = Record<string, unknown>;

export class LiveClient {
  run: Run | null = null;
  status: LiveStatus | null = null;
  /** Day within the year and days since landing of the frame on screen. */
  day = 0;
  t = 0;
  private tiles: Uint8Array | null = null;
  private source: EventSource | null = null;

  onHello: (run: Run) => void = () => {};
  onFrame: (frame: Frame) => void = () => {};
  onYear: () => void = () => {};
  onNudge: (n: LiveNudge) => void = () => {};
  onStatus: (s: LiveStatus) => void = () => {};
  onConnection: (c: Connection, detail?: string) => void = () => {};

  constructor(readonly url: string) {}

  /** Open the stream. EventSource reconnects by itself (the server asks for 2 s); each reconnect gets a fresh hello. */
  connect(): void {
    this.onConnection("connecting");
    const es = new EventSource(`${this.url}/api/stream`);
    this.source = es;
    es.onerror = () => this.onConnection("down", es.readyState === EventSource.CLOSED ? "closed" : "reconnecting");
    const on = (name: string, fn: (d: Obj) => void) =>
      es.addEventListener(name, (e) => {
        try { fn(JSON.parse((e as MessageEvent).data)); }
        catch (err) { this.onConnection("down", err instanceof Error ? err.message : String(err)); console.error(err); }
      });
    on("hello", (d) => this.hello(d));
    on("frame", (d) => this.frame(d));
    on("year", (d) => this.year(d));
    on("nudge", (d) => this.onNudge(d as unknown as LiveNudge));
    on("status", (d) => { this.status = d as unknown as LiveStatus; this.onStatus(this.status); });
  }

  close(): void {
    this.source?.close();
  }

  async control(body: Obj): Promise<void> {
    await this.post("/api/control", body);
  }

  async nudge(body: Obj): Promise<{ id: number; t: number }> {
    return (await this.post("/api/nudge", body)) as { id: number; t: number };
  }

  private async post(path: string, body: Obj): Promise<unknown> {
    let res: Response;
    try {
      res = await fetch(`${this.url}${path}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
    } catch {
      throw new Error("the live server did not answer");
    }
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error((data as Obj).error ? String((data as Obj).error) : `HTTP ${res.status}`);
    return data;
  }

  private hello(d: Obj): void {
    if (d.format !== LIVE_FORMAT) throw new RunFormatError(`not a planet-live stream: format is ${JSON.stringify(d.format)}`);
    if (!LIVE_VERSIONS.includes(Number(d.version))) throw new RunFormatError(`live protocol version ${d.version} is not supported (viewer reads ${LIVE_VERSIONS.join(", ")})`);
    const lf = d.frame as Obj;
    const years = (Array.isArray(d.years) ? d.years : []) as Obj[];
    // hello.map.tiles is the map as of hello.frame; parse the whole thing as a one-frame replay.
    const run = parseRun({
      format: "planet-replay", version: 1, run: d.run, map: d.map, frames: [lf.frame],
      metrics: years.map((y) => y.metrics), events: years.flatMap((y) => (Array.isArray(y.events) ? y.events : [])),
    });
    this.run = run;
    this.tiles = run.frames[0].tiles;
    this.day = Number(lf.day) || 0;
    this.t = Number(lf.t) || 0;
    this.status = d.status as unknown as LiveStatus;
    this.onConnection("open");
    this.onHello(run);
    this.onStatus(this.status);
  }

  private frame(d: Obj): void {
    if (!this.run || !this.tiles) return;
    // tile_changes are relative to the previous frame sent on this stream.
    const f = parseFrame(d.frame, this.tiles, "frame");
    this.tiles = f.tiles;
    this.run.frames = [f];
    this.day = Number(d.day) || 0;
    this.t = Number(d.t) || 0;
    this.onFrame(f);
  }

  private year(d: Obj): void {
    const run = this.run;
    if (!run) return;
    const row = parseMetricRow(d.metrics, run.axes, run.metricNames, "year.metrics");
    run.metrics = [...run.metrics.filter((m) => m.year !== row.year), row].sort((a, b) => a.year - b.year);
    if (Array.isArray(d.events)) run.events.push(...d.events.map((e, i) => parseEvent(e, `year.events[${i}]`)));
    run.endYear = Math.max(run.endYear, row.year);
    this.onYear();
  }
}
