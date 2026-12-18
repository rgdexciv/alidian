import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { coverageIn, ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

interface Clips {
  items: Array<{ id: number; name: string; kind: string; keep: string; on: boolean; half?: number[]; min?: number; max?: number; corners?: number }>;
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

/** The hills from straight above, with nothing drawn over them. */
async function hillsFromAbove(page: Page) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await run(page, "view.grid", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(120_000) });
  await still(page);
  await run(page, "view.top");
  await still(page);
}

const shown = (page: Page) => coverageIn(page, 0.25, 0.1, 0.5, 0.8);

test("a box, a slice and a height range each hide part of the cloud", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await hillsFromAbove(page);
  const panel = page.getByTestId("clip-panel");
  const all = await shown(page);
  expect(all).toBeGreaterThan(0.3);

  await panel.getByRole("button", { name: "Box" }).click();
  const boxed = await shown(page);
  expect(boxed).toBeLessThan(all * 0.6);
  expect(boxed).toBeGreaterThan(all * 0.1);
  await expect(panel.getByTestId("clip")).toContainText("Box 1");

  // Keeping the outside shows the rest; together the two make the whole.
  await panel.getByRole("button", { name: "Box 1 keeps what is inside" }).click();
  const hollow = await shown(page);
  expect(Math.abs(boxed + hollow - all)).toBeLessThan(all * 0.08);

  // Switched off, everything is back.
  await panel.getByLabel("Box 1 on").uncheck();
  expect(Math.abs((await shown(page)) - all)).toBeLessThan(all * 0.03);
  await panel.getByRole("button", { name: "Delete Box 1" }).click();

  await panel.getByRole("button", { name: "Slice" }).click();
  expect(await shown(page)).toBeLessThan(all * 0.2);
  await panel.getByLabel("Thickness of Slab 1").fill("40");
  await panel.getByLabel("Thickness of Slab 1").press("Enter");
  expect(await shown(page)).toBeGreaterThan(all * 0.25);
  await run(page, "clip.clear");

  await panel.getByRole("button", { name: "Height" }).click();
  const band = await shown(page);
  expect(band).toBeLessThan(all * 0.8);
  expect(band).toBeGreaterThan(all * 0.05);
  expect((await topic<Clips>(page, "clip")).items[0].kind).toBe("height");
  expect(errors).toEqual([]);
});

test("a measured area becomes an outline that clips, and clipped points cannot be measured", async ({ page }) => {
  await hillsFromAbove(page);
  const all = await shown(page);
  const box = (await page.getByTestId("stage").boundingBox())!;
  const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];

  await page.keyboard.press("a");
  for (const [dx, dy] of [[-90, -90], [90, -90], [90, 90], [-90, 90]]) {
    await page.mouse.click(cx + dx, cy + dy);
  }
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await page.getByTestId("measure-panel").getByRole("button", { name: "Clip to Area 1" }).click();
  await still(page);
  const clips = await topic<Clips>(page, "clip");
  expect(clips.items[0]).toMatchObject({ kind: "polygon", corners: 4 });
  const inside = await shown(page);
  expect(inside).toBeLessThan(all * 0.5);
  expect(inside).toBeGreaterThan(all * 0.03);

  // Outside the outline there is nothing left to click on.
  await page.keyboard.press("d");
  await page.mouse.click(cx + 220, cy);
  await expect(page.getByTestId("message")).toContainText("No point there.");

  await page.getByTestId("clip-panel").getByRole("button", { name: /^Delete Outline 1$/ }).click();
  await still(page);
  expect(Math.abs((await shown(page)) - all)).toBeLessThan(all * 0.05);
});
