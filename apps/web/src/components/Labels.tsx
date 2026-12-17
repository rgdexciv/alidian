"use client";

import { useEffect, useRef, useState } from "react";
import { useStore, useTopic } from "@/engine/store";

/**
 * The value written beside each measurement. The engine says what each label
 * reads and where it sits; this only moves the text there every frame,
 * without re-rendering.
 */
export function Labels() {
  const engine = useStore((state) => state.engine);
  const measure = useTopic("measure");
  const split = useTopic("view")?.split;
  // No label is written while no cloud is open, so opening or closing one
  // changes them too.
  const scenes = useTopic("scene")?.scenes.length ?? 0;
  const [texts, setTexts] = useState<string[]>([]);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setTexts(engine ? engine.label_texts() : []);
  }, [engine, measure, split, scenes]);

  useEffect(() => {
    if (!engine) return;
    let raf = 0;
    const place = () => {
      const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]');
      const labels = box.current?.children;
      if (stage && labels && labels.length > 0) {
        let places: Float32Array;
        try {
          places = engine.label_places();
        } catch {
          return; // the engine was shut down
        }
        const scale = stage.clientWidth / Math.max(1, stage.width);
        for (let i = 0; i < labels.length; i++) {
          const label = labels[i] as HTMLElement;
          const shown = places[i * 3 + 2] === 1;
          label.style.visibility = shown ? "visible" : "hidden";
          if (shown) label.style.transform = `translate(${places[i * 3] * scale}px, ${places[i * 3 + 1] * scale}px) translate(-50%, -150%)`;
        }
      }
      raf = requestAnimationFrame(place);
    };
    raf = requestAnimationFrame(place);
    return () => cancelAnimationFrame(raf);
  }, [engine]);

  return (
    <div ref={box} className="pointer-events-none absolute inset-0 overflow-hidden" aria-hidden="true">
      {texts.map((text, index) => (
        <span key={index} className="invisible absolute left-0 top-0 whitespace-nowrap rounded-sm bg-[var(--panel)] px-1.5 py-px text-[11.5px] tabular-nums text-[var(--ink)] shadow-[0_0_0_1px_var(--line)]" data-testid="label">
          {text}
        </span>
      ))}
    </div>
  );
}
