import { expect, test, type Page } from "@playwright/test";
import { lasHills, lasPoints } from "./files";
import { ready, stats, topic } from "./helpers";

// Project tabs in the page: each tab is a whole project, switching loses
// nothing, unsaved work is marked and asked about, tabs come back after a
// reload, a file is not read twice, and an agent works in its own tab.

type Alidian = {
  run(id: string, args: string): string;
  agent_call(tool: string, args: string, agent: string): string;
  agent_connected(names: string[]): void;
};
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

interface Tabs {
  tabs: Array<{ id: number; name: string; front: boolean; dirty: boolean; clouds: number; wanted: string[]; agent: { name: string } | null }>;
  confirm: { id: number } | null;
}
const tabs = (page: Page) => topic<Tabs>(page, "tabs");
const objects = async (page: Page) => (await topic<{ objects: unknown[] }>(page, "draw")).objects.length;
const clouds = async (page: Page) => (await topic<{ scenes: Array<{ name: string }> }>(page, "scene")).scenes.map((s) => s.name);

async function open(page: Page, name: string, buffer: Buffer) {
  await page.getByTestId("file-input").setInputFiles({ name, mimeType: "application/octet-stream", buffer });
}

async function line(page: Page, x: number) {
  await run(page, "draw.add", { shape: { kind: "polyline", points: [[x, 1, 0], [x + 5, 1, 0]] } });
}

test("each tab is a whole project, and switching loses nothing", async ({ page }) => {
  await ready(page);
  const strip = page.getByTestId("project-tab");
  await expect(strip).toHaveCount(1);
  await expect(strip.first()).toContainText("Project 1");
  await open(page, "hills.las", lasHills(20_000));
  await expect.poll(async () => (await stats(page)).loaded).toBeGreaterThan(15_000);
  await expect(strip.first()).toContainText("hills");
  await line(page, 10);
  expect(await objects(page)).toBe(1);

  await page.getByTestId("tab-new").click();
  await expect(strip).toHaveCount(2);
  await expect(strip.nth(1)).toHaveAttribute("aria-selected", "true");
  expect(await objects(page)).toBe(0);
  expect(await clouds(page)).toEqual([]);
  await open(page, "points.las", lasPoints([[0, 0, 0], [5, 0, 0], [5, 5, 1], [0, 5, 2]], [2, 2, 2, 2]));
  await expect(strip.nth(1)).toContainText("points");

  await strip.first().click();
  await expect(strip.first()).toHaveAttribute("aria-selected", "true");
  expect(await objects(page)).toBe(1);
  expect(await clouds(page)).toEqual(["hills.las"]);
  await expect.poll(async () => (await stats(page)).loaded).toBeGreaterThan(15_000);

  // Rename by double-click; the + is refused past six.
  await strip.nth(1).dblclick();
  const field = page.getByLabel("Project name");
  await field.fill("North bank");
  await field.press("Enter");
  await expect(strip.nth(1)).toContainText("North bank");
  for (let i = 0; i < 4; i++) await page.getByTestId("tab-new").click();
  await expect(strip).toHaveCount(6);
  await expect(page.getByTestId("tab-new")).toBeDisabled();
});

test("unsaved work is marked, and closing it asks first", async ({ page }) => {
  await ready(page);
  await line(page, 1);
  const tab = page.getByTestId("project-tab").first();
  await expect(tab.getByTestId("tab-dirty")).toBeAttached();
  await tab.hover();
  await tab.getByTestId("tab-close").click();
  const question = page.getByTestId("close-question");
  await expect(question).toBeVisible();
  await question.getByRole("button", { name: "Keep it open" }).click();
  await expect(question).toBeHidden();
  expect(await objects(page)).toBe(1);
  await tab.hover();
  await tab.getByTestId("tab-close").click();
  await page.getByTestId("close-discard").click();
  await expect(question).toBeHidden();
  // The last project closes into an empty one.
  await expect(page.getByTestId("project-tab")).toHaveCount(1);
  expect(await objects(page)).toBe(0);
  expect((await tabs(page)).tabs[0].dirty).toBe(false);
});

