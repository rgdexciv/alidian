// Carries agents' calls between alidian-mcp (a program on this computer) and
// the engine. It decides nothing: the engine says whether agents are
// allowed, on which port, what each call may do and what it plans; this
// file only connects, hands calls over, and does the few things only a page
// can (take a picture, run an export in a worker, hand bytes to the importer).

import type { Engine } from "./load";
import type { Bridge } from "./bridge";

/** The version of the wire to alidian-mcp (crates/alidian-mcp/src/wire.rs). */
const PROTOCOL = 1;
const CHUNK = 1 << 20;

interface Plan {
  page?: "look" | "picture" | "report" | "export" | "open";
  step?: number;
  [key: string]: unknown;
}

interface Reply {
  ok: boolean;
  value?: Plan;
  error?: string;
  rev?: number;
}

interface Receiving {
  sizes: number[];
  names: string[];
  /** Each chunk as a Blob, which the browser may keep on disk, not in memory. */
  parts: Blob[];
  got: number;
  step: number | undefined;
  done: () => void;
}

function stage(): HTMLCanvasElement | null {
  return document.querySelector<HTMLCanvasElement>('[data-testid="stage"]');
}

/**
 * The canvas drawn once at `scale` times its size, copied before the browser
 * clears it. It is drawn clean (no effect of an agent's work at play in it),
 * and of `project`, the agent's own, whether it is in front or not.
 */
function capture(engine: Engine, scale: number, project: number): HTMLCanvasElement | null {
  const canvas = stage();
  if (!canvas) return null;
  const dpr = window.devicePixelRatio || 1;
  engine.resize(canvas.clientWidth, canvas.clientHeight, dpr * scale);
  engine.frame_clean_in(project, performance.now());
  const copy = document.createElement("canvas");
  copy.width = canvas.width;
  copy.height = canvas.height;
  copy.getContext("2d")?.drawImage(canvas, 0, 0);
  if (scale !== 1) {
    engine.resize(canvas.clientWidth, canvas.clientHeight, dpr);
    engine.frame(performance.now());
  }
  return copy;
}

/** The canvas as PNG bytes; `fail` (the engine's words) when the browser cannot make it. */
function png(canvas: HTMLCanvasElement, fail: string): Promise<Uint8Array> {
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? blob.arrayBuffer().then((b) => resolve(new Uint8Array(b)), reject) : reject(new Error(fail))), "image/png"),
  );
}

/** One view of the picture, at most `width` wide, with the engine's marks and edge coordinates painted on. */
function look(engine: Engine, plan: Plan, project: number): HTMLCanvasElement | null {
  const full = capture(engine, 1, project);
  if (!full) return null;
  const rect = (plan.rect as number[] | null) ?? [0, 0, full.width, full.height];
  const [x, y, w, h] = rect.map((n) => Math.max(0, Math.round(n)));
  const scale = Math.min(1, Number(plan.width ?? 1600) / Math.max(1, w));
  const out = document.createElement("canvas");
  out.width = Math.max(1, Math.round(w * scale));
  out.height = Math.max(1, Math.round(h * scale));
  const g = out.getContext("2d");
  if (!g) return out;
  g.drawImage(full, x, y, w, h, 0, 0, out.width, out.height);
  g.font = "bold 12px system-ui, sans-serif";
  g.textAlign = "center";
  g.textBaseline = "middle";
  for (const m of (plan.marks as Array<{ n: number; at: [number, number] }>) ?? []) {
    const [cx, cy] = [m.at[0] * out.width, m.at[1] * out.height];
    g.beginPath();
    g.arc(cx, cy, 10, 0, Math.PI * 2);
    g.fillStyle = "#ffd23f";
    g.fill();
    g.lineWidth = 2;
    g.strokeStyle = "#111111";
    g.stroke();
    g.fillStyle = "#111111";
    g.fillText(String(m.n), cx, cy + 0.5);
  }
  g.font = "11px system-ui, sans-serif";
  for (const t of (plan.ticks as Array<{ edge: string; at: number; text: string }>) ?? []) {
    g.fillStyle = "#ffffff";
    g.strokeStyle = "#000000";
    g.lineWidth = 3;
    if (t.edge === "bottom") {
      const tx = t.at * out.width;
      g.textBaseline = "bottom";
      g.strokeText(t.text, tx, out.height - 2);
      g.fillText(t.text, tx, out.height - 2);
    } else {
      const ty = t.at * out.height;
      g.textAlign = "left";
      g.textBaseline = "middle";
      g.strokeText(t.text, 3, ty);
      g.fillText(t.text, 3, ty);
      g.textAlign = "center";
    }
  }
  return out;
}

