"use client";

import { save } from "@/engine/bridge";
import { run, useStore, useTopic } from "@/engine/store";
import { chooseFiles } from "./FileDrop";

/** A command with its arguments; `arg` names where a widget's own value goes. */
interface Run {
  id: string;
  args: Record<string, unknown> | null;
  arg?: string;
}

interface Option {
  label: string;
  title: string;
  on: boolean;
  disabled: boolean;
  run: Run;
}

/** One widget as the engine describes it. Which fields are set depends on `w`. */
export interface Widget {
  w: string;
  label?: string;
  title?: string;
  text?: string;
  tone?: string;
  testid?: string;
  state?: string;
  items?: Widget[];
  rows?: Array<[string, string]>;
  options?: Array<Option | string>;
  columns?: number;
  pressed?: boolean | null;
  disabled?: boolean;
  on?: boolean;
  value?: number | string;
  min?: number;
  max?: number;
  step?: number;
  shown?: string;
  placeholder?: string;
  rgb?: [number, number, number];
  stops?: Array<[number, [number, number, number]]>;
  what?: string;
  run?: Run;
}

export interface PanelInfo {
  id: string;
  title: string;
  widgets: Widget[];
}

/** Run a widget's command, with its own value in place if it has one. */
function fire(r: Run | undefined, value?: unknown) {
  if (!r) return;
  run(r.id, r.arg ? { ...(r.args ?? {}), [r.arg]: value } : (r.args ?? undefined));
}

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

/** The few things only the page can do. */
async function act(what: string | undefined, args: Record<string, unknown> | null) {
  const { engine, exportScene } = useStore.getState();
  if (what === "open") chooseFiles();
  else if (what === "export" && args) exportScene(Number(args.scene), String(args.name), String(args.format));
  else if (what === "csv" && engine) save(new Blob([engine.measures_csv()], { type: "text/csv" }), "datum-measurements.csv");
  else if (what === "picture" || what === "picture2") {
    const url = picture(what === "picture2" ? 2 : 1);
    if (url) save(await (await fetch(url)).blob(), what === "picture2" ? "datum-view-2x.png" : "datum-view.png");
  }
}

const TONE: Record<string, string> = { dim: "text-[var(--ink-dim)]", plain: "text-[var(--ink)]", warn: "text-[var(--warn)]", bad: "text-[var(--bad)]" };
const field = "h-6 rounded border border-[var(--line)] bg-transparent px-1.5 text-[11.5px] tabular-nums text-[var(--ink)] outline-none focus-visible:border-[var(--focus)]";
const ring = "focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)]";
const chip = (on: boolean) => (on ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] enabled:hover:bg-[var(--hover)] enabled:hover:text-[var(--ink)]");

