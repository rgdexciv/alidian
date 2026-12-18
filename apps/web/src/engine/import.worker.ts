/// <reference lib="webworker" />
// Reads and indexes one file, away from the view's thread. All the work is in
// Rust; this file only carries messages.

import init, { Importer, Sequencer, image_size } from "@/wasm/pkg/alidian_wasm.js";

export type ToWorker =
  | { type: "open"; file: File; largeAbove: number; columns?: string[]; fresh?: boolean }
  | { type: "folder"; files: File[]; paths: string[] }
  | { type: "frame"; index: number }
  | { type: "frame-node"; index: number; id: number }
  | { type: "node"; id: number } | { type: "export"; job: number; format: string; clips: string; painted: Uint8Array; crs: string }
  | { type: "analyse"; job: number; spec: string; image?: File };
export type FromWorker =
  | { type: "progress"; value: number }
  | { type: "ready"; tree: Uint8Array; points: number; warnings: string[]; format: string; note: string; layout: string; crs: string }
  | { type: "node"; id: number; bytes: Uint8Array }
  | { type: "node-error"; id: number; message: string }
  | { type: "export-progress"; job: number; value: number }
  | { type: "exported"; job: number; format: string; bytes: Uint8Array; note: string }
  | { type: "export-error"; job: number; message: string }
  | { type: "sequence"; info: string }
  | { type: "frame"; index: number; tree: Uint8Array }
  | { type: "frame-node"; index: number; id: number; bytes: Uint8Array }
  | { type: "frame-error"; index: number; message: string }
  | { type: "frame-node-error"; index: number; id: number; message: string }
  | { type: "analyse-progress"; job: number; value: number }
  | { type: "analysed"; job: number; outcome: string; tree?: Uint8Array }
  | { type: "analyse-error"; job: number; message: string }
  | { type: "error"; message: string };

const scope = self as unknown as DedicatedWorkerGlobalScope;
const ready = init({ module_or_path: "/wasm/alidian_wasm_bg.wasm" });
let importer: Importer | null = null;
let sequencer: Sequencer | null = null;

const send = (message: FromWorker, transfer: Transferable[] = []) => scope.postMessage(message, transfer);

type SyncOpen = { createSyncAccessHandle(options: { mode: string }): Promise<FileSystemSyncAccessHandle> };

/**
 * A large file is indexed into this site's private storage, which the next
 * visit opens at once. Rust decides whether the kept index can be used; this
 * only fetches the storage files it asks for.
 */
async function indexLarge(importer: Importer, progress: (value: number) => void, fresh = false): Promise<Uint8Array> {
  const root = await navigator.storage.getDirectory();
  await sweep(root);
  const name = importer.cache_name();
  // Asked to read the file again: the kept index (maybe of a changed cloud) goes.
  if (fresh) await root.removeEntry(`${name}.alidian`).catch(() => {});
  // Several workers may read one kept index; only the one that builds it writes.
  const open = async (file: string) => (await root.getFileHandle(file, { create: true }) as unknown as SyncOpen).createSyncAccessHandle({ mode: "readwrite-unsafe" });
  const kept = importer.open_cached(await open(`${name}.alidian`));
  if (kept) return kept;
  try {
    return importer.run_large(await open(`${name}.tmp`), progress);
  } catch (reason) {
    // A build that did not finish leaves nothing behind to be counted as kept.
    await root.removeEntry(`${name}.alidian`).catch(() => {});
    throw reason;
  } finally {
    await root.removeEntry(`${name}.tmp`).catch(() => {});
    await keepNewest(root, 3);
  }
}

/**
 * A large cloud moved: its index is built again into a storage file of its
 * own, leaving the file's kept index for the next visit. The index the move
 * replaced is removed when it was one of these.
 */
async function moveLarge(importer: Importer, base: string, spec: string, progress: (value: number) => void): Promise<string> {
  const root = await navigator.storage.getDirectory();
  const open = async (file: string) => (await root.getFileHandle(file, { create: true }) as unknown as SyncOpen).createSyncAccessHandle({ mode: "readwrite-unsafe" });
  try {
    const outcome = importer.analyse_large(spec, await open(`${base}.tmp`), await open(`${base}.alidian`), progress);
    const before = importer.moved_before();
    if (before) await root.removeEntry(`${before}.alidian`).catch(() => {});
    return outcome;
  } catch (reason) {
    await root.removeEntry(`${base}.alidian`).catch(() => {});
    throw reason;
  } finally {
    await root.removeEntry(`${base}.tmp`).catch(() => {});
  }
}

/**
 * Colour the cloud from an orthophoto. Rust reads the image's size from its
 * first bytes (refusing ones too large before they are decoded); the browser
 * decodes it; Rust colours the points.
 */
async function colourFrom(importer: Importer, spec: string, image: File, progress: (value: number) => void): Promise<string> {
  const [width, height] = image_size(new Uint8Array(await image.slice(0, 1 << 18).arrayBuffer()));
  const bitmap = await createImageBitmap(image);
  try {
    if (bitmap.width !== width || bitmap.height !== height) throw new Error("The image did not decode to the size it says it has.");
    const context = new OffscreenCanvas(width, height).getContext("2d", { willReadFrequently: true });
    if (!context) throw new Error("This browser cannot read images in a worker.");
    context.drawImage(bitmap, 0, 0);
    const rgba = context.getImageData(0, 0, width, height).data;
    return importer.colour(spec, new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.byteLength), width, height, progress);
  } finally {
    bitmap.close();
  }
}

