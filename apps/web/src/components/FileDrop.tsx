"use client";

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useStore, useTopic } from "@/engine/store";

const ACCEPT = ".las,.laz,.ply,.pcd,.e57,.xyz,.txt,.csv,.pts,.asc,.alidian,.datum";

/**
 * Phones and tablets grey out every file whose type their picker does not
 * know, and an iPad knows no .ply, .xyz, .las or .alidian. There the pickers
 * offer every file; what is picked is read by its contents anyway.
 */
function greysOutUnknownTypes(): boolean {
  const agent = navigator.userAgent;
  // An iPad asks for desktop sites, so it calls itself a Mac; a Mac has no touch screen.
  return /iPhone|iPad|iPod|Android/.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1);
}
const never = () => () => {};

/** Open the file picker. The one hidden input lives in `FileDrop`. */
export function chooseFiles() {
  document.querySelector<HTMLInputElement>('[data-testid="file-input"]')?.click();
}

/** Open the file picker for a label list. */
export function chooseLabels() {
  document.querySelector<HTMLInputElement>('[data-testid="labels-input"]')?.click();
}

/** Open the file picker for a saved project (.alidian). */
export function choosePackages() {
  document.querySelector<HTMLInputElement>('[data-testid="packages-input"]')?.click();
}

/** Open the file picker for a list of control points (CSV or text). */
export function chooseControls() {
  document.querySelector<HTMLInputElement>('[data-testid="controls-input"]')?.click();
}

/** Open the file picker for an orthophoto and its world file. */
export function chooseOrthophoto() {
  document.querySelector<HTMLInputElement>('[data-testid="ortho-input"]')?.click();
}

export function chooseProject() {
  document.querySelector<HTMLInputElement>('[data-testid="project-input"]')?.click();
}

/** Open the folder picker, for recordings (KITTI, nuScenes). */
export function chooseFolder() {
  document.querySelector<HTMLInputElement>('[data-testid="folder-input"]')?.click();
}

