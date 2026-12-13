"use client";

import { useState } from "react";
import { photoUrl } from "@/engine/bridge";
import { run } from "@/engine/store";

/** A photo the engine names, with the lines it works out drawn over it in the photo's own pixels. */
export interface PhotoWidget {
  path: string | null;
  camera: string;
  outlines: Array<{ points: Array<[number, number]>; rgb: [number, number, number]; selected: boolean }>;
  mark: [number, number] | null;
}

export function PhotoView({ w }: { w: PhotoWidget }) {
  const [size, setSize] = useState<[number, number] | null>(null);
  const url = w.path ? photoUrl(w.path) : null;
  const click = (e: React.MouseEvent<HTMLImageElement>) => {
    if (!size) return;
    const box = e.currentTarget.getBoundingClientRect();
    run("photo.click", { u: ((e.clientX - box.left) / box.width) * size[0], v: ((e.clientY - box.top) / box.height) * size[1] });
  };
  return (
    <figure className="m-0 flex flex-col gap-1 self-stretch" data-testid="photo">
      <figcaption className="text-[11.5px] text-[var(--ink-dim)]">{w.camera}</figcaption>
      <div className="relative overflow-hidden rounded border border-[var(--line)] bg-[var(--stage)]">
        {url ? (
          // eslint-disable-next-line @next/next/no-img-element -- a local file from the opened folder, not a page asset
          <img src={url} alt={`${w.camera}'s photo of this frame`} className="block h-auto w-full cursor-crosshair" onLoad={(e) => {
              const [w, h] = [e.currentTarget.naturalWidth, e.currentTarget.naturalHeight];
              setSize([w, h]);
              // KITTI label files need the photo's true size.
              run("photo.size", { w, h });
            }} onClick={click} />
        ) : (
          <p className="m-0 px-2 py-6 text-center text-[11px] text-[var(--ink-dim)]">No photo for this frame</p>
        )}
        {url && size ? (
          <svg viewBox={`0 0 ${size[0]} ${size[1]}`} preserveAspectRatio="none" className="pointer-events-none absolute inset-0 h-full w-full" data-testid="photo-overlay">
            {w.outlines.map((o, i) => (
              <polyline key={i} points={o.points.map((p) => p.join(",")).join(" ")} fill="none" stroke={`rgb(${o.rgb.join(" ")})`} strokeWidth={o.selected ? 3 : 2} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
            ))}
            {w.mark ? <circle cx={w.mark[0]} cy={w.mark[1]} r={6} fill="none" stroke="rgb(255 92 92)" strokeWidth={2} vectorEffect="non-scaling-stroke" /> : null}
          </svg>
        ) : null}
      </div>
    </figure>
  );
}
