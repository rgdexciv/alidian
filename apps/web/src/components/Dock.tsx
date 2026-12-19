"use client";

import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { create } from "zustand";
import { Engine } from "@/engine/load";
import { run, useTopic } from "@/engine/store";
import { PanelBody, type PanelInfo } from "./Widgets";

/** The layout as the engine keeps it (crates/alidian-core/src/layout.rs). */
type Tree = { kind: "split"; dir: "row" | "column"; ratio: number; a: Tree; b: Tree } | { kind: "tabs"; panels: string[]; active: number } | { kind: "view" };

interface Drop {
  panel: string;
  x: number;
  y: number;
  /** The panel or "view" it would land beside, and on which side. */
  target: string | null;
  side: string | null;
  rect: DOMRect | null;
}

/** A tab being dragged to a new place. */
const useDrag = create<{ drop: Drop | null }>(() => ({ drop: null }));

/** What is under the pointer while a tab is dragged. The engine decides the side. */
function dropAt(panel: string, x: number, y: number): Drop {
  for (const leaf of document.querySelectorAll<HTMLElement>("[data-leaf]")) {
    const rect = leaf.getBoundingClientRect();
    if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) continue;
    const stack = leaf.dataset.leaf === "view" ? null : (leaf.dataset.leaf ?? "").split(" ");
    const target = stack ? (stack.find((p) => p !== panel) ?? panel) : "view";
    if (target === panel) break;
    return { panel, x, y, target, side: Engine.dock_side(x - rect.left, y - rect.top, rect.width, rect.height, stack !== null), rect };
  }
  return { panel, x, y, target: null, side: null, rect: null };
}

function useTitles(): (id: string) => string {
  const panels = useTopic("panels") as PanelInfo[] | undefined;
  return (id) => panels?.find((p) => p.id === id)?.title ?? id;
}

const ring = "focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--focus)]";

function Divider({ path, row, ratio, box }: { path: number[]; row: boolean; ratio: number; box: React.RefObject<HTMLDivElement | null> }) {
  const frame = useRef(0);
  const latest = useRef(ratio);
  const dragging = useRef(false);
  // One resize per frame, however fast the pointer moves.
  const send = (value: number) => {
    latest.current = value;
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      run("layout.resize", { path, ratio: latest.current });
    });
  };
  useEffect(() => () => cancelAnimationFrame(frame.current), []);
  const at = (e: React.PointerEvent) => {
    const r = box.current?.getBoundingClientRect();
    if (!r) return ratio;
    return row ? (e.clientX - r.left) / Math.max(1, r.width) : (e.clientY - r.top) / Math.max(1, r.height);
  };
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation={row ? "vertical" : "horizontal"}
      aria-valuemin={10}
      aria-valuemax={90}
      aria-valuenow={Math.round(ratio * 100)}
      aria-label="Resize the panels on either side"
      data-testid="divider"
      className={`group relative shrink-0 touch-none ${row ? "w-1.5 cursor-col-resize touch:before:-inset-x-2.5" : "h-1.5 cursor-row-resize touch:before:-inset-y-2.5"} touch:before:absolute touch:before:inset-0 touch:before:content-[''] ${ring}`}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        dragging.current = true;
      }}
      onPointerMove={(e) => dragging.current && send(at(e))}
      onPointerUp={() => (dragging.current = false)}
      onPointerCancel={() => (dragging.current = false)}
      onKeyDown={(e) => {
        const step = { ArrowLeft: -0.02, ArrowUp: -0.02, ArrowRight: 0.02, ArrowDown: 0.02 }[e.key];
        if (step === undefined) return;
        e.preventDefault();
        e.stopPropagation();
        run("layout.resize", { path, ratio: ratio + step });
      }}
    >
      <span className={`absolute rounded-full bg-[var(--line-strong)] opacity-0 transition-opacity group-hover:opacity-100 group-active:bg-[var(--focus)] group-active:opacity-100 touch:opacity-60 ${row ? "inset-y-0 left-1/2 w-px -translate-x-1/2" : "inset-x-0 top-1/2 h-px -translate-y-1/2"}`} />
    </div>
  );
}

