# Alidian: point-cloud labeling and civil workbench (design)

Date: 2026-12-13. Status: waiting for the owner's approval. "Alidian" is a working name.

## 1. Intent

The owner wants their own LiDAR point-cloud tool instead of depending on someone else's labeling tool ("we will build our own"). It opens scans in the browser, lets one person view, measure, draw and label them with deep professional tools, and later grows into a civil survey suite (terrain, earthworks, inspection, extraction, progress tracking).

Two things the owner asked for by name:

- About 90% of the build is Rust.
- "Sophisticated tools, navigation, options, customizations, creative control." When asked which customizations, the answer was "decide for me, I want the best you could do".

## 2. What the owner decided

| Question | Decision |
|---|---|
| Logins | None. No accounts, no passwords, no server database. |
| Platform | Browser app. |
| Order | Core, then Drawing, then Annotation, then Workflow. Civil blocks after. |
| Data | Open file formats, tested with free public samples. |
| Automatic tools | Pure Rust geometry now, with a slot to plug a trained model in later. |
| Workflow without logins | Lives inside the project file. A person picks a hat and types a name. Work passes by sending the file. |
| First build stops at | Core + Drawing + Annotation + Workflow, built deep, tested, live. Then one civil block at a time, each with a check-in. |
| Customization | Owner handed this over. All four areas are in (section 8). |

Everything else in this document is the designer's call and can be struck or changed.

## 3. Goals, non-goals, anti-goals

Goals for the first build:

- Open a large scan from disk in the browser and navigate it smoothly on a laptop with 8 GB RAM and Intel UHD 620 graphics.
- Label a driving scene end to end: lines, polygons and boxes with attributes and links, checked against photos, tracked across frames, validated, exported.
- Run the task, review and rework loop for a small team with no server.
- Let the user reshape the tool: layout, keys, cloud appearance, rules and export templates.

Non-goals for the first build:

- Processing, Terrain, Engineering, Inspection, Extraction and Tracking blocks (section 10). The data model must not block them.
- Trained AI models. Only the slot for one.
- Live multi-user editing, phones, tablets, Safari and Firefox. Target is desktop Edge and Chrome.

Anti-goals (a failure even if it works):

- Any login, account or hosted database.
- A viewer that freezes or crashes the tab on a big file instead of loading it progressively.
- Rust share well under 90% because logic leaked into TypeScript.
- A look or code copied from another product. No third-party source pasted in; published crates as dependencies are fine.
- A licence file. The project is all rights reserved.

## 4. Constraints

- Hardware: 8 GB RAM, Intel UHD 620, viewport about 1905 x 950.
- Rust is built only inside Kali WSL (rustc 1.100.1, wasm-pack 0.15.1, wasm32-unknown-unknown installed). The WSL machine has about 3.8 GB RAM, so builds must limit parallel codegen and avoid memory-heavy link settings.
- Compiled WASM is checked in, as in the owner's other Rust projects, so the web app runs without a Rust toolchain.
- Browser tests run through playwright-core with Edge. Headless Edge uses a software renderer, so frame timings there mean nothing; real GPU checks run headed with `--use-angle=d3d11 --enable-gpu`.
- The owner is asked to commit after every finished change, and every report on a web change leads with the localhost link.

## 5. Approaches

1. **Rust owns the engine and the drawing (picked).** One Rust crate compiled to WASM does import, spatial index, rendering through wgpu (WebGPU, with WebGL2 as fallback), picking, every tool, the label model, undo, validation, workflow and export. A Next.js and React shell only draws panels and forwards input. About 90% Rust. Slowest to build.
2. **Rust computes, Three.js draws.** The pattern of the owner's Forma project. Fastest to build, but only 60 to 70% Rust, all rendering and picking in TypeScript, and point data copied across the WASM boundary.
3. **Rust panels too (egui or Leptos).** About 98% Rust. Plainer look, and compile times that the 3.8 GB build machine handles badly.

The owner handed over the "how". Approach 1 was picked because it is the only one that reaches the 90% Rust target and keeps polished panels.

