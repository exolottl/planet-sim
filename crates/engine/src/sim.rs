//! The simulation: citizens, huts, the daily tick and the year-end bookkeeping.
//!
//! Determinism: one random stream (`SimRng`), citizens processed in id order, huts in id order, no
//! hash maps, all float sums sequential. Time `t` is counted in days since landing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::FullConfig;
use crate::events::{DeathCause, Event, EventKind};
use crate::metrics::{gini, YearCounters, YearMetrics};
use crate::replay::{r3, CitizenView, Frame, HutView, MapInfo, RunInfo, SettlementView};
use crate::rng::{RngState, SimRng};
use crate::world::{Awake, Tile, TileKind, World, TILE_TYPES};

pub const DAYS_PER_YEAR: u64 = 360;
/// Spatial index cell size, in tiles.
const CELL: i32 = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Task {
    Forage { x: i32, y: i32 },
    Farm { x: i32, y: i32 },
    FetchWater { x: i32, y: i32 },
    Chop { x: i32, y: i32 },
    Build { x: i32, y: i32 },
    Rest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Citizen {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub age_days: u32,
    pub female: bool,
    pub health: f64,
    pub hunger: f64,
    pub thirst: f64,
    pub energy: f64,
    pub food: f64,
    pub water: f64,
    pub wood: f64,
    pub home: Option<u32>,
    pub partner: Option<u32>,
    pub mother: Option<u32>,
    pub father: Option<u32>,
    pub values: Vec<f64>,
    /// Archetype id the citizen started near. Fixed for life.
    pub origin: String,
    /// Open-string label computed from `values` each year (nearest archetype id in v0).
    pub label: String,
    pub task: Option<Task>,
    pub last_birth: Option<u64>,
    pub farm: Option<usize>,
    pub build_progress: u32,
    /// Food surplus: food the citizen gathered (foraged or harvested) minus food eaten from its hand, its
    /// household's store, or by children it fed. Never below 0. A household (citizen plus partner) settles
    /// (builds a hut) once its combined surplus reaches `work.hut_min_surplus`.
    pub surplus: f64,
    pub alive: bool,
    pub death: Option<DeathCause>,
}

impl Citizen {
    pub fn age_years(&self) -> u32 {
        self.age_days / DAYS_PER_YEAR as u32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hut {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub built_year: u32,
    pub builder: u32,
    /// Household food store.
    pub store: f64,
    /// Household water store, drunk from by members wherever they are (like `store`).
    pub water: f64,
    pub settlement: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settlement {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub huts: Vec<u32>,
    pub population: u32,
    pub founded_year: u32,
}

/// Full engine state apart from the random stream. Serialisable for `planet resume`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub cfg: FullConfig,
    pub world: World,
    pub citizens: Vec<Citizen>,
    pub huts: Vec<Hut>,
    pub settlements: Vec<Settlement>,
    pub t: u64,
    pub next_citizen: u32,
    pub next_hut: u32,
    pub next_settlement: u32,
    pub counters: YearCounters,
    /// Last day of a drought nudge (wild food and wood do not regrow while t <= drought_until).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub drought_until: u64,
    /// Rebuilt from the world on load, not serialised.
    #[serde(skip)]
    pub initial_kinds: Vec<u8>,
    #[serde(skip)]
    pub prev_kinds: Vec<u8>,
}

/// What `planet resume` needs: the state, the random stream position, and every tile that differs from
/// the generated map. The generated map itself is rebuilt from the seed on load, so snapshots stay small.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub state: State,
    pub rng: RngState,
    pub tile_changes: Vec<(u32, Tile)>,
}

/// Axis positions the engine's behaviour hooks read.
#[derive(Clone, Copy, Debug)]
struct Axes {
    selfish: usize,
    time: usize,
    others: usize,
    nature: usize,
}

pub struct Sim {
    pub state: State,
    /// The generated map, before any citizen changed it. Snapshots store tiles relative to it.
    base: Vec<Tile>,
    /// Derived, not serialised: nearest water tile per tile (see `WaterIndex`).
    water: WaterIndex,
    /// Derived, not serialised: tiles `World::regrow` must visit.
    awake: Awake,
    /// Derived, not serialised: id -> position in `state.citizens` / `state.huts` (u32::MAX if absent).
    citizen_at: Vec<u32>,
    hut_at: Vec<u32>,
    /// Derived, not serialised: per tile, huts within `work.hut_cluster_radius` (Chebyshev).
    huts_near: Vec<u16>,
    rng: SimRng,
    axes: Axes,
    events: Vec<Event>,
}

/// What one finished year produced.
pub struct YearOutput {
    pub metrics: YearMetrics,
    pub frame: Frame,
    pub events: Vec<Event>,
}

impl Sim {
    /// Generate the world and land the settlers. Returns the sim and year 0 (landing) output.
    pub fn new(cfg: FullConfig) -> Result<(Sim, YearOutput), String> {
        cfg.validate()?;
        let mut rng = SimRng::new(cfg.run.seed);
        let world = World::generate(&cfg.params.world, &cfg.params.resources, &mut rng);
        let kinds = world.kinds();
        let base = world.tiles.clone();
        let axes = axes_of(&cfg)?;
        let state = State {
            cfg,
            world,
            citizens: Vec::new(),
            huts: Vec::new(),
            settlements: Vec::new(),
            t: 0,
            next_citizen: 1,
            next_hut: 1,
            next_settlement: 1,
            counters: YearCounters::default(),
            drought_until: 0,
            initial_kinds: kinds.clone(),
            prev_kinds: kinds,
        };
        let water = WaterIndex::build(&state.world, water_radius(&state.cfg));
        let awake = Awake::new(&state.world, &state.cfg.params.resources);
        let mut sim = Sim {
            state,
            base,
            water,
            awake,
            citizen_at: Vec::new(),
            hut_at: Vec::new(),
            huts_near: Vec::new(),
            rng,
            axes,
            events: Vec::new(),
        };
        sim.rebuild_indexes();
        sim.land()?;
        sim.rebuild_indexes();
        let out = sim.end_year();
        Ok((sim, out))
    }

    pub fn from_snapshot(s: Snapshot) -> Result<Sim, String> {
        let mut state = s.state;
        let axes = axes_of(&state.cfg)?;
        let rng = SimRng::from_state(&s.rng)?;
        // The map is the first thing drawn from the run's stream, so a fresh stream rebuilds it.
        let p = &state.cfg.params;
        let generated =
            World::generate(&p.world, &p.resources, &mut SimRng::new(state.cfg.run.seed));
        let base = generated.tiles.clone();
        state.initial_kinds = generated.kinds();
        state.world.tiles = generated.tiles;
        state.world.elevation = generated.elevation;
        for (i, tile) in s.tile_changes {
            let slot = state
                .world
                .tiles
                .get_mut(i as usize)
                .ok_or_else(|| format!("snapshot tile {i} is outside the map"))?;
            *slot = tile;
        }
        // Snapshots are taken right after a frame, so the last frame's map is the current map.
        state.prev_kinds = state.world.kinds();
        let water = WaterIndex::build(&state.world, water_radius(&state.cfg));
        let awake = Awake::new(&state.world, &state.cfg.params.resources);
        let mut sim = Sim {
            state,
            base,
            water,
            awake,
            citizen_at: Vec::new(),
            hut_at: Vec::new(),
            huts_near: Vec::new(),
            rng,
            axes,
            events: Vec::new(),
        };
        sim.rebuild_indexes();
        Ok(sim)
    }

    pub fn snapshot(&self) -> Snapshot {
        let tile_changes = self
            .state
            .world
            .tiles
            .iter()
            .zip(&self.base)
            .enumerate()
            .filter(|(_, (now, base))| now != base)
            .map(|(i, (now, _))| (i as u32, now.clone()))
            .collect();
        Snapshot {
            state: self.state.clone(),
            rng: self.rng.state(),
            tile_changes,
        }
    }

    /// The year the last finished frame belongs to.
    pub fn year(&self) -> u32 {
        (self.state.t / DAYS_PER_YEAR) as u32
    }

    pub fn population(&self) -> usize {
        self.state.citizens.iter().filter(|c| c.alive).count()
    }

    /// Run the next 360 days and return that year's output.
    pub fn run_year(&mut self) -> YearOutput {
        loop {
            if let Some(out) = self.step_day() {
                return out;
            }
        }
    }

    /// Simulate one day. Returns the year's output when that day ends a year. `run_year` is exactly 360
    /// of these, so stepping day by day (as `planet serve` does) gives the same history.
    pub fn step_day(&mut self) -> Option<YearOutput> {
        self.tick();
        self.state
            .t
            .is_multiple_of(DAYS_PER_YEAR)
            .then(|| self.end_year())
    }

    /// The calendar (year, day of year) of the last simulated day; (0, 0) at landing. Year N is the 360
    /// days that end at frame N, as in the replay format.
    pub fn calendar(&self) -> (u32, u32) {
        if self.state.t == 0 {
            (0, 0)
        } else {
            self.day_of_year()
        }
    }

    /// Days since landing.
    pub fn t(&self) -> u64 {
        self.state.t
    }

    /// Schedule a nudge for the start of the next day and record it in the run's config, so a run started
    /// from that config replays it at the same day. Returns the day it is keyed to.
    pub fn schedule_nudge(&mut self, nudge: crate::config::Nudge) -> Result<u64, String> {
        let w = &self.state.world;
        nudge.validate(&self.state.cfg.space, w.width, w.height)?;
        let t = self.state.t;
        self.state
            .cfg
            .run
            .nudges
            .push(crate::config::ScheduledNudge { t, nudge });
        Ok(t)
    }

    /// The current state as a replay-format frame, for live viewers. `prev` is the tile kinds the viewer
    /// last saw; it is updated to now. Labels are those computed at the last year end.
    pub fn live_frame(&self, prev: &mut Vec<u8>) -> Frame {
        let kinds = self.state.world.kinds();
        let frame = self.build_frame(self.calendar().0, &kinds, prev);
        *prev = kinds;
        frame
    }

    /// Events of the year in progress, so far (they are handed out with the year's output at year end).
    pub fn pending_events(&self) -> &[Event] {
        &self.events
    }

    /// Current tile kinds (for a live viewer's starting map).
    pub fn tile_kinds(&self) -> Vec<u8> {
        self.state.world.kinds()
    }

    pub fn run_info(&self, id: &str, start_year: u32) -> RunInfo {
        let cfg = &self.state.cfg;
        RunInfo {
            id: id.to_string(),
            seed: cfg.run.seed,
            start_year,
            end_year: self.year(),
            settlers: cfg.params.citizens.settlers,
            mix: cfg.run.mix.clone(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            axes: cfg.space.axes.clone(),
            archetypes: cfg.space.archetypes.clone(),
        }
    }

    pub fn map_info(&self) -> MapInfo {
        let w = &self.state.world;
        MapInfo {
            width: w.width,
            height: w.height,
            tile_types: TILE_TYPES.iter().map(|s| s.to_string()).collect(),
            tiles: self.state.initial_kinds.clone(),
            elevation: w.elevation.iter().map(|e| r3(*e)).collect(),
        }
    }

    // ----- landing -----

    fn land(&mut self) -> Result<(), String> {
        let (lx, ly) = self.pick_landing_site()?;
        let cfg = self.state.cfg.clone();
        let cp = &cfg.params.citizens;
        let counts = allocate(&cfg.run.mix, cp.settlers);
        let mut ids = Vec::new();
        for (arch_id, n) in counts {
            let arch = cfg.space.archetype(&arch_id).expect("validated").clone();
            for _ in 0..n {
                let (x, y) = self.landing_spot(lx, ly, cp.landing_radius);
                let values: Vec<f64> = arch
                    .values
                    .iter()
                    .map(|v| (v + self.rng.gaussian() * cfg.space.noise_sd).clamp(-1.0, 1.0))
                    .collect();
                let age = self.rng.range_u32(cp.start_age_min, cp.start_age_max);
                let female = self.rng.chance(self.state.cfg.params.life.female_share);
                let id = self.state.next_citizen;
                self.state.next_citizen += 1;
                let label = cfg.space.label(&values);
                self.state.citizens.push(Citizen {
                    id,
                    x,
                    y,
                    age_days: age * DAYS_PER_YEAR as u32 + self.rng.range_u32(0, 359),
                    female,
                    health: 1.0,
                    hunger: 0.0,
                    thirst: 0.0,
                    energy: 1.0,
                    food: cp.start_food,
                    water: cfg.params.needs.water_carry.min(cp.start_water),
                    wood: 0.0,
                    home: None,
                    partner: None,
                    mother: None,
                    father: None,
                    values,
                    origin: arch.id.clone(),
                    label,
                    task: None,
                    last_birth: None,
                    farm: None,
                    build_progress: 0,
                    surplus: 0.0,
                    alive: true,
                    death: None,
                });
                ids.push(id);
            }
        }
        self.emit(EventKind::Landing {
            citizens: ids,
            x: lx,
            y: ly,
        });
        Ok(())
    }

    /// The best of `landing.tries` random buildable tiles that have water and forest nearby, scored by
    /// farmable land and forest. If none qualifies, the buildable tile nearest the map centre.
    fn pick_landing_site(&mut self) -> Result<(i32, i32), String> {
        let lp = self.state.cfg.params.landing.clone();
        let (width, height) = (self.state.world.width, self.state.world.height);
        let mut best = None;
        let mut best_score = f64::NEG_INFINITY;
        for _ in 0..lp.tries {
            let x = self.rng.range_i32(0, width - 1);
            let y = self.rng.range_i32(0, height - 1);
            let w = &self.state.world;
            if !w.tile(x, y).kind.is_buildable() {
                continue;
            }
            let mut score = 0.0;
            let mut forest = 0u32;
            for dy in -lp.radius..=lp.radius {
                for dx in -lp.radius..=lp.radius {
                    let (nx, ny) = (x + dx, y + dy);
                    if !w.in_bounds(nx, ny) {
                        continue;
                    }
                    match w.tile(nx, ny).kind {
                        TileKind::Fertile => score += lp.fertile_weight,
                        TileKind::Grassland => score += lp.grass_weight,
                        TileKind::Forest => forest += 1,
                        _ => {}
                    }
                }
            }
            // Water and wood must be at hand; then the most farmable land wins.
            let has_water = w
                .nearest(x, y, lp.water_within, |_, _, t| t.kind == TileKind::Water)
                .is_some();
            if !has_water || forest == 0 {
                continue;
            }
            score += forest.min(lp.forest_cap) as f64;
            if score > best_score {
                best_score = score;
                best = Some((x, y));
            }
        }
        if let Some(site) = best {
            return Ok(site);
        }
        let w = &self.state.world;
        w.nearest(width / 2, height / 2, width.max(height), |_, _, t| {
            t.kind.is_buildable()
        })
        .ok_or_else(|| "the map has no buildable tile to land on".to_string())
    }

    fn landing_spot(&mut self, lx: i32, ly: i32, radius: i32) -> (i32, i32) {
        let tries = self.state.cfg.params.landing.spot_tries;
        for _ in 0..tries {
            let x = lx + self.rng.range_i32(-radius, radius);
            let y = ly + self.rng.range_i32(-radius, radius);
            let w = &self.state.world;
            if w.in_bounds(x, y) && w.tile(x, y).kind.is_walkable() {
                return (x, y);
            }
        }
        // The landing site itself is buildable, so always walkable.
        (lx, ly)
    }

    // ----- the daily tick -----

    fn tick(&mut self) {
        let today = self.state.t;
        self.state.t += 1;
        self.apply_nudges(today);
        let res = self.state.cfg.params.resources.clone();
        let drought = self.state.t <= self.state.drought_until;
        self.state.world.regrow(&res, &mut self.awake, drought);
        let grid = Grid::build(&self.state, |_| true);
        // Hunger rises only once a day (in needs_and_health), so a citizen can be hungry enough to be
        // shared with today only if its hunger now plus one day's rise reaches the threshold. Sharing scans
        // just those; the full condition is still checked on the current state.
        let (rise, threshold) = (
            self.state.cfg.params.needs.hunger_per_day,
            self.state.cfg.params.values.share_hungry_at,
        );
        let needy = Grid::build(&self.state, |c| c.hunger + rise >= threshold);
        let households = self.households();
        let dependents = self.dependents(&households);
        let n = self.state.citizens.len();
        let mut newborns = Vec::new();
        for i in 0..n {
            if !self.state.citizens[i].alive {
                continue;
            }
            self.needs_and_health(i, &households);
            if !self.state.citizens[i].alive {
                continue;
            }
            if self.is_child(i) {
                self.child_day(i, &households, &grid);
                continue;
            }
            self.home_store(i, dependents[i]);
            self.maybe_share(i, &needy);
            self.maybe_steal(i);
            self.maybe_partner(i, &grid);
            if let Some(child) = self.maybe_birth(i) {
                newborns.push(child);
            }
            if self.should_interrupt(i, dependents[i]) {
                self.state.citizens[i].task = None;
            }
            if self.state.citizens[i].task.is_none() {
                let task = self.decide(i, dependents[i]);
                self.state.citizens[i].task = task;
            }
            self.act(i, dependents[i]);
        }
        self.state.citizens.extend(newborns);
        self.remove_dead();
        self.rebuild_citizen_index();
    }

    /// Apply the nudges keyed to `today` (the day count before this tick), in config order. Timing comes
    /// only from the recorded day, so a replay from the config applies them identically.
    fn apply_nudges(&mut self, today: u64) {
        use crate::config::Nudge;
        let due: Vec<(u32, Nudge)> = self
            .state
            .cfg
            .run
            .nudges
            .iter()
            .enumerate()
            .filter(|(_, n)| n.t == today)
            .map(|(id, n)| (id as u32, n.nudge.clone()))
            .collect();
        for (id, nudge) in due {
            let mut died = None;
            match &nudge {
                Nudge::Bounty { x, y, radius } => {
                    let r = self.state.cfg.params.resources.clone();
                    let w = &self.state.world;
                    let (x0, x1) = ((x - radius).max(0), (x + radius).min(w.width - 1));
                    let (y0, y1) = ((y - radius).max(0), (y + radius).min(w.height - 1));
                    for ty in y0..=y1 {
                        for tx in x0..=x1 {
                            let i = self.state.world.idx(tx, ty);
                            let t = &mut self.state.world.tiles[i];
                            if matches!(
                                t.kind,
                                TileKind::Grassland | TileKind::Fertile | TileKind::Forest
                            ) {
                                t.food = crate::world::food_cap(t.kind, &r);
                                self.awake.wake(i);
                            }
                        }
                    }
                }
                Nudge::Drought { days } => {
                    let until = today + *days as u64;
                    self.state.drought_until = self.state.drought_until.max(until);
                }
                Nudge::Plague { share } => {
                    // One draw per living citizen, in id order, from the run's stream.
                    let mut n = 0;
                    for i in 0..self.state.citizens.len() {
                        if self.state.citizens[i].alive && self.rng.chance(*share) {
                            self.kill(i, DeathCause::Other);
                            n += 1;
                        }
                    }
                    died = Some(n);
                }
                Nudge::Culture {
                    x,
                    y,
                    radius,
                    archetype,
                    strength,
                } => {
                    let target = self
                        .state
                        .cfg
                        .space
                        .archetype(archetype)
                        .expect("validated")
                        .values
                        .clone();
                    // Within-lifetime value change: the moved citizens' labels are recomputed at once, so
                    // the label stays "nearest archetype to current values".
                    let space = &self.state.cfg.space;
                    for c in self.state.citizens.iter_mut() {
                        if c.alive && cheb(c.x, c.y, *x, *y) <= *radius {
                            for (v, t) in c.values.iter_mut().zip(&target) {
                                *v += strength * (t - *v);
                            }
                            c.label = space.label(&c.values);
                        }
                    }
                }
            }
            self.emit(EventKind::Nudge { id, nudge, died });
        }
    }

    fn day_of_year(&self) -> (u32, u32) {
        // `t` counts days including the current one, so days t = 1..=360 are year 1 and year N's
        // events end at frame N. Year-end bookkeeping (t = 360 * N) is day 359 of year N.
        let d = self.state.t.saturating_sub(1);
        ((d / DAYS_PER_YEAR) as u32 + 1, (d % DAYS_PER_YEAR) as u32)
    }

    fn emit(&mut self, kind: EventKind) {
        let (year, day) = if self.state.t == 0 {
            (0, 0)
        } else {
            self.day_of_year()
        };
        self.events.push(Event { year, day, kind });
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        match self.citizen_at.get(id as usize) {
            Some(&i) if i != u32::MAX => Some(i as usize),
            _ => None,
        }
    }

    fn alive_index(&self, id: Option<u32>) -> Option<usize> {
        let i = self.index_of(id?)?;
        self.state.citizens[i].alive.then_some(i)
    }

    fn hut_index(&self, id: Option<u32>) -> Option<usize> {
        match self.hut_at.get(id? as usize) {
            Some(&i) if i != u32::MAX => Some(i as usize),
            _ => None,
        }
    }

    /// Rebuild every derived index from the state.
    fn rebuild_indexes(&mut self) {
        self.rebuild_citizen_index();
        self.rebuild_hut_index();
        let w = &self.state.world;
        let cr = self.state.cfg.params.work.hut_cluster_radius;
        self.huts_near = vec![0; w.tiles.len()];
        let huts: Vec<(i32, i32)> = self.state.huts.iter().map(|h| (h.x, h.y)).collect();
        for (x, y) in huts {
            self.count_hut(x, y, cr, 1);
        }
    }

    fn rebuild_citizen_index(&mut self) {
        self.citizen_at = vec![u32::MAX; self.state.next_citizen as usize];
        for (i, c) in self.state.citizens.iter().enumerate() {
            self.citizen_at[c.id as usize] = i as u32;
        }
    }

    fn rebuild_hut_index(&mut self) {
        self.hut_at = vec![u32::MAX; self.state.next_hut as usize];
        for (i, h) in self.state.huts.iter().enumerate() {
            self.hut_at[h.id as usize] = i as u32;
        }
    }

    /// Add `delta` to the hut count of every tile within `cr` of a hut at (x, y).
    fn count_hut(&mut self, x: i32, y: i32, cr: i32, delta: i32) {
        let w = &self.state.world;
        for ty in (y - cr).max(0)..=(y + cr).min(w.height - 1) {
            for tx in (x - cr).max(0)..=(x + cr).min(w.width - 1) {
                let i = w.idx(tx, ty);
                self.huts_near[i] = (self.huts_near[i] as i32 + delta) as u16;
            }
        }
    }

    fn is_child(&self, i: usize) -> bool {
        self.state.citizens[i].age_years() < self.state.cfg.params.citizens.independent_age
    }

    /// Grown (independent) living members of each hut, by hut id.
    fn households(&self) -> BTreeMap<u32, Vec<usize>> {
        let mut m: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (i, c) in self.state.citizens.iter().enumerate() {
            if let Some(h) = c.home {
                if c.alive && !self.is_child(i) {
                    m.entry(h).or_default().push(i);
                }
            }
        }
        m
    }

    /// Number of living children each citizen provides for.
    /// Children count for their living parents; a child with none counts for every grown member of its
    /// home (adopted orphans).
    fn dependents(&self, households: &BTreeMap<u32, Vec<usize>>) -> Vec<u32> {
        let adult = self.state.cfg.params.citizens.independent_age;
        let mut d = vec![0u32; self.state.citizens.len()];
        for c in &self.state.citizens {
            if !c.alive || c.age_years() >= adult {
                continue;
            }
            let mut has_parent = false;
            for p in [c.mother, c.father] {
                if let Some(pi) = self.alive_index(p) {
                    d[pi] += 1;
                    has_parent = true;
                }
            }
            if !has_parent {
                for &m in c
                    .home
                    .and_then(|h| households.get(&h))
                    .into_iter()
                    .flatten()
                {
                    d[m] += 1;
                }
            }
        }
        d
    }

    fn needs_and_health(&mut self, i: usize, households: &BTreeMap<u32, Vec<usize>>) {
        let p = self.state.cfg.params.clone();
        let child = self.is_child(i);
        {
            let c = &mut self.state.citizens[i];
            c.age_days += 1;
            let hunger_rate = if child {
                p.needs.hunger_per_day * p.needs.child_meal_share
            } else {
                p.needs.hunger_per_day
            };
            c.hunger = (c.hunger + hunger_rate).min(1.0);
            c.thirst = (c.thirst + p.needs.thirst_per_day).min(1.0);
        }
        self.eat_and_drink(i, households);
        let c = &mut self.state.citizens[i];
        if c.hunger >= 1.0 {
            c.health -= p.needs.starve_damage;
        }
        if c.thirst >= 1.0 {
            c.health -= p.needs.thirst_damage;
        }
        if c.hunger < p.needs.regen_below && c.thirst < p.needs.regen_below {
            c.health = (c.health + p.needs.health_regen).min(1.0);
        }
        let cause = if c.health <= 0.0 {
            Some(if c.thirst >= 1.0 {
                DeathCause::Thirst
            } else {
                DeathCause::Starvation
            })
        } else {
            let age = c.age_days as f64 / DAYS_PER_YEAR as f64;
            let p_old =
                p.life.gompertz_a * libm::exp(p.life.gompertz_b * age) / DAYS_PER_YEAR as f64;
            let p_other = p.life.other_death_per_year / DAYS_PER_YEAR as f64;
            let u = self.rng.f64();
            if u < p_old {
                Some(DeathCause::OldAge)
            } else if u < p_old + p_other {
                Some(DeathCause::Other)
            } else {
                None
            }
        };
        if let Some(cause) = cause {
            self.kill(i, cause);
        }
    }

    fn kill(&mut self, i: usize, cause: DeathCause) {
        let c = &mut self.state.citizens[i];
        c.alive = false;
        c.death = Some(cause);
        c.health = 0.0;
        let (id, age, x, y) = (c.id, c.age_years(), c.x, c.y);
        match cause {
            DeathCause::Starvation => self.state.counters.deaths.starvation += 1,
            DeathCause::Thirst => self.state.counters.deaths.thirst += 1,
            DeathCause::OldAge => self.state.counters.deaths.old_age += 1,
            DeathCause::Other => self.state.counters.deaths.other += 1,
        }
        self.emit(EventKind::Death {
            citizen: id,
            cause,
            age,
            x,
            y,
        });
    }

    /// Eat and drink from what is at hand. Children also eat from their home store and their parents.
    /// The household eats from its hut store wherever its members are.
    fn eat_and_drink(&mut self, i: usize, households: &BTreeMap<u32, Vec<usize>>) {
        let needs = self.state.cfg.params.needs.clone();
        let child = self.is_child(i);
        let meal = if child { needs.child_meal_share } else { 1.0 };
        let home = self.hut_index(self.state.citizens[i].home);
        // A child is fed and watered by its parents, then by any other grown member of its home.
        let parents: Vec<usize> = if child {
            let c = &self.state.citizens[i];
            let mut v: Vec<usize> = [c.mother, c.father]
                .into_iter()
                .filter_map(|p| self.alive_index(p))
                .collect();
            if let Some(members) = c.home.and_then(|h| households.get(&h)) {
                for &m in members {
                    if m != i && !v.contains(&m) {
                        v.push(m);
                    }
                }
            }
            v
        } else {
            Vec::new()
        };
        for _ in 0..needs.max_meals_per_day {
            if self.state.citizens[i].hunger < needs.eat_at {
                break;
            }
            // Who the meal is charged to, for the surplus counter: the eater (adult), or for a child the
            // parent whose food it ate (its first carer when it eats from the home store).
            let carer = parents.first().copied();
            let charged: Option<Option<usize>> = if self.state.citizens[i].food >= meal {
                self.state.citizens[i].food -= meal;
                Some(if child { None } else { Some(i) })
            } else if home.is_some_and(|h| self.state.huts[h].store >= meal) {
                let h = home.expect("checked");
                self.state.huts[h].store -= meal;
                Some(if child { carer } else { Some(i) })
            } else {
                parents
                    .iter()
                    .find(|&&p| self.state.citizens[p].food >= meal)
                    .map(|&p| {
                        self.state.citizens[p].food -= meal;
                        Some(p)
                    })
            };
            let Some(charged) = charged else { break };
            if let Some(k) = charged {
                let s = &mut self.state.citizens[k].surplus;
                *s = (*s - meal).max(0.0);
            }
            let c = &mut self.state.citizens[i];
            c.hunger = (c.hunger - needs.meal_satiation).max(0.0);
        }
        // Drink.
        let near_water = {
            let c = &self.state.citizens[i];
            self.water.nearest(&self.state.world, c.x, c.y, 1).is_some()
        };
        if near_water {
            self.state.citizens[i].thirst = 0.0;
        } else if self.state.citizens[i].thirst >= needs.drink_at {
            if self.state.citizens[i].water >= 1.0 {
                let c = &mut self.state.citizens[i];
                c.water -= 1.0;
                c.thirst = 0.0;
            } else if let Some(&p) = parents
                .iter()
                .find(|&&p| self.state.citizens[p].water >= 1.0)
            {
                self.state.citizens[p].water -= 1.0;
                self.state.citizens[i].thirst = 0.0;
            } else if let Some(h) = home.filter(|&h| self.state.huts[h].water >= 1.0) {
                self.state.huts[h].water -= 1.0;
                self.state.citizens[i].thirst = 0.0;
            }
        }
    }

    /// Water the citizen can drink without a trip: in hand plus the home hut's store.
    fn household_water(&self, i: usize) -> f64 {
        let c = &self.state.citizens[i];
        c.water
            + self
                .hut_index(c.home)
                .map_or(0.0, |h| self.state.huts[h].water)
    }

    /// Children follow their mother (or father, or stay home).
    fn child_day(&mut self, i: usize, households: &BTreeMap<u32, Vec<usize>>, grid: &Grid) {
        let c = &self.state.citizens[i];
        let guardian = self
            .alive_index(c.mother)
            .or_else(|| self.alive_index(c.father));
        let cared_for = c.home.is_some_and(|h| households.contains_key(&h));
        if guardian.is_none() && !cared_for {
            self.maybe_adopt(i, grid);
        }
        let c = &self.state.citizens[i];
        let pos = match guardian {
            Some(g) => Some((self.state.citizens[g].x, self.state.citizens[g].y)),
            None => self
                .hut_index(c.home)
                .map(|h| (self.state.huts[h].x, self.state.huts[h].y)),
        };
        if let Some((x, y)) = pos {
            let c = &mut self.state.citizens[i];
            c.x = x;
            c.y = y;
        }
    }

    /// Self axis: an orphan with no grown member in its home may be taken into the home of a nearby adult.
    /// Each day the nearest adult with a home (ties by id) takes it in with probability
    /// adopt_max_prob * (Self + 1) / 2.
    fn maybe_adopt(&mut self, i: usize, grid: &Grid) {
        let p = &self.state.cfg.params;
        let radius = p.citizens.partner_radius;
        let max_prob = p.values.adopt_max_prob;
        let (x, y) = (self.state.citizens[i].x, self.state.citizens[i].y);
        // Nearest first, ties to the lowest index.
        let mut best: Option<(i32, usize)> = None;
        for j in grid.near(x, y, radius) {
            let o = &self.state.citizens[j];
            if j == i || !o.alive || o.home.is_none() || self.is_child(j) {
                continue;
            }
            let d = cheb(x, y, o.x, o.y);
            if d <= radius && best.is_none_or(|b| (d, j) < b) {
                best = Some((d, j));
            }
        }
        let Some((_, j)) = best else { return };
        let prob = max_prob * axis01(self.state.citizens[j].values[self.axes.selfish]);
        if self.rng.chance(prob) {
            self.state.citizens[i].home = self.state.citizens[j].home;
        }
    }

    /// At home: put surplus food in the hut store, or take some out when low.
    fn home_store(&mut self, i: usize, dependents: u32) {
        let keep = self.state.cfg.params.work.carry_keep;
        let refill = self.state.cfg.params.work.carry_refill;
        let Some(h) = self.hut_index(self.state.citizens[i].home) else {
            return;
        };
        let (hx, hy) = (self.state.huts[h].x, self.state.huts[h].y);
        let c = &mut self.state.citizens[i];
        if cheb(c.x, c.y, hx, hy) > 1 {
            return;
        }
        let hut = &mut self.state.huts[h];
        // Water: keep one carry per person watered in hand, store the rest up to the hut's capacity; refill
        // from the store when dry.
        let carry = self.state.cfg.params.needs.water_carry * (1.0 + dependents as f64);
        let cap = self.state.cfg.params.work.hut_water_cap;
        if c.water > carry && hut.water < cap {
            let put = (c.water - carry).min(cap - hut.water);
            hut.water += put;
            c.water -= put;
        } else if c.water < 1.0 && hut.water >= 1.0 {
            let take = carry.min(hut.water);
            hut.water -= take;
            c.water += take;
        }
        if c.food > keep {
            hut.store += c.food - keep;
            c.food = keep;
        } else if c.food < keep * refill && hut.store > 0.0 {
            let take = (keep * refill - c.food).min(hut.store);
            hut.store -= take;
            c.food += take;
        }
    }

    fn same_household(&self, a: usize, b: usize) -> bool {
        let (ca, cb) = (&self.state.citizens[a], &self.state.citizens[b]);
        ca.partner == Some(cb.id)
            || ca.mother == Some(cb.id)
            || ca.father == Some(cb.id)
            || cb.mother == Some(ca.id)
            || cb.father == Some(ca.id)
            || (ca.home.is_some() && ca.home == cb.home)
    }

    /// Self axis: give surplus food to a hungry neighbour outside the household.
    fn maybe_share(&mut self, i: usize, grid: &Grid) {
        let v = self.state.cfg.params.values.clone();
        let radius = self.state.cfg.params.citizens.neighbour_radius;
        let c = &self.state.citizens[i];
        let own_store = self
            .hut_index(c.home)
            .map(|h| (h, self.state.huts[h].store));
        let available = c.food + own_store.map_or(0.0, |(_, s)| s);
        if available < v.share_surplus {
            return;
        }
        let (x, y) = (c.x, c.y);
        // The lowest-index neighbour that qualifies.
        let mut target: Option<usize> = None;
        for j in grid.near(x, y, radius) {
            if target.is_some_and(|t| j >= t) {
                continue;
            }
            let o = &self.state.citizens[j];
            let ok = j != i
                && o.alive
                && cheb(x, y, o.x, o.y) <= radius
                && o.hunger >= v.share_hungry_at
                && o.food < 1.0
                && self
                    .hut_index(o.home)
                    .is_none_or(|h| self.state.huts[h].store < 1.0)
                && !self.same_household(i, j);
            if ok {
                target = Some(j);
            }
        }
        let Some(j) = target else { return };
        let p = v.share_max_prob * axis01(self.state.citizens[i].values[self.axes.selfish]);
        if self.rng.chance(p) {
            // Give from hand first, then from the household store.
            let amount = v.share_amount.min(available);
            let from_hand = amount.min(self.state.citizens[i].food);
            self.state.citizens[i].food -= from_hand;
            if let Some((h, _)) = own_store {
                self.state.huts[h].store -= amount - from_hand;
            }
            self.state.citizens[j].food += amount;
            self.state.counters.sharing_events += 1;
        }
    }

    /// Others axis: a starving citizen may take food from a neighbour's hut.
    fn maybe_steal(&mut self, i: usize) {
        let v = self.state.cfg.params.values.clone();
        let radius = self.state.cfg.params.values.theft_radius;
        let c = &self.state.citizens[i];
        if c.hunger < v.theft_starving_at || c.food >= 1.0 {
            return;
        }
        let own = self.hut_index(c.home);
        if own.is_some_and(|h| self.state.huts[h].store >= 1.0) {
            return;
        }
        let (x, y) = (c.x, c.y);
        let Some(h) = self.state.huts.iter().position(|hut| {
            Some(hut.id) != c.home && hut.store >= 1.0 && cheb(x, y, hut.x, hut.y) <= radius
        }) else {
            return;
        };
        let p = v.theft_max_prob * (1.0 - axis01(c.values[self.axes.others]));
        if self.rng.chance(p) {
            let amount = v.theft_amount.min(self.state.huts[h].store);
            self.state.huts[h].store -= amount;
            self.state.citizens[i].food += amount;
            self.state.counters.thefts += 1;
        }
    }

    fn related(&self, a: usize, b: usize) -> bool {
        let (ca, cb) = (&self.state.citizens[a], &self.state.citizens[b]);
        ca.mother == Some(cb.id)
            || ca.father == Some(cb.id)
            || cb.mother == Some(ca.id)
            || cb.father == Some(ca.id)
            || (ca.mother.is_some() && ca.mother == cb.mother)
            || (ca.father.is_some() && ca.father == cb.father)
    }

    fn can_partner(&self, i: usize) -> bool {
        let cp = &self.state.cfg.params.citizens;
        let c = &self.state.citizens[i];
        let age = c.age_years();
        c.alive && c.partner.is_none() && age >= cp.adult_age && age <= cp.partner_age_max
    }

    fn maybe_partner(&mut self, i: usize, grid: &Grid) {
        if !self.can_partner(i) {
            return;
        }
        let p = self.state.cfg.params.life.partner_prob_per_day;
        if !self.rng.chance(p) {
            return;
        }
        let radius = self.state.cfg.params.citizens.partner_radius;
        let (x, y, female) = {
            let c = &self.state.citizens[i];
            (c.x, c.y, c.female)
        };
        let mut best: Option<(i32, usize)> = None;
        for j in grid.near(x, y, radius) {
            if j == i
                || !self.can_partner(j)
                || self.state.citizens[j].female == female
                || self.related(i, j)
            {
                continue;
            }
            let o = &self.state.citizens[j];
            let d = cheb(x, y, o.x, o.y);
            if d <= radius && best.is_none_or(|(bd, bj)| d < bd || (d == bd && j < bj)) {
                best = Some((d, j));
            }
        }
        let Some((_, j)) = best else { return };
        let (fi, mi) = if female { (i, j) } else { (j, i) };
        let (fid, mid) = (self.state.citizens[fi].id, self.state.citizens[mi].id);
        self.state.citizens[fi].partner = Some(mid);
        self.state.citizens[mi].partner = Some(fid);
        // The couple lives in her hut if she has one, else in his.
        let home = self.state.citizens[fi]
            .home
            .or(self.state.citizens[mi].home);
        for k in [fi, mi] {
            let old = self.state.citizens[k].home;
            let id = self.state.citizens[k].id;
            self.state.citizens[k].home = home;
            self.move_children(id, old, home);
        }
        let pair = if fid < mid { [fid, mid] } else { [mid, fid] };
        self.emit(EventKind::Partnered { citizens: pair });
    }

    /// A parent moved from `old` to `new`: its children not yet grown who lived at `old` move too.
    fn move_children(&mut self, parent: u32, old: Option<u32>, new: Option<u32>) {
        if old == new {
            return;
        }
        let adult = self.state.cfg.params.citizens.adult_age;
        for c in self.state.citizens.iter_mut() {
            let child_of = c.mother == Some(parent) || c.father == Some(parent);
            if c.alive && child_of && c.age_years() < adult && c.home == old {
                c.home = new;
            }
        }
    }

    fn maybe_birth(&mut self, i: usize) -> Option<Citizen> {
        let cfg = &self.state.cfg;
        let (cp, life) = (&cfg.params.citizens, &cfg.params.life);
        let c = &self.state.citizens[i];
        let age = c.age_years();
        if !c.female
            || age < cp.fertile_age_min
            || age > cp.fertile_age_max
            || c.hunger >= life.birth_max_hunger
        {
            return None;
        }
        if c.last_birth
            .is_some_and(|t| self.state.t - t < life.birth_gap_days as u64)
        {
            return None;
        }
        let f = self.alive_index(c.partner)?;
        let mut p = life.fertility_per_year / DAYS_PER_YEAR as f64;
        if c.home.is_none() {
            p *= life.homeless_fertility;
        }
        if !self.rng.chance(p) {
            return None;
        }
        let sd = self.state.cfg.space.inherit_noise_sd;
        let mother = &self.state.citizens[i];
        let father = &self.state.citizens[f];
        let mean: Vec<f64> = mother
            .values
            .iter()
            .zip(&father.values)
            .map(|(a, b)| (a + b) / 2.0)
            .collect();
        let (mx, my, mid, fid, home) = (mother.x, mother.y, mother.id, father.id, mother.home);
        let values: Vec<f64> = mean
            .iter()
            .map(|v| (v + self.rng.gaussian() * sd).clamp(-1.0, 1.0))
            .collect();
        let female = self.rng.chance(self.state.cfg.params.life.female_share);
        let label = self.state.cfg.space.label(&values);
        let id = self.state.next_citizen;
        self.state.next_citizen += 1;
        self.state.citizens[i].last_birth = Some(self.state.t);
        self.state.counters.births += 1;
        self.emit(EventKind::Birth {
            citizen: id,
            parents: [mid, fid],
            x: mx,
            y: my,
        });
        Some(Citizen {
            id,
            x: mx,
            y: my,
            age_days: 0,
            female,
            health: 1.0,
            hunger: self.state.cfg.params.life.newborn_hunger,
            thirst: 0.0,
            energy: 1.0,
            food: 0.0,
            water: 0.0,
            wood: 0.0,
            home,
            partner: None,
            mother: Some(mid),
            father: Some(fid),
            origin: label.clone(),
            label,
            values,
            task: None,
            last_birth: None,
            farm: None,
            build_progress: 0,
            surplus: 0.0,
            alive: true,
            death: None,
        })
    }

    /// Urgent needs end a multi-day task (a long walk, building) so the citizen decides again.
    fn should_interrupt(&self, i: usize, dependents: u32) -> bool {
        let p = &self.state.cfg.params;
        let c = &self.state.citizens[i];
        match c.task {
            None | Some(Task::FetchWater { .. }) => false,
            Some(Task::Rest) => self.household_water(i) < 1.0 && c.thirst >= p.ai.interrupt_thirst,
            Some(_) => {
                let out_of_water = self.household_water(i) < 1.0
                    && (c.thirst >= p.ai.interrupt_thirst || dependents > 0);
                let starving = c.hunger >= p.ai.interrupt_hunger && c.food < 1.0;
                out_of_water || starving || c.energy < p.needs.rest_below
            }
        }
    }

    /// Whether the citizen wants a hut of its own household.
    fn needs_hut(&self, i: usize) -> bool {
        let c = &self.state.citizens[i];
        let partner_surplus = self
            .alive_index(c.partner)
            .map_or(0.0, |j| self.state.citizens[j].surplus);
        if c.surplus + partner_surplus < self.state.cfg.params.work.hut_min_surplus {
            return false;
        }
        match self.hut_index(c.home) {
            None => true,
            Some(h) => {
                let builder = self.state.huts[h].builder;
                c.partner.is_some() && builder != c.id && Some(builder) != c.partner
            }
        }
    }

    /// Utility AI: score each action and pick the best. Value axes weight the scores.
    fn decide(&mut self, i: usize, dependents: u32) -> Option<Task> {
        let p = self.state.cfg.params.clone();
        let ai = &p.ai;
        let c = &self.state.citizens[i];
        // Water first when out of it and thirsty, even when tired; otherwise rest when tired.
        let water = self.household_water(i);
        let parched = water < 1.0 && c.thirst >= ai.interrupt_thirst;
        if parched {
            if let Some(task) = self.target_for(i, 0) {
                return Some(task);
            }
        }
        if c.energy < p.needs.rest_below {
            return Some(Task::Rest);
        }
        let t01 = axis01(c.values[self.axes.time]);
        let daily = p.needs.hunger_per_day / p.needs.meal_satiation;
        let reserve_days = p.work.reserve_days_present
            + (p.work.reserve_days_future - p.work.reserve_days_present) * t01;
        let target = daily * reserve_days * (1.0 + dependents as f64 * p.needs.child_meal_share);
        let store = self
            .hut_index(c.home)
            .map_or(0.0, |h| self.state.huts[h].store);
        let need = (1.0 - (c.food + store) / target.max(1e-9)).clamp(0.0, 1.0);
        let hunger = c.hunger;
        let wants_hut = self.needs_hut(i);

        let mut options: [(f64, u8); 5] = [
            // 0 water, 1 forage, 2 farm, 3 chop, 4 build
            (
                if water < p.needs.water_low * (1.0 + dependents as f64) {
                    ai.water_base + ai.water_thirst * c.thirst
                } else {
                    0.0
                },
                0,
            ),
            (
                need * (p.values.forage_base - p.values.forage_time * t01)
                    + hunger * ai.forage_hunger
                    + ai.forage_floor,
                1,
            ),
            (
                need * (p.values.farm_base + p.values.farm_time * t01)
                    * (1.0 - ai.farm_hunger_damp * hunger),
                2,
            ),
            (
                if wants_hut && c.wood < p.work.hut_wood {
                    (ai.chop_base + ai.chop_time * t01)
                        * (1.0 - ai.chop_need_damp * need)
                        * (1.0 - ai.chop_hunger_damp * hunger)
                } else {
                    0.0
                },
                3,
            ),
            (
                if wants_hut && c.wood >= p.work.hut_wood {
                    ai.build_base * (1.0 - ai.build_hunger_damp * hunger)
                } else {
                    0.0
                },
                4,
            ),
        ];
        // Highest score first; ties keep the order above.
        options.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (score, action) in options {
            if score <= 0.0 {
                break;
            }
            if let Some(task) = self.target_for(i, action) {
                return Some(task);
            }
        }
        None
    }

    fn target_for(&self, i: usize, action: u8) -> Option<Task> {
        let p = &self.state.cfg.params;
        let w = &self.state.world;
        let c = &self.state.citizens[i];
        let r = p.citizens.search_radius;
        match action {
            0 => self
                .water
                .nearest(w, c.x, c.y, p.citizens.water_search_radius)
                .map(|(x, y)| Task::FetchWater { x, y }),
            1 => w
                .nearest(c.x, c.y, r, |_, _, t| {
                    t.kind.is_walkable() && t.food >= p.work.forage_min_food
                })
                .map(|(x, y)| Task::Forage { x, y }),
            2 => {
                if let Some(idx) = c.farm {
                    let t = &w.tiles[idx];
                    if t.kind == TileKind::Farm && t.farmer == Some(c.id) {
                        let (x, y) = w.xy(idx);
                        return Some(Task::Farm { x, y });
                    }
                }
                let (cx, cy) = self
                    .hut_index(c.home)
                    .map_or((c.x, c.y), |h| (self.state.huts[h].x, self.state.huts[h].y));
                w.nearest(cx, cy, r, |_, _, t| {
                    t.hut.is_none()
                        && (t.kind.is_farmable()
                            || (t.kind == TileKind::Farm && t.farmer.is_none()))
                })
                .map(|(x, y)| Task::Farm { x, y })
            }
            3 => {
                let floor = self.wood_floor(i);
                w.nearest(c.x, c.y, r, |_, _, t| {
                    t.kind == TileKind::Forest && t.wood > floor + 1.0
                })
                .map(|(x, y)| Task::Chop { x, y })
            }
            4 => self.hut_site(i).map(|(x, y)| Task::Build { x, y }),
            _ => None,
        }
    }

    /// Nature axis: stewards leave wood standing so the forest regrows; exploiters clear it.
    fn wood_floor(&self, i: usize) -> f64 {
        let p = &self.state.cfg.params;
        let nature = self.state.citizens[i].values[self.axes.nature];
        p.resources.forest_wood_cap * nature.max(0.0) * p.values.steward_floor
    }

    /// Pick a hut site near the citizen: close to other huts (more so for cooperative citizens) and to
    /// water.
    fn hut_site(&self, i: usize) -> Option<(i32, i32)> {
        let p = &self.state.cfg.params.work;
        let w = &self.state.world;
        let c = &self.state.citizens[i];
        let coop = p.hut_coop_base + (1.0 - p.hut_coop_base) * axis01(c.values[self.axes.others]);
        // Settle by the household's farm when it has one.
        let farm = c.farm.or_else(|| {
            self.alive_index(c.partner)
                .and_then(|j| self.state.citizens[j].farm)
        });
        let (cx, cy) = farm.map_or((c.x, c.y), |idx| w.xy(idx));
        let mut best = None;
        let mut best_score = f64::NEG_INFINITY;
        let r = p.hut_search_radius;
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (cx + dx, cy + dy);
                if !w.in_bounds(x, y) {
                    continue;
                }
                let t = w.tile(x, y);
                if !t.kind.is_buildable() || t.hut.is_some() || t.farmer.is_some() {
                    continue;
                }
                let huts = self.huts_near[w.idx(x, y)] as u32;
                let crowd = if huts >= p.hut_crowd_max {
                    -(huts as f64)
                } else {
                    huts as f64
                };
                let Some(water) = self
                    .water
                    .nearest(w, x, y, p.hut_water_search)
                    .map(|(wx, wy)| cheb(x, y, wx, wy))
                else {
                    // Never settle out of reach of water.
                    continue;
                };
                let score = p.hut_cluster_weight * coop * crowd
                    - p.hut_water_weight * water as f64
                    - p.hut_distance_weight * cheb(cx, cy, x, y) as f64;
                if score > best_score {
                    best_score = score;
                    best = Some((x, y));
                }
            }
        }
        best
    }

    /// Carry out the current task: walk towards its target, and work when there.
    fn act(&mut self, i: usize, dependents: u32) {
        let Some(task) = self.state.citizens[i].task.clone() else {
            return;
        };
        let p = self.state.cfg.params.clone();
        let speed = p.citizens.move_tiles_per_day;
        let (tx, ty, reach) = match &task {
            Task::Forage { x, y }
            | Task::Farm { x, y }
            | Task::Chop { x, y }
            | Task::Build { x, y } => (*x, *y, 0),
            Task::FetchWater { x, y } => (*x, *y, 1),
            Task::Rest => match self.hut_index(self.state.citizens[i].home) {
                Some(h) => (self.state.huts[h].x, self.state.huts[h].y, 0),
                None => (self.state.citizens[i].x, self.state.citizens[i].y, 0),
            },
        };
        let (ox, oy) = (self.state.citizens[i].x, self.state.citizens[i].y);
        let (x, y) = step_towards(&self.state.world, ox, oy, tx, ty, reach, speed);
        {
            let c = &mut self.state.citizens[i];
            c.x = x;
            c.y = y;
        }
        if cheb(x, y, tx, ty) > reach {
            if (x, y) == (ox, oy) {
                if task == Task::Rest {
                    // Home is out of reach: rest where they are.
                    let c = &mut self.state.citizens[i];
                    c.energy = (c.energy + p.needs.energy_rest_away).min(1.0);
                }
                // No progress in a whole day: decide again tomorrow.
                self.state.citizens[i].task = None;
            }
            return;
        }
        let idx = self.state.world.idx(tx, ty);
        let work = p.needs.energy_per_work;
        let done = match task {
            Task::Rest => {
                let at_home = self.state.citizens[i].home.is_some();
                let c = &mut self.state.citizens[i];
                c.energy = (c.energy
                    + if at_home {
                        p.needs.energy_rest_home
                    } else {
                        p.needs.energy_rest_away
                    })
                .min(1.0);
                true
            }
            Task::FetchWater { .. } => {
                // Members of a household also haul water home for the hut store.
                let haul = if self.state.citizens[i].home.is_some() {
                    p.work.hut_water_haul
                } else {
                    0.0
                };
                let c = &mut self.state.citizens[i];
                c.water = p.needs.water_carry * (1.0 + dependents as f64) + haul;
                c.thirst = 0.0;
                true
            }
            Task::Forage { .. } => {
                self.awake.wake(idx);
                let t = &mut self.state.world.tiles[idx];
                let take = p.work.forage_per_day.min(t.food).max(0.0);
                t.food -= take;
                let c = &mut self.state.citizens[i];
                c.food += take;
                c.surplus += take;
                c.energy -= work;
                true
            }
            Task::Farm { .. } => {
                let id = self.state.citizens[i].id;
                self.awake.wake(idx);
                let t = &mut self.state.world.tiles[idx];
                let usable = t.hut.is_none()
                    && (t.kind.is_farmable()
                        || (t.kind == TileKind::Farm && t.farmer.is_none_or(|f| f == id)));
                if usable {
                    if t.kind != TileKind::Farm {
                        t.base = t.kind;
                        t.kind = TileKind::Farm;
                        t.food = 0.0;
                    }
                    t.farmer = Some(id);
                    t.growing += p.resources.farm_yield_per_work;
                    let harvest = t.ripe;
                    t.ripe = 0.0;
                    let c = &mut self.state.citizens[i];
                    c.farm = Some(idx);
                    c.food += harvest;
                    c.surplus += harvest;
                    c.energy -= work;
                }
                true
            }
            Task::Chop { .. } => {
                let floor = self.wood_floor(i);
                self.awake.wake(idx);
                let t = &mut self.state.world.tiles[idx];
                let cut = p.work.chop_per_day.min(t.wood - floor).max(0.0);
                if t.kind == TileKind::Forest && cut > 0.0 {
                    t.wood -= cut;
                    if t.wood <= p.resources.cleared_below {
                        t.kind = TileKind::Cleared;
                        t.base = TileKind::Cleared;
                        t.wood = 0.0;
                        t.food = 0.0;
                        t.cleared_days = 0;
                    }
                    let c = &mut self.state.citizens[i];
                    c.wood += cut;
                    c.energy -= work;
                }
                true
            }
            Task::Build { .. } => self.build_step(i, tx, ty),
        };
        if done {
            self.state.citizens[i].task = None;
        }
    }

    /// One day of hut building. Returns true when the task is over (built or site lost).
    fn build_step(&mut self, i: usize, x: i32, y: i32) -> bool {
        let p = self.state.cfg.params.clone();
        let idx = self.state.world.idx(x, y);
        let t = &self.state.world.tiles[idx];
        if !t.kind.is_buildable()
            || t.hut.is_some()
            || t.farmer.is_some()
            || self.state.citizens[i].wood < p.work.hut_wood
        {
            self.state.citizens[i].build_progress = 0;
            return true;
        }
        let c = &mut self.state.citizens[i];
        c.build_progress += 1;
        c.energy -= p.needs.energy_per_work;
        if c.build_progress < p.work.hut_build_days {
            return false;
        }
        c.build_progress = 0;
        c.wood -= p.work.hut_wood;
        let builder = c.id;
        let partner = c.partner;
        let old_home = c.home;
        let hut_id = self.state.next_hut;
        self.state.next_hut += 1;
        let (year, _) = self.day_of_year();
        self.state.huts.push(Hut {
            id: hut_id,
            x,
            y,
            built_year: year,
            builder,
            store: 0.0,
            water: 0.0,
            settlement: None,
        });
        self.state.world.tiles[idx].hut = Some(hut_id);
        self.rebuild_hut_index();
        self.count_hut(x, y, p.work.hut_cluster_radius, 1);
        // The builder, a partner and their children move in.
        let adult = p.citizens.adult_age;
        for c in self.state.citizens.iter_mut() {
            let child_of = c.mother == Some(builder) || c.father == Some(builder);
            let moves = c.id == builder
                || Some(c.id) == partner
                || (child_of && c.age_years() < adult && c.home == old_home);
            if c.alive && moves {
                c.home = Some(hut_id);
            }
        }
        self.emit(EventKind::HutBuilt {
            hut: hut_id,
            builder,
            x,
            y,
        });
        true
    }

    fn remove_dead(&mut self) {
        if self.state.citizens.iter().all(|c| c.alive) {
            return;
        }
        let dead: Vec<(u32, Option<usize>)> = self
            .state
            .citizens
            .iter()
            .filter(|c| !c.alive)
            .map(|c| (c.id, c.farm))
            .collect();
        for (_, farm) in &dead {
            if let Some(idx) = farm {
                self.state.world.tiles[*idx].farmer = None;
            }
        }
        self.state.citizens.retain(|c| c.alive);
        for c in self.state.citizens.iter_mut() {
            if let Some(p) = c.partner {
                if dead.binary_search_by_key(&p, |d| d.0).is_ok() {
                    c.partner = None;
                }
            }
        }
    }

    // ----- year end -----

    fn end_year(&mut self) -> YearOutput {
        let year = self.year();
        for c in self.state.citizens.iter_mut() {
            c.label = self.state.cfg.space.label(&c.values);
        }
        self.abandon_empty_huts();
        self.detect_settlements(year);
        let metrics = self.metrics(year);
        let frame = self.frame(year);
        self.state.counters = YearCounters::default();
        let events = std::mem::take(&mut self.events);
        YearOutput {
            metrics,
            frame,
            events,
        }
    }

    fn abandon_empty_huts(&mut self) {
        let mut empty = Vec::new();
        for h in &self.state.huts {
            if !self.state.citizens.iter().any(|c| c.home == Some(h.id)) {
                empty.push((h.id, h.x, h.y));
            }
        }
        for (id, x, y) in empty {
            let idx = self.state.world.idx(x, y);
            self.state.world.tiles[idx].hut = None;
            self.state.huts.retain(|h| h.id != id);
            self.rebuild_hut_index();
            let cr = self.state.cfg.params.work.hut_cluster_radius;
            self.count_hut(x, y, cr, -1);
            self.emit(EventKind::HutAbandoned { hut: id, x, y });
        }
    }

    /// Settlements: groups of 5+ huts linked by gaps of at most 2 tiles. A settlement keeps its id while it
    /// shares huts with its earlier self.
    fn detect_settlements(&mut self, year: u32) {
        let link_gap = self.state.cfg.params.settlements.link_gap;
        let min_huts = self.state.cfg.params.settlements.min_huts;
        let huts = &self.state.huts;
        let n = huts.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        for a in 0..n {
            for b in (a + 1)..n {
                if cheb(huts[a].x, huts[a].y, huts[b].x, huts[b].y) <= link_gap {
                    let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                    if ra != rb {
                        parent[ra.max(rb)] = ra.min(rb);
                    }
                }
            }
        }
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in 0..n {
            let r = find(&mut parent, i);
            groups.entry(r).or_default().push(i);
        }
        let old = std::mem::take(&mut self.state.settlements);
        let mut taken = vec![false; old.len()];
        let mut new = Vec::new();
        let mut founded = Vec::new();
        for members in groups.values().filter(|m| m.len() >= min_huts) {
            let ids: Vec<u32> = members.iter().map(|&i| huts[i].id).collect();
            let mut best: Option<(usize, usize)> = None;
            for (k, s) in old.iter().enumerate() {
                if taken[k] {
                    continue;
                }
                let overlap = ids
                    .iter()
                    .filter(|id| s.huts.binary_search(id).is_ok())
                    .count();
                if overlap > 0 && best.is_none_or(|(bo, _)| overlap > bo) {
                    best = Some((overlap, k));
                }
            }
            let (sx, sy) = members.iter().fold((0i64, 0i64), |(sx, sy), &i| {
                (sx + huts[i].x as i64, sy + huts[i].y as i64)
            });
            let m = members.len() as f64;
            let (cx, cy) = (
                (sx as f64 / m).round() as i32,
                (sy as f64 / m).round() as i32,
            );
            let (id, founded_year) = match best {
                Some((_, k)) => {
                    taken[k] = true;
                    (old[k].id, old[k].founded_year)
                }
                None => {
                    let id = self.state.next_settlement;
                    self.state.next_settlement += 1;
                    founded.push((id, cx, cy));
                    (id, year)
                }
            };
            new.push(Settlement {
                id,
                x: cx,
                y: cy,
                huts: ids,
                population: 0,
                founded_year,
            });
        }
        new.sort_by_key(|s| s.id);
        for h in self.state.huts.iter_mut() {
            h.settlement = new
                .iter()
                .find(|s| s.huts.binary_search(&h.id).is_ok())
                .map(|s| s.id);
        }
        for s in new.iter_mut() {
            s.population = self
                .state
                .citizens
                .iter()
                .filter(|c| c.home.is_some_and(|h| s.huts.binary_search(&h).is_ok()))
                .count() as u32;
        }
        for (k, s) in old.iter().enumerate() {
            if !taken[k] {
                self.emit(EventKind::SettlementAbandoned {
                    settlement: s.id,
                    x: s.x,
                    y: s.y,
                });
            }
        }
        for (id, x, y) in founded {
            self.emit(EventKind::SettlementFounded {
                settlement: id,
                x,
                y,
            });
        }
        self.state.settlements = new;
    }

    fn metrics(&self, year: u32) -> YearMetrics {
        let s = &self.state;
        let pop = s.citizens.len() as u32;
        let mut prevalence: BTreeMap<String, f64> = s
            .cfg
            .space
            .archetypes
            .iter()
            .map(|a| (a.id.clone(), 0.0))
            .collect();
        for c in &s.citizens {
            *prevalence.entry(c.label.clone()).or_insert(0.0) += 1.0;
        }
        if pop > 0 {
            for v in prevalence.values_mut() {
                *v /= pop as f64;
            }
        }
        let axes = s.cfg.space.axes.len();
        let mut mean_values = vec![0.0; axes];
        for c in &s.citizens {
            for (m, v) in mean_values.iter_mut().zip(&c.values) {
                *m += v;
            }
        }
        if pop > 0 {
            for m in mean_values.iter_mut() {
                *m /= pop as f64;
            }
        }
        let food_stock: f64 = s.citizens.iter().map(|c| c.food).sum::<f64>()
            + s.huts.iter().map(|h| h.store).sum::<f64>();
        // Wealth: food in hand, an equal share of the home store, and huts built (valued at their wood).
        let adult = s.cfg.params.citizens.adult_age;
        let hut_value = s.cfg.params.work.hut_wood;
        let wealth: Vec<f64> = s
            .citizens
            .iter()
            .filter(|c| c.age_years() >= adult)
            .map(|c| {
                let share = self.hut_index(c.home).map_or(0.0, |h| {
                    let residents = s
                        .citizens
                        .iter()
                        .filter(|o| o.home == c.home)
                        .count()
                        .max(1);
                    s.huts[h].store / residents as f64
                });
                let built = s.huts.iter().filter(|h| h.builder == c.id).count() as f64;
                c.food + share + built * hut_value
            })
            .collect();
        YearMetrics {
            year,
            population: pop,
            births: s.counters.births,
            deaths: s.counters.deaths.clone(),
            food_stock: r3(food_stock),
            huts: s.huts.len() as u32,
            settlements: s.settlements.len() as u32,
            wealth_gini: r3(gini(&wealth)),
            sharing_events: s.counters.sharing_events,
            thefts: s.counters.thefts,
            prevalence: prevalence.into_iter().map(|(k, v)| (k, r3(v))).collect(),
            mean_values: mean_values.into_iter().map(r3).collect(),
            farms: s
                .world
                .tiles
                .iter()
                .filter(|t| t.kind == TileKind::Farm)
                .count() as u32,
            forest_tiles: s
                .world
                .tiles
                .iter()
                .filter(|t| t.kind == TileKind::Forest)
                .count() as u32,
        }
    }

    fn frame(&mut self, year: u32) -> Frame {
        let kinds = self.state.world.kinds();
        let frame = self.build_frame(year, &kinds, &self.state.prev_kinds);
        self.state.prev_kinds = kinds;
        frame
    }

    fn build_frame(&self, year: u32, kinds: &[u8], prev: &[u8]) -> Frame {
        let tile_changes = kinds
            .iter()
            .zip(prev)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (a, _))| (i as u32, *a))
            .collect();
        let s = &self.state;
        Frame {
            year,
            tile_changes,
            citizens: s
                .citizens
                .iter()
                .map(|c| CitizenView {
                    id: c.id,
                    x: c.x,
                    y: c.y,
                    label: c.label.clone(),
                    origin: c.origin.clone(),
                    age: c.age_years(),
                    sex: if c.female { "f".into() } else { "m".into() },
                    home: c.home,
                    health: r3(c.health.max(0.0)),
                    hunger: r3(c.hunger),
                    values: c.values.iter().map(|v| r3(*v)).collect(),
                })
                .collect(),
            huts: s
                .huts
                .iter()
                .map(|h| HutView {
                    id: h.id,
                    x: h.x,
                    y: h.y,
                    built_year: h.built_year,
                    settlement: h.settlement,
                })
                .collect(),
            settlements: s
                .settlements
                .iter()
                .map(|st| SettlementView {
                    id: st.id,
                    x: st.x,
                    y: st.y,
                    huts: st.huts.len() as u32,
                    population: st.population,
                    founded_year: st.founded_year,
                })
                .collect(),
        }
    }
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

