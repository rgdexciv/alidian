"use client";

import { run, useTopic } from "@/engine/store";

interface Tool {
  glyph: string;
  /** The glyph's path on a 16 by 16 square (crates/alidian-core/src/glyph.rs). */
  d: string;
  title: string;
  keys: string[];
  pressed: boolean;
  run: { id: string; args: unknown };
}

interface Group {
  label: string;
  tools: Tool[];
}

/**
 * The tools along the left edge of the view. The engine says which tools,
 * which one is in hand and what their keys are, and hands over each glyph.
 */
export function Toolbar() {
  const groups = useTopic("toolbar") as Group[] | undefined;
  if (!groups?.length) return null;
  // On a short screen (an iPad on its side) the tools outrun the view: they
  // scroll within it, so the last ones (the command list) stay in reach.
  return (
    <div role="toolbar" aria-label="Tools" aria-orientation="vertical" className="absolute left-2 top-2 flex max-h-[calc(100%-1rem)] flex-col overflow-y-auto overscroll-contain rounded-md border border-[var(--line)] bg-[var(--panel)] p-0.5 shadow-[0_2px_12px_rgb(0_0_0/0.22)] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden" data-testid="toolbar">
      {groups.map((group, index) => (
        <div key={group.label} role="group" aria-label={group.label} className={`flex flex-col gap-px ${index ? "mt-0.5 border-t border-[var(--line)] pt-0.5" : ""}`}>
          {group.tools.map((tool) => (
            <button
              key={tool.glyph}
              type="button"
              aria-label={tool.title}
              aria-pressed={tool.pressed}
              title={tool.keys.length ? `${tool.title}  ${tool.keys.join(", ")}` : tool.title}
              data-glyph={tool.glyph}
              className={`grid h-7 w-7 place-items-center rounded transition-[background-color,color,transform] duration-100 active:translate-y-px focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--focus)] ${tool.pressed ? "bg-[var(--pressed)] text-[var(--ink)]" : "text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)]"}`}
              onClick={() => run(tool.run.id, tool.run.args ?? undefined)}
            >
              <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
                <path d={tool.d} fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" />
              </svg>
            </button>
          ))}
        </div>
      ))}
    </div>
  );
}
