"use client";

import { useEffect, useRef } from "react";
import { run, useTopic } from "@/engine/store";

export function Keys({ chords }: { chords: string[] }) {
  if (chords.length === 0) return null;
  return (
    <span className="flex shrink-0 gap-1">
      {chords.map((chord) => (
        <kbd key={chord} className="rounded border border-[var(--line)] px-1.5 py-px font-sans text-[10.5px] text-[var(--ink-dim)]">
          {chord}
        </kbd>
      ))}
    </span>
  );
}

/**
 * Every command by name. The engine does the searching and keeps the
 * selection; arrow keys, Enter and Escape reach it through the window's key
 * handler like any other key.
 */
export function CommandList() {
  const palette = useTopic("palette");
  const chosen = useRef<HTMLLIElement>(null);

  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [palette?.selected, palette?.query]);

  if (!palette?.open) return null;

  return (
    <div className="absolute inset-0 z-20" onPointerDown={() => run("palette.close")}>
      <div role="dialog" aria-label="Commands" aria-modal="true" className="absolute left-1/2 top-[18%] w-[34rem] max-w-[calc(100vw-2rem)] -translate-x-1/2 overflow-hidden rounded-lg border border-[var(--line-strong)] bg-[var(--panel)] shadow-[0_18px_50px_rgba(0,0,0,0.5)]" onPointerDown={(e) => e.stopPropagation()}>
        <input
          autoFocus
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls="command-options"
          aria-activedescendant={palette.items[palette.selected] ? `command-${palette.items[palette.selected].id}` : undefined}
          aria-label="Search commands"
          placeholder="Type a command"
          spellCheck={false}
          autoComplete="off"
          className="h-11 w-full border-b border-[var(--line)] bg-transparent px-4 text-[14px] text-[var(--ink)] outline-none placeholder:text-[var(--ink-dim)]"
          value={palette.query}
          onChange={(e) => run("palette.query", { text: e.target.value })}
        />
        <ul id="command-options" role="listbox" aria-label="Commands" className="max-h-[22rem] overflow-y-auto py-1.5">
          {palette.items.length === 0 ? <li className="px-4 py-2.5 text-[13px] text-[var(--ink-dim)]">No command matches.</li> : null}
          {palette.items.map((item, index) => {
            const selected = index === palette.selected;
            return (
              <li
                key={item.id}
                id={`command-${item.id}`}
                ref={selected ? chosen : undefined}
                role="option"
                aria-selected={selected}
                className={`flex cursor-default items-center justify-between gap-4 px-4 py-2 text-[13px] ${selected ? "bg-[var(--hover)] text-[var(--ink)]" : "text-[var(--ink)]"}`}
                onPointerMove={() => {
                  if (!selected) run("palette.move", { delta: index - palette.selected });
                }}
                onClick={() => {
                  run("palette.move", { delta: index - palette.selected });
                  run("palette.run");
                }}
              >
                <span className="flex min-w-0 items-baseline gap-2.5">
                  <span className="truncate">{item.title}</span>
                  <span className="shrink-0 text-[11.5px] text-[var(--ink-dim)]">{item.group}</span>
                </span>
                <Keys chords={item.keys} />
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
