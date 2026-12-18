# Alidian Drawing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Draw, edit and export lines, polygons, cuboids and curves on point clouds, with snapping, elevation tools and unlimited named undo, all decided in Rust.

**Architecture:** A new `draw` module in `alidian-core` holds the object store (world coordinates, f64), the change history, snapping, the drawing tools as state machines, the geometry operations and the exporters. The session routes clicks, drags and keys to the tool in hand, draws objects through the existing overlay pass, and describes the Draw and History panels and toolbar entries as data. The page adds nothing but one chart widget and two page actions.

**Tech Stack:** Rust (glam f64 types), `i_overlay` (MIT) for polygon union only; existing alidian-core / alidian-render / alidian-wasm; Next.js shell (one new widget kind).

**Spec:** `docs/superpowers/specs/2026-12-13-alidian-design.md` (section 8 Drawing; section 6 scene model; section 7 export of lines and polygons)

## Global Constraints

- Rust decides, TypeScript displays: tools, snapping, history, panels, keys and export are Rust; TS gets at most one new widget kind (`plot`) and page actions (`save-geojson`, `save-dxf`, `save-project`, `open-project`).
- A panic in WASM kills the engine: no `unwrap`, `expect` or unchecked indexing on data from files, storage or the page.
- No logins, no server; files never leave the browser. No licence file. No co-author trailer on commits.
- Every tool has a key; every key is remappable through the existing keymap.
- Object coordinates are absolute world coordinates in f64 (scene origin added back), so objects stay put when scenes open and close and exports keep survey precision.
- Sequence scenes: with poses, objects are drawn once in the world and show on every frame; without poses, an object belongs to the frame it was drawn on and shows only there (spec section 6).
- Dependencies: permissive licences only; `i_overlay` is the only new crate.
- Builds and tests run in Kali WSL: `bash scripts/win.sh cargo test -p alidian-core -p alidian-render`, `bash scripts/win.sh wasm`; browser tests `cd apps/web && npx playwright test`.
- Commit and push after every task; ledger line per task.

## Review Focus

1. Degenerate input: zero-length segments, repeated vertices, a polygon with fewer than three distinct corners, collinear corners, a curve through three points on one line — tools refuse with a message or clean the geometry; nothing produces NaN or panics.
2. Operations that cannot succeed: a cut line crossing a polygon other than exactly twice, a merge of lines whose ends are apart, a union of polygons that do not touch, an offset that would turn a corner inside out — refused with a message saying why, the objects untouched.
3. Drawing where there is no cloud: the cursor over empty space or a ray parallel to the working plane — snapping falls back to the working plane or refuses the click; no NaN vertices.
4. Undo and redo across scene changes and frame changes: objects keep their world positions; undo of a change made on another frame still works.
5. Survey coordinates in the millions: vertices keep millimetre precision through drawing, editing, undo, GeoJSON and DXF export.

---

## File Structure

- `crates/alidian-core/src/draw/mod.rs` — `Object`, `Shape`, `ObjectId`, `Objects` store, ids.
- `crates/alidian-core/src/draw/history.rs` — `History`, `Step` (named change with before/after per object).
- `crates/alidian-core/src/draw/geom.rs` — pure geometry: lengths, areas, closest point, split, offset, simplify, arc and spline sampling, plane fit, self-crossing test.
- `crates/alidian-core/src/draw/snap.rs` — `Snap`, `SnapKind`, `SnapSettings`, candidate search.
- `crates/alidian-core/src/draw/tools.rs` — tool state machines: polyline, polygon, cuboid, arc, spline, edit, cut.
- `crates/alidian-core/src/draw/ops.rs` — merge, union, clone, offset, elevation operations as named steps.
- `crates/alidian-core/src/draw/export.rs` — GeoJSON and DXF writers; project file v1 read/write.
- `crates/alidian-core/src/draw/session.rs` — `impl Session`: commands, pointer and key routing, overlay, panels (Draw, History), topic `draw`.
- `crates/alidian-core/tests/draw_*.rs` — one test file per task.
- `apps/web/src/components/Widgets.tsx` — `plot` widget; page actions.
- `apps/web/tests/draw.spec.ts` — browser journeys.

---

### Task 1: Objects, ids and named undo

**Files:** Create `draw/mod.rs`, `draw/history.rs`; modify `lib.rs`, `session.rs` (fields), `command.rs` (specs), `ui.rs` (topic `draw`); Test `tests/draw_history.rs`.

