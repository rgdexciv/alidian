# Alidian Inspection Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Check what was built against what was meant: each point's deviation from a reference shown in a Deviation colour mode with statistics and a histogram; change between epochs at marked places; the verticality of columns; the flatness of floors (with F-numbers); clearances and encroachments; pavement cross-slope, rutting and roughness; and a tunnel's overbreak.

**Architecture:** Nothing is written into the cloud for a deviation. A reference is small (a level, a plane, a kept grid), so the engine colours each point from its position against the reference as its part goes to the GPU, as painted labels are coloured; the cloud's worker measures every point once for the statistics and the histogram. A reload, an undo or a move cannot leave stale values, since there are none. Everything else reads points near a drawn object from the worker (a box, a polygon, a line) or the grids the engine keeps, and returns tables and charts as before.

**Tech Stack:** Rust; alidian-core / alidian-wasm / alidian-render; Next.js shell unchanged.

**Spec:** `docs/superpowers/specs/2026-12-14-alidian-civil-design.md` (sections 3 and 4, Inspection); `docs/superpowers/specs/2026-12-13-alidian-design.md`.

## Global Constraints

- Per-point work runs in the cloud's worker, part by part, with progress; one analysis at a time per cloud; clouds over 60 million points are refused for per-point values, as for classes.
- Nothing is written into a cloud by Inspection: deviation colours are worked out from positions as parts are drawn.
- Every tool names what it needs: a reference (a level, a polygon to fit a plane to, a grid, another cloud), a selected box, polygon or line, Point marks, two grids.
- Charts at most 5,000 points; tables as text; results kept in the project file like the others.
- No `unwrap`, `expect`, unchecked indexing or unbounded allocation on data from files, storage, workers or the page. Rust decides, TypeScript displays. Commit and push after every task; ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. Deviation against a reference that does not cover the whole cloud: points outside have no value (grey), counted and said, never taken as zero.
2. A box, polygon or corridor holding no points, or too few to fit: a message, not a panic or NaN.
3. A cloud reloaded, undone or moved after deviations were written: values stay with their points or are dropped consistently; the colour mode says when none are known.
4. Tolerances of zero, negative or huge: kept within bounds.
5. A tunnel line that bends, or a road line shorter than a section: sections follow the line; short lines give a message.

---

## File Structure

- `crates/alidian-core/src/analysis/inspect.rs` — deviation to a plane, grid or sample; plane fitting; histograms; verticality; flatness and F-numbers; clearance; encroachment clusters; overbreak.
- `crates/alidian-core/src/analysis/pavement.rs` — cross-slope, rutting and roughness from a grid along a line.
- `crates/alidian-core/src/analysis/inspection.rs` — `impl Session`: commands, the Deviation colour mode's state, colouring at upload.
- `crates/alidian-wasm/src/lib.rs` — parts coloured by `painted_rgba` as they go to the GPU.
- Tests: `crates/alidian-core/tests/inspect_*.rs`, `apps/web/tests/inspection.spec.ts`.

---

### Task 1: Deviation from a reference, coloured as parts are drawn

**Interfaces:** `inspect::Reference` (serde tag `kind`: `level {z}`, `plane {at, normal}`, `fit {polygon}` — resolved to a plane by the worker — and `grid {result, grid}`, whose grid the engine sends along as `surface`) with `distance(p) -> Option<f64>`: signed, above a level or grid, on the normal's side of a plane, none off a grid. `Job::Deviation { against, tolerance, surface: Option<Grid> }` → a table (points, measured, off the reference, within ±tolerance, mean, σ, RMS, lowest, highest), a histogram chart (80 bins of tolerance/10 over ±4 tolerances; points beyond counted in the table) and the resolved reference (`Outcome.reference`); noise (classes 7 and 18) is left out of the figures. `analysis.deviation {scene?, tolerance, level? | plane? | polygon? | result+grid?}` (the selected polygon when `polygon: true`). `Mode::Deviation` (id `deviation`, drawn as true colour), available once a deviation result exists; a new deviation result is shown at once. `Session::painted_rgba(key, own)` and `painted_rev()` (labels or deviations) are what the engine colours parts with. `deviation_colour(d, tolerance)`: grey at zero, tinting toward pale blue (below) or red (above) up to the tolerance, full blue or red beyond it, deepening to three tolerances; unknown a darker grey. Another cloud's surface is its DTM or DSM, chosen as the grid.
- [ ] Tests `deviation_from_a_level_and_a_plane_is_signed`, `a_plane_is_fitted_to_the_points_in_a_polygon`, `points_off_a_grid_have_no_value`, `a_polygon_with_too_few_points_is_refused`, `the_deviation_mode_colours_by_tolerance`. RED→GREEN, commit.

