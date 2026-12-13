// Serves the repo's run outputs (../runs) read-only to the viewer, in `vite dev` and `vite preview`:
//   GET /runs/index.json            -> [{ id, mtime, size }] for every runs/<id>/replay.json and every
//                                      runs/<batch>/<id>/replay.json (id "<batch>/<id>"), newest first
//   GET /runs/<run-id>/replay.json  -> that file
// Nothing else under /runs is served, and nothing is ever written.
import { createReadStream, existsSync, readdirSync, statSync } from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";

const RUNS_DIR = resolve(fileURLToPath(new URL(".", import.meta.url)), "../runs");
const SEG = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
/** A run id is one folder under runs/, or batch/run two levels down. Never "..", never absolute. */
const validId = (id: string) => { const p = id.split("/"); return p.length <= 2 && p.every((s) => SEG.test(s)); };

function listRuns() {
  if (!existsSync(RUNS_DIR)) return [];
  const dirs = (rel: string) => readdirSync(join(RUNS_DIR, rel), { withFileTypes: true })
    .filter((d) => d.isDirectory() && SEG.test(d.name)).map((d) => (rel ? `${rel}/${d.name}` : d.name));
  const found: { id: string; mtime: string; size: number }[] = [];
  for (const id of dirs("")) {
    const f = join(RUNS_DIR, id, "replay.json");
    if (existsSync(f)) { const st = statSync(f); found.push({ id, mtime: st.mtime.toISOString(), size: st.size }); continue; }
    // A folder without its own replay.json may be a batch of runs.
    for (const sub of dirs(id)) {
      const g = join(RUNS_DIR, sub, "replay.json");
      if (existsSync(g)) { const st = statSync(g); found.push({ id: sub, mtime: st.mtime.toISOString(), size: st.size }); }
    }
  }
  return found.sort((a, b) => b.mtime.localeCompare(a.mtime) || a.id.localeCompare(b.id));
}

function runsMiddleware(req: IncomingMessage, res: ServerResponse, next: () => void) {
  const url = new URL(req.url ?? "/", "http://x");
  if (!url.pathname.startsWith("/runs/")) return next();
  const send = (code: number, body: string) => { res.statusCode = code; res.setHeader("Content-Type", "text/plain"); res.end(body); };
  if (req.method !== "GET" && req.method !== "HEAD") return send(405, "read-only");
  res.setHeader("Cache-Control", "no-store");

  if (url.pathname === "/runs/index.json") {
    res.setHeader("Content-Type", "application/json");
    return res.end(JSON.stringify(listRuns()));
  }
  const m = /^\/runs\/(.+)\/replay\.json$/.exec(url.pathname);
  const id = m ? m[1].split("/").map(decodeURIComponent).join("/") : "";
  if (!m || !validId(id)) return send(404, "not found");
  const file = join(RUNS_DIR, id, "replay.json");
  if (!existsSync(file)) return send(404, `no replay.json for run ${id}`);
  res.setHeader("Content-Type", "application/json");
  res.setHeader("Content-Length", String(statSync(file).size));
  if (req.method === "HEAD") return res.end();
  createReadStream(file).pipe(res);
}

const serveRuns = (): Plugin => ({
  name: "planet-serve-runs",
  configureServer: (server) => { server.middlewares.use(runsMiddleware); },
  configurePreviewServer: (server) => { server.middlewares.use(runsMiddleware); },
});

export default defineConfig({ plugins: [serveRuns()] });