fn axes_of(cfg: &FullConfig) -> Result<Axes, String> {
    let get = |id: &str| {
        cfg.space
            .axis_index(id)
            .ok_or_else(|| format!("axis {id:?} missing"))
    };
    Ok(Axes {
        selfish: get("self")?,
        time: get("time")?,
        others: get("others")?,
        nature: get("nature")?,
    })
}

/// Map an axis value in -1..+1 to 0..1.
fn axis01(v: f64) -> f64 {
    ((v + 1.0) / 2.0).clamp(0.0, 1.0)
}

fn cheb(ax: i32, ay: i32, bx: i32, by: i32) -> i32 {
    (ax - bx).abs().max((ay - by).abs())
}

/// Walk up to `steps` tiles towards (tx, ty), stopping within `reach` of it. Greedy (diagonal first, then
/// straight) while that works; when blocked, follow a shortest path found by a breadth-first search in a
/// window around both points. Stops early if no path exists in the window.
fn step_towards(
    w: &World,
    mut x: i32,
    mut y: i32,
    tx: i32,
    ty: i32,
    reach: i32,
    steps: i32,
) -> (i32, i32) {
    let mut left = steps;
    while left > 0 && cheb(x, y, tx, ty) > reach {
        let (dx, dy) = ((tx - x).signum(), (ty - y).signum());
        let options = [(x + dx, y + dy), (x + dx, y), (x, y + dy)];
        let next = options.into_iter().find(|&(nx, ny)| {
            (nx, ny) != (x, y) && w.in_bounds(nx, ny) && w.tile(nx, ny).kind.is_walkable()
        });
        match next {
            Some((nx, ny)) => {
                x = nx;
                y = ny;
                left -= 1;
            }
            None => {
                let path = bfs_path(w, x, y, tx, ty, reach);
                for &(nx, ny) in path.iter().take(left as usize) {
                    x = nx;
                    y = ny;
                }
                break;
            }
        }
    }
    (x, y)
}

