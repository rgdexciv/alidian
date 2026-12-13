"use client";

import { useState } from "react";
import { run, useTopic } from "@/engine/store";
import { ExportDialog } from "./ExportDialog";

function Button({ label, title, pressed, onClick }: { label: string; title: string; pressed?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      title={title}
      aria-label={title}
      aria-pressed={pressed}
      className={`h-7 min-w-7 px-2 text-[11.5px] transition-colors focus-visible:relative focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)] ${
        pressed ? "bg-[var(--pressed)] text-[var(--ink)]" : "text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)]"
      }`}
      onClick={onClick}
    >
      {label}
    </button>
  );
}

function Group({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div role="group" aria-label={label} className="flex overflow-hidden rounded-md border border-[var(--line)] bg-[var(--panel)]">
      {children}
    </div>
  );
}

/** Which way to look, how to steer, and how the canvas is split. Every button runs a command. */
export function ViewBar() {
  const view = useTopic("view");
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const [exporting, setExporting] = useState(false);
  if (!view || scenes === 0) return null;

  const looks: Array<[string, string, string]> = [
    ["top", "Top", "Look from the top"],
    ["front", "Front", "Look from the front"],
    ["right", "Right", "Look from the right"],
    ["iso", "Corner", "Look from a corner"],
  ];
  const styles: Array<[string, string, string]> = [
    ["orbit", "Orbit", "Steer by turning around the target"],
    ["fly", "Fly", "Steer by flying"],
    ["topdown", "Map", "Steer like a map"],
  ];

  return (
    <div className="pointer-events-auto absolute left-3 top-3 flex flex-wrap gap-1.5" data-testid="view-bar">
      <Group label="Look from">
        {looks.map(([id, label, title]) => (
          <Button key={id} label={label} title={title} pressed={view.preset === id} onClick={() => run(`view.${id}`)} />
        ))}
        <Button label="Fit" title="Fit everything in view" onClick={() => run("view.fit")} />
      </Group>
      <Group label="Projection and grid">
        <Button label="Flat" title="Perspective or flat view" pressed={view.ortho} onClick={() => run("view.toggle_ortho")} />
        <Button label="Grid" title="Show or hide the ground grid" pressed={view.grid} onClick={() => run("view.grid")} />
      </Group>
      <Group label="Steering">
        {styles.map(([id, label, title]) => (
          <Button key={id} label={label} title={title} pressed={view.style === id} onClick={() => run(`nav.${id}`)} />
        ))}
      </Group>
      <Group label="Split">
        {[1, 2, 3, 4].map((count) => (
          <Button key={count} label={String(count)} title={count === 1 ? "One view" : `${count} views`} pressed={view.split === count} onClick={() => run("view.split", { count })} />
        ))}
        <Button label="Link" title="Link or unlink the side views" pressed={view.linked} onClick={() => run("view.link")} />
      </Group>
      <Group label="Files">
        <Button label="Export" title="Export points, a picture or measurements" pressed={exporting} onClick={() => setExporting(!exporting)} />
      </Group>
      {exporting ? <ExportDialog onClose={() => setExporting(false)} /> : null}
    </div>
  );
}
