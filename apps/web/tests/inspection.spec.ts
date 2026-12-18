import { expect, test } from "@playwright/test";
import { hillsFromAbove, pixel, run, topic } from "./helpers";

interface Analysis {
  results: Array<{ id: number; title: string; message: string; failed: boolean; charts: Array<{ title: string; line: number[][] }> }>;
}

type Alidian = { project_json(): string; project_restore(text: string): boolean };

test("a floor's deviation is shown in colour with its histogram", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  const project = JSON.parse(await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.project_json()));
  project.objects = [{ id: "pad", name: "Pad", shape: { kind: "polygon", points: [[30, 30, 0], [70, 30, 0], [70, 70, 0], [30, 70, 0]] } }];
  await page.evaluate((text) => (window as unknown as { __alidian: Alidian }).__alidian.project_restore(text), JSON.stringify(project));
  await run(page, "draw.select", { id: "pad" });
  await run(page, "layout.show_survey");
  await page.getByRole("radio", { name: "Inspection" }).click();
  await page.getByRole("radio", { name: "A plane fitted in the selected polygon" }).click();
  const before = await pixel(page, 0.5, 0.5);
  await page.getByRole("button", { name: "Measure each point's deviation, shown in colour with its histogram" }).click();
  const deviation = async () => (await topic<Analysis>(page, "analysis")).results.find((r) => r.title === "Deviation");
  await expect.poll(async () => (await deviation())?.charts[0]?.line.length ?? 0, { timeout: 60_000 }).toBeGreaterThan(100);
  expect((await deviation())!.failed).toBe(false);
  expect((await deviation())!.message).toMatch(/^Deviation of \d+ points from a plane fitted to \d+ points in the polygon/);
  // Shown at once: the colour mode is Deviation and the view changes colour.
  expect((await topic<{ mode: string }>(page, "look")).mode).toBe("deviation");
  await expect
    .poll(async () => {
      const now = await pixel(page, 0.5, 0.5);
      return Math.abs(now[0] - before[0]) + Math.abs(now[1] - before[1]) + Math.abs(now[2] - before[2]);
    }, { timeout: 30_000 })
    .toBeGreaterThan(30);
  await run(page, "layout.show_results");
  await expect(page.getByTestId("plot").first()).toBeVisible();
  await expect(page.getByText(/^Shown in colour: blue below/)).toBeVisible();
  expect(errors).toEqual([]);
});
