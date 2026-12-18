import { expect, test } from "@playwright/test";
import { pixel, ready } from "./helpers";

test("the engine loads and clears the view", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);

  await expect(page.getByTestId("version")).toHaveText(/^Alidian \d+\.\d+\.\d+$/);
  expect(await pixel(page, 0.5, 0.5)).toEqual([11, 13, 16]);
  expect(errors).toEqual([]);
});
