"use client";

import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { startAgent } from "@/engine/agent";
import { Bridge } from "@/engine/bridge";
import { Engine, loadEngine } from "@/engine/load";
import { attach, detach, forgetTab, sync } from "@/engine/store";

declare global {
  interface Window {
    /** The live engine, for browser tests and the console. */
    __alidian?: Engine;
  }
}

type Events = {
  webglcontextlost: Event;
  webglcontextrestored: Event;
  pointerdown: PointerEvent;
  pointermove: PointerEvent;
  pointerup: PointerEvent;
  pointercancel: PointerEvent;
  wheel: WheelEvent;
  contextmenu: MouseEvent;
};

/** Which modifier keys are down, as the engine numbers them. */
function modifiers(e: { ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }): number {
  return (e.ctrlKey ? 1 : 0) | (e.altKey ? 2 : 0) | (e.shiftKey ? 4 : 0) | (e.metaKey ? 8 : 0);
}

function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT";
}

/** Space and Enter on a focused button press the button; they are not commands then. */
function pressesControl(e: KeyboardEvent): boolean {
  return (e.key === " " || e.key === "Enter") && e.target instanceof HTMLElement && e.target.closest("button, [role=button], [role=tab], [role=switch], [role=radio], [role=menuitem], a[href]") !== null;
}

/**
 * The 3D view: owns the engine's lifetime and reports input to it. It decides
 * nothing; what a key or a drag means is up to the engine.
 */
