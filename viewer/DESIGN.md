---
name: Planet viewer
description: A painted tabletop map of one planet-sim run, inside calm ivory panels that explain every mark.
colors:
  ivory-ground: "#f1eee5"
  ivory-surface: "#fbfaf6"
  ivory-sunk: "#ebe7dc"
  hairline: "#e1dccf"
  forest-ink: "#1f2a24"
  moss-muted: "#5f675f"
  emerald: "#1f6f4a"
  emerald-deep: "#185c3d"
  on-emerald: "#ffffff"
  mint: "#cfe6d7"
  famine-red: "#b4232c"
  deep-water: "#1f7f9c"
  shallows: "#3fc1b0"
  grassland: "#86b84e"
  fertile: "#a6cc55"
  forest: "#3d7a3a"
  stone: "#b3ab98"
  mountain: "#7d756a"
  farm: "#d8b75a"
  cleared: "#b09a68"
  parchment-white: "#fffbf0"
  need-fine: "#9fd3ea"
  need-mid: "#f2a531"
typography:
  year:
    fontFamily: "Alegreya, Georgia, serif"
    fontSize: "34px"
    fontWeight: 700
    lineHeight: 1
    fontFeature: "\"lnum\", \"tnum\""
  stat:
    fontFamily: "system-ui, -apple-system, Segoe UI, sans-serif"
    fontSize: "20px"
    fontWeight: 700
    lineHeight: 1.15
    fontFeature: "\"tnum\""
  brand:
    fontFamily: "Alegreya, Georgia, serif"
    fontSize: "20px"
    fontWeight: 700
    letterSpacing: "0.01em"
  title:
    fontFamily: "Alegreya, Georgia, serif"
    fontSize: "15.5px"
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: "0.005em"
    fontFeature: "\"lnum\""
  body:
    fontFamily: "system-ui, -apple-system, Segoe UI, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.45
  label:
    fontFamily: "system-ui, -apple-system, Segoe UI, sans-serif"
    fontSize: "11.5px"
    fontWeight: 400
  axis:
    fontFamily: "system-ui, -apple-system, Segoe UI, sans-serif"
    fontSize: "10.5px"
    fontWeight: 400
rounded:
  card: "16px"
  float: "12px"
  callout: "8px"
  row: "6px"
  pill: "999px"
spacing:
  gutter: "10px"
  page: "12px"
  card-x: "14px"
  card-y: "10px"
components:
  button-primary:
    backgroundColor: "{colors.emerald}"
    textColor: "{colors.on-emerald}"
    rounded: "{rounded.pill}"
    padding: "6px 16px"
    height: "30px"
  button-primary-hover:
    backgroundColor: "{colors.emerald-deep}"
  button-secondary:
    backgroundColor: "{colors.ivory-surface}"
    textColor: "{colors.forest-ink}"
    rounded: "{rounded.pill}"
    padding: "5px 12px"
    height: "30px"
  segmented:
    backgroundColor: "{colors.ivory-sunk}"
    textColor: "{colors.moss-muted}"
    rounded: "{rounded.pill}"
    padding: "3px"
  segmented-on:
    backgroundColor: "{colors.ivory-surface}"
    textColor: "{colors.forest-ink}"
    rounded: "{rounded.pill}"
    padding: "3px 12px"
  card:
    backgroundColor: "{colors.ivory-surface}"
    rounded: "{rounded.card}"
    padding: "10px 14px"
  chip:
    backgroundColor: "{colors.ivory-surface}"
    textColor: "{colors.forest-ink}"
    rounded: "{rounded.pill}"
    padding: "1px 9px 1px 6px"
  map-callout:
    backgroundColor: "{colors.ivory-surface}"
    textColor: "{colors.forest-ink}"
    rounded: "{rounded.callout}"
    padding: "3px 8px"
  hover-card:
    backgroundColor: "{colors.ivory-surface}"
    rounded: "{rounded.float}"
    padding: "10px 12px"
    width: "350px"
---

# Design System: Planet viewer

## Overview

**Creative North Star: "The Painted Tabletop"**

