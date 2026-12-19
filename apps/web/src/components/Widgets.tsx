"use client";

import { save } from "@/engine/bridge";
import { run, useStore, useTopic } from "@/engine/store";
import { chooseControls, chooseFiles, chooseFolder, chooseLabels, chooseOrthophoto, choosePackages, chooseProject } from "./FileDrop";
import { Plot, type PlotWidget } from "./Plot";
import { saveProject } from "./Tabs";
import { PhotoView, type PhotoWidget } from "./PhotoView";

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
  /** The one main action of a panel: full width and filled. */
  primary?: boolean;
  /** A field that sends with every key, not only when left. */
  live?: boolean;
  /** A fold: how many things it holds, what its title adds, and whether it is open. */
  count?: number;
  note?: string;
  open?: boolean;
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
  // Draw once at the wanted size, with no effect of an agent's work in it, and
  // read the picture before the browser clears it.
  engine.resize(stage.clientWidth, stage.clientHeight, dpr * scale);
  engine.frame_clean(performance.now());
  const url = stage.toDataURL("image/png");
  engine.resize(stage.clientWidth, stage.clientHeight, dpr);
  engine.frame(performance.now());
  return url;
}

/** Remove every index kept in this site's storage; ones a file in view still uses stay. */
async function clearKept(): Promise<string> {
  const root = await navigator.storage.getDirectory();
  let removed = 0;
  let kept = 0;
  const names: string[] = [];
  for await (const [name] of (root as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) if (name.startsWith("scene-")) names.push(name);
  for (const name of names) {
    if (await root.removeEntry(name).then(() => true, () => false)) removed += 1;
    else kept += 1;
  }
  return kept > 0 ? `Cleared ${removed} kept files; ${kept} in use by open files stay.` : `Cleared ${removed} kept files.`;
}

/** The few things only the page can do. */
async function act(what: string | undefined, args: Record<string, unknown> | null) {
  const { engine, exportScene } = useStore.getState();
  if (what === "open") chooseFiles();
  else if (what === "folder") chooseFolder();
  else if (what === "notices") window.open("/third-party-notices.txt", "_blank", "noopener");
  else if (what === "download" && args && /^\/downloads\/[\w.-]+$/.test(String(args.path))) {
    // A program the site serves, such as alidian-mcp: saved under its own name.
    const link = document.createElement("a");
    link.href = String(args.path);
    link.download = String(args.path).split("/").pop() ?? "";
    link.click();
  }
  else if (what === "clear-cache" && engine) engine.say(await clearKept());
  else if (what === "export" && args) exportScene(Number(args.scene), String(args.name), String(args.format));
  else if (what === "csv" && engine) save(new Blob([engine.measures_csv()], { type: "text/csv" }), "alidian-measurements.csv");
  else if (what === "save-geojson" && engine) save(new Blob([engine.drawing_geojson()], { type: "application/geo+json" }), "alidian-drawing.geojson");
  else if (what === "save-dxf" && engine) save(new Blob([engine.drawing_dxf()], { type: "application/dxf" }), "alidian-drawing.dxf");
  else if (what === "save-obj" && engine) save(new Blob([engine.drawing_obj()], { type: "model/obj" }), "alidian-drawing.obj");
  else if (what === "report" && engine) {
    // Rust writes the page; it opens in a window of its own, to print or save as PDF.
    const now = new Date();
    const day = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
    const blob = new Blob([engine.report_html(day, picture(1) ?? undefined)], { type: "text/html" });
    const url = URL.createObjectURL(blob);
    // The window reads the page at once; a blocked window still gets the report, as a file.
    if (window.open(url, "_blank")) setTimeout(() => URL.revokeObjectURL(url), 60_000);
    else {
      URL.revokeObjectURL(url);
      save(blob, "alidian-report.html");
    }
  }
  else if (what === "save-project" && engine) {
    // Saved under the tab's name; the tab has no unsaved changes then.
    const tabs = JSON.parse(engine.snapshot("tabs")) as { tabs: Array<{ id: number; name: string; front: boolean }> };
    const front = tabs.tabs.find((t) => t.front);
    saveProject(engine.front(), front?.name ?? "alidian-project");
  }
  else if (what === "open-project") chooseProject();
  else if (what === "labels-export" && engine) save(new Blob([engine.labels_json()], { type: "application/json" }), "alidian-labels.json");
  else if (what === "labels-import") chooseLabels();
  else if (what === "merge-packages") choosePackages();
  else if (what === "ortho") chooseOrthophoto();
  else if (what === "controls") chooseControls();
  else if (what === "grid-ascii" && engine && args) {
    const text = engine.result_grid_ascii(Number(args.result), Number(args.grid));
    if (text) save(new Blob([text], { type: "text/plain" }), `alidian-grid-${Number(args.result)}-${Number(args.grid) + 1}.asc`);
  } else if (what === "result-csv" && engine && args) {
    const csv = engine.result_csv(Number(args.result));
    if (csv) save(new Blob([csv], { type: "text/csv" }), `alidian-result-${Number(args.result)}.csv`);
  }
  else if (what === "metrics-csv" && engine) save(new Blob([engine.metrics_csv()], { type: "text/csv" }), "alidian-metrics.csv");
  else if (what === "save-recipe" && engine && args) {
    const text = engine.recipe_file(String(args.name));
    if (text) save(new Blob([text], { type: "application/json" }), String(args.file ?? "recipe.json"));
  }
  else if (what === "save-package" && engine && args) {
    try {
      save(new Blob([engine.package_json(String(args.task))], { type: "application/json" }), String(args.file ?? "task.alidian"));
    } catch (reason) {
      engine.say(reason instanceof Error ? reason.message : String(reason));
    }
  }
  else if (what === "label-files" && engine && args) {
    const kind = String(args.kind);
    try {
      save(new Blob([engine.label_files(kind) as BlobPart], { type: "application/zip" }), `alidian-${kind.replace("_", "-")}-labels.zip`);
    } catch (reason) {
      engine.say(reason instanceof Error ? reason.message : String(reason));
    }
  }
  else if (what === "picture" || what === "picture2") {
    const url = picture(what === "picture2" ? 2 : 1);
    if (url) save(await (await fetch(url)).blob(), what === "picture2" ? "alidian-view-2x.png" : "alidian-view.png");
  }
}

const TONE: Record<string, string> = { dim: "text-[var(--ink-dim)]", plain: "text-[var(--ink)]", warn: "text-[var(--warn)]", bad: "text-[var(--bad)]" };
const field = "rounded border border-[var(--line)] bg-transparent px-1.5 text-[11.5px] tabular-nums text-[var(--ink)] outline-none focus-visible:border-[var(--focus)]";
const ring = "focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)]";
/** A button's look: the panel's main action, or a chip that can be pressed in. */
const look = (primary: boolean | undefined, on: boolean) =>
  primary ? "w-full border-transparent bg-[var(--ink)] font-medium text-[var(--stage)] enabled:hover:bg-[var(--ink-dim)]" : chip(on);
const press = "transition-[background-color,color,transform] duration-100 active:enabled:translate-y-px";
/**
 * A grid of `n` options, n across where they fit; in a narrow panel (an iPad
 * standing up) fewer across, none squeezed below 4rem.
 */
const columnsOf = (n: number) => `repeat(auto-fill, minmax(max(4rem, calc((100% - ${n - 1} * 0.25rem) / ${n})), 1fr))`;
const chip = (on: boolean) => (on ? "border-[var(--line-strong)] bg-[var(--pressed)] text-[var(--ink)]" : "border-[var(--line)] text-[var(--ink-dim)] enabled:hover:bg-[var(--hover)] enabled:hover:text-[var(--ink)]");

function hex(rgb: [number, number, number]): string {
  return `#${rgb.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
}

function One({ widget: w }: { widget: Widget }) {
  switch (w.w) {
    case "heading":
      return <h3 className="mb-1 mt-2.5 self-stretch text-[11px] font-medium uppercase tracking-[0.08em] text-[var(--ink-dim)] first:mt-0">{w.text}</h3>;
    case "text":
      return (
        <p className={`self-stretch text-[11.5px] ${TONE[w.tone ?? "plain"] ?? ""}`} role={w.tone === "bad" ? "alert" : w.testid === "measure-hint" ? "status" : undefined} data-testid={w.testid || undefined}>
          {w.text}
        </p>
      );
    case "row":
      return (
        // In a narrow panel (an iPad's) the controls go under their label rather than over it:
        // a label never shrinks below its longest word.
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 self-stretch py-0.5">
          <span className="min-w-min flex-1 text-[11.5px] leading-snug text-[var(--ink-dim)]">{w.label}</span>
          <div className="ml-auto flex max-w-full shrink-0 items-center gap-1.5 [&>*]:min-w-0 [&>*]:self-center">
            <Widgets items={w.items ?? []} />
          </div>
        </div>
      );
    case "pairs":
      return (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 self-stretch text-[11.5px]">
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
        <div role="radiogroup" aria-label={w.label} className={w.columns ? "grid gap-1 self-stretch" : "flex flex-wrap gap-1"} style={w.columns ? { gridTemplateColumns: columnsOf(w.columns) } : undefined}>
          {(w.options as Option[]).map((option) => (
            <button key={option.label} type="button" role="radio" aria-checked={option.on} disabled={option.disabled} title={option.title || undefined} className={`h-7 min-w-7 truncate rounded border px-1.5 text-[11.5px] disabled:cursor-not-allowed disabled:opacity-40 ${press} ${ring} ${chip(option.on)}`} onClick={() => fire(option.run)}>
              {option.label}
            </button>
          ))}
        </div>
      );
    case "group":
      return (
        <div role="group" aria-label={w.label} className="flex flex-wrap gap-1 self-stretch">
          <Widgets items={w.items ?? []} />
        </div>
      );
    case "link":
      return (
        <button type="button" title={w.title || undefined} className={`group -mx-1 flex items-start gap-1.5 self-stretch rounded px-1 py-0.5 text-left text-[11.5px] transition-colors hover:bg-[var(--hover)] ${ring} ${TONE[w.tone ?? "plain"] ?? ""}`} onClick={() => fire(w.run)} data-testid="link">
          <span className="min-w-0 flex-1">{w.text}</span>
          <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true" className="mt-[3px] shrink-0 opacity-40 transition-opacity group-hover:opacity-100">
            <path d="M8 1.5 L8 4.5 M8 11.5 L8 14.5 M1.5 8 L4.5 8 M11.5 8 L14.5 8 M8 5.5 A2.5 2.5 0 1 1 8 10.5 A2.5 2.5 0 1 1 8 5.5" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
          </svg>
        </button>
      );
    case "button":
      return (
        <button type="button" title={w.title || undefined} aria-label={w.title || undefined} aria-pressed={w.pressed ?? undefined} disabled={w.disabled} className={`${(w.label?.length ?? 0) > 40 ? "h-auto min-h-7 py-1 text-left leading-snug" : "min-h-7 py-0.5 leading-tight"} max-w-full shrink-0 rounded border px-2 text-[11.5px] disabled:opacity-40 ${press} ${ring} ${look(w.primary, w.pressed === true)}`} onClick={() => fire(w.run)}>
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
          className={`${field} h-6 w-[4.5rem]`}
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
      // A live field keeps its own element while the engine follows it; the
      // others are rebuilt when the engine's value changes. A field the engine
      // holds empty takes new entries, and empties itself once one is sent.
      return (
        <input
          type="text"
          aria-label={w.label}
          placeholder={w.placeholder}
          className={`${field} h-7 w-full min-w-0`}
          key={w.live ? w.label : String(w.value)}
          defaultValue={String(w.value ?? "")}
          onChange={w.live ? (e) => fire(w.run, e.target.value) : undefined}
          onBlur={
            w.live
              ? undefined
              : (e) => {
                  const next = e.target.value;
                  if (next.trim() === "" || next === w.value) return;
                  fire(w.run, next);
                  if (!w.value) e.target.value = "";
                }
          }
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
      );
    case "select":
      return (
        <select aria-label={w.label} className={`${field} h-6 max-w-[9rem]`} value={String(w.value)} onChange={(e) => fire(w.run, e.target.value)}>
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
      return <div className="h-2.5 self-stretch rounded-sm border border-[var(--line)]" style={{ background: stops.length ? `linear-gradient(90deg, ${stops.length === 1 ? `${stops[0]}, ${stops[0]}` : stops.join(", ")})` : "none" }} data-testid="ramp-preview" />;
    }
    case "progress": {
      const percent = Math.round(Number(w.value) * 100);
      return (
        <div className="h-[3px] self-stretch overflow-hidden rounded-full bg-[var(--pressed)]" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} aria-label={w.label}>
          <div className="h-full bg-[var(--ink)] transition-[width] duration-150" style={{ width: `${percent}%` }} />
        </div>
      );
    }
    case "card":
      return (
        <div className="flex flex-col items-start gap-1 self-stretch rounded border border-[var(--line)] px-2 py-1.5" data-testid={w.testid || undefined} data-state={w.state || undefined}>
          <span className="truncate text-[11.5px] text-[var(--ink)]" title={w.title}>
            {w.title}
          </span>
          <Widgets items={w.items ?? []} />
        </div>
      );
    case "fold": {
      // A group that opens and closes: a title row with its count, then what it lists.
      const named = `${w.label}, ${w.count}${w.note ? `, ${w.note}` : ""}`;
      return (
        <section className="-my-0.5 flex flex-col self-stretch" data-testid="fold" data-open={w.open ? "true" : "false"}>
          <button type="button" aria-expanded={w.open === true} aria-label={named} className={`flex h-7 w-full items-center gap-1.5 rounded px-1 text-left text-[11.5px] transition-colors duration-100 hover:bg-[var(--hover)] ${ring}`} onClick={() => fire(w.run)}>
            <svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true" className={`shrink-0 text-[var(--ink-dim)] transition-transform duration-100 ${w.open ? "rotate-90" : ""}`}>
              <path d="M2.5 1l3 3-3 3" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" />
            </svg>
            <span aria-hidden="true" className={`h-2 w-2 shrink-0 rounded-full ${w.rgb ? "" : "border border-[var(--line-strong)]"}`} style={w.rgb ? { background: hex(w.rgb) } : undefined} />
            <span className="min-w-0 flex-1 truncate text-[var(--ink)]">{w.label}</span>
            {w.note ? <span className="shrink-0 text-[var(--ink)]">{w.note}</span> : null}
            {w.note ? (
              <span aria-hidden="true" className="shrink-0 text-[var(--ink-dim)]">
                {"·"}
              </span>
            ) : null}
            <span className="shrink-0 tabular-nums text-[var(--ink-dim)]">{w.count}</span>
          </button>
          {w.open ? (
            <div role="group" aria-label={w.label} className="flex flex-wrap gap-1 pb-1.5 pl-[18px] pt-1">
              <Widgets items={w.items ?? []} />
            </div>
          ) : null}
        </section>
      );
    }
    case "plot":
      return <Plot w={w as unknown as PlotWidget} />;
    case "photo":
      return <PhotoView w={w as unknown as PhotoWidget} />;
    case "action":
      return (
        <button type="button" title={w.title || undefined} aria-label={w.title || undefined} disabled={w.disabled} className={`min-h-7 max-w-full shrink-0 rounded border px-2 py-0.5 text-[11.5px] leading-tight disabled:opacity-40 ${press} ${ring} ${look(w.primary, false)}`} onClick={() => void act(w.what, (w as { args?: Record<string, unknown> | null }).args ?? null)}>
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

/** The widgets of one panel, drawn from the engine's description of it. */
export function PanelBody({ id }: { id: string }) {
  const panel = (useTopic("panels") as PanelInfo[] | undefined)?.find((p) => p.id === id);
  return panel ? <Widgets items={panel.widgets} /> : null;
}
