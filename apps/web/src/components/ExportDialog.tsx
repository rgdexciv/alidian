"use client";

import { useState } from "react";
import { save } from "@/engine/bridge";
import { useStore, useTopic } from "@/engine/store";

const FORMATS: Array<[string, string, string]> = [
  ["las", "LAS", "The usual survey format. Keeps colour, intensity, classes and returns."],
  ["ply", "PLY", "Read by most 3D software."],
  ["pcd", "PCD", "For the Point Cloud Library and robotics tools."],
  ["xyz", "Text", "One point per line. Large, but opens anywhere."],
];

const quiet = "h-7 rounded border border-[var(--line)] px-2.5 text-[11.5px] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)] disabled:opacity-40";

/** The view as a PNG, at the size on screen or `scale` times it. */
function picture(scale: number): string | null {
  const engine = useStore.getState().engine;
  const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]');
  if (!engine || !stage) return null;
  const dpr = window.devicePixelRatio || 1;
  // Draw once at the wanted size and read the picture before the browser clears it.
  engine.resize(stage.clientWidth, stage.clientHeight, dpr * scale);
  engine.frame(performance.now());
  const url = stage.toDataURL("image/png");
  engine.resize(stage.clientWidth, stage.clientHeight, dpr);
  engine.frame(performance.now());
  return url;
}

/** Take things out: the points (with the clips that are on), a picture of the view, the measurements. */
export function ExportDialog({ onClose }: { onClose: () => void }) {
  const scenes = useTopic("scene")?.scenes ?? [];
  const clips = (useTopic("clip")?.items ?? []).filter((c) => c.on).length;
  const measures = useTopic("measure")?.items.length ?? 0;
  const exportScene = useStore((state) => state.exportScene);
  const [scene, setScene] = useState(scenes[0]?.id ?? 0);
  const [format, setFormat] = useState("las");
  const chosen = scenes.find((s) => s.id === scene) ?? scenes[0];

  return (
    <section role="dialog" aria-label="Export" className="absolute left-0 top-9 z-10 w-80 rounded-md border border-[var(--line-strong)] bg-[var(--panel)] p-3 shadow-[0_14px_40px_rgba(0,0,0,0.45)]" data-testid="export-dialog">
      <h2 className="text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)]">Points</h2>
      {scenes.length > 1 ? (
        <select aria-label="Scene to export" className="mt-1.5 h-7 w-full rounded border border-[var(--line)] bg-transparent px-1.5 text-[11.5px] text-[var(--ink)]" value={scene} onChange={(e) => setScene(Number(e.target.value))}>
          {scenes.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>
      ) : null}
      <div className="mt-1.5 grid grid-cols-4 gap-1" role="radiogroup" aria-label="File format">
        {FORMATS.map(([id, label]) => (
          <button key={id} type="button" role="radio" aria-checked={format === id} className={`h-7 rounded border text-[11.5px] ${format === id ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] hover:bg-[var(--hover)]"}`} onClick={() => setFormat(id)}>
            {label}
          </button>
        ))}
      </div>
      <p className="mt-1.5 text-[11.5px] text-[var(--ink-dim)]">
        {FORMATS.find((f) => f[0] === format)?.[2]} {clips > 0 ? `Only what the ${clips === 1 ? "clip that is on shows" : `${clips} clips that are on show`} is written.` : "Every point is written, not just those on screen."}
      </p>
      <button
        type="button"
        className="mt-2 h-7 w-full rounded border border-[var(--line-strong)] text-[12px] text-[var(--ink)] hover:bg-[var(--hover)] disabled:opacity-40"
        disabled={!chosen}
        onClick={() => {
          if (chosen) exportScene(chosen.id, chosen.name, format);
          onClose();
        }}
      >
        Export points
      </button>

      <h2 className="mt-3 text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)]">Picture and measurements</h2>
      <div className="mt-1.5 flex flex-wrap gap-1">
        {[1, 2].map((scale) => (
          <button
            key={scale}
            type="button"
            className={quiet}
            onClick={async () => {
              const url = picture(scale);
              if (url) save(await (await fetch(url)).blob(), `datum-view${scale > 1 ? `-${scale}x` : ""}.png`);
            }}
          >
            {scale === 1 ? "Picture" : "Picture, double size"}
          </button>
        ))}
        <button
          type="button"
          className={quiet}
          disabled={measures === 0}
          onClick={() => {
            const engine = useStore.getState().engine;
            if (engine) save(new Blob([engine.measures_csv()], { type: "text/csv" }), "datum-measurements.csv");
          }}
        >
          Measurements as CSV
        </button>
      </div>
    </section>
  );
}
