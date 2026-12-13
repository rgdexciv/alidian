/// <reference lib="webworker" />
// Reads and indexes one file, away from the view's thread. All the work is in
// Rust; this file only carries messages.

import init, { Importer } from "@/wasm/pkg/datum_wasm.js";

export type ToWorker = { type: "open"; file: File } | { type: "node"; id: number };
export type FromWorker =
  | { type: "progress"; value: number }
  | { type: "ready"; tree: Uint8Array; points: number; warnings: string[]; format: string }
  | { type: "node"; id: number; bytes: Uint8Array }
  | { type: "node-error"; id: number; message: string }
  | { type: "error"; message: string };

const scope = self as unknown as DedicatedWorkerGlobalScope;
const ready = init({ module_or_path: "/wasm/datum_wasm_bg.wasm" });
let importer: Importer | null = null;

const send = (message: FromWorker, transfer: Transferable[] = []) => scope.postMessage(message, transfer);

scope.onmessage = async (event: MessageEvent<ToWorker>) => {
  const message = event.data;
  try {
    await ready;
    if (message.type === "open") {
      importer = new Importer(message.file);
      const tree = importer.run((value: number) => send({ type: "progress", value }));
      send({ type: "ready", tree, points: importer.points(), warnings: importer.warnings(), format: importer.format() }, [tree.buffer]);
    } else {
      if (!importer) throw new Error("No file is open.");
      const bytes = importer.node(message.id);
      send({ type: "node", id: message.id, bytes }, [bytes.buffer]);
    }
  } catch (reason) {
    const text = reason instanceof Error ? reason.message : String(reason);
    send(message.type === "node" ? { type: "node-error", id: message.id, message: text } : { type: "error", message: text });
  }
};
