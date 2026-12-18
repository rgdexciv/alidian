// Carries files to import workers and node data back to the engine. It makes
// no decisions and keeps no list: the engine says which nodes it wants and
// keeps track of every file being read. There is one for each project open
// (each tab): everything it tells the engine it tells that project, entered
// for the length of the call.

import type { Engine } from "./load";
import type { FromWorker, ToWorker } from "./import.worker";

/** The open recording folder's files by path, for its photos. */
let folderFiles = new Map<string, File>();
const photoUrls = new Map<string, string>();

/** A photo of the open recording, by its path in the folder, as a URL the page can show. */
export function photoUrl(path: string): string | null {
  const cached = photoUrls.get(path);
  if (cached) return cached;
  const file = folderFiles.get(path);
  if (!file) return null;
  const url = URL.createObjectURL(file);
  photoUrls.set(path, url);
  return url;
}

/** Images and world files, taken as an orthophoto rather than a cloud. */
const ORTHO = /\.(png|jpe?g|tiff?|jgw|jpgw|jpegw|pgw|pngw|tfw|wld)$/i;
/** World files: an image comes as an orthophoto only with one of these. */
const WORLD = /\.(jgw|jpgw|jpegw|pgw|pngw|tfw|wld)$/i;

export class Bridge {
  private workers = new Map<number, Worker>();
  private reading = new Set<Worker>();
  /** The worker reading a recording folder, and which frame each of its scenes shows. */
  private recording: Worker | null = null;
  private recordingShown = false;
  private frames = new Map<number, number>();
  /** Files waiting their turn: a few are read at a time, so memory is not all taken at once. */
  private queue: Array<{ file: File; job?: number; columns?: string[]; fresh?: boolean; agentStep?: number }> = [];
  /** Each job's file, so a text file can be read again with other columns. */
  private files = new Map<number, File>();
  /** Orthophoto files picked, by name: the engine names the one a job needs. */
  private images = new Map<string, File>();
  /** Exports an agent asked for: their bytes go to it, not to a download. */
  private deliveries = new Map<number, { done: (bytes: Uint8Array, note: string) => void; fail: (why: string) => void; progress?: (value: number) => void }>();
  private disposed = false;

  constructor(
    private engine: Engine,
    /** The project (tab) this carrier reads files for. */
    readonly project: number,
  ) {}

  /** Do something in this carrier's project; nothing once the project is closed. */
  private at<T>(act: () => T): T | undefined {
    if (this.disposed || !this.engine.enter(this.project)) return undefined;
    try {
      return act();
    } finally {
      this.engine.leave();
    }
  }

  /**
   * Files dropped or picked together. An orthophoto (an image with its world
   * file, or anything picked as one) colours the open cloud; the rest open
   * as clouds or projects.
   */
  /** `agentStep`: the agent's opening these files came from; its clouds are that agent's. */
  openMany(files: File[], orthophoto = false, fresh = false, agentStep?: number) {
    const ortho = orthophoto || files.some((file) => WORLD.test(file.name)) ? files.filter((file) => ORTHO.test(file.name)) : [];
    if (ortho.length) void this.orthophoto(ortho);
    for (const file of files) if (!ortho.includes(file)) this.open(file, undefined, undefined, fresh, agentStep);
  }

  /** Hand an orthophoto's files to the engine: names, and the text of the small ones. */
  private async orthophoto(files: File[]) {
    for (const file of files) this.images.set(file.name, file);
    const listed = await Promise.all(files.map(async (file) => ({ name: file.name, text: file.size <= 4096 ? await file.text() : undefined })));
    this.at(() => {
      try {
        this.engine.run("analysis.colour", JSON.stringify({ files: listed }));
      } catch {
        // The engine said why on the status line.
      }
    });
  }

  open(file: File, job?: number, columns?: string[], fresh = false, agentStep?: number) {
    // A project file holds drawings and measurements, not points: it opens
    // in a tab (this one when it holds nothing, else a tab of its own).
    if (job === undefined && /\.(alidian|datum)$/i.test(file.name)) {
      file.text().then(
        (text) => {
          if (!this.disposed) this.engine.project_open(text, file.name);
        },
        () => this.engine.say(`${file.name} could not be read.`),
      );
      return;
    }
    if (this.reading.size >= 2) {
      this.queue.push({ file, job, columns, fresh, agentStep });
      return;
    }
    this.read(file, job, columns, fresh, agentStep);
  }

  /** Start the next file waiting, if there is room. */
  private next() {
    while (this.reading.size < 2 && this.queue.length > 0) {
      const next = this.queue.shift()!;
      this.read(next.file, next.job, next.columns, next.fresh, next.agentStep);
    }
  }

