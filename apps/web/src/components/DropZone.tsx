"use client";

import { useEffect, useRef, useState } from "react";
import { run, useStore, useTopic } from "@/engine/store";

const ACCEPT = ".las,.laz,.ply,.pcd,.e57,.xyz,.txt,.csv,.pts,.asc";

function count(n: number): string {
  return n.toLocaleString("en-US");
}

/**
 * Lets files in: drop anywhere on the window, or pick with the button. Shows
 * what is being read and anything the reader had to say about a file.
 */
export function DropZone() {
  const jobs = useTopic("jobs") ?? [];
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const ready = useStore((state) => state.engine !== null);
  const onFiles = useStore((state) => state.openFiles);
  const onDismiss = (id: number) => run("job.dismiss", { id });
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const empty = jobs.length === 0 && scenes === 0;
  const latest = useRef(onFiles);
  latest.current = onFiles;

  // A file may be dropped anywhere on the window, whatever is under it.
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
      const files = [...(e.dataTransfer?.files ?? [])];
      if (files.length) latest.current(files);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", hover);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", hover);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, []);

  return (
    <div className="pointer-events-none absolute inset-0" data-testid="drop-zone" data-over={over}>
      <input
        ref={input}
        type="file"
        accept={ACCEPT}
        multiple
        className="hidden"
        data-testid="file-input"
        onChange={(e) => {
          if (e.target.files?.length) onFiles([...e.target.files]);
          e.target.value = "";
        }}
      />

      {over ? <div className="absolute inset-3 rounded-lg border border-dashed border-[var(--line-strong)] bg-[var(--hover)]" /> : null}

      {!ready ? null : empty ? (
        <div className="pointer-events-auto absolute left-1/2 top-1/2 w-[22rem] -translate-x-1/2 -translate-y-1/2 text-center">
          <p className="text-[15px] text-[var(--ink)]">Drop a point cloud here</p>
          <p className="mt-1.5 text-[12px] text-[var(--ink-dim)]">LAS, LAZ, PLY, PCD, E57, or text (XYZ, TXT, CSV, PTS)</p>
          <button
            type="button"
            className="mt-5 h-8 rounded-md border border-[var(--line-strong)] px-3.5 text-[12.5px] text-[var(--ink)] transition-colors hover:bg-[var(--hover)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--focus)]"
            onClick={() => input.current?.click()}
          >
            Choose a file
          </button>
        </div>
      ) : (
        <div className="pointer-events-auto absolute bottom-3 left-3 flex w-[20rem] flex-col gap-1.5" aria-live="polite">
          {jobs.map((job) => (
            <div key={job.id} className="rounded-md border border-[var(--line)] bg-[var(--panel)] px-3 py-2 text-[12px]" data-testid="job" data-state={job.state}>
              <div className="flex items-baseline justify-between gap-3">
                <span className="truncate text-[var(--ink)]" title={job.name}>
                  {job.name}
                </span>
                {job.state === "reading" ? (
                  <span className="shrink-0 tabular-nums text-[var(--ink-dim)]">{Math.round(job.progress * 100)}%</span>
                ) : (
                  <button type="button" className="shrink-0 text-[var(--ink-dim)] hover:text-[var(--ink)]" onClick={() => onDismiss(job.id)} aria-label={`Dismiss ${job.name}`}>
                    Dismiss
                  </button>
                )}
              </div>
              {job.state === "reading" ? (
                <div className="mt-2 h-[3px] overflow-hidden rounded-full bg-[var(--pressed)]" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(job.progress * 100)} aria-label={`Reading ${job.name}`}>
                  <div className="h-full bg-[var(--ink)] transition-[width] duration-150" style={{ width: `${job.progress * 100}%` }} />
                </div>
              ) : null}
              {job.state === "ready" ? (
                <p className="mt-1 tabular-nums text-[var(--ink-dim)]">
                  {count(job.points)} points, {job.format}
                </p>
              ) : null}
              {job.state === "failed" ? (
                <p role="alert" className="mt-1 text-[var(--bad)]">
                  {job.message}
                </p>
              ) : null}
              {job.warnings.map((warning) => (
                <p key={warning} className="mt-1 text-[var(--warn)]" data-testid="warning">
                  {warning}
                </p>
              ))}
            </div>
          ))}
          <button
            type="button"
            className="h-7 self-start rounded-md border border-[var(--line)] bg-[var(--panel)] px-2.5 text-[12px] text-[var(--ink-dim)] transition-colors hover:text-[var(--ink)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--focus)]"
            onClick={() => input.current?.click()}
          >
            Open another file
          </button>
        </div>
      )}
    </div>
  );
}
