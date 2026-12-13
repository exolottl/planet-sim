//! The 2D map: generation from seeded value noise, tile resources and their daily regrowth.

use serde::{Deserialize, Serialize};

use crate::config::{ResourceParams, WorldParams};
use crate::rng::SimRng;

/// Tile types. The discriminants are the indices of `TILE_TYPES` in the replay format: never reorder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum TileKind {
    Water = 0,
    Grassland = 1,
    Fertile = 2,
    Forest = 3,
    Stone = 4,
    Mountain = 5,
    Farm = 6,
    Cleared = 7,
}

/// Tile type names in replay-format order (`map.tile_types`).
pub const TILE_TYPES: [&str; 8] = [
    "water",
    "grassland",
    "fertile",
    "forest",
    "stone",
    "mountain",
    "farm",
    "cleared",
];

impl TileKind {
    pub fn is_land(self) -> bool {
        !matches!(self, TileKind::Water)
    }

    pub fn is_walkable(self) -> bool {
        !matches!(self, TileKind::Water | TileKind::Mountain)
    }

    /// Land a hut can stand on.
    pub fn is_buildable(self) -> bool {
        matches!(
            self,
            TileKind::Grassland | TileKind::Fertile | TileKind::Cleared
        )
    }

    /// Land a farm plot can be made on.
    pub fn is_farmable(self) -> bool {
        matches!(self, TileKind::Grassland | TileKind::Fertile)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tile {
    pub kind: TileKind,
    /// What the tile was before it became a farm (farms revert to it if abandoned in a later version).
    pub base: TileKind,
    pub food: f64,
    pub wood: f64,
    /// Days since a forest tile was cleared.
    pub cleared_days: u32,
    /// Farm plot crop that is still growing, and crop that is ripe for harvest.
    pub growing: f64,
    pub ripe: f64,
    /// Citizen who farms this plot.
    pub farmer: Option<u32>,
    /// A hut stands here.
    pub hut: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World {
    pub width: i32,
    pub height: i32,
    /// Not serialised: snapshots store tiles as changes from the generated map (see `sim::Snapshot`).
    #[serde(skip)]
    pub tiles: Vec<Tile>,
    #[serde(skip)]
    pub elevation: Vec<f64>,
}

impl World {
    pub fn generate(p: &WorldParams, r: &ResourceParams, rng: &mut SimRng) -> World {
        let (w, h) = (p.width as i32, p.height as i32);
        let elevation = fractal_noise(w, h, p.noise_scale, p.octaves, p.persistence, rng);
        let moisture = fractal_noise(
            w,
            h,
            p.noise_scale * p.moisture_scale,
            p.octaves,
            p.persistence,
            rng,
        );
        let mut tiles = Vec::with_capacity((w * h) as usize);
        for i in 0..(w * h) as usize {
            let e = elevation[i];
            let m = moisture[i];
            let kind = if e < p.water_level {
                TileKind::Water
            } else if e >= p.mountain_level {
                TileKind::Mountain
            } else if e >= p.stone_level {
                TileKind::Stone
            } else if m >= p.forest_moisture {
                TileKind::Forest
            } else if m >= p.fertile_moisture {
                TileKind::Fertile
            } else {
                TileKind::Grassland
            };
            tiles.push(Tile {
                kind,
                base: kind,
                food: food_cap(kind, r),
                wood: if kind == TileKind::Forest {
                    r.forest_wood_cap
                } else {
                    0.0
                },
                cleared_days: 0,
                growing: 0.0,
                ripe: 0.0,
                farmer: None,
                hut: None,
            });
        }
        World {
            width: w,
            height: h,
            tiles,
            elevation,
        }
    }

    pub fn idx(&self, x: i32, y: i32) -> usize {
        (y * self.width + x) as usize
    }

    pub fn xy(&self, i: usize) -> (i32, i32) {
        let i = i as i32;
        (i % self.width, i / self.width)
    }

    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    pub fn tile(&self, x: i32, y: i32) -> &Tile {
        &self.tiles[self.idx(x, y)]
    }

    pub fn kinds(&self) -> Vec<u8> {
        self.tiles.iter().map(|t| t.kind as u8).collect()
    }

    /// True if a water tile is within one step (8 neighbours or the tile itself).
    pub fn near_water(&self, x: i32, y: i32) -> bool {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if self.in_bounds(nx, ny) && self.tile(nx, ny).kind == TileKind::Water {
                    return true;
                }
            }
        }
        false
    }

    /// The nearest tile (Chebyshev distance, then scan order inside each ring) within `radius` of
    /// (x, y) for which `pred` holds.
    pub fn nearest<F: Fn(i32, i32, &Tile) -> bool>(
        &self,
        x: i32,
        y: i32,
        radius: i32,
        pred: F,
    ) -> Option<(i32, i32)> {
        for r in 0..=radius {
            for dy in -r..=r {
                let edge_row = dy == -r || dy == r;
                let mut dx = -r;
                while dx <= r {
                    let (nx, ny) = (x + dx, y + dy);
                    if self.in_bounds(nx, ny) && pred(nx, ny, self.tile(nx, ny)) {
                        return Some((nx, ny));
                    }
                    dx += if edge_row || dx == r { 1 } else { 2 * r };
                }
            }
        }
        None
    }

    /// One day of regrowth: wild food, forest wood, cleared land turning back to forest, farm crops
    /// ripening. Only tiles in `awake` are visited; tiles that end the day dormant (see `is_dormant`) leave
    /// the set until something wakes them.
    /// During a drought (`drought`), wild food and forest wood do not regrow; everything else does.
    pub fn regrow(&mut self, r: &ResourceParams, awake: &mut Awake, drought: bool) {
        for &i in &awake.list {
            let t = &mut self.tiles[i as usize];
            match t.kind {
                TileKind::Grassland | TileKind::Fertile | TileKind::Forest if !drought => {
                    let cap = food_cap(t.kind, r);
                    t.food = (t.food + cap * r.wild_food_regrow).min(cap);
                    if t.kind == TileKind::Forest {
                        t.wood = (t.wood + r.forest_wood_cap * r.forest_wood_regrow)
                            .min(r.forest_wood_cap);
                    }
                }
                TileKind::Cleared => {
                    t.cleared_days += 1;
                    if t.cleared_days >= r.cleared_regrow_days && t.hut.is_none() {
                        t.kind = TileKind::Forest;
                        t.cleared_days = 0;
                        t.wood = r.forest_wood_cap * r.regrown_wood_share;
                        t.food = 0.0;
                    }
                }
                TileKind::Farm => {
                    let ripened = t.growing * r.farm_ripen_rate;
                    t.growing -= ripened;
                    t.ripe += ripened;
                }
                _ => {}
            }
        }
        let tiles = &self.tiles;
        let on = &mut awake.on;
        awake.list.retain(|&i| {
            let keep = !is_dormant(&tiles[i as usize], r);
            on[i as usize] = keep;
            keep
        });
    }
}

/// A tile on which a day of regrowth changes nothing: wild food (and forest wood) at its cap, a farm with
/// nothing growing, or a tile kind that never regrows. Cleared land always counts days, so it is never
/// dormant.
pub fn is_dormant(t: &Tile, r: &ResourceParams) -> bool {
    match t.kind {
        TileKind::Grassland | TileKind::Fertile => t.food == food_cap(t.kind, r),
        TileKind::Forest => t.food == food_cap(t.kind, r) && t.wood == r.forest_wood_cap,
        TileKind::Farm => t.growing == 0.0,
        TileKind::Cleared => false,
        TileKind::Water | TileKind::Stone | TileKind::Mountain => true,
    }
}

/// The set of tiles `World::regrow` visits. Any superset of the non-dormant tiles gives the same result,
/// because a dormant tile's regrowth is a no-op; it only has to contain every tile that is not dormant.
#[derive(Clone, Debug, Default)]
pub struct Awake {
    list: Vec<u32>,
    on: Vec<bool>,
}

impl Awake {
    /// Every tile that is not dormant now.
    pub fn new(w: &World, r: &ResourceParams) -> Awake {
        let on: Vec<bool> = w.tiles.iter().map(|t| !is_dormant(t, r)).collect();
        let list = (0..on.len() as u32).filter(|&i| on[i as usize]).collect();
        Awake { list, on }
    }

