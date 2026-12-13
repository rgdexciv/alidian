// What the panels read. Every value here is a copy of something the engine
// decided; components render it and send commands back, nothing more.

import { create } from "zustand";
import { Engine } from "./load";

export interface CommandInfo {
  id: string;
  title: string;
  group: string;
  keys: string[];
  listed: boolean;
}

export interface SceneInfo {
  id: number;
  name: string;
  points: number;
  size: [number, number, number];
  attrs: { rgb: boolean; intensity: boolean; class: boolean; returns: boolean };
}

export interface Job {
  id: number;
  name: string;
  state: "reading" | "ready" | "failed";
  progress: number;
  points: number;
  format: string;
  warnings: string[];
  message: string;
}

export interface RampInfo {
  name: string;
  builtin: boolean;
  /** Position from 0 to 1, and the colour there. */
  stops: Array<[number, [number, number, number]]>;
}

export interface ClipInfo {
  id: number;
  name: string;
  kind: "box" | "slab" | "polygon" | "height";
  keep: "inside" | "outside";
  on: boolean;
  center?: number[];
  half?: number[];
  /** Degrees. */
  yaw?: number;
  thickness?: number;
  corners?: number;
  min?: number;
  max?: number;
}

export interface Topics {
  commands: CommandInfo[];
  scene: { scenes: SceneInfo[]; origin: [number, number, number]; total: number };
  view: {
    style: "orbit" | "fly" | "topdown";
    preset: string | null;
    split: number;
    linked: boolean;
    grid: boolean;
    motion: boolean;
    ortho: boolean;
    budget: number;
    min_px: number;
    point_px: number;
    round_points: boolean;
  };
  settings: Record<string, unknown>;
  status: { drawn: number; loading: number; held_mb: number; message: string };
  palette: { open: boolean; query: string; selected: number; items: CommandInfo[] };
  jobs: Job[];
  look: {
    mode: string;
    modes: Array<{ id: string; title: string; available: boolean }>;
    uses_ramp: boolean;
    ramp: string;
    ramps: RampInfo[];
    range: { min: number; max: number; auto: boolean; unit: string };
    single: [number, number, number];
    edl: number;
    adaptive: boolean;
    theme: "dark" | "light";
  };
  measure: {
    /** "select", or "measure." and a kind. */
    tool: string;
    /** What the tool in hand wants next. */
    hint: string | null;
    draft: { kind: string; points: number } | null;
    items: Array<{ id: number; kind: string; name: string; values: Array<{ label: string; text: string }>; points: Array<[number, number, number]> }>;
    kinds: Array<{ id: string; title: string }>;
    units: { feet: boolean; decimals: number };
  };
  clip: { items: ClipInfo[] };
  layout: { dock: unknown; open: string[]; panels: string[]; saved: string[] };
  /** Every panel, described as widgets. See components/Widgets.tsx. */
  panels: unknown[];
  /** The tools along the view's edge. See components/Toolbar.tsx. */
  toolbar: unknown[];
}

interface Store {
  engine: Engine | null;
  topics: Partial<Topics>;
  /** Hand files to the importer. */
  openFiles: (files: File[]) => void;
  /** Write a scene's points to a file of the given kind. */
  exportScene: (scene: number, name: string, format: string) => void;
}

const SETTINGS_KEY = "datum-settings";

export const useStore = create<Store>(() => ({ engine: null, topics: {}, openFiles: () => {}, exportScene: () => {} }));

let names: string[] = [];
const seen = new Map<string, number>();

/** Take up a new engine: restore saved settings and start from a clean slate. */
export function attach(engine: Engine, openFiles: Store["openFiles"], exportScene: Store["exportScene"]) {
  names = Engine.topics();
  seen.clear();
  try {
    const saved = window.localStorage.getItem(SETTINGS_KEY);
    if (saved) engine.settings_load(saved);
  } catch {
    // Storage can be blocked; the defaults are fine.
  }
  useStore.setState({ engine, topics: {}, openFiles, exportScene });
  sync(engine);
}

export function detach(engine: Engine) {
  if (useStore.getState().engine === engine) useStore.setState({ engine: null, topics: {}, openFiles: () => {}, exportScene: () => {} });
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
