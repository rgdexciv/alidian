/* tslint:disable */
/* eslint-disable */

export class Engine {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Another tab holds alidian-mcp: said once, shown in the Agents panel.
     */
    agent_busy(text: string): void;
    /**
     * Put a message on the status line, for what only the page did.
     * One call from an agent, carried by the page from alidian-mcp; the
     * engine's reply (JSON). The engine decides everything; the page only
     * carries out what the reply plans (a picture, an export, an opening).
     * The tool, its arguments as JSON text and the agent's name: arguments
     * over the tool's limit are refused by their length, before they are read.
     * `who` is the agent's connection as alidian-mcp tells it: agents are
     * told apart by it, not by the name they give.
     */
    agent_call(tool: string, args: string, agent: string, who?: string | null): string;
    /**
     * The agents alidian-mcp says are connected; none when its socket closes.
     */
    agent_connected(names: string[]): void;
    /**
     * How a step the page carried out ended.
     */
    agent_done(step: number, ok: boolean, message: string): void;
    /**
     * "" while agents may go on; else why not (switched off, or stopped).
     */
    agent_gate(): string;
    /**
     * The cloud `scene` came from the files of an agent's opening `step`.
     */
    agent_opened(step: number, scene: number): void;
    /**
     * Whether the tab is hidden.
     */
    agent_page(hidden: boolean): void;
    /**
     * Run a command for the agent whose opening `step` is (logged as theirs).
     */
    agent_run(step: number, id: string, args: string): string;
    /**
     * An analysis came back from its worker, with the cloud's index when a
     * move built it again; a reply that cannot be read is said.
     */
    analysis_done(job: number, outcome: string, tree?: Uint8Array | number[] | null): void;
    /**
     * An analysis could not be done in its worker.
     */
    analysis_failed(job: number, why: string): void;
    /**
     * The image to hand the worker with an analysis (an orthophoto), by name.
     */
    analysis_image(job: number): string | undefined;
    /**
     * How far an analysis has come in its worker, 0 to 1.
     */
    analysis_progress(job: number, value: number): void;
    /**
     * Draw `frames` frames back to back, waiting for the GPU after each.
     * The caller times this to get the raw cost of a frame, free of vsync.
     */
    bench_draw(frames: number): void;
    /**
     * Show a made-up terrain of `n` points in 64 buffers, for timing.
     */
    bench_fill(n: number): void;
    /**
     * Turn the camera a little every frame.
     */
    bench_spin(on: boolean): void;
    /**
     * The clips as JSON, to hand to `Importer.export`.
     */
    clips_json(): string;
    context_lost(): void;
    context_restored(): void;
    /**
     * The project's coordinate system as JSON, for a cloud's worker to label
     * an export with; empty without one.
     */
    crs_export(): string;
    /**
     * The file was read: open it as a scene. Returns the scene's id.
     * A file's coordinate system records (JSON from `Importer.crs_records`),
     * handed over before `job_ready` so the cloud's opening can say what they
     * state. Records that cannot be read count as none.
     */
    crs_file_records(name: string, records: string): void;
    /**
     * Where a panel dragged over part of the layout would land: "left",
     * "right", "top", "bottom", or "tab" for the target's own stack.
     */
    static dock_side(x: number, y: number, w: number, h: number, tabbable: boolean): string;
    /**
     * Every drawn object as an ASCII DXF, its coordinate system said in comments.
     */
    drawing_dxf(): string;
    /**
     * Every drawn object as GeoJSON, in the project's coordinate system (its note names it).
     */
    drawing_geojson(): string;
    /**
     * The drawing's polygons as an OBJ file.
     */
    drawing_obj(): string;
    /**
     * Work in a project for the calls that follow, until `leave`: a project's
     * own file readers and workers report this way. False (and nothing
     * changes) when it is no longer open.
     */
    enter(project: number): boolean;
    /**
     * Draw one frame. `time_ms` is the animation-frame timestamp.
     */
    frame(time_ms: number): void;
    /**
     * Draw one frame with no effect of an agent's work in it, for a picture.
     */
    frame_clean(time_ms: number): void;
    /**
     * Draw one frame of a project (in front or not) with no effect of an
     * agent's work in it, for a picture of that project.
     */
    frame_clean_in(project: number, time_ms: number): void;
    frame_failed(index: number): void;
    /**
     * The tree of a frame, from `Sequencer.frame`. Returns its scene.
     */
    frame_ready(index: number, tree: Uint8Array | number[]): number;
    /**
     * Frames to read now, by index. Each must be answered with
     * `frame_ready` or `frame_failed`.
     */
    frames_wanted(): Uint32Array;
    /**
     * The project in front.
     */
    front(): number;
    job_begin(name: string): number;
    /**
     * Begin reading a file of `bytes` bytes; -1 when it is open here already (said, and brought into view).
     */
    job_begin_file(name: string, bytes: number): number;
    /**
     * A job that made no scene, such as an export, finished.
     */
    job_done(job: number, note: string): void;
    job_fail(job: number, message: string): void;
    /**
     * How a text file's columns were read (JSON from `Importer.layout`).
     */
    job_layout(job: number, layout: string): void;
    /**
     * Say something about a finished file beside it, such as how it was indexed.
     */
    job_note(job: number, note: string): void;
    job_progress(job: number, value: number): void;
    job_ready(job: number, name: string, tree: Uint8Array | number[], points: number, format: string, warnings: string[]): number;
    /**
     * Projects to keep in the browser again: they changed and stopped changing.
     */
    keep_wanted(): Uint32Array;
    /**
     * A project as the browser keeps it.
     */
    kept(project: number): string;
    /**
     * A key went down. `mods` is Ctrl 1, Alt 2, Shift 4, Meta 8; `typing`
     * says a text field has the focus. True when the key was used.
     */
    key(key: string, code: string, mods: number, typing: boolean): boolean;
    /**
     * A label export ("kitti", "kitti_tracking", "nuscenes" or "classes")
     * as one zip archive; what it holds is said in the status line.
     */
    label_files(kind: string): Uint8Array;
    /**
     * Where each label sits this frame: x, y in canvas pixels and 1 or 0 for
     * shown or hidden, three numbers per label, in the order of `label_texts`.
     */
    label_places(): Float32Array;
    /**
     * The text of each label.
     */
    label_texts(): string[];
    /**
     * The label list, as a file of its own.
     */
    labels_json(): string;
    /**
     * Open a label list in place of this one; a refusal is said. False then.
     */
    labels_open(text: string): boolean;
    /**
     * Files with more points than this are indexed in parts.
     */
    large_above(): number;
    leave(): void;
    /**
     * Every measurement as a comma-separated table.
     */
    measures_csv(): string;
    /**
     * Merge returned packages (a JSON list of their texts) into the main
     * file; what happened is said on the status line, a refusal too.
     */
    merge_packages(texts: string): void;
    /**
     * Every task's metrics and the total, as CSV.
     */
    metrics_csv(): string;
    constructor(canvas: HTMLCanvasElement);
    node_failed(scene: number, node: number): void;
    node_load(scene: number, node: number, bytes: Uint8Array | number[]): void;
    /**
     * Nodes to fetch now, as `scene, node` pairs, most important first.
     * Each must be answered with `node_load` or `node_failed`.
     */
    node_wanted(): Uint32Array;
    /**
     * One task as a package file for its annotator (the Lead's).
     */
    package_json(task: string): string;
    /**
     * The painted classes of a scene's points as a point export in
     * `format` writes them; empty when nothing is painted there.
     */
    painted_codes(scene: number, format: string): Uint8Array;
    /**
     * The pointer did something over the canvas. `kind` is 0 for down, 1 for
     * move, 2 for up; `x`, `y` are canvas pixels from the top left;
     * `button` and `buttons` are the browser's own numbers.
     */
    pointer(kind: number, x: number, y: number, button: number, buttons: number, mods: number): void;
    /**
     * Everything drawn and measured, as the text of a `.alidian` project file.
     */
    project_json(): string;
    /**
     * Open a project the person chose, as one step Undo can take back. A
     * refusal is said on the status line; false then.
     * Opened into the tab in front when that holds nothing, else into a tab
     * of its own; a file open already is brought in front.
     */
    project_open(text: string, file?: string | null): boolean;
    /**
     * An agent opens a project file: into its own tab when empty, else a new tab it works in.
     */
    project_open_agent(text: string, file: string, agent: string, who?: string | null): boolean;
    /**
     * Restore the project kept in this browser before tabs, with an empty history.
     */
    project_restore(text: string): boolean;
    /**
     * A project was saved to a file under this name: no unsaved changes now.
     */
    project_saved(project: number, file: string): void;
    /**
     * A recipe as a file holds it (JSON), or "" when there is none of that name.
     */
    recipe_file(name: string): string;
    /**
     * Whether a recording is open; when it closes, its reader can go.
     */
    recording_active(): boolean;
    /**
     * A recording folder has been read (JSON from `Sequencer.info`): show its
     * frames as they arrive.
     */
    recording_open(job: number, info: string): void;
    /**
     * The project as a printable HTML page, with the date and the view's picture the page hands over.
     */
    report_html(date: string, picture?: string | null): string;
    /**
     * Match the drawing buffer to the canvas's CSS size and the device pixel ratio.
     */
    resize(css_w: number, css_h: number, dpr: number): void;
    /**
     * A result's tables as CSV, for saving.
     */
    result_csv(id: number): string | undefined;
    /**
     * A result's grid as an ESRI ASCII grid, for saving.
     */
    result_grid_ascii(result: number, grid: number): string | undefined;
    /**
     * Changes whenever the topic's snapshot would.
     */
    revision(topic: string): number;
    /**
     * Run a command by name with JSON arguments. Returns its result as JSON.
     */
    run(id: string, args: string): string;
    say(text: string): void;
    scene_close(id: number): void;
    /**
     * Add a scene from the tree bytes an `Importer` produced. Returns its id.
     */
    scene_open(name: string, tree: Uint8Array | number[]): number;
    /**
     * Ids of drawn objects start with these random numbers from the page,
     * so drawings from two sessions never clash.
     */
    seed(hi: number, lo: number): void;
    /**
     * The wall-clock time now, in milliseconds since 1970, so the log can
     * say when each change was made.
     */
    set_epoch(ms: number): void;
    /**
     * The page's time zone, in minutes east of UTC, for times in the log.
     */
    set_time_zone(minutes: number): void;
    /**
     * Take up settings saved on an earlier visit.
     * Take up saved settings. Returns the names of any that could not be
     * read and were set back; the page keeps the old text when there are.
     */
    settings_load(json: string): string[];
    /**
     * Each frame's numbers for the agents' pointers and the caption (see `Session::show_hud`).
     */
    show_hud(): Float32Array;
    /**
     * Changes when `show_text` would.
     */
    show_rev(): number;
    /**
     * What the show holds now, as JSON, for tests and the console.
     */
    show_state(): string;
    /**
     * The agents' names and colours, and what the caption says, as JSON.
     */
    show_text(): string;
    /**
     * The content of a panel topic as JSON.
     */
    snapshot(topic: string): string;
    /**
     * What the last frame drew, the median time between the last 60 frames,
     * and what is held.
     */
    stats(): string;
    /**
     * Every project open, in the order of the tabs.
     */
    tab_ids(): Uint32Array;
    /**
     * Take up a project the browser kept; false when it cannot be read.
     */
    tab_restore(text: string): boolean;
    /**
     * The tabs' order and the one in front, as the browser keeps them.
     */
    tabs_kept(): string;
    /**
     * Every kept project is taken up: their order, and the one in front.
     */
    tabs_restored(kept: string): void;
    /**
     * Analyses for the page to hand to the clouds' workers, as JSON: a list
     * of [job number, scene, the job as JSON]. Each is given once.
     */
    take_analyses(): string;
    /**
     * Scenes closed since the last call; the page lets their readers go.
     */
    take_closed(): Uint32Array;
    /**
     * Projects closed since the last call: their readers and what was kept of them go.
     */
    take_closed_tabs(): Uint32Array;
    /**
     * Files to read again with chosen columns, as JSON `[[job, [roles...]], ...]`.
     */
    take_rereads(): string;
    /**
     * The names of every panel topic.
     */
    static topics(): string[];
    static version(): string;
    /**
     * The wheel turned. `delta_mode` is the browser's: 0 pixels, 1 lines,
     * 2 pages.
     */
    wheel(x: number, y: number, delta_y: number, delta_mode: number, mods: number): void;
}

