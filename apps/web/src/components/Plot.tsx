"use client";

import { useState } from "react";

/** A line chart the engine describes: height along a drawn line, and the like. */
export interface PlotWidget {
  label: string;
  series: Array<[number, number]>;
  marks: number[];
  x_label: string;
  y_label: string;
  x_unit: string;
  y_unit: string;
  decimals?: number;
  /** Points drawn as dots of their own (a cloud's points near a line). */
  dots?: Array<[number, number]>;
  /** Indices before which the line breaks (unknown ground). */
  breaks?: number[];
}

const W = 264;
const H = 132;
const PAD = { left: 46, right: 10, top: 10, bottom: 22 };

/** The point nearest `x` along the chart, by index. */
function nearest(series: Array<[number, number]>, x: number): number {
  let best = 0;
  for (let i = 1; i < series.length; i++) if (Math.abs(series[i][0] - x) < Math.abs(series[best][0] - x)) best = i;
  return best;
}

export function Plot({ w }: { w: PlotWidget }) {
  const [at, setAt] = useState<number | null>(null);
  const { series } = w;
  if (series.length < 2) return null;
  const dp = w.decimals ?? 2;
  const dots = w.dots ?? [];
  const breaks = new Set(w.breaks ?? []);
  const xs = series.map((p) => p[0]).concat(dots.map((p) => p[0]));
  const ys = series.map((p) => p[1]).concat(dots.map((p) => p[1]));
  const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  let [y0, y1] = [Math.min(...ys), Math.max(...ys)];
  // A level line still gets a little height to sit in.
  if (y1 - y0 < 1e-9) [y0, y1] = [y0 - 0.5, y1 + 0.5];
  const sx = (x: number) => PAD.left + ((x - x0) / Math.max(x1 - x0, 1e-12)) * (W - PAD.left - PAD.right);
  const sy = (y: number) => H - PAD.bottom - ((y - y0) / (y1 - y0)) * (H - PAD.top - PAD.bottom);
  const d = series.map((p, i) => `${i && !breaks.has(i) ? "L" : "M"}${sx(p[0]).toFixed(1)} ${sy(p[1]).toFixed(1)}`).join(" ");
  const read = (i: number) => `${series[i][0].toFixed(dp)} ${w.x_unit} ${w.x_label.toLowerCase()}, ${w.y_label.toLowerCase()} ${series[i][1].toFixed(dp)} ${w.y_unit}`;
  const shown = at !== null && series[at] ? at : null;
  const rows = w.marks.filter((i) => series[i]);

  const point = (e: React.PointerEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const x = ((e.clientX - box.left) / box.width) * W;
    setAt(nearest(series, x0 + ((x - PAD.left) / (W - PAD.left - PAD.right)) * (x1 - x0)));
  };
  const keys = (e: React.KeyboardEvent<SVGSVGElement>) => {
    const last = series.length - 1;
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (step !== undefined) setAt((i) => Math.min(last, Math.max(0, (i ?? 0) + step)));
    else if (e.key === "Home") setAt(0);
    else if (e.key === "End") setAt(last);
    else return;
    e.preventDefault();
  };

  return (
    <figure className="m-0 flex flex-col gap-1 self-stretch" data-testid="plot">
      <figcaption className="text-[11.5px] text-[var(--ink-dim)]">{w.label}</figcaption>
      <div>
        <svg
          viewBox={`0 0 ${W} ${H}`}
          className="block w-full touch-none select-none rounded outline-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)]"
          role="img"
          aria-label={`${w.label}. Arrow keys read it point by point.`}
          tabIndex={0}
          onPointerMove={point}
          onPointerLeave={() => setAt(null)}
          onKeyDown={keys}
          onFocus={() => setAt((i) => i ?? 0)}
          onBlur={() => setAt(null)}
        >
          {/* Hairline guides at the lowest and highest heights. */}
          {[y0, y1].map((y) => (
            <line key={y} x1={PAD.left} x2={W - PAD.right} y1={sy(y)} y2={sy(y)} stroke="var(--line)" strokeWidth={1} vectorEffect="non-scaling-stroke" />
          ))}
          <text x={PAD.left - 6} y={sy(y1) + 3.5} textAnchor="end" fontSize={10} fill="var(--ink-dim)">{y1.toFixed(dp)}</text>
          <text x={PAD.left - 6} y={sy(y0) + 3.5} textAnchor="end" fontSize={10} fill="var(--ink-dim)">{y0.toFixed(dp)}</text>
          <text x={PAD.left} y={H - 6} fontSize={10} fill="var(--ink-dim)">{x0.toFixed(dp)}</text>
          <text x={W - PAD.right} y={H - 6} textAnchor="end" fontSize={10} fill="var(--ink-dim)">{`${x1.toFixed(dp)} ${w.x_unit}`}</text>
          {shown !== null && <line x1={sx(series[shown][0])} x2={sx(series[shown][0])} y1={PAD.top} y2={H - PAD.bottom} stroke="var(--line-strong)" strokeWidth={1} vectorEffect="non-scaling-stroke" />}
          {dots.map((p, i) => (
            <circle key={`d${i}`} cx={sx(p[0])} cy={sy(p[1])} r={1.2} fill="var(--ink-dim)" />
          ))}
          <path d={d} fill="none" stroke="var(--ink)" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
          {rows.map((i) => (
            <circle key={i} cx={sx(series[i][0])} cy={sy(series[i][1])} r={4} fill="var(--ink)" stroke="var(--panel)" strokeWidth={2} />
          ))}
          {shown !== null && <circle cx={sx(series[shown][0])} cy={sy(series[shown][1])} r={5} fill="var(--focus)" stroke="var(--panel)" strokeWidth={2} />}
        </svg>
      </div>
      {/* The reading has a line of its own, so it never covers the chart. */}
      <p role="status" className="m-0 min-h-4 text-[11px] tabular-nums text-[var(--ink)]" data-testid="plot-reading">
        {shown !== null ? read(shown) : ""}
      </p>
      <details className="text-[11px] text-[var(--ink-dim)]">
        <summary className="cursor-pointer select-none">As a table</summary>
        <table className="mt-1 w-full tabular-nums">
          <thead>
            <tr>
              <th className="text-left font-normal">{`${w.x_label} (${w.x_unit})`}</th>
              <th className="text-right font-normal">{`${w.y_label} (${w.y_unit})`}</th>
            </tr>
          </thead>
          <tbody className="text-[var(--ink)]">
            {rows.map((i) => (
              <tr key={i}>
                <td>{series[i][0].toFixed(dp)}</td>
                <td className="text-right">{series[i][1].toFixed(dp)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  );
}