/**
 * Connect to alidian-mcp while the engine allows agents, and carry calls.
 * `pulse` steps the engine once (draw, load parts, start analyses); it is
 * run on alidian-mcp's ticks while the tab is hidden. Returns a function that
 * lets everything go.
 */
/**
 * `bridgeOf` gives the file carrier of a project (each tab has its own): an
 * agent works in its own project, which need not be the one in front.
 */
export function startAgent(engine: Engine, bridgeOf: (project: number) => Bridge, pulse: () => void, version: string): () => void {
  let socket: WebSocket | null = null;
  let port = 0;
  let retry: ReturnType<typeof setTimeout> | null = null;
  let disposed = false;
  const receiving = new Map<number, Receiving>();
  /** The project each call carried out by the page is for. */
  const projectOf = new Map<number, number>();
  /** Do something in a project (none: the one in front). */
  const inProject = <T>(project: number | undefined, act: () => T): T => {
    const entered = project !== undefined && engine.enter(project);
    try {
      return act();
    } finally {
      if (entered) engine.leave();
    }
  };
  // While no alidian-mcp runs, or another tab holds it, try again less and
  // less often: 2 s, then up to 15 s; back to 2 s once this tab is taken.
  let tries = 0;
  // This page load's own id: alidian-mcp tells agents when another tab takes over.
  const tab = typeof crypto.randomUUID === "function" ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
  const wait = () => Math.min(15_000, 2000 * 2 ** Math.min(3, tries++));

  const settings = (): { allow: boolean; port: number } => {
    try {
      const t = JSON.parse(engine.snapshot("agents"));
      return { allow: Boolean(t.allow), port: Number(t.port) || 47130 };
    } catch {
      return { allow: false, port: 47130 };
    }
  };

  const send = (v: unknown) => {
    if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(v));
  };

  const sendBytes = async (id: number, bytes: Uint8Array) => {
    for (let at = 0, seq = 0; at < bytes.length; at += CHUNK, seq++) {
      const piece = bytes.subarray(at, Math.min(bytes.length, at + CHUNK));
      const frame = new Uint8Array(8 + piece.length);
      const view = new DataView(frame.buffer);
      view.setUint32(0, id, true);
      view.setUint32(4, seq, true);
      frame.set(piece, 8);
      socket?.send(frame);
      // Let the socket drain before the next megabyte.
      while (socket && socket.bufferedAmount > 8 * CHUNK) await new Promise((r) => setTimeout(r, 10));
    }
  };

  const finish = (id: number, reply: Reply, step: number | undefined, ok: boolean, said: string) => {
    send({ id, reply });
    if (step !== undefined) inProject(projectOf.get(id), () => engine.agent_done(step, ok, said));
    projectOf.delete(id);
  };

  const failed = (id: number, step: number | undefined, why: unknown) => {
    const error = why instanceof Error ? why.message : String(why);
    finish(id, { ok: false, error }, step, false, error);
  };

  /** Hand files that arrived to the importer, or the engine, as the plan says. */
  const openArrived = async (id: number, reply: Reply, files: File[], names: string[], agent: string, who: string | undefined) => {
    const plan = reply.value ?? {};
    const step = plan.step;
    const project = projectOf.get(id) ?? engine.front();
    const bridge = bridgeOf(project);
    // Stopped while the bytes came: nothing is opened.
    const why = engine.agent_gate();
    if (why) {
      failed(id, step, why);
      return;
    }
    // The engine planned the opening (and refused what may not be opened as
    // what was asked); the page hands the files over as the plan says.
    const kind = String(plan.as ?? "cloud");
    const statusMessage = () => {
      try {
        return inProject(project, () => String(JSON.parse(engine.snapshot("status")).message ?? ""));
      } catch {
        return "";
      }
    };
    let ok = true;
    if (kind === "cloud") bridge.openMany(files, false, Boolean(plan.fresh), step);
    else if (kind === "orthophoto") bridge.openMany(files, true);
    else if (kind === "folder") bridge.openFolder(files, names);
    else if (kind === "project") ok = engine.project_open_agent(await files[0].text(), files[0].name, agent, who);
    else if (kind === "labels") {
      const text = await files[0].text();
      ok = inProject(project, () => engine.labels_open(text));
    } else if (kind === "packages") {
      const texts = JSON.stringify(await Promise.all(files.map((f) => f.text())));
      inProject(project, () => engine.merge_packages(texts));
    } else if (kind === "controls") {
      const text = await files[0].text();
      inProject(project, () => engine.agent_run(step ?? -1, "georef.paste", JSON.stringify({ text })));
    }
    if (ok) finish(id, reply, step, true, "");
    else failed(id, step, statusMessage() || String(plan.fail ?? ""));
  };

  /** Bytes as the engine wrote them: text, or base64. */
  const fileBytes = (file: { text?: string; base64?: string }) =>
    typeof file.base64 === "string" ? Uint8Array.from(atob(file.base64), (c) => c.charCodeAt(0)) : new TextEncoder().encode(String(file.text ?? ""));

  /** `who`: the agent's connection, as alidian-mcp tells it; agents are told apart by it, not by their names. */
  const call = async (message: { id: number; agent: string; who?: string; tool: string; args: unknown }) => {
    const { id } = message;
    let reply: Reply;
    try {
      // The engine checks the arguments' size before it reads them.
      reply = JSON.parse(engine.agent_call(message.tool, JSON.stringify(message.args ?? null), String(message.agent ?? ""), typeof message.who === "string" ? message.who : undefined));
    } catch (why) {
      failed(id, undefined, why);
      return;
    }
    const plan = reply.ok ? reply.value : undefined;
    const step = plan?.step;
    // The page's part is done in the agent's own project.
    const project = typeof plan?.project === "number" ? plan.project : engine.front();
    projectOf.set(id, project);
    try {
      // Large text goes as bytes, never as one message: a checkpoint's
      // project, and files the engine wrote.
      if (reply.ok && message.tool === "checkpoint" && typeof plan?.project === "string") {
        await sendBytes(id, new TextEncoder().encode(plan.project));
        send({ id, reply: { ...reply, value: { ...plan, project: undefined } } });
        return;
      }
      const made = plan?.file as { name?: string; text?: string; base64?: string } | undefined;
      // Steps end in the engine's words: "" says the step went as planned.
      if (reply.ok && made && typeof made === "object") {
        await sendBytes(id, fileBytes(made));
        finish(id, { ...reply, value: { ...plan, file: undefined, name: String(made.name ?? "alidian-file") } }, step, true, "");
        return;
      }
      const fail = String(plan?.fail ?? "");
      switch (plan?.page) {
        case "look": {
          const picture = look(engine, plan, project);
          if (!picture) throw new Error(fail);
          await sendBytes(id, await png(picture, fail));
          finish(id, reply, step, true, "");
          return;
        }
        case "picture": {
          const picture = capture(engine, Number(plan.scale ?? 1), project);
          if (!picture) throw new Error(fail);
          await sendBytes(id, await png(picture, fail));
          finish(id, reply, step, true, "");
          return;
        }
        case "report": {
          const now = new Date();
          const day = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
          const picture = capture(engine, 1, project)?.toDataURL("image/png");
          await sendBytes(id, new TextEncoder().encode(inProject(project, () => engine.report_html(day, picture))));
          finish(id, reply, step, true, "");
          return;
        }
        case "export": {
          const bytes = await bridgeOf(project).exportBytes(Number(plan.scene), String(plan.name), String(plan.format), (value) => send({ id, progress: value, note: String(plan.name) }));
          await sendBytes(id, bytes);
          finish(id, reply, step, true, "");
          return;
        }
        case "open": {
          // Each file keeps the time it last changed, so a large cloud's kept
          // index is used again when the same file is opened again.
          const listed = ((message.args as { files?: Array<{ name: string; size: number; modified?: number }> })?.files ?? []).map((f) => ({
            name: String(f.name),
            size: Number(f.size) || 0,
            modified: Number(f.modified) || Date.now(),
          }));
          const total = listed.reduce((sum, f) => sum + f.size, 0);
          const arrived = () => {
            const entry = receiving.get(id);
            receiving.delete(id);
            const all = new Blob(entry?.parts ?? []);
            let at = 0;
            const files = listed.map((f) => {
              const part = all.slice(at, at + f.size);
              at += f.size;
              return new File([part], f.name.split("/").pop() || f.name, { lastModified: f.modified });
            });
            void openArrived(id, reply, files, listed.map((f) => f.name), String(message.agent ?? ""), typeof message.who === "string" ? message.who : undefined).catch((why) => failed(id, step, why));
          };
          receiving.set(id, { sizes: listed.map((f) => f.size), names: listed.map((f) => f.name), parts: [], got: 0, step, done: arrived });
          send({ id, send: true });
          if (total === 0) arrived();
          return;
        }
        default:
          send({ id, reply });
      }
    } catch (why) {
      failed(id, step, why);
    }
  };

  const onBytes = (data: ArrayBuffer) => {
    if (data.byteLength < 8) return;
    const view = new DataView(data);
    const id = view.getUint32(0, true);
    const seq = view.getUint32(4, true);
    const entry = receiving.get(id);
    if (!entry) return;
    // Stop (or agents switched off) ends the transfer: the reply ends the stream.
    const why = engine.agent_gate();
    if (why) {
      receiving.delete(id);
      failed(id, entry.step, why);
      return;
    }
    entry.parts.push(new Blob([new Uint8Array(data, 8)]));
    entry.got += data.byteLength - 8;
    send({ id, got: seq });
    if (entry.got >= entry.sizes.reduce((sum, n) => sum + n, 0)) entry.done();
  };

  /** A transfer that will not finish (cancelled, or the link closed): its step ends, never left waiting. */
  const endEarly = (id: number) => {
    const entry = receiving.get(id);
    receiving.delete(id);
    if (entry?.step !== undefined) {
      try {
        const step = entry.step;
        inProject(projectOf.get(id), () => engine.agent_done(step, false, ""));
      } catch {
        // The engine has gone with its page.
      }
    }
    projectOf.delete(id);
  };

  const hidden = () => document.visibilityState === "hidden";
  const onVisibility = () => {
    engine.agent_page(hidden());
    send({ hidden: hidden() });
  };

  const connect = () => {
    retry = null;
    const want = settings();
    if (disposed || !want.allow || socket) return;
    port = want.port;
    let ws: WebSocket;
    try {
      ws = new WebSocket(`ws://127.0.0.1:${port}/page`);
    } catch {
      retry = setTimeout(connect, wait());
      return;
    }
    ws.binaryType = "arraybuffer";
    socket = ws;
    ws.onopen = () => {
      send({ hello: { version, protocol: PROTOCOL, tab } });
      onVisibility();
    };
    ws.onmessage = (event: MessageEvent<string | ArrayBuffer>) => {
      if (typeof event.data !== "string") return onBytes(event.data);
      let m: Record<string, unknown>;
      try {
        m = JSON.parse(event.data);
      } catch {
        return;
      }
      if (Array.isArray(m.agents)) {
        // Taken: alidian-mcp says who is connected only to the tab it serves.
        tries = 0;
        engine.agent_connected(m.agents.map(String));
      } else if (m.tick) pulse();
      else if (typeof m.busy === "string") engine.agent_busy(m.busy);
      else if (typeof m.id === "number" && m.cancel) endEarly(m.id);
      else if (typeof m.id === "number" && typeof m.tool === "string") void call(m as { id: number; agent: string; who?: string; tool: string; args: unknown });
    };
    ws.onclose = () => {
      if (socket === ws) socket = null;
      // Files still coming will not: their steps end, in the engine's words.
      for (const id of [...receiving.keys()]) endEarly(id);
      try {
        engine.agent_connected([]);
      } catch {
        // The engine has gone with its page.
      }
      if (!disposed && settings().allow) retry ??= setTimeout(connect, wait());
    };
  };

  // Follow the switch and the port: connect, or let go.
  const watch = setInterval(() => {
    const want = settings();
    if (socket && (!want.allow || want.port !== port)) {
      socket.close();
      socket = null;
    }
    if (!socket && want.allow && !retry) connect();
  }, 1000);
  document.addEventListener("visibilitychange", onVisibility);
  connect();

  return () => {
    disposed = true;
    clearInterval(watch);
    if (retry) clearTimeout(retry);
    document.removeEventListener("visibilitychange", onVisibility);
    socket?.close();
    socket = null;
  };
}