**Change after the render spike (2026-12-13).** Rust still owns all drawing, but through WebGL2 (the `glow` crate), not wgpu. Reasons: WebGPU can only draw one-pixel points, so sized points cost four vertices each; headless tests have no WebGPU, so the WebGL2 path had to exist anyway; and wgpu with a WebGL2 backend is the heaviest thing to compile on the 3.8 GB build machine. Every GL call sits in `alidian-render`, so a WebGPU backend can be added later if a measurement calls for it. Measured result is in section 12.

## 6. Architecture

Rule for the whole codebase: **Rust decides, TypeScript displays.** State and logic live in Rust, including the command registry, key resolution, layout model, attribute form schemas and validation rules. React renders what Rust describes and sends back events. This rule is what holds the 90% share. The share is measured at the end of each block over product source only: hand-written Rust against TypeScript and CSS, with tests on both sides, generated files and configuration excluded. Shader files (WGSL) and tests are counted and reported on their own lines, not folded into either side. If the share slips under 90%, the report says so.

Workspace layout:

- `crates/alidian-core`: pure Rust, no browser types. Formats, octree, geometry, tools, label model, command history, validation, workflow, export. Tested natively with `cargo test`.
- `crates/alidian-render`: wgpu renderer. Point drawing with level of detail and a point budget, eye-dome depth shading, line, polygon and box overlays, GPU picking.
- `crates/alidian-wasm`: the thin binding layer the page calls.
- `apps/web`: Next.js shell. Panels, docking, command list, settings.

Large files: a scan is never loaded whole. A background worker reads the file in slices, builds an octree and stores its chunks in the browser's private file storage, so memory stays bounded and reopening a scan is instant. The view shows coarse points first and refines. A point budget (points drawn per frame) adapts to keep navigation smooth.

Scene model: there are two kinds of scene, and both use one world coordinate frame.

- Static scene: one cloud of any size, indexed by one octree. All geometry is drawn once in world coordinates.
- Sequence scene: frames over time. Each frame keeps its own points (frames are small) and, when the source provides one, a pose that places it in the world. Lines, polygons and parked objects are drawn once in the world and show on every frame. Moving boxes have key frames stored in world coordinates, and tracking and interpolation run in the world frame. The view can show one frame or several frames accumulated.
- A sequence without poses still opens. Each frame is then its own world: objects belong to a single frame, tracking runs in the sensor frame, and the accumulated view and cross-frame geometry are switched off with a message saying why.

Targets, to be measured on the owner's laptop, not promised: first points on screen within 3 seconds of dropping a 1 GB file; 30 frames per second or better while moving; tab memory under about 2.5 GB.

## 7. Data

Import:

- Point clouds: LAS 1.2 to 1.4, LAZ, PLY, PCD, E57, XYZ/TXT/CSV with a column mapper.
- Scenes with frames, photos and calibration, opened by picking a folder: KITTI raw and KITTI tracking (with poses), KITTI object (single frames, no poses) and nuScenes (with poses). Importers keep the source's own identifiers (nuScenes tokens, KITTI frame numbers), poses and calibration records so exports can refer back to them.
- A built-in demo street scene generated by Rust (frames, photos stand-ins, calibration), so the app is usable with zero downloads. Public datasets are used for local testing only and are never committed or hosted, because their licences restrict redistribution.

Project file: one `.alidian` file holding the label list, labels, links, per-point classes, tasks, review comments, history, metrics and settings. It references scans by name and fingerprint and does not contain the points. The app autosaves in the browser and saves to disk on request, writing back to the same file where the browser allows it.

- Per-point classes travel in the file, stored compactly (run-length encoded) against each scan's original point order. The stored octree chunks must therefore keep every point's original index.
- Every object, task and comment has a globally unique ID and records the task that owns it, so files edited in parallel can be merged (section 8, Workflow).

Export: labels as Alidian JSON (lossless), KITTI label text and nuScenes tables; per-point classes as the LAS classification field, a label field in PLY and PCD, and one class file per frame; lines and polygons as GeoJSON and DXF; clipped point subsets as LAS, PLY, PCD and XYZ; screenshots as PNG; metrics as CSV. Export templates (section 8) can reshape the label output.

