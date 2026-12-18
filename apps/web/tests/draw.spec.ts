import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { lasHills } from "./files";
import { keptProject, ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

interface Drawn {
  tool: string | null;
  hint: string | null;
  draft: number;
  objects: Array<{ id: string; kind: string; name: string; corners: number; area: number; points: number[][] }>;
  selected: string[];
  can_undo: boolean;
  can_redo: boolean;
  steps: Array<{ name: string; undone: boolean }>;
}

/** The hills seen from straight above: a square of points in the middle of the view. */
async function hillsFromAbove(page: Page, keepStorage = false) {
  await ready(page, keepStorage);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(120_000) });
  await expect
    .poll(
      async () => {
        const a = await stats(page);
        await page.waitForTimeout(200);
        const b = await stats(page);
        return a.total > 0 && a.points > 0 && a.points === b.points && a.loaded === b.loaded;
      },
      { timeout: 60_000 },
    )
    .toBe(true);
  await run(page, "view.top");
  await page.waitForTimeout(300);
  const box = (await page.getByTestId("stage").boundingBox())!;
  return { cx: box.x + box.width / 2, cy: box.y + box.height / 2 };
}

test("a polygon drawn with clicks appears, undoes and redoes", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);

  await page.keyboard.press("o");
  await expect(page.getByTestId("draw-hint")).toHaveText("Click the first corner.");
  await page.mouse.click(cx - 100, cy - 80);
  await page.mouse.click(cx + 100, cy - 80);
  await page.mouse.click(cx + 60, cy + 90);
  await expect(page.getByTestId("draw-hint")).toContainText("first corner closes it");
  // A click on the first corner closes the polygon.
  await page.mouse.click(cx - 100, cy - 80);

  const drawn = await topic<Drawn>(page, "draw");
  expect(drawn.objects).toHaveLength(1);
  expect(drawn.objects[0]).toMatchObject({ kind: "polygon", corners: 3, name: "Polygon 1" });
  expect(drawn.objects[0].area).toBeGreaterThan(10);
  const panel = page.getByTestId("draw-panel");
  await expect(panel.getByRole("button", { name: "Select Polygon 1" })).toBeVisible();

  await page.keyboard.press("Control+z");
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects.length).toBe(0);
  await page.keyboard.press("Control+Shift+Z");
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects.length).toBe(1);

  await page.getByTestId("tab-history").click();
  const history = page.getByTestId("history-panel");
  await expect(history.getByRole("button", { name: "Go back to just after “Draw polygon”" })).toBeVisible();
  await history.getByRole("button", { name: /^Undo / }).click();
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects.length).toBe(0);
  expect(errors).toEqual([]);
});

test("a corner dragged with the edit tool moves, in one step", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("l");
  await page.mouse.click(cx - 120, cy);
  await page.mouse.click(cx + 120, cy);
  await page.keyboard.press("Enter");
  const before = (await topic<Drawn>(page, "draw")).objects[0];
  expect(before.corners).toBe(2);

  await page.keyboard.press("v");
  await expect(page.getByTestId("draw-hint")).toContainText("Drag a corner");
  // Seen from the top; a drag that turned the view would leave that preset.
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBe("top");
  await page.mouse.move(cx + 120, cy);
  await page.mouse.down();
  await page.mouse.move(cx + 120, cy + 40, { steps: 5 });
  await page.mouse.move(cx + 120, cy + 90, { steps: 5 });
  await page.mouse.up();

  const after = await topic<Drawn>(page, "draw");
  expect(after.steps.map((s) => s.name)).toEqual(["Draw line", "Move corners"]);
  expect(after.objects[0].points[0]).toEqual(before.points[0]);
  expect(Math.abs(after.objects[0].points[1][1] - before.points[1][1])).toBeGreaterThan(1);
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBe("top");
  expect(errors).toEqual([]);
});

test("the height along a selected line is a chart that reads out on hover and by keys", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("l");
  for (const dx of [-140, 0, 140]) await page.mouse.click(cx + dx, cy + (dx === 0 ? 60 : 0));
  await page.keyboard.press("Enter");

  const plot = page.getByTestId("draw-panel").getByTestId("plot");
  await expect(plot).toBeVisible();
  await expect(plot.locator("figcaption")).toHaveText("Height along Line 1");
  await expect(plot.locator("circle")).toHaveCount(3);
  await plot.locator("svg").scrollIntoViewIfNeeded();
  const box = (await plot.locator("svg").boundingBox())!;
  await page.mouse.move(box.x + box.width - 14, box.y + box.height / 2);
  await expect(plot.getByTestId("plot-reading")).toContainText("along, height");
  await page.mouse.move(box.x - 40, box.y - 40);
  await expect(plot.getByTestId("plot-reading")).toHaveText("");
  await plot.locator("svg").focus();
  await page.keyboard.press("End");
  const drawn = await topic<Drawn>(page, "draw");
  const last = drawn.objects[0].points[2][2];
  // The reading gives as many decimals as the chart's range needs: compared by value.
  await expect
    .poll(async () => Math.abs(Number(/height (-?[\d.]+)/.exec((await plot.getByTestId("plot-reading").textContent()) ?? "")?.[1] ?? NaN) - last))
    .toBeLessThan(0.006);
  await page.getByTestId("draw-panel").screenshot({ path: test.info().outputPath("draw-panel.png") });
  expect(errors).toEqual([]);
});