export class Importer {
    free(): void;
    [Symbol.dispose](): void;
    analyse(spec: string, on_progress: Function): string;
    /**
     * Move or convert a large cloud: every point read part by part from its
     * index, moved, and indexed again in parts into `out` (`scratch` for sorting).
     * The file's kept index stays as it was, for the next visit.
     */
    analyse_large(spec: string, scratch: FileSystemSyncAccessHandle, out: FileSystemSyncAccessHandle, on_progress: Function): string;
    /**
     * The name this file's index is kept under: its name, size and when it
     * was last changed, so a changed file is indexed again.
     */
    cache_name(): string;
    /**
     * Colour every point from an orthophoto the page decoded (four bytes a
     * pixel, row by row): each point takes the pixel under it, points outside
     * keep their colour. The old colours are kept for undoing when they fit.
     */
    colour(spec: string, rgba: Uint8Array | number[], width: number, height: number, on_progress: Function): string;
    /**
     * The file's coordinate system records as JSON, for `Engine.crs_file_records`.
     */
    crs_records(): string;
    /**
     * Write every point that passes the clips as a file of the given kind
     * ("las", "ply", "pcd" or "xyz"). `clips` is the JSON from
     * `Engine.clips_json`; `crs`, from `Engine.crs_export`, is the project's
     * coordinate system: a LAS then says it (an OGC WKT record) in place of
     * the file's own records. Empty, the file's records go through.
     */
    export(format: string, clips: string, painted: Uint8Array | number[], crs: string, on_progress: Function): Uint8Array;
    /**
     * What is said beside a finished export of the given kind.
     */
    export_note(format: string): string;
    /**
     * Run an analysis (a `Job` as JSON) over every point of the cloud and
     * write the point changes it makes into the cloud, keeping what they
     * replace for undoing. The outcome comes back as JSON.
     * For a job that builds a large cloud's index again (a move), the name
     * of the storage files the page must hand to `analyse_large`, without
     * their ending; none for every other job.
     */
    files_for(spec: string): string | undefined;
    format(): string;
    /**
     * How a text file's columns were read, as JSON for `Engine.job_layout`; none for other files.
     */
    layout(): string | undefined;
    /**
     * The storage file of the large cloud's index before the last move, for
     * the page to remove; none when that was the kept index of the file.
     */
    moved_before(): string | undefined;
    constructor(file: File);
    /**
     * The points of one node, as bytes for `Engine.node_load`.
     */
    node(id: number): Uint8Array;
    /**
     * How the file was indexed, said beside it when it is ready.
     */
    note(): string;
    /**
     * Take the file where this file's index is kept. When it holds a
     * finished index, that is opened and its tree returned, and nothing is
     * read from the file at all. Otherwise it is emptied for `run_large`.
     */
    open_cached(handle: FileSystemSyncAccessHandle): Uint8Array | undefined;
    points(): number;
    /**
     * Open the file and decide how to index it: `true` when it has more
     * points than `large_above` (or than fit in memory) and must be indexed
     * in parts.
     */
    prepare(large_above: number, columns?: string[] | null): boolean;
    /**
     * Read and index the file in memory, calling `on_progress` with values
     * from 0 to 1. Returns the tree as bytes for `Engine.scene_open`.
     */
    run(on_progress: Function): Uint8Array;
    /**
     * Index a large file in parts. `scratch` is a file for sorting the
     * points, emptied and closed when done; the index goes to the file given
     * to `open_cached`, sealed so the next visit opens it at once.
     */
    run_large(scratch: FileSystemSyncAccessHandle, on_progress: Function): Uint8Array;
    /**
     * The index the last move built, once.
     */
    take_moved(): Uint8Array | undefined;
    /**
     * What the reader had to say about the file.
     */
    warnings(): string[];
}

