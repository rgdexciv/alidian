/* tslint:disable */
/* eslint-disable */

export class Engine {
    free(): void;
    [Symbol.dispose](): void;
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
    context_lost(): void;
    context_restored(): void;
    /**
     * Draw one frame. `time_ms` is the animation-frame timestamp.
     */
    frame(time_ms: number): void;
    constructor(canvas: HTMLCanvasElement);
    node_failed(scene: number, node: number): void;
    node_load(scene: number, node: number, bytes: Uint8Array | number[]): void;
    /**
     * Nodes to fetch now, as `scene, node` pairs, most important first.
     * Each must be answered with `node_load` or `node_failed`.
     */
    node_wanted(): Uint32Array;
    orbit(dx: number, dy: number): void;
    pan(dx: number, dy: number): void;
    /**
     * Match the drawing buffer to the canvas's CSS size and the device pixel ratio.
     */
    resize(css_w: number, css_h: number, dpr: number): void;
    scene_close(id: number): void;
    /**
     * Add a scene from the tree bytes an `Importer` produced. Returns its id.
     */
    scene_open(name: string, tree: Uint8Array | number[]): number;
    /**
     * Point size in device pixels and whether points are drawn round.
     */
    set_look(point_px: number, round: boolean): void;
    /**
     * What the last frame drew, the median time between the last 60 frames,
     * and what is held.
     */
    stats(): string;
    static version(): string;
    zoom(factor: number): void;
}

export class Importer {
    free(): void;
    [Symbol.dispose](): void;
    format(): string;
    constructor(file: File);
    /**
     * The points of one node, as bytes for `Engine.node_load`.
     */
    node(id: number): Uint8Array;
    points(): number;
    /**
     * Read and index the file, calling `on_progress` with values from 0 to
     * 1. Returns the tree as bytes for `Engine.scene_open`.
     */
    run(on_progress: Function): Uint8Array;
    /**
     * What the reader had to say about the file.
     */
    warnings(): string[];
}

export function start(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_engine_free: (a: number, b: number) => void;
    readonly __wbg_importer_free: (a: number, b: number) => void;
    readonly engine_bench_draw: (a: number, b: number) => void;
    readonly engine_bench_fill: (a: number, b: number) => [number, number];
    readonly engine_bench_spin: (a: number, b: number) => void;
    readonly engine_context_lost: (a: number) => void;
    readonly engine_context_restored: (a: number) => [number, number];
    readonly engine_frame: (a: number, b: number) => void;
    readonly engine_new: (a: any) => [number, number, number];
    readonly engine_node_failed: (a: number, b: number, c: number) => void;
    readonly engine_node_load: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_node_wanted: (a: number) => [number, number];
    readonly engine_orbit: (a: number, b: number, c: number) => void;
    readonly engine_pan: (a: number, b: number, c: number) => void;
    readonly engine_resize: (a: number, b: number, c: number, d: number) => void;
    readonly engine_scene_close: (a: number, b: number) => void;
    readonly engine_scene_open: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly engine_set_look: (a: number, b: number, c: number) => void;
    readonly engine_stats: (a: number) => [number, number];
    readonly engine_version: () => [number, number];
    readonly engine_zoom: (a: number, b: number) => void;
    readonly importer_format: (a: number) => [number, number];
    readonly importer_new: (a: any) => number;
    readonly importer_node: (a: number, b: number) => [number, number, number];
    readonly importer_points: (a: number) => number;
    readonly importer_run: (a: number, b: any) => [number, number, number];
    readonly importer_warnings: (a: number) => [number, number];
    readonly start: () => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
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
