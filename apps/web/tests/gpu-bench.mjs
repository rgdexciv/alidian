// Frame-time check on the real GPU. Headless Edge draws in software, so this
// opens a visible window for about a minute.
//
//   node tests/gpu-bench.mjs [url]
//
// For each cloud size it reports two numbers:
//   paced  median time between animation frames while the view spins (what the
//          user feels; never below the display's refresh interval)
//   raw    time per frame when frames are drawn back to back and the GPU is
//          made to finish each one (the real cost, free of vsync)

import { chromium } from "@playwright/test";

const url = process.argv[2] ?? "http://localhost:5190";
const sizes = [500_000, 1_000_000, 2_000_000, 4_000_000];
const looks = [
  { name: "2 px round", px: 2, round: true },
  { name: "2 px square", px: 2, round: false },
  { name: "1 px", px: 1, round: false },
];

const browser = await chromium.launch({
  channel: process.env.PW_CHANNEL ?? "msedge",
  headless: false,
  args: ["--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist", "--window-size=1921,1040"],
});
const page = await browser.newPage({ viewport: { width: 1905, height: 950 } });
await page.goto(url);
await page.waitForFunction(() => Boolean(window.__alidian), null, { timeout: 60_000 });

const gpu = await page.evaluate(() => {
  const gl = document.createElement("canvas").getContext("webgl2");
  const info = gl.getExtension("WEBGL_debug_renderer_info");
  return info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
});
console.log(`GPU: ${gpu}`);
console.log(`View: ${await page.evaluate(() => `${innerWidth}x${innerHeight} @ dpr ${devicePixelRatio}`)}`);

const rows = [];
for (const look of looks) {
  for (const n of sizes) {
    await page.evaluate(
      ([count, px, round]) => {
        window.__alidian.bench_fill(count);
        window.__alidian.run("look.point_size", JSON.stringify({ px }));
        window.__alidian.run("look.round_points", JSON.stringify({ on: round }));
        window.__alidian.bench_spin(true);
      },
      [n, look.px, look.round],
    );
    await page.waitForTimeout(5000);
    const paced = JSON.parse(await page.evaluate(() => window.__alidian.stats())).frame_ms;
    const raw = await page.evaluate(() => {
      window.__alidian.bench_spin(false);
      window.__alidian.bench_draw(3);
      const frames = 20;
      const start = performance.now();
      window.__alidian.bench_draw(frames);
      return (performance.now() - start) / frames;
    });
    rows.push({ look: look.name, points: n, paced_ms: +paced.toFixed(1), raw_ms: +raw.toFixed(1) });
    console.log(`${look.name.padEnd(12)} ${String(n).padStart(9)} pts   paced ${paced.toFixed(1).padStart(6)} ms   raw ${raw.toFixed(1).padStart(6)} ms`);
  }
}

await browser.close();
console.log(JSON.stringify({ gpu, rows }));
