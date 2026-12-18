import { readFile } from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, run, stats, topic } from "./helpers";

/** A site near NAMRIA's MMA-56 in Cavite, in PRS92 / PTM zone 3. */
const SITE: [number, number, number] = [501_600, 1_589_600, 60];
const POINTS = 20_000;

/** PTM zone 3 as a LAS file's WKT record says it, with no heights. */
const PTM3_WKT = 'PROJCS["PRS92 / Philippines zone 3",GEOGCS["PRS92",AUTHORITY["EPSG","4683"]],PROJECTION["Transverse_Mercator"],PARAMETER["central_meridian",121],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AUTHORITY["EPSG","3123"]]';

async function openSite(page: Page, wkt?: string, project?: { horizontal: number; vertical: number }) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  if (project) await run(page, "crs.set", project);
  await page.getByTestId("file-input").setInputFiles({ name: "site.las", mimeType: "application/octet-stream", buffer: lasHills(POINTS, SITE, 0, wkt) });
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

const said = async (page: Page) => (await topic<{ message: string }>(page, "status")).message;

/** The smallest easting and northing of the open cloud, from a LAS export's header. */
async function exportedMin(page: Page): Promise<[number, number]> {
  const dialog = page.getByTestId("files-panel");
  await run(page, "layout.show_files");
  await dialog.getByRole("radio", { name: "LAS" }).click();
  const [download] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Export points" }).click()]);
  const file = await readFile((await download.path())!);
  return [file.readDoubleLE(187), file.readDoubleLE(203)];
}

test("the Survey panel says the project's system, converts the cloud, and a LAS export says the new one", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await openSite(page);
  await run(page, "layout.show_survey");
  // Say the coordinates are PTM zone 3 with EGM2008 heights: nothing moves.
  await page.getByRole("combobox", { name: "System" }).selectOption("PRS92 / Philippines zone 3 (EPSG:3123)");
  await page.getByRole("combobox", { name: "Heights" }).selectOption("EGM2008 heights (EPSG:3855)");
  await page.getByRole("button", { name: /^Say the coordinates are in PRS92 \/ Philippines zone 3/ }).click();
  await expect.poll(() => said(page)).toContain("nothing was moved");
  await expect(page.getByText("The project is in PRS92 / Philippines zone 3 (EPSG:3123), EGM2008 heights (EPSG:3855).")).toBeVisible();
  // Convert to UTM 51N: the cloud is converted in its worker.
  await page.getByRole("combobox", { name: "System" }).selectOption("WGS 84 / UTM zone 51N (EPSG:32651)");
  await page.getByRole("button", { name: /^Convert the clouds, the drawing/ }).click();
  await expect.poll(() => said(page), { timeout: 60_000 }).toContain("site.las is converted to WGS 84 / UTM zone 51N");
  await expect.poll(async () => (await stats(page)).total, { timeout: 30_000 }).toBe(POINTS);
  // A typed point, in the project's system now.
  await page.getByLabel("Convert a point").fill("PRS92: 14 22 28.61221, 121 00 55.86565, 15.386");
  await page.getByLabel("Convert a point").press("Enter");
  await expect.poll(() => said(page)).toContain("in WGS 84 / UTM zone 51N");

  // The LAS says UTM 51N with EGM2008 heights, and its points are there.
  const dialog = page.getByTestId("files-panel");
  await run(page, "layout.show_files");
  await dialog.getByRole("radio", { name: "LAS" }).click();
  const [download] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Export points" }).click()]);
  const file = await readFile((await download.path())!);
  expect(file[6] & 0x10).toBe(0x10);
  expect(file.toString("latin1")).toContain('COMPD_CS["WGS 84 / UTM zone 51N + EGM2008 height"');
  const minX = file.readDoubleLE(187);
  const minY = file.readDoubleLE(203);
  // PTM zone 3 at 501,600 E lies about 217 km west of UTM 51N's meridian.
  expect(minX).toBeGreaterThan(284_000);
  expect(minX).toBeLessThan(286_500);
  expect(minY).toBeGreaterThan(1_589_000);
  expect(minY).toBeLessThan(1_590_500);
  expect(errors).toEqual([]);
});

test("a LAS that says it is in PTM zone 3, opened into a UTM 51N project, is converted only when asked", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await openSite(page, PTM3_WKT, { horizontal: 32651, vertical: 3855 });
  await expect.poll(() => said(page)).toContain("site.las says it is in PRS92 / Philippines zone 3 (EPSG:3123), heights not stated, but the project is in WGS 84 / UTM zone 51N");
  // Nothing moved: the cloud is where its file holds it.
  const [before] = await exportedMin(page);
  expect(Math.abs(before - SITE[0])).toBeLessThan(1);
  // The file is right: convert it from the Survey panel.
  await run(page, "layout.show_survey");
  await expect(page.getByText("site.las says it is in PRS92 / Philippines zone 3 (EPSG:3123), heights not stated.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: /^The file is right: convert site\.las from PRS92 \/ Philippines zone 3/ }).click();
  await expect.poll(() => said(page), { timeout: 60_000 }).toContain("site.las is converted to WGS 84 / UTM zone 51N");
  await expect.poll(async () => (await stats(page)).total, { timeout: 30_000 }).toBe(POINTS);
  const [minX, minY] = await exportedMin(page);
  expect(minX).toBeGreaterThan(284_000);
  expect(minX).toBeLessThan(286_500);
  expect(minY).toBeGreaterThan(1_589_000);
  expect(minY).toBeLessThan(1_590_500);
  expect(errors).toEqual([]);
});
