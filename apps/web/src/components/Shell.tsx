"use client";

import { useEffect } from "react";
import { Engine } from "@/engine/load";
import { useStore, useTopic } from "@/engine/store";
import { CommandList } from "./CommandList";
import { FileDrop } from "./FileDrop";
import { Labels } from "./Labels";
import { Stage } from "./Stage";
import { PanelView } from "./Widgets";

function StatusLine() {
  const status = useTopic("status");
  const scene = useTopic("scene");
  const ready = useStore((state) => state.engine !== null);
  if (!ready) return null;
  const drawn = status?.drawn ?? 0;
  const total = scene?.total ?? 0;
  return (
    <div className="pointer-events-none absolute bottom-2 left-1/2 flex -translate-x-1/2 items-center gap-3 text-[11px] tabular-nums text-[var(--ink-dim)]">
      {status?.message ? (
        <span className="text-[var(--warn)]" role="status" data-testid="message">
          {status.message}
        </span>
      ) : null}
      {total > 0 ? (
        <span data-testid="drawn">
          {drawn.toLocaleString("en-US")} of {total.toLocaleString("en-US")} points{status?.loading ? ", loading" : ""}
        </span>
      ) : null}
      <span data-testid="version">Datum {Engine.version()}</span>
    </div>
  );
}

/** The whole window: the 3D view with everything that floats over it. */
export function Shell() {
  // The page's own colours follow the theme the engine holds.
  const theme = useTopic("look")?.theme ?? "dark";
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  return (
    <main className="fixed inset-0">
      <Stage />
      <Labels />
      <FileDrop />
      <PanelView id="tools" className="absolute left-3 top-3 max-h-[44%] w-60" />
      <PanelView id="files" always className="absolute bottom-3 left-3 max-h-[22%] w-60" />
      <PanelView id="look" className="absolute right-3 top-28 max-h-[calc(100%-22rem)] w-64" />
      <PanelView id="measure" className="absolute left-3 top-[calc(44%+1.25rem)] max-h-[30%] w-60" />
      <PanelView id="clip" className="absolute bottom-3 right-3 max-h-56 w-64" />
      <StatusLine />
      <CommandList />
    </main>
  );
}
