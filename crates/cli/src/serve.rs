//! `planet serve`: run one simulation live and serve it to browser viewers (docs/live-protocol.md).
//!
//! Threads: the HTTP thread parses requests and only queues commands; one sim thread owns the engine and
//! the run store, drains the queue at day boundaries and pushes messages to subscribers. The engine stays
//! single-threaded and does no I/O; wall-clock time is used here only to pace the run, never to time nudges
//! (they key off the recorded day `t`).

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use engine::config::Nudge;
use engine::events::{Event, EventKind};
use engine::{FullConfig, Sim, YearOutput};
use serde::Deserialize;
use serde_json::{json, Value};
use store::RunStore;

pub const LIVE_FORMAT: &str = "planet-live";
pub const LIVE_VERSION: u32 = 1;
/// Frames sent per second per viewer, at most. Faster runs skip frames and fold their tile changes into
/// the next frame sent.
pub const MAX_FRAMES_PER_SECOND: f64 = 30.0;
const MAX_BODY: u64 = 64 * 1024;
const SUB_QUEUE: usize = 256;

pub struct ServeOpts {
    pub cfg: FullConfig,
    pub id: String,
    pub dir: PathBuf,
    pub force: bool,
    pub port: u16,
    pub max_years: u32,
    /// Extra browser origins allowed besides http://localhost:* and http://127.0.0.1:*.
    pub allow_origins: Vec<String>,
}

/// A control command (`POST /api/control`).
#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Control {
    Play,
    Pause,
    Step {
        days: u32,
    },
    Speed {
        days_per_second: f64,
        frame_every_days: u32,
    },
    Stop,
}

/// An answer to a queued command: a JSON body, or an HTTP status and an error message.
pub type Reply = std::result::Result<Value, (u16, String)>;

pub enum Cmd {
    Control(Control, Sender<Reply>),
    Nudge(Nudge, Sender<Reply>),
    Subscribe(SyncSender<String>),
}

struct Sub {
    tx: SyncSender<String>,
    /// Tile kinds as of the last frame sent to this viewer.
    prev: Vec<u8>,
    last_frame: Option<Instant>,
    /// A frame is due but was held back by the frame-rate cap or a full queue.
    dirty: bool,
}

/// The live run: engine, store and play state. Driven by the sim thread, or directly by tests.
pub struct Live {
    pub sim: Sim,
    store: RunStore,
    id: String,
    max_years: u32,
    snap_every: u32,
    playing: bool,
    days_per_second: f64,
    frame_every_days: u32,
    ended: bool,
    /// Every finished year as a YearMessage JSON string, for late joiners.
    years: Vec<String>,
    /// How many of the year-in-progress events have been looked at (for nudge messages).
    seen_events: usize,
    subs: Vec<Sub>,
}

impl Live {
    pub fn new(opts: &ServeOpts) -> Result<Live> {
        let mut store = RunStore::create(&opts.dir, &opts.id, &opts.cfg, opts.force)?;
        let snap_every = opts.cfg.params.output.snapshot_years.max(1);
        let (sim, landing) = Sim::new(opts.cfg.clone()).map_err(|e| anyhow!(e))?;
        store.write_year(&landing, Some(&sim.snapshot()))?;
        let years = vec![year_message(&landing)?];
        Ok(Live {
            sim,
            store,
            id: opts.id.clone(),
            max_years: opts.max_years,
            snap_every,
            playing: false,
            days_per_second: 360.0,
            frame_every_days: 30,
            ended: false,
            years,
            seen_events: 0,
            subs: Vec::new(),
        })
    }

    pub fn status(&self) -> Value {
        let (year, day) = self.sim.calendar();
        json!({
            "playing": self.playing,
            "t": self.sim.t(),
            "year": year,
            "day": day,
            "days_per_second": self.days_per_second,
            "frame_every_days": self.frame_every_days,
            "max_frames_per_second": MAX_FRAMES_PER_SECOND,
            "max_years": self.max_years,
            "ended": self.ended,
            "treated": self.sim.state.cfg.run.treated(),
            "run_id": self.id,
        })
    }

    fn live_frame(&self, prev: &mut Vec<u8>) -> Value {
        let (year, day) = self.sim.calendar();
        json!({ "year": year, "day": day, "t": self.sim.t(), "frame": self.sim.live_frame(prev) })
    }

