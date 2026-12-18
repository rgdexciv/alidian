// What the panels read. Every value here is a copy of something the engine
// decided; components render it and send commands back, nothing more.

import { forget, keep, recall } from "./kept";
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
  draw: { objects: unknown[] };
  tabs: TabsTopic;
}

/** One project's tab, as the engine describes it. */
export interface TabInfo {
  id: number;
  name: string;
  front: boolean;
  dirty: boolean;
  /** False for the only project when it holds nothing: there is nothing to close. */
  closable: boolean;
  clouds: number;
  /** The cloud files it had before the page was loaded again, while none is open. */
  wanted: string[];
  agent: { name: string; rgb: string; busy: boolean } | null;
}

/** The strip of project tabs. */
export interface TabsTopic {
  tabs: TabInfo[];
  front: number;
  most: number;
  can_add: boolean;
  /** A tab with unsaved changes the user asked to close. */
  confirm: { id: number; name: string } | null;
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
/** The project kept before tabs existed: taken up once, into the first tab. */
const PROJECT_KEY = "alidian-project";
/** Each tab's project (drawing, labels, painted points, measurements, its look), kept as it changes so a reload loses nothing; and the tabs' order. */
const TABS_KEY = "alidian-tabs";
const tabKey = (id: number) => `alidian-tab-${id}`;
let keepFailed = false;
/** Nothing is kept until what was kept before has been taken up. */
let restored = false;
let tabsKept = "";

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

/**
 * Keep in the browser each tab whose project changed and has stopped
 * changing (the engine says which), and the tabs' order when it moved.
 */
function keepTabs(engine: Engine) {
  if (!restored) return;
  let wanted: Uint32Array;
  let list: string;
  try {
    wanted = engine.keep_wanted();
    list = engine.tabs_kept();
  } catch {
    return; // The engine has gone with its page.
  }
  const done = () => {
    keepFailed = false;
  };
  for (const id of wanted) {
    const text = engine.kept(id);
    if (text) keep(tabKey(id), text).then(done, () => keepFailedOnce(engine));
  }
  if (list !== tabsKept) {
    tabsKept = list;
    keep(TABS_KEY, list).then(done, () => keepFailedOnce(engine));
  }
}

/** A tab was closed: what was kept of it goes. */
export function forgetTab(id: number) {
  forget(tabKey(id)).catch(() => undefined);
}

/** Take up the tabs kept on an earlier visit; else the one project kept before tabs (or, from before, in local storage). */
async function restoreTabs(engine: Engine) {
  const live = () => useStore.getState().engine === engine;
  let list: string | null = null;
  try {
    list = await recall(TABS_KEY);
  } catch {
    // The database can be blocked.
  }
  if (list && live()) {
    let order: number[] = [];
    try {
      order = (JSON.parse(list) as { order?: number[] }).order ?? [];
    } catch {
      order = [];
    }
    for (const id of order) {
      let text: string | null = null;
      try {
        text = await recall(tabKey(id));
      } catch {
        // Read what can be read.
      }
      if (!live()) return;
      // A kept tab that cannot be read is set aside, never written over.
      if (text && !engine.tab_restore(text)) await keep(`${tabKey(id)}-backup`, text).catch(() => undefined);
    }
    if (live()) engine.tabs_restored(list);
  } else {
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
    if (live() && kept) {
      if (!engine.project_restore(kept)) await keep(`${PROJECT_KEY}-backup`, kept).catch(() => undefined);
    }
    if (older !== null) {
      try {
        window.localStorage.removeItem(PROJECT_KEY);
      } catch {
        // Nothing to tidy where storage is blocked.
      }
    }
  }
  tabsKept = "";
  restored = true;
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
  void restoreTabs(engine);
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
    if (topic === "settings") {
      try {
        window.localStorage.setItem(SETTINGS_KEY, text);
      } catch {
        // Not being able to save settings is not worth interrupting anyone for.
      }
    }
  }
  if (changed) useStore.setState((state) => ({ topics: { ...state.topics, ...changed } }));
  keepTabs(engine);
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
