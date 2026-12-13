// Carries files to import workers and node data back to the engine. It makes
// no decisions and keeps no list: the engine says which nodes it wants and
// keeps track of every file being read.

import type { Engine } from "./load";
import type { FromWorker, ToWorker } from "./import.worker";

export class Bridge {
  private workers = new Map<number, Worker>();
  private reading = new Set<Worker>();
  private disposed = false;

  constructor(private engine: Engine) {}

  open(file: File) {
    const engine = this.engine;
    const job = engine.job_begin(file.name);
    const worker = new Worker(new URL("./import.worker.ts", import.meta.url), { type: "module" });
    this.reading.add(worker);
    let scene = -1;
    const stop = (message: string) => {
      this.reading.delete(worker);
      worker.terminate();
      engine.job_fail(job, message);
    };

    worker.onmessage = (event: MessageEvent<FromWorker>) => {
      if (this.disposed) return;
      const message = event.data;
      switch (message.type) {
        case "progress":
          engine.job_progress(job, message.value);
          break;
        case "ready":
          try {
            scene = engine.job_ready(job, file.name, message.tree, message.points, message.format, message.warnings);
            if (message.note) engine.job_note(job, message.note);
          } catch {
            // The engine recorded why on the job.
            this.reading.delete(worker);
            worker.terminate();
            return;
          }
          this.reading.delete(worker);
          this.workers.set(scene, worker);
          break;
        case "node":
          try {
            engine.node_load(scene, message.id, message.bytes);
          } catch (reason) {
            console.warn(`Datum: node ${message.id} of ${file.name} could not be used:`, reason);
          }
          break;
        case "export-progress":
          engine.job_progress(message.job, message.value);
          break;
        case "exported": {
          const base = file.name.replace(/\.[^.]+$/, "");
          save(new Blob([message.bytes as BlobPart]), `${base}-export.${message.format}`);
          engine.job_done(message.job, "saved");
          break;
        }
        case "export-error":
          engine.job_fail(message.job, message.message);
          break;
        case "node-error":
          engine.node_failed(scene, message.id);
          console.warn(`Datum: node ${message.id} of ${file.name} could not be read: ${message.message}`);
          break;
        case "error":
          stop(message.message);
          break;
      }
    };
    worker.onerror = () => {
      if (this.disposed) return;
      if (scene >= 0) {
        this.workers.delete(scene);
        engine.scene_close(scene);
      }
      stop("Reading stopped unexpectedly. The file may be too large for this device's memory.");
    };
    worker.postMessage({ type: "open", file, largeAbove: engine.large_above() } satisfies ToWorker);
  }

  /** Write a scene's points, with the clips that are on, as a file of the given kind. */
  export(scene: number, name: string, format: string) {
    const worker = this.workers.get(scene);
    const job = this.engine.job_begin(`${name} as ${format.toUpperCase()}`);
    if (!worker) {
      this.engine.job_fail(job, "That scene is no longer open.");
      return;
    }
    worker.postMessage({ type: "export", job, format, clips: this.engine.clips_json() } satisfies ToWorker);
  }

  /** Ask the workers for the nodes the engine wants. Call once per frame. */
  pump() {
    const wanted = this.engine.node_wanted();
    for (let i = 0; i + 1 < wanted.length; i += 2) {
      const worker = this.workers.get(wanted[i]);
      if (worker) worker.postMessage({ type: "node", id: wanted[i + 1] } satisfies ToWorker);
      else this.engine.node_failed(wanted[i], wanted[i + 1]);
    }
  }

  dispose() {
    this.disposed = true;
    for (const worker of [...this.workers.values(), ...this.reading]) worker.terminate();
    this.workers.clear();
    this.reading.clear();
  }
}

/** Hand a file to the browser to save. */
export function save(blob: Blob, name: string) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = name;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
}
