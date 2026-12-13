"use client";

import { run, useTopic } from "@/engine/store";

const quiet = "h-6 rounded px-1.5 text-[11.5px] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)] disabled:opacity-40";

/** The measuring tools, what the tool in hand wants next, and every measurement taken. */
export function MeasurePanel() {
  const measure = useTopic("measure");
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  if (!measure || scenes === 0) return null;
  const { units } = measure;

  return (
    <section aria-label="Measure" className="pointer-events-auto absolute left-3 top-14 w-60 rounded-md border border-[var(--line)] bg-[var(--panel)] px-3 py-2.5" data-testid="measure-panel">
      <h2 className="mb-1 text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)]">Measure</h2>
      <div className="grid grid-cols-4 gap-1" role="radiogroup" aria-label="Measuring tool">
        {measure.kinds.map((kind) => {
          const id = `measure.${kind.id}`;
          const inHand = measure.tool === id;
          return (
            <button
              key={kind.id}
              type="button"
              role="radio"
              aria-checked={inHand}
              className={`h-7 rounded border px-1 text-[11px] transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)] ${
                inHand ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)]"
              }`}
              onClick={() => run(inHand ? "tool.select" : id)}
            >
              {kind.title}
            </button>
          );
        })}
      </div>
      {measure.hint ? (
        <p className="mt-2 text-[11.5px] text-[var(--ink)]" role="status" data-testid="measure-hint">
          {measure.hint}
        </p>
      ) : null}

      {measure.items.length > 0 ? (
        <ul className="mt-2.5 flex max-h-72 flex-col gap-1.5 overflow-y-auto" aria-label="Measurements">
          {measure.items.map((item) => (
            <li key={item.id} className="rounded border border-[var(--line)] px-2 py-1.5" data-testid="measurement">
              <div className="flex items-baseline justify-between gap-2">
                <span className="truncate text-[11.5px] text-[var(--ink)]">{item.name}</span>
                <span className="flex shrink-0">
                  {item.kind === "area" ? (
                    <button type="button" className={quiet} aria-label={`Clip to ${item.name}`} onClick={() => run("clip.from_area", { id: item.id })}>
                      Clip
                    </button>
                  ) : null}
                  <button type="button" className={quiet} aria-label={`Delete ${item.name}`} onClick={() => run("measure.delete", { id: item.id })}>
                    Delete
                  </button>
                </span>
              </div>
              <dl className="mt-0.5 grid grid-cols-[auto_1fr] gap-x-3 text-[11.5px]">
                {item.values.map((value) => (
                  <div key={value.label} className="contents">
                    <dt className="text-[var(--ink-dim)]">{value.label}</dt>
                    <dd className="text-right tabular-nums text-[var(--ink)]">{value.text}</dd>
                  </div>
                ))}
              </dl>
            </li>
          ))}
        </ul>
      ) : null}

      <div className="mt-2 flex items-center justify-between gap-2">
        <div className="flex items-center gap-1" role="group" aria-label="Units">
          {[false, true].map((feet) => (
            <button
              key={String(feet)}
              type="button"
              aria-pressed={units.feet === feet}
              className={`h-6 rounded border px-2 text-[11.5px] ${units.feet === feet ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] hover:bg-[var(--hover)]"}`}
              onClick={() => run("units.set", { feet })}
            >
              {feet ? "ft" : "m"}
            </button>
          ))}
          <button type="button" className={quiet} aria-label="Fewer decimals" disabled={units.decimals <= 0} onClick={() => run("units.set", { decimals: units.decimals - 1 })}>
            .0
          </button>
          <button type="button" className={quiet} aria-label="More decimals" disabled={units.decimals >= 6} onClick={() => run("units.set", { decimals: units.decimals + 1 })}>
            .000
          </button>
        </div>
        <button type="button" className={quiet} disabled={measure.items.length === 0} onClick={() => run("measure.clear")}>
          Clear all
        </button>
      </div>
    </section>
  );
}
