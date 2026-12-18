import { expect, test, type Page } from "@playwright/test";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { lasHills, lasPoints } from "./files";
import { ready, run, topic } from "./helpers";

// The whole road an agent takes: the real alidian-mcp program, started here
// with a folder and ports of its own, spoken to over MCP's HTTP transport,
// driving this tab through the page's carrier.

const PORT = 48230;
const HTTP_PORT = 48231;

/** The program to test: ALIDIAN_MCP_EXE, else the one built into the downloads (bash scripts/win.sh mcp). */
function program(): string {
  const built = resolve(__dirname, "..", "public", "downloads", process.platform === "win32" ? "alidian-mcp-windows-x64.exe" : "alidian-mcp-linux-x64");
  const exe = process.env.ALIDIAN_MCP_EXE ?? built;
  if (!existsSync(exe)) throw new Error(`${exe} is missing: build it with bash scripts/win.sh mcp (or set ALIDIAN_MCP_EXE).`);
  return exe;
}

interface Called {
  text: string;
  images: Buffer[];
  error: boolean;
}

/** An MCP client over HTTP, as a remote agent would be. */
class Client {
  private session = "";
  private next = 1;
  constructor(private url: string) {}

  async request(method: string, params: unknown, signal?: AbortSignal): Promise<Record<string, unknown>> {
    const headers: Record<string, string> = { "content-type": "application/json", accept: "application/json, text/event-stream" };
    if (this.session) headers["mcp-session-id"] = this.session;
    const response = await fetch(this.url, { method: "POST", headers, body: JSON.stringify({ jsonrpc: "2.0", id: this.next++, method, params }), signal });
    if (!response.ok) throw new Error(`${method}: HTTP ${response.status}`);
    this.session ||= response.headers.get("mcp-session-id") ?? "";
    const answer = (await response.json()) as { result?: Record<string, unknown>; error?: { message: string } };
    if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
    return answer.result ?? {};
  }

  async start() {
    await this.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "Journey", version: "1" } });
    await fetch(this.url, { method: "POST", headers: { "content-type": "application/json", "mcp-session-id": this.session }, body: JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) });
  }

  /** A tool call; `signal` hangs up before the answer, as a client that goes away. */
  async tool(name: string, args: Record<string, unknown> = {}, signal?: AbortSignal): Promise<Called> {
    const result = (await this.request("tools/call", { name, arguments: args }, signal)) as { content?: Array<{ type: string; text?: string; data?: string }>; isError?: boolean };
    const content = result.content ?? [];
    return {
      text: content.filter((c) => c.type === "text").map((c) => c.text ?? "").join("\n"),
      images: content.filter((c) => c.type === "image").map((c) => Buffer.from(c.data ?? "", "base64")),
      error: Boolean(result.isError),
    };
  }

  /** A call that must succeed; its text. */
  async ok(name: string, args: Record<string, unknown> = {}): Promise<string> {
    const called = await this.tool(name, args);
    expect(called.error, `${name}: ${called.text}`).toBe(false);
    return called.text;
  }
}

/** Start the program and wait for the address it serves MCP over HTTP at. */
function launch(home: string): Promise<{ child: ChildProcess; url: string }> {
  return new Promise((done, fail) => {
    const child = spawn(program(), ["--http", "--port", String(PORT), "--http-port", String(HTTP_PORT)], { env: { ...process.env, ALIDIAN_HOME: home }, stdio: ["pipe", "pipe", "pipe"] });
    let said = "";
    const timer = setTimeout(() => fail(new Error(`alidian-mcp did not start: ${said}`)), 20_000);
    child.on("error", fail);
    child.stderr?.on("data", (chunk: Buffer) => {
      said += chunk.toString();
      const found = said.match(/(http:\/\/127\.0\.0\.1:\d+\/mcp\/[A-Za-z0-9_-]+)/);
      if (found) {
        clearTimeout(timer);
        done({ child, url: found[1] });
      }
    });
  });
}

/** Share of a PNG's pixels that differ from its corner: 0 for a blank picture. */
function filled(page: Page, png: Buffer): Promise<number> {
  return page.evaluate(async (data) => {
    const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const g = canvas.getContext("2d")!;
    g.drawImage(bitmap, 0, 0);
    const px = g.getImageData(0, 0, bitmap.width, bitmap.height).data;
    let differ = 0;
    for (let i = 0; i < px.length; i += 4) if (Math.abs(px[i] - px[0]) + Math.abs(px[i + 1] - px[1]) + Math.abs(px[i + 2] - px[2]) > 24) differ++;
    return differ / (px.length / 4);
  }, png.toString("base64"));
}

