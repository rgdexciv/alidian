import { expect, test, type Page } from "@playwright/test";
import { lasHills } from "./files";
import { ready, stats, topic } from "./helpers";

// Fingers on an iPad: the view is pinched to zoom, slid with two fingers,
// turned with one, and a tap is a click.

type Alidian = { run(id: string, args: string): string; frame(t: number): void };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

/** One finger event on the view, at page pixels. */
async function finger(page: Page, type: "pointerdown" | "pointermove" | "pointerup", id: number, x: number, y: number) {
  await page.evaluate(
    ([t, i, px, py]) => {
      const stage = document.querySelector('[data-testid="stage"]')!;
      const down = t !== "pointerup";
      stage.dispatchEvent(
        new PointerEvent(t as string, { pointerId: i as number, pointerType: "touch", isPrimary: i === 1, clientX: px as number, clientY: py as number, button: t === "pointermove" ? -1 : 0, buttons: down ? 1 : 0, bubbles: true, cancelable: true }),
      );
    },
    [type, id, x, y] as const,
  );
}

/** Two fingers moving together from one pair of places to another, in steps. */
async function twoFingers(page: Page, from: [[number, number], [number, number]], to: [[number, number], [number, number]], steps = 10) {
  await finger(page, "pointerdown", 1, ...from[0]);
  await finger(page, "pointerdown", 2, ...from[1]);
  for (let s = 1; s <= steps; s++) {
    const t = s / steps;
    for (const [k, id] of [[0, 1], [1, 2]] as const) {
      await finger(page, "pointermove", id, from[k][0] + (to[k][0] - from[k][0]) * t, from[k][1] + (to[k][1] - from[k][1]) * t);
    }
  }
  await finger(page, "pointerup", 1, ...to[0]);
  await finger(page, "pointerup", 2, ...to[1]);
}

/** Share of lit pixels in the view and their middle, 0..1 across. */
async function lit(page: Page): Promise<{ share: number; x: number }> {
  return page.evaluate(() => {
    (window as unknown as { __alidian: Alidian }).__alidian.frame(performance.now());
    const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]')!;
    const probe = document.createElement("canvas");
    probe.width = stage.width;
    probe.height = stage.height;
    const ctx = probe.getContext("2d")!;
    ctx.drawImage(stage, 0, 0);
    const data = ctx.getImageData(0, 0, probe.width, probe.height).data;
    let count = 0;
    let sumX = 0;
    for (let i = 0; i < data.length; i += 4) {
      if (Math.abs(data[i] - 11) + Math.abs(data[i + 1] - 13) + Math.abs(data[i + 2] - 16) > 60) {
        count++;
        sumX += (i / 4) % probe.width;
      }
    }
    return { share: count / (data.length / 4), x: count ? sumX / count / probe.width : 0.5 };
  });
}

async function settle(page: Page) {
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

/** The hills from straight above, in the middle of the view. */
async function hillsFromAbove(page: Page) {
  await ready(page);
  await run(page, "view.motion", { on: false });
  await run(page, "view.grid", { on: false }).catch(() => undefined);
  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(120_000) });
  await settle(page);
  await run(page, "view.top");
  await settle(page);
  const box = (await page.getByTestId("stage").boundingBox())!;
  return { cx: box.x + box.width / 2, cy: box.y + box.height / 2 };
}

const preset = async (page: Page) => (await topic<{ preset: string | null }>(page, "view")).preset;

test("two fingers spreading apart zoom in, and do not turn the view", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  const before = await lit(page);
  await twoFingers(page, [[cx - 40, cy], [cx + 40, cy]], [[cx - 160, cy], [cx + 160, cy]]);
  await settle(page);
  const after = await lit(page);
  expect(after.share).toBeGreaterThan(before.share * 1.5);
  expect(await preset(page)).toBe("top");
});

test("two fingers pinching together zoom out", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  const before = await lit(page);
  await twoFingers(page, [[cx - 160, cy], [cx + 160, cy]], [[cx - 40, cy], [cx + 40, cy]]);
  await settle(page);
  expect((await lit(page)).share).toBeLessThan(before.share * 0.7);
  expect(await preset(page)).toBe("top");
});

test("two fingers sliding together move the view without turning it", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  const before = await lit(page);
  await twoFingers(page, [[cx - 60, cy], [cx + 60, cy]], [[cx + 140, cy], [cx + 260, cy]]);
  await settle(page);
  const after = await lit(page);
  expect(after.x).toBeGreaterThan(before.x + 0.05);
  expect(await preset(page)).toBe("top");
});

test("one finger dragged turns the view", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  await finger(page, "pointerdown", 1, cx, cy);
  for (let s = 1; s <= 8; s++) await finger(page, "pointermove", 1, cx + s * 20, cy + s * 10);
  await finger(page, "pointerup", 1, cx + 160, cy + 80);
  expect(await preset(page)).toBeNull();
});

test("with no keyboard, a path is measured by taps and ended with Finish; Back a point takes one back", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  await run(page, "measure.path");
  for (const [dx, dy, id] of [[-80, 0, 11], [0, 0, 12], [80, 40, 13]]) {
    await finger(page, "pointerdown", id, cx + dx, cy + dy);
    await finger(page, "pointerup", id, cx + dx, cy + dy);
  }
  expect((await topic<{ draft: { points: number } }>(page, "measure")).draft.points).toBe(3);
  await page.getByRole("button", { name: "Take back the last point (Backspace)" }).click();
  expect((await topic<{ draft: { points: number } }>(page, "measure")).draft.points).toBe(2);
  await page.getByRole("button", { name: "Finish the path (Enter)" }).click();
  const measured = await topic<{ items: Array<{ kind: string }>; draft: unknown }>(page, "measure");
  expect(measured.items.map((m) => m.kind)).toEqual(["path"]);
  expect(measured.draft).toBeNull();
});

test("a tap is a click; fingers landing for a pinch are not", async ({ page }) => {
  const { cx, cy } = await hillsFromAbove(page);
  await run(page, "measure.point");
  // Two fingers that land and pinch add no point.
  await twoFingers(page, [[cx - 40, cy], [cx + 40, cy]], [[cx - 60, cy], [cx + 60, cy]], 4);
  expect((await topic<{ items: unknown[] }>(page, "measure")).items).toHaveLength(0);
  // A finger that lands and lifts in place reads the point under it.
  await finger(page, "pointerdown", 3, cx, cy);
  await finger(page, "pointerup", 3, cx, cy);
  expect((await topic<{ items: unknown[] }>(page, "measure")).items).toHaveLength(1);
  // The mouse is untouched by all this: a click still measures.
  await page.mouse.click(cx + 30, cy + 30);
  expect((await topic<{ items: unknown[] }>(page, "measure")).items).toHaveLength(2);
});
