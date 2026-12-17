import { expect, test, type Page } from "@playwright/test";
import { coverageIn, hillsFromAbove, keptProject, ready, run, topic } from "./helpers";

interface Measured {
  items: Array<{ name: string; values: Array<{ text: string }> }>;
}

/** Whether a measurement's value is written over the view. */
const labelShown = (page: Page) => page.getByTestId("label").evaluateAll((all) => all.some((el) => getComputedStyle(el).visibility === "visible"));

// With no cloud open the page hides every panel, so nothing the project holds
// may be left over the empty view, where it could be neither picked nor deleted.
test("a measurement is not left on the empty view, and comes back with a cloud", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("d");
  await page.mouse.click(cx - 120, cy - 60);
  await page.mouse.click(cx + 120, cy + 60);
  const value = (await topic<Measured>(page, "measure")).items[0].values[0].text;
  await expect.poll(() => labelShown(page)).toBe(true);
  await expect.poll(() => keptProject(page)).toContain("Distance 1");

  // Closing the cloud leaves the empty view empty.
  const scene = (await topic<{ scenes: Array<{ id: number }> }>(page, "scene")).scenes[0].id;
  await run(page, "scene.close", { id: scene });
  await expect(page.getByText("Drop a point cloud here")).toBeVisible();
  await expect.poll(() => coverageIn(page, 0, 0, 1, 1)).toBe(0);
  expect(await labelShown(page)).toBe(false);
  expect((await topic<Measured>(page, "measure")).items).toHaveLength(1);

  // So does the project the page keeps, when it comes back after a reload.
  await ready(page, true);
  await expect.poll(async () => (await topic<Measured>(page, "measure")).items.length).toBe(1);
  await expect(page.getByText("Drop a point cloud here")).toBeVisible();
  await page.waitForTimeout(300);
  expect(await coverageIn(page, 0, 0, 1, 1)).toBe(0);
  expect(await labelShown(page)).toBe(false);

  // Opening a cloud brings the measurement back, its value beside it, and the
  // Measure panel to delete it.
  await hillsFromAbove(page, true);
  await expect.poll(() => labelShown(page)).toBe(true);
  await expect(page.getByTestId("label")).toHaveText(value);
  await page.getByTestId("measure-panel").getByRole("button", { name: "Delete Distance 1" }).click();
  await expect(page.getByTestId("label")).toHaveCount(0);
  expect(errors).toEqual([]);
});