test("drawn lines come back after a reload, export as GeoJSON, and a saved project opens again", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("l");
  await page.mouse.click(cx - 120, cy);
  await page.mouse.click(cx + 120, cy + 40);
  await page.keyboard.press("Enter");
  const drawn = (await topic<Drawn>(page, "draw")).objects[0];
  await expect.poll(() => keptProject(page)).toContain(drawn.id);

  // The page keeps drawings, not clouds: the cloud is opened again.
  ({ cx, cy } = await hillsFromAbove(page, true));
  const back = await topic<Drawn>(page, "draw");
  expect(back.objects.map((o) => o.id)).toEqual([drawn.id]);
  expect(back.objects[0].points).toEqual(drawn.points);
  expect(back.steps).toEqual([]);

  await page.getByTestId("tab-files").click();
  const files = page.getByTestId("files-panel");
  let download = page.waitForEvent("download");
  await files.getByRole("button", { name: "Save as GeoJSON" }).click();
  const geojson = await download;
  expect(geojson.suggestedFilename()).toBe("alidian-drawing.geojson");
  const geo = JSON.parse(await readFile((await geojson.path())!, "utf8"));
  expect(geo.type).toBe("FeatureCollection");
  expect(geo.features[0].geometry.type).toBe("LineString");
  expect(geo.features[0].properties.name).toBe("Line 1");
  expect(geo.features[0].geometry.coordinates[1][0]).toBeCloseTo(drawn.points[1][0], 3);

  download = page.waitForEvent("download");
  await files.getByRole("button", { name: "Save project" }).click();
  const project = await download;
  // Saved under the tab's name, its cloud's.
  expect(project.suggestedFilename()).toBe("hills.alidian");
  await run(page, "draw.select", { id: drawn.id });
  await run(page, "draw.delete");
  expect((await topic<Drawn>(page, "draw")).objects).toHaveLength(0);
  await page.getByTestId("project-input").setInputFiles({ name: "hills.alidian", mimeType: "application/json", buffer: await readFile((await project.path())!) });
  // Its tab changed since it was saved: the saved project opens beside it, in a tab of its own, and the work is kept.
  await expect(page.getByTestId("project-tab")).toHaveCount(2);
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects.map((o) => o.id)).toEqual([drawn.id]);
  expect((await topic<Drawn>(page, "draw")).steps).toEqual([]);
  await page.getByTestId("project-tab").first().click();
  expect((await topic<Drawn>(page, "draw")).objects).toHaveLength(0);
  expect(errors).toEqual([]);
});

test("a project bigger than local storage is kept and comes back after a reload", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("l");
  await page.mouse.click(cx - 120, cy);
  await page.mouse.click(cx + 120, cy + 40);
  await page.keyboard.press("Enter");
  await page.getByTestId("tab-files").click();
  const files = page.getByTestId("files-panel");
  const [download] = await Promise.all([page.waitForEvent("download"), files.getByRole("button", { name: "Save project" }).click()]);
  // The saved project with a scan of 1.2 million points painted every other point: about 7 MB.
  const project = JSON.parse(await readFile((await download.path())!, "utf8"));
  const runs = Array.from({ length: 1_200_000 }, (_, i) => [1, i % 2]);
  project.painted = { codes: ["ground"], scans: { "survey.las|1200000": { total: 1_200_000, runs } } };
  const text = JSON.stringify(project);
  expect(text.length).toBeGreaterThan(6_000_000);
  await page.getByTestId("project-input").setInputFiles({ name: "big.alidian", mimeType: "application/json", buffer: Buffer.from(text) });
  await expect.poll(async () => (await keptProject(page)).length, { timeout: 30_000 }).toBeGreaterThan(6_000_000);

  // A reload takes the kept project up again, and keeps it again whole.
  await hillsFromAbove(page, true);
  await expect.poll(async () => (await topic<Drawn>(page, "draw")).objects.length, { timeout: 30_000 }).toBe(1);
  await page.waitForTimeout(1500);
  expect((await keptProject(page)).length).toBeGreaterThan(6_000_000);
  expect((await topic<{ message: string }>(page, "status")).message).not.toContain("could not be kept");
  expect(errors).toEqual([]);
});
