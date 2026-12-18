# Alidian civil blocks (spec section 10): design

Date: 2026-12-14. Status: decided by the builder. The owner handed every decision over ("Decide everything yourself which you think the best way to do and keep building through plan 10") and asked for no check-ins. This document answers spec section 10 ("Each gets its own short design") for all six blocks at once, because they share one architecture. Each block still gets its own plan.

## 1. Intent

Turn Alidian from a labeling tool into a survey workbench on the same clouds, drawings and project file: clean and place the clouds, make terrain from them, measure earthworks and engineering quantities, check what was built against what was designed, pull objects out of the points, and follow a site over time. Same rules as the first build: about 90% Rust, Rust decides and TypeScript displays, no logins, browser app, open formats, a panic in WebAssembly is a bug.

## 2. Order

Processing, Terrain, Engineering, Inspection, Extraction, Tracking. Each block needs the one before it: classes and placement feed the terrain; the terrain feeds quantities; quantities and surfaces feed inspection; classes and surfaces feed extraction; all of it feeds tracking over time.

## 3. Architecture (shared by every block)

**Where the work runs.** Analyses need every point of a cloud, not the parts the view has loaded. Every point already lives in the cloud's import worker: in memory for small clouds, in the browser's private file storage (OPFS) for large ones. So every analysis runs in Rust inside that worker, chunk by chunk, with progress, never on the page's thread. One analysis at a time per cloud. The worker answers with an outcome; the engine (on the page) turns it into what the user sees.

**One analysis model.** `alidian-core/src/analysis/`:
- `Job`: a serde enum, one variant per analysis with its parameters (cell size, thresholds, the polygon or line it works within, the other cloud it compares with). Jobs are plain data, so a job is also what the project file remembers about a result, to run it again.
- `Cloud`: what an analysis reads: every point in chunks, in world coordinates, with its class, intensity, colour and original index. Implemented over in-memory chunks and over the store.
- `Outcome`: what comes back: point updates (new classes or colours by original index), grids, lines, tables, charts, a transform, and a message.
- `Grid`: a raster over the plan (origin, cell, columns, rows, one f32 a cell, NaN where nothing is known) with sampling, statistics and ESRI ASCII grid export. DTM, DSM, slope, cut and fill, deviation and change are grids.

**What comes back, and where it goes.**
- Point updates are written into the cloud by the worker itself (it owns the points), so the Class colour mode, clipping by class and LAS export see them; the engine drops its copies of the changed parts and loads them again. The previous values are kept so the update is one undoable step.
- Grids are kept by the engine as results and drawn in the 3D view as a coloured surface (a mesh over the cells, coloured with the existing ramps, with a legend), and exported as ESRI ASCII grids.
- Lines (contours, breaklines, profiles' alignments, curbs, wires, streams) become drawn objects with a label (new label classes: Contour, Breakline, Curb, Wire, Stream, ...), so editing, undo, the project file, GeoJSON and DXF export reach them unchanged.
- Tables (volumes, stockpiles, deviations, verticality, flatness, clearance, progress) are results shown in the Results panel and saved as CSV. Charts (profiles, sections, histograms) use the existing chart widget.
- A transform (registration, georeferencing) is applied by the worker re-indexing the cloud with it, so every place that reads world coordinates stays right.

**The project file.** Results are kept with their job. Lines are objects. Tables and charts are kept whole. Grids are kept when they are small (at most 1,000,000 cells, as base64 f32); larger grids keep only their job and are worked out again when the cloud is open.

**Panels.** One Survey panel with the six blocks as a choice at its top, each block's tools and their settings below; one Results panel listing results (show, hide, export, delete, run again). Every tool says what it needs (a cloud, a ground class, a selected polygon, a second cloud) when it is missing.

**Algorithms are Alidian's own**, in Rust, written for this project: no third-party source is pasted in. A published crate may be a dependency when its licence is permissive and it builds for WebAssembly.

## 4. The blocks

**Processing.** Denoising: statistical outlier removal over neighbours in a voxel grid, noise marked as class 7 (low noise), with a Hide noise switch. Classification: ground by a progressive morphological filter (class 2); above ground by height over that ground: low, medium and high vegetation (classes 3, 4, 5) or buildings (class 6) where the neighbourhood is planar. Registration: iterative closest point between two open clouds (point to plane, on a voxel subsample), its transform and fit shown, applied on request. Georeferencing: control points picked in the cloud and typed (or pasted) target coordinates, solved as a similarity transform (rotation, translation, scale) with residuals per point, applied on request. Colorization: from an orthophoto (an image with its world file, decoded by the page) by each point's place in plan.

**Terrain.** DTM: ground points into a grid (lowest point a cell, gaps filled from neighbours up to a set distance), drawn breaklines burned in. DSM: highest non-noise point a cell. Contours: marching squares over the DTM at a minor and major interval, as labelled lines with their elevation. Breaklines: sharp changes of slope in the DTM traced as lines.

**Engineering.** Profiles along a selected line (the DTM and the cloud near the line), as a chart and CSV. Cross-sections across a line every set distance and width. Volumes within a polygon against a level or another surface: cut, fill, net, areas. Stockpiles: each polygon's pile above a base fitted to its edge. Cut-fill: one surface against another as a grid of differences. Slope (and aspect) as a grid. Drainage: sinks filled, D8 flow and accumulation, streams above a threshold as lines. Flood: the area and volume under a water level, connected to a chosen place or everywhere.

**Inspection.** As-built and deviation: each point's signed distance to a reference (a plane fitted or typed, another cloud's surface, a grid), a Deviation colour mode with a tolerance, statistics and a histogram. Deformation and settlement: one epoch against another as height change per cell, and vertical change at marked places. Verticality: a column of points' fitted axis, its tilt and offset. Flatness: a floor polygon's fitted plane, deviations and F-numbers along sample lines. Clearance: the least distance between points and a drawn line or surface, and height above ground along a path. Encroachment: points standing inside a drawn zone above a height, gathered into boxes. Pavement: cross-slope and rutting across a road line, and a roughness figure along it. Overbreak: a tunnel's design radius along its line against the scan, section by section.

**Extraction.** Inventory: poles, signs and trees found as standing clusters, made labelled boxes with height and width. Curbs: height steps along the ground traced as lines. Powerlines: wires found as long thin clusters high above ground, fitted as catenaries between their ends, with sag. Scan-to-BIM: planes found in building points (walls, floors, roofs) made labelled polygons, exported as OBJ and DXF.

**Tracking.** Progress: per zone polygon, the share of a design surface (or a previous scan) the new scan reaches within a tolerance. Change detection: one cloud against another, each point's distance to the other, classes for added, removed and unchanged, clusters of change as boxes. Reports: a printable report of the project made by Rust as HTML (clouds, results, tables, charts, views), opened in a new window to print or save as PDF.

## 5. Non-goals and limits

- No IFC export (OBJ and DXF instead); no trained models (the proposer slot stays).
- Analyses run on one cloud at a time in its worker; a comparison between two clouds reads the other cloud's points through the engine, subsampled to at most 2,000,000 points.
- Grids are capped at 16,000,000 cells; a finer cell over a bigger area is refused with the size it would need.
- Test data is synthetic or public (used locally, never committed), as before.

## 6. Done means

Each block: its features working on synthetic data with Rust tests that pin the numbers (volumes of known shapes, slopes of known planes, a known transform recovered), at least one browser journey, the Rust share counted, the tour updated, pushed, and a fresh final review with one fix pass.