- KITTI text must match the official object and tracking label formats exactly.
- nuScenes export is offered only for scenes imported from nuScenes. It writes the annotation tables (annotations, instances, categories, attributes) keyed to the source tokens, so they drop into the original dataset folder. Loading them in the official toolkit is checked once if that toolkit installs on the build machine; if it cannot be checked, the app labels that export as unverified.

## 8. Features in the first build

Screen:

```
+--------------------------------------------------------------------+
| Alidian  scene_0001 v   Task 3/12 - In progress    [Annotator: Ken v] |
+----+---------------------------------------------+-----------------+
| T  |                                             | Labels          |
| o  |   main view (3D or top)                     | Attributes      |
| o  |                                             | Links           |
| l  +----------------------+----------------------+ Validation (4)  |
| s  |  side view           |  camera photo        | Review          |
+----+----------------------+----------------------+-----------------+
| < >  frame 12/40  ====o======  keyframes * *  *     coords | status |
+--------------------------------------------------------------------+
```

**Core**

- Import: drag and drop or pick a file or folder; progress shown; formats as in section 7.
- Viewer: orbit, fly and top-down pan styles; perspective and orthographic; point budget and point size controls; depth shading.
- Views: top, side, back, front and free; view cube; up to four linked views.
- Colour modes: true colour, intensity, height, class, return number, frame time, label, distance from camera.
- Measurement: distance, path length, area, height difference, angle, slope, point coordinates. Measurements are saved objects.
- Clipping: box, slab, polygon (inside or outside) and height range, stackable, applied to view and export.
- Export: as in section 7.

**Drawing** (shared with the civil blocks later)

- Polyline, Polygon, Cuboid.
- Curve: arcs and smooth curves, converted to a polyline at a set tolerance.
- Snapping: vertex, edge, midpoint, cloud point, ground, grid and angle, with a pixel tolerance.
- Vertex-edit: move, insert, delete, multi-select.
- Cut: split a line at a point; cut a polygon with a line.
- Merge: join lines at their ends; union polygons.
- Clone: duplicate, and parallel offset at a set distance.
- Elevation: set Z per vertex, snap Z to ground, flatten a selection to a value or plane, and a Z strip that shows a line's height along its length.
- Undo: unlimited, with named steps.
- Shortcuts: every tool has a key.

**Annotation**

- Taxonomy: label list per project with colour, geometry type, attribute form and link rules. Import and export as a file.
- Attributes: per-object and per-frame fields (choice, number, text, flag), with required marks and defaults.
- Linking: typed relations between objects, for example a lane and its boundaries, or a group and its members.
- Camera-sync: photos follow the current frame; labels are drawn over the photos.
- Projection: click a point in the cloud, see it marked in each photo, and the reverse where the geometry allows.
- Segmentation: paint, lasso or box-select points and assign a class; ground-aware selection.
- Object-tracking: one identity for a box across frames; automatic tracking that follows a cluster with a motion model.
- Interpolation: set key frames, positions and headings are filled between them.
- Pre-labeling: ground detection, clustering into objects and fitted boxes proposed with a class guessed from size. Proposals are accepted or rejected, never applied silently. This sits behind one interface so a trained model can replace it later.
- Validation: missing required attributes, broken link rules, Z spikes, self-crossing polygons, duplicate vertices, box size outside the class range, gaps in a track. Each finding jumps to its object.

**Workflow**

- Roles: Annotator, Reviewer, Lead. Chosen in the app with a typed name. No passwords; this is trust-based by the owner's decision.
- Tasks: a scene is split by frame range or area. States: To do, In progress, Submitted, In review, Rework, Accepted. An object belongs to the task it was created in and shows read-only in neighbouring tasks.
- Parallel work: the Lead exports a task package, a `.alidian` file scoped to one task. Several people work on their own packages at the same time, and the Lead merges the returned packages into the master file. Merge is per task: the returned version of a task replaces the master's version of that task, and its history and metrics are appended. Two returned copies of the same task are a conflict and the Lead picks one. There is no per-object merge.
- Review: comments pinned to an object or a place, with an issue type; accept or reject per task.
- Rework: a rejected task returns with its issue list; each issue is resolved one by one.
- History: a permanent log of who changed what and when, built on the same command log as Undo.
- Metrics: active time per task, objects per hour, edits, validation findings, reject rate, rework count. Panel and CSV.

