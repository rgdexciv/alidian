// What the panels read. Every value here is a copy of something the engine
// decided; components render it and send commands back, nothing more.

import { keep, recall } from "./kept";
import { create } from "zustand";
import { Engine } from "./load";

/** One command as the command list shows it. */
export interface CommandInfo {
  id: string;
  title: string;
  group: string;
  keys: string[];
}

/**
 * The few fields of the engine's topics that the page reads itself. Panels
 * and the toolbar arrive already described (see components/Widgets.tsx and
 * components/Toolbar.tsx); the other topics are kept whole but unread here.
 */
export interface Topics {
  commands: CommandInfo[];
  scene: { scenes: Array<{ id: number; name: string }>; total: number };
  view: { split: number };
  settings: unknown;
  status: { drawn: number; loading: number; message: string; work: string };
  palette: { open: boolean; query: string; selected: number; items: CommandInfo[] };
  jobs: unknown[];
  look: { theme: "dark" | "light" };
  measure: unknown;
  clip: unknown;
  layout: { dock: unknown; open: string[]; panels: string[]; saved: string[] };
  panels: unknown[];
  toolbar: unknown[];
  agents: { allow: boolean; level: string; stopped: boolean };
}

interface Store {
  engine: Engine | null;
  topics: Partial<Topics>;
  /** Hand files to the importer. */
  /** Open files; `orthophoto` when they were picked as an orthophoto. */
  openFiles: (files: File[], orthophoto?: boolean) => void;
  /** Write a scene's points to a file of the given kind. */
  exportScene: (scene: number, name: string, format: string) => unknown;
  /** Hand a recording folder to its reader: each file with its place in the folder. */
  openFolder: (files: File[], paths: string[]) => void;
}

const SETTINGS_KEY = "alidian-settings";
/** The project (drawing, labels, painted points, measurements), kept as it changes so a reload loses nothing. */
const PROJECT_KEY = "alidian-project";
let keepTimer: ReturnType<typeof setTimeout> | null = null;
let keepFailed = false;
/** Nothing is kept until what was kept before has been taken up. */
let restored = false;

function keepFailedOnce(engine: Engine) {
  // Said once: the storage is full or blocked, or the engine has gone.
  if (keepFailed) return;
  keepFailed = true;
  try {
    engine.say("The project could not be kept in this browser, its storage is full or blocked. Save the project to a file to keep it.");
  } catch {
    // The engine has gone with its page.
  }
}

/** Keep the project in the browser a moment after it stops changing. */
function keepProject(engine: Engine) {
  if (!restored) return;
  if (keepTimer) clearTimeout(keepTimer);
  keepTimer = setTimeout(() => {
    keepTimer = null;
    let text: string;
    try {
      text = engine.project_json();
    } catch {
      return; // The engine has gone with its page.
    }
    keep(PROJECT_KEY, text).then(
      () => {
        keepFailed = false;
      },
      () => keepFailedOnce(engine),
    );
  }, 800);
}

/** Take up the project kept on an earlier visit (or, from before, in local storage). */
async function restoreProject(engine: Engine) {
  let kept: string | null = null;
  try {
    kept = await recall(PROJECT_KEY);
  } catch {
    // The database can be blocked; local storage may still hold an older keep.
  }
  let older: string | null = null;
  try {
    older = window.localStorage.getItem(PROJECT_KEY);
  } catch {
    // Storage can be blocked.
  }
  kept ??= older;
  if (useStore.getState().engine === engine && kept) {
    // A kept project that cannot be read is set aside, never written over.
    if (!engine.project_restore(kept)) await keep(`${PROJECT_KEY}-backup`, kept).catch(() => undefined);
  }
  if (older !== null) {
    try {
      window.localStorage.removeItem(PROJECT_KEY);
    } catch {
      // Nothing to tidy where storage is blocked.
    }
  }
  restored = true;
  if (useStore.getState().engine === engine) keepProject(engine);
}

export const useStore = create<Store>(() => ({ engine: null, topics: {}, openFiles: () => {}, exportScene: () => {}, openFolder: () => {} }));

let names: string[] = [];
const seen = new Map<string, number>();

/** Take up a new engine: restore saved settings and start from a clean slate. */
export function attach(engine: Engine, openFiles: Store["openFiles"], exportScene: Store["exportScene"], openFolder: Store["openFolder"]) {
  names = Engine.topics();
  seen.clear();
  try {
    const saved = window.localStorage.getItem(SETTINGS_KEY);
    // Settings that could not all be read are kept aside before anything overwrites them.
    if (saved && engine.settings_load(saved).length > 0) window.localStorage.setItem(`${SETTINGS_KEY}-backup`, saved);
  } catch {
    // Storage can be blocked; the defaults are fine.
  }
  restored = false;
  useStore.setState({ engine, topics: {}, openFiles, exportScene, openFolder });
  void restoreProject(engine);
  sync(engine);
}

export function detach(engine: Engine) {
  if (useStore.getState().engine === engine) useStore.setState({ engine: null, topics: {}, openFiles: () => {}, exportScene: () => {}, openFolder: () => {} });
}

/** Fetch the topics whose content changed. Called once per frame. */
export function sync(engine: Engine) {
  let changed: Record<string, unknown> | null = null;
  for (const topic of names) {
    const revision = engine.revision(topic);
    if (seen.get(topic) === revision) continue;
    seen.set(topic, revision);
    const text = engine.snapshot(topic);
    (changed ??= {})[topic] = JSON.parse(text);
    if (topic === "draw" || topic === "measure" || topic === "labels" || topic === "work" || topic === "analysis") keepProject(engine);
    if (topic === "settings") {
      try {
        window.localStorage.setItem(SETTINGS_KEY, text);
      } catch {
        // Not being able to save settings is not worth interrupting anyone for.
      }
    }
  }
  if (changed) useStore.setState((state) => ({ topics: { ...state.topics, ...changed } }));
}

export function useTopic<K extends keyof Topics>(topic: K): Topics[K] | undefined {
  return useStore((state) => state.topics[topic]);
}

/** Run a command. A refusal is shown on the status line by the engine. */
export function run(id: string, args?: unknown) {
  const engine = useStore.getState().engine;
  if (!engine) return;
  try {
    engine.run(id, args === undefined ? "" : JSON.stringify(args));
  } catch {
    // The engine has already put the reason on the status line.
  }
  sync(engine);
}
