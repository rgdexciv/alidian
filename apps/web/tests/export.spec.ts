import { readFile } from "node:fs/promises";
import { expect, test, type Download, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, stats, topic } from "./helpers";

type Datum = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __datum: Datum }).__datum.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

const POINTS = 20_000;

async function open(page: Page) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(POINTS) });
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
}

async function bytes(download: Download): Promise<Buffer> {
  return readFile((await download.path())!);
}

/** Open the export dialog, pick a format and export. */
async function exportAs(page: Page, label: string): Promise<Download> {
  await page.getByRole("button", { name: "Export points, a picture or measurements" }).click();
  const dialog = page.getByTestId("export-dialog");
  await dialog.getByRole("radio", { name: label }).click();
  const [download] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Export points" }).click()]);
  return download;
}

test("every point comes out as LAS, and reads back in", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await open(page);
  const download = await exportAs(page, "LAS");
  expect(download.suggestedFilename()).toBe("hills-export.las");
  const file = await bytes(download);
  expect(file.subarray(0, 4).toString("latin1")).toBe("LASF");
  expect(file.length).toBe(375 + POINTS * 36);
  expect(Number(file.readBigUInt64LE(247))).toBe(POINTS);
  await expect(page.getByTestId("job").filter({ hasText: "hills.las as LAS" })).toHaveAttribute("data-state", "ready");

  // The exported file is a point cloud Datum itself can open.
  await page.getByTestId("file-input").setInputFiles({ name: "again.las", mimeType: "application/octet-stream", buffer: file });
  await expect.poll(async () => (await stats(page)).total, { timeout: 60_000 }).toBe(POINTS * 2);
  expect(errors).toEqual([]);
});

test("clips that are on decide what is written", async ({ page }) => {
  await open(page);
  await run(page, "clip.box");
  const boxed = await bytes(await exportAs(page, "LAS"));
  const written = Number(boxed.readBigUInt64LE(247));
  expect(written).toBeGreaterThan(POINTS * 0.1);
  expect(written).toBeLessThan(POINTS * 0.5);
  expect(boxed.length).toBe(375 + written * 36);

  const id = (await topic<{ items: Array<{ id: number }> }>(page, "clip")).items[0].id;
  await run(page, "clip.toggle", { id });
  const whole = await bytes(await exportAs(page, "LAS"));
  expect(Number(whole.readBigUInt64LE(247))).toBe(POINTS);
});

test("the other formats start the way their readers expect", async ({ page }) => {
  await open(page);
  const ply = await bytes(await exportAs(page, "PLY"));
  expect(ply.subarray(0, 60).toString("latin1")).toContain("ply\nformat binary_little_endian 1.0");
  expect(ply.toString("latin1", 0, 400)).toContain(`element vertex ${POINTS}`);
  const pcd = await bytes(await exportAs(page, "PCD"));
  expect(pcd.toString("latin1", 0, 300)).toContain(`POINTS ${POINTS}`);
  const text = (await bytes(await exportAs(page, "Text"))).toString("utf8");
  expect(text.split("\n")[0]).toBe("x y z intensity r g b class");
  expect(text.trimEnd().split("\n")).toHaveLength(POINTS + 1);
});

test("the view saves as a picture and the measurements as a table", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Export points, a picture or measurements" }).click();
  const dialog = page.getByTestId("export-dialog");
  await expect(dialog.getByRole("button", { name: "Measurements as CSV" })).toBeDisabled();

  const [small] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Picture", exact: true }).click()]);
  const png = await bytes(small);
  expect(png.subarray(1, 4).toString("latin1")).toBe("PNG");
  const [large] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Picture, double size" }).click()]);
  const big = await bytes(large);
  // Width and height sit at fixed places in a PNG's first chunk.
  expect(big.readUInt32BE(16)).toBe(png.readUInt32BE(16) * 2);
  expect(big.readUInt32BE(20)).toBe(png.readUInt32BE(20) * 2);
  // The view is back at its own size afterwards.
  const box = (await page.getByTestId("stage").boundingBox())!;
  expect(await page.getByTestId("stage").evaluate((c: HTMLCanvasElement) => c.width)).toBe(Math.round(box.width));

  // Measure something, then save the table.
  await page.keyboard.press("Escape");
  await run(page, "view.top");
  await page.keyboard.press("d");
  await page.mouse.click(box.x + box.width / 2 - 80, box.y + box.height / 2);
  await page.mouse.click(box.x + box.width / 2 + 80, box.y + box.height / 2);
  const [table] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Measurements as CSV" }).click()]);
  const csv = (await bytes(table)).toString("utf8");
  expect(csv.split("\n")[0]).toBe("name,kind,value,amount,points");
  expect(csv).toContain("Distance 1,distance,Length,");
});
