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
        listen("pointerdown", (e) => {
          canvas.setPointerCapture(e.pointerId);
          report(0)(e);
        });
        listen("pointermove", report(1));
        listen("pointerup", report(2));
        listen("pointercancel", report(2));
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
