// Measures the spec's targets on this machine: time from choosing a large
// file to the first points on screen and to the whole file indexed, and the
// memory the browser's tab and workers use. Needs the dev server and Edge.
//
//   node --experimental-strip-types tests/measure.mjs [points]
//
// Writes a LAS file of that many points (38,000,000 is about 1 GB) to the
// temporary folder, and deletes it afterwards.

import { chromium } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { openSync, writeSync, closeSync, unlinkSync, statSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const points = Number(process.argv[2] ?? 38_000_000);
const address = process.argv[3] ?? "http://localhost:5190";
const path = join(tmpdir(), `alidian-measure-${points}.las`);

/** Rolling ground over 2 x 2 km at survey coordinates, LAS 1.2 point format 2. */
function write() {
  const record = 26;
  const header = Buffer.alloc(227);
  header.write("LASF", 0, "latin1");
  header[24] = 1;
  header[25] = 2;
  header.writeUInt16LE(227, 94);
  header.writeUInt32LE(227, 96);
  header[104] = 2;
  header.writeUInt16LE(record, 105);
  header.writeUInt32LE(points, 107);
  const scale = 0.001;
  const offset = [500_000, 4_000_000, 0];
  for (let a = 0; a < 3; a++) {
    header.writeDoubleLE(scale, 131 + a * 8);
    header.writeDoubleLE(offset[a], 155 + a * 8);
  }
  const [lo, hi] = [[500_000, 4_000_000, 0], [502_000, 4_002_000, 60]];
  for (let a = 0; a < 3; a++) {
    header.writeDoubleLE(hi[a], 179 + a * 16);
    header.writeDoubleLE(lo[a], 187 + a * 16);
  }
  const fd = openSync(path, "w");
  writeSync(fd, header);
  const chunk = 1_000_000;
  const buf = Buffer.alloc(chunk * record);
  let seed = 7;
  const rand = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 4294967296);
  for (let done = 0; done < points; done += chunk) {
    const n = Math.min(chunk, points - done);
    for (let i = 0; i < n; i++) {
      const x = rand() * 2000;
      const y = rand() * 2000;
      const z = 30 + 12 * Math.sin(x / 90) * Math.cos(y / 120) + rand() * 0.3;
      const at = i * record;
      buf.writeInt32LE(Math.round(x / scale), at);
      buf.writeInt32LE(Math.round(y / scale), at + 4);
      buf.writeInt32LE(Math.round(z / scale), at + 8);
      buf.writeUInt16LE((i * 37) & 0xffff, at + 12);
      buf[at + 14] = 0x09;
      buf[at + 15] = 2;
      buf.fill(0, at + 16, at + 20);
      const g = Math.round(40 + z * 3) & 0xffff;
      buf.writeUInt16LE(g << 8, at + 20);
      buf.writeUInt16LE((g + 30) << 8, at + 22);
      buf.writeUInt16LE(80 << 8, at + 24);
    }
    writeSync(fd, buf, 0, n * record);
  }
  closeSync(fd);
}

/** Memory of the processes of the browser Playwright started, in MB. */
function memory() {
  const query = "(Get-CimInstance Win32_Process -Filter \"name='msedge.exe'\" | Where-Object { $_.CommandLine -like '*alidian-profile-*' } | Measure-Object -Property WorkingSetSize -Sum).Sum";
  const out = execFileSync("powershell", ["-NoProfile", "-Command", query]).toString().trim();
  return Math.round(Number(out) / 1e6);
}

console.log(`writing ${points.toLocaleString("en-US")} points ...`);
write();
console.log(`file: ${(statSync(path).size / 1e9).toFixed(2)} GB`);
// A normal profile, as people use: a private one gives a site almost no storage.
const profile = mkdtempSync(join(tmpdir(), "alidian-profile-"));
const browser = await chromium.launchPersistentContext(profile, { channel: "msedge", headless: false, viewport: { width: 1905, height: 950 }, args: ["--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist", "--window-size=1921,1040"] });
try {
  const page = browser.pages()[0] ?? (await browser.newPage());
  await page.goto(address);
  await page.waitForFunction(() => Boolean(window.__alidian), null, { timeout: 60_000 });
  const before = memory();
  const stats = async () => JSON.parse(await page.evaluate(() => window.__alidian.stats()));
  const jobState = async () => JSON.parse(await page.evaluate(() => window.__alidian.snapshot("jobs")))[0]?.state;
  const start = Date.now();
  await page.getByTestId("file-input").setInputFiles(path);
  let first = 0;
  let peak = before;
  for (;;) {
    await page.waitForTimeout(250);
    const s = await stats();
    if (!first && s.points > 0) first = Date.now() - start;
    peak = Math.max(peak, memory());
    const state = await jobState();
    if (state === "failed") throw new Error("the import failed: " + JSON.parse(await page.evaluate(() => window.__alidian.snapshot("jobs")))[0]?.message);
    if (state === "ready" && first) break;
    if (Date.now() - start > 30 * 60_000) throw new Error("gave up after 30 minutes");
  }
  const ready = Date.now() - start;
  await page.waitForTimeout(5_000);
  const settled = memory();
  const s = await stats();
  console.log(JSON.stringify({ points, first_points_s: +(first / 1000).toFixed(1), indexed_s: +(ready / 1000).toFixed(1), memory_mb: { before, peak, settled }, drawn: s.points, frame_ms: s.frame_ms }));
} finally {
  await browser.close();
  unlinkSync(path);
  rmSync(profile, { recursive: true, force: true });
}
