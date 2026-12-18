import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

interface Measured {
  tool: string;
  hint: string | null;
  draft: { kind: string; points: number } | null;
  items: Array<{ id: number; kind: string; name: string; values: Array<{ label: string; text: string }> }>;
  units: { feet: boolean; decimals: number };
}

/** The hills seen from straight above: a square of points in the middle of the view. */
async function hillsFromAbove(page: Page) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(120_000) });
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
  await run(page, "view.top");
  await page.waitForTimeout(300);
  const box = (await page.getByTestId("stage").boundingBox())!;
  return { cx: box.x + box.width / 2, cy: box.y + box.height / 2 };
}

test("two clicks measure a distance, shown in the panel and beside the line", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const { cx, cy } = await hillsFromAbove(page);
  const panel = page.getByTestId("measure-panel");

  await panel.getByRole("radio", { name: "Distance" }).click();
  await expect(panel.getByRole("radio", { name: "Distance" })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByTestId("measure-hint")).toHaveText("Click the first point.");

  await page.mouse.click(cx - 120, cy);
  await expect(page.getByTestId("measure-hint")).toHaveText("Click the second point.");
  expect((await topic<Measured>(page, "measure")).draft).toEqual({ kind: "distance", points: 1 });
  await page.mouse.click(cx + 120, cy);

  const measured = await topic<Measured>(page, "measure");
  expect(measured.items).toHaveLength(1);
  expect(measured.items[0].name).toBe("Distance 1");
  const length = Number.parseFloat(measured.items[0].values[0].text);
  // 240 px of a 100 m cloud that fills most of a 900 px view is tens of metres.
  expect(length).toBeGreaterThan(15);
  expect(length).toBeLessThan(60);

  const row = panel.getByTestId("measurement");
  await expect(row).toContainText("Distance 1");
  await expect(row).toContainText(measured.items[0].values[0].text);
  const label = page.getByTestId("label");
  await expect(label).toHaveText(measured.items[0].values[0].text);
  await expect(label).toBeVisible();
  const at = (await label.boundingBox())!;
  expect(Math.abs(at.x + at.width / 2 - cx)).toBeLessThan(12);

  await row.getByRole("button", { name: "Delete Distance 1" }).click();
  await expect(panel.getByTestId("measurement")).toHaveCount(0);
  await expect(page.getByTestId("label")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a path grows by clicks, Backspace takes one back, Enter finishes, Escape puts the tool down", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("p");
  expect((await topic<Measured>(page, "measure")).tool).toBe("measure.path");
  for (const [dx, dy] of [[-150, -100], [0, -100], [0, 80], [140, 80]]) {
    await page.mouse.click(cx + dx, cy + dy);
  }
  expect((await topic<Measured>(page, "measure")).draft?.points).toBe(4);
  await page.keyboard.press("Backspace");
  expect((await topic<Measured>(page, "measure")).draft?.points).toBe(3);
  await page.keyboard.press("Enter");
  const measured = await topic<Measured>(page, "measure");
  expect(measured.items.map((i) => i.kind)).toEqual(["path"]);
  expect(measured.draft).toBeNull();
  await page.keyboard.press("Escape");
  expect((await topic<Measured>(page, "measure")).tool).toBe("select");
  await page.mouse.click(cx, cy);
  expect((await topic<Measured>(page, "measure")).items).toHaveLength(1);
});

test("dragging still turns the view while measuring, and adds no point", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  await page.keyboard.press("d");
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  await page.mouse.move(cx + 160, cy + 40, { steps: 5 });
  await page.mouse.up();
  expect((await topic<Measured>(page, "measure")).draft).toBeNull();
  expect((await topic<{ preset: string | null }>(page, "view")).preset).toBeNull();
});

test("an area needs three corners, and units can be switched to feet", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  const panel = page.getByTestId("measure-panel");
  await panel.getByRole("radio", { name: "Area" }).click();
  await page.mouse.click(cx - 100, cy - 80);
  await page.mouse.click(cx + 100, cy - 80);
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("message")).toContainText("An area needs at least three corners.");
  await page.mouse.click(cx + 100, cy + 80);
  await page.mouse.click(cx - 100, cy + 80);
  await page.keyboard.press("Enter");

  const metres = (await topic<Measured>(page, "measure")).items[0].values;
  expect(metres[0].label).toBe("Area");
  expect(metres[0].text).toMatch(/ m²$/);
  await panel.getByRole("radio", { name: "ft" }).click();
  const feet = (await topic<Measured>(page, "measure")).items[0].values;
  expect(feet[0].text).toMatch(/ ft²$/);
  expect(Number.parseFloat(feet[0].text)).toBeGreaterThan(Number.parseFloat(metres[0].text) * 10);
  await panel.getByRole("button", { name: "Fewer decimals" }).click();
  expect((await topic<Measured>(page, "measure")).units.decimals).toBe(2);

  await panel.getByRole("button", { name: "Clear all" }).click();
  expect((await topic<Measured>(page, "measure")).items).toHaveLength(0);
});

test("a click on empty space says there is no point there", async ({ page }) => {
  await hillsFromAbove(page);
  await page.keyboard.press("d");
  const box = (await page.getByTestId("stage").boundingBox())!;
  await page.mouse.click(box.x + box.width - 40, box.y + box.height - 120);
  await expect(page.getByTestId("message")).toContainText("No point there.");
});
