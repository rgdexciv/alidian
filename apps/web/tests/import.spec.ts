import { expect, test, type Page } from "@playwright/test";
import { csvSlope, lasHills } from "./files";
import { coverage, ready, stats } from "./helpers";

async function pick(page: Page, name: string, buffer: Buffer) {
  await page.getByTestId("file-input").setInputFiles({ name, mimeType: "application/octet-stream", buffer });
}

/** Wait until every node the view wants has arrived and been drawn. */
async function settled(page: Page, total: number) {
  await expect.poll(async () => (await stats(page)).total, { timeout: 60_000 }).toBe(total);
  await expect
    .poll(
      async () => {
        const a = await stats(page);
        await page.waitForTimeout(250);
        const b = await stats(page);
        return a.points > 0 && a.points === b.points;
      },
      { timeout: 60_000 },
    )
    .toBe(true);
}

test("a LAS file opens through the file picker and fills the view", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await expect(page.getByText("Drop a point cloud here")).toBeVisible();

  await pick(page, "hills.las", lasHills(200_000));
  await settled(page, 200_000);

  const job = page.getByTestId("job");
  await expect(job).toHaveAttribute("data-state", "ready");
  await expect(job).toContainText("hills.las");
  await expect(job).toContainText("200,000 points, LAS");
  await expect(page.getByTestId("job").getByRole("alert")).toHaveCount(0);
  await expect(page.getByText("Drop a point cloud here")).toHaveCount(0);

  const s = await stats(page);
  expect(s.scenes).toBe(1);
  expect(s.points).toBeGreaterThan(20_000);
  expect(s.points).toBeLessThanOrEqual(200_000);
  expect(s.draws).toBeGreaterThan(0);
  expect(await coverage(page)).toBeGreaterThan(0.02);
  expect(errors).toEqual([]);
});

test("zooming in brings finer points, zooming out lets them go", async ({ page }) => {
  await ready(page);
  await pick(page, "hills.las", lasHills(200_000));
  await settled(page, 200_000);
  const far = (await stats(page)).draws;

  await page.evaluate(() => (window as unknown as { __alidian: { run(i: string, a: string): string } }).__alidian.run("view.zoom", JSON.stringify({ factor: 0.2 })));
  await settled(page, 200_000);
  const near = await stats(page);
  expect(near.points).toBeGreaterThan(0);

  await page.evaluate(() => (window as unknown as { __alidian: { run(i: string, a: string): string } }).__alidian.run("view.zoom", JSON.stringify({ factor: 40 })));
  await settled(page, 200_000);
  expect((await stats(page)).draws).toBeLessThanOrEqual(far);
});

test("a text file with a header row opens", async ({ page }) => {
  await ready(page);
  await pick(page, "slope.csv", csvSlope(5_000));
  await settled(page, 5_000);
  await expect(page.getByTestId("job")).toContainText("5,000 points, XYZ text");
  expect(await coverage(page)).toBeGreaterThan(0.005);
});

test("survey coordinates do not shake the picture apart", async ({ page }) => {
  await ready(page);
  await pick(page, "utm.las", lasHills(50_000, [512_345, 4_649_776, 118]));
  await settled(page, 50_000);
  // The cloud is drawn where the camera looks, not a million metres away.
  expect(await coverage(page)).toBeGreaterThan(0.02);
});

test("a broken file says why and the app carries on", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await ready(page);
  await pick(page, "broken.las", Buffer.from("LASF but nothing like a real header"));
  await expect(page.getByTestId("job").getByRole("alert")).toContainText("This is not a LAS file.");
  await expect(page.getByTestId("job")).toHaveAttribute("data-state", "failed");

  await pick(page, "hills.las", lasHills(20_000));
  await settled(page, 20_000);
  expect(await coverage(page)).toBeGreaterThan(0.01);
  expect(errors).toEqual([]);
});

test("a file of a kind Alidian does not read is refused with the list of kinds it does", async ({ page }) => {
  await ready(page);
  await pick(page, "photo.png", Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
  await expect(page.getByTestId("job").getByRole("alert")).toContainText("LAS, LAZ, PLY, PCD, E57");
  // An image alone is not an orthophoto: it needs its world file with it.
  await expect(page.getByTestId("job").getByRole("alert")).toContainText("world file");
});

test("a file cut short opens with a warning", async ({ page }) => {
  await ready(page);
  const whole = lasHills(10_000);
  await pick(page, "cut.las", whole.subarray(0, 227 + 6_000 * 26 + 7));
  await settled(page, 6_000);
  await expect(page.getByTestId("warning")).toContainText("The header promises 10000 points but the file holds 6000.");
});

test("a file dropped on the window opens", async ({ page }) => {
  await ready(page);
  const bytes = [...csvSlope(2_000)];
  await page.evaluate((data) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([new Uint8Array(data)], "dropped.csv"));
    for (const type of ["dragenter", "dragover", "drop"]) {
      window.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true }));
    }
  }, bytes);
  await settled(page, 2_000);
  await expect(page.getByTestId("job")).toContainText("dropped.csv");
});

test("dismissing a finished job keeps its scene", async ({ page }) => {
  await ready(page);
  await pick(page, "hills.las", lasHills(20_000));
  await settled(page, 20_000);
  await page.getByRole("button", { name: "Dismiss hills.las" }).click();
  await expect(page.getByTestId("job")).toHaveCount(0);
  expect((await stats(page)).scenes).toBe(1);
  expect(await coverage(page)).toBeGreaterThan(0.01);
});

test("a text file's columns can be chosen and the file read again", async ({ page }) => {
  await ready(page);
  // Six numbers a row: read as colour at first, though they are normals.
  const rows = Array.from({ length: 400 }, (_, i) => `${i % 20} ${Math.floor(i / 20)} ${(i % 7) * 0.1} 0.1 0.2 0.97`).join("\n");
  await page.getByTestId("file-input").setInputFiles({ name: "normals.txt", mimeType: "text/plain", buffer: Buffer.from(rows) });
  const files = page.getByTestId("files-panel");
  await expect(files.getByLabel("Column 4 (0.1)")).toHaveValue("red", { timeout: 30_000 });
  const modes = async () => (await page.evaluate(() => JSON.parse((window as unknown as { __alidian: { snapshot(t: string): string } }).__alidian.snapshot("look")))).modes as Array<{ id: string; available: boolean }>;
  expect((await modes()).find((m) => m.id === "rgb")?.available).toBe(true);
  for (const label of ["Column 4 (0.1)", "Column 5 (0.2)", "Column 6 (0.97)"]) await files.getByLabel(label).selectOption("skip");
  await files.getByRole("button", { name: "Read normals.txt again with these columns" }).click();
  await expect.poll(async () => (await modes()).find((m) => m.id === "rgb")?.available, { timeout: 30_000 }).toBe(false);
  await expect.poll(async () => (await stats(page)).total).toBe(400);
});
