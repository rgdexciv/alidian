// The Rust engine. The page holds no state of its own: it forwards input to
// the engine and draws whatever the engine reports.

import init, { Engine } from "@/wasm/pkg/alidian_wasm.js";

let ready: Promise<unknown> | null = null;

export async function loadEngine(canvas: HTMLCanvasElement): Promise<Engine> {
  ready ??= init({ module_or_path: "/wasm/alidian_wasm_bg.wasm" });
  await ready;
  const engine = new Engine(canvas);
  // Drawn objects' ids start with random numbers, so drawings from two sessions never clash.
  const seed = new Uint32Array(2);
  crypto.getRandomValues(seed);
  engine.seed(seed[0], seed[1]);
  engine.set_epoch(Date.now());
  engine.set_time_zone(-new Date().getTimezoneOffset());
  return engine;
}

export { Engine };
