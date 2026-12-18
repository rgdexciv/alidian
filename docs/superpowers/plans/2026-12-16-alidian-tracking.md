# Alidian Tracking Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Follow a site over time: the progress of a new scan against a design surface (or an earlier scan's) zone by zone; change detection between two scans, each point found unchanged, added or removed, with clusters of change drawn as boxes and shown in a Change colour mode; and a printable report of the project made in Rust as HTML.

**Architecture:** Progress runs in the new scan's worker against a surface grid the engine sends, zone by zone. Change detection needs both clouds, each in its own worker: each cloud's occupancy (the voxels its points fill, at half the tolerance) is made in its worker and sent to the other's, which marks each of its points as within reach of the other or not, and gathers what is not into clusters (boxes labelled Added or Removed). The engine keeps the two occupancies with the result and colours points from them as parts are drawn (a Change colour mode), as it does deviations: nothing is written into the clouds. The report is HTML made by Rust from the project (clouds, results with their tables and charts as SVG, and a picture of the view the page hands over), opened by the page in a new window to print or save as PDF.

**Tech Stack:** Rust (alidian-core, alidian-wasm); Next.js shell: opening the report.

**Spec:** `docs/superpowers/specs/2026-12-14-alidian-civil-design.md` (sections 3 and 4, Tracking); `docs/superpowers/specs/2026-12-13-alidian-design.md`.

## Global Constraints

- Per-point work runs in the clouds' workers; one analysis at a time per cloud; a chain of jobs (occupancy, then comparison) runs one step at a time and says where it is.
- Occupancies are capped (4 million voxels each) and refused past it with a message; they are held while the project is open, not saved in the project file.
- Every tool names what it needs (a second cloud, a design surface, zone polygons).
- The report is self-contained HTML (no scripts, no outside files); text in it is escaped.
- No `unwrap`, `expect`, unchecked indexing or unbounded allocation on data from files, storage, workers or the page. Rust decides, TypeScript displays. Commit and push after every task; a ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. Two scans that barely overlap: points outside the other's reach are added or removed only where the other scan covered the place; elsewhere they are "not covered", counted apart.
2. A tolerance smaller than the scans' noise: said, not a sea of false change.
3. A cloud closed or moved during the chain: the chain stops with a message; no stale occupancy colours the wrong cloud.
4. A zone with no design cells, or a design surface off the scan: the share is "not known", not 0% or 100%.
5. Result text with markup in it (a cloud named `<b>`): escaped in the report.

---

## File Structure

- `crates/alidian-core/src/analysis/track.rs` — progress, occupancy, comparison, the report.
- `crates/alidian-core/src/analysis/tracking.rs` — `impl Session`: commands, the chain, the Change colour mode.
- `crates/alidian-wasm/src/lib.rs` — `report_html(picture)`.
- Tests: `crates/alidian-core/tests/track_*.rs`, `apps/web/tests/tracking.spec.ts`.

---

### Task 1: Progress

**Interfaces:** `Job::Progress { zones: Vec<(String, Vec<[f64; 2]>)>, tolerance, surface: Option<Grid>, label }` → per zone: the design cells inside it, those the scan reaches (a point within the tolerance of the surface in that cell), the share, and the mean height of the scan over the surface there; zones with no design cells read "not known"; `analysis.progress {scene, result, grid?, tolerance}` over the selected polygons.
- [ ] Tests `progress_is_the_share_of_the_surface_reached`, `a_zone_off_the_design_is_not_known`. RED→GREEN, commit.

### Task 2: Change detection

**Interfaces:** `Job::Occupancy { voxel }` → `Outcome.occupancy` (sorted voxel keys, base64); `Job::Compare { other: Occupancy, voxel, name, other_name }` → each point within one voxel of the other's occupancy (unchanged), else, where the other has any point within 2 m in plan (covered), changed, else not covered; clusters of changed points as boxes (kind `added` on the newer cloud, `removed` on the older), and its own occupancy; `analysis.change_detect {a (earlier), b (later), tolerance}` runs a chain of three jobs: A's occupancy (on A), then B compared with A's occupancy (on B; it returns B's occupancy too, and B's changes are `added`), then A compared with B's occupancy (on A; A's changes are `removed`); `Mode::Change` (green added, red removed, grey unchanged, dark grey not covered).
- [ ] Tests `a_new_box_is_added_and_a_gone_one_removed`, `places_only_one_scan_covers_are_not_change`, `the_chain_stops_when_a_cloud_closes`. RED→GREEN, commit.

### Task 3: The report

**Interfaces:** `Session::report_html(picture: Option<&str>) -> String`: a title, the date given by the page, the clouds (name, points, box), every result (title, message, tables as HTML tables, charts as SVG lines), and the view's picture when handed one (a `data:image/png;base64,` string, checked); all text escaped; `report.open` action on the page opens it in a new window.
- [ ] Tests `the_report_holds_clouds_results_tables_and_charts`, `text_in_the_report_is_escaped`. RED→GREEN, commit.

### Task 4: Tracking tools, the journey, and the block's close

Survey panel Tracking block: Progress (surface, tolerance, the selected zones), Change detection (the other cloud, tolerance), Report — each saying what it needs. Browser journey `two scans show what was added and removed`. Then the Rust share, the spec table, the tour, push, the block's final review and one fix pass.
- [ ] Tests: panel tests; the journey. Commit.