    fn hello(&self, prev: &mut Vec<u8>) -> Result<String> {
        let mut map = serde_json::to_value(self.sim.map_info())?;
        map["tiles"] = json!(self.sim.tile_kinds());
        let mut run = serde_json::to_value(self.sim.run_info(&self.id, 0))?;
        run["end_year"] = json!(self.sim.year());
        let frame = self.live_frame(prev);
        let years: Vec<Value> = self
            .years
            .iter()
            .map(|y| serde_json::from_str(y))
            .collect::<std::result::Result<_, _>>()?;
        Ok(sse(
            "hello",
            &json!({
                "format": LIVE_FORMAT,
                "version": LIVE_VERSION,
                "run": run,
                "map": map,
                "status": self.status(),
                "frame": frame,
                "years": years,
            }),
        ))
    }

    /// Queue a message for every viewer. A viewer whose queue is full or closed is dropped (it reconnects
    /// and gets a fresh `hello`).
    fn broadcast(&mut self, msg: String) {
        self.subs.retain(|s| s.tx.try_send(msg.clone()).is_ok());
    }

    fn broadcast_status(&mut self) {
        let msg = sse("status", &self.status());
        self.broadcast(msg);
    }

    /// Send held-back frames to viewers whose frame-rate allowance has come round. `force` ignores the cap
    /// (a user's `step`).
    fn flush_frames(&mut self, force: bool) {
        let min_gap = Duration::from_secs_f64(1.0 / MAX_FRAMES_PER_SECOND);
        let mut subs = std::mem::take(&mut self.subs);
        subs.retain_mut(|s| {
            if !s.dirty || (!force && s.last_frame.is_some_and(|t| t.elapsed() < min_gap)) {
                return true;
            }
            let mut prev = s.prev.clone();
            let msg = sse("frame", &self.live_frame(&mut prev));
            match s.tx.try_send(msg) {
                Ok(()) => {
                    s.prev = prev;
                    s.dirty = false;
                    s.last_frame = Some(Instant::now());
                    true
                }
                // Slow viewer: skip this frame; the next one carries the folded tile changes.
                Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            }
        });
        self.subs = subs;
    }

    pub fn subscribe(&mut self, tx: SyncSender<String>) {
        let mut prev = Vec::new();
        let Ok(msg) = self.hello(&mut prev) else {
            return;
        };
        if tx.try_send(msg).is_ok() {
            self.subs.push(Sub {
                tx,
                prev,
                last_frame: Some(Instant::now()),
                dirty: false,
            });
        }
    }

    pub fn control(&mut self, c: Control) -> Reply {
        if self.ended {
            return Err((409, "run ended".into()));
        }
        match c {
            Control::Play => self.playing = true,
            Control::Pause => self.playing = false,
            Control::Step { days } => {
                if self.playing {
                    return Err((409, "pause before stepping".into()));
                }
                if !(1..=3600).contains(&days) {
                    return Err((400, "days must be 1 to 3600".into()));
                }
                self.advance(days).map_err(|e| (500, e.to_string()))?;
                for s in &mut self.subs {
                    s.dirty = true;
                }
                self.flush_frames(true);
            }
            Control::Speed {
                days_per_second,
                frame_every_days,
            } => {
                if !(1.0..=36_000.0).contains(&days_per_second) {
                    return Err((400, "days_per_second must be 1 to 36000".into()));
                }
                if !(1..=360).contains(&frame_every_days) {
                    return Err((400, "frame_every_days must be 1 to 360".into()));
                }
                self.days_per_second = days_per_second;
                self.frame_every_days = frame_every_days;
            }
            Control::Stop => self.end().map_err(|e| (500, e.to_string()))?,
        }
        self.broadcast_status();
        Ok(json!({ "ok": true }))
    }

    /// Schedule a nudge for the start of the next day (keyed to the current day `t`) and record it in the
    /// run's config. Its `nudge` message goes out when it is applied.
    pub fn nudge(&mut self, n: Nudge) -> Reply {
        if self.ended {
            return Err((409, "run ended".into()));
        }
        let t = self.sim.schedule_nudge(n).map_err(|e| (400, e))?;
        self.store
            .set_config(&self.sim.state.cfg)
            .map_err(|e| (500, e.to_string()))?;
        let id = self.sim.state.cfg.run.nudges.len() - 1;
        self.broadcast_status();
        Ok(json!({ "ok": true, "id": id, "t": t }))
    }

