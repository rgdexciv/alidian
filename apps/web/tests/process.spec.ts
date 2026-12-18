import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import { lasHills, pngImage } from "./files";
import { hillsFromAbove, keptProject, pixel, ready, run, stats, topic } from "./helpers";

interface Analysis {
  running: Array<{ job: number }>;
  results: Array<{ id: number; message: string; failed: boolean; tables: Array<{ rows: string[][] }>; transform: number[] | null; applied: boolean }>;
}

interface Scenes {
  scenes: Array<{ id: number; name: string; low: number[]; high: number[] }>;
}

test("an analysis runs in the cloud's worker and comes back as a result", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  await run(page, "analysis.run", { job: { kind: "summary" } });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 30_000 }).toBe(1);
  const result = (await topic<Analysis>(page, "analysis")).results[0];
  expect(result.failed).toBe(false);
  expect(result.message).toContain("120000 points");
  expect(result.tables[0].rows.length).toBeGreaterThan(0);
  expect((await topic<Analysis>(page, "analysis")).running).toHaveLength(0);
  // The result is kept by the page with the project, so a reload keeps it.
  await expect.poll(() => keptProject(page), { timeout: 10_000 }).toContain("Points by class");
  expect(errors).toEqual([]);
});

test("denoising runs in the worker and noise can be hidden", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  await run(page, "analysis.run", { job: { kind: "denoise" } });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 60_000 }).toBe(1);
  const result = (await topic<Analysis>(page, "analysis")).results[0];
  expect(result.failed).toBe(false);
  expect(result.message).toMatch(/noise/);
  await run(page, "view.hide_noise", { on: true });
  expect((await topic<{ hide_noise: boolean }>(page, "clip")).hide_noise).toBe(true);
  await run(page, "view.hide_noise", { on: false });
  expect(errors).toEqual([]);
});

test("classifying a cloud gives it ground and vegetation classes", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  await run(page, "analysis.run", { job: { kind: "classify" } });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(1);
  const result = (await topic<Analysis>(page, "analysis")).results[0];
  expect(result.failed).toBe(false);
  expect(result.message).toMatch(/^Classified: \d+ ground/);
  // A change to a cloud held in memory lasts while it is open; the message says so.
  expect(result.message).toContain("export it as LAS to keep them");
  // The class colours are there to show it.
  await run(page, "color.mode", { mode: "class" });
  expect(errors).toEqual([]);
});

test("one cloud is registered onto another and moved there", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  // The same hills scanned again, its points 0.6 m east, 0.4 m south and 0.3 m up.
  await page.getByTestId("file-input").setInputFiles({ name: "again.las", mimeType: "application/octet-stream", buffer: lasHills(60_000, [0.6, -0.4, 0.3]) });
  await expect.poll(async () => (await topic<Scenes>(page, "scene")).scenes.length, { timeout: 60_000 }).toBe(2);
  const [fixed, moving] = (await topic<Scenes>(page, "scene")).scenes;
  await run(page, "analysis.register", { moving: moving.id, fixed: fixed.id });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 120_000 }).toBe(1);
  const fit = (await topic<Analysis>(page, "analysis")).results[0];
  expect(fit.failed, fit.message).toBe(false);
  expect(fit.message).toContain("again.las onto hills.las");
  const shift = fit.transform!.slice(12, 15);
  for (const [found, want] of shift.map((v, k) => [v, [-0.6, 0.4, -0.3][k]])) expect(Math.abs(found - want)).toBeLessThan(0.03);
  await run(page, "analysis.apply", { result: fit.id });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 120_000 }).toBe(2);
  const moved = (await topic<Analysis>(page, "analysis")).results[1];
  expect(moved.failed, moved.message).toBe(false);
  expect(moved.message).toContain("stay where they were");
  expect((await topic<Analysis>(page, "analysis")).results[0].applied).toBe(true);
  // The moved cloud lies where the first was, and its parts are drawn again.
  const after = (await topic<Scenes>(page, "scene")).scenes.find((s) => s.id === moving.id)!;
  for (let k = 0; k < 3; k++) expect(Math.abs(after.low[k] - (moving.low[k] + shift[k]))).toBeLessThan(0.05);
  await expect.poll(async () => (await stats(page)).points, { timeout: 30_000 }).toBeGreaterThan(100_000);
  expect(errors).toEqual([]);
});