/** A LAS file's point count (LAS 1.2 to 1.4). */
function lasCount(bytes: Buffer): number {
  const legacy = bytes.readUInt32LE(107);
  return legacy > 0 ? legacy : Number(bytes.readBigUInt64LE(247));
}

/** A yard: 1,500 ground points and 500 on a building in the middle. */
function yard(): Buffer {
  const points: Array<[number, number, number]> = [];
  const classes: number[] = [];
  for (let i = 0; i < 2000; i++) {
    const x = (i % 50) * 0.8;
    const y = Math.floor(i / 50) * 0.8;
    const building = i % 4 === 0;
    points.push([1_000 + x, 2_000 + y, building ? 106 : 100 + 0.02 * x]);
    classes.push(building ? 6 : 2);
  }
  return lasPoints(points, classes);
}

let home = "";
let child: ChildProcess | null = null;

/** The program started over a folder holding `files`, the tab allowing agents at full level, connected. */
async function begin(page: Page, files: Record<string, Buffer>): Promise<Client> {
  home = mkdtempSync(join(tmpdir(), "alidian-journey-"));
  for (const [name, bytes] of Object.entries(files)) writeFileSync(join(home, name), bytes);
  const started = await launch(home);
  child = started.child;
  const agent = new Client(started.url);
  await agent.start();
  await ready(page);
  await run(page, "view.motion", { on: false });
  await run(page, "agents.allow", { on: true, port: PORT });
  await run(page, "agents.level", { level: "full" });
  await expect.poll(async () => JSON.parse(await agent.ok("alidian_status")).connected, { timeout: 20_000 }).toBe(true);
  return agent;
}

/** How many pixels in the square of `half` around (x, y), as fractions of the picture, differ between two PNGs. */
function differ(page: Page, a: Buffer, b: Buffer, x: number, y: number, half: number): Promise<number> {
  return page.evaluate(
    async ([one, two, u, v, h]) => {
      const read = async (data: string) => {
        const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob());
        const g = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d")!;
        g.drawImage(bitmap, 0, 0);
        return g.getImageData(0, 0, bitmap.width, bitmap.height);
      };
      const [p, q] = [await read(one as string), await read(two as string)];
      const cx = Math.round((u as number) * p.width);
      const cy = Math.round((v as number) * p.height);
      let count = 0;
      for (let j = Math.max(0, cy - (h as number)); j <= Math.min(p.height - 1, cy + (h as number)); j++)
        for (let i = Math.max(0, cx - (h as number)); i <= Math.min(p.width - 1, cx + (h as number)); i++) {
          const k = (j * p.width + i) * 4;
          if (Math.abs(p.data[k] - q.data[k]) + Math.abs(p.data[k + 1] - q.data[k + 1]) + Math.abs(p.data[k + 2] - q.data[k + 2]) > 60) count++;
        }
      return count;
    },
    [a.toString("base64"), b.toString("base64"), x, y, half] as const,
  );
}

/** The open cloud's points by class, from every point. */
async function classes(agent: Client): Promise<Record<string, number>> {
  return JSON.parse(await agent.ok("alidian_query", { ask: { query: "classes" } })).classes;
}

/** Close every open cloud. */
async function closeAll(page: Page, agent: Client) {
  for (const scene of (await topic<{ scenes: Array<{ id: number }> }>(page, "scene")).scenes) await agent.ok("alidian_run", { id: "scene.close", args: { id: scene.id } });
  await expect.poll(async () => (await topic<{ scenes: unknown[] }>(page, "scene")).scenes.length).toBe(0);
}

test.afterEach(() => {
  child?.kill();
  child = null;
  if (home) rmSync(home, { recursive: true, force: true });
});

