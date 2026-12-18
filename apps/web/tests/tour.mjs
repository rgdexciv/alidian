// A tour of the main states, in both themes, as screenshots for looking the
// design over. Needs the dev server (npm run dev) and Microsoft Edge.
//
//   node --experimental-strip-types tests/tour.mjs [folder] [address]
//
// The folder defaults to tour-shots (not kept in git).

import { chromium } from "@playwright/test";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { lasHills } from "./files.ts";

const folder = process.argv[2] ?? "tour-shots";
const address = process.argv[3] ?? "http://localhost:5190";
const size = { width: 1905, height: 950 };

const run = (page, id, args = null) => page.evaluate(([i, a]) => window.__alidian.run(i, a), [id, args === null ? "" : JSON.stringify(args)]);
const stats = async (page) => JSON.parse(await page.evaluate(() => window.__alidian.stats()));

/** Wait until every node that is wanted has arrived and the picture stops changing. */
async function settle(page) {
  let last = "";
  for (let i = 0; i < 80; i++) {
    const s = await stats(page);
    const now = `${s.points}/${s.loaded}`;
    if (s.points > 0 && now === last) break;
    last = now;
    await page.waitForTimeout(250);
  }
  // Two whole frames, so the panels have caught up with the last commands.
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await page.waitForTimeout(300);
}

async function shoot(page, theme, name) {
  // Headless frames are slow here; finish the short hover and press transitions before the shot.
  await page.screenshot({ path: join(folder, `${theme}-${name}.png`), animations: "disabled" });
  console.log(`${theme}-${name}.png`);
}

