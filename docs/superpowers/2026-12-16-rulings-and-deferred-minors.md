# Alidian: every ruling and deferred minor

Gathered on 2026-12-16 from the ten plans' ledgers (`.superpowers/sdd/<plan>/progress.md`) before they were deleted. Rulings are the calls made on the owner's behalf, each with what it costs if wrong; deferred minors are review findings left for later. Order: as made, block by block.

## Core

### Rulings (74)

- Setup: Ruling: work on `main`, no worktree — owner said "build it each step, then commit and pushed"; new repo, one branch, push = deploy like their other projects — cost if wrong: no isolated branch to discard.
- Setup: Ruling: no pause for plan review — owner said to build each step and repeat until finished — cost if wrong: plan defects surface in code instead of in review.
- Task 2: Ruling: WebGL2 through glow, not wgpu — WebGPU points are 1 px only, headless tests need WebGL2 anyway, wgpu+GL backend is the heaviest build — cost if wrong: a WebGPU backend is added later inside alidian-render.
- Task 2: Ruling: own matrix builders in math.rs — glam 0.34 moved look_at/perspective into glam::camera::*; own code pins the conventions — cost if wrong: ~40 lines duplicated from a library.
- Task 2: Ruling: renderer keeps no CPU copy; Renderer.upload takes the node `base`; engine re-uploads after context restore (plan said the renderer keeps copies) — avoids holding every point twice — cost if wrong: owner of data must remember to re-upload.
- Task 2: Ruling: context-loss test lives in tests/points.spec.ts (headless), not gpu-bench.mjs — it then runs on every test run — cost if wrong: none.
- Task 2: Ruling: added crates/alidian-core/src/synth.rs (not in plan file list) for the bench cloud; Engine.bench_draw added for vsync-free timing; temporary Engine.orbit/pan/zoom/set_look until Task 7/8.
- Task 3: Ruling: SourceInfo gains `anchor: [f64;3]` (a world coordinate inside the cloud) — sources without header bounds need an origin before the first read; avoids a second pass over text files — cost if wrong: one unused field.
- Task 3: Ruling: PLY/PCD/XYZ share one row loop (io/rows.rs, trait RowReader) — unit guessing, bad-row counting and warnings in one place — cost if wrong: an indirection per row.
- Task 3: Ruling: units are guessed from the first 4096 rows (colour 0..1 vs bytes vs 16-bit; intensity 0..1 vs raw vs PTS -2048..2047); LAS colour sampled at start, middle, end — a file whose first rows are atypical is misread — cost if wrong: washed-out or dark colours, fixable by an override later.
- Task 3: Ruling: LAZ needs `unsafe impl Send/Sync` on a private wrapper because the laz crate bounds its source by Send+Sync; LazRecords is pinned to one thread by PhantomData<*const ()> — cost if wrong: none while laz's `parallel` feature stays off.
- Task 3: Ruling: E57 holds a self-borrowing scan reader (one unsafe block, boxed reader, field order documented) — the crate's reader borrows its parent; the alternative was loading whole scans into memory — cost if wrong: UB if someone reorders fields or uses `reader` while `scan` is alive.
- Task 4: Ruling: select() takes a LodView (view_proj, eye, px_at_one, ortho_px) instead of the plan's loose arguments — orthographic views need their own pixel scale — cost if wrong: none, one call site.
- Task 4: Ruling: Octree gains `min`, `max` (tight bounds) and `attrs`; io::MemSource added for generated scenes and tests — cost if wrong: none.
- Task 4: Ruling: selection stops at the first node that would pass the budget (does not skip it and take smaller ones) — keeps parents-before-children and prominence order simple — cost if wrong: up to one node's worth of budget unused.
- Task 5: Ruling: build-wasm.sh rewrites `x.useSomething(` to `x["useSomething"](` in the generated glue — the dev bundler's React refresh transform wrapped the WebGL useProgram import as a hook and left it undefined in workers ("function import requires a callable") — cost if wrong: none; the build fails loudly if a hook-shaped call survives.
- Task 5: Ruling: Importer refuses files over 30,000,000 points with a plain message until Task 13's out-of-core path — the in-memory indexer would exhaust the worker — cost if wrong: large files wait for Task 13.
- Task 5: Ruling: the job list (reading / ready / failed) is held by bridge.ts and React state for now; Task 6 moves it behind a Rust snapshot — cost if wrong: ~40 lines of TS state stay.
- Task 5: Ruling: Renderer.upload takes a scene `shift`, Renderer.draw takes the key list to draw; session keys are scene<<24|node, the bench cloud uses scene slot 255 — cost if wrong: none.
- Task 5: Ruling: a node whose point count does not match the tree is dropped, and decode_node refuses non-finite positions and ragged columns — the renderer and picking trust node data — cost if wrong: a damaged node shows as a hole, not a crash.
- Task 5: Ruling: browser tests live in tests/import.spec.ts (the plan said .mjs) so they run with the rest.
- Task 6: Ruling: command::Spec gains `listed` (shown in the command list only when it runs without arguments) — cost if wrong: none.
- Task 6: Ruling: Engine.key takes (key, code, mods, typing) and Rust builds the chord (plan said the page passes a chord) — keeps chord rules in one tested place; symbols drop Shift, digits are named by their key — cost if wrong: none.
- Task 6: Ruling: the command list's open state, query, selection and matching, and the list of files being read, live in Rust (topics `palette`, `jobs`) — the page only renders them — cost if wrong: none.
- Task 6: Ruling: while the command list is open, plain keys never run commands; if the text field has no focus yet Rust appends them to the query itself — found by a browser test racing the focus — cost if wrong: none.
- Task 6: Ruling: after a key the engine used, the page re-reads changed topics inside flushSync — a panel the engine just closed must not swallow the next key — cost if wrong: one synchronous render per used key.
- Task 6: Ruling: saved settings with any wrong-typed field fall back to defaults entirely; out-of-range values are clamped; saved keys that clash with another command's key are dropped — cost if wrong: a user loses saved settings after hand-editing storage.
- Task 7: Ruling: grid and view cube geometry are built in alidian-core/src/gizmo.rs and drawn by one dumb overlay pass (alidian-render/src/lines.rs); plan named render/viewcube.rs and render/grid.rs — the geometry and hit-testing are then testable without a browser — cost if wrong: none.
- Task 7: Ruling: PointerEvent has no `view` field; Rust finds the view under the pointer itself and a drag stays with the view it began in — cost if wrong: none.
- Task 7: Ruling: side views (Top, Front, Right) can only be slid and zoomed; when linked they follow the main view's target and scale and it follows them; unlinked they keep their own cameras — cost if wrong: no free rotation in side views.
- Task 7: Ruling: view keys are Alt+7/1/3 (top, front, right), Ctrl+Alt for the opposite sides, Alt+0 corner, Alt+5 perspective/flat, G grid — plain digits stay free for labels in the Annotation block — cost if wrong: user remaps.
- Task 7: Ruling: cube faces carry compass letters (N, S, E, W, T, B) drawn as strokes; a click on a face turns to the view that looks at it — cost if wrong: letters change.
- Task 7: Ruling: wheel zoom and orbit use the plane through the target until Task 9 supplies the picked point (as the plan allowed).
- Task 7: Ruling: Session.update takes the canvas as (aspect, height) and derives every view's rectangle; each view gets an equal share of the point budget; points shown in several views count once in the status line — cost if wrong: main view gets fewer points when split.
- Task 7: Ruling: the view cube is hidden until a cloud is open; `view.zoom {factor}` and `view.motion {on}` added; the page turns motion off when the system asks for reduced motion.
- Task 8: Ruling: typical heights and intensities (middle 96%) are measured over every point while indexing and stored with the tree (Octree.spread; tree bytes are now DTR2, 85-byte header) — a first try that learned them from the root node's sample was biased when an attribute follows file order — cost if wrong: 16 bytes per tree.
- Task 8: Ruling: "Fill gaps" grows only the coarsest nodes on screen (those with no finer node drawn over them) to their sample spacing; nodes with finer points on top stay at the set size (Viewport.sizes) — avoids coarse blobs over fine detail without a visibility texture — cost if wrong: gaps while children load, blobs never.
- Task 8: Ruling: colour modes are Rgb, Intensity, Height, Class, Return, Distance, Single; frame-time and label modes wait for the Annotation block (as planned). Return number uses the ramp over 1..5. One listed command cycles the modes the cloud can show (`color.next_mode`, C); per-mode commands would fail without arguments on clouds that lack the attribute.
- Task 8: Ruling: heights shown and typed in the range fields are real heights (origin added); the shader works relative to the session origin.
- Task 8: Ruling: depth shading draws the cloud to an off-screen target with a depth texture and resolves per view with that view's depth range; in flat views distance is measured as a share of the depth range — cost if wrong: weaker shading in flat views.
- Task 8: Ruling: point size and round stay in the `view` topic; everything else about the look is the new `look` topic. Theme is held by Rust; the page mirrors it onto <html data-theme>.
- Task 8: Ruling: the ramp editor keeps its unsaved draft in React state; saving goes through `ramp.save`, which validates and stores — cost if wrong: ~40 lines of draft state in TS.
- Task 9: Ruling: the tool in hand is `Session.tool: Option<Kind>` with its logic in tool.rs; the plan's `trait Tool` waits for the Drawing block, when there is more than one family of tools — cost if wrong: a refactor of ~100 lines then.
- Task 9: Ruling: a click is a press and release within 3 px; drags keep steering the view while a tool is in hand. Measuring points snap to cloud points only (7 px radius); a click on empty space says so.
- Task 9: Ruling: pick takes the front-most surface (depths within 2% count as one surface) and, on it, the point nearest the pointer — cost if wrong: on steep grazing views the pick may sit a few pixels off.
- Task 9: Ruling: turning pivots on the cloud point grabbed (Camera::orbit_about keeps it fixed on screen) and the wheel zooms on the cloud point under the pointer; both fall back to the target plane over empty space.
- Task 9: Ruling: measurement lines and handles are triangles of constant pixel width built in alidian-core (measure::Pen) and drawn over the finished picture with no depth test. Value labels are HTML spans: Rust supplies their text and, every frame, their places (Engine.label_places); the page only moves them — cost if wrong: ~50 lines of TS.
- Task 9: Ruling: units are metres or feet with 0 to 6 decimals; areas, angles and percentages show at most 2 decimals; coordinates are never converted. Keys: D distance, P path, A area, H height. `measure.clear` is not in the command list (no undo yet).
- Task 10: Ruling: clips are made with defaults from the scene (box a quarter of the cloud, slice across the view, middle third of heights) and edited by numbers in the panel; an outline clip is made from a measured area (`clip.from_area`). Dragging clip handles in the view waits for the Drawing block's vertex editing — cost if wrong: clips are placed by numbers until then.
- Task 10: Ruling: the shader applies up to 4 boxes, 4 slices and 1 height range, positioned relative to each view's eye; outlines and any extra clips are applied on the CPU as nodes are uploaded, and all loaded nodes are uploaded again when such a clip changes — cost if wrong: a pause when an outline clip changes on a large scene.
- Task 10: Ruling: a shape that encloses nothing sensible (slice with no direction, outline under three corners) clips nothing rather than everything. A refused `clip.update` leaves the clip untouched. Clipped points cannot be picked.
- Task 10: Ruling: the status line moved to the bottom centre; the clip panel takes the bottom right. Layout is provisional until Task 12's dock.
- Task 11: Ruling: export is one function, `export::export(job, format, progress) -> Vec<u8>`, in one file (the plan sketched a PointSink trait and a file per format) — a first pass counts points and bounds so headers are exact, then one pass writes; no seeking needed — cost if wrong: the whole file is held in the worker's memory, fine under the 30M point cap, to revisit with Task 13.
- Task 11: Ruling: LAS out is 1.4, point format 7 with colour or 6 without, 1 mm scale, offset at the scene origin; 8-bit colour is spread over 16 bits. PLY and PCD write positions as doubles so survey coordinates survive. Text is x y z [intensity] [r g b] [class] with a header row, millimetre decimals. LAZ and E57 cannot be written and say to use LAS.
- Task 11: Ruling: export runs in the scene's import worker (it holds every point); clips travel there as JSON (`Engine.clips_json`); the job shows in the file list and the file is saved through a download link. Pictures are read from the canvas right after a frame drawn at 1x or 2x. Measurements export as CSV from Rust; a name starting with = + - @ is quoted against spreadsheet formulas.
- Task 12 step 3a: Ruling: the ramp editor and the clip box size fields have no panel yet (commands `ramp.save`, `clip.update` still work; the look test saves a ramp by command). Add both to panel.rs: a ramp draft held in Rust (ramp.edit / ramp.draft_* commands) and three Number widgets for a box's size.
- Task 12: Ruling: the design-taste-frontend skill is a marketing-site kit (hero, one section per screen, photographs, page gate). For this app shell only its system rules are applied: one button style, one radius scale (4px controls, 6px panes), visible focus ring, hover and press states, text contrast, no violet. Its page gate is not run — cost if wrong: the shell is not checked by that gate, which was not built for application UIs.
- Task 12: Ruling: splits keep ratios, not pixel widths; dragging the left divider also narrows the right column a little (the view takes 4/5 of the change). Cost if wrong: side panels drift in width on window resize; switch to pixel sizes for side panes later if it annoys.
- Task 12: Ruling: the plan's SettingsDialog.tsx and KeysDialog.tsx became dock panels described by Rust (Settings, Keys) instead of hand-written dialogs — keeps the 90% Rust target and puts them where the layout can move them; cost if wrong: no modal focus-trap dialog for settings; reachable via tabs and layout.show_keys / layout.show_settings.
- Task 12: Ruling: tour is tests/tour.mjs run with node --experimental-strip-types (it reuses tests/files.ts) and writes to a git-ignored folder; shots are not committed — cost if wrong: no screenshots in the repo, rerun the script to see them.
- Task 13: Ruling: build_out_of_core takes two stores (scratch for buckets, out for nodes) instead of the plan's one — buckets are temporary and an append-only file cannot give their space back; cost if wrong: callers pass two stores.
- Task 13: Ruling: a single 64^3 cell over CELL_HARD_LIMIT (8,000,000) points is refused with a message about far outliers, rather than risking running out of memory; cost if wrong: such scans need clipping elsewhere first.
- Task 13: Ruling: only large files are kept in the scene cache; small files are re-indexed in seconds and are not worth the storage — cost if wrong: a small file reopens no faster.
- Task 13: Ruling: exports from an index kept in parts are limited to 30,000,000 points (the file is made in memory) with a message to clip first — cost if wrong: very large exports need clipping.
- Task 13: Ruling: cache files are opened with mode "readwrite-unsafe" so two workers can read one kept index (Chromium); only the building worker writes — cost if wrong: browsers without the mode open one copy at a time.
- Task 13: Ruling: frames hold the path of their sweep, read when wanted, not the points (the plan's Frame { points: Points }) — a drive holds gigabytes; cost if wrong: none for callers, Sequence::points reads a frame.
- Task 13: Ruling: readers take (folder, dir) and sequence::open finds the dir (plan: each takes &dyn Folder only); a folder with several tracking sequences or nuScenes scenes opens the first — cost if wrong: choosing another scene needs a command later.
- Task 13: Ruling: the plan's apps/web/src/engine/opfs.ts became part of import.worker.ts (fetching the storage handles is a few lines and belongs to the worker) — cost if wrong: none.
- Drawing: Ruling: stored coordinates are [f64; 3] arrays, not glam DVec3 as the plan wrote — glam is built without serde here; geometry converts at the edges; cost if wrong: none.
- Final: Ruling: third-party notices (declined to judge by the reviewer) — the shipped WASM and page bundle MIT/Apache code whose licences ask for their notices; add a generated third-party notices file linked from Settings. This is not a licence for Alidian's own code (owner: never pick a licence) — cost if wrong: one extra static file.
- Final: Ruling: reviewer's "design skill page gate skipped" is for the owner — reported in the final message.
- Final: Ruling: PCD export keeps double x/y/z (survey precision) — PCL's PointXYZ loader may refuse it; verify when a PCL check is possible — cost if wrong: PCL users convert first.
- Final: Ruling: GPS time, point source and scan angle are still not carried (each would add bytes to every point in memory); the export now says so instead of dropping them silently — cost if wrong: users needing GPS time export from the source tool.
- Final: Ruling: the coarse preview after the first read (to approach 3 s) is not built in this fix pass — it is new behaviour, not a defect fix; cost if wrong: a 1 GB file shows nothing for about a minute (a progress bar moves).

### Deferred minors (17)

- Final: minor (deferred): Stage frame loop has no try/catch, a dead engine freezes the view without a message.
- Final: minor (deferred): the context-loss browser test uses the bench cloud, not real scene nodes.
- Final: minor (deferred): nuScenes tables are parsed whole; full trainval may not fit in memory.
- Final: minor (deferred): the Sequencer drops each point's original index (needed by per-point classes in Annotation).
- Final: minor (deferred): clip for_cpu allocates per point during re-upload.
- Final: minor (deferred): measurement label text is formatted every frame.
- Final: minor (deferred): a trap in the worker shows as "unreachable"; map to plain words.
- Final: minor (deferred): an empty cloud's card shows only its format.
- Final: minor (deferred): text imports show 0% progress during the whole read.
- Final: minor (deferred): kept indexes are evicted by build time, not last use; the store has no format version beyond the tree magic.
- Final: minor (deferred): node ids are masked to 24 bits and tree_from_bytes does not refuse larger trees.
- Final: minor (deferred): "Picture, double size" is capped by the device pixel ratio clamp of 3.
- Final: minor (deferred): LAS export writes points-by-return as all first returns.
- Final: minor (deferred): the WASM binary is committed twice (src/wasm/pkg and public/wasm).
- Final: minor (deferred): two workers can build the same kept index at once; there is no lock.
- Final: minor (deferred): a dropped folder of plain point-cloud files is refused as "no KITTI ..." instead of opening its files.
- Final: minor (deferred): task-done ledger lines show the doc-test tail ("0 passed"), not the test count.

## Drawing

### Rulings (23)

- Ruling: stored coordinates are [f64; 3] arrays, not glam DVec3 — glam is built without serde here; geometry converts at the edges — cost if wrong: none.
- Ruling: the session wiring for Tasks 1 (commands, History panel, seed), 2, 3 and 4 lands as one commit — undo, overlay and snapping in the session cannot be tested without drawing something, which is Task 4 — cost if wrong: one larger commit.
- Ruling: draw/session.rs was drafted before its session tests (while the Core browser suite ran). Tests are written from the plan's names and run RED (the module is not wired), then GREEN; behaviours the draft already had get a mutation check (break the line, watch the named test fail, restore) — cost if wrong: tests shaped by the code they check.
- Ruling: one DrawSettings (snapping flags, tolerance in px, angle step, curve tolerance) stored in Settings as `draw` rather than `snap` — cost if wrong: a renamed settings field.
- Ruling: user-facing names use the words the tools show: steps "Draw line", "Draw polygon", "Draw box", "Draw arc", "Draw curve", "Move corners", "Insert corner", "Delete corners" (plan: "Draw polyline", "Move vertices") — cost if wrong: renamed strings.
- Ruling: tests/command.rs every_listed_command_runs_without_arguments now lets a listed command refuse for the session's state (nothing selected, nothing to undo) and fails only on a missing-argument error ("This needs ...") — the test's intent (listed = needs no arguments) kept; drawing commands like Delete and Undo refuse when there is nothing to act on — cost if wrong: a listed command that silently needs state.
- Ruling: Tasks 1-6 session wiring lands in one commit (the box, arc and curve tools were in the same draft); their tests ran after the draft — RED was real for the wiring (missing API), for tool names ("Arc 1", "Curve 1") and for the arc's middle vertex; everything else got a mutation check: 16 mutations, 16 caught (.superpowers/mutations.log and runs) — cost if wrong: one larger commit.
- Ruling: SnapKind reports where a place came from (Vertex, Midpoint, Edge, Cloud, Plane); grid, angle and ground snapping adjust that place instead of being kinds of their own (plan listed Ground, Grid, Angle as kinds) — cost if wrong: the hover label says "plane" or "cloud" where the plan would say "grid".
- Ruling: pressing a drawing tool's key while it is in hand keeps it (as measuring tools do), not a toggle — cost if wrong: none.
- Ruling: objects are named after the tool that made them ("Line 3", "Arc 1", "Curve 2", "Box 1"), numbered after the highest number in use — cost if wrong: renamed strings.
- Ruling: an arc is sampled in two pieces so the clicked middle point is a vertex with its own height (plan: chord error only) — cost if wrong: one more vertex.
- Ruling: the Draw panel sits as a tab beside Measure and History beside Clip; picking a drawing tool brings the Draw tab forward; the engine seeds ids in engine/load.ts (plan: Stage.tsx) right where the engine is made — cost if wrong: none.
- Ruling: panels live in draw/panels.rs (plan: draw/session.rs) and reuse panel.rs helpers made pub(crate) — cost if wrong: none.
- Task 8: Ruling: drawing tests look at the yard from straight above (draw_common::open_points runs view.top): in the slanting default view the yard's 3 m trunk stands in front of some ground places, and clicks there rightly snap to the trunk — cost if wrong: slanting views are covered only by the snapping tests that set their own pitch.
- Task 9: Ruling: "To the ground" moves the corners that have points under them and names the ones that keep their height (plan: refused for those corners); when no chosen corner has points under it, nothing changes and the reason is given — cost if wrong: a partly grounded line the user did not expect (the message names the corners).
- Task 9: Ruling: the Z strip marks every corner up to 50 corners and only the ends beyond (sampled arcs and curves), and draws at most 1,000 points — cost if wrong: long curves show no inner dots.
- Task 10: Ruling: opening a project replaces the measurements as well (not part of the drawing's undo); the drawing itself can be undone — cost if wrong: measurements lost on opening a project by mistake (the browser keeps no copy of them once replaced).
- Task 10: Ruling: corners further than 1e9 m from zero are refused in project files — no surveyed place is that far — cost if wrong: a file with such numbers is refused.
- Final: Ruling: Undo after Open project restores the drawing but not the measurements (they are replaced) — stands; the open message could say so — cost if wrong: measurements lost to a mistaken open.
- Final: Ruling: objects bound to frames show always when no recording is open (the plan's data model) — cost if wrong: clutter when such a project is opened over a static scan.
- Final: Ruling: boxes have no drag handles, only fields — Annotation Task 7 edits boxes per frame and adds moving them — cost if wrong: a box in the wrong place is moved by numbers until then.
- Final: Ruling: the project file does not name or fingerprint its scans — Annotation Task 5 adds scan fingerprints with the painted classes — cost if wrong: a drawing opened over the wrong scan is not flagged until then.
- Final: Ruling: GeoJSON ring winding and no CRS member stand (the plan: the cloud's own system plus a note); DXF without a HEADER section stands (minimal R12 files are widely read) — cost if wrong: a strict reader refuses the file.

### Deferred minors (7)

- Final: minor (deferred): join reach is about 1.4 cm in perspective at any zoom (px_per_unit is per unit of depth); multiply by the distance to the ends.
- Final: minor (deferred): an inverted neck in an offset polygon is accepted, self_crossing misses collinear overlaps, and a vertical step in a line gets the wrong refusal reason.
- Final: minor (deferred): a cut across two polygons cuts only the first, without a message.
- Final: minor (deferred): autosave has no flush on pagehide, and all tabs share one localStorage key (last writer wins).
- Final: minor (deferred): unknown fields inside objects are dropped on loading, though the message says unknown data is kept.
- Final: minor (deferred): GeoJSON puts the object id at feature level, not in properties as the plan wrote.
- Final: minor (deferred): the draw topic sends every object's points twice and every step on each change; grows with the session.

## Annotation

### Rulings (32)

- Ruling: the guessed label is the most particular one whose size range holds the box (smallest range), then the nearest middle — list order would make every truck-sized bus a truck and every person a traffic sign — cost if wrong: a different guess for overlapping ranges (proposals are confirmed by hand anyway).
- Ruling: the proposer finds ground as the lowest point per 1 m cell, taking the lowest of the 5 x 5 cells round it when a cell's lowest is more than 0.6 m above that (a cell wholly under a roof) — cost if wrong: on slopes steeper than about 20% some ground stands as clusters.
- Task 1: Ruling: no label is picked by default, so plain drawing (civil work) stays unlabelled until a label is picked — cost if wrong: one click per geometry before labelling.
- Task 1: Ruling: changes to the label list are not steps of the drawing's undo (the list is settings-like); deleting a label in use is refused instead — cost if wrong: a renamed label cannot be undone with Ctrl+Z.
- Task 1: Ruling: 0-9 keys are ten listed commands (label.key_0..9), so they can be remapped like every key — cost if wrong: ten lines in the Keys panel.
- Task 2: Ruling: the Attributes panel sits as a tab with Measure and Draw (the selection and its form side by side with the drawing tools); Labels with Look — cost if wrong: one tab click.
- Task 2: Ruling: a number field shown for a mixed selection shows 0 with "(several)" in its label (a number box cannot be empty) — cost if wrong: someone reads 0 as a value; the label says several.
- Task 3: Ruling: the least number of links a rule asks for is not enforced while drawing; Validation (Task 4) reports it — a lane cannot hold two boundaries before both are drawn — cost if wrong: none.
- Task 4: Ruling: a height spike is a corner above (or below) both neighbours by more than the threshold — the plan's "off the line of its neighbours" alone flags a spike's neighbours too — cost if wrong: a one-sided step is not reported.
- Task 4: Ruling: a track gap is key frames more than 10 frames apart (plan: 2) — boxes are normally keyed every few frames and filled in between — cost if wrong: sparse keys go unreported until the threshold is lowered.
- Task 5: Ruling: a stroke takes every drawn point under it, also those behind (a top view takes a trunk with the ground); "Ground only" / "Above ground" sort them — cost if wrong: painting a facade from the side also takes what is behind it.
- Task 5: Ruling: painting is applied when the stroke ends, the path drawn while it runs — cost if wrong: no live colour while painting.
- Task 6: Ruling: the Photo panel sits with Look and Labels (right column); a recording does not bring it forward by itself — cost if wrong: one tab click to see the photo.
- Task 6: Ruling: "Inspect" is the existing point-reading tool (measure.point) given the key I and the mark, not a new tool — cost if wrong: none.
- Task 7: Ruling: boxes are moved per frame through their fields (centre fields arrive with Task 9's panel work) or by Follow; drag handles for boxes are left out — cost if wrong: moving a box by hand needs numbers.
- Task 8: Ruling: "points in view" is decided point by point (projected into the main view), not by octree part — a small cloud sits in one part — cost if wrong: none.
- Task 9: Ruling: class files number labels by their place in the label list (from 1, 0 = not painted) with classes.json giving the meaning, and are written only for scans that have painted points (unpainted frames' point counts are not known until loaded) — cost if wrong: zero-filled files for unpainted frames are not produced.
- Task 9: Ruling: LAS export writes painted classes as the classification (ground 2, vegetation 5, building 6, other labels 64 + their number) and keeps the cloud's own class where nothing is painted; PLY/PCD/text keep the own class and add a `label` field (PCD's own class field is then named `class`) — cost if wrong: a PCD reader expecting the old `label` meaning sees painted labels.
- Task 9: Ruling: KITTI has no bus, so Bus defaults to Misc; a pedestrian whose pose is Sitting writes Person_sitting; other labels are left out of KITTI unless the template names them — cost if wrong: one rename in the Files panel.
- Task 9: Ruling: nuScenes annotations go on every sample of a track's span (interpolated between keys); attributes come from fields and motion (moving above 0.5 m/s), visibility from `occluded`, num_lidar_pts from the loaded points of open frames (-1 where the frame was not open); labels without a nuScenes category are written as alidian.<id>; the tables are not checked with the nuScenes devkit and the message says so — cost if wrong: a devkit check may want field changes.
- Task 9: Ruling: the template's "Leave out" applies to every label export (KITTI, nuScenes, class files, painted LAS classes) — cost if wrong: none significant.
- Task 9: Ruling: KITTI label files are named after each frame's sweep file; the photo's true size comes from the photo view once a photo is shown, else twice the principal point (and the message says so) — cost if wrong: slightly off truncation and 2D boxes until a photo is shown.
- Task 9: Ruling: each export is one stored (uncompressed) zip written in Rust (crate::zip), checked with Python's zipfile and unzip — cost if wrong: larger downloads.
- After Task 9: Ruling: fields that hold a value (numbers, choices, text, colours) now show their label in a row beside them, across every panel (Look range, Draw box fields and offset, Attributes, label editor, validation rules, export scene); the tour showed the car's Occluded choice as a bare "None" — test every_value_widget_shows_its_label RED->GREEN, Rust 432/432, browser 62/62 — cost if wrong: panels a little taller.
- Final: Ruling: undoing an open is a whole-project restore and redo of the open is not offered; steps from before an open are gone — they would replay against another project's labels and points — cost if wrong: a person who opened a project by mistake gets it back with Ctrl+Z but loses redo of the open (open it again instead). Browser test draw.spec expectation updated from ["Delete", "Open project"] to ["Open project"].
- Final: Ruling: GroundGrid's ground is the 10th percentile of a cell (0.5 m, larger over big regions to hold 1M cells) and its eight neighbours, a 1.5 m square, where grounds_at takes a 1 m circle; single-place ground (snapping, Set to ground) keeps the circle — bulk callers needed one pass — cost if wrong: ground-aware painting and Follow judge ground over a slightly different patch.
- Final: Ruling: photos without calibration show a message, not the photo (reviewer declined) — the plan chose it — cost if wrong: a recording with photos but no calibration shows none.
- Final: Ruling: nuScenes tables use Alidian-made category and attribute tokens and stay labelled unverified (reviewer declined) — no devkit check was possible here — cost if wrong: merging into an existing nuScenes table set needs the dataset's own category tokens.
- Final: Ruling: proposal quality on real returns (a cluster whose middle cell is empty is dropped; PCA heading on L-shapes) stands for now (reviewer declined) — the spec leaves the algorithm to the builder and a model can replace it — cost if wrong: some objects are not proposed.
- Final: Ruling: drag handles for boxes stay out; the new Middle X/Y/Z fields move a box by number (reviewer declined) — cost if wrong: moving a box by hand needs typing.
- Final: Ruling: frame_go's positions indexing stands (reviewer declined) — the frame is clamped to the recording and positions exist only one a frame — cost if wrong: none found.
- Final: Ruling: saved custom keymaps may clash with the block's new keys; no size guard before parsing label lists and projects; Ctrl+D stacks a box copy on the original; KITTI's upright boxes under tilted poses; proposals and Follow taking ground from accumulated frames when several are shown; strokes taking points behind; no live colour while painting; a track gap of 10 frames; class numbering by list place — all stand (reviewer declined; behaviour from before this block, a format limit, or ruled earlier) — cost if wrong: small surprises in those corners.

### Deferred minors (15)

- Final: minor (deferred): Follow drops the selection when the frame changes before the box's key exists, so T twice needs a re-select.
- Final: minor (deferred): the Label colour mode re-uploads every loaded part on any labels-topic change; the plan's per-point label attribute in alidian-render was not built.
- Final: minor (deferred): validation runs three times per change (title, panel, topic) with an O(n^2) crossing test.
- Final: minor (deferred): class export after undoing the only stroke writes an all-zero file; list places past 255 are written as 0; las_code saturates.
- Final: minor (deferred): an object whose label is not in the list has no finding; labels_load accepts the same id with another geometry.
- Final: minor (deferred): taxonomy ids are not trimmed (" car" cannot be picked); a field default is not checked against its kind.
- Final: minor (deferred): a choice cannot be cleared back to none; a number field's least and most cannot be cleared.
- Final: minor (deferred): link rules can be edited only in the label list file.
- Final: minor (deferred): a Follow under way is not reset by closing the recording or opening a project.
- Final: minor (deferred): a camera that cannot be read shifts the camera indices of the photos.
- Final: minor (deferred): photo.size carries no camera index and can land on another camera after a switch.
- Final: minor (deferred): frame scans are keyed name#frame with no fingerprint (two recordings of one name share paint); frames with non-finite points make class files short.
- Final: minor (deferred): a track cannot be ended at a frame; Follow's dense keys are trimmed one Shift+Delete at a time.
- Final: minor (deferred): the Choices field has no visible label once filled; layouts saved before this block do not dock the new panels; template names from a project file are not cleaned of spaces.
- Final: minor (deferred): no test paints with parts unloaded across reopen, exceeds the 2M proposal cap with a time bound, or opens a project with an unknown attribute kind.

## Workflow

### Rulings (16)

- Task 1: Ruling: task_metrics takes counts (objects, edits, findings) rather than the plan's slices — the caller has the counts; same result — cost if wrong: none.
- Task 2: Ruling: a refusal is the command's error, as every refusal is; tools without one (a corner drag, a cut, the end of Follow) say it on the status line — cost if wrong: none.
- Task 2: Ruling: with tasks defined, objects of no task belong to the main file and can be changed only with no task open; "New drawing" clears only what may be changed here — cost if wrong: a Lead must close the task to tidy main-file objects.
- Task 2: Ruling: splitting replaces tasks nobody has worked in and is refused (naming them) once work has begun; "Task from the selected polygon" adds a task beside the others — cost if wrong: re-splitting a busy scene needs the work moved first.
- Task 2: Ruling: in a frames task, any change is refused while a frame outside it is shown; in an area task, an object's middle must stay inside the area and painting takes only points inside it — cost if wrong: a box straddling two areas belongs to the task holding its middle.
- Task 2: Ruling: the log has a line for every step (with or without tasks), each open, split and state change; it is never trimmed, and the work topic carries the newest 200 — cost if wrong: a very long project file.
- Task 3: Ruling: a main file takes its own id with its first tasks (made from this session's random id part and a count), so packages from another file are told apart even when both were made in one browser session — cost if wrong: none.
- Task 3: Ruling: tests give each person's session its own id seed, as each browser has — sessions with one seed are identical twins whose ids clash, which no real pair of browsers does — cost if wrong: none for users.
- Task 3: Ruling: the merge itself is one undo step for objects and points; the task record, comments and log it brings are not undone with it (the log is permanent) — cost if wrong: after undoing a merge the task's state still shows what came back.
- Task 3: Ruling: names and hats in a package's log are still taken on trust (no logins, by the owner's decision); a package cannot reach past its own task, and Lead lines are not taken from packages since the Lead works in the main file — cost if wrong: someone can still sign a line of their own task with any name.
- Task 3: Ruling: an area task's unpainted points cannot be checked against its area at merge (the main file holds no positions for unloaded points); a package may label unpainted points no task has touched anywhere on its scan — cost if wrong: a forged package can label free points outside its area, which the Lead sees and can undo (the merge is one step).
- Task 3: Ruling: log lines are not checked against the assignee or the sending time — names are trusted (no logins) and clocks across machines differ — cost if wrong: a line can carry any name or time.
- Task 4: Ruling: comments do not record a frame; Go to frames the object on a frame it is on (as validation does) or the place — cost if wrong: a place comment in a recording without poses opens on the frame shown.
- Task 5: Ruling: edits count every log line of a task (steps, state changes, comments), not only drawing steps — the log is the record of work on it — cost if wrong: edits run higher than the drawing steps alone.
- Final: fixed Important 4 (corrections to paint from before the split dropped silently) — the merge says how many such points were left as they are — covered by the merge notes; Ruling: the main file's paint from before a send stays the main file's — a package cannot tell a correction from a forgery without the points' places — cost if wrong: the Lead repaints those few points.
- Final: Ruling: hats and names stay trusted (owner's decision); a tracked box across frame-split tasks belongs to its first task; main-file work on a task while its package is out is replaced by the merge (the spec's per-task rule); measurements and clips made in a package are not merged; no review inside packages (review is the main file's) — reviewer declined these — cost if wrong: as described.

### Deferred minors (10)

- Final: minor (deferred): Follow can start on another task's box and write keys while running (restored and refused at the end).
- Final: minor (deferred): undo is refused for good after re-splitting a scene whose steps carry a deleted task.
- Final: minor (deferred): deleting a task while copies wait leaves a stuck conflict group; waiting copies vanish on reload; a later merge replaces waiting copies.
- Final: minor (deferred): undo after a merge with a task open says "main file's work" (right refusal, odd wording).
- Final: minor (deferred): reject rate is a count; no totals row in the Metrics panel; no counts in the task list; pins are not numbered; task.rename and task.delete have no buttons.
- Final: minor (deferred): the cut tool stops at the first crossed polygon even when it is read-only.
- Final: minor (deferred): settings.reset wipes the hat; a nameless author cannot delete their own comment.
- Final: minor (deferred): CSV cells starting with = + - @ could run as spreadsheet formulas.
- Final: minor (deferred): the overlay builds a refusal sentence per read-only object each draw; wall time drifts with the session clock; new panels are not shown for saved layouts.
- Final: minor (deferred): older_projects test uses a file written by the new code; no test of rework through packages.

## Processing

### Rulings (25)

- Task 2: Ruling: undoing a point change is kept by the worker (the last four changes) and offered from the Results panel, not Ctrl+Z — the values replaced live where the points live, and a reload of the page ends them — cost if wrong: a change made before a reload cannot be undone (open the original file again).
- Task 2: Ruling: class changes on a large (stored) cloud rewrite its parts in the kept index while it is open; whether the next visit sees them depends on the kept index's footer — cost if wrong: a large cloud's new classes may need exporting to be kept across visits.
- Task 3: Ruling: noise is at least twice the usual neighbour distance as well as past the spread — a surface's edge points are farther from their neighbours and are not noise — cost if wrong: a sparse noise point within twice the usual distance stays.
- Task 3: Ruling: hidden noise is not drawn but tools that read loaded points (painting, proposals, snapping) still see it — cost if wrong: a stroke can paint a hidden noise point.
- Task 4: Ruling: buildings grow from flat points up to three steps of 0.6 m, so a tree touching a roof may lose up to 1.8 m of crown to the building class — cost if wrong: a few tree points beside roofs are classed building.
- Task 5: Ruling: a registration is two jobs — the fixed cloud's worker samples it (Job::Sample, at most 200,000 points rounded to mm), then the moving cloud's worker fits onto that sample (Job::Register) — the plan's "two open clouds" each live in their own worker; the session chains them (spec section 5: the other cloud read subsampled) — cost if wrong: a 6 MB JSON hop per registration.
- Task 5: Ruling: trimmed point-to-plane ICP keeps the nearest 90% of pairs and drops pairs more than 3x the median off their plane (at least 1 mm); normals only where 8 neighbours are flat (thinnest spread under 8%); turns are weighed by how far they move points, and a direction held under 1/1000 of the strongest is refused ("every direction") — a noisy car park alone is refused, not fitted to noise — cost if wrong: weakly held scans (a road with low curbs) refused.
- Task 5: Ruling: overlap is checked twice: at the start (share of the moving sample within 10 voxels, at least 1 m, of the other) and once fitted (within 3 voxels or 3x RMS); under 10% is refused — ICP is a local fit, so clouds far apart are said to not overlap rather than snapped together — cost if wrong: the owner must place a cloud roughly before registering.
- Task 5: Ruling: a move rebuilds the index: in memory part by part (each part freed as read, about 2x memory at most); a cloud indexed in parts is rebuilt into its own unsealed storage file (scene-…-moved-N), leaving the file's kept index for the next visit; the worker's kept class changes are dropped (they name old parts) and Undo leaves those results — cost if wrong: a moved large cloud is not kept across visits.
- Task 5: Ruling: one analysis at a time per cloud is now enforced by the session ("busy"); moves, samples, registrations and undos are not run by hand through analysis.run — cost if wrong: none seen.
- Task 6: Ruling: control points are solved in the engine, not a worker (a few points, no cloud read); the result is an ordinary analysis result with a transform, so Apply goes through the same move as a registration — cost if wrong: none seen.
- Task 6: Ruling: scale is the least-squares one for the targets (typed coordinates are taken as exact), with "scale": false for a turn and shift only; points spread across their line less than 1e-6 of along it are a line and refused; a mark is paired once; pasted lines with 3 numbers wait for a mark (georef.pick), with 6 numbers carry both — cost if wrong: a survey's own adjustment would differ by its weighting.
- Task 6: Ruling: control points are kept in the project file ("georef"); marks are renumbered on opening, so each control point finds its mark again by place — cost if wrong: a mark moved after pairing loses its link (the pair keeps its coordinates).
- Task 7: Ruling: the page never parses an image: the cloud's worker gets the File, Rust reads its width and height from its first 256 KB (PNG IHDR, JPEG frame header) and refuses above 64 megapixels before the browser decodes it; the worker decodes with createImageBitmap and an OffscreenCanvas; Rust pairs image and world file by name (any world-file ending with the same stem) and reads the six numbers — TIFF (.tif/.tfw) is refused with a plain message, browsers cannot decode it — cost if wrong: owners must convert GeoTIFFs to PNG or JPEG.
- Task 7: Ruling: each point takes the nearest pixel (pixel middles at the world file's place, rounding half away from zero); points outside the image or under a clear pixel keep their colour; a cloud without colours is given them (black where the image does not reach); old colours are kept for undoing up to 8,000,000 changed points, else the result says they were not kept — cost if wrong: an undo of a huge colouring is not offered.
- Task 7: Ruling: an undo command (analysis.undo {result}) is added now rather than in Task 8, since colouring needs it; a result is undone once — cost if wrong: none.
- Task 7: Ruling: an image dropped or picked with the cloud picker is an orthophoto only together with a world file; alone it is refused as a cloud with a hint that names the world file; the Survey panel's orthophoto picker always means an orthophoto — found by the browser suite (a lone photo.png must still be refused with the list of kinds) — cost if wrong: none.
- Task 8: Ruling: the Survey panel shows a Block choice with only the built blocks (Processing now); each later block adds its option — no tool is shown before it works — cost if wrong: the six blocks are not all visible from the start.
- Task 8: Ruling: control points are typed in one field ("name, x, y, z" for the last mark) and pasted from a CSV or text file (controls-input), not pasted into a field: a text input drops line breaks — cost if wrong: a list on the clipboard must be saved as a file first.
- Task 8: Ruling: result numbers are never reused (a counter, not the list's length), since results can now be removed; running analyses show their progress (to the hundredth) in Results; CSV cells that start with = + - @ and are not numbers get a leading apostrophe — cost if wrong: none.
- Task 8: Ruling: Survey joins the left lower stack (after Frames) and Results the right upper stack (after Photo): the lower right stack had no room for a fifth tab at 1905 px (seen in the tour) — cost if wrong: layouts saved before this keep their old stacks (the deferred minor on saved layouts).
- Final: fixed Critical 3 (every class change held at once in the worker: about 36 bytes a point) — changes are kept by part (5 bytes each, room shrunk after), written part by part with no grouping copy, kept for undo only up to 8,000,000 changed points (said when not), and denoising or classifying a cloud over 60 million points is refused with its size — class_changes_are_kept_by_part, a_cloud_too_large_to_change_at_once_is_refused RED -> GREEN; Ruling: writing changes while the analysis runs (streaming) is left out — it needs mutable access to the cloud mid-run — cost if wrong: clouds over 60 million points must be clipped or split to classify.
- Final: fixed Important 3 (denoise and classify quadratic in density) — voxels sized from the tile's density to hold about k points; nearest selects the k nearest without sorting all; the lone test counts no further than two; flatness is judged on the 16 nearest within 1 m; building growth stops at the first flat neighbour — denoising_a_dense_patch_stays_quick (40,000 points in 10 x 10 m, debug build, under 20 s; minutes before) RED -> GREEN; Ruling: caching decoded upper parts and a Cancel button are left out — cost if wrong: very large stored clouds read upper parts again per tile, and a long analysis cannot be stopped short of closing the cloud.
- Final: fixed Important 7 (a cloud moved far lost precision: the session origin stayed, shift in f32) — when the moved cloud is the only one open, the view's origin goes with it and the camera fits it — a_cloud_moved_far_away_alone_moves_the_view_with_it RED -> GREEN; Ruling: with other clouds open the origin stays (they would move instead) — cost if wrong: a far move beside another cloud keeps half-metre steps until the other closes.
- Final: Ruling: the dense-denoise timing test's bound is 60 s (debug build): it took 11 s alone and 38 s while the browser suite ran; the search it guards took minutes before — cost if wrong: a slowdown under 5x would pass unseen.

### Deferred minors (12)

- Final: minor (deferred): M1 hidden noise can still be picked by the point tool.
- Final: minor (deferred): M2 Undo shown after the worker dropped the change (now mirrored to four, so mostly gone).
- Final: minor (deferred): M4 a 64-megapixel orthophoto costs about 256 MB at each of four stages (crop to the cloud first).
- Final: minor (deferred): M5 classify overwrites a vendor's classes other than 7 and 18.
- Final: minor (deferred): M6 editing control points does not trigger the project autosave.
- Final: minor (deferred): M7 a stored cloud skips unreadable parts silently in analyses.
- Final: minor (deferred): M8 check_move's scale range can refuse an exact mm-to-m georeference by a hair.
- Final: minor (deferred): M9 the same large file open twice: both workers append to one kept index.
- Final: minor (deferred): M10 the overlap share counts only the moving cloud; "move it roughly into place" names no tool.
- Final: minor (deferred): M11 the CSV formula guard misses a leading tab or carriage return; loaded control-point names are not trimmed.
- Final: minor (deferred): M12 a move on a memory cloud takes the index out before rebuilding (an error would leave no cloud).
- Final: minor (deferred): M13 ICP that runs all 50 rounds without settling still reports success.

## Terrain

### Rulings (16)

- Task 1: Ruling: the analysis topic names each grid (size, cell, lowest, highest, held) and never carries its cells; the cells stay in the engine and reach the page only as a saved ESRI ASCII file (and, in Task 3, as a mesh) — cost if wrong: none.
- Task 1: Ruling: results are kept in the project file (at most 200, grids at most 16 each, cells only for grids of 1,000,000 cells or fewer); their clouds are found again by name when a cloud of that name opens, and a large grid's job then runs again into the same result, one job at a time; a worker's kept change (Undo) does not outlive the visit — cost if wrong: two open clouds with one name share their results.
- Task 1: Ruling: closing a cloud now stops its running analyses ("its cloud was closed") and its results wait for a cloud of its name — before, a closed cloud's analysis stayed "running" for ever and its results could be taken over by the next cloud in the same slot — cost if wrong: none.
- Task 2: Ruling: a DTM cell is the mean height of its ground points carried to the cell's middle by the slope round it (from the neighbouring cells' means), not the lowest point the civil design names — the lowest point sits low by up to the slope times the cell (11 cm on a 10% slope at 1 m), which every volume would inherit; noise is already class 7 and left out — cost if wrong: a few low outliers left in the ground class pull a cell down by their share rather than wholly.
- Task 2: Ruling: gaps are filled ring by ring for floor(fill / cell) rings, each cell taking the inverse-distance mean of its known neighbours (diagonals weighed 1/√2); breaklines are burned before the fill so the fill bends to them; a DSM fills one-cell gaps only — cost if wrong: none seen.
- Task 2: Ruling: the DSM runs through analysis.run ({kind: "dsm"}); only the DTM has its own command (analysis.dtm), since it gathers the drawn breaklines — cost if wrong: none.
- Task 3: Ruling: the surface is one mesh at a time (the shown grid), at most 512 vertices a side (blocks of cells averaged), lit from the north-west in core, drawn by its own pass into the points' frame so the depth shading reaches it, pushed a hair back (polygon offset) so points on it stay in front; the legend is the Look panel's ramp with the lowest and highest heights — cost if wrong: one surface shown at a time.
- Task 3: Ruling: the Results tab drops its count ("Results"): at 1440 px the right stack's tabs wrap — cost if wrong: none.
- Task 4: Ruling: contours and breaklines are built in one commit (they share the lines module that makes labelled objects in one step); the contour source landed in Task 3's commit unused (staged with the src folder) and is wired here — cost if wrong: none.
- Task 4: Ruling: at most 5,000 contour lines and 500,000 points a run (the plan said 20,000 and 2,000,000): drawn objects are drawn again every frame, and two million vertices would stall the view — cost if wrong: a fine interval over a big DTM is refused with a wider-interval hint.
- Task 4: Ruling: Contour, Major contour (with an Elevation number in metres) and Breakline (dashed) join the label list when first made; contours are named by their height; "Draw a breakline" picks the Breakline label and the line tool — cost if wrong: none.
- Task 5: Ruling: a cell is on a breakline when the surface's direction on either side of it (west-east, south-north, and both diagonals) differs by more than the angle (20° by default); the band is thinned (Zhang-Suen) and followed from its ends; lines under three cells are left; at most 5,000 — the test asks for one straight, one-way line along a ridge, which a thinning-free trace fails (a hairpin) — cost if wrong: none seen.
- Task 6: Ruling: the Terrain block's DTM tool is greyed with "Needs ground points" while the cloud has no classes at all (a classed cloud without class 2 is refused by the DTM itself with the same advice); Contours and Breaklines offer the held grids, newest first, and say "Needs a DTM" until there is one — cost if wrong: none.
- Task 6: Ruling: a grid's line in its Results card is text plus a row of buttons (Show/Hide, Save grid), not one row: one row overflowed the card (seen in the tour) — cost if wrong: none.
- Final: fixed Important 2 (breakline tracing flooded on fine noisy DTMs, stopped silently at 5,000, held normals in f64) — the ground's direction is judged over about a metre (cells span = 1 m / cell) and stored as f32; a capped run says so and suggests a larger angle — a_fine_noisy_dtm_traces_no_breaklines (1,339 lines before) RED -> GREEN; Ruling: traced lines stop about two metres short of the grid's edges (the metre-wide judgement needs ground on each side) — cost if wrong: a ridge reaching the edge is traced a little short.
- Final: fixed Important 8 (lines made from grids had no bound across runs) — the drawing holds at most 10,000 such lines and 500,000 of their points; a run past that is refused, saying what it holds — lines_have_a_bound_across_runs RED -> GREEN; mutation (bound removed) caught; Ruling: keeping contours outside the draw topic is left out — cost if wrong: a drawing near the bound is slower to change.

### Deferred minors (9)

- Final: minor (deferred): undoing "Open project" reloads results from text (large grids re-made, Undo handles lost).
- Final: minor (deferred): saving keeps the oldest 200 results, not the newest.
- Final: minor (deferred): one unknown job kind in a saved project refuses the whole project.
- Final: minor (deferred): a failed result from a closed cloud keeps "a closed cloud" as its name.
- Final: minor (deferred): the decimated surface bridges holes narrower than a block above 512 cells a side.
- Final: minor (deferred): gap filling grows the DTM up to the fill distance past the ground's outer edge (now the ground's extent bounds it).
- Final: minor (deferred): the contours message reports the requested major interval when minor x 5 was used.
- Final: minor (deferred): Grid::check accepts infinite cells and overflowing extents (the panel cannot reach the level-count wrap).
- Final: minor (deferred): "Draw a breakline" leaves snap-to-ground off.

## Engineering

### Rulings (8)

- Task 1: Ruling: a chart is one line (with breaks where the ground is unknown) and dots, not general series: the plot widget gained dots and breaks only; profiles read the grid between cell middles (bilinear, exact for a plane; the nearest cell next to a hole); the cloud's points near the line come from its worker as dots, only beside a segment (not past its ends), at most 5,000 by a fixed-seed reservoir — cost if wrong: more kinds of chart need the widget extended.
- Task 1: Ruling: results made in the engine (profiles, sections, volumes) go through one path (engine_result) and keep the grid's cloud, so they are saved and relinked like a worker's — cost if wrong: none.
- Task 2: Ruling: sections are kept as one result with a chart each (at most 200); the Results card draws the first three and says how many more are in its CSV (the plan said fifty shown: fifty charts in one card would bury the panel) — cost if wrong: a reader opens the CSV for the rest.
- Task 3: Ruling: a volume counts a cell when its middle lies in the polygon (ray crossing), unknown cells (either surface) are reported as unknown area, never as zero; a stockpile's base is the least-squares plane through the grid's heights sampled every half cell along the polygon's edge — cost if wrong: piles whose foot is uneven are measured from an averaged base.
- Task 3: Ruling: Tasks 1-3 are committed together (they share the engineering module and the chart model); the full browser suite ran on Task 1 (75 passed); Tasks 2-3 add engine commands only, covered by Rust tests and the block's journey — cost if wrong: none.
- Task 4: Ruling: cut/fill keeps the first surface's cells and samples the second between its cell middles (unknown where either is); slope and aspect come from central differences (one-sided at edges and holes), aspect is the downhill way clockwise from north and unknown on flat ground — cost if wrong: none.
- Task 5: Ruling: sinks are filled by a priority flood from the edge and from cells beside holes, raising flats by 0.01 mm a cell so water crosses them; each cell flows to its steepest lower neighbour (D8); streams start where enough water gathers and no stream flows in, and stop where they meet one already traced; drainage reports its outlets (where water leaves); floods count cells below the level, everywhere or by an 8-way fill from the last Point mark — cost if wrong: D8 streams follow grid directions in steps of 45°.
- Final: Ruling: the reviewer's Task 5 notes stand — cells beside holes are outlets, and the flood spreads 8 ways (through one-cell diagonal walls), the conservative extent — cost if wrong: a flood from a mark crosses a thin diagonal wall (deferred minor below).

### Deferred minors (11)

- Final: minor (deferred): the cut/fill message does not give the unknown area (its table gives unknown cells, not m²); stockpile rows use cut/fill words.
- Final: minor (deferred): sections on a line with no length say "No section crosses the grid's known cells."
- Final: minor (deferred): the profile's "Points within (m)" setting is the whole band's width (1 m keeps points within 0.5 m).
- Final: minor (deferred): Flood "From the last Point mark" says it needs a mark only when pressed.
- Final: minor (deferred): a profile's dots are dropped without a word when the cloud is busy or its worker fails.
- Final: minor (deferred): analysis.run accepts the engine-only jobs and returns failed results for them.
- Final: minor (deferred): the Engineering block needs an open cloud, though its tools need only a kept grid.
- Final: minor (deferred): drainage loses its Flow grid when its stream lines are refused; the refusal advises a wider interval, not a larger threshold; the 5,000-stream cap is not said.
- Final: minor (deferred): the flood from a mark spreads 8 ways, through one-cell diagonal walls.
- Final: minor (deferred): a profile's dots include every class (noise stretches the chart).
- Final: minor (deferred): volume() tests every cell against every edge and stockpile edges are sampled up to 100,000 times a side, on the page thread.

## Inspection

### Rulings (13)

- Ruling: deviations are not stored on points (the plan's first draft had a seventh node section): the engine colours each point from its position against the reference as its part goes to the GPU, as painted labels are coloured, and the worker measures every point once for the figures — why: a reference is small and positions are already there, so a reload, an undo or a move can never leave stale values, and no node format or undo path changes — cost if wrong: colouring costs one distance a point at upload (a level, plane or bilinear grid sample).
- Ruling: another cloud's surface is its DTM or DSM (made in Terrain) chosen as the grid reference, and deviation from a grid is vertical — why: one path for every surface, and vertical difference is how surfaces are compared in earthworks and slabs; a wall is measured against a plane, which is square to it — cost if wrong: deviation from another cloud's wall or soffit needs a plane, not that cloud.
- Task 1: Ruling: a deviation result is shown in colour as soon as it comes back (the colour mode switches to Deviation); figures leave noise (classes 7 and 18) out and say how many; a fitted wall's normal points east or north, a floor's up — why: the user asked to see the deviation; noise would skew the spread — cost if wrong: one click back to the mode they had.
- Task 2: Ruling: change per cell is Engineering's Cut/fill (now minus then), offered again in the Inspection block; change at marks reads both grids by bilinear sampling, settlement is a fall (negative change) — cost if wrong: none. Mutations caught: smallest settlement, smallest heave, off taken as zero, sign flipped.
- Task 3: Ruling: a slice's middle is its points' mean in plan (a column scanned from one side keeps the same bias up its height, so its lean still reads right); the lean is the least-squares line of the slice middles against height; at least 50 points over at least 0.5 m — cost if wrong: a column seen from one side only on part of its height reads a false lean. Mutations caught: box turned the wrong way, axes swapped, one slice, no box.
- Task 4: Ruling: the floor is kept as deviations from its fitted plane in 5 cm cells (coarser past 8 million cells) and each reading is the plane's height there plus the deviation — why: cell means of heights on a slope jitter with where points fall in a cell (a 1 in 200 plane read FF 835, not 999+) — cost if wrong: waves shorter than 10 cm are smoothed.
- Task 4: Ruling: sample lines run east-west and north-south, 3 m apart from half a gap inside the polygon's box, readings every foot, a run broken where the floor is not; lines combine as E1155 pools readings, F = root(sum r / sum(r / F^2)) (its worked example: 100 readings at 24.5 and 80 at 40 give 28.8), checked against the standard's example; the plan's first draft (and my first code) used a harmonic mean — cost if wrong: F-numbers off where lines differ; floors over 2 km a side are refused; F past 999 shows "999+".
- Task 5: Ruling: clearance leaves out noise and ASPRS wire, tower and connector classes (13-16), measures in 3D from the line, bins every metre along it (coarser past 2 km), and finds segments by plan cells their reach covers (at most 2 million places); nothing within reach is said, not an error; with a DTM it also gives the line's height above the ground along it — cost if wrong: a wire not classed as wire reads as its own nearest point.
- Task 5: Ruling: encroachment measures height over a DTM when given, else over the lowest point in each 2 m cell of the zone; points above the height are gathered in half-metre voxels joined 26 ways, clusters of 5 points or more become axis-aligned boxes (at most 500 a run, 5,000 in the drawing) labelled Encroachment with their height; zones up to 5 km a side, 2 million voxels — cost if wrong: on steep ground without a DTM a 2 m cell's lowest point understates the ground uphill.
- Task 6: Ruling: cross-fall is given for each side of the line (the fall outward, in percent; negative rises outward), not one fitted line — why: a crowned road fits a level line, which says nothing; ruts are the deepest gap under a 1.8 m straightedge resting on each window's upper hull, each side separately — cost if wrong: a rut astride the line is split between the sides.
- Task 6: Ruling: roughness is the RMS change of slope between 0.25 m steps along the line, in mm a metre, named so, not IRI — why: IRI's quarter-car simulation cannot be checked here against a known reference, and a wrong IRI would mislead; the road's height along the line is kept as a chart (and CSV) for IRI elsewhere — cost if wrong: engineers wanting IRI compute it from the profile.
- Task 6: Ruling: overbreak finds each point's square foot on the tunnel axis (points past its ends left out), keeps points within half the slab of a station and within two radii of the axis, takes the most over and under from single points and the areas from the mean distance in 5° bins round the axis (bins with no points left out, as unknown) — cost if wrong: a scan with gaps in its ring understates the areas, never the extremes.
- Task 7: Ruling: the Inspection tools share the Survey panel's surface choice (heights only) and second surface: Change takes the chosen surface as now and the second as then; Clearance and Encroachment take the chosen surface as the ground when there is one; a deviation from a grid refuses grids that are not heights. Suites: cargo test -> 628 passed; playwright -> 77 passed (inspection.spec.ts included); tour 17-inspection viewed.

### Deferred minors (10)

- Final: minor (deferred): the Deviation mode with its surface gone shows all points unknown without saying the surface is not held.
- Final: minor (deferred): Change names its surfaces "result N", not by grid label.
- Final: minor (deferred): Overbreak's extremes come from single points (one stray sets them); points beyond two radii are dropped unsaid; empty 5° bins give no coverage figure.
- Final: minor (deferred): segment_places registers each segment's whole box, refusing long diagonal lines at small reaches.
- Final: minor (deferred): a typed plane only by command, not in the panel; clearance to a surface is not offered.
- Final: minor (deferred): E1155 details: spread divides by n, runs of 3 readings count (the standard asks 11 ft), floors over about 20,000 m2 coarsen cells unsaid.
- Final: minor (deferred): the deviation card prints a 0.1 mm tolerance as 0.000 and says "grey within" though colours tint.
- Final: minor (deferred): float-stepped loops in Flatness's lines (now counted by index) — resolved in passing.
- Final: minor (deferred): memory ceilings bounded but large (2 million voxels, 128 MB of flatness sums, running keeps the job with its grid).
- Final: minor (deferred): tests do not cover a bent tunnel axis or the unknown colour in the session.

## Extraction

### Rulings (9)

- Task 1: Ruling: standing points join when they fall in neighbouring half-metre voxels (26 ways), so things scanned sparser than about half a metre may split (the test's first crown, rings 0.52 m apart, split in two; it now has a point every quarter metre, as scans do) — cost if wrong: a sparse far tree counted twice.
- Task 1: Ruling: a thing's width is its larger side in plan (axis-aligned); thirds are by height above the ground over whole voxels; the rules run tree first (a tall tree with a high crown has a sign's thirds), then sign, then pole, else Object — cost if wrong: a diagonal sign reads up to 1.4 times wide; a bush wider than 1.5 m and 2 m tall is a tree.
- Task 2: Ruling: a curb cell steps between 5 and 35 cm (by default) across two cells east-west or north-south, with ground beyond it on each side changing by less than a third of the step over two cells (a ramp's sides slope as its middle does); traced with Terrain's tracer (now shared), lines under 1 m left out; a curb works from a surface of heights the user makes fine enough (10 cm cells for kerbs) — cost if wrong: a kerb on a 1 m DTM is missed; a 40 cm retaining edge is not a curb. Mutations caught: no level check, no upper bound.
- Task 3: Ruling: a wire candidate is a standing cluster whose voxels, set apart from any column three voxels tall (a pole or tower), spread along it in plan at least 20 times across it (across floored at 5 cm) over at least 10 m; its points are parted where they lie more than 25 cm apart across, each part fitted in its vertical plane by a parabola then a catenary (Gauss-Newton, steps halved when the fit worsens); its ends are carried to the middles of the pole bodies (points a metre or more below it, within a metre of its line) next to them; sag is the most the curve hangs below the chord between its ends — cost if wrong: two wires closer than 25 cm are fitted as one; a wire with no pole ends at its last point.
- Task 4: Ruling: regions grow over the 0.3 m neighbourhood (not just the next voxel: points on an exact lattice leave whole rows of 10 cm voxels empty, which split planes into strips), from the flattest seeds, taking middles within 10° and 5 cm of the seed's plane; then each plane takes the untaken middles beside it that lie on it, whatever their normals (edges, where normals mix, else stop 0.3 m short); outlines are convex hulls on the plane (an L-shaped roof is outlined as its hull) — cost if wrong: a concave roof or a wall with an opening is drawn as its convex outline.
- Task 4: Ruling: OBJ is saved as DXF is, through a page action (save-obj) reading drawing_obj() from the engine, not a command; each drawn polygon is one face named by its object, in the drawing's coordinates to the millimetre — cost if wrong: a viewer far from the origin may show UTM coordinates with less precision.
- Task 5: Ruling: the Survey panel's blocks now wrap in rows of three (six blocks ran off the panel, as the 18-extraction tour shot showed); the Extraction tools take the ground from the DTM Inspection uses (survey_dtm) and curbs from it too; Save OBJ sits in the Planes tool. Suites: cargo test -> 650 passed; playwright -> 78 passed (extraction.spec.ts included); tour 18-extraction viewed.
- Final: Ruling: a sign whose panel reaches into a tree's crown is parted from the tree but named Object, not Sign: the crown's edge over it goes with it (no parting tried — walks from each footing, cuts at the contact, shaft tops — kept the crown off it), so the honest name is Object, said in the message — cost if wrong: such signs are listed as objects to check.
- Final: Ruling: unclassified ground can still read as a floor or roof: planes leave out only classified ground (class 2) — cost if wrong: run Classify before Planes on a raw scan.

### Deferred minors (7)

- Final: minor (deferred): with "above" over a third of a thing's height its lower third is empty and a cabinet may read as a sign.
- Final: minor (deferred): the 2,000,000-point wire gathering cap is said but the points past it are not read.
- Final: minor (deferred): planes past 500 are the first found by seed, not the largest.
- Final: minor (deferred): OBJ exports every drawn polygon (the zone too) with arbitrary winding; drawing_obj carries DXF's doc comment.
- Final: minor (deferred): the default label list's pole has no Height and Width fields, so they show under "Kept from an earlier form".
- Final: minor (deferred): curb lines bypass Terrain's 500,000-point budget for grid-made lines; a kerb with less than 0.3 m beyond its step is not traced.
- Final: minor (deferred): tests are noise-free, and do not cover Focus 5 (UTM) for curbs or planes.

## Tracking

### Rulings (18)

- Task 1: Ruling: a design cell is reached when any point of the scan in it lies within the tolerance of the surface (sampled at the point); the share is over the design's known cells whose middles lie in the zone; the scan's mean height over the design is given per zone; any height grid may be the design (a design DTM, or an earlier scan's DSM) — cost if wrong: one stray point at the right height marks a cell reached. Mutations caught: the tolerance ignored, no cells read as 0%.
- Task 2: Ruling: occupancy voxels are half the tolerance and a point is unchanged when the other scan fills a voxel within one of its own; a place counts as covered when the other scan has a point within about its spacing in plan (20 cm, or four voxels when larger) at any height — the plan's 2 m first draft called the strip beyond the other scan's edge removed (the test's substring check hid it: "3200 points removed" contains "0 points removed"; fixed to ", 0 points removed") — cost if wrong: a scan sparser than 20 cm reads gaps between its points as not covered.
- Task 2: Ruling: change is shown, not written into the clouds: the engine holds both occupancies with the result (not in the project file) and colours points from them as parts are drawn (a Change colour mode); the spec's "classes for added, removed and unchanged" are these colour classes and the counts; the chain refuses when either cloud closes, and closing or moving a cloud drops the held colours — cost if wrong: LAS export carries no change classes.
- Task 3: Ruling: the page hands over the date (its own clock) and the picture; Rust takes the picture only when it is `data:image/png;base64,` followed by base64 characters alone, else leaves it out; tables are capped at 500 rows and charts at 20 per result, each saying so — cost if wrong: a very long table is cut in print.
- Task 4: Ruling: the cloud worked on is the later scan; the earlier is chosen among the other open clouds (first by default, `survey.earlier`); the design surface is the chosen height grid (else the newest); tolerances clamp to 0.5 cm–5 m (progress) and 1 cm–10 m (change) — cost if wrong: a user who means the worked cloud as the earlier scan must switch clouds.
- Final: Ruling: the occupancy cap stays at 2,000,000 voxels (the plan said 4 million) — each of the two held detections keeps two occupancies and they travel as base64, on an 8 GB laptop — cost if wrong: default-tolerance runs on flat sites over about 5,000 m² are refused (the message says to use a larger tolerance or clip).
- Final: Ruling: the tolerance-below-noise check is a sentence when most points changed in both scans, not a spacing estimate that scales the reach — cost if wrong: a site truly changed almost everywhere also gets the hint (it says "may").
- Final: Ruling: the two newest change detections keep their occupancies; older ones say their colours were let go — cost if wrong: seeing an older one in colour needs it detected again.
- Final: Ruling: a scan's column 25 cm off the other scan's edge may count as covered (the reach is four voxels by index, up to 25 cm by rounding) — cost if wrong: one column of false change along a scan's edge.
- Final: Ruling: declined "each point's distance" (spec) — the plan's occupancy classes and colours stand (Task 2 ruling) — cost if wrong: no per-point distance export.
- Final: Ruling: declined one stray point marks a cell reached — stands (Task 1 ruling) — cost if wrong: a lone point inflates a zone's share.
- Final: Ruling: declined a partly scanned zone counts its unscanned cells as not reached — stands: the share is of the design reached; a zone with no scan at all now reads "not known" — cost if wrong: a half-scanned zone reads half built.
- Final: Ruling: declined the cover reach of about 20 cm instead of the plan's 2 m — stands (Task 2 ruling) — cost if wrong: scans sparser than 20 cm read gaps as not covered.
- Final: Ruling: declined the report's single view and object count — stands: the plan says the view's picture — cost if wrong: no per-result pictures in print.
- Final: Ruling: declined Follow::Register's slot reuse (older code, same flaw as I3) — left for its own block; stamps now make it a small fix — cost if wrong: a registration could apply to a file opened into a closed cloud's slot mid-run.
- Final: Ruling: declined StoreCloud::each skipping unreadable parts silently (older code) — stands — cost if wrong: an analysis over a damaged file misses parts without a word.
- Final: Ruling: declined boxes from earlier runs staying in the drawing with a "Height above ground" attribute — Extraction's pattern stands — cost if wrong: repeated runs stack boxes until the user removes them.
- Final: Ruling: declined commit 6110228 (the Extraction fix pass) — already reviewed in Extraction.

### Deferred minors (5)

- Final: minor (deferred): change detection does not refuse a recording's frame (no test harness for recordings yet).
- Final: minor (deferred): a scan moved mid-chain is named "the earlier scan" or "the later scan" in the failed result (a stamp cannot tell a move from a new file in the slot).
- Final: minor (deferred): the panel's "the two newest changes" repeats MOST_HELD by hand.
- Final: minor (deferred): no test for the 2,000,000-voxel refusal, nor for the report's 500-row and 20-chart caps.
- Final: minor (deferred): clippy style lints in track.rs (chunks_exact, then-closures) and track_fixes.rs (field assignment after Default).

## MCP (2026-12-17)

From the MCP block's ledger (`.superpowers/sdd/2026-12-17-alidian-mcp/progress.md`), plan `docs/superpowers/plans/2026-12-17-alidian-mcp.md`.

### Rulings (63)

- Plan: Ruling: the spec's `scene.forget_index` command becomes the `fresh` option of `alidian_open` — a kept index is named from the file's name, size and date inside its reader, which exists only while the file is being opened — cost if wrong: a user (not an agent) has no single-cloud "forget", only Settings' "clear kept files".
- Plan: Ruling: `seg.paint` takes `classes` (LAS class numbers) in place of the spec's `ground_only` — more general, and ground only is `classes: [2]`; the brush's ground choice needs loaded neighbours — cost if wrong: unclassified clouds cannot paint "ground only" by command.
- Plan: Ruling: the MCP protocol is written in the crate, no SDK (in the spec since approval) — cost if wrong: a client needing a protocol corner we skipped; guarded by T19's three real clients.
- Task 1: Ruling: the panel test found survey.earlier handled and sent by the Survey panel but missing from the command list — added it to the list (Survey group, not listed in the palette) — cost if wrong: one more entry in the Keys panel.
- Task 2: Ruling: a box's yaw in draw.add is in degrees (as in draw.update), stored in radians — agents get one unit for headings everywhere — cost if wrong: none for the page, which never sends draw.add.
- Task 3: Ruling: Look only allows commands whose effect is View (camera, colours, panels, picking a tool up) besides reading — the spec lists "read topics, queries, pictures, list files", and an agent that may take pictures needs to move the view — cost if wrong: a look-only agent can change what the user sees on screen, never the project.
- Task 3: Ruling: clicks and drags need Work at least; keys at Look only run only View commands with no tool in hand — a click's effect depends on the tool in hand, which the engine cannot know before the click — cost if wrong: a look-only agent cannot turn the view by dragging (it uses view commands instead).
- Task 3: Ruling: agents never run agents.* commands (allow, level, stop, resume, clear) nor palette.run, whatever their level — otherwise an agent could raise its own level, or run any command past the level through the command list — cost if wrong: none for agents' work.
- Task 3: Ruling: tests were written before the module but first run after it; their teeth were then proven by breaking the level, argument and Stop checks on purpose (5 of 11 failed) and restoring — cost if wrong: none found.
- Task 4: Ruling: commands that change only the user's own setup (keys.*, agents.*, ramp.*, who.set, settings.reset) are not logged, though their effect is Edit or Destroy — the log is of the project, which these do not change — cost if wrong: a deliverable does not show who switched agents on.
- Task 4: Ruling: brush strokes, edit-tool drags and clip-gizmo drags are not logged (commands, measurements, drawings and analysis results are) — the plan names these four; strokes come in as seg.paint (T6) when given as a command — cost if wrong: hand painting is missing from How this was made.
- Task 5: Ruling: a query's place is given inline (min, max or polygon, and z) on region and sample rather than as a nested object — one shape to learn, and serde's flatten inside a tagged enum is avoided — cost if wrong: none.
- Task 5 (overturned by the final review, I12: misspelt names are now refused): Ruling: unknown names inside a query's "ask" are ignored, as serde does by default (the top level of query.ask is checked strictly) — cost if wrong: a misspelt optional ("radus") quietly takes its default.
- Task 5: Ruling: query.ask has the effect View, so Look only may ask — a query changes nothing — cost if wrong: none.
- Task 7: Ruling: results are named in recipes as "$last:Title" (the newest result of that title made in the run), and values as "$value:name" given to recipe.run — a bare "$last" would point at the wrong grid after a step that makes a result of its own (slope after DTM) — cost if wrong: none.
- Task 7: Ruling: the built-in "Volumes against a level" takes its level as a value at the start ({"level": 100}); "Inspection report" works on the selected outline (flatness, then deviation from the fitted plane) — the plan named them without saying where their inputs come from — cost if wrong: an agent must select outlines before running those two; the recipe's note says so.
- Task 7: Ruling: a recipe's steps start on the next frame after recipe.run, not inside it — so each step is logged as the outermost command, by the recipe's starter — cost if wrong: none (one frame).
- Task 7: Ruling: recording drops every step's "scene" argument (the runner gives the working cloud to commands that take one) — cost if wrong: a recorded registration between two named clouds replays onto the working cloud.
- Task 8: Ruling: opening a project or a label list needs Full control (they replace what is there); clouds, orthophotos, control points, folders and task packages need Work — cost if wrong: a Work agent cannot open a .alidian file the user handed it.
- Task 8: Ruling: saving needs only Look, except a task's package (sending a task changes it: Work) — saving reads the project out, it changes nothing in it — cost if wrong: a look-only agent can write files into the allowed folders.
- Task 8: Ruling: marks are placed at a line's or outline's mean corner, a box's middle, a measurement's own anchor, a box or slab clip's middle; height-range clips get no mark — cost if wrong: a mark on a long bent line can sit off the line.
- Task 9: Ruling: the Agents panel docks in the lower right stack (clip, history, validation, review, agents) — the two stacks named in the plan's place are pinned by the dock browser tests — cost if wrong: one tab further from the files.
- Task 10: Ruling: getrandom (MIT/Apache, =0.4.3) added for the secret; direct dependencies pinned to exact versions at least two weeks old, the ones they pull in left to Cargo — cost if wrong: a newer transitive crate.
- Task 10: Ruling: Config::load also takes the folders given on the command line (load(home, extra)), and keeps warnings to say at start — cost if wrong: none.
- Task 11: Ruling: tokio-tungstenite =0.29.0, the line axum 0.8.9 uses, not 0.30 — one copy of the WebSocket stack, and the same message types on both sides — cost if wrong: none.
- Task 11: Ruling: a second tab is told it is busy and let go rather than held in a queue; it connects when it next tries (the page retries every 2 s) — simpler, and the same for the user — cost if wrong: up to 2 s before the second tab takes over.
- Task 11: Ruling: bytes the tab sends back (exports, pictures) are written to a file in the program's folder (.incoming) and the reply names it; a peer is given the path, on the same computer — no export is held in memory whole — cost if wrong: a peer started with another --home still reads the hub's file by its full path.
- Task 11: Ruling: the link refuses a Host other than 127.0.0.1:port or localhost:port (a site using DNS rebinding cannot pass the Origin check anyway) — cost if wrong: none.
- Task 12: Ruling: an unknown tool name is refused by the tools (as an error result listing the tools), not by the protocol layer with -32602 — so the agent reads the list of tools in the answer — cost if wrong: a strict client expecting -32602 sees an error result instead.
- Task 13: Ruling: a save path that does not exist and has no extension is a folder (the file goes inside it under Alidian's name) — Alidian's files all have an extension, and agents name output folders this way — cost if wrong: an agent wanting a file with no extension gets a folder.
- Task 13: Ruling: the recipe actions are list, show, run, record, keep (stop and keep), discard (stop, keep nothing), cancel (the running recipe), save, delete — the plan's single "record/stop" pair is split so stopping and cancelling cannot be confused — cost if wrong: none.
- Task 13: Ruling: a recipe over files saves the kinds measurements, drawing[:format], grids (every held grid of the file's results), project, report, picture, labels, metrics, cloud[:format] into out/<file stem>/ — cost if wrong: a kind not in the list is refused by Alidian's save.
- Task 15: Ruling: Claude Code is registered at user scope (claude mcp add --scope user), so Alidian is there in every folder the user starts Claude in — cost if wrong: an entry the user may have wanted per project.
- Task 15: Ruling: Gemini CLI is written only when gemini is on the PATH (~/.gemini also holds Antigravity's own files); Cursor and VS Code only when their folders exist; Codex when ~/.codex exists or codex is on the PATH — cost if wrong: an agent installed somewhere unusual is skipped and said to be not found.
- Task 15: Ruling: with --http the program keeps running after stdin ends (a tunnel's server is often started with no terminal) — cost if wrong: none.
- Task 16: Ruling: the carrier was written before the journey test — teeth proven by running the journey with the carrier not started (failed: no tab connected), then started (passed) — cost if wrong: none.
- Task 16: Ruling: `fresh` is handled in import.worker.ts (the kept index file is removed from site storage before reading), not in importer.rs — the worker already owns those storage files (sweep, keepNewest) — cost if wrong: none.
- Task 16: Ruling: alidian_status always answers; when the tab refuses (agents switched off a moment ago) it says {connected: true, ready: false, how} instead of an error — found by the journey (the carrier closes the socket within a second) — cost if wrong: an agent reading only `connected` may try once more and be told why.
- Task 16: Ruling: paths are made canonical without Windows' \?\ prefix, and place() resolves through the nearest folder that exists (true case, links followed) — found running the Windows program (doctor printed \?\C:\...) — cost if wrong: none.
- Task 16: Ruling: alidian-mcp sends each opened file's modified time and the carrier keeps it on the File, so a large cloud's kept index is reused across agent opens (before, every agent open had "now" as its time and built the index again) — the page half is tested in Task 17's fresh-open test — cost if wrong: a rebuilt index each open.
- Task 16: Ruling: the built programs stay untracked in apps/web/public/downloads until Task 18 commits the final builds (each build is ~2 MB of history) — the journey reads them from there or ALIDIAN_MCP_EXE — cost if wrong: a fresh clone must build them before the journey runs.
- Task 17: Ruling: the marks test reads edge coordinates after nav.topdown + view.fit — view.top alone is not orthographic and ticks are only given straight down without perspective (as the core test ticks_only_from_above does) — cost if wrong: none.
- Task 17: Ruling: no pairing between the tab and alidian-mcp (security review: another OS account on a shared computer could take port 47130 first and drive the tab at the allowed level, and a later alidian-mcp would hand it the secret as a peer) — a pairing step is a login, which the owner ruled out; on a one-person computer any program that can take the port already runs as the user; docs/mcp.md says so with what to do — cost if wrong: on shared multi-account computers, another account can drive the tab while Allow agents is on.
- Task 18: Ruling: the empty page gets a "Let an AI agent work here" button (allows agents, shows the Agents panel) and the dock shows whenever agents are allowed — found by the downloads test: with no cloud open every panel was hidden, so a new user could not reach Allow agents or the downloads at all — cost if wrong: one more button on the empty page.
- Task 18: Ruling: downloads are a page action "download" limited to /downloads/<name> paths (as "notices" is), not a new widget kind — cost if wrong: none.
- Task 18: Ruling: the dirs crate is removed (it brings option-ext, MPL-2.0, against "crates only as permissive dependencies"); the home and settings folders come from USERPROFILE/HOME, APPDATA, Application Support, XDG_CONFIG_HOME or ~/.config — test the_home_and_settings_folders_come_from_the_usual_places RED→GREEN — cost if wrong: a Windows account without USERPROFILE (none in practice) falls back to HOME.
- Task 18: Ruling: both builds pass --remap-path-prefix ($HOME as ~, the project as .) and fail when a path of this computer is left in their output — found checking the downloads: they, and the engine served since before this block, held /home/<wsl user>/.cargo/... paths — earlier deployments on Vercel still hold that path — cost if wrong: none.
- Task 18: Ruling: the page tries to reach alidian-mcp again after 2 s, then 4, 8, up to 15 s while none runs (before: every 2 s, each a console error) — cost if wrong: up to 15 s before a just-started alidian-mcp is reached.
- Task 19: Ruling: the real-agent check sets the tab to Look only and asks for version and level, since alidian-mcp's own version equals the tab's (0.1.0) — cost if wrong: none.
- Final: Ruling: Stop cannot interrupt an analysis already running in a worker (a busy worker takes no messages, and stopping it would lose the cloud); queued ones are dropped and the result of a running one can be undone — cost if wrong: an agent's running analysis still lands after Stop.
- Final: Ruling: restore takes projects up to 64 MB (the link's message size); a larger checkpoint is kept but refused on restore with the size said — cost if wrong: projects over 64 MB cannot be restored by an agent (the user can still open the checkpoint file as a project).
- Final: Ruling: declined "100 checkpoints with no byte budget" is a finding (on a nearly full disk, as this computer's, 100 large projects is gigabytes) — fixed in the pass: newest 100 within 1 GB, the newest always kept — the_store_keeps_checkpoints_within_a_size_budget_and_the_newest_always RED→GREEN — cost if wrong: older checkpoints of very large projects are dropped sooner.
- Final: Ruling: declined "no macOS build; Firefox and Safari reaching ws://127.0.0.1" stands — the spec names Windows and Linux builds and Chromium browsers — cost if wrong: Mac, Firefox and Safari users cannot use agents yet.
- Final: Ruling: declined "unsigned Windows binary (SmartScreen)" stands — code signing is outside the spec and costs a certificate — cost if wrong: a SmartScreen warning on first run.
- Final: Ruling: declined "the Linux build needs glibc 2.34 or newer" stands — current distributions have it — cost if wrong: Ubuntu 20.04 and older cannot run it.
- Final: Ruling: declined "ticks redraw a hidden tab at 10 fps while an alidian-mcp is connected, even idle" stands — the spec asks work to go on while hidden — cost if wrong: some CPU and battery while hidden with an agent connected.
- Final: Ruling: declined "alidian_files and checkpoint list answer after Stop" stands — local reads, nothing in the tab is touched — cost if wrong: a stopped agent can still list its files.
- Final: Ruling: declined "cloud export builds the whole file in memory" stands — the export design predates this block — cost if wrong: exporting a very large cloud for an agent can run out of memory, as it can for the user.
- Final: Ruling: declined "brush strokes not logged" stands (Task 4 ruling, the plan's four logged kinds) — cost if wrong: "How this was made" omits brush painting.
- Final: Ruling: declined "analysis.run accepts the query and inside job kinds directly" stands — harmless, same checks — cost if wrong: none found.
- Final: Ruling: declined "seg.paint outcome of up to 5M runs as JSON" stands — within the plan's cap — cost if wrong: a slow reply for the largest paints.
- Final: Ruling: declined "device names COM¹/LPT¹ and name: forms" stands — no harm found, differs by Windows version — cost if wrong: an odd file name on some Windows versions.
- Final: Ruling: declined "Chrome's Local Network Access prompt" stands — cannot be exercised headless — cost if wrong: Chrome may ask the user once to let the page reach the program.

### Deferred minors (22)

- .incoming files are not swept at start; files stay when a save fails after bytes arrived or the hub is killed.
- rename of a page-made file can replace a file that appeared since new_file chose its name (the text path uses create_new).
- alidian_recipe save path= and the picture read have no size limit (a recipe path naming a scan reads it whole).
- recipes have no size cap; one very large recipe can stop settings from being kept in localStorage.
- a second tab says the busy message every 2 s for ever (tries resets on open).
- a tab takeover is silent to agents; the next call lands on another project.
- two programs started at once on a first run each make a secret; the loser cannot peer.
- an allowed folder on a mapped network drive is unusable (canonical is UNC, which is refused).
- units.set, import.large_above, view.budget, layout.save are View; recipe.cancel and recipe.record_cancel are View, so a Look agent can discard the user's recording.
- Look can write files (Task 8 ruling) but docs/mcp.md says "Nothing changes".
- restore replaces the processing log; entries for point changes that stay are lost from "How this was made".
- georef.paste on an agent's open is logged under the user's name.
- the Agents panel has no port field, no Local Network Access note, no recipe "save as file", no web-agent line; "This tab listens" should say connects.
- install rewrites JSON configs with sorted keys; overwrites an unreadable Codex config (backup kept); the Claude check ignores a changed exe path.
- an HTTP client disconnecting does not cancel its tool call.
- two processes saving a checkpoint in one second can pick the same id; list parses every file whole.
- section rows `as usize + 1` wraps on wasm32 for lengths over 4.3e9 steps.
- a cancelled open never gets agent_done; its step shows "…".
- a file that changes size between listing and sending misaligns a multi-file open.
- two tabs connecting in the same instant can both win the page slot.
- progress can go down across a call's phases.
- agent.ts holds the .alidian rule and some user-facing sentences (against "no rule in agent.ts").

## MCP deferred minors fixed (2026-12-17)

All 22 deferred minors of the MCP block were fixed the same day, each with a
test that failed first (ledger `.superpowers/minors-2026-12-17/progress.md`).

| # | Minor | Fixed in |
|---|---|---|
| 1 | `.incoming` never swept | d7becb1 (swept at hub start, files older than an hour), ca57eed (a failed save leaves no bytes) |
| 2 | a page-made file could replace one that appeared | ca57eed (`move_new`: the name is taken first) |
| 3 | recipe file and picture read without a limit | ca57eed (1 MB, 256 MB, checked before reading) |
| 4 | recipes without a size cap | c62fedc (64 KB each, 1 MB together) |
| 5 | busy message every 2 s for ever | edff7a0 (said once, shown in the panel, retries back off) |
| 6 | a tab takeover is silent | aa15873, edff7a0 (the tab names its page load; the next call is refused once, saying so) |
| 7 | two first runs make two secrets | 951bb6a (the settings file is made whole in one step) |
| 8 | mapped network drive unusable | ca57eed (allowed folders are taken and shown by the name given) |
| 9 | setup commands and recording discard at Look | c62fedc (settings and recording are Work; the user's recording or run, Full) |
| 10 | guide said Look changes nothing | edff7a0 |
| 11 | restore dropped log entries of point changes that stay | edff7a0 |
| 12 | control points logged under the user's name | edff7a0 (`agent_run_as`) |
| 13 | Agents panel gaps | edff7a0 (Port field, "connects", local network note, web agents, Save as file) |
| 14 | install: sorted keys, unreadable Codex config, moved program | bf98e9f |
| 15 | HTTP client hanging up did not cancel | 187036a |
| 16 | checkpoint id clash; list read every file whole | 951bb6a (made new; a head line) |
| 17 | section row count could wrap on wasm32 | c62fedc |
| 18 | a cancelled open stayed at "…" | edff7a0 |
| 19 | a file changing size misaligned an open | d7becb1 |
| 20 | two tabs at once could both win | d7becb1 |
| 21 | progress could go down | d7becb1 |
| 22 | agent.ts held a rule and sentences | edff7a0 |

### Rulings made while fixing them

1. Look may still save files (always new names, never over one); the guide was corrected rather than the level narrowed — cost if wrong: a Look agent can add files to your folders.
2. After a takeover the agent's first call is refused once, not only warned — cost: one extra call.
3. A call that sends files reports sending as the first half of its progress and the page's work as the second — cost: the bar's halves are not in proportion to time.
4. `.incoming` files older than one hour are swept when a hub starts — cost: a transfer stalled over an hour loses its file.
5. Caps: a recipe 64 KB, the recipes kept 1 MB, a recipe file read 1 MB, a picture 256 MB — cost: a larger one is refused.
6. units.set, import.large_above, view.budget, layout.save and recipe.record need Work; discarding the user's recording or ending the user's recipe run needs Full control; those settings stay out of the processing log — cost: a Look agent cannot change them.
7. A restore keeps the log entries since the checkpoint for seg.paint, analysis.apply, analysis.undo, and analysis.run of the kinds whose results stay — cost: a point change made by another command would not be listed.
8. Order-keeping JSON for install is written in the crate, not serde_json's preserve_order (which would change the engine's JSON order through feature unification) — none.
9. WSL debug builds keep line tables only (the build cache filled C: twice more) — cost: debuggers see less.
10. Two timing-bound hub tests were made robust to a loaded machine — none.
11. The folder the user gave for `ALIDIAN_HOME` is an alias too — none.

### Incidents

- Commit 187036a went in while a timing-bound hub test failed (flaky, unrelated to its change); the test was fixed in 802471e.
- C: filled again (0 bytes free, WSL would not start): the debug build cache (20 GB) and Remote Desktop client trace logs in Temp were deleted, the WSL disk trimmed; C: had 15.5 GB free after.

## Draw list groups, the tab strip, and the name Alidian (2026-12-18)

### Rulings (10)

1. The list commands (`draw.list_fold`, `draw.list_more`, `validation.more`) run from the panel commands and bump only the panels' revision, not from the draw and label commands as the plan said — those touch the draw topic, which makes the page keep the whole project again on every click — cost: none found; the panels topic sums that revision.
2. The Draw list forgets the object a group was closed over after every command, click and key — cost: one comparison per event.
3. Playback gets no tidy of its own: playing stops at the end, so every way back to a hidden object's frame is a command or a click, and each tidies — cost if wrong: one extra click to open a group.
4. Opening another project starts the list afresh (which groups were open, how far each was listed) — cost: none.
5. One group of more than 20 objects starts closed, as the rule of 20 says — cost: one click more than before for a drawing of a single kind.
6. The page test of the list selects with `draw.select`; the click in the view is pinned in the engine's tests instead — cost: a page-only fault in passing the click on would not be caught by the list's tests.
7. Tabs keep their whole names and the strip scrolls by arrows; each close button stays on its own tab (not pinned), since the tab in front is always in sight — cost: none.
8. Files saved under the name Datum still open: `"datum"` inside a project or label list, and the ending `.datum`; nothing is written under the old name again — cost: two extra look-ups.
9. The index the browser keeps of a large cloud ends in the eight bytes `ALIDIAN1` (it was `DATUMLOG`): the footer's layout has eight bytes for it. Indexes kept under the old name are not read; they are swept — cost: a large cloud is read from its file once more.
10. What the browser kept under the old names (settings, the kept project) is neither moved nor deleted; the site's new address is a new origin, where none of it could be reached anyway — cost: on localhost the layout and settings start from their defaults once.

### Deferred minors (11)

1. "Show N more" is announced by its hover text, which does not start with its visible words (voice control, look-up by name).
2. Keyboard focus is lost after "Show N more" (the button's key changes).
3. A group's rows go back to 50 only when it is closed by hand, not when a group opened by the selection closes by itself.
4. The object a group was closed over is remembered per object, not per group (relabelled, its new group does not open for it).
5. Validation's "Show more" count only grows, and carries over when another project is opened; the count shown stays honest.
6. The rule of 20 is read live: the 21st object closes every untouched group, deleting one opens them again.
7. The order test's ids sort the same way they were made.
8. No tests for a group shrinking below its listed rows, undo and redo, `draw.list_fold` on a label with no objects, or Validation's button in the page.
9. Per-object and per-group look-ups in the list are linear; slow only at about 500 labels and 10,000 objects.
10. A long group title is cut short with no hover text.
11. In the Draw list, a long object name wraps onto a second line inside its row and overlaps the next.

### Incidents

- C: filled to 0 bytes twice during engine test builds; WSL stopped and would not start until it was shut down and space came back. The room is taken while WSL runs under memory pressure and returns when it stops. The old debug build cache (10 GB) was deleted before the rename's builds.
- The first tab fix cut titles to a letter or two ("Fil…", "M…"); it was replaced the same day by the scrolling strip.
- The rename put seven letters where the LAS header had room for five: saving a cloud as LAS stopped. Four browser tests caught it before it was pushed.

## Watch mode (2026-12-18)

Design `docs/superpowers/specs/2026-12-18-watch-mode-design.md`, plan
`docs/superpowers/plans/2026-12-18-watch-mode.md`. The owner dropped Replay and
handed over every other call.

### Rulings (16)

1. Changes are noticed in one place, the drawing history's journal, plus clouds whose points changed (`drop_parts`, `scene_replace`), measurements and a surface shown — not command by command — cost: none; every command that changes the drawing goes through the history already.
2. The journal is read at the end of each agent scope (call, analysis result, recipe step, opening) and dropped at the next frame otherwise: the user's own work is never shown — cost: none.
3. The project changes at once; the show is paint only (overlay geometry, point-shader uniforms, a surface uniform, page elements). An object is hidden only from `draw_overlay` while it traces — picking, marks, exports and topics see it — cost: an agent's object is out of sight for at most about 2.4 s.
4. Effects start once the view has arrived, at least 180 ms apart, and never more than 1.5 s after the work; past that they overlap — cost: a burst of work plays in parallel.
5. More than 24 objects in one step grow together without pulses; more than 40,000 line pieces in one step are shown at once with no effect — cost: a huge step has no trace.
6. The view follows in a 650 ms ease-in-out glide, sliding at the same distance when the work fits, framing it (1.2 times its size around) when it does not or is under 2.5% of the view — cost: none found.
7. Pressing in the view, the wheel, the view's own commands and a glide the user asks for pause following while an agent has been active in the last 6 s; Follow (chip or switch) ends the pause — cost: a press in the view while an agent works stops following until Follow.
8. An agent's own view move (a view command or key) holds following off for 2.5 s — cost: work in that time is not followed.
9. Correctness: a look finishes any follow glide first and keeps the camera it saw; a pointer action after the view followed acts on that camera, then the followed view comes back (unless the action moved the view itself). Tested: the same clicks make the same line with Watch on and off — cost: none.
10. Pictures (an agent's look, picture and report; the user's picture) are drawn with `frame_clean`: no effect, nothing hidden — cost: one frame without effects on screen while a picture is taken.
11. Painted points are marked by bit 31 of the aux word (return numbers are cut to 7 bits to keep it free); over 3 M painted points in one step, or a journal cut short, the whole cloud is swept instead — cost: all loaded parts go to the GPU again when a paint is shown (they already do in the Label colour mode).
12. Analysis results that change points sweep the whole cloud: noise (denoise) flashes red on classes 7 and 18 only; moves and georeferencing make the cloud appear; everything else is a white wave over the cloud, ahead dimmed — cost: the wave does not tell which points changed.
13. One pointer per agent, up to four (the longest idle makes room), coloured from six by its name, the name shown as given except a lower-case one with dashes ("claude-code" reads "Claude Code") — cost: none.
14. The caption says the engine's own message for the step, else the command's title; it sits at the top of the view (at the bottom it ran into the status line) and fades 6 s after the agent's last call — cost: none.
15. Watch and Follow are settings, on by default, kept with the others; agents cannot change them (`agents.*` is the user's) — cost: none.
16. Reduced motion: no glides (the view jumps), no traces, waves or rises; work glows and fades — cost: none.

### Deferred minors (6)

1. The point front's ring is drawn at the cloud's lowest height, so on steep ground it floats below the surface.
2. A paint's glow colour is its first point's label's; a merge painting several labels at once glows in one.
3. The pointer of an agent that works in a side view is placed in the main view.
4. Contours made by an agent are hidden while they grow; a drawing with tens of thousands of contour pieces skips the effect entirely (ruling 5).
5. No browser test drives a real agent's analysis through the show; the engine's tests do, and the wave was checked by eye.
6. Locating a step pulses its objects but not its painted points.

## Project tabs (2026-12-18)

Design `docs/superpowers/specs/2026-12-18-project-tabs-design.md`. The owner
approved the approach, the split of settings, every extra feature proposed,
and the calls (Open project opens a new tab; the three bugs of the Autzen
mix-up fixed on the way; six tabs).

### Rulings (17)

1. One engine holds every project (`Workspace`); the one in front is `session`, the others are parked and stay alive. `enter`/`leave` work in a parked project for the length of a call; tabs never change while a project is entered — cost: none.
2. The user's own, shared by every tab: theme, keys, panel layout and saved layouts, ramps made, the point budget, how large files are read, the smallest part drawn, snapping, the person, agents' settings, reduced motion, and the agents' link (who is connected, Stop, hidden). Everything else is the project's. Copied to every project whenever it changes — cost: none.
3. A new tab starts with the look of the one in front (point size, colour ramp, units); its colour mode follows its own clouds — cost: none.
4. Each project's ids start from the page's random number mixed with its tab's id, so two projects never make the same id — cost: none.
5. Only the project in front is on the GPU; switching hands its loaded points, colours and surface over (one upload). A picture of a project behind (an agent's look) uploads it for one frame and the front comes back on the next — cost: one upload each way for such a picture.
6. Every topic's revision changes when another project comes in front, so the page reads everything again — cost: one full read per switch.
7. Unsaved: a project's text is read once it has stopped changing for 400 ms and compared with what was last saved, opened or started with. The processing log is part of the text, so undoing a change does not make a project clean again — cost: a project undone back to its start still shows the dot.
8. Closing a tab with unsaved changes asks (keep, close without saving, save then close); closing the last tab leaves an empty one — cost: none.
9. Opening a project file loads it into the tab in front when that holds nothing (no cloud, no file read, nothing drawn, no name), else into a new tab; the same file (name and content) already open is brought in front — cost: none.
10. Each tab is kept in the browser under its own name with its look and the names of its clouds, and the tabs' order beside them; the project kept before tabs becomes the first tab. After a reload a tab whose clouds are not open lists them and offers to open them again — cost: the files must be picked again (a page cannot read them by itself).
11. Tab keys are Alt+Shift+1 to Alt+Shift+6 (Alt+digits and Ctrl+Alt+digits already turn the view); next and previous have no key (Ctrl+Tab and Ctrl+PageDown belong to the browser) — cost: none.
12. A tab behind for 30 s with nothing running and no agent at work in it for 2 minutes gives back its points; its clouds stay open and are read again in front — cost: a short reload of parts when it comes back.
13. Agents: an agent's home is the tab in front at its first call; it moves only by the tabs' own commands, which are carried out by the workspace and listed as its steps. The user's view goes along only when they were looking at the agent's tab — cost: none.
14. Tab commands from within other work (a recipe's step, an analysis result) are refused, so nothing is carried out later as the user (security review) — cost: a recipe cannot change tabs.
15. An agent may close at Work only a tab it opened in which the user has changed nothing by any way in (commands, keys, the pointer, the wheel, imports, logged steps, files opened); throwing away unsaved changes needs Full control whoever made them (security reviews, three rounds) — cost: an agent that wants to tidy a tab the user touched needs Full control.
16. Bug fixes: a cloud opened out of view is framed (with the others when they are near, alone when far), and one 50 km or more away is said to be, suggesting a tab of its own; a recording's frames are left to the player. Every open cloud has a Close button in the Files panel. A file already open in the project (same name and size), or being read, is not read again — cost: two different files with the same name and size are taken for one.
17. The caption and the pointers of Watch mode show only the project in front; an agent working behind is shown by its dot on its tab — cost: none.

### Deferred minors (6)

1. ~~Agents are told apart by the name they give.~~ Fixed the same day: by their connection (see below).
2. A recording folder's photos are kept page-wide: a second project opening a recording replaces the first's photos.
3. Tabs move by drag only within the strip; no keyboard way to move one (the command list has `project.move`).
4. ~~Copying objects or label lists between tabs~~ built the same day (see below). Two tabs side by side: not built, by the owner's choice of approach (comparing two scans of one place is done in one project, with split views and change detection).
5. A parked project's surface rise and Watch effects are dropped, not shown when it comes in front.
6. The kept tabs of a browser profile grow with each tab closed until the tab's key is forgotten (done on close; a crash between keeps can leave one).

## Between projects (2026-12-18)

The owner asked for the approach "decided professionally" and approved it:
agent identity first, labels and objects between tabs, no side by side.

### Rulings (8)

1. alidian-mcp tells each call's connection: the hub's number for the program (0 for itself) and the MCP session's number in it, as "c3-1"; the page keys agents' tabs and ownership by it, keeps the name for showing, and falls back to the name when not told — cost: none.
2. Connection ids keep only letters, digits and dashes; at most 64 are remembered — cost: none.
3. Labels from another tab: "Add missing" adds the labels this list lacks (by id and by name); "Use its list" replaces the list, refused when a label in use here would go. Label lists are not in the undo history (as opening a list file never was) — cost: replacing cannot be undone, only guarded.
4. Objects to another tab only of the same place: the objects' box must meet the other project's clouds' box within 25 m; no cloud open there means it is asked for first — cost: copying onto a project before its cloud is open is refused.
5. Copies take new ids, links between copies follow them, links to objects not copied go; a recording's frame or track and a task are let go; painted points are not copied (their indices belong to the scan) — cost: a copied tracked box is a plain box.
6. Each copied label: the same id there, else the same name, else it is added — cost: none.
7. For agents, copying objects and adding labels are Work's, replacing a list Full control's; the other project must let agents in too (always so: agents' settings are the user's) — cost: none.
8. Two tabs side by side: not built (see the deferred minor above) — cost: none.

