// PixiJS map, painted like a top-down tabletop map: soft terrain, tree canopies, rocks and farm rows, huts,
// settlement rings and people. Wheel zooms, drag pans, double-click fits.
//
// Terrain is drawn in 16x16-tile chunks so a year's few tile changes only rebuild the chunks they touch.
// All texture comes from a hash of the tile position, so the same map always paints the same way.
import { Application, BlurFilter, Container, Graphics, Rectangle, Sprite, Texture } from "pixi.js";
import { SHALLOW, labelColor, mix, rampColor, tileColor } from "./palette";
import type { Citizen, Frame, Run } from "./types";

const TILE = 12; // world px per tile
const CHUNK = 16; // tiles per chunk side
const INK = 0x1f2a24;

export type ColorMode = "label" | "hunger" | "health";

/** Deterministic 0..1 noise for tile (x, y), channel k. */
function rnd(x: number, y: number, k: number): number {
  let n = Math.imul(x, 374761393) ^ Math.imul(y, 668265263) ^ Math.imul(k + 1, 2246822519);
  n = Math.imul(n ^ (n >>> 13), 1274126177);
  return ((n ^ (n >>> 16)) >>> 0) / 4294967296;
}

export class MapView {
  private app = new Application();
  private world = new Container();
  private base = new Container(); // colour field, blurred and baked into baseSprite (never on stage)
  private baseSprite = new Sprite();
  private detail = new Container(); // crisp canopies, rocks, rows
  private hutLayer = new Graphics();
  private dotLayer = new Graphics();
  private baseChunks: Graphics[] = [];
  private detailChunks: Graphics[] = [];
  private run: Run | null = null;
  private archetypeIds: string[] = [];
  private drawnTiles: Uint8Array | null = null;
  private last: { frame: Frame; next: Frame | null; t: number } | null = null;
  colorMode: ColorMode = "label";
  /** Screen pixels on the left that a floating panel covers; fit() keeps the map clear of them. */
  insetLeft = 0;
  /** When set, people with other labels fade back. */
  focusLabel: string | null = null;
  /** Called after any pan, zoom or redraw, so HTML overlays can follow the map. */
  onView: () => void = () => {};

  async init(host: HTMLElement): Promise<void> {
    await this.app.init({ resizeTo: host, backgroundAlpha: 0, antialias: true, autoDensity: true, resolution: window.devicePixelRatio || 1 });
    host.appendChild(this.app.canvas);
    this.world.addChild(this.baseSprite, this.detail, this.hutLayer, this.dotLayer);
    this.app.stage.addChild(this.world);
    this.bindPanZoom(this.app.canvas);
    this.app.renderer.on("resize", () => this.onView());
  }

  setRun(run: Run): void {
    this.run = run;
    this.archetypeIds = run.archetypes.map((a) => a.id);
    this.drawnTiles = null;
    for (const g of [...this.baseChunks, ...this.detailChunks]) g.destroy();
    this.base.removeChildren();
    this.detail.removeChildren();
    const cw = Math.ceil(run.map.width / CHUNK), ch = Math.ceil(run.map.height / CHUNK);
    this.baseChunks = Array.from({ length: cw * ch }, () => this.base.addChild(new Graphics()));
    this.detailChunks = Array.from({ length: cw * ch }, () => this.detail.addChild(new Graphics()));
    this.base.filters = [new BlurFilter({ strength: TILE * 0.26, quality: 3 })];
    this.fit();
  }

  /** Draw `frame`; with `next` and 0 < t < 1, people move part-way toward their place in `next`. */
  show(frame: Frame, next: Frame | null = null, t = 0): void {
    if (!this.run) return;
    this.last = { frame, next, t };
    if (frame.tiles !== this.drawnTiles) this.drawTerrain(frame.tiles);
    this.drawHuts(frame);
    this.drawPeople(frame, next, t);
    this.onView();
  }

  /** Citizen nearest to a screen point, within reach of its figure, or null. */
  citizenAt(frame: Frame, sx: number, sy: number): Citizen | null {
    const p = this.world.toLocal({ x: sx, y: sy });
    const reach = Math.max(TILE * 0.6, 10 / this.world.scale.x);
    let best: Citizen | null = null, bd = reach;
    for (const c of frame.citizens) {
      const [x, y] = this.personPos(c.x, c.y, c.id);
      const d = Math.hypot(x - p.x, y - p.y);
      if (d < bd) { bd = d; best = c; }
    }
    return best;
  }

