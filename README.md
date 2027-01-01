# Alidian

**Inspect, measure, classify, and annotate large LiDAR point clouds directly in the browser — with zero uploads and an optional MCP server for AI agents.**

Alidian replaces heavy desktop installs and slow cloud round-trips with a Rust + WebAssembly engine and WebGL2 octree renderer running entirely on your computer. It is built for surveyors, civil engineers, 3D annotation teams, and robotics engineers who need to open multi-million-point scans immediately, extract accurate measurements and terrain models, and export standard GIS/CAD deliverables.

![Alidian workbench showing a 3,081,617-point Golden Gate Bridge south tower LiDAR scan coloured by semantic label with 382 3D annotations, ViewCube, Look panel, Draw panel, and Files panel in dark theme.](docs/images/hero-golden-gate.png)

*Golden Gate Bridge south tower tile (3,081,617 points, LAS) loaded locally with 382 drawn annotations, semantic label colouring, and Eye-Dome Lighting depth shading.*

---

## Visual Preview

![Animated orbit around the Golden Gate Bridge south tower point cloud rendered with WebGL2 in Alidian.](docs/images/walkthrough.gif)

*Real-time WebGL2 orbit around the 3.1M-point Golden Gate Bridge tile. Octree level-of-detail streaming keeps navigation responsive while staying 100% local in the browser.*

| Terrain Modelling & Elevation Profiles | Multi-View Measurement (Light Theme) |
| --- | --- |
| ![Taal town and river 4.96M-point LiDAR tile classified and converted to a 500x500 DTM surface with contour lines, a valley cross-section line, Survey terrain tools, and an elevation profile chart in the Results panel.](docs/images/terrain-dtm-contours.png) | ![Four linked views of the Golden Gate Bridge south tower in light theme showing perspective, top, front, and right orthographic projections with live 215.010 m height and 240.000 m distance measurements.](docs/images/four-views-light.png) |
| *Real 4.96M-point Taal town and river LAZ tile: ground classification, 500 × 500 DTM with the Terrain ramp, contours, and an 839.99 m cross-section profile plot.* | *Four linked views (3D, Top, Front, Right) in light theme with live height and distance measurements synced across every viewport.* |

| 3D Annotation & Vehicle Inspection | Box Clipping & AI Agent Control (MCP) |
| --- | --- |
| ![Top-down orthographic close-up of the Golden Gate Bridge roadway deck with boxed vehicles, lane lines, safety nets, a selected car box, Labels grid, and Attributes panel.](docs/images/annotation-deck-closeup.png) | ![Golden Gate Bridge south tower sliced by an interactive 3D clip box alongside the Agents panel showing Look only, Work, and Full control permission levels and Watch agents work toggles.](docs/images/clip-and-agents.png) |
| *Deck-level annotation close-up: boxed vehicles, lane geometry, painted point classes, taxonomy grid, and per-object attributes.* | *Interactive 3D clip box slicing the bridge span, paired with the Agents panel for connecting local AI agents via `alidian-mcp`.* |

---

## Key Features

### Local-First Rendering & Exploration
- **Runs entirely on your machine:** Point clouds never leave your computer. A Rust/WASM octree engine streams multi-million-point files into a WebGL2 renderer with Eye-Dome Lighting (EDL), round or square points, gap filling, and adjustable point budgets.
- **Broad format support:** Opens **LAS**, **LAZ**, **PLY**, **PCD**, **E57**, and delimited text (**XYZ, TXT, CSV, PTS, ASC**), plus **KITTI** and **nuScenes** recording folders with camera photos.
- **Flexible visualization:** Colour by true colour (RGB), intensity, height, ASPRS class, return number, distance, single colour, painted labels, deviation, or change. Includes five built-in ramps (*Spectrum*, *Terrain*, *Heat*, *Diverging*, *Grey*) and a custom ramp editor.
- **Linked multi-view & clipping:** Split the canvas into 1–4 synchronized views (perspective, top, front, right), isolate regions with box, slab, or height clips, toggle dark or light themes, and work across up to **6 project tabs** saved in the browser. Touch gestures are supported on tablets such as iPad.

### Survey, Terrain & Civil Engineering
All six tool blocks live in the **Survey** panel and write structured tables, grids, and charts to **Results**:

