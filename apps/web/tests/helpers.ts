import type { Page } from "@playwright/test";

export interface Stats {
  points: number;
  draws: number;
  frame_ms: number;
  loaded: number;
  lost: boolean;
  scenes: number;
  total: number;
  held_mb: number;
}

/** Wait until the Rust engine is up. Saved settings from an earlier test are cleared first. */
export async function ready(page: Page, keepSettings = false): Promise<void> {
  await page.goto("/");
  if (!keepSettings) {
    await page.evaluate(() => window.localStorage.clear());
    await page.reload();
  }
  await page.waitForFunction(() => Boolean((window as unknown as { __datum?: unknown }).__datum), null, { timeout: 60_000 });
}

export async function stats(page: Page): Promise<Stats> {
  return JSON.parse(await page.evaluate(() => (window as unknown as { __datum: { stats(): string } }).__datum.stats()));
}

/**
 * Share of the 3D view's pixels that are not the background, 0..1. Read
 * straight after a forced frame, while the drawing buffer is still intact.
 */
export async function coverage(page: Page): Promise<number> {
  return page.evaluate(() => {
    const engine = (window as unknown as { __datum: { frame(t: number): void } }).__datum;
    const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]')!;
    engine.frame(performance.now());
    const probe = document.createElement("canvas");
    probe.width = stage.width;
    probe.height = stage.height;
    const ctx = probe.getContext("2d")!;
    ctx.drawImage(stage, 0, 0);
    const data = ctx.getImageData(0, 0, probe.width, probe.height).data;
    let lit = 0;
    for (let i = 0; i < data.length; i += 4) {
      if (Math.abs(data[i] - 11) + Math.abs(data[i + 1] - 13) + Math.abs(data[i + 2] - 16) > 12) lit++;
    }
    return lit / (data.length / 4);
  });
}

/**
 * Colour of one pixel of the 3D view, read straight after a forced frame.
 * `u`, `v` are 0..1 from the top left.
 */
export async function pixel(page: Page, u: number, v: number): Promise<[number, number, number]> {
  return page.evaluate(
    ([pu, pv]) => {
      const engine = (window as unknown as { __datum: { frame(t: number): void } }).__datum;
      const stage = document.querySelector<HTMLCanvasElement>('[data-testid="stage"]')!;
      engine.frame(performance.now());
      const probe = document.createElement("canvas");
      probe.width = stage.width;
      probe.height = stage.height;
      const ctx = probe.getContext("2d")!;
      ctx.drawImage(stage, 0, 0);
      const x = Math.min(stage.width - 1, Math.floor(pu * stage.width));
      const y = Math.min(stage.height - 1, Math.floor(pv * stage.height));
      const d = ctx.getImageData(x, y, 1, 1).data;
      return [d[0], d[1], d[2]] as [number, number, number];
    },
    [u, v] as const,
  );
}

/** A panel topic as the page would read it. */
export async function topic<T = Record<string, unknown>>(page: Page, name: string): Promise<T> {
  return JSON.parse(await page.evaluate((n) => (window as unknown as { __datum: { snapshot(t: string): string } }).__datum.snapshot(n), name));
}