### Task 2: Change at marked places

**Interfaces:** `analysis.change {a: {result, grid?}, b: {result, grid?}}` samples both grids at every Point mark: a table (mark, x, y, height then, height now, change) and the largest settlement and heave.
- [ ] Tests `change_at_marks_is_read_from_both_grids`, `marks_off_either_grid_are_said`. RED→GREEN, commit.

### Task 3: Verticality

**Interfaces:** `Job::Verticality { center, size, yaw }` (the points in a box) → the principal axis, its tilt from vertical (degrees and as 1 in n), the horizontal offset of the top from the bottom, and a chart of the column's middle against height (slices every 0.25 m); `analysis.verticality` on the selected box.
- [ ] Tests `a_leaning_column_has_its_tilt`, `a_box_with_too_few_points_is_refused`. RED→GREEN, commit.

### Task 4: Flatness and F-numbers

**Interfaces:** `Job::Flatness { polygon }` → the plane fitted to the points inside, their deviations (mean, σ, range) and FF/FL (ASTM E1155: elevations every 0.3048 m along sample lines 3 m apart both ways, q = differences of successive 2-reading slopes); `analysis.flatness` on the selected polygon.
- [ ] Tests `a_perfect_floor_is_flat_and_level`, `a_tilted_wavy_floor_has_lower_numbers`. RED→GREEN, commit.

### Task 5: Clearance and encroachment

**Interfaces:** `Job::Clearance { line, reach }` → the least distance from the cloud's points within `reach` of the line to it, where, and a chart of the least distance along the line; `Job::Encroachment { polygon, above }` → points inside the polygon higher than `above` over the ground (the DTM when given, else the lowest point) gathered into clusters (0.5 m voxels joined), each made a labelled box (Encroachment) with its height; `analysis.clearance`, `analysis.encroachment`.
- [ ] Tests `the_nearest_point_to_a_wire_is_found`, `two_trees_in_a_zone_become_two_boxes`. RED→GREEN, commit.

### Task 6: Pavement and overbreak

**Interfaces:** `pavement(grid, line, every, width)` → per station: cross-slope (%) of a fitted line, rut depth in each half (the deepest gap under a 1.8 m straightedge), and along the line a roughness figure (RMS of the profile's second differences, mm/m); `Job::Overbreak { line, radius, every, slab }` → per station: the points within the slab, their distance from the axis against the radius: largest overbreak, largest underbreak, overbreak area; `analysis.pavement`, `analysis.overbreak`.
- [ ] Tests `a_crowned_road_has_its_cross_slope`, `a_rut_is_measured_under_the_straightedge`, `a_tunnel_dug_too_wide_has_overbreak`. RED→GREEN, commit.

### Task 7: Inspection tools, the journey, and the block's close

Survey panel Inspection block: Deviation (reference choice, tolerance, show in colour), Change at marks, Verticality, Flatness, Clearance, Encroachment, Pavement, Overbreak — each saying what it needs. Browser journey `a floor's deviation is shown in colour with its histogram`. Then the Rust share, the spec table, the tour, push, the block's final review and one fix pass.
- [ ] Tests: panel tests; the journey. Commit.