**Customization** (all four areas)

- Layout: dock and drag panels, 1 to 4 linked views, saved named layouts.
- Shortcuts and commands: remap any key, keymap profiles, a Ctrl+K command list that runs any tool, selectable mouse styles.
- Look of the cloud: user-built colour ramps, per-label colours and line styles, point size and shape, depth shading strength, light and dark themes.
- Rules and templates: editable validation rules, attribute forms per label, and export templates.

Visual identity: its own, dark-first, dense like a professional instrument, with a light theme. It must not look like a copy of the owner's other apps.

## 9. Delivery

- Folder: `C:\Users\rgdex\projects\alidian`. Dev server on `http://localhost:5190`.
- GitHub: private repo `rgdexciv/alidian`. Vercel: push to `main` deploys. Made public only if the owner asks.
- No licence file. No co-author trailer on commits.
- Tests: Rust unit tests for formats, octree, geometry, tools, undo, validation and workflow; browser tests for the main journeys (open, navigate, draw, label, validate, review, export); a screenshot tour; one headed real-GPU check per block.
- Build order inside the first build: Core, Drawing, Annotation, Workflow, with a working app and a check-in at the end of each.
- Live: https://alidian.vercel.app (Vercel project `alidian`, root `apps/web`).

### Targets, measured (owner laptop, Intel UHD 620, Edge, 2026-12-13)

Measured with `apps/web/tests/measure.mjs` in a normal browser profile; memory is every process of that browser together.

| File | First points on screen | Fully indexed | Browser memory (before / peak / after) | While moving |
| --- | --- | --- | --- | --- |
| 4,000,000 points, 0.10 GB LAS (in memory) | 5.5 s | 6.1 s | 624 / 1,066 / 1,065 MB | 60 fps |
| 38,000,000 points, 0.99 GB LAS (indexed in parts) | 59.1 s (76.1 s on a first run) | 59.8 s | 581 / 855 / 826 MB | 60 fps |

Against the targets in section 6: memory (under about 2.5 GB) and frame rate (30 fps or better) are met. Time to first points (3 s for 1 GB) is not: nothing shows until the index is built, because the build reads the file three times. A coarse preview shown after the first read is the way to close the gap; it is not built yet. In a private window the browser gives a site too little storage to index a 1 GB file in parts; Alidian now says so in plain words.

### Rust share, measured

Product source only: hand-written Rust in `crates/*/src` against TypeScript, TSX and CSS in `apps/web/src`; generated WASM glue, configuration and tests left out.