/// Margin around the start and target that a path search may use.
const PATH_MARGIN: i32 = 8;

/// Shortest walkable path (8-neighbour steps, fixed neighbour order) from (x, y) to any tile within `reach`
/// of (tx, ty), inside the bounding box of both points plus `PATH_MARGIN`. Excludes the start tile.
/// Empty if there is no such path.
fn bfs_path(w: &World, x: i32, y: i32, tx: i32, ty: i32, reach: i32) -> Vec<(i32, i32)> {
    let x0 = (x.min(tx) - PATH_MARGIN).max(0);
    let y0 = (y.min(ty) - PATH_MARGIN).max(0);
    let x1 = (x.max(tx) + PATH_MARGIN).min(w.width - 1);
    let y1 = (y.max(ty) + PATH_MARGIN).min(w.height - 1);
    let bw = (x1 - x0 + 1) as usize;
    let cell = |cx: i32, cy: i32| (cy - y0) as usize * bw + (cx - x0) as usize;
    let mut prev: Vec<u32> = vec![u32::MAX; bw * (y1 - y0 + 1) as usize];
    let start = cell(x, y);
    prev[start] = start as u32;
    let mut queue = std::collections::VecDeque::from([(x, y)]);
    while let Some((cx, cy)) = queue.pop_front() {
        if cheb(cx, cy, tx, ty) <= reach {
            let mut path = Vec::new();
            let (mut px, mut py) = (cx, cy);
            while (px, py) != (x, y) {
                path.push((px, py));
                let p = prev[cell(px, py)] as usize;
                px = x0 + (p % bw) as i32;
                py = y0 + (p / bw) as i32;
            }
            path.reverse();
            return path;
        }
        for (dx, dy) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            let (nx, ny) = (cx + dx, cy + dy);
            if nx < x0 || ny < y0 || nx > x1 || ny > y1 || !w.tile(nx, ny).kind.is_walkable() {
                continue;
            }
            let n = cell(nx, ny);
            if prev[n] == u32::MAX {
                prev[n] = cell(cx, cy) as u32;
                queue.push_back((nx, ny));
            }
        }
    }
    Vec::new()
}

