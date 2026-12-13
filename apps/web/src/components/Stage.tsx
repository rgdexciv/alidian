"use client";

import { useEffect, useRef, useState } from "react";
import { Engine, loadEngine } from "@/engine/load";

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

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let dead = false;
    let raf = 0;
    let engine: Engine | null = null;
    let observer: ResizeObserver | null = null;

    loadEngine(canvas)
      .then((made) => {
        if (dead) {
          made.free();
          return;
        }
        engine = made;
        window.__datum = made;
        setVersion(Engine.version());

        const fit = () => made.resize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio || 1);
        fit();
        observer = new ResizeObserver(fit);
        observer.observe(canvas);

        const tick = (time: number) => {
          made.frame(time);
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
      observer?.disconnect();
      if (engine) {
        if (window.__datum === engine) window.__datum = undefined;
        engine.free();
      }
    };
  }, []);

  return (
    <main className="fixed inset-0">
      <canvas ref={canvasRef} className="block h-full w-full" data-testid="stage" />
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
