"use client";

import { useEffect, useRef, useState } from "react";
import { Bridge, type Job } from "@/engine/bridge";
import { Engine, loadEngine } from "@/engine/load";
import { DropZone } from "./DropZone";

declare global {
  interface Window {
    /** The live engine, for browser tests and the console. */
    __datum?: Engine;
  }
}

export function Stage() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [version, setVersion] = useState("");
  const [error, setError] = useState("");
  const [jobs, setJobs] = useState<Job[]>([]);
  const bridgeRef = useRef<Bridge | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let dead = false;
    let raf = 0;
    let engine: Engine | null = null;
    const undo: Array<() => void> = [];

    type Events = {
      webglcontextlost: Event;
      webglcontextrestored: Event;
      pointerdown: PointerEvent;
      pointermove: PointerEvent;
      wheel: WheelEvent;
      contextmenu: MouseEvent;
    };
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
        setVersion(Engine.version());
        const bridge = new Bridge(made, setJobs);
        bridgeRef.current = bridge;
        undo.push(() => {
          bridge.dispose();
          if (bridgeRef.current === bridge) bridgeRef.current = null;
        });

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
        listen("wheel", (e) => {
          e.preventDefault();
          made.zoom(Math.exp(e.deltaY * 0.001));
        }, { passive: false });
        listen("contextmenu", (e) => e.preventDefault());

        const tick = (time: number) => {
          made.frame(time);
          bridge.pump();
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
        if (window.__datum === engine) window.__datum = undefined;
        engine.free();
      }
    };
  }, []);

  return (
    <main className="fixed inset-0">
      <canvas ref={canvasRef} className="block h-full w-full touch-none" data-testid="stage" />
      <DropZone jobs={jobs} onFiles={(files) => files.forEach((file) => bridgeRef.current?.open(file))} onDismiss={(id) => bridgeRef.current?.dismiss(id)} />
      {error ? (
        <p role="alert" className="absolute inset-x-0 top-1/2 text-center text-sm text-red-300">
          {error}
        </p>
      ) : null}
      <span className="pointer-events-none absolute bottom-2 right-3 text-[11px] tabular-nums text-[var(--ink-dim)]" data-testid="version">
        {version ? `Datum ${version}` : ""}
      </span>
    </main>
  );
}