/// Split `total` settlers across the mix by largest remainder (deterministic; ties by archetype id).
fn allocate(mix: &BTreeMap<String, f64>, total: u32) -> Vec<(String, u32)> {
    let sum: f64 = mix.values().sum();
    let mut out: Vec<(String, u32, f64)> = mix
        .iter()
        .map(|(id, share)| {
            let exact = share / sum * total as f64;
            (id.clone(), exact.floor() as u32, exact - exact.floor())
        })
        .collect();
    let assigned: u32 = out.iter().map(|o| o.1).sum();
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by(|&a, &b| out[b].2.total_cmp(&out[a].2).then(a.cmp(&b)));
    for &k in order.iter().take((total - assigned) as usize) {
        out[k].1 += 1;
    }
    out.into_iter().map(|(id, n, _)| (id, n)).collect()
}

/// Citizens bucketed by coarse cell, rebuilt each day.
struct Grid {
    cols: i32,
    rows: i32,
    cells: Vec<Vec<usize>>,
}

impl Grid {
    fn build(s: &State, keep: impl Fn(&Citizen) -> bool) -> Grid {
        let cols = (s.world.width + CELL - 1) / CELL;
        let rows = (s.world.height + CELL - 1) / CELL;
        let mut cells = vec![Vec::new(); (cols * rows) as usize];
        for (i, c) in s.citizens.iter().enumerate() {
            if c.alive && keep(c) {
                cells[((c.y / CELL) * cols + c.x / CELL) as usize].push(i);
            }
        }
        Grid { cols, rows, cells }
    }

