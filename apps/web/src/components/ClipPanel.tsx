"use client";

import { run, useTopic, type ClipInfo } from "@/engine/store";

const quiet = "h-6 rounded px-1.5 text-[11.5px] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)] disabled:opacity-40";
const field = "h-6 w-[3.6rem] rounded border border-[var(--line)] bg-transparent px-1 text-[11.5px] tabular-nums text-[var(--ink)] outline-none focus-visible:border-[var(--focus)]";

/** A number that is sent to the engine when the field is left or Enter is pressed. */
function Num({ label, value, onCommit }: { label: string; value: number; onCommit: (value: number) => void }) {
  const shown = Number(value.toFixed(3));
  return (
    <input
      type="number"
      aria-label={label}
      title={label}
      className={field}
      step="any"
      key={shown}
      defaultValue={shown}
      onBlur={(e) => {
        const next = Number(e.target.value);
        if (Number.isFinite(next) && next !== shown) onCommit(next);
      }}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
}

function Fields({ clip }: { clip: ClipInfo }) {
  const update = (change: Record<string, unknown>) => run("clip.update", { id: clip.id, ...change });
  if (clip.kind === "box" && clip.half) {
    const half = clip.half;
    return (
      <div className="mt-1 flex flex-wrap items-center gap-1 text-[11px] text-[var(--ink-dim)]">
        <span>Size</span>
        {["Length", "Width", "Height"].map((label, axis) => (
          <Num key={label} label={`${label} of ${clip.name}`} value={half[axis] * 2} onCommit={(v) => update({ half: half.map((h, i) => (i === axis ? v / 2 : h)) })} />
        ))}
        <span>Turn</span>
        <Num label={`Turn of ${clip.name}`} value={clip.yaw ?? 0} onCommit={(v) => update({ yaw: v })} />
      </div>
    );
  }
  if (clip.kind === "slab") {
    return (
      <div className="mt-1 flex items-center gap-1 text-[11px] text-[var(--ink-dim)]">
        <span>Thickness</span>
        <Num label={`Thickness of ${clip.name}`} value={clip.thickness ?? 0} onCommit={(v) => update({ thickness: v })} />
      </div>
    );
  }
  if (clip.kind === "height") {
    return (
      <div className="mt-1 flex items-center gap-1 text-[11px] text-[var(--ink-dim)]">
        <span>From</span>
        <Num label={`Lowest height of ${clip.name}`} value={clip.min ?? 0} onCommit={(v) => update({ min: v })} />
        <span>to</span>
        <Num label={`Highest height of ${clip.name}`} value={clip.max ?? 0} onCommit={(v) => update({ max: v })} />
      </div>
    );
  }
  return <p className="mt-1 text-[11px] text-[var(--ink-dim)]">{clip.corners} corners</p>;
}

/** Show only part of the cloud: boxes, slices, height ranges and outlines. */
export function ClipPanel() {
  const clip = useTopic("clip");
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  if (!clip || scenes === 0) return null;

  return (
    <section aria-label="Clip" className="pointer-events-auto absolute bottom-3 right-3 w-64 rounded-md border border-[var(--line)] bg-[var(--panel)] px-3 py-2.5" data-testid="clip-panel">
      <div className="flex items-center justify-between">
        <h2 className="text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)]">Clip</h2>
        <div className="flex gap-0.5">
          <button type="button" className={quiet} onClick={() => run("clip.box")}>
            Box
          </button>
          <button type="button" className={quiet} onClick={() => run("clip.slab")}>
            Slice
          </button>
          <button type="button" className={quiet} onClick={() => run("clip.height")}>
            Height
          </button>
        </div>
      </div>
      {clip.items.length > 0 ? (
        <ul className="mt-1.5 flex max-h-64 flex-col gap-1.5 overflow-y-auto" aria-label="Clips">
          {clip.items.map((item) => (
            <li key={item.id} className="rounded border border-[var(--line)] px-2 py-1.5" data-testid="clip">
              <div className="flex items-center justify-between gap-1">
                <label className="flex min-w-0 items-center gap-1.5 text-[11.5px] text-[var(--ink)]">
                  <input type="checkbox" className="accent-[var(--ink)]" checked={item.on} onChange={() => run("clip.toggle", { id: item.id })} aria-label={`${item.name} on`} />
                  <span className="truncate">{item.name}</span>
                </label>
                <div className="flex shrink-0">
                  <button type="button" className={quiet} aria-label={`${item.name} keeps what is ${item.keep}`} onClick={() => run("clip.invert", { id: item.id })}>
                    {item.keep === "inside" ? "Inside" : "Outside"}
                  </button>
                  <button type="button" className={quiet} aria-label={`Delete ${item.name}`} onClick={() => run("clip.delete", { id: item.id })}>
                    Delete
                  </button>
                </div>
              </div>
              <Fields clip={item} />
            </li>
          ))}
        </ul>
      ) : (
        <p className="mt-1.5 text-[11.5px] text-[var(--ink-dim)]">Nothing is clipped. Add a box, a slice or a height range, or clip to a measured area.</p>
      )}
    </section>
  );
}
