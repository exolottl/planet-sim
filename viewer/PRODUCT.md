# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

One user: Pranav, studying planet-sim runs one at a time on a laptop. He opens a run to see how the starting
mix of philosophies shifted over the years (which spread, faded or drifted, and how that shaped settlements),
and to debug balance (famine, die-off, stalled growth). Debug-first, but a screenshot of any view should read
clearly enough to share without explanation.

## Product Purpose

A replay viewer for one run of the planet-sim engine. It reads `runs/<id>/replay.json` (or a dropped file)
and shows the map, settlers, huts and settlements year by year, the label mix, and per-year metrics. Success:
he can tell from one screen what the mix looked like at a given year, how it got there, and where people
were hungry, without opening the raw JSON.

## Positioning

It shows a civilization as a mix of value vectors, not fixed factions. A citizen's label is computed each
year as the nearest archetype to its value vector, so labels can drift; the viewer has to make that
mechanism legible rather than treating labels as teams.

## Operating Context

- Runs come from `cargo run --release -p cli -- run ...`; the Vite dev server lists `../runs` read-only.
- Studied one at a time, often scrubbing back and forth around a turning point.
- URL params `?run=<id>&year=<n>` link a view; screenshots are taken with Playwright at 1280x800.

## Capabilities and Constraints

- Contract: `docs/snapshot-format.md`, version 1 (frozen, owned by damian-planet). Only `src/loader.ts` knows it.
- Labels are open strings: archetype ids in v0, any snake_case string later. Unknown labels need a fallback.
- Colour by label, hunger (0 fed to 1 starving) or health (0 dead to 1 full).
- Stack: Vite + TypeScript + PixiJS. No new dependencies without Pranav's yes.
- Viewer reads only; it never writes runs.
- Theme: not fixed. Pranav first said dark only, then during direction rounds (2026-12-13) opened it up: light is fine, use more colour, and draw people as something more expressive than plain dots.

## Evidence on Hand

- `fixtures/sample-run.json` (made by `scripts/make-fixture.mjs`): bundled sample run.
- Real runs in `../runs/` once the engine produces them.
- Design doc: https://claude.ai/artifact/7NvsYgpisQck4WK6JUCJVn

## Product Principles

1. The philosophy mix is the headline; debug signals (hunger, health, deaths) sit one glance away.
2. Every element explains itself in place, briefly: what it shows and how to read it. Nothing unexplained, nothing wordy.
3. Labels are a reading of a value vector, not an identity; show drift honestly.
4. Any view is a shareable screenshot: units, axis titles and legends always on screen.
5. Deterministic data, faithful display: never smooth or invent what the file does not say.