test("a cloud is coloured from an orthophoto and its world file, and put back", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  // 200 by 200 pixels of half a metre over the hills' 100 m square: red to the west, blue to the east.
  const image = pngImage(200, 200, (x) => (x < 100 ? [230, 20, 20, 255] : [20, 20, 230, 255]));
  const world = [0.5, 0, 0, -0.5, 0.25, 99.75].join(String.fromCharCode(10));
  await page.getByTestId("ortho-input").setInputFiles([
    { name: "ortho.png", mimeType: "image/png", buffer: image },
    { name: "ortho.pgw", mimeType: "text/plain", buffer: Buffer.from(world) },
  ]);
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 60_000 }).toBe(1);
  const result = (await topic<Analysis>(page, "analysis")).results[0];
  expect(result.failed, result.message).toBe(false);
  // Points exactly on the image's far edges (100.000 m) fall just outside it.
  const [, coloured, outside] = result.message.match(/^Coloured (\d+) points from ortho.png; (\d+) lay outside/)!.map(Number);
  expect(coloured + outside).toBe(120000);
  expect(outside).toBeLessThan(50);
  await run(page, "color.mode", { mode: "rgb" });
  // Well inside each half of the hills, whatever the view's shape.
  const west = async () => pixel(page, 0.38, 0.5);
  const east = async () => pixel(page, 0.62, 0.5);
  await expect.poll(async () => { const [r, , b] = await west(); return r > b + 60; }, { timeout: 30_000 }).toBe(true);
  await expect.poll(async () => { const [r, , b] = await east(); return b > r + 60; }, { timeout: 30_000 }).toBe(true);
  // Put back: the hills' own colours return.
  await run(page, "analysis.undo", { result: result.id });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 60_000 }).toBe(2);
  expect((await topic<Analysis>(page, "analysis")).results[1].message).toMatch(/^Put back the colours of \d{6} points/);
  await expect.poll(async () => { const [r, , b] = await east(); return r >= b; }, { timeout: 30_000 }).toBe(true);
  expect(errors).toEqual([]);
});

test("a noisy cloud is cleaned and classified from the Survey panel, and put back from Results", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "noisy.las", mimeType: "application/octet-stream", buffer: lasHills(60_000, [0, 0, 0], 400) });
  await expect.poll(async () => (await stats(page)).total, { timeout: 60_000 }).toBe(60_000);
  await run(page, "layout.show_survey");
  await page.getByRole("button", { name: "Mark the cloud's noise" }).click();
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 60_000 }).toBe(1);
  const cleaned = (await topic<Analysis>(page, "analysis")).results[0];
  expect(cleaned.failed, cleaned.message).toBe(false);
  // The 150 stray returns, 30 m up, are found.
  expect(Number(cleaned.message.match(/(\d+)/)![1])).toBeGreaterThanOrEqual(150);
  await page.getByRole("switch", { name: "Hide noise" }).click();
  expect((await topic<{ hide_noise: boolean }>(page, "clip")).hide_noise).toBe(true);
  await page.getByRole("button", { name: "Classify the cloud's points" }).click();
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(2);
  await run(page, "layout.show_results");
  await expect(page.getByTestId("result")).toHaveCount(2);
  await expect(page.getByTestId("result").first()).toContainText("Classified:");
  // Put back from its card.
  await page.getByRole("button", { name: "Put back what Classify changed" }).click();
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 60_000 }).toBe(3);
  expect((await topic<Analysis>(page, "analysis")).results[2].message).toMatch(/^Put back \d+ points/);
  await expect(page.getByRole("button", { name: "Put back what Classify changed" })).toHaveCount(0);
  // A result's table saves as CSV.
  await run(page, "layout.show_survey");
  await page.getByRole("button", { name: "Count the points in each class" }).click();
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 60_000 }).toBe(4);
  await run(page, "layout.show_results");
  const saved = page.waitForEvent("download");
  await page.getByTestId("result").first().getByRole("button", { name: "Save CSV" }).click();
  const csv = await readFile((await (await saved).path())!, "utf8");
  expect(csv).toContain("Class,Points,Share");
  // Control points come from a file, a line a point, and wait for their marks.
  await page.getByTestId("controls-input").setInputFiles({ name: "controls.csv", mimeType: "text/csv", buffer: Buffer.from("name,E,N,H\nCP1,512000.5,4649000.5,101.2\nCP2,512040.0,4649001.0,101.9\n") });
  await expect.poll(async () => (await topic<{ controls: Array<{ name: string; source: unknown }> }>(page, "analysis")).controls.map((c) => c.name)).toEqual(["CP1", "CP2"]);
  expect(errors).toEqual([]);
});
