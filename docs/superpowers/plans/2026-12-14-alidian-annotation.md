# Alidian Annotation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Label a driving scene end to end: a label list with attribute forms and link rules, labelled lines, polygons and boxes, per-point classes, photos that follow the frame with labels drawn over them, boxes tracked across frames, proposals from pre-labeling, validation that jumps to each finding, and label exports — all decided in Rust.

**Architecture:** A new `annotate` module in `alidian-core` holds the taxonomy, attribute and link rules, validation, per-point classes, tracks, camera projection and the proposer. Labels are drawn objects (`draw::Object`) that carry a class, attributes, links and an optional track, so undo, the project file and export reach them unchanged. The session describes four new panels (Labels, Attributes, Validation, Photo) as data; the page draws the photo image and the SVG outlines Rust computes in pixel coordinates.

**Tech Stack:** Rust (glam), existing alidian-core / alidian-render / alidian-wasm; Next.js shell (one new widget kind, `photo`).

**Spec:** `docs/superpowers/specs/2026-12-13-alidian-design.md` (section 8 Annotation; section 6 scene model; section 7 data and export)

## Global Constraints

- Rust decides, TypeScript displays: TS gains only the `photo` widget (an image with an SVG overlay of Rust-given pixel paths) and page actions to import/export a taxonomy and save label exports.
- A panic in WASM kills the engine: no `unwrap`, `expect` or unchecked indexing on data from files, storage or the page.
- Labels are drawn objects: every change is a named history step; the project file carries taxonomy, labels, links, tracks and per-point classes (run-length encoded against each scan's original point order).
- Sequence scenes: with poses, tracks and projection run in the world frame; without poses, in the sensor frame of each frame.
- Pre-labeling only proposes; nothing is applied until accepted. It sits behind one `Proposer` trait so a trained model can replace it.
- Public datasets for local testing only; never committed.
- Builds and tests: `bash scripts/win.sh cargo test -p alidian-core -p alidian-render`, `bash scripts/win.sh wasm`, `cd apps/web && npx playwright test`. Commit and push after every task; ledger line per task. No licence file, no co-author trailer.

## Review Focus

1. A taxonomy file that is damaged, has duplicate ids, unknown geometry or attribute kinds, or a class deleted while objects still use it — refused or handled with a message; objects keep their attribute values.
2. Per-point classes on scans whose points arrive in pieces (out-of-core nodes, sequence frames): painting only what is loaded must still store by original point index; reopening restores them.
3. Projection behind the camera or outside the photo, and cameras with no calibration — nothing drawn, never NaN pixel coordinates.
4. Tracks with one key frame, key frames out of order, a box deleted on one frame, interpolation across a heading wrap (179° to -179°).
5. Pre-labeling on an empty or flat scene, and on millions of points — a bounded time per run and a message, not a frozen tab.

---

## File Structure

- `crates/alidian-core/src/annotate/mod.rs` — `Taxonomy`, `LabelClass`, `Geometry`, `AttrSpec`, `AttrKind`, `LinkRule`, default driving taxonomy, import/export JSON.
- `crates/alidian-core/src/annotate/validate.rs` — `Finding`, `Rule`, `RuleSettings`, `validate(objects, taxonomy, settings) -> Vec<Finding>`.
- `crates/alidian-core/src/annotate/classes.rs` — `PointClasses` (per scan, by original index), run-length encoding, paint/lasso/box selection over loaded points.
- `crates/alidian-core/src/annotate/camera.rs` — projection world → photo pixels and photo pixel → ray, clipping at the near plane.
- `crates/alidian-core/src/annotate/track.rs` — `Track`, key frames, interpolation, the follow-a-cluster motion model.
- `crates/alidian-core/src/annotate/prelabel.rs` — `Proposer` trait, `GeometricProposer` (ground, clusters, fitted boxes, class from size), `Proposal`.
- `crates/alidian-core/src/annotate/export.rs` — KITTI object and tracking label text, nuScenes annotation tables, per-frame class files.
- `crates/alidian-core/src/annotate/session.rs` — `impl Session`: commands, the Labels / Attributes / Validation / Photo panels, topics `labels`, `photo`, `validation`.
- `crates/alidian-core/src/draw/mod.rs` — `Object` gains `label`, `attrs`, `frame_attrs`, `links`, `track` (serde defaults, so older projects open).
- `crates/alidian-core/tests/annotate_*.rs` — one test file per task.
- `apps/web/src/components/Photo.tsx` — the `photo` widget; `apps/web/tests/annotate.spec.ts` — browser journeys.

---

### Task 1: The label list and labelled objects

**Files:** Create `annotate/mod.rs`, `annotate/session.rs`; modify `draw/mod.rs` (Object fields), `draw/project.rs` (taxonomy in the file), `layout.rs` (panel `labels`), `command.rs`, `ui.rs` (topic `labels`); Test `tests/annotate_taxonomy.rs`.

**Interfaces:**
- Produces: `pub enum Geometry { Line, Polygon, Box, Points }`; `pub struct LabelClass { pub id: String, pub name: String, pub color: [u8; 3], pub style: LineStyle /* Solid, Dashed */, pub geometry: Geometry, pub attrs: Vec<AttrSpec>, pub links: Vec<LinkRule>, pub size: Option<[[f64; 2]; 3]> /* min..max length, width, height */ }`; `pub struct Taxonomy { pub classes: Vec<LabelClass> }` with `Taxonomy::driving()` (Car, Truck, Bus, Pedestrian, Cyclist, Traffic sign, Pole as boxes; Lane line, Road edge, Stop line as lines; Crosswalk, Parking as polygons; Ground, Vegetation, Building as points), `Taxonomy::from_json(&str) -> Result<Taxonomy, String>`, `to_json`.
- `Object` gains `pub label: Option<String>`, `pub attrs: BTreeMap<String, Value>`, `pub frame_attrs: BTreeMap<usize, BTreeMap<String, Value>>`, `pub links: Vec<Link>`, `pub track: Option<Track>` — all `#[serde(default, skip_serializing_if = ...)]`.
- Commands: `label.pick {id}` (the class new objects get; keys 1–9 pick the first nine of the tool's geometry), `label.assign {id}` (selected objects; refused when the geometry differs), `label.class_add`, `label.class_set {id, field, value}`, `label.class_delete {id}` (refused while objects use it, naming how many), `label.import` / `label.export` page actions.
- Panel `labels` (title Labels): classes grouped by geometry with colour swatches, the picked class pressed, counts of objects per class; an editor for the picked class (name, colour, line style, geometry, size range).

- [ ] Step 1: Tests `the_driving_taxonomy_covers_boxes_lines_polygons_and_points`, `a_taxonomy_round_trips_and_a_damaged_one_is_refused_with_a_reason` (duplicate ids, unknown geometry, bad colour), `new_objects_take_the_picked_class_of_their_geometry`, `assigning_a_class_of_another_geometry_is_refused`, `a_class_in_use_cannot_be_deleted`, `older_projects_without_labels_still_open`, `object_colours_follow_their_class`.
- [ ] Step 2–4: fail, implement, pass. Objects with a class are drawn in its colour (overlay) and named after it ("Car 3").
- [ ] Step 5: Commit, push, ledger.

### Task 2: Attribute forms

**Files:** Modify `annotate/mod.rs`, `annotate/session.rs`; Test `tests/annotate_attributes.rs`.

**Interfaces:**
- `pub struct AttrSpec { pub key: String, pub name: String, pub kind: AttrKind, pub required: bool, pub default: Option<Value>, pub per_frame: bool }`; `pub enum AttrKind { Choice { options: Vec<String> }, Number { min: Option<f64>, max: Option<f64>, unit: String }, Text, Flag }`.
- Commands: `attr.set {key, value}` on the selection ("Set attribute", one step for all selected), per-frame values go to `frame_attrs[current frame]`; `attr.spec_add`, `attr.spec_set`, `attr.spec_delete` on the picked class (values already given are kept, shown as "kept from an earlier form").
- Defaults are filled when an object gets a class. Panel `attributes` (title Attributes): the form of the selection (Select, Number, Field, Check), required ones marked "*", mixed values across a multi-selection shown as "several".

- [ ] Step 1: Tests `a_form_follows_the_class`, `defaults_fill_when_a_class_is_given`, `values_are_checked_against_their_kind` (number out of range, choice not listed, text over 500 chars refused), `per_frame_values_belong_to_the_frame`, `one_step_sets_a_value_on_every_selected_object`, `a_removed_field_keeps_its_values`.
- [ ] Step 2–5: as above.

### Task 3: Links

**Files:** Modify `annotate/mod.rs`, `annotate/session.rs`, `draw/session.rs` (overlay: link lines between selected object and its targets); Test `tests/annotate_links.rs`.

**Interfaces:**
- `pub struct LinkRule { pub kind: String, pub to: Vec<String> /* class ids */, pub min: usize, pub max: Option<usize> }`; `pub struct Link { pub kind: String, pub to: ObjectId }`.
- Commands: `link.start {kind}` — the next click on an object links the selection to it ("Link"); `link.remove {kind, to}`; deleting an object removes links to it in the same step.
- Shown in the Attributes panel under the form: links by kind with "Select" and "Remove", and "Link to…" per allowed kind.

- [ ] Step 1: Tests `a_lane_links_to_its_boundaries`, `a_link_to_a_class_the_rule_does_not_allow_is_refused`, `deleting_an_object_removes_links_to_it_and_undo_brings_both_back`, `links_survive_the_project_file`.
- [ ] Step 2–5: as above.

### Task 4: Validation

**Files:** Create `annotate/validate.rs`; modify `annotate/session.rs` (panel `validation`, topic `validation`); Test `tests/annotate_validation.rs`; browser journey.

**Interfaces:**
- `pub enum Rule { MissingAttribute, LinkCount, LinkTarget, ZSpike, SelfCrossing, DuplicateVertex, BoxSize, TrackGap }`; `pub struct RuleSettings { pub on: BTreeMap<Rule, bool>, pub z_spike_m: f64 /* 1.0 */, pub duplicate_mm: f64 /* 5 */, pub track_gap_frames: usize /* 2 */ }` (stored in the project; editable in the panel).
- `pub fn validate(objects: &Objects, taxonomy: &Taxonomy, settings: &RuleSettings, frames: usize) -> Vec<Finding>`; `Finding { rule, object: ObjectId, frame: Option<usize>, message: String }`, messages naming the object ("Car 3: Occluded is required.").
- Panel title "Validation (N)": findings grouped by rule; each runs `validation.go {object, frame}` (selects it, goes to the frame, frames the view on it). Re-run on topic `draw` change, at most once per frame.

- [ ] Step 1: Tests one per rule (`missing_required_attributes_are_found`, `link_counts_and_targets_are_checked`, `a_z_spike_is_found_and_a_steady_slope_is_not`, `self_crossing_polygons_are_found`, `duplicate_vertices_within_the_tolerance_are_found`, `a_box_outside_its_class_size_is_found`, `a_track_with_missing_frames_is_found`), `turning_a_rule_off_hides_its_findings`, `a_finding_takes_you_to_its_object_and_frame`. Browser: `a missing attribute shows in Validation and a click selects the object`.
- [ ] Step 2–5: as above.

### Task 5: Per-point classes (segmentation)

**Files:** Create `annotate/classes.rs`; modify `annotate/session.rs` (tools), `draw/history.rs` (a step can change point classes), `nav.rs` (brush and lasso drags), `alidian-render` (a per-point label attribute and the `label` colour mode), `alidian-wasm/src/sequencer.rs` (keep each frame point's original index), `draw/project.rs`; Test `tests/annotate_classes.rs`.

**Interfaces:**
- `PointClasses { scans: BTreeMap<String /* scan fingerprint */, Vec<u8> /* class per original index, 0 = none */> }`; `encode(&[u8]) -> Vec<(u32, u8)>` runs, `decode`.
- Tools `seg.brush` (`K`), `seg.lasso` (`Shift+K`), `seg.box` (`Alt+K`): a drag paints/selects loaded points within the brush radius (px), inside the lasso, or the rectangle; the picked Points class is written ("Paint Ground", one step per drag); options `seg.ground {only|skip|any}` (within 0.2 m of `ground_at`) and `seg.radius {px}`.
- Colour mode `label`: per-point class colours from the taxonomy over unclassified points in their own colour.
- `History` changes become `enum Change { Object(ObjectId, Option<Object>), Points { scan: String, runs: Vec<(u32, u8)> /* index, class before */, class: u8 } }`.

- [ ] Step 1: Tests `runs_encode_and_decode_any_class_list`, `a_brush_paints_only_points_under_it`, `a_lasso_selects_points_inside_on_screen`, `ground_only_painting_leaves_trees_alone`, `painting_is_one_step_and_undo_restores_the_old_classes`, `classes_are_stored_by_original_index_across_nodes`, `classes_survive_the_project_file`, `sequence_frames_keep_their_original_point_order`.
- [ ] Step 2–5: as above; browser check that the label colour mode shows painted points.

### Task 6: Photos and projection

**Files:** Create `annotate/camera.rs`; modify `frames.rs` (the recording keeps cameras and each frame's image paths), `alidian-wasm/src/lib.rs` (`recording_open` passes cameras), `annotate/session.rs` (panel `photo`, topic `photo`), `apps/web/src/components/Photo.tsx`, `apps/web/src/engine/bridge.ts` (image files by path); Test `tests/annotate_camera.rs`; browser journey.

**Interfaces:**
- `pub fn to_pixel(camera: &Camera, from_world: DMat4, p: DVec3) -> Option<DVec2>` (None behind the near plane, 0.1 m); `pub fn clip_to_photo(path: &[DVec3], ...) -> Vec<Vec<DVec2>>` cuts lines at the near plane; `pub fn ray_of_pixel(camera, from_world, px: DVec2) -> (DVec3, DVec3)`.
- Panel `photo` (title Photo): a `photo` widget `{ path, camera_name, outlines: [{ points: [[u, v]...], closed, rgb, selected }], mark: Option<[u, v]> }` for the current frame and chosen camera (`photo.camera {index}`); a click in the photo (`photo.click {u, v}`) marks the cloud point nearest the pixel's ray (within 0.5° and 80 m) and the view shows it; a click on a cloud point with the Inspect tool (`I`) marks it in every photo.

- [ ] Step 1: Tests `a_point_ahead_projects_to_its_pixel` (KITTI calibration sample numbers), `points_behind_the_camera_project_to_nothing`, `a_line_crossing_the_near_plane_is_cut_not_wrapped`, `a_pixel_ray_finds_the_cloud_point_it_passes`, `boxes_project_as_twelve_edges`, `a_recording_without_calibration_says_so_in_the_photo_panel`. Browser: `the photo follows the frame and shows the boxes`.
- [ ] Step 2–5: as above.

### Task 7: Tracks and interpolation

**Files:** Create `annotate/track.rs`; modify `annotate/session.rs`, `frames.rs` (key frames marked on the timeline topic); Test `tests/annotate_track.rs`.

**Interfaces:**
- `pub struct Track { pub keys: BTreeMap<usize, BoxPose> }`, `BoxPose { center: [f64; 3], size: [f64; 3], yaw: f64 }`; `Track::at(frame) -> Option<BoxPose>`: a key as it is; between keys centre and size linear, heading along the shorter turn; outside the keys, nothing.
- A box drawn in a sequence with poses becomes a track with one key; editing it on another frame adds a key there ("Key frame"); `track.key_delete` (`Shift+Delete`), `track.follow {frames}` (`T`): from the current key forward, predict with constant velocity, take the non-ground points inside the predicted box grown by 0.5 m, centre on them, keep the size, heading from motion when it moved more than 0.3 m; stops when fewer than 10 points are found, saying at which frame; one step "Follow".
- The timeline (Frames panel) shows key frames of the selected track.

- [ ] Step 1: Tests `between_keys_the_box_moves_and_turns_the_short_way`, `outside_its_keys_a_track_is_not_shown`, `editing_on_another_frame_adds_a_key`, `following_a_moving_cluster_keeps_its_box_on_it` (a synthetic sequence: a box of points moving 1 m a frame), `following_stops_where_the_points_end`, `a_track_needs_poses`.
- [ ] Step 2–5: as above.

### Task 8: Pre-labeling

**Files:** Create `annotate/prelabel.rs`; modify `annotate/session.rs`, `draw/session.rs` (proposals drawn dashed); Test `tests/annotate_prelabel.rs`.

**Interfaces:**
- `pub trait Proposer { fn name(&self) -> &str; fn propose(&self, points: &[DVec3], taxonomy: &Taxonomy) -> Vec<Proposal>; }`; `Proposal { class: Option<String>, shape: Shape, score: f64 }`; `GeometricProposer`: ground by the lowest points per 1 m cell (slope-limited), clusters of non-ground points by 0.5 m grid connectivity (at least 30 points), boxes fitted by the heading of the cluster's main axis in plan and its 2nd–98th percentile extents, class = the first class whose size range holds the box.
- Commands: `prelabel.run` (over the current frame, or the points in view up to 2,000,000), `prelabel.accept {i}` / `accept_all` ("Accept proposals", one step), `prelabel.reject {i}` / `reject_all`. Proposals list in the Labels panel.

- [ ] Step 1: Tests `ground_and_two_cars_give_two_proposals`, `a_flat_scene_gives_none_and_says_so`, `class_comes_from_the_size_range`, `accepting_makes_objects_in_one_step`, `rejected_proposals_leave_nothing`, `a_run_over_too_many_points_takes_those_in_view`.
- [ ] Step 2–5: as above.

### Task 9: Label exports

**Files:** Create `annotate/export.rs`; modify `panel.rs` (Files panel: label exports), `Widgets.tsx` (page actions), `alidian-core/src/export.rs` (per-point classes into the LAS classification field and a `label` field in PLY/PCD); Test `tests/annotate_export.rs`; browser journey.

**Interfaces:**
- `pub fn kitti_object(frame: usize, objects, taxonomy, camera) -> String` (one line per box: type, truncation 0, occlusion from attribute `occluded` else 0, alpha, 2D box from projection, dimensions h w l, location in camera coordinates, rotation_y — the official KITTI object format), `kitti_tracking(...)` (frame and track id first), `nuscenes_tables(...) -> [(name, json)]` keyed to the source tokens (offered only for nuScenes scenes; labelled unverified unless the toolkit check ran), `class_file(frame) -> Vec<u8>` (one u8 class per point of the frame).
- `pub struct ExportTemplate { pub names: BTreeMap<String, String> /* class id -> written type */, pub skip: Vec<String> }`, kept in the project and edited in the Files panel (`label.template {class, name}` / `{class, skip}`); KITTI defaults map Car, Truck, Bus, Pedestrian, Cyclist to the KITTI types and skip the rest.
- Alidian JSON is the project file (already lossless).

- [ ] Step 1: Tests `kitti_object_lines_match_the_official_layout` (a known box gives a known line, numbers to 2 decimals), `kitti_tracking_lines_carry_frame_and_track_id`, `nuscenes_export_is_only_for_nuscenes_scenes`, `a_template_renames_and_skips_classes`, `las_export_writes_painted_classes`, `class_files_have_one_entry_per_point`. Browser: `a labelled scene exports KITTI labels`.
- [ ] Step 2–5: as above. Then recount the Rust share, update the spec table, add Annotation states to `tests/tour.mjs`, push (deploys), and run the block's final review.