    /// Simulate `days` days (or up to the end of the run): store each finished year, tell viewers about
    /// applied nudges and finished years, and mark frames due.
    pub fn advance(&mut self, days: u32) -> Result<()> {
        for _ in 0..days {
            if self.ended {
                break;
            }
            let out = self.sim.step_day();
            let new: Vec<Event> = match &out {
                Some(o) => o.events[self.seen_events.min(o.events.len())..].to_vec(),
                None => self.sim.pending_events()[self.seen_events..].to_vec(),
            };
            self.seen_events = if out.is_some() {
                0
            } else {
                self.sim.pending_events().len()
            };
            for e in new {
                if let EventKind::Nudge { .. } = e.kind {
                    let mut v = serde_json::to_value(&e)?;
                    v["t"] = json!(self.sim.t());
                    let msg = sse("nudge", &v);
                    self.broadcast(msg);
                }
            }
            if let Some(o) = out {
                let year = self.sim.year();
                let last = year >= self.max_years;
                let snap =
                    (year.is_multiple_of(self.snap_every) || last).then(|| self.sim.snapshot());
                self.store.write_year(&o, snap.as_ref())?;
                let msg = year_message(&o)?;
                self.years.push(msg.clone());
                self.broadcast(format!("event: year\ndata: {msg}\n\n"));
                if last {
                    self.end()?;
                }
            }
            if self.sim.t().is_multiple_of(self.frame_every_days as u64) {
                for s in &mut self.subs {
                    s.dirty = true;
                }
            }
        }
        Ok(())
    }