/** Every file under a dropped folder, with its place in it. */
async function walk(entry: FileSystemEntry, files: File[], paths: string[]) {
  if (entry.isFile) {
    files.push(await new Promise<File>((done, failed) => (entry as FileSystemFileEntry).file(done, failed)));
    paths.push(entry.fullPath.replace(/^\//, ""));
    return;
  }
  const reader = (entry as FileSystemDirectoryEntry).createReader();
  for (;;) {
    const batch = await new Promise<FileSystemEntry[]>((done, failed) => reader.readEntries(done, failed));
    if (batch.length === 0) break;
    for (const child of batch) await walk(child, files, paths);
  }
}

/**
 * Lets files in: dropped anywhere on the window, or picked. While nothing is
 * open it also shows where to start.
 */
export function FileDrop() {
  const ready = useStore((state) => state.engine !== null);
  const openFiles = useStore((state) => state.openFiles);
  const openFolder = useStore((state) => state.openFolder);
  // Both are read on every render: a hook must never sit behind a condition.
  const jobs = useTopic("jobs")?.length ?? 0;
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const empty = jobs === 0 && scenes === 0;
  const [over, setOver] = useState(false);
  // The server cannot know the device: it renders the filtered pickers.
  const anyFile = useSyncExternalStore(never, greysOutUnknownTypes, () => false);
  const only = (types: string) => (anyFile ? undefined : types);
  const latest = useRef(openFiles);
  latest.current = openFiles;
  const latestFolder = useRef(openFolder);
  latestFolder.current = openFolder;

  useEffect(() => {
    let depth = 0;
    const carriesFiles = (e: DragEvent) => Boolean(e.dataTransfer?.types.includes("Files"));
    const enter = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      e.preventDefault();
      depth += 1;
      setOver(true);
    };
    const hover = (e: DragEvent) => {
      if (carriesFiles(e)) e.preventDefault();
    };
    const leave = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) setOver(false);
    };
    const drop = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      e.preventDefault();
      depth = 0;
      setOver(false);
      // Folders must be taken from the drop now; reading them can wait.
      const entries = [...(e.dataTransfer?.items ?? [])].map((item) => item.webkitGetAsEntry?.() ?? null).filter((entry): entry is FileSystemEntry => entry !== null);
      if (entries.some((entry) => entry.isDirectory)) {
        const files: File[] = [];
        const paths: string[] = [];
        void Promise.all(entries.map((entry) => walk(entry, files, paths))).then(() => files.length && latestFolder.current(files, paths));
        return;
      }
      const files = [...(e.dataTransfer?.files ?? [])];
      if (files.length) latest.current(files);
    };
    const handlers: Array<[string, (e: DragEvent) => void]> = [["dragenter", enter], ["dragover", hover], ["dragleave", leave], ["drop", drop]];
    for (const [type, fn] of handlers) window.addEventListener(type, fn as EventListener);
    return () => {
      for (const [type, fn] of handlers) window.removeEventListener(type, fn as EventListener);
    };
  }, []);

  return (
    <div className="pointer-events-none absolute inset-0" data-testid="drop-zone" data-over={over}>
      <input
        type="file"
        accept={only(ACCEPT)}
        multiple
        className="hidden"
        data-testid="file-input"
        onChange={(e) => {
          if (e.target.files?.length) latest.current([...e.target.files]);
          e.target.value = "";
        }}
      />
      <input
        type="file"
        accept={only(".json")}
        className="hidden"
        data-testid="labels-input"
        onChange={(e) => {
          for (const file of e.target.files ?? []) {
            file.text().then(
              (text) => useStore.getState().engine?.labels_open(text),
              () => useStore.getState().engine?.say(`${file.name} could not be read.`),
            );
          }
          e.target.value = "";
        }}
      />
      <input
        type="file"
        accept={only(".alidian,.datum")}
        className="hidden"
        data-testid="project-input"
        onChange={(e) => {
          // Whatever its name, a file chosen here is opened as a project.
          for (const file of e.target.files ?? []) {
            file.text().then(
              // In the tab in front when it holds nothing, else in a tab of its own.
              (text) => useStore.getState().engine?.project_open(text, file.name),
              () => useStore.getState().engine?.say(`${file.name} could not be read.`),
            );
          }
          e.target.value = "";
        }}
      />
      <input
        type="file"
        accept={only(".alidian,.datum")}
        multiple
        className="hidden"
        data-testid="packages-input"
        onChange={(e) => {
          // Returned task packages, merged together.
          const files = [...(e.target.files ?? [])];
          Promise.all(files.map((file) => file.text())).then(
            (texts) => useStore.getState().engine?.merge_packages(JSON.stringify(texts)),
            () => useStore.getState().engine?.say("A package could not be read."),
          );
          e.target.value = "";
        }}
      />
      <input
        type="file"
        accept={only(".csv,.txt")}
        className="hidden"
        data-testid="controls-input"
        onChange={(e) => {
          // Control points' coordinates, a line a point.
          const file = e.target.files?.[0];
          file?.text().then(
            (text) => useStore.getState().engine?.run("georef.paste", JSON.stringify({ text })),
            () => useStore.getState().engine?.say(`${file.name} could not be read.`),
          );
          e.target.value = "";
        }}
      />
      <input
        type="file"
        accept={only(".png,.jpg,.jpeg,.jgw,.jpgw,.pgw,.pngw,.wld,.tif,.tiff,.tfw")}
        multiple
        className="hidden"
        data-testid="ortho-input"
        onChange={(e) => {
          // An orthophoto and its world file, to colour the open cloud.
          const files = [...(e.target.files ?? [])];
          if (files.length) latest.current(files, true);
          e.target.value = "";
        }}
      />
      <input
        type="file"
        className="hidden"
        data-testid="folder-input"
        {...{ webkitdirectory: "" }}
        onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          if (files.length) latestFolder.current(files, files.map((file) => file.webkitRelativePath || file.name));
          e.target.value = "";
        }}
      />
      {over ? <div className="absolute inset-3 rounded-lg border border-dashed border-[var(--line-strong)] bg-[var(--hover)]" /> : null}
      {ready && empty ? (
        <div className="pointer-events-auto absolute left-1/2 top-1/2 flex w-[24rem] -translate-x-1/2 -translate-y-1/2 flex-col items-center text-center">
          <svg width="40" height="40" viewBox="0 0 16 16" aria-hidden="true" className="mb-5 text-[var(--ink-dim)]">
            <path d="M8 1.5 L8 5 M8 11 L8 14.5 M1.5 8 L5 8 M11 8 L14.5 8 M8 6.5 A1.5 1.5 0 1 1 8 9.5 A1.5 1.5 0 1 1 8 6.5" fill="none" stroke="currentColor" strokeWidth="0.8" strokeLinecap="round" />
          </svg>
          <h1 className="mb-3 text-[12px] font-medium uppercase tracking-[0.22em] text-[var(--ink-dim)]">Alidian</h1>
          <p className="text-[17px] font-medium text-[var(--ink)]">Drop a point cloud here</p>
          <p className="mt-1.5 text-[12px] text-[var(--ink-dim)]">LAS, LAZ, PLY, PCD, E57, or text (XYZ, TXT, CSV, PTS)</p>
          <button type="button" className="mt-5 h-8 rounded-md border border-[var(--line-strong)] px-3.5 text-[12.5px] text-[var(--ink)] transition-colors hover:bg-[var(--hover)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--focus)]" onClick={chooseFiles}>
            Choose a file
          </button>
          <button
            type="button"
            className="mt-2 h-7 rounded-md px-2.5 text-[12px] text-[var(--ink-dim)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--ink)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--focus)]"
            onClick={() => {
              // Allow agents and show the Agents panel: its downloads and how to connect.
              const engine = useStore.getState().engine;
              engine?.run("agents.allow", JSON.stringify({ on: true }));
              engine?.run("layout.show_agents", "");
            }}
          >
            Let an AI agent work here
          </button>
          <p className="mt-6 text-[11.5px] text-[var(--ink-dim)]">
            Everything stays on this computer. <kbd className="rounded border border-[var(--line)] px-1.5 py-px text-[10.5px]">Ctrl</kbd> <kbd className="rounded border border-[var(--line)] px-1.5 py-px text-[10.5px]">K</kbd> lists every command.
          </p>
        </div>
      ) : null}
    </div>
  );
}