  private read(file: File, again?: number, columns?: string[], fresh = false, agentStep?: number) {
    const engine = this.engine;
    // A file open here already is not read again: the engine says so and shows it.
    const job = again ?? this.at(() => engine.job_begin_file(file.name, file.size)) ?? -1;
    if (job < 0) {
      if (agentStep !== undefined) this.at(() => engine.agent_done(agentStep, true, `${file.name} is open already.`));
      this.next();
      return;
    }
    this.files.set(job, file);
    const worker = new Worker(new URL("./import.worker.ts", import.meta.url), { type: "module" });
    this.reading.add(worker);
    let scene = -1;
    const stop = (message: string) => {
      this.reading.delete(worker);
      worker.terminate();
      this.at(() => engine.job_fail(job, message));
      this.next();
    };

    worker.onmessage = (event: MessageEvent<FromWorker>) => {
      if (this.disposed) return;
      const message = event.data;
      if (this.at(() => this.fromReader(message, worker, job, file, agentStep, () => scene, (s) => (scene = s), stop)) === undefined) worker.terminate();
    };
    worker.onerror = () => {
      if (this.disposed) return;
      if (scene >= 0) {
        this.workers.delete(scene);
        this.at(() => engine.scene_close(scene));
      }
      stop("Reading stopped unexpectedly. The file may be too large for this device's memory.");
    };
    worker.postMessage({ type: "open", file, largeAbove: this.at(() => engine.large_above()) ?? 0, columns, fresh } satisfies ToWorker);
  }

  /** A message from a file's reader, handled in this carrier's project. True when handled. */
  private fromReader(message: FromWorker, worker: Worker, job: number, file: File, agentStep: number | undefined, sceneNow: () => number, sceneIs: (scene: number) => void, stop: (message: string) => void): boolean {
    const engine = this.engine;
    let scene = sceneNow();
    {
      switch (message.type) {
        case "progress":
          engine.job_progress(job, message.value);
          break;
        case "ready":
          try {
            // What the file says of its coordinate system, before the cloud opens and is compared with the project's.
            engine.crs_file_records(file.name, message.crs);
            scene = engine.job_ready(job, file.name, message.tree, message.points, message.format, message.warnings);
            sceneIs(scene);
            if (agentStep !== undefined) engine.agent_opened(agentStep, scene);
            if (message.note) engine.job_note(job, message.note);
            if (message.layout) engine.job_layout(job, message.layout);
          } catch {
            // The engine recorded why on the job.
            this.reading.delete(worker);
            worker.terminate();
            this.next();
            return true;
          }
          this.reading.delete(worker);
          this.workers.set(scene, worker);
          this.frames.delete(scene);
          this.next();
          break;
        case "node":
          try {
            engine.node_load(scene, message.id, message.bytes);
          } catch (reason) {
            console.warn(`Alidian: node ${message.id} of ${file.name} could not be used:`, reason);
          }
          break;
        case "export-progress":
          engine.job_progress(message.job, message.value);
          this.deliveries.get(message.job)?.progress?.(message.value);
          break;
        case "exported": {
          const delivery = this.deliveries.get(message.job);
          this.deliveries.delete(message.job);
          if (delivery) delivery.done(message.bytes, message.note);
          else save(new Blob([message.bytes as BlobPart]), `${file.name.replace(/\.[^.]+$/, "")}-export.${message.format}`);
          engine.job_done(message.job, message.note);
          break;
        }
        case "export-error":
          this.deliveries.get(message.job)?.fail(message.message);
          this.deliveries.delete(message.job);
          engine.job_fail(message.job, message.message);
          break;
        case "analysed":
          engine.analysis_done(message.job, message.outcome, message.tree);
          break;
        case "analyse-error":
          engine.analysis_failed(message.job, message.message);
          break;
        case "analyse-progress":
          engine.analysis_progress(message.job, message.value);
          break;
        case "node-error":
          engine.node_failed(scene, message.id);
          console.warn(`Alidian: node ${message.id} of ${file.name} could not be read: ${message.message}`);
          break;
        case "error":
          stop(message.message);
          break;
      }
    }
    return true;
  }

  /** Open a recording folder (KITTI, nuScenes): `paths` are the files' places in it. */
  openFolder(files: File[], paths: string[]) {
    const engine = this.engine;
    for (const url of photoUrls.values()) URL.revokeObjectURL(url);
    photoUrls.clear();
    folderFiles = new Map(paths.map((p, i) => [p, files[i]]));
    const job = this.at(() => engine.job_begin(paths.find(Boolean)?.split("/")[0] || "folder"));
    if (job === undefined) return;
    this.recording?.terminate();
    this.recordingShown = false;
    this.frames.clear();
    const worker = new Worker(new URL("./import.worker.ts", import.meta.url), { type: "module" });
    this.recording = worker;
    const sceneOf = (index: number) => [...this.frames].find(([, frame]) => frame === index)?.[0];
    const stop = (message: string) => {
      if (this.recording === worker) this.recording = null;
      worker.terminate();
      this.at(() => engine.job_fail(job, message));
    };
    worker.onmessage = (event: MessageEvent<FromWorker>) => {
      if (this.disposed || this.recording !== worker) return;
      const message = event.data;
      if (this.at(() => this.fromFolder(message, job, sceneOf, stop)) === undefined) worker.terminate();
    };
    worker.onerror = () => {
      if (!this.disposed) stop("Reading the folder stopped unexpectedly.");
    };
    worker.postMessage({ type: "folder", files, paths } satisfies ToWorker);
  }