- **Processing:** Class summaries, statistical denoising, progressive morphological ground classification, ICP cloud-to-cloud registration, control-point georeferencing, orthophoto colourisation (PNG/JPEG with world file), and coordinate system conversion (**PRS92 / PTM zones 1–5**, **WGS 84 / UTM 51N**, **EGM2008** and ellipsoidal heights — see [docs/coordinates.md](docs/coordinates.md)).
- **Terrain:** Bare-earth DTMs (with breakline burn-in and gap filling), DSMs, major/minor contour lines, and slope-turn breakline tracing.
- **Engineering:** Elevation profiles, cross-sections, cut/fill and volumes (against a level or second surface), stockpile calculations, slope/aspect grids, drainage/stream tracing, and flood area/volume analysis.
- **Inspection:** Deviation heatmaps and histograms, settlement/change comparison, column verticality, floor flatness (FF/FL), clearance, encroachment, pavement cross-fall/rutting, and tunnel overbreak.
- **Extraction:** Poles, signs, and trees inventory, curb tracing, powerline catenary fitting, and planar surface extraction (walls, floors, roofs exported as OBJ or DXF).
- **Tracking:** Progress against a design surface, point-level change detection between scans, and printable single-page HTML/PDF project reports.

### Measurement, Annotation & Team Workflow
- **Precision measurement:** Point coordinates, distances, multi-segment paths, areas, vertical heights, angles, and slopes in metric or imperial units, exported as CSV.
- **Vector drawing & 3D labeling:** Draw polylines, polygons, arcs, splines, and 3D cuboids with corner/midpoint/line/point/ground snapping. Paint semantic point labels with brush, lasso, or box tools.
- **Validation & review roles:** Built-in checks flag box/label issues. Split large sites into **Lead / Annotator / Reviewer** tasks with pinned review comments, metrics, and named undo history.
- **Exports:** Write clouds (LAS, PLY, PCD, text), drawings (GeoJSON, DXF, OBJ), measurements/tables (CSV), KITTI object/tracking label files for recordings, 1×/2× viewport snapshots, and printable reports.

### Optional AI Agent Control (MCP)
- **`alidian-mcp`** lets Claude Code, Antigravity, Cursor, VS Code, Gemini CLI, Codex, or any MCP client drive your open Alidian tab over `127.0.0.1` — nothing is uploaded.
- Choose a permission level (**Look only**, **Work**, or **Full control**), restrict readable/writable folders, inspect every step in the processing log, watch actions animate live in the viewport, and restore automatic project checkpoints. See [docs/mcp.md](docs/mcp.md).

### Verified Engine Accuracy
Measured against synthetic ground truth and the public ISPRS filter benchmark ([docs/validation-report.md](docs/validation-report.md)):
- **Volume integration:** Within **0.005%** on a synthetic cone stockpile and **0.014%** on a triangular prism (0.25–1 m cells, with and without ±3 cm noise).
- **Ground classification:** **5.91%** mean total error (kappa **80.67%**) across all 15 ISPRS reference samples (384,955 hand-labelled points) using default settings — second lowest of nine beside the eight filters of the 2003 comparison.

---

## How It Works

1. **Drop a scan into the browser**
   Drag a LAS/LAZ, PLY, PCD, E57, XYZ/CSV/TXT/PTS file (or a KITTI/nuScenes folder) onto the window, or open a saved `.alidian` project. Alidian indexes the file into a local octree without uploading a byte.
2. **Inspect & slice**
   Orbit, fly, or pan in map mode. Switch colour modes and ramps, enable depth shading, split into up to four linked views, or carve through structures with a clip box, slab, or height range.
3. **Measure, classify & model**
   Take distances, heights, areas, and slopes directly on the cloud. Use the **Survey** panel to denoise, classify bare ground, build a DTM/DSM, extract contours, cut valley or road profiles, run inspections, or compare scans over time.
4. **Draw, paint & validate**
   Trace lanes, breaklines, zones, and 3D object boxes with snapping, or paint point classes directly with brush, lasso, and box tools. Track attributes, run validation checks, and manage review feedback.
