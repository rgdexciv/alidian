# Alidian Terrain Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make terrain from the clouds: a DTM from the ground points with drawn breaklines burned in, a DSM from the highest points, grids shown in the 3D view as a coloured surface and saved as ESRI ASCII, contours as labelled lines, and breaklines traced from sharp changes of slope.

**Architecture:** Grids come back from the cloud's worker inside an outcome (values as base64 little-endian f32, NaN where nothing is known), are kept by the engine as part of their result, kept in the project file when small, drawn by a new surface pass in `alidian-render` from a mesh `alidian-core` builds, and exported as ESRI ASCII. Lines made from grids (contours, breaklines) are worked out in the engine from a kept grid and become drawn objects with labels, so editing, undo, GeoJSON and DXF reach them unchanged.

**Tech Stack:** Rust (glam, serde, glow); alidian-core / alidian-wasm / alidian-render; Next.js shell (carries outcomes, saves files).

**Spec:** `docs/superpowers/specs/2026-12-14-alidian-civil-design.md` (sections 3 and 4, Terrain); `docs/superpowers/specs/2026-12-13-alidian-design.md` (global rules).

## Global Constraints

- DTM and DSM run in the cloud's worker over every point, part by part, with progress; one analysis at a time per cloud.
- Grids are capped at 16,000,000 cells; a finer cell over a bigger area is refused with the size it would need.
- A grid is kept in the project file when it has at most 1,000,000 cells (base64 f32); a larger one keeps only its job and is worked out again when its cloud is open.
- A panic in WASM kills the engine: no `unwrap`, `expect`, unchecked indexing or unbounded allocation on data from files, storage or the page. A grid read from a file or a worker is checked (cols × rows = values, finite origin and cell, within the cap).
- Lines from grids become drawn objects with labels (Contour, Major contour, Breakline) added to the label list when first needed; one undoable step each run.
- Rust decides, TypeScript displays. Builds and tests as in the Processing plan. Commit and push after every task; ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. A cloud without ground points, or with ground only in part of it: the DTM says what is missing, never a grid of NaN shown as a flat sheet.
2. A grid larger than the screen can carry (16 million cells): the surface shown is decimated to a bounded mesh; memory and frame rate hold.
3. Contours over flat ground or at an interval finer than the data: a bounded number of lines, refused with the count it would make.
4. A saved project reopened: results, their tables and their small grids come back; a large grid says it will be made again.
5. NaN cells inside a grid: no triangle, contour or breakline crosses a hole.

---

## File Structure

- `crates/alidian-core/src/analysis/grid.rs` — base64 f32 serde for `Grid`, `Grid::check`.
- `crates/alidian-core/src/analysis/terrain.rs` — `dtm`, `dsm`, burning breaklines, filling gaps.
- `crates/alidian-core/src/analysis/surface.rs` — `Mesh` from a grid (decimated, coloured by a ramp).
- `crates/alidian-core/src/analysis/contour.rs` — marching squares, chaining, simplifying.
- `crates/alidian-core/src/analysis/edges.rs` — slope breaks traced as lines.
- `crates/alidian-core/src/analysis/session.rs`, `panels.rs` — grids in results, Show/Hide, Save grid, Terrain tools.
- `crates/alidian-render/src/surface.rs` — the surface pass.
- `crates/alidian-wasm/src/lib.rs` — surface upload, `result_grid_ascii`.
- Tests: `crates/alidian-core/tests/terrain_*.rs`, `apps/web/tests/terrain.spec.ts`.

---

### Task 1: Grids in results and in the project file

**Interfaces:** `Grid` values serialise as `{ "f32": "<base64>" }` and `Grid::check(&self) -> Result<(), String>`; `Outcome.grids: Vec<NamedGrid { name: String, grid: Grid }>`; `AnalysisResult.grids` (the same, or `{ name, cols, rows, dropped: true }` when too large to keep); the project file's `"results"` holds every result (job, message, tables, transform, applied, grids at most 1,000,000 cells); `Session::result_grid_ascii(result, k) -> Option<String>`; Results card: "Save grid" (page action `grid-ascii`).
- [ ] Tests `a_grid_with_holes_round_trips`, `a_damaged_grid_is_refused` (cols × rows ≠ values, NaN cell size, too many cells), `results_are_kept_in_the_project_file`, `a_large_grid_keeps_only_its_job`. RED→GREEN, commit.