function hex(rgb: [number, number, number]): string {
  return `#${rgb.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
}

function One({ widget: w }: { widget: Widget }) {
  switch (w.w) {
    case "heading":
      return <h3 className="mb-1 mt-2.5 text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)] first:mt-0">{w.text}</h3>;
    case "text":
      return (
        <p className={`text-[11.5px] ${TONE[w.tone ?? "plain"] ?? ""}`} role={w.tone === "bad" ? "alert" : w.testid === "measure-hint" ? "status" : undefined} data-testid={w.testid || undefined}>
          {w.text}
        </p>
      );
    case "row":
      return (
        <div className="flex items-center justify-between gap-3 py-0.5">
          <span className="shrink-0 text-[11.5px] text-[var(--ink-dim)]">{w.label}</span>
          <div className="flex min-w-0 items-center gap-1.5">
            <Widgets items={w.items ?? []} />
          </div>
        </div>
      );
    case "pairs":
      return (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 text-[11.5px]">
          {(w.rows ?? []).map(([label, value]) => (
            <div key={label} className="contents">
              <dt className="text-[var(--ink-dim)]">{label}</dt>
              <dd className="text-right tabular-nums text-[var(--ink)]">{value}</dd>
            </div>
          ))}
        </dl>
      );
    case "choice":
      return (
        <div role="radiogroup" aria-label={w.label} className={w.columns ? "grid gap-1" : "flex gap-1"} style={w.columns ? { gridTemplateColumns: `repeat(${w.columns}, minmax(0, 1fr))` } : undefined}>
          {(w.options as Option[]).map((option) => (
            <button key={option.label} type="button" role="radio" aria-checked={option.on} disabled={option.disabled} title={option.title || undefined} className={`h-7 min-w-7 truncate rounded border px-1.5 text-[11.5px] transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${ring} ${chip(option.on)}`} onClick={() => fire(option.run)}>
              {option.label}
            </button>
          ))}
        </div>
      );
    case "group":
      return (
        <div role="group" aria-label={w.label} className="flex flex-wrap gap-1">
          <Widgets items={w.items ?? []} />
        </div>
      );
    case "button":
      return (
        <button type="button" title={w.title || undefined} aria-label={w.title || undefined} aria-pressed={w.pressed ?? undefined} disabled={w.disabled} className={`h-7 rounded border px-2 text-[11.5px] transition-colors disabled:opacity-40 ${ring} ${chip(w.pressed === true)}`} onClick={() => fire(w.run)}>
          {w.label}
        </button>
      );
    case "toggle":
      return (
        <button type="button" role="switch" aria-checked={w.on} aria-label={w.label} className={`h-[18px] w-8 rounded-full border transition-colors ${ring} ${w.on ? "border-transparent bg-[var(--ink)]" : "border-[var(--line-strong)] bg-transparent"}`} onClick={() => fire(w.run)}>
          <span className={`block h-3 w-3 rounded-full transition-transform ${w.on ? "translate-x-[15px] bg-[var(--stage)]" : "translate-x-[2px] bg-[var(--ink-dim)]"}`} />
        </button>
      );
    case "check":
      return (
        <label className="flex min-w-0 items-center gap-1.5 text-[11.5px] text-[var(--ink)]">
          <input type="checkbox" className="accent-[var(--ink)]" checked={w.on} aria-label={w.label} onChange={() => fire(w.run)} />
          <span className="truncate">{w.label}</span>
        </label>
      );
    case "slider":
      return (
        <>
          <input type="range" aria-label={w.label} min={w.min} max={w.max} step={w.step} className="w-28 accent-[var(--ink)]" value={Number(w.value)} onChange={(e) => fire(w.run, Number(e.target.value))} />
          <span className="w-6 text-right text-[11.5px] tabular-nums text-[var(--ink)]">{w.shown}</span>
        </>
      );
    case "number": {
      // Sent when the field is left or Enter is pressed, not on every key.
      const shown = Number(Number(w.value).toFixed(3));
      return (
        <input
          type="number"
          aria-label={w.label}
          title={w.label}
          className={`${field} w-[4.4rem]`}
          step="any"
          key={shown}
          defaultValue={shown}
          onBlur={(e) => {
            const next = Number(e.target.value);
            if (e.target.value !== "" && Number.isFinite(next) && next !== shown) fire(w.run, next);
          }}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
      );
    }
    case "field":
      return <input type="text" aria-label={w.label} placeholder={w.placeholder} className={`${field} min-w-0 flex-1`} key={String(w.value)} defaultValue={String(w.value ?? "")} onBlur={(e) => e.target.value !== w.value && fire(w.run, e.target.value)} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />;
    case "select":
      return (
        <select aria-label={w.label} className={`${field} max-w-[9rem]`} value={String(w.value)} onChange={(e) => fire(w.run, e.target.value)}>
          {(w.options as string[]).map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
        </select>
      );
    case "color":
      return <input type="color" aria-label={w.label} className="h-6 w-10 cursor-pointer rounded border border-[var(--line)] bg-transparent" value={hex(w.rgb ?? [0, 0, 0])} onChange={(e) => fire(w.run, [1, 3, 5].map((at) => Number.parseInt(e.target.value.slice(at, at + 2), 16) || 0))} />;
    case "gradient": {
      const stops = (w.stops ?? []).map(([at, [r, g, b]]) => `rgb(${r} ${g} ${b}) ${(at * 100).toFixed(1)}%`);
      return <div className="h-2.5 rounded-sm border border-[var(--line)]" style={{ background: stops.length ? `linear-gradient(90deg, ${stops.length === 1 ? `${stops[0]}, ${stops[0]}` : stops.join(", ")})` : "none" }} data-testid="ramp-preview" />;
    }
    case "progress": {
      const percent = Math.round(Number(w.value) * 100);
      return (
        <div className="h-[3px] overflow-hidden rounded-full bg-[var(--pressed)]" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} aria-label={w.label}>
          <div className="h-full bg-[var(--ink)] transition-[width] duration-150" style={{ width: `${percent}%` }} />
        </div>
      );
    }
    case "card":
      return (
        <div className="flex flex-col gap-1 rounded border border-[var(--line)] px-2 py-1.5" data-testid={w.testid || undefined} data-state={w.state || undefined}>
          <span className="truncate text-[11.5px] text-[var(--ink)]" title={w.title}>
            {w.title}
          </span>
          <Widgets items={w.items ?? []} />
        </div>
      );
    case "action":
      return (
        <button type="button" title={w.title || undefined} aria-label={w.title || undefined} disabled={w.disabled} className={`h-7 rounded border px-2 text-[11.5px] transition-colors disabled:opacity-40 ${ring} ${chip(false)}`} onClick={() => void act(w.what, (w as { args?: Record<string, unknown> | null }).args ?? null)}>
          {w.label}
        </button>
      );
    default:
      return null;
  }
}

export function Widgets({ items }: { items: Widget[] }) {
  return (
    <>
      {items.map((widget, index) => (
        <One key={`${widget.w}-${widget.label ?? widget.title ?? widget.text ?? ""}-${index}`} widget={widget} />
      ))}
    </>
  );
}

/** One panel, drawn from the engine's description of it. */
export function PanelView({ id, className, always }: { id: string; className?: string; always?: boolean }) {
  const panel = (useTopic("panels") as PanelInfo[] | undefined)?.find((p) => p.id === id);
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const jobs = useTopic("jobs")?.length ?? 0;
  // Until something is open (or being opened) there is nothing to control.
  if (!panel || (scenes === 0 && !(always && jobs > 0))) return null;
  return (
    <section aria-label={panel.title} className={`pointer-events-auto flex flex-col gap-1.5 overflow-y-auto rounded-md border border-[var(--line)] bg-[var(--panel)] px-3 py-2.5 ${className ?? ""}`} data-testid={`${id}-panel`}>
      <Widgets items={panel.widgets} />
    </section>
  );
}
