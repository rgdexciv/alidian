"use client";

import { useEffect, useRef, useState } from "react";
import { save } from "@/engine/bridge";
import { run, useStore, useTopic, type TabInfo } from "@/engine/store";
import { chooseFiles } from "./FileDrop";

const ring = "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-[var(--focus)]";

/** A name a file can be saved under. */
function fileName(name: string): string {
  const safe = name.replace(/[\\/:*?"<>|]+/g, " ").replace(/\s+/g, " ").trim();
  return `${safe || "alidian-project"}.alidian`;
}

/** Save a project (in front or not) to a file; it has no unsaved changes then. */
export function saveProject(project: number, name: string) {
  const engine = useStore.getState().engine;
  if (!engine || !engine.enter(project)) return;
  let text: string;
  try {
    text = engine.project_json();
  } finally {
    engine.leave();
  }
  const file = fileName(name);
  save(new Blob([text], { type: "application/json" }), file);
  engine.project_saved(project, file);
}

/** One project's tab: click to bring it in front, double-click to rename, middle-click or × to close, drag to move. */
function Tab({ tab, index, onDrop }: { tab: TabInfo; index: number; onDrop: (id: number, to: number) => void }) {
  const [renaming, setRenaming] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (renaming) field.current?.select();
  }, [renaming]);
  const rename = (value: string | null) => {
    setRenaming(false);
    if (value !== null && value.trim() !== tab.name) run("project.rename", { id: tab.id, name: value });
  };
  const agent = tab.agent;
  return (
    <div
      role="tab"
      aria-selected={tab.front}
      title={tab.dirty ? `${tab.name} — changes not saved to a file` : tab.name}
      draggable={!renaming}
      data-testid="project-tab"
      data-id={tab.id}
      className={`group relative flex h-full min-w-0 max-w-[220px] shrink-0 items-center gap-1.5 rounded-t-md border border-b-0 pl-3 pr-1 text-[12px] transition-colors ${tab.front ? "border-[var(--line)] bg-[var(--panel)] text-[var(--ink)]" : "border-transparent text-[var(--ink-dim)] hover:bg-[var(--hover)] hover:text-[var(--ink)]"}`}
      onClick={() => !tab.front && run("project.switch", { id: tab.id })}
      onDoubleClick={() => setRenaming(true)}
      onAuxClick={(e) => {
        if (e.button === 1 && tab.closable) {
          e.preventDefault();
          run("project.close", { id: tab.id });
        }
      }}
      onDragStart={(e) => {
        e.dataTransfer.setData("application/x-alidian-tab", String(tab.id));
        e.dataTransfer.effectAllowed = "move";
      }}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("application/x-alidian-tab")) e.preventDefault();
      }}
      onDrop={(e) => {
        const id = Number(e.dataTransfer.getData("application/x-alidian-tab"));
        if (id) {
          e.preventDefault();
          onDrop(id, index);
        }
      }}
    >
      {tab.front ? <span className="absolute inset-x-2 top-0 h-[2px] rounded-b bg-[var(--ink)]" aria-hidden="true" /> : null}
      {agent ? (
        <span className="relative flex h-2 w-2 shrink-0" title={`${agent.name} is working here`} data-testid="tab-agent">
          {agent.busy ? <span className="absolute inset-0 animate-ping rounded-full opacity-50 motion-reduce:animate-none" style={{ background: agent.rgb }} /> : null}
          <span className="relative h-2 w-2 rounded-full" style={{ background: agent.rgb }} />
        </span>
      ) : null}
      {renaming ? (
        <input
          ref={field}
          aria-label="Project name"
          defaultValue={tab.name}
          maxLength={60}
          className="h-6 w-32 rounded border border-[var(--focus)] bg-transparent px-1 text-[12px] text-[var(--ink)] outline-none"
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") rename(e.currentTarget.value);
            else if (e.key === "Escape") rename(null);
          }}
          onBlur={(e) => rename(e.currentTarget.value)}
        />
      ) : (
        <button type="button" className={`min-w-0 truncate rounded py-0.5 text-left font-medium ${ring}`} data-testid="tab-name">
          {tab.name}
        </button>
      )}
      <span className="relative grid h-5 w-5 shrink-0 place-items-center">
        {tab.dirty ? <span className="absolute h-1.5 w-1.5 rounded-full bg-[var(--ink-dim)] transition-opacity group-hover:opacity-0" aria-label="Unsaved changes" data-testid="tab-dirty" /> : null}
        {tab.closable ? (
        <button
          type="button"
          aria-label={`Close ${tab.name}`}
          data-testid="tab-close"
          className={`relative grid h-5 w-5 place-items-center rounded text-[var(--ink-dim)] transition-opacity hover:bg-[var(--hover)] hover:text-[var(--ink)] ${tab.dirty ? "opacity-0 group-hover:opacity-100 focus-visible:opacity-100" : tab.front ? "opacity-60 hover:opacity-100" : "opacity-0 group-hover:opacity-60 focus-visible:opacity-100 touch:opacity-60"} ${ring}`}
          onClick={(e) => {
            e.stopPropagation();
            run("project.close", { id: tab.id });
          }}
        >
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <path d="M2 2 L8 8 M8 2 L2 8" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
          </svg>
        </button>
        ) : null}
      </span>
    </div>
  );
}