  /** A message from a recording folder's reader, handled in this carrier's project. */
  private fromFolder(message: FromWorker, job: number, sceneOf: (index: number) => number | undefined, stop: (message: string) => void): boolean {
    const engine = this.engine;
    {
      switch (message.type) {
        case "sequence":
          try {
            engine.recording_open(job, message.info);
            this.recordingShown = true;
          } catch (reason) {
            stop(reason instanceof Error ? reason.message : String(reason));
          }
          break;
        case "frame":
          try {
            const scene = engine.frame_ready(message.index, message.tree);
            this.workers.delete(scene);
            this.frames.set(scene, message.index);
          } catch {
            // Not wanted any more: the view moved on while it was read.
          }
          break;
        case "frame-error":
          engine.frame_failed(message.index);
          console.warn(`Alidian: frame ${message.index + 1} could not be read: ${message.message}`);
          break;
        case "frame-node": {
          const scene = sceneOf(message.index);
          if (scene === undefined) break;
          try {
            engine.node_load(scene, message.id, message.bytes);
          } catch {
            // The frame was closed meanwhile.
          }
          break;
        }
        case "frame-node-error": {
          const scene = sceneOf(message.index);
          if (scene !== undefined) engine.node_failed(scene, message.id);
          break;
        }
        case "error":
          stop(message.message);
          break;
      }
    }
    return true;
  }

  /** Write a scene's points, with the clips that are on, as a file of the given kind. */
  export(scene: number, name: string, format: string): number | null {
    return (
      this.at(() => {
        const worker = this.workers.get(scene);
        const job = this.engine.job_begin(`${name} as ${format.toUpperCase()}`);
        if (!worker) {
          this.engine.job_fail(job, "That scene is no longer open.");
          return null;
        }
        // Painted classes go with the points, by each point's place in its file.
        const painted = this.engine.painted_codes(scene, format);
        // A LAS says the project's coordinate system, when it has one.
        worker.postMessage({ type: "export", job, format, clips: this.engine.clips_json(), painted, crs: this.engine.crs_export() } satisfies ToWorker, [painted.buffer]);
        return job;
      }) ?? null
    );
  }

  /** An export whose bytes come back here (for an agent), not as a download. */
  exportBytes(scene: number, name: string, format: string, progress?: (value: number) => void): Promise<Uint8Array> {
    return new Promise((resolve, reject) => {
      const job = this.export(scene, name, format);
      if (job === null) reject(new Error("That cloud is no longer open."));
      else this.deliveries.set(job, { done: (bytes) => resolve(bytes), fail: (why) => reject(new Error(why)), progress });
    });
  }

  /** Ask the workers for the nodes this project wants. Call once per frame. */
  pump() {
    this.at(() => this.pumpIn());
  }

  private pumpIn() {
    // Files that were closed let their readers go, and with them their memory.
    for (const scene of this.engine.take_closed()) {
      this.workers.get(scene)?.terminate();
      this.workers.delete(scene);
      this.frames.delete(scene);
    }
    // Analyses go to the worker that holds their cloud.
    for (const [job, scene, spec] of JSON.parse(this.engine.take_analyses()) as Array<[number, number, string]>) {
      const worker = this.workers.get(scene);
      const named = this.engine.analysis_image(job);
      const image = named ? this.images.get(named) : undefined;
      if (!worker) this.engine.analysis_failed(job, "That cloud is no longer open.");
      else if (named && !image) this.engine.analysis_failed(job, "The orthophoto is no longer open: pick it again.");
      else worker.postMessage({ type: "analyse", job, spec, image } satisfies ToWorker);
    }
    // Text files the engine wants read again, with the columns chosen.
    for (const [job, roles] of JSON.parse(this.engine.take_rereads()) as Array<[number, string[]]>) {
      const file = this.files.get(job);
      if (file) this.open(file, job, roles);
    }
    if (this.recording && this.recordingShown && !this.engine.recording_active()) {
      this.recording.terminate();
      this.recording = null;
      this.recordingShown = false;
    }
    for (const index of this.engine.frames_wanted()) {
      if (this.recording) this.recording.postMessage({ type: "frame", index } satisfies ToWorker);
      else this.engine.frame_failed(index);
    }
    const wanted = this.engine.node_wanted();
    for (let i = 0; i + 1 < wanted.length; i += 2) {
      const [scene, id] = [wanted[i], wanted[i + 1]];
      const frame = this.frames.get(scene);
      const worker = this.workers.get(scene);
      if (frame !== undefined && this.recording) this.recording.postMessage({ type: "frame-node", index: frame, id } satisfies ToWorker);
      else if (worker) worker.postMessage({ type: "node", id } satisfies ToWorker);
      else this.engine.node_failed(scene, id);
    }
  }

  dispose() {
    this.disposed = true;
    for (const worker of [...this.workers.values(), ...this.reading]) worker.terminate();
    this.recording?.terminate();
    this.recording = null;
    this.workers.clear();
    this.reading.clear();
    this.queue = [];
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