**Interfaces:**
- Produces: `pub enum Shape { Polyline { points: Vec<DVec3> }, Polygon { points: Vec<DVec3> }, Cuboid { center: DVec3, size: DVec3, yaw: f64 } }`; `pub struct Object { pub id: ObjectId, pub name: String, pub shape: Shape, pub frame: Option<usize> }`; `pub struct ObjectId(pub String)` made from a session prefix (seeded by the page, `Session::seed(hi: u32, lo: u32)`) and a counter, e.g. `"3f9a0c21d4e8b710-17"`.
- Produces: `Objects { pub fn get(&self, id) -> Option<&Object>, pub fn iter(&self), pub fn len(&self) }` (ordered by creation).
- Produces: `History { pub fn apply(&mut self, objects: &mut Objects, name: &str, changes: Vec<(ObjectId, Option<Object>)>) -> Result<(), String>, pub fn undo(&mut self, objects) -> Option<String>, pub fn redo(&mut self, objects) -> Option<String>, pub fn steps(&self) -> &[StepInfo] }` where a change sets an object (`Some`) or removes it (`None`); undo restores every touched object's before-state. Unlimited steps; each `StepInfo { name: String, at: u64 (ms since start), undone: bool }`.
- Commands: `edit.undo` (`Ctrl+Z`), `edit.redo` (`Ctrl+Shift+Z`, `Ctrl+Y`), `draw.delete` (`Delete`) — all listed.
- Produces: panel `history` (title History, added to `layout::PANELS`, a tab beside Clip): steps newest first, undone ones dimmed, Undo and Redo buttons; `edit.undo_to` `{step}` undoes back to a step.

- [ ] Step 1: Tests `undo_restores_every_object_a_step_touched`, `undo_to_goes_back_several_steps_at_once`, `redo_replays_and_a_new_step_drops_the_redo_tail`, `steps_are_named_and_unlimited` (10,000 steps kept), `ids_are_unique_across_sessions_with_different_seeds`, `a_step_that_changes_nothing_is_not_recorded`. Assert exact names in `steps()` ("Draw polyline", "Undo" never appears as a step).
- [ ] Step 2: Run, see them fail (missing module).
- [ ] Step 3: Implement. `Session::seed` is called once by the page with `crypto.getRandomValues` (Stage.tsx, two lines).
- [ ] Step 4: Run `bash scripts/win.sh cargo test -p alidian-core`; all pass.
- [ ] Step 5: Commit, push, ledger.

### Task 2: Seeing objects