  /** Screen position of the centre of tile (x, y). */
  toScreen(x: number, y: number): { x: number; y: number } {
    return this.world.toGlobal({ x: x * TILE + TILE / 2, y: y * TILE + TILE / 2 });
  }

  /** Tile under a screen point, or null when it is off the map. */
  toTile(sx: number, sy: number): { x: number; y: number } | null {
    if (!this.run) return null;
    const p = this.world.toLocal({ x: sx, y: sy });
    const x = Math.floor(p.x / TILE), y = Math.floor(p.y / TILE);
    return x >= 0 && y >= 0 && x < this.run.map.width && y < this.run.map.height ? { x, y } : null;
  }

  /** Screen pixels per tile at the current zoom. */
  tilePx(): number {
    return TILE * this.world.scale.x;
  }

  /** Screen radius of a settlement ring, for placing its label. */
  ringRadius(huts: number): number {
    return this.ringWorld(huts) * this.world.scale.x;
  }

  fit(): void {
    if (!this.run) return;
    const w = this.run.map.width * TILE, h = this.run.map.height * TILE;
    const sw = this.app.screen.width - this.insetLeft, sh = this.app.screen.height;
    const s = Math.min(sw / w, sh / h) * 0.98;
    this.world.scale.set(s);
    this.world.position.set(this.insetLeft + (sw - w * s) / 2, (sh - h * s) / 2);
    this.redrawForZoom();
  }

  // ---------- terrain ----------