### Task 2: DTM and DSM

**Interfaces:** `Job::Dtm { cell, fill, breaklines: Vec<Vec<[f64; 3]>> }` (cell 1 m, fill 10 m), `Job::Dsm { cell }`; `analysis.dtm {scene?, cell?, fill?}` gathers the drawn lines labelled Breakline; `analysis.dsm`.
DTM: the lowest ground point (class 2) a cell; cells with none take the inverse-distance mean of known cells within `fill` metres, ring by ring; cells further stay unknown; each breakline segment sets the cells it crosses (stepped at half a cell) to its height there. Refused without ground points ("Classify the cloud first…"). DSM: the highest point a cell, noise (7, 18) left out; one-cell gaps filled.
- [ ] Tests `a_dtm_of_a_plane_matches_it` (within 1 cm), `a_dtm_needs_ground_points`, `gaps_are_filled_only_so_far`, `a_breakline_is_burned_in`, `a_dsm_keeps_the_highest_point`. RED→GREEN, commit.

### Task 3: The surface in the 3D view

**Interfaces:** `surface::mesh(grid, ramp: &Ramp, most_side: usize) -> Mesh { base: [f64; 3], pos: Vec<[f32; 3]>, rgba: Vec<[u8; 4]>, index: Vec<u32> }` (cells averaged into blocks so neither side has more than 512 vertices; no triangle touches an unknown cell); `analysis.show {result, grid}` / `analysis.hide`; the shown surface has a revision the engine uploads once; `Renderer::surface(Option<&Mesh>, shift)` and a depth-tested surface pass drawn before the overlays; the Results card shows a legend (the ramp, lowest and highest).
- [ ] Tests `a_mesh_follows_its_grid`, `a_mesh_skips_holes`, `a_big_grid_is_shown_coarser`; browser `a dtm is shown in the view and saved as a grid` (coverage rises when shown; the ASCII file starts with ncols). RED→GREEN, commit.

### Task 4: Contours

**Interfaces:** `contour::contours(grid, minor, major) -> Result<Vec<Contour { z: f64, major: bool, points: Vec<[f64; 3]> }>, String>` (marching squares; saddles split by the cell's mean; pieces chained into polylines, closed rings kept closed; simplified to a quarter cell; at most 20,000 lines and 2,000,000 vertices, else refused with the count); `analysis.contours {result, grid?, minor, major}` makes Contour and Major contour lines with an `elevation` attribute in one step "Contours".
- [ ] Tests `contours_of_a_cone_are_closed_circles`, `a_plane_gives_one_straight_line_each_interval`, `too_many_contours_are_refused`, `contours_become_labelled_lines_in_one_step`. RED→GREEN, commit.

### Task 5: Breaklines from the DTM

**Interfaces:** `edges::breaklines(grid, degrees) -> Vec<Vec<[f64; 3]>>`: cells where the slope turns by more than `degrees` across them (normals of the neighbouring cells), thinned to one cell, traced as polylines of at least three cells, simplified; `analysis.breaklines {result, grid?, degrees}` makes Breakline lines in one step.
- [ ] Tests `a_ridge_is_traced_as_one_breakline`, `a_plane_has_no_breaklines`. RED→GREEN, commit.

### Task 6: Terrain tools, the journey, and the block's close

Survey panel Terrain block: DTM (cell, fill; says it needs ground points, and counts the breaklines it will burn in), DSM (cell), Draw a breakline (picks the Breakline label and the line tool), Contours and Breaklines (each needs a DTM result: a choice of grid). Results cards: Show/Hide, Save grid, legend. Browser journey `a classified cloud becomes a dtm with contours`. Then the Rust share, the spec table, the tour, push, the block's final review and one fix pass.
- [ ] Tests: panel tests for the Terrain tools' needs; the browser journey. Commit.