test("an agent drives the tab through alidian-mcp, and the user keeps control", async ({ page }) => {
  test.setTimeout(240_000);
  home = mkdtempSync(join(tmpdir(), "alidian-journey-"));
  writeFileSync(join(home, "yard.las"), yard());
  const started = await launch(home);
  child = started.child;
  const agent = new Client(started.url);
  await agent.start();

  // Before the tab allows agents, the agent is told how to get there.
  const before = JSON.parse(await agent.ok("alidian_status"));
  expect(before.connected).toBe(false);

  await ready(page);
  await run(page, "agents.allow", { on: true, port: PORT });
  await run(page, "agents.level", { level: "full" });
  await expect.poll(async () => JSON.parse(await agent.ok("alidian_status")).connected, { timeout: 20_000 }).toBe(true);
  expect(JSON.parse(await agent.ok("alidian_status")).level).toBe("full");

  // Open a file from the folder, wait, and summarise it.
  await agent.ok("alidian_open", { path: "yard.las" });
  await agent.ok("alidian_wait", { seconds: 60 });
  expect((await topic<{ scenes: unknown[] }>(page, "scene")).scenes).toHaveLength(1);
  await agent.ok("alidian_run", { id: "analysis.run", args: { job: { kind: "summary" } } });
  await agent.ok("alidian_wait", { seconds: 60 });
  expect(await agent.ok("alidian_read", { topic: "analysis" })).toContain("Points by class");

  // The cloud's own numbers.
  const classes = JSON.parse(await agent.ok("alidian_query", { ask: { query: "classes" } }));
  expect(classes.count).toBe(2000);
  expect(Object.values(classes.classes).sort()).toEqual([1500, 500].sort());

  // A measurement, seen numbered on a picture of the view.
  await agent.ok("alidian_run", { id: "view.top" });
  await agent.ok("alidian_run", { id: "measure.add", args: { kind: "distance", points: [[1_005, 2_005, 100.1], [1_030, 2_025, 100.6]] } });
  const look = await agent.tool("alidian_look", { marks: true, width: 800 });
  expect(look.error, look.text).toBe(false);
  expect(look.images).toHaveLength(1);
  expect(look.images[0].subarray(1, 4).toString("latin1")).toBe("PNG");
  expect(await filled(page, look.images[0])).toBeGreaterThan(0.01);
  expect(look.text.match(/^\d+: /gm)).toHaveLength(1);
  expect(look.text).toContain("Distance");

  // Files saved into the folder, never over one there.
  const saved = (text: string) => {
    const path = text.match(/^Saved (.+) \(\d+ bytes\)\.$/)?.[1];
    expect(path, text).toBeTruthy();
    return path as string;
  };
  expect(readFileSync(saved(await agent.ok("alidian_save", { what: "measurements" })), "utf8")).toContain("Distance");
  const cloud = saved(await agent.ok("alidian_save", { what: "cloud", format: "las", path: "out/yard-copy.las" }));
  expect(cloud.replaceAll("\\", "/")).toContain("/out/yard-copy.las");
  expect(lasCount(readFileSync(cloud))).toBe(2000);
  const again = saved(await agent.ok("alidian_save", { what: "cloud", format: "las", path: "out/yard-copy.las" }));
  expect(again.replaceAll("\\", "/")).toContain("/out/yard-copy (2).las");

  // A deleted measurement comes back from the checkpoint kept before the delete.
  await agent.ok("alidian_run", { id: "measure.delete", args: { id: 1 } });
  expect((await topic<{ items: unknown[] }>(page, "measure")).items).toHaveLength(0);
  const kept = JSON.parse(await agent.ok("alidian_checkpoint", { action: "list" })).checkpoints as Array<{ id: string; note: string }>;
  expect(kept.length).toBeGreaterThan(1);
  await agent.ok("alidian_checkpoint", { action: "restore", id: kept[0].id });
  await expect.poll(async () => (await topic<{ items: unknown[] }>(page, "measure")).items.length).toBe(1);

  // The Agents panel lists what the agent did, under its name.
  const steps = (await topic<{ steps: Array<{ agent: string; what: string }> }>(page, "agents")).steps;
  expect(steps.some((s) => s.agent === "Journey" && s.what.includes("measure.add"))).toBe(true);
  await run(page, "layout.show_agents");
  await expect(page.getByText("Stop every agent")).toBeVisible();

  // Stop refuses the next call; Resume lets the agent carry on.
  await run(page, "agents.stop");
  const refused = await agent.tool("alidian_run", { id: "view.top" });
  expect(refused.error).toBe(true);
  expect(refused.text).toContain("Stopped");
  await run(page, "agents.resume");
  await agent.ok("alidian_run", { id: "view.top" });

  // Agents switched off: the socket closes and calls say how to get back.
  await run(page, "agents.allow", { on: false });
  await expect.poll(async () => JSON.parse(await agent.ok("alidian_status")).connected, { timeout: 10_000 }).toBe(false);
  const off = await agent.tool("alidian_run", { id: "view.top" });
  expect(off.error).toBe(true);
  expect(off.text).toContain("Allow agents");
});

