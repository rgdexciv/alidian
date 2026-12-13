import { expect, test } from "@playwright/test";
import { hillsFromAbove, run, topic } from "./helpers";

interface Analysis {
  running: Array<{ job: number }>;
  results: Array<{ message: string; failed: boolean; tables: Array<{ rows: string[][] }> }>;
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