  private drawTerrain(tiles: Uint8Array): void {
    const run = this.run!;
    const { width, height } = run.map;
    const cw = Math.ceil(width / CHUNK);
    const dirty = new Set<number>();
    const prev = this.drawnTiles;
    if (!prev) for (let i = 0; i < this.baseChunks.length; i++) dirty.add(i);
    else
      for (let i = 0; i < tiles.length; i++) {
        if (tiles[i] === prev[i]) continue;
        const x = i % width, y = (i / width) | 0;
        // Neighbours too: shore tint and canopy overhang read across tile edges.
        for (const [dx, dy] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1]]) {
          const nx = x + dx, ny = y + dy;
          if (nx >= 0 && ny >= 0 && nx < width && ny < height) dirty.add(((ny / CHUNK) | 0) * cw + ((nx / CHUNK) | 0));
        }
      }
    this.drawnTiles = tiles;
    if (!dirty.size) return;

    const types = run.map.tileTypes;
    const water = types.indexOf("water");
    const depth = waterDepth(tiles, width, height, water);
    for (const ci of dirty) {
      const x0 = (ci % cw) * CHUNK, y0 = ((ci / cw) | 0) * CHUNK;
      const b = this.baseChunks[ci].clear(), d = this.detailChunks[ci].clear();
      for (let y = y0; y < Math.min(y0 + CHUNK, height); y++)
        for (let x = x0; x < Math.min(x0 + CHUNK, width); x++) {
          const i = y * width + x;
          const type = types[tiles[i]];
          // Border tiles reach past the map edge so the blur has colour to pull in, not transparency.
          const m = TILE * 2;
          const l = x === 0 ? m : 1, t = y === 0 ? m : 1, r = x === width - 1 ? m : 1, btm = y === height - 1 ? m : 1;
          b.rect(x * TILE - l, y * TILE - t, TILE + l + r, TILE + t + btm).fill(this.baseColor(type, x, y, depth[i], tiles, water));
          paintDetail(d, type, x, y, depth[i]);
        }
    }
    this.bakeBase();
  }

  /** Terrain changes at most once a year: bake the blurred colour field into one texture, so panning and
   *  playback never re-run the blur. */
  private bakeBase(): void {
    const { width, height } = this.run!.map;
    const W = width * TILE, H = height * TILE;
    const old = this.baseSprite.texture;
    this.baseSprite.texture = this.app.renderer.generateTexture({
      target: this.base, frame: new Rectangle(0, 0, W, H), resolution: Math.min(2, 4096 / Math.max(W, H)), antialias: true,
    });
    if (old !== Texture.EMPTY) old.destroy(true);
  }

  private baseColor(type: string | undefined, x: number, y: number, depth: number, tiles: Uint8Array, water: number): number {
    const { width, height, elevation } = this.run!.map;
    let c: number;
    if (type === "water") c = mix(SHALLOW, tileColor("water"), Math.min(1, (depth - 1) / 3));
    else {
      c = tileColor(type);
      // A pale sandy edge where land meets water.
      const nearWater = [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => {
        const nx = x + dx, ny = y + dy;
        return nx >= 0 && ny >= 0 && nx < width && ny < height && tiles[ny * width + nx] === water;
      });
      if (nearWater && type !== "mountain") c = mix(c, 0xe9d9a6, 0.45);
    }
    const j = rnd(x, y, 0) - 0.5;
    c = j > 0 ? mix(c, 0xffffff, j * 0.12) : mix(c, 0x000000, -j * 0.14);
    if (elevation) {
      // Hill shade, lit from the top-left.
      const e = (xx: number, yy: number) => elevation[Math.min(height - 1, Math.max(0, yy)) * width + Math.min(width - 1, Math.max(0, xx))];
      const slope = (e(x - 1, y) - e(x + 1, y) + e(x, y - 1) - e(x, y + 1)) * 4;
      c = slope > 0 ? mix(c, 0xfff6dc, Math.min(0.35, slope)) : mix(c, 0x10202a, Math.min(0.4, -slope));
    }
    return c;
  }

  // ---------- huts, settlements, people ----------

  private ringWorld(huts: number): number {
    return TILE * (2.3 + Math.sqrt(huts) * 0.55);
  }

  /** World units for one screen pixel, so marks keep a readable size when zoomed out. */
  private get px(): number {
    return 1 / this.world.scale.x;
  }

  private drawHuts(frame: Frame): void {
    const g = this.hutLayer.clear();
    const px = this.px;
    for (const s of frame.settlements) {
      const cx = s.x * TILE + TILE / 2, cy = s.y * TILE + TILE / 2, r = this.ringWorld(s.huts);
      g.circle(cx, cy, r).fill({ color: 0xfffbf0, alpha: 0.16 }).stroke({ width: Math.max(1.5, 2.5 * px), color: 0xfffbf0, alpha: 0.95 });
    }
    const k = Math.max(TILE * 0.32, 4 * px);
    for (const h of frame.huts) {
      const cx = h.x * TILE + TILE / 2, cy = h.y * TILE + TILE / 2;
      g.roundRect(cx - k + k * 0.25, cy - k * 0.8 + k * 0.3, k * 2, k * 1.6, k * 0.2).fill({ color: 0x000000, alpha: 0.28 });
      g.roundRect(cx - k, cy - k * 0.8, k * 2, k * 1.6, k * 0.2).fill(0x9a6a3c).stroke({ width: Math.max(0.6, px), color: 0x3b2614 });
      g.rect(cx - k, cy - k * 0.08, k * 2, k * 0.16).fill(0xd8a86a);
    }
  }

  private personPos(x: number, y: number, id: number): [number, number] {
    // Spread people who share a tile, stable per id so figures don't jump between frames.
    const a = (id * 2.399963) % (Math.PI * 2);
    const d = TILE * 0.32 * (((id * 7919) % 97) / 97);
    return [x * TILE + TILE / 2 + Math.cos(a) * d, y * TILE + TILE / 2 + Math.sin(a) * d];
  }

  private drawPeople(frame: Frame, next: Frame | null, t: number): void {
    const nextPos = new Map<number, Citizen>();
    if (next && t > 0) for (const c of next.citizens) nextPos.set(c.id, c);
    const g = this.dotLayer.clear();
    const px = this.px;
    const crowd = frame.citizens.length > 2000 ? 0.75 : 1;
    const size = Math.max(TILE * 0.66, 12 * px) * crowd; // figure height
    const line = Math.max(0.5, 1.1 * px);
    for (const c of frame.citizens) {
      const n = nextPos.get(c.id);
      const tx = n ? c.x + (n.x - c.x) * t : c.x;
      const ty = n ? c.y + (n.y - c.y) * t : c.y;
      const [x, y] = this.personPos(tx, ty, c.id);
      const h = c.age < 16 ? size * 0.7 : size;
      const faded = this.focusLabel !== null && this.colorMode === "label" && c.label !== this.focusLabel;
      const alpha = faded ? 0.18 : 1;
      const color = this.personColor(c);
      const homeless = c.home === null;
      // Hollow figures take their colour on the outline; a pale colour (fed, healthy, wardens) gets ink instead.
      const edge = homeless ? (luma(color) > 0.8 ? INK : color) : INK;
      const hr = h * 0.2, bw = h * 0.56, bh = h * 0.5;
      const top = y - h / 2;
      g.ellipse(x + h * 0.08, y + h / 2, bw * 0.55, h * 0.12).fill({ color: 0x000000, alpha: 0.3 * alpha });
      // body
      g.roundRect(x - bw / 2, top + hr * 2 + h * 0.04, bw, bh, bw * 0.45)
        .fill({ color: homeless ? 0xfffbf0 : color, alpha })
        .stroke({ width: homeless ? line * 1.8 : line, color: edge, alpha });
      // head
      g.circle(x, top + hr, hr)
        .fill({ color: homeless ? 0xfffbf0 : color, alpha })
        .stroke({ width: homeless ? line * 1.8 : line, color: edge, alpha });
    }
  }

  private personColor(c: Citizen): number {
    if (this.colorMode === "hunger") return rampColor(c.hunger);
    if (this.colorMode === "health") return rampColor(1 - c.health);
    return labelColor(c.label, this.archetypeIds);
  }

  /** Huts and people keep a minimum screen size, so they redraw when the zoom changes. */
  private redrawForZoom(): void {
    if (this.last) {
      this.drawHuts(this.last.frame);
      this.drawPeople(this.last.frame, this.last.next, this.last.t);
    }
    this.onView();
  }

  private bindPanZoom(canvas: HTMLCanvasElement): void {
    canvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left, my = e.clientY - rect.top;
      const old = this.world.scale.x;
      const next = Math.min(40, Math.max(0.1, old * Math.exp(-e.deltaY * 0.0015)));
      this.world.position.set(mx - ((mx - this.world.x) * next) / old, my - ((my - this.world.y) * next) / old);
      this.world.scale.set(next);
      this.redrawForZoom();
    }, { passive: false });
    let drag: { x: number; y: number } | null = null;
    canvas.addEventListener("pointerdown", (e) => { drag = { x: e.clientX, y: e.clientY }; canvas.setPointerCapture(e.pointerId); });
    canvas.addEventListener("pointermove", (e) => {
      if (!drag) return;
      this.world.position.set(this.world.x + e.clientX - drag.x, this.world.y + e.clientY - drag.y);
      drag = { x: e.clientX, y: e.clientY };
      this.onView();
    });
    const end = () => { drag = null; };
    canvas.addEventListener("pointerup", end);
    canvas.addEventListener("pointercancel", end);
    canvas.addEventListener("dblclick", () => this.fit());
  }
}