test("work goes on while the tab is hidden", async ({ page }) => {
  const agent = await begin(page, { "yard.las": yard() });
  // Hidden: the browser stops animation frames, so only alidian-mcp's ticks step the engine.
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
    window.requestAnimationFrame = () => 0;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect.poll(async () => JSON.parse(await agent.ok("alidian_status")).page?.hidden).toBe(true);
  await agent.ok("alidian_open", { path: "yard.las" });
  await agent.ok("alidian_wait", { seconds: 60 });
  await agent.ok("alidian_run", { id: "analysis.run", args: { job: { kind: "summary" } } });
  await agent.ok("alidian_wait", { seconds: 60 });
  expect(await agent.ok("alidian_read", { topic: "analysis" })).toContain("Points by class");
  expect(await classes(agent)).toEqual({ "2 Ground": 1500, "6 Building": 500 });
});

test("marks are painted on the picture and edge ticks from above", async ({ page }) => {
  const agent = await begin(page, { "yard.las": yard() });
  await agent.ok("alidian_open", { path: "yard.las" });
  await agent.ok("alidian_wait", { seconds: 60 });
  // Straight down, without perspective: the view edge coordinates are read from.
  await agent.ok("alidian_run", { id: "nav.topdown" });
  await agent.ok("alidian_run", { id: "view.fit" });
  await agent.ok("alidian_run", { id: "measure.add", args: { kind: "distance", points: [[1_005, 2_005, 100.1], [1_030, 2_025, 100.6]] } });
  const plain = await agent.tool("alidian_look", { width: 800 });
  const marked = await agent.tool("alidian_look", { marks: true, width: 800 });
  expect(plain.text).toBe("No marks.");
  const at = marked.text.match(/at ([\d.]+), ([\d.]+) of the picture/);
  expect(at, marked.text).toBeTruthy();
  const [u, v] = [Number(at![1]), Number(at![2])];
  expect(await differ(page, plain.images[0], marked.images[0], u, v, 8)).toBeGreaterThan(40);
  // Away from the mark the two pictures are the same.
  expect(await differ(page, plain.images[0], marked.images[0], u > 0.5 ? 0.1 : 0.9, v > 0.5 ? 0.1 : 0.9, 8)).toBe(0);

  const grid = await agent.tool("alidian_look", { grid: true, width: 800 });
  const ticks = JSON.parse(grid.text.split("Edge coordinates: ")[1] ?? "[]") as Array<{ edge: string; at: number; text: string }>;
  const bottom = ticks.find((t) => t.edge === "bottom" && t.at > 0.1 && t.at < 0.9);
  expect(bottom, grid.text).toBeTruthy();
  expect(ticks.some((t) => t.edge === "left")).toBe(true);
  expect(await differ(page, plain.images[0], grid.images[0], bottom!.at, 0.985, 6)).toBeGreaterThan(5);
});

test("a large cloud changed by an analysis opens from its source with fresh", async ({ page }) => {
  const agent = await begin(page, { "hills.las": lasHills(30_000) });
  await agent.ok("alidian_run", { id: "import.large_above", args: { points: 10_000 } });
  const job = page.getByTestId("job").filter({ has: page.getByText("hills.las", { exact: true }) });
  await agent.ok("alidian_open", { path: "hills.las" });
  await agent.ok("alidian_wait", { seconds: 90 });
  await expect(job).toContainText("indexed in parts");
  const fromFile = await classes(agent);
  await agent.ok("alidian_run", { id: "analysis.run", args: { job: { kind: "classify" } } });
  await agent.ok("alidian_wait", { seconds: 90 });
  const classified = await classes(agent);
  expect(classified).not.toEqual(fromFile);

  // Opened again, the same file is the kept index, changed by the analysis.
  await closeAll(page, agent);
  await agent.ok("alidian_open", { path: "hills.las" });
  await agent.ok("alidian_wait", { seconds: 90 });
  await expect(job).toContainText("opened at once");
  expect(await classes(agent)).toEqual(classified);

  // Fresh reads the file again: its own classes.
  await closeAll(page, agent);
  await agent.ok("alidian_open", { path: "hills.las", fresh: true });
  await agent.ok("alidian_wait", { seconds: 90 });
  await expect(job).toContainText("indexed in parts");
  await expect(job).not.toContainText("opened at once");
  expect(await classes(agent)).toEqual(fromFile);
});