    /// Citizen indices in cells overlapping the square of `radius` around (x, y), in no particular order.
    /// Callers must pick results in an order-independent way (for example the lowest index).
    fn near(&self, x: i32, y: i32, radius: i32) -> impl Iterator<Item = usize> + '_ {
        let (cx0, cx1) = (
            ((x - radius) / CELL).max(0),
            ((x + radius) / CELL).min(self.cols - 1),
        );
        let (cy0, cy1) = (
            ((y - radius) / CELL).max(0),
            ((y + radius) / CELL).min(self.rows - 1),
        );
        (cy0..=cy1).flat_map(move |cy| {
            (cx0..=cx1)
                .flat_map(move |cx| self.cells[(cy * self.cols + cx) as usize].iter().copied())
        })
    }
}

/// The largest radius any water search uses; `WaterIndex` answers every search up to it.
fn water_radius(cfg: &FullConfig) -> i32 {
    let p = &cfg.params;
    p.citizens
        .water_search_radius
        .max(p.work.hut_water_search)
        .max(1)
}

/// For every tile, the water tile `World::nearest` would return within `radius` (or none). Water tiles
/// never change, so this is exact: for any r <= radius, `World::nearest(x, y, r, water)` is the cached tile
/// if it lies within r, else None (the ring scan finds the same first hit for every radius that reaches it).
struct WaterIndex {
    radius: i32,
    nearest: Vec<Option<(i32, i32)>>,
}