export class Sequencer {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Read and index frame `index`; its tree as bytes for `Engine.frame_ready`.
     */
    frame(index: number): Uint8Array;
    /**
     * What the recording holds, as JSON for `Engine.recording_open`.
     */
    info(): string;
    /**
     * Open the recording made of `files`, each at the matching place in
     * `paths` within the folder.
     */
    constructor(files: Array<any>, paths: string[]);
    /**
     * The points of one node of a frame, as bytes for `Engine.node_load`.
     */
    node(index: number, id: number): Uint8Array;
}

/**
 * An image's width and height from its first bytes, refused when it is not
 * PNG or JPEG or holds more than 64 megapixels.
 */
export function image_size(head: Uint8Array | number[]): Uint32Array;

export function start(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_engine_free: (a: number, b: number) => void;
    readonly __wbg_importer_free: (a: number, b: number) => void;
    readonly __wbg_sequencer_free: (a: number, b: number) => void;
    readonly engine_agent_busy: (a: number, b: number, c: number) => void;
    readonly engine_agent_call: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number];
    readonly engine_agent_connected: (a: number, b: number, c: number) => void;
    readonly engine_agent_done: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_agent_gate: (a: number) => [number, number];
    readonly engine_agent_opened: (a: number, b: number, c: number) => void;
    readonly engine_agent_page: (a: number, b: number) => void;
    readonly engine_agent_run: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly engine_analysis_done: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_analysis_failed: (a: number, b: number, c: number, d: number) => void;
    readonly engine_analysis_image: (a: number, b: number) => [number, number];
    readonly engine_analysis_progress: (a: number, b: number, c: number) => void;
    readonly engine_bench_draw: (a: number, b: number) => void;
    readonly engine_bench_fill: (a: number, b: number) => [number, number];
    readonly engine_bench_spin: (a: number, b: number) => void;
    readonly engine_clips_json: (a: number) => [number, number];
    readonly engine_context_lost: (a: number) => void;
    readonly engine_context_restored: (a: number) => [number, number];
    readonly engine_crs_export: (a: number) => [number, number];
    readonly engine_crs_file_records: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_dock_side: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_drawing_dxf: (a: number) => [number, number];
    readonly engine_drawing_geojson: (a: number) => [number, number];
    readonly engine_drawing_obj: (a: number) => [number, number];
    readonly engine_enter: (a: number, b: number) => number;
    readonly engine_frame: (a: number, b: number) => void;
    readonly engine_frame_clean: (a: number, b: number) => void;
    readonly engine_frame_clean_in: (a: number, b: number, c: number) => void;
    readonly engine_frame_failed: (a: number, b: number) => void;
    readonly engine_frame_ready: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly engine_frames_wanted: (a: number) => [number, number];
    readonly engine_front: (a: number) => number;
    readonly engine_job_begin: (a: number, b: number, c: number) => number;
    readonly engine_job_begin_file: (a: number, b: number, c: number, d: number) => number;
    readonly engine_job_done: (a: number, b: number, c: number, d: number) => void;
    readonly engine_job_fail: (a: number, b: number, c: number, d: number) => void;
    readonly engine_job_layout: (a: number, b: number, c: number, d: number) => void;
    readonly engine_job_note: (a: number, b: number, c: number, d: number) => void;
    readonly engine_job_progress: (a: number, b: number, c: number) => void;
    readonly engine_job_ready: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number, number];
    readonly engine_keep_wanted: (a: number) => [number, number];
    readonly engine_kept: (a: number, b: number) => [number, number];
    readonly engine_key: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => number;
    readonly engine_label_files: (a: number, b: number, c: number) => [number, number, number, number];
    readonly engine_label_places: (a: number) => [number, number];
    readonly engine_label_texts: (a: number) => [number, number];
    readonly engine_labels_json: (a: number) => [number, number];
    readonly engine_labels_open: (a: number, b: number, c: number) => number;
    readonly engine_large_above: (a: number) => number;
    readonly engine_leave: (a: number) => void;
    readonly engine_measures_csv: (a: number) => [number, number];
    readonly engine_merge_packages: (a: number, b: number, c: number) => void;
    readonly engine_metrics_csv: (a: number) => [number, number];
    readonly engine_new: (a: any) => [number, number, number];
    readonly engine_node_failed: (a: number, b: number, c: number) => void;
    readonly engine_node_load: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_node_wanted: (a: number) => [number, number];
    readonly engine_package_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly engine_painted_codes: (a: number, b: number, c: number, d: number) => [number, number];
    readonly engine_pointer: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly engine_project_json: (a: number) => [number, number];
    readonly engine_project_open: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly engine_project_open_agent: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => number;
    readonly engine_project_restore: (a: number, b: number, c: number) => number;
    readonly engine_project_saved: (a: number, b: number, c: number, d: number) => void;
    readonly engine_recipe_file: (a: number, b: number, c: number) => [number, number];
    readonly engine_recording_active: (a: number) => number;
    readonly engine_recording_open: (a: number, b: number, c: number, d: number) => [number, number];
    readonly engine_report_html: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_resize: (a: number, b: number, c: number, d: number) => void;
    readonly engine_result_csv: (a: number, b: number) => [number, number];
    readonly engine_result_grid_ascii: (a: number, b: number, c: number) => [number, number];
    readonly engine_revision: (a: number, b: number, c: number) => number;
    readonly engine_run: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly engine_say: (a: number, b: number, c: number) => void;
    readonly engine_scene_close: (a: number, b: number) => void;
    readonly engine_scene_open: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly engine_seed: (a: number, b: number, c: number) => void;
    readonly engine_set_epoch: (a: number, b: number) => void;
    readonly engine_set_time_zone: (a: number, b: number) => void;
    readonly engine_settings_load: (a: number, b: number, c: number) => [number, number];
    readonly engine_show_hud: (a: number) => [number, number];
    readonly engine_show_rev: (a: number) => number;
    readonly engine_show_state: (a: number) => [number, number];
    readonly engine_show_text: (a: number) => [number, number];
    readonly engine_snapshot: (a: number, b: number, c: number) => [number, number];
    readonly engine_stats: (a: number) => [number, number];
    readonly engine_tab_ids: (a: number) => [number, number];
    readonly engine_tab_restore: (a: number, b: number, c: number) => number;
    readonly engine_tabs_kept: (a: number) => [number, number];
    readonly engine_tabs_restored: (a: number, b: number, c: number) => void;
    readonly engine_take_analyses: (a: number) => [number, number];
    readonly engine_take_closed: (a: number) => [number, number];
    readonly engine_take_closed_tabs: (a: number) => [number, number];
    readonly engine_take_rereads: (a: number) => [number, number];
    readonly engine_topics: () => [number, number];
    readonly engine_version: () => [number, number];
    readonly engine_wheel: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly image_size: (a: number, b: number) => [number, number, number, number];
    readonly importer_analyse: (a: number, b: number, c: number, d: any) => [number, number, number, number];
    readonly importer_analyse_large: (a: number, b: number, c: number, d: any, e: any, f: any) => [number, number, number, number];
    readonly importer_cache_name: (a: number) => [number, number];
    readonly importer_colour: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: any) => [number, number, number, number];
    readonly importer_crs_records: (a: number) => [number, number];
    readonly importer_export: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: any) => [number, number, number];
    readonly importer_export_note: (a: number, b: number, c: number) => [number, number];
    readonly importer_files_for: (a: number, b: number, c: number) => [number, number];
    readonly importer_format: (a: number) => [number, number];
    readonly importer_layout: (a: number) => [number, number];
    readonly importer_moved_before: (a: number) => [number, number];
    readonly importer_new: (a: any) => number;
    readonly importer_node: (a: number, b: number) => [number, number, number];
    readonly importer_note: (a: number) => [number, number];
    readonly importer_open_cached: (a: number, b: any) => [number, number, number];
    readonly importer_points: (a: number) => number;
    readonly importer_prepare: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly importer_run: (a: number, b: any) => [number, number, number];
    readonly importer_run_large: (a: number, b: any, c: any) => [number, number, number];
    readonly importer_take_moved: (a: number) => any;
    readonly importer_warnings: (a: number) => [number, number];
    readonly sequencer_frame: (a: number, b: number) => [number, number, number];
    readonly sequencer_info: (a: number) => [number, number];
    readonly sequencer_new: (a: any, b: number, c: number) => [number, number, number];
    readonly sequencer_node: (a: number, b: number, c: number) => [number, number, number];
    readonly start: () => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
