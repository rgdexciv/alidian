import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, stats, topic } from "./helpers";

// Watch mode in the page: an agent's call shows its pointer with its name and
// a caption under the view; its box is in the project at once and draws
// itself in; the user taking the view brings up Follow; a step that changed
// something takes the view there from the Agents panel.

type Alidian = {
  run(id: string, args: string): string;
  agent_call(tool: string, args: string, agent: string): string;
  agent_connected(names: string[]): void;
};
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);
const call = async (page: Page, tool: string, args: unknown) => {
  const reply = JSON.parse(await page.evaluate(([t, a]) => (window as unknown as { __alidian: Alidian }).__alidian.agent_call(t, a, "claude-code"), [tool, JSON.stringify(args)]));
  expect(reply.ok, JSON.stringify(reply)).toBe(true);
  return reply.value;
};

async function hills(page: Page) {
  await ready(page);
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(60_000) });
  await expect.poll(async () => (await stats(page)).loaded, { timeout: 60_000 }).toBeGreaterThan(50_000);
  await run(page, "view.top");
  await run(page, "agents.allow", { on: true });
  await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.agent_connected(["claude-code"]));
}

interface Drawn {
  objects: Array<{ id: string; kind: string }>;
}

test("an agent's work shows as it happens: its pointer, a caption, a box drawing itself in", async ({ page }) => {
  await hills(page);
  const made = await call(page, "run", { id: "draw.add", args: { shape: { kind: "cuboid", center: [50, 50, 2], size: [6, 3, 2], yaw: 20 } } });
  // In the project at once, and drawing itself in.
  const drawn = await topic<Drawn>(page, "draw");
  expect(drawn.objects.map((o) => o.id)).toContain(made.value.id);
  const state = () => page.evaluate(() => JSON.parse((window as unknown as { __alidian: { show_state(): string } }).__alidian.show_state()));
  expect((await state()).effects).toBe(1);
  await expect.poll(async () => (await state()).effects, { timeout: 5000 }).toBe(0);
  // The agent's pointer, named, and the caption saying what it did.
  const pointer = page.getByTestId("agent-pointer");
  await expect(pointer).toHaveCount(1);
  await expect(pointer).toContainText("Claude Code");
  await expect.poll(async () => Number(await pointer.evaluate((el) => getComputedStyle(el).opacity))).toBeGreaterThan(0.9);
  const caption = page.getByTestId("agent-caption");
  await expect(caption).toBeVisible();
  await expect(caption).toContainText("Claude Code");
  // The pointer sits over the canvas.
  const box = (await pointer.boundingBox())!;
  const stage = (await page.getByTestId("stage").boundingBox())!;
  expect(box.x).toBeGreaterThan(stage.x);
  expect(box.x).toBeLessThan(stage.x + stage.width);
  // The step says where it worked, and the Agents panel lists it as a link.
  const agents = await topic<{ steps: Array<{ id: number; where?: number[][] }> }>(page, "agents");
  expect(agents.steps[0].where).toBeTruthy();
  await run(page, "layout.show_agents");
  await expect(page.getByTestId("link").first()).toBeVisible();
});

test("taking the view brings up Follow, which hands the view back", async ({ page }) => {
  await hills(page);
  await call(page, "run", { id: "draw.add", args: { shape: { kind: "cuboid", center: [50, 50, 2], size: [6, 3, 2] } } });
  const chip = page.getByTestId("follow-chip");
  await expect(chip).toBeHidden();
  const stage = (await page.getByTestId("stage").boundingBox())!;
  await page.mouse.move(stage.x + stage.width / 2, stage.y + stage.height / 2);
  await page.mouse.down();
  await page.mouse.move(stage.x + stage.width / 2 + 60, stage.y + stage.height / 2 + 20, { steps: 4 });
  await page.mouse.up();
  await expect(chip).toBeVisible();
  await chip.click();
  await expect(chip).toBeHidden();
});

test("with Watch off nothing of the show is drawn, and pictures are always clean", async ({ page }) => {
  await hills(page);
  await run(page, "agents.watch", { on: false });
  await call(page, "run", { id: "draw.add", args: { shape: { kind: "cuboid", center: [50, 50, 2], size: [6, 3, 2] } } });
  await expect(page.getByTestId("watch")).toHaveCount(0);
  await run(page, "agents.watch", { on: true });
  await expect(page.getByTestId("watch")).toHaveCount(1);
  // A clean frame draws, and a picture can be taken while effects play.
  await call(page, "run", { id: "draw.add", args: { shape: { kind: "cuboid", center: [40, 40, 2], size: [6, 3, 2] } } });
  const ok = await page.evaluate(() => {
    const a = (window as unknown as { __alidian: { frame_clean(t: number): void } }).__alidian;
    a.frame_clean(performance.now());
    return document.querySelector<HTMLCanvasElement>('[data-testid="stage"]')!.toDataURL("image/png").length > 1000;
  });
  expect(ok).toBe(true);
});
