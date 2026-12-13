---
version: 1
slug: "index-html"
primary_target: "index.html"
related_targets: ["src/main.ts"]
---

Scope: the replay viewer (index.html + src/). Mode: operate. Audience: Pranav, one run at a time; how the philosophy mix shifted first, balance debugging second; screenshots must explain themselves.
Constraints: v1 loader, run loading, URL params keep working; no new deps; light theme allowed (Pranav opened it up during the rounds).

## Direction contract

THESIS: The run as a painted tabletop map you can read. It refuses the grey dev-dashboard: the world gets painted terrain and little people, and the chrome gets calm ivory panels that explain every mark in plain words.

OWN-WORLD: Map painted like a top-down fantasy battlemap: jittered grass greens, turquoise shallows darkening to deep water, canopy clusters with highlight and shadow (a few red-leaf trees), rock blobs, striped farm rows. People are small figures with a dark outline, coloured by label. Chrome: ivory ground #f3f0e7, soft cards with gentle two-layer shadow, 16px radius, pill controls, emerald #1f6f4a for action and the current year only, ink #1f2a24.

STORY: He picks a run, sees the landing mix in the header, scrubs, watches the mix band shift and people spread on the map, hovers a person to see why it carries its label, switches to hunger to find famine.

FIRST VIEWPORT: Header (brand, run picker, open file, run summary, colour-by tabs). Map card left with legend card bottom-left and settlement callouts. Right column: year stats, philosophy mix (stacked band over all years plus rows with change since landing), metric chart with titled axes. Footer: play pill, speed, scrubber with event ticks, large year.

FORM: grounded direction from the roll, seed: 6f669fa565e6aed0 (three rounds dealt; Pranav re-rolled each). Steered by Pranav's reference images (painted top-down battlemaps; ivory/emerald soft UI kits), which set the world; the first-surface layout came from the rounds' shared shell.

FINISH: "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"