    /// End the run: record the final config, write the flat files, keep serving the final state.
    pub fn end(&mut self) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        // A run stopped mid-year keeps its finished years only; days after the last year end are dropped.
        self.store.set_config(&self.sim.state.cfg)?;
        let run = self.sim.run_info(&self.id, 0);
        let map = self.sim.map_info();
        let summary = self.store.finish(&run, &map)?;
        eprintln!(
            "run {} ended at year {}: {} citizens; outputs in {}",
            self.id,
            self.sim.year(),
            summary.final_population,
            self.store.dir.display()
        );
        self.ended = true;
        self.playing = false;
        for s in &mut self.subs {
            s.dirty = true;
        }
        self.flush_frames(true);
        self.broadcast_status();
        Ok(())
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Control(c, reply) => {
                let r = self.control(c);
                reply.send(r).ok();
            }
            Cmd::Nudge(n, reply) => {
                let r = self.nudge(n);
                reply.send(r).ok();
            }
            Cmd::Subscribe(tx) => self.subscribe(tx),
        }
    }

    /// The sim thread's loop: commands are drained between days; while playing, days are paced to
    /// `days_per_second`.
    pub fn run(mut self, rx: Receiver<Cmd>) {
        let mut budget = 0.0f64;
        let mut last = Instant::now();
        loop {
            if !self.playing {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(cmd) => self.handle(cmd),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                self.flush_frames(false);
                budget = 0.0;
                last = Instant::now();
                continue;
            }
            while let Ok(cmd) = rx.try_recv() {
                self.handle(cmd);
            }
            let now = Instant::now();
            budget += now.duration_since(last).as_secs_f64() * self.days_per_second;
            last = now;
            // At most one frame interval per pass, so a pause or nudge lands within about one frame even
            // when the sim has fallen behind wall time.
            let days = budget.floor().min(self.frame_every_days as f64) as u32;
            budget -= days as f64;
            if days > 0 {
                if let Err(e) = self.advance(days) {
                    eprintln!("planet serve: {e:#}");
                    self.playing = false;
                    self.broadcast_status();
                }
            }
            self.flush_frames(false);
            if days == 0 {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn year_message(o: &YearOutput) -> Result<String> {
    Ok(serde_json::to_string(
        &json!({ "metrics": o.metrics, "events": o.events }),
    )?)
}

fn sse(event: &str, data: &Value) -> String {
    format!("event: {event}\ndata: {data}\n\n")
}

/// Run the server until the process is stopped.
pub fn serve(opts: ServeOpts) -> Result<()> {
    let server = tiny_http::Server::http(("127.0.0.1", opts.port))
        .map_err(|e| anyhow!("cannot listen on 127.0.0.1:{}: {e}", opts.port))?;
    serve_on(server, opts)
}

/// Serve on an already bound listener (tests bind port 0).
pub fn serve_on(server: tiny_http::Server, opts: ServeOpts) -> Result<()> {
    let port = server.server_addr().to_ip().map_or(opts.port, |a| a.port());
    let live = Live::new(&opts)?;
    eprintln!(
        "planet serve: run {} on http://127.0.0.1:{port} (paused at year 0; outputs in {})",
        opts.id,
        opts.dir.display()
    );
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || live.run(rx));
    let policy = Policy {
        port,
        allow_origins: opts.allow_origins,
        run_id: opts.id,
    };
    for req in server.incoming_requests() {
        handle_request(req, &tx, &policy);
    }
    Ok(())
}

/// Who may talk to the server. Binding to 127.0.0.1 does not stop other web pages in the browser, so:
/// the Host header must name this server (blocks DNS rebinding), a browser Origin must be localhost (or
/// listed), and POSTs must be application/json (which forces a CORS preflight).
pub struct Policy {
    pub port: u16,
    pub allow_origins: Vec<String>,
    pub run_id: String,
}

impl Policy {
    fn host_ok(&self, host: Option<&str>) -> bool {
        host.is_some_and(|h| {
            h == format!("127.0.0.1:{}", self.port) || h == format!("localhost:{}", self.port)
        })
    }

    fn origin_ok(&self, origin: &str) -> bool {
        if self.allow_origins.iter().any(|o| o == origin) {
            return true;
        }
        for prefix in ["http://localhost", "http://127.0.0.1"] {
            if let Some(rest) = origin.strip_prefix(prefix) {
                if rest.is_empty() {
                    return true;
                }
                if let Some(port) = rest.strip_prefix(':') {
                    return !port.is_empty() && port.chars().all(|c| c.is_ascii_digit());
                }
            }
        }
        false
    }
}

fn header<'a>(req: &'a tiny_http::Request, name: &str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn respond(req: tiny_http::Request, code: u16, body: &Value, origin: Option<&str>) {
    let mut resp = tiny_http::Response::from_string(body.to_string())
        .with_status_code(code)
        .with_header(h("Content-Type", "application/json"));
    if let Some(o) = origin {
        resp = resp
            .with_header(h("Access-Control-Allow-Origin", o))
            .with_header(h("Vary", "Origin"));
    }
    req.respond(resp).ok();
}

fn h(k: &str, v: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("valid header")
}

fn handle_request(mut req: tiny_http::Request, tx: &Sender<Cmd>, policy: &Policy) {
    if !policy.host_ok(header(&req, "Host")) {
        return respond(req, 403, &json!({ "error": "bad Host header" }), None);
    }
    let origin = header(&req, "Origin").map(str::to_string);
    if let Some(o) = &origin {
        if !policy.origin_ok(o) {
            return respond(req, 403, &json!({ "error": "origin not allowed" }), None);
        }
    }
    let cors = origin.as_deref();
    let method = req.method().clone();
    let url = req.url().split('?').next().unwrap_or("").to_string();
    use tiny_http::Method::*;
    match (method, url.as_str()) {
        (Options, _) => {
            let mut resp = tiny_http::Response::empty(204)
                .with_header(h("Access-Control-Allow-Methods", "GET, POST, OPTIONS"))
                .with_header(h("Access-Control-Allow-Headers", "Content-Type"))
                .with_header(h("Access-Control-Max-Age", "600"));
            if let Some(o) = cors {
                resp = resp
                    .with_header(h("Access-Control-Allow-Origin", o))
                    .with_header(h("Vary", "Origin"));
            }
            req.respond(resp).ok();
        }
        (Get, "/api/health") => respond(
            req,
            200,
            &json!({ "ok": true, "format": LIVE_FORMAT, "version": LIVE_VERSION, "run_id": policy.run_id }),
            cors,
        ),
        (Get, "/api/stream") => {
            let (stx, srx) = mpsc::sync_channel(SUB_QUEUE);
            if tx.send(Cmd::Subscribe(stx)).is_err() {
                return respond(req, 503, &json!({ "error": "run stopped" }), cors);
            }
            let cors = cors.map(str::to_string);
            thread::spawn(move || stream(req, srx, cors));
        }
        (Post, path @ ("/api/control" | "/api/nudge")) => {
            let json_body = header(&req, "Content-Type").is_some_and(|c| {
                c.trim()
                    .to_ascii_lowercase()
                    .starts_with("application/json")
            });
            if !json_body {
                return respond(
                    req,
                    415,
                    &json!({ "error": "Content-Type must be application/json" }),
                    cors,
                );
            }
            let mut body = String::new();
            if req
                .as_reader()
                .take(MAX_BODY)
                .read_to_string(&mut body)
                .is_err()
            {
                return respond(req, 400, &json!({ "error": "unreadable body" }), cors);
            }
            let (rtx, rrx) = mpsc::channel();
            let cmd = if path == "/api/control" {
                serde_json::from_str::<Control>(&body).map(|c| Cmd::Control(c, rtx))
            } else {
                serde_json::from_str::<Nudge>(&body).map(|n| Cmd::Nudge(n, rtx))
            };
            let cmd = match cmd {
                Ok(c) => c,
                Err(e) => return respond(req, 400, &json!({ "error": e.to_string() }), cors),
            };
            if tx.send(cmd).is_err() {
                return respond(req, 503, &json!({ "error": "run stopped" }), cors);
            }
            match rrx.recv_timeout(Duration::from_secs(30)) {
                Ok(Ok(v)) => respond(req, 202, &v, cors),
                Ok(Err((code, msg))) => respond(req, code, &json!({ "error": msg }), cors),
                Err(_) => respond(
                    req,
                    503,
                    &json!({ "error": "no answer from the run" }),
                    cors,
                ),
            }
        }
        _ => respond(req, 404, &json!({ "error": "not found" }), cors),
    }
}

/// Write server-sent events to one viewer until it goes away.
fn stream(req: tiny_http::Request, rx: Receiver<String>, cors: Option<String>) {
    let mut w = req.into_writer();
    let mut head = String::from(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n",
    );
    if let Some(o) = cors {
        head.push_str(&format!(
            "Access-Control-Allow-Origin: {o}\r\nVary: Origin\r\n"
        ));
    }
    head.push_str("\r\nretry: 2000\n\n");
    if w.write_all(head.as_bytes())
        .and_then(|_| w.flush())
        .is_err()
    {
        return;
    }
    loop {
        let msg = match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => ": ping\n\n".to_string(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if w.write_all(msg.as_bytes()).and_then(|_| w.flush()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader};
    use std::net::TcpStream;
    use std::path::Path;

    use engine::config::RunConfig;

    fn cfg(seed: u64, years: u32) -> FullConfig {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mix = BTreeMap::from([
            ("communards".to_string(), 0.5),
            ("free_traders".to_string(), 0.5),
        ]);
        store::load_config(
            &repo.join("configs/default.toml"),
            &repo.join("configs/archetypes.toml"),
            RunConfig {
                seed,
                years,
                mix,
                nudges: Vec::new(),
            },
        )
        .unwrap()
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("planet-serve-test-{}-{name}", std::process::id()))
    }

    fn opts(name: &str, seed: u64, years: u32) -> ServeOpts {
        ServeOpts {
            cfg: cfg(seed, years),
            id: name.into(),
            dir: tmp(name),
            force: true,
            port: 0,
            max_years: years,
            allow_origins: Vec::new(),
        }
    }

    /// A served run with nudges, replayed by `planet run` from its written config, gives byte-identical
    /// outputs: nudges key off the recorded day, not wall-clock time or request arrival.
    #[test]
    fn served_run_with_nudges_replays_exactly() {
        let o = opts("live", 21, 8);
        let mut live = Live::new(&o).unwrap();
        live.advance(200).unwrap();
        live.nudge(Nudge::Drought { days: 90 }).unwrap();
        live.advance(333).unwrap();
        live.nudge(Nudge::Plague { share: 0.2 }).unwrap();
        live.nudge(Nudge::Bounty {
            x: 60,
            y: 60,
            radius: 8,
        })
        .unwrap();
        live.advance(400).unwrap();
        let near = live.sim.state.citizens[0].clone();
        live.nudge(Nudge::Culture {
            x: near.x,
            y: near.y,
            radius: 10,
            archetype: "keepers".into(),
            strength: 0.7,
        })
        .unwrap();
        live.advance(360 * 8).unwrap();
        assert!(live.ended, "run ends at max_years");
        assert_eq!(live.sim.state.cfg.run.nudges.len(), 4);

        let written = store::load_full_config(&o.dir.join("config.json")).unwrap();
        assert_eq!(written.run.nudges.len(), 4);
        let replay = tmp("replay");
        let summary = store::run(&replay, "replay", written, true).unwrap();
        assert!(summary.treated);
        for f in ["metrics.csv", "events.jsonl"] {
            assert_eq!(
                std::fs::read(o.dir.join(f)).unwrap(),
                std::fs::read(replay.join(f)).unwrap(),
                "{f} differs"
            );
        }
        let events = std::fs::read_to_string(replay.join("events.jsonl")).unwrap();
        assert_eq!(events.matches("\"kind\":\"nudge\"").count(), 4);
        assert!(events.contains("\"died\":"), "plague reports deaths");
    }

    #[test]
    fn step_day_equals_run_year() {
        let (mut a, _) = Sim::new(cfg(5, 3)).unwrap();
        let (mut b, _) = Sim::new(cfg(5, 3)).unwrap();
        for _ in 0..3 {
            let ya = a.run_year();
            let yb = loop {
                if let Some(y) = b.step_day() {
                    break y;
                }
            };
            assert_eq!(
                serde_json::to_string(&(&ya.metrics, &ya.frame, &ya.events)).unwrap(),
                serde_json::to_string(&(&yb.metrics, &yb.frame, &yb.events)).unwrap()
            );
        }
    }

    fn start_server(name: &str) -> u16 {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let o = opts(name, 3, 5);
        thread::spawn(move || serve_on(server, o).unwrap());
        port
    }

    /// Send one raw HTTP request; return the status code and the raw response head plus body.
    fn request(port: u16, raw: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).ok();
        let code = out
            .split(' ')
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        (code, out)
    }

    fn post(
        port: u16,
        path: &str,
        host: &str,
        origin: Option<&str>,
        ctype: &str,
        body: &str,
    ) -> (u16, String) {
        let origin = origin.map_or(String::new(), |o| format!("Origin: {o}\r\n"));
        request(
            port,
            &format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Content-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
    }

    #[test]
    fn http_security_rules() {
        let port = start_server("http-security");
        let host = format!("127.0.0.1:{port}");
        let get = |h: &str, path: &str| {
            request(
                port,
                &format!("GET {path} HTTP/1.1\r\nHost: {h}\r\nConnection: close\r\n\r\n"),
            )
        };
        assert_eq!(get(&host, "/api/health").0, 200);
        assert_eq!(get("evil.example:80", "/api/health").0, 403, "Host checked");
        let body = r#"{"type":"plague","share":0.5}"#;
        assert_eq!(
            post(
                port,
                "/api/nudge",
                &host,
                Some("http://localhost:5173"),
                "text/plain",
                body
            )
            .0,
            415,
            "text/plain POST refused"
        );
        assert_eq!(
            post(
                port,
                "/api/nudge",
                &host,
                Some("https://evil.example"),
                "application/json",
                body
            )
            .0,
            403,
            "foreign origin refused"
        );
        let (code, resp) = post(
            port,
            "/api/nudge",
            &host,
            Some("http://localhost:5173"),
            "application/json",
            r#"{"type":"bounty","x":10,"y":10,"radius":3}"#,
        );
        assert_eq!(code, 202, "{resp}");
        assert!(
            resp.contains("Access-Control-Allow-Origin: http://localhost:5173"),
            "{resp}"
        );
        assert!(resp.contains("\"id\":0"), "{resp}");
        assert_eq!(
            post(
                port,
                "/api/nudge",
                &host,
                None,
                "application/json",
                r#"{"type":"plague","share":2.0}"#
            )
            .0,
            400,
            "out-of-range nudge refused"
        );
        assert_eq!(
            post(
                port,
                "/api/control",
                &host,
                None,
                "application/json",
                r#"{"cmd":"step","days":30}"#
            )
            .0,
            202
        );
    }

    #[test]
    fn stream_starts_with_hello() {
        let port = start_server("http-stream");
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(
            s,
            "GET /api/stream HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"
        )
        .unwrap();
        let mut lines = BufReader::new(s).lines();
        let mut seen = Vec::new();
        for line in lines.by_ref().take(20) {
            let line = line.unwrap();
            if let Some(data) = line.strip_prefix("data: ") {
                let v: Value = serde_json::from_str(data).unwrap();
                assert_eq!(v["format"], LIVE_FORMAT);
                assert_eq!(v["frame"]["t"], 0);
                assert_eq!(v["years"].as_array().unwrap().len(), 1);
                break;
            }
            seen.push(line);
        }
        assert!(seen.iter().any(|l| l == "retry: 2000"), "{seen:?}");
        assert!(seen.iter().any(|l| l == "event: hello"), "{seen:?}");
    }
}
