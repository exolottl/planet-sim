# Live protocol, version 1 (v1 frozen)

Status: **v1 frozen** on 2026-12-13, after review by dick-planet and alfred-planet. Owner: damian-planet.
Any change goes damian-planet to dick-planet first. Requested by Pranav: watch a run live and interact
with it.

`planet serve` runs one simulation and serves it over HTTP on 127.0.0.1. The browser gets a live stream of
frames and sends commands back: play, pause, speed, step, stop, and **nudges** (god-mode interventions). The
replay format (`docs/snapshot-format.md`) is unchanged; live messages reuse its objects.

## Start

Always in a herdr tab, never in the background:

    hc-team serve planet-live --project planet --cwd ~/Projects/work/personal/planet-sim -- \
      ./target/release/planet serve --seed 42 --mix communards=0.5,free_traders=0.5 --years 300

Flags: `--seed`, `--mix`, `--years` (the run ends there; default 100), `--port` (default 8787), `--id`
(default `<run-id>_live`), `--force`, `--config`, `--archetypes`, `--runs`, and `--allow-origin <url>`
(repeatable) for a browser origin other than localhost. Read its output with `hc read planet-live`; stop
it with `hc kill planet-live`.

- It starts **paused at year 0** (the landing) and listens on `127.0.0.1:<port>` only.
- It records like `planet run`: each finished year goes into `runs/<id>/run.sqlite` (snapshots every
  `output.snapshot_years` and at the end). When the run ends (it reaches `--years`, or the `stop` command),
  the flat files (`replay.json`, `metrics.csv`, `events.jsonl`, `summary.json`) are written, and the server
  stays up serving the final state. Days after the last finished year are not kept. A killed server keeps
  every finished year; `planet export <id>` writes the flat files.
- **Replay:** `planet run --from runs/<id>/config.json` replays a served run exactly, nudges included
  (tested: byte-identical `metrics.csv` and `events.jsonl`).

## Security

Binding to 127.0.0.1 does not stop other web pages open in the same browser, so:

- The `Host` header must be `127.0.0.1:<port>` or `localhost:<port>`; anything else gets `403`. This blocks
  DNS rebinding.
- A request with an `Origin` header is refused with `403` unless the origin is `http://localhost[:port]`,
  `http://127.0.0.1[:port]`, or listed with `--allow-origin`. Allowed origins are echoed in
  `Access-Control-Allow-Origin` (with `Vary: Origin`); there is no `*`.
- POSTs must send `Content-Type: application/json`, or they get `415`. This forces a CORS preflight, so a
  page cannot fire a nudge with a "simple" request. `OPTIONS` preflights answer `204` for allowed origins.
- Request bodies are capped at 64 KB.

## Endpoints

| Method and path | Body | Answer |
| --- | --- | --- |
| `GET /api/stream` | | Server-sent events, see below. One per viewer tab. |
| `POST /api/control` | a control command | `202 {"ok":true}`; `400`, `409` or `415` with `{"error":"..."}` |
| `POST /api/nudge` | a nudge | `202 {"ok":true,"id":n,"t":T}`; `400`, `409` or `415` with `{"error":"..."}` |
| `GET /api/health` | | `200 {"ok":true,"format":"planet-live","version":1,"run_id":"..."}` |

## Stream (`GET /api/stream`, `text/event-stream`)

The stream starts with `retry: 2000`. Each message is one `event:` line and one JSON `data:` line. A tab that
reconnects gets a fresh `hello`.

| Event | Data | When |
| --- | --- | --- |
| `hello` | `{ "format":"planet-live", "version":1, "run":RunInfo, "map":MapInfo, "status":Status, "frame":LiveFrame, "years":[YearMessage...] }` | first message on every connection |
| `frame` | `LiveFrame` | at most every `frame_every_days` simulated days while playing (rate-capped, see below), after `step`, and when the run ends |
| `year` | `YearMessage` | when a year ends |
| `nudge` | `NudgeMessage` | when a nudge is applied (the start of the day after it was sent) |
| `status` | `Status` | after any control command or nudge, and when the run ends |

- `RunInfo` and `MapInfo` are the replay format's `run` and `map` objects (with `elevation`), except:
  `map.tiles` is the map **as of `hello.frame`**, not at landing, and `run.end_year` is the last finished
  year so far. Apply each later frame's `tile_changes` to `map.tiles`.
