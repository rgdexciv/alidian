# Alidian Core Block Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A browser point-cloud viewer that opens large scans from disk and gives the seven Core features: Import, Viewer, Views, Colour modes, Measurement, Clipping, Export.

**Architecture:** Three Rust crates. `alidian-core` is pure Rust (formats, octree, camera, commands, session state) and is tested natively. `alidian-render` draws a session with WebGL2 through `glow`. `alidian-wasm` binds both to the page. A Next.js shell in `apps/web` renders panels from JSON snapshots that Rust produces and sends input events back. Rust decides, TypeScript displays.

**Tech Stack:** Rust 1.100 (Kali WSL), wasm-pack 0.15.1, wasm-bindgen 0.2.130, glow 0.18, glam 0.34, serde, laz 0.14, e57 0.11; Next 16, React 19, Tailwind 4, zustand 5, TypeScript 7; playwright-core with Edge.

**Spec:** `docs/superpowers/specs/2026-12-13-alidian-design.md`

This is plan 1 of 4 for the first build. Drawing, Annotation and Workflow each get their own plan when their turn comes.

## Global Constraints

- No logins, accounts or hosted database.
- Rust is at least 90% of product source (tests, generated files and config excluded; WGSL/GLSL and tests reported on their own lines). State and logic live in Rust; TypeScript only renders and forwards events.
- Rust builds only inside Kali WSL through `scripts/wsl-cargo.sh` and `scripts/build-wasm.sh`. The WSL machine has about 3.8 GB RAM: `codegen-units = 1` and `lto = true` only in release, `CARGO_BUILD_JOBS=3`.
- Compiled WASM is checked in (`apps/web/src/wasm/pkg`, `apps/web/public/wasm`).
- No licence file. No co-author trailer. No third-party source pasted in; crates as dependencies only, each with a permissive licence that compiles to `wasm32-unknown-unknown`.
- Target browsers: desktop Edge and Chrome. Dev server `http://localhost:5190`.
- Commit and push after every task (owner's instruction, 2026-12-13).
- Public datasets are for local testing only and are never committed or hosted.
- A panic in WASM kills the engine, so no `unwrap`/`expect`/indexing on data that came from a file. Readers return `Result`.

## Render path decision (spec section 5, step 1 of the approach)

The spec names wgpu with WebGPU first and WebGL2 as fallback, with a spike that may switch the drawing layer. Task 2 is that spike, and it starts on WebGL2 through `glow`, because:

- WebGPU point primitives are always one pixel. Sized points need four vertices each, which is four times the vertex work on a UHD 620.
- The WebGL2 path is needed in every scenario: headless tests run on a software renderer with no WebGPU.
- wgpu 31 with its WebGL2 backend pulls in a shader compiler and is the heaviest thing to build on a 3.8 GB machine.

The renderer keeps all GL calls inside `alidian-render`, so a WebGPU backend can be added later if measurement shows a need. Task 2 records the measured numbers in the spec.

## Review Focus

1. A file that is cut short or lies about its point count: the reader returns the points it could read plus a warning; nothing panics.
2. Survey coordinates in the millions (UTM): positions are stored relative to a scene origin so the picture does not jitter and measurements keep millimetre precision.
3. Empty, one-point or all-identical clouds: bounds are degenerate; octree build, camera fit and colour ramps must not divide by zero or produce NaN.
4. Text files with NaN, infinity, blank lines, stray headers or mixed delimiters: bad rows are skipped and counted, not fatal.
5. WebGL context loss (GPU reset, long sleep): the renderer rebuilds its resources and re-uploads loaded nodes; the session state survives.

Each has a test in the task that owns the code (Tasks 3, 3, 4, 3 and 2 in that order).

---

### Task 1: Scaffold and first push

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `README.md`, `scripts/wsl-cargo.sh`, `scripts/build-wasm.sh`
- Create: `crates/alidian-core/{Cargo.toml,src/lib.rs}`, `crates/alidian-render/{Cargo.toml,src/lib.rs}`, `crates/alidian-wasm/{Cargo.toml,src/lib.rs}`
- Create: `apps/web/` (Next app: `package.json`, `next.config.ts`, `tsconfig.json`, `postcss.config.mjs`, `src/app/{layout.tsx,page.tsx,globals.css}`, `src/engine/load.ts`)

**Interfaces:**
- Produces: `alidian_wasm::Engine` with `#[wasm_bindgen(constructor)] new(canvas: HtmlCanvasElement) -> Result<Engine, JsValue>`, `frame(&mut self, time_ms: f64)`, `resize(&mut self, css_w: f32, css_h: f32, dpr: f32)`, `version() -> String`.
- Produces: `loadEngine(canvas: HTMLCanvasElement): Promise<Engine>` in `apps/web/src/engine/load.ts`; WASM served from `/wasm/alidian_wasm_bg.wasm`.
- Scripts are called as `MSYS_NO_PATHCONV=1 wsl.exe -d kali-linux -- bash /mnt/c/Users/rgdex/projects/alidian/scripts/<script> <args>`; target dir `~/.cache/alidian-target`.

- [ ] Step 1: Write the workspace, three crates and scripts. `alidian-core` has one test `version_is_set` asserting `alidian_core::VERSION == env!("CARGO_PKG_VERSION")`.
- [ ] Step 2: `scripts/wsl-cargo.sh test -p alidian-core` passes.
- [ ] Step 3: `Engine::new` gets a `webgl2` context (antialias off, alpha off, `powerPreference: "high-performance"`), `frame` clears to `#0B0D10`.
- [ ] Step 4: `scripts/build-wasm.sh` writes the pkg and the `.wasm`.
- [ ] Step 5: Next app with one full-window canvas that loads the engine and runs `requestAnimationFrame`. `npm run typecheck` passes. Page at `http://localhost:5190` shows the clear colour and `Engine.version()` in the corner.
- [ ] Step 6: `git init`, private repo `rgdexciv/alidian`, commit, push.

### Task 2: Render spike (decision gate)

**Files:**
- Create: `crates/alidian-core/src/{camera.rs,math.rs}`, `crates/alidian-render/src/{points.rs,shaders/points.vert,shaders/points.frag,context.rs}`
- Create: `apps/web/tests/gpu-bench.mjs`
- Modify: `crates/alidian-wasm/src/lib.rs`, `docs/superpowers/specs/2026-12-13-alidian-design.md` (measured result)

**Interfaces:**
- Produces: `alidian_core::camera::Camera { target: Vec3, yaw: f32, pitch: f32, dist: f32, fov_y: f32, ortho: bool }` with `view(&self) -> Mat4`, `proj(&self, aspect: f32) -> Mat4`, `orbit(&mut self, dx: f32, dy: f32)`, `pan(&mut self, dx: f32, dy: f32, viewport_h: f32)`, `zoom(&mut self, factor: f32)`, `fit(&mut self, min: Vec3, max: Vec3)`. Z is up. Pitch is clamped to ±89.9°.
- Produces: `alidian_render::Renderer::new(gl: glow::Context) -> Result<Renderer, String>`, `upload(&mut self, key: u32, pos: &[[f32; 3]], rgba: &[[u8; 4]], aux: &[u32])`, `evict(&mut self, key: u32)`, `draw(&mut self, frame: &FrameParams)`, `on_context_lost(&mut self)`, `on_context_restored(&mut self, gl: glow::Context)`.
- Produces: `Engine::bench_fill(&mut self, n: u32)` (synthetic terrain-like cloud of `n` points in 64 buffers) and `Engine::stats(&self) -> String` (JSON `{ "points": u64, "draws": u32, "frame_ms": f32 }`, `frame_ms` a 60-frame rolling median).

- [ ] Step 1: Camera tests: `fit_of_unit_box_sees_all_corners` (all 8 corners project inside NDC), `fit_of_degenerate_box_is_finite` (min == max gives finite `dist > 0`), `orbit_keeps_distance`.
- [ ] Step 2: Implement camera; tests pass.
- [ ] Step 3: Point shader: `gl.POINTS`, `gl_PointSize` from a uniform in pixels with optional distance attenuation, round points by discarding outside the unit circle, colour from the `rgba` attribute.
- [ ] Step 4: Context-loss handling: `webglcontextlost` calls `on_context_lost` (drops GL handles, keeps CPU copies of uploaded buffers); `webglcontextrestored` rebuilds and re-uploads. Test in `gpu-bench.mjs` with the `WEBGL_lose_context` extension: after lose and restore, `stats().points` is unchanged and a frame draws.
- [ ] Step 5: `gpu-bench.mjs`: headed Edge with `--use-angle=d3d11 --enable-gpu`, viewport 1905x950, orbit for 5 s at 0.5M, 1M, 2M, 4M points, print median `frame_ms` for each.
- [ ] Step 6: Gate. Pass = 2M points at 33 ms or better. On pass, write the table into the spec (section 12) with the default point budget set to the largest count under 25 ms. On fail, try half-resolution rendering and smaller point size; if still failing, stop and report.
- [ ] Step 7: Commit, push.

### Task 3: Point model and file readers

**Files:**
- Create: `crates/alidian-core/src/cloud.rs`, `crates/alidian-core/src/io/{mod.rs,las.rs,laz.rs,ply.rs,pcd.rs,xyz.rs,e57.rs,lzf.rs}`
- Test: `crates/alidian-core/tests/io.rs`, fixtures written by the tests themselves (no binary fixtures in git)

**Interfaces:**
- Produces: `cloud::Points { pos: Vec<[f32; 3]>, rgb: Vec<[u8; 3]>, intensity: Vec<u16>, class: Vec<u8>, ret: Vec<u8>, index: Vec<u32> }` (optional columns are empty when the source lacks them), `cloud::Attrs` (bit flags `RGB | INTENSITY | CLASS | RETURNS`), `cloud::Aabb { min: [f64; 3], max: [f64; 3] }`.
- Produces: `io::Format { Las, Laz, Ply, Pcd, Xyz, E57 }`, `io::sniff(head: &[u8], name: &str) -> Option<Format>`.
- Produces: `io::SourceInfo { count: Option<u64>, bounds: Option<Aabb>, attrs: Attrs, warnings: Vec<String> }`.
- Produces: `trait io::PointSource { fn info(&self) -> &SourceInfo; fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError>; fn rewind(&mut self) -> Result<(), IoError>; }`. `read` returns 0 at end. `index` is the point's position in file order.
- Produces: `io::open(reader: Box<dyn ReadSeek>, format: Format, opts: &OpenOpts) -> Result<Box<dyn PointSource>, IoError>` where `trait ReadSeek: Read + Seek`, `OpenOpts { xyz_columns: Option<XyzColumns> }`.
- LAS: versions 1.2 to 1.4, point formats 0 to 10, 64-bit counts for 1.4, scale and offset applied in f64 before subtracting `origin`. RGB is 16-bit in LAS; shift to 8 bits only when any value exceeds 255.
- XYZ: delimiter auto-detected among space, tab, comma, semicolon; a first non-numeric row is a header; column mapping guessed from header names, else `x y z [i] [r g b]`.

- [ ] Step 1: Tests (each writes a small file to memory, reads it back): `las_formats_0_to_10_round_trip`, `las_utm_coordinates_keep_millimetres` (point at x = 500000.123, origin 500000.0, read back within 1e-3), `las_truncated_file_returns_partial_and_warning`, `las_count_larger_than_file_does_not_panic`, `ply_ascii_and_binary_le_be`, `pcd_ascii_binary_and_compressed`, `xyz_detects_delimiter_and_header`, `xyz_skips_nan_inf_and_blank_rows` (5 rows, 2 bad: returns 3, warning says 2 skipped), `empty_file_is_an_error_not_a_panic`, `sniff_by_magic_then_extension`.
- [ ] Step 2: Run, fail.
- [ ] Step 3: Implement the readers. LZF decompression for PCD is written in `lzf.rs`. LAZ goes through the `laz` crate and E57 through the `e57` crate, each behind a cargo feature (`laz`, `e57`, both default). If either crate does not build for `wasm32-unknown-unknown`, turn its feature off for the WASM build and make `open` return `IoError::Unsupported("convert this file to LAS first")`.
- [ ] Step 4: Tests pass; `scripts/wsl-cargo.sh check -p alidian-wasm --target wasm32-unknown-unknown` passes.
- [ ] Step 5: Commit, push.

### Task 4: Octree, level of detail, point budget

**Files:**
- Create: `crates/alidian-core/src/octree/{mod.rs,build.rs,lod.rs}`
- Test: `crates/alidian-core/tests/octree.rs`

**Interfaces:**
- Consumes: `io::PointSource`, `cloud::Points`, `camera::Camera`.
- Produces: `octree::Node { level: u8, min: [f32; 3], size: f32, count: u32, children: [u32; 8] }` (`u32::MAX` = no child), `octree::Octree { nodes: Vec<Node>, origin: [f64; 3], spacing: f32, total: u64 }`.
- Produces: `octree::build(src: &mut dyn PointSource, opts: &BuildOpts, progress: &mut dyn FnMut(f32)) -> Result<Built, IoError>` with `Built { tree: Octree, chunks: Vec<Points>, info: SourceInfo }`, `BuildOpts { grid: u32 = 128, max_leaf: u32 = 20_000, max_depth: u8 = 16 }`.
- Produces: `octree::select(tree: &Octree, view_proj: &Mat4, eye: Vec3, viewport_h: f32, fov_y: f32, budget: u64, min_px: f32, out: &mut Vec<u32>)`: nodes in the frustum whose projected size is at least `min_px`, parents before children, highest priority first, stopping at `budget` points.
- Sampling rule: a node keeps at most one point per cell of a `grid`³ lattice over its cube; other points go to the child octant. A node with fewer than `max_leaf` points keeps them all. The union of all nodes is exactly the input (no point lost or duplicated).

- [ ] Step 1: Tests: `every_point_lands_in_exactly_one_node` (sum of counts == input, `index` values are a permutation), `points_lie_inside_their_node`, `single_point_cloud_builds_one_node`, `identical_points_stop_at_max_depth`, `empty_source_builds_empty_tree`, `select_respects_budget`, `select_returns_parents_before_children`, `select_skips_nodes_behind_camera`.
- [ ] Step 2: Run, fail. Step 3: Implement. Step 4: Pass.
- [ ] Step 5: Commit, push.

### Task 5: Import pipeline in the page

**Files:**
- Create: `crates/alidian-core/src/{session.rs,scene.rs}`, `crates/alidian-wasm/src/{importer.rs,jsfile.rs}`, `apps/web/src/engine/{import.worker.ts,bridge.ts}`, `apps/web/src/components/DropZone.tsx`
- Test: `apps/web/tests/import.spec.mjs`

**Interfaces:**
- Produces: `alidian_wasm::Importer::new(file: web_sys::File) -> Importer`, `run(&mut self, on_progress: &js_sys::Function) -> Result<JsValue, JsValue>` (returns the tree as bytes), `node(&self, id: u32) -> Result<js_sys::Uint8Array, JsValue>`. `JsFile` implements `Read + Seek` over `FileReaderSync` with a 4 MB buffer.
- Produces: `Engine::scene_open(&mut self, name: &str, tree_bytes: &[u8]) -> u32`, `Engine::node_wanted(&mut self) -> Vec<u32>` (nodes selected but not loaded, most important first, at most 8 per call), `Engine::node_load(&mut self, scene: u32, node: u32, bytes: &[u8])`.
- Produces: `session::Session` owning scenes, camera and settings; `Session::scene_bounds()`.
- Node bytes: little-endian sections in the order of `Points` fields, each prefixed by a `u32` length.
- Loaded nodes are evicted least-recently-drawn first when CPU copies exceed 256 MB.

- [ ] Step 1: Rust tests for node byte round trip and LRU eviction order.
- [ ] Step 2: Worker protocol: `{type:"open", file}` → `{type:"progress", value}`* → `{type:"ready", tree}`; `{type:"node", id}` → `{type:"node", id, bytes}` (transferred).
- [ ] Step 3: Drag and drop plus a file picker. Progress bar. Camera fits the cloud when the root node arrives.
- [ ] Step 4: `import.spec.mjs` (headless Edge): generate a 200k-point LAS in the test, drop it, wait for `stats().points > 0`, screenshot is not a blank frame (more than 2% of pixels differ from the clear colour).
- [ ] Step 5: Commit, push.

### Task 6: Commands, keys and the panel bridge

**Files:**
- Create: `crates/alidian-core/src/{command.rs,keymap.rs,ui.rs,settings.rs}`, `apps/web/src/engine/store.ts`, `apps/web/src/components/{CommandList.tsx,Shell.tsx}`
- Test: `crates/alidian-core/tests/command.rs`

**Interfaces:**
- Produces: `command::Spec { id: &'static str, title: &'static str, group: &'static str, keys: &'static [&'static str] }`, `command::all() -> &'static [Spec]`, `Session::run(&mut self, id: &str, args: &serde_json::Value) -> Result<serde_json::Value, String>`.
- Produces: `keymap::Keymap` with `resolve(&self, chord: &str) -> Option<&str>`, `bind(&mut self, id: &str, chord: &str) -> Result<(), String>` (error names the command already on that chord), `profiles`, serialised in settings. Chord text is like `Ctrl+Shift+K`, `1`, `Space`.
- Produces: `Session::snapshot(&self, topic: &str) -> String` (JSON) and `Session::revision(&self, topic: &str) -> u32`. Topics in this block: `commands`, `scene`, `view`, `tools`, `settings`, `status`.
- Produces: `Engine::run(id, args_json) -> String`, `Engine::key(chord, down) -> bool` (true when consumed), `Engine::snapshot(topic) -> String`, `Engine::revision(topic) -> u32`.
- `store.ts` polls revisions once per frame and re-fetches only changed topics. Components never hold logic beyond rendering a snapshot and calling `run`.

- [ ] Step 1: Tests: `every_command_id_is_unique`, `default_keys_do_not_collide`, `rebinding_reports_the_conflict`, `unknown_command_is_an_error`, `snapshot_revision_changes_only_when_state_changes`.
- [ ] Step 2: Implement; Ctrl+K command list in the shell.
- [ ] Step 3: Commit, push.

### Task 7: Viewer navigation and Views

**Files:**
- Modify: `crates/alidian-core/src/camera.rs`, `crates/alidian-core/src/session.rs`
- Create: `crates/alidian-core/src/{nav.rs,views.rs}`, `crates/alidian-render/src/{viewcube.rs,grid.rs}`, `apps/web/src/components/ViewBar.tsx`
- Test: `crates/alidian-core/tests/nav.rs`, `apps/web/tests/views.spec.mjs`

**Interfaces:**
- Produces: `nav::Style { Orbit, Fly, TopDown }`, `Session::pointer(&mut self, ev: PointerEvent)`, `Session::wheel(&mut self, x: f32, y: f32, delta: f32, mods: u8)`. `PointerEvent { kind: Down|Move|Up, x: f32, y: f32, button: u8, mods: u8, view: u8 }`.
- Produces: commands `view.top`, `view.bottom`, `view.front`, `view.back`, `view.left`, `view.right`, `view.iso`, `view.fit`, `view.toggle_ortho`, `nav.orbit`, `nav.fly`, `nav.topdown`, `view.split` (`args: {"count": 1|2|3|4}`), `view.link` (toggle).
- Produces: `views::Layout` with up to four viewports; linked views share `target` and scale. `Session::viewports() -> &[Viewport]`.
- Zoom is toward the point under the cursor (depth read from the pick buffer once Task 9 lands; until then toward the target plane). Orbit pivots on the picked point. Preset changes animate over 250 ms.

- [ ] Step 1: Tests: `top_view_looks_down_z`, `zoom_to_cursor_keeps_cursor_point_fixed`, `linked_views_share_target`, `fly_moves_along_view_direction`, `ortho_toggle_keeps_apparent_size_at_target`.
- [ ] Step 2: Implement; view cube and ground grid drawn by the renderer.
- [ ] Step 3: `views.spec.mjs`: run `view.top`, `view.split {count:4}`; screenshots differ from each other and are not blank.
- [ ] Step 4: Commit, push.

### Task 8: Colour modes and cloud look

**Files:**
- Create: `crates/alidian-core/src/{color.rs,ramp.rs}`, `crates/alidian-render/src/{edl.rs,shaders/edl.frag,lut.rs}`, `apps/web/src/components/{LookPanel.tsx,RampEditor.tsx}`
- Test: `crates/alidian-core/tests/color.rs`

**Interfaces:**
- Produces: `color::Mode { Rgb, Intensity, Height, Class, Return, Distance, Single }` (frame time and label modes arrive with the Annotation block), commands `color.mode` (`{"mode": "..."}`), `color.ramp` (`{"name": "..."}`), `look.point_size`, `look.point_shape`, `look.edl` (`{"strength": 0..2}`), `look.theme`.
- Produces: `ramp::Ramp { name: String, stops: Vec<(f32, [u8; 3])> }`, `Ramp::sample(t: f32) -> [u8; 3]`, `Ramp::lut() -> [[u8; 4]; 256]`; built-in ramps `Viridis`-like, `Terrain`, `Heat`, `Grey`, written as stop lists in this file; user ramps saved in settings.
- Range for Intensity and Height comes from the scene's 2nd to 98th percentile, overridable.
- The aux vertex word packs `intensity:u16 | class:u8 | ret:u8`; the shader chooses by a mode uniform and reads ramps and class colours from 256x1 textures.

- [ ] Step 1: Tests: `ramp_sample_clamps_outside_0_1`, `ramp_with_one_stop_is_constant`, `ramp_stops_are_sorted_on_insert`, `percentile_range_of_constant_data_is_not_zero_width`.
- [ ] Step 2: Implement modes, ramp editor, eye-dome shading as a post pass on a depth texture.
- [ ] Step 3: Commit, push.

### Task 9: Picking and Measurement

**Files:**
- Create: `crates/alidian-core/src/{pick.rs,measure.rs,tool.rs}`, `crates/alidian-render/src/overlay.rs`, `apps/web/src/components/MeasurePanel.tsx`
- Test: `crates/alidian-core/tests/measure.rs`

**Interfaces:**
- Produces: `pick::pick(session: &Session, view: u8, x: f32, y: f32, radius_px: f32) -> Option<Hit>` with `Hit { world: [f64; 3], scene: u32, node: u32, point: u32, index: u32 }`: CPU search over loaded nodes, nearest to the ray within `radius_px`, front-most first.
- Produces: `measure::Measure { id: u64, kind: Kind, points: Vec<[f64; 3]>, name: String }`, `Kind { Point, Distance, Path, Area, Height, Angle, Slope }`, `Measure::values(&self) -> Values { length, horizontal, vertical, area, angle_deg, slope_pct }` (fields `Option<f64>`).
- Produces: `trait tool::Tool { fn pointer(&mut self, s: &mut Session, ev: &PointerEvent) -> bool; fn key(&mut self, s: &mut Session, chord: &str) -> bool; fn overlay(&self, s: &Session, out: &mut Overlay); }`, commands `tool.select`, `measure.point`, `measure.distance`, `measure.path`, `measure.area`, `measure.height`, `measure.angle`, `measure.slope`, `measure.delete`, `measure.clear`.
- Area is the 3D polygon area by Newell's method plus its horizontal projection. Units and decimals come from settings.

- [ ] Step 1: Tests: `distance_3_4_5`, `path_length_sums_segments`, `area_of_unit_square_is_one_at_any_tilt`, `angle_of_right_corner_is_90`, `slope_of_1_in_10_is_10_percent`, `height_ignores_horizontal_offset`, `pick_returns_front_most_point`.
- [ ] Step 2: Implement; overlay draws lines, handles and value labels.
- [ ] Step 3: Commit, push.

### Task 10: Clipping

**Files:**
- Create: `crates/alidian-core/src/clip.rs`, `apps/web/src/components/ClipPanel.tsx`
- Modify: `crates/alidian-render/src/shaders/points.vert`
- Test: `crates/alidian-core/tests/clip.rs`

**Interfaces:**
- Produces: `clip::Clip { id: u64, shape: Shape, keep: Keep, on: bool }`, `Shape { Box { center, half, yaw }, Slab { point, normal, thickness }, Polygon { ring: Vec<[f64; 2]>, z: Option<(f64, f64)> }, Height { min, max } }`, `Keep { Inside, Outside }`, `clip::contains(clips: &[Clip], p: [f64; 3]) -> bool` (a point is shown when it passes every enabled clip).
- Shader limit: 4 boxes, 4 slabs, 1 height range on the GPU; polygons are applied on the CPU at node upload and reapplied when the polygon changes.
- Commands `clip.box`, `clip.slab`, `clip.polygon`, `clip.height`, `clip.toggle`, `clip.invert`, `clip.delete`, `clip.clear`.

- [ ] Step 1: Tests: `box_inside_and_outside`, `rotated_box`, `slab_thickness`, `concave_polygon`, `stacked_clips_intersect`, `disabled_clip_is_ignored`.
- [ ] Step 2: Implement. Step 3: Commit, push.

### Task 11: Export

**Files:**
- Create: `crates/alidian-core/src/export/{mod.rs,las.rs,ply.rs,pcd.rs,xyz.rs}`, `apps/web/src/components/ExportDialog.tsx`
- Modify: `crates/alidian-wasm/src/importer.rs` (the worker streams the export)
- Test: `crates/alidian-core/tests/export.rs`

**Interfaces:**
- Produces: `trait export::PointSink { fn write(&mut self, origin: [f64; 3], pts: &Points) -> Result<(), IoError>; fn finish(self: Box<Self>) -> Result<(), IoError>; }`, `export::create(writer: Box<dyn WriteSeek>, format: Format, info: &SourceInfo) -> Result<Box<dyn PointSink>, IoError>`.
- Export walks every node of the scene (not just loaded ones), applies the enabled clips, and writes in the source's coordinates. LAS output is 1.4, format 7 when RGB exists, else 6. Screenshot export is a PNG of the current view at 1x or 2x.

- [ ] Step 1: Tests: `las_export_reads_back_identical`, `ply_export_reads_back_identical`, `pcd_export_reads_back_identical`, `xyz_export_reads_back_within_1e-3`, `export_applies_clips`, `export_of_zero_points_writes_a_valid_empty_file`.
- [ ] Step 2: Implement. Step 3: Commit, push.

### Task 12: Shell, panels and deploy

**Files:**
- Create: `crates/alidian-core/src/layout.rs`, `apps/web/src/components/{Dock.tsx,Toolbar.tsx,StatusBar.tsx,SettingsDialog.tsx,KeysDialog.tsx,icons.tsx}`, `apps/web/src/app/globals.css`
- Test: `crates/alidian-core/tests/layout.rs`, `apps/web/tests/tour.mjs`

**Interfaces:**
- Produces: `layout::Dock` (a tree of `Split { dir, ratio, a, b }` and `Tabs { panels, active }`), commands `layout.move`, `layout.resize`, `layout.save`, `layout.load`, `layout.reset`; saved named layouts in settings. Settings persist to `localStorage` under `alidian-settings`.
- Visual identity: dark-first, dense, own glyph set, light theme available.

- [ ] Step 1: Tests: `moving_a_panel_keeps_every_panel_exactly_once`, `closing_last_tab_collapses_the_split`, `ratios_stay_between_0_1_and_0_9`, `saved_layout_round_trips`.
- [ ] Step 2: Implement dock, toolbar, status bar, settings and key dialogs.
- [ ] Step 3: `tour.mjs` shoots the main states in both themes.
- [ ] Step 4: Vercel project, deploy, live link. Commit, push.

### Task 13: Large files and sequence scenes

**Files:**
- Create: `crates/alidian-core/src/octree/{bucket.rs,store.rs}`, `crates/alidian-core/src/io/{kitti.rs,nuscenes.rs}`, `crates/alidian-core/src/sequence.rs`, `crates/alidian-wasm/src/opfs.rs`, `apps/web/src/engine/opfs.ts`
- Test: `crates/alidian-core/tests/{bucket.rs,sequence.rs}`

**Interfaces:**
- Produces: `trait store::ChunkStore { fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError>; fn append(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError>; fn get(&self, key: &str) -> Result<Vec<u8>, IoError>; fn remove(&mut self, key: &str) -> Result<(), IoError>; }` with `MemStore` for tests and an OPFS store in the worker.
- Produces: `bucket::build_out_of_core(src, store, opts, progress) -> Result<Octree, IoError>`: count pass on a 64³ grid, merge cells into buckets of at most 2,000,000 points, distribute pass to bucket files, per-bucket octree, then upper levels sampled from bucket roots. Used when the source has more than 20,000,000 points; output format is identical to `octree::build`.
- Produces: a scene cache keyed by file name, size and modified time, so reopening a scan skips the build.
- Produces: `sequence::Sequence { frames: Vec<Frame>, cameras: Vec<Camera>, has_poses: bool }`, `Frame { time: f64, pose: Option<DMat4>, points: Points, images: Vec<ImageRef> }`, readers `kitti::open_raw`, `kitti::open_tracking`, `kitti::open_object`, `nuscenes::open`, each taking a `&dyn Folder` (`fn read(&self, path: &str) -> Result<Vec<u8>, IoError>`, `fn list(&self, dir: &str) -> Vec<String>`).
- Commands `frame.next`, `frame.prev`, `frame.goto`, `frame.accumulate` (`{"count": n}`), refused with a clear message when `has_poses` is false.

- [ ] Step 1: Tests: `out_of_core_matches_in_memory_point_set`, `bucket_never_exceeds_limit_unless_one_cell_does`, `store_failure_surfaces_as_error`, `kitti_calibration_projects_known_point`, `kitti_oxts_first_pose_is_identity`, `nuscenes_tables_resolve_tokens`, `sequence_without_poses_refuses_accumulate`.
- [ ] Step 2: Implement. Step 3: Commit, push.

---

## Self-review notes

- Spec coverage: Import (3, 5, 13), Viewer (2, 7), Views (7), Colour modes (8), Measurement (9), Clipping (10), Export (11), Layout and Shortcuts + commands and Look of the cloud (6, 8, 12). Rules + templates, label and frame-time colour modes, the `.alidian` project file and the demo scene belong to the Drawing, Annotation and Workflow plans.
- The 90% Rust count is run after Task 12 and reported.
