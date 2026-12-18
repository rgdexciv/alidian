import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { coverageIn, picture, ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

/** Open the hills and wait for the picture to stop changing. */
async function hills(page: Page, n = 60_000) {
  await ready(page);
  // Jumps instead of glides keep the tests from waiting on animation.
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(n) });
  await still(page);
}

async function still(page: Page) {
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

test("the view bar turns the view and shows where it is", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hills(page);
  const corner = await picture(page);

  await page.getByRole("button", { name: "Look from the top" }).click();
  await still(page);
  await expect(page.getByRole("button", { name: "Look from the top" })).toHaveAttribute("aria-pressed", "true");
  const top = await picture(page);
  expect(top).not.toBe(corner);

  await page.getByRole("button", { name: "Look from the front" }).click();
  await still(page);
  await expect(page.getByRole("button", { name: "Look from the top" })).toHaveAttribute("aria-pressed", "false");
  expect(await picture(page)).not.toBe(top);

  await page.getByRole("switch", { name: "Flat projection" }).click();
  expect((await topic<{ ortho: boolean }>(page, "view")).ortho).toBe(true);
  await page.getByRole("switch", { name: "Ground grid" }).click();
  expect((await topic<{ grid: boolean }>(page, "view")).grid).toBe(false);
  expect(errors).toEqual([]);
});

test("dragging turns the view and the wheel zooms", async ({ page }) => {
  await hills(page);
  const before = await picture(page);
  const box = (await page.getByTestId("stage").boundingBox())!;
  const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];

  await page.mouse.move(cx, cy);
  await page.mouse.down();
  await page.mouse.move(cx + 180, cy + 20, { steps: 6 });
  await page.mouse.up();
  await still(page);
  const turned = await picture(page);
  expect(turned).not.toBe(before);
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBeNull();

  const wide = await coverageIn(page, 0, 0, 1, 1);
  await page.mouse.wheel(0, -600);
  await still(page);
  expect(await coverageIn(page, 0, 0, 1, 1)).toBeGreaterThan(wide);
});

test("four views each show the cloud from their own side", async ({ page }) => {
  await hills(page);
  await page.getByRole("button", { name: "Four views" }).click();
  await still(page);
  expect((await topic<{ split: number }>(page, "view")).split).toBe(4);
  for (const [x, y] of [[0, 0], [0.5, 0], [0, 0.5], [0.5, 0.5]]) {
    expect(await coverageIn(page, x + 0.05, y + 0.05, 0.4, 0.4), `the view at ${x},${y}`).toBeGreaterThan(0.01);
  }
  // Seen from above the hills fill a square; from the side they are a thin band.
  const top = await coverageIn(page, 0.55, 0.05, 0.4, 0.4);
  const front = await coverageIn(page, 0.05, 0.55, 0.4, 0.4);
  expect(top).toBeGreaterThan(front * 1.5);

  await page.getByRole("button", { name: "One view" }).click();
  await still(page);
  expect(await coverageIn(page, 0.3, 0.3, 0.4, 0.4)).toBeGreaterThan(0.2);
});

test("clicking the view cube turns the view to that side", async ({ page }) => {
  await hills(page);
  await run(page, "view.top");
  await still(page);
  await run(page, "view.iso");
  await still(page);
  const box = (await page.getByTestId("stage").boundingBox())!;
  // The cube sits 14 px in from the top right corner and is 84 px across.
  await page.mouse.click(box.x + box.width - 14 - 42, box.y + 14 + 30);
  await still(page);
  const preset = (await topic<{ preset: string | null }>(page, "view")).preset;
  expect(["top", "front", "left"]).toContain(preset);
});

test("the map style slides with the left button and stays flat", async ({ page }) => {
  await hills(page);
  await page.getByTestId("tools-panel").getByRole("button", { name: "Steer like a map" }).click();
  await still(page);
  const view = await topic<{ preset: string | null; ortho: boolean; style: string }>(page, "view");
  expect(view).toMatchObject({ preset: "top", ortho: true, style: "topdown" });
  const before = await picture(page);
  const box = (await page.getByTestId("stage").boundingBox())!;
  await page.mouse.move(box.x + 500, box.y + 400);
  await page.mouse.down();
  await page.mouse.move(box.x + 700, box.y + 300, { steps: 5 });
  await page.mouse.up();
  await still(page);
  expect(await picture(page)).not.toBe(before);
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBe("top");
});

test("view keys work from the keyboard", async ({ page }) => {
  await hills(page);
  await page.keyboard.press("Alt+7");
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBe("top");
  await page.keyboard.press("Alt+1");
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBe("front");
  await page.keyboard.press("g");
  expect((await topic<{ grid: boolean }>(page, "view")).grid).toBe(false);
});
