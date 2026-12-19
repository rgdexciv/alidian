import { expect, test } from "@playwright/test";
import { ready } from "./helpers";

// iPad Chrome asks for desktop sites, so it names itself a Mac (CriOS is Chrome on iOS).
const IPAD_CHROME = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Safari/605.1.15";
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";
const INPUTS = ["file-input", "labels-input", "project-input", "packages-input", "controls-input", "ortho-input"];

test.describe("on an iPad", () => {
  test.use({ userAgent: IPAD_CHROME, hasTouch: true, viewport: { width: 1180, height: 820 } });

  test("the pickers offer every file: the iPad greys out .ply, .xyz, .las and .alidian otherwise", async ({ page }) => {
    await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "maxTouchPoints", { get: () => 5 }));
    await ready(page);
    for (const id of INPUTS) await expect(page.getByTestId(id)).not.toHaveAttribute("accept");
  });
});

test.describe("on an iPhone", () => {
  test.use({ userAgent: IPHONE, hasTouch: true, viewport: { width: 390, height: 844 } });

  test("the pickers offer every file", async ({ page }) => {
    await ready(page);
    for (const id of INPUTS) await expect(page.getByTestId(id)).not.toHaveAttribute("accept");
  });
});

test("on a computer the pickers still show only what Alidian reads", async ({ page }) => {
  await ready(page);
  await expect(page.getByTestId("file-input")).toHaveAttribute("accept", /\.ply.*\.xyz/);
  await expect(page.getByTestId("project-input")).toHaveAttribute("accept", ".alidian,.datum");
});
