"use client";

import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { Bridge } from "@/engine/bridge";
import { Engine, loadEngine } from "@/engine/load";
import { attach, detach, sync } from "@/engine/store";

declare global {
  interface Window {
    /** The live engine, for browser tests and the console. */
    __datum?: Engine;
  }
}

type Events = {
  webglcontextlost: Event;
  webglcontextrestored: Event;
  pointerdown: PointerEvent;
  pointermove: PointerEvent;
  wheel: WheelEvent;
  contextmenu: MouseEvent;
};

function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT";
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
        window.__datum = made;
        const bridge = new Bridge(made);
        undo.push(() => bridge.dispose());
        attach(made, (files) => files.forEach((file) => bridge.open(file)));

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

        // Navigation: the page only reports what the pointer did.
        listen("pointerdown", (e) => canvas.setPointerCapture(e.pointerId));
        listen("pointermove", (e) => {
          if (e.buttons === 0) return;
          const dpr = window.devicePixelRatio || 1;
          if (e.buttons & 2 || e.shiftKey) made.pan(e.movementX * dpr, -e.movementY * dpr);
          else made.orbit(-e.movementX * 0.005, e.movementY * 0.005);
        });
        listen(
          "wheel",
          (e) => {
            e.preventDefault();
            made.zoom(Math.exp(e.deltaY * 0.001));
          },
          { passive: false },
        );
        listen("contextmenu", (e) => e.preventDefault());

        const onKey = (e: KeyboardEvent) => {
          // Keys pressed while composing text (Japanese input, for one) are
          // part of the text, not commands.
          if (e.isComposing || e.keyCode === 229) return;
          const mods = (e.ctrlKey ? 1 : 0) | (e.altKey ? 2 : 0) | (e.shiftKey ? 4 : 0) | (e.metaKey ? 8 : 0);
          if (!made.key(e.key, e.code, mods, isTyping(e.target))) return;
          e.preventDefault();
          // Show what the key did before the next key arrives: a panel the
          // engine just closed must not swallow it.
          flushSync(() => sync(made));
        };
        window.addEventListener("keydown", onKey);
        undo.push(() => window.removeEventListener("keydown", onKey));

        const tick = (time: number) => {
          made.frame(time);
          bridge.pump();
          sync(made);
          raf = requestAnimationFrame(tick);
        };
        raf = requestAnimationFrame(tick);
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
        if (window.__datum === engine) window.__datum = undefined;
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