    /// Call after changing a tile's kind or resources.
    pub fn wake(&mut self, i: usize) {
        if !self.on[i] {
            self.on[i] = true;
            self.list.push(i as u32);
        }
    }
}

pub fn food_cap(kind: TileKind, r: &ResourceParams) -> f64 {
    match kind {
        TileKind::Grassland => r.grass_food_cap,
        TileKind::Fertile => r.fertile_food_cap,
        TileKind::Forest => r.forest_food_cap,
        _ => 0.0,
    }
}

/// Value noise summed over octaves, normalised to 0..1.
fn fractal_noise(
    w: i32,
    h: i32,
    scale: f64,
    octaves: u32,
    persistence: f64,
    rng: &mut SimRng,
) -> Vec<f64> {
    let mut out = vec![0.0; (w * h) as usize];
    let mut amp = 1.0;
    let mut cell = scale.max(1.0);
    let mut total_amp = 0.0;
    for _ in 0..octaves.max(1) {
        let gw = (w as f64 / cell).ceil() as usize + 2;
        let gh = (h as f64 / cell).ceil() as usize + 2;
        let lattice: Vec<f64> = (0..gw * gh).map(|_| rng.f64()).collect();
        for y in 0..h {
            for x in 0..w {
                let fx = x as f64 / cell;
                let fy = y as f64 / cell;
                let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
                let (tx, ty) = (smooth(fx - x0 as f64), smooth(fy - y0 as f64));
                let v00 = lattice[y0 * gw + x0];
                let v10 = lattice[y0 * gw + x0 + 1];
                let v01 = lattice[(y0 + 1) * gw + x0];
                let v11 = lattice[(y0 + 1) * gw + x0 + 1];
                let top = v00 + (v10 - v00) * tx;
                let bottom = v01 + (v11 - v01) * tx;
                out[(y * w + x) as usize] += amp * (top + (bottom - top) * ty);
            }
        }
        total_amp += amp;
        amp *= persistence;
        cell = (cell * 0.5).max(1.0);
    }
    // Stretch to the full 0..1 range so the thresholds in the config mean the same on every seed.
    let lo = out.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = out.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let span = if hi > lo { hi - lo } else { total_amp };
    for v in &mut out {
        *v = (*v - lo) / span;
    }
    out
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}
