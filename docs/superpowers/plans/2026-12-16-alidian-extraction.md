# Alidian Extraction Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pull objects out of the points: an inventory of poles, signs and trees as labelled boxes with height and width; curbs as lines where the ground steps; powerlines as wires fitted with catenaries between their ends, with their sag; and planes of buildings (walls, floors, roofs) as labelled polygons, exported as OBJ and DXF.

**Architecture:** Each finder is a worker job over the cloud's points (`analysis/extract.rs`), using the ground from a DTM when one is given and the lowest point in each 2 m cell otherwise, as Encroachment does. What it finds comes back as boxes (`Outcome.boxes`, now with a kind) or as lines and polygons (`Outcome.shapes`): the session draws them as objects with labels (Pole, Sign, Tree, Curb, Wire, Wall, Floor, Roof) in one undoable step, so editing, the project file and the GeoJSON and DXF exports reach them. OBJ is a new export of the drawing's polygons, made in Rust.

**Tech Stack:** Rust (alidian-core, alidian-wasm); Next.js shell: one more save action (OBJ).

**Spec:** `docs/superpowers/specs/2026-12-14-alidian-civil-design.md` (sections 3 and 4, Extraction); `docs/superpowers/specs/2026-12-13-alidian-design.md`.

## Global Constraints

- Per-point work runs in the cloud's worker, chunk by chunk, with progress; one analysis at a time per cloud.
- Found objects are drawn in one step, at most 500 a run and 5,000 of each label in the drawing; their labels are added to the label list when missing.
- Every tool names what it needs (a zone polygon, a DTM, classes).
- No `unwrap`, `expect`, unchecked indexing or unbounded allocation on data from files, storage, workers or the page. Rust decides, TypeScript displays. Commit and push after every task; a ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. A cluster that touches another (a sign under a tree, a wire meeting a pole): split or named honestly, never a box spanning both without a word.
2. Slopes and steps that are not curbs (a ramp, a wall top): kept out by the step's height and width.
3. A wire with too few points, or two wires close together: no fit, or fitted apart; never a catenary through both.
4. Planes from noisy or sparse building points: few points or a poor fit are left out and counted.
5. Coordinates far from zero (UTM): fits made from a local origin so they keep their precision.

---

## File Structure

- `crates/alidian-core/src/analysis/extract.rs` — ground for finders, standing clusters, shape tests, curb steps, wire fitting (catenary), planes.
- `crates/alidian-core/src/analysis/extraction.rs` — `impl Session`: commands, drawing what is found.
- `crates/alidian-core/src/export.rs` — OBJ of polygons.
- Tests: `crates/alidian-core/tests/extract_*.rs`, `apps/web/tests/extraction.spec.ts`.

---

### Task 1: Inventory

**Interfaces:** `Job::Inventory { name, polygon, above, ground: Option<Grid> }` → standing clusters (points more than `above` over the ground, half-metre voxels joined) sorted into Pole (at least 2 m tall, at most 0.6 m wide), Sign (a post at most 0.4 m wide whose top third is at least twice as wide, at least 0.4 m), Tree (at least 2 m tall and 1.5 m wide) or Object; boxes with `kind`, `height`, `width`; a table; the session draws them labelled Pole, Sign, Tree or Object with height and width. `analysis.inventory`.
- [ ] Tests `a_pole_a_sign_and_a_tree_are_told_apart`, `found_things_are_drawn_with_their_labels`. RED→GREEN, commit.

### Task 2: Curbs

**Interfaces:** `curbs(grid, low, high) -> Vec<(Vec<[f64; 3]>, f64)>`: cells where the ground steps between `low` and `high` metres within two cells, thinned and traced into lines with their mean step height; `analysis.curbs {result, grid?, low?, high?}` (defaults 5 and 35 cm) draws them labelled Curb with their height.
- [ ] Tests `a_kerb_beside_a_road_is_traced`, `a_ramp_and_a_wall_are_not_curbs`. RED→GREEN, commit.

### Task 3: Powerlines

**Interfaces:** `Job::Wires { name, polygon, above, ground }` → clusters of points more than `above` over the ground that are long and thin (the spread along their main direction at least 20 times across it, at least 10 m long), each fitted in its vertical plane with a catenary z = z0 + c (cosh((s − s0) / c) − 1) by Gauss–Newton from a parabola; the curve between its ends as a line labelled Wire with span, sag (from the chord) and lowest height above ground. `analysis.wires`.
- [ ] Tests `a_hanging_wire_has_its_sag`, `two_wires_side_by_side_are_fitted_apart`. RED→GREEN, commit.

### Task 4: Planes of buildings, and OBJ

**Interfaces:** `Job::Planes { name, polygon, least }` → planes found by region growing over 0.1 m voxel middles with local normals (neighbours within 0.3 m, normals within 10°, within 5 cm of the region's plane), at least `least` points; each a convex outline on its plane, labelled Wall (within 10° of upright), Floor or Roof (within 10° of level: Roof when no plane lies above it, else Floor), or Roof (sloped); `export::polygons_obj(objects) -> String`; `analysis.planes`, `draw.export_obj`.
- [ ] Tests `a_box_building_gives_its_walls_floor_and_roof`, `polygons_export_as_obj_faces`. RED→GREEN, commit.

### Task 5: Extraction tools, the journey, and the block's close

Survey panel Extraction block: Inventory, Curbs, Powerlines, Planes — each saying what it needs — and Save OBJ. Browser journey `a pole and a tree become labelled boxes`. Then the Rust share, the spec table, the tour, push, the block's final review and one fix pass.
- [ ] Tests: panel tests; the journey. Commit.