**Files:** Modify `draw/session.rs` (overlay), `alidian-wasm/src/lib.rs` (add the drawing overlay to each view's `over`); Test `tests/draw_overlay.rs`.

**Interfaces:**
- Consumes: `measure::Pen` for segments and handles; `Session::to_local`.
- Produces: `Session::draw_overlay(&self, view: usize) -> Overlay` — polylines as lines, polygons as outline plus a 25%-alpha fill (fan triangulation is wrong for concave shapes: use ear clipping in `geom::triangulate(points: &[DVec2]) -> Vec<[usize; 3]>`), cuboids as 12 edges with a heading tick; selected objects in the accent colour with vertex handles; objects with `frame: Some(f)` drawn only when the recording's current frame is `f`.

- [ ] Step 1: Tests `every_shape_draws_lines_where_it_lies` (overlay vertex positions equal `to_local` of the shape's points), `concave_polygons_are_filled_by_ear_clipping` (an L-shape gives 4 triangles of total area equal to the polygon area), `objects_of_another_frame_are_hidden_without_poses`, `huge_coordinates_draw_without_jitter` (a vertex at x = 512,000.123 draws at local x within 1 mm of 0.123 when the origin is 512,000).
- [ ] Step 2–4: fail, implement, pass.
- [ ] Step 5: Commit, push.

### Task 3: Snapping

**Files:** Create `draw/snap.rs`; Test `tests/draw_snap.rs`.

**Interfaces:**
- Produces: `pub enum SnapKind { Vertex, Edge, Midpoint, Cloud, Ground, Grid, Angle, Plane }`; `pub struct SnapSettings { pub vertex, edge, midpoint, cloud, ground, grid, angle: bool, pub tolerance_px: f32 /* default 10 */, pub angle_step_deg: f64 /* 15 */ }` stored in `Settings` as `snap`.
- Produces: `Session::snap(&self, view: usize, x: f32, y: f32, from: Option<DVec3>) -> Option<Snap>` with `Snap { point: DVec3, kind: SnapKind }` — order: vertex, midpoint, edge (objects, within tolerance in pixels), cloud point (`pick` with the same tolerance), then the working plane (z of the last placed vertex, else the ground under the cursor, else the ground grid z); `grid` rounds x and y to the grid spacing shown; `angle` (with `from`) turns the direction from `from` to the nearest multiple of `angle_step_deg`. Ground height at a place = 10th percentile z of loaded points within 1 m (`Session::ground_at(xy: DVec2) -> Option<f64>`).
- Commands: `snap.toggle` (`S`, flips all snapping), `snap.set` (`{kind, on}`), `snap.tolerance` (`{px}`).

- [ ] Step 1: Tests `vertex_beats_edge_beats_cloud`, `midpoint_of_a_segment_is_found`, `grid_rounds_to_the_shown_spacing`, `angle_snaps_direction_to_fifteen_degrees`, `empty_space_falls_back_to_the_working_plane` (no points: z equals the last vertex z), `a_ray_along_the_plane_gives_no_point` (horizon click returns `None`, never NaN), `ground_is_the_low_points_under_the_cursor`.
- [ ] Step 2–4: fail, implement, pass.
- [ ] Step 5: Commit, push.

### Task 4: Polyline and polygon tools

**Files:** Create `draw/tools.rs`; modify `draw/session.rs` (click, hover, keys), `command.rs`, `toolbar.rs` + `glyph.rs` (glyphs `polyline`, `polygon`), `panel.rs` (Draw panel, first version); Test `tests/draw_tools.rs`; browser `apps/web/tests/draw.spec.ts`.

**Interfaces:**
- Produces: `pub enum ToolKind { Polyline, Polygon, Cuboid, Arc, Spline, Edit, Cut }`; draft state with placed points and a hover preview (snapped).
- Clicks place snapped vertices; `Backspace` takes the last back; `Enter` or a click on the first vertex (polygon) or double click finishes; `Escape` drops the draft, a second `Escape` puts the tool down. A polyline needs 2 distinct vertices, a polygon 3 non-collinear; repeated vertices are dropped. Finishing makes one history step "Draw polyline" / "Draw polygon" and selects the new object.
- Keys: `draw.polyline` `L`, `draw.polygon` `O`; listed.

- [ ] Step 1: Tests `clicks_make_a_polyline_and_enter_finishes`, `a_polygon_closes_on_its_first_vertex`, `repeated_and_collinear_vertices_are_refused_with_a_reason`, `backspace_and_escape_behave_as_in_measuring`, `dragging_still_turns_the_view_while_drawing`. Browser: `a polygon drawn with clicks appears, undoes and redoes`.
- [ ] Step 2–4: fail, implement, pass.
- [ ] Step 5: Commit, push.

### Task 5: Cuboids

**Files:** Modify `draw/tools.rs`, `draw/session.rs`, `glyph.rs` (`cuboid`); Test `tests/draw_cuboid.rs`.

**Interfaces:**
- Three clicks: two corners of one side (sets heading), a third for the width; the height spans the loaded points inside the footprint (5th to 95th percentile z, at least 0.2 m), else 1.5 m. Key `draw.cuboid` `B`. Panel fields for length, width, height and heading of a selected cuboid (`draw.update` `{id, size_x|size_y|size_z|yaw}`).

- [ ] Step 1: Tests `three_clicks_make_a_box_with_the_heading_of_its_first_side`, `the_height_fits_the_points_inside`, `a_box_with_no_width_is_refused`, `fields_change_a_box_in_one_named_step`.
- [ ] Step 2–5: as above.

### Task 6: Curves

**Files:** Modify `draw/geom.rs`, `draw/tools.rs`; Test `tests/draw_curve.rs`.

**Interfaces:**
- `geom::arc(a: DVec3, through: DVec3, b: DVec3, tolerance: f64) -> Result<Vec<DVec3>, String>` — circle through three points in plan, z interpolated along the arc, segments so the chord error is at most `tolerance` (default 0.05 m, setting `draw.tolerance` `{m}`, 0.001..1); refused when the points lie on one line.
- `geom::spline(points: &[DVec3], tolerance: f64) -> Vec<DVec3>` — centripetal Catmull-Rom through the points, sampled until the chord error is at most `tolerance`.
- Tools `draw.arc` (`R`) and `draw.spline` (`Shift+R`), glyphs `arc` and `spline`; the result is a polyline step "Draw arc" / "Draw curve".

- [ ] Step 1: Tests `an_arc_passes_through_its_three_points_within_tolerance`, `a_finer_tolerance_gives_more_vertices`, `three_points_on_a_line_are_refused`, `a_spline_passes_through_every_clicked_point`.
- [ ] Step 2–5: as above.

### Task 7: Selecting and editing vertices

**Files:** Modify `draw/tools.rs`, `draw/session.rs`, `nav.rs` (a left drag that starts on a handle moves it instead of turning the view); Test `tests/draw_edit.rs`; browser journey.

**Interfaces:**
- Tool `draw.edit` (`V`, glyph `vertex`): click an object to select it, `Shift`+click to add or remove; click a vertex handle to select it, `Shift` for several; drag selected vertices (snapped, one step "Move vertices" per drag); a `+` handle at each segment middle inserts a vertex ("Insert vertex"); `Delete` removes selected vertices ("Delete vertices"), or whole objects when none is selected; a vertex delete that would leave too few vertices removes the object only after saying so, as its own step.
- `Session::grab(view, x, y) -> bool` decides on pointer down whether a drag edits.

- [ ] Step 1: Tests `click_selects_and_shift_adds`, `dragging_a_vertex_moves_it_in_one_step`, `the_middle_handle_inserts_a_vertex`, `deleting_vertices_keeps_shapes_valid`, `a_drag_that_starts_off_a_handle_still_turns_the_view`.
- [ ] Step 2–5: as above.

### Task 8: Cut, merge, clone, offset

**Files:** Create `draw/ops.rs`; modify `draw/geom.rs`, `Cargo.toml` (`i_overlay`); Test `tests/draw_ops.rs`.

**Interfaces:**
- Tool `draw.cut` (`X`, glyph `cut`): on a polyline, a click on the line splits it there into two ("Cut line"); on a polygon, two clicks draw a cutting segment that must cross its outline exactly twice, giving two polygons ("Cut polygon").
- `draw.merge` (`M`): two selected polylines whose nearest ends lie within the snap tolerance (in metres at the current view scale) join into one; two or more selected polygons union into one (`i_overlay`), refused when the result has more than one part.
- `draw.clone` (`Ctrl+D`): copies of the selection, selected ("Clone").
- `draw.offset` (`Shift+O`) `{distance}`: a parallel copy of each selected polyline or polygon in plan, z kept per vertex; mitred corners limited to 4× the distance; refused when a segment would reverse ("Offset").

- [ ] Step 1: Tests `cutting_a_line_gives_two_that_meet`, `cutting_a_polygon_twice_crossed_gives_two_covering_it` (areas sum), `a_cut_that_crosses_once_or_three_times_is_refused`, `lines_meeting_end_to_end_merge_in_either_direction`, `overlapping_polygons_union_and_apart_ones_are_refused`, `offset_keeps_heights_and_distance`, `offset_too_far_inward_is_refused`.
- [ ] Step 2–5: as above.

### Task 9: Elevation and the Z strip

**Files:** Modify `draw/ops.rs`, `panel.rs` (Draw panel: elevation section and a `plot`), `apps/web/src/components/Widgets.tsx` (`plot`: an SVG line chart of `series: [[x, y]...]` with `marks`, axis labels and units); Test `tests/draw_elevation.rs`.

**Interfaces:**
- `draw.z_set` `{z}` sets the selected vertices' height ("Set height"); `draw.z_ground` (`Shift+G`) puts each on `ground_at` ("Height to ground"), refused for vertices with no points under them (named in the message); `draw.flatten` `{z}` or `{plane: true}` — a value, or the least-squares plane through the selection ("Flatten").
- Widget `Plot { label, series: Vec<[f64; 2]>, marks: Vec<usize>, x_unit, y_unit }`: the Z strip of the selected line (chainage in plan against height, vertices marked).

- [ ] Step 1: Tests `z_set_changes_only_selected_vertices`, `ground_heights_come_from_the_low_points`, `flatten_to_a_plane_fits_the_selection`, `the_z_strip_follows_chainage_in_plan`.
- [ ] Step 2–5: as above; browser check that the plot draws.

### Task 10: Export and the project file

**Files:** Create `draw/export.rs`; modify `panel.rs` (Files panel: drawn objects export; save/open project), `Widgets.tsx` (page actions), `store.ts` (autosave); Test `tests/draw_export.rs`; browser journey.

**Interfaces:**
- `export::geojson(objects: &[Object]) -> String`: a FeatureCollection; LineString, Polygon (closed ring) and cuboids as Polygon footprints with `height`; properties `id`, `name`, `kind`; coordinates in the scene's world units with up to 4 decimals; a note member that the coordinates are in the cloud's own system.
- `export::dxf(objects: &[Object]) -> String`: ASCII DXF R12, each object a 3D `POLYLINE` (closed flag for polygons), cuboids as 12 edge lines on layer `CUBOIDS`; 4 decimals.
- `project::to_json(session) -> String` / `project::load(session, text) -> Result<(), String>`: `.alidian` version 1 with objects, measurements and history names; unknown fields kept for later versions; the page autosaves it to `localStorage` key `alidian-project` (debounced on topic `draw`) and saves/opens files by page action.

- [ ] Step 1: Tests `geojson_writes_every_shape_with_full_precision` (512,000.1234 survives), `dxf_has_a_polyline_per_object_and_closes_polygons`, `a_project_round_trips_and_keeps_unknown_fields`, `a_damaged_project_is_refused_without_touching_the_drawing`. Browser: `drawn lines come back after a reload and export as GeoJSON`.
- [ ] Step 2–5: as above. Then recount the Rust share, update the spec table, run `tests/tour.mjs`, push (deploys), and run the block's final review.