The run is a painted top-down battlemap laid on a calm ivory table. The world carries all the saturated colour: jittered grass greens, turquoise shallows darkening to deep water, canopy clusters with highlight and shadow (a few red-leaf trees), rock blobs, striped farm rows, wooden huts, and small outlined figures coloured by philosophy label. The chrome around it is ink on ivory, soft cards and pill controls, and it explains every mark in plain words where the mark sits: a one-line note, an axis title, a key, or an (i) tip.

The world refuses the grey developer dashboard: no dark slab, no neon series on black, no unlabelled numbers. Texture on the map comes from a hash of the tile position, so a map always paints the same way; the look gives the world character and the key keeps it exact. Any screenshot at 1280x800 has to explain itself without the person who took it.

**Key Characteristics:**
- Saturated colour lives in the data (terrain, labels, need ramp); the chrome is ivory, ink and one emerald.
- Emerald marks two things only: what you can press, and the current year.
- Every visual encoding has a key on screen, in words.
- Soft, rounded, lightly lifted cards; pill-shaped controls.
- Figures in tabular digits wherever numbers line up or change.

## Colors

A warm ivory table, forest-green ink, one emerald for action and now, and a painted map palette that owns all the saturation.

### Primary
- **Emerald** (#1f6f4a): the Play pill, the focus ring, the scrubber's range accent, the big current-year numeral, the current-year marker on charts, the "new this year" outline and figure on map callouts, and the drop-overlay frame. Hover deepens to **Emerald Deep** (#185c3d).
- **Mint** (#cfe6d7): text selection only.

### Neutral
- **Ivory Ground** (#f1eee5): the page behind the cards.
- **Ivory Surface** (#fbfaf6): cards, pill controls, chips, tips, hover card; at 0.88 to 0.95 alpha for anything floating over the map (key, callouts, hint, chart readouts).
- **Ivory Sunk** (#ebe7dc): the segmented-control track, row hover, meter tracks, info-button hover.
- **Hairline** (#e1dccf): 1px borders, chart gridlines, divider inside the hover card, thin scrollbars. Control hover border lifts to #b9c9bd.
- **Forest Ink** (#1f2a24): all primary text, figure outlines, the brand mark's ring, the archetype line on value axes, settlement-founded ticks.
- **Moss Muted** (#5f675f): secondary text, small words under numbers, axis titles, ramp ends, inactive segments. Abandoned-settlement ticks and zero rows use the paler #a3a79f and #9a9f97.

### Data: the painted map
- **Deep Water** (#1f7f9c) and **Shallows** (#3fc1b0): open sea, and water within a couple of tiles of land. The map card's own background is Deep Water so the edge has no seam.
- **Grassland** (#86b84e), **Fertile** (#a6cc55), **Forest** (#3d7a3a), **Stone** (#b3ab98), **Mountain** (#7d756a), **Farm** (#d8b75a), **Cleared** (#b09a68): tile base colours, jittered per tile on the map and shown flat in the key.
- **Parchment White** (#fffbf0): settlement rings, leader lines, and hollow (homeless) figures. Reserved: no other mark on the map is near-white.
- **Label colours** (src/palette.ts): fixed per archetype (Communards #e5484d, Free Traders #f5b81c, Keepers #8e4ec6, Seekers #1fb6d9, Wardens #5d6f80, Ordainers #ff7a1a, Idolaters #e0469f, Solipsists #3e63dd), with a six-colour fallback list for labels the viewer has never seen.
- **Need ramp**: Need Fine (#9fd3ea) through Need Mid (#f2a531) to Famine Red (#b4232c), for hunger and health.
- **Famine Red** (#b4232c) doubles as the chrome's danger colour: error titles, starvation tick bars, the bad end of hover meters.

### Named Rules
**The Data Owns Saturation Rule.** Saturated colour belongs to terrain, labels and the need ramp. Chrome stays ivory and ink; if a chrome element needs colour to be understood, it needs a word instead.

**The Two Jobs Rule.** Emerald means "you can press this" or "this is the current year". Nothing else in the chrome is emerald.

**The Neutral Shift Rule.** A change in the philosophy mix is neither good nor bad, so mix deltas are ink, never green or red.

**The Reserved White Rule.** Near-white on the map means a settlement ring or a person with no home. The need ramp's fine end is sky blue, never white.

## Typography

**Display Font:** Alegreya Bold (700), SIL Open Font License 1.1 (licence in `viewer/OFL.txt`), self-hosted as one latin-subset woff2 at `src/fonts/alegreya-700-latin.woff2`, fallback Georgia. It is used only for the brand, card titles and the big year, with lining numerals. Approved by Pranav on 2026-12-13.

**Body Font:** system-ui (with -apple-system, "Segoe UI", sans-serif) for everything else: body, labels, data, axes, canvas text. Data uses tabular digits.

### Hierarchy
- **Year** (750, 30px, line-height 1, -0.02em, tabular): the big emerald current year in the scrubber. The only emerald text.
- **Stat** (700, 20px, line-height 1.15, tabular): year-card numbers, each with an 11px muted word beneath.
- **Brand** (650, 17px): the wordmark beside the planet glyph.
- **Title** (700, 14px, -0.005em): card titles ("Philosophy mix", "Trend", "Year 12").
- **Body** (400, 13px, line-height 1.45): the root size; controls inherit it. Header summary and tips run at 12.5px.
- **Label** (400, 11 to 12px): notes, keys, callouts, readouts, field labels, legend rows. Emphasis inside notes is weight 650, never italics.
- **Axis** (400, 10.5px, muted): chart axis titles and legend column heads. Canvas text is 11px system-ui.

Bold is 650 throughout (`b { font-weight: 650 }`). Numbers that line up or tick (stats, legend figures, meters, the year) use tabular figures.

## Layout

A fixed one-screen operating layout: `body` is a three-row grid (header, main, footer) at 100vh with no page scroll, 12px side and bottom padding, 10px between rows. `main` is the map card (minmax(0, 1fr)) beside a 360px right column; the column stacks cards with 10px gaps, and the Trend card grows to take the leftover height so the column always fits the viewport. Spacing is tight and small-stepped: 10px gutters, 10px by 14px card padding, 4 to 8px inside rows.

Breakpoints: at 1366px the run picker narrows to 196px; at 1100px the right column narrows to 320px and the summary drops its prefix; at 760px the page scrolls, the column stacks under a 70vh map, the header wraps, and the map hint hides.

Overlays on the map are anchored to its corners: the key bottom-left (10px inset, max 360px wide), the interaction hint bottom-right, the status card centred.

## Elevation & Depth

Soft, lifted chrome over a painted world that has its own baked shadows. Cards and floating panels share one two-layer ambient shadow; nothing uses a hard offset shadow.

**Shadow Vocabulary**
- **Card** (`0 1px 2px rgb(31 42 36 / 0.05), 0 6px 20px rgb(31 42 36 / 0.07)`, `--shadow`): every card, the map key, tips, the status card.
- **Control** (`0 1px 1px rgb(31 42 36 / 0.04)`): pill buttons and selects.
- **Segment on** (`0 1px 3px rgb(31 42 36 / 0.12)`): the selected segment lifting out of its sunk track.
- **Over-map** (`0 2px 8px rgb(0 0 0 / 0.18)` for callouts; `0 8px 30px rgb(0 0 0 / 0.22)` for the hover card): stronger, neutral-black shadows, because they sit on saturated terrain rather than ivory.

**The One Lift Rule.** Chrome on ivory uses the card shadow. Only elements floating over the painted map get a darker, neutral shadow.

## Shapes

Generously rounded and soft. Cards are 16px; floating panels (hover card, tips, key) 12px, the status card 14px; map callouts and chart readouts 8px; legend rows 6px; every control, chip and hint is a full pill (999px). Key swatches are 9px circles for people colours and 3px-rounded squares for terrain. Borders are 1px Hairline; a dashed chip border marks a synthetic (not-from-file) mix, and the drop overlay uses a 3px dashed emerald frame.

The brand mark and the (i) and play icons are inline SVG drawn with round caps, not glyphs.

## Components

### Buttons
Quiet pills; only the primary one is coloured.
- **Primary** (Play): Emerald fill, white 650 text, 6px by 16px, 30px min height, icon and label with a 6px gap; hover Emerald Deep.
- **Secondary** (Open file, selects): Ivory Surface, Hairline border, Forest Ink text, 5px by 12px, control shadow; hover border #b9c9bd. Selects carry an inline SVG chevron in Moss Muted.
- **Info** (i): 22px round, transparent, Moss Muted; hover turns Emerald on Ivory Sunk. Opens a 300px popover tip.
- Transitions: border and background colour, 150ms ease-out. Focus: 2px Emerald outline, 2px offset, on every control.

### Segmented control (Colour people by)
A sunk Ivory Sunk pill track (3px padding, 2px gap) holding transparent muted segments; the checked one becomes an Ivory Surface pill with ink 650 text and the segment-on shadow. Used where exactly one option is on.

### Chips
Ivory pills with a Hairline border and a 9px colour dot, used in the header summary for the landing mix. A dashed, muted chip marks a mix the viewer estimated.

### Cards
Ivory Surface, 16px radius, card shadow. Side cards: a head row (title left, control or (i) right), a one-line muted note, then content. The map card is a card whose background is Deep Water.

### Map overlays (signature)
- **Key**: 95% ivory panel bottom-left, always on screen, rewritten per colour mode: figure meaning or the need ramp with both ends labelled, child and hollow figures, hut, settlement ring, and a swatch for every tile type in the run.
- **Settlement callout**: HTML pill (8px radius, 94% ivory, over-map shadow) joined to its Parchment White ring by a 1.5px leader line; a founding year adds a 2px Emerald outline and an Emerald "new" word.
- **Hover card**: 350px Ivory Surface, 12px radius. Head (figure, label, muted id), facts, need meters (6px, Moss Muted fill or Famine Red when bad), then one row per value axis: a hairline track with a centre tick, an ink bar for the label's archetype, and a coloured dot for the person.
- **People**: small figures with a Forest Ink outline and a soft ground shadow, never dots; children smaller, homeless hollow in Parchment White.

### Charts
Canvas charts with Hairline grid, 11px muted text, 2px series lines, rotated axis titles at 10.5px, and the current year as an Emerald marker. Hover shows a 95% ivory readout top-right; click or drag jumps to a year.

### Philosophy mix rows
Five-column grid (figure, name, people, share, change since landing), right-aligned tabular figures, 6px-rounded rows that turn Ivory Sunk on hover. Zero rows fade; labels nobody holds fold into one muted line; a non-archetype label gets a small pill "new label" tag.

### Scrubber
Footer card: Play pill, speed select, a timeline (tick canvas, native range in Emerald, a key naming each tick type), and the big year. Tick marks: ink triangle for a settlement founded, grey triangle for one abandoned, Famine Red bars for starvation deaths.

## Do's and Don'ts

### Do:
- **Do** keep chrome to ivory (#f1eee5, #fbfaf6, #ebe7dc), Forest Ink (#1f2a24) and Moss Muted (#5f675f).
- **Do** reserve Emerald (#1f6f4a) for pressable controls and the current year.
- **Do** put a key, axis title, note or (i) tip beside every encoding, so a 1280x800 screenshot explains itself.
- **Do** use the card shadow (`--shadow`) and 16px radius for chrome panels, and full pills (999px) for controls and chips.
- **Do** colour people with `labelColor` and the need ramp from src/palette.ts, so map, chips, legend and charts share one key.
- **Do** derive any map texture from a hash of tile position, so the same run always paints the same map.
- **Do** use tabular figures for numbers that align or change.

### Don't:
- **Don't** bring back the grey or dark developer dashboard.
- **Don't** colour mix deltas green or red; a shift in the mix is neither good nor bad.
- **Don't** use near-white on the map for anything except settlement rings and homeless figures.
- **Don't** use Emerald for decoration, headings, or status that cannot be pressed.
- **Don't** draw people as plain dots; they are outlined figures.
- **Don't** use hard offset shadows; lift is soft and ambient.
- **Don't** add a display webfont until the open display-face question is answered.