test("tabs come back after a reload, asking for the clouds they had", async ({ page }) => {
  await ready(page);
  await open(page, "hills.las", lasHills(5_000));
  await expect.poll(async () => (await clouds(page)).length).toBe(1);
  await line(page, 1);
  await page.getByTestId("tab-new").click();
  await run(page, "project.rename", { name: "North bank" });
  await line(page, 2);
  await line(page, 3);
  // Kept once they stop changing.
  await page.waitForTimeout(2000);
  await ready(page, true);
  const strip = page.getByTestId("project-tab");
  await expect(strip).toHaveCount(2);
  await expect(strip.first()).toContainText("hills");
  await expect(strip.nth(1)).toContainText("North bank");
  await expect(strip.nth(1)).toHaveAttribute("aria-selected", "true");
  expect(await objects(page)).toBe(2);
  await strip.first().click();
  expect(await objects(page)).toBe(1);
  await expect(page.getByTestId("tab-wanted")).toContainText("hills.las");
  await open(page, "hills.las", lasHills(5_000));
  await expect(page.getByTestId("tab-wanted")).toBeHidden();
});

test("a file open already is not read again, and every cloud can be closed", async ({ page }) => {
  await ready(page);
  await open(page, "hills.las", lasHills(5_000));
  await expect.poll(async () => (await clouds(page)).length).toBe(1);
  await open(page, "hills.las", lasHills(5_000));
  await expect(page.getByTestId("message")).toContainText("open here already");
  expect(await clouds(page)).toEqual(["hills.las"]);
  // Its card dismissed, the cloud still has a Close button.
  const files = page.getByTestId("files-panel");
  await files.getByRole("button", { name: "Dismiss hills.las" }).click();
  await files.getByRole("button", { name: "Close hills.las" }).click();
  await expect.poll(async () => (await clouds(page)).length).toBe(0);
});

test("an agent works in its own tab while the user works in another", async ({ page }) => {
  await ready(page);
  await run(page, "agents.allow", { on: true });
  await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.agent_connected(["claude-code"]));
  const call = (tool: string, args: unknown) => page.evaluate(([t, a]) => JSON.parse((window as unknown as { __alidian: Alidian }).__alidian.agent_call(t, a, "claude-code")), [tool, JSON.stringify(args)]);
  expect((await call("state", {})).value.project.id).toBe(1);
  await page.getByTestId("tab-new").click();
  const made = await call("run", { id: "draw.add", args: { shape: { kind: "polyline", points: [[0, 0, 0], [5, 0, 0]] } } });
  expect(made.ok).toBe(true);
  expect(await objects(page)).toBe(0);
  const strip = page.getByTestId("project-tab");
  await expect(strip.first().getByTestId("tab-agent")).toBeVisible();
  await strip.first().click();
  expect(await objects(page)).toBe(1);
});

test("the labels of another project are taken up from the Labels panel", async ({ page }) => {
  await ready(page);
  await run(page, "label.class_add", { geometry: "box" });
  const labels = async () => (await topic<{ classes: Array<{ id: string }> }>(page, "labels")).classes.length;
  const mine = await labels();
  await page.getByTestId("tab-new").click();
  expect(await labels()).toBe(mine - 1);
  await run(page, "agents.allow", { on: true });
  await run(page, "layout.show_labels");
  const panel = page.getByTestId("labels-panel");
  await panel.getByRole("button", { name: /Add the labels of Project 1/ }).click();
  await expect.poll(labels).toBe(mine);
  await expect(page.getByTestId("message")).toContainText("Added 1 label");
});

test("drawn objects are copied to a project of the same place, not to another place", async ({ page }) => {
  await ready(page);
  await open(page, "june.las", lasHills(5_000));
  await expect.poll(async () => (await clouds(page)).length).toBe(1);
  await line(page, 10);
  await line(page, 20);
  await page.getByTestId("tab-new").click();
  await open(page, "july.las", lasHills(5_000, [3, 0, 0]));
  await expect.poll(async () => (await clouds(page)).length).toBe(1);
  await page.getByTestId("tab-new").click();
  await open(page, "elsewhere.las", lasHills(5_000, [400_000, 0, 0]));
  await expect.poll(async () => (await clouds(page)).length).toBe(1);
  await page.getByTestId("project-tab").first().click();
  await run(page, "layout.show_draw");
  const panel = page.getByTestId("draw-panel");
  await panel.getByRole("button", { name: "Copy every drawn object to july" }).click();
  await expect(page.getByTestId("message")).toContainText("Copied 2 objects");
  await panel.getByRole("button", { name: "Copy every drawn object to elsewhere" }).click();
  await expect(page.getByTestId("message")).toContainText("not the same place");
  await page.getByTestId("project-tab").nth(1).click();
  expect(await objects(page)).toBe(2);
  await page.getByTestId("project-tab").nth(2).click();
  expect(await objects(page)).toBe(0);
});