| When | Rust lines | TS and CSS lines | Rust share |
| --- | --- | --- | --- |
| End of Core Task 6 | | | 88% |
| End of Core Task 11 (one hand-written panel per feature) | 9,224 | 1,560 | 85% |
| Core Task 12, panels described by Rust, before the dock | 9,963 | 1,132 | 89.8% |
| End of Core Task 12 (dock, toolbar, design pass) | 10,419 | 1,560 | 87.0% |
| After dead topic types were removed, with Task 13 part 1 | 11,093 | 1,489 | 88.2% |
| End of Drawing (tools, snapping, undo, heights, project file; one chart widget added to the page) | 15,783 | 1,957 | 89.0% |
| End of Annotation (labels and forms, links, validation, painting, photos, tracks, proposals, label exports; one photo widget added to the page) | 20,107 | 2,059 | 90.7% |
| End of Workflow (hats, tasks and ownership, packages and merge, review and rework, the permanent log, metrics; the project kept in IndexedDB) | 22,302 | 2,172 | 91.1% |
| End of Processing (denoising and hiding noise, classification, registration and moves, georeferencing, colour from an orthophoto; the Survey and Results panels) | 25,618 | 2,322 | 91.7% |
| End of Terrain (grids in results and the project file, DTM and DSM, the surface in the view, contours, breaklines; the Terrain tools) | 27,457 | 2,325 | 92.2% |
| End of Engineering (charts and profiles, cross-sections, volumes and stockpiles, cut and fill, slope and aspect, drainage and floods; the Engineering tools) | 28,689 | 2,334 | 92.5% |
| End of Inspection (deviation from a level, a fitted plane or a surface, shown in colour; change at marks; verticality; flatness and F-numbers; clearance and encroachment; pavement; overbreak; the Inspection tools) | 30,772 | 2,334 | 92.9% |
| End of Extraction (an inventory of poles, signs and trees; curbs; powerlines fitted as catenaries; planes of buildings and OBJ; the Extraction tools) | 32,106 | 2,335 | 93.2% |
| End of Tracking (progress zone by zone against a design surface; change detection between two scans, its boxes and colours; the printable report made in Rust; the Tracking tools) | 33,216 | 2,340 | 93.4% |
| End of the MCP (alidian-mcp, a native Rust program agents start: MCP over stdio and HTTP, the link to the tab, setup and doctor, folders and checkpoints; in the engine the agents' entry, levels, the processing log, recipes, queries and marked pictures; the Agents panel; one carrier file in the page; after its final review) | 39,645 | 2,794 | 93.4% |

Over the 90% target since the end of Annotation. What the TypeScript is: the one widget renderer, the dock (dividers, tabs, drag to dock), the host of the 3D view and its input, the store, the worker bridge, the command list, the file drop and the toolbar. Every panel, the toolbar and every decision behind them (layout, drop side, keys, ramps) are Rust. The section 10 blocks are mostly Rust, with their panels as data; the share is measured again at the end of each block. Alongside: 212 lines of GLSL shaders, 15,393 lines of Rust tests, 3,016 lines of browser tests (at the end of Tracking); 20,100 lines of Rust tests and 3,508 of browser tests at the end of the MCP.

## 10. Later blocks (not in the first build)

- Processing: Registration, Georeferencing, Denoising, Classification, Colorization.
- Terrain: DTM, DSM, Contours, Breaklines.
- Engineering: Profiles, Cross-sections, Volumes, Stockpiles, Cut-fill, Slope, Drainage, Flood.
- Inspection: As-built, Deviation, Deformation, Settlement, Verticality, Flatness, Clearance, Encroachment, Pavement, Overbreak.
- Extraction: Inventory, Curbs, Powerlines, Scan-to-BIM.
- Tracking: Progress, Change-detection, Reports.

Each gets its own short design and check-in. Order after the first build is the owner's to choose.

## 11. Left to the builder

- Crate choices for each format, the spatial index and math. Check every crate's licence and that it compiles to WASM before adopting it; LAZ and E57 support depend on this and fall back to "convert first" messages if no suitable crate exists.
- Whether workers share memory (needs cross-origin isolation headers) or run separate instances.
- Chunk format in browser storage, the `.alidian` file's internal layout, and its version field.
- Exact key defaults, panel names, icon set and type choices.
- Algorithm details for ground detection, clustering, box fitting and the tracking motion model.

## 12. Known risks

- UHD 620 limits how many points can be drawn per frame; the adaptive budget is essential, not optional.

Render spike, measured 2026-12-13 on the owner's laptop (Intel UHD 620 through Direct3D 11, Edge, 1905 x 950, WebGL2, 64 buffers, `apps/web/tests/gpu-bench.mjs`). "Paced" is the time between frames the user sees; "raw" is the cost of one frame with the GPU made to finish it.

| Points | 2 px round, paced | 2 px round, raw | 1 px, raw |
|---|---|---|---|
| 500,000 | 16.7 ms | 11.7 ms | 9.2 ms |
| 1,000,000 | 16.7 ms | 11.4 ms | 11.6 ms |
| 2,000,000 | 16.7 ms | 15.9 ms | 15.8 ms |
| 4,000,000 | 33.3 ms | 30.2 ms | 30.3 ms |

Two million points hold 60 frames per second and four million hold 30. Point size and round points cost almost nothing at this scale, so the limit is the number of points, not their look. The default point budget is 2,000,000. The whole engine is a 146 KB WebAssembly file and a full release build takes about two minutes.

Measured again the same day with depth shading and the ground grid on (Core Task 8): 2,000,000 points cost 17.6 ms raw and still pace at 16.7 ms; 4,000,000 cost 32.0 ms. Depth shading adds about 1.7 ms a frame.
- Holding 90% Rust gets harder as panels multiply; the "Rust decides" rule and the per-block count are the guard.
