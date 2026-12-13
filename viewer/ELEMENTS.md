# Viewer elements: what each one explains, and why it looks the way it does

The look: a painted top-down tabletop map inside calm ivory panels (Pranav's reference images, chosen after
three rounds of options). Saturated colour belongs to the data (terrain, labels, need). The chrome is ink on
ivory, and emerald marks only two things: what you can press and the current year. White on the map means one thing only: a hollow figure, someone with no home. Every element explains
itself where it sits: a one-line note, an axis title, a key, or an (i) tip for the longer story.

| Element | What it shows and explains | Why it looks this way |
| --- | --- | --- |
| **Header: run picker** | Which run you are watching. Lists `runs/<id>/` and `runs/<batch>/<id>/`, newest first. Its tooltip says how many runs were found, or why none were. | A standard pill select, because it is a standard control. No "Run" label: the run id itself says what it is. |
| **Header: Open file** | Opens a `replay.json` from disk. Its tooltip says you can also drop a file anywhere on the page. | A quiet secondary pill, so the run picker leads. |
| **Header: run summary** | For the bundled sample, a dashed "synthetic" chip (hand-made data, not engine output, so a shared screenshot can't pass as a real run). Then seed, settler count and the landing mix as coloured chips (for example "50% Communards"). This is the baseline that every "vs landing" number is measured against. | Chips use the same colours as people on the map, so the starting mix and the map read as one key. |
| **Header: Colour people by** | Switches what a person's colour means: philosophy label, hunger or health. Each option's tooltip gives its scale. Also set with `?color=hunger` or `?color=health`. | A segmented control, because exactly one option is on at a time. The label in front says what the switch changes. |
| **Map: terrain** | The tile map for the chosen year, including farms and cut forest as they change. Optional elevation adds hill shading. | Painted like a battlemap: a blurred colour field, then crisp tree canopies (a few olive trees for variety, kept away from every label colour so they never read as people), rocks, farm rows, stumps and grass tufts. Turquoise shallows darken to deep water with distance from land. All texture comes from a hash of the tile position, so a map always paints the same way. The look gives the world character; the key keeps it exact. |
| **Map: people** | Every living citizen at their tile. Colour follows the "Colour people by" switch (hunger and health run sky blue, amber, red; the fine end is never white). Children (under 16) are smaller. People with no home are hollow. | Little figures, not dots, so they read as people. A dark outline keeps them visible on green. Figures keep a minimum on-screen size at any zoom. During playback they glide between years. |
| **Map: huts** | Each standing hut. | Small wooden roofs with a shadow, in the battlemap style. |
| **Map: settlement rings and callouts** | Each settlement: id, huts, people, and "new this year" in the year it was founded. | A white ring sized by hut count. The callout sits beside the ring, joined by a short leader line, and never covers the people inside. It is HTML, so its text stays crisp and the same size at any zoom. With more than 8 settlements, callouts shorten to the id. |
| **Map key** (bottom left) | What each mark means: person colour (or the hunger/health ramp with both ends labelled), child, hollow = no home, hut, settlement rule (5+ huts within 2 tiles), and a swatch for every tile type in this run. | Always on screen, so any screenshot explains itself. It changes with the colour mode. |
| **Map hint** (bottom right) | Drag to pan, scroll to zoom, double-click to fit, hover a person for details. | One quiet pill, out of the way of the key. |
| **Hover card** | One person: label, id, and whether they have drifted ("Started as Communards; values have since drifted closest to Seekers"). Age, sex, home, health and hunger bars. Their value on every axis from −1 to +1: a dot for the person, and a line for their label's archetype, so you can see why the label fits. | Explains the main idea in place: a label is the nearest archetype to a value vector, and it can change. |
| **Year card** | People, homeless, hungry (hunger 0.5 or more), huts and settlements at the end of the year. A plain sentence lists the year's events ("9 born · 3 died (3 old age) · 2 settlements founded"). Year 0 is marked "landing". The (i) tip defines settlement, homeless, and the 360-day event window. | Big numbers with a small word under each: a glance gives the state of the world. |
| **Philosophy mix chart** | Share of people by label for every year, as stacked bands, with the current year marked. Hover to read exact shares for any year; click or drag to jump there. | Shows the main question (how did the mix shift?) in one picture. Stacked to 100% because the shares always add up to everyone. |
| **Philosophy mix rows** | Each label: people, share, and change in share since landing, in percentage points (in ink: a shift in the mix is neither good nor bad, and red is already Communards). Labels nobody holds fold into one grey "Nobody holds" line. Labels that are not archetypes get a "new label" tag. Hover a row and only those people stay bright on the map. The (i) tip (an authored SVG icon) explains labels, drift and origin. | A compact table with figures in tabular digits, right-aligned. Hovering a row links the list and the map. |
| **Trend chart** | Any per-year metric from the file, by plain name (Population, Food stock, Wealth inequality (Gini), Deaths: starvation, Mean value: Self…), or a whole group as lines. A note says what it counts; the y-axis title gives the unit; the x-axis says "year · click or drag to jump". Hover for exact values. If the file has no metrics, it says so. | The same chart look as the mix chart. The line is ink and the current-year marker is emerald on both charts. Ticks are rounded to round numbers and thin out when the chart is short. Group charts use a fixed set of line colours; share charts use label colours. |
| **Scrubber** | Play/Pause, speed in years per second, and the year slider. Above it, ticks mark settlements founded (ink) and abandoned (grey), and red bars show starvation deaths per year (taller = more). A key names each tick type, plus the keyboard shortcuts. | Lets you find turning points (a famine, a new settlement) before you scrub to them. The big emerald year shows where you are, "of 0–100" shows the range. |
| **Loading and error states** | "Loading runs/…/replay.json…" while a file loads. On failure: what could not be opened, the reason (for example the format version), and how to recover (pick another run, or drop a file). | A centred card over the map, red title only for errors. |
| **Drop overlay** | "Drop a replay.json to open it" while dragging a file over the page. | Full-page dashed emerald frame. |

## Kept from before

The v1 loader (`src/loader.ts`, the only module that knows the format), run listing and loading, file
open and drop, `?run=` and `?year=` URL params, keyboard controls, smooth playback, and pan/zoom.
Added: the `?color=` param, the optional `map.elevation` field (hill shading), nested batch runs in the
picker, and optional `run.settlers` / `run.mix` for the summary.

Also changed for the sample: `scripts/make-fixture.mjs` now gives values a small yearly random walk, so some
sample citizens drift to a new label. None of the engine's real runs has a drifted citizen yet, so the
sample is the only place the drift sentence in the hover card shows today.

## Live mode (`?live`, or `?live=<url>`; default `http://127.0.0.1:8787`)

Follows a `planet serve` run (docs/live-protocol.md, v1). `src/live.ts` is the only module that knows the
wire format; it reuses the replay parsers. Replay mode is untouched when `?live` is absent.

| Element | What it shows and explains | Why it looks this way |
| --- | --- | --- |
| **Footer: live state** | Connecting, Not connected (with the server address and "start `planet serve`" in its tooltip), Live · playing / paused, or Run ended with the `runs/<id>/` folder that holds the replay. | Replaces the replay scrubber: a live run has no past frames to scrub. |
| **Footer: controls** | Play/Pause, Step 30 days (off while playing, as the server refuses it), speed in years per second (tooltip: frames on screen are capped at 30 a second), End run (asks first: it can't be undone). | The same pills as replay; only the server's state decides what is enabled. |
| **Year card** | "Year 87 · day 51" for the frame on screen. The event sentence names the last finished year, since a year's events arrive when it ends. Nudges show in that sentence. | Says plainly which year the events belong to. |
| **Nudge panel** | Bounty, Drought, Plague, Culture: one line on what each does, its settings with readouts in plain units (tiles, years, % die, % of the way), click-to-place square for bounty and culture (radius is a square, as the server counts it). A log of recent nudges: "sent, waiting" until the server applies it, then its year and day (and how many died, for a plague). Server refusals show as "Refused: …". The foot says when a nudge applies (next day, or next step or play when paused) and warns about **treated** runs. | Floats on the map, beside what it changes. The map fit leaves room for it, "Hide" folds it away, and settlement callouts step around it. |
| **Treated chip** (header) | Appears once any nudge was sent: the run is no longer a clean experiment. | Red outline, because it changes how the run may be used. |

## Type

Alegreya Bold (SIL OFL 1.1, `viewer/OFL.txt`), self-hosted as one woff2, sets the brand, the card titles and the
year: a bookish, slightly calligraphic voice that suits a world map without dressing the data. Everything else
(body, labels, numbers, axes) stays `system-ui` with tabular digits, for reading speed.
