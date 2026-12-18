# Alidian Engineering Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Engineering quantities from the terrain: profiles and cross-sections along drawn lines, volumes within polygons against a level or another surface, stockpiles, cut and fill between surfaces, slope and aspect, drainage with streams, and flooding to a water level.

**Architecture:** Almost all of it reads grids the engine already keeps (Terrain's DTM and DSM results) and drawn objects (lines and polygons), so it runs in the engine as pure functions in `alidian-core/src/analysis/` — no worker hop — and comes back as ordinary results: tables, charts (a new `Chart` kept with a result and shown with the existing plot widget), new grids (shown as surfaces, saved as ESRI ASCII) and labelled lines. Only a profile's points near the line come from the cloud's worker (`Job::Profile`).

**Tech Stack:** Rust (glam, serde); alidian-core / alidian-wasm; Next.js shell unchanged except the plot widget drawing points as dots.

**Spec:** `docs/superpowers/specs/2026-12-14-alidian-civil-design.md` (sections 3 and 4, Engineering); `docs/superpowers/specs/2026-12-13-alidian-design.md` (global rules).

## Global Constraints

- Every tool names what it needs when it is missing: a DTM (a result with a held grid), a selected line, a selected polygon, a second surface, a place picked with the Point tool.
- Grid work is bounded by the grid (at most 16,000,000 cells); lines and charts are bounded (charts at most 5,000 points a series, sections at most 200 a run, streams at most 5,000 lines).
- Volumes are in cubic metres from cell areas; a cell counts when its middle lies in the polygon; holes (unknown cells) are counted and said, never taken as zero.
- New grids (cut/fill, slope, aspect, flow accumulation, flood depth) are results like a DTM's; lines (streams) are labelled objects in one step.
- A panic in WASM kills the engine: no `unwrap`, `expect`, unchecked indexing or unbounded allocation on data from files, storage or the page.
- Rust decides, TypeScript displays. Builds and tests as before. Commit and push after every task; ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. A polygon partly off the grid, or over holes: the volume says how much area was unknown, never counts it as zero.
2. Two surfaces with different cells or extents (cut/fill): one is sampled at the other's cells; cells outside either are unknown.
3. Flat ground and pits (drainage): sinks filled so every cell drains; flat areas get a direction; streams never loop.
4. A line shorter than a cell, or a section wider than the grid: a short profile or a message, not a panic.
5. A flood level below all the ground, or above all of it: zero, or the whole area, with the right words.

---

## File Structure

- `crates/alidian-core/src/analysis/chart.rs` — `Chart { title, x, y, series: Vec<Series { name, dots, points } > }` kept with results; `profile`, `sections`.
- `crates/alidian-core/src/analysis/volume.rs` — volumes against a level or a surface, stockpiles (edge-fitted base), cut/fill grids.
- `crates/alidian-core/src/analysis/slope.rs` — slope and aspect grids.
- `crates/alidian-core/src/analysis/drainage.rs` — sink filling (priority flood), D8, accumulation, streams; flooding.
- `crates/alidian-core/src/analysis/engineering.rs` — `impl Session`: the commands that make these results from the drawing and the kept grids.
- `crates/alidian-core/src/analysis/panels.rs` — the Engineering block; charts in Results.
- Tests: `crates/alidian-core/tests/engineering_*.rs`, `apps/web/tests/engineering.spec.ts`.

---

### Task 1: Charts in results, and profiles

**Interfaces:** `AnalysisResult.charts: Vec<Chart>` (kept in the project file, at most 5,000 points a series); the Results card shows each chart as a plot and saves it as CSV with the tables. `profile(grid, line: &[[f64; 3]], step) -> Chart` (distance along the line against the grid's height, a point every `step`, holes leave gaps); `analysis.profile {result, grid?, line?, step?}` uses the selected line; `Job::Profile { line, width }` gives the cloud's points within half the width of the line as (distance, height), at most 5,000, as a second series of dots.
- [ ] Tests `a_profile_of_a_plane_is_a_straight_line`, `a_profile_leaves_gaps_over_holes`, `a_profile_needs_a_line`, `the_clouds_points_near_a_line_come_as_dots`. RED→GREEN, commit.

### Task 2: Cross-sections

**Interfaces:** `sections(grid, line, every, width, step) -> Vec<(f64 station, Chart)>` (perpendicular to the line at each station, offset −width/2..width/2); `analysis.sections {result, grid?, every, width}`; at most 200 sections a run; one result with a chart per section (the first 50 shown; all in its CSV).
- [ ] Tests `sections_across_a_valley_show_its_shape`, `too_many_sections_are_refused`. RED→GREEN, commit.

### Task 3: Volumes and stockpiles

**Interfaces:** `volume(grid, polygon, Against::Level(z) | Against::Surface(&Grid)) -> Volume { cut, fill, net, cut_area, fill_area, area, unknown_area }`; `stockpile(grid, polygon) -> Volume` against the least-squares plane through the grid's heights along the polygon's edge; `analysis.volume {result, grid?, level? | against?: {result, grid}}` and `analysis.stockpiles {result, grid?}` over the selected polygons (one table row each, and a total).
- [ ] Tests `a_box_of_known_size_has_its_volume`, `cut_and_fill_split_at_the_level`, `unknown_cells_are_counted_not_zero`, `a_pile_on_a_slope_is_measured_above_its_edge`. RED→GREEN, commit.

### Task 4: Cut and fill between surfaces, slope and aspect

**Interfaces:** `cut_fill(a, b) -> Grid` (b sampled at a's cell middles; a minus b); `slope(grid) -> Grid` (degrees) and `aspect(grid) -> Grid` (degrees clockwise from north; flat cells unknown); `analysis.cutfill {a: {result, grid}, b: {result, grid}}`, `analysis.slope {result, grid?}` make results with those grids and their statistics.
- [ ] Tests `cut_fill_of_two_planes_is_their_difference`, `surfaces_that_do_not_overlap_are_refused`, `the_slope_of_a_plane_is_its_angle`, `aspect_points_downhill`. RED→GREEN, commit.

### Task 5: Drainage and flooding

**Interfaces:** `drainage(grid, threshold_cells) -> Drainage { accumulation: Grid, streams: Vec<Vec<[f64; 3]>> }` (priority-flood sink filling with a small rise so flats drain, D8 directions, accumulation, streams traced downstream from cells above the threshold, joined where they meet, at most 5,000); `flood(grid, level, from: Option<[f64; 2]>) -> Flood { depth: Grid, area, volume }` (everywhere below the level, or only what connects to `from`); `analysis.drainage {result, grid?, threshold}` (an accumulation grid and Stream lines in one step) and `analysis.flood {result, grid?, level, from?}` (from the last Point mark when asked).
- [ ] Tests `water_runs_down_a_valley_into_one_stream`, `a_pit_is_filled_and_drains`, `a_flood_fills_a_bowl_to_its_level`, `a_flood_from_a_place_stays_in_its_basin`. RED→GREEN, commit.

### Task 6: Engineering tools, the journey, and the block's close

Survey panel Engineering block: the grid to work from, then Profile, Sections, Volume, Stockpiles, Cut/fill, Slope, Drainage and Flood, each with its settings and saying what it needs. Results show charts. Browser journey `a dtm gives a profile, a volume and streams`. Then the Rust share, the spec table, the tour, push, the block's final review and one fix pass.
- [ ] Tests: panel tests for the tools' needs; the journey. Commit.
