"use client";

import { useState } from "react";
import { run, type RampInfo } from "@/engine/store";
import { gradient, rgbOf } from "./LookPanel";

type Stop = [number, [number, number, number]];

function hex([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b].map((c) => c.toString(16).padStart(2, "0")).join("")}`;
}

/**
 * Make a colour ramp of one's own, starting from the one in use. The draft
 * lives here until it is saved; the engine checks it and keeps it.
 */
export function RampEditor({ ramp, onDone }: { ramp: RampInfo | undefined; onDone: () => void }) {
  const [name, setName] = useState(ramp && !ramp.builtin ? ramp.name : "");
  const [stops, setStops] = useState<Stop[]>(ramp?.stops.length ? ramp.stops.map(([at, c]) => [at, [...c]] as Stop) : [[0, [0, 0, 0]], [1, [255, 255, 255]]]);
  const change = (index: number, stop: Stop) => setStops(stops.map((s, i) => (i === index ? stop : s)));
  const field = "h-6 rounded border border-[var(--line)] bg-transparent px-1.5 text-[11.5px] tabular-nums text-[var(--ink)] outline-none focus-visible:border-[var(--focus)]";
  const quiet = "h-6 rounded px-1.5 text-[11.5px] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)] disabled:opacity-40";

  return (
    <div className="mt-2 rounded border border-[var(--line)] p-2" data-testid="ramp-editor">
      <div className="h-2.5 rounded-sm border border-[var(--line)]" style={{ background: gradient({ name, builtin: false, stops: [...stops].sort((a, b) => a[0] - b[0]) }) }} />
      <ul className="mt-2 flex flex-col gap-1">
        {stops.map((stop, index) => (
          <li key={index} className="flex items-center gap-1.5">
            <input type="color" aria-label={`Colour of stop ${index + 1}`} className="h-6 w-8 cursor-pointer rounded border border-[var(--line)] bg-transparent" value={hex(stop[1])} onChange={(e) => change(index, [stop[0], rgbOf(e.target.value)])} />
            <input type="number" aria-label={`Position of stop ${index + 1}`} min={0} max={1} step={0.05} className={`${field} w-16`} value={stop[0]} onChange={(e) => change(index, [Math.min(1, Math.max(0, Number(e.target.value) || 0)), stop[1]])} />
            <button type="button" className={quiet} disabled={stops.length <= 1} onClick={() => setStops(stops.filter((_, i) => i !== index))} aria-label={`Remove stop ${index + 1}`}>
              Remove
            </button>
          </li>
        ))}
      </ul>
      <button type="button" className={`${quiet} mt-1`} disabled={stops.length >= 32} onClick={() => setStops([...stops, [1, [255, 255, 255]]])}>
        Add a colour
      </button>
      <div className="mt-2 flex items-center gap-1.5">
        <input type="text" aria-label="Ramp name" placeholder="Name" className={`${field} min-w-0 flex-1`} value={name} onChange={(e) => setName(e.target.value)} />
        <button
          type="button"
          className="h-6 rounded border border-[var(--line-strong)] px-2 text-[11.5px] text-[var(--ink)] hover:bg-[var(--hover)]"
          onClick={() => {
            run("ramp.save", { name, stops });
            onDone();
          }}
        >
          Save
        </button>
        {ramp && !ramp.builtin ? (
          <button
            type="button"
            className={quiet}
            onClick={() => {
              run("ramp.delete", { name: ramp.name });
              onDone();
            }}
          >
            Delete
          </button>
        ) : null}
      </div>
    </div>
  );
}
