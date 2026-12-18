import { expect, test, type Page } from "@playwright/test";
import { hillsFromAbove, run, topic } from "./helpers";

interface Analysis {
  results: Array<{ id: number; title: string; message: string; failed: boolean; charts: Array<{ line: number[][]; dots: number[][] }> }>;
}

type Alidian = { project_json(): string; project_restore(text: string): boolean };

/** A classified cloud with its DTM, and a line drawn across it. */
async function dtmWithLine(page: Page): Promise<number> {
  await hillsFromAbove(page);
  await run(page, "analysis.run", { job: { kind: "classify" } });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(1);
  await run(page, "analysis.dtm", { cell: 1 });
  await expect.poll(async () => (await topic<Analysis>(page, "analysis")).results.length, { timeout: 90_000 }).toBe(2);
  const dtm = (await topic<Analysis>(page, "analysis")).results[1].id;
  const project = JSON.parse(await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.project_json()));
  project.objects = [
    { id: "road", name: "Road", shape: { kind: "polyline", points: [[10, 50, 0], [90, 50, 0]] } },
    { id: "pad", name: "Pad", shape: { kind: "polygon", points: [[20, 20, 0], [40, 20, 0], [40, 40, 0], [20, 40, 0]] } },
  ];
  await page.evaluate((text) => (window as unknown as { __alidian: Alidian }).__alidian.project_restore(text), JSON.stringify(project));
  await run(page, "draw.select", { id: "road" });
  return dtm;
}

test("a profile along a drawn line shows its chart with the cloud's points", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const dtm = await dtmWithLine(page);
  await run(page, "analysis.profile", { result: dtm, width: 2 });
  const profile = async () => (await topic<Analysis>(page, "analysis")).results.find((r) => r.title === "Profile");
  await expect.poll(async () => (await profile())?.charts[0].dots.length ?? 0, { timeout: 60_000 }).toBeGreaterThan(100);
  expect((await profile())!.charts[0].line.length).toBeGreaterThan(100);
  expect((await profile())!.message).toMatch(/^Profile along Road: 80\.00 m/);
  await run(page, "layout.show_results");
  await expect(page.getByTestId("plot").first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("a dtm gives a profile, a volume and streams, from the Survey panel", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await dtmWithLine(page);
  await run(page, "draw.select", { id: "pad", add: true });
  await run(page, "layout.show_survey");
  await page.getByRole("radio", { name: "Engineering" }).click();
  const titles = async () => (await topic<Analysis>(page, "analysis")).results.map((r) => r.title);
  await page.getByRole("button", { name: "Make a profile along Road" }).click();
  await expect.poll(titles, { timeout: 30_000 }).toContain("Profile");
  await page.getByRole("button", { name: "Measure the volume within 1 polygon(s) against the level" }).click();
  await expect.poll(titles).toContain("Volume");
  const volume = (await topic<Analysis>(page, "analysis")).results.find((r) => r.title === "Volume")!;
  expect(volume.message).toMatch(/^Volume over 1 polygon against the level 0 m: cut \d/);
  await page.getByRole("button", { name: "Trace where water flows and gathers" }).click();
  await expect.poll(titles).toContain("Drainage");
  expect(errors).toEqual([]);
});