/** Bytes a finished index ends with (crates/alidian-core/src/octree/store.rs). */
const SEALED = "ALIDIAN1";

/**
 * Scratch files and unfinished indexes left by a tab that closed mid-build
 * give their room back. Anything changed in the last five minutes may still
 * be in use, and is left alone.
 */
async function sweep(root: FileSystemDirectoryHandle) {
  const stale = Date.now() - 5 * 60_000;
  for await (const [name, handle] of (root as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) {
    if (handle.kind !== "file" || !name.startsWith("scene-")) continue;
    const file = await (handle as FileSystemFileHandle).getFile().catch(() => null);
    if (!file || file.lastModified > stale) continue;
    const tail = file.size >= 24 ? new TextDecoder().decode(await file.slice(file.size - 24, file.size - 16).arrayBuffer()) : "";
    // An index kept under the program's old name (.datum) cannot be read any more: it gives its room back too.
    if (name.endsWith(".tmp") || name.endsWith(".datum") || (name.endsWith(".alidian") && tail !== SEALED)) await root.removeEntry(name).catch(() => {});
  }
}

/** Keep the newest few indexes; older ones give their room back. Ones in use stay. */
async function keepNewest(root: FileSystemDirectoryHandle, keep: number) {
  const kept: Array<[string, number]> = [];
  for await (const [name, handle] of (root as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) {
    if (!name.endsWith(".alidian") || handle.kind !== "file") continue;
    const changed = await (handle as FileSystemFileHandle).getFile().then((f) => f.lastModified, () => Date.now());
    kept.push([name, changed]);
  }
  kept.sort((a, b) => b[1] - a[1]);
  for (const [name] of kept.slice(keep)) await root.removeEntry(name).catch(() => {});
}

scope.onmessage = async (event: MessageEvent<ToWorker>) => {
  const message = event.data;
  try {
    await ready;
    if (message.type === "open") {
      importer = new Importer(message.file);
      const progress = (value: number) => send({ type: "progress", value });
      const tree = importer.prepare(message.largeAbove, message.columns) ? await indexLarge(importer, progress, message.fresh) : importer.run(progress);
      send({ type: "ready", tree, points: importer.points(), warnings: importer.warnings(), format: importer.format(), note: importer.note(), layout: importer.layout() ?? "", crs: importer.crs_records() }, [tree.buffer]);
    } else if (message.type === "folder") {
      sequencer = new Sequencer(message.files, message.paths);
      send({ type: "sequence", info: sequencer.info() });
    } else if (message.type === "frame") {
      if (!sequencer) throw new Error("No folder is open.");
      const tree = sequencer.frame(message.index);
      send({ type: "frame", index: message.index, tree }, [tree.buffer]);
    } else if (message.type === "frame-node") {
      if (!sequencer) throw new Error("No folder is open.");
      const bytes = sequencer.node(message.index, message.id);
      send({ type: "frame-node", index: message.index, id: message.id, bytes }, [bytes.buffer]);
    } else if (message.type === "analyse") {
      if (!importer) throw new Error("No file is open.");
      const job = message.job;
      try {
        const progress = (value: number) => send({ type: "analyse-progress", job, value });
        // A large cloud is moved into storage files of its own; Rust names them.
        const files = importer.files_for(message.spec);
        const outcome = message.image
          ? await colourFrom(importer, message.spec, message.image, progress)
          : files
            ? await moveLarge(importer, files, message.spec, progress)
            : importer.analyse(message.spec, progress);
        const tree = importer.take_moved();
        send({ type: "analysed", job, outcome, tree }, tree ? [tree.buffer] : []);
      } catch (reason) {
        send({ type: "analyse-error", job, message: reason instanceof Error ? reason.message : String(reason) });
      }
    } else if (message.type === "export") {
      if (!importer) throw new Error("No file is open.");
      const job = message.job;
      const bytes = importer.export(message.format, message.clips, message.painted, message.crs, (value: number) => send({ type: "export-progress", job, value }));
      send({ type: "exported", job, format: message.format, bytes, note: importer.export_note(message.format) }, [bytes.buffer]);
    } else {
      if (!importer) throw new Error("No file is open.");
      const bytes = importer.node(message.id);
      send({ type: "node", id: message.id, bytes }, [bytes.buffer]);
    }
  } catch (reason) {
    const text = reason instanceof Error ? reason.message : String(reason);
    if (message.type === "node") send({ type: "node-error", id: message.id, message: text });
    else if (message.type === "frame") send({ type: "frame-error", index: message.index, message: text });
    else if (message.type === "frame-node") send({ type: "frame-node-error", index: message.index, id: message.id, message: text });
    else if (message.type === "export") send({ type: "export-error", job: message.job, message: text });
    else send({ type: "error", message: text });
  }
};
