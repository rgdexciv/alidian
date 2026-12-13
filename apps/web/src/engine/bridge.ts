// Carries files to import workers and node data back to the engine. It makes
// no decisions: the engine says which nodes it wants, the worker supplies them.

import type { Engine } from "./load";
import type { FromWorker, ToWorker } from "./import.worker";

export interface Job {
  id: number;
  name: string;
  state: "reading" | "ready" | "failed";
  /** 0 to 1 while reading. */
  progress: number;
  points: number;
  format: string;
  warnings: string[];
  /** Why it failed. */
  message: string;
}

export class Bridge {
  private workers = new Map<number, Worker>();
  private reading = new Set<Worker>();
  private jobs: Job[] = [];
  private nextId = 1;
  private disposed = false;

  constructor(
    private engine: Engine,
    private onJobs: (jobs: Job[]) => void,
  ) {}

  private update(id: number, change: Partial<Job>) {
    if (this.disposed) return;
    this.jobs = this.jobs.map((job) => (job.id === id ? { ...job, ...change } : job));
    this.onJobs(this.jobs);
  }

  open(file: File) {
    const id = this.nextId++;
    this.jobs = [...this.jobs, { id, name: file.name, state: "reading", progress: 0, points: 0, format: "", warnings: [], message: "" }];
    this.onJobs(this.jobs);

    const worker = new Worker(new URL("./import.worker.ts", import.meta.url), { type: "module" });
    this.reading.add(worker);
    let scene = -1;
    const stop = (message: string) => {
      this.reading.delete(worker);
      worker.terminate();
      this.update(id, { state: "failed", message });
    };

    worker.onmessage = (event: MessageEvent<FromWorker>) => {
      if (this.disposed) return;
      const message = event.data;
      switch (message.type) {
        case "progress":
          this.update(id, { progress: message.value });
          break;
        case "ready":
          try {
            scene = this.engine.scene_open(file.name, message.tree);
          } catch (reason) {
            stop(reason instanceof Error ? reason.message : String(reason));
            return;
          }
          this.reading.delete(worker);
          this.workers.set(scene, worker);
          this.update(id, { state: "ready", progress: 1, points: message.points, format: message.format, warnings: message.warnings });
          break;
        case "node":
          try {
            this.engine.node_load(scene, message.id, message.bytes);
          } catch (reason) {
            console.warn(`Datum: node ${message.id} of ${file.name} could not be used:`, reason);
          }
          break;
        case "node-error":
          this.engine.node_failed(scene, message.id);
          console.warn(`Datum: node ${message.id} of ${file.name} could not be read: ${message.message}`);
          break;
        case "error":
          stop(message.message);
          break;
      }
    };
    worker.onerror = () => {
      if (scene >= 0) {
        this.workers.delete(scene);
        this.engine.scene_close(scene);
      }
      stop("Reading stopped unexpectedly. The file may be too large for this device's memory.");
    };
    worker.postMessage({ type: "open", file } satisfies ToWorker);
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

  /** Forget a finished or failed job in the list. The scene, if any, stays open. */
  dismiss(id: number) {
    this.jobs = this.jobs.filter((job) => job.id !== id);
    this.onJobs(this.jobs);
  }

  dispose() {
    this.disposed = true;
    for (const worker of [...this.workers.values(), ...this.reading]) worker.terminate();
    this.workers.clear();
    this.reading.clear();
  }
}