async function tour(browser, theme) {
  const page = await browser.newPage({ viewport: size });
  await page.goto(address);
  await page.evaluate(() => window.localStorage.clear());
  await page.reload();
  await page.waitForFunction(() => Boolean(window.__alidian), null, { timeout: 60_000 });
  await run(page, "look.theme", { name: theme });
  await run(page, "view.motion", { on: false });
  await page.waitForTimeout(300);
  await shoot(page, theme, "01-empty");

  await page.getByTestId("file-input").setInputFiles({ name: "hills.las", mimeType: "application/octet-stream", buffer: lasHills(400_000, [512_000, 4_180_000, 120]) });
  await settle(page);
  await shoot(page, theme, "02-cloud");

  // From above, coloured by height, with a distance and an area measured.
  await run(page, "view.top");
  await run(page, "color.mode", { mode: "height" });
  await settle(page);
  const box = await page.getByTestId("stage").boundingBox();
  const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
  await run(page, "measure.distance");
  await page.mouse.click(cx - 220, cy - 120);
  await page.mouse.click(cx + 180, cy - 60);
  await run(page, "measure.area");
  for (const [dx, dy] of [[-160, 40], [60, 20], [140, 170], [-120, 190]]) await page.mouse.click(cx + dx, cy + dy);
  await page.keyboard.press("Enter");
  await settle(page);
  await shoot(page, theme, "03-measure");

  // Four views, linked.
  await run(page, "tool.select");
  await run(page, "view.iso");
  await run(page, "view.split", { count: 4 });
  await settle(page);
  await shoot(page, theme, "04-four-views");

  // A box clip, shown in the Clip panel.
  await run(page, "view.split", { count: 1 });
  await run(page, "measure.clear");
  await run(page, "color.mode", { mode: "rgb" });
  await run(page, "clip.box");
  await settle(page);
  await shoot(page, theme, "05-clip");

  // The ramp being edited, and the keys.
  await run(page, "clip.clear");
  await run(page, "color.mode", { mode: "height" });
  await run(page, "ramp.edit");
  await run(page, "layout.show_keys");
  await settle(page);
  await shoot(page, theme, "06-ramp-and-keys");

  // Drawn from above: a polygon, and a line chosen with the edit tool, its
  // corner handles and its height chart in the Draw panel.
  await run(page, "view.top");
  await settle(page);
  await run(page, "draw.polygon");
  for (const [dx, dy] of [[-260, -160], [-40, -190], [-20, 10], [-240, 40], [-260, -160]]) await page.mouse.click(cx + dx, cy + dy);
  await run(page, "draw.polyline");
  for (const [dx, dy] of [[40, 120], [180, 60], [300, 150]]) await page.mouse.click(cx + dx, cy + dy);
  await page.keyboard.press("Enter");
  await run(page, "draw.edit");
  await settle(page);
  await shoot(page, theme, "07-drawing");

  // Every change, named, in the History panel.
  await run(page, "layout.show_history");
  await settle(page);
  await shoot(page, theme, "08-history");

  // A car labelled with the box tool, its form in the Attributes panel.
  await run(page, "label.pick", { id: "car" });
  await run(page, "draw.cuboid");
  for (const [dx, dy] of [[120, -140], [200, -140], [200, -100]]) await page.mouse.click(cx + dx, cy + dy);
  await run(page, "layout.show_labels");
  await run(page, "layout.show_attributes");
  await settle(page);
  await shoot(page, theme, "09-labels");

  // Ground painted with the box brush, in the Label colours.
  await run(page, "label.pick", { id: "ground" });
  await run(page, "color.mode", { mode: "label" });
  await run(page, "seg.box");
  await page.mouse.move(cx - 300, cy + 60);
  await page.mouse.down();
  await page.mouse.move(cx - 40, cy + 220, { steps: 8 });
  await page.mouse.up();
  await settle(page);
  await shoot(page, theme, "10-painting");

  // What validation finds, and the label files the Files panel offers.
  await run(page, "layout.show_validation");
  await run(page, "layout.show_files");
  await settle(page);
  await shoot(page, theme, "11-validation-and-files");

  // The Lead splits the ground into tasks and opens the first.
  const work = async () => JSON.parse(await page.evaluate(() => window.__alidian.snapshot("work")));
  await run(page, "who.set", { name: "Ana", role: "lead" });
  await run(page, "task.split_area", { columns: 2, rows: 2 });
  await run(page, "task.open", { id: (await work()).tasks[0].id });
  await run(page, "layout.show_tasks");
  await settle(page);
  await shoot(page, theme, "12-tasks");

  // A reviewer pins an issue to the car; the Review and Metrics panels.
  const drawn = JSON.parse(await page.evaluate(() => window.__alidian.snapshot("draw")));
  const car = drawn.objects.find((o) => o.label === "car");
  await run(page, "who.set", { name: "Mia", role: "reviewer" });
  if (car) await run(page, "draw.select", { id: car.id });
  await run(page, "review.comment", { kind: "wrong_label", text: "This looks like a van." });
  await run(page, "layout.show_review");
  await run(page, "layout.show_metrics");
  await settle(page);
  await shoot(page, theme, "13-review-and-metrics");

  // Processing: the Survey panel's tools; the cloud classified, shown by class, and its result.
  await run(page, "who.set", { name: "Ana", role: "lead" });
  await run(page, "task.close");
  await run(page, "layout.show_survey");
  await run(page, "analysis.run", { job: { kind: "classify" } });
  await page.waitForFunction(() => JSON.parse(window.__alidian.snapshot("analysis")).results.length > 0, null, { timeout: 120_000 });
  await run(page, "color.mode", { mode: "class" });
  await run(page, "layout.show_results");
  await settle(page);
  await shoot(page, theme, "14-survey-and-results");

  // Terrain: the DTM shown as a lit surface, with its contours, and the Terrain tools.
  await run(page, "survey.block", { block: "terrain" });
  await run(page, "analysis.dtm", {});
  await page.waitForFunction(() => JSON.parse(window.__alidian.snapshot("analysis")).results.length > 1, null, { timeout: 120_000 });
  const done = JSON.parse(await page.evaluate(() => window.__alidian.snapshot("analysis"))).results;
  const dtm = done[done.length - 1];
  await run(page, "analysis.show", { result: dtm.id, grid: 0 });
  await run(page, "analysis.contours", { result: dtm.id, minor: 1, major: 5 });
  await run(page, "view.iso");
  await settle(page);
  await shoot(page, theme, "15-terrain");

  // Engineering: a road across the site, its profile in Results, the Engineering tools.
  const scene = JSON.parse(await page.evaluate(() => window.__alidian.snapshot("scene"))).scenes[0];
  const midY = (scene.low[1] + scene.high[1]) / 2;
  const kept = JSON.parse(await page.evaluate(() => window.__alidian.project_json()));
  kept.objects = [...(kept.objects ?? []), { id: "tour-road", name: "Road", shape: { kind: "polyline", points: [[scene.low[0] + 10, midY, 0], [scene.high[0] - 10, midY, 0]] } }];
  await page.evaluate((text) => window.__alidian.project_open(text), JSON.stringify(kept));
  await run(page, "draw.select", { id: "tour-road" });
  await run(page, "survey.block", { block: "engineering" });
  await run(page, "analysis.profile", { result: dtm.id, width: 2 });
  await page.waitForTimeout(1500);
  await run(page, "layout.show_survey");
  await run(page, "layout.show_results");
  await run(page, "view.top");
  await settle(page);
  await shoot(page, theme, "16-engineering");

  // Inspection: the hills against a plane fitted in a pad, in colour, with the histogram.
  const withPad = JSON.parse(await page.evaluate(() => window.__alidian.project_json()));
  const [x0, y0, x1, y1] = [scene.low[0] + 30, scene.low[1] + 30, scene.high[0] - 30, scene.high[1] - 30];
  withPad.objects = [...(withPad.objects ?? []), { id: "tour-pad", name: "Pad", shape: { kind: "polygon", points: [[x0, y0, 0], [x1, y0, 0], [x1, y1, 0], [x0, y1, 0]] } }];
  await page.evaluate((text) => window.__alidian.project_open(text), JSON.stringify(withPad));
  await run(page, "draw.select", { id: "tour-pad" });
  await run(page, "survey.block", { block: "inspection" });
  await run(page, "survey.set", { key: "deviation.from", value: "polygon" });
  await run(page, "analysis.deviation", { polygon: true, tolerance: 0.5 });
  await page.waitForTimeout(4000);
  await run(page, "layout.show_survey");
  await run(page, "layout.show_results");
  await run(page, "view.top");
  await settle(page);
  await shoot(page, theme, "17-inspection");

  // Extraction: the Extraction tools beside the drawing.
  await run(page, "color.mode", { mode: "height" });
  await run(page, "survey.block", { block: "extraction" });
  await run(page, "layout.show_survey");
  await run(page, "view.top");
  await settle(page);
  await shoot(page, theme, "18-extraction");

  // Tracking: progress over the pad against the surface, with the Tracking tools.
  await run(page, "survey.block", { block: "tracking" });
  await run(page, "draw.select", { id: "tour-pad" });
  await run(page, "layout.show_survey");
  const measure = page.getByRole("button", { name: /^Measure how much of the surface/ });
  if (await measure.count()) {
    await measure.click();
    await page.waitForTimeout(3000);
  }
  await run(page, "layout.show_survey");
  await run(page, "layout.show_results");
  await run(page, "view.top");
  await settle(page);
  await shoot(page, theme, "19-tracking");

  // Agents: the Agents panel with agents allowed, its level and its steps.
  await run(page, "agents.allow", { on: true });
  await run(page, "agents.level", { level: "work" });
  await run(page, "layout.show_agents");
  await settle(page);
  await shoot(page, theme, "20-agents");
  await run(page, "agents.allow", { on: false });
  await page.close();
}

await mkdir(folder, { recursive: true });
const browser = await chromium.launch({ channel: "msedge", args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
try {
  for (const theme of ["dark", "light"]) await tour(browser, theme);
} finally {
  await browser.close();
}
