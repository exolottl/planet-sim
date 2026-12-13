// Viewer-only colours (the replay format carries none). Known archetype ids get fixed colours; other
// labels get a fallback colour by position in the run's archetype list, or by a hash of the label when it
// is not in that list, so new archetypes and free-form labels render without a viewer change.

/** Painted terrain base colours. The map jitters these per tile; the legend shows them as they are. */
export const TILE_COLORS: Record<string, number> = {
  water: 0x1f7f9c,
  grassland: 0x86b84e,
  fertile: 0xa6cc55,
  forest: 0x3d7a3a,
  stone: 0xb3ab98,
  mountain: 0x7d756a,
  farm: 0xd8b75a,
  cleared: 0xb09a68,
};
/** Water within a couple of tiles of land: the turquoise shallows. */
export const SHALLOW = 0x3fc1b0;
const UNKNOWN_TILE = 0xff00ff;

/** What each tile type is, in a few words, for the map key. */
export const TILE_NOTES: Record<string, string> = {
  water: "water",
  grassland: "grassland",
  fertile: "fertile land",
  forest: "forest",
  stone: "stone",
  mountain: "mountain",
  farm: "farm plot",
  cleared: "cut forest",
};

const ARCHETYPE_COLORS: Record<string, number> = {
  communards: 0xe5484d,
  free_traders: 0xf5b81c,
  keepers: 0x8e4ec6,
  seekers: 0x1fb6d9,
  wardens: 0x5d6f80,
  ordainers: 0xff7a1a,
  idolaters: 0xe0469f,
  solipsists: 0x3e63dd,
};
const FALLBACK = [0x46a758, 0x3e63dd, 0xab4aba, 0xffc53d, 0x12a594, 0xe54666];

export function tileColor(name: string | undefined): number {
  return (name !== undefined ? TILE_COLORS[name] : undefined) ?? UNKNOWN_TILE;
}

/** Colour for any citizen label. `runIds` is the run's archetype id list, in file order. */
export function labelColor(label: string, runIds: string[]): number {
  const known = ARCHETYPE_COLORS[label];
  if (known !== undefined) return known;
  let i = runIds.indexOf(label);
  if (i < 0) {
    i = 0;
    for (let k = 0; k < label.length; k++) i = (i * 31 + label.charCodeAt(k)) >>> 0;
  }
  return FALLBACK[i % FALLBACK.length];
}

export function hex(c: number): string {
  return `#${c.toString(16).padStart(6, "0")}`;
}

/** Mix two colours; t = 0 gives a, 1 gives b. */
export function mix(a: number, b: number, t: number): number {
  const k = Math.min(1, Math.max(0, t));
  let out = 0;
  for (const s of [16, 8, 0]) {
    const x = (a >> s) & 255, y = (b >> s) & 255;
    out |= Math.round(x + (y - x) * k) << s;
  }
  return out;
}

/** Need ramp, 0 (fine) to 1 (worst): sky blue, amber, deep red. Reads on green terrain, and its fine end is
 *  never white, which is reserved for hollow (homeless) figures. */
export const RAMP_STOPS = [0x9fd3ea, 0xf2a531, 0xb4232c];

export function rampColor(v: number): number {
  const t = Math.min(1, Math.max(0, v));
  return t < 0.5 ? mix(RAMP_STOPS[0], RAMP_STOPS[1], t * 2) : mix(RAMP_STOPS[1], RAMP_STOPS[2], (t - 0.5) * 2);
}

/** Readable name for a label: the archetype's name, or the raw string for a label no archetype has. */
export function labelName(label: string, archetypes: { id: string; name: string }[]): string {
  return archetypes.find((a) => a.id === label)?.name ?? label;
}