/** The question asked before a project with unsaved changes is closed. */
function CloseQuestion({ id, name }: { id: number; name: string }) {
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    first.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        run("project.close_cancel");
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  const button = "h-8 rounded-md border px-3 text-[12.5px] transition-colors";
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/40" data-testid="close-question">
      <div role="alertdialog" aria-modal="true" aria-labelledby="close-title" aria-describedby="close-text" className="w-[min(420px,calc(100%-32px))] rounded-lg border border-[var(--line)] bg-[var(--panel)] p-5 shadow-[0_16px_48px_rgb(0_0_0/0.4)]">
        <h2 id="close-title" className="text-[14px] font-medium text-[var(--ink)]">
          Close {name}?
        </h2>
        <p id="close-text" className="mt-1.5 text-[12.5px] text-[var(--ink-dim)]">
          It has changes not saved to a file. Closing throws them away; this browser keeps nothing of a closed project.
        </p>
        <div className="mt-5 flex flex-wrap justify-end gap-2">
          <button ref={first} type="button" className={`${button} border-[var(--line-strong)] text-[var(--ink)] hover:bg-[var(--hover)] ${ring}`} onClick={() => run("project.close_cancel")}>
            Keep it open
          </button>
          <button type="button" className={`${button} border-[var(--line-strong)] text-[var(--bad)] hover:bg-[var(--hover)] ${ring}`} data-testid="close-discard" onClick={() => run("project.close", { id, force: true })}>
            Close without saving
          </button>
          <button
            type="button"
            className={`${button} border-transparent bg-[var(--ink)] font-medium text-[var(--stage)] hover:bg-[var(--ink-dim)] ${ring}`}
            data-testid="close-save"
            onClick={() => {
              saveProject(id, name);
              run("project.close", { id, force: true });
            }}
          >
            Save, then close
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * The strip of open projects over the panels. The engine says what each tab
 * shows and does everything a click asks; this only draws it.
 */
export function Tabs() {
  const topic = useTopic("tabs");
  const ready = useStore((state) => state.engine !== null);
  if (!ready || !topic) return null;
  const move = (id: number, to: number) => run("project.move", { id, to });
  const front = topic.tabs.find((t) => t.front);
  return (
    <>
      <div className="flex h-9 shrink-0 items-end gap-0.5 border-b border-[var(--line)] px-1.5 pt-1.5" data-testid="project-tabs">
        <div role="tablist" aria-label="Open projects" className="flex h-full min-w-0 items-end gap-0.5 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
          {topic.tabs.map((tab, index) => (
            <Tab key={tab.id} tab={tab} index={index} onDrop={move} />
          ))}
        </div>
        <button
          type="button"
          aria-label="Open a new project"
          title={topic.can_add ? "Open a new project in a tab" : `${topic.most} projects can be open at once: close one first`}
          disabled={!topic.can_add}
          data-testid="tab-new"
          className={`mb-1 grid h-6 w-6 shrink-0 place-items-center rounded text-[var(--ink-dim)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--ink)] disabled:opacity-30 ${ring}`}
          onClick={() => run("project.new")}
        >
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <path d="M6 1.5 L6 10.5 M1.5 6 L10.5 6" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
          </svg>
        </button>
      </div>
      {front && front.wanted.length > 0 ? (
        <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-[var(--line)] bg-[var(--panel)] px-3 py-1.5 text-[12px] text-[var(--ink-dim)]" role="status" data-testid="tab-wanted">
          <span>
            This project had {front.wanted.length === 1 ? "a cloud" : `${front.wanted.length} clouds`} open: <span className="text-[var(--ink)]">{front.wanted.join(", ")}</span>. A page cannot open files from your disk by itself.
          </span>
          <button type="button" className={`h-6 rounded border border-[var(--line-strong)] px-2 text-[11.5px] text-[var(--ink)] hover:bg-[var(--hover)] ${ring}`} onClick={() => chooseFiles()}>
            Open {front.wanted.length === 1 ? "it" : "them"} again
          </button>
        </div>
      ) : null}
      {topic.confirm ? <CloseQuestion key={topic.confirm.id} id={topic.confirm.id} name={topic.confirm.name} /> : null}
    </>
  );
}
