import { expect, test } from "@playwright/test";
import { coverage, ready, stats } from "./helpers";

type Alidian = {
  bench_fill(n: number): void;
  run(id: string, args: string): string;
};
const alidian = () => (window as unknown as { __alidian: Alidian }).__alidian;

test("points are drawn and the camera moves them", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  expect(await coverage(page)).toBe(0);

  await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.bench_fill(200_000));
  const filled = await coverage(page);
  expect(filled).toBeGreaterThan(0.05);
  expect((await stats(page)).points).toBe(200_000);
  expect((await stats(page)).draws).toBe(64);

  // Moving far out shrinks the cloud on screen.
  await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.run("view.zoom", JSON.stringify({ factor: 6 })));
  expect(await coverage(page)).toBeLessThan(filled * 0.5);
  expect(errors).toEqual([]);
  void alidian;
});

test("bigger points cover more of the screen", async ({ page }) => {
  await ready(page);
  await page.evaluate(() => {
    const d = (window as unknown as { __alidian: Alidian }).__alidian;
    d.bench_fill(20_000);
    // Measure the points alone, without the ground grid.
    d.run("view.grid", JSON.stringify({ on: false }));
    d.run("look.round_points", JSON.stringify({ on: false }));
    d.run("look.point_size", JSON.stringify({ px: 1 }));
  });
  const small = await coverage(page);
  await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.run("look.point_size", JSON.stringify({ px: 6 })));
  expect(await coverage(page)).toBeGreaterThan(small * 3);
});

test("the view survives losing the GPU context", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await page.evaluate(() => (window as unknown as { __alidian: Alidian }).__alidian.bench_fill(100_000));
  const before = await coverage(page);
  expect(before).toBeGreaterThan(0.05);

  // Take the context away, as a driver reset would.
  await page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]')!;
        const gl = stage.getContext("webgl2")!;
        const ext = gl.getExtension("WEBGL_lose_context")!;
        (window as unknown as { __lose: WEBGL_lose_context }).__lose = ext;
        stage.addEventListener("webglcontextlost", () => resolve(), { once: true });
        ext.loseContext();
      }),
  );
  expect((await stats(page)).lost).toBe(true);
  expect((await stats(page)).loaded).toBe(0);

  await page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]')!;
        stage.addEventListener("webglcontextrestored", () => setTimeout(resolve, 0), { once: true });
        (window as unknown as { __lose: WEBGL_lose_context }).__lose.restoreContext();
      }),
  );
  const after = await stats(page);
  expect(after.lost).toBe(false);
  expect(after.loaded).toBe(100_000);
  expect(Math.abs((await coverage(page)) - before)).toBeLessThan(0.02);
  expect(errors).toEqual([]);
});
