"use client";

import { useEffect, useRef, useState } from "react";
import { run, useStore } from "@/engine/store";

/** What the engine says to show: each agent's name and colour, and the caption. */
interface ShowText {
  cursors: Array<{ name: string; rgb: string }>;
  caption: { name: string; rgb: string; text: string } | null;
  follow: boolean;
  watch: boolean;
}

/** Pointers the engine reports, and the numbers each takes (see `Session::show_hud`). */
const SLOTS = 4;
const STRIDE = 7;
const CAPTION = 1 + SLOTS * STRIDE;

/**
 * Agents at work, as the engine places them: a pointer for each agent with
 * its name, and a caption under the view saying what it is doing. The engine
 * decides where and when; this only moves them there every frame, without
 * re-rendering. The caption sits at the top of the view, clear of the
 * status line and the panels.
 */
export function Watch() {
  const engine = useStore((state) => state.engine);
  const [text, setText] = useState<ShowText | null>(null);
  const pointers = useRef<Array<HTMLDivElement | null>>([]);
  const ripples = useRef<Array<HTMLSpanElement | null>>([]);
  const caption = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLSpanElement>(null);
  const chip = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!engine) return;
    let raf = 0;
    let rev = -1;
    const clicks = new Array<number>(SLOTS).fill(-1);
    const still = window.matchMedia("(prefers-reduced-motion: reduce)");
    const step = () => {
      let hud: Float32Array;
      try {
        const now = engine.show_rev();
        if (now !== rev) {
          rev = now;
          setText(JSON.parse(engine.show_text()) as ShowText);
        }
        hud = engine.show_hud();
      } catch {
        return; // the engine was shut down
      }
      const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]');
      const scale = stage ? stage.clientWidth / Math.max(1, stage.width) : 1;
      for (let i = 0; i < SLOTS; i++) {
        const pointer = pointers.current[i];
        if (!pointer) continue;
        const at = 1 + i * STRIDE;
        const shown = i < hud[0] && hud[at] === 1;
        pointer.style.opacity = shown ? String(hud[at + 3]) : "0";
        pointer.style.visibility = shown ? "visible" : "hidden";
        if (shown) pointer.style.transform = `translate(${hud[at + 1] * scale}px, ${hud[at + 2] * scale}px)`;
        // A new click ripples where the pointer is.
        const count = hud[at + 4];
        if (clicks[i] >= 0 && count > clicks[i] && shown && !still.matches) {
          ripples.current[i]?.animate(
            [
              { transform: "translate(-50%, -50%) scale(0.3)", opacity: 0.7 },
              { transform: "translate(-50%, -50%) scale(1.6)", opacity: 0 },
            ],
            { duration: 480, easing: "cubic-bezier(0.2, 0.7, 0.3, 1)" },
          );
        }
        clicks[i] = count;
      }
      const box = caption.current;
      if (box) {
        const alpha = hud[CAPTION];
        box.style.opacity = String(alpha);
        box.style.visibility = alpha > 0 ? "visible" : "hidden";
      }
      const progress = hud[CAPTION + 1];
      if (bar.current) {
        bar.current.style.visibility = progress >= 0 ? "visible" : "hidden";
        bar.current.style.transform = `scaleX(${Math.max(0, progress)})`;
      }
      if (chip.current) chip.current.hidden = hud[CAPTION + 2] !== 1;
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [engine]);

  if (!engine || !text?.watch) return null;
  const said = text.caption;
  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden" data-testid="watch">
      {text.cursors.slice(0, SLOTS).map((c, i) => (
        <div
          key={`${i}-${c.name}`}
          ref={(el) => {
            pointers.current[i] = el;
          }}
          className="invisible absolute left-0 top-0 opacity-0 will-change-transform"
          data-testid="agent-pointer"
          aria-hidden="true"
        >
          <span
            ref={(el) => {
              ripples.current[i] = el;
            }}
            className="absolute left-0 top-0 block h-9 w-9 rounded-full border-2 opacity-0"
            style={{ borderColor: c.rgb, transform: "translate(-50%, -50%)" }}
          />
          <svg width="16" height="20" viewBox="0 0 16 20" className="block drop-shadow-[0_1px_2px_rgb(0_0_0/0.45)]">
            <path d="M1.2 1.2 L1.2 15.6 L5 12.1 L7.6 18.2 L10.3 17 L7.7 11 L12.9 11 Z" fill={c.rgb} stroke="#ffffff" strokeWidth="1.2" strokeLinejoin="round" />
          </svg>
          <span className="absolute left-[13px] top-[17px] whitespace-nowrap rounded-[5px] px-1.5 py-px text-[11px] font-medium leading-[16px] text-[#0b0d10] shadow-[0_1px_3px_rgb(0_0_0/0.35)]" style={{ background: c.rgb }}>
            {c.name}
          </span>
        </div>
      ))}
      <div
        ref={caption}
        className="invisible absolute left-1/2 top-3 flex max-w-[min(640px,calc(100%-32px))] -translate-x-1/2 items-center gap-2 overflow-hidden rounded-full border border-[var(--line)] bg-[var(--panel)]/90 py-1 pl-2.5 pr-1.5 text-[12px] opacity-0 shadow-[0_6px_24px_rgb(0_0_0/0.28)] backdrop-blur-md transition-opacity duration-200"
        role="status"
        aria-live="polite"
        data-testid="agent-caption"
      >
        {said ? (
          <>
            <span className="relative flex h-2 w-2 shrink-0">
              <span className="absolute inset-0 animate-ping rounded-full opacity-40 motion-reduce:animate-none" style={{ background: said.rgb }} />
              <span className="relative h-2 w-2 rounded-full" style={{ background: said.rgb }} />
            </span>
            <span className="shrink-0 font-medium text-[var(--ink)]">{said.name}</span>
            <span className="min-w-0 truncate text-[var(--ink-dim)]">{said.text}</span>
          </>
        ) : null}
        <button
          ref={chip}
          type="button"
          hidden
          className="pointer-events-auto ml-1 flex h-6 shrink-0 items-center gap-1 rounded-full border border-[var(--line-strong)] px-2 text-[11.5px] text-[var(--ink)] transition-colors hover:bg-[var(--hover)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--focus)]"
          title="Let the view follow the agent again"
          data-testid="follow-chip"
          onClick={() => run("agents.follow", { on: true })}
        >
          <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 1.5 L8 4.5 M8 11.5 L8 14.5 M1.5 8 L4.5 8 M11.5 8 L14.5 8 M8 5.5 A2.5 2.5 0 1 1 8 10.5 A2.5 2.5 0 1 1 8 5.5" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
          </svg>
          Follow
        </button>
        <span ref={bar} className="invisible absolute inset-x-0 bottom-0 h-[2px] origin-left" style={{ background: said?.rgb ?? "var(--ink)" }} />
      </div>
    </div>
  );
}
