"use client";

import { useState } from "react";
import { run, useTopic, type RampInfo } from "@/engine/store";
import { RampEditor } from "./RampEditor";

/** A ramp's colours as a CSS gradient, for showing it. */
export function gradient(ramp: RampInfo | undefined): string {
  if (!ramp || ramp.stops.length === 0) return "none";
  const stops = ramp.stops.map(([at, [r, g, b]]) => `rgb(${r} ${g} ${b}) ${(at * 100).toFixed(1)}%`);
  return `linear-gradient(90deg, ${stops.length === 1 ? `${stops[0]}, ${stops[0]}` : stops.join(", ")})`;
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 py-1">
      <span className="shrink-0 text-[11.5px] text-[var(--ink-dim)]">{label}</span>
      <div className="flex min-w-0 items-center gap-1.5">{children}</div>
    </div>
  );
}

function Toggle({ label, on, onChange }: { label: string; on: boolean; onChange: () => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      className={`h-[18px] w-8 rounded-full border transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--focus)] ${on ? "border-transparent bg-[var(--ink)]" : "border-[var(--line-strong)] bg-transparent"}`}
      onClick={onChange}
    >
      <span className={`block h-3 w-3 rounded-full transition-transform ${on ? "translate-x-[15px] bg-[var(--stage)]" : "translate-x-[2px] bg-[var(--ink-dim)]"}`} />
    </button>
  );
}

const field = "h-6 rounded border border-[var(--line)] bg-transparent px-1.5 text-[11.5px] tabular-nums text-[var(--ink)] outline-none focus-visible:border-[var(--focus)]";

function hex([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b].map((c) => c.toString(16).padStart(2, "0")).join("")}`;
}

export function rgbOf(value: string): [number, number, number] {
  return [1, 3, 5].map((at) => Number.parseInt(value.slice(at, at + 2), 16) || 0) as [number, number, number];
}

/** How the cloud looks: what colours it, with which ramp and range, and how its points are drawn. */
export function LookPanel() {
  const look = useTopic("look");
  const view = useTopic("view");
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const [editing, setEditing] = useState(false);
  if (!look || !view || scenes === 0) return null;

  const ramp = look.ramps.find((r) => r.name === look.ramp);
  const decimals = look.range.max - look.range.min < 20 ? 2 : 0;

  return (
    <section aria-label="Look" className="pointer-events-auto absolute right-3 top-28 w-64 rounded-md border border-[var(--line)] bg-[var(--panel)] px-3 py-2.5" data-testid="look-panel">
      <h2 className="mb-1 text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)]">Colour by</h2>
      <div className="grid grid-cols-2 gap-1" role="radiogroup" aria-label="Colour by">
        {look.modes.map((mode) => (
          <button
            key={mode.id}
            type="button"
            role="radio"
            aria-checked={look.mode === mode.id}
            disabled={!mode.available}
            title={mode.available ? undefined : "This cloud does not carry this"}
            className={`h-7 rounded border px-2 text-left text-[11.5px] transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)] disabled:cursor-not-allowed disabled:opacity-40 ${
              look.mode === mode.id ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] enabled:hover:bg-[var(--hover)] enabled:hover:text-[var(--ink)]"
            }`}
            onClick={() => run("color.mode", { mode: mode.id })}
          >
            {mode.title}
          </button>
        ))}
      </div>

      {look.uses_ramp ? (
        <div className="mt-2.5">
          <div className="h-2.5 rounded-sm border border-[var(--line)]" style={{ background: gradient(ramp) }} data-testid="ramp-preview" />
          <Row label="Ramp">
            <select aria-label="Colour ramp" className={`${field} max-w-[8.5rem]`} value={look.ramp} onChange={(e) => run("color.ramp", { name: e.target.value })}>
              {look.ramps.map((r) => (
                <option key={r.name} value={r.name}>
                  {r.name}
                </option>
              ))}
            </select>
            <button type="button" className="h-6 rounded px-1.5 text-[11.5px] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)]" aria-expanded={editing} onClick={() => setEditing(!editing)}>
              Edit
            </button>
          </Row>
          {look.mode !== "distance" ? (
            <Row label={look.range.unit ? `Range, ${look.range.unit}` : "Range"}>
              <input
                type="number"
                aria-label="Range from"
                className={`${field} w-[4.4rem]`}
                key={`lo-${look.range.min}`}
                defaultValue={look.range.min.toFixed(decimals)}
                step="any"
                onBlur={(e) => Number(e.target.value) !== Number(look.range.min.toFixed(decimals)) && run("color.range", { min: Number(e.target.value), max: look.range.max })}
                onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
              />
              <input
                type="number"
                aria-label="Range to"
                className={`${field} w-[4.4rem]`}
                key={`hi-${look.range.max}`}
                defaultValue={look.range.max.toFixed(decimals)}
                step="any"
                onBlur={(e) => Number(e.target.value) !== Number(look.range.max.toFixed(decimals)) && run("color.range", { min: look.range.min, max: Number(e.target.value) })}
                onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
              />
              <button type="button" className="h-6 rounded px-1.5 text-[11.5px] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)] disabled:opacity-40" disabled={look.range.auto} onClick={() => run("color.range_auto")}>
                Auto
              </button>
            </Row>
          ) : null}
          {editing ? <RampEditor ramp={ramp} onDone={() => setEditing(false)} /> : null}
        </div>
      ) : null}

      {look.mode === "single" ? (
        <Row label="Colour">
          <input type="color" aria-label="The one colour" className="h-6 w-10 cursor-pointer rounded border border-[var(--line)] bg-transparent" value={hex(look.single)} onChange={(e) => run("color.single", { rgb: rgbOf(e.target.value) })} />
        </Row>
      ) : null}

      <h2 className="mb-1 mt-3 text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)]">Points</h2>
      <Row label="Size">
        <input type="range" aria-label="Point size" min={1} max={12} step={1} className="w-28 accent-[var(--ink)]" value={Math.min(12, view.point_px)} onChange={(e) => run("look.point_size", { px: Number(e.target.value) })} />
        <span className="w-5 text-right text-[11.5px] tabular-nums text-[var(--ink)]">{view.point_px}</span>
      </Row>
      <Row label="Round">
        <Toggle label="Round points" on={view.round_points} onChange={() => run("look.round_points")} />
      </Row>
      <Row label="Fill gaps">
        <Toggle label="Fill the gaps between points" on={look.adaptive} onChange={() => run("look.adaptive")} />
      </Row>
      <Row label="Depth shading">
        <input type="range" aria-label="Depth shading" min={0} max={3} step={0.1} className="w-28 accent-[var(--ink)]" value={look.edl} onChange={(e) => run("look.edl", { strength: Number(e.target.value) })} />
        <span className="w-5 text-right text-[11.5px] tabular-nums text-[var(--ink)]">{look.edl.toFixed(1)}</span>
      </Row>
      <Row label="Theme">
        {(["dark", "light"] as const).map((name) => (
          <button
            key={name}
            type="button"
            aria-pressed={look.theme === name}
            className={`h-6 rounded border px-2 text-[11.5px] capitalize ${look.theme === name ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] hover:bg-[var(--hover)]"}`}
            onClick={() => run("look.theme", { name })}
          >
            {name}
          </button>
        ))}
      </Row>
    </section>
  );
}
