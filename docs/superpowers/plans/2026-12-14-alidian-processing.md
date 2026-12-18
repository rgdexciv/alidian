# Alidian Processing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Clean, classify, place and colour whole clouds: analyses that run over every point in the cloud's worker, with denoising, ground and above-ground classification, registration of one cloud to another, georeferencing from control points, and colour from an orthophoto.

**Architecture:** A new `analysis` module in `alidian-core` holds the shared model every civil block uses (`Job`, `Cloud`, `Outcome`, `Grid`, a neighbour index) and the processing algorithms, all pure and natively tested. The worker that owns a cloud runs a job over every point (`Importer.analyse`), writes point updates into the cloud itself, and answers with an outcome; the engine keeps results, reloads changed parts and offers undo of a point update from the Results panel. Transforms are applied by re-indexing the cloud in its worker.

**Tech Stack:** Rust (glam, serde); alidian-core / alidian-wasm / alidian-render; Next.js shell (page carries jobs and outcomes, decodes an orthophoto image).

**Spec:** `docs/superpowers/specs/2026-12-14-alidian-civil-design.md` (sections 3 and 4, Processing); `docs/superpowers/specs/2026-12-13-alidian-design.md` (global rules).

## Global Constraints

- Every analysis runs in the cloud's worker over every point (memory or OPFS), chunk by chunk, with progress; never on the page's thread. One analysis at a time per cloud.
- A panic in WASM kills the engine: no `unwrap`, `expect`, unchecked indexing or unbounded allocation on data from files, storage or the page.
- Classes follow ASPRS LAS 1.4: 2 ground, 3/4/5 low/medium/high vegetation, 6 building, 7 low noise.
- No third-party source pasted in; algorithms are Alidian's own.
- Rust decides, TypeScript displays: TS only carries jobs/outcomes and decodes images.
- Builds and tests: `bash scripts/win.sh cargo test -p alidian-core -p alidian-render`, `bash scripts/win.sh wasm`, `cd apps/web && npx playwright test`. Commit and push after every task; ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. A cloud of millions of points: each analysis's time and memory stay bounded (voxel subsampling, chunked passes); the page stays responsive.
2. Degenerate inputs: an empty or flat cloud, all points one class, two clouds that do not overlap (registration), collinear or too few control points (georeferencing): a message, never NaN transforms or a panic.
3. A point update applied, then the cloud closed and reopened, or undone after the view reloaded parts: classes stay consistent between the worker, the view and LAS export.
4. Re-indexing with a transform: measurements, drawings and painted classes on that cloud — painted classes keep their original indices; drawn objects stay where they were in the world (they are not moved with the cloud), and the message says so.
5. An orthophoto that does not cover the cloud, has no world file, or is huge: a message, points outside keep their colour, memory bounded.

---

## File Structure

- `crates/alidian-core/src/analysis/mod.rs` — `Job`, `Outcome`, `PointUpdate`, `Cloud` trait, `MemoryCloud`.
- `crates/alidian-core/src/analysis/grid.rs` — `Grid` (origin, cell, cols, rows, f32 values), sampling, stats, ESRI ASCII export.
- `crates/alidian-core/src/analysis/near.rs` — `Near`: a voxel hash over points for radius and k-nearest queries.
- `crates/alidian-core/src/analysis/{denoise,classify,register,georef,colour}.rs` — the algorithms.
- `crates/alidian-core/src/analysis/session.rs` — `impl Session`: jobs out to the page, outcomes in, results, the Survey and Results panels.
- `crates/alidian-wasm/src/importer.rs` — `Importer.analyse(job, progress)`, point updates written into chunks or the store, re-index with a transform.
- `apps/web/src/engine/{import.worker.ts,bridge.ts}` — the analyse message; `apps/web/src/components/Widgets.tsx` — orthophoto action.
- Tests: `crates/alidian-core/tests/analysis_*.rs`, `apps/web/tests/process.spec.ts`.

---

### Task 1: The analysis model, grids and neighbours

**Interfaces:** `pub trait Cloud { fn each(&self, f: &mut dyn FnMut(&Chunk)) }` with `Chunk { world: Vec<[f64; 3]>, class: Vec<u8>, intensity: Vec<u16>, rgb: Vec<[u8; 3]>, index: Vec<u32> }`; `MemoryCloud::new(origin, &[Points])`; `pub struct Grid { pub origin: [f64; 2], pub cell: f64, pub cols: usize, pub rows: usize, pub values: Vec<f32> }` with `Grid::new(lo, hi, cell) -> Result<Grid, String>` (refused above 16,000,000 cells), `at(x, y)`, `set`, `stats()`, `to_ascii() -> String` (ESRI ASCII: ncols, nrows, xllcorner, yllcorner, cellsize, NODATA_value -9999); `pub struct Near` (`build(points, cell)`, `within(p, r) -> Vec<usize>`, `nearest(p, k) -> Vec<(usize, f64)>`).
- [ ] Tests `a_grid_holds_and_exports_its_cells`, `a_grid_too_big_is_refused`, `near_matches_brute_force` (random points, radius and k). RED→GREEN, commit.