function luma(c: number): number {
  return (0.2126 * ((c >> 16) & 255) + 0.7152 * ((c >> 8) & 255) + 0.0722 * (c & 255)) / 255;
}

/** Tiles to the nearest land for water tiles (1 = touching land), capped at 4; 0 for land. */
function waterDepth(tiles: Uint8Array, w: number, h: number, water: number): Uint8Array {
  const d = new Uint8Array(tiles.length);
  let frontier: number[] = [];
  for (let i = 0; i < tiles.length; i++) if (tiles[i] !== water) frontier.push(i);
  for (let step = 1; step <= 4 && frontier.length; step++) {
    const nextF: number[] = [];
    for (const i of frontier) {
      const x = i % w, y = (i / w) | 0;
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
        const nx = x + dx, ny = y + dy;
        if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
        const j = ny * w + nx;
        if (tiles[j] === water && d[j] === 0) { d[j] = step; nextF.push(j); }
      }
    }
    frontier = nextF;
  }
  for (let i = 0; i < tiles.length; i++) if (tiles[i] === water && d[i] === 0) d[i] = 5;
  return d;
}

/** Crisp painted detail for one tile: canopies, rocks, rows, stumps, tufts, ripples. */
function paintDetail(g: Graphics, type: string | undefined, x: number, y: number, depth: number): void {
  const cx = x * TILE + TILE / 2, cy = y * TILE + TILE / 2;
  const r = (k: number) => rnd(x, y, k);
  switch (type) {
    case "forest": {
      const n = r(1) < 0.55 ? 2 : 1;
      for (let k = 0; k < n; k++) {
        const ox = (r(2 + k * 3) - 0.5) * TILE * 0.6, oy = (r(3 + k * 3) - 0.5) * TILE * 0.6;
        const rad = TILE * (0.4 + r(4 + k * 3) * 0.24);
        // A few olive-gold trees for variety; kept away from every label colour so they never read as people.
        const autumn = r(20 + k) < 0.05;
        const leaf = autumn ? mix(0x6f8f34, 0x84a03c, r(9)) : mix(0x2f7034, 0x4f9a3f, r(9 + k));
        g.circle(cx + ox + rad * 0.22, cy + oy + rad * 0.28, rad).fill({ color: 0x163a1f, alpha: 0.5 });
        g.circle(cx + ox, cy + oy, rad).fill(leaf);
        g.circle(cx + ox - rad * 0.28, cy + oy - rad * 0.3, rad * 0.48).fill({ color: mix(leaf, 0xfff3c4, 0.35), alpha: 0.85 });
      }
      break;
    }
    case "stone":
    case "mountain": {
      const big = type === "mountain";
      // Sparse on stone so a quarry field reads as ground with rocks, not a pile of rocks.
      const n = big ? (r(1) < 0.7 ? 1 : 0) : r(1) < 0.35 ? 1 : 0;
      for (let k = 0; k < n; k++) {
        const ox = (r(2 + k) - 0.5) * TILE * 0.5, oy = (r(4 + k) - 0.5) * TILE * 0.5;
        const s = TILE * (big ? 0.42 + r(6 + k) * 0.12 : 0.18 + r(6 + k) * 0.12);
        const pts = [-1, -0.5, -0.3, -1, 0.6, -0.8, 1, 0, 0.6, 0.8, -0.4, 0.9].map((v, i) => (i % 2 ? cy + oy : cx + ox) + v * s * (0.85 + r(10 + i) * 0.3));
        g.poly(pts.map((v, i) => v + (i % 2 ? s * 0.3 : s * 0.25))).fill({ color: 0x000000, alpha: 0.25 });
        g.poly(pts).fill(big ? mix(0x6c655c, 0x847b70, r(7)) : mix(0x9e978a, 0xbdb6a6, r(7)));
        // Soft top-left light, not a faceted wedge.
        g.ellipse(cx + ox - s * 0.25, cy + oy - s * 0.3, s * 0.5, s * 0.32).fill({ color: 0xffffff, alpha: big ? 0.14 : 0.2 });
      }
      break;
    }
    case "farm":
      for (let k = 0; k < 3; k++) {
        const yy = y * TILE + TILE * (0.22 + k * 0.28);
        g.rect(x * TILE + 1, yy, TILE - 2, TILE * 0.09).fill({ color: 0x9a7a2e, alpha: 0.55 });
      }
      break;
    case "cleared":
      if (r(1) < 0.6) {
        const ox = (r(2) - 0.5) * TILE * 0.5, oy = (r(3) - 0.5) * TILE * 0.5;
        g.circle(cx + ox, cy + oy, TILE * 0.14).fill(0x6e4b2a).stroke({ width: 1, color: 0xc9a46a });
      }
      break;
    case "grassland":
    case "fertile":
      if (r(1) < 0.25) g.circle(cx + (r(2) - 0.5) * TILE * 0.7, cy + (r(3) - 0.5) * TILE * 0.7, TILE * 0.09).fill({ color: 0xe9f2b0, alpha: 0.7 });
      if (r(4) < 0.2) g.circle(cx + (r(5) - 0.5) * TILE * 0.7, cy + (r(6) - 0.5) * TILE * 0.7, TILE * 0.08).fill({ color: 0x3d6a2a, alpha: 0.5 });
      break;
    case "water":
      if (depth <= 2 && r(1) < 0.1) g.rect(cx - TILE * 0.3, cy, TILE * 0.6, 1).fill({ color: 0xffffff, alpha: 0.35 });
      break;
  }
}
