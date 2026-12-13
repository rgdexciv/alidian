import { expect, test } from "@playwright/test";
import { lasHills } from "./files";
import { hillsFromAbove, run, stats, topic } from "./helpers";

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
