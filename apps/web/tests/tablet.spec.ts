import { expect, test } from "@playwright/test";
import { lasHills } from "./files";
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

test.describe("with a finger, not a mouse", () => {
  test.use({ userAgent: IPAD_CHROME, hasTouch: true, isMobile: true, viewport: { width: 1180, height: 820 } });

  test("what a mouse finds by hovering is shown, and dividers are wide enough to take hold of", async ({ page }) => {
    await ready(page);
    // The panels come with a cloud.
    await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(20_000) });
    await expect(page.getByTestId("job")).toHaveAttribute("data-state", "ready", { timeout: 60_000 });
    const opacity = (locator: ReturnType<typeof page.getByTestId>) => locator.evaluate((el) => Number(getComputedStyle(el).opacity));
    // A panel behind another in its group can still be closed.
    expect(await opacity(page.getByRole("button", { name: "Close the Labels panel" }))).toBeGreaterThan(0.3);
    // A divider is six pixels; a finger takes hold of more than twenty.
    const reach = await page.getByTestId("divider").first().evaluate((el) => {
      const before = getComputedStyle(el, "::before");
      return Math.max(parseFloat(before.width) || 0, parseFloat(before.height) || 0);
    });
    expect(reach).toBeGreaterThan(20);
    // So can a project tab that is not in front.
    await page.getByTestId("tab-new").click();
    await expect(page.getByTestId("project-tab")).toHaveCount(2);
    expect(await opacity(page.getByTestId("tab-close").first())).toBeGreaterThan(0.3);
  });
});

test.describe("on an iPad mini on its side", () => {
  test.use({ userAgent: IPAD_CHROME, hasTouch: true, viewport: { width: 1133, height: 744 } });

  test("every tool stays in reach: the tools scroll within the view, down to the command list", async ({ page }) => {
    await ready(page);
    await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(20_000) });
    await expect(page.getByTestId("job")).toHaveAttribute("data-state", "ready", { timeout: 60_000 });
    const toolbar = page.getByTestId("toolbar");
    const bars = await toolbar.evaluate((el) => {
      const view = el.parentElement!.getBoundingClientRect();
      const own = el.getBoundingClientRect();
      return { bottom: own.bottom, viewBottom: view.bottom, scrolls: el.scrollHeight > el.clientHeight, overflow: getComputedStyle(el).overflowY };
    });
    expect(bars.bottom).toBeLessThanOrEqual(bars.viewBottom);
    expect(bars.overflow).toBe("auto");
    // The last tool is reached by sliding the tools up, and opens the command list.
    await toolbar.evaluate((el) => el.scrollTo(0, el.scrollHeight));
    const last = toolbar.getByRole("button").last();
    const inside = await last.evaluate((button) => {
      const rail = button.closest('[data-testid="toolbar"]')!.getBoundingClientRect();
      const own = button.getBoundingClientRect();
      return own.top >= rail.top && own.bottom <= rail.bottom;
    });
    expect(inside).toBe(true);
    await last.click();
    expect(JSON.parse(await page.evaluate(() => (window as unknown as { __alidian: { snapshot(t: string): string } }).__alidian.snapshot("palette"))).open).toBe(true);
  });
});

test.describe("in an iPad's narrow panels", () => {
  test.use({ userAgent: IPAD_CHROME, hasTouch: true, viewport: { width: 1180, height: 820 } });

  test("a label never runs into its buttons: they go under it", async ({ page }) => {
    await ready(page);
    await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(20_000) });
    await expect(page.getByTestId("job")).toHaveAttribute("data-state", "ready", { timeout: 60_000 });
    // The words themselves, not the label's box: a squeezed box lets its text spill out of it.
    const words = await page.getByText("Steering", { exact: true }).evaluate((el) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      const rects = [...range.getClientRects()];
      return { right: Math.max(...rects.map((r) => r.right)), bottom: Math.max(...rects.map((r) => r.bottom)) };
    });
    const orbit = (await page.getByRole("button").filter({ hasText: /^Orbit$/ }).boundingBox())!;
    const apart = words.right <= orbit.x + 0.5 || words.bottom <= orbit.y + 0.5;
    expect(apart, `Steering ends at ${words.right}, Orbit starts at ${orbit.x}`).toBe(true);
  });
});

test("the page never zooms itself: not into a field typed in, not on a double tap", async ({ page }) => {
  await ready(page);
  await expect(page.locator('meta[name="viewport"]')).toHaveAttribute("content", /maximum-scale=1(,|$)/);
  expect(await page.evaluate(() => getComputedStyle(document.body).touchAction)).toBe("manipulation");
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
