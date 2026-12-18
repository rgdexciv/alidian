"use client";

import { useEffect } from "react";
import { Engine } from "@/engine/load";
import { useStore, useTopic } from "@/engine/store";
import { CommandList } from "./CommandList";
import { FileDrop } from "./FileDrop";
import { Labels } from "./Labels";
import { Stage } from "./Stage";
import { Tabs } from "./Tabs";
import { Toolbar } from "./Toolbar";
import { Watch } from "./Watch";
import { Dock, ViewBox } from "./Dock";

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
      {status?.work ? <span data-testid="work">{status.work}</span> : null}
      <span data-testid="version">Alidian {Engine.version()}</span>
    </div>
  );
}

/** The whole window: the panels laid out around the 3D view. */
export function Shell() {
  // Until something is open (or being opened) the view has the window to
  // itself; with agents allowed the panels show, so the Agents panel can.
  const agents = useTopic("agents")?.allow ?? false;
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const jobs = useTopic("jobs")?.length ?? 0;
  // A project opened with no cloud yet still shows its panels (its drawing, its labels).
  const drawn = useTopic("draw")?.objects.length ?? 0;
  const busy = agents || scenes + jobs + drawn > 0;
  // The page's own colours follow the theme the engine holds.
  const theme = useTopic("look")?.theme ?? "dark";
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  return (
    <main className="fixed inset-0 flex flex-col">
      <Tabs />
      <div className="relative min-h-0 flex-1">
        {busy ? <Dock /> : <div data-leaf="view" className="absolute inset-0" />}
        <ViewBox framed={busy}>
          <Stage />
          <Labels />
          <Watch />
          {busy ? <Toolbar /> : null}
          <StatusLine />
        </ViewBox>
        <FileDrop />
      </div>
      <CommandList />
    </main>
  );
}