impl WaterIndex {
    fn build(w: &World, radius: i32) -> WaterIndex {
        let nearest = (0..w.tiles.len())
            .map(|i| {
                let (x, y) = w.xy(i);
                w.nearest(x, y, radius, |_, _, t| t.kind == TileKind::Water)
            })
            .collect();
        WaterIndex { radius, nearest }
    }

    fn nearest(&self, w: &World, x: i32, y: i32, r: i32) -> Option<(i32, i32)> {
        debug_assert!(
            r <= self.radius,
            "water search radius {r} beyond index radius"
        );
        if r > self.radius {
            return w.nearest(x, y, r, |_, _, t| t.kind == TileKind::Water);
        }
        self.nearest[w.idx(x, y)].filter(|&(wx, wy)| cheb(x, y, wx, wy) <= r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocate_largest_remainder() {
        let mut mix = BTreeMap::new();
        mix.insert("a".to_string(), 1.0);
        mix.insert("b".to_string(), 1.0);
        mix.insert("c".to_string(), 1.0);
        let out = allocate(&mix, 50);
        assert_eq!(out.iter().map(|o| o.1).sum::<u32>(), 50);
        assert_eq!(
            out,
            vec![("a".into(), 17), ("b".into(), 17), ("c".into(), 16)]
        );
    }
}
