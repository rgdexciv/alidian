// The Rust engine. The page holds no state of its own: it forwards input to
// the engine and draws whatever the engine reports.

import init, { Engine } from "@/wasm/pkg/datum_wasm.js";

let ready: Promise<unknown> | null = null;

export async function loadEngine(canvas: HTMLCanvasElement): Promise<Engine> {
  ready ??= init({ module_or_path: "/wasm/datum_wasm_bg.wasm" });
  await ready;
  return new Engine(canvas);
}

export { Engine };
