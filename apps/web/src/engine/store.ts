// What the panels read. Every value here is a copy of something the engine
// decided; components render it and send commands back, nothing more.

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
  status: { drawn: number; loading: number; message: string };
  palette: { open: boolean; query: string; selected: number; items: CommandInfo[] };
  jobs: unknown[];
  look: { theme: "dark" | "light" };
  measure: unknown;
  clip: unknown;
  layout: { dock: unknown; open: string[]; panels: string[]; saved: string[] };
  panels: unknown[];
  toolbar: unknown[];
}

interface Store {
  engine: Engine | null;
  topics: Partial<Topics>;
  /** Hand files to the importer. */
  openFiles: (files: File[]) => void;
  /** Write a scene's points to a file of the given kind. */
  exportScene: (scene: number, name: string, format: string) => void;
  /** Hand a recording folder to its reader: each file with its place in the folder. */
  openFolder: (files: File[], paths: string[]) => void;
}

const SETTINGS_KEY = "datum-settings";
/** The drawing and measurements, kept as they change so a reload loses nothing. */
const PROJECT_KEY = "datum-project";
let keepTimer: ReturnType<typeof setTimeout> | null = null;
let keepFailed = false;

/** Keep the project in the browser a moment after the drawing stops changing. */
function keepProject(engine: Engine) {
  if (keepTimer) clearTimeout(keepTimer);
  keepTimer = setTimeout(() => {
    keepTimer = null;
    try {
      window.localStorage.setItem(PROJECT_KEY, engine.project_json());
      keepFailed = false;
    } catch {
      // Said once: the storage is full or blocked, or the engine has gone.
      if (keepFailed) return;
      keepFailed = true;
      try {
        engine.say("The drawing could not be kept in this browser, its storage is full or blocked. Save the project to a file to keep it.");
      } catch {
        // The engine has gone with its page.
      }
    }
  }, 800);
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
  try {
    const kept = window.localStorage.getItem(PROJECT_KEY);
    // A kept drawing that cannot be read is set aside, never written over.
    if (kept && !engine.project_restore(kept)) window.localStorage.setItem(`${PROJECT_KEY}-backup`, kept);
  } catch {
    // Storage can be blocked; the page starts with nothing drawn.
  }
  useStore.setState({ engine, topics: {}, openFiles, exportScene, openFolder });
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
    if (topic === "draw" || topic === "measure") keepProject(engine);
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
