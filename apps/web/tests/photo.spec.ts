import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";
import { expect, test } from "@playwright/test";
import { ready, run, topic } from "./helpers";

const FRAMES = 3;
const PER_FRAME = 1_600;

/** A plain PNG of one colour. */
function png(width: number, height: number, rgb: [number, number, number]): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body) >>> 0);
    return Buffer.concat([length, body, crc]);
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head[8] = 8;
  head[9] = 2;
  const row = width * 3 + 1;
  const raw = Buffer.alloc(row * height);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) raw.set(rgb, y * row + 1 + x * 3);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", head), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

/** A KITTI raw drive with camera 2's calibration and photos: ground ahead of the sensor. */
function drive(): string {
  const top = mkdtempSync(join(tmpdir(), "alidian-photos-"));
  const day = join(top, "2011_09_26");
  const base = join(day, "2011_09_26_drive_0001_sync");
  for (const dir of ["velodyne_points/data", "oxts/data", "image_02/data"]) mkdirSync(join(base, dir), { recursive: true });
  writeFileSync(join(day, "calib_cam_to_cam.txt"), ["R_rect_00: 9.999239e-01 9.837760e-03 -7.445048e-03 -9.869795e-03 9.999421e-01 -4.278459e-03 7.402527e-03 4.351614e-03 9.999631e-01", "P_rect_02: 7.215377e+02 0.000000e+00 6.095593e+02 4.485728e+01 0.000000e+00 7.215377e+02 1.728540e+02 2.163791e-01 0.000000e+00 0.000000e+00 1.000000e+00 2.745884e-03"].join("\n"));
  writeFileSync(join(day, "calib_velo_to_cam.txt"), ["R: 7.533745e-03 -9.999714e-01 -6.166020e-04 1.480249e-02 7.280733e-04 -9.998902e-01 9.998621e-01 7.523790e-03 1.480755e-02", "T: -4.069766e-03 -7.631618e-02 -2.717806e-01"].join("\n"));
  const lat = 49.011;
  const east = ((1 / (6_378_137 * Math.cos((lat * Math.PI) / 180))) * 180) / Math.PI;
  const stamps: string[] = [];
  for (let f = 0; f < FRAMES; f++) {
    const name = String(f).padStart(10, "0");
    const sweep = Buffer.alloc(PER_FRAME * 16);
    for (let i = 0; i < PER_FRAME; i++) {
      sweep.writeFloatLE(4 + (i % 40) * 0.5, i * 16);
      sweep.writeFloatLE(-10 + Math.floor(i / 40) * 0.5, i * 16 + 4);
      sweep.writeFloatLE(-1.7, i * 16 + 8);
      sweep.writeFloatLE(0.5, i * 16 + 12);
    }
    writeFileSync(join(base, "velodyne_points/data", `${name}.bin`), sweep);
    writeFileSync(join(base, "oxts/data", `${name}.txt`), [lat, 8.4227 + f * east, 110, 0, 0, 0, ...new Array(24).fill(0)].join(" "));
    writeFileSync(join(base, "image_02/data", `${name}.png`), png(1242, 375, [40 + f * 60, 90, 120]));
    stamps.push(`2011-09-26 13:02:${(25 + f * 0.1).toFixed(9)}`);
  }
  writeFileSync(join(base, "velodyne_points/timestamps.txt"), stamps.join("\n"));
  return day;
}

test("the photo follows the frame and shows the boxes", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("folder-input").setInputFiles(drive());
  await expect.poll(async () => (await topic<{ open: boolean; count: number }>(page, "frames")).count, { timeout: 60_000 }).toBe(FRAMES);
  await page.getByTestId("tab-photo").click();
  const photo = page.getByTestId("photo-panel").getByTestId("photo");
  const image = photo.locator("img");
  await expect(image).toBeVisible({ timeout: 30_000 });
  const first = await image.getAttribute("src");

  // A box drawn on the ground ahead shows over the photo as its twelve edges.
  await run(page, "view.top");
  await page.waitForTimeout(500);
  const stage = (await page.getByTestId("stage").boundingBox())!;
  const [cx, cy] = [stage.x + stage.width / 2, stage.y + stage.height / 2];
  await page.keyboard.press("b");
  await page.mouse.click(cx - 40, cy - 15);
  await page.mouse.click(cx + 40, cy - 15);
  await page.mouse.click(cx + 40, cy + 15);
  await expect(photo.getByTestId("photo-overlay").locator("polyline")).toHaveCount(12);

  // The next frame brings its own photo.
  await run(page, "frame.next");
  await expect.poll(async () => image.getAttribute("src")).not.toBe(first);
  expect(errors).toEqual([]);
});

/** The files of a zip archive whose entries are stored, not compressed. */
function unzip(zip: Buffer): Map<string, Buffer> {
  const out = new Map<string, Buffer>();
  const end = zip.length - 22;
  let at = zip.readUInt32LE(end + 16);
  for (let i = 0; i < zip.readUInt16LE(end + 10); i++) {
    const size = zip.readUInt32LE(at + 24);
    const nameLength = zip.readUInt16LE(at + 28);
    const local = zip.readUInt32LE(at + 42);
    const data = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    out.set(zip.subarray(at + 46, at + 46 + nameLength).toString("utf8"), zip.subarray(data, data + size));
    at += 46 + nameLength;
  }
  return out;
}

test("a labelled scene exports KITTI labels", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await run(page, "view.motion", { on: false });
  await page.getByTestId("folder-input").setInputFiles(drive());
  await expect.poll(async () => (await topic<{ count: number }>(page, "frames")).count, { timeout: 60_000 }).toBe(FRAMES);
  // Once a photo has been shown, KITTI files use its true size.
  await page.getByTestId("tab-photo").click();
  await expect(page.getByTestId("photo-panel").getByTestId("photo").locator("img")).toBeVisible({ timeout: 30_000 });

  // A car drawn on the ground ahead of the first frame.
  await run(page, "label.pick", { id: "car" });
  await run(page, "view.top");
  await page.waitForTimeout(500);
  const stage = (await page.getByTestId("stage").boundingBox())!;
  const [cx, cy] = [stage.x + stage.width / 2, stage.y + stage.height / 2];
  await page.keyboard.press("b");
  await page.mouse.click(cx - 40, cy - 15);
  await page.mouse.click(cx + 40, cy - 15);
  await page.mouse.click(cx + 40, cy + 15);

  await page.getByTestId("tab-files").click();
  const files = page.getByTestId("files-panel");
  const [download] = await Promise.all([page.waitForEvent("download"), files.getByRole("button", { name: "KITTI labels", exact: true }).click()]);
  expect(download.suggestedFilename()).toBe("alidian-kitti-labels.zip");
  const entries = unzip(readFileSync((await download.path())!));
  expect([...entries.keys()]).toEqual(["label_2/0000000000.txt", "label_2/0000000001.txt", "label_2/0000000002.txt"]);
  const line = entries.get("label_2/0000000000.txt")!.toString("utf8").trim().split(" ");
  expect(line[0]).toBe("Car");
  expect(line).toHaveLength(15);
  expect(entries.get("label_2/0000000001.txt")!.length).toBe(0);
  const said = (await topic<{ message: string }>(page, "status")).message;
  expect(said).toContain("1 box on 1 of 3 frames");
  expect(said).not.toContain("calibration");
  expect(errors).toEqual([]);
});
