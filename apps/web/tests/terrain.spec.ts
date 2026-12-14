import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import { coverage, hillsFromAbove, run, topic } from "./helpers";

interface Analysis {
  results: Array<{ id: number; message: string; failed: boolean; grids: Array<{ name: string; held: boolean }> }>;
  shown: [number, number] | null;
}

test("a dtm is shown in the view and saved as a grid", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  await run(page, "analysis.run", { job: { kind: "classify" } });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(1);
  await run(page, "analysis.dtm", { cell: 1 });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(2);
  const dtm = (await topic<Analysis>(page, "analysis")).results[1];
  expect(dtm.failed, dtm.message).toBe(false);
  expect(dtm.message).toMatch(/^DTM of \d+ × \d+ cells of 1 m/);
  expect(dtm.grids[0]).toMatchObject({ name: "DTM", held: true });

  // With every point clipped away, the surface alone shows when it is shown from its card.
  await run(page, "clip.height", { min: 1000, max: 1001 });
  const before = await coverage(page);
  await run(page, "layout.show_results");
  await page.getByRole("button", { name: "Show DTM in the view" }).click();
  expect((await topic<Analysis>(page, "analysis")).shown).toEqual([dtm.id, 0]);
  await expect.poll(async () => coverage(page), { timeout: 10_000 }).toBeGreaterThan(before + 0.2);
  await page.getByRole("button", { name: "Hide DTM in the view" }).click();
  await expect.poll(async () => coverage(page), { timeout: 10_000 }).toBeLessThan(before + 0.01);

  // Saved as an ESRI ASCII grid.
  const saved = page.waitForEvent("download");
  await page.getByRole("button", { name: "Save grid" }).click();
  const text = await readFile((await (await saved).path())!, "utf8");
  expect(text.split("\n")[0]).toMatch(/^ncols \d+/);
  expect(text).toContain("NODATA_value -9999");
  expect(errors).toEqual([]);
});

test("a classified cloud becomes a dtm with contours, from the Survey panel", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  await run(page, "layout.show_survey");
  await page.getByRole("button", { name: "Classify the cloud's points" }).click();
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(1);
  await page.getByRole("radio", { name: "Terrain" }).click();
  await page.getByRole("button", { name: "Make a DTM of hills.las from its ground points" }).click();
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(2);
  expect((await topic<Analysis>(page, "analysis")).results[1].message).toMatch(/^DTM of/);
  await page.getByRole("button", { name: "Make contour lines from the chosen grid" }).click();
  const drawn = async () => (await topic<{ objects: Array<{ label?: string }> }>(page, "draw")).objects;
  await expect.poll(async () => (await drawn()).filter((o) => o.label === "contour" || o.label === "contour_major").length, { timeout: 10_000 }).toBeGreaterThan(5);
  // The lines are one step to take back.
  await run(page, "edit.undo");
  await expect.poll(async () => (await drawn()).length).toBe(0);
  expect(errors).toEqual([]);
});