### Task 2: Analyses in the worker, results in the engine

**Interfaces:** `Job` (serde, tagged) with `Denoise {..}`, `Classify {..}`, `Register {..}`, `Georef {..}`, `Colour {..}`, `Restore { classes }`; `pub fn run(job: &Job, cloud: &dyn Cloud, progress) -> Result<Outcome, String>`; `Outcome { message, updates: Option<PointUpdate>, transform: Option<[f64; 16]>, tables, grids }`; `PointUpdate { kind: Class | Colour, changes: Vec<(u32, u32)> /* index, old value packed */ }`. Session: `analysis_run(scene, job)` queues; `take_analyses() -> Vec<(scene, job json)>` for the page; `analysis_done(scene, outcome json)` keeps the result, marks the scene's parts stale (reloaded), says the message; `analysis_failed`. Worker: `Importer.analyse(job, progress) -> outcome json` applies updates to memory chunks or store nodes.
- [ ] Tests (native, over `MemoryCloud`): `an_outcome_round_trips`, `a_job_runs_and_its_update_restores`; session: `a_finished_analysis_is_a_result_and_reloads_parts`. Browser journey later (Task 8). RED→GREEN, commit.

### Task 3: Denoising and hiding noise

Statistical outlier removal: for each point the mean distance to its k=8 nearest (Near over the cloud, per chunk neighbourhood with a margin); points beyond mean + 2.5σ of those means, or with fewer than 2 neighbours within 1 m, become class 7. `view.hide_noise` switch: points of class 7 are not drawn (a class mask in alidian-render's point shader).
- [ ] Tests `isolated_points_become_noise`, `a_dense_surface_keeps_every_point`, `noise_can_be_hidden`. RED→GREEN, commit.

### Task 4: Ground and above-ground classification

Progressive morphological filter over a min-height grid (cell 1 m; windows 3, 5, 9, 17, 33 m; slope 0.3; height threshold 0.3 to 3 m) → ground class 2; height above the ground grid: < 0.5 m low vegetation (3), < 2 m medium (4), else high (5), unless the point's neighbourhood is planar (smallest PCA eigenvalue under 2% of the sum) and more than 2 m up → building (6).
- [ ] Tests `a_hill_with_trees_and_a_house_is_classified` (synthetic: a sloped ground, cylinders of scattered points as trees, a box roof), `a_flat_cloud_is_all_ground`. RED→GREEN, commit.

### Task 5: Registration

ICP point to plane between two open clouds: both voxel-subsampled (0.5 m, at most 200,000 points), normals from 8 neighbours, up to 50 iterations, trimmed (worst 10% of pairs dropped), stopping when the change is under 1 mm and 0.001°. Shows RMS and overlap; "Apply" re-indexes the moving cloud with the transform. Refuses when overlap is under 10%.
- [ ] Tests `a_known_shift_and_turn_is_recovered` (within 1 cm and 0.05°), `clouds_that_do_not_overlap_are_refused`. RED→GREEN, commit.

### Task 6: Georeferencing

Control points: each a point picked in the cloud (the point tool) paired with typed target coordinates (`georef.add {x, y, z}` pairs the last picked point; CSV paste `georef.paste {text}`); solve a similarity transform (Horn's closed form with scale) with three or more pairs, residuals per point and RMS; refuse collinear points; "Apply" re-indexes.
- [ ] Tests `a_known_similarity_is_solved_with_residuals`, `collinear_points_are_refused`. RED→GREEN, commit.

### Task 7: Colour from an orthophoto

The page decodes an image (PNG, JPEG) and its world file (.pgw/.jgw/.tfw: six numbers) into RGBA and the six numbers; the worker colours each point by its place in plan (nearest pixel), points outside keep their colour; images above 64 megapixels are refused.
- [ ] Tests `points_take_the_colour_under_them`, `points_outside_keep_theirs`, `a_world_file_is_read`. RED→GREEN, commit.

### Task 8: Survey and Results panels, and the journey

Survey panel (block choice; Processing tools and their settings, each saying what it needs); Results panel (each result: message, Undo for point updates, export of tables). Browser journey `a noisy cloud is cleaned and classified`. Then recount the Rust share, update the spec table, add Processing states to the tour, push, and run the block's final review.
