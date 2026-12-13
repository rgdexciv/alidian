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
     * Replace the scene with a made-up terrain of `n` points in 64 buffers.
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
    orbit(dx: number, dy: number): void;
    pan(dx: number, dy: number): void;
    /**
     * Match the drawing buffer to the canvas's CSS size and the device pixel ratio.
     */
    resize(css_w: number, css_h: number, dpr: number): void;
    /**
     * Point size in device pixels and whether points are drawn round.
     */
    set_look(point_px: number, round: boolean): void;
    /**
     * `{ "points", "draws", "frame_ms" }`: what the last frame drew and the
     * median time between the last 60 frames.
     */
    stats(): string;
    static version(): string;
    zoom(factor: number): void;
}

export function start(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_engine_free: (a: number, b: number) => void;
    readonly engine_bench_draw: (a: number, b: number) => void;
    readonly engine_bench_fill: (a: number, b: number) => [number, number];
    readonly engine_bench_spin: (a: number, b: number) => void;
    readonly engine_context_lost: (a: number) => void;
    readonly engine_context_restored: (a: number) => [number, number];
    readonly engine_frame: (a: number, b: number) => void;
    readonly engine_new: (a: any) => [number, number, number];
    readonly engine_orbit: (a: number, b: number, c: number) => void;
    readonly engine_pan: (a: number, b: number, c: number) => void;
    readonly engine_resize: (a: number, b: number, c: number, d: number) => void;
    readonly engine_set_look: (a: number, b: number, c: number) => void;
    readonly engine_stats: (a: number) => [number, number];
    readonly engine_version: () => [number, number];
    readonly engine_zoom: (a: number, b: number) => void;
    readonly start: () => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_exn_store: (a: number) => void;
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
