import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, stats } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

test("a file over the size limit is indexed in parts, keeps every point, and opens at once the next time", async ({ page }) => {
  await ready(page);
  await run(page, "view.motion", { on: false });
  // Lowered from 20 million so a small file takes the large path.
  await run(page, "import.large_above", { points: 10_000 });
  const folder = mkdtempSync(join(tmpdir(), "alidian-large-"));
  const path = join(folder, "site.las");
  writeFileSync(path, lasHills(60_000));

  await page.getByTestId("file-input").setInputFiles(path);
  // The card of the file itself, not of its export ("site.las as LAS").
  const job = page.getByTestId("job").filter({ has: page.getByText("site.las", { exact: true }) });
  await expect(job).toHaveAttribute("data-state", "ready", { timeout: 90_000 });
  await expect(job).toContainText("60,000 points, LAS, indexed in parts");
  await expect.poll(async () => (await stats(page)).points, { timeout: 60_000 }).toBeGreaterThan(5_000);

  // Every point comes back out.
  const files = page.getByTestId("files-panel");
  const [download] = await Promise.all([page.waitForEvent("download"), files.getByRole("button", { name: "Export points" }).click()]);
  const las = readFileSync((await download.path())!);
  expect(Number(las.readBigUInt64LE(247))).toBe(60_000);

  // Closing the file takes its points away and lets its reader go.
  await job.getByRole("button", { name: "Close site.las", exact: true }).click();
  await expect.poll(async () => (await stats(page)).total).toBe(0);
  await expect(job).toHaveCount(0);

  // The same file again: its index is kept, so nothing is sorted twice.
  await page.getByTestId("file-input").setInputFiles(path);
  await expect(job).toContainText("opened at once", { timeout: 30_000 });
  await expect.poll(async () => (await stats(page)).total).toBe(60_000);

  // Kept indexes can be cleared from Settings once no open file uses them.
  await job.getByRole("button", { name: "Close site.las", exact: true }).click();
  await expect.poll(async () => (await stats(page)).total).toBe(0);
  await page.getByTestId("tab-settings").click();
  await page.getByTestId("settings-panel").getByRole("button", { name: "Clear kept indexes" }).click();
  await expect(page.getByTestId("message")).toContainText("Cleared 1 kept files.");
  const left = await page.evaluate(async () => {
    const names: string[] = [];
    const root = await navigator.storage.getDirectory();
    for await (const [name] of (root as unknown as { entries(): AsyncIterable<[string, unknown]> }).entries()) names.push(name);
    return names;
  });
  expect(left).toEqual([]);
});

test("a large cloud changed by an analysis still opens at once, with its new classes", async ({ page }) => {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await run(page, "import.large_above", { points: 10_000 });
  const folder = mkdtempSync(join(tmpdir(), "alidian-large-"));
  const path = join(folder, "kept.las");
  writeFileSync(path, lasHills(30_000));
  await page.getByTestId("file-input").setInputFiles(path);
  const job = page.getByTestId("job").filter({ has: page.getByText("kept.las", { exact: true }) });
  await expect(job).toHaveAttribute("data-state", "ready", { timeout: 90_000 });
  await run(page, "analysis.run", { job: { kind: "classify" } });
  const snapshot = async (topic: string) => JSON.parse(await page.evaluate((t) => (window as unknown as { __alidian: { snapshot(t: string): string } }).__alidian.snapshot(t), topic));
  await expect.poll(async () => (await snapshot("analysis")).results.length, { timeout: 90_000 }).toBe(1);
  expect((await snapshot("analysis")).results[0].message).toContain("kept in this browser");
  await job.getByRole("button", { name: "Close kept.las", exact: true }).click();
  await expect.poll(async () => (await stats(page)).total).toBe(0);
  await page.getByTestId("file-input").setInputFiles(path);
  await expect(job).toContainText("opened at once", { timeout: 30_000 });
  expect((await snapshot("scene")).scenes[0].attrs.class).toBe(true);
});

test("several files dropped at once are read a few at a time and all arrive", async ({ page }) => {
  await ready(page);
  await run(page, "view.motion", { on: false });
  const files = [1, 2, 3, 4].map((k) => ({ name: `part${k}.las`, mimeType: "application/octet-stream", buffer: lasHills(10_000, [k * 200, 0, 0]) }));
  await page.getByTestId("file-input").setInputFiles(files);
  await expect.poll(async () => (await stats(page)).total, { timeout: 90_000 }).toBe(40_000);
});