test("a recorded recipe replays over two files and saves each file's results", async ({ page }) => {
  const agent = await begin(page, { "yard.las": yard(), "a.las": yard(), "b.las": yard() });
  await agent.ok("alidian_open", { path: "yard.las" });
  await agent.ok("alidian_wait", { seconds: 60 });
  await agent.ok("alidian_recipe", { action: "record" });
  await agent.ok("alidian_run", { id: "analysis.run", args: { job: { kind: "summary" } } });
  await agent.ok("alidian_wait", { seconds: 60 });
  await agent.ok("alidian_recipe", { action: "keep", name: "Count classes" });
  expect(JSON.parse(await agent.ok("alidian_recipe", { action: "show", name: "Count classes" })).steps).toHaveLength(1);
  await closeAll(page, agent);

  const said = await agent.ok("alidian_recipe", { action: "run", name: "Count classes", files: ["a.las", "b.las"], save: ["cloud:las", "report"] });
  expect(said, said).not.toContain("failed");
  for (const stem of ["a", "b"]) {
    const made = readdirSync(join(home, "out", stem));
    const las = made.find((n) => n.endsWith(".las"));
    expect(las, made.join(", ")).toBeTruthy();
    expect(lasCount(readFileSync(join(home, "out", stem, las!)))).toBe(2000);
    expect(made.some((n) => n.endsWith(".html")), made.join(", ")).toBe(true);
  }
  // Each file's summary is a result of its own.
  const results = JSON.parse(await agent.ok("alidian_read", { topic: "analysis" })).results as Array<{ cloud: string }>;
  expect(results.map((r) => r.cloud)).toEqual(expect.arrayContaining(["a.las", "b.las"]));
});

test("the programs can be downloaded, from the site and the Agents panel", async ({ page, request }) => {
  for (const name of ["alidian-mcp-windows-x64.exe", "alidian-mcp-linux-x64"]) {
    const response = await request.get(`/downloads/${name}`);
    expect(response.status(), name).toBe(200);
    expect((await response.body()).length, name).toBeGreaterThan(1_000_000);
  }
  // From the empty page: the button allows agents and shows their panel.
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await page.getByRole("button", { name: "Let an AI agent work here" }).click();
  await expect(page.getByText("Stop every agent")).toBeVisible();
  expect((await topic<{ allow: boolean }>(page, "agents")).allow).toBe(true);
  for (const [button, name] of [["Download for Windows", "alidian-mcp-windows-x64.exe"], ["Download for Linux", "alidian-mcp-linux-x64"]]) {
    const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: button }).click()]);
    expect(download.suggestedFilename()).toBe(name);
  }
  // The program says the version it was built as: the workspace's.
  const workspace = readFileSync(resolve(__dirname, "..", "..", "..", "Cargo.toml"), "utf8").match(/\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/)?.[1];
  expect(workspace).toBeTruthy();
  const said = spawnSync(program(), ["--version"], { encoding: "utf8" });
  expect(said.stdout.trim()).toBe(`alidian-mcp ${workspace}`);
  expect(errors).toEqual([]);
});

test("Stop while a file is still being sent opens nothing", async ({ page }) => {
  test.setTimeout(240_000);
  // About 100 MB: still arriving when Stop is pressed.
  const agent = await begin(page, { "big.las": lasHills(4_000_000) });
  const opening = agent.tool("alidian_open", { path: "big.las" });
  await expect.poll(async () => (await topic<{ steps: Array<{ what: string }> }>(page, "agents")).steps.some((s) => s.what.includes("open")), { intervals: [50] }).toBe(true);
  await run(page, "agents.stop");
  const done = await opening;
  expect(done.error, done.text).toBe(true);
  expect(done.text).toContain("Stopped");
  await page.waitForTimeout(1500);
  expect((await topic<{ scenes: unknown[] }>(page, "scene")).scenes).toHaveLength(0);
  await run(page, "agents.resume");
  // The agent carries on after Resume.
  await agent.ok("alidian_status");
});

