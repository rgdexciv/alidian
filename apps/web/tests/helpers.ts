import type { Page } from "@playwright/test";

/** Wait until the Rust engine is up and has drawn at least once. */
export async function ready(page: Page): Promise<void> {
  await page.goto("/");
  await page.waitForFunction(() => Boolean((window as unknown as { __datum?: unknown }).__datum), null, { timeout: 60_000 });
}

/**
 * Colour of one pixel of the 3D view, read straight after a forced frame so
 * the drawing buffer is still intact. `u`, `v` are 0..1 from the top left.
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