- `hello.years` holds every finished year so far (year 0 included), so a late tab can draw its charts.
- `LiveFrame` = `{ "year": Y, "day": D, "t": T, "frame": Frame }`. `Frame` is the replay format's frame
  object (citizens, huts, settlements sorted by id; `frame.year` = `Y`). `year` and `day` follow the replay
  calendar (year N is the 360 days ending at frame N; landing is year 0, day 0); `t` is days since landing.
  `frame.tile_changes` are relative to the previous frame **sent on this stream** (or to `hello.map.tiles`).
- **Frames are snapshots, not every day.** Each viewer gets at most `max_frames_per_second` (30) frames a
  second. When the run is faster, or a viewer's queue is full, frames are skipped and the skipped tile
  changes are folded into the next frame sent. A client must not count on seeing every frame. A viewer that
  cannot keep up with `year`, `nudge` or `status` messages is disconnected and gets a new `hello` when it
  reconnects.
- Labels are recomputed at each year end, as in the replay format, and also at once for citizens moved by
  a `culture` nudge.
- `YearMessage` = `{ "metrics": <replay metrics object>, "events": [<replay event>...] }`.
- `NudgeMessage` = the replay `nudge` event plus `t`:
  `{ "year": Y, "day": D, "t": T, "kind": "nudge", "id": n, "nudge": {...}, "died": n }`. `id` matches the
  POST answer. `died` is present for `plague` only.
- `Status` = `{ "playing", "t", "year", "day", "days_per_second", "frame_every_days",
  "max_frames_per_second", "max_years", "ended", "treated", "run_id" }`. `treated` is true once any nudge
  is sent. `run_id` names `runs/<run_id>/` for the replay file.

## Control commands (`POST /api/control`)

    {"cmd":"play"}
    {"cmd":"pause"}
    {"cmd":"step","days":30}                    // paused only (409 while playing); 1 to 3,600 days
    {"cmd":"speed","days_per_second":360,"frame_every_days":30}
    {"cmd":"stop"}                              // end the run and write the flat files

- Defaults: 360 days per second (a year a second), a frame every 30 days.
- `days_per_second` from 1 to 36,000; `frame_every_days` from 1 to 360. When the engine cannot keep up
  (above roughly 20,000 days a second at a few hundred citizens), it runs as fast as it can.
- After the run has ended, every command and nudge gets `409 {"error":"run ended"}`.

## Nudges (`POST /api/nudge`)

A nudge is keyed to the day it arrives (`t`) and applied at the start of the next simulated day, before
anything else that day. While paused, that is the next `step` or `play`. It is written to the run's config
(`run.nudges`) at once, so the run stays reproducible: timing comes only from the recorded `t`, never from
wall-clock time. Each nudge also appears as a `nudge` event in `events.jsonl` and `replay.json` (a new
event kind; replay readers skip kinds they don't know). A run with any nudge is **treated** (`summary.json`
has `"treated": true`) and must not be mixed with controlled experiment runs.

| `type` | Fields | Effect |
| --- | --- | --- |
| `bounty` | `x`, `y`, `radius` | Wild food on every grassland, fertile and forest tile within `radius` (Chebyshev) refills to its cap. |
| `drought` | `days` | Wild food and forest wood stop regrowing for `days` days. Farms still ripen. |
| `plague` | `share` (0 to 1) | Each living citizen dies with probability `share` (death cause `other`). The draws come from the run's random stream, one per citizen in id order. |
| `culture` | `x`, `y`, `radius`, `archetype`, `strength` (0 to 1) | Every citizen within `radius` moves its value vector `strength` of the way toward the archetype's, and its label is recomputed. |

Example: `{"type":"plague","share":0.2}`.

Limits: `radius` 1 to 64, `days` 1 to 3,600, `x`/`y` on the map, `archetype` an id in `run.archetypes`.
Anything else gets `400`.

`culture` is the first way a citizen's values change within its lifetime (v0 otherwise changes them only at
birth), so it is the first source of `label != origin`. v1's value-drift work builds on it
(docs/BACKLOG-v1.md).

## Not in version 1

Branching (rewind to year N and try a different nudge), more than one run per server, and authentication
beyond the localhost rules above.