export function Stage() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let dead = false;
    let raf = 0;
    let engine: Engine | null = null;
    const undo: Array<() => void> = [];

    const listen = <K extends keyof Events>(type: K, fn: (e: Events[K]) => void, options?: AddEventListenerOptions) => {
      canvas.addEventListener(type, fn as EventListener, options);
      undo.push(() => canvas.removeEventListener(type, fn as EventListener, options));
    };

    loadEngine(canvas)
      .then((made) => {
        if (dead) {
          made.free();
          return;
        }
        engine = made;
        window.__alidian = made;
        // One file carrier for each project open: each tab reads its own files.
        const bridges = new Map<number, Bridge>();
        const bridgeOf = (project: number) => {
          let bridge = bridges.get(project);
          if (!bridge) {
            bridge = new Bridge(made, project);
            bridges.set(project, bridge);
          }
          return bridge;
        };
        undo.push(() => {
          for (const bridge of bridges.values()) bridge.dispose();
          bridges.clear();
        });
        // Every carrier asks for its project's parts; a closed project's let go, with what was kept of it.
        const pumpAll = () => {
          for (const id of made.take_closed_tabs()) {
            bridges.get(id)?.dispose();
            bridges.delete(id);
            forgetTab(id);
          }
          for (const id of made.tab_ids()) bridgeOf(id).pump();
        };
        // What the user opens goes to the project in front.
        attach(
          made,
          (files, orthophoto) => bridgeOf(made.front()).openMany(files, orthophoto),
          (scene, name, format) => bridgeOf(made.front()).export(scene, name, format),
          (files, paths) => bridgeOf(made.front()).openFolder(files, paths),
        );
        // People who ask their system for less motion get jumps, not glides.
        if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) made.run("view.motion", JSON.stringify({ on: false }));

        const fit = () => made.resize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio || 1);
        fit();
        const observer = new ResizeObserver(fit);
        observer.observe(canvas);
        undo.push(() => observer.disconnect());

        // The browser can take the GPU away (driver reset, long sleep). Allow
        // it to come back, and let the engine rebuild what it had.
        listen("webglcontextlost", (e) => {
          e.preventDefault();
          made.context_lost();
        });
        listen("webglcontextrestored", () => {
          try {
            made.context_restored();
          } catch (reason) {
            setError(reason instanceof Error ? reason.message : String(reason));
          }
        });

        // The page only reports what the pointer did, in canvas pixels. What a
        // drag or a turn of the wheel means is the engine's business.
        const place = (e: MouseEvent): [number, number] => {
          const box = canvas.getBoundingClientRect();
          const scale = canvas.width / Math.max(1, box.width);
          return [(e.clientX - box.left) * scale, (e.clientY - box.top) * scale];
        };
        const report = (kind: number) => (e: PointerEvent) => {
          const [x, y] = place(e);
          made.pointer(kind, x, y, e.button, e.buttons, modifiers(e));
        };
        const capture = (e: PointerEvent) => {
          try {
            canvas.setPointerCapture(e.pointerId);
          } catch {
            // A pointer the browser no longer knows: nothing to hold.
          }
        };

        // Fingers are told to the engine as the mouse it already knows. One
        // finger is the left button. Its press is held back until it moves or
        // lifts: a second finger landing then is the start of a pinch, not a
        // click. Two fingers slide the view (the middle button, at their
        // middle) and pinch to zoom (the wheel). Fingers left after a pinch
        // do nothing until all have lifted.
        const fingers = new Map<number, [number, number]>();
        let first: { id: number; at: [number, number]; told: boolean } | null = null;
        let pair: { mid: [number, number]; span: number } | null = null;
        let spent = false;
        // nav.rs zooms by exp(wheel pixels × 0.0015): the wheel that zooms as far as the fingers spread.
        const WHEEL_ZOOM = 0.0015;
        const HOLD_PX = 8;
        const twoFingers = (): { mid: [number, number]; span: number } => {
          const [[ax, ay], [bx, by]] = [...fingers.values()];
          return { mid: [(ax + bx) / 2, (ay + by) / 2], span: Math.max(1, Math.hypot(bx - ax, by - ay)) };
        };
        const finger = (e: PointerEvent) => e.pointerType === "touch";

        listen("pointerdown", (e) => {
          capture(e);
          if (!finger(e)) return report(0)(e);
          fingers.set(e.pointerId, place(e));
          if (fingers.size === 1 && !spent) {
            first = { id: e.pointerId, at: place(e), told: false };
          } else if (fingers.size === 2 && !pair) {
            // A one-finger turn already under way ends where that finger is.
            if (first?.told) {
              const [x, y] = fingers.get(first.id) ?? first.at;
              made.pointer(2, x, y, 0, 0, 0);
            }
            first = null;
            spent = true;
            pair = twoFingers();
            made.pointer(0, pair.mid[0], pair.mid[1], 1, 4, 0);
          }
        });
        listen("pointermove", (e) => {
          if (!finger(e)) return report(1)(e);
          if (!fingers.has(e.pointerId)) return;
          const [x, y] = place(e);
          fingers.set(e.pointerId, [x, y]);
          if (pair) {
            if (fingers.size < 2) return;
            const now = twoFingers();
            if (now.span !== pair.span) made.wheel(now.mid[0], now.mid[1], Math.log(pair.span / now.span) / WHEEL_ZOOM, 0, 0);
            made.pointer(1, now.mid[0], now.mid[1], -1, 4, 0);
            pair = now;
          } else if (first?.id === e.pointerId) {
            if (!first.told) {
              if (Math.hypot(x - first.at[0], y - first.at[1]) < HOLD_PX) return;
              made.pointer(0, first.at[0], first.at[1], 0, 1, 0);
              first.told = true;
            }
            made.pointer(1, x, y, -1, 1, 0);
          }
        });
        const lift = (e: PointerEvent) => {
          if (!finger(e)) return report(2)(e);
          if (!fingers.has(e.pointerId)) return;
          const [x, y] = place(e);
          fingers.delete(e.pointerId);
          if (pair) {
            // Any finger lifting ends the pinch: the two it was measured on are no longer both down.
            made.pointer(2, pair.mid[0], pair.mid[1], 1, 0, 0);
            pair = null;
          } else if (first?.id === e.pointerId) {
            // A finger that never moved is a tap; a cancelled one is nothing.
            if (!first.told && e.type === "pointerup") made.pointer(0, first.at[0], first.at[1], 0, 1, 0);
            if (first.told || e.type === "pointerup") made.pointer(2, x, y, 0, 0, 0);
            first = null;
          }
          if (fingers.size === 0) spent = false;
        };
        listen("pointerup", lift);
        listen("pointercancel", lift);
        // Safari's own pinch must not zoom the page over the view.
        const noPageZoom = (e: Event) => e.preventDefault();
        canvas.addEventListener("gesturestart", noPageZoom);
        undo.push(() => canvas.removeEventListener("gesturestart", noPageZoom));
        listen(
          "wheel",
          (e) => {
            e.preventDefault();
            const [x, y] = place(e);
            made.wheel(x, y, e.deltaY, e.deltaMode, modifiers(e));
          },
          { passive: false },
        );
        listen("contextmenu", (e) => e.preventDefault());

        const onKey = (e: KeyboardEvent) => {
          // Keys pressed while composing text (Japanese input, for one) are
          // part of the text, not commands.
          if (e.isComposing || e.keyCode === 229 || pressesControl(e)) return;
          if (!made.key(e.key, e.code, modifiers(e), isTyping(e.target))) return;
          e.preventDefault();
          // Show what the key did before the next key arrives: a panel the
          // engine just closed must not swallow it.
          flushSync(() => sync(made));
        };
        window.addEventListener("keydown", onKey);
        undo.push(() => window.removeEventListener("keydown", onKey));

        const tick = (time: number) => {
          // Show what changed before drawing: a slow frame must not hold the panels back.
          sync(made);
          made.frame(time);
          pumpAll();
          sync(made);
          raf = requestAnimationFrame(tick);
        };
        raf = requestAnimationFrame(tick);
        // Agents, when the engine allows them. While the tab is hidden the
        // browser stops animation frames; alidian-mcp's ticks step the engine then.
        undo.push(startAgent(made, bridgeOf, () => {
          if (dead) return;
          sync(made);
          made.frame(performance.now());
          pumpAll();
          sync(made);
        }, Engine.version()));
      })
      .catch((reason: unknown) => {
        if (!dead) setError(reason instanceof Error ? reason.message : String(reason));
      });

    return () => {
      dead = true;
      cancelAnimationFrame(raf);
      for (const fn of undo) fn();
      if (engine) {
        detach(engine);
        if (window.__alidian === engine) window.__alidian = undefined;
        engine.free();
      }
    };
  }, []);

  return (
    <>
      <canvas ref={canvasRef} className="block h-full w-full touch-none" data-testid="stage" />
      {error ? (
        <p role="alert" className="absolute inset-x-0 top-1/2 text-center text-sm text-[var(--bad)]" data-testid="engine-error">
          {error}
        </p>
      ) : null}
    </>
  );
}