function Split({ node, path }: { node: Extract<Tree, { kind: "split" }>; path: number[] }) {
  const box = useRef<HTMLDivElement>(null);
  const row = node.dir === "row";
  return (
    <div ref={box} className={`flex min-h-0 min-w-0 flex-1 ${row ? "flex-row" : "flex-col"}`}>
      <div className="flex min-h-0 min-w-0" style={{ flex: `0 0 calc(${(node.ratio * 100).toFixed(3)}% - 3px)` }}>
        <Branch node={node.a} path={[...path, 0]} />
      </div>
      <Divider path={path} row={row} ratio={node.ratio} box={box} />
      <div className="flex min-h-0 min-w-0 flex-1">
        <Branch node={node.b} path={[...path, 1]} />
      </div>
    </div>
  );
}

/** Panels that are closed, offered back from any stack's "+" menu. */
function AddPanel({ into }: { into: string }) {
  const layout = useTopic("layout");
  const title = useTitles();
  const [open, setOpen] = useState(false);
  const menu = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => !menu.current?.contains(e.target as Node | null) && setOpen(false);
    window.addEventListener("pointerdown", away);
    return () => window.removeEventListener("pointerdown", away);
  }, [open]);
  const closed = (layout?.panels ?? []).filter((p) => !layout?.open.includes(p));
  if (closed.length === 0) return null;
  return (
    <div ref={menu} className="relative ml-auto shrink-0">
      <button type="button" aria-label="Open a closed panel here" aria-expanded={open} className={`grid h-6 w-6 place-items-center rounded text-[var(--ink-dim)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--ink)] active:translate-y-px ${ring}`} onClick={() => setOpen(!open)}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M5 1v8M1 5h8" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
        </svg>
      </button>
      {open ? (
        <ul role="menu" className="absolute right-0 top-7 z-20 min-w-36 rounded-md border border-[var(--line)] bg-[var(--panel)] p-1 shadow-[0_8px_24px_rgb(0_0_0/0.28)]">
          {closed.map((panel) => (
            <li key={panel} role="none">
              <button
                type="button"
                role="menuitem"
                className={`flex h-7 w-full items-center rounded px-2 text-left text-[12px] text-[var(--ink)] hover:bg-[var(--hover)] ${ring}`}
                onClick={() => {
                  setOpen(false);
                  run("layout.open", { panel });
                  run("layout.move", { panel, target: into, side: "tab" });
                }}
              >
                {title(panel)}
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

/**
 * The tabs of a stack, each with its whole name on one line. Where they do
 * not all fit, the strip scrolls sideways: by the arrows at its ends, which
 * are there only then, or by the wheel. The tab in front is kept in sight.
 */
function TabStrip({ shown, children }: { shown: string; children: ReactNode }) {
  const scroller = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const before = useRef<HTMLButtonElement>(null);
  const after = useRef<HTMLButtonElement>(null);
  // Whether tabs lie hidden to the left and to the right; null while they all fit.
  const [more, setMore] = useState<{ left: boolean; right: boolean } | null>(null);
  const measure = useCallback(() => {
    const el = scroller.current;
    if (!el) return;
    // The arrows take room of their own: the tabs are measured against the strip without them.
    const arrows = (before.current?.offsetWidth ?? 0) + (after.current?.offsetWidth ?? 0);
    const next = el.scrollWidth > el.clientWidth + arrows + 1 ? { left: el.scrollLeft > 1, right: el.scrollLeft + el.clientWidth < el.scrollWidth - 1 } : null;
    setMore((was) => (was && next ? (was.left === next.left && was.right === next.right ? was : next) : next));
  }, []);
  useEffect(() => {
    const [el, tabs] = [scroller.current, inner.current];
    if (!el || !tabs) return;
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    watch.observe(tabs);
    measure();
    return () => watch.disconnect();
  }, [measure]);
  const scrolls = more !== null;
  useEffect(() => {
    const el = scroller.current;
    const tab = el?.querySelector<HTMLElement>(`[data-tab="${shown}"]`);
    if (!el || !tab) return;
    const [from, to] = [tab.offsetLeft, tab.offsetLeft + tab.offsetWidth];
    if (from < el.scrollLeft) el.scrollLeft = from;
    else if (to > el.scrollLeft + el.clientWidth) el.scrollLeft = to - el.clientWidth;
  }, [shown, scrolls]);
  const step = (dir: -1 | 1) => {
    const el = scroller.current;
    if (!el) return;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    el.scrollBy({ left: dir * Math.max(80, el.clientWidth * 0.7), behavior: calm ? "auto" : "smooth" });
  };
  // An arrow at its end stays where it is, dimmed, so the strip does not jump and the keyboard keeps its place.
  const arrow = (dir: -1 | 1, ref: RefObject<HTMLButtonElement | null>, on: boolean) => (
    <button
      ref={ref}
      type="button"
      aria-label={dir < 0 ? "Show the tabs to the left" : "Show the tabs to the right"}
      aria-disabled={!on}
      className={`grid h-6 w-5 shrink-0 place-items-center rounded text-[var(--ink-dim)] transition-colors ${on ? "hover:bg-[var(--hover)] hover:text-[var(--ink)]" : "cursor-default opacity-30"} ${ring}`}
      onClick={() => on && step(dir)}
    >
      <svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true">
        <path d={dir < 0 ? "M5.5 1l-3 3 3 3" : "M2.5 1l3 3-3 3"} fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </button>
  );
  return (
    <>
      {more ? arrow(-1, before, more.left) : null}
      {/* A pixel lower than the strip, so the line under the tab in front lies on the strip's own. */}
      <div
        ref={scroller}
        role="tablist"
        className="relative -mb-px flex min-w-0 flex-1 self-stretch overflow-x-auto overflow-y-hidden [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
        onScroll={measure}
        onWheel={(e) => {
          if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) e.currentTarget.scrollLeft += e.deltaY;
        }}
      >
        <div ref={inner} className="flex h-full w-max items-center gap-0.5">
          {children}
        </div>
      </div>
      {more ? arrow(1, after, more.right) : null}
    </>
  );
}

function Stack({ node }: { node: Extract<Tree, { kind: "tabs" }> }) {
  const title = useTitles();
  const shown = node.panels[node.active] ?? node.panels[0];
  const drag = (panel: string) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const [x0, y0] = [e.clientX, e.clientY];
    let moving = false;
    const move = (ev: PointerEvent) => {
      if (!moving && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return;
      moving = true;
      useDrag.setState({ drop: dropAt(panel, ev.clientX, ev.clientY) });
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (!moving) return;
      const drop = dropAt(panel, ev.clientX, ev.clientY);
      useDrag.setState({ drop: null });
      if (drop.target && drop.side) run("layout.move", { panel, target: drop.target, side: drop.side });
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  return (
    <section aria-label={title(shown)} data-leaf={node.panels.join(" ")} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-md border border-[var(--line)] bg-[var(--panel)]">
      <div className="flex h-8 shrink-0 items-center gap-0.5 border-b border-[var(--line)] px-1">
        <TabStrip shown={shown}>
        {node.panels.map((panel) => {
          const on = panel === shown;
          return (
            <div key={panel} data-tab={panel} className={`group relative flex h-full shrink-0 items-center ${on ? "after:absolute after:inset-x-2 after:bottom-0 after:h-px after:bg-[var(--ink)]" : ""}`}>
              <button
                type="button"
                role="tab"
                aria-selected={on}
                data-testid={`tab-${panel}`}
                className={`h-6 touch-none select-none whitespace-nowrap rounded px-2 text-[12px] font-medium tracking-[0.01em] transition-colors ${on ? "text-[var(--ink)]" : "text-[var(--ink-dim)] hover:text-[var(--ink)]"} hover:bg-[var(--hover)] ${ring}`}
                onPointerDown={drag(panel)}
                onClick={() => run("layout.activate", { panel })}
              >
                {title(panel)}
              </button>
              <button
                type="button"
                aria-label={`Close the ${title(panel)} panel`}
                className={`grid h-5 w-5 shrink-0 place-items-center rounded text-[var(--ink-dim)] transition-opacity hover:bg-[var(--hover)] hover:text-[var(--ink)] focus-visible:opacity-100 ${on ? "opacity-60" : "opacity-0 group-hover:opacity-60 touch:opacity-40"} ${ring}`}
                onClick={() => run("layout.close", { panel })}
              >
                <svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true">
                  <path d="M1 1l6 6M7 1L1 7" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" />
                </svg>
              </button>
            </div>
          );
        })}
        </TabStrip>
        <AddPanel into={node.panels[0]} />
      </div>
      <div role="tabpanel" className="flex min-h-0 flex-1 flex-col items-start gap-1.5 overflow-y-auto px-3 py-2.5" data-testid={`${shown}-panel`}>
        <PanelBody id={shown} />
      </div>
    </section>
  );
}

function Branch({ node, path }: { node: Tree; path: number[] }) {
  if (node.kind === "split") return <Split node={node} path={path} />;
  if (node.kind === "tabs") return node.panels.length ? <Stack node={node} /> : null;
  return <div data-leaf="view" className="min-h-0 min-w-0 flex-1" />;
}

/** Where a dragged tab would land, drawn over the layout. */
function DropMark() {
  const drop = useDrag((state) => state.drop);
  const title = useTitles();
  if (!drop) return null;
  const r = drop.rect;
  const half = r && drop.side && drop.side !== "tab";
  const mark = !r
    ? null
    : half
      ? {
          left: drop.side === "right" ? r.left + r.width / 2 : r.left,
          top: drop.side === "bottom" ? r.top + r.height / 2 : r.top,
          width: drop.side === "left" || drop.side === "right" ? r.width / 2 : r.width,
          height: drop.side === "top" || drop.side === "bottom" ? r.height / 2 : r.height,
        }
      : { left: r.left, top: r.top, width: r.width, height: r.height };
  return (
    <div className="pointer-events-none fixed inset-0 z-30" data-testid="drop-mark">
      {mark ? <div className="absolute rounded-md border border-[var(--focus)] bg-[color-mix(in_srgb,var(--focus)_14%,transparent)] transition-all duration-100" style={mark} /> : null}
      <div className="absolute rounded border border-[var(--line-strong)] bg-[var(--panel)] px-2 py-0.5 text-[12px] text-[var(--ink)] shadow-[0_4px_16px_rgb(0_0_0/0.3)]" style={{ left: drop.x + 12, top: drop.y + 10 }}>
        {title(drop.panel)}
      </div>
    </div>
  );
}

/**
 * The panels laid out around the view, as the engine's layout says. Panels can
 * be resized at the dividers, dragged by their tabs to another side of any
 * panel or of the view, stacked as tabs, closed and brought back.
 */
export function Dock() {
  const root = (useTopic("layout")?.dock as { root: Tree } | undefined)?.root;
  if (!root) return <div data-leaf="view" className="absolute inset-0" />;
  return (
    <div className="absolute inset-0 flex p-1.5" data-testid="dock">
      <Branch node={root} path={[]} />
      <DropMark />
    </div>
  );
}

/**
 * Keeps the 3D view over the layout's view slot. The view is never moved in
 * the page, so the engine is never restarted when the panels change.
 */
export function ViewBox({ children, framed }: { children: React.ReactNode; framed: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let raf = 0;
    let last = "";
    const follow = () => {
      const me = box.current;
      const slot = document.querySelector<HTMLElement>('[data-leaf="view"]');
      const parent = me?.offsetParent?.getBoundingClientRect();
      if (me && slot && parent) {
        const r = slot.getBoundingClientRect();
        const place = [r.left - parent.left, r.top - parent.top, r.width, r.height].map((v) => `${Math.round(v * 100) / 100}px`);
        const key = place.join(" ");
        if (key !== last) {
          last = key;
          [me.style.left, me.style.top, me.style.width, me.style.height] = place;
        }
      }
      raf = requestAnimationFrame(follow);
    };
    follow();
    return () => cancelAnimationFrame(raf);
  }, []);
  return (
    <div ref={box} className={`absolute left-0 top-0 h-full w-full overflow-hidden ${framed ? "rounded-md border border-[var(--line)]" : ""}`} data-testid="view-box">
      {children}
    </div>
  );
}
