import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { ready, stats, topic } from "./helpers";

type Alidian = { run(id: string, args: string): string };
const run = (page: Page, id: string, args: unknown = null) =>
  page.evaluate(([i, a]) => (window as unknown as { __alidian: Alidian }).__alidian.run(i as string, a as string), [id, args === null ? "" : JSON.stringify(args)]);

interface Frames {
  open: boolean;
  count: number;
  current: number;
  layers: number;
  shown: number[];
}

const FRAMES = 6;
const PER_FRAME = 1_600;

/** A KITTI raw drive on disk: ground ahead of the sensor, the vehicle two metres further east each frame. */
function drive(): string {
  const top = mkdtempSync(join(tmpdir(), "alidian-kitti-"));
  const day = join(top, "2011_09_26");
  const base = join(day, "2011_09_26_drive_0001_sync");
  for (const dir of ["velodyne_points/data", "oxts/data"]) mkdirSync(join(base, dir), { recursive: true });
  const lat = 49.011;
  const east = ((2 / (6_378_137 * Math.cos((lat * Math.PI) / 180))) * 180) / Math.PI;
  const stamps: string[] = [];
  for (let f = 0; f < FRAMES; f++) {
    const name = String(f).padStart(10, "0");
    const sweep = Buffer.alloc(PER_FRAME * 16);
    for (let i = 0; i < PER_FRAME; i++) {
      sweep.writeFloatLE(4 + (i % 40) * 0.5, i * 16);
      sweep.writeFloatLE(-10 + Math.floor(i / 40) * 0.5, i * 16 + 4);
      sweep.writeFloatLE(-1.7 + Math.sin(i) * 0.05, i * 16 + 8);
      sweep.writeFloatLE((i % 10) / 10, i * 16 + 12);
    }
    writeFileSync(join(base, "velodyne_points/data", `${name}.bin`), sweep);
    writeFileSync(join(base, "oxts/data", `${name}.txt`), [lat, 8.4227 + f * east, 110, 0, 0, 0, ...new Array(24).fill(0)].join(" "));
    stamps.push(`2011-09-26 13:02:${(25 + f * 0.1).toFixed(9)}`);
  }
  writeFileSync(join(base, "velodyne_points/timestamps.txt"), stamps.join("\n"));
  return day;
}

test("a KITTI drive opens as frames that step, lay over one another and play", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("folder-input").setInputFiles(drive());

  const panel = page.getByTestId("frames-panel");
  await expect(panel.getByTestId("recording")).toHaveText("2011_09_26_drive_0001_sync", { timeout: 60_000 });
  // The Frames tab comes to the front; the job, behind it in Files, says what was found.
  const [job] = await topic<Array<{ state: string; format: string; note: string }>>(page, "jobs");
  expect(job).toMatchObject({ state: "ready", format: "KITTI drive", note: `${FRAMES} frames, positions known` });
  await expect.poll(async () => (await topic<Frames>(page, "frames")).shown).toEqual([0]);
  await expect.poll(async () => (await stats(page)).total).toBe(PER_FRAME);

  // The key steps on; the old frame goes once the new one is here.
  await page.getByTestId("stage").hover();
  await page.keyboard.press(".");
  await expect.poll(async () => (await topic<Frames>(page, "frames")).shown).toEqual([1]);
  expect((await stats(page)).total).toBe(PER_FRAME);

  // Three frames laid over one another, as the vehicle moved.
  await panel.getByLabel("Frames laid over one another").fill("3");
  await panel.getByLabel("Frame", { exact: true }).fill("5");
  await expect.poll(async () => (await topic<Frames>(page, "frames")).shown).toEqual([2, 3, 4]);
  await expect.poll(async () => (await stats(page)).total).toBe(3 * PER_FRAME);
  const scene = await topic<{ scenes: Array<{ size: [number, number, number] }> }>(page, "scene");
  expect(scene.scenes).toHaveLength(3);

  // Playing goes round, and Space on a focused button presses the button instead.
  await panel.getByRole("button", { name: "Play or pause the frames" }).click();
  await expect.poll(async () => (await topic<Frames>(page, "frames")).current, { timeout: 30_000 }).not.toBe(4);
  await panel.getByRole("button", { name: "Play or pause the frames" }).focus();
  await page.keyboard.press(" ");
  await expect.poll(async () => (await topic<{ playing: boolean }>(page, "frames")).playing).toBe(false);
  expect(errors).toEqual([]);
});
