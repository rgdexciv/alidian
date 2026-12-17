import { expect, test, type Page } from "@playwright/test";
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { lasPoints } from "./files";
import { ready, run, topic } from "./helpers";

// The whole road an agent takes: the real datum-mcp program, started here
// with a folder and ports of its own, spoken to over MCP's HTTP transport,
// driving this tab through the page's carrier.

const PORT = 48230;
const HTTP_PORT = 48231;

/** The program to test: DATUM_MCP_EXE, else the one built into the downloads (bash scripts/win.sh mcp). */
function program(): string {
  const built = resolve(__dirname, "..", "public", "downloads", process.platform === "win32" ? "datum-mcp-windows-x64.exe" : "datum-mcp-linux-x64");
  const exe = process.env.DATUM_MCP_EXE ?? built;
  if (!existsSync(exe)) throw new Error(`${exe} is missing: build it with bash scripts/win.sh mcp (or set DATUM_MCP_EXE).`);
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

  async request(method: string, params: unknown): Promise<Record<string, unknown>> {
    const headers: Record<string, string> = { "content-type": "application/json", accept: "application/json, text/event-stream" };
    if (this.session) headers["mcp-session-id"] = this.session;
    const response = await fetch(this.url, { method: "POST", headers, body: JSON.stringify({ jsonrpc: "2.0", id: this.next++, method, params }) });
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

  async tool(name: string, args: Record<string, unknown> = {}): Promise<Called> {
    const result = (await this.request("tools/call", { name, arguments: args })) as { content?: Array<{ type: string; text?: string; data?: string }>; isError?: boolean };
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
    const child = spawn(program(), ["--http", "--port", String(PORT), "--http-port", String(HTTP_PORT)], { env: { ...process.env, DATUM_HOME: home }, stdio: ["pipe", "pipe", "pipe"] });
    let said = "";
    const timer = setTimeout(() => fail(new Error(`datum-mcp did not start: ${said}`)), 20_000);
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

test.afterEach(() => {
  child?.kill();
  child = null;
  if (home) rmSync(home, { recursive: true, force: true });
});

test("an agent drives the tab through datum-mcp, and the user keeps control", async ({ page }) => {
  test.setTimeout(240_000);
  home = mkdtempSync(join(tmpdir(), "datum-journey-"));
  writeFileSync(join(home, "yard.las"), yard());
  const started = await launch(home);
  child = started.child;
  const agent = new Client(started.url);
  await agent.start();

  // Before the tab allows agents, the agent is told how to get there.
  const before = JSON.parse(await agent.ok("datum_status"));
  expect(before.connected).toBe(false);

  await ready(page);
  await run(page, "agents.allow", { on: true, port: PORT });
  await run(page, "agents.level", { level: "full" });
  await expect.poll(async () => JSON.parse(await agent.ok("datum_status")).connected, { timeout: 20_000 }).toBe(true);
  expect(JSON.parse(await agent.ok("datum_status")).level).toBe("full");

  // Open a file from the folder, wait, and summarise it.
  await agent.ok("datum_open", { path: "yard.las" });
  await agent.ok("datum_wait", { seconds: 60 });
  expect((await topic<{ scenes: unknown[] }>(page, "scene")).scenes).toHaveLength(1);
  await agent.ok("datum_run", { id: "analysis.run", args: { job: { kind: "summary" } } });
  await agent.ok("datum_wait", { seconds: 60 });
  expect(await agent.ok("datum_read", { topic: "analysis" })).toContain("Points by class");

  // The cloud's own numbers.
  const classes = JSON.parse(await agent.ok("datum_query", { ask: { query: "classes" } }));
  expect(classes.count).toBe(2000);
  expect(Object.values(classes.classes).sort()).toEqual([1500, 500].sort());

  // A measurement, seen numbered on a picture of the view.
  await agent.ok("datum_run", { id: "view.top" });
  await agent.ok("datum_run", { id: "measure.add", args: { kind: "distance", points: [[1_005, 2_005, 100.1], [1_030, 2_025, 100.6]] } });
  const look = await agent.tool("datum_look", { marks: true, width: 800 });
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
  expect(readFileSync(saved(await agent.ok("datum_save", { what: "measurements" })), "utf8")).toContain("Distance");
  const cloud = saved(await agent.ok("datum_save", { what: "cloud", format: "las", path: "out/yard-copy.las" }));
  expect(cloud.replaceAll("\\", "/")).toContain("/out/yard-copy.las");
  expect(lasCount(readFileSync(cloud))).toBe(2000);
  const again = saved(await agent.ok("datum_save", { what: "cloud", format: "las", path: "out/yard-copy.las" }));
  expect(again.replaceAll("\\", "/")).toContain("/out/yard-copy (2).las");

  // A deleted measurement comes back from the checkpoint kept before the delete.
  await agent.ok("datum_run", { id: "measure.delete", args: { id: 1 } });
  expect((await topic<{ items: unknown[] }>(page, "measure")).items).toHaveLength(0);
  const kept = JSON.parse(await agent.ok("datum_checkpoint", { action: "list" })).checkpoints as Array<{ id: string; note: string }>;
  expect(kept.length).toBeGreaterThan(1);
  await agent.ok("datum_checkpoint", { action: "restore", id: kept[0].id });
  await expect.poll(async () => (await topic<{ items: unknown[] }>(page, "measure")).items.length).toBe(1);

  // The Agents panel lists what the agent did, under its name.
  const steps = (await topic<{ steps: Array<{ agent: string; what: string }> }>(page, "agents")).steps;
  expect(steps.some((s) => s.agent === "Journey" && s.what.includes("measure.add"))).toBe(true);
  await run(page, "layout.show_agents");
  await expect(page.getByText("Stop every agent")).toBeVisible();

  // Stop refuses the next call; Resume lets the agent carry on.
  await run(page, "agents.stop");
  const refused = await agent.tool("datum_run", { id: "view.top" });
  expect(refused.error).toBe(true);
  expect(refused.text).toContain("Stopped");
  await run(page, "agents.resume");
  await agent.ok("datum_run", { id: "view.top" });

  // Agents switched off: the socket closes and calls say how to get back.
  await run(page, "agents.allow", { on: false });
  await expect.poll(async () => JSON.parse(await agent.ok("datum_status")).connected, { timeout: 10_000 }).toBe(false);
  const off = await agent.tool("datum_run", { id: "view.top" });
  expect(off.error).toBe(true);
  expect(off.text).toContain("Allow agents");
});