test("at Work an agent may close a cloud it opened, not the user's", async ({ page }) => {
  const agent = await begin(page, { "theirs.las": yard() });
  await run(page, "agents.level", { level: "work" });
  // The user's own cloud, through the file picker.
  await page.getByTestId("file-input").setInputFiles({ name: "mine.las", mimeType: "application/octet-stream", buffer: yard() });
  await expect.poll(async () => (await topic<{ scenes: unknown[] }>(page, "scene")).scenes.length).toBe(1);
  await agent.ok("alidian_open", { path: "theirs.las" });
  await agent.ok("alidian_wait", { seconds: 60 });
  const scenes = (await topic<{ scenes: Array<{ id: number; name: string }> }>(page, "scene")).scenes;
  const theirs = scenes.find((s) => s.name === "theirs.las")!;
  const mine = scenes.find((s) => s.name === "mine.las")!;
  const refused = await agent.tool("alidian_run", { id: "scene.close", args: { id: mine.id } });
  expect(refused.error).toBe(true);
  expect(refused.text).toContain("Full control");
  await agent.ok("alidian_run", { id: "scene.close", args: { id: theirs.id } });
  await expect.poll(async () => (await topic<{ scenes: Array<{ name: string }> }>(page, "scene")).scenes.map((s) => s.name)).toEqual(["mine.las"]);
});

test("a call cut short ends its step, and a reloaded tab is said before the next call lands", async ({ page }) => {
  test.setTimeout(240_000);
  // About 100 MB: still arriving when the agent hangs up.
  const agent = await begin(page, { "big.las": lasHills(4_000_000) });
  const hangUp = new AbortController();
  const opening = agent.tool("alidian_open", { path: "big.las" }, hangUp.signal).catch(() => null);
  type Steps = { steps: Array<{ what: string; ok: boolean | null; answer: string }> };
  await expect.poll(async () => (await topic<Steps>(page, "agents")).steps.some((s) => s.what.includes("open")), { intervals: [50] }).toBe(true);
  hangUp.abort();
  await opening;
  // The opening's step ends in the engine's words, never left at "…".
  await expect.poll(async () => (await topic<Steps>(page, "agents")).steps.find((s) => s.what.includes("open"))?.answer ?? "", { timeout: 30_000 }).toContain("before the page finished");
  expect((await topic<{ scenes: unknown[] }>(page, "scene")).scenes).toHaveLength(0);
  // The tab reloads: another page load, whose project may not be the one the agent saw.
  await page.reload();
  await ready(page);
  await run(page, "agents.allow", { on: true, port: PORT });
  await expect.poll(async () => (await agent.tool("alidian_read", { topic: "scene" })).text, { timeout: 30_000, intervals: [500] }).toContain("different Alidian tab");
  // Said once: the agent goes on.
  await agent.ok("alidian_read", { topic: "scene" });
});

test("two agents that give the same name are still two: each in its own project tab", async ({ page }) => {
  test.setTimeout(180_000);
  const first = await begin(page, {});
  // A second session of the same program, the same client name (two Claude sessions both say so).
  const second = new Client((first as unknown as { url: string }).url);
  await second.start();
  const where = async (agent: Client) => JSON.parse(await agent.ok("alidian_status")).project?.id;
  expect(await where(first)).toBe(1);
  // The first opens a project of its own and works there.
  await first.ok("alidian_run", { id: "project.new" });
  expect(await where(first)).toBe(2);
  // The user goes back to the first tab: the second session starts there, not where the first went.
  await run(page, "project.switch", { id: 1 });
  expect(await where(second)).toBe(1);
  expect(await where(first)).toBe(2);
  // The second may not close the first's tab at Work.
  await run(page, "agents.level", { level: "work" });
  const refused = await second.tool("alidian_run", { id: "project.close", args: { id: 2 } });
  expect(refused.error).toBe(true);
  expect(refused.text).toContain("Full control");
  await first.ok("alidian_run", { id: "project.close" });
  await expect(page.getByTestId("project-tab")).toHaveCount(1);
});