5. **Export deliverables (or automate with an agent)**
   Save classified clouds (LAS/PLY/PCD/text), GIS/CAD geometry (GeoJSON/DXF/OBJ), CSV tables, KITTI labels, high-resolution images, or a printable PDF report. Repeat workflows across scans with MCP recipes via `alidian-mcp`.

---

## Technical Overview

Alidian separates all geometry, file parsing, analysis, and session state into pure Rust, leaving the web app as a thin rendering shell.

```text
apps/web/ (Next.js 16, React 19, TypeScript, Tailwind CSS 4, Zustand)
   │  forwards input events & renders UI described by engine topics
   ▼
crates/alidian-wasm/   (wasm-bindgen bridge, Web Worker importer, OPFS helpers)
   ├── crates/alidian-core/    (formats, octree/LOD, camera, CRS, commands,
   │                            analysis, drawing, annotation, workflow, state)
   └── crates/alidian-render/  (glow WebGL2 renderer: points, EDL, overlays, surfaces)

crates/alidian-mcp/    (standalone Rust binary: stdio/HTTP MCP <-> 127.0.0.1 WS <-> browser tab)
```

### Repository Layout

| Path | Description |
| --- | --- |
| `crates/alidian-core` | Pure Rust engine: readers/writers, octree & LOD, camera, CRS, measurements, drawing, annotation, survey/civil analysis, workflow, and session state. Tested natively. |
| `crates/alidian-render` | WebGL2 renderer built with `glow` (point splatting, EDL depth shading, vector overlays, lit terrain surfaces). |
| `crates/alidian-wasm` | WebAssembly bindings and browser integration layer (the only surface `apps/web` calls). |
| `crates/alidian-mcp` | Local MCP server binary connecting AI agents to open Alidian tabs over stdio or HTTP. |
| `apps/web` | Thin Next.js 16 shell that mounts the canvas, docks panels, and forwards user input. |
| `docs/` | Detailed guides ([MCP](docs/mcp.md), [Coordinates](docs/coordinates.md), [Validation](docs/validation-report.md)), specs, plans, and README images. |
| `scripts/` | Build and test helpers for WSL/Windows Cargo, WASM packaging, and `alidian-mcp` binaries. |

### Quick Start (Web App)

The compiled WebAssembly bundle is checked into the repo, so you can run the workbench without installing Rust.

**Prerequisites:** Node.js 20+ and npm.

```bash
cd apps/web
npm install
npm run dev
```

Open [http://localhost:5190](http://localhost:5190) and drop any supported point cloud onto the page.

To run the production build locally:

```bash
npm run build   # from repo root, or inside apps/web
npm --prefix apps/web run start
```

### Rust Engine & MCP Development

Rust builds run inside WSL/Linux (from Windows Git Bash, prefix with `bash scripts/win.sh`):

```bash
# Run core unit & integration tests
bash scripts/wsl-cargo.sh test -p alidian-core

# Rebuild the WebAssembly module (add --dev for a fast unoptimised build)
bash scripts/build-wasm.sh

# Build alidian-mcp binaries for Windows and Linux
bash scripts/build-mcp.sh

# Windows Git Bash shortcuts
bash scripts/win.sh cargo test -p alidian-core
bash scripts/win.sh wasm
bash scripts/win.sh mcp
```

### End-to-End Tests & Validation

```bash
# Playwright browser tests (uses Microsoft Edge by default on Windows; set PW_CHANNEL=chrome/chromium elsewhere)
npm run test:e2e

# Type-check the web app
npm --prefix apps/web run typecheck

# Reproduce accuracy checks (synthetic shapes + ISPRS benchmark)
bash scripts/validation-data.sh
bash scripts/wsl-cargo.sh run --release -p alidian-core --example validate -- synthetic
```

---

## Further Documentation

- [AI agents & MCP setup (`docs/mcp.md`)](docs/mcp.md) — installation, permissions, Watch mode, checkpoints, multi-tab isolation, and HTTP mode.
- [Coordinate systems (`docs/coordinates.md`)](docs/coordinates.md) — PRS92/PTM, WGS 84/UTM 51N, EGM2008 geoid heights, and LAS WKT/GeoTIFF record handling.
- [Validation report (`docs/validation-report.md`)](docs/validation-report.md) — synthetic volume checks and full ISPRS 15-sample ground classification results.

---

All rights reserved.
